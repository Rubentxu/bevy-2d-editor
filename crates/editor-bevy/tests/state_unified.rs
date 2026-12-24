//! v0.90 PR4 — Sub-state types foundation (SceneSessionState, AssetSessionState,
//! LogicSessionState) added to `editor_model::session` and exposed through the
//! `EditorSessionPort` trait's new `scene_state_mut(path)`,
//! `asset_state_mut(path)`, `logic_state_mut(path)` methods.
//!
//! The actual thread_local removal (SCENE_DOC, SCENE_ASSET_CATALOG,
//! ASSET_OPERATION_LOG, LOGIC_GRAPH_DOC, LOGIC_OPERATION_LOG) is deferred to
//! v0.90 PR5 — this PR provides the seam.

#[path = "support/mod.rs"]
mod support;

use editor_model::EditorSessionPort;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

// Define only the fields needed for this test's custom logic.
// All 11 fields exist in support::FakeSession but we declare only the 4 we use.
struct FakeSession {
    scene_states: BTreeMap<editor_model::ids::DocumentPath, support::SceneSessionState>,
    focused_scene_path: Option<editor_model::ids::DocumentPath>,
    focused_asset_path: Option<editor_model::ids::DocumentPath>,
    asset_states: BTreeMap<editor_model::ids::DocumentPath, support::AssetSessionState>,
    logic_states: BTreeMap<editor_model::ids::DocumentPath, support::LogicSessionState>,
    world_states: BTreeMap<editor_model::ids::DocumentPath, support::WorldSessionState>,
    recent_change_sets: BTreeMap<editor_model::ids::DocumentPath, Vec<support::ChangeSetSummary>>,
}

impl editor_model::SceneSessionPort for FakeSession {
    fn scene_state_mut(&mut self, path: &editor_model::ids::DocumentPath) -> &mut support::SceneSessionState {
        self.scene_states
            .entry(path.clone())
            .or_insert_with(support::SceneSessionState::default)
    }
    fn scene_state(&self, path: &editor_model::ids::DocumentPath) -> Option<&support::SceneSessionState> {
        self.scene_states.get(path)
    }
    fn focused_scene_path(&self) -> Option<editor_model::ids::DocumentPath> {
        self.focused_scene_path.clone()
    }
    fn focus_scene_at(&mut self, path: &editor_model::ids::DocumentPath, focus: editor_model::SceneFocus) {
        self.scene_states.entry(path.to_owned()).or_default().focus = focus;
        self.focused_scene_path = Some(path.to_owned());
    }
    fn unfocus_scene(&mut self) {
        if let Some(path) = self.focused_scene_path.take() {
            if let Some(state) = self.scene_states.get_mut(&path) {
                state.focus = editor_model::SceneFocus::Empty;
            }
        }
    }
    fn recent_change_sets_for(&self, _scene_path: &editor_model::ids::DocumentPath) -> Vec<support::ChangeSetSummary> {
        Vec::new()
    }
    fn all_recent_change_sets(&self) -> Vec<support::ChangeSetSummary> {
        self.recent_change_sets
            .values()
            .flat_map(|v| v.iter().cloned())
            .collect()
    }
    fn active_document_path(&self) -> Option<&editor_model::ids::DocumentPath> {
        None
    }
    fn push_recent_change_set(&mut self, scene_path: &editor_model::ids::DocumentPath, summary: support::ChangeSetSummary) {
        self.recent_change_sets
            .entry(scene_path.clone())
            .or_insert_with(Vec::new)
            .push(summary);
    }
    fn world_state_mut(&mut self, path: &editor_model::ids::DocumentPath) -> &mut support::WorldSessionState {
        self.world_states
            .entry(path.clone())
            .or_insert_with(support::WorldSessionState::default)
    }
    fn world_state(&self, path: &editor_model::ids::DocumentPath) -> Option<&support::WorldSessionState> {
        self.world_states.get(path)
    }
}

impl editor_model::AssetSessionPort for FakeSession {
    fn asset_state_mut(&mut self, path: &editor_model::ids::DocumentPath) -> &mut support::AssetSessionState {
        self.asset_states
            .entry(path.clone())
            .or_insert_with(support::AssetSessionState::default)
    }
    fn asset_state(&self, path: &editor_model::ids::DocumentPath) -> Option<&support::AssetSessionState> {
        self.asset_states.get(path)
    }
    fn focused_asset_path(&self) -> Option<editor_model::ids::DocumentPath> {
        self.focused_asset_path.clone()
    }
    fn focus_asset_at(&mut self, path: &editor_model::ids::DocumentPath, focus: editor_model::AssetFocus) {
        self.asset_states.entry(path.to_owned()).or_default().focus = focus;
        self.focused_asset_path = Some(path.to_owned());
    }
    fn unfocus_asset(&mut self) -> Option<editor_model::AssetFocus> {
        let path = self.focused_asset_path.take()?;
        Some(
            self.asset_states
                .get_mut(&path)
                .map(|s| std::mem::take(&mut s.focus))
                .unwrap_or_default(),
        )
    }
}

impl editor_model::LogicSessionPort for FakeSession {
    fn logic_state_mut(&mut self, path: &editor_model::ids::DocumentPath) -> &mut support::LogicSessionState {
        self.logic_states
            .entry(path.clone())
            .or_insert_with(support::LogicSessionState::default)
    }
    fn logic_state(&self, path: &editor_model::ids::DocumentPath) -> Option<&support::LogicSessionState> {
        self.logic_states.get(path)
    }
    fn logic_activation_ring_mut(
        &mut self,
    ) -> &mut std::collections::VecDeque<support::LogicActivationEvent> {
        unimplemented!()
    }
    fn logic_activation_ring(
        &self,
    ) -> &std::collections::VecDeque<support::LogicActivationEvent> {
        unimplemented!()
    }
}

impl editor_model::RuntimeSessionPort for FakeSession {
    fn tunable_baselines_mut(&mut self) -> &mut BTreeMap<String, serde_json::Value> {
        unimplemented!()
    }
    fn tunable_baselines(&self) -> &BTreeMap<String, serde_json::Value> {
        unimplemented!()
    }
    fn last_rebuild_cause_mut(&mut self) -> &mut Option<support::RebuildCause> {
        unimplemented!()
    }
    fn last_rebuild_cause(&self) -> Option<&support::RebuildCause> {
        unimplemented!()
    }
    fn pending_causality_edges_mut(
        &mut self,
    ) -> &mut BTreeMap<support::StableId, Vec<support::CausalityEdge>> {
        unimplemented!()
    }
    fn runtime_delta_buffer_mut(
        &mut self,
    ) -> &mut std::collections::VecDeque<support::RuntimeDelta> {
        unimplemented!()
    }
    fn runtime_delta_buffer(&self) -> &std::collections::VecDeque<support::RuntimeDelta> {
        unimplemented!()
    }
    fn preview_inspector_mut(&mut self) -> &mut support::PreviewInspectorState {
        unimplemented!()
    }
    fn preview_inspector(&self) -> &support::PreviewInspectorState {
        unimplemented!()
    }
    fn source_files_mut(&mut self) -> &mut support::SourceFilesCache {
        unimplemented!()
    }
    fn source_files(&self) -> &support::SourceFilesCache {
        unimplemented!()
    }
    // H2.5 Block A — session-owned runtime buses (this test file does not
    // exercise them).
    fn runtime_command_bus_mut(&mut self) -> &mut editor_model::runtime::LinearBus {
        unimplemented!()
    }
    fn runtime_event_bus_mut(&mut self) -> &mut editor_model::runtime::LinearBus {
        unimplemented!()
    }
    fn runtime_actuator_outputs_mut(&mut self) -> &mut editor_model::runtime::ActuatorBus {
        unimplemented!()
    }
    fn runtime_hot_reload_requests_mut(
        &mut self,
    ) -> &mut Vec<editor_model::runtime::HotReloadRequest> {
        unimplemented!()
    }
    fn runtime_play_mode_request_mut(
        &mut self,
    ) -> &mut Option<editor_model::runtime::PlayModeRequest> {
        unimplemented!()
    }
    fn runtime_play_mode_request(&self) -> Option<&editor_model::runtime::PlayModeRequest> {
        unimplemented!()
    }
}

fn fresh_session() {
    let session = FakeSession {
        scene_states: BTreeMap::new(),
        focused_scene_path: None,
        focused_asset_path: None,
        asset_states: BTreeMap::new(),
        logic_states: BTreeMap::new(),
        world_states: BTreeMap::new(),
        recent_change_sets: BTreeMap::new(),
    };
    let arc: Arc<Mutex<dyn EditorSessionPort>> = Arc::new(Mutex::new(session));
    editor_model::ports::install_composition_root(editor_model::ports::CompositionRoot::new().with_editor_session(arc));
}

#[test]
fn scene_state_mut_idempotent() {
    fresh_session();
    let p = editor_model::ids::DocumentPath::new("scenes/level1.bsn");
    // First call inserts the default; second call returns the same entry.
    let _ = editor_bevy::ports_bridge::with_session_mut(|s| {
        s.scene_state_mut(&p).reload_count = 1;
    });
    let count =
        editor_bevy::ports_bridge::with_session_mut(|s| s.scene_state_mut(&p).reload_count).unwrap();
    assert_eq!(
        count, 1,
        "second call returns the same entry, not a fresh default"
    );
}

#[test]
fn asset_state_mut_idempotent() {
    fresh_session();
    let p = editor_model::ids::DocumentPath::new("assets/level1/player.bsn");
    let _ = editor_bevy::ports_bridge::with_session_mut(|s| {
        // First call creates the state; second call returns the same entry.
        s.asset_state_mut(&p).catalog_warnings.push(
            editor_model::scene_asset_catalog::CatalogWarning {
                code: "missing_component_schema".to_string(),
                message: "Scene asset references Transform2D which is not in the schema registry"
                    .to_string(),
                asset_id: None,
                logical_path: Some(p.as_str().to_string()),
            },
        );
    });
    let warnings_len =
        editor_bevy::ports_bridge::with_session_mut(|s| s.asset_state_mut(&p).catalog_warnings.len())
            .unwrap();
    assert_eq!(
        warnings_len, 1,
        "second call returns the same state entry, not a fresh default"
    );
}

#[test]
fn logic_state_mut_idempotent() {
    fresh_session();
    let p = editor_model::ids::DocumentPath::new("logic/player_movement.lg");
    let _ = editor_bevy::ports_bridge::with_session_mut(|s| {
        s.logic_state_mut(&p)
            .graph_docs
            .insert(editor_model::ids::DocumentPath::new("g1"), editor_model::LogicGraphAsset::default());
    });
    let len =
        editor_bevy::ports_bridge::with_session_mut(|s| s.logic_state_mut(&p).graph_docs.len()).unwrap();
    assert_eq!(
        len, 1,
        "second call returns the same map, not a fresh default"
    );
}

#[test]
fn separate_paths_get_separate_states() {
    fresh_session();
    let a = editor_model::ids::DocumentPath::new("scenes/a.bsn");
    let b = editor_model::ids::DocumentPath::new("scenes/b.bsn");
    let _ = editor_bevy::ports_bridge::with_session_mut(|s| {
        s.scene_state_mut(&a).reload_count = 1;
    });
    let _ = editor_bevy::ports_bridge::with_session_mut(|s| {
        s.scene_state_mut(&b).reload_count = 99;
    });
    let ca = editor_bevy::ports_bridge::with_session_mut(|s| s.scene_state_mut(&a).reload_count).unwrap();
    let cb = editor_bevy::ports_bridge::with_session_mut(|s| s.scene_state_mut(&b).reload_count).unwrap();
    assert_eq!(ca, 1);
    assert_eq!(cb, 99);
}

// v0.90 PR5: New EditorSessionPort methods (preview_inspector_mut,
// source_files_mut, recent_change_sets_for, logic_activation_ring_mut).
// The FakeSession must implement them all.

use editor_model::ChangeSetSummary;
use editor_model::logic_activation::{LogicActivationEvent, LogicActivationRing};
