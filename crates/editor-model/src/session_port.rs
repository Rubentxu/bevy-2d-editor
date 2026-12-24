//! EditorSessionPort — abstraction over `EditorSession` for cross-crate access.
//!
//! `editor-core` (Bevy systems) cannot import `editor-application` (per ADR-0031/0032
//! dep direction: `editor-application → editor-core`, never the reverse). To give
//! `editor-core` a way to read/write the session-owned sub-state, this trait lives in
//! `editor-model` (which `editor-core` can import) and `editor-application` provides
//! the concrete impl for its own `EditorSession`.
//!
//! ## Pattern (v0.88 PR B / v0.90 PR1)
//!
//! ```text
//!   editor-core (Bevy systems)
//!        │ uses editor_model::ports::with_session_mut(|s| { ... })
//!        ▼
//!   editor-model::ports (the trait + thread_local registry)
//!        │ dyn EditorSessionPort
//!        ▼
//!   editor-application::EditorSession (impl EditorSessionPort for EditorSession)
//! ```
//!
//! The thread_local registry holds `Arc<Mutex<dyn EditorSessionPort>>` (NOT the
//! concrete `EditorSession`) so `editor-model` does not need to know about
//! `editor-application`'s types.

use crate::causality::CausalityEdge;
use crate::ids::StableId;
use crate::rebuild_cause::RebuildCause;
use crate::runtime_delta::RuntimeDelta;
use std::collections::{BTreeMap, VecDeque};

/// Application-level port to `EditorSession` for editor-core (Bevy systems) and
/// any other crate that cannot import `editor-application`.
///
/// `editor-application` provides the impl. The trait is object-safe (`dyn
/// EditorSessionPort` is valid) so the global registry in
/// `editor_model::ports` can hold a type-erased session.
///
/// `Send` supertrait (TASK-278): the session already lives behind
/// `Arc<Mutex<dyn EditorSessionPort>>` shared between the JS boundary
/// and Bevy systems, so implementors must be `Send` for the
/// `CompositionRoot` holding it to be `Send + Sync` (a Bevy
/// `Resource`). `Sync` is not required: the `Mutex` provides the
/// synchronization, so `dyn EditorSessionPort` need only be `Send`.
pub trait EditorSessionPort: Send {
    /// Scene session state (per scene path).
    fn scene_state_mut(&mut self, path: &str) -> &mut crate::session::SceneSessionState;

    /// Currently-focused scene (H2.3 — collapses SCENE_DOC + OPERATION_LOG +
    /// DIRTY_FLAG thread-locals into one ADT slot on the session).
    ///
    /// Replaces the three coupled invariants that previously lived as
    /// thread_locals in `editor-bevy::scene_session` and `editor-bevy::scene_state`.
    fn active_scene_mut(&mut self) -> &mut crate::scene_focus::SceneFocus;

    /// Currently-focused scene asset (H2.4).
    ///
    /// Replaces the `SCENE_ASSET_DOC` + `ASSET_OPERATION_LOG` thread_locals
    /// in `editor-bevy::asset_state`. Per-path caches (body_cache,
    /// resync_reports, validation_issues) live in `AssetSessionState` and are
    /// accessed via `asset_state_mut(path)`.
    fn active_asset_mut(&mut self) -> &mut crate::asset_focus::AssetFocus;

    /// Asset session state (per asset path).
    fn asset_state_mut(&mut self, path: &str) -> &mut crate::session::AssetSessionState;

    /// Logic session state (per logic graph path).
    fn logic_state_mut(&mut self, path: &str) -> &mut crate::session::LogicSessionState;

    /// World session state (per world path).
    fn world_state_mut(&mut self, path: &str) -> &mut crate::session::WorldSessionState;

    /// Preview inspector state (FPS, mapping, provenance, last rebuild cause).
    fn preview_inspector_mut(&mut self) -> &mut crate::session::PreviewInspectorState;

    /// Source files cache.
    fn source_files_mut(&mut self) -> &mut crate::session::SourceFilesCache;

    /// Recent change-set summaries per scene path (capped at 50 per scene).
    fn recent_change_sets_for(&self, scene_path: &str) -> Vec<crate::session::ChangeSetSummary>;

    /// All recent change-set summaries across all scene paths (v0.91 PR1).
    /// Returns a flattened Vec of the entries from every scene's buffer,
    /// most recent first within each buffer. Used by the `get_change_set_summaries`
    /// WASM export to power the ApplyBackPanel's "Recent History" view.
    fn all_recent_change_sets(&self) -> Vec<crate::session::ChangeSetSummary>;

    /// Returns the path of the active document, if any.
    ///
    /// Used by `poll_recent_change_sets_system` to route summaries to the
    /// correct per-scene buffer instead of the hardcoded "_default" path.
    fn active_document_path(&self) -> Option<&str>;

    /// Push a `ChangeSetSummary` to the per-scene buffer (v0.91 PR1).
    ///
    /// Called by the `poll_recent_change_sets` Bevy system in editor-core after
    /// each successful `TransactionKernel::apply_atomic` (or directly from tests).
    /// The buffer is capped at 50 entries per scene path; the oldest entry is
    /// evicted on overflow.
    fn push_recent_change_set(
        &mut self,
        scene_path: &str,
        summary: crate::session::ChangeSetSummary,
    );

    /// Logic activation ring (capped at 64).
    fn logic_activation_ring_mut(
        &mut self,
    ) -> &mut VecDeque<crate::logic_activation::LogicActivationEvent>;

    /// Authoring baselines captured at `PlayModeEnter`.
    ///
    /// Map key is a stable identifier for the (instance, component, field) triple.
    /// Map value is the JSON value of the field at authoring time.
    fn tunable_baselines_mut(&mut self) -> &mut BTreeMap<String, serde_json::Value>;

    /// Last recorded rebuild cause (spec §6 D3/D7).
    fn last_rebuild_cause_mut(&mut self) -> &mut Option<RebuildCause>;

    /// Pending causality edges collected during a preview rebuild.
    ///
    /// Keyed by target `StableId`; drained and applied to `PreviewProvenance`
    /// at the end of each rebuild.
    fn pending_causality_edges_mut(&mut self) -> &mut BTreeMap<StableId, Vec<CausalityEdge>>;

    /// Runtime deltas captured on `PlayModeExit`. Ring capped at 64.
    fn runtime_delta_buffer_mut(&mut self) -> &mut VecDeque<RuntimeDelta>;

    // ─── H2.5 Block A — session-owned runtime buses ────────────────────────
    // These replace the thread-local COMMAND_BUS, EVENT_BUS, ACTUATOR_OUTPUT_BUS,
    // HOT_RELOAD_BUS, and PLAY_MODE_REQUEST in editor-bevy.

    /// Mutable access to the command bus owned by EditorSession.
    fn runtime_command_bus_mut(&mut self) -> &mut crate::runtime::LinearBus;

    /// Mutable access to the event bus owned by EditorSession.
    fn runtime_event_bus_mut(&mut self) -> &mut crate::runtime::LinearBus;

    /// Mutable access to the actuator output bus owned by EditorSession.
    fn runtime_actuator_outputs_mut(&mut self) -> &mut crate::runtime::ActuatorBus;

    /// Drain all pending hot-reload requests.
    fn runtime_hot_reload_requests_mut(&mut self) -> &mut Vec<crate::runtime::HotReloadRequest>;

    /// Drain the pending play-mode request.
    fn runtime_play_mode_request_mut(&mut self) -> &mut Option<crate::runtime::PlayModeRequest>;

    // Future v0.90 PRs add more methods:
    // - scene_state_mut(path) -> &mut SceneSessionState
    // - asset_state_mut(path) -> &mut AssetSessionState
    // - logic_state_mut(path) -> &mut LogicSessionState
    // - preview_inspector_mut() -> &mut PreviewInspectorState
    // - source_files_mut() -> &mut SourceFilesCache
    // - recent_change_sets_for(scene_path) -> Vec<ChangeSetSummary>
}
