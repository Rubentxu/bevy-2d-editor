//! Asset Doctor checks: references, licenses, geometry, pivots,
//! atlas, skin weights, draw orders, joint-limit coverage and
//! derivative staleness. Every check consumes an existing domain
//! seam; this module only measures and reports.

use std::collections::{BTreeMap, BTreeSet};

use editor_model::atlas::AtlasPlan;
use editor_model::physics::bake_source;
use editor_model::rig_templates::joint_limit_for;
use editor_model::skinning::WEIGHT_SUM_TOLERANCE;

use super::{
    ArtifactKind, ArtifactRef, DoctorCategory, DoctorConfig, DoctorSnapshot, Finding, Measurement,
    is_snake_case_name,
};
use crate::extension::asset_factory::{CandidateState, ProviderClass};

fn dangling(out: &mut Vec<Finding>, holder: ArtifactRef, missing: ArtifactRef, evidence: String) {
    let missing_id = missing.id.clone();
    out.push(
        Finding::measured(
            DoctorCategory::DanglingReference,
            holder,
            Some(Measurement {
                value: 1.0,
                unit: "missing_refs".to_string(),
                threshold: Some(0.0),
            }),
            evidence,
            format!("reference to '{missing_id}' does not resolve in its registry"),
        )
        .with_subkey(missing_id)
        .with_related(vec![missing]),
    );
}

/// Run every Asset Doctor check over the snapshot.
pub fn check_all(
    snapshot: &DoctorSnapshot,
    config: &DoctorConfig,
    measured: &mut Vec<Finding>,
    judgment: &mut Vec<Finding>,
) {
    check_document_references(snapshot, measured);
    check_licenses(snapshot, measured, judgment);
    check_colliders(snapshot, measured);
    check_pivots(snapshot, measured);
    if let Some(plan) = &snapshot.effective_atlas_plan() {
        check_atlas_plan(plan, measured);
    }
    check_recipes(snapshot, measured);
    if let Some(document) = &snapshot.document {
        if let Some(rig) = document.rig_studio() {
            check_rig_assets(&rig, measured, judgment);
        }
    }
    let _ = config;
}

pub(super) fn check_document_references(snapshot: &DoctorSnapshot, measured: &mut Vec<Finding>) {
    let Some(document) = &snapshot.document else {
        return;
    };
    let entity_ids: BTreeSet<&str> = document.entities.iter().map(|e| e.id.as_str()).collect();
    for entity in &document.entities {
        if let Some(parent) = &entity.parent {
            if !entity_ids.contains(parent.as_str()) {
                dangling(
                    measured,
                    ArtifactRef::new(ArtifactKind::Entity, entity.id.as_str()),
                    ArtifactRef::new(ArtifactKind::Entity, parent.as_str()),
                    format!(
                        "scene document entities scanned ({} entities); parent '{}' not among them",
                        document.entities.len(),
                        parent
                    ),
                );
            }
        }
    }
    if let Some(physics) = document.physics_studio() {
        for collider in &physics.colliders {
            if let Some(owner) = &collider.owner_entity {
                if !entity_ids.contains(owner.as_str()) {
                    dangling(
                        measured,
                        ArtifactRef::new(ArtifactKind::Collider, collider.id.as_str()),
                        ArtifactRef::new(ArtifactKind::Entity, owner.as_str()),
                        format!(
                            "physics studio scanned ({} colliders); owner_entity '{}' is not a scene entity",
                            physics.colliders.len(),
                            owner
                        ),
                    );
                }
            }
        }
    }
}

fn license_is_missing(license: &str) -> bool {
    let trimmed = license.trim();
    trimmed.is_empty() || trimmed.eq_ignore_ascii_case("undeclared")
}

fn check_licenses(
    snapshot: &DoctorSnapshot,
    measured: &mut Vec<Finding>,
    judgment: &mut Vec<Finding>,
) {
    for candidate in &snapshot.candidates {
        let artifact = ArtifactRef::new(ArtifactKind::Candidate, candidate.id.clone());
        let license = &candidate.provenance.license;
        let approved = matches!(candidate.state, CandidateState::Approved { .. });
        if license_is_missing(license) {
            let measurement = Measurement {
                value: license.trim().len() as f64,
                unit: "license_chars".to_string(),
                threshold: Some(1.0),
            };
            if approved {
                measured.push(Finding::measured(
                    DoctorCategory::License,
                    artifact.clone(),
                    Some(measurement),
                    format!(
                        "published (Approved) candidate provenance scanned; license = '{license}'"
                    ),
                    "published candidate carries no declared license (empty or 'undeclared')",
                ));
            } else {
                judgment.push(Finding::judgment(
                    DoctorCategory::License,
                    artifact.clone(),
                    Some(measurement),
                    format!("unpublished candidate provenance scanned; license = '{license}'"),
                    "candidate has no declared license yet (advisory until publication)",
                ));
            }
        }
        if approved
            && (candidate.provenance.provider_class == ProviderClass::Fake
                || candidate.provenance.fallback_used)
        {
            let why = if candidate.provenance.fallback_used {
                "offline fallback was used"
            } else {
                "producing provider class is fake"
            };
            judgment.push(Finding::judgment(
                DoctorCategory::ProvenanceReview,
                artifact,
                None,
                format!(
                    "provenance of published candidate: provider='{}' class='{}' fallback_used={}",
                    candidate.provenance.provider_id,
                    candidate.provenance.provider_class.as_str(),
                    candidate.provenance.fallback_used
                ),
                format!("published candidate provenance deserves review: {why}"),
            ));
        }
    }
}

fn check_colliders(snapshot: &DoctorSnapshot, measured: &mut Vec<Finding>) {
    let Some(document) = &snapshot.document else {
        return;
    };
    let Some(physics) = document.physics_studio() else {
        return;
    };
    for collider in &physics.colliders {
        let artifact = ArtifactRef::new(ArtifactKind::Collider, collider.id.as_str());
        // Bake first (C17 seam): a source that cannot bake — the
        // pinch / self-intersection that only appears at bake time —
        // is reported with the bake error as evidence, without
        // rebaking anything.
        match bake_source(&collider.source, &collider.bake_options) {
            Err(error) => {
                measured.push(Finding::measured(
                    DoctorCategory::GeometryBake,
                    artifact,
                    Some(Measurement {
                        value: 1.0,
                        unit: "bake_failures".to_string(),
                        threshold: Some(0.0),
                    }),
                    format!(
                        "bake_source(source, bake_options) attempted: {error}"
                    ),
                    "collider source fails to bake (pinch/self-intersection), so no valid snapshot can exist",
                ));
                continue;
            }
            Ok(fresh) => {
                if let Err(error) = collider.validate() {
                    // Stored snapshot inconsistent with itself
                    // (tampered hash, non-CCW or empty polygons).
                    measured.push(Finding::measured(
                        DoctorCategory::GeometryInvalid,
                        artifact.clone(),
                        Some(Measurement {
                            value: collider.baked_polygons.len() as f64,
                            unit: "stored_polygons".to_string(),
                            threshold: None,
                        }),
                        format!(
                            "AuthoredCollider::validate() on stored snapshot ({} stored polygons, bake_hash={}): {error}",
                            collider.baked_polygons.len(),
                            collider.bake_hash
                        ),
                        "stored collider snapshot fails integrity validation",
                    ));
                } else if collider.is_stale() {
                    let fresh_points: usize = fresh.iter().map(|p| p.points.len()).sum();
                    let stored_points: usize =
                        collider.baked_polygons.iter().map(|p| p.points.len()).sum();
                    measured.push(Finding::measured(
                        DoctorCategory::GeometryStale,
                        artifact,
                        Some(Measurement {
                            value: fresh_points as f64,
                            unit: "fresh_bake_points".to_string(),
                            threshold: Some(stored_points as f64),
                        }),
                        format!(
                            "bake_source(source) yields {} polygons / {fresh_points} points vs stored {} polygons / {stored_points} points; stored bake_hash={}",
                            fresh.len(),
                            collider.baked_polygons.len(),
                            collider.bake_hash
                        ),
                        "collider source/authoring changed since bake (stale snapshot); rebake required",
                    ));
                }
            }
        }
    }
}

fn check_pivots(snapshot: &DoctorSnapshot, measured: &mut Vec<Finding>) {
    let mut check_one = |id: &str, x: f32, y: f32, evidence: String| {
        if !(x.is_finite() && (0.0..=1.0).contains(&x) && y.is_finite() && (0.0..=1.0).contains(&y))
        {
            measured.push(Finding::measured(
                DoctorCategory::Pivot,
                ArtifactRef::new(ArtifactKind::AtlasFrame, id),
                Some(Measurement {
                    value: f64::from(x),
                    unit: "pivot_x".to_string(),
                    threshold: Some(1.0),
                }),
                evidence,
                format!("pivot ({x}, {y}) is outside the valid [0, 1] frame range"),
            ));
        }
    };
    if let Some(document) = &snapshot.document {
        if let Some(atlas) = document.atlas_studio() {
            for source in &atlas.sources {
                check_one(
                    source.id.as_str(),
                    source.pivot.x,
                    source.pivot.y,
                    format!(
                        "AtlasSource pivot inspected (trim {}x{} at offset {:?} inside {:?})",
                        source.trim_size.w,
                        source.trim_size.h,
                        source.trim_offset,
                        source.source_size
                    ),
                );
            }
        }
    }
    if let Some(plan) = &snapshot.effective_atlas_plan() {
        for frame in &plan.frames {
            if frame.is_canonical() {
                check_one(
                    frame.id.as_str(),
                    frame.pivot.x,
                    frame.pivot.y,
                    format!(
                        "PackedFrame pivot inspected (sheet {}, source {:?})",
                        frame.atlas_index, frame.source_size
                    ),
                );
            }
        }
    }
}

fn rect_overlap_area(
    ax: u32,
    ay: u32,
    aw: u32,
    ah: u32,
    bx: u32,
    by: u32,
    bw: u32,
    bh: u32,
) -> u64 {
    let x_overlap = (ax + aw).min(bx + bw).saturating_sub(ax.max(bx));
    let y_overlap = (ay + ah).min(by + bh).saturating_sub(ay.max(by));
    u64::from(x_overlap) * u64::from(y_overlap)
}

fn check_atlas_plan(plan: &AtlasPlan, measured: &mut Vec<Finding>) {
    let before = measured.len();
    let canonical: Vec<_> = plan.frames.iter().filter(|f| f.is_canonical()).collect();
    // Pairwise overlap between canonical rects on the same sheet.
    for (i, a) in canonical.iter().enumerate() {
        for b in &canonical[i + 1..] {
            if a.atlas_index != b.atlas_index {
                continue;
            }
            let area = rect_overlap_area(
                a.atlas_rect.x,
                a.atlas_rect.y,
                a.atlas_rect.w,
                a.atlas_rect.h,
                b.atlas_rect.x,
                b.atlas_rect.y,
                b.atlas_rect.w,
                b.atlas_rect.h,
            );
            if area > 0 {
                let (first, second) = if a.id.as_str() <= b.id.as_str() {
                    (a, b)
                } else {
                    (b, a)
                };
                measured.push(
                    Finding::measured(
                        DoctorCategory::Atlas,
                        ArtifactRef::new(ArtifactKind::AtlasFrame, second.id.as_str()),
                        Some(Measurement {
                            value: area as f64,
                            unit: "overlap_px".to_string(),
                            threshold: Some(0.0),
                        }),
                        format!(
                            "canonical rects on sheet {} intersect: {} ({},{},{},{}) x {} ({},{},{},{})",
                            first.atlas_index,
                            first.id,
                            first.atlas_rect.x,
                            first.atlas_rect.y,
                            first.atlas_rect.w,
                            first.atlas_rect.h,
                            second.id,
                            second.atlas_rect.x,
                            second.atlas_rect.y,
                            second.atlas_rect.w,
                            second.atlas_rect.h
                        ),
                        "atlas canonical frames overlap on the same sheet",
                    )
                    .with_subkey(first.id.as_str())
                    .with_related(vec![ArtifactRef::new(
                        ArtifactKind::AtlasFrame,
                        first.id.as_str(),
                    )]),
                );
            }
        }
    }
    // Rects escaping their sheet bounds.
    for frame in &canonical {
        if let Some(sheet) = plan.sheet_for(frame) {
            let right = frame.atlas_rect.x.saturating_add(frame.atlas_rect.w);
            let bottom = frame.atlas_rect.y.saturating_add(frame.atlas_rect.h);
            let over_x = u64::from(right.saturating_sub(sheet.width));
            let over_y = u64::from(bottom.saturating_sub(sheet.height));
            if over_x > 0 || over_y > 0 {
                measured.push(Finding::measured(
                    DoctorCategory::Atlas,
                    ArtifactRef::new(ArtifactKind::AtlasFrame, frame.id.as_str()),
                    Some(Measurement {
                        value: (over_x + over_y) as f64,
                        unit: "outside_sheet_px".to_string(),
                        threshold: Some(0.0),
                    }),
                    format!(
                        "frame rect ({},{},{},{}) exceeds sheet {} ({}x{}) by ({over_x}, {over_y}) px",
                        frame.atlas_rect.x,
                        frame.atlas_rect.y,
                        frame.atlas_rect.w,
                        frame.atlas_rect.h,
                        sheet.index,
                        sheet.width,
                        sheet.height
                    ),
                    "atlas frame rect lies outside its sheet",
                ));
            }
        }
    }
    // Any remaining plan-invariant failure the direct measurements
    // above did not explain (aliasing, ordering, version, …).
    if measured.len() == before {
        if let Err(error) = plan.validate() {
            measured.push(
                Finding::measured(
                    DoctorCategory::Atlas,
                    ArtifactRef::new(ArtifactKind::AtlasSheet, "plan"),
                    None,
                    format!("AtlasPlan::validate() rejected the plan: {error}"),
                    "atlas plan violates a packer invariant not covered by direct overlap/bounds measurement",
                )
                .with_method(super::DoctorMethod::DomainValidate),
            );
        }
    }
}

fn check_recipes(snapshot: &DoctorSnapshot, measured: &mut Vec<Finding>) {
    let Some(registry) = &snapshot.recipes else {
        return;
    };
    for id in registry.derivative_ids() {
        let artifact = ArtifactRef::new(ArtifactKind::Derivative, id.as_str());
        if let Some(record) = registry.derivative(&id) {
            for input in &record.binding.input_asset_ids {
                if registry.source(input).is_none() {
                    dangling(
                        measured,
                        artifact.clone(),
                        ArtifactRef::new(ArtifactKind::AssetInput, input.as_str()),
                        format!(
                            "derivative binding inputs scanned; input asset '{}' has no registered bytes",
                            input.as_str()
                        ),
                    );
                }
            }
        }
        if registry.is_stale(&id) {
            let published = registry
                .derivative(&id)
                .and_then(|r| r.published.as_ref())
                .map(|p| p.fingerprint.clone());
            let current = registry.current_fingerprint(&id).ok();
            let mut stale = Finding::measured(
                DoctorCategory::DerivativeStale,
                artifact,
                None,
                format!(
                    "RecipeRegistry::is_stale({id}) = true (published fingerprint: {}, current fingerprint: {})",
                    published.as_deref().unwrap_or("<none>"),
                    current
                        .as_deref()
                        .unwrap_or("<unavailable: missing input/recipe>")
                ),
                "derivative is stale or unpublished relative to its recipe and inputs",
            );
            if let Some(record) = registry.derivative(&id) {
                stale = stale.with_related(vec![ArtifactRef::new(
                    ArtifactKind::Recipe,
                    record.binding.recipe_id.as_str(),
                )]);
            }
            measured.push(stale);
        }
    }
}

fn check_rig_assets(
    rig: &editor_model::rig_studio::RigStudioState,
    measured: &mut Vec<Finding>,
    judgment: &mut Vec<Finding>,
) {
    // TASK-258: read the canonical definition/instance the
    // selection resolves to, never the derived flat view. A
    // state without a resolvable selection (unmigrated legacy
    // handed in directly) carries no canonical rig to check.
    let Some((def, inst)) = rig.selected_pair() else {
        return;
    };
    let skeleton = &def.skeleton;
    let bone_ids: BTreeSet<&str> = skeleton.bones.iter().map(|b| b.id.as_str()).collect();
    // Rig structural integrity (TASK-242): the skeleton's own
    // C04 validator — duplicate bone ids, unknown parents, parent
    // cycles, non-finite rest transforms. Without this a broken
    // rig only surfaced indirectly (or silently) in FK checks.
    if let Err(error) = skeleton.validate() {
        measured.push(Finding::measured(
            DoctorCategory::SkeletonInvalid,
            ArtifactRef::new(ArtifactKind::Skeleton, skeleton.name.clone()),
            Some(Measurement {
                value: 1.0,
                unit: "invalid_skeletons".to_string(),
                threshold: Some(0.0),
            }),
            format!(
                "Skeleton::validate() rejected skeleton '{}' ({} bones): {error}",
                skeleton.name,
                skeleton.bones.len()
            ),
            "stored skeleton fails C04 structural validation",
        ));
    }
    // Naming style (Judgment): bone names follow snake_case.
    for bone in &skeleton.bones {
        if !is_snake_case_name(&bone.name) {
            judgment.push(Finding::judgment(
                DoctorCategory::NamingStyle,
                ArtifactRef::new(ArtifactKind::Bone, bone.id.as_str()),
                None,
                format!(
                    "bone name '{}' inspected against declared snake_case style",
                    bone.name
                ),
                "bone name does not follow the declared snake_case naming style",
            ));
        }
    }
    // Reference integrity inside the rig aggregate.
    if !def.slot_rig.skins.iter().any(|s| s.id == inst.active_skin) {
        dangling(
            measured,
            ArtifactRef::new(ArtifactKind::Skeleton, skeleton.name.clone()),
            ArtifactRef::new(ArtifactKind::Skin, inst.active_skin.as_str()),
            "rig studio active_skin scanned against slot-rig skins".to_string(),
        );
    }
    for goal in &inst.ik_goals {
        for (role, bone) in [
            ("root", &goal.root),
            ("middle", &goal.middle),
            ("effector", &goal.effector),
        ] {
            if !bone_ids.contains(bone.as_str()) {
                dangling(
                    measured,
                    ArtifactRef::new(ArtifactKind::Skeleton, skeleton.name.clone()),
                    ArtifactRef::new(ArtifactKind::Bone, bone.as_str()),
                    format!("ik goal {role} bone '{bone}' scanned against skeleton bones"),
                );
            }
        }
    }
    for bone_id in def.joint_limits.keys() {
        if !bone_ids.contains(bone_id.as_str()) {
            dangling(
                measured,
                ArtifactRef::new(ArtifactKind::Bone, bone_id.as_str()),
                ArtifactRef::new(ArtifactKind::Bone, bone_id.as_str()),
                "joint_limits key scanned against skeleton bones".to_string(),
            );
        }
    }
    for slot in &def.slot_rig.slots {
        if !bone_ids.contains(slot.bone.as_str()) {
            dangling(
                measured,
                ArtifactRef::new(ArtifactKind::Slot, slot.id.as_str()),
                ArtifactRef::new(ArtifactKind::Bone, slot.bone.as_str()),
                format!("slot '{}' scanned against skeleton bones", slot.id),
            );
        }
    }
    let attachment_ids: BTreeSet<&str> = def
        .slot_rig
        .attachments
        .iter()
        .map(|a| a.id.as_str())
        .collect();
    let slot_ids: BTreeSet<&str> = def.slot_rig.slots.iter().map(|s| s.id.as_str()).collect();
    for skin in &def.slot_rig.skins {
        for (slot_id, entry) in &skin.entries {
            if !slot_ids.contains(slot_id.as_str()) {
                dangling(
                    measured,
                    ArtifactRef::new(ArtifactKind::Skin, skin.id.as_str()),
                    ArtifactRef::new(ArtifactKind::Slot, slot_id.as_str()),
                    format!("skin '{}' entry slot scanned against slot rig", skin.id),
                );
            }
            if let Some(attachment) = &entry.attachment {
                if !attachment_ids.contains(attachment.as_str()) {
                    dangling(
                        measured,
                        ArtifactRef::new(ArtifactKind::Skin, skin.id.as_str()),
                        ArtifactRef::new(ArtifactKind::Attachment, attachment.as_str()),
                        format!(
                            "skin '{}' entry attachment scanned against attachment catalog",
                            skin.id
                        ),
                    );
                }
            }
        }
    }
    if let Some(active) = &inst.active_clip {
        if !inst.clips.iter().any(|c| c.name == *active) {
            dangling(
                measured,
                ArtifactRef::new(ArtifactKind::Skeleton, skeleton.name.clone()),
                ArtifactRef::new(ArtifactKind::Clip, active.as_str()),
                "rig studio active_clip scanned against defined clips".to_string(),
            );
        }
    }
    // Skin weights (C07 strict validation, measured sums).
    if let Some(mesh) = &def.skinned_mesh {
        let bone_set: BTreeSet<editor_model::ids::StableId> =
            skeleton.bones.iter().map(|b| b.id.clone()).collect();
        for (vertex, weights) in mesh.weights.iter().enumerate() {
            let sum = weights.sum();
            let artifact = ArtifactRef::new(
                ArtifactKind::SkinnedMesh,
                format!("{}:vertex:{vertex}", mesh.name),
            );
            if let Err(error) = weights.validate(vertex, &bone_set) {
                // Cross-reference only the influences naming bones
                // outside the skeleton (the reference part of the
                // defect); a pure sum/range failure implicates no
                // other artifact.
                let unknown: Vec<ArtifactRef> = weights
                    .influences
                    .iter()
                    .filter(|w| !bone_set.contains(&w.bone))
                    .map(|w| ArtifactRef::new(ArtifactKind::Bone, w.bone.as_str()))
                    .collect();
                measured.push(
                    Finding::measured(
                        DoctorCategory::SkinWeights,
                        artifact,
                        Some(Measurement {
                            value: f64::from(sum),
                            unit: "weight_sum".to_string(),
                            threshold: Some(1.0),
                        }),
                        format!(
                            "VertexWeights::validate(vertex {vertex}) with stored sum {sum} (tolerance {WEIGHT_SUM_TOLERANCE}): {error}"
                        ),
                        "stored skin weights fail strict validation (sum, bone set, duplicates or range)",
                    )
                    .with_related(unknown),
                );
            }
        }
    }
    // Duplicate base draw orders (C06 uniqueness contract).
    let mut by_order: BTreeMap<i32, Vec<&str>> = BTreeMap::new();
    for slot in &def.slot_rig.slots {
        by_order
            .entry(slot.draw_order)
            .or_default()
            .push(slot.id.as_str());
    }
    for (order, slots) in &by_order {
        if slots.len() > 1 {
            for extra in &slots[1..] {
                measured.push(
                    Finding::measured(
                        DoctorCategory::DrawOrder,
                        ArtifactRef::new(ArtifactKind::Slot, *extra),
                        Some(Measurement {
                            value: f64::from(*order),
                            unit: "draw_order".to_string(),
                            threshold: Some(1.0),
                        }),
                        format!(
                            "base draw_order {order} is shared by slots [{}]; slot '{extra}' duplicates an earlier slot",
                            slots.join(", ")
                        ),
                        "duplicate base draw order across slots (paint order ambiguous)",
                    )
                    .with_subkey(slots[0])
                    .with_related(
                        slots
                            .iter()
                            .filter(|s| **s != *extra)
                            .map(|s| ArtifactRef::new(ArtifactKind::Slot, *s))
                            .collect(),
                    ),
                );
            }
        }
    }
    // Joint-limit coverage (Judgment): non-root bones with neither
    // a stored limit nor a C10 role-derived limit. Advisory only —
    // absence of a limit is not an objective defect.
    for bone in &skeleton.bones {
        if bone.parent.is_none() {
            continue;
        }
        let has_stored = def.joint_limits.contains_key(&bone.id);
        let has_role = joint_limit_for(bone.role, bone.side).is_some();
        if !has_stored && !has_role {
            judgment.push(Finding::judgment(
                DoctorCategory::JointLimitMissing,
                ArtifactRef::new(ArtifactKind::Bone, bone.id.as_str()),
                None,
                format!(
                    "bone '{}' (role {:?}) has no entry in joint_limits and no C10 role-derived limit",
                    bone.name, bone.role
                ),
                "no joint limit declared for this non-root bone (advisory: rotations are unbounded)",
            ));
        }
    }
}
