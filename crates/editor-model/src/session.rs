//! Session types for the Bevy 2D Editor domain model.
//!
//! These types are at the bottom of the dependency chain (`editor-model` has no
//! dependencies on `editor-bevy` or `editor-application`). Moving them here
//! breaks the `editor-application → editor-bevy → editor-application` circular
//! dependency that blocked the v0.88 `EditorSession` migration.
//!
//! ## v0.90 PR4 additions
//!
//! [`SceneSessionState`], [`AssetSessionState`], [`LogicSessionState`] are the
//! per-path sub-state types that replace the `SCENE_DOC`, `SCENE_ASSET_CATALOG`,
//! `LOGIC_GRAPH_DOC`, `ASSET_OPERATION_LOG`, and `LOGIC_OPERATION_LOG`
//! thread_locals in `editor-bevy`. The owning maps live on `EditorSession`
//! (in `editor-application::session`) and are exposed through the
//! `EditorSessionPort` trait via `scene_state_mut(path)`,
//! `asset_state_mut(path)`, and `logic_state_mut(path)` accessors that
//! create-on-write (idempotent).
//! dependency that blocked the ADR-0031 `EditorSession` migration.

pub use crate::time::Timestamp;

/// Metadata about the most recently applied change within a [`HistoryScope`].
///
/// Stored by [`TransactionKernel::apply_atomic`] after each successful apply
/// so the UI can display provenance and the scope revision stays consistent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedChangeMeta {
    /// Change set ID that was applied.
    pub change_id: String,
    /// Where the change originated.
    pub origin: crate::transaction::ChangeOrigin,
    /// Actor who authored the change (typed authorship, TASK-338).
    pub actor: crate::principal::Principal,
    /// Timestamp when the change was applied.
    pub applied_at: Timestamp,
}

/// Explicit operation-history scope for one document or domain.
///
/// ADR-0031 rule: "operation histories are scoped explicitly" — each document
/// (scene, scene asset, logic graph) has its own `HistoryScope` that survives
/// document deactivation and is only reset on explicit "forget history" actions.
///
/// [`TransactionKernel::apply_atomic`]: super::transaction::TransactionKernel::apply_atomic
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryScope {
    revision: u64,
    /// Metadata about the most recently applied change, if any.
    last_change: Option<AppliedChangeMeta>,
}

impl HistoryScope {
    /// Construct a new history scope with revision 0 and no prior change.
    pub fn new() -> Self {
        Self {
            revision: 0,
            last_change: None,
        }
    }

    /// Returns the current revision number.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Returns the next revision number and increments the stored value.
    pub fn next_revision(&mut self) -> u64 {
        let next = self.revision + 1;
        self.revision = next;
        next
    }

    /// Returns metadata about the most recently applied change, if any.
    pub fn last_change(&self) -> Option<&AppliedChangeMeta> {
        self.last_change.as_ref()
    }

    /// Record metadata about an applied change.
    ///
    /// Called by [`TransactionKernel::apply_atomic`] after a successful apply
    /// to record provenance.
    pub fn record_applied(&mut self, meta: AppliedChangeMeta) {
        self.last_change = Some(meta);
    }
}

impl Default for HistoryScope {
    fn default() -> Self {
        Self::new()
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// v0.90 PR4: Sub-state types for per-path session state.
// ─────────────────────────────────────────────────────────────────────────────
//
// These types hold the per-path session state currently scattered across
// thread_locals in editor-bevy. Each sub-state type is a `Default` struct
// that owns the data for a single (scene | asset | logic) path. The owning
// map lives on `EditorSession` (keyed by path string); the `EditorSessionPort`
// trait exposes `scene_state_mut(path)`, `asset_state_mut(path)`,
// `logic_state_mut(path)` accessors that create-on-write.

/// Per-scene session state. Replaces the `SCENE_DOC` + per-scene
/// `OPERATION_LOG` thread_locals (both are session-owned maps in
/// editor-application::session; the former is the editor-bevy thread_local
/// removed in v0.90 PR4).
///
/// TASK-282: the focused scene's document/log/dirty/revision live here
/// (in the per-scene map entry) instead of in a separate singleton on
/// `EditorSession` — the focus is *derived* from this map via the focused
/// path, so there is exactly one stored copy of the focused document.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SceneSessionState {
    /// The scene focus for this path: `Empty` when this scene is not the
    /// focused one (or was unfocused), `Focused` when it is.
    pub focus: crate::scene_focus::SceneFocus,
    /// Number of times this scene has been reloaded (hot-reload counter).
    pub reload_count: u32,
    /// TASK-437: last observation revision token counter issued for this
    /// scene path in this session (`0` until the first focus). Owned here,
    /// beside `focus`, because the map entry survives unfocus, take/drain,
    /// and scene swaps that drop the `SceneFocus` value itself: the scene
    /// port stamps every established focus above this floor so a reload of
    /// the same scene never reissues an already-observed token. A new
    /// session (fresh `SceneSessionState`) legitimately resets it to `0`.
    /// Observation identity only — unrelated to the CAS content hash.
    pub observation_revision: u64,
}

/// Per-asset session state. Replaces the `SCENE_ASSET_CATALOG`,
/// `ASSET_BODY_CACHE`, `RESYNC_REPORTS`, and `VALIDATION_ISSUES` thread_locals
/// in editor-bevy (H2.4).
#[derive(Debug, Clone, Default)]
pub struct AssetSessionState {
    /// The asset focus for this path (TASK-282: the focused asset's
    /// document + log live in this per-path entry instead of a separate
    /// singleton on `EditorSession`; `Empty` for non-focused paths).
    pub focus: crate::asset_focus::AssetFocus,
    /// The current scene asset catalog for this asset path (None = no asset loaded).
    /// v0.91 PR2: replaces `SCENE_ASSET_CATALOG` thread_local.
    pub catalog: Option<crate::scene_asset_catalog::SceneAssetCatalog>,
    /// Catalog warnings accumulated during the last build/refresh.
    /// v0.91 PR2: replaces `SCENE_ASSET_CATALOG_WARNINGS` thread_local.
    pub catalog_warnings: Vec<crate::scene_asset_catalog::CatalogWarning>,
    /// Cached body of every scene asset loaded in this session, keyed by
    /// logical path.
    ///
    /// H2.4: replaces the `ASSET_BODY_CACHE` thread_local.
    /// `None` means "cache cold — load bodies from OPFS on demand".
    pub body_cache:
        Option<std::collections::BTreeMap<String, crate::scene_asset::SceneAssetDocument>>,
    /// Per-instance override resync reports accumulated during the last
    /// resync pass.
    ///
    /// H2.4: replaces the `RESYNC_REPORTS` thread_local.
    pub resync_reports: Vec<(
        crate::ids::StableId,
        crate::asset_operation_log::ResyncReport,
    )>,
    /// Project-wide validation issues attributed to this asset path.
    ///
    /// H2.4: replaces the `VALIDATION_ISSUES` thread_local.
    pub validation_issues: Vec<crate::validation::ValidationIssue>,
}

/// Per-logic-graph session state. Replaces the `LOGIC_GRAPH_DOC`,
/// `LOGIC_OPERATION_LOG`, `LOGIC_GRAPH_CATALOG`, and
/// `LOGIC_BINDING_REGISTRY` thread_locals in editor-bevy (TASK-14,
/// H2.4-parallel).
#[derive(Debug, Clone, Default)]
pub struct LogicSessionState {
    /// Cached logic graph bodies keyed by logic graph path.
    pub graph_docs:
        std::collections::BTreeMap<crate::ids::DocumentPath, crate::logic_graph::LogicGraphAsset>,
    /// The currently-focused logic graph document (the "_active" slot;
    /// see `ACTIVE_LOGIC_GRAPH_PATH` in editor-bevy).
    pub active_doc: Option<crate::logic_graph::LogicGraphAsset>,
    /// Undo/redo history for `active_doc`.
    pub active_log: Option<crate::logic_operation_log::LogicOperationLog>,
    /// Catalog of all persisted logic graph assets for this session.
    pub catalog: Option<crate::logic_catalog::LogicGraphCatalog>,
    /// Logic bindings keyed by scene instance StableId.
    pub bindings:
        std::collections::BTreeMap<crate::ids::StableId, crate::logic_operation_log::BindingRecord>,
    /// Logic validation issues from the last validation poll.
    pub validation_issues: Vec<crate::validation::ValidationIssue>,
    /// Whether the built-in recipe entries have been seeded into `catalog`.
    pub builtin_seeded: bool,
}

/// Per-world session state. Parallel to `SceneSessionState`. The owning
/// map lives on `EditorSession` (keyed by logical path); `EditorSessionPort`
/// exposes `world_state_mut(path)` / `world_state(path)` (create-on-write,
/// matches `scene_state_mut` pattern at `editor-application/src/session.rs:616`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WorldSessionState {
    /// Currently open world document, if any.
    pub doc: Option<crate::world::WorldDocument>,
    /// Catalog warnings collected on the last build/refresh (e.g. dangling
    /// `asset_ref` against `SceneAssetCatalog`).
    pub warnings: Vec<crate::scene_asset_catalog::CatalogWarning>,
}

// ─────────────────────────────────────────────────────────────────────────────
// v0.90 PR5: Move ChangeSetSummary from editor-application to editor-model.
// ─────────────────────────────────────────────────────────────────────────────
//
// editor-model::EditorSessionPort::recent_change_sets_for needs this type in
// its signature. Moving it here keeps editor-model the single source of truth
// for editor session state (per the v0.88 PR B architecture).

use serde::{Deserialize, Serialize};

/// A query-friendly summary of a recently applied change set.
///
/// Returned by [`OperationLog::recent_change_sets_for`](crate::operation_log::OperationLog::recent_change_sets_for).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeSetSummary {
    /// Monotonically increasing ID used for dedup (last_seen_change_id).
    pub change_id: u64,
    /// Where the change originated (typed, TASK-338; serializes as its
    /// canonical name, e.g. `"Human"`).
    pub origin: crate::transaction::ChangeOrigin,
    /// Who authored this change (typed authorship, TASK-338; serializes
    /// as the historical principal wire string).
    pub actor: crate::principal::Principal,
    /// Timestamp when the change was applied (Unix milliseconds).
    pub applied_at_ms: u64,
    /// Number of operations in this entry that touched the queried stable ID.
    pub ops_touched: usize,
}

// v0.90 PR5: PreviewInspectorState and SourceFilesCache moved from
// editor-application to editor-model (they are referenced by the
// EditorSessionPort trait's new methods).

/// Runtime preview inspector state (live preview world data).
#[derive(Debug, Clone, Default)]
pub struct PreviewInspectorState {
    /// Live runtime metrics (FPS, frame time, rebuild count) as JSON.
    pub metrics: serde_json::Value,
    /// Per-instance runtime-to-editor ID mapping.
    pub mapping: Vec<serde_json::Value>,
    /// Per-StableId provenance records from play mode.
    pub provenance: std::collections::BTreeMap<String, serde_json::Value>,
    /// Last rebuild cause (§6).
    pub last_rebuild_cause: Option<crate::rebuild_cause::RebuildCause>,
    /// TASK-411: published snapshot of the preview world's sprite-image
    /// diagnostics, written by the Bevy `SpriteDiagnostics` resource
    /// owner at rebuild/playback publish points and read by the
    /// `get_sprite_image_diagnostics` WASM probe. The world resource
    /// stays canonical; this is the bridge view of the single
    /// production preview instance (same stance as
    /// `metrics`/`mapping`/`provenance` above).
    ///
    /// TASK-424: stored typed (`editor_model::sprite_diagnostics`, the
    /// shared owner types) instead of `serde_json::Value`; JSON
    /// serialization now happens only at the WASM boundary, so no
    /// Rust → Value → Rust round-trip can discard entries on read.
    pub sprite_image_diagnostics: Vec<crate::sprite_diagnostics::SpriteImageDiagnostic>,
    /// TASK-411: published texture-profile diagnostic snapshot;
    /// see `sprite_image_diagnostics`.
    pub sprite_profile_diagnostics: Vec<crate::sprite_diagnostics::TextureProfileDiagnostic>,
    /// TASK-411: published sprite-material diagnostic snapshot;
    /// see `sprite_image_diagnostics`.
    pub sprite_material_diagnostics: Vec<crate::sprite_diagnostics::SpriteMaterialDiagnostic>,
    /// TASK-423: animation playback requests staged by the JS bridge
    /// (`AnimRequest` JSON, editor-bevy owner) for the preview world.
    /// Free `#[wasm_bindgen]` controls cannot reach a world's ECS
    /// resource, so they stage here — the same stance as
    /// `runtime_hot_reload_requests` — and the owning world's
    /// `advance_animation_clips` drains this staging into its
    /// `AnimationPlayback` resource every frame. Transient bridge
    /// staging only; the world resource is canonical once drained.
    pub pending_animation_requests: Vec<serde_json::Value>,
    /// TASK-423: published snapshot of the preview world's live
    /// animation playback states (one JSON object per entity, same
    /// shape the `get_animation_state` probe returns), written by the
    /// owning world's `AnimationPlayback` resource each frame it
    /// advances and read by that probe. Same stance as
    /// `sprite_image_diagnostics` above.
    pub animation_playback_states: Vec<serde_json::Value>,
    /// TASK-788: bridge-staged play controls (`{"pause": bool}` /
    /// `{"step": true}` JSON ops) queued by the free WASM controls,
    /// drained every frame by the owning world's
    /// `apply_queued_play_controls` into its `PlaySession`. Same
    /// staging stance as `pending_animation_requests`: free
    /// `#[wasm_bindgen]` controls cannot reach a world's ECS
    /// resource, and a thread-local slot does not survive the
    /// multi-threaded executor landing the drain system on a
    /// different thread each frame. Transient bridge staging only.
    pub pending_play_controls: Vec<serde_json::Value>,
    /// TASK-788: published per-tick Play inspection snapshot (tick,
    /// actor pose/velocity, camera, held input, match resources),
    /// written by the owning world's publish system at frame end
    /// while a play attempt is installed and read by the
    /// `get_play_tick_inspection_wasm` probe. Transient runtime data
    /// only — never the authored document (the snapshot names the
    /// transient/persistent split explicitly). Same stance as
    /// `sprite_image_diagnostics` above.
    pub play_tick_inspection: serde_json::Value,
}

/// In-memory cache for source file contents.
#[derive(Debug, Clone, Default)]
pub struct SourceFilesCache {
    /// File path → file content.
    pub files: std::collections::BTreeMap<String, String>,
}

// ─────────────────────────────────────────────────────────────────────────────
// Importer snapshot (v0.93 — ADR-0040 step 3)
// ─────────────────────────────────────────────────────────────────────────────

/// A read-only snapshot of the editor state at import time.
///
/// Passed to `Importer::build_change_set` so the importer can compute
/// the delta between the current editor state and the imported resources
/// and emit `AssetCommand`s accordingly.
///
/// In v0.93 this is a minimal placeholder — the full snapshot model
/// (including all open scene documents, scene assets, schemas) is built
/// out in a follow-up cycle.
#[derive(Debug, Clone, Default)]
pub struct EditorSnapshot {
    /// Logical path → scene asset catalog entry ids.
    ///
    /// Used by importers to detect whether a target resource already exists.
    pub known_scene_assets: std::collections::BTreeMap<String, String>,
    /// Scene asset document id → logical path map.
    pub scene_asset_ids: std::collections::BTreeMap<String, String>,
}

impl EditorSnapshot {
    /// Construct an empty snapshot.
    pub fn new() -> Self {
        Self::default()
    }
}
