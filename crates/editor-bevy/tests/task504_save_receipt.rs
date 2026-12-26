//! TASK-504 (R12-A): save confirmation over the PERSISTED revision.
//!
//! The deferred `save_scene` write captures `(scene_id, revision)`
//! with its snapshot, then confirms against the focus as it is when
//! the write lands (`scene_session::confirm_focus_saved`):
//!
//! - still that revision → name stamped, dirty cleared (`Current`);
//! - same scene edited during the write → name stamped, dirty
//!   PRESERVED (`Advanced`): the draft must not read as saved;
//! - user switched to another scene during the write → that focus
//!   is untouched — no rename, no dirty clear (`OtherScene`).
//!
//! Registry-side baseline scoping (destination-only update, other
//! entries intact) is pinned by the `scenes.rs` unit tests
//! (`task504_*`); this file pins the focus half on the real session.

#[path = "support/mod.rs"]
mod support;

use std::sync::{Arc, Mutex, MutexGuard};

use editor_bevy::document::{Entity, LocalId, SceneDocument};
use editor_bevy::scene_session::{
    active_scene_observation, active_scene_dirty, confirm_focus_saved, replace_active_doc,
    snapshot_active_doc, FocusSaveConfirmation,
};
use editor_bevy::StableId;
use editor_model::EditorSessionPort;

type SessionArc = Arc<Mutex<dyn EditorSessionPort>>;

// The composition root is process-global: serialize these tests.
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|p| p.into_inner())
}

fn fresh_session_arc() -> SessionArc {
    let session = support::FakeSessionWithDefaults(support::FakeSession::new());
    Arc::new(Mutex::new(session))
}

fn install(arc: &SessionArc) {
    editor_model::ports::install_composition_root(
        editor_model::ports::CompositionRoot::new().with_editor_session(Arc::clone(arc)),
    );
}

fn doc(scene_id: &str, prefix: &str, n: usize) -> SceneDocument {
    let mut entities = Vec::with_capacity(n);
    for i in 0..n {
        entities.push(Entity {
            id: StableId::new(format!("{prefix}-{i}")),
            local_id: LocalId::new(format!("{prefix}-{i}")),
            name: format!("E{i}"),
            parent: None,
            components: vec![],
            extension_data: Default::default(),
        });
    }
    SceneDocument {
        version: "0.1".to_string(),
        scene_id: scene_id.to_string(),
        name: "WorkingTitle".to_string(),
        entities,
        instances: Default::default(),
        extension_data: Default::default(),
    }
}

/// `(scene_id, revision)` exactly as `save_scene` captures them from
/// the coherent observation token.
fn capture_identity() -> (String, u64) {
    let obs = active_scene_observation();
    let doc = obs.doc.expect("focused doc");
    let revision: u64 = obs
        .revision_token
        .split(':')
        .next()
        .and_then(|r| r.parse().ok())
        .expect("revision token");
    (doc.scene_id, revision)
}

#[test]
fn current_revision_confirms_and_clears_dirty() {
    let _serial = serial();
    let arc = fresh_session_arc();
    install(&arc);
    replace_active_doc(doc("scene-a", "a", 0)).expect("install A");
    // A live-focus replace (edit) marks dirty and advances revision;
    // the snapshot identity is captured from THAT revision.
    replace_active_doc(doc("scene-a", "a", 1)).expect("edit A");
    assert!(active_scene_dirty(), "edited draft is dirty before save");
    let (scene_id, revision) = capture_identity();

    let confirmation =
        confirm_focus_saved(&scene_id, revision, "SavedName504").expect("confirm");
    assert_eq!(
        confirmation,
        FocusSaveConfirmation::Current { revision },
        "unchanged revision confirms as Current"
    );
    assert!(!active_scene_dirty(), "persisted revision reads clean");
    assert_eq!(
        snapshot_active_doc().expect("doc").name,
        "SavedName504",
        "save name stamped into the focused doc (TASK-138)"
    );
}

#[test]
fn edit_during_write_stays_dirty_as_advanced() {
    let _serial = serial();
    let arc = fresh_session_arc();
    install(&arc);
    replace_active_doc(doc("scene-a", "a", 1)).expect("install A");
    let (scene_id, persisted_revision) = capture_identity();

    // Edit during the deferred write: same scene id, newer revision.
    replace_active_doc(doc("scene-a", "a", 2)).expect("edit during write");
    let (_, newer) = capture_identity();
    assert!(newer > persisted_revision, "edit advanced the revision");

    let confirmation =
        confirm_focus_saved(&scene_id, persisted_revision, "SavedName504").expect("confirm");
    assert_eq!(
        confirmation,
        FocusSaveConfirmation::Advanced {
            current_revision: newer
        },
        "stale persisted revision vs advanced draft"
    );
    assert!(
        active_scene_dirty(),
        "draft ahead of the persisted snapshot must stay dirty"
    );
    let focused = snapshot_active_doc().expect("doc");
    assert_eq!(focused.name, "SavedName504", "identity name still stamped");
    assert_eq!(focused.entities.len(), 2, "post-snapshot edit intact");
}

#[test]
fn switch_during_write_leaves_new_focus_untouched() {
    let _serial = serial();
    let arc = fresh_session_arc();
    install(&arc);
    replace_active_doc(doc("scene-a", "a", 1)).expect("install A");
    let (scene_id_a, revision_a) = capture_identity();

    // User switches to scene B while A's write is in flight; B is
    // dirty with its own working title.
    replace_active_doc(doc("scene-b", "b", 1)).expect("switch to B");
    assert!(active_scene_dirty(), "B focused dirty");
    let (_, revision_b) = capture_identity();

    let confirmation =
        confirm_focus_saved(&scene_id_a, revision_a, "SavedName504").expect("confirm");
    match &confirmation {
        FocusSaveConfirmation::OtherScene {
            current_scene_id,
            current_revision,
        } => {
            assert_eq!(current_scene_id, "scene-b");
            assert_eq!(*current_revision, revision_b);
        }
        other => panic!("expected OtherScene, got {other:?}"),
    }
    assert!(active_scene_dirty(), "B must not be marked saved by A's write");
    let focused = snapshot_active_doc().expect("doc");
    assert_eq!(focused.scene_id, "scene-b");
    assert_eq!(
        focused.name, "WorkingTitle",
        "B must not be renamed by A's save landing"
    );
}
