//! Impact analysis: given an artifact (typically one carrying a
//! defect, or one a correction would touch), list every artifact
//! that depends on it, transitively, in deterministic sorted
//! order. Edges are derived from the existing graphs only — C02
//! recipe bindings, the C12 rig aggregate (clips/slots/skins over
//! a skeleton), C14 atlas frames/sheets, C15 texture sets, C22
//! candidate publication targets and C17 collider ownership. No
//! parallel graph is persisted; the map is rebuilt per query.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use editor_model::atlas::AtlasPlan;

use super::{ArtifactKind, ArtifactRef, DoctorSnapshot};

/// Result of an impact query: the seed artifact and the sorted,
/// deduplicated transitive dependents (the seed excluded).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DoctorImpact {
    /// Artifact that was queried.
    pub artifact: ArtifactRef,
    /// Artifacts depending on it (transitively), sorted.
    pub dependents: Vec<ArtifactRef>,
}

/// Build the dependency map `artifact -> direct dependents` for a
/// snapshot. Deterministic: BTreeMap/BTreeSet throughout.
fn dependency_map(snapshot: &DoctorSnapshot) -> BTreeMap<ArtifactRef, BTreeSet<ArtifactRef>> {
    let mut edges: BTreeMap<ArtifactRef, BTreeSet<ArtifactRef>> = BTreeMap::new();
    macro_rules! link {
        ($from:expr, $to:expr $(,)?) => {{
            let from = $from;
            let to = $to;
            if from != to {
                edges.entry(from).or_default().insert(to);
            }
        }};
    }
    // C02: recipe <- derivative <- candidate; asset input -> derivative.
    if let Some(registry) = &snapshot.recipes {
        for id in registry.derivative_ids() {
            let Some(record) = registry.derivative(&id) else {
                continue;
            };
            let derivative = ArtifactRef::new(ArtifactKind::Derivative, id.as_str());
            link!(
                ArtifactRef::new(ArtifactKind::Recipe, record.binding.recipe_id.as_str()),
                derivative.clone(),
            );
            for input in &record.binding.input_asset_ids {
                link!(
                    ArtifactRef::new(ArtifactKind::AssetInput, input.as_str()),
                    derivative.clone(),
                );
            }
        }
    }
    // C22: candidate publishes into its derivative.
    for candidate in &snapshot.candidates {
        if !candidate.derivative_id.trim().is_empty() {
            link!(
                ArtifactRef::new(ArtifactKind::Candidate, candidate.id.clone()),
                ArtifactRef::new(ArtifactKind::Derivative, candidate.derivative_id.clone()),
            );
        }
    }
    // Document graphs.
    if let Some(document) = &snapshot.document {
        // Entity -> owned colliders.
        if let Some(physics) = document.physics_studio() {
            for collider in &physics.colliders {
                if let Some(owner) = &collider.owner_entity {
                    link!(
                        ArtifactRef::new(ArtifactKind::Entity, owner.as_str()),
                        ArtifactRef::new(ArtifactKind::Collider, collider.id.as_str()),
                    );
                }
            }
        }
        // Rig aggregate: skeleton <- clips/slots/skins/skinned mesh;
        // bone <- tracks/slots; slot <- skins containing it.
        // TASK-258: graph edges come from the canonical
        // selected definition/instance, not the derived view.
        if let Some(rig) = document.rig_studio()
            && let Some((def, inst)) = rig.selected_pair()
        {
            let skeleton_ref = ArtifactRef::new(ArtifactKind::Skeleton, def.skeleton.name.clone());
            for clip in &inst.clips {
                let clip_ref = ArtifactRef::new(ArtifactKind::Clip, clip.name.clone());
                link!(skeleton_ref.clone(), clip_ref.clone());
                for track in &clip.tracks {
                    link!(
                        ArtifactRef::new(ArtifactKind::Bone, track.bone.as_str()),
                        clip_ref.clone(),
                    );
                }
            }
            for slot in &def.slot_rig.slots {
                let slot_ref = ArtifactRef::new(ArtifactKind::Slot, slot.id.as_str());
                link!(
                    ArtifactRef::new(ArtifactKind::Bone, slot.bone.as_str()),
                    slot_ref.clone(),
                );
                link!(skeleton_ref.clone(), slot_ref);
            }
            for skin in &def.slot_rig.skins {
                let skin_ref = ArtifactRef::new(ArtifactKind::Skin, skin.id.as_str());
                link!(skeleton_ref.clone(), skin_ref.clone());
                for slot_id in skin.entries.keys() {
                    link!(
                        ArtifactRef::new(ArtifactKind::Slot, slot_id.as_str()),
                        skin_ref.clone(),
                    );
                }
            }
            if def.skinned_mesh.is_some() {
                let name = def.skinned_mesh.as_ref().expect("checked").name.clone();
                link!(
                    skeleton_ref.clone(),
                    ArtifactRef::new(ArtifactKind::SkinnedMesh, name.clone()),
                );
                for bone in &def.skeleton.bones {
                    link!(
                        ArtifactRef::new(ArtifactKind::Bone, bone.id.as_str()),
                        ArtifactRef::new(ArtifactKind::SkinnedMesh, name.clone()),
                    );
                }
            }
        }
        // Atlas studio sources -> plan frames (same ids) -> sheet.
        if let Some(atlas) = document.atlas_studio() {
            if let Some(plan) = &atlas.plan {
                link_plan(plan, &mut edges);
            }
        }
    }
    // Standalone plan / texture sets.
    if let Some(plan) = &snapshot.atlas_plan {
        link_plan(plan, &mut edges);
    }
    for set in &snapshot.texture_sets {
        let set_ref = ArtifactRef::new(ArtifactKind::TextureSet, set.name.clone());
        for source in &set.sources {
            link!(
                ArtifactRef::new(ArtifactKind::AtlasFrame, source.id.as_str()),
                set_ref.clone(),
            );
        }
    }
    edges
}

fn link_plan(plan: &AtlasPlan, edges: &mut BTreeMap<ArtifactRef, BTreeSet<ArtifactRef>>) {
    for frame in &plan.frames {
        let sheet = ArtifactRef::new(ArtifactKind::AtlasSheet, frame.atlas_index.to_string());
        let frame_ref = ArtifactRef::new(ArtifactKind::AtlasFrame, frame.id.as_str());
        edges.entry(frame_ref.clone()).or_default().insert(sheet);
        if let Some(canonical) = plan.frame_for(&frame.canonical_id) {
            let canonical_ref = ArtifactRef::new(ArtifactKind::AtlasFrame, canonical.id.as_str());
            if canonical_ref != frame_ref {
                edges
                    .entry(canonical_ref)
                    .or_default()
                    .insert(frame_ref.clone());
            }
        }
    }
}

/// Transitive dependents of `artifact` in `snapshot`, sorted.
/// Unknown artifacts yield an empty dependent list (the artifact
/// exists as a query even when nothing depends on it — e.g. a
/// leaf frame). Cycles in hand-built graphs terminate via the
/// visited set.
pub fn impact_of(snapshot: &DoctorSnapshot, artifact: &ArtifactRef) -> DoctorImpact {
    let edges = dependency_map(snapshot);
    let mut visited: BTreeSet<ArtifactRef> = BTreeSet::new();
    let mut queue: VecDeque<ArtifactRef> = VecDeque::new();
    queue.push_back(artifact.clone());
    while let Some(current) = queue.pop_front() {
        if let Some(nexts) = edges.get(&current) {
            for next in nexts {
                if next != artifact && visited.insert(next.clone()) {
                    queue.push_back(next.clone());
                }
            }
        }
    }
    DoctorImpact {
        artifact: artifact.clone(),
        dependents: visited.into_iter().collect(),
    }
}
