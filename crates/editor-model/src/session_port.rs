//! Session ports by sub-state (TASK-282) — typed domain access to `EditorSession`.
//!
//! `editor-bevy` (Bevy systems) cannot import `editor-application` (per ADR-0031/0032
//! dep direction: `editor-application → editor-bevy`, never the reverse). To give
//! `editor-bevy` a way to read/write the session-owned sub-state, these traits live in
//! `editor-model` (which `editor-bevy` can import) and `editor-application` provides
//! the concrete impls for its own `EditorSession`.
//!
//! ## Split by sub-state (TASK-282)
//!
//! Before TASK-282 a single `EditorSessionPort` pass-through exposed every
//! sub-state through `&mut` accessors, so any consumer that needed one map
//! also received mutable access to all the others (connascence of execution
//! and identity). The port is now four domain-scoped traits:
//!
//! | Port | Sub-state owned |
//! |------|-----------------|
//! | [`SceneSessionPort`] | per-scene map + focused scene (derived) + recent change sets + world states |
//! | [`AssetSessionPort`] | per-asset map + focused asset (derived) |
//! | [`LogicSessionPort`] | per-logic-graph map + logic activation ring |
//! | [`RuntimeSessionPort`] | preview inspector, source files, tunable baselines, causality edges, runtime deltas, session-owned buses |
//! | [`PendingChangeSetsSessionPort`] | session-wide pending ChangeWorkbench ChangeSets awaiting approval (TASK-401; deliberately outside the `EditorSessionPort` composite — the wasm choke point holds the concrete session) |
//!
//! [`EditorSessionPort`] is the composite of the four (supertraits only, blanket
//! impl) kept for the border registry: the `CompositionRoot` stores one
//! `Arc<Mutex<dyn EditorSessionPort>>`, and callers that need a single domain
//! downcast through `CompositionRoot::with_scene_mut` / `with_asset_mut` /
//! `with_logic_mut` / `with_runtime_mut` (and read-only counterparts), receiving
//! only `&mut dyn SceneSessionPort` etc. — never the whole session.
//!
//! Each sub-port also offers intent-shaped operations (`focus_scene`,
//! `push_hot_reload_request`, `take_runtime_play_mode_request`, …) and shared
//! getters, so read-mostly and single-transition consumers do not need `&mut`
//! access to internals at all. The remaining `*_mut` accessors are the
//! deliberate mutation surface of that one domain.
//!
//! ## Focus derivation (TASK-282)
//!
//! The focused scene/asset are *derived* from the per-path maps
//! ([`SceneSessionState::focus`](crate::session::SceneSessionState::focus) /
//! [`AssetSessionState::focus`](crate::session::AssetSessionState::focus)):
//! the session stores only the focused *path* (the scene id / asset logical
//! path) next to the map, and `focused_scene_mut` / `focused_asset_mut`
//! resolve into that map entry. There is no second stored copy of the
//! focused document/log to diverge from the per-path cache.
//!
//! Focused-path getters return an owned `DocumentPath`: the lookup key must not
//! borrow the session while a `&mut` entry is being created for it.
//!
//! All four sub-traits are object-safe (`dyn SceneSessionPort` is valid) and
//! `Send` supertraits (TASK-278): the session already lives behind
//! `Arc<Mutex<dyn EditorSessionPort>>` shared between the JS boundary and
//! Bevy systems, so implementors must be `Send` for the `CompositionRoot`
//! holding it to be `Send + Sync` (a Bevy `Resource`). `Sync` is not
//! required: the `Mutex` provides the synchronization.

use crate::causality::CausalityEdge;
use crate::ids::{DocumentPath, StableId};
use crate::rebuild_cause::RebuildCause;
use crate::runtime_delta::RuntimeDelta;
use std::collections::{BTreeMap, VecDeque};

// ─────────────────────────────────────────────────────────────────────────────
// Scene sub-state
// ─────────────────────────────────────────────────────────────────────────────

/// Scene domain of the editor session: per-scene state keyed by path, the
/// focused scene (derived from that map), the ChangeWorkbench recent-history
/// buffers, the active-document selection path used to route those buffers,
/// and per-world state (worlds are scene-like documents).
pub trait SceneSessionPort: Send {
    /// Scene session state (per scene path), created on first write.
    fn scene_state_mut(&mut self, path: &DocumentPath) -> &mut crate::session::SceneSessionState;

    /// Scene session state (per scene path) without creating it.
    fn scene_state(&self, path: &DocumentPath) -> Option<&crate::session::SceneSessionState>;

    /// Focused scene document/log/dirty slot for `path` (create-on-write).
    fn scene_focus_mut(&mut self, path: &DocumentPath) -> &mut crate::scene_focus::SceneFocus {
        &mut self.scene_state_mut(path).focus
    }

    /// Owned key of the currently focused scene (its document's scene id),
    /// or `None` when no scene is focused.
    fn focused_scene_path(&self) -> Option<DocumentPath>;

    /// Focused scene slot, derived from the per-scene map. `None` when no
    /// scene is focused.
    fn focused_scene(&self) -> Option<&crate::scene_focus::SceneFocus> {
        self.focused_scene_path()
            .as_ref()
            .and_then(|p| self.scene_state(p))
            .map(|s| &s.focus)
    }

    /// Mutable focused scene slot. `None` when no scene is focused — use
    /// [`Self::focus_scene`] to establish a focus.
    fn focused_scene_mut(&mut self) -> Option<&mut crate::scene_focus::SceneFocus> {
        let path = self.focused_scene_path()?;
        Some(self.scene_focus_mut(&path))
    }

    /// One coherent observation of the focused scene (TASK-438): the
    /// focused slot's single-read pair (document snapshot + revision
    /// token, see
    /// [`SceneFocus::observe`](crate::scene_focus::SceneFocus::observe)),
    /// so consumers never bracket separate snapshot/revision reads
    /// across a possible mutation. With nothing focused it returns
    /// the explicit empty pair `(None, "0:")`, matching what the
    /// legacy separate reads report.
    fn focused_scene_observation(&self) -> crate::scene_focus::SceneFocusObservation {
        self.focused_scene()
            .map(|focus| focus.observe())
            .unwrap_or_else(crate::scene_focus::SceneFocusObservation::empty)
    }

    /// Focus `focus` (keyed by its document's scene id) and make it the
    /// focused scene. `SceneFocus::Empty` / `Unfocused` unfocuses.
    ///
    /// TASK-437: establishing a focus stamps its revision counter above
    /// the per-path `SceneSessionState::observation_revision` floor and
    /// records the stamped value back as the new floor, so refocusing or
    /// reloading the same scene in this session — even through a slot
    /// value that lost its retained counter (swap drains, `Empty`
    /// resets) — never reissues an already-observed `revision_token()`.
    /// Write-backs via [`Self::set_focused_scene`] are not stamped: they
    /// carry the taken value whose counter only moved forward.
    fn focus_scene(&mut self, focus: crate::scene_focus::SceneFocus) {
        match &focus {
            crate::scene_focus::SceneFocus::Empty
            | crate::scene_focus::SceneFocus::Unfocused { .. } => self.unfocus_scene(),
            crate::scene_focus::SceneFocus::Focused { doc, .. } => {
                let path = DocumentPath::new(doc.scene_id.clone());
                let mut focus = focus;
                {
                    let state = self.scene_state_mut(&path);
                    focus.ensure_revision_above(state.observation_revision);
                    state.observation_revision = focus.revision();
                }
                self.focus_scene_at(&path, focus);
            }
        }
    }

    /// Write `focus` back into the currently focused scene's slot (the
    /// take/write-back companion of [`Self::take_focused_scene`]). Falls
    /// back to [`Self::focus_scene`] when nothing is focused. Unlike
    /// `focus_scene(Empty)`, an `Empty` write-back keeps the focused path.
    ///
    /// TASK-437: a `Focused` write-back syncs the per-path
    /// `observation_revision` floor up to the written-back counter (the
    /// apply/undo/redo paths move the counter while detached), so a later
    /// establishment through a counter-losing slot still stamps above
    /// every token already issued for this scene. The counter itself is
    /// not moved here — a failure restore writes back the same revision
    /// and leaves the token unchanged.
    fn set_focused_scene(&mut self, focus: crate::scene_focus::SceneFocus) {
        match self.focused_scene_path() {
            Some(path) => {
                if let crate::scene_focus::SceneFocus::Focused { revision, .. } = &focus {
                    let state = self.scene_state_mut(&path);
                    if *revision > state.observation_revision {
                        state.observation_revision = *revision;
                    }
                }
                self.focus_scene_at(&path, focus);
            }
            None => self.focus_scene(focus),
        }
    }

    /// Take the focused scene slot out (leaving `Empty` in its map entry,
    /// focused path retained) so the caller can run re-entrant work without
    /// holding the session lock, then write back via
    /// [`Self::set_focused_scene`].
    fn take_focused_scene(&mut self) -> Option<crate::scene_focus::SceneFocus> {
        let path = self.focused_scene_path()?;
        Some(std::mem::take(self.scene_focus_mut(&path)))
    }

    /// Store `focus` in the map entry for `path` and focus that path.
    ///
    /// Raw storage primitive: it does not stamp the TASK-437 observation
    /// floor. Establishing a new focus belongs in [`Self::focus_scene`]
    /// (which stamps); `focus_scene_at` is for storage, write-backs, and
    /// test fakes that store a fully-formed slot.
    fn focus_scene_at(&mut self, path: &DocumentPath, focus: crate::scene_focus::SceneFocus);

    /// Drop the scene focus (clear the focused path; the map entry remains
    /// as cache with an `Empty` focus).
    fn unfocus_scene(&mut self);

    /// Recent change-set summaries for one scene path (capped at
    /// `RECENT_CHANGE_SETS_CAP`/scope).
    fn recent_change_sets_for(
        &self,
        scene_path: &DocumentPath,
    ) -> Vec<crate::session::ChangeSetSummary>;

    /// All recent change-set summaries across all scene paths.
    fn all_recent_change_sets(&self) -> Vec<crate::session::ChangeSetSummary>;

    /// Path of the active (selected) document, if any — routes recent
    /// change-set summaries to the right per-scene buffer.
    fn active_document_path(&self) -> Option<&DocumentPath>;

    /// Push a `ChangeSetSummary` to the per-scene buffer (capped, deduped).
    fn push_recent_change_set(
        &mut self,
        scene_path: &DocumentPath,
        summary: crate::session::ChangeSetSummary,
    );

    /// World session state (per world path), created on first write.
    fn world_state_mut(&mut self, path: &DocumentPath) -> &mut crate::session::WorldSessionState;

    /// World session state (per world path) without creating it.
    fn world_state(&self, path: &DocumentPath) -> Option<&crate::session::WorldSessionState>;
}

// ─────────────────────────────────────────────────────────────────────────────
// Asset sub-state
// ─────────────────────────────────────────────────────────────────────────────

/// Asset domain of the editor session: per-asset state keyed by path and
/// the focused scene asset (derived from that map).
pub trait AssetSessionPort: Send {
    /// Asset session state (per asset path), created on first write.
    fn asset_state_mut(&mut self, path: &DocumentPath) -> &mut crate::session::AssetSessionState;

    /// Asset session state (per asset path) without creating it.
    fn asset_state(&self, path: &DocumentPath) -> Option<&crate::session::AssetSessionState>;

    /// Focused asset slot for `path` (create-on-write).
    fn asset_focus_mut(&mut self, path: &DocumentPath) -> &mut crate::asset_focus::AssetFocus {
        &mut self.asset_state_mut(path).focus
    }

    /// Owned key of the currently focused asset (its document's logical
    /// path), or `None` when no asset is focused.
    fn focused_asset_path(&self) -> Option<DocumentPath>;

    /// Focused asset slot, derived from the per-asset map.
    fn focused_asset(&self) -> Option<&crate::asset_focus::AssetFocus> {
        self.focused_asset_path()
            .as_ref()
            .and_then(|p| self.asset_state(p))
            .map(|s| &s.focus)
    }

    /// Mutable focused asset slot. `None` when no asset is focused — use
    /// [`Self::focus_asset`] to establish a focus.
    fn focused_asset_mut(&mut self) -> Option<&mut crate::asset_focus::AssetFocus> {
        let path = self.focused_asset_path()?;
        Some(self.asset_focus_mut(&path))
    }

    /// Focus `focus` (keyed by its document's logical path). An `Empty`
    /// focus unfocuses (and is returned nowhere — use
    /// [`Self::unfocus_asset`] when the taken focus is needed).
    fn focus_asset(&mut self, focus: crate::asset_focus::AssetFocus) {
        match &focus {
            crate::asset_focus::AssetFocus::Empty => {
                self.unfocus_asset();
            }
            crate::asset_focus::AssetFocus::Focused { doc, .. } => {
                let path = DocumentPath::new(doc.logical_path.clone());
                self.focus_asset_at(&path, focus);
            }
        }
    }

    /// Write `focus` back into the currently focused asset's slot; falls
    /// back to [`Self::focus_asset`] when nothing is focused.
    fn set_focused_asset(&mut self, focus: crate::asset_focus::AssetFocus) {
        match self.focused_asset_path() {
            Some(path) => self.focus_asset_at(&path, focus),
            None => self.focus_asset(focus),
        }
    }

    /// Take the focused asset slot out (focused path retained) for
    /// re-entrant work; write back via [`Self::set_focused_asset`].
    fn take_focused_asset(&mut self) -> Option<crate::asset_focus::AssetFocus> {
        let path = self.focused_asset_path()?;
        Some(std::mem::take(self.asset_focus_mut(&path)))
    }

    /// Store `focus` in the map entry for `path` and focus that path.
    fn focus_asset_at(&mut self, path: &DocumentPath, focus: crate::asset_focus::AssetFocus);

    /// Drop the asset focus, returning the taken slot (`Empty` if the
    /// focused entry was already empty, `None` if nothing was focused).
    fn unfocus_asset(&mut self) -> Option<crate::asset_focus::AssetFocus>;
}

// ─────────────────────────────────────────────────────────────────────────────
// Logic sub-state
// ─────────────────────────────────────────────────────────────────────────────

/// Logic domain of the editor session: per-logic-graph state keyed by path
/// (the editor-bevy singleton slot is the [`crate::session::LogicSessionState`]
/// entry at its `ACTIVE_LOGIC_GRAPH_PATH` key) and the logic activation ring.
pub trait LogicSessionPort: Send {
    /// Logic session state (per logic graph path), created on first write.
    fn logic_state_mut(&mut self, path: &DocumentPath) -> &mut crate::session::LogicSessionState;

    /// Logic session state (per logic graph path) without creating it.
    fn logic_state(&self, path: &DocumentPath) -> Option<&crate::session::LogicSessionState>;

    /// Logic activation ring (capped at `LOGIC_ACTIVATION_RING_CAP`).
    fn logic_activation_ring_mut(
        &mut self,
    ) -> &mut VecDeque<crate::logic_activation::LogicActivationEvent>;

    /// Logic activation ring (read-only).
    fn logic_activation_ring(&self) -> &VecDeque<crate::logic_activation::LogicActivationEvent>;
}

// ─────────────────────────────────────────────────────────────────────────────
// Runtime sub-state
// ─────────────────────────────────────────────────────────────────────────────

/// Runtime domain of the editor session: preview inspector, source-file
/// cache, play-mode tunable baselines, last rebuild cause, pending
/// causality edges, runtime deltas, and the session-owned command/event/
/// actuator buses plus pending hot-reload and play-mode requests (H2.5
/// Block A — these replaced the editor-bevy thread-local buses).
pub trait RuntimeSessionPort: Send {
    /// Preview inspector state (FPS, mapping, provenance, rebuild cause).
    fn preview_inspector_mut(&mut self) -> &mut crate::session::PreviewInspectorState;

    /// Preview inspector state (read-only).
    fn preview_inspector(&self) -> &crate::session::PreviewInspectorState;

    // ─── TASK-424: typed sprite diagnostics bridge view ─────────────────────
    //
    // Intent forms over `preview_inspector().sprite_*_diagnostics`: the
    // owning world's `SpriteDiagnostics` publisher (editor-bevy) writes
    // through the setters and the WASM probes read through the getters,
    // with JSON serialization only at that external boundary.

    /// Published sprite-image diagnostics of the preview world.
    fn sprite_image_diagnostics(&self) -> &[crate::sprite_diagnostics::SpriteImageDiagnostic] {
        &self.preview_inspector().sprite_image_diagnostics
    }

    /// Replace the published sprite-image diagnostics snapshot.
    fn set_sprite_image_diagnostics(
        &mut self,
        diagnostics: Vec<crate::sprite_diagnostics::SpriteImageDiagnostic>,
    ) {
        self.preview_inspector_mut().sprite_image_diagnostics = diagnostics;
    }

    /// Published texture-profile diagnostics of the preview world.
    fn sprite_profile_diagnostics(&self) -> &[crate::sprite_diagnostics::TextureProfileDiagnostic] {
        &self.preview_inspector().sprite_profile_diagnostics
    }

    /// Replace the published texture-profile diagnostics snapshot.
    fn set_sprite_profile_diagnostics(
        &mut self,
        diagnostics: Vec<crate::sprite_diagnostics::TextureProfileDiagnostic>,
    ) {
        self.preview_inspector_mut().sprite_profile_diagnostics = diagnostics;
    }

    /// Published sprite-material diagnostics of the preview world.
    fn sprite_material_diagnostics(
        &self,
    ) -> &[crate::sprite_diagnostics::SpriteMaterialDiagnostic] {
        &self.preview_inspector().sprite_material_diagnostics
    }

    /// Replace the published sprite-material diagnostics snapshot.
    fn set_sprite_material_diagnostics(
        &mut self,
        diagnostics: Vec<crate::sprite_diagnostics::SpriteMaterialDiagnostic>,
    ) {
        self.preview_inspector_mut().sprite_material_diagnostics = diagnostics;
    }

    /// Source files cache.
    fn source_files_mut(&mut self) -> &mut crate::session::SourceFilesCache;

    /// Source files cache (read-only).
    fn source_files(&self) -> &crate::session::SourceFilesCache;

    /// Authoring baselines captured at `PlayModeEnter`, keyed by the
    /// (instance, component, field) triple.
    fn tunable_baselines_mut(&mut self) -> &mut BTreeMap<String, serde_json::Value>;

    /// Authoring baselines (read-only).
    fn tunable_baselines(&self) -> &BTreeMap<String, serde_json::Value>;

    /// Replace the authoring baselines (intent form of
    /// `*tunable_baselines_mut() = …`).
    fn set_tunable_baselines(&mut self, baselines: BTreeMap<String, serde_json::Value>) {
        *self.tunable_baselines_mut() = baselines;
    }

    /// Clear the authoring baselines.
    fn clear_tunable_baselines(&mut self) {
        self.tunable_baselines_mut().clear();
    }

    /// Last recorded rebuild cause (spec §6 D3/D7).
    fn last_rebuild_cause_mut(&mut self) -> &mut Option<RebuildCause>;

    /// Last recorded rebuild cause (read-only).
    fn last_rebuild_cause(&self) -> Option<&RebuildCause>;

    /// Record a rebuild cause (intent form).
    fn set_last_rebuild_cause(&mut self, cause: RebuildCause) {
        *self.last_rebuild_cause_mut() = Some(cause);
    }

    /// Pending causality edges collected during a preview rebuild, keyed
    /// by target `StableId`.
    fn pending_causality_edges_mut(&mut self) -> &mut BTreeMap<StableId, Vec<CausalityEdge>>;

    /// Drain all pending causality edges at once.
    fn take_pending_causality_edges(&mut self) -> BTreeMap<StableId, Vec<CausalityEdge>> {
        std::mem::take(self.pending_causality_edges_mut())
    }

    /// Runtime deltas captured on `PlayModeExit` (ring capped at
    /// `RUNTIME_DELTA_BUFFER_CAP`).
    fn runtime_delta_buffer_mut(&mut self) -> &mut VecDeque<RuntimeDelta>;

    /// Runtime deltas (read-only).
    fn runtime_delta_buffer(&self) -> &VecDeque<RuntimeDelta>;

    /// Append one runtime delta (cap enforcement lives in
    /// `runtime_delta_buffer_mut` of the concrete session).
    fn push_runtime_delta(&mut self, delta: RuntimeDelta) {
        self.runtime_delta_buffer_mut().push_back(delta);
    }

    // ─── H2.5 Block A — session-owned runtime buses ────────────────────────

    /// Mutable access to the command bus owned by the session.
    fn runtime_command_bus_mut(&mut self) -> &mut crate::runtime::LinearBus;

    /// Mutable access to the event bus owned by the session.
    fn runtime_event_bus_mut(&mut self) -> &mut crate::runtime::LinearBus;

    /// Mutable access to the actuator output bus owned by the session.
    fn runtime_actuator_outputs_mut(&mut self) -> &mut crate::runtime::ActuatorBus;

    /// Pending hot-reload requests.
    fn runtime_hot_reload_requests_mut(&mut self) -> &mut Vec<crate::runtime::HotReloadRequest>;

    /// Queue one hot-reload request (intent form).
    fn push_hot_reload_request(&mut self, request: crate::runtime::HotReloadRequest) {
        self.runtime_hot_reload_requests_mut().push(request);
    }

    /// Drain all pending hot-reload requests.
    fn take_hot_reload_requests(&mut self) -> Vec<crate::runtime::HotReloadRequest> {
        std::mem::take(self.runtime_hot_reload_requests_mut())
    }

    /// Pending play-mode request (enter/exit).
    fn runtime_play_mode_request_mut(&mut self) -> &mut Option<crate::runtime::PlayModeRequest>;

    /// Pending play-mode request (read-only).
    fn runtime_play_mode_request(&self) -> Option<&crate::runtime::PlayModeRequest>;

    /// Set (or clear, with `None`) the pending play-mode request.
    fn set_runtime_play_mode_request(&mut self, request: Option<crate::runtime::PlayModeRequest>) {
        *self.runtime_play_mode_request_mut() = request;
    }

    /// Drain the pending play-mode request.
    fn take_runtime_play_mode_request(&mut self) -> Option<crate::runtime::PlayModeRequest> {
        self.runtime_play_mode_request_mut().take()
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Pending ChangeSets sub-state (session-wide, TASK-401)
// ─────────────────────────────────────────────────────────────────────────────

/// Session-wide pending ChangeWorkbench ChangeSets awaiting user approval
/// (ADR-0039). Unlike the four domain sub-ports above, this book is not
/// per-document state: it is the single proposal queue the wasm boundary
/// drains/approves/rejects. It is deliberately *not* a supertrait of
/// [`EditorSessionPort`]: the composite is the Bevy border view, while the
/// only consumer here is the wasm choke point holding the concrete
/// `EditorSession` (which persists the whole book to OPFS after every
/// mutation, TASK-377).
pub trait PendingChangeSetsSessionPort: Send {
    /// Pending ChangeSets awaiting approval, keyed by change-set ID.
    fn pending_change_sets_mut(
        &mut self,
    ) -> &mut BTreeMap<String, crate::pending_change_set::PendingChangeSet>;

    /// Pending ChangeSets awaiting approval (read-only).
    fn pending_change_sets(&self)
    -> &BTreeMap<String, crate::pending_change_set::PendingChangeSet>;

    /// One pending ChangeSet by ID (read-only).
    fn pending_change_set(&self, id: &str) -> Option<&crate::pending_change_set::PendingChangeSet> {
        self.pending_change_sets().get(id)
    }

    /// Queue `cs` under `id`, returning any proposal it replaces.
    fn insert_pending_change_set(
        &mut self,
        id: String,
        cs: crate::pending_change_set::PendingChangeSet,
    ) -> Option<crate::pending_change_set::PendingChangeSet> {
        self.pending_change_sets_mut().insert(id, cs)
    }

    /// Take (remove and return) the pending ChangeSet under `id`.
    fn take_pending_change_set(
        &mut self,
        id: &str,
    ) -> Option<crate::pending_change_set::PendingChangeSet> {
        self.pending_change_sets_mut().remove(id)
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Composite (border registry)
// ─────────────────────────────────────────────────────────────────────────────

/// Composite of the four sub-state ports — the whole-session view held by
/// the `CompositionRoot` border registry (`Arc<Mutex<dyn EditorSessionPort>>`).
///
/// This trait adds no methods of its own: prefer the domain-scoped
/// sub-traits (via `CompositionRoot::with_scene_mut` etc.) in new code;
/// `EditorSessionPort` remains for seams that genuinely need the whole
/// session at the JS/Bevy border. Any type implementing all four
/// sub-ports automatically implements this composite.
pub trait EditorSessionPort:
    SceneSessionPort + AssetSessionPort + LogicSessionPort + RuntimeSessionPort
{
}

impl<T> EditorSessionPort for T where
    T: SceneSessionPort + AssetSessionPort + LogicSessionPort + RuntimeSessionPort
{
}

// ─────────────────────────────────────────────────────────────────────────────
// Tests (TASK-437: session-owned observation generation)
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::SceneDocument;
    use crate::scene_focus::SceneFocus;
    use std::collections::BTreeMap;

    /// Minimal in-memory `SceneSessionPort` fake: per-path states plus the
    /// focused key, mirroring the production `SceneDomain` storage shape
    /// (unfocus drops the slot to `Empty` in its map entry, which remains).
    #[derive(Default)]
    struct FakeSession {
        states: BTreeMap<DocumentPath, crate::session::SceneSessionState>,
        focused: Option<DocumentPath>,
        worlds: BTreeMap<DocumentPath, crate::session::WorldSessionState>,
        recents: BTreeMap<DocumentPath, Vec<crate::session::ChangeSetSummary>>,
    }

    impl SceneSessionPort for FakeSession {
        fn scene_state_mut(
            &mut self,
            path: &DocumentPath,
        ) -> &mut crate::session::SceneSessionState {
            self.states.entry(path.clone()).or_default()
        }

        fn scene_state(&self, path: &DocumentPath) -> Option<&crate::session::SceneSessionState> {
            self.states.get(path)
        }

        fn focused_scene_path(&self) -> Option<DocumentPath> {
            self.focused.clone()
        }

        fn focus_scene_at(&mut self, path: &DocumentPath, focus: SceneFocus) {
            self.scene_state_mut(path).focus = focus;
            self.focused = Some(path.clone());
        }

        fn unfocus_scene(&mut self) {
            if let Some(path) = self.focused.take() {
                if let Some(state) = self.states.get_mut(&path) {
                    state.focus = SceneFocus::Empty;
                }
            }
        }

        fn recent_change_sets_for(
            &self,
            scene_path: &DocumentPath,
        ) -> Vec<crate::session::ChangeSetSummary> {
            self.recents.get(scene_path).cloned().unwrap_or_default()
        }

        fn all_recent_change_sets(&self) -> Vec<crate::session::ChangeSetSummary> {
            self.recents.values().flatten().cloned().collect()
        }

        fn active_document_path(&self) -> Option<&DocumentPath> {
            None
        }

        fn push_recent_change_set(
            &mut self,
            scene_path: &DocumentPath,
            summary: crate::session::ChangeSetSummary,
        ) {
            self.recents
                .entry(scene_path.clone())
                .or_default()
                .push(summary);
        }

        fn world_state_mut(
            &mut self,
            path: &DocumentPath,
        ) -> &mut crate::session::WorldSessionState {
            self.worlds.entry(path.clone()).or_default()
        }

        fn world_state(&self, path: &DocumentPath) -> Option<&crate::session::WorldSessionState> {
            self.worlds.get(path)
        }
    }

    fn doc(scene_id: &str) -> SceneDocument {
        SceneDocument {
            scene_id: scene_id.to_string(),
            ..SceneDocument::default()
        }
    }

    fn focused_token(session: &FakeSession) -> String {
        session
            .focused_scene()
            .map(|f| f.revision_token())
            .unwrap_or_else(|| "0:".to_string())
    }

    /// Establish a focus on `scene_id` the way production load paths do:
    /// take the current slot (or a fresh one), `focus(doc)`, then
    /// `focus_scene`.
    fn establish(session: &mut FakeSession, scene_id: &str) -> String {
        let mut focus = session.take_focused_scene().unwrap_or_default();
        focus.focus(doc(scene_id));
        session.focus_scene(focus);
        focused_token(session)
    }

    // TASK-437: port-level refocus of the same scene after
    // `unfocus_scene` (which drops the slot to `Empty`) never reissues a
    // token — including tokens issued by detached mutations whose
    // write-back synced the per-path floor.
    #[test]
    fn port_refocus_same_scene_after_unfocus_never_reuses_token() {
        let mut session = FakeSession::default();
        let first = establish(&mut session, "scene-a");
        assert_eq!(first, "1:scene-a");

        // Detached mutation + write-back (the apply/undo shape): the
        // counter moves to 2 and the floor syncs to it.
        let mut taken = session.take_focused_scene().expect("focused");
        taken
            .replace_doc(doc("scene-a"))
            .expect("replace on focused slot");
        session.set_focused_scene(taken);
        assert_eq!(focused_token(&session), "2:scene-a");

        session.unfocus_scene();
        assert_eq!(focused_token(&session), "0:");

        // Re-establish from a FRESH slot value (counter would be 1): the
        // session stamp must place it above every token issued so far.
        let second = establish(&mut session, "scene-a");
        assert_ne!(second, first);
        assert_ne!(second, "2:scene-a");
        let counter: u64 = second.split(':').next().unwrap().parse().unwrap();
        assert!(counter > 2, "stamped above last issued: {second}");
    }

    // TASK-437: a failure-restore write-back (same counter) does not move
    // the token — stamping/syncing never invents revisions.
    #[test]
    fn port_write_back_without_mutation_keeps_token() {
        let mut session = FakeSession::default();
        assert_eq!(establish(&mut session, "scene-a"), "1:scene-a");

        let taken = session.take_focused_scene().expect("focused");
        session.set_focused_scene(taken);
        assert_eq!(focused_token(&session), "1:scene-a");
    }

    // TASK-437: scene swap A -> B -> A through establishment only (the
    // swap drain drops slot values into a registry keyed by doc+log): A's
    // tokens stay strictly increasing across the round trip.
    #[test]
    fn port_scene_swap_and_return_never_reuses_token() {
        let mut session = FakeSession::default();
        let a_first = establish(&mut session, "scene-a");
        assert_eq!(a_first, "1:scene-a");

        // Drain like `swap_scene` phase 1: take + take() discards the
        // slot counter into doc+log storage outside the session map.
        let drained = session.take_focused_scene().and_then(|mut f| f.take());
        assert!(drained.is_some());

        let b_first = establish(&mut session, "scene-b");
        assert_ne!(b_first, a_first);
        assert!(b_first.ends_with(":scene-b"));

        session.unfocus_scene();
        let a_second = establish(&mut session, "scene-a");
        assert_ne!(a_second, a_first);
        let counter: u64 = a_second.split(':').next().unwrap().parse().unwrap();
        assert!(counter > 1, "A counter monotonic across swap: {a_second}");
    }

    // TASK-437: a new session legitimately restarts generation — the same
    // first token in a fresh session is the documented reset, not a bug.
    #[test]
    fn port_new_session_legitimately_resets_generation() {
        let mut first_session = FakeSession::default();
        assert_eq!(establish(&mut first_session, "scene-a"), "1:scene-a");
        first_session.unfocus_scene();
        assert_eq!(establish(&mut first_session, "scene-a"), "2:scene-a");

        let mut fresh_session = FakeSession::default();
        assert_eq!(establish(&mut fresh_session, "scene-a"), "1:scene-a");
    }

    // TASK-438: the port observation is one coherent pair from a
    // single slot read — empty when unfocused, and a reload through
    // the counter-losing fake unfocus still stamps a fresh token.
    #[test]
    fn port_observation_is_one_coherent_pair_across_reload() {
        let mut session = FakeSession::default();
        let empty = session.focused_scene_observation();
        assert!(empty.doc.is_none());
        assert_eq!(empty.revision_token, "0:");

        let first_token = establish(&mut session, "scene-a");
        let first = session.focused_scene_observation();
        assert_eq!(first.doc.as_ref().unwrap().scene_id, "scene-a");
        assert_eq!(first.revision_token, first_token);

        // Fake unfocus drops the slot to `Empty` (counter lost); the
        // TASK-437 floor stamp in `focus_scene` keeps the reload
        // observation on a never-reissued token.
        session.unfocus_scene();
        assert_eq!(
            session.focused_scene_observation(),
            crate::scene_focus::SceneFocusObservation::empty()
        );
        let second_token = establish(&mut session, "scene-a");
        let second = session.focused_scene_observation();
        assert_ne!(second.revision_token, first.revision_token);
        assert_eq!(second.revision_token, second_token);
        assert_eq!(second.doc.as_ref().unwrap().scene_id, "scene-a");
    }
}
