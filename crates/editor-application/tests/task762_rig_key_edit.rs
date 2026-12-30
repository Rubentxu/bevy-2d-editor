//! TASK-762 AC2/AC3 at the service + document-log boundary.
//!
//! The operation behind `rig.edit_clip_rotation_key` edits
//! chest key 3 to 0.37 rad by identity (clip, bone, index —
//! never the scrub cursor): the persisted document clip takes
//! the value, neighbours stay byte-identical, and undo/redo
//! through the processor inverse round-trip exactly that key.
//! A stale revision (expired reference after a concurrent
//! clip change) and an invalid index both fail typed and
//! mutate nothing, so the next clip is never written.

use editor_application::RigService;
use editor_model::Principal;
use editor_model::SceneDocument;
use editor_model::command::Command;
use editor_model::ids::StableId;
use editor_model::rig_contract::{RigContractError, RigOp, current_rig_revision};

fn empty_doc() -> SceneDocument {
    SceneDocument {
        scene_id: "task762-rig-key-edit".to_string(),
        name: "Task762 Rig Key Edit".to_string(),
        ..SceneDocument::default()
    }
}

/// Commit an outcome through the production processor and
/// return its inverse (the undo command).
fn commit(doc: &mut SceneDocument, outcome: editor_model::rig_contract::RigOutcome) -> Command {
    editor_bevy::processor::apply(doc, &outcome.envelope.command)
        .expect("service envelope applies through the processor")
}

fn rev(doc: &SceneDocument) -> String {
    current_rig_revision(doc).expect("rig present")
}

fn chest_values(doc: &SceneDocument, clip_name: &str) -> Vec<f32> {
    let state = doc.rig_studio().expect("rig present");
    let clip = state
        .clips
        .iter()
        .find(|c| c.name == clip_name)
        .unwrap_or_else(|| panic!("clip {clip_name}"));
    let track = clip
        .tracks
        .iter()
        .find(|t| t.bone.as_str() == "chest")
        .expect("chest track");
    track.rotation.iter().map(|k| k.rotation_rad).collect()
}

fn setup() -> (RigService, SceneDocument) {
    let service = RigService::new(Principal::Agent("task762".to_string()));
    let mut doc = empty_doc();
    let created = service
        .apply_op(
            &doc,
            Some(""),
            &RigOp::CreateFromTemplateSlug {
                slug: "biped".to_string(),
                size: 180.0,
                seed: 42,
            },
        )
        .expect("create biped");
    commit(&mut doc, created);
    let walked = service
        .apply_op(
            &doc,
            Some(&rev(&doc)),
            &RigOp::GenerateWalkClip {
                clip_name: "walk".to_string(),
            },
        )
        .expect("bake walk");
    commit(&mut doc, walked);
    (service, doc)
}

fn edit_chest_key3(service: &RigService, doc: &SceneDocument, expected: &str, value: f32) -> editor_model::rig_contract::RigOutcome {
    service
        .apply_op(
            doc,
            Some(expected),
            &RigOp::EditClipRotationKey {
                clip_name: "walk".to_string(),
                bone: StableId::new("chest"),
                key_index: 3,
                rotation_rad: value,
            },
        )
        .expect("edit chest key 3")
}

#[test]
fn ac2_key3_edit_persists_and_undo_redo_are_bounded_to_it() {
    let (service, mut doc) = setup();
    let before = chest_values(&doc, "walk");
    assert!(before.len() > 4, "chest lane needs keys past 3: {before:?}");

    let outcome = edit_chest_key3(&service, &doc, &rev(&doc), 0.37);
    let undo = commit(&mut doc, outcome);

    let after = chest_values(&doc, "walk");
    assert_eq!(after.len(), before.len(), "key count unchanged");
    for (i, (b, a)) in before.iter().zip(&after).enumerate() {
        if i == 3 {
            assert!((a - 0.37).abs() < 1e-6, "persisted clip key 3 = 0.37 rad");
        } else {
            assert_eq!(a, b, "neighbour key {i} untouched by the edit");
        }
    }

    // Undo rides the processor inverse: key 3 returns to its
    // authored value and nothing else moves.
    let redo = editor_bevy::processor::apply(&mut doc, &undo).expect("undo applies");
    assert_eq!(
        chest_values(&doc, "walk"),
        before,
        "undo restored the whole chest lane"
    );

    // Redo re-applies exactly the inverse-of-undo envelope.
    editor_bevy::processor::apply(&mut doc, &redo).expect("redo applies");
    let redone = chest_values(&doc, "walk");
    for (i, (b, a)) in before.iter().zip(&redone).enumerate() {
        if i == 3 {
            assert!((a - 0.37).abs() < 1e-6, "redo restored 0.37 at key 3");
        } else {
            assert_eq!(a, b, "neighbour key {i} untouched by redo");
        }
    }
}

#[test]
fn ac3_stale_revision_expired_reference_writes_nothing() {
    let (service, mut doc) = setup();
    let stale_rev = rev(&doc);

    // Concurrent consumer: bake a second clip (active switches
    // to it) under a fresh revision.
    let walked_b = service
        .apply_op(
            &doc,
            Some(&rev(&doc)),
            &RigOp::GenerateWalkClip {
                clip_name: "walk_b".to_string(),
            },
        )
        .expect("bake walk_b");
    commit(&mut doc, walked_b);
    assert_ne!(rev(&doc), stale_rev, "clip switch moved the revision");
    let snapshot = doc.rig_studio().expect("rig after clip switch");
    let walk_b_before = chest_values(&doc, "walk_b");

    // The expired reference (captured revision + walk/chest/3)
    // replays: typed revision_conflict, nothing written — in
    // particular not into the now-active next clip.
    let err = service
        .apply_op(
            &doc,
            Some(&stale_rev),
            &RigOp::EditClipRotationKey {
                clip_name: "walk".to_string(),
                bone: StableId::new("chest"),
                key_index: 3,
                rotation_rad: 0.37,
            },
        )
        .expect_err("stale revision must conflict");
    assert!(
        matches!(err, RigContractError::RevisionConflict { .. }),
        "typed conflict, got {err:?}"
    );
    assert_eq!(err.code().as_str(), "revision_conflict");
    assert_eq!(
        doc.rig_studio(),
        Some(snapshot),
        "expired reference mutated nothing"
    );
    assert_eq!(
        chest_values(&doc, "walk_b"),
        walk_b_before,
        "next clip chest lane untouched"
    );
}

#[test]
fn ac3_invalid_index_through_service_writes_nothing() {
    let (service, doc) = setup();
    let snapshot = doc.rig_studio().expect("rig present");
    let err = service
        .apply_op(
            &doc,
            Some(&rev(&doc)),
            &RigOp::EditClipRotationKey {
                clip_name: "walk".to_string(),
                bone: StableId::new("chest"),
                key_index: 999,
                rotation_rad: 0.37,
            },
        )
        .expect_err("index 999 must fail");
    assert_eq!(err.code().as_str(), "invalid_input");
    assert_eq!(
        doc.rig_studio(),
        Some(snapshot),
        "invalid index mutated nothing"
    );
}
