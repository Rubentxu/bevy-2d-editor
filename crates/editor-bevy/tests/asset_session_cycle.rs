//! TASK-13 — asset/undo session-state cycle (AC1–AC3).
//!
//! Characterization gap this file pins down:
//! - H2.4 already removed the five asset thread_locals: doc+log live in
//!   `EditorSession.active_asset` (`AssetFocus`), catalog/cache/warnings in
//!   `asset_states[path]`. These tests prove the migrated accessors read
//!   that session owner (AC2), including a source scan for live
//!   `thread_local!` declarations in the asset modules.
//! - AC1 cycle: edit A -> undo -> save -> open B -> close -> reopen A
//!   keeps the saved (undone) state and a clean log.
//! - AC3: closing a clean asset leaves no dirty flag and no catalog
//!   warnings; a FAILED dispatch must not drop the focused doc/log
//!   (pre-fix `dispatch_asset_command_via_kernel` returned via `?`
//!   after taking the focus out, silently losing doc, history and
//!   dirty state — the scene path in `dispatch_command_via_kernel`
//!   already guards against exactly this).
//!
//! `open_scene_asset` / `save_scene_asset` are wasm32-only (OPFS), so on
//! native the test mirrors their session transitions exactly: focus =
//! `Focused { doc, log: new }`; save = serialize doc, `log.clear()`,
//! insert into the body cache. Everything else (dispatch, undo, log
//! state, close) goes through the real `editor_bevy` entry points.

#[path = "support/mod.rs"]
mod support;

use editor_bevy::asset_command::AssetCommand;
use editor_bevy::asset_state::{
    get_asset_catalog_warnings, with_asset_body_cache, with_asset_doc, with_asset_log,
    with_asset_log_mut,
};
use editor_bevy::scene_asset::{SceneAssetDocument, SceneAssetRole};
use std::sync::{Arc, Mutex};

fn fresh_session() {
    let session: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
        Arc::new(Mutex::new(support::FakeSessionWithDefaults::default()));
    editor_model::ports::install_composition_root(editor_model::ports::CompositionRoot::new().with_editor_session(session));
}

fn doc(asset_id: &str, path: &str) -> SceneAssetDocument {
    SceneAssetDocument {
        layers: vec![],
        asset_id: asset_id.to_string(),
        logical_path: path.to_string(),
        role: SceneAssetRole::Actor,
        version: 1,
        entities: vec![],
        relationships: vec![],
        exposed_properties: vec![],
        metadata: Default::default(),
        extension_data: Default::default(),
    }
}

/// Mirror of `open_scene_asset`'s session transition (wasm32-only fn).
fn focus(d: SceneAssetDocument) {
    let _ = editor_model::ports::with_session_mut(|s| {
        *s.active_asset_mut() = editor_model::AssetFocus::Focused {
            doc: d,
            log: editor_model::AssetOperationLog::new(),
        };
    });
}

fn entity_names() -> Option<Vec<String>> {
    with_asset_doc(|d| d.map(|doc| doc.entities.iter().map(|e| e.name.clone()).collect()))
}

fn log_state() -> serde_json::Value {
    serde_json::from_str(&editor_bevy::get_asset_log_state()).unwrap()
}

/// Mirror of `save_scene_asset` steps 4–5 on native: clear the log
/// (dirty) and sync the body cache. Returns the persisted body bytes.
fn save_like_production() -> String {
    let doc_json = with_asset_doc(|d| serde_json::to_string(d.expect("asset open")).unwrap());
    with_asset_log_mut(|log| log.clear());
    let parsed: SceneAssetDocument = serde_json::from_str(&doc_json).unwrap();
    let path = parsed.logical_path.clone();
    editor_bevy::asset_state::with_asset_body_cache_mut(|cache| {
        cache.insert(path, parsed);
    });
    doc_json
}

fn cmd_add(local_id: &str, name: &str) -> String {
    serde_json::json!({
        "type": "AddEntity",
        "local_id": local_id,
        "name": name,
        "local_path": format!("./{local_id}"),
        "components": [],
    })
    .to_string()
}

#[test]
fn edit_undo_save_open_other_close_reopen_keeps_saved_state_and_clean_log() {
    fresh_session();
    focus(doc("asset-a", "a.asset.json"));

    // Edit A through the real dispatch path.
    editor_bevy::dispatch_asset_command(&cmd_add("e1", "Hero"))
        .expect("dispatch AddEntity on focused A");
    assert_eq!(entity_names(), Some(vec!["Hero".to_string()]));
    let st = log_state();
    assert_eq!(st["size"], 1);
    assert_eq!(
        st["dirty"], true,
        "edit must mark the asset log dirty: {st}"
    );
    assert_eq!(st["can_undo"], true);

    // Undo A through the real undo entry point.
    editor_bevy::undo_asset().expect("undo_asset after edit");
    assert_eq!(entity_names(), Some(vec![]));
    let st = log_state();
    assert_eq!(st["can_redo"], true);

    // Save A (undone state is what persists); log must go clean.
    let saved_a = save_like_production();
    let st = log_state();
    assert_eq!(st["size"], 0, "save clears the log: {st}");
    assert_eq!(st["dirty"], false, "save clears dirty: {st}");

    // Open B: focus, doc and history must be B's, with no A leakage.
    focus(doc("asset-b", "b.asset.json"));
    editor_bevy::dispatch_asset_command(&cmd_add("b1", "Sidekick"))
        .expect("dispatch AddEntity on focused B");
    assert_eq!(entity_names(), Some(vec!["Sidekick".to_string()]));
    with_asset_doc(|d| {
        assert_eq!(d.expect("B focused").asset_id, "asset-b");
    });

    // Close B: no dirty residue, no catalog warnings (AC3).
    editor_bevy::close_scene_asset();
    assert_eq!(entity_names(), None, "close drops the focused doc");
    let st = log_state();
    assert_eq!(st["size"], 0);
    assert_eq!(st["dirty"], false);
    assert!(
        get_asset_catalog_warnings().is_empty(),
        "clean close must not produce catalog warnings"
    );

    // Reopen A from the saved bytes: undone state, clean empty log.
    let reopened: SceneAssetDocument = serde_json::from_str(&saved_a).unwrap();
    focus(reopened);
    assert_eq!(
        entity_names(),
        Some(vec![]),
        "reopened A must show the saved (undone) state, not the pre-undo edit"
    );
    let st = log_state();
    assert_eq!(st["size"], 0);
    assert_eq!(st["dirty"], false);
    assert_eq!(st["can_undo"], false);
    assert_eq!(st["can_redo"], false);

    // Body cache (session-owned) holds the saved A body under its path.
    with_asset_body_cache(|cache| {
        let hit = cache.get("a.asset.json").expect("saved A in body cache");
        assert_eq!(hit.asset_id, "asset-a");
        assert!(hit.entities.is_empty());
    });
}

#[test]
fn failed_dispatch_preserves_focused_doc_log_and_dirty() {
    fresh_session();
    focus(doc("asset-a", "a.asset.json"));
    editor_bevy::dispatch_asset_command(&cmd_add("e1", "Hero"))
        .expect("dispatch AddEntity on focused A");
    assert_eq!(log_state()["dirty"], true);

    // A command the kernel must reject (entity does not exist). Go
    // through the kernel inner directly: the `JsValue`-returning wasm
    // wrapper panics on non-wasm32 when it constructs the error value,
    // while the inner is the exact code path the wrapper delegates to.
    let err = editor_bevy::dispatch_asset_command_via_kernel(AssetCommand::RemoveEntity {
        local_id: "ghost".to_string(),
    });
    assert!(err.is_err(), "removing a missing entity must fail: {err:?}");

    // The rejected command must not lose the open doc, history or dirty bit.
    assert_eq!(
        entity_names(),
        Some(vec!["Hero".to_string()]),
        "failed dispatch must keep the focused document"
    );
    let st = log_state();
    assert_eq!(st["size"], 1, "failed dispatch must keep the log: {st}");
    assert_eq!(st["dirty"], true, "failed dispatch must keep dirty: {st}");
    with_asset_log(|log| assert!(log.can_undo()));

    // And undo still works on the preserved history.
    editor_bevy::undo_asset().expect("undo after failed dispatch");
    assert_eq!(entity_names(), Some(vec![]));
}

#[test]
fn asset_modules_declare_no_thread_local_state() {
    // AC2 source guard: the asset modules must not declare thread_local
    // state again. Comments mentioning the removed globals are fine;
    // a `thread_local!` macro invocation is not. (Same style as
    // tunable_baselines_unified.rs.)
    for rel in [
        "src/asset_state.rs",
        "src/asset_command.rs",
        "../editor-model/src/asset_focus.rs",
        "../editor-model/src/asset_operation_log.rs",
    ] {
        let path = format!("{}/{rel}", env!("CARGO_MANIFEST_DIR"));
        let src = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
        assert!(
            !src.contains("thread_local!"),
            "{rel} must not declare thread_local state (TASK-13 AC2)"
        );
    }
}

#[test]
fn accessors_read_the_registered_session_owner() {
    // AC2 behavior: with no registration on this thread's ... the port
    // cell is per-thread; register a fresh session, focus A, and prove
    // every migrated accessor observes that owner's state — then swap
    // the owner and prove the old state is gone (no hidden global).
    fresh_session();
    focus(doc("asset-a", "a.asset.json"));
    editor_bevy::dispatch_asset_command(&cmd_add("e1", "Hero")).unwrap();
    assert_eq!(entity_names(), Some(vec!["Hero".to_string()]));

    fresh_session();
    assert_eq!(
        entity_names(),
        None,
        "a fresh session owner must not see the previous owner's asset (no thread_local global)"
    );
    assert_eq!(log_state()["size"], 0);
}
