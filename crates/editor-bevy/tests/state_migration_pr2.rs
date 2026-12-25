//! v0.91 PR2 (MUST) — `SCENE_ASSET_CATALOG` and `SCENE_ASSET_CATALOG_WARNINGS`
//! thread_locals in editor-bevy are gone; both now read from / write to
//! `EditorSession` via the `EditorSessionPort` trait.

#[path = "support/mod.rs"]
mod support;

use editor_model::{
    AssetSessionPort, EditorSessionPort, LogicSessionPort, RuntimeSessionPort,
    SceneSessionPort,
};
use std::collections::BTreeMap;
use editor_model::scene_asset_catalog::{CatalogWarning, SceneAssetCatalog};
use std::cell::RefCell;
use std::sync::{Arc, Mutex};

// Uses support::FakeSessionWithDefaults as base (provides all 11 fields + impl).
// Only overrides recent_change_sets_for/all_recent_change_sets/push_recent_change_set
// to return empty/nop as required by this test's isolation checks.

struct FakeSession {
    inner: support::FakeSession,
}

impl editor_model::SceneSessionPort for FakeSession {
    fn scene_state_mut(&mut self, path: &editor_model::ids::DocumentPath) -> &mut editor_model::SceneSessionState {
        self.inner.scene_state_mut(path)
    }
    fn scene_state(&self, path: &editor_model::ids::DocumentPath) -> Option<&editor_model::SceneSessionState> {
        self.inner.scene_state(path)
    }
    fn focused_scene_path(&self) -> Option<editor_model::ids::DocumentPath> {
        self.inner.focused_scene_path()
    }
    fn focus_scene_at(&mut self, path: &editor_model::ids::DocumentPath, focus: editor_model::SceneFocus) {
        self.inner.focus_scene_at(path, focus)
    }
    fn unfocus_scene(&mut self) {
        self.inner.unfocus_scene()
    }
    fn recent_change_sets_for(&self, scene_path: &editor_model::ids::DocumentPath) -> Vec<editor_model::ChangeSetSummary> {
        Vec::new()
    }
    fn all_recent_change_sets(&self) -> Vec<editor_model::ChangeSetSummary> {
        Vec::new()
    }
    fn active_document_path(&self) -> Option<&editor_model::ids::DocumentPath> {
        None
    }
    fn push_recent_change_set(&mut self, scene_path: &editor_model::ids::DocumentPath, summary: editor_model::ChangeSetSummary) {
    }
    fn world_state_mut(&mut self, path: &editor_model::ids::DocumentPath) -> &mut editor_model::WorldSessionState {
        self.inner.world_state_mut(path)
    }
    fn world_state(&self, path: &editor_model::ids::DocumentPath) -> Option<&editor_model::WorldSessionState> {
        self.inner.world_state(path)
    }
}

impl editor_model::AssetSessionPort for FakeSession {
    fn asset_state_mut(&mut self, path: &editor_model::ids::DocumentPath) -> &mut editor_model::AssetSessionState {
        self.inner.asset_state_mut(path)
    }
    fn asset_state(&self, path: &editor_model::ids::DocumentPath) -> Option<&editor_model::AssetSessionState> {
        self.inner.asset_state(path)
    }
    fn focused_asset_path(&self) -> Option<editor_model::ids::DocumentPath> {
        self.inner.focused_asset_path()
    }
    fn focus_asset_at(&mut self, path: &editor_model::ids::DocumentPath, focus: editor_model::AssetFocus) {
        self.inner.focus_asset_at(path, focus)
    }
    fn unfocus_asset(&mut self) -> Option<editor_model::AssetFocus> {
        self.inner.unfocus_asset()
    }
}

impl editor_model::LogicSessionPort for FakeSession {
    fn logic_state_mut(&mut self, path: &editor_model::ids::DocumentPath) -> &mut editor_model::LogicSessionState {
        self.inner.logic_state_mut(path)
    }
    fn logic_state(&self, path: &editor_model::ids::DocumentPath) -> Option<&editor_model::LogicSessionState> {
        self.inner.logic_state(path)
    }
    fn logic_activation_ring_mut(&mut self) -> &mut std::collections::VecDeque<editor_model::LogicActivationEvent> {
        self.inner.logic_activation_ring_mut()
    }
    fn logic_activation_ring(&self) -> &std::collections::VecDeque<editor_model::LogicActivationEvent> {
        self.inner.logic_activation_ring()
    }
}

impl editor_model::RuntimeSessionPort for FakeSession {
    fn preview_inspector_mut(&mut self) -> &mut editor_model::PreviewInspectorState {
        self.inner.preview_inspector_mut()
    }
    fn preview_inspector(&self) -> &editor_model::PreviewInspectorState {
        self.inner.preview_inspector()
    }
    fn source_files_mut(&mut self) -> &mut editor_model::SourceFilesCache {
        self.inner.source_files_mut()
    }
    fn source_files(&self) -> &editor_model::SourceFilesCache {
        self.inner.source_files()
    }
    fn tunable_baselines_mut(&mut self) -> &mut BTreeMap<String, serde_json::Value> {
        self.inner.tunable_baselines_mut()
    }
    fn tunable_baselines(&self) -> &BTreeMap<String, serde_json::Value> {
        self.inner.tunable_baselines()
    }
    fn last_rebuild_cause_mut(&mut self) -> &mut Option<editor_model::RebuildCause> {
        self.inner.last_rebuild_cause_mut()
    }
    fn last_rebuild_cause(&self) -> Option<&editor_model::RebuildCause> {
        self.inner.last_rebuild_cause()
    }
    fn pending_causality_edges_mut(&mut self) -> &mut BTreeMap<editor_model::StableId, Vec<editor_model::CausalityEdge>> {
        self.inner.pending_causality_edges_mut()
    }
    fn runtime_delta_buffer_mut(&mut self) -> &mut std::collections::VecDeque<editor_model::RuntimeDelta> {
        self.inner.runtime_delta_buffer_mut()
    }
    fn runtime_delta_buffer(&self) -> &std::collections::VecDeque<editor_model::RuntimeDelta> {
        self.inner.runtime_delta_buffer()
    }
    fn runtime_command_bus_mut(&mut self) -> &mut editor_model::runtime::LinearBus {
        self.inner.runtime_command_bus_mut()
    }
    fn runtime_event_bus_mut(&mut self) -> &mut editor_model::runtime::LinearBus {
        self.inner.runtime_event_bus_mut()
    }
    fn runtime_actuator_outputs_mut(&mut self) -> &mut editor_model::runtime::ActuatorBus {
        self.inner.runtime_actuator_outputs_mut()
    }
    fn runtime_hot_reload_requests_mut(&mut self) -> &mut Vec<editor_model::runtime::HotReloadRequest> {
        self.inner.runtime_hot_reload_requests_mut()
    }
    fn runtime_play_mode_request_mut(&mut self) -> &mut Option<editor_model::runtime::PlayModeRequest> {
        self.inner.runtime_play_mode_request_mut()
    }
    fn runtime_play_mode_request(&self) -> Option<&editor_model::runtime::PlayModeRequest> {
        self.inner.runtime_play_mode_request()
    }
}

fn fresh_session() {
    let session = FakeSession {
        inner: support::FakeSession::new(),
    };
    let arc: Arc<Mutex<dyn EditorSessionPort>> = Arc::new(Mutex::new(session));
    editor_model::ports::install_composition_root(editor_model::ports::CompositionRoot::new().with_editor_session(arc));
}

#[test]
fn scene_asset_catalog_writes_via_session() {
    fresh_session();
    // with_asset_catalog_mut writes to the session.
    let _ = editor_bevy::ports_bridge::with_session_mut(|sess| {
        sess.asset_state_mut(&editor_model::ids::DocumentPath::new(editor_bevy::asset_state::ACTIVE_ASSET_PATH))
            .catalog = Some(SceneAssetCatalog::new());
    });
    let catalog_present: Option<bool> = editor_bevy::ports_bridge::with_session_mut(|sess| {
        sess.asset_state_mut(&editor_model::ids::DocumentPath::new(editor_bevy::asset_state::ACTIVE_ASSET_PATH))
            .catalog
            .is_some()
    });
    assert_eq!(catalog_present, Some(true), "session must hold the catalog");
}

#[test]
fn scene_asset_catalog_warnings_via_session() {
    fresh_session();
    // Push a warning to the session via the editor-bevy API.
    let warning = CatalogWarning {
        code: "test_warning".to_string(),
        message: "test message".to_string(),
        asset_id: None,
        logical_path: None,
    };
    let _ = editor_bevy::ports_bridge::with_session_mut(|sess| {
        sess.asset_state_mut(&editor_model::ids::DocumentPath::new(editor_bevy::asset_state::ACTIVE_ASSET_PATH))
            .catalog_warnings
            .push(warning.clone());
    });

    // Read it back via the editor-bevy API.
    let warnings = editor_bevy::asset_state::get_asset_catalog_warnings();
    assert_eq!(warnings.len(), 1, "session should have one warning");
    assert_eq!(warnings[0].code, "test_warning");
}

#[test]
fn clear_asset_catalog_warnings_clears_session() {
    fresh_session();
    // Push a warning, then clear.
    let _ = editor_bevy::ports_bridge::with_session_mut(|sess| {
        sess.asset_state_mut(&editor_model::ids::DocumentPath::new(editor_bevy::asset_state::ACTIVE_ASSET_PATH))
            .catalog_warnings
            .push(CatalogWarning {
                code: "to_be_cleared".to_string(),
                message: "".to_string(),
                asset_id: None,
                logical_path: None,
            });
    });
    assert_eq!(
        editor_bevy::asset_state::get_asset_catalog_warnings().len(),
        1,
        "warning present"
    );

    editor_bevy::asset_state::clear_asset_catalog_warnings();
    assert_eq!(
        editor_bevy::asset_state::get_asset_catalog_warnings().len(),
        0,
        "warning cleared"
    );
}
