//! Characterization tests for `scene_session` — they document the
//! contract that the four invariants (active document, operation log,
//! dirty flag, registry) move together. The tests are written before
//! any refactor so they lock down the current behaviour.

#[path = "support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use editor_bevy::StableId;
use editor_bevy::document::SceneDocument;
use editor_bevy::scene_session::{
    SceneSessionError, apply_command, clear_active_doc, clear_dirty, is_dirty,
    log_state_snapshot, mark_dirty, redo, replace_active_doc, replace_with_empty,
    scene_revision_token, snapshot_active_doc, swap_scene, undo, with_active_doc,
    with_active_doc_mut, with_log,
};
use editor_model::EditorSessionPort;
use editor_model::command::{Command, CommandEnvelope, CommandMetadata};

fn fresh_session() {
    let session = support::FakeSessionWithDefaults(support::FakeSession::new());
    let arc: Arc<Mutex<dyn EditorSessionPort>> = Arc::new(Mutex::new(session));
    editor_model::ports::install_composition_root(editor_model::ports::CompositionRoot::new().with_editor_session(arc));
}

fn empty_doc(id: &str, name: &str) -> SceneDocument {
    SceneDocument {
        version: "0.1".to_string(),
        scene_id: id.to_string(),
        name: name.to_string(),
        entities: Vec::new(),
        instances: BTreeMap::new(),
        extension_data: BTreeMap::new(),
    }
}

fn load_default_scene() {
    replace_active_doc(empty_doc("scene-1", "Default")).expect("session installed");
    clear_dirty();
}

#[test]
fn replace_active_doc_marks_scene_dirty() {
    fresh_session();
    load_default_scene();
    clear_dirty();
    assert!(!is_dirty());
    replace_active_doc(empty_doc("scene-2", "Other")).expect("session installed");
    assert!(is_dirty(), "replace_active_doc must mark the scene dirty");
}

#[test]
fn apply_command_records_inverse_and_marks_dirty() {
    fresh_session();
    load_default_scene();
    clear_dirty();

    let envelope = CommandEnvelope {
        command: Command::CreateEntity {
            id: StableId::new("ent-1"),
            name: "Alpha".to_string(),

            components: vec![],
        },
        metadata: CommandMetadata::now(editor_model::Principal::User),
    };

    let snap_before = snapshot_active_doc().expect("doc loaded");
    let size_before = log_state_snapshot().size;
    let result = apply_command(&envelope).expect("apply must succeed");
    assert_eq!(result.snapshot.entities.len(), 1);
    assert_eq!(result.snapshot.entities[0].id.as_str(), "ent-1");

    // The previous snapshot must NOT yet contain the new entity —
    // confirms that the closure ran with the mut borrow and we did
    // not commit the change after taking the snapshot.
    assert_eq!(snap_before.entities.len(), 0);
    assert_eq!(log_state_snapshot().size, size_before + 1);
    assert!(is_dirty());
}

#[test]
fn undo_restores_previous_state() {
    fresh_session();
    load_default_scene();

    let envelope = CommandEnvelope {
        command: Command::CreateEntity {
            id: StableId::new("ent-1"),
            name: "Alpha".to_string(),

            components: vec![],
        },
        metadata: CommandMetadata::now(editor_model::Principal::User),
    };
    apply_command(&envelope).expect("apply");

    let snap_after = snapshot_active_doc().expect("doc");
    assert_eq!(snap_after.entities.len(), 1);

    let undone = undo().expect("undo");
    assert_eq!(undone.entities.len(), 0);
    // log cursor moves back, can_redo is true
    let state = log_state_snapshot();
    assert!(!state.can_undo);
    assert!(state.can_redo);
}

#[test]
fn redo_replays_command() {
    fresh_session();
    load_default_scene();
    let envelope = CommandEnvelope {
        command: Command::CreateEntity {
            id: StableId::new("ent-1"),
            name: "Alpha".to_string(),

            components: vec![],
        },
        metadata: CommandMetadata::now(editor_model::Principal::User),
    };
    apply_command(&envelope).expect("apply");
    undo().expect("undo");

    let replayed = redo().expect("redo");
    assert_eq!(replayed.entities.len(), 1);
    let state = log_state_snapshot();
    assert!(state.can_undo);
    assert!(!state.can_redo);
}

#[test]
fn undo_without_active_doc_returns_none() {
    fresh_session();
    clear_active_doc();
    let state = log_state_snapshot();
    assert_eq!(state.size, 0);
    assert!(!state.can_undo);
    assert!(!state.can_redo);
    assert!(undo().is_none());
}

#[test]
fn swap_scene_moves_active_doc_between_scenes() {
    fresh_session();
    load_default_scene();
    let first = with_active_doc(|d| d.scene_id.clone()).expect("doc");
    assert_eq!(first, "scene-1");

    // Pre-populate the registry with scene-2 so the swap has a target.
    // swap_scene moves scene-1 into the registry, then loads scene-2.
    let mut doc2 = empty_doc("scene-2", "Other");
    doc2.entities.push(editor_bevy::document::Entity {
        id: editor_bevy::StableId::new("ent-other"),
        local_id: editor_bevy::document::LocalId::new("ent-other"),
        name: "Other".to_string(),
        parent: None,
        components: vec![],
        extension_data: BTreeMap::new(),
    });
    {
        use editor_bevy::scene_state::with_registry_mut;
        with_registry_mut(|r| {
            r.store_to(
                "scene-2",
                doc2.clone(),
                editor_model::operation_log::OperationLog::new_const(),
            );
        });
    }

    // Move scene-1 to the registry slot and load scene-2.
    swap_scene("scene-1", "scene-2").expect("session installed");
    let second = with_active_doc(|d| d.scene_id.clone()).expect("doc");
    assert_eq!(second, "scene-2");
    // The dirty flag must be set after a swap so the next frame rebuilds.
    assert!(is_dirty());
}

#[test]
fn replace_with_empty_clears_log_and_marks_dirty() {
    fresh_session();
    load_default_scene();
    let envelope = CommandEnvelope {
        command: Command::CreateEntity {
            id: StableId::new("ent-1"),
            name: "Alpha".to_string(),

            components: vec![],
        },
        metadata: CommandMetadata::now(editor_model::Principal::User),
    };
    apply_command(&envelope).expect("apply");
    assert_eq!(log_state_snapshot().size, 1);

    replace_with_empty("scene-1").expect("session installed");
    let state = log_state_snapshot();
    assert_eq!(state.size, 0);
    assert!(is_dirty());
}

#[test]
fn mark_dirty_and_clear_dirty_round_trip() {
    fresh_session();
    load_default_scene();
    clear_dirty();
    assert!(!is_dirty());
    mark_dirty();
    assert!(is_dirty());
    clear_dirty();
    assert!(!is_dirty());
}

fn insert_ent1_manually() {
    with_active_doc_mut(|doc| {
        doc.entities.push(editor_bevy::document::Entity {
            id: editor_bevy::StableId::new("ent-1"),
            local_id: editor_bevy::document::LocalId::new("ent-1"),
            name: "Alpha".to_string(),
            parent: None,
            components: vec![],
            extension_data: BTreeMap::new(),
        });
    })
    .expect("doc mut");
}

fn create_ent1_envelope() -> CommandEnvelope {
    CommandEnvelope {
        command: Command::CreateEntity {
            id: StableId::new("ent-1"),
            name: "Alpha".to_string(),
            components: vec![],
        },
        metadata: CommandMetadata::now(editor_model::Principal::User),
    }
}

/// TASK-48 (A01): when the applier (`ProcessorApply`) fails during undo,
/// the taken `SceneFocus` must be restored into the session. Before the
/// fix `undo()` escaped via `.ok()?` and the editor lost the active scene.
#[test]
fn undo_applier_failure_restores_focus_and_stays_recoverable() {
    fresh_session();
    load_default_scene();
    apply_command(&create_ent1_envelope()).expect("apply");
    assert_eq!(snapshot_active_doc().expect("doc").entities.len(), 1);

    // Force the applier to fail on undo: the recorded inverse is
    // DeleteEntity(ent-1), but the entity is removed directly from the
    // document, bypassing the log, so the processor validation fails.
    with_active_doc_mut(|doc| doc.entities.clear()).expect("doc mut");
    assert!(
        undo().is_none(),
        "undo must report failure when the applier fails"
    );

    // Focus, document, and history must survive the failed undo.
    let snap = snapshot_active_doc().expect("focus must be restored after failed undo");
    assert_eq!(snap.scene_id, "scene-1");
    assert_eq!(snap.entities.len(), 0);
    assert_ne!(scene_revision_token(), "0:");
    let state = log_state_snapshot();
    assert_eq!(state.size, 1);
    assert!(state.can_undo);
    assert!(!state.can_redo);

    // Recoverable: put the entity back and undo/redo work again.
    insert_ent1_manually();
    let undone = undo().expect("undo after repair");
    assert_eq!(undone.entities.len(), 0);
    let redone = redo().expect("redo after repair");
    assert_eq!(redone.entities.len(), 1);
}

/// TASK-48 (A01): same contract for redo. The forward command is
/// re-applied by the applier, so pre-inserting an entity with the same
/// id makes `ProcessorApply` fail with a duplicate-id error.
#[test]
fn redo_applier_failure_restores_focus_and_stays_recoverable() {
    fresh_session();
    load_default_scene();
    apply_command(&create_ent1_envelope()).expect("apply");
    undo().expect("undo");
    assert_eq!(snapshot_active_doc().expect("doc").entities.len(), 0);
    assert!(log_state_snapshot().can_redo);

    // Force the applier to fail on redo: CreateEntity(ent-1) duplicates
    // the id of the entity inserted directly into the document.
    insert_ent1_manually();
    assert!(
        redo().is_none(),
        "redo must report failure when the applier fails"
    );

    // Focus, document, and history must survive the failed redo.
    // TASK-264 contract: redo applies before advancing the cursor,
    // so the failure leaves the cursor where it was (-1, redo still
    // available, nothing undone) and applies nothing halfway — the
    // only entity present is the manually inserted duplicate. If
    // the cursor moved on failure, this test goes red here.
    let snap = snapshot_active_doc().expect("focus must be restored after failed redo");
    assert_eq!(snap.scene_id, "scene-1");
    assert_eq!(snap.entities.len(), 1);
    assert_eq!(snap.entities[0].id.as_str(), "ent-1");
    assert_ne!(scene_revision_token(), "0:");
    let state = log_state_snapshot();
    assert_eq!(state.size, 1);
    assert_eq!(
        state.cursor, -1,
        "failed redo must not advance the cursor (TASK-264)"
    );
    assert!(!state.can_undo);
    assert!(state.can_redo);

    // Recoverable: remove the manually inserted duplicate directly;
    // redo then re-applies the forward command from the unmoved
    // cursor. (Under the pre-TASK-264 semantics the cursor had
    // already advanced, so this redo would fail and undo would be
    // the repair path instead.)
    with_active_doc_mut(|doc| doc.entities.clear()).expect("doc mut");
    let redone = redo().expect("redo after repair");
    assert_eq!(redone.entities.len(), 1);
    let state = log_state_snapshot();
    assert!(state.can_undo);
    assert!(!state.can_redo);

    // Undo stays symmetric after the repaired redo.
    let undone = undo().expect("undo after repaired redo");
    assert_eq!(undone.entities.len(), 0);
    let state = log_state_snapshot();
    assert!(!state.can_undo);
    assert!(state.can_redo);
}

/// TASK-337: a write with no composition root installed must
/// fail with a typed error instead of returning `Ok` over a
/// mutation that never reached a session (the old
/// `load_scene_json` behaviour). This test deliberately does
/// NOT call `fresh_session()` — the border container is
/// thread-local and this test thread starts uninstalled.
#[test]
fn replace_active_doc_without_session_fails() {
    let err = replace_active_doc(empty_doc("scene-x", "Nowhere"))
        .expect_err("write without session must fail");
    assert!(
        matches!(err, SceneSessionError::SessionUnavailable),
        "expected SessionUnavailable, got {err:?}"
    );
}

#[test]
fn swap_scene_without_session_fails() {
    let err = swap_scene("scene-a", "scene-b").expect_err("swap without session must fail");
    assert!(
        matches!(err, SceneSessionError::SessionUnavailable),
        "expected SessionUnavailable, got {err:?}"
    );
}

#[test]
fn with_log_borrows_immutably() {
    fresh_session();
    load_default_scene();
    let size = with_log(|log| log.get_log_size());
    assert_eq!(size, Some(0));
}
