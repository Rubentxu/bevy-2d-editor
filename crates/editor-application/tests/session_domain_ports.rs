//! TASK-401 — asset/logic/runtime/pending mutations go through the domain
//! session ports (the inherent `EditorSession::*_mut` delegations are
//! retired), and sessions stay isolated from each other per domain.

use std::sync::Arc;

use editor_application::{EditorSession, InMemoryProjectStore};
use editor_model::ids::DocumentPath;
use editor_model::time::FakeClock;
use editor_model::{
    AssetSessionPort, LogicSessionPort, PendingChangeSet, PendingChangeSetsSessionPort,
    RuntimeDelta, RuntimeSessionPort, SceneSessionPort,
};

fn fresh_session() -> EditorSession {
    EditorSession::new(
        Arc::new(InMemoryProjectStore::default()),
        Arc::new(FakeClock::new()),
    )
}

fn proposal(id: &str, rationale: &str) -> PendingChangeSet {
    PendingChangeSet {
        id: id.to_string(),
        origin: editor_model::transaction::ChangeOrigin::Human,
        actor: editor_model::Principal::User,
        rationale: rationale.to_string(),
        ops: Vec::new(),
        submitted_at_ms: 1,
        base_revision: None,
        selection: None,
    }
}

// ─── Asset domain ────────────────────────────────────────────────────────────

#[test]
fn asset_port_create_on_write_and_focus_mut() {
    let mut session = fresh_session();
    let path = DocumentPath::new("asset-a.json");

    assert!(session.asset_state(&path).is_none());
    session.asset_state_mut(&path).catalog_warnings.clear();
    assert!(session.asset_state(&path).is_some());

    // focused_asset_mut is None until a focus is established via the port.
    assert!(session.focused_asset_mut().is_none());
    AssetSessionPort::focus_asset_at(&mut session, &path, editor_model::AssetFocus::Empty);
    assert!(matches!(
        session.focused_asset_mut(),
        Some(editor_model::AssetFocus::Empty)
    ));

    // asset_focus_mut writes the per-path slot.
    *session.asset_focus_mut(&path) = editor_model::AssetFocus::Empty;
    assert_eq!(
        session.asset_state(&path).expect("entry exists").focus,
        editor_model::AssetFocus::Empty
    );
}

#[test]
fn asset_port_isolates_sessions() {
    let mut s1 = fresh_session();
    let mut s2 = fresh_session();
    let path = DocumentPath::new("asset-a.json");

    AssetSessionPort::focus_asset_at(&mut s1, &path, editor_model::AssetFocus::Empty);
    assert!(s1.focused_asset_mut().is_some());
    assert!(s2.focused_asset_mut().is_none());
    assert!(s2.asset_state(&path).is_none());
}

// ─── Logic domain ────────────────────────────────────────────────────────────

#[test]
fn logic_port_isolates_paths_and_sessions() {
    let mut s1 = fresh_session();
    let s2 = fresh_session();
    let a = DocumentPath::new("graph-a.json");
    let b = DocumentPath::new("graph-b.json");

    s1.logic_state_mut(&a).builtin_seeded = true;
    assert!(s1.logic_state(&a).expect("created").builtin_seeded);
    assert!(s1.logic_state(&b).is_none());
    assert!(s2.logic_state(&a).is_none());
}

// ─── Runtime domain ──────────────────────────────────────────────────────────

fn delta(instance: &str) -> RuntimeDelta {
    RuntimeDelta {
        instance_id: instance.to_string(),
        target_local_id: "root".to_string(),
        component_type_id: editor_model::schema::ComponentTypeId::new("editor.Transform2D"),
        field_path: "translation.x".to_string(),
        baseline_value: serde_json::json!(0.0),
        runtime_value: serde_json::json!(1.0),
        captured_at_ms: 1,
        apply_back_eligible: true,
    }
}

#[test]
fn runtime_port_mutations_and_session_isolation() {
    let mut s1 = fresh_session();
    let s2 = fresh_session();

    s1.source_files_mut()
        .files
        .insert("a.rs".to_string(), "fn a() {}".to_string());
    s1.preview_inspector_mut().metrics = serde_json::json!({ "fps": 60 });
    s1.push_runtime_delta(delta("player"));

    assert_eq!(s1.source_files().files.len(), 1);
    assert_eq!(s1.preview_inspector().metrics["fps"], 60);
    assert_eq!(s1.runtime_delta_buffer().len(), 1);

    // The other session observes none of it.
    assert!(s2.source_files().files.is_empty());
    assert!(s2.runtime_delta_buffer().is_empty());
    assert_ne!(s2.preview_inspector().metrics["fps"], 60);
}

// ─── Pending ChangeSets (session-wide) ───────────────────────────────────────

#[test]
fn pending_port_insert_read_take_and_isolation() {
    let mut s1 = fresh_session();
    let s2 = fresh_session();

    assert!(
        s1.insert_pending_change_set("cs1".into(), proposal("cs1", "first"))
            .is_none()
    );
    assert_eq!(
        s1.pending_change_set("cs1").expect("queued").rationale,
        "first"
    );

    // Re-inserting the same key returns the replaced proposal.
    let replaced = s1
        .insert_pending_change_set("cs1".into(), proposal("cs1", "second"))
        .expect("previous proposal returned");
    assert_eq!(replaced.rationale, "first");
    assert_eq!(
        s1.pending_change_set("cs1").expect("queued").rationale,
        "second"
    );

    // Sessions never share the book.
    assert!(s2.pending_change_set("cs1").is_none());

    let taken = s1.take_pending_change_set("cs1").expect("taken");
    assert_eq!(taken.rationale, "second");
    assert!(s1.pending_change_set("cs1").is_none());
    assert!(s1.take_pending_change_set("cs1").is_none());
}

// ─── SceneFocus invariants through the scene port (TASK-405) ─────────────────

#[test]
fn scene_focus_apply_recorded_isolates_sessions_and_stays_coherent_on_failure() {
    use editor_model::command::{Command, CommandEnvelope, CommandMetadata};
    use editor_model::transaction::ChangeOrigin;

    let mut s1 = fresh_session();
    let mut s2 = fresh_session();
    let path = DocumentPath::new("scene-a.json");

    let mut doc = editor_model::SceneDocument::default();
    doc.scene_id = "scene-a.json".to_string();
    let mut focus = editor_model::SceneFocus::default();
    focus.focus(doc);
    SceneSessionPort::focus_scene_at(&mut s1, &path, focus);

    let envelope = CommandEnvelope {
        command: Command::Noop {},
        metadata: CommandMetadata::now(editor_model::Principal::User),
    };

    // Success through the port: dirty set, revision moves once, log grows.
    let focused = SceneSessionPort::focused_scene_mut(&mut s1).expect("s1 focused");
    let rev_before = focused.revision();
    focused
        .apply_recorded(
            &envelope,
            ChangeOrigin::Human,
            editor_model::Principal::User,
            None,
            |d| {
                d.name = "scene-a-edited".to_string();
                Ok(Command::Noop {})
            },
        )
        .expect("recorded apply succeeds");
    assert_eq!(focused.dirty(), Some(true));
    assert_eq!(focused.revision(), rev_before + 1);
    assert_eq!(focused.log().expect("log present").get_log_size(), 1);

    // Failure through the port: log/dirty/revision left coherent.
    let err = focused
        .apply_recorded(
            &envelope,
            ChangeOrigin::Human,
            editor_model::Principal::User,
            None,
            |_d| Err("kernel boom".to_string()),
        )
        .unwrap_err();
    assert!(matches!(
        err,
        editor_model::SceneFocusError::RecordedApply(ref m) if m == "kernel boom"
    ));
    assert_eq!(focused.dirty(), Some(true));
    assert_eq!(focused.revision(), rev_before + 1);
    assert_eq!(focused.log().expect("log present").get_log_size(), 1);
    drop(focused);

    // s2 never observed the focus or the mutation.
    assert!(SceneSessionPort::focused_scene(&s2).is_none());
    assert!(s2.scene_state(&path).is_none());
}
