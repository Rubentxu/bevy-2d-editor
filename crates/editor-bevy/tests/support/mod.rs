//! Test support utilities for `editor-bevy` integration tests.
//!
//! ## `FakeSession` — shared struct with all fields
//!
//! Provides a [`FakeSession`] containing every field that any test file needs.
//! This eliminates ~150 lines of duplicate field declarations across the 5
//! test files that each defined their own `struct FakeSession { ... }` with
//! the same 11 fields.
//!
//! ## `FakeSessionWithDefaults` — ready-to-use impl
//!
//! For tests that don't need to override any `EditorSessionPort` methods,
//! `FakeSessionWithDefaults` wraps `FakeSession` and provides a complete
//! working `EditorSessionPort` impl with sensible defaults (empty maps,
//! None for optionals, no-ops for mutating methods).
//!
//! ## Usage
//!
//! **For tests that need custom `EditorSessionPort` methods:**
//!
//! ```ignore
//! #[path = "support/mod.rs"]
//! mod support;
//!
//! use editor_model::EditorSessionPort;
//! use std::collections::BTreeMap;
//! use std::sync::{Arc, Mutex};
//!
//! // Define only the fields you need; everything else gets defaults
//! struct FakeSession {
//!     scene_states: BTreeMap<editor_model::ids::DocumentPath, editor_model::SceneSessionState>,
//!     asset_states: BTreeMap<editor_model::ids::DocumentPath, editor_model::AssetSessionState>,
//!     logic_states: BTreeMap<editor_model::ids::DocumentPath, editor_model::LogicSessionState>,
//!     recent_change_sets: BTreeMap<editor_model::ids::DocumentPath, Vec<editor_model::ChangeSetSummary>>,
//! }
//!
//! // Implement EditorSessionPort manually for your custom methods.
//! // Fields you don't override use the support module's shared impl via
//! // the FakeSessionWithDefaults approach (see below), or return defaults.
//! impl EditorSessionPort for FakeSession {
//!     fn scene_state_mut(&mut self, path: &editor_model::ids::DocumentPath) -> &mut editor_model::SceneSessionState {
//!         self.scene_states
//!             .entry(path.clone())
//!             .or_insert_with(editor_model::SceneSessionState::default())
//!     }
//!     fn all_recent_change_sets(&self) -> Vec<editor_model::ChangeSetSummary> {
//!         self.recent_change_sets
//!             .values()
//!             .flat_map(|v| v.iter().cloned())
//!             .collect()
//!     }
//!     fn push_recent_change_set(&mut self, scene_path: &editor_model::ids::DocumentPath, summary: editor_model::ChangeSetSummary) {
//!         self.recent_change_sets
//!             .entry(scene_path.clone())
//!             .or_insert_with(Vec::new)
//!             .push(summary);
//!     }
//!     // ... delegate all other methods to FakeSessionWithDefaults:
//!     fn tunable_baselines_mut(&mut self) -> &mut std::collections::BTreeMap<String, serde_json::Value> {
//!         &mut support::FakeSessionWithDefaults::default().inner.tunable_baselines
//!     }
//!     // ... or use support::FakeSessionWithDefaults as the base instead.
//! }
//!
//! fn fresh_session() {
//!     let session = FakeSession {
//!         scene_states: BTreeMap::new(),
//!         asset_states: BTreeMap::new(),
//!         logic_states: BTreeMap::new(),
//!         recent_change_sets: BTreeMap::new(),
//!     };
//!     let arc = std::sync::Arc::new(std::sync::Mutex::new(session));
//!     editor_model::ports::install_composition_root(editor_model::ports::CompositionRoot::new().with_editor_session(arc));
//! }
//! ```
//!
//! **For tests that don't override any methods:**
//!
//! ```ignore
//! #[path = "support/mod.rs"]
//! mod support;
//!
//! fn fresh_session() {
//!     let session = support::FakeSessionWithDefaults::default();
//!     let arc = std::sync::Arc::new(std::sync::Mutex::new(session));
//!     editor_model::ports::install_composition_root(editor_model::ports::CompositionRoot::new().with_editor_session(arc));
//! }
//! ```

pub use editor_model::CausalityEdge;
pub use editor_model::ChangeSetSummary;
pub use editor_model::EditorSessionPort;
pub use editor_model::{
    AssetSessionPort, LogicSessionPort, RuntimeSessionPort, SceneSessionPort,
};
pub use editor_model::LogicActivationEvent;
pub use editor_model::LogicSessionState;
pub use editor_model::PreviewInspectorState;
pub use editor_model::RuntimeDelta;
pub use editor_model::SceneSessionState;
pub use editor_model::SourceFilesCache;
pub use editor_model::StableId;
use std::collections::{BTreeMap, VecDeque};

#[allow(unused_extern_crates)]
extern crate serde_json;

// Re-export the editor_model crate so tests can use `support::editor_model::X`
pub use editor_model;
pub use editor_model::AssetSessionState;
pub use editor_model::RebuildCause;
pub use editor_model::WorldSessionState;
// H2.5 Block A — runtime coordination types
pub use editor_model::runtime::{
    ActuatorBus, ActuatorOutput, HotReloadRequest, LinearBus, PlayModeRequest, PortValue,
};

// ─── FakeSession ─────────────────────────────────────────────────────────────

/// Full-featured fake session for `EditorSessionPort` tests.
///
/// Contains every field that any test file needs. Fields not used by a
/// particular test retain their default (empty) values.
///
/// All 11 fields are public so test files can construct only what they need.
///
/// # Example (minimal construction)
///
/// ```ignore
///     FakeSession {
///         scene_states: BTreeMap::new(),
///         asset_states: BTreeMap::new(),
///         logic_states: BTreeMap::new(),
///         world_states: BTreeMap::new(),
///         tunable_baselines: BTreeMap::new(),
///         runtime_delta_buffer: VecDeque::new(),
///         pending_causality_edges: BTreeMap::new(),
///         last_rebuild_cause: None,
///         preview_inspector: PreviewInspectorState::default(),
///         source_files: SourceFilesCache::default(),
///         logic_activation_ring: VecDeque::new(),
///         recent_change_sets: BTreeMap::new(),
///     }
/// ```
#[derive(Debug, Default)]
pub struct FakeSession {
    pub scene_states: BTreeMap<editor_model::ids::DocumentPath, SceneSessionState>,
    pub focused_scene_path: Option<editor_model::ids::DocumentPath>,
    pub focused_asset_path: Option<editor_model::ids::DocumentPath>,
    pub asset_states: BTreeMap<editor_model::ids::DocumentPath, AssetSessionState>,
    pub logic_states: BTreeMap<editor_model::ids::DocumentPath, LogicSessionState>,
    pub world_states: BTreeMap<editor_model::ids::DocumentPath, WorldSessionState>,
    pub tunable_baselines: BTreeMap<String, serde_json::Value>,
    pub runtime_delta_buffer: VecDeque<RuntimeDelta>,
    pub pending_causality_edges: BTreeMap<StableId, Vec<CausalityEdge>>,
    pub last_rebuild_cause: Option<RebuildCause>,
    pub preview_inspector: PreviewInspectorState,
    pub source_files: SourceFilesCache,
    pub logic_activation_ring: VecDeque<LogicActivationEvent>,
    pub recent_change_sets: BTreeMap<editor_model::ids::DocumentPath, Vec<ChangeSetSummary>>,
    // H2.5 Block A — session-owned runtime buses
    pub command_bus: LinearBus,
    pub event_bus: LinearBus,
    pub actuator_outputs: ActuatorBus,
    pub hot_reload_requests: Vec<HotReloadRequest>,
    pub play_mode_request: Option<PlayModeRequest>,
}

impl FakeSession {
    /// Construct a fully-empty FakeSession (all maps/deques empty, all options None).
    pub fn new() -> Self {
        Self::default()
    }
}

// ─── EditorSessionPort impl for FakeSession ─────────────────────────────────
//
// Provides panic defaults for all methods. Tests that need custom behavior
// implement the trait on their own wrapper struct and override specific methods.

impl editor_model::SceneSessionPort for FakeSession {
    fn scene_state_mut(&mut self, path: &editor_model::ids::DocumentPath) -> &mut editor_model::SceneSessionState {
        self.scene_states
            .entry(path.clone())
            .or_insert_with(editor_model::SceneSessionState::default)
    }
    fn scene_state(&self, path: &editor_model::ids::DocumentPath) -> Option<&editor_model::SceneSessionState> {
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
    fn recent_change_sets_for(&self, scene_path: &editor_model::ids::DocumentPath) -> Vec<editor_model::ChangeSetSummary> {
        self.recent_change_sets
            .get(scene_path)
            .cloned()
            .unwrap_or_default()
    }
    fn all_recent_change_sets(&self) -> Vec<editor_model::ChangeSetSummary> {
        self.recent_change_sets
            .values()
            .flatten()
            .cloned()
            .collect()
    }
    fn active_document_path(&self) -> Option<&editor_model::ids::DocumentPath> {
        None
    }
    fn push_recent_change_set(
        &mut self,
        scene_path: &editor_model::ids::DocumentPath,
        summary: editor_model::ChangeSetSummary,
    ) {
        self.recent_change_sets
            .entry(scene_path.clone())
            .or_insert_with(Vec::new)
            .push(summary);
    }
    fn world_state_mut(&mut self, path: &editor_model::ids::DocumentPath) -> &mut editor_model::WorldSessionState {
        self.world_states
            .entry(path.clone())
            .or_insert_with(editor_model::WorldSessionState::default)
    }
    fn world_state(&self, path: &editor_model::ids::DocumentPath) -> Option<&editor_model::WorldSessionState> {
        self.world_states.get(path)
    }
}

impl editor_model::AssetSessionPort for FakeSession {
    fn asset_state_mut(&mut self, path: &editor_model::ids::DocumentPath) -> &mut editor_model::AssetSessionState {
        self.asset_states
            .entry(path.clone())
            .or_insert_with(editor_model::AssetSessionState::default)
    }
    fn asset_state(&self, path: &editor_model::ids::DocumentPath) -> Option<&editor_model::AssetSessionState> {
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
    fn logic_state_mut(&mut self, path: &editor_model::ids::DocumentPath) -> &mut editor_model::LogicSessionState {
        self.logic_states
            .entry(path.clone())
            .or_insert_with(editor_model::LogicSessionState::default)
    }
    fn logic_state(&self, path: &editor_model::ids::DocumentPath) -> Option<&editor_model::LogicSessionState> {
        self.logic_states.get(path)
    }
    fn logic_activation_ring_mut(
        &mut self,
    ) -> &mut std::collections::VecDeque<editor_model::LogicActivationEvent> {
        &mut self.logic_activation_ring
    }
    fn logic_activation_ring(
        &self,
    ) -> &std::collections::VecDeque<editor_model::LogicActivationEvent> {
        &self.logic_activation_ring
    }
}

impl editor_model::RuntimeSessionPort for FakeSession {
    fn preview_inspector_mut(&mut self) -> &mut editor_model::PreviewInspectorState {
        &mut self.preview_inspector
    }
    fn preview_inspector(&self) -> &editor_model::PreviewInspectorState {
        &self.preview_inspector
    }
    fn source_files_mut(&mut self) -> &mut editor_model::SourceFilesCache {
        &mut self.source_files
    }
    fn source_files(&self) -> &editor_model::SourceFilesCache {
        &self.source_files
    }
    fn tunable_baselines_mut(&mut self) -> &mut BTreeMap<String, serde_json::Value> {
        &mut self.tunable_baselines
    }
    fn tunable_baselines(&self) -> &BTreeMap<String, serde_json::Value> {
        &self.tunable_baselines
    }
    fn last_rebuild_cause_mut(&mut self) -> &mut Option<editor_model::RebuildCause> {
        &mut self.last_rebuild_cause
    }
    fn last_rebuild_cause(&self) -> Option<&editor_model::RebuildCause> {
        self.last_rebuild_cause.as_ref()
    }
    fn pending_causality_edges_mut(
        &mut self,
    ) -> &mut BTreeMap<editor_model::StableId, Vec<editor_model::CausalityEdge>> {
        &mut self.pending_causality_edges
    }
    fn runtime_delta_buffer_mut(
        &mut self,
    ) -> &mut std::collections::VecDeque<editor_model::RuntimeDelta> {
        &mut self.runtime_delta_buffer
    }
    fn runtime_delta_buffer(
        &self,
    ) -> &std::collections::VecDeque<editor_model::RuntimeDelta> {
        &self.runtime_delta_buffer
    }
    fn runtime_command_bus_mut(&mut self) -> &mut editor_model::runtime::LinearBus {
        &mut self.command_bus
    }
    fn runtime_event_bus_mut(&mut self) -> &mut editor_model::runtime::LinearBus {
        &mut self.event_bus
    }
    fn runtime_actuator_outputs_mut(&mut self) -> &mut editor_model::runtime::ActuatorBus {
        &mut self.actuator_outputs
    }
    fn runtime_hot_reload_requests_mut(
        &mut self,
    ) -> &mut Vec<editor_model::runtime::HotReloadRequest> {
        &mut self.hot_reload_requests
    }
    fn runtime_play_mode_request_mut(
        &mut self,
    ) -> &mut Option<editor_model::runtime::PlayModeRequest> {
        &mut self.play_mode_request
    }
    fn runtime_play_mode_request(&self) -> Option<&editor_model::runtime::PlayModeRequest> {
        self.play_mode_request.as_ref()
    }
}
// ─── FakeSessionWithDefaults ─────────────────────────────────────────────────

/// A `FakeSession` newtype wrapper that implements `EditorSessionPort`
/// by forwarding to the inner `FakeSession`'s own impl.
///
/// Tests that don't need to override any method can use this directly:
///
/// ```ignore
/// let session = support::FakeSessionWithDefaults(support::FakeSession::new());
/// let arc = Arc::new(Mutex::new(session));
/// ```
///
/// Since `FakeSession` itself now implements `EditorSessionPort` with sensible
/// defaults, this wrapper just forwards all calls to it.
#[derive(Debug, Default)]
pub struct FakeSessionWithDefaults(pub FakeSession);

impl std::ops::Deref for FakeSessionWithDefaults {
    type Target = FakeSession;
    fn deref(&self) -> &FakeSession {
        &self.0
    }
}

impl std::ops::DerefMut for FakeSessionWithDefaults {
    fn deref_mut(&mut self) -> &mut FakeSession {
        &mut self.0
    }
}

impl editor_model::SceneSessionPort for FakeSessionWithDefaults {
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

impl editor_model::AssetSessionPort for FakeSessionWithDefaults {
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

impl editor_model::LogicSessionPort for FakeSessionWithDefaults {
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

impl editor_model::RuntimeSessionPort for FakeSessionWithDefaults {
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
        self.0.runtime_delta_buffer_mut()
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
