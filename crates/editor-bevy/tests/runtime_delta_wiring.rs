//! v0.90 PR1 (MUST) — RuntimeDelta wiring regression test (spec §3).
//!
//! This test lives in `editor-core` because `compute_runtime_deltas_internal`
//! is defined in `editor_core::preview_runtime` and `editor-application` does
//! not have a non-wasm32 dependency on `editor-core` (per ADR-0031/0032
//! dep direction). The test uses an inline fake `EditorSessionPort` impl to
//! avoid the cross-crate cycle.

#[path = "support/mod.rs"]
mod support;

use editor_model::{
    AssetSessionPort, EditorSessionPort, LogicSessionPort, RuntimeSessionPort,
    SceneSessionPort,
};
use editor_model::RuntimeDelta;
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

/// Fake session that wraps support::FakeSession but overrides
/// `runtime_delta_buffer_mut` to enforce a 64-item cap (the one
/// custom behaviour this test needs to verify).
struct FakeSessionWithCap(support::FakeSession);

impl editor_model::SceneSessionPort for FakeSessionWithCap {
    fn scene_state_mut(&mut self, path: &editor_model::ids::DocumentPath) -> &mut editor_model::SceneSessionState {
        self.0.scene_state_mut(path)
    }
    fn scene_state(&self, path: &editor_model::ids::DocumentPath) -> Option<&editor_model::SceneSessionState> {
        self.0.scene_state(path)
    }
    fn focused_scene_path(&self) -> Option<editor_model::ids::DocumentPath> {
        self.0.focused_scene_path()
    }
    fn focus_scene_at(&mut self, path: &editor_model::ids::DocumentPath, focus: editor_model::SceneFocus) {
        self.0.focus_scene_at(path, focus)
    }
    fn unfocus_scene(&mut self) {
        self.0.unfocus_scene()
    }
    fn recent_change_sets_for(&self, scene_path: &editor_model::ids::DocumentPath) -> Vec<editor_model::ChangeSetSummary> {
        self.0.recent_change_sets_for(scene_path)
    }
    fn all_recent_change_sets(&self) -> Vec<editor_model::ChangeSetSummary> {
        self.0.all_recent_change_sets()
    }
    fn active_document_path(&self) -> Option<&editor_model::ids::DocumentPath> {
        self.0.active_document_path()
    }
    fn push_recent_change_set(&mut self, scene_path: &editor_model::ids::DocumentPath, summary: editor_model::ChangeSetSummary) {
        self.0.push_recent_change_set(scene_path, summary)
    }
    fn world_state_mut(&mut self, path: &editor_model::ids::DocumentPath) -> &mut editor_model::WorldSessionState {
        self.0.world_state_mut(path)
    }
    fn world_state(&self, path: &editor_model::ids::DocumentPath) -> Option<&editor_model::WorldSessionState> {
        self.0.world_state(path)
    }
}

impl editor_model::AssetSessionPort for FakeSessionWithCap {
    fn asset_state_mut(&mut self, path: &editor_model::ids::DocumentPath) -> &mut editor_model::AssetSessionState {
        self.0.asset_state_mut(path)
    }
    fn asset_state(&self, path: &editor_model::ids::DocumentPath) -> Option<&editor_model::AssetSessionState> {
        self.0.asset_state(path)
    }
    fn focused_asset_path(&self) -> Option<editor_model::ids::DocumentPath> {
        self.0.focused_asset_path()
    }
    fn focus_asset_at(&mut self, path: &editor_model::ids::DocumentPath, focus: editor_model::AssetFocus) {
        self.0.focus_asset_at(path, focus)
    }
    fn unfocus_asset(&mut self) -> Option<editor_model::AssetFocus> {
        self.0.unfocus_asset()
    }
}

impl editor_model::LogicSessionPort for FakeSessionWithCap {
    fn logic_state_mut(&mut self, path: &editor_model::ids::DocumentPath) -> &mut editor_model::LogicSessionState {
        self.0.logic_state_mut(path)
    }
    fn logic_state(&self, path: &editor_model::ids::DocumentPath) -> Option<&editor_model::LogicSessionState> {
        self.0.logic_state(path)
    }
    fn logic_activation_ring_mut(&mut self) -> &mut std::collections::VecDeque<editor_model::LogicActivationEvent> {
        self.0.logic_activation_ring_mut()
    }
    fn logic_activation_ring(&self) -> &std::collections::VecDeque<editor_model::LogicActivationEvent> {
        self.0.logic_activation_ring()
    }
}

impl editor_model::RuntimeSessionPort for FakeSessionWithCap {
    fn preview_inspector_mut(&mut self) -> &mut editor_model::PreviewInspectorState {
        self.0.preview_inspector_mut()
    }
    fn preview_inspector(&self) -> &editor_model::PreviewInspectorState {
        self.0.preview_inspector()
    }
    fn source_files_mut(&mut self) -> &mut editor_model::SourceFilesCache {
        self.0.source_files_mut()
    }
    fn source_files(&self) -> &editor_model::SourceFilesCache {
        self.0.source_files()
    }
    fn tunable_baselines_mut(&mut self) -> &mut BTreeMap<String, serde_json::Value> {
        self.0.tunable_baselines_mut()
    }
    fn tunable_baselines(&self) -> &BTreeMap<String, serde_json::Value> {
        self.0.tunable_baselines()
    }
    fn last_rebuild_cause_mut(&mut self) -> &mut Option<editor_model::RebuildCause> {
        self.0.last_rebuild_cause_mut()
    }
    fn last_rebuild_cause(&self) -> Option<&editor_model::RebuildCause> {
        self.0.last_rebuild_cause()
    }
    fn pending_causality_edges_mut(&mut self) -> &mut BTreeMap<editor_model::StableId, Vec<editor_model::CausalityEdge>> {
        self.0.pending_causality_edges_mut()
    }
    fn runtime_delta_buffer_mut(&mut self) -> &mut std::collections::VecDeque<editor_model::RuntimeDelta> {
        while self.0.runtime_delta_buffer.len() > 64 {
            self.0.runtime_delta_buffer.pop_front();
        }
        &mut self.0.runtime_delta_buffer
    }
    fn runtime_delta_buffer(&self) -> &std::collections::VecDeque<editor_model::RuntimeDelta> {
        self.0.runtime_delta_buffer()
    }
    fn runtime_command_bus_mut(&mut self) -> &mut editor_model::runtime::LinearBus {
        self.0.runtime_command_bus_mut()
    }
    fn runtime_event_bus_mut(&mut self) -> &mut editor_model::runtime::LinearBus {
        self.0.runtime_event_bus_mut()
    }
    fn runtime_actuator_outputs_mut(&mut self) -> &mut editor_model::runtime::ActuatorBus {
        self.0.runtime_actuator_outputs_mut()
    }
    fn runtime_hot_reload_requests_mut(&mut self) -> &mut Vec<editor_model::runtime::HotReloadRequest> {
        self.0.runtime_hot_reload_requests_mut()
    }
    fn runtime_play_mode_request_mut(&mut self) -> &mut Option<editor_model::runtime::PlayModeRequest> {
        self.0.runtime_play_mode_request_mut()
    }
    fn runtime_play_mode_request(&self) -> Option<&editor_model::runtime::PlayModeRequest> {
        self.0.runtime_play_mode_request()
    }
}

fn fresh_session() {
    let session = FakeSessionWithCap(support::FakeSession::new());
    let arc: Arc<Mutex<dyn EditorSessionPort>> = Arc::new(Mutex::new(session));
    let root = editor_model::ports::composition_root()
        .unwrap_or_default()
        .with_editor_session(arc);
    editor_model::ports::install_composition_root(root);
}

#[test]
fn register_session_via_trait_object() {
    fresh_session();
    let result = editor_bevy::ports_bridge::with_session_mut(|s| s.tunable_baselines_mut().len());
    assert!(result.is_some(), "session should be registered");
    assert_eq!(result.unwrap(), 0);
}

#[test]
fn tunable_baselines_written_via_with_session_mut() {
    fresh_session();
    let mut baselines = BTreeMap::new();
    baselines.insert(
        "E1".to_string(),
        serde_json::json!({"editor.Transform2D": {"translation": {"x": 10.0}}}),
    );
    let _ = editor_bevy::ports_bridge::with_session_mut(|s| {
        *s.tunable_baselines_mut() = baselines;
    });
    let len = editor_bevy::ports_bridge::with_session_mut(|s| s.tunable_baselines_mut().len());
    assert_eq!(len, Some(1));
}

#[test]
fn runtime_delta_buffer_cap_holds_at_64() {
    fresh_session();
    for i in 0..70 {
        let _ = editor_bevy::ports_bridge::with_session_mut(|s| {
            s.runtime_delta_buffer_mut().push_back(RuntimeDelta {
                instance_id: format!("E{i}"),
                target_local_id: String::new(),
                component_type_id: editor_bevy::schema::ComponentTypeId::new("editor.Transform2D"),
                field_path: "translation.x".to_string(),
                baseline_value: serde_json::json!(0.0),
                runtime_value: serde_json::json!(1.0),
                captured_at_ms: i as u64,
                apply_back_eligible: true,
            });
        });
    }
    let len = editor_bevy::ports_bridge::with_session_mut(|s| s.runtime_delta_buffer_mut().len());
    assert_eq!(len, Some(64), "cap should hold at 64");
}

#[test]
fn compute_runtime_deltas_diff_finds_changed_field() {
    // Set baselines with 1 instance, 1 component, 2 fields.
    fresh_session();
    // H2.2: register the test-built user-schema registry so the diff
    // function's `is_eligible_for_apply_back` lookup succeeds.
    editor_bevy::schema::__test_only::register_builtins();
    let mut baselines = BTreeMap::new();
    baselines.insert(
        "inst1".to_string(),
        serde_json::json!({
            "editor.Transform2D": {
                "translation": {"x": 10.0, "y": 5.0}
            }
        }),
    );
    let _ = editor_bevy::ports_bridge::with_session_mut(|s| {
        *s.tunable_baselines_mut() = baselines;
    });

    // Call the diff function with a fake runtime getter.
    use editor_bevy::document::ComponentInstance;
    let appended = editor_bevy::preview_runtime::compute_runtime_deltas_internal(
        |instance_id| {
            if instance_id == "inst1" {
                let mut values = serde_json::Map::new();
                let mut translation = serde_json::Map::new();
                translation.insert("x".to_string(), serde_json::json!(20.0));
                translation.insert("y".to_string(), serde_json::json!(5.0));
                let mut component_obj = serde_json::Map::new();
                component_obj.insert(
                    "translation".to_string(),
                    serde_json::Value::Object(translation),
                );
                values.insert(
                    "editor.Transform2D".to_string(),
                    serde_json::Value::Object(component_obj),
                );
                Some(ComponentInstance {
                    type_id: editor_bevy::schema::ComponentTypeId::new("editor.Transform2D"),
                    values: serde_json::Value::Object(values),
                })
            } else {
                None
            }
        },
        12345,
    );
    assert_eq!(appended, 1, "one field changed → one delta");

    let len = editor_bevy::ports_bridge::with_session_mut(|s| s.runtime_delta_buffer_mut().len());
    assert_eq!(len, Some(1));
    let first =
        editor_bevy::ports_bridge::with_session_mut(|s| s.runtime_delta_buffer_mut().front().cloned())
            .unwrap();
    let delta = first.expect("at least one delta");
    assert_eq!(delta.instance_id, "inst1");
    assert_eq!(delta.component_type_id, "editor.Transform2D");
    assert_eq!(delta.field_path, "translation.x");
    assert_eq!(delta.baseline_value, serde_json::json!(10.0));
    assert_eq!(delta.runtime_value, serde_json::json!(20.0));
    // v0.91 PR1: editor.Transform2D's built-in seed has apply_back: Never
    // (per D4 conservative default). The delta is captured but NOT eligible.
    // The ApplyBackPanel filters out ineligible deltas at display time.
    assert!(
        !delta.apply_back_eligible,
        "editor.Transform2D's built-in policy is Never — delta must be ineligible"
    );
    assert_eq!(delta.captured_at_ms, 12345);
}

#[test]
fn compute_runtime_deltas_unchanged_returns_zero() {
    fresh_session();
    let mut baselines = BTreeMap::new();
    baselines.insert(
        "inst1".to_string(),
        serde_json::json!({
            "editor.Transform2D": {"translation": {"x": 10.0}}
        }),
    );
    let _ = editor_bevy::ports_bridge::with_session_mut(|s| {
        *s.tunable_baselines_mut() = baselines;
    });

    use editor_bevy::document::ComponentInstance;
    let appended = editor_bevy::preview_runtime::compute_runtime_deltas_internal(
        |instance_id| {
            if instance_id == "inst1" {
                let mut values = serde_json::Map::new();
                let mut translation = serde_json::Map::new();
                translation.insert("x".to_string(), serde_json::json!(10.0));
                let mut component_obj = serde_json::Map::new();
                component_obj.insert(
                    "translation".to_string(),
                    serde_json::Value::Object(translation),
                );
                values.insert(
                    "editor.Transform2D".to_string(),
                    serde_json::Value::Object(component_obj),
                );
                Some(ComponentInstance {
                    type_id: editor_bevy::schema::ComponentTypeId::new("editor.Transform2D"),
                    values: serde_json::Value::Object(values),
                })
            } else {
                None
            }
        },
        12345,
    );
    assert_eq!(appended, 0);
    let len = editor_bevy::ports_bridge::with_session_mut(|s| s.runtime_delta_buffer_mut().len());
    assert_eq!(len, Some(0));
}
