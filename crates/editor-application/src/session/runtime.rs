//! Runtime domain (TASK-339): the preview inspector + source-file cache,
//! the play-mode delta buffer / tunable baselines / session-owned buses,
//! and the pending causality edges live here, behind [`RuntimeDomain`].
//!
//! `EditorSession` only composes one `RuntimeDomain`; the
//! [`RuntimeSessionPort`](editor_model::RuntimeSessionPort) impl below
//! delegates straight to this domain. Changing runtime-domain state touches
//! this file only (TASK-339 AC2).

use std::collections::{BTreeMap, VecDeque};

use editor_model::causality::CausalityEdge;
use editor_model::runtime::{ActuatorBus, HotReloadRequest, LinearBus, PlayModeRequest};
use editor_model::RebuildCause;
use editor_model::RuntimeSessionPort;
use editor_model::StableId;

use crate::session::EditorSession;
use crate::RuntimeDelta;

/// Session state for the runtime preview inspector and source-file cache.
///
/// Groups the preview inspector (live runtime data) with the source-file
/// contents cache, both of which are read frequently during play-mode.
#[derive(Debug, Clone, Default)]
pub struct PreviewSessionState {
    /// Live runtime metrics, ID mapping, and provenance.
    pub preview_inspector: editor_model::PreviewInspectorState,
    /// In-memory contents of source files (keyed by project-relative path).
    pub source_files: editor_model::SourceFilesCache,
}

impl PreviewSessionState {
    /// Construct a default preview state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a reference to the preview inspector state.
    pub fn preview_inspector(&self) -> &editor_model::PreviewInspectorState {
        &self.preview_inspector
    }

    /// Returns a mutable reference to the preview inspector state.
    pub fn preview_inspector_mut(&mut self) -> &mut editor_model::PreviewInspectorState {
        &mut self.preview_inspector
    }

    /// Returns a reference to the source files cache.
    pub fn source_files(&self) -> &editor_model::SourceFilesCache {
        &self.source_files
    }

    /// Returns a mutable reference to the source files cache.
    pub fn source_files_mut(&mut self) -> &mut editor_model::SourceFilesCache {
        &mut self.source_files
    }

    /// Returns the last rebuild cause recorded by §6.
    pub fn last_rebuild_cause(&self) -> Option<&RebuildCause> {
        self.preview_inspector.last_rebuild_cause.as_ref()
    }

    /// Records a rebuild cause (§6).
    pub fn set_last_rebuild_cause(&mut self, cause: RebuildCause) {
        self.preview_inspector.last_rebuild_cause = Some(cause);
    }
}

/// Session state for play-mode runtime data.
///
/// Groups the runtime delta buffer (play-mode apply-back) with the tunable
/// baselines captured on PlayModeEnter. H2.5 Block A also owns the command
/// bus, event bus, actuator output bus, and pending hot-reload/play-mode
/// requests here so EditorSession (not thread-local) is the single owner.
#[derive(Debug, Clone, Default)]
pub struct RuntimeSessionState {
    /// Runtime delta buffer for play-mode apply-back (capped at RUNTIME_DELTA_BUFFER_CAP).
    pub runtime_delta_buffer: VecDeque<RuntimeDelta>,
    /// Baseline values for Tunable fields, captured on PlayModeEnter.
    /// Key = composite `"instance_id|component_type_id|field_path"`.
    pub tunable_baselines: BTreeMap<String, serde_json::Value>,
    /// H2.5 Block A — command bus owned by the session (replaces COMMAND_BUS thread-local).
    pub command_bus: LinearBus,
    /// H2.5 Block A — event bus owned by the session (replaces EVENT_BUS thread-local).
    pub event_bus: LinearBus,
    /// H2.5 Block A — actuator output queue owned by the session.
    pub actuator_outputs: ActuatorBus,
    /// H2.5 Block A — pending hot-reload requests to process.
    pub hot_reload_requests: Vec<HotReloadRequest>,
    /// H2.5 Block A — pending play-mode request (enter/exit).
    pub play_mode_request: Option<PlayModeRequest>,
}

impl RuntimeSessionState {
    /// Construct with capacity pre-allocated for the delta buffer.
    pub fn new() -> Self {
        Self {
            runtime_delta_buffer: VecDeque::with_capacity(
                crate::runtime_delta::RUNTIME_DELTA_BUFFER_CAP,
            ),
            tunable_baselines: BTreeMap::new(),
            command_bus: LinearBus::new(),
            event_bus: LinearBus::new(),
            actuator_outputs: ActuatorBus::new(),
            hot_reload_requests: Vec::new(),
            play_mode_request: None,
        }
    }

    // ─── Runtime delta buffer ────────────────────────────────────────────────

    /// Returns a reference to the delta buffer.
    pub fn runtime_delta_buffer(&self) -> &VecDeque<RuntimeDelta> {
        &self.runtime_delta_buffer
    }

    /// Returns a mutable reference to the delta buffer, with cap enforcement.
    pub fn runtime_delta_buffer_mut(&mut self) -> &mut VecDeque<RuntimeDelta> {
        while self.runtime_delta_buffer.len() > crate::runtime_delta::RUNTIME_DELTA_BUFFER_CAP {
            self.runtime_delta_buffer.pop_front();
        }
        &mut self.runtime_delta_buffer
    }

    // ─── Tunable baselines ───────────────────────────────────────────────────

    /// Capture the authoring baseline for every field marked Tunable.
    pub fn snapshot_tunable_baselines(&mut self, baselines: BTreeMap<String, serde_json::Value>) {
        self.tunable_baselines = baselines;
    }

    /// Returns a reference to the tunable baselines map.
    pub fn tunable_baselines(&self) -> &BTreeMap<String, serde_json::Value> {
        &self.tunable_baselines
    }

    /// Returns a mutable reference to the tunable baselines map.
    pub fn tunable_baselines_mut(&mut self) -> &mut BTreeMap<String, serde_json::Value> {
        &mut self.tunable_baselines
    }

    /// Clear all tunable baselines.
    pub fn clear_tunable_baselines(&mut self) {
        self.tunable_baselines.clear();
    }

    // ─── H2.5 Block A — session-owned runtime buses ──────────────────────────

    /// Returns a mutable reference to the command bus.
    pub fn command_bus_mut(&mut self) -> &mut LinearBus {
        &mut self.command_bus
    }

    /// Returns a mutable reference to the event bus.
    pub fn event_bus_mut(&mut self) -> &mut LinearBus {
        &mut self.event_bus
    }

    /// Returns a mutable reference to the actuator output bus.
    pub fn actuator_outputs_mut(&mut self) -> &mut ActuatorBus {
        &mut self.actuator_outputs
    }

    /// Drain and return all pending hot-reload requests.
    pub fn drain_hot_reload_requests(&mut self) -> Vec<HotReloadRequest> {
        std::mem::take(&mut self.hot_reload_requests)
    }

    /// Drain and return the pending play-mode request.
    pub fn drain_play_mode_request(&mut self) -> Option<PlayModeRequest> {
        self.play_mode_request.take()
    }
}

/// Runtime domain aggregate (TASK-339): preview/source-files, play-mode
/// runtime state, and the pending causality edges collected during a
/// preview rebuild (drained and applied at the end of each rebuild).
#[derive(Debug, Clone, Default)]
pub(crate) struct RuntimeDomain {
    preview: PreviewSessionState,
    runtime: RuntimeSessionState,
    pending_causality_edges: BTreeMap<StableId, Vec<CausalityEdge>>,
}

impl RuntimeDomain {
    /// Construct a runtime domain with the delta buffer pre-allocated.
    pub(crate) fn new() -> Self {
        Self {
            preview: PreviewSessionState::new(),
            runtime: RuntimeSessionState::new(),
            pending_causality_edges: BTreeMap::new(),
        }
    }

    /// Preview inspector state.
    pub(crate) fn preview_inspector(&self) -> &editor_model::PreviewInspectorState {
        self.preview.preview_inspector()
    }

    /// Mutable preview inspector state.
    pub(crate) fn preview_inspector_mut(&mut self) -> &mut editor_model::PreviewInspectorState {
        self.preview.preview_inspector_mut()
    }

    /// Source-files cache.
    pub(crate) fn source_files(&self) -> &editor_model::SourceFilesCache {
        self.preview.source_files()
    }

    /// Mutable source-files cache.
    pub(crate) fn source_files_mut(&mut self) -> &mut editor_model::SourceFilesCache {
        self.preview.source_files_mut()
    }

    /// Last rebuild cause recorded by §6.
    pub(crate) fn last_rebuild_cause(&self) -> Option<&RebuildCause> {
        self.preview.last_rebuild_cause()
    }

    /// Record a rebuild cause (§6).
    pub(crate) fn set_last_rebuild_cause(&mut self, cause: RebuildCause) {
        self.preview.set_last_rebuild_cause(cause);
    }

    /// Mutable last-rebuild-cause slot (port surface).
    pub(crate) fn last_rebuild_cause_mut(&mut self) -> &mut Option<RebuildCause> {
        &mut self.preview.preview_inspector.last_rebuild_cause
    }

    /// Runtime delta buffer.
    pub(crate) fn runtime_delta_buffer(&self) -> &VecDeque<RuntimeDelta> {
        self.runtime.runtime_delta_buffer()
    }

    /// Mutable runtime delta buffer, with cap enforcement.
    pub(crate) fn runtime_delta_buffer_mut(&mut self) -> &mut VecDeque<RuntimeDelta> {
        self.runtime.runtime_delta_buffer_mut()
    }

    /// Capture the authoring baseline for every field marked Tunable.
    pub(crate) fn snapshot_tunable_baselines(
        &mut self,
        baselines: BTreeMap<String, serde_json::Value>,
    ) {
        self.runtime.snapshot_tunable_baselines(baselines);
    }

    /// Tunable baselines map.
    pub(crate) fn tunable_baselines(&self) -> &BTreeMap<String, serde_json::Value> {
        self.runtime.tunable_baselines()
    }

    /// Mutable tunable baselines map.
    pub(crate) fn tunable_baselines_mut(&mut self) -> &mut BTreeMap<String, serde_json::Value> {
        self.runtime.tunable_baselines_mut()
    }

    /// Clear all tunable baselines.
    pub(crate) fn clear_tunable_baselines(&mut self) {
        self.runtime.clear_tunable_baselines();
    }

    /// Mutable command bus.
    pub(crate) fn command_bus_mut(&mut self) -> &mut LinearBus {
        self.runtime.command_bus_mut()
    }

    /// Mutable event bus.
    pub(crate) fn event_bus_mut(&mut self) -> &mut LinearBus {
        self.runtime.event_bus_mut()
    }

    /// Mutable actuator output bus.
    pub(crate) fn actuator_outputs_mut(&mut self) -> &mut ActuatorBus {
        self.runtime.actuator_outputs_mut()
    }

    /// Mutable pending hot-reload requests.
    pub(crate) fn hot_reload_requests_mut(&mut self) -> &mut Vec<HotReloadRequest> {
        &mut self.runtime.hot_reload_requests
    }

    /// Mutable pending play-mode request slot.
    pub(crate) fn play_mode_request_mut(&mut self) -> &mut Option<PlayModeRequest> {
        &mut self.runtime.play_mode_request
    }

    /// Pending play-mode request, if any.
    pub(crate) fn play_mode_request(&self) -> Option<&PlayModeRequest> {
        self.runtime.play_mode_request.as_ref()
    }

    /// Mutable pending causality edges map.
    pub(crate) fn pending_causality_edges_mut(
        &mut self,
    ) -> &mut BTreeMap<StableId, Vec<CausalityEdge>> {
        &mut self.pending_causality_edges
    }
}

impl RuntimeSessionPort for EditorSession {
    fn preview_inspector_mut(&mut self) -> &mut editor_model::PreviewInspectorState {
        self.runtime.preview_inspector_mut()
    }

    fn preview_inspector(&self) -> &editor_model::PreviewInspectorState {
        self.runtime.preview_inspector()
    }

    fn source_files_mut(&mut self) -> &mut editor_model::SourceFilesCache {
        self.runtime.source_files_mut()
    }

    fn source_files(&self) -> &editor_model::SourceFilesCache {
        self.runtime.source_files()
    }

    fn tunable_baselines_mut(&mut self) -> &mut BTreeMap<String, serde_json::Value> {
        self.runtime.tunable_baselines_mut()
    }

    fn tunable_baselines(&self) -> &BTreeMap<String, serde_json::Value> {
        self.runtime.tunable_baselines()
    }

    fn last_rebuild_cause_mut(&mut self) -> &mut Option<RebuildCause> {
        self.runtime.last_rebuild_cause_mut()
    }

    fn last_rebuild_cause(&self) -> Option<&RebuildCause> {
        self.runtime.last_rebuild_cause()
    }

    fn pending_causality_edges_mut(&mut self) -> &mut BTreeMap<StableId, Vec<CausalityEdge>> {
        self.runtime.pending_causality_edges_mut()
    }

    fn runtime_delta_buffer_mut(&mut self) -> &mut VecDeque<RuntimeDelta> {
        self.runtime.runtime_delta_buffer_mut()
    }

    fn runtime_delta_buffer(&self) -> &VecDeque<RuntimeDelta> {
        self.runtime.runtime_delta_buffer()
    }

    fn runtime_command_bus_mut(&mut self) -> &mut editor_model::runtime::LinearBus {
        self.runtime.command_bus_mut()
    }

    fn runtime_event_bus_mut(&mut self) -> &mut editor_model::runtime::LinearBus {
        self.runtime.event_bus_mut()
    }

    fn runtime_actuator_outputs_mut(&mut self) -> &mut editor_model::runtime::ActuatorBus {
        self.runtime.actuator_outputs_mut()
    }

    fn runtime_hot_reload_requests_mut(
        &mut self,
    ) -> &mut Vec<editor_model::runtime::HotReloadRequest> {
        self.runtime.hot_reload_requests_mut()
    }

    fn runtime_play_mode_request_mut(
        &mut self,
    ) -> &mut Option<editor_model::runtime::PlayModeRequest> {
        self.runtime.play_mode_request_mut()
    }

    fn runtime_play_mode_request(&self) -> Option<&editor_model::runtime::PlayModeRequest> {
        self.runtime.play_mode_request()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_domain_causality_edges_are_runtime_owned() {
        let mut domain = RuntimeDomain::new();
        let key = StableId::new("entity-1");
        domain
            .pending_causality_edges_mut()
            .entry(key)
            .or_default()
            .push(CausalityEdge {
                edge_kind: editor_model::causality::CausalityEdgeKind::Definition,
                target_stable_id: "entity-1".to_string(),
            });
        assert_eq!(domain.pending_causality_edges_mut().len(), 1);
    }
}
