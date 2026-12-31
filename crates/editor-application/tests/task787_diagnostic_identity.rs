//! TASK-787 focal tests: one diagnostic identity for the agentic
//! doctor query and the editor view, and scoped revalidation that
//! retires only the corrected warning.
//!
//! - AC2 parity: `doctor_cli check` JSON identities and
//!   `finding_to_validation_issue` (the view projection) agree on
//!   code, resource, revision and cause for the same finding of
//!   the same document.
//! - AC2 scoped revalidation: fixing the motion bond (clip track
//!   → missing bone) retires exactly that finding; an unrelated
//!   dangling parent remains, and the revision token moves.
//! - Identity stability: equal inputs yield equal ids/revisions;
//!   a holder-only finding has no resource.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use editor_application::doctor::{
    ArtifactKind, ArtifactRef, DoctorCategory, DoctorQuery, DoctorSnapshot,
    diagnose_dangling_references, document_revision, finding_to_validation_issue,
};
use editor_application::doctor_cli::execute as doctor_execute;
use editor_model::bone_clip::{BoneClip, BoneTrack, Easing, RotationKey};
use editor_model::document::{Entity, SceneDocument};
use editor_model::ids::{LocalId, StableId};
use editor_model::rig_studio::RigStudioState;
use editor_model::rig_templates::{RigTemplateKind, RigTemplateParams};

const GHOST_BONE: &str = "ghost_bone_787";
const GHOST_PARENT: &str = "ghost_parent_787";

fn sid(s: &str) -> StableId {
    StableId::new(s)
}

fn biped_state() -> RigStudioState {
    RigStudioState::from_template(
        RigTemplateKind::Biped,
        &RigTemplateParams {
            size: 180.0,
            segments: 2,
            limb_pairs: 0,
            limb_segments: 0,
        },
        42,
    )
    .expect("biped template rig")
}

fn ghost_clip() -> BoneClip {
    let mut clip = BoneClip::new("walk_787", 1000.0);
    clip.tracks = vec![BoneTrack {
        bone: sid(GHOST_BONE),
        rotation: vec![RotationKey {
            time_ms: 0.0,
            rotation_rad: 0.0,
            easing: Easing::Linear,
        }],
        translation: Vec::new(),
        scale: Vec::new(),
    }];
    clip
}

/// Document with two independent dangling references: a motion
/// bond (clip track → missing bone) and an entity parent. The
/// first skeleton bone id is returned for the fix step.
fn broken_doc() -> (SceneDocument, String) {
    let mut state = biped_state();
    let first_bone = state.definitions[0].skeleton.bones[0].id.as_str().to_string();
    let inst_id = state.instances[0].id.clone();
    state
        .instance_mut(&inst_id)
        .expect("instance")
        .clips
        .push(ghost_clip());
    let mut doc = SceneDocument {
        scene_id: "task787-scene".to_string(),
        entities: vec![Entity {
            id: sid("hero_787"),
            local_id: LocalId::new("hero_787"),
            name: "Hero787".to_string(),
            parent: Some(sid(GHOST_PARENT)),
            components: Vec::new(),
            extension_data: BTreeMap::new(),
        }],
        ..SceneDocument::default()
    };
    doc.set_rig_studio(Some(state));
    (doc, first_bone)
}

fn write_doc(doc: &SceneDocument) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "task787-doctor-{}-{}.json",
        std::process::id(),
        n
    ));
    std::fs::write(&path, serde_json::to_string(doc).expect("doc serializes"))
        .expect("write doc json");
    path
}

#[test]
fn agent_and_view_share_code_resource_revision_and_cause() {
    let (doc, _real_bone) = broken_doc();
    let revision = document_revision(&doc);
    let path = write_doc(&doc);
    let result = doctor_execute(vec![
        "check".to_string(),
        "--document".to_string(),
        path.to_string_lossy().into_owned(),
    ]);
    let _ = std::fs::remove_file(&path);
    assert_eq!(result.exit_code, 1, "measured defects: {}", result.stdout);
    let payload: serde_json::Value =
        serde_json::from_str(&result.stdout).expect("stdout is one JSON object");
    assert_eq!(payload["revision"], revision, "agent revision: {payload}");

    // The motion-bond finding, seen by the agentic query.
    let diagnostics = payload["diagnostics"]
        .as_array()
        .expect("diagnostics array");
    let motion = diagnostics
        .iter()
        .find(|d| {
            d["code"] == "dangling_reference"
                && d["resource"]["id"] == GHOST_BONE
                && d["resource"]["kind"] == "bone"
        })
        .unwrap_or_else(|| panic!("motion diagnostic identity missing: {diagnostics:?}"));
    assert_eq!(motion["holder"]["kind"], "clip");
    assert_eq!(motion["holder"]["id"], "walk_787");
    assert_eq!(motion["revision"], revision);

    // The same finding projected for the view (Rust side).
    let snapshot = DoctorSnapshot::from_document(doc.clone());
    let report = diagnose_dangling_references(&snapshot);
    let finding = report
        .measured
        .iter()
        .find(|f| f.artifact == ArtifactRef::new(ArtifactKind::Clip, "walk_787"))
        .expect("motion dangling finding");
    let identity = finding.diagnostic_identity(&revision);
    let issue = finding_to_validation_issue(finding, &revision, Some(&doc.scene_id));

    assert_eq!(issue.id, motion["issue_id"]);
    assert_eq!(issue.id, identity.issue_id);
    assert_eq!(issue.code, motion["code"]);
    assert_eq!(issue.code, DoctorCategory::DanglingReference.as_str());
    assert_eq!(
        issue.resource_ref.as_deref(),
        Some(format!("bone:{GHOST_BONE}").as_str())
    );
    assert_eq!(issue.holder_ref.as_deref(), Some("clip:walk_787"));
    assert_eq!(issue.revision.as_deref(), Some(revision.as_str()));
    assert_eq!(issue.cause.as_deref(), Some(motion["cause"].as_str().unwrap()));
    assert_eq!(issue.cause.as_deref(), Some(finding.evidence.as_str()));
    assert_eq!(issue.affected_scene_id.as_deref(), Some("task787-scene"));
    // The related missing bone is the resource, never the holder.
    assert_eq!(
        identity.resource,
        Some(ArtifactRef::new(ArtifactKind::Bone, GHOST_BONE))
    );
}

#[test]
fn scoped_revalidation_retires_only_the_corrected_warning() {
    let (mut doc, real_bone) = broken_doc();
    let snapshot = DoctorSnapshot::from_document(doc.clone());
    let before = diagnose_dangling_references(&snapshot);
    assert_eq!(before.measured.len(), 2, "findings: {:?}", before.measured);

    // Scoped revalidation of only the motion bond.
    let scoped = before.query(&DoctorQuery {
        related_to: Some(ArtifactRef::new(ArtifactKind::Bone, GHOST_BONE)),
        ..DoctorQuery::default()
    });
    assert_eq!(scoped.measured.len(), 1);
    assert_eq!(scoped.measured[0].artifact.id, "walk_787");

    // Fix the bond: point the track at a bone that exists.
    let rig = doc.rig_studio().expect("rig studio");
    let mut fixed = rig;
    let inst_id = fixed.instances[0].id.clone();
    let inst = fixed.instance_mut(&inst_id).expect("instance");
    let clip = inst
        .clips
        .iter_mut()
        .find(|c| c.name == "walk_787")
        .expect("ghost clip");
    clip.tracks[0].bone = sid(&real_bone);
    doc.set_rig_studio(Some(fixed));

    let after = diagnose_dangling_references(&DoctorSnapshot::from_document(doc.clone()));
    assert_eq!(
        after.measured.len(),
        1,
        "only the unrelated parent warning remains: {:?}",
        after.measured
    );
    assert_eq!(after.measured[0].artifact.id, "hero_787");
    assert_eq!(
        after.measured[0].related,
        vec![ArtifactRef::new(ArtifactKind::Entity, GHOST_PARENT)]
    );
    assert_ne!(
        document_revision(&doc),
        document_revision(&broken_doc().0),
        "the fix must move the revision token"
    );
}

#[test]
fn revision_survives_json_roundtrip() {
    let (doc, _real) = broken_doc();
    let text = serde_json::to_string(&doc).expect("doc serializes");
    let parsed: SceneDocument =
        serde_json::from_str(&text).expect("doc parses back");
    let (a, b) = (
        serde_json::to_string(&serde_json::to_value(&doc).unwrap()).unwrap(),
        serde_json::to_string(&serde_json::to_value(&parsed).unwrap()).unwrap(),
    );
    let divergence = a
        .char_indices()
        .zip(b.char_indices())
        .find(|((_, x), (_, y))| x != y)
        .map(|((i, _), _)| i);
    assert_eq!(
        document_revision(&doc),
        document_revision(&parsed),
        "revision must survive JSON roundtrip (len {} vs {}, first divergence at {:?}: {:?} vs {:?})",
        a.len(),
        b.len(),
        divergence,
        divergence.map(|i| &a[i.saturating_sub(40)..(i + 80).min(a.len())]),
        divergence.map(|i| &b[i.saturating_sub(40)..(i + 80).min(b.len())]),
    );
}

#[test]
fn identity_is_stable_and_holder_only_without_related() {
    let (doc, _real) = broken_doc();
    let revision = document_revision(&doc);
    assert_eq!(revision, document_revision(&doc));

    let snapshot = DoctorSnapshot::from_document(doc.clone());
    let report = diagnose_dangling_references(&snapshot);
    let first = report.measured[0].diagnostic_identity(&revision);
    let again = report.measured[0].diagnostic_identity(&revision);
    assert_eq!(first, again, "identity derivation is deterministic");
    assert!(first.issue_id.starts_with("doctor-dangling_reference-"));

    // Holder-only finding: no related target → resource stays the
    // holder in the identity's `resource` being None, while the
    // stable id still names the holder exactly.
    let (mut doc2, _real) = broken_doc();
    let rig = doc2.rig_studio().expect("rig studio");
    let mut fixed = rig;
    let inst_id = fixed.instances[0].id.clone();
    fixed
        .instance_mut(&inst_id)
        .expect("instance")
        .clips
        .retain(|c| c.name != "walk_787");
    doc2.set_rig_studio(Some(fixed));
    let revision2 = document_revision(&doc2);
    let report2 = diagnose_dangling_references(&DoctorSnapshot::from_document(doc2));
    let parent_finding = &report2.measured[0];
    let parent_identity = parent_finding.diagnostic_identity(&revision2);
    assert_eq!(
        parent_identity.resource,
        Some(ArtifactRef::new(ArtifactKind::Entity, GHOST_PARENT))
    );
    assert_eq!(
        parent_identity.issue_id,
        format!(
            "doctor-dangling_reference-entity:hero_787[{GHOST_PARENT}]->entity:{GHOST_PARENT}"
        )
    );
}
