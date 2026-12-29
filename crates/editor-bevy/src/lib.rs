use bevy::prelude::Entity as BevyEntity;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::BTreeMap;
use wasm_bindgen::prelude::*;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_futures::JsFuture;

// Re-export BindingRecord for integration tests (StableId is already re-exported from document)
use crate::state::BindingRecord;

pub mod actuator_bus;
pub mod adapter_impls;
pub mod asset_command;
pub mod asset_files;
pub mod asset_state;
pub mod auto_layer;
mod bevy_anchor;
pub mod bevy_logic_binding;
pub mod bsn_codegen;
pub mod bsn_export;
pub mod bsn_import;
pub mod bsn_ir;
mod code_export;
pub mod document;
mod dynamic_scene;
pub mod gameplay_lab;
pub mod geometry_mesh;
pub mod hot_reload_state;
pub mod importer;
pub mod instance_projection;
pub mod keyboard_state;
mod lock_utils;
pub mod logic_command;
pub mod logic_dispatch;
pub mod logic_evaluator;
pub mod logic_graph;
pub mod logic_recipes;
pub mod logic_state;
pub mod logic_validation;
pub mod operation_log;
mod persistence;
pub mod positional_sensors;
pub mod ports_bridge;
pub mod preview_inspector;
pub mod player_presentation;
pub mod play_script;
pub mod runtime_inspect;
#[cfg(not(target_arch = "wasm32"))]
pub mod runtime_service;
pub mod preview_runtime;
pub mod screen_flow;
pub mod sprite_materials;
pub mod processor;
pub mod rig;
pub mod rig_runtime;
pub mod scene_asset;
pub use editor_model::scene_asset_catalog::{
    CatalogError, CatalogWarning, SceneAssetCatalog, SceneAssetCatalogEntry, mint_asset_id,
    normalize_logical_path,
};
pub mod scene_instance;
pub mod scene_instance_overrides;
pub mod scene_session;
pub mod scene_state;
mod scenes;
pub mod schema;
pub mod sensor_event;
pub mod sensor_state_cache;
pub mod skinning;
pub mod slots;
pub mod source_files;
pub mod sprite_illuminator;
pub mod state;
pub mod tile_layer;
pub mod tileset;
pub mod time;
pub mod transaction_bridge;
pub mod visual_interpolation;
#[cfg(target_arch = "wasm32")]
pub mod wasm;
mod wasm_auto_layer;
mod wasm_bsn;
mod wasm_export;
pub mod wasm_hot_reload;
mod wasm_layer;
mod wasm_preview;
mod wasm_recipes;
mod wasm_scene_instance;
pub mod wasm_atlas_studio;
pub mod wasm_rig_studio;
pub mod wasm_sprite_studio;
pub mod wasm_tile;
pub mod world_recipes;
pub mod world_recipes_registry;
pub mod world_state;
pub mod world_validation;

// ─────────────────────────────────────────────────────────────────────────────
// ADR References (documentation only — no code changes here)
// ─────────────────────────────────────────────────────────────────────────────
//
// ## ADRs integrated in this crate
//
// - [ADR-0005](../../adr/0005-scene-asset-bsn-aligned-reusable-scene-model.md):
//   Scene Asset identity (`asset_id` + `logical_path`), roles, versioning.
// - [ADR-0006](../../adr/0006-authoring-first-roadmap-after-bsn-migration.md):
//   editor-owned source of truth; `.bsn` write-back deferred.
// - [ADR-0007](../../adr/0007-separate-asset-command-surface.md):
//   separate `AssetCommand` surface for authoring mutations.
// - [ADR-0008](../../adr/0008-path-based-scene-asset-opfs-layout.md):
//   `assets/<logical_path>.asset.json` path layout; catalog in `ProjectMetadata`.

// ─────────────────────────────────────────────────────────────────────────────
// Single dispatch path — TransactionKernel (ADR-0059; toggle removed TASK-20)
// ─────────────────────────────────────────────────────────────────────────────
//
// The ADR-0049 dual-dispatch gate (`DISPATCH_VIA_KERNEL` AtomicBool +
// `is_dispatch_via_kernel()` + `set_dispatch_mode_wasm` + the
// `dispatch-via-kernel` Cargo feature) was removed in TASK-20 after parity
// characterization (`tests/kernel_legacy_parity.rs`) proved it unreachable:
// zero readers of the flag, zero callers of the setter, and all three seams
// already routed unconditionally through their kernels since v0.91 PR5.
// Rollback is now git/release rollback (ADR-0059), not a runtime toggle.
// The retired global is recorded in tools/archcheck-globals/globals-inventory.yaml.

// ─────────────────────────────────────────────────────────────────────────────
// Validation Issue — unified issue type for Validation Center
// ─────────────────────────────────────────────────────────────────────────────

pub use asset_command::{AssetCommand, AssetCommandError, AssetOperationLog};
pub use asset_files::{AssetFile, AssetFileId, AssetFileKind, RESOURCE_DIR};
pub use auto_layer::{
    AutoLayer, AutoLayerId, AutoRule, Pattern3x3, PatternCell, is_auto_layer_stale, regenerate,
};
pub use bevy_anchor::anchor_str_to_bevy_anchor;
pub use bsn_export::{
    BevyBsnExporter, BsnExportError, BsnExporter, EditorCoreBsnExporter, export_to_bsn_text,
    export_to_bsn_text_with_warnings,
};
pub use bsn_import::{BsnImportError, parse_bsn_text, scene_asset_from_bsn_ir};
pub use bsn_ir::{
    BsnIr, BsnIrNode, BsnIrRelationship, BsnPatch, BsnPatchOp, bsn_ir_from_scene_asset,
};
pub use code_export::{CodeGenResult, export_rust_source};
pub use document::{ComponentInstance, Entity, SceneDocument, StableId};
pub use dynamic_scene::{
    DynamicSceneExport, EXPORT_VERSION, EntityExport, ExportError, ExportWarning,
    anchor_str_to_normalized_offset, export_dynamic_scene, is_known_anchor_str,
};
pub use editor_model::ProjectMetadata;
pub use editor_model::command::{
    Command, CommandEnvelope, CommandError, CommandMetadata, CommandResult,
};
pub use editor_model::validation::{ValidationCategory, ValidationIssue, ValidationSeverity};
pub use instance_projection::{
    InstanceProjectionCause, InstanceProjectionDiagnostic, PreviewEntity, project_instances,
    project_instances_with_diagnostics, root_local_ids,
};
pub use logic_command::{LogicCommand, LogicCommandError, LogicOperationLog};
pub use logic_evaluator::{
    LogicNodeRegistry, NodeDescriptor, NodeEvaluator, ParamSpec, PortSpec, PortValue,
    PortValueType, global_node_registry,
};
pub use logic_graph::{
    LogicEdge, LogicGraphAsset, LogicInstance, LogicNode, LogicNodeRole, NodeId, NodeTypeId,
    PortId, count_logic_bindings, editor_logic_binding_component, find_dangling_edge_nodes,
    find_duplicate_node_id,
};
pub use logic_recipes::{is_builtin_recipe, list_builtin_recipes, seed_builtin_recipes};
pub use logic_validation::{LogicValidationIssue, LogicValidationIssueCode, validate_logic_graph};
pub use operation_log::{LogEntry, OperationLog, OperationLogError};
pub use persistence::{
    ASSETS_DIR, AssetPathError, PROJECT_FILE, SCENES_DIR, SCHEMAS_DIR, TILESETS_DIR, asset_path,
    tileset_path, validate_logical_path,
};
pub use preview_inspector::{PreviewMappingEntry, PreviewMetrics, PreviewProvenance};
// §6: CausalityEdge + RebuildCause re-exported from editor-model for preview_inspector.rs.
pub use editor_model::RebuildCause;
pub use editor_model::causality::{CausalityEdge, CausalityEdgeKind};
pub use preview_runtime::in_play_mode;
pub use screen_flow::{
    NavKind, ScreenFlowConfig, ScreenFlowError, ScreenPhase, ScreenStack, default_config,
    validate_config,
};
pub use rig::{RigBevyError, RigBone, RigRoot, RigSpawn, apply_rig_pose, spawn_rig};
pub use rig_runtime::{
    RIG_RUNTIME_TOLERANCE, RigInstanceRuntime, RigPreviewState, RigRuntime, RigRuntimeError,
    RigSyncReport, apply_instance_clip, apply_instance_pose, apply_instance_skin,
    default_instance_transform, despawn_rig_instance, despawn_rig_studio, spawn_rig_studio,
    sync_rig_studio, sync_rig_studio_preview,
};
pub use skinning::{SkinningBevyError, apply_skinned_pose, spawn_skinned_mesh};
pub use slots::{
    RigSlot, RigSlotBevyError, SLOT_PATH_FLATTEN_TOLERANCE, SLOT_PATH_STROKE_WIDTH,
    SLOT_POINT_MARKER_HALF_SIZE, SLOT_Z_STEP, SlotSpawn, apply_slot_skin, spawn_slots,
};
// `LocalId` kept here as the deprecated transition route (TASK-687);
// consumers still get the deprecation warning at their use sites.
#[allow(deprecated)]
pub use scene_asset::{
    AssetReference, ExposedProperty, LayerId, LevelLayer, LocalId, RelationshipKind, RoleWarning,
    SceneAssetDocument, SceneAssetEntity, SceneAssetLocalId, SceneAssetMetadata,
    SceneAssetRelationship, SceneAssetRole, SceneInstanceLayer, SceneInstanceLayerKind,
    validate_role,
};
pub use scene_instance::{
    ComponentOverride, ComponentOverrideStatus, SceneInstance,
    component_override_status_after_field_rename,
};
pub use scene_instance_overrides::{OverrideIssue, ResyncReport};
pub use scenes::{SceneInfo, SceneRegistry, SwitchResult};
pub use schema::{ApplyBackPolicy, ComponentTypeId};
pub use source_files::{SOURCES_DIR, SourceFile, SourceFileId};
pub use tile_layer::{TileLayer, TileLayerId};
pub use tileset::{
    AsepriteFrame, AsepriteMetadata, AsepriteSlice, AsepriteTag, TileCoord, TileGrid, TileRef,
    TilesetAsset, TilesetId, TilesetManager, TilesetMetadata,
};
pub use wasm_hot_reload::{
    force_reload_wasm, hot_reload_asset_wasm, hot_reload_bus_depth_for_tests,
    hot_reload_source_wasm,
};
/// Marker component for entities spawned from SceneDocument.
/// These are despawned and respawned when the document is mutated
/// (preview world rebuild strategy — matches Hito 0 decision 23).
#[derive(Component)]
pub struct SceneEntity;

/// Marker component for entities that are projected from a Scene Instance.
/// Carries the instance_id and local_id of the source entity.
/// Used for selection routing and despawn-all cleanup.
#[derive(Component)]
pub struct SceneInstanceChild {
    pub instance_id: crate::document::StableId,
    pub local_id: crate::scene_asset::SceneAssetLocalId,
}

/// Resource holding the current SceneDocument and a dirty flag
/// that signals `rebuild_preview_world` to respawn entities.
#[derive(Resource, Clone)]
pub struct SceneDocumentState {
    pub document: SceneDocument,
    pub dirty: bool,
}

impl SceneDocumentState {
    pub fn new(document: SceneDocument) -> Self {
        Self {
            document,
            dirty: true, // initial spawn
        }
    }
}

/// Resource exposing operation log metadata for UI hooks (undo/redo buttons).
/// Updated by `sync_log_state` after every apply/undo/redo.
#[derive(Resource, Clone, Default)]
pub struct OperationLogState {
    pub size: usize,
    pub can_undo: bool,
    pub can_redo: bool,
}

/// Play-mode state resource. Edit = editor commands + rebuild active;
/// Playing = commands paused, logic dispatch + actuators run free.
#[derive(Debug, Resource, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlayMode {
    #[default]
    Edit,
    Playing,
}

/// Lifecycle phase of one play attempt (TASK-626, SES-01 separation of
/// document / session / attempt / progress):
///
/// - `Edit` — no attempt is active; the document owns the world.
/// - `Loading` — an attempt was requested and resources are being
///   resolved (document fingerprint taken, preview rebuild pending if
///   any). No simulation tick runs in this phase.
/// - `Ready` — the attempt's match state was captured from the freshly
///   rebuilt authored world; ticks may run (unless paused).
/// - `Failed` — the load could not resolve (no active document, or it
///   changed/disappeared mid-load). The attempt never confirms ready;
///   Exit cancels it and a new Enter retries with a fresh attempt id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlayPhase {
    #[default]
    Edit,
    Loading,
    Ready,
    Failed,
}

/// Per-attempt session state for the preview Play mode (TASK-626).
///
/// The editor *document* (session-owned `SceneDocument`) is never
/// mutated by an attempt: Play snapshots transforms/baselines at load
/// completion, simulates only in `Ready`, and on Exit restores the
/// snapshot, releases attempt-scoped entities/subscriptions and
/// discards late responses (duplicate Exit, stale match-reset) instead
/// of applying them to a newer attempt. `attempt` is monotonic across
/// Enter/restart/retry within the app lifetime, so a response produced
/// by attempt N can be recognised — and discarded — in attempt N+1.
/// Campaign *progress* lives outside this resource (persisted
/// `CampaignProgress`); attempts reference it only through the
/// exactly-once win application in `gameplay-runtime`.
#[derive(Debug, Resource, Clone, Default)]
pub struct PlaySession {
    /// Monotonic attempt generation (0 = no attempt yet).
    pub attempt: u64,
    pub phase: PlayPhase,
    /// Freeze simulation while staying in `Ready` (TASK-626 AC3).
    pub paused: bool,
    /// Advance exactly one simulation frame while paused; consumed
    /// (cleared) at frame end so it can never double-fire.
    pub step_requested: bool,
    /// Frames spent in `Loading` before completion is evaluated.
    pub loading_frames: u32,
    /// Fingerprint of the serialized active document at Enter; a
    /// mismatch at load completion restarts the load instead of
    /// capturing a world that mixes two document revisions. `None`
    /// for legacy bare worlds with no document authority (manual
    /// spawns in tests): no fingerprint is taken or checked.
    pub document_fingerprint: Option<u64>,
    /// Resolution failure that put the attempt into `Failed`.
    pub load_error: Option<String>,
}

impl PlaySession {
    /// The attempt resolved its resources and captured its match
    /// state: simulation ticks are allowed (see [`Self::is_simulating`]).
    pub fn is_ready(&self) -> bool {
        self.phase == PlayPhase::Ready
    }

    /// Ticks may run this frame: ready and (not paused, or a one-step
    /// advance was requested for exactly this frame).
    pub fn is_simulating(&self) -> bool {
        self.phase == PlayPhase::Ready && (!self.paused || self.step_requested)
    }
}

/// Snapshot of placed-entity Transforms captured on Play entry.
/// Stores Bevy Entity → Transform. Entity IDs are stable within a play
/// session (rebuild_preview_world is gated off during play, so no despawn).
/// `attempt` tags the snapshot with the owning attempt generation
/// (TASK-626): a late Exit/restart from an older attempt never
/// restores from a snapshot that belongs to a newer one.
#[derive(Resource, Default)]
pub struct TransformSnapshot {
    pub transforms: std::collections::HashMap<bevy::prelude::Entity, Transform>,
    pub attempt: u64,
}

// HIGH-1 god-module phase 1: re-exports from state module.
// The actual thread-local declarations + with_* helpers now live in
// crates/editor-bevy/src/state.rs. Re-exported here so existing
// callers in lib.rs continue to work without modification.
use crate::state::{
    HOT_RELOAD_BUS_FALLBACK, HotReloadRequest, PLAY_MODE_REQUEST_FALLBACK, PlayModeRequest,
    SCENE_REGISTRY, clear_asset_catalog_warnings, get_asset_catalog_warnings, mark_dirty,
    with_asset_body_cache, with_asset_body_cache_mut, with_asset_catalog, with_asset_catalog_mut,
    with_asset_doc, with_asset_doc_and_log_mut, with_asset_doc_mut, with_asset_log,
    with_asset_log_mut, with_logic_graph, with_logic_graph_catalog, with_logic_graph_catalog_mut,
    with_logic_graph_mut, with_logic_log, with_logic_log_mut, with_registry, with_registry_mut,
};
// Also import binding registry helpers for tests
use crate::state::{with_binding_registry, with_binding_registry_mut};

/// Mutably access the asset body cache from integration tests.
pub fn with_asset_body_cache_mut_for_tests<F, R>(f: F) -> R
where
    F: FnOnce(&mut BTreeMap<String, SceneAssetDocument>) -> R,
{
    with_asset_body_cache_mut(f)
}

/// Clear the cross-system dirty flag from integration tests.
pub fn clear_dirty_for_tests() {
    crate::scene_session::clear_dirty();
}

/// Read the cross-system dirty flag from integration tests.
pub fn is_dirty_for_tests() -> bool {
    crate::scene_session::is_dirty()
}

/// Access the binding registry from integration tests.
pub fn with_binding_registry_for_tests<F, R>(f: F) -> R
where
    F: FnOnce(&BTreeMap<StableId, BindingRecord>) -> R,
{
    with_binding_registry(f)
}

/// Mutably access the binding registry from integration tests.
pub fn with_binding_registry_mut_for_tests<F, R>(f: F) -> R
where
    F: FnOnce(&mut BTreeMap<StableId, BindingRecord>) -> R,
{
    with_binding_registry_mut(f)
}

const CMD_MOVE_SPRITE: u16 = 1;
const EVT_SPRITE_POSITION: u16 = 1;
const EVT_FPS: u16 = 2;

/// Default scene JSON matching the original spike: green sprite at origin.
const DEFAULT_SCENE_JSON: &str = r#"{
    "version": "0.1",
    "scene_id": "default",
    "name": "Default Scene",
    "entities": [
        {
            "id": "spike-sprite-01",
            "name": "Green Sprite",
            "components": [
                {
                    "type_id": "editor.Name",
                    "values": {"name": "Green Sprite"}
                },
                {
                    "type_id": "editor.Transform2D",
                    "values": {
                        "translation": {"x": 0.0, "y": 0.0},
                        "rotation": 0.0,
                        "scale": {"x": 1.0, "y": 1.0}
                    }
                },
                {
                    "type_id": "editor.Sprite2D",
                    "values": {
                        "asset": "",
                        "color": {"r": 0.3, "g": 0.8, "b": 0.5, "a": 1.0},
                        "anchor": "Center"
                    }
                }
            ]
        }
    ]
}"#;

thread_local! {
    /// Fallback for the session-owned runtime command bus.
    ///
    /// The canonical owner is `EditorSession::runtime_command_bus`
    /// (reached via `crate::ports_bridge::with_session_mut`).
    /// H2.5 Block A established the session-first path for the four
    /// `get_*_bus_ptr/len` WASM exports. H2.5 Block F renames this
    /// thread_local to make the dual-write fallback role explicit.
    pub(crate) static COMMAND_BUS_FALLBACK: RefCell<Option<editor_model::runtime::LinearBus>> =
        const { RefCell::new(None) };

    /// Fallback for the session-owned runtime event bus.
    ///
    /// The canonical owner is `EditorSession::runtime_event_bus`
    /// (reached via `crate::ports_bridge::with_session_mut`).
    /// H2.5 Block A established the session-first path. H2.5 Block F
    /// renames this thread_local to make the dual-write fallback role
    /// explicit.
    pub(crate) static EVENT_BUS_FALLBACK: RefCell<Option<editor_model::runtime::LinearBus>> =
        const { RefCell::new(None) };
}

// `LinearBus` was moved to `editor_model::runtime::LinearBus` in
// v0.90 PR5 and is now the canonical type. The previously-duplicated
// local struct was removed in H2.5 Block F. The renamed
// `COMMAND_BUS_FALLBACK` / `EVENT_BUS_FALLBACK` thread_locals
// (above) now hold `editor_model::runtime::LinearBus` instances for
// legacy tests that don't install a session.

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn create_buses() {
    console_error_panic_hook::set_once();
    COMMAND_BUS_FALLBACK.with(|b| *b.borrow_mut() = Some(editor_model::runtime::LinearBus::new()));
    EVENT_BUS_FALLBACK.with(|b| *b.borrow_mut() = Some(editor_model::runtime::LinearBus::new()));
    web_sys::console::log_1(&"[editor-bevy] Buses created".into());
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn load_scene_json(json: &str) -> Result<(), JsValue> {
    let doc: SceneDocument = serde_json::from_str(json)
        .map_err(|e| JsValue::from_str(&format!("Failed to parse scene JSON: {}", e)))?;
    scene_session::replace_active_doc(doc)
        .map_err(|e| JsValue::from_str(&format!("Failed to load scene: {}", e)))?;
    web_sys::console::log_1(&"[editor-bevy] Scene document loaded".into());
    Ok(())
}

/// Load a scene by name from OPFS and set it as the active SceneDocument.
///
/// Mirrors `save_scene(name)`: round-trip pair for OPFS persistence.
/// Returns the loaded SceneDocument JSON string so callers can re-parse
/// it without an extra read. Returns Err if the file does not exist or
/// cannot be parsed.
///
/// Used by tests via the engine-bridge (`window.load_scene`).
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn load_scene_by_name(name: &str) -> Result<String, JsValue> {
    let path = persistence::scene_path(name);
    let json = js_load_file(&path)
        .await
        .map_err(|e| JsValue::from_str(&format!("Failed to load scene '{}': {}", name, e)))?;
    let doc: SceneDocument = serde_json::from_str(&json)
        .map_err(|e| JsValue::from_str(&format!("Failed to parse scene JSON: {}", e)))?;
    scene_session::replace_active_doc(doc)
        .map_err(|e| JsValue::from_str(&format!("Failed to load scene: {}", e)))?;
    web_sys::console::log_1(&format!("[editor-bevy] Scene '{}' loaded from {}", name, path).into());
    Ok(json)
}

/// Apply a typed command to the SceneDocument, mutating it and producing
/// an inverse command for undo. Returns the inverse as JSON.
///
/// The command envelope (command + metadata) is parsed from JSON. On success,
/// the dirty flag is set so `rebuild_preview_world` respawns Bevy entities.
/// The command is also recorded in the operation log for undo/redo.
/// Apply a typed command envelope to the active SceneDocument and
/// record the inverse in the operation log. Returns the inverse plus
/// a post-apply snapshot, all serialised as JSON.
///
/// `dispatch_command` is the primary editor mutation seam. Every
/// edit flows through here, so the operation log can drive undo/redo
/// and the dirty flag can schedule `rebuild_preview_world`.
///
/// Wave D3: the underlying state transitions live in
/// `scene_session::apply_command`. This WASM binding is now a thin
/// adapter that parses JSON, delegates, and serialises the result.
/// Apply a typed command envelope to the active SceneDocument and
/// record the inverse in the operation log. Returns the inverse plus
/// a post-apply snapshot, all serialised as JSON.
///
/// `dispatch_command` is the primary editor mutation seam. Every
/// edit flows through here, so the operation log can drive undo/redo
/// and the dirty flag can schedule `rebuild_preview_world`.
///
/// Wave D3: the underlying state transitions live in
/// `scene_session::apply_command`. This function delegates to that
/// module for the actual apply + log + dirty-flag sequence.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn dispatch_command(json: &str) -> Result<String, JsValue> {
    let envelope: CommandEnvelope = serde_json::from_str(json)
        .map_err(|e| JsValue::from_str(&format!("Invalid command JSON: {}", e)))?;

    // v0.91 PR5: always route through TransactionKernel. The legacy v0.88
    // path is removed; ADR-0032 established the kernel as the single
    // dispatch path and ADR-0059 retired the runtime toggle (TASK-20).
    // The `dispatch_*_legacy` functions are also removed below.
    dispatch_command_via_kernel(envelope).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Kernel path: route a command envelope through SceneTransactionKernel.
///
/// This is the internal dispatch function used by both the legacy WASM entry point
/// and by `editor_application::wasm` for ChangeWorkbench approval.
#[cfg(any(target_arch = "wasm32", test))]
pub fn dispatch_command_via_kernel(
    envelope: CommandEnvelope,
) -> Result<String, editor_protocol::DispatchError> {
    use crate::transaction_bridge::scene_transaction_kernel;
    use editor_model::session::HistoryScope;
    use editor_model::transaction::{Applier, ChangeOrigin, ChangeSet};
    use editor_protocol::DispatchError;

    // TASK-507 history-authority frontier: history-internal restore
    // mementos (`RestoreEntity`/`RestoreComponent`/`RemoveComponentAt`)
    // are generated and consumed only by undo/redo/rollback. A public
    // envelope carrying one — directly or nested in a batch — is
    // rejected typed HERE, before the origin mapping, the extension
    // check, or the custody take: nothing runs, nothing is taken,
    // no state is modified. Serde still parses the variants (persisted
    // histories load; the internal history lane replays them), so
    // this gate — not the parser — is the authority boundary.
    if let Err(e) = envelope.command.ensure_admissible_as_public() {
        return Err(DispatchError::PermissionDenied(format!(
            "{e}; command did not run and no state was modified"
        )));
    }

    // Determine ChangeOrigin from authorship metadata via the typed
    // Principal (TASK-22): parse ONCE here, before any ChangeSet is
    // produced. ADR-0040: only a strictly valid "extension:<id>" actor
    // yields Plugin origin.
    //
    // Legacy fallbacks preserved for non-privileged bare labels: any
    // authorship that is not a prefixed-kind attempt and does not parse
    // as a canonical principal (e.g. the frontend's "keyboard",
    // "runtime:apply-back", or an importer authorship at direct dispatch)
    // keeps the historical Human mapping — it gains no privileged
    // standing. Prefixed-kind attempts that fail strict parsing
    // (malformed extension/importer/agent ids and case/whitespace
    // lookalikes such as "Extension:<id>") are rejected fail-closed.
    // Typed authorship (TASK-338): the origin derives from the
    // `Principal` variant — no string re-parse. An `Unknown` principal
    // whose raw wire attempts a privileged kind (malformed
    // extension/importer/agent ids and case/whitespace lookalikes) is
    // rejected fail-closed; other legacy bare labels keep the historical
    // Human dispatch mapping (gaining no privileged standing) while the
    // log entry preserves the raw `Unknown` actor.
    let (origin, extension_id) = match &envelope.metadata.authorship {
        editor_model::Principal::User => (ChangeOrigin::Human, None),
        editor_model::Principal::Agent(_) => (ChangeOrigin::Agent, None),
        editor_model::Principal::System => (ChangeOrigin::Migration, None),
        editor_model::Principal::Extension(id) => {
            (ChangeOrigin::Plugin, Some(id.clone()))
        }
        editor_model::Principal::Importer(_) => (ChangeOrigin::Human, None),
        editor_model::Principal::Unknown(raw)
            if editor_model::Principal::is_privileged_lookalike(raw) =>
        {
            let e = editor_model::Principal::parse(raw).unwrap_err();
            return Err(DispatchError::PermissionDenied(format!(
                "invalid principal '{}': {}",
                raw, e
            )));
        }
        editor_model::Principal::Unknown(_) => (ChangeOrigin::Human, None),
    };

    // Wrap single command in a ChangeSet.
    let mut cs = ChangeSet::new(
        format!("cmd-{}", envelope.metadata.timestamp),
        origin.clone(),
        envelope.metadata.authorship.clone(),
        envelope.metadata.rationale.clone().unwrap_or_default(),
    );
    cs.add_resource(editor_model::ResourceKind::Scene, "scenes/current.json");
    cs.push_op(envelope.command.clone());

    // ADR-0040 v0.92: For Plugin-origin commands, verify the extension is registered.
    // This is a lightweight check: just confirm the extension ID is in the registry.
    // The full permission check (covering resource-specific scopes) happens in
    // editor_application::transaction::transaction_kernel_check_plugin_permission at
    // ChangeSet approval time. This here check ensures unknown extensions can't
    // even dispatch commands through the kernel path.
    if let Some(ext_id) = &extension_id {
        if let Some(registry) = crate::ports_bridge::with_extension_registry() {
            if let Ok(guard) = registry.lock() {
                if guard.get(ext_id.as_ref()).is_none() {
                    return Err(DispatchError::PermissionDenied(format!(
                        "extension '{}' is not registered",
                        ext_id
                    )));
                }
            }
        }
        // If registry not initialized, allow dispatch (fail-open for dev scenarios).
        // The approval path (check_plugin_permission) remains fail-closed.
    }

    // Get mutable access to the scene doc and operation log.
    // NOTE: single source of truth is the focused scene's
    // `SceneSessionState::focus` slot (H2.3; TASK-282) —
    // accessed via `SceneSessionPort::take_focused_scene`. The kernel path
    // operates on the SAME focus that `load_scene_json`, `get_scene_snapshot`,
    // undo and redo use — a duplicate store here caused edits to be applied to
    // an orphan scene while the UI read a different one.
    let (inverse, snapshot) = {
        // TASK-481: shared custody frontier (scene_session). The take
        // captures the origin scene identity and releases the session
        // lock for the whole kernel call; a failed take ran nothing.
        let crate::scene_session::DetachedFocus {
            focus: mut focus,
            origin_path,
        } = match crate::scene_session::take_focused_detached() {
            Ok(d) => d,
            Err(crate::scene_session::TakeFocusError::NoActiveDocument) => {
                return Err(DispatchError::ExecutionFailed("No active scene".to_string()));
            }
            Err(crate::scene_session::TakeFocusError::SessionUnavailable { access }) => {
                return Err(DispatchError::ExecutionFailed(format!(
                    "EditorSession unavailable ({access})"
                )));
            }
            Err(crate::scene_session::TakeFocusError::PendingCustody { origin_path }) => {
                // TASK-490: rejected BEFORE applying — the command did
                // not run, so retrying it after restore is no repeat.
                return Err(DispatchError::ExecutionFailed(format!(
                    "command rejected before applying: detached custody pending for origin '{}'; \
                     restore pending custody first (restore_pending_detached_focus) — command did not run",
                    origin_path.as_ref().map(|p| p.as_str()).unwrap_or("<unknown>")
                )));
            }
        };

        // Capture every fallible step's outcome first, then write the
        // focus back BEFORE propagating any error with `?`. Returning
        // early from inside the take would leave the session holding
        // `SceneFocus::Empty`, so every later dispatch would fail with
        // "No active scene" and snapshots would read as null.
        let outcome = (|| -> Result<_, DispatchError> {
            // TASK-405: the kernel owns document atomicity (preflight on a
            // clone, rollback on failure); `SceneFocus::apply_recorded`
            // owns recording the inverse with provenance plus the
            // dirty/revision coherence, leaving log/dirty/revision
            // untouched when the kernel fails. The focus was taken out of
            // the session above, so no session lock is held during the
            // kernel call (re-entrancy safe).
            let outcome = focus
                .apply_recorded(
                    &envelope,
                    origin.clone(),
                    envelope.metadata.authorship.clone(),
                    Some(cs.id.clone()),
                    |doc| {
                        // Create a temporary HistoryScope for the kernel call.
                        let mut history = HistoryScope::new();
                        let kernel = scene_transaction_kernel();
                        let receipt = kernel
                            .apply_atomic(&cs, doc, &mut history)
                            .map_err(|e| e.to_string())?;
                        // Extract the inverse (kernel returns inverses in
                        // reverse order).
                        Ok(receipt
                            .inverses
                            .into_iter()
                            .next()
                            .unwrap_or_else(|| Command::CreateEntity {
                                id: StableId::new("__no_inverse__"),
                                name: String::new(),
                                components: vec![],
                            }))
                    },
                )
                .map_err(|e| match e {
                    editor_model::SceneFocusError::RecordedApply(msg) => {
                        DispatchError::KernelError(msg)
                    }
                    other => DispatchError::ExecutionFailed(other.to_string()),
                })?;

            let inverse = outcome
                .inverse
                .map(|e| e.command)
                .unwrap_or_else(|| Command::CreateEntity {
                    id: StableId::new("__no_inverse__"),
                    name: String::new(),
                    components: vec![],
                });
            Ok((inverse, outcome.snapshot))
        })();

        // TASK-481: the write-back is the commit point, on BOTH the
        // success and the rejection path. Pre-fix this line discarded
        // the `with_scene_mut` result: a refused write-back silently
        // dropped the detached focus with the closure, then the code
        // marked dirty and emitted the success JSON (or the bare
        // kernel error) anyway. Now a refused write-back is NEVER a
        // success and never the bare outcome error: the focus is
        // stashed as pending custody and the error names both the
        // kernel outcome and the write-back failure. Success and
        // `mark_dirty` happen only after the write-back lands.
        match crate::scene_session::write_back_detached(
            crate::scene_session::DetachedFocus {
                focus,
                origin_path: origin_path.clone(),
            },
        ) {
            Ok(()) => outcome?,
            Err(failure) => {
                let kernel_outcome = match &outcome {
                    Ok(_) => {
                        "command WAS applied and recorded in the detached focus".to_string()
                    }
                    Err(e) => format!("command was rejected: {e}"),
                };
                // TASK-490: centralized custody with explicit report.
                // The take guard makes `Pending` the only outcome
                // reachable here; a previous pending custody can
                // never be the value lost to this failure.
                let report = crate::scene_session::custody_detached_focus(
                    crate::scene_session::DetachedFocus {
                        focus: failure.focus,
                        origin_path: failure.origin_path.clone(),
                    },
                );
                let custody_clause = custody_clause(&report);
                return Err(DispatchError::ExecutionFailed(format!(
                    "focus write-back to session failed ({}); {kernel_outcome}; \
                     detached scene and history preserved — restore with \
                     restore_pending_detached_focus, do not repeat the command{custody_clause}",
                    failure.access,
                )));
            }
        }
    };

    scene_state::mark_dirty();

    let result_json = serde_json::to_string(&CommandResult { inverse, snapshot }).map_err(|e| {
        DispatchError::ExecutionFailed(format!("Failed to serialize result: {}", e))
    })?;

    Ok(result_json)
}

/// Custody clause for seam error messages (TASK-490): empty for the
/// normal `Pending` outcome; explicit when a previous pending
/// custody was preserved instead (unreachable from real operations
/// under the take guard, reported rather than hidden if ever hit).
fn custody_clause(report: &scene_session::CustodyReport) -> String {
    match report {
        scene_session::CustodyReport::Pending { .. } => String::new(),
        scene_session::CustodyReport::PreviousPreservedLanded {
            pending_origin_path,
            ..
        } => format!(
            "; previous pending custody preserved for origin '{}'; this focus landed directly",
            pending_origin_path
                .as_ref()
                .map(|p| p.as_str())
                .unwrap_or("<unknown>")
        ),
        scene_session::CustodyReport::PreviousPreservedUnlanded {
            pending_origin_path,
            ..
        } => format!(
            "; previous pending custody preserved for origin '{}'; this detached focus could not be custodied or landed and was NOT preserved",
            pending_origin_path
                .as_ref()
                .map(|p| p.as_str())
                .unwrap_or("<unknown>")
        ),
    }
}

/// Legacy v0.88 path: direct dispatch through scene_session::apply_command.
/// v0.91 PR5: removed. ADR-0032 established the kernel as the single
/// dispatch path; the legacy fallback is no longer reachable.
/// Internal helper that wraps `scene_session::apply_command` and
/// returns the post-apply snapshot directly. Used by
/// `place_scene_instance` and `replace_scene_instance_asset` so they
/// do not have to round-trip through JSON.
pub(crate) fn apply_envelope_internal(envelope: &CommandEnvelope) -> Result<SceneDocument, String> {
    // TASK-481/490: this `String` seam cannot carry the detached focus
    // of a `FocusNotRestored` outcome — custody it centrally instead
    // of dropping it while formatting the error. A `PendingCustody`
    // outcome needs no custody work: it reaches the `Err(e)` arm
    // below naming the rejection-before-applying.
    match scene_session::apply_command(envelope) {
        Ok(result) => Ok(result.snapshot),
        Err(scene_session::ApplyError::FocusNotRestored {
            access,
            focus,
            origin_path,
            outcome,
        }) => {
            let report = scene_session::custody_detached_focus(scene_session::DetachedFocus {
                focus: *focus,
                origin_path,
            });
            let custody_clause = custody_clause(&report);
            Err(format!(
                "apply_envelope_internal: focus write-back to session failed ({access}); \
                 {outcome}; detached scene and history preserved — restore with \
                 restore_pending_detached_focus, do not repeat the command{custody_clause}"
            ))
        }
        Err(e) => Err(format!("apply_envelope_internal: {e}")),
    }
}

/// Place a Scene Asset as a new Scene Instance in the active SceneDocument.
///
/// Design D5: `place_scene_instance(asset_id, translation_json?)`
/// - Resolves asset via catalog + cache
/// - Checks single-root gate via `root_local_ids`
/// - Mints fresh `instance_id` and `id_map` with `inst_` prefix
/// - Creates an `editor.Transform2D` ComponentInstance in `instance_components`
///   when `translation_json` is provided (placement-time data, not asset patch)
/// - Dispatches `Command::PlaceInstance` through the shared OperationLog
///
/// Returns the `CommandResult` JSON on success.
#[wasm_bindgen]
pub fn place_scene_instance(
    asset_id: &str,
    translation_json: Option<String>,
) -> Result<String, JsValue> {
    use crate::instance_projection::root_local_ids;

    // Step 1: Look up catalog entry
    let entry = with_asset_catalog(|cat| cat.get(asset_id).cloned())
        .ok_or_else(|| JsValue::from_str(&format!("Asset not found in catalog: {}", asset_id)))?;

    // Step 2: Look up asset body in cache (keyed by logical_path)
    let asset = with_asset_body_cache(|cache| cache.get(&entry.logical_path).cloned()).ok_or_else(
        || {
            JsValue::from_str(&format!(
                "Asset not in cache: {}. Call load_project first.",
                entry.logical_path
            ))
        },
    )?;

    // Step 3: Check single-root gate
    let roots = root_local_ids(&asset);
    if roots.is_empty() {
        return Err(JsValue::from_str(
            "Empty asset: cannot place instance with zero entities",
        ));
    }
    if roots.len() > 1 {
        return Err(JsValue::from_str(&format!(
            "Multiple roots: asset has {} root entities, expected 1",
            roots.len()
        )));
    }

    // Step 4: Mint fresh instance_id
    let now = crate::time::now_nanos();
    let instance_id = crate::document::StableId::new(format!("inst_{:x}", now));

    // Step 5: Mint id_map entries with `inst_{iid}_{lid}` pattern
    let id_map: std::collections::BTreeMap<crate::scene_asset::SceneAssetLocalId, crate::document::StableId> =
        asset
            .entities
            .iter()
            .map(|e| {
                let stable_id = crate::document::StableId::new(format!(
                    "{}_{}",
                    instance_id.as_str(),
                    e.local_id.as_str()
                ));
                (e.local_id.clone(), stable_id)
            })
            .collect();

    // Step 6: Build instance_components from translation_json (placement-time data).
    // Per level-design-layers-research design, placement is NOT a ComponentOverride
    // against the asset's components; it is owned by the placed occurrence.
    let mut instance_components: Vec<crate::document::ComponentInstance> = Vec::new();
    if let Some(trans_json) = translation_json {
        let translation: serde_json::Value = serde_json::from_str(&trans_json)
            .map_err(|e| JsValue::from_str(&format!("Invalid translation JSON: {}", e)))?;

        // Validate translation shape early to surface bad input before dispatch.
        if !translation.is_object() {
            return Err(JsValue::from_str(
                "Invalid translation JSON: expected an object with `translation` or full Transform2D fields",
            ));
        }

        instance_components.push(crate::document::ComponentInstance {
            type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
            values: serde_json::json!({
                "translation": translation,
            }),
        });
    }

    // Step 7: Build PlaceInstance command
    let command = Command::PlaceInstance {
        instance_id,
        asset_ref: crate::scene_asset::AssetReference::new(entry.logical_path.clone()),
        asset_version: entry.current_version,
        id_map,
        instance_components,
        component_overrides: Vec::new(),
        orphaned_component_overrides: Vec::new(),
    };

    // Step 8: Wrap in envelope and dispatch
    let envelope = CommandEnvelope {
        command,
        metadata: CommandMetadata::now(editor_model::Principal::User),
    };

    // Apply through the scene_session module directly to avoid a
    // JSON round-trip on the hot path. The dirty flag is set inside
    // apply_envelope_internal via the scene_session::mark_dirty call.
    let snapshot = apply_envelope_internal(&envelope)
        .map_err(|e| JsValue::from_str(&format!("place_scene_instance: {e}")))?;
    let result_json = serde_json::to_string(&CommandResult {
        inverse: Command::Noop {},
        snapshot,
    })
    .map_err(|e| JsValue::from_str(&format!("Failed to serialize result: {}", e)))?;

    Ok(result_json)
}

/// Remove a Scene Instance from the active SceneDocument.
///
/// Returns the `CommandResult` JSON on success.
#[wasm_bindgen]
pub fn remove_scene_instance(instance_id: &str) -> Result<String, JsValue> {
    let stable_id = crate::document::StableId::new(instance_id);

    let command = Command::RemoveInstance {
        instance_id: stable_id,
    };

    let envelope = CommandEnvelope {
        command,
        metadata: CommandMetadata::now(editor_model::Principal::User),
    };

    let snapshot = apply_envelope_internal(&envelope)
        .map_err(|e| JsValue::from_str(&format!("remove_scene_instance: {e}")))?;
    let result_json = serde_json::to_string(&CommandResult {
        inverse: Command::Noop {},
        snapshot,
    })
    .map_err(|e| JsValue::from_str(&format!("Failed to serialize result: {}", e)))?;
    Ok(result_json)
}

/// Replace the asset of an existing Scene Instance.
///
/// Dispatches `Command::ReplaceInstanceAsset` which runs resync to reclassify
/// overrides. Returns the `CommandResult` JSON on success.
#[wasm_bindgen]
pub fn replace_scene_instance_asset(
    instance_id: &str,
    new_asset_id: &str,
) -> Result<String, JsValue> {
    // Look up new asset in catalog
    let new_entry = with_asset_catalog(|cat| cat.get(new_asset_id).cloned()).ok_or_else(|| {
        JsValue::from_str(&format!("Asset not found in catalog: {}", new_asset_id))
    })?;

    let stable_id = crate::document::StableId::new(instance_id);

    let command = Command::ReplaceInstanceAsset {
        instance_id: stable_id,
        new_asset_ref: crate::scene_asset::AssetReference::new(new_entry.logical_path.clone()),
        new_asset_version: new_entry.current_version,
        captured_old: None, // Processor fills this in
    };

    let envelope = CommandEnvelope {
        command,
        metadata: CommandMetadata::now(editor_model::Principal::User),
    };

    let snapshot = apply_envelope_internal(&envelope)
        .map_err(|e| JsValue::from_str(&format!("replace_scene_instance_asset: {e}")))?;
    let result_json = serde_json::to_string(&CommandResult {
        inverse: Command::Noop {},
        snapshot,
    })
    .map_err(|e| JsValue::from_str(&format!("Failed to serialize result: {}", e)))?;
    Ok(result_json)
}

/// Get all Scene Instances from the active SceneDocument as JSON.
///
/// Returns the `instances` BTreeMap serialized as JSON.
#[wasm_bindgen]
pub fn get_scene_instances() -> Result<String, JsValue> {
    scene_session::with_active_doc(|doc| {
        serde_json::to_string(&doc.instances)
            .map_err(|e| JsValue::from_str(&format!("Failed to serialize instances: {}", e)))
    })
    .unwrap_or_else(|| {
        Err(JsValue::from_str(
            "No scene loaded — call load_scene_json first",
        ))
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// Validation Center WASM surface
// ─────────────────────────────────────────────────────────────────────────────

/// Collect all project-wide validation issues.
///
/// This is a synchronous function that aggregates:
/// - Catalog warnings (from SCENE_ASSET_CATALOG_WARNINGS)
/// - Export warnings (by re-exporting the current scene document)
///
/// Override issues are NOT collected here because validating overrides requires
/// loading asset bodies from OPFS (async). Override validation is handled
/// separately on the TypeScript side via validateOverrides().
///
/// Returns a JSON array of ValidationIssue objects.
fn serialize_logic_code(code: &LogicValidationIssueCode) -> String {
    match code {
        LogicValidationIssueCode::DuplicateNodeId => "duplicate-node-id".to_string(),
        LogicValidationIssueCode::DanglingEdgeEndpoint => "dangling-edge-endpoint".to_string(),
        LogicValidationIssueCode::InvalidPortType => "invalid-port-type".to_string(),
        LogicValidationIssueCode::Cycle => "cycle".to_string(),
        LogicValidationIssueCode::DanglingControllerRef => "dangling-controller-ref".to_string(),
    }
}

#[wasm_bindgen]
pub fn get_validation_issues_wasm() -> Result<String, JsValue> {
    let mut issues: Vec<ValidationIssue> = Vec::new();
    let mut next_id: u32 = 0;
    let mut mint_id = || {
        next_id += 1;
        format!("vi_{}", next_id)
    };

    // 1. Catalog warnings
    let catalog_warnings = get_asset_catalog_warnings();
    for cw in catalog_warnings {
        issues.push(ValidationIssue {
            id: mint_id(),
            severity: ValidationSeverity::Warning,
            category: ValidationCategory::Catalog,
            code: cw.code,
            message: cw.message,
            affected_entity_id: None,
            affected_asset_id: cw.asset_id,
            affected_scene_id: None,
        });
    }

    // 2. Export warnings from the current scene document
    let current_doc_opt = scene_session::snapshot_active_doc();
    if let Some(doc) = current_doc_opt {
        match dynamic_scene::export_dynamic_scene(&doc) {
            Ok(export) => {
                for ew in export.warnings {
                    // TASK-379: an empty Sprite2D asset is the
                    // supported color-only sprite state — the
                    // new-entity template (TASK-358) is born that
                    // way, the preview draws it as a solid-color
                    // quad, and BSN export omits `image:` silently
                    // (TASK-64). It is not a defect, so this one
                    // export warning maps to Info with the decision
                    // stated in the message; every other export
                    // warning stays Warning. The document carries
                    // no reliable signal distinguishing a
                    // template-born empty asset from one the user
                    // cleared (identical materialized values), so
                    // the rule must not pretend to tell them apart:
                    // both surface the same honest advisory. The
                    // export warning itself is unchanged for
                    // export consumers.
                    let is_color_only_sprite = ew.component_type_id.as_deref()
                        == Some("editor.Sprite2D")
                        && ew
                            .message
                            .contains(dynamic_scene::EMPTY_ASSET_PATH_FRAGMENT);
                    let (severity, message) = if is_color_only_sprite {
                        (
                            ValidationSeverity::Info,
                            format!(
                                "Sprite2D on entity {} has no image asset assigned \
                                 (color-only sprite): it renders as a solid-color quad. \
                                 Assign an image asset to render a texture. Color-only \
                                 is a supported state (including the new-entity \
                                 template), so this is advisory info, not a warning.",
                                ew.entity_stable_id.as_deref().unwrap_or("unknown")
                            ),
                        )
                    } else {
                        (ValidationSeverity::Warning, ew.message)
                    };
                    issues.push(ValidationIssue {
                        id: mint_id(),
                        severity,
                        category: ValidationCategory::Export,
                        code: ew
                            .component_type_id
                            .as_deref()
                            .unwrap_or("export_warning")
                            .to_string(),
                        message,
                        affected_entity_id: ew.entity_stable_id,
                        affected_asset_id: None,
                        affected_scene_id: Some(doc.scene_id.clone()),
                    });
                }
            }
            Err(_) => {
                // Export failed — skip export warnings for this poll
            }
        }
    }

    // 3. Logic graph validation (TASK-14: computed from the
    // session-owned active graph and stored back into the session
    // slot, so the stored route and the computed route always agree).
    let mut logic_validation: Vec<ValidationIssue> = Vec::new();
    with_logic_graph(|doc_opt| {
        if let Some(asset) = doc_opt {
            let logic_issues = validate_logic_graph(asset, global_node_registry());
            for li in logic_issues {
                logic_validation.push(ValidationIssue {
                    id: mint_id(),
                    severity: ValidationSeverity::Error,
                    category: ValidationCategory::Logic,
                    code: serialize_logic_code(&li.code),
                    message: li.message,
                    affected_entity_id: None,
                    affected_asset_id: Some(asset.asset_id.clone()),
                    affected_scene_id: None,
                });
            }
        }
    });
    crate::logic_state::set_logic_validation_issues(logic_validation.clone());
    issues.extend(logic_validation);

    // 4. Dirty scene issues — not available synchronously in WASM.
    //    The frontend manages dirty state per-scene. Dirty issues are handled
    //    by the TypeScript ValidationCenter service separately.

    serde_json::to_string(&issues)
        .map_err(|e| JsValue::from_str(&format!("Failed to serialize issues: {}", e)))
}

// ─────────────────────────────────────────────────────────────────────────────
// BSN file export WASM surface
// ─────────────────────────────────────────────────────────────────────────────

/// Export a `SceneAsset` by `asset_id` to `.bsn` text without changing the
/// currently-open document in the editor. Returns raw `.bsn` text or an error.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn export_asset_to_bsn_wasm(asset_id: &str) -> Result<String, JsValue> {
    use crate::persistence;

    // 1. Get catalog entry to resolve logical_path
    let entry = with_asset_catalog(|cat| cat.get(asset_id).cloned())
        .ok_or_else(|| JsValue::from_str(&format!("Asset not found: {}", asset_id)))?;

    // 2. Load body JSON from OPFS
    let body_json = js_load_file(&persistence::asset_path(&entry.logical_path))
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // 3. Parse and export
    let doc: SceneAssetDocument = serde_json::from_str(&body_json)
        .map_err(|e| JsValue::from_str(&format!("Parse error: {}", e)))?;
    crate::bsn_export::export_to_bsn_text(&doc)
        .map_err(|e| JsValue::from_str(&format!("BSN export error: {}", e)))
}

// ─────────────────────────────────────────────────────────────────────────────
// Runtime Preview Inspector WASM surface
// ─────────────────────────────────────────────────────────────────────────────
//
// HIGH-1 phase 3a moved get_preview_metrics_wasm, get_preview_mapping_wasm,
// and get_preview_provenance_wasm to crates/editor-bevy/src/wasm_preview.rs.
// Only get_preview_provenance_wasm remains here for backward compat (delete
// in a follow-up if it can be removed without breaking other consumers).
//
// NOTE: HIGH-1 phase 4 found two bugs in the previous phase 3a/3b/3d extractions:
//   1. in_edit_mode / in_play_mode RunIf helpers were silently dropped
//      during phase 1's state.rs extraction. The host build didn't catch
//      this because start_engine is cfg(target_arch = "wasm32")-gated.
//   2. Three of the moved functions (get_preview_metrics_wasm,
//      get_preview_mapping_wasm, get_preview_provenance_wasm) were NOT
//      deleted from lib.rs, causing duplicate-symbol errors when
//      building for wasm32. This commit fixes both classes of bug.

// ─────────────────────────────────────────────────────────────────────────────
// Scene Instance Layer WASM surface
// ─────────────────────────────────────────────────────────────────────────────

/// Helper: parse `asset_json` as `SceneAssetDocument`. Returns error JsValue on failure.
fn parse_asset_doc(asset_json: &str) -> Result<SceneAssetDocument, JsValue> {
    serde_json::from_str(asset_json)
        .map_err(|e| JsValue::from_str(&format!("Invalid asset JSON: {}", e)))
}

///
/// Used by the scene-instance-layer slice to commit layer mutations back to the
/// in-memory doc so subsequent saves (save_scene_asset) persist them.
#[wasm_bindgen]
pub fn set_asset_document_wasm(asset_json: &str) -> Result<(), JsValue> {
    let doc: SceneAssetDocument = parse_asset_doc(asset_json)?;
    set_asset_document(doc).map_err(|e| JsValue::from_str(&e.to_string()))?;
    Ok(())
}

/// Native (JsValue-free) core of [`set_asset_document_wasm`], so the
/// tile paint/erase paths and their tests can commit a document to the
/// session without constructing `JsValue`s off wasm32 (same pattern as
/// `dispatch_asset_command_via_kernel`).
///
/// H2.4: write to the session via the AssetFocus ADT. The focus must
/// be transitioned to Focused with the new doc.
///
/// TASK-115: when the incoming document is the asset already focused
/// (same non-empty `asset_id`), the existing operation log is kept.
/// Callers such as tile paint/erase record their command in that log
/// and then commit the mutated document through here; resetting the
/// log unconditionally wiped the just-recorded entry, so the asset
/// never went dirty and undo had nothing to revert. Replacing a
/// different asset (or focusing from Empty) still starts a fresh log.
pub fn set_asset_document(
    doc: SceneAssetDocument,
) -> Result<(), scene_session::SceneSessionError> {
    crate::ports_bridge::with_asset_mut(|s| {
        let same_asset = !doc.asset_id.is_empty()
            && matches!(s.focused_asset(), Some(editor_model::AssetFocus::Focused { doc: cur, .. }) if cur.asset_id == doc.asset_id);
        if same_asset {
            if let Some(editor_model::AssetFocus::Focused { doc: cur, .. }) = s.focused_asset_mut() {
                *cur = doc;
            }
        } else {
            s.focus_asset(editor_model::AssetFocus::Focused {
                doc,
                log: editor_model::AssetOperationLog::new(),
            });
        }
    })
    .ok_or(scene_session::SceneSessionError::SessionUnavailable)
}

/// Undo the last operation. Returns the new document snapshot as JSON.
///
/// TASK-481: consumes the typed contract (`undo_typed`) — the legacy
/// `Option` form collapsed empty-history, unavailable-session and
/// `FocusNotRestored` into the same misleading "No scene loaded"
/// message (TASK-484 residue) and dropped the carried focus. Failure
/// causes stay distinct via `scene_session::undo_redo_failure_message`;
/// a failed write-back stashes the detached focus as pending custody
/// instead of losing the scene/history.
#[wasm_bindgen]
pub fn undo() -> Result<String, JsValue> {
    match scene_session::undo_typed() {
        Ok(snapshot) => serde_json::to_string(&snapshot)
            .map_err(|e| JsValue::from_str(&format!("Failed to serialize snapshot: {}", e))),
        Err(e) => Err(JsValue::from_str(&scene_session::undo_redo_failure_message(
            e,
            scene_session::UndoRedoOp::Undo,
        ))),
    }
}

/// Redo the next operation. Returns the new document snapshot as JSON.
/// See [`undo`] for the TASK-481 typed failure contract.
#[wasm_bindgen]
pub fn redo() -> Result<String, JsValue> {
    match scene_session::redo_typed() {
        Ok(snapshot) => serde_json::to_string(&snapshot)
            .map_err(|e| JsValue::from_str(&format!("Failed to serialize snapshot: {}", e))),
        Err(e) => Err(JsValue::from_str(&scene_session::undo_redo_failure_message(
            e,
            scene_session::UndoRedoOp::Redo,
        ))),
    }
}

/// TASK-509: one undo attributed to itself as a JSON envelope —
/// snapshot, revision token and resulting log state captured from
/// the operated focus in the same gesture
/// (`scene_session::undo_attributed`), so an interleaved mutation
/// can never be credited as the undo's result (or its diagnosis).
/// Never throws: failures ride the envelope with their typed
/// `code` ([`scene_session::undo_redo_failure_code`]) and the
/// TASK-481 `message`; the applied-but-unlanded case
/// (`focus_not_restored` with `applied: true`) additionally carries
/// the detached operation's own snapshot/revision/log.
fn undo_operation_json() -> String {
    undo_redo_operation_json(
        scene_session::undo_attributed(),
        scene_session::UndoRedoOp::Undo,
    )
}

/// TASK-509: redo counterpart of [`undo_operation_json`].
fn redo_operation_json() -> String {
    undo_redo_operation_json(
        scene_session::redo_attributed(),
        scene_session::UndoRedoOp::Redo,
    )
}

fn undo_redo_operation_json(
    result: Result<scene_session::UndoRedoAttribution, scene_session::UndoRedoError>,
    op: scene_session::UndoRedoOp,
) -> String {
    match result {
        Ok(attribution) => serde_json::json!({
            "outcome": "applied",
            "snapshot": attribution.snapshot,
            "revision": attribution.revision,
            "log": attribution.log,
        })
        .to_string(),
        Err(err) => {
            // Code and detached attribution borrow the error BEFORE
            // the message consumes it (the message custodies a
            // `FocusNotRestored` focus as pending custody).
            let code = scene_session::undo_redo_failure_code(&err, op);
            let detached = scene_session::detached_attribution(&err);
            let message = scene_session::undo_redo_failure_message(err, op);
            let mut envelope = serde_json::json!({
                "outcome": "failed",
                "code": code,
                "message": message,
                "applied": detached.is_some(),
            });
            if let Some(attribution) = detached {
                envelope["snapshot"] = serde_json::json!(attribution.snapshot);
                envelope["revision"] = serde_json::json!(attribution.revision);
                envelope["log"] = serde_json::json!(attribution.log);
            }
            envelope.to_string()
        }
    }
}

/// Undo the last operation with its own attributed result envelope
/// (TASK-509): `{"outcome":"applied","snapshot":…,"revision":…,
/// "log":…}` on success, `{"outcome":"failed","code":…,
/// "message":…,"applied":bool}` on failure (plus the detached
/// snapshot/revision/log when the operation applied but its
/// write-back did not land). The legacy [`undo`] snapshot string
/// contract is unchanged for existing consumers.
#[wasm_bindgen]
pub fn undo_operation() -> String {
    undo_operation_json()
}

/// Redo with its own attributed result envelope (TASK-509); see
/// [`undo_operation`]. The legacy [`redo`] contract is unchanged.
#[wasm_bindgen]
pub fn redo_operation() -> String {
    redo_operation_json()
}

/// Restore a pending detached custody (TASK-490 consumer recovery):
/// lands the custodied document + history in their origin slot
/// WITHOUT repeating the command/undo/redo that produced them.
/// Success JSON distinguishes the custody outcome from the original
/// operation outcome: `{"custody":"restored"}` or, when nothing was
/// pending, `{"custody":"clear"}`. A refused restore is an error
/// naming the retained pending custody (`StillPending`) — retry
/// later, never repeat the operation.
#[wasm_bindgen]
pub fn restore_pending_detached_focus() -> Result<String, JsValue> {
    match scene_session::restore_pending_detached_focus() {
        Ok(()) => Ok(serde_json::json!({ "custody": "restored" }).to_string()),
        Err(scene_session::PendingRestoreError::NoPending) => {
            Ok(serde_json::json!({ "custody": "clear" }).to_string())
        }
        Err(e) => Err(JsValue::from_str(&e.to_string())),
    }
}

/// Pending custody status as JSON (TASK-490): `{"custody":"clear"}`
/// or `{"custody":"pending","origin_path":...,"scene_id":...,
/// "revision":...}` — lets the consumer distinguish pending vs
/// restored custody without taking the custodied focus.
#[wasm_bindgen]
pub fn get_pending_custody_status() -> String {
    match scene_session::pending_custody_status() {
        scene_session::CustodyStatus::Clear => {
            serde_json::json!({ "custody": "clear" }).to_string()
        }
        scene_session::CustodyStatus::Pending(info) => serde_json::json!({
            "custody": "pending",
            "origin_path": info.origin_path.as_ref().map(|p| p.as_str()),
            "scene_id": info.scene_id,
            "revision": info.revision,
        })
        .to_string(),
    }
}

/// Returns operation log metadata as JSON.
/// Useful for UI to enable/disable undo/redo buttons.
#[wasm_bindgen]
pub fn get_log_state() -> String {
    match scene_session::log_state_snapshot() {
        snap => serde_json::json!({
            "size": snap.size,
            "can_undo": snap.can_undo,
            "can_redo": snap.can_redo,
            "cursor": snap.cursor,
            // TASK-138: single unsaved-changes truth (not size > 0).
            "dirty": snap.dirty,
        })
        .to_string(),
    }
}

// HIGH-1 god-module phase 4: Bevy runtime systems extracted to
// `crate::preview_runtime`. Re-export the WASM-facing symbols here so the
// public API of `editor-bevy` is unchanged.
pub use preview_runtime::process_hot_reload_requests;
// TASK-190: native-testable registration path for the shared
// gameplay systems the wasm `start_engine` consumes.
pub use preview_runtime::add_preview_gameplay_systems;
#[cfg(target_arch = "wasm32")]
pub use preview_runtime::start_engine;

// ─────────────────────────────────────────────────────────────────────────────
// Bus pointer accessors (used by engine-bridge.ts to build DataView over shared
// memory). H2.5 Block A: these now route through crate::ports_bridge::with_session_mut
// to access the session-owned LinearBus. Falls back to thread-local for test safety.
// ─────────────────────────────────────────────────────────────────────────────

/// Returns the pointer (offset into WebAssembly.Memory) of the command bus
/// LinearBus buffer. H2.5 Block A: routes through session-owned bus.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn get_command_bus_ptr() -> u32 {
    crate::ports_bridge::with_session_mut(|s| s.runtime_command_bus_mut().ptr()).unwrap_or_else(
        || {
            COMMAND_BUS_FALLBACK.with(|b| {
                b.borrow()
                    .as_ref()
                    .expect("COMMAND_BUS_FALLBACK not initialized")
                    .ptr()
            })
        },
    )
}

/// Returns the byte length of the command bus LinearBus buffer.
/// H2.5 Block A: routes through session-owned bus.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn get_command_bus_len() -> u32 {
    crate::ports_bridge::with_session_mut(|s| s.runtime_command_bus_mut().len()).unwrap_or_else(
        || {
            COMMAND_BUS_FALLBACK.with(|b| {
                b.borrow()
                    .as_ref()
                    .expect("COMMAND_BUS_FALLBACK not initialized")
                    .len()
            })
        },
    )
}

/// Returns the pointer of the event bus LinearBus buffer (where the Bevy
/// runtime writes sprite positions, FPS, etc.). H2.5 Block A: routes through session-owned bus.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn get_event_bus_ptr() -> u32 {
    crate::ports_bridge::with_session_mut(|s| s.runtime_event_bus_mut().ptr()).unwrap_or_else(
        || {
            EVENT_BUS_FALLBACK.with(|b| {
                b.borrow()
                    .as_ref()
                    .expect("EVENT_BUS_FALLBACK not initialized")
                    .ptr()
            })
        },
    )
}

/// Returns the byte length of the event bus LinearBus buffer.
/// H2.5 Block A: routes through session-owned bus.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn get_event_bus_len() -> u32 {
    crate::ports_bridge::with_session_mut(|s| s.runtime_event_bus_mut().len()).unwrap_or_else(
        || {
            EVENT_BUS_FALLBACK.with(|b| {
                b.borrow()
                    .as_ref()
                    .expect("EVENT_BUS_FALLBACK not initialized")
                    .len()
            })
        },
    )
}

// ─────────────────────────────────────────────────────────────────────────────
// OPFS Persistence — dynamic ProjectStore via editor_model registry (ADR-0031).
//
// ## Architecture
//
// `PROJECT_STORE` lives in `editor_model::ports` (shared by both crates).
// `editor_application::wasm::init_project_store()` creates OpfsProjectStore,
// hydrates it, and installs the composition root (`install_composition_root`).
// `editor_bevy`'s js_* wrappers call `crate::ports_bridge::with_project_store()`.
//
// This breaks the `editor_bevy → editor_application` compile-time dependency
// for OPFS, while keeping the WASM composition root pattern intact.
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(target_arch = "wasm32")]
use editor_model::ports::ProjectStore;
#[cfg(target_arch = "wasm32")]
use std::future::Future;
#[cfg(target_arch = "wasm32")]
use std::sync::Arc;

/// Save a text file to OPFS and flush (durability-preserving).
#[cfg(target_arch = "wasm32")]
pub(crate) async fn js_save_file(path: &str, contents: &str) -> Result<(), String> {
    let store = crate::ports_bridge::with_project_store().ok_or_else(|| "project store not initialized")?;
    store
        .write(path, contents.as_bytes(), false)
        .map_err(|e| e.to_string())?;
    store.flush().await.map_err(|e| e.to_string())
}

/// Load a text file from OPFS (mirror read).
#[cfg(target_arch = "wasm32")]
pub(crate) async fn js_load_file(path: &str) -> Result<String, String> {
    let bytes = crate::ports_bridge::with_project_store()
        .ok_or_else(|| "project store not initialized")?
        .read(path)
        .map_err(|e| e.to_string())?;
    String::from_utf8(bytes).map_err(|e| format!("Not UTF-8: {}", e))
}

/// Check if a file exists in OPFS (mirror read).
#[cfg(target_arch = "wasm32")]
pub(crate) async fn js_exists(path: &str) -> bool {
    crate::ports_bridge::with_project_store()
        .map(|s| s.exists(path).unwrap_or(false))
        .unwrap_or(false)
}

/// List files under a prefix in OPFS (mirror read).
#[cfg(target_arch = "wasm32")]
pub(crate) async fn js_list_files(path: &str) -> Result<Vec<String>, String> {
    crate::ports_bridge::with_project_store()
        .ok_or_else(|| "project store not initialized")?
        .list(path)
        .map(|entries| entries.into_iter().map(|e| e.path).collect())
        .map_err(|e| e.to_string())
}

/// Delete a file from OPFS and flush (durability-preserving).
#[cfg(target_arch = "wasm32")]
pub(crate) async fn js_delete_file(path: &str) -> Result<(), String> {
    let store = crate::ports_bridge::with_project_store().ok_or_else(|| "project store not initialized")?;
    store.delete(path).map_err(|e| e.to_string())?;
    store.flush().await.map_err(|e| e.to_string())
}

/// Save binary bytes to OPFS and flush (durability-preserving).
#[cfg(target_arch = "wasm32")]
pub(crate) async fn js_save_binary(path: &str, contents: &[u8]) -> Result<(), String> {
    let store = crate::ports_bridge::with_project_store().ok_or_else(|| "project store not initialized")?;
    store
        .write(path, contents, false)
        .map_err(|e| e.to_string())?;
    store.flush().await.map_err(|e| e.to_string())
}

/// Load binary bytes from OPFS (mirror read).
#[cfg(target_arch = "wasm32")]
pub(crate) async fn js_load_binary(path: &str) -> Result<Vec<u8>, String> {
    crate::ports_bridge::with_project_store()
        .ok_or_else(|| "project store not initialized")?
        .read(path)
        .map_err(|e| e.to_string())
}

/// List all scene names from `project.json`.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn list_scenes() -> Result<JsValue, JsValue> {
    if !js_exists(PROJECT_FILE).await {
        return serde_wasm_bindgen::to_value(&Vec::<String>::new())
            .map_err(|e| JsValue::from_str(&e.to_string()));
    }
    let json_str = js_load_file(PROJECT_FILE)
        .await
        .map_err(|e| JsValue::from_str(&e))?;
    let mut project: ProjectMetadata = serde_json::from_str(&json_str)
        .map_err(|e| JsValue::from_str(&format!("Parse error: {}", e)))?;
    // SEM-5 (SDD-0046 S3): migrate old project formats; future versions
    // surface a typed error (never a silent empty project).
    let v = editor_model::migration::parse_version_string("ProjectMetadata", &project.version)
        .map_err(|e| JsValue::from_str(&e.to_string()))?;
    editor_model::migration::migrate::project_metadata(v, &mut project)
        .map_err(|e| JsValue::from_str(&e.to_string()))?;
    serde_wasm_bindgen::to_value(&project.scenes).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Check if `project.json` exists in OPFS.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn project_exists() -> bool {
    js_exists(PROJECT_FILE).await
}

/// Internal helper: await a JS Promise and return its resolved JsValue.
/// Used only by update_project_metadata (which needs direct OPFS access for now).
#[cfg(target_arch = "wasm32")]
async fn js_await(promise: js_sys::Promise) -> Result<JsValue, JsValue> {
    let fut = JsFuture::from(promise);
    fut.await
        .map_err(|e| JsValue::from_str(&format!("JS promise rejected: {:?}", e)))
}

/// `window.opfs_*` externs — used by update_project_metadata for direct OPFS
/// access during the transition period (ADR-0031 WASM clause).
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = window, js_name = opfs_save_file)]
    fn opfs_save_file_raw(path: &str, contents: &str) -> js_sys::Promise;

    #[wasm_bindgen(js_namespace = window, js_name = opfs_load_file)]
    fn opfs_load_file_raw(path: &str) -> js_sys::Promise;

    #[wasm_bindgen(js_namespace = window, js_name = opfs_exists)]
    fn opfs_exists_raw(path: &str) -> js_sys::Promise;

    #[wasm_bindgen(js_namespace = window, js_name = opfs_delete_file)]
    fn opfs_delete_file_raw(path: &str) -> js_sys::Promise;
}

#[cfg(target_arch = "wasm32")]
async fn update_project_metadata(scene_name: &str) -> Result<(), String> {
    // Direct OPFS calls during transition — this function will also migrate
    // to PROJECT_STORE in a future PR.
    let project = if js_exists(PROJECT_FILE).await {
        match js_load_file(PROJECT_FILE).await {
            Ok(json_str) => {
                match serde_json::from_str::<ProjectMetadata>(&json_str) {
                    Ok(mut pm) => {
                        // SEM-5 (SDD-0046 S3): upgrade old formats; reject
                        // future versions instead of silently defaulting —
                        // a silent default here would WRITE BACK an empty
                        // project and destroy a v99 file.
                        let v = editor_model::migration::parse_version_string(
                            "ProjectMetadata",
                            &pm.version,
                        )
                        .map_err(|e| e.to_string())?;
                        editor_model::migration::migrate::project_metadata(v, &mut pm)
                            .map_err(|e| e.to_string())?;
                        pm
                    }
                    Err(_) => ProjectMetadata::default(),
                }
            }
            Err(_) => ProjectMetadata::default(),
        }
    } else {
        ProjectMetadata::default()
    };
    let mut project = project;
    if !project.scenes.contains(&scene_name.to_string()) {
        project.scenes.push(scene_name.to_string());
    }
    let json = serde_json::to_string(&project).map_err(|e| e.to_string())?;
    js_save_file(PROJECT_FILE, &json).await
}

// ─────────────────────────────────────────────────────────────────────────────
// Source Files WASM surface — CRUD for Rust source files in OPFS `sources/`
// ─────────────────────────────────────────────────────────────────────────────

/// List all source files in the `sources/` directory.
/// Returns `OpfsResult<Vec<SourceFile>>` with shape `{ok: true, value: [SourceFile, ...]}`.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn list_source_files() -> Result<JsValue, JsValue> {
    use crate::source_files::{SourceFile, SourceFileId};

    // Lazy-create sources/ directory on first list (if no files exist, dir may not exist yet)
    let files = match js_list_files(SOURCES_DIR).await {
        Ok(names) => names,
        Err(_) => Vec::new(), // sources/ dir doesn't exist yet — return empty list
    };

    let sources: Vec<SourceFile> = files
        .iter()
        .filter(|name| name.ends_with(".rs"))
        .filter_map(|name| {
            // `js_list_files` returns full store paths
            // (`sources/<path>.rs`); the id/path are relative to
            // `sources/` (mirrors `list_asset_files`).
            let rel = name
                .strip_prefix(SOURCES_DIR)
                .and_then(|rest| rest.strip_prefix('/'))
                .unwrap_or(name);
            let path = rel.strip_suffix(".rs")?;
            let file_name = std::path::Path::new(rel)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(rel);
            Some(SourceFile {
                id: SourceFileId::new(path.to_string()),
                path: path.to_string(),
                name: file_name.to_string(),
            })
        })
        .collect();

    // JSON-string envelope (see `get_texture_profile`): a `to_value`
    // object over `serde_json::Value` arrives in JS as an
    // entry-invisible `Map` (`{}` to `JSON.stringify`), which hid the
    // whole listing at runtime (TASK-122).
    let response = serde_json::json!({ "ok": true, "value": sources });
    serde_json::to_string(&response)
        .map(|s| JsValue::from_str(&s))
        .map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Read a source file's content by id.
/// Returns `OpfsResult<String>` with shape `{ok: true, value: "<content>"}` on success,
/// or `{ok: false, error: "<message>"}` on failure.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn read_source_file(id: &str) -> Result<JsValue, JsValue> {
    let path = crate::source_files::source_path_from_id(id);
    // JSON-string envelope (TASK-122; see `list_source_files`).
    let response = match js_load_file(&path).await {
        Ok(content) => serde_json::json!({ "ok": true, "value": content }),
        Err(e) => serde_json::json!({ "ok": false, "error": e }),
    };
    serde_json::to_string(&response)
        .map(|s| JsValue::from_str(&s))
        .map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Write content to a source file by id.
/// Creates the file if it doesn't exist, overwrites if it does.
/// Returns `OpfsResult<()>` — empty value on success.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn write_source_file(id: &str, content: &str) -> Result<JsValue, JsValue> {
    let path = crate::source_files::source_path_from_id(id);
    // Lazy-create sources/ directory by creating the first file
    // js_save_file handles the file creation within the dir
    // JSON-string envelope (TASK-122; see `list_source_files`).
    let response = match js_save_file(&path, content).await {
        Ok(()) => serde_json::json!({ "ok": true }),
        Err(e) => serde_json::json!({ "ok": false, "error": e }),
    };
    serde_json::to_string(&response)
        .map(|s| JsValue::from_str(&s))
        .map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Create a new source file with the given path and name.
/// The `path` is the id (e.g., "src/main"), `name` is the display name (e.g., "main.rs").
/// Returns `OpfsResult<SourceFile>` with the created file's metadata.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn create_source_file(path: &str, name: &str) -> Result<JsValue, JsValue> {
    use crate::source_files::{SourceFile, SourceFileId};

    let id = path; // id IS the path for source files
    let full_path = crate::source_files::source_path_from_id(id);

    // JSON-string envelope (TASK-122; see `list_source_files`).
    // Check if file already exists
    if js_exists(&full_path).await {
        let response = serde_json::json!({ "ok": false, "error": "File already exists" });
        return serde_json::to_string(&response)
            .map(|s| JsValue::from_str(&s))
            .map_err(|e| JsValue::from_str(&e.to_string()));
    }

    // Create empty file
    let response = match js_save_file(&full_path, "").await {
        Ok(()) => {
            let file = SourceFile {
                id: SourceFileId::new(id.to_string()),
                path: path.to_string(),
                name: name.to_string(),
            };
            serde_json::json!({ "ok": true, "value": file })
        }
        Err(e) => serde_json::json!({ "ok": false, "error": e }),
    };
    serde_json::to_string(&response)
        .map(|s| JsValue::from_str(&s))
        .map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Delete a source file by id.
/// Returns `OpfsResult<()>` — empty value on success.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn delete_source_file(id: &str) -> Result<JsValue, JsValue> {
    let path = crate::source_files::source_path_from_id(id);
    // JSON-string envelope (TASK-122; see `list_source_files`).
    let response = match js_delete_file(&path).await {
        Ok(()) => serde_json::json!({ "ok": true }),
        Err(e) => serde_json::json!({ "ok": false, "error": e }),
    };
    serde_json::to_string(&response)
        .map(|s| JsValue::from_str(&s))
        .map_err(|e| JsValue::from_str(&e.to_string()))
}

// ─────────────────────────────────────────────────────────────────────────────
// Asset Files WASM surface — CRUD for binary texture assets in OPFS `resources/`
// ─────────────────────────────────────────────────────────────────────────────

/// Metadata sidecar for binary assets (stored as JSON next to the binary file).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct AssetMeta {
    mime_type: String,
    size_bytes: u64,
    /// Texture profile metadata (TASK-63). Absent on assets imported before
    /// profiling existed; `#[serde(default)]` keeps those sidecars loading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    texture_profile: Option<editor_model::texture_profile::TextureProfileMetadata>,
}

/// List all asset files in the `resources/` directory.
/// Returns `OpfsResult<Vec<AssetFile>>` with shape `{ok: true, value: [AssetFile, ...]}`.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn list_asset_files() -> Result<JsValue, JsValue> {
    use crate::asset_files::RESOURCE_DIR;

    let files = match js_list_files(RESOURCE_DIR).await {
        Ok(names) => names,
        Err(_) => Vec::new(), // resources/ dir doesn't exist yet — return empty list
    };

    let mut assets: Vec<AssetFile> = Vec::new();
    for name in files.iter().filter(|name| !name.ends_with(".meta.json")) {
        // `js_list_files` returns full store paths (`resources/<id>`);
        // the asset id is the path relative to `resources/`, which is
        // also how the sidecar path below must be built.
        let id = name
            .strip_prefix(RESOURCE_DIR)
            .and_then(|rest| rest.strip_prefix('/'))
            .unwrap_or(name)
            .to_string();
        let path = id.clone();
        let file_name = std::path::Path::new(&id)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&id)
            .to_string();

        // Try to read metadata sidecar
        let meta_path = format!("{}/{}.meta.json", RESOURCE_DIR, id);
        if let Ok(meta_json) = js_load_file(&meta_path).await {
            if let Ok(meta) = serde_json::from_str::<AssetMeta>(&meta_json) {
                assets.push(AssetFile {
                    id: AssetFileId::new(id),
                    path,
                    name: file_name,
                    kind: AssetFileKind::Texture, // Default kind; extensible later
                    mime_type: meta.mime_type,
                    size_bytes: meta.size_bytes,
                });
            }
        }
    }

    let response = serde_json::json!({ "ok": true, "value": assets });
    // JSON-string envelope (see `get_texture_profile`): a `to_value` object
    // would arrive in JS as an entry-invisible `Map`.
    Ok(JsValue::from_str(
        &serde_json::to_string(&response).unwrap_or_else(|_| "{}".to_string()),
    ))
}

/// Import a new asset file: saves binary bytes to OPFS and creates metadata sidecar.
/// Returns `OpfsResult<AssetFile>` with the created file's metadata.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn import_asset_file(
    name: &str,
    mime_type: &str,
    bytes: js_sys::Uint8Array,
) -> Result<JsValue, JsValue> {
    use crate::asset_files::{RESOURCE_DIR, is_supported_mime};

    // Validate MIME type
    if !is_supported_mime(mime_type) {
        let response = serde_json::json!({
            "ok": false,
            "error": format!("Unsupported MIME type: {}", mime_type)
        });
        return Ok(JsValue::from_str(
            &serde_json::to_string(&response).unwrap_or_else(|_| "{}".to_string()),
        ));
    }

    let id = name.to_string();
    let file_path = format!("{}/{}", RESOURCE_DIR, name);
    let meta_path = format!("{}/{}.meta.json", RESOURCE_DIR, name);

    let size_bytes = bytes.length() as u64;
    let contents = bytes.to_vec();

    // TASK-63: preserve any recorded texture profile across a re-import.
    // The profile's fingerprint is what lets preview detect that the
    // source changed (AC3); overwriting it here would silently drop the
    // profile instead of reporting `source_changed`. A fresh import has
    // no prior sidecar, so this is `None` then.
    let preserved_texture_profile = match js_load_file(&meta_path).await {
        Ok(existing_json) => serde_json::from_str::<AssetMeta>(&existing_json)
            .ok()
            .and_then(|existing| existing.texture_profile),
        Err(_) => None,
    };

    // Save binary file
    match js_save_binary(&file_path, &contents).await {
        Ok(()) => {
            // Save metadata sidecar
            let meta = AssetMeta {
                mime_type: mime_type.to_string(),
                size_bytes,
                texture_profile: preserved_texture_profile,
            };
            let meta_json = serde_json::to_string(&meta)
                .map_err(|e| JsValue::from_str(&format!("Meta serialization error: {}", e)))?;

            match js_save_file(&meta_path, &meta_json).await {
                Ok(()) => {
                    let asset = AssetFile {
                        id: AssetFileId::new(id.clone()),
                        path: id,
                        name: name.to_string(),
                        kind: AssetFileKind::Texture,
                        mime_type: mime_type.to_string(),
                        size_bytes,
                    };
                    let response = serde_json::json!({ "ok": true, "value": asset });
                    Ok(JsValue::from_str(
                        &serde_json::to_string(&response).unwrap_or_else(|_| "{}".to_string()),
                    ))
                }
                Err(e) => {
                    // Rollback: delete the binary file on meta write failure
                    let _ = js_delete_file(&file_path).await;
                    let response = serde_json::json!({ "ok": false, "error": e });
                    Ok(JsValue::from_str(
                        &serde_json::to_string(&response).unwrap_or_else(|_| "{}".to_string()),
                    ))
                }
            }
        }
        Err(e) => {
            let response = serde_json::json!({ "ok": false, "error": e });
            Ok(JsValue::from_str(
                &serde_json::to_string(&response).unwrap_or_else(|_| "{}".to_string()),
            ))
        }
    }
}

/// Read binary bytes of an asset file by id.
/// Returns `OpfsResult<Uint8Array>` with shape `{ok: true, value: Uint8Array}`.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn read_asset_file_bytes(id: &str) -> Result<JsValue, JsValue> {
    use crate::asset_files::RESOURCE_DIR;

    let path = format!("{}/{}", RESOURCE_DIR, id);
    match js_load_binary(&path).await {
        Ok(bytes) => {
            let response = serde_json::json!({ "ok": true, "value": bytes });
            Ok(JsValue::from_str(
                &serde_json::to_string(&response).unwrap_or_else(|_| "{}".to_string()),
            ))
        }
        Err(e) => {
            let response = serde_json::json!({ "ok": false, "error": e });
            Ok(JsValue::from_str(
                &serde_json::to_string(&response).unwrap_or_else(|_| "{}".to_string()),
            ))
        }
    }
}

/// Delete an asset file by id (both binary and metadata sidecar).
/// Returns `OpfsResult<()>` — empty value on success.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn delete_asset_file(id: &str) -> Result<JsValue, JsValue> {
    use crate::asset_files::RESOURCE_DIR;

    let file_path = format!("{}/{}", RESOURCE_DIR, id);
    let meta_path = format!("{}/{}.meta.json", RESOURCE_DIR, id);

    // Delete both binary file and metadata sidecar
    let file_result = js_delete_file(&file_path).await;
    let meta_result = js_delete_file(&meta_path).await;

    let response = match (file_result, meta_result) {
        (Ok(()), Ok(())) => serde_json::json!({ "ok": true }),
        (Err(e), _) | (_, Err(e)) => serde_json::json!({ "ok": false, "error": e }),
    };
    Ok(JsValue::from_str(
        &serde_json::to_string(&response).unwrap_or_else(|_| "{}".to_string()),
    ))
}

/// Read the texture profile recorded in an asset's sidecar (TASK-63).
/// Returns the JSON string of an `OpfsResult<Option<TextureProfileMetadata>>`
/// (`value: null` when the asset has no profile or no sidecar yet). The
/// envelope travels as a JSON string, not a `serde_wasm_bindgen::to_value`
/// object: that materializes as a JS `Map` whose entries are invisible to
/// property reads (`raw.ok`/`raw.value`), which silently breaks the
/// frontend `parseOpfs` string/object handling (probed in TASK-63).
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn get_texture_profile(id: &str) -> Result<JsValue, JsValue> {
    use crate::asset_files::RESOURCE_DIR;

    let asset_id = id.strip_prefix("resources/").unwrap_or(id);
    let meta_path = format!("{}/{}.meta.json", RESOURCE_DIR, asset_id);
    let profile = match js_load_file(&meta_path).await {
        Ok(meta_json) => serde_json::from_str::<AssetMeta>(&meta_json)
            .ok()
            .and_then(|meta| meta.texture_profile),
        Err(_) => None,
    };
    let response = serde_json::json!({ "ok": true, "value": profile });
    Ok(JsValue::from_str(
        &serde_json::to_string(&response).unwrap_or_else(|_| "{}".to_string()),
    ))
}

/// Apply, replace, or clear the texture profile of a binary asset (TASK-63).
///
/// `profile` is `"pixel_art"`, `"illustration"`, or `""` to clear.
/// `derived` optionally records a derived asset file id (empty = none);
/// no derived asset is produced in this increment. Applying records the
/// source fingerprint of the current bytes; the scene keeps referencing
/// the original asset and only the effective sampler changes. The sidecar
/// keeps its existing `mime_type`/`size_bytes` fields untouched.
/// Returns the JSON string of an `OpfsResult<Option<TextureProfileMetadata>>`
/// (null when cleared); see `get_texture_profile` for the string envelope.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn set_texture_profile(
    id: &str,
    profile: &str,
    derived: &str,
) -> Result<JsValue, JsValue> {
    use crate::asset_files::RESOURCE_DIR;
    use editor_model::texture_profile::TextureProfileKind;

    // JSON-string envelope (see `get_texture_profile`): a `to_value` object
    // would arrive in JS as an entry-invisible `Map`.
    let fail = |error: String| {
        let response = serde_json::json!({ "ok": false, "error": error });
        Ok(JsValue::from_str(
            &serde_json::to_string(&response).unwrap_or_else(|_| "{}".to_string()),
        ))
    };

    let asset_id = id.strip_prefix("resources/").unwrap_or(id).to_string();
    let kind = if profile.is_empty() {
        None
    } else {
        match TextureProfileKind::parse(profile) {
            Some(kind) => Some(kind),
            None => {
                return fail(format!(
                    "Unsupported texture profile: {} (expected pixel_art or illustration)",
                    profile
                ));
            }
        }
    };

    let file_path = format!("{}/{}", RESOURCE_DIR, asset_id);
    let meta_path = format!("{}/{}.meta.json", RESOURCE_DIR, asset_id);

    // The sidecar must exist (written at import); preserve its fields.
    let meta_json = match js_load_file(&meta_path).await {
        Ok(json) => json,
        Err(e) => return fail(format!("asset sidecar not found: {}", e)),
    };
    let mut meta: AssetMeta = match serde_json::from_str(&meta_json) {
        Ok(meta) => meta,
        Err(e) => return fail(format!("Failed to parse asset sidecar: {}", e)),
    };

    meta.texture_profile = match kind {
        None => None,
        Some(kind) => {
            let bytes = match js_load_binary(&file_path).await {
                Ok(bytes) => bytes,
                Err(e) => return fail(format!("asset bytes not found: {}", e)),
            };
            let fingerprint = editor_model::texture_profile::compute_fingerprint(&bytes);
            Some(
                editor_model::texture_profile::TextureProfileMetadata::new(
                    asset_id.clone(),
                    fingerprint,
                    kind,
                )
                .with_derived(derived),
            )
        }
    };

    let new_meta_json = match serde_json::to_string(&meta) {
        Ok(json) => json,
        Err(e) => return fail(format!("Meta serialization error: {}", e)),
    };
    if let Err(e) = js_save_file(&meta_path, &new_meta_json).await {
        return fail(e);
    }

    // Re-resolve the sprite with the new effective sampler on next rebuild.
    // TASK-411: sprite invalidations are queued on the preview world's
    // `SpriteDiagnostics` resource, which this bridge fn cannot reach;
    // enqueue an Asset hot-reload request instead — the drain system
    // queues the invalidation into its own world's diagnostics and
    // marks dirty so the rebuild (and drain) actually run.
    {
        let req = crate::hot_reload_state::HotReloadRequest::Asset {
            asset_id: asset_id.clone(),
        };
        let via_session = crate::ports_bridge::with_runtime_mut(|s| {
            s.push_hot_reload_request(req.clone());
            true
        });
        if !via_session.unwrap_or(false) {
            crate::state::HOT_RELOAD_BUS_FALLBACK.with(|bus| bus.borrow_mut().push(req));
        }
    }

    let response = serde_json::json!({ "ok": true, "value": meta.texture_profile });
    Ok(JsValue::from_str(
        &serde_json::to_string(&response).unwrap_or_else(|_| "{}".to_string()),
    ))
}

/// Current scene document revision token as a string (TASK-53).
/// Format `"{revision}:{scene_id}"` (`"0:"` when no scene is loaded).
/// Monotonic per applied content mutation, so the frontend can fetch
/// the full snapshot only when this token changes instead of polling
/// `get_scene_snapshot` continuously. Cheap scalar read, no
/// serialization of the document (TASK-44 `get_logic_graph_catalog_revision`
/// is the pattern).
#[wasm_bindgen]
pub fn get_scene_revision() -> Result<String, JsValue> {
    Ok(scene_session::scene_revision_token())
}

/// Get the current SceneDocument as JSON. Returns null if no scene loaded.
/// Read-only — does NOT mutate state, operation log, or dirty flag.
#[wasm_bindgen]
pub fn get_scene_snapshot() -> JsValue {
    let doc = scene_session::snapshot_active_doc();
    match doc.as_ref() {
        Some(doc) => match serde_json::to_string(doc) {
            Ok(json) => JsValue::from_str(&json),
            Err(_) => JsValue::NULL,
        },
        None => JsValue::NULL,
    }
}

/// One coherent scene observation as JSON (TASK-438): the document
/// snapshot and its revision token from a SINGLE Rust read of the
/// focused slot — `{"revision": "{revision}:{scene_id}", "snapshot":
/// <SceneDocument|null>, "access": "present"}` as a JSON string (the
/// same envelope style as `get_scene_snapshot`). No scene loaded
/// observes as `{"revision": "0:", "snapshot": null, "access":
/// "present"}` — the same values the legacy separate reads report,
/// now with the access state made explicit (TASK-462).
///
/// TASK-462 distinguishes "session busy" from "scene empty": when
/// the session lock cannot be read right now the envelope is
/// `{"revision": null, "snapshot": null, "access": "contended" |
/// "poisoned" | "absent"}` — `null` fields here mean *not read*,
/// never a publishable empty scene. The gateway keeps its last
/// known pair during contention, surfaces `poisoned` as a
/// persistent failure, and publishes the next coherent pair once
/// the session serves again. If the document cannot be serialized
/// the pair cannot be formed and both fields are `null` WITHOUT an
/// `access` field (`{"revision": null, "snapshot": null}`): the
/// explicit signal for the gateway to fall back to the legacy
/// bracketed reads. The legacy `get_scene_snapshot` /
/// `get_scene_revision` exports are unchanged for existing
/// consumers.
#[wasm_bindgen]
pub fn get_scene_observation() -> JsValue {
    let outcome = scene_session::observe_active_scene();
    let observation = match &outcome {
        scene_session::SceneObservationOutcome::Observed(observation) => observation,
        // Not read — never present an empty pair as scene state.
        _ => {
            return JsValue::from_str(&format!(
                "{{\"revision\":null,\"snapshot\":null,\"access\":{}}}",
                serde_json::to_string(outcome.access_str()).unwrap_or_else(|_| "\"absent\"".to_string())
            ));
        }
    };
    // Serialize the document exactly once (the same `to_string` the
    // legacy snapshot read performs) and splice it into the
    // envelope textually — a `to_value` round-trip through
    // `json!` would serialize the document twice and cost more
    // than the bracket it replaces (measured, TASK-438).
    let snapshot_json = match observation.doc.as_ref() {
        Some(doc) => match serde_json::to_string(doc) {
            Ok(json) => json,
            Err(_) => {
                return JsValue::from_str(
                    &serde_json::json!({ "revision": null, "snapshot": null }).to_string(),
                );
            }
        },
        None => "null".to_string(),
    };
    let revision_json = serde_json::to_string(&observation.revision_token)
        .unwrap_or_else(|_| "\"0:\"".to_string());
    let access_json = serde_json::to_string(outcome.access_str())
        .unwrap_or_else(|_| "\"present\"".to_string());
    JsValue::from_str(&format!(
        "{{\"revision\":{revision_json},\"snapshot\":{snapshot_json},\"access\":{access_json}}}"
    ))
}

/// Export a SceneDocument JSON string to runnable Bevy 0.20.1 Rust source code.
/// Returns a JSON string with shape:
/// `{ source: String, warnings: ExportWarning[] }`
///
/// Use `JSON.parse(returnedString)` on the JS side to get the object.
/// The envelope travels as a JSON string, not a `serde_wasm_bindgen::to_value`
/// object: that materializes as a JS `Map` whose entries are invisible to
/// property reads (`raw.source`), which silently emptied the export modal
/// (TASK-76, same failure as `get_texture_profile`).
#[wasm_bindgen]
pub fn export_code(doc_json: &str) -> Result<JsValue, JsValue> {
    let doc: SceneDocument = serde_json::from_str(doc_json)
        .map_err(|e| JsValue::from_str(&format!("Parse error: {}", e)))?;

    let schemas = schema::combined_registry();
    let result = code_export::export_rust_source(&doc, &schemas);

    let response = serde_json::json!({
        "source": result.source,
        "warnings": result.warnings,
    });

    Ok(JsValue::from_str(
        &serde_json::to_string(&response)
            .map_err(|e| JsValue::from_str(&format!("Serialize error: {}", e)))?,
    ))
}

// ─────────────────────────────────────────────────────────────────────────────
// Schema Registry Persistence — wasm_bindgen surface
// ─────────────────────────────────────────────────────────────────────────────

/// Helper: get a schema's JSON from the combined registry.
fn get_schema_json(type_id: &str) -> Result<String, JsValue> {
    let schema = schema::get_schema(type_id)
        .ok_or_else(|| JsValue::from_str(&format!("Schema not found: {}", type_id)))?;
    serde_json::to_string(&schema).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Get the source location for a component schema type_id.
/// Returns JSON string of SourceLocation or "null" if not found / not set.
#[wasm_bindgen]
pub fn find_source_location(type_id: &str) -> Result<String, JsValue> {
    match schema::get_schema(type_id) {
        Some(schema) => {
            Ok(serde_json::to_string(&schema.source_location)
                .unwrap_or_else(|_| "null".to_string()))
        }
        None => Ok("null".to_string()),
    }
}

/// Find all entity stable IDs in the current scene that have a component of the given type.
#[wasm_bindgen]
pub fn find_entities_by_type(type_id: &str) -> Result<String, JsValue> {
    let matching: Vec<String> = scene_session::snapshot_active_doc()
        .map(|doc| {
            doc.entities
                .iter()
                .filter(|e| e.components.iter().any(|c| c.type_id == type_id))
                .map(|e| e.id.as_str().to_string())
                .collect()
        })
        .unwrap_or_default();
    serde_json::to_string(&matching).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Helper: update project.json's schemas list (add or remove a type_id).
#[cfg(target_arch = "wasm32")]
async fn update_project_schemas(type_id: &str, add: bool) -> Result<(), String> {
    let mut project = if js_exists(PROJECT_FILE).await {
        match js_load_file(PROJECT_FILE).await {
            Ok(json_str) => {
                match serde_json::from_str::<ProjectMetadata>(&json_str) {
                    Ok(mut pm) => {
                        // SEM-5 (SDD-0046 S3): same as update_project_metadata —
                        // a silent default here would destroy a future-version
                        // project.json on write-back.
                        let v = editor_model::migration::parse_version_string(
                            "ProjectMetadata",
                            &pm.version,
                        )
                        .map_err(|e| e.to_string())?;
                        editor_model::migration::migrate::project_metadata(v, &mut pm)
                            .map_err(|e| e.to_string())?;
                        pm
                    }
                    Err(_) => ProjectMetadata::default(),
                }
            }
            Err(_) => ProjectMetadata::default(),
        }
    } else {
        ProjectMetadata::default()
    };

    if add {
        if !project.schemas.contains(&type_id.to_string()) {
            project.schemas.push(type_id.to_string());
        }
    } else {
        project.schemas.retain(|s| s != type_id);
    }

    let json = serde_json::to_string(&project).map_err(|e| e.to_string())?;
    js_save_file(PROJECT_FILE, &json).await
}

/// Save a schema to OPFS at `schemas/<type_id>.schema.json`.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn save_schema(type_id: &str) -> Result<String, JsValue> {
    let schema_json = get_schema_json(type_id)?;
    let path = persistence::schema_path(type_id);
    js_save_file(&path, &schema_json)
        .await
        .map_err(|e| JsValue::from_str(&e))?;
    update_project_schemas(type_id, true)
        .await
        .map_err(|e| JsValue::from_str(&e))?;
    Ok(path)
}

/// Load a schema from OPFS and register it in the combined registry.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn load_schema(type_id: &str) -> Result<String, JsValue> {
    let path = persistence::schema_path(type_id);
    let json_str = js_load_file(&path)
        .await
        .map_err(|e| JsValue::from_str(&e))?;
    let schema: schema::ComponentSchema = serde_json::from_str(&json_str)
        .map_err(|e| JsValue::from_str(&format!("Parse error: {}", e)))?;
    schema::register_schema(schema).map_err(|e| JsValue::from_str(&e.to_string()))?;
    Ok(json_str)
}

/// Delete a schema from OPFS and unregister it (built-ins protected).
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn delete_schema(type_id: &str) -> Result<(), JsValue> {
    if schema::is_builtin_type(type_id) {
        return Err(JsValue::from_str("Cannot delete built-in schema"));
    }
    let path = persistence::schema_path(type_id);
    let promise = opfs_delete_file_raw(&path);
    js_await(promise)
        .await
        .map_err(|e| JsValue::from_str(&format!("{:?}", e)))?;
    schema::unregister_schema(type_id).map_err(|e| JsValue::from_str(&e.to_string()))?;
    update_project_schemas(type_id, false)
        .await
        .map_err(|e| JsValue::from_str(&e))?;
    Ok(())
}

/// List all schemas (built-in + user).
#[wasm_bindgen]
pub fn list_schemas() -> Result<JsValue, JsValue> {
    let combined = schema::combined_registry();
    let type_ids: Vec<crate::schema::ComponentTypeId> =
        combined.into_iter().map(|s| s.type_id).collect();
    serde_wasm_bindgen::to_value(&type_ids).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Register a schema from JSON (in-memory only, no OPFS save).
/// Built-in schemas (editor.*) are rejected.
#[wasm_bindgen]
pub fn register_schema_from_json(schema_json: &str) -> Result<(), JsValue> {
    let schema: schema::ComponentSchema = serde_json::from_str(schema_json)
        .map_err(|e| JsValue::from_str(&format!("Parse error: {}", e)))?;
    schema::register_schema(schema).map_err(|e| JsValue::from_str(&e.to_string()))?;
    Ok(())
}

/// Unregister a schema (built-ins protected, no OPFS touch).
#[wasm_bindgen]
pub fn unregister_schema(type_id: &str) -> Result<(), JsValue> {
    schema::unregister_schema(type_id).map_err(|e| JsValue::from_str(&e.to_string()))
}

// ─────────────────────────────────────────────────────────────────────────────
// Hito 4 Order 7 — SceneComponent authoring WASM exports
// ─────────────────────────────────────────────────────────────────────────────

/// Create a new SceneComponent schema (Bevy 0.19 `#[derive(SceneComponent)]`).
/// Accepts a full `ComponentSchema` JSON. The schema's `kind` field MUST be
/// `SceneComponent` and `bound_scene_asset_ref` MUST reference an existing
/// scene asset.
///
/// Returns the registered schema's `type_id` on success.
#[wasm_bindgen]
pub fn create_scene_component(schema_json: &str) -> Result<JsValue, JsValue> {
    let mut schema: schema::ComponentSchema = serde_json::from_str(schema_json)
        .map_err(|e| JsValue::from_str(&format!("Parse error: {}", e)))?;
    if schema.kind != schema::SchemaKind::SceneComponent {
        return Err(JsValue::from_str(
            "create_scene_component requires kind = SceneComponent",
        ));
    }
    // Resolve the bound_scene_asset_ref (must be present and non-empty)
    let asset_ref = match &schema.bound_scene_asset_ref {
        Some(s) if !s.is_empty() => s.clone(),
        _ => {
            return Err(JsValue::from_str(
                "create_scene_component requires non-empty bound_scene_asset_ref",
            ));
        }
    };
    // Store the type_id to return before moving the schema
    let type_id = schema.type_id.clone();
    // Register via the standard path (validates SceneComponent requires binding)
    schema::register_schema(schema).map_err(|e| JsValue::from_str(&e.to_string()))?;
    // Note: the actual scene asset is not stored via this call — the caller
    // is expected to have already created the scene asset via the existing
    // create_scene_asset WASM export. The binding here is a pointer to the
    // existing asset (no further validation needed at this level).
    Ok(JsValue::from_str(&type_id))
}

/// Bind an existing schema to a scene asset. Pass `scene_asset_id = None`
/// to clear the binding (downgrades SceneComponent → Simple).
#[wasm_bindgen]
pub fn bind_scene_to_schema(type_id: &str, scene_asset_id: Option<String>) -> Result<(), JsValue> {
    // Read the current schema from the combined (built-in + user) registry,
    // mutate it, and re-register. The port impl allows overriding existing
    // `editor.*` entries (H2.2 — fixes a pre-existing bug where this
    // function would reject built-in overrides with CannotRegisterBuiltin).
    let mut schema = schema::get_schema(type_id)
        .ok_or_else(|| JsValue::from_str(&format!("Schema not found: {}", type_id)))?;
    match &scene_asset_id {
        Some(s) if !s.is_empty() => {
            schema.kind = schema::SchemaKind::SceneComponent;
            schema.bound_scene_asset_ref = Some(s.clone());
        }
        _ => {
            schema.kind = schema::SchemaKind::Simple;
            schema.bound_scene_asset_ref = None;
        }
    }
    schema::register_schema(schema).map_err(|e| JsValue::from_str(&e.to_string()))?;
    Ok(())
}

/// List all schemas with `kind = SceneComponent` as a JSON array.
#[wasm_bindgen]
pub fn list_scene_component_schemas() -> Result<JsValue, JsValue> {
    // Combined registry (built-ins + user): user-authored SceneComponents
    // must surface here too, or the Asset Browser never shows their
    // "Place (SceneComponent)" entry points.
    let schemas: Vec<schema::ComponentSchema> = schema::combined_registry()
        .into_iter()
        .filter(|s| s.kind == schema::SchemaKind::SceneComponent)
        .collect();
    let json = serde_json::to_string(&schemas)
        .map_err(|e| JsValue::from_str(&format!("Serialize error: {}", e)))?;
    Ok(JsValue::from_str(&json))
}

/// Check if a type_id is a built-in.
#[wasm_bindgen]
pub fn is_builtin_type(type_id: &str) -> bool {
    schema::is_builtin_type(type_id)
}

/// Combined registry size (built-ins + user).
#[wasm_bindgen]
pub fn combined_registry_size() -> usize {
    schema::combined_registry().len()
}

/// Return the full combined registry (built-ins + user) as a JSON array string.
/// Used by the AI-assisted editing frontend service to send schema context
/// to the Ollama/OpenAI proxy endpoint.
#[wasm_bindgen]
pub fn get_combined_schemas_json() -> String {
    let schemas = schema::combined_registry();
    serde_json::to_string(&schemas).unwrap_or_else(|_| "[]".to_string())
}

// ─────────────────────────────────────────────────────────────────────────────
// Scene Registry — multi-scene WASM surface
// ─────────────────────────────────────────────────────────────────────────────

/// Create a new scene with the given name.
/// Returns the actual name used (may differ if name was duplicate).
///
/// TASK-537: creating a scene must not steal the registry current
/// pointer when an unregistered (provisional) document is focused —
/// the fresh-editor boot state, where current is `None` precisely
/// because the open document has no registry entry yet. `create`
/// claims current whenever it is `None`, which pointed the UI's
/// active tab at the new scene while the focus still held the
/// provisional document: the first scene's tab vanished (reconcile
/// case 1) and became unreachable, and edits landed in the wrong
/// document. The prior current (None) is restored in that case;
/// with nothing focused, `create`'s claim stands unchanged.
#[wasm_bindgen]
pub fn scene_create(name: &str) -> Result<String, JsValue> {
    let prior_current = with_registry(|r| r.current_id());
    let created = with_registry_mut(|r| r.create(name)).map_err(|e| e.to_js_value())?;
    if prior_current.is_none()
        && scene_session::active_scene_observation().doc.is_some()
    {
        with_registry_mut(|r| r.set_current(None));
    }
    Ok(created)
}

/// TASK-539: create a new scene seeded with a copy of the
/// currently open scene's contents. This is the ONLY copy path —
/// plain `scene_create` always starts empty; the copy source is
/// the focused document (unsaved edits included), falling back to
/// the registry current entry when nothing is focused. The
/// TASK-537 focus rule applies unchanged: creating never steals
/// the current pointer from a provisional focused document.
/// Returns the actual name used (may differ if name was duplicate).
#[wasm_bindgen]
pub fn scene_create_copy(name: &str) -> Result<String, JsValue> {
    let source = scene_session::snapshot_active_doc().or_else(|| {
        let current = with_registry(|r| r.current_id())?;
        with_registry(|r| r.get(&current)).map(|entry| entry.scene)
    });
    let source = source
        .ok_or_else(|| JsValue::from_str("scene_create_copy: no current scene to copy from"))?;
    let prior_current = with_registry(|r| r.current_id());
    let created =
        with_registry_mut(|r| r.create_with_document(name, source)).map_err(|e| e.to_js_value())?;
    if prior_current.is_none() && scene_session::active_scene_observation().doc.is_some() {
        with_registry_mut(|r| r.set_current(None));
    }
    Ok(created)
}

/// Probe a scene switch. Returns `SwitchResult` indicating whether
/// the switch happened directly or requires a dirty-prompt round-trip.
///
/// - If `switched: true`: the scene was switched immediately (source was clean).
/// - If `dirty_prompt_required: true`: frontend must show dialog, then call
///   `scene_switch_commit(target_id)` after user resolves Save/Discard.
#[wasm_bindgen]
pub fn scene_switch(id: &str) -> Result<JsValue, JsValue> {
    // TASK-138 note: the UI guard is frontend-side (`logState.dirty`,
    // TASK-28 design); this probe remains the second line of defence
    // via the registry entry flag. A stricter backend pre-check here
    // was tried and reverted: bridge callers use scene_switch as a
    // setup primitive and must keep the historical semantics.
    let result = with_registry(|r| r.switch(id)).map_err(|e| e.to_js_value())?;

    if result.switched {
        // Perform the value-swap: store current to registry, load target into thread_locals
        perform_scene_swap(&result.source_name, id)
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
    }

    serde_wasm_bindgen::to_value(&result).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Commit a scene switch after the user resolves the dirty prompt.
/// Call this ONLY after Save or Discard has cleared the source's dirty flag.
#[wasm_bindgen]
pub fn scene_switch_commit(id: &str) -> Result<(), JsValue> {
    // Get the current id before we overwrite it (clone for use after lock release)
    let old_id =
        with_registry(|r| r.current_id()).ok_or_else(|| JsValue::from_str("No current scene"))?;

    with_registry_mut(|r| r.commit_switch(id)).map_err(|e| e.to_js_value())?;

    // Perform value-swap (old_id is owned, so safe to use after lock release)
    perform_scene_swap(&old_id, id).map_err(|e| JsValue::from_str(&e.to_string()))?;
    Ok(())
}

/// TASK-138: Discard-and-switch in one step. Reverts the current
/// scene to its saved baseline BEFORE the swap stores the focus, so
/// unsaved edits do not survive in the registry (the old Discard
/// path called `scene_switch_commit`, whose swap stored the dirty
/// focus doc+log back into the source entry).
#[wasm_bindgen]
pub fn scene_discard_and_switch(id: &str) -> Result<(), JsValue> {
    let old_id =
        with_registry(|r| r.current_id()).ok_or_else(|| JsValue::from_str("No current scene"))?;

    // Real discard: registry entry + focus return to the baseline
    // (created doc if never saved, last-saved doc otherwise).
    scene_session::discard_active_scene()
        .map_err(|e| JsValue::from_str(&format!("Failed to discard scene: {}", e)))?;

    with_registry_mut(|r| r.commit_switch(id)).map_err(|e| e.to_js_value())?;

    perform_scene_swap(&old_id, id).map_err(|e| JsValue::from_str(&e.to_string()))?;
    Ok(())
}

/// Perform the actual value-swap between scenes.
/// Stores current focus to registry[old_id], then loads registry[new_id]
/// into the focus.
fn perform_scene_swap(
    old_id: &str,
    new_id: &str,
) -> Result<(), scene_session::SceneSessionError> {
    scene_session::swap_scene(old_id, new_id)?;

    // restore the registry key as current after the swap (replace_active_doc
    // sets the registry current to the DOC's internal scene_id, which is NOT
    // the registry key — that breaks the name-keyed registry).
    with_registry_mut(|r| r.set_current(Some(new_id.to_string())));

    mark_dirty();
    Ok(())
}

/// Delete a scene. Fails if it's the last remaining scene.
#[wasm_bindgen]
pub fn scene_delete(id: &str) -> Result<(), JsValue> {
    with_registry_mut(|r| r.delete(id)).map_err(|e| e.to_js_value())
}

/// Rename a scene. Returns the actual new name (may differ if duplicate).
#[wasm_bindgen]
pub fn scene_rename(id: &str, new_name: &str) -> Result<String, JsValue> {
    // TASK-15 route (b): throw a typed JS object `{ code, message }` so the
    // TS boundary can discriminate failures (e.g. `NOT_FOUND`) without
    // parsing a JSON string. Success path unchanged: `String -> string`.
    with_registry_mut(|r| r.rename(id, new_name)).map_err(|e| e.to_js_object())
}

/// List all scenes with extended metadata (id, name, isCurrent, isDirty).
#[wasm_bindgen]
pub fn list_scenes_extended() -> JsValue {
    let mut scenes = with_registry(|r| r.list());
    // TASK-138: the current entry's stored scene is stale while focused
    // (edits live in the focus), so overlay the single unsaved truth.
    // Non-current entries report their baseline-derived flag, which
    // `store_to` recomputes at swap time.
    let current = with_registry(|r| r.current_id());
    if let Some(cur) = current.as_deref() {
        let dirty = scene_session::active_scene_dirty();
        for s in scenes.iter_mut() {
            if s.id == cur {
                s.is_dirty = dirty;
            }
        }
    }
    serde_wasm_bindgen::to_value(&scenes).unwrap_or_else(|_| JsValue::NULL)
}

/// Get the current scene ID.
#[wasm_bindgen]
pub fn get_current_scene_id() -> Option<String> {
    with_registry(|r| r.current_id())
}

/// List entities in a specific scene by scene ID.
/// Returns a vector of { stable_id, local_id, name } for each entity.
#[wasm_bindgen]
pub fn list_scene_entities(scene_id: &str) -> JsValue {
    let result: Vec<serde_json::Value> = with_registry(|r| {
        let entry = match r.get(scene_id) {
            Some(e) => e,
            None => return Vec::new(),
        };
        entry
            .scene
            .entities
            .iter()
            .map(|e| {
                serde_json::json!({
                    "stable_id": e.id.as_str(),
                    "local_id": e.local_id.as_str(),
                    "name": e.name,
                })
            })
            .collect()
    });
    serde_wasm_bindgen::to_value(&result).unwrap_or_else(|_| JsValue::NULL)
}

/// Discard unsaved changes in a scene by reverting it to its saved
/// baseline (TASK-138). The baseline is the created doc if the scene
/// was never saved, else the last-saved/loaded doc — the previous
/// OPFS-reload implementation errored for never-saved scenes and
/// left the registry dirty flag wrong.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn discard_scene_changes(id: &str) -> Result<(), JsValue> {
    let current_id = with_registry(|r| r.current_id());
    if current_id.as_deref() == Some(id) {
        scene_session::discard_active_scene()
            .map_err(|e| JsValue::from_str(&format!("Failed to discard scene: {}", e)))?;
    } else {
        with_registry_mut(|r| {
            let _ = r.discard_to_baseline(id);
        });
    }
    mark_dirty();
    Ok(())
}

// ─────────────────────────────────────────────────────────────────────────────
// load_project integration — populates SceneRegistry from OPFS
// ─────────────────────────────────────────────────────────────────────────────

/// Warm the asset body cache by loading all scene asset bodies from OPFS.
///
/// Called after `load_project` clears the cache. This ensures that subsequent
/// `place_scene_instance` calls find assets in cache without needing to load
/// them individually.
///
/// For each catalog entry, loads the body file and stores it keyed by
/// `logical_path` in the cache.
#[cfg(target_arch = "wasm32")]
async fn warm_asset_body_cache() {
    use crate::scene_asset::SceneAssetDocument;

    // Access the catalog that was just loaded
    let entries: Vec<editor_model::scene_asset_catalog::SceneAssetCatalogEntry> =
        crate::asset_state::with_asset_catalog(|cat| cat.list_all().into_iter().cloned().collect());

    for entry in entries {
        let path = &entry.logical_path;
        let body_exists = js_exists(&persistence::asset_path(path)).await;
        if !body_exists {
            continue; // Skip missing bodies (catalog warnings already emitted)
        }

        match js_load_file(&persistence::asset_path(path)).await {
            Ok(body_json) => {
                match serde_json::from_str::<SceneAssetDocument>(&body_json) {
                    Ok(doc) => {
                        with_asset_body_cache_mut(|cache| {
                            cache.insert(path.clone(), doc);
                        });
                    }
                    Err(_) => {
                        // Skip invalid JSON - catalog warnings already handle this
                    }
                }
            }
            Err(_) => {
                // Skip load failures
            }
        }
    }
}

/// Load complete project: project.json + schemas + all scenes (atomic).
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn load_project() -> Result<(), JsValue> {
    // TASK-709: the project gate throws typed `{code, message}` JSON
    // (TASK-336 shape) so the frontend discriminates absence /
    // corruption / IO by stable `ErrorCode`, never by message text.
    // Messages stay byte-identical to the historical plain strings.
    use editor_model::error_code::ErrorCode;
    use editor_protocol::dispatch_error::typed_error_string;
    if !js_exists(PROJECT_FILE).await {
        return Err(JsValue::from_str(&typed_error_string(
            ErrorCode::NoSavedProject,
            "project.json not found",
        )));
    }
    let project_json = js_load_file(PROJECT_FILE).await.map_err(|e| {
        JsValue::from_str(&typed_error_string(ErrorCode::StoreError, &e))
    })?;
    let mut project: ProjectMetadata = serde_json::from_str(&project_json).map_err(|e| {
        JsValue::from_str(&typed_error_string(
            ErrorCode::InvalidFormat,
            &format!("Parse error: {}", e),
        ))
    })?;
    // SEM-5 (SDD-0046 S3): migrate old project formats; future versions
    // surface a typed error (never a silent empty project).
    let v = editor_model::migration::parse_version_string("ProjectMetadata", &project.version)
        .map_err(|e| {
            JsValue::from_str(&typed_error_string(
                ErrorCode::UnsupportedVersion,
                &e.to_string(),
            ))
        })?;
    editor_model::migration::migrate::project_metadata(v, &mut project).map_err(|e| {
        JsValue::from_str(&typed_error_string(
            ErrorCode::UnsupportedVersion,
            &e.to_string(),
        ))
    })?;

    // Step A: Clear the active-path asset body cache (H2.4; formerly `ASSET_BODY_CACHE` thread_local).
    with_asset_body_cache_mut(|cache| {
        cache.clear();
    });

    // Register all schemas first (so AddComponent validates against them)
    for schema_id in &project.schemas {
        load_schema(schema_id).await.map_err(|e| {
            JsValue::from_str(&format!(
                "Failed to load schema {}: {:?}",
                schema_id,
                e.as_string().unwrap_or_default()
            ))
        })?;
    }

    // Load all scenes into the registry
    let active = project.active_scene.clone();
    for scene_name in &project.scenes {
        let path = persistence::scene_path(scene_name);
        if js_exists(&path).await {
            match js_load_file(&path).await {
                Ok(json_str) => {
                    let doc: SceneDocument = serde_json::from_str(&json_str).unwrap_or_else(|_| {
                        crate::document::SceneDocument {
                            version: "0.1".to_string(),
                            scene_id: format!("loaded-{}", crate::time::now_nanos()),
                            name: scene_name.clone(),
                            entities: Vec::new(),
                            instances: BTreeMap::new(),
                            extension_data: BTreeMap::new(),
                        }
                    });
                    let log = OperationLog::new_const();
                    with_registry_mut(|r| r.load_scene(scene_name.clone(), doc, log));
                }
                Err(_) => {
                    // Skip scenes that fail to load; they'll be absent from registry
                }
            }
        }
    }

    // Set active scene (defaults to first if not specified)
    let active_id = active.or_else(|| project.scenes.first().cloned());
    with_registry_mut(|r| r.set_current(active_id.clone()));

    // Load the active scene into SCENE_DOC thread_local for preview
    if let Some(ref active_name) = active_id {
        let path = persistence::scene_path(active_name);
        if js_exists(&path).await {
            if let Ok(json_str) = js_load_file(&path).await {
                if let Ok(doc) = serde_json::from_str::<SceneDocument>(&json_str) {
                    scene_session::replace_active_doc(doc)
                        .map_err(|e| JsValue::from_str(&format!("Failed to load scene: {}", e)))?;
                }
            }
        }
    }

    // Rebuild Scene Asset catalog from project.scene_assets (ADR-0008 §Decision).
    // For each catalog entry, check if the body file exists. If missing, emit a
    // typed CatalogWarning (S16) and KEEP the entry — never silent delete.
    clear_asset_catalog_warnings();
    let mut catalog = SceneAssetCatalog::new();
    for entry in &project.scene_assets {
        let lp = &entry.logical_path;
        let body_exists = js_exists(&persistence::asset_path(lp)).await;
        if !body_exists {
            // Orphan: body file is missing. Emit typed warning and keep entry.
            let warning = CatalogWarning {
                code: "orphaned_index".to_string(),
                message: format!(
                    "asset '{}' (id={}) is listed in project.json but the body file is missing",
                    lp, entry.asset_id
                ),
                asset_id: Some(entry.asset_id.clone()),
                logical_path: Some(lp.clone()),
            };
            // Push warning to the session (v0.91 PR2).
            let warning_clone = warning.clone();
            let _ = crate::ports_bridge::with_session_mut(|sess| {
                sess.asset_state_mut(&editor_model::ids::DocumentPath::new(
                    crate::asset_state::ACTIVE_ASSET_PATH,
                ))
                .catalog_warnings
                .push(warning_clone);
            });
        }
        // Register the entry (keep it regardless of orphan status)
        if let Err(e) = catalog.register(entry.clone()) {
            // If registration fails (e.g., duplicate), still keep the entry in warnings
            let warning = CatalogWarning {
                code: "catalog_error".to_string(),
                message: format!("failed to register asset '{}': {}", lp, e),
                asset_id: Some(entry.asset_id.clone()),
                logical_path: Some(lp.clone()),
            };
            // Push warning to the session (v0.91 PR2).
            let warning_clone = warning.clone();
            let _ = crate::ports_bridge::with_session_mut(|sess| {
                sess.asset_state_mut(&editor_model::ids::DocumentPath::new(
                    crate::asset_state::ACTIVE_ASSET_PATH,
                ))
                .catalog_warnings
                .push(warning_clone);
            });
        }
    }
    // Store the rebuilt catalog in the session (v0.91 PR2).
    // TASK-337: a lost store must fail the load, not report Ok
    // over a session that never received the catalog.
    let catalog_clone = catalog.clone();
    crate::ports_bridge::with_session_mut(|sess| {
        sess.asset_state_mut(&editor_model::ids::DocumentPath::new(
            crate::asset_state::ACTIVE_ASSET_PATH,
        ))
        .catalog = Some(catalog_clone);
    })
    .ok_or_else(|| JsValue::from_str("editor session unavailable"))?;

    // Rebuild the World catalog from project.worlds (ADR-0037).
    // Without this, WORLD_CATALOG stays unset and every world_*_wasm
    // call panics ("WORLD_CATALOG is not set; call set_world_catalog()
    // first"). World entries are SceneAssetCatalogEntry with role Level,
    // mirroring what create_world_wasm registers.
    let mut world_catalog = SceneAssetCatalog::new();
    for entry in &project.worlds {
        let catalog_entry = SceneAssetCatalogEntry {
            asset_id: entry.world_id.as_str().to_string(),
            logical_path: entry.logical_path.clone(),
            role: SceneAssetRole::Level,
            current_version: entry.current_version,
            tags: Vec::new(),
            created_at: entry.created_at,
            updated_at: entry.updated_at,
            preview_resource: None,
        };
        let _ = world_catalog.register(catalog_entry);
    }
    crate::world_state::set_world_catalog(world_catalog);

    // Step D4: Warm the active-path asset body cache with all scene asset bodies
    warm_asset_body_cache().await;

    Ok(())
}

/// TASK-504 (R12-A) receipt for `save_scene`: the PERSISTED snapshot's
/// identity as returned by the write itself — destination name, the
/// document's stable `sceneId`, and the focus revision captured with
/// the snapshot — plus how the focus relates to that snapshot AFTER
/// the deferred OPFS awaits (`current` / `advanced` / `otherScene` /
/// `none`). Serialized camelCase over the existing `String` return, so
/// the JS signature is unchanged.
#[cfg(target_arch = "wasm32")]
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SaveSceneReceipt {
    path: String,
    name: String,
    scene_id: String,
    persisted_revision: u64,
    current_revision: u64,
    current_scene_id: Option<String>,
    focus_state: &'static str,
}

/// Save the current SceneDocument to OPFS at `scenes/<name>.scene.json`.
///
/// TASK-504 (R12-A): confirmation is scoped to the snapshot actually
/// written. The coherent pre-write observation captures
/// `(scene_id, revision)`; after the awaits, only the destination
/// entry's baseline moves to the persisted doc, and the focus is
/// stamped/cleaned only when it still IS that revision
/// (`confirm_focus_saved`). Edits made during the write stay dirty,
/// a scene switch during the write is never renamed or cleaned, and
/// no other registry entry is touched — the frontend confirms from
/// the returned receipt instead of reloading the whole project.
/// Returns the JSON receipt ([`SaveSceneReceipt`]).
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn save_scene(name: &str) -> Result<String, JsValue> {
    let observation = scene_session::active_scene_observation();
    let mut doc = observation
        .doc
        .clone()
        .ok_or_else(|| JsValue::from_str("No scene loaded — call load_scene_json first"))?;
    let persisted_scene_id = doc.scene_id.clone();
    // Revision half of the coherent observation token ("{revision}:{scene_id}").
    let persisted_revision: u64 = observation
        .revision_token
        .split(':')
        .next()
        .and_then(|r| r.parse().ok())
        .unwrap_or(0);
    // TASK-138 (D137-B): stamp the save name into the document itself.
    // Previously only the OPFS filename/project list got `name`; the
    // focused doc kept its stale internal name (e.g. "Default Scene"
    // for a scene created as Audit137A), and the value-swap at switch
    // stored that doc back into the registry entry — renaming the tab.
    doc.name = name.to_string();
    let doc_json =
        serde_json::to_string(&doc).map_err(|e| JsValue::from_str(&format!("serialize: {e}")))?;

    let path = persistence::scene_path(name);
    js_save_file(&path, &doc_json)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    update_project_metadata(name)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // The write persisted exactly `doc` at `persisted_revision`.
    // Confirm against the focus as it is NOW: the user may have kept
    // editing this scene, or switched to another, while OPFS awaited.
    let confirmation = scene_session::confirm_focus_saved(
        &persisted_scene_id,
        persisted_revision,
        name,
    )
    .map_err(|e| JsValue::from_str(&format!("Failed to confirm scene saved: {e}")))?;

    // Baseline := persisted snapshot for the destination ONLY. The
    // registry working scene syncs solely when the persisted revision
    // is still focused; otherwise post-snapshot edits (in the focus,
    // or swapped into this entry when the user moved away) survive
    // untouched and the entry recomputes dirty against the baseline.
    let outcome = with_registry_mut(|r| {
        r.mark_saved_baseline_for(name, doc.clone(), confirmation.is_current())
    });
    // First save: bind the registry current pointer to the new entry
    // only when its document is still the focused one — registering
    // the destination, never steering the user's focus by itself.
    let focus_is_saved_scene = confirmation.is_current()
        || matches!(
            confirmation,
            scene_session::FocusSaveConfirmation::Advanced { .. }
        );
    if outcome.created && focus_is_saved_scene {
        with_registry_mut(|r| r.set_current(Some(name.to_string())));
    }
    mark_dirty();
    let receipt = SaveSceneReceipt {
        path,
        name: name.to_string(),
        scene_id: persisted_scene_id,
        persisted_revision,
        current_revision: confirmation.current_revision(),
        current_scene_id: confirmation.current_scene_id().map(str::to_string),
        focus_state: confirmation.state_str(),
    };
    serde_json::to_string(&receipt)
        .map_err(|e| JsValue::from_str(&format!("serialize receipt: {e}")))
}

/// Resync Scene Instances on scene load.
///
/// Checks each instance's `asset_version_seen` against the current asset version.
/// If the asset has been bumped, calls `resync` to reclassify overrides.
///
/// Design S8/S9: Never silently delete overrides — orphaned patches are moved
/// to `orphaned_overrides` and a `ResyncReport` is returned for UI surfacing.
///
/// Returns a Vec of (instance_id, ResyncReport) for each instance that was
/// resynced. Empty Vec if no instances or no version mismatches.
fn resync_instances_on_load(
    doc: &mut SceneDocument,
) -> Vec<(crate::document::StableId, ResyncReport)> {
    use crate::scene_instance_overrides::resync;

    let mut reports = Vec::new();

    for (instance_id, instance) in doc.instances.iter_mut() {
        // Look up asset in catalog to get current version
        // First resolve the logical path to an asset_id, then look up the entry
        let asset_id = match with_asset_catalog(|cat| {
            cat.resolve_path(instance.asset_ref.as_str())
                .map(|s| s.to_string())
        }) {
            Some(id) => id,
            None => continue, // Unresolved path — skip
        };
        let entry = match with_asset_catalog(|cat| cat.get(&asset_id).cloned()) {
            Some(e) => e,
            None => continue, // Missing catalog entry — skip
        };

        // Check if version has changed
        if instance.asset_version_seen >= entry.current_version {
            continue; // No version bump
        }

        // Look up asset body in cache
        let asset = match with_asset_body_cache(|cache| cache.get(&entry.logical_path).cloned()) {
            Some(a) => a,
            None => continue, // Not in cache — skip (cache should be warm)
        };

        // Run resync
        let report = resync(&asset, instance, entry.current_version);
        reports.push((instance_id.clone(), report));
    }

    reports
}

#[cfg(target_arch = "wasm32")]
pub async fn load_scene(name: &str) -> Result<(), JsValue> {
    let path = persistence::scene_path(name);
    let json_str = js_load_file(&path)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    let mut doc: SceneDocument = serde_json::from_str(&json_str)
        .map_err(|e| JsValue::from_str(&format!("Parse error: {}", e)))?;

    // Run resync to catch any asset version bumps since last save
    let reports = resync_instances_on_load(&mut doc);
    // Store in session for UI to drain via get_resync_reports() (H2.4)
    crate::asset_state::set_resync_reports(reports);

    scene_session::replace_active_doc(doc)
        .map_err(|e| JsValue::from_str(&format!("Failed to load scene: {}", e)))?;
    Ok(())
}

// ─────────────────────────────────────────────────────────────────────────────
// Scene Asset Authoring — WASM surface (ADR-0007, design §6)
// ─────────────────────────────────────────────────────────────────────────────

/// Apply an AssetCommand to the active SceneAssetDocument, mutating it and
/// producing an inverse command for undo. Returns the inverse as JSON.
///
/// Does NOT call mark_dirty() — asset changes don't affect the Bevy preview.
#[wasm_bindgen]
pub fn dispatch_asset_command(cmd_json: &str) -> Result<String, JsValue> {
    let cmd: AssetCommand = serde_json::from_str(cmd_json)
        .map_err(|e| JsValue::from_str(&format!("Invalid command JSON: {}", e)))?;

    // v0.91 PR5: always route through AssetTransactionKernel. Legacy path removed.
    dispatch_asset_command_via_kernel(cmd).map_err(|e| JsValue::from_str(&e))
}

/// Kernel path: route an asset command through AssetTransactionKernel.
///
/// Returns `String` errors (not `JsValue`) so the kernel path is
/// exercisable from native tests — `JsValue` construction panics off
/// wasm32. Mirrors `dispatch_command_via_kernel` for scenes.
pub fn dispatch_asset_command_via_kernel(cmd: AssetCommand) -> Result<String, String> {
    use crate::transaction_bridge::asset_transaction_kernel;
    use editor_model::session::HistoryScope;
    use editor_model::transaction::{ChangeOrigin, ChangeSet};

    let timestamp = crate::time::now_nanos();

    // Wrap single command in a ChangeSet.
    let mut cs = ChangeSet::new(
        format!("asset-cmd-{}", timestamp),
        ChangeOrigin::Human,
        editor_model::Principal::User,
        "asset edit".to_string(),
    );
    cs.add_resource(editor_model::ResourceKind::SceneAsset, "assets/current.asset.json");
    cs.push_op(cmd.clone());

    // H2.4: take the focus out so the kernel call doesn't hold the session
    // mutex. The take/write-back pattern matches `dispatch_command` for
    // scenes (H2.3): release the lock for the duration of apply, then put
    // the focus back. Without this, any nested call that re-enters the
    // session (preview rebuild, validation, etc.) would deadlock.
    let result_json = {
        let mut focus = crate::ports_bridge::with_asset_mut(|s| {
            s.take_focused_asset().unwrap_or_default()
        })
        .ok_or_else(|| "EditorSession unavailable".to_string())?;

        if focus.is_empty() {
            return Err("No asset open — call open_scene_asset first".to_string());
        }

        // Capture the fallible outcome first, then write the focus back
        // BEFORE propagating any error with `?` (TASK-13). Returning
        // early from inside the take — as the previous `?` on the kernel
        // result did — dropped the focus, losing the open doc, its undo
        // history and its dirty state on any rejected command. This
        // mirrors the guard in `dispatch_command_via_kernel`.
        let outcome =
            (|| -> Result<AssetCommand, String> {
                let mut history = HistoryScope::new();
                let kernel = asset_transaction_kernel();

                let (doc, log) = match &mut focus {
                    editor_model::AssetFocus::Focused { doc, log } => (doc, log),
                    editor_model::AssetFocus::Empty => unreachable!("checked above"),
                };

                let receipt = kernel
                    .apply_atomic(&cs, doc, &mut history)
                    .map_err(|e| format!("kernel apply failed: {}", e))?;

                let inverse = receipt.inverses.into_iter().next().unwrap_or_else(|| {
                    AssetCommand::RenameEntity {
                        local_id: String::new(),
                        old_name: None,
                        new_name: String::new(),
                    }
                });

                // Record in the asset operation log.
                log.record(&cmd, inverse.clone());

                Ok(inverse)
            })();

        // Write the (possibly mutated) focus back in both cases, and only
        // then propagate a captured error. TASK-337: a lost write-back
        // is an error, not an `Ok` over the pre-command focus.
        crate::ports_bridge::with_asset_mut(|s| {
            s.set_focused_asset(focus);
        })
        .ok_or_else(|| "EditorSession unavailable".to_string())?;

        let inverse = outcome?;

        serde_json::to_string(&inverse).map_err(|e| format!("Failed to serialize inverse: {}", e))
    }?;

    Ok(result_json)
}

/// Legacy v0.88 path: direct dispatch through asset_command::apply.
/// v0.91 PR5: removed. The kernel path is the only dispatch (ADR-0032).

/// Undo the last asset command. Returns the inverse command JSON.
#[wasm_bindgen]
pub fn undo_asset() -> Result<String, JsValue> {
    with_asset_doc_and_log_mut(|doc, log| {
        // TASK-278: schema-aware replay — defaults materialize from the
        // explicitly wired registry, not the retired ambient cell.
        let apply = crate::asset_command::SchemasAwareApply(
            crate::ports_bridge::with_user_schema_registry(),
        );
        log.undo(doc, &apply)
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        serde_json::to_string(&())
            .map_err(|e| JsValue::from_str(&format!("Failed to serialize: {}", e)))
    })
    .map_err(|e| JsValue::from_str(e))?;
    Ok(String::new())
}

/// Redo the next asset command.
#[wasm_bindgen]
pub fn redo_asset() -> Result<String, JsValue> {
    with_asset_doc_and_log_mut(|doc, log| {
        let apply = crate::asset_command::SchemasAwareApply(
            crate::ports_bridge::with_user_schema_registry(),
        );
        log.redo(doc, &apply)
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        serde_json::to_string(&())
            .map_err(|e| JsValue::from_str(&format!("Failed to serialize: {}", e)))
    })
    .map_err(|e| JsValue::from_str(e))?;
    Ok(String::new())
}

/// Returns asset operation log metadata as JSON.
#[wasm_bindgen]
pub fn get_asset_log_state() -> String {
    with_asset_log(|log| {
        serde_json::json!({
            "size": log.get_log_size(),
            "can_undo": log.can_undo(),
            "can_redo": log.can_redo(),
            "cursor": log.get_cursor(),
            "dirty": log.is_dirty(),
        })
        .to_string()
    })
}

// ─────────────────────────────────────────────────────────────────────────────
// Logic Graph WASM surface
// ─────────────────────────────────────────────────────────────────────────────

/// Apply a LogicCommand to the active LogicGraphAsset, mutating it and
/// producing an inverse command for undo. Returns the inverse as JSON.
#[wasm_bindgen]
pub fn dispatch_logic_command(cmd_json: &str) -> Result<String, JsValue> {
    let cmd: LogicCommand = serde_json::from_str(cmd_json)
        .map_err(|e| JsValue::from_str(&format!("Invalid command JSON: {}", e)))?;

    // v0.91 PR5: always route through LogicTransactionKernel. Legacy path removed.
    dispatch_logic_command_via_kernel(cmd).map_err(|e| JsValue::from_str(&e))
}

/// Kernel path: route a logic command through LogicTransactionKernel.
///
/// TASK-14 (mirrors `dispatch_asset_command_via_kernel`): take the
/// focused doc+log out of the session slot so the kernel call does not
/// hold the session mutex, capture the fallible outcome first, write
/// the doc+log back BEFORE propagating any error with `?`, and only
/// then return. Returning early from inside the take would silently
/// lose the open graph, its undo history, and its dirty state on any
/// rejected command.
pub fn dispatch_logic_command_via_kernel(cmd: LogicCommand) -> Result<String, String> {
    use crate::transaction_bridge::logic_transaction_kernel;
    use editor_model::session::HistoryScope;
    use editor_model::transaction::{ChangeOrigin, ChangeSet};

    let timestamp = crate::time::now_nanos();

    // Wrap single command in a ChangeSet.
    let mut cs = ChangeSet::new(
        format!("logic-cmd-{}", timestamp),
        ChangeOrigin::Human,
        editor_model::Principal::User,
        "logic edit".to_string(),
    );
    cs.add_resource(editor_model::ResourceKind::LogicGraph, "logic/current.graph.json");
    cs.push_op(cmd.clone());

    let taken = crate::ports_bridge::with_session_mut(|sess| {
        let state = sess.logic_state_mut(&editor_model::ids::DocumentPath::new(crate::logic_state::ACTIVE_LOGIC_GRAPH_PATH));
        (state.active_doc.take(), state.active_log.take())
    })
    .ok_or_else(|| "EditorSession unavailable".to_string())?;
    let (mut doc_opt, mut log_opt) = taken;

    let outcome = (|| -> Result<String, String> {
        let doc = doc_opt.as_mut().ok_or_else(|| {
            "No logic graph open — call create_logic_graph_asset first".to_string()
        })?;

        let mut history = HistoryScope::new();
        let kernel = logic_transaction_kernel();

        let receipt = kernel
            .apply_atomic(&cs, doc, &mut history)
            .map_err(|e| format!("kernel apply failed: {}", e))?;

        // Extract the inverse.
        let inverse =
            receipt
                .inverses
                .into_iter()
                .next()
                .unwrap_or_else(|| LogicCommand::RemoveNode {
                    node_id: NodeId(String::new()),
                });

        // Record in logic operation log for undo/redo.
        log_opt
            .get_or_insert_with(LogicOperationLog::new)
            .record(&cmd, inverse.clone());

        serde_json::to_string(&inverse).map_err(|e| format!("Failed to serialize inverse: {}", e))
    })();

    // Write the (possibly mutated) doc+log back in both cases, and
    // only then propagate a captured error (TASK-13 lesson).
    // TASK-337: a lost write-back is an error, not `Ok` over the
    // pre-command graph.
    let written = crate::ports_bridge::with_session_mut(|sess| {
        let state = sess.logic_state_mut(&editor_model::ids::DocumentPath::new(crate::logic_state::ACTIVE_LOGIC_GRAPH_PATH));
        state.active_doc = doc_opt;
        state.active_log = log_opt;
    });
    match written {
        Some(()) => outcome,
        None => Err("EditorSession unavailable".to_string()),
    }
}

/// Legacy v0.88 path: direct dispatch through logic_command::apply.
/// v0.91 PR5: removed. The kernel path is the only dispatch (ADR-0032).

/// Undo the last logic command.
#[wasm_bindgen]
pub fn undo_logic() -> Result<String, JsValue> {
    let result_json = crate::logic_state::with_logic_doc_and_log_mut(|doc, log| {
        log.undo(doc)
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        serde_json::to_string(&())
            .map_err(|e| JsValue::from_str(&format!("Failed to serialize: {}", e)))
    })
    .map_err(|e| JsValue::from_str(e))??;
    Ok(result_json)
}

/// Redo the next logic command.
#[wasm_bindgen]
pub fn redo_logic() -> Result<String, JsValue> {
    let result_json = crate::logic_state::with_logic_doc_and_log_mut(|doc, log| {
        log.redo(doc)
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        serde_json::to_string(&())
            .map_err(|e| JsValue::from_str(&format!("Failed to serialize: {}", e)))
    })
    .map_err(|e| JsValue::from_str(e))??;
    Ok(result_json)
}

/// Returns logic operation log metadata as JSON.
#[wasm_bindgen]
pub fn get_logic_log_state() -> String {
    with_logic_log(|log| {
        serde_json::json!({
            "size": log.get_log_size(),
            "can_undo": log.can_undo(),
            "can_redo": log.can_redo(),
            "cursor": log.get_cursor(),
        })
        .to_string()
    })
}

/// Get the active LogicGraphAsset as JSON.
#[wasm_bindgen]
pub fn get_logic_graph() -> Result<String, JsValue> {
    with_logic_graph_mut(|doc_opt| {
        let doc = doc_opt
            .as_ref()
            .ok_or_else(|| JsValue::from_str("No logic graph open"))?;
        serde_json::to_string(doc)
            .map_err(|e| JsValue::from_str(&format!("Failed to serialize: {}", e)))
    })
}

/// Create a new empty LogicGraphAsset and set it as the active graph.
/// Saves the body to OPFS (catalog-first per ADR-0019) and registers in the
/// in-memory catalog.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn create_logic_graph_asset(
    asset_id: &str,
    logical_path: &str,
) -> Result<String, JsValue> {
    use crate::logic_graph::{LogicGraphAsset, LogicGraphCatalogEntry};

    let doc = LogicGraphAsset {
        asset_id: asset_id.to_string(),
        logical_path: logical_path.to_string(),
        version: 1,
        ..Default::default()
    };

    let now = crate::time::now_millis();

    // 1. Register in the in-memory catalog
    let entry = LogicGraphCatalogEntry {
        asset_id: asset_id.to_string(),
        logical_path: logical_path.to_string(),
        builtin: false,
        created_at: now,
        updated_at: now,
    };
    with_logic_graph_catalog_mut(|cat| {
        // Ignore duplicate errors — if it's already registered, just proceed
        let _ = cat.register(entry);
    });

    // 2. Save body to OPFS (catalog-first: body saved after catalog registration)
    if let Err(e) = crate::logic_graph::save_logic_graph_body(&doc).await {
        // Log but don't fail — the in-memory state is valid
        web_sys::console::error_1(
            &format!("[create_logic_graph_asset] OPFS save failed: {}", e).into(),
        );
    }

    // 3. Set as active graph
    with_logic_graph_mut(|doc_opt| {
        *doc_opt = Some(doc.clone());
    });

    // 4. Clear the operation log for the new graph
    with_logic_log_mut(|log| {
        log.clear();
    });

    serde_json::to_string(&doc)
        .map_err(|e| JsValue::from_str(&format!("Failed to serialize: {}", e)))
}

/// Non-WASM stub for create_logic_graph_asset.
#[cfg(not(target_arch = "wasm32"))]
#[wasm_bindgen]
pub fn create_logic_graph_asset(asset_id: &str, logical_path: &str) -> Result<String, JsValue> {
    use crate::logic_graph::LogicGraphAsset;
    let doc = LogicGraphAsset {
        asset_id: asset_id.to_string(),
        logical_path: logical_path.to_string(),
        version: 1,
        ..Default::default()
    };
    let json = serde_json::to_string(&doc)
        .map_err(|e| JsValue::from_str(&format!("Failed to serialize: {}", e)))?;
    with_logic_graph_mut(|doc_opt| {
        *doc_opt = Some(doc);
    });
    with_logic_log_mut(|log| {
        log.clear();
    });
    Ok(json)
}

/// Open an existing LogicGraphAsset from OPFS by asset_id.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn open_logic_graph_asset(asset_id: &str) -> Result<String, JsValue> {
    // 1. Look up the catalog entry
    let entry = with_logic_graph_catalog(|cat| cat.get(asset_id).cloned())
        .ok_or_else(|| JsValue::from_str(&format!("Logic graph not found: {}", asset_id)))?;

    // 2. Load the body. Built-in recipes live embedded in the binary
    // (catalogued by seed_builtin_recipes_to_catalog, bodies via
    // logic_recipes) and have no OPFS file, so serve them from the
    // recipe registry; user graphs load from OPFS as before.
    let doc: crate::logic_graph::LogicGraphAsset = if entry.builtin {
        crate::logic_evaluator::get_logic_graph_asset(asset_id).ok_or_else(|| {
            JsValue::from_str(&format!("Built-in logic recipe not found: {}", asset_id))
        })?
    } else {
        crate::logic_graph::load_logic_graph_body(&entry.logical_path)
            .await
            .map_err(|e| JsValue::from_str(&e))?
    };

    // 3. Set as active graph
    with_logic_graph_mut(|doc_opt| {
        *doc_opt = Some(doc.clone());
    });

    // 4. Clear the operation log
    with_logic_log_mut(|log| {
        log.clear();
    });

    serde_json::to_string(&doc)
        .map_err(|e| JsValue::from_str(&format!("Failed to serialize: {}", e)))
}

/// Non-WASM stub for open_logic_graph_asset.
#[cfg(not(target_arch = "wasm32"))]
#[wasm_bindgen]
pub fn open_logic_graph_asset(_asset_id: &str) -> Result<String, JsValue> {
    Err(JsValue::from_str(
        "open_logic_graph_asset not available on non-WASM target",
    ))
}

/// List all logic graph assets from the in-memory catalog.
/// Returns the catalog entries as JSON.
#[wasm_bindgen]
pub fn list_logic_graph_assets() -> Result<String, JsValue> {
    // Seed built-in recipes into the catalog so they appear in the listing.
    crate::logic_state::seed_builtin_recipes_to_catalog();
    let entries: Vec<crate::logic_graph::LogicGraphCatalogEntry> =
        with_logic_graph_catalog(|cat| cat.list_all().to_vec());
    serde_json::to_string(&entries)
        .map_err(|e| JsValue::from_str(&format!("Failed to serialize: {}", e)))
}

/// Current logic graph catalog revision as a decimal string (TASK-44).
/// Monotonic: moves once per applied catalog mutation (register /
/// unregister / seed insert). Cheap scalar read so the frontend can
/// detect missed invalidations without re-listing the whole catalog.
/// Deliberately does NOT seed built-ins — seeding is a mutation owned
/// by `list_logic_graph_assets`; a read here must stay side-effect free.
#[wasm_bindgen]
pub fn get_logic_graph_catalog_revision() -> Result<String, JsValue> {
    let revision = with_logic_graph_catalog(|cat| cat.revision());
    Ok(revision.to_string())
}

/// Get node descriptors from the global registry as JSON.
#[wasm_bindgen]
pub fn get_node_descriptors() -> Result<String, JsValue> {
    let registry = crate::logic_evaluator::global_node_registry();
    let descriptors: Vec<_> = registry.all_descriptors().values().cloned().collect();
    serde_json::to_string(&descriptors)
        .map_err(|e| JsValue::from_str(&format!("Failed to serialize: {}", e)))
}

// ─────────────────────────────────────────────────────────────────────────────
// Scene Asset Catalog WASM functions (design §6)
// ─────────────────────────────────────────────────────────────────────────────

/// Create a new Scene Asset with the given name and role.
/// Returns the new catalog entry as JSON.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn create_scene_asset(name: &str, role: &str) -> Result<String, JsValue> {
    use crate::scene_asset::SceneAssetRole;

    let role = match role {
        "actor" => SceneAssetRole::Actor,
        "fragment" => SceneAssetRole::Fragment,
        "screen" => SceneAssetRole::Screen,
        "level" => SceneAssetRole::Level,
        "ui" => SceneAssetRole::Ui,
        "effect" => SceneAssetRole::Effect,
        _ => return Err(JsValue::from_str(&format!("Unknown role: {}", role))),
    };

    let normalized_path = editor_model::scene_asset_catalog::normalize_logical_path(name);
    let asset_id = editor_model::scene_asset_catalog::mint_asset_id(
        &crate::time::JsSysClock::new(),
        &editor_model::scene_asset_catalog::random_hex_8(&crate::time::JsSysClock::new()),
    );

    // Check for duplicate path
    let duplicate = with_asset_catalog(|cat| cat.resolve_path(&normalized_path).is_some());
    if duplicate {
        return Err(JsValue::from_str(&format!(
            "Duplicate logical path: {}",
            normalized_path
        )));
    }

    let now = crate::time::now_millis();

    let entry = editor_model::scene_asset_catalog::SceneAssetCatalogEntry {
        asset_id: asset_id.clone(),
        logical_path: normalized_path.clone(),
        role,
        current_version: 1,
        tags: vec![],
        created_at: now,
        updated_at: now,
        // ADR-0026: no authoring UI for `preview_resource` yet;
        // every newly-created asset defaults to None.
        preview_resource: None,
    };

    // Create empty document
    let doc = SceneAssetDocument {
        asset_id: asset_id.clone(),
        logical_path: normalized_path.clone(),
        role,
        version: 1,
        entities: vec![],
        relationships: vec![],
        exposed_properties: vec![],
        metadata: Default::default(),
        layers: vec![],
        extension_data: Default::default(),
    };

    let doc_json = serde_json::to_string(&doc).map_err(|e| JsValue::from_str(&e.to_string()))?;

    // Write body file first
    js_save_file(&persistence::asset_path(&normalized_path), &doc_json)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Register in catalog
    crate::asset_state::try_with_asset_catalog_mut(|cat| cat.register(entry.clone()))
        .ok_or_else(|| JsValue::from_str("editor session unavailable"))?
        .map_err(|e| JsValue::from_str(&e.to_string()))?;

    // Warm the active-path asset body cache with the new body so in-session placement works
    // without a load_project round-trip (load_project normally rebuilds the
    // cache; without this, place_scene_instance fails with "Asset not in
    // cache" for freshly created assets).
    with_asset_body_cache_mut(|cache| {
        cache.insert(normalized_path.clone(), doc.clone());
    });

    // Update project.json (awaited). On failure roll back the in-memory
    // registration so we don't publish a ghost. ADR-0019.
    if let Err(e) = update_project_metadata_for_asset(&entry, "create").await {
        with_asset_catalog_mut(|cat| {
            let _ = cat.unregister(&asset_id);
        });
        return Err(e);
    }

    serde_json::to_string(&entry).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Import a `.bsn` text file as a new Scene Asset.
///
/// This is the counterpart to `export_asset_to_bsn_wasm`: it parses the `.bsn`
/// text produced by `EditorCoreBsnExporter` and creates a new `SceneAssetDocument`
/// in the project.
///
/// The resulting document has `role = Fragment` (lossy round-trip semantics).
/// User can rename it after import.
///
/// Returns the JSON string of the new `SceneAssetCatalogEntry`.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn import_bsn_asset_wasm(name: &str, bsn_text: &str) -> Result<String, JsValue> {
    // Parse and convert the BSN text
    let ir = crate::bsn_import::parse_bsn_text(bsn_text)
        .map_err(|e| JsValue::from_str(&format!("BSN parse error: {:?}", e)))?;
    let mut doc = crate::bsn_import::scene_asset_from_bsn_ir(ir);

    // Create an empty asset to get the asset_id and logical_path
    let entry_json = create_scene_asset(name, "fragment").await?;
    let entry: editor_model::scene_asset_catalog::SceneAssetCatalogEntry =
        serde_json::from_str(&entry_json)
            .map_err(|e| JsValue::from_str(&format!("Failed to parse created entry: {}", e)))?;

    // Override the imported doc's ids to match the created asset
    doc.asset_id = entry.asset_id.clone();
    doc.logical_path = entry.logical_path.clone();
    doc.role = entry.role.clone();
    doc.version = entry.current_version;

    // Write the imported body to OPFS (overwriting the empty one created above)
    let doc_json = serde_json::to_string(&doc).map_err(|e| JsValue::from_str(&e.to_string()))?;
    js_save_file(&persistence::asset_path(&entry.logical_path), &doc_json)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Return the entry (catalog already updated by create_scene_asset)
    serde_json::to_string(&entry).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Materialize an importer-produced `SceneAssetDocument` as a project asset.
///
/// Importer ChangeSets (ADR-0041) carry `AssetCommand::AddComponent` ops with
/// `type_id = "editor.LevelDocument"` whose `values.document` is the full
/// serialized new document — there is no open asset doc for those ops to
/// apply to (the asset does not exist yet), so approval materializes the
/// document instead of dispatching it as an edit. This mirrors
/// `create_scene_asset`: body write first, then catalog registration, then
/// `project.json`, with catalog rollback when the metadata write fails.
/// Re-materializing the same logical path (a reimport approval) replaces the
/// body and bumps the catalog version. Returns the normalized logical path.
pub fn materialize_imported_scene_asset(document_json: &str) -> Result<String, String> {
    use editor_model::ports::ProjectStore as _;

    let mut doc: SceneAssetDocument = serde_json::from_str(document_json)
        .map_err(|e| format!("Imported document is not a valid SceneAssetDocument: {}", e))?;
    let normalized_path =
        editor_model::scene_asset_catalog::normalize_logical_path(&doc.logical_path);
    if normalized_path.is_empty() {
        return Err("Imported document has an empty logical_path".to_string());
    }
    doc.logical_path = normalized_path.clone();

    let store = crate::ports_bridge::with_project_store()
        .ok_or_else(|| "project store not initialized".to_string())?;

    let existing: Option<editor_model::scene_asset_catalog::SceneAssetCatalogEntry> =
        with_asset_catalog(|cat| {
            cat.resolve_path(&normalized_path)
                .and_then(|id| cat.get(id).cloned())
        });
    if let Some(ex) = &existing {
        if ex.asset_id != doc.asset_id {
            return Err(format!(
                "Duplicate logical path: {} (already registered as {})",
                normalized_path, ex.asset_id
            ));
        }
    }
    let (version, created_at) = match &existing {
        Some(ex) => (ex.current_version.saturating_add(1), ex.created_at),
        None => (1, crate::time::now_millis()),
    };
    doc.version = version;

    let doc_json = serde_json::to_string(&doc)
        .map_err(|e| format!("Failed to serialize imported document: {}", e))?;
    store
        .write(
            &persistence::asset_path(&normalized_path),
            doc_json.as_bytes(),
            false,
        )
        .map_err(|e| e.to_string())?;

    let entry = editor_model::scene_asset_catalog::SceneAssetCatalogEntry {
        asset_id: doc.asset_id.clone(),
        logical_path: normalized_path.clone(),
        role: doc.role.clone(),
        current_version: version,
        tags: vec![],
        created_at,
        updated_at: crate::time::now_millis(),
        preview_resource: None,
    };
    if let Some(ex) = &existing {
        let _ = with_asset_catalog_mut(|cat| cat.unregister(&ex.asset_id));
    }
    match crate::asset_state::try_with_asset_catalog_mut(|cat| cat.register(entry.clone())) {
        Some(Ok(())) => {}
        Some(Err(e)) => {
            if let Some(ex) = &existing {
                let _ = with_asset_catalog_mut(|cat| cat.register(ex.clone()));
            }
            return Err(e.to_string());
        }
        None => return Err("editor session unavailable".to_string()),
    }
    with_asset_body_cache_mut(|cache| {
        cache.insert(normalized_path.clone(), doc.clone());
    });

    // Sync mirror of `update_project_metadata_for_asset`: replace by
    // asset_id or append, then write project.json. Approval is synchronous,
    // so this uses the same store writes (mirror read-after-write) and a
    // best-effort flush below instead of the async `js_save_file` path.
    let project_write: Result<(), String> = (|| {
        let mut project: editor_model::project_metadata::ProjectMetadata =
            match store.read(persistence::PROJECT_FILE) {
                Ok(bytes) => serde_json::from_slice(&bytes)
                    .map_err(|e| format!("Parse error reading project.json: {}", e))?,
                Err(editor_model::ports::StoreError::NotFound(_)) => {
                    editor_model::project_metadata::ProjectMetadata::default()
                }
                Err(e) => return Err(e.to_string()),
            };
        if let Some(slot) = project
            .scene_assets
            .iter_mut()
            .find(|e| e.asset_id == entry.asset_id)
        {
            *slot = entry.clone();
        } else {
            project.scene_assets.push(entry.clone());
        }
        let json = serde_json::to_string(&project).map_err(|e| e.to_string())?;
        store
            .write(persistence::PROJECT_FILE, json.as_bytes(), false)
            .map_err(|e| e.to_string())
    })();
    if let Err(e) = project_write {
        let _ = with_asset_catalog_mut(|cat| cat.unregister(&entry.asset_id));
        if let Some(ex) = &existing {
            let _ = with_asset_catalog_mut(|cat| cat.register(ex.clone()));
        }
        return Err(e);
    }

    #[cfg(target_arch = "wasm32")]
    {
        let flush_store = store.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let _ = flush_store.flush().await;
        });
    }
    Ok(normalized_path)
}

/// Attach an importer-emitted component to an asset materialized earlier in
/// the same approval (e.g. Aseprite's `editor.TextureRef` on the imported
/// level's root entity). The root entity is synthesized when the imported
/// document carries none — the built-in importers emit the component
/// against a root `local_id` without an `AddEntity` op.
pub fn attach_imported_component(
    logical_path: &str,
    local_id: &str,
    type_id: &str,
    values: serde_json::Value,
) -> Result<(), String> {
    use editor_model::ports::ProjectStore as _;

    let normalized_path = editor_model::scene_asset_catalog::normalize_logical_path(logical_path);
    let store = crate::ports_bridge::with_project_store()
        .ok_or_else(|| "project store not initialized".to_string())?;

    let mut doc: SceneAssetDocument =
        match with_asset_body_cache(|cache| cache.get(&normalized_path).cloned()) {
            Some(cached) => cached,
            None => {
                let bytes = store
                    .read(&persistence::asset_path(&normalized_path))
                    .map_err(|e| e.to_string())?;
                serde_json::from_slice(&bytes).map_err(|e| {
                    format!(
                        "Imported asset body is not a valid SceneAssetDocument: {}",
                        e
                    )
                })?
            }
        };

    let entity = match doc
        .entities
        .iter_mut()
        .find(|e| e.local_id.as_str() == local_id)
    {
        Some(entity) => entity,
        None => {
            doc.entities.push(SceneAssetEntity {
                local_id: editor_model::ids::SceneAssetLocalId(local_id.to_string()),
                local_path: local_id.to_string(),
                name: local_id.to_string(),
                components: vec![],
                extension_data: std::collections::BTreeMap::new(),
            });
            doc.entities.last_mut().expect("entity just pushed")
        }
    };
    entity.components.push(ComponentInstance {
        type_id: crate::schema::ComponentTypeId::new(type_id),
        values,
    });

    let doc_json = serde_json::to_string(&doc).map_err(|e| e.to_string())?;
    store
        .write(
            &persistence::asset_path(&normalized_path),
            doc_json.as_bytes(),
            false,
        )
        .map_err(|e| e.to_string())?;
    with_asset_body_cache_mut(|cache| {
        cache.insert(normalized_path.clone(), doc);
    });
    #[cfg(target_arch = "wasm32")]
    {
        let flush_store = store.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let _ = flush_store.flush().await;
        });
    }
    Ok(())
}

/// Rename a Scene Asset (moves the file and updates catalog).
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn rename_scene_asset(asset_id: &str, new_path: &str) -> Result<String, JsValue> {
    let new_path_normalized = editor_model::scene_asset_catalog::normalize_logical_path(new_path);

    // Get old entry
    let old_entry = with_asset_catalog(|cat| cat.get(asset_id).cloned())
        .ok_or_else(|| JsValue::from_str(&format!("Asset not found: {}", asset_id)))?;

    let old_path = &old_entry.logical_path;

    // Check for duplicate new path
    if old_path != &new_path_normalized {
        let duplicate = with_asset_catalog(|cat| cat.resolve_path(&new_path_normalized).is_some());
        if duplicate {
            return Err(JsValue::from_str(&format!(
                "Duplicate logical path: {}",
                new_path_normalized
            )));
        }
    }

    // Read old body
    let body = js_load_file(&persistence::asset_path(old_path))
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Write new body file
    js_save_file(&persistence::asset_path(&new_path_normalized), &body)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Delete old body file
    js_delete_file(&persistence::asset_path(old_path))
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Update catalog: unregister old, register new
    let new_entry = crate::asset_state::try_with_asset_catalog_mut(|cat| {
        let _ = cat
            .unregister(asset_id)
            .map_err(|e| JsValue::from_str(&e.to_string()));
        let mut new_entry = old_entry.clone();
        new_entry.logical_path = new_path_normalized.clone();
        new_entry.current_version += 1;
        let now = crate::time::now_millis();
        new_entry.updated_at = now;
        cat.register(new_entry.clone())
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        Ok::<_, JsValue>(new_entry)
    })
    .ok_or_else(|| JsValue::from_str("editor session unavailable"))??;

    // Update project.json (awaited). On failure restore the OLD entry under
    // its OLD logical_path so the next read does not see a half-rename.
    // ADR-0019.
    if let Err(e) = update_project_metadata_for_asset(&new_entry, "rename").await {
        with_asset_catalog_mut(|cat| {
            let _ = cat.unregister(asset_id);
            let mut restored = old_entry.clone();
            restored.current_version = restored.current_version.saturating_sub(1);
            let _ = cat.register(restored);
        });
        return Err(e);
    }

    // Invalidate the active-path asset body cache by old_path (D4)
    with_asset_body_cache_mut(|cache| {
        cache.remove(old_path);
    });

    serde_json::to_string(&new_entry).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Duplicate a Scene Asset.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn duplicate_scene_asset(asset_id: &str) -> Result<String, JsValue> {
    // Get source entry
    let source_entry = with_asset_catalog(|cat| cat.get(asset_id).cloned())
        .ok_or_else(|| JsValue::from_str(&format!("Asset not found: {}", asset_id)))?;

    let source_path = &source_entry.logical_path;

    // Read source body
    let body = js_load_file(&persistence::asset_path(source_path))
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Mint new id
    let new_id = editor_model::scene_asset_catalog::mint_asset_id(
        &crate::time::JsSysClock::new(),
        &editor_model::scene_asset_catalog::random_hex_8(&crate::time::JsSysClock::new()),
    );
    let new_path = derive_duplicate_path(&source_entry.logical_path);

    let now = crate::time::now_millis();

    let new_entry = editor_model::scene_asset_catalog::SceneAssetCatalogEntry {
        asset_id: new_id.clone(),
        logical_path: new_path.clone(),
        role: source_entry.role,
        current_version: 1,
        tags: vec![],
        created_at: now,
        updated_at: now,
        // ADR-0026: duplicating an asset never inherits the source's
        // preview_resource — a duplicated asset has no preview until
        // an authoring flow (future cycle) sets one explicitly.
        preview_resource: None,
    };

    // Write new body file
    js_save_file(&persistence::asset_path(&new_path), &body)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Register in catalog
    crate::asset_state::try_with_asset_catalog_mut(|cat| cat.register(new_entry.clone()))
        .ok_or_else(|| JsValue::from_str("editor session unavailable"))?
        .map_err(|e| JsValue::from_str(&e.to_string()))?;

    // Update project.json (awaited). On failure roll back the duplicate's
    // in-memory registration; the source body file is untouched. ADR-0019.
    if let Err(e) = update_project_metadata_for_asset(&new_entry, "duplicate").await {
        with_asset_catalog_mut(|cat| {
            let _ = cat.unregister(&new_id);
        });
        return Err(e);
    }

    serde_json::to_string(&new_entry).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Delete a Scene Asset.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn delete_scene_asset(asset_id: &str) -> Result<(), JsValue> {
    // Get entry
    let entry = with_asset_catalog(|cat| cat.get(asset_id).cloned())
        .ok_or_else(|| JsValue::from_str(&format!("Asset not found: {}", asset_id)))?;

    let path = entry.logical_path.clone();

    // Delete body file
    js_delete_file(&persistence::asset_path(&path))
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Unregister from catalog
    crate::asset_state::try_with_asset_catalog_mut(|cat| cat.unregister(asset_id))
        .ok_or_else(|| JsValue::from_str("editor session unavailable"))?
        .map_err(|e| JsValue::from_str(&e.to_string()))?;

    // Update project.json — awaited so subsequent reads observe the removal.
    // Delete has no catalog rollback: the entry is intentionally gone. If the
    // metadata write fails, we propagate the error to the caller; the in-memory
    // catalog state matches the OPFS body state (both removed) which is the
    // correct partial state. See opfs-catalog-flake-fix ADR-0019.
    update_project_metadata_for_asset(&entry, "delete").await?;

    // Invalidate the active-path asset body cache by logical_path (D4)
    with_asset_body_cache_mut(|cache| {
        cache.remove(&path);
    });

    Ok(())
}

/// List all Scene Assets, optionally filtered by role.
#[wasm_bindgen]
pub fn list_scene_assets(role_filter: Option<String>) -> Result<String, JsValue> {
    let entries: Vec<editor_model::scene_asset_catalog::SceneAssetCatalogEntry> =
        with_asset_catalog(|cat| match role_filter {
            Some(role) => {
                use crate::scene_asset::SceneAssetRole;
                let r = match role.as_str() {
                    "actor" => SceneAssetRole::Actor,
                    "fragment" => SceneAssetRole::Fragment,
                    "screen" => SceneAssetRole::Screen,
                    "level" => SceneAssetRole::Level,
                    "ui" => SceneAssetRole::Ui,
                    "effect" => SceneAssetRole::Effect,
                    _ => return cat.list_all().into_iter().cloned().collect(),
                };
                cat.list_by_role(r).into_iter().cloned().collect()
            }
            None => cat.list_all().into_iter().cloned().collect(),
        });
    serde_json::to_string(&entries).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Open a Scene Asset by asset_id into `EditorSession.active_asset` (H2.4; formerly `SCENE_ASSET_DOC` thread_local).
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn open_scene_asset(asset_id: &str) -> Result<String, JsValue> {
    // Get entry
    let entry = with_asset_catalog(|cat| cat.get(asset_id).cloned())
        .ok_or_else(|| JsValue::from_str(&format!("Asset not found: {}", asset_id)))?;

    let path = &entry.logical_path;

    // Load body
    let body_json = js_load_file(&persistence::asset_path(path))
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    let doc: SceneAssetDocument = serde_json::from_str(&body_json)
        .map_err(|e| JsValue::from_str(&format!("Parse error: {}", e)))?;

    // Store in session via the AssetFocus ADT (H2.4). The previous
    // thread_local stored both the doc and the log; the ADT keeps them
    // co-present, so resetting the focus resets both.
    crate::ports_bridge::with_asset_mut(|s| {
        s.focus_asset(editor_model::AssetFocus::Focused {
            doc: doc.clone(),
            log: editor_model::AssetOperationLog::new(),
        });
    })
    .ok_or_else(|| JsValue::from_str("editor session unavailable"))?;

    serde_json::to_string(&doc).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Close the currently open Scene Asset (no-op if none open).
#[wasm_bindgen]
pub fn close_scene_asset() {
    // H2.4: drop the AssetFocus back to Empty. The session owns both the
    // doc and the log, so a single transition resets both.
    let _ = crate::ports_bridge::with_asset_mut(|s| {
        s.unfocus_asset();
    });
}

/// Get the active SceneAssetDocument as JSON.
#[wasm_bindgen]
pub fn get_asset_document_json() -> Result<String, JsValue> {
    crate::ports_bridge::with_asset(|s| match s.focused_asset().and_then(|f| f.doc()) {
        Some(doc) => serde_json::to_string(doc).map_err(|e| JsValue::from_str(&e.to_string())),
        None => Err(JsValue::from_str("No asset open")),
    })
    .unwrap_or_else(|| Err(JsValue::from_str("No session")))
}

/// Get the Scene Asset Catalog as JSON.
#[wasm_bindgen]
pub fn get_scene_asset_catalog_json() -> Result<String, JsValue> {
    let entries = with_asset_catalog(|cat| cat.list_all().into_iter().cloned().collect::<Vec<_>>());
    serde_json::to_string(&entries).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Save the active Scene Asset: body-first, then catalog update.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn save_scene_asset() -> Result<String, JsValue> {
    let (asset_id, path, doc_json) = crate::ports_bridge::with_asset(|s| {
        let doc = s
            .focused_asset()
            .and_then(|f| f.doc())
            .ok_or_else(|| JsValue::from_str("No asset open"))?;
        let asset_id = doc.asset_id.clone();
        let path = doc.logical_path.clone();
        let doc_json = serde_json::to_string(doc).map_err(|e| JsValue::from_str(&e.to_string()))?;
        Ok::<_, JsValue>((asset_id, path, doc_json))
    })
    .ok_or_else(|| JsValue::from_str("No session"))??;

    // Step 1: Write body file first
    js_save_file(&persistence::asset_path(&path), &doc_json)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Step 2: Bump version in catalog
    let new_version = crate::asset_state::try_with_asset_catalog_mut(|cat| {
        let current = cat
            .get(&asset_id)
            .ok_or_else(|| JsValue::from_str(&format!("Asset not found: {}", asset_id)))?
            .current_version;
        let new_ver = current + 1;
        cat.update_version(&asset_id, new_ver, &crate::time::JsSysClock::new())
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        Ok::<_, JsValue>(new_ver)
    })
    .ok_or_else(|| JsValue::from_str("editor session unavailable"))??;

    // Step 3: Write project.json
    let entries = with_asset_catalog(|cat| cat.list_all().into_iter().cloned().collect::<Vec<_>>());
    let mut project = load_project_metadata().await?;
    project.scene_assets = entries;
    let project_json =
        serde_json::to_string(&project).map_err(|e| JsValue::from_str(&e.to_string()))?;
    js_save_file(persistence::PROJECT_FILE, &project_json)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Step 4: Clear dirty flag
    with_asset_log_mut(|log| {
        log.clear();
    });

    // Step 5: Keep the active-path asset body cache in sync with the persisted body.
    // Previously this INVALIDATED the entry (D4), but nothing re-warms it
    // until load_project — so an in-session edit → save → place_scene_instance
    // failed with "Asset not in cache". The freshly saved doc IS the current
    // state; cache it.
    {
        let doc: SceneAssetDocument = serde_json::from_str(&doc_json)
            .map_err(|e| JsValue::from_str(&format!("Parse error: {}", e)))?;
        with_asset_body_cache_mut(|cache| {
            cache.insert(path.clone(), doc);
        });
    }

    Ok(format!("Saved {} v{}", path, new_version))
}

// ─────────────────────────────────────────────────────────────────────────────
// World Workspace WASM functions (ADR-0037 Slice 3)
// ─────────────────────────────────────────────────────────────────────────────

/// Create a new World Document.
///
/// Body pattern mirrors `create_scene_asset`: body-write → catalog → project.json
/// with rollback on metadata failure (ADR-0019).
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn create_world_wasm(name: &str) -> Result<String, JsValue> {
    use crate::world_state::{self, with_world_catalog_mut, with_world_doc_mut};
    use editor_model::scene_asset::SceneAssetRole;
    use editor_model::scene_asset_catalog::SceneAssetCatalogEntry;
    use editor_model::world::{LayoutPolicy, WorldCatalogEntry, WorldDocument, WorldId};
    use editor_protocol::WorldSummary;

    let normalized_path = name.to_string();
    let world_id = WorldId::new(format!(
        "world-{}",
        normalized_path.to_lowercase().replace(' ', "-")
    ));
    let now = crate::time::now_millis();

    // Catalog entry for WORLD_CATALOG (SceneAssetCatalog)
    let catalog_entry = SceneAssetCatalogEntry {
        asset_id: world_id.as_str().to_string(),
        logical_path: normalized_path.clone(),
        role: SceneAssetRole::Level,
        current_version: 1,
        tags: Vec::new(),
        created_at: now,
        updated_at: now,
        preview_resource: None,
    };

    // WorldCatalogEntry for ProjectMetadata.worlds
    let entry = WorldCatalogEntry {
        world_id: world_id.clone(),
        logical_path: normalized_path.clone(),
        current_version: 1,
        updated_at: now,
        created_at: now,
    };

    // Create empty world document
    let doc = WorldDocument {
        id: world_id.clone(),
        name: name.to_string(),
        version: 1,
        layout_policy: LayoutPolicy::Free,
        levels: Vec::new(),
        links: Vec::new(),
        updated_at: now,
        extension_data: Default::default(),
    };

    let doc_json = serde_json::to_string(&doc).map_err(|e| JsValue::from_str(&e.to_string()))?;

    // Write body file first
    js_save_file(&persistence::world_path(&normalized_path), &doc_json)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Register in world catalog
    with_world_catalog_mut(|cat| cat.register(catalog_entry))
        .map_err(|e| JsValue::from_str(&e.to_string()))?;

    // Set as active doc
    world_state::set_world_doc(doc);

    // Update project.json (awaited). On failure roll back the in-memory
    // registration so we don't publish a ghost. ADR-0019.
    if let Err(e) = update_project_metadata_for_world(&entry, "create").await {
        with_world_catalog_mut(|cat| {
            let _ = cat.unregister(world_id.as_str());
        });
        world_state::clear_world_doc();
        return Err(e);
    }

    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&format!("world created: {}", world_id.as_str()).into());

    // Return WorldSummary
    let summary = WorldSummary {
        id: world_id.clone(),
        world_id: world_id.as_str().to_string(),
        name: name.to_string(),
        layout_policy: LayoutPolicy::Free,
        levels: Vec::new(),
        links: Vec::new(),
        current_version: 1,
        updated_at: now,
    };
    serde_json::to_string(&summary).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Save the active World Document: body-first, then catalog update.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn save_world_wasm() -> Result<String, JsValue> {
    use crate::world_state::{self, with_world_catalog_mut, with_world_doc};
    use editor_protocol::WorldSummary;

    let doc_json = with_world_doc(|doc| {
        serde_json::to_string(doc).map_err(|e| JsValue::from_str(&e.to_string()))
    })?;

    // Get world id and path from the doc
    let (world_id, path, name, layout_policy, levels, links) = with_world_doc(|doc| {
        Ok::<_, JsValue>((
            doc.id.clone(),
            doc.name.clone(),
            doc.name.clone(),
            doc.layout_policy.clone(),
            doc.levels.clone(),
            doc.links.clone(),
        ))
    })?;

    // Step 1: Write body file first
    js_save_file(&persistence::world_path(&path), &doc_json)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Step 2: Bump version in world catalog
    let new_version = with_world_catalog_mut(|cat| {
        let current = cat
            .get(world_id.as_str())
            .ok_or_else(|| JsValue::from_str(&format!("World not found: {}", world_id.as_str())))?
            .current_version;
        let new_ver = current + 1;
        cat.update_version(world_id.as_str(), new_ver, &crate::time::JsSysClock::new())
            .map_err(|e| JsValue::from_str(&e.to_string()))?;
        Ok::<_, JsValue>(new_ver)
    })?;

    // Step 3: Update project.json
    let mut project = load_project_metadata().await?;
    if let Some(existing) = project
        .worlds
        .iter_mut()
        .find(|e| e.world_id.as_str() == world_id.as_str())
    {
        existing.current_version = new_version;
        existing.updated_at = crate::time::now_millis();
    }
    let project_json =
        serde_json::to_string(&project).map_err(|e| JsValue::from_str(&e.to_string()))?;
    js_save_file(persistence::PROJECT_FILE, &project_json)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&format!("world saved: {} v{}", world_id.as_str(), new_version).into());

    // Return WorldSummary
    let summary = WorldSummary {
        id: world_id.clone(),
        world_id: world_id.as_str().to_string(),
        name,
        layout_policy,
        levels,
        links,
        current_version: new_version,
        updated_at: crate::time::now_millis(),
    };
    serde_json::to_string(&summary).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Load a World Document by name into WORLD_DOC thread-local.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn load_world_wasm(name: &str) -> Result<String, JsValue> {
    use crate::world_state::{self, with_world_doc_mut};
    use editor_model::world::WorldDocument;
    use editor_protocol::WorldSummary;

    let path = name.to_string();

    // Load body
    let body_json = js_load_file(&persistence::world_path(&path))
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    let doc: WorldDocument = serde_json::from_str(&body_json)
        .map_err(|e| JsValue::from_str(&format!("Parse error: {}", e)))?;

    // Get catalog entry for version info
    let (current_version, updated_at) = {
        let entry = crate::world_state::with_world_catalog(|cat| cat.get(doc.id.as_str()).cloned())
            .ok_or_else(|| {
                JsValue::from_str(&format!("World not in catalog: {}", doc.id.as_str()))
            })?;
        (entry.current_version, entry.updated_at)
    };

    // Store in thread-local
    world_state::set_world_doc(doc.clone());

    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&format!("world loaded: {}", doc.id.as_str()).into());

    // Return WorldSummary
    let summary = WorldSummary {
        id: doc.id.clone(),
        world_id: doc.id.as_str().to_string(),
        name: doc.name,
        layout_policy: doc.layout_policy,
        levels: doc.levels,
        links: doc.links,
        current_version,
        updated_at,
    };
    serde_json::to_string(&summary).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// List all world catalog entries.
#[wasm_bindgen]
pub fn list_worlds_wasm() -> Result<String, JsValue> {
    use crate::world_state::with_world_catalog;

    let entries = with_world_catalog(|cat| cat.list_all().into_iter().cloned().collect::<Vec<_>>());
    serde_json::to_string(&entries).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Delete a World Document.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn delete_world_wasm(world_id: &str) -> Result<(), JsValue> {
    use crate::world_state::{self, with_world_catalog, with_world_catalog_mut};
    use editor_model::world::WorldCatalogEntry;

    // Get entry
    let entry = with_world_catalog(|cat| cat.get(world_id).cloned())
        .ok_or_else(|| JsValue::from_str(&format!("World not found: {}", world_id)))?;

    let path = entry.logical_path.clone();
    let current_version = entry.current_version;
    let created_at = entry.created_at;

    // Delete body file
    js_delete_file(&persistence::world_path(&path))
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    // Unregister from world catalog
    with_world_catalog_mut(|cat| cat.unregister(&entry.asset_id))
        .map_err(|e| JsValue::from_str(&e.to_string()))?;

    // Clear active doc if it matches
    if world_state::is_world_doc_set() {
        let current_id = crate::world_state::with_world_doc(|doc| doc.id.as_str().to_string());
        if current_id == world_id {
            world_state::clear_world_doc();
        }
    }

    // Build WorldCatalogEntry for project metadata update
    let world_entry = WorldCatalogEntry {
        world_id: editor_model::world::WorldId::new(world_id.to_string()),
        logical_path: path,
        current_version,
        updated_at: entry.updated_at,
        created_at,
    };

    // Update project.json — awaited so subsequent reads observe the removal.
    update_project_metadata_for_world(&world_entry, "delete").await?;

    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&format!("world deleted: {}", world_id).into());
    Ok(())
}

/// Validate world topology and return issues.
#[wasm_bindgen]
pub fn validate_world_topology_wasm(world_id: &str) -> Result<String, JsValue> {
    use crate::world_state::{with_world_catalog, with_world_doc_opt};
    use editor_protocol::TopologyIssue;

    let doc = with_world_doc_opt(|doc| {
        if doc.id.as_str() == world_id {
            Some(doc.clone())
        } else {
            None
        }
    })
    .ok_or_else(|| JsValue::from_str(&format!("World not loaded: {}", world_id)))?;

    let catalog = with_world_catalog(|cat| cat.clone());

    let issues = crate::world_validation::validate_topology(doc.as_ref().unwrap(), &catalog);

    // Log if there are issues
    if !issues.is_empty() {
        #[cfg(target_arch = "wasm32")]
        web_sys::console::warn_1(
            &format!(
                "topology validation found {} issues for world {}",
                issues.len(),
                world_id
            )
            .into(),
        );
    }

    serde_json::to_string(&issues).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Place a level in the active world at the given position.
#[wasm_bindgen]
pub fn place_level_in_world_wasm(level_id: &str, x: f32, y: f32) -> Result<String, JsValue> {
    use crate::world_state::with_world_doc_mut;
    use editor_model::world::{StreamingPolicy, WorldLevelRef};
    use editor_protocol::WorldSummary;

    let summary = with_world_doc_mut(|doc| {
        // Find the level
        let level = doc
            .levels
            .iter_mut()
            .find(|l| l.level_id == level_id)
            .ok_or_else(|| JsValue::from_str(&format!("Level not found in world: {}", level_id)))?;

        // Update position
        level.position = editor_model::composition::WorldPoint::new(x, y);

        Ok::<_, JsValue>(WorldSummary {
            id: doc.id.clone(),
            world_id: doc.id.as_str().to_string(),
            name: doc.name.clone(),
            layout_policy: doc.layout_policy.clone(),
            levels: doc.levels.clone(),
            links: doc.links.clone(),
            current_version: doc.version,
            updated_at: doc.updated_at,
        })
    })?;

    serde_json::to_string(&summary).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Add a level (an existing Scene Asset) to the active world at the given
/// position.
///
/// Distinct from `place_level_in_world_wasm`, which only moves a level that
/// is already placed: this export pushes a new `WorldLevelRef` into the
/// active document, mirroring `WorldCommand::WorldPlaceLevel` validation
/// (duplicate level_id and the 100-level workspace cap are errors). The
/// caller persists the mutation with `save_world_wasm`.
#[wasm_bindgen]
pub fn add_level_to_world_wasm(
    level_id: &str,
    asset_ref: &str,
    x: f32,
    y: f32,
) -> Result<String, JsValue> {
    use crate::world_state::with_world_doc_mut;
    use editor_model::world::{StreamingPolicy, WorldLevelRef};
    use editor_protocol::WorldSummary;

    let summary = with_world_doc_mut(|doc| {
        if doc.levels.iter().any(|l| l.level_id == level_id) {
            return Err(JsValue::from_str(&format!(
                "Duplicate level id: {}",
                level_id
            )));
        }
        if doc.levels.len() >= 100 {
            return Err(JsValue::from_str(&format!(
                "Workspace too large: {} levels (max 100)",
                doc.levels.len()
            )));
        }

        doc.levels.push(WorldLevelRef {
            level_id: level_id.to_string(),
            asset_ref: editor_model::ids::DocumentPath::new(asset_ref),
            position: editor_model::composition::WorldPoint::new(x, y),
            dimensions: None,
            tags: Vec::new(),
            streaming: StreamingPolicy::AlwaysResident,
        });

        Ok::<_, JsValue>(WorldSummary {
            id: doc.id.clone(),
            world_id: doc.id.as_str().to_string(),
            name: doc.name.clone(),
            layout_policy: doc.layout_policy.clone(),
            levels: doc.levels.clone(),
            links: doc.links.clone(),
            current_version: doc.version,
            updated_at: doc.updated_at,
        })
    })?;

    serde_json::to_string(&summary).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Connect two levels in the active world with a directional link.
#[wasm_bindgen]
pub fn connect_levels_wasm(
    from: &str,
    to: &str,
    direction: &str,
    kind: &str,
) -> Result<String, JsValue> {
    use crate::world_state::with_world_doc_mut;
    use editor_model::world::{LinkDirection, WorldLink, WorldLinkKind};
    use editor_protocol::WorldSummary;

    let direction = match direction {
        "north" => LinkDirection::North,
        "south" => LinkDirection::South,
        "east" => LinkDirection::East,
        "west" => LinkDirection::West,
        "undirected" => LinkDirection::Undirected,
        other => return Err(JsValue::from_str(&format!("Unknown direction: {}", other))),
    };

    let kind = match kind {
        "one_way" => WorldLinkKind::OneWay,
        "bidirectional" => WorldLinkKind::Bidirectional,
        other if other.starts_with("custom:") => {
            let value = other.strip_prefix("custom:").unwrap().to_string();
            WorldLinkKind::Custom { value }
        }
        other => return Err(JsValue::from_str(&format!("Unknown kind: {}", other))),
    };

    let link_id = format!("link-{}-{}", from, to);

    let summary = with_world_doc_mut(|doc| {
        // Add the link
        doc.links.push(WorldLink {
            id: link_id.clone(),
            from: from.to_string(),
            to: to.to_string(),
            direction,
            kind: kind.clone(),
            entrance: None,
            exit: None,
        });

        Ok::<_, JsValue>(WorldSummary {
            id: doc.id.clone(),
            world_id: doc.id.as_str().to_string(),
            name: doc.name.clone(),
            layout_policy: doc.layout_policy.clone(),
            levels: doc.levels.clone(),
            links: doc.links.clone(),
            current_version: doc.version,
            updated_at: doc.updated_at,
        })
    })?;

    serde_json::to_string(&summary).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Remove a link from the active world.
#[wasm_bindgen]
pub fn remove_link_wasm(link_id: &str) -> Result<String, JsValue> {
    use crate::world_state::with_world_doc_mut;
    use editor_protocol::WorldSummary;

    let summary = with_world_doc_mut(|doc| {
        // Remove the link
        doc.links.retain(|l| l.id != link_id);

        Ok::<_, JsValue>(WorldSummary {
            id: doc.id.clone(),
            world_id: doc.id.as_str().to_string(),
            name: doc.name.clone(),
            layout_policy: doc.layout_policy.clone(),
            levels: doc.levels.clone(),
            links: doc.links.clone(),
            current_version: doc.version,
            updated_at: doc.updated_at,
        })
    })?;

    serde_json::to_string(&summary).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Set the layout policy of the active world.
#[wasm_bindgen]
pub fn set_layout_policy_wasm(policy_json: &str) -> Result<String, JsValue> {
    use crate::world_state::with_world_doc_mut;
    use editor_model::world::LayoutPolicy;
    use editor_protocol::WorldSummary;

    let policy: LayoutPolicy = serde_json::from_str(policy_json)
        .map_err(|e| JsValue::from_str(&format!("Invalid policy JSON: {}", e)))?;

    let summary = with_world_doc_mut(|doc| {
        doc.layout_policy = policy;

        Ok::<_, JsValue>(WorldSummary {
            id: doc.id.clone(),
            world_id: doc.id.as_str().to_string(),
            name: doc.name.clone(),
            layout_policy: doc.layout_policy.clone(),
            levels: doc.levels.clone(),
            links: doc.links.clone(),
            current_version: doc.version,
            updated_at: doc.updated_at,
        })
    })?;

    serde_json::to_string(&summary).map_err(|e| JsValue::from_str(&e.to_string()))
}

/// Open a level from the world workspace (switches to asset-authoring mode).
///
/// Returns the level's asset_ref so the caller can navigate to it.
#[wasm_bindgen]
pub fn open_level_from_world_wasm(level_id: &str) -> Result<String, JsValue> {
    use crate::world_state::with_world_doc_opt;

    let opt_result: Option<Result<String, JsValue>> = with_world_doc_opt(|doc| {
        let level = doc
            .levels
            .iter()
            .find(|l| l.level_id == level_id)
            .ok_or_else(|| JsValue::from_str(&format!("Level not found in world: {}", level_id)))?;
        Ok::<_, JsValue>(level.asset_ref.as_str().to_string())
    });

    let asset_ref = opt_result.ok_or_else(|| JsValue::from_str("No world open"))??;

    serde_json::to_string(&asset_ref).map_err(|e| JsValue::from_str(&e.to_string()))
}

// ─────────────────────────────────────────────────────────────────────────────
// Tileset Persistence (OPFS)
// ─────────────────────────────────────────────────────────────────────────────

/// Save a TilesetAsset to OPFS at `tilesets/<id>.tileset.json`.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn save_tileset(tileset_json: &str) -> Result<String, JsValue> {
    let tileset: tileset::TilesetAsset = serde_json::from_str(tileset_json)
        .map_err(|e| JsValue::from_str(&format!("Parse error: {}", e)))?;

    let id = tileset.metadata.id.as_str();
    if id.is_empty() {
        return Err(JsValue::from_str("Tileset id cannot be empty"));
    }

    let path = persistence::tileset_path(id);
    let json = serde_json::to_string(&tileset)
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))?;

    js_save_file(&path, &json)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    Ok(path)
}

/// Load a TilesetAsset from OPFS by tileset ID.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn load_tileset(id: &str) -> Result<String, JsValue> {
    if id.is_empty() {
        return Err(JsValue::from_str("Tileset id cannot be empty"));
    }

    let path = persistence::tileset_path(id);

    let json_str = js_load_file(&path)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    let tileset: tileset::TilesetAsset = serde_json::from_str(&json_str)
        .map_err(|e| JsValue::from_str(&format!("Parse error: {}", e)))?;

    serde_json::to_string(&tileset)
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))
}

/// Delete a TilesetAsset from OPFS by tileset ID.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn delete_tileset(id: &str) -> Result<(), JsValue> {
    if id.is_empty() {
        return Err(JsValue::from_str("Tileset id cannot be empty"));
    }

    let path = persistence::tileset_path(id);
    js_delete_file(&path)
        .await
        .map_err(|e| JsValue::from_str(&e))?;
    Ok(())
}

/// Resolve the load path for a file listed under the tilesets directory.
///
/// `js_list_files` (via `store.list(prefix)`) returns full store paths
/// (`tilesets/<id>.tileset.json`), not bare filenames, so a listed path
/// that already carries the `tilesets/` prefix is used verbatim;
/// rebuilding `tilesets/<listed>` would double the prefix and every
/// load would miss. A bare filename (no prefix) gets the directory
/// prefix prepended.
fn listed_tileset_path(file: &str) -> String {
    let prefix = format!("{}/", persistence::TILESETS_DIR);
    if file.starts_with(&prefix) {
        file.to_string()
    } else {
        format!("{}/{}", persistence::TILESETS_DIR, file)
    }
}

/// List all tilesets in the `tilesets/` directory.
/// Returns a JSON array of TilesetMetadata objects.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub async fn list_tilesets() -> Result<String, JsValue> {
    let dir = persistence::TILESETS_DIR;
    let files = js_list_files(dir)
        .await
        .map_err(|e| JsValue::from_str(&e))?;

    let mut tilesets: Vec<tileset::TilesetMetadata> = Vec::new();

    for file in files {
        // Only process .tileset.json files
        if !file.ends_with(".tileset.json") {
            continue;
        }
        let path = listed_tileset_path(&file);
        match js_load_file(&path).await {
            Ok(json_str) => {
                match serde_json::from_str::<tileset::TilesetAsset>(&json_str) {
                    Ok(tileset) => tilesets.push(tileset.metadata),
                    Err(_) => {
                        // Skip invalid tileset files
                    }
                }
            }
            Err(_) => {
                // Skip files that can't be read
            }
        }
    }

    serde_json::to_string(&tilesets)
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))
}

#[cfg(test)]
mod tileset_list_path_tests {
    use super::listed_tileset_path;

    /// TASK-75 regression: `store.list()` returns full store paths, so
    /// listing must not rebuild `tilesets/<listed>` (the old code
    /// produced `tilesets/tilesets/<id>.tileset.json` and listed
    /// nothing).
    #[test]
    fn listed_tileset_full_store_path_is_used_verbatim() {
        assert_eq!(
            listed_tileset_path("tilesets/t75-grass.tileset.json"),
            "tilesets/t75-grass.tileset.json"
        );
    }

    #[test]
    fn listed_tileset_bare_filename_gets_dir_prefix() {
        assert_eq!(
            listed_tileset_path("t75-grass.tileset.json"),
            "tilesets/t75-grass.tileset.json"
        );
    }

    /// TASK-75 contract: `save_tileset` deserializes `TilesetAsset`
    /// (`{metadata: {...}}`); the frontend service must send that shape
    /// (flat objects without `metadata` are rejected by the parse).
    #[test]
    fn tileset_asset_contract_shape_parses_and_flat_shape_is_rejected() {
        let contractual = r#"{"metadata":{"id":"t75-grass","name":"t75-grass","image_ref":"assets/tilesets/grass.png","tile_width":16,"tile_height":16,"columns":16,"spacing":0,"created_at":"2026-01-01T00:00:00Z"}}"#;
        let parsed: crate::tileset::TilesetAsset =
            serde_json::from_str(contractual).expect("contractual TilesetAsset JSON must parse");
        assert_eq!(parsed.metadata.id.as_str(), "t75-grass");
        assert_eq!(parsed.metadata.name, "t75-grass");
        assert_eq!(parsed.metadata.tile_width, 16);
        assert_eq!(parsed.metadata.created_at, "2026-01-01T00:00:00Z");

        let flat = r#"{"name":"t75-grass","image_ref":"assets/tilesets/grass.png","tile_width":16,"tile_height":16,"columns":16,"spacing":0}"#;
        assert!(
            serde_json::from_str::<crate::tileset::TilesetAsset>(flat).is_err(),
            "flat shape without metadata must be rejected"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────────────────────

/// Derive a unique path for duplication (appends `_2`, `_3`, etc. if collision).
fn derive_duplicate_path(original: &str) -> String {
    let base = format!("{}_2", original);
    // Check if collision
    let exists = with_asset_catalog(|cat| cat.resolve_path(&base).is_some());
    if exists {
        // Try _3, _4, etc.
        let mut counter = 3;
        loop {
            let candidate = format!("{}_{}", original, counter);
            if !with_asset_catalog(|cat| cat.resolve_path(&candidate).is_some()) {
                return candidate;
            }
            counter += 1;
            if counter > 100 {
                return base; // Fallback
            }
        }
    } else {
        base
    }
}

/// Update project.json with a modified scene_assets list.
#[cfg(target_arch = "wasm32")]
async fn update_project_metadata_for_asset(
    entry: &editor_model::scene_asset_catalog::SceneAssetCatalogEntry,
    _operation: &str,
) -> Result<(), JsValue> {
    let mut project = load_project_metadata().await?;

    // Find and replace or add entry
    if let Some(existing) = project
        .scene_assets
        .iter_mut()
        .find(|e| e.asset_id == entry.asset_id)
    {
        *existing = entry.clone();
    } else {
        project.scene_assets.push(entry.clone());
    }

    let json = serde_json::to_string(&project).map_err(|e| JsValue::from_str(&e.to_string()))?;
    js_save_file(persistence::PROJECT_FILE, &json)
        .await
        .map_err(|e| JsValue::from_str(&e))?;
    Ok(())
}

/// Update project.json with a modified worlds list.
#[cfg(target_arch = "wasm32")]
async fn update_project_metadata_for_world(
    entry: &editor_model::world::WorldCatalogEntry,
    _operation: &str,
) -> Result<(), JsValue> {
    let mut project = load_project_metadata().await?;

    // Find and replace or add entry
    if let Some(existing) = project
        .worlds
        .iter_mut()
        .find(|e| e.world_id == entry.world_id)
    {
        *existing = entry.clone();
    } else {
        project.worlds.push(entry.clone());
    }

    let json = serde_json::to_string(&project).map_err(|e| JsValue::from_str(&e.to_string()))?;
    js_save_file(persistence::PROJECT_FILE, &json)
        .await
        .map_err(|e| JsValue::from_str(&e))?;
    Ok(())
}

/// Load project metadata from OPFS.

/// Load project metadata from OPFS.
#[cfg(target_arch = "wasm32")]
async fn load_project_metadata() -> Result<ProjectMetadata, JsValue> {
    if js_exists(persistence::PROJECT_FILE).await {
        let json_str = js_load_file(persistence::PROJECT_FILE)
            .await
            .map_err(|e| JsValue::from_str(&e))?;
        serde_json::from_str(&json_str)
            .map_err(|e| JsValue::from_str(&format!("Parse error: {}", e)))
    } else {
        Ok(ProjectMetadata::default())
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Validation Center WASM boundary tests
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod validation_center_tests {
    use super::*;

    /// Test helper: set with_logic_graph for testing.
    ///
    /// Registers a fresh session and writes the graph into its logic
    /// slot (TASK-14: the single session owner that
    /// `get_validation_issues_wasm` reads via `with_logic_graph`).
    /// Before TASK-14 this wrote a thread-local while a previous
    /// version wrote only the session slot, leaving
    /// `wasm_validation_cycle_in_active_graph` permanently red.
    #[cfg(test)]
    pub(crate) fn set_logic_graph_for_test(asset: Option<LogicGraphAsset>) {
        crate::logic_state::test_session::fresh_session();
        let _ = crate::ports_bridge::with_session_mut(|sess| {
            sess.logic_state_mut(&editor_model::ids::DocumentPath::new(crate::logic_state::ACTIVE_LOGIC_GRAPH_PATH))
                .active_doc = Some(asset.unwrap_or_else(LogicGraphAsset::default));
        });
    }

    /// Test helper: clear with_logic_graph after each test.
    fn clear_logic_graph() {
        set_logic_graph_for_test(None);
    }

    // Test 1: active graph with a cycle → get_validation_issues_wasm returns Logic error
    #[test]
    fn wasm_validation_cycle_in_active_graph() {
        // Build a graph with a cycle: sensor.always -> controller.and -> controller.if
        // Then wire controller.if -> controller.and to create a cycle
        let node_sensor = LogicNode {
            node_id: NodeId::new("sensor"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.always"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        let node_and = LogicNode {
            node_id: NodeId::new("and"),
            role: LogicNodeRole::Controller,
            node_type_id: NodeTypeId::new("controller.and"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        let node_if = LogicNode {
            node_id: NodeId::new("if"),
            role: LogicNodeRole::Controller,
            node_type_id: NodeTypeId::new("controller.if"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };

        // sensor.tick -> and.a
        let edge1 = LogicEdge {
            from_node: NodeId::new("sensor"),
            from_port: PortId::new("tick"),
            to_node: NodeId::new("and"),
            to_port: PortId::new("a"),
        };
        // and.out -> if.condition
        let edge2 = LogicEdge {
            from_node: NodeId::new("and"),
            from_port: PortId::new("out"),
            to_node: NodeId::new("if"),
            to_port: PortId::new("condition"),
        };
        // if.done -> and.b (creates cycle!)
        let edge3 = LogicEdge {
            from_node: NodeId::new("if"),
            from_port: PortId::new("done"),
            to_node: NodeId::new("and"),
            to_port: PortId::new("b"),
        };

        let asset = LogicGraphAsset {
            asset_id: "cycle_test".to_string(),
            logical_path: "logic/cycle".to_string(),
            version: 1,
            nodes: vec![node_sensor, node_and, node_if],
            edges: vec![edge1, edge2, edge3],
            ..Default::default()
        };

        set_logic_graph_for_test(Some(asset));

        let json = get_validation_issues_wasm().unwrap();
        let issues: Vec<ValidationIssue> = serde_json::from_str(&json).unwrap();

        let logic_issues: Vec<_> = issues
            .iter()
            .filter(|i| i.category == ValidationCategory::Logic)
            .collect();

        assert!(
            !logic_issues.is_empty(),
            "expected logic issues for cycle, got none"
        );
        let cycle_issue = logic_issues.iter().find(|i| i.code == "cycle");
        assert!(
            cycle_issue.is_some(),
            "expected code='cycle', got: {:?}",
            logic_issues
        );
        assert!(cycle_issue.unwrap().affected_asset_id.is_some());
        assert_eq!(
            cycle_issue.unwrap().affected_asset_id.as_deref(),
            Some("cycle_test")
        );

        clear_logic_graph();
    }

    // Test 2: with_logic_graph is None → no logic issues
    #[test]
    fn wasm_validation_no_logic_issues_when_no_graph() {
        clear_logic_graph();

        let json = get_validation_issues_wasm().unwrap();
        let issues: Vec<ValidationIssue> = serde_json::from_str(&json).unwrap();

        let logic_issues: Vec<_> = issues
            .iter()
            .filter(|i| i.category == ValidationCategory::Logic)
            .collect();

        assert!(
            logic_issues.is_empty(),
            "expected no logic issues when no graph, got: {:?}",
            logic_issues
        );
    }

    // Test 3: clean graph → no logic issues
    #[test]
    fn wasm_validation_clean_graph_no_logic_issues() {
        // sensor.always -> controller.and -> controller.if (no cycle)
        let node_sensor = LogicNode {
            node_id: NodeId::new("sensor"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.always"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        let node_and = LogicNode {
            node_id: NodeId::new("and"),
            role: LogicNodeRole::Controller,
            node_type_id: NodeTypeId::new("controller.and"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        let node_if = LogicNode {
            node_id: NodeId::new("if"),
            role: LogicNodeRole::Controller,
            node_type_id: NodeTypeId::new("controller.if"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };

        let edge1 = LogicEdge {
            from_node: NodeId::new("sensor"),
            from_port: PortId::new("tick"),
            to_node: NodeId::new("and"),
            to_port: PortId::new("a"),
        };
        let edge2 = LogicEdge {
            from_node: NodeId::new("and"),
            from_port: PortId::new("out"),
            to_node: NodeId::new("if"),
            to_port: PortId::new("condition"),
        };

        let asset = LogicGraphAsset {
            asset_id: "clean_test".to_string(),
            logical_path: "logic/clean".to_string(),
            version: 1,
            nodes: vec![node_sensor, node_and, node_if],
            edges: vec![edge1, edge2],
            ..Default::default()
        };

        set_logic_graph_for_test(Some(asset));

        let json = get_validation_issues_wasm().unwrap();
        let issues: Vec<ValidationIssue> = serde_json::from_str(&json).unwrap();

        let logic_issues: Vec<_> = issues
            .iter()
            .filter(|i| i.category == ValidationCategory::Logic)
            .collect();

        assert!(
            logic_issues.is_empty(),
            "expected no logic issues for clean graph, got: {:?}",
            logic_issues
        );

        clear_logic_graph();
    }

    // TASK-379: the exact document `handleCreateEntity` produces
    // (Transform2D + Sprite2D with bridge-materialized defaults:
    // empty asset, white, Center) must not surface a Warning in
    // Problems. An empty asset is the supported color-only sprite
    // state (preview draws the quad; BSN omits `image:` silently),
    // so the export warning maps to Info with the decision stated
    // in the message — never a permanent happy-path warning.
    fn sprite_doc(asset: &str) -> SceneDocument {
        let value = serde_json::json!({
            "version": "0.1",
            "scene_id": "t379",
            "name": "t379",
            "entities": [{
                "id": "ent_t379",
                "name": "Entity 1",
                "components": [
                    {"type_id": "editor.Transform2D", "values": {"translation": {"x": 0, "y": 0}, "rotation": 0, "scale": {"x": 1, "y": 1}}},
                    {"type_id": "editor.Sprite2D", "values": {"asset": asset, "color": {"r": 1, "g": 1, "b": 1, "a": 1}, "anchor": "Center"}}
                ]
            }]
        });
        serde_json::from_value(value).unwrap()
    }

    fn export_issues() -> Vec<ValidationIssue> {
        let json = get_validation_issues_wasm().unwrap();
        let issues: Vec<ValidationIssue> = serde_json::from_str(&json).unwrap();
        issues
            .into_iter()
            .filter(|i| i.category == ValidationCategory::Export)
            .collect()
    }

    #[test]
    fn wasm_validation_template_sprite_is_info_not_warning() {
        set_logic_graph_for_test(None);
        crate::scene_session::replace_active_doc(sprite_doc("")).expect("session installed");

        let export = export_issues();
        assert_eq!(export.len(), 1, "template sprite export issues: {export:?}");
        assert_eq!(export[0].severity, ValidationSeverity::Info);
        assert_eq!(export[0].code, "editor.Sprite2D");
        assert_eq!(export[0].affected_entity_id.as_deref(), Some("ent_t379"));
        assert!(
            export[0].message.contains("color-only"),
            "message must declare the color-only decision: {}",
            export[0].message
        );
        assert_eq!(
            export
                .iter()
                .filter(|i| i.severity == ValidationSeverity::Warning)
                .count(),
            0,
            "first entity must leave zero warnings: {export:?}"
        );

        crate::scene_session::clear_active_doc();
        clear_logic_graph();
    }

    #[test]
    fn wasm_validation_cleared_sprite_asset_advisory_returns() {
        set_logic_graph_for_test(None);

        // Asset assigned (valid sprite): no export issues at all.
        crate::scene_session::replace_active_doc(sprite_doc("player.png")).expect("session installed");
        assert_eq!(export_issues().len(), 0);

        // Asset cleared by the user: the advisory returns (Info).
        crate::scene_session::replace_active_doc(sprite_doc("")).expect("session installed");
        let cleared = export_issues();
        assert_eq!(
            cleared.len(),
            1,
            "cleared sprite export issues: {cleared:?}"
        );
        assert_eq!(cleared[0].severity, ValidationSeverity::Info);
        assert!(cleared[0].message.contains("color-only"));

        // The rule is not silenced wholesale: a genuinely broken
        // sprite (asset set, color missing) still warns.
        let broken: SceneDocument = serde_json::from_str(
            r#"{"version":"0.1","scene_id":"t379","name":"t379","entities":[{"id":"ent_t379","name":"Entity 1","components":[{"type_id":"editor.Sprite2D","values":{"asset":"player.png","anchor":"Center"}}]}]}"#,
        )
        .unwrap();
        crate::scene_session::replace_active_doc(broken).expect("session installed");
        let broken_issues = export_issues();
        assert_eq!(
            broken_issues.len(),
            1,
            "broken sprite export issues: {broken_issues:?}"
        );
        assert_eq!(broken_issues[0].severity, ValidationSeverity::Warning);

        crate::scene_session::clear_active_doc();
        clear_logic_graph();
    }

    // Test: ValidationCategory::Logic serde round-trip
    #[test]
    fn validation_category_logic_serde() {
        let json = serde_json::to_string(&ValidationCategory::Logic).unwrap();
        assert_eq!(json, "\"logic\"");
        let parsed: ValidationCategory = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, ValidationCategory::Logic);
    }
}

/// Test helpers re-exported from editor-model for integration tests.
pub mod test_helpers {
    pub use editor_model::time::FakeClock;
}

// ===== Rust-source-integration tests =====
// Tests for find_source_location and find_entities_by_type WASM functions.
// These require wasm32 target to compile (wasm_bindgen JsValue dependency).

#[cfg(target_arch = "wasm32")]
#[cfg(test)]
mod rust_source_integration_tests {
    use super::*;

    /// Test helper: set the focused scene for testing (H2.3 — uses the
    /// `SceneSessionState::focus` map slot, not the removed thread_local).
    fn set_scene_doc_for_test(doc: Option<SceneDocument>) {
        crate::ports_bridge::with_scene_mut(|s| {
            match doc {
                Some(d) => {
                    let mut focus = s.take_focused_scene().unwrap_or_default();
                    focus.focus(d);
                    s.focus_scene(focus);
                }
                None => s.unfocus_scene(),
            }
        });
    }

    /// Test helper: clear the focused scene after each test.
    fn clear_scene_doc() {
        set_scene_doc_for_test(None);
    }

    // B.1: Rust unit test — find_entities_by_type
    #[test]
    fn find_entities_by_type_returns_matching_stable_ids() {
        use std::collections::BTreeMap;
        // Build a scene with entities that have components of specific type_ids
        let doc = SceneDocument {
            version: "0.1".to_string(),
            scene_id: "test_scene".to_string(),
            name: "Test Scene".to_string(),
            entities: vec![
                Entity {
                    id: StableId::new("ent_player"),
                    local_id: LocalId::new("ent_player"),
                    name: "Player".to_string(),
                    parent: None,
                    components: vec![
                        ComponentInstance {
                            type_id: crate::schema::ComponentTypeId::new("game.PlayerHealth"),
                            values: serde_json::json!({}),
                        },
                        ComponentInstance {
                            type_id: crate::schema::ComponentTypeId::new("game.Transform2D"),
                            values: serde_json::json!({}),
                        },
                    ],
                    extension_data: Default::default(),
                },
                Entity {
                    id: StableId::new("ent_enemy"),
                    local_id: LocalId::new("ent_enemy"),
                    name: "Enemy".to_string(),
                    parent: None,
                    components: vec![ComponentInstance {
                        type_id: crate::schema::ComponentTypeId::new("game.EnemyAI"),
                        values: serde_json::json!({}),
                    }],
                    extension_data: Default::default(),
                },
                Entity {
                    id: StableId::new("ent_ally"),
                    local_id: LocalId::new("ent_ally"),
                    name: "Ally".to_string(),
                    parent: None,
                    components: vec![ComponentInstance {
                        type_id: crate::schema::ComponentTypeId::new("game.PlayerHealth"),
                        values: serde_json::json!({}),
                    }],
                    extension_data: Default::default(),
                },
            ],
            instances: BTreeMap::new(),
        };

        set_scene_doc_for_test(Some(doc));

        // Call find_entities_by_type for game.PlayerHealth
        let result = find_entities_by_type("game.PlayerHealth").unwrap();
        let stable_ids: Vec<String> = serde_json::from_str(&result).unwrap();

        // Should return ent_player and ent_ally (both have PlayerHealth component)
        assert_eq!(stable_ids.len(), 2);
        assert!(stable_ids.contains(&"ent_player".to_string()));
        assert!(stable_ids.contains(&"ent_ally".to_string()));
        assert!(!stable_ids.contains(&"ent_enemy".to_string()));

        clear_scene_doc();
    }

    #[test]
    fn find_entities_by_type_returns_empty_for_unused_type() {
        clear_scene_doc();

        let result = find_entities_by_type("game.Unused").unwrap();
        let stable_ids: Vec<String> = serde_json::from_str(&result).unwrap();

        assert!(stable_ids.is_empty());
        clear_scene_doc();
    }

    #[test]
    fn find_entities_by_type_returns_empty_for_empty_scene() {
        use std::collections::BTreeMap;
        let doc = SceneDocument {
            version: "0.1".to_string(),
            scene_id: "empty_scene".to_string(),
            name: "Empty Scene".to_string(),
            entities: vec![],
            instances: BTreeMap::new(),
        };
        set_scene_doc_for_test(Some(doc));

        let result = find_entities_by_type("editor.Transform2D").unwrap();
        let stable_ids: Vec<String> = serde_json::from_str(&result).unwrap();

        assert!(stable_ids.is_empty());
        clear_scene_doc();
    }

    // B.2: Rust integration test — find_source_location
    #[test]
    fn find_source_location_returns_null_for_unknown_type() {
        // Ensure game.Unknown is not in the registry
        let result = find_source_location("game.Unknown_Type_12345").unwrap();
        assert_eq!(result, "null");
    }

    #[test]
    fn find_source_location_returns_null_for_type_without_source_location() {
        // Register a schema without source_location
        let schema = schema::ComponentSchema {
            type_id: crate::schema::ComponentTypeId::new("game.NoSource"),
            display_name: "NoSource".to_string(),
            fields: vec![],
            exports_to_bevy: true,
            source_location: None,
        };
        schema::register_schema(schema).unwrap();

        let result = find_source_location("game.NoSource").unwrap();
        assert_eq!(result, "null");

        let _ = schema::unregister_schema("game.NoSource");
    }

    #[test]
    fn find_source_location_returns_json_for_type_with_source_location() {
        // Register a schema with source_location
        let schema = schema::ComponentSchema {
            type_id: crate::schema::ComponentTypeId::new("game.HasSource"),
            display_name: "HasSource".to_string(),
            fields: vec![],
            exports_to_bevy: true,
            source_location: Some(schema::SourceLocation {
                file_id: "src/ecs/components.rs".to_string(),
                line: 42,
                column: 7,
            }),
        };
        schema::register_schema(schema).unwrap();

        let result = find_source_location("game.HasSource").unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&result).unwrap();

        assert_eq!(parsed["file_id"], "src/ecs/components.rs");
        assert_eq!(parsed["line"], 42);
        assert_eq!(parsed["column"], 7);

        let _ = schema::unregister_schema("game.HasSource");
    }
}

#[cfg(test)]
mod dispatch_focus_tests {
    use super::*;

    fn set_focus(doc: SceneDocument) {
        crate::ports_bridge::with_scene_mut(|s| {
            let mut focus = s.take_focused_scene().unwrap_or_default();
            focus.focus(doc);
            s.focus_scene(focus);
        });
    }

    fn clear_focus() {
        crate::ports_bridge::with_scene_mut(|s| {
            s.unfocus_scene();
        });
    }

    /// Minimal session fake (four sub-port impls, TASK-282) for the dispatch-focus test
    /// below. Mirrors `tests/support/mod.rs::FakeSession`, which unit
    /// tests in this module cannot reuse.
    #[derive(Debug, Default)]
    struct DispatchFakeSession {
        scene_states: BTreeMap<editor_model::ids::DocumentPath, editor_model::SceneSessionState>,
        focused_scene_path: Option<editor_model::ids::DocumentPath>,
        focused_asset_path: Option<editor_model::ids::DocumentPath>,
        asset_states: BTreeMap<editor_model::ids::DocumentPath, editor_model::AssetSessionState>,
        logic_states: BTreeMap<editor_model::ids::DocumentPath, editor_model::LogicSessionState>,
        world_states: BTreeMap<editor_model::ids::DocumentPath, editor_model::WorldSessionState>,
        preview_inspector: editor_model::PreviewInspectorState,
        source_files: editor_model::SourceFilesCache,
        recent_change_sets: BTreeMap<editor_model::ids::DocumentPath, Vec<editor_model::ChangeSetSummary>>,
        logic_activation_ring: std::collections::VecDeque<editor_model::LogicActivationEvent>,
        tunable_baselines: BTreeMap<String, serde_json::Value>,
        runtime_delta_buffer: std::collections::VecDeque<editor_model::RuntimeDelta>,
        pending_causality_edges: BTreeMap<editor_model::StableId, Vec<editor_model::CausalityEdge>>,
        last_rebuild_cause: Option<editor_model::RebuildCause>,
        command_bus: editor_model::runtime::LinearBus,
        event_bus: editor_model::runtime::LinearBus,
        actuator_outputs: editor_model::runtime::ActuatorBus,
        hot_reload_requests: Vec<editor_model::runtime::HotReloadRequest>,
        play_mode_request: Option<editor_model::runtime::PlayModeRequest>,
    }

    impl editor_model::SceneSessionPort for DispatchFakeSession {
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

    impl editor_model::AssetSessionPort for DispatchFakeSession {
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

    impl editor_model::LogicSessionPort for DispatchFakeSession {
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

    impl editor_model::RuntimeSessionPort for DispatchFakeSession {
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
    /// TASK-3 regression: a failed kernel dispatch must not lose the
    /// session's `SceneFocus`. Valid dispatch, then a failing dispatch
    /// (ghost entity), then another valid dispatch must still succeed,
    /// with the first entity retained (apply-and-record, no rollback).
    #[test]
    fn dispatch_failure_preserves_scene_focus() {
        use std::sync::{Arc, Mutex};

        let arc: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
            Arc::new(Mutex::new(DispatchFakeSession::default()));
        editor_model::ports::install_composition_root(editor_model::ports::CompositionRoot::new().with_editor_session(arc));

        let mut doc = SceneDocument::default();
        doc.scene_id = "task3-test".to_string();
        doc.name = "Task3 Test".to_string();
        set_focus(doc);

        let envelope = |command: Command| CommandEnvelope {
            command,
            metadata: CommandMetadata::now(editor_model::Principal::User),
        };

        let ok_json = dispatch_command_via_kernel(envelope(Command::CreateEntity {
            id: StableId::new("ent-1"),
            name: "One".to_string(),
            components: vec![],
        }))
        .expect("first dispatch must succeed");
        let ok_result: CommandResult = serde_json::from_str(&ok_json).expect("parse result");
        assert_eq!(ok_result.snapshot.entities.len(), 1);

        let err = dispatch_command_via_kernel(envelope(Command::SetComponentField {
            entity_id: StableId::new("ghost"),
            type_id: crate::schema::ComponentTypeId::new("editor.Name"),
            field_path: "name".to_string(),
            value: serde_json::json!({ "name": "never" }),
        }));
        assert!(err.is_err(), "ghost dispatch must fail");

        let still_alive = crate::ports_bridge::with_scene(|s| {
            s.focused_scene().and_then(|f| f.doc()).map(|d| d.entities.len())
        })
        .flatten();
        assert_eq!(still_alive, Some(1), "focus must survive a failed dispatch");

        let ok2_json = dispatch_command_via_kernel(envelope(Command::CreateEntity {
            id: StableId::new("ent-2"),
            name: "Two".to_string(),
            components: vec![],
        }))
        .expect("dispatch after failure must succeed");
        let ok2_result: CommandResult = serde_json::from_str(&ok2_json).expect("parse result");
        assert_eq!(ok2_result.snapshot.entities.len(), 2);

        clear_focus();
    }

    /// TASK-507: the public dispatch frontier rejects history-internal
    /// restore envelopes typed (PermissionDenied) BEFORE any custody
    /// take — document, log and focus untouched, grouped batches
    /// included — while ordinary public dispatches keep working on the
    /// same focus afterwards.
    #[test]
    fn dispatch_rejects_history_internal_restores_without_mutating() {
        use std::sync::{Arc, Mutex};

        let arc: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
            Arc::new(Mutex::new(DispatchFakeSession::default()));
        editor_model::ports::install_composition_root(
            editor_model::ports::CompositionRoot::new().with_editor_session(arc),
        );

        let mut doc = SceneDocument::default();
        doc.scene_id = "task507-test".to_string();
        doc.name = "Task507 Test".to_string();
        doc.entities.push(Entity {
            id: StableId::new("ent-1"),
            local_id: crate::document::LocalId::new("ent-1"),
            name: "One".to_string(),
            parent: None,
            components: vec![],
            extension_data: Default::default(),
        });
        set_focus(doc);

        let envelope = |command: Command| CommandEnvelope {
            command,
            metadata: CommandMetadata::now(editor_model::Principal::User),
        };
        let state = || {
            crate::ports_bridge::with_scene(|s| {
                s.focused_scene().map(|f| {
                    (
                        f.doc().map(|d| d.entities.len()),
                        f.log().map(|l| (l.get_log_size(), l.get_cursor())),
                    )
                })
            })
            .flatten()
        };
        assert_eq!(state(), Some((Some(1), Some((0, -1)))));

        let restore_component = Command::RestoreComponent {
            entity_id: StableId::new("ent-1"),
            type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
            values: serde_json::json!({"asset": "fabricated.png"}),
            index: 0,
        };
        let err = dispatch_command_via_kernel(envelope(restore_component)).unwrap_err();
        assert!(
            matches!(err, editor_protocol::DispatchError::PermissionDenied(_)),
            "RestoreComponent via public dispatch must be PermissionDenied, got {err:?}"
        );
        assert!(
            err.to_string().contains("RestoreComponent"),
            "rejection must name the variant: {err}"
        );
        assert_eq!(
            state(),
            Some((Some(1), Some((0, -1)))),
            "rejection must not mutate or record"
        );

        // Grouped: an admissible prefix must not partially apply.
        let grouped = Command::Batch {
            label: "launder".to_string(),
            commands: vec![
                Command::CreateEntity {
                    id: StableId::new("ent-2"),
                    name: "Two".to_string(),
                    components: vec![],
                },
                Command::RestoreEntity {
                    entity: Box::new(Entity {
                        id: StableId::new("ent-ghost"),
                        local_id: crate::document::LocalId::new("ghost"),
                        name: "Ghost".to_string(),
                        parent: None,
                        components: vec![],
                        extension_data: Default::default(),
                    }),
                    index: 0,
                    reparented_children: vec![],
                },
            ],
        };
        let err = dispatch_command_via_kernel(envelope(grouped)).unwrap_err();
        assert!(
            matches!(err, editor_protocol::DispatchError::PermissionDenied(_)),
            "grouped RestoreEntity must reject typed, got {err:?}"
        );
        assert_eq!(
            state(),
            Some((Some(1), Some((0, -1)))),
            "grouped rejection must not partially apply"
        );

        // The JSON lane (what dispatch_command parses) hits the same gate.
        let wire = r#"{"command":{"type":"RemoveComponentAt","entity_id":"ent-1","index":0},"metadata":{"authorship":"user","timestamp":1}}"#;
        let parsed: CommandEnvelope =
            serde_json::from_str(wire).expect("restore variants still parse (serde compat)");
        let err = dispatch_command_via_kernel(parsed).unwrap_err();
        assert!(
            matches!(err, editor_protocol::DispatchError::PermissionDenied(_)),
            "JSON RemoveComponentAt must reject typed, got {err:?}"
        );
        assert_eq!(state(), Some((Some(1), Some((0, -1)))));

        // Focus and history are intact: an ordinary public order still lands.
        let ok_json = dispatch_command_via_kernel(envelope(Command::CreateEntity {
            id: StableId::new("ent-2"),
            name: "Two".to_string(),
            components: vec![],
        }))
        .expect("public dispatch after rejection must succeed");
        let ok_result: CommandResult = serde_json::from_str(&ok_json).expect("parse result");
        assert_eq!(ok_result.snapshot.entities.len(), 2);

        clear_focus();
    }

    /// TASK-21 single-execution pin (AC2): one dispatch through the kernel
    /// seam mutates the live doc once, records once, and undoes/redoes in
    /// single steps; the direct `scene_session::apply_command` path (used by
    /// `apply_envelope_internal` for instance commands) does the same; a
    /// rejected command neither mutates nor records. The kernel's
    /// simulate-then-apply preflight runs `processor::apply` on a cloned
    /// doc plus validation reads — those have no live-doc or log side
    /// effects, so entity/log counts here fail if any side effect ever
    /// fires twice on live state (double apply, double record, leaking
    /// simulation, double undo/redo).
    #[test]
    fn single_dispatch_executes_once_on_kernel_and_direct_paths() {
        use std::sync::{Arc, Mutex};

        let arc: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
            Arc::new(Mutex::new(DispatchFakeSession::default()));
        editor_model::ports::install_composition_root(editor_model::ports::CompositionRoot::new().with_editor_session(arc));

        let mut doc = SceneDocument::default();
        doc.scene_id = "task21-test".to_string();
        doc.name = "Task21 Test".to_string();
        doc.entities.push(Entity {
            id: StableId::new("ent-1"),
            local_id: crate::document::LocalId::new("ent-1"),
            name: "One".to_string(),
            parent: None,
            components: vec![],
            extension_data: Default::default(),
        });
        set_focus(doc);

        let envelope = |command: Command| CommandEnvelope {
            command,
            metadata: CommandMetadata::now(editor_model::Principal::User),
        };
        let log_state = || {
            crate::ports_bridge::with_scene(|s| {
                s.focused_scene()
                    .and_then(|f| f.log())
                    .map(|l| (l.get_log_size(), l.get_cursor()))
            })
            .flatten()
        };

        // Kernel seam: exactly one live mutation + one log entry.
        let ok_json = dispatch_command_via_kernel(envelope(Command::CreateEntity {
            id: StableId::new("ent-2"),
            name: "Two".to_string(),
            components: vec![],
        }))
        .expect("kernel dispatch must succeed");
        let ok_result: CommandResult = serde_json::from_str(&ok_json).expect("parse result");
        assert_eq!(
            ok_result.snapshot.entities.len(),
            2,
            "create must land exactly once on the live doc"
        );
        assert_eq!(log_state(), Some((1, 0)), "exactly one log entry recorded");

        // Undo/redo: exactly one inverse/forward application per call.
        let undone = crate::scene_session::undo().expect("undo must succeed");
        assert_eq!(undone.entities.len(), 1, "undo removes ent-2 exactly once");
        assert_eq!(log_state(), Some((1, -1)));
        let redone = crate::scene_session::redo().expect("redo must succeed");
        assert_eq!(redone.entities.len(), 2, "redo restores ent-2 exactly once");
        assert_eq!(log_state(), Some((1, 0)));

        // Direct path: exactly one more entry, one rename.
        let applied = crate::scene_session::apply_command(&envelope(Command::RenameEntity {
            entity_id: StableId::new("ent-1"),
            old_name: None,
            new_name: "Uno".to_string(),
        }))
        .expect("direct apply must succeed");
        assert_eq!(applied.snapshot.entities.len(), 2);
        assert_eq!(applied.snapshot.entities[0].name, "Uno");
        assert_eq!(
            log_state(),
            Some((2, 1)),
            "direct path records exactly once"
        );
        let undone = crate::scene_session::undo().expect("undo rename must succeed");
        assert_eq!(undone.entities[0].name, "One", "rename undone exactly once");
        assert_eq!(log_state(), Some((2, 0)));

        // Rejected command: validation stops it — no mutation, no record.
        let err = dispatch_command_via_kernel(envelope(Command::SetComponentField {
            entity_id: StableId::new("ghost"),
            type_id: crate::schema::ComponentTypeId::new("editor.Name"),
            field_path: "name".to_string(),
            value: serde_json::json!({ "name": "never" }),
        }));
        assert!(err.is_err(), "ghost dispatch must fail");
        assert_eq!(
            log_state(),
            Some((2, 0)),
            "rejected dispatch must not record"
        );
        let snap = crate::scene_session::snapshot_active_doc().expect("focus preserved");
        assert_eq!(snap.entities.len(), 2, "rejected dispatch must not mutate");
        assert_eq!(snap.entities[0].name, "One");

        clear_focus();
    }

    /// TASK-22 AC1/AC3 at the dispatch seam: malformed or lookalike
    /// extension/importer/agent authorships are rejected as
    /// PermissionDenied BEFORE any ChangeSet is produced or the session
    /// is touched (no scene focus is set up in this test). The
    /// pre-TASK-22 `starts_with("extension:")` rule accepted
    /// `"extension:"`, `"extension: "` and `"extension:a:b"` as
    /// plugin-shaped, and silently downgraded `"Extension:<id>"` to
    /// Human; both shapes are now rejected.
    #[test]
    fn dispatch_rejects_malformed_principal_authorship_before_changeset() {
        use editor_protocol::DispatchError;

        clear_focus();

        let envelope = |authorship: &str| CommandEnvelope {
            command: Command::CreateEntity {
                id: StableId::new("task22-ent"),
                name: "Task22".to_string(),
                components: vec![],
            },
            metadata: CommandMetadata::now(editor_model::Principal::parse_or_unknown(authorship)),
        };

        for authorship in [
            "extension:",
            "extension: ",
            "extension:a:b",
            "extension:builtin.logic-bricks.controllers ",
            "Extension:builtin.logic-bricks.controllers",
            " extension:builtin.logic-bricks.controllers",
            "importer:",
            "agent:",
            "agent:bad id",
        ] {
            let err = dispatch_command_via_kernel(envelope(authorship)).unwrap_err();
            assert!(
                matches!(err, DispatchError::PermissionDenied(_)),
                "authorship {authorship:?} must be PermissionDenied, got {err:?}"
            );
            assert!(
                err.to_string().contains("invalid principal"),
                "authorship {authorship:?} error must name the principal parse: {err}"
            );
        }

        // Canonical valid principals pass the parse gate and fail later
        // (no session focus in this test) with an execution error — never
        // a permission denial. Legacy bare labels keep the Human fallback.
        for authorship in ["user", "keyboard", "runtime:apply-back"] {
            let err = dispatch_command_via_kernel(envelope(authorship)).unwrap_err();
            assert!(
                matches!(err, DispatchError::ExecutionFailed(_)),
                "authorship {authorship:?} must pass parsing, got {err:?}"
            );
        }
    }

    /// TASK-481 holder: spin-acquires the raw session lock and panics
    /// the moment the detached take is observable (focused path
    /// retained, slot `Empty`) — poisoning the session lock inside the
    /// kernel dispatch window, deterministically.
    fn spawn_poison_holder_after_take(
        arc: std::sync::Arc<std::sync::Mutex<dyn editor_model::EditorSessionPort>>,
        held: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> std::thread::JoinHandle<()> {
        use editor_model::SceneSessionPort as _;
        use std::sync::atomic::Ordering;
        use std::time::{Duration, Instant};
        std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(10);
            while Instant::now() < deadline {
                if let Ok(guard) = arc.try_lock() {
                    let taken = guard.focused_scene_path().is_some()
                        && guard.focused_scene().map(|f| f.is_empty()).unwrap_or(false);
                    if taken {
                        held.store(true, Ordering::SeqCst);
                        panic!("TASK-481 intentional poison: holder panics after the take");
                    }
                }
            }
        })
    }

    /// TASK-481 holder: spin-acquires the raw session lock the moment
    /// the detached take is observable and KEEPS it until `release`
    /// (10 s hard bound), forcing the write-back budget to expire.
    fn spawn_hold_holder_after_take(
        arc: std::sync::Arc<std::sync::Mutex<dyn editor_model::EditorSessionPort>>,
        release: std::sync::Arc<std::sync::atomic::AtomicBool>,
        held: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> std::thread::JoinHandle<()> {
        use editor_model::SceneSessionPort as _;
        use std::sync::atomic::Ordering;
        use std::time::{Duration, Instant};
        std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(10);
            while Instant::now() < deadline {
                if release.load(Ordering::SeqCst) {
                    return;
                }
                if let Ok(guard) = arc.try_lock() {
                    let taken = guard.focused_scene_path().is_some()
                        && guard.focused_scene().map(|f| f.is_empty()).unwrap_or(false);
                    if taken {
                        held.store(true, Ordering::SeqCst);
                        while !release.load(Ordering::SeqCst) && Instant::now() < deadline {
                            std::thread::sleep(Duration::from_millis(1));
                        }
                        drop(guard);
                        return;
                    }
                }
            }
        })
    }

    fn task481_doc(scene_id: &str, n: usize) -> SceneDocument {
        let mut doc = SceneDocument::default();
        doc.scene_id = scene_id.to_string();
        doc.name = "Task481".to_string();
        for i in 0..n {
            doc.entities.push(Entity {
                id: StableId::new(format!("ent-{i}")),
                local_id: crate::document::LocalId::new(format!("ent-{i}")),
                name: format!("E{i}"),
                parent: None,
                components: vec![],
                extension_data: Default::default(),
            });
        }
        doc
    }

    /// TASK-481 AC#1 (real kernel dispatch, forced POISON after
    /// success): a holder panics under the lock during the detached
    /// kernel window. Pre-fix, `dispatch_command_via_kernel` ignored
    /// the write-back (`with_scene_mut` result discarded at the old
    /// lib.rs:635), marked dirty and returned the success JSON while
    /// the applied scene + history were silently dropped with the
    /// closure. Post-fix: `Err` naming the applied-but-unlanded
    /// outcome, the detached focus stashed as pending, and restoring
    /// it into a fresh root recovers document + history with the
    /// command applied EXACTLY once (undo works, dispatch not repeated).
    #[test]
    fn dispatch_writeback_poisoned_after_success_errors_and_preserves_pending() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{Arc, Mutex};

        const N: usize = 300;
        for _attempt in 0..25 {
            let _ = crate::scene_session::take_pending_detached_focus();
            let arc: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
                Arc::new(Mutex::new(DispatchFakeSession::default()));
            editor_model::ports::install_composition_root(
                editor_model::ports::CompositionRoot::new().with_editor_session(Arc::clone(&arc)),
            );
            set_focus(task481_doc("task481-kernel-poison", N));
            let held = Arc::new(AtomicBool::new(false));
            let holder = spawn_poison_holder_after_take(Arc::clone(&arc), Arc::clone(&held));
            let envelope = CommandEnvelope {
                command: Command::CreateEntity {
                    id: StableId::new("ent-new"),
                    name: "New".to_string(),
                    components: vec![],
                },
                metadata: CommandMetadata::now(editor_model::Principal::User),
            };
            let result = dispatch_command_via_kernel(envelope);
            let _ = holder.join();
            if !held.load(Ordering::SeqCst) {
                continue; // holder missed the detached window; retry fresh
            }
            let err = result.expect_err("poisoned write-back must never emit success");
            let msg = err.to_string();
            assert!(msg.contains("write-back"), "error must name the write-back: {msg}");
            assert!(
                msg.contains("WAS applied"),
                "error must say the command WAS applied detached: {msg}"
            );
            assert!(
                crate::scene_session::has_pending_detached_focus(),
                "detached focus must be stashed as pending custody"
            );

            // Recovery: fresh root (the poisoned lock serves never
            // again), restore pending — do NOT repeat the dispatch.
            let fresh: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
                Arc::new(Mutex::new(DispatchFakeSession::default()));
            editor_model::ports::install_composition_root(
                editor_model::ports::CompositionRoot::new().with_editor_session(fresh),
            );
            crate::scene_session::restore_pending_detached_focus()
                .expect("pending focus restores into fresh root");
            let snap = crate::scene_session::snapshot_active_doc().expect("restored");
            assert_eq!(snap.entities.len(), N + 1);
            assert_eq!(
                snap.entities.iter().filter(|e| e.id.as_str() == "ent-new").count(),
                1,
                "command applied exactly once"
            );
            let undone = crate::scene_session::undo_typed()
                .expect("undo after recovery (dispatch NOT repeated)");
            assert_eq!(undone.entities.len(), N);
            clear_focus();
            return;
        }
        panic!("holder never poisoned mid-window in 25 attempts");
    }

    /// TASK-481 AC#1 (real kernel dispatch, forced CONTENDED after
    /// REJECTION): the kernel rejects the command (ghost entity) AND
    /// a holder keeps the session lock past the write-back budget.
    /// Pre-fix the caller saw the bare kernel error — implying
    /// "nothing changed" — while the session silently kept `Empty`
    /// and the focus was dropped. Post-fix: `Err` naming BOTH the
    /// rejection and the write-back failure, focus stashed pending,
    /// original document + empty history restored without repeating
    /// anything, and a later valid dispatch applies exactly once.
    #[test]
    fn dispatch_writeback_contended_after_rejection_errors_and_preserves_pending() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{Arc, Mutex};

        const N: usize = 300;
        for _attempt in 0..25 {
            let _ = crate::scene_session::take_pending_detached_focus();
            let arc: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
                Arc::new(Mutex::new(DispatchFakeSession::default()));
            editor_model::ports::install_composition_root(
                editor_model::ports::CompositionRoot::new().with_editor_session(Arc::clone(&arc)),
            );
            set_focus(task481_doc("task481-kernel-contended", N));
            let release = Arc::new(AtomicBool::new(false));
            let held = Arc::new(AtomicBool::new(false));
            let holder = spawn_hold_holder_after_take(
                Arc::clone(&arc),
                Arc::clone(&release),
                Arc::clone(&held),
            );
            let envelope = CommandEnvelope {
                command: Command::SetComponentField {
                    entity_id: StableId::new("ghost"),
                    type_id: crate::schema::ComponentTypeId::new("editor.Name"),
                    field_path: "name".to_string(),
                    value: serde_json::json!({ "name": "never" }),
                },
                metadata: CommandMetadata::now(editor_model::Principal::User),
            };
            let result = dispatch_command_via_kernel(envelope);
            let won_window = held.load(Ordering::SeqCst);
            release.store(true, Ordering::SeqCst);
            let _ = holder.join();
            if !won_window {
                continue; // holder missed the detached window; retry fresh
            }
            let err = result.expect_err("refused write-back must be an error");
            let msg = err.to_string();
            assert!(msg.contains("write-back"), "error must name the write-back: {msg}");
            assert!(
                msg.contains("rejected"),
                "error must name the kernel rejection too: {msg}"
            );
            assert!(
                crate::scene_session::has_pending_detached_focus(),
                "untouched focus must be stashed as pending custody"
            );

            crate::scene_session::restore_pending_detached_focus()
                .expect("pending focus restores once the holder released");
            let snap = crate::scene_session::snapshot_active_doc().expect("restored");
            assert_eq!(snap.entities.len(), N, "rejected command changed nothing");
            assert_eq!(crate::scene_session::log_state_snapshot().size, 0);

            // Recovery: a valid dispatch now applies exactly once.
            let ok_json = dispatch_command_via_kernel(CommandEnvelope {
                command: Command::CreateEntity {
                    id: StableId::new("ent-new"),
                    name: "New".to_string(),
                    components: vec![],
                },
                metadata: CommandMetadata::now(editor_model::Principal::User),
            })
            .expect("valid dispatch after recovery");
            let ok_result: CommandResult = serde_json::from_str(&ok_json).expect("parse result");
            assert_eq!(ok_result.snapshot.entities.len(), N + 1);
            assert_eq!(
                ok_result
                    .snapshot
                    .entities
                    .iter()
                    .filter(|e| e.id.as_str() == "ent-new")
                    .count(),
                1
            );
            clear_focus();
            return;
        }
        panic!("holder never won the detached window in 25 attempts");
    }
}
