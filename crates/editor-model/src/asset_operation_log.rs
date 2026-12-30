//! Asset Command surface for Scene Asset Authoring mode (H2.4 Asset Family).
//!
//! A separate command surface (per ADR-0007) for mutating `SceneAssetDocument`.
//! Uses `LocalId` instead of `StableId` — assets are isolated authoring documents
//! with no parent/child hierarchy in the scene sense.
//!
//! ## Design
//! - Mechanical inverse generation (same pattern as `processor.rs`)
//! - `field_path: Vec<String>` for unambiguous component field addressing (D2)
//! - `AssetOperationLog` mirrors `OperationLog` for per-asset undo/redo
//!
//! ## Inverse table (design §5)
//!
//! | Forward | Inverse |
//! |---------|---------|
//! | `AddEntity` | `RemoveEntity { local_id }` |
//! | `RemoveEntity` | `AddEntity { full captured entity }` |
//! | `RenameEntity` | `RenameEntity { old_name, swapped_new }` |
//! | `AddComponent` | `RemoveComponent { local_id, type_id }` |
//! | `RemoveComponent` | `AddComponent { captured values }` |
//! | `SetComponentValue` | `SetComponentValue { old value at field_path }` |
//! | `Batch` | `Batch { reversed inverses }` |
//!
//! ## H2.4 — Dependency inversion (matches `operation_log`)
//!
//! `AssetOperationLog::undo` / `redo` no longer call a free `apply` function
//! directly; they take a `&dyn AssetApplyCommandFn` callback so the log can
//! stay in `editor_model`. TASK-23 moved the production application logic
//! (`apply`, `set_field_path_vec`, `AssetProcessorApply`) into this module
//! too — mirroring TASK-14's `logic_operation_log` move — so asset/undo
//! mutations compile and test without Bevy linkage. `editor_bevy` keeps a
//! re-export shim at `crate::asset_command` for existing call sites.
//!
//! Tests in this module use a `TestAssetApply` stub defined at the bottom of
//! the file.

#![allow(missing_docs)]

/// Shared technical JSON field-path navigation (TASK-434).
///
/// Declared here (rather than in `lib.rs`) so this module stays the
/// single wiring point for the asset/logic logs that consume it; the
/// helper itself is `pub(crate)` and carries no command semantics or
/// domain errors.
#[path = "json_field_path.rs"]
pub(crate) mod json_field_path;

use crate::ComponentInstance;
use crate::auto_layer::{AutoLayerId, AutoRule};
use crate::bounded_history::{BoundedHistory, HistoryView, estimated_serialized_bytes};
use crate::error_code::ErrorCode;
use crate::ids::{LayerId, SceneAssetLocalId, StableId};
use crate::scene_asset::{LevelLayer, SceneAssetDocument, SceneAssetEntity};
use crate::schema::ComponentTypeId;
use crate::tile_layer::{TileLayer, TileLayerId};
use crate::tileset::{TileCoord, TileGrid, TileRef};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

// ─────────────────────────────────────────────────────────────────────────
// AssetCommand enum
// ─────────────────────────────────────────────────────────────────────────

/// Typed command enum for Scene Asset document mutations.
///
/// Uses `#[serde(tag = "type")]` so each variant serializes as
/// `{"type": "AddEntity", ...}` — self-describing and extensible.
///
/// Mirror of `Command` but for `SceneAssetDocument` with `LocalId` identity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "PascalCase")]
pub enum AssetCommand {
    /// Add a new entity to the asset document.
    AddEntity {
        local_id: String,
        name: String,
        local_path: String,
        #[serde(default)]
        components: Vec<ComponentInstance>,
    },
    /// Remove an entity from the asset document.
    RemoveEntity { local_id: String },
    /// Change an entity's human-readable name.
    RenameEntity {
        local_id: String,
        /// Captured pre-state: the name before the rename.
        /// The processor populates this if caller leaves it as None.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        old_name: Option<String>,
        new_name: String,
    },
    /// Attach a new component instance to an existing entity.
    AddComponent {
        local_id: String,
        type_id: ComponentTypeId,
        #[serde(default)]
        values: serde_json::Value,
    },
    /// Remove a component instance from an entity.
    RemoveComponent {
        local_id: String,
        type_id: ComponentTypeId,
    },
    /// Update one field of a component instance.
    /// `field_path` is `Vec<String>` for unambiguous dot-separated names.
    SetComponentValue {
        local_id: String,
        type_id: ComponentTypeId,
        /// Array of field names: `["translation", "x"]` for `values.translation.x`.
        field_path: Vec<String>,
        value: serde_json::Value,
    },
    /// Group multiple commands into a single atomic history entry.
    Batch {
        label: String,
        commands: Vec<AssetCommand>,
    },
    /// Regenerate an AutoLayer's cached tile grid from its source TileLayer.
    ///
    /// Captures `cached` and `source_generation` for the inverse so undo
    /// can restore the pre-regeneration state.
    RegenerateAutoLayer {
        /// The layer being regenerated (identifies which LevelLayer::Auto).
        layer_id: LayerId,
        /// Captured pre-regeneration cached grid for undo.
        #[serde(default)]
        old_cached: TileGrid,
        /// Captured pre-regeneration source_generation for undo.
        #[serde(default)]
        old_source_generation: u64,
    },
    /// Paint a tile at (x, y) on a TileLayer. Captures the previous TileRef
    /// (if any) for undo: via `EraseTile` on an empty cell, via a
    /// restoring `PaintTile` when overwriting (TASK-115).
    PaintTile {
        layer_id: TileLayerId,
        x: i32,
        y: i32,
        /// Captured pre-state: the TileRef previously at this coord,
        /// or None if the coord was empty. The processor populates this
        /// if the caller leaves it as None.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        old_tile: Option<TileRef>,
        tileset_id: String,
        local_index: u32,
    },
    /// Erase a tile at (x, y) on a TileLayer. Captures the erased TileRef
    /// for undo via `PaintTile`.
    EraseTile {
        layer_id: TileLayerId,
        x: i32,
        y: i32,
        /// Captured pre-state: the TileRef that was erased.
        /// The processor populates this if the caller leaves it as None.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        erased_tile: Option<TileRef>,
    },
    /// Add an AutoRule to an AutoLayer. Captures the pre-existing rules
    /// length for undo via `RemoveAutoRule`.
    AddAutoRule {
        layer_id: AutoLayerId,
        /// The new rule.
        rule: AutoRule,
    },
    /// Update an AutoRule in an AutoLayer at the given index. Captures
    /// pre-state (the old rule) for undo via `UpdateAutoRule`.
    UpdateAutoRule {
        layer_id: AutoLayerId,
        index: usize,
        /// Captured pre-state: the rule being replaced.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        old_rule: Option<AutoRule>,
        new_rule: AutoRule,
    },
    /// Remove an AutoRule from an AutoLayer at the given index. Captures
    /// pre-state (the removed rule) for undo via `AddAutoRule`.
    RemoveAutoRule {
        layer_id: AutoLayerId,
        index: usize,
        /// Captured pre-state: the rule being removed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        removed_rule: Option<AutoRule>,
    },
    /// Create a TileLayer in the asset document (TASK-564).
    ///
    /// Carries the full layer so the inverse (`RemoveTileLayer`)
    /// and undo-of-remove can restore identity, order, dimensions
    /// and any painted grid verbatim. The public creation route
    /// builds an empty layer (generation 0) with the next free
    /// `order`; the GUI TilesetPanel creation has its own
    /// document-mutation path and does not go through this command.
    CreateTileLayer { layer: TileLayer },
    /// Remove a TileLayer by id. Captures the removed layer for
    /// undo via `CreateTileLayer`.
    RemoveTileLayer {
        layer_id: LayerId,
        /// Captured pre-state: the layer being removed. The
        /// processor populates the inverse with it; callers may
        /// leave it as `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        removed: Option<TileLayer>,
    },
    /// Set / replace a layer-level IntGrid cell value.
    SetIntGridCell {
        layer_id: LayerId,
        coord: TileCoord,
        /// Captured pre-state: the cell value before this write. The processor
        /// populates this if the caller leaves it as None.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        old_value: Option<i32>,
        value: i32,
    },
}

/// Errors returned by [`AssetCommand`] application / undo / redo.
#[derive(Debug, Error)]
pub enum AssetCommandError {
    #[error("entity not found: {0}")]
    EntityNotFound(String),

    #[error("duplicate local_id: {0}")]
    DuplicateLocalId(String),

    /// TASK-506: the shared singleton cardinality policy
    /// (`crate::command`) rejected a duplicate high or an
    /// ambiguous legacy destination on this asset entity. The
    /// message mirrors `CommandError::DuplicateComponent` so every
    /// surface names the same cause.
    #[error(
        "Duplicate component '{type_id}' on entity {local_id}: components are singleton per type; remove the extra copies explicitly to reconcile"
    )]
    DuplicateComponent {
        local_id: String,
        type_id: ComponentTypeId,
    },

    #[error("component not found: {0}")]
    ComponentNotFound(String),

    #[error("field not found: {0:?}")]
    FieldNotFound(Vec<String>),

    #[error("batch failed at {index}: {source}")]
    BatchFailed {
        index: usize,
        #[source]
        source: Box<AssetCommandError>,
    },

    #[error("JSON error: {0}")]
    JsonError(String),

    #[error("layer not found: {0}")]
    LayerNotFound(String),

    #[error("duplicate layer_id: {0}")]
    DuplicateLayerId(String),

    #[error("no tile at ({x}, {y}) on layer {layer_id}")]
    TileNotFound { layer_id: String, x: i32, y: i32 },

    #[error("source layer not found for auto layer: {0}")]
    SourceLayerNotFound(String),
}

impl From<serde_json::Error> for AssetCommandError {
    fn from(e: serde_json::Error) -> Self {
        AssetCommandError::JsonError(e.to_string())
    }
}

/// Shared public projection of an [`AssetCommandError`] (TASK-796).
///
/// The single mapping from a model-level asset-command rejection onto
/// the public `{code, message}` vocabulary every surface exposes: the
/// native services (`SemanticError` objects built by the CLI/MCP
/// dispatch) and the graphic-session level lane in the WASM bridge.
/// Keeping the projection here (the root crate, cross-target) lets
/// both surfaces share it instead of maintaining two match arms that
/// could drift.
///
/// `code` is the stable wire code; `message` is byte-identical to the
/// `SemanticError` message the native services produce for the same
/// rejection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetCommandPublicError {
    /// Target does not exist (`not_found`); carries the rejected id.
    NotFound(String),
    /// Target id already exists (`already_exists`); carries the id.
    AlreadyExists(String),
    /// Caller/state rejection (`invalid_input`); carries the domain
    /// cause verbatim.
    InvalidInput(String),
}

impl AssetCommandPublicError {
    /// Map a model [`AssetCommandError`] onto the public projection.
    pub fn from_asset_error(error: &AssetCommandError) -> Self {
        match error {
            AssetCommandError::EntityNotFound(id)
            | AssetCommandError::LayerNotFound(id)
            | AssetCommandError::SourceLayerNotFound(id) => Self::NotFound(id.clone()),
            AssetCommandError::TileNotFound { layer_id, .. } => Self::NotFound(layer_id.clone()),
            AssetCommandError::DuplicateLocalId(id) | AssetCommandError::DuplicateLayerId(id) => {
                Self::AlreadyExists(id.clone())
            }
            _ => Self::InvalidInput(error.to_string()),
        }
    }

    /// Stable machine-readable code.
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::NotFound(_) => ErrorCode::NotFound,
            Self::AlreadyExists(_) => ErrorCode::AlreadyExists,
            Self::InvalidInput(_) => ErrorCode::InvalidInput,
        }
    }

    /// Human-readable message, identical to the native
    /// `SemanticError` message for the same rejection.
    pub fn message(&self) -> String {
        match self {
            Self::NotFound(id) => format!("scene not found: {id}"),
            Self::AlreadyExists(id) => format!("scene already exists: {id}"),
            Self::InvalidInput(message) => message.clone(),
        }
    }

    /// Public `{code, message}` error object for surface envelopes.
    pub fn error_object(&self) -> serde_json::Value {
        serde_json::json!({ "code": self.code().as_str(), "message": self.message() })
    }
}

// ─────────────────────────────────────────────────────────────────────────
// AssetApplyCommandFn callback trait (H2.4 dependency inversion)
// ─────────────────────────────────────────────────────────────────────────
//
// Mirrors `operation_log::ApplyCommandFn`. Breaks the dependency
// `AssetOperationLog` would otherwise have on `editor_bevy::asset_command::apply`,
// so the log type can live canonically in `editor_model`.

/// Callback trait that applies an [`AssetCommand`] to a [`SceneAssetDocument`].
///
/// The production impl is [`AssetProcessorApply`] in this module (TASK-23);
/// tests below also exercise it directly. The older `TestAssetApply` stub
/// remains for the pre-existing log-mechanics tests.
pub trait AssetApplyCommandFn {
    /// Apply `cmd` to `doc`, returning the inverse command (or an error).
    fn apply(
        &self,
        doc: &mut SceneAssetDocument,
        cmd: &AssetCommand,
    ) -> Result<AssetCommand, AssetCommandError>;
}

// ─────────────────────────────────────────────────────────────────────────
// AssetOperationLog
// ─────────────────────────────────────────────────────────────────────────

/// Single entry in the asset operation log: forward command, inverse, and metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssetLogEntry {
    pub forward: AssetCommand,
    pub inverse: AssetCommand,
}

/// Append-only history with cursor-based undo/redo for asset commands.
///
/// H2.4: `undo` and `redo` take a `&dyn AssetApplyCommandFn` callback so the
/// type can live in `editor_model` without depending on Bevy processor code.
///
/// Structure and eviction come from the shared `BoundedHistory` core
/// (TASK-344): O(1) front eviction by count and by estimated
/// serialized bytes, replacing the former `Vec::remove(0)` shift.
///
/// Constructors (TASK-433): `Default` equals [`new`](Self::new) — a
/// `default()`-constructed log retains entries up to the canonical
/// budgets. (The former derived `Default` delegated to the core's
/// zero budgets and silently discarded every recorded entry.) Use
/// [`disabled`](Self::disabled) for an explicit no-retention log.
#[derive(Debug, Clone, PartialEq)]
pub struct AssetOperationLog {
    history: BoundedHistory<AssetLogEntry>,
}

impl AssetOperationLog {
    /// Default max log size (matches `OperationLog`).
    pub const DEFAULT_MAX_LOG_SIZE: usize = 1000;

    /// Create a new empty log with default max size.
    pub fn new() -> Self {
        Self::with_max_size(Self::DEFAULT_MAX_LOG_SIZE)
    }

    /// Const constructor preserved for source-compatibility even though
    /// H2.4 removes the asset thread_locals.
    pub const fn new_const() -> Self {
        Self {
            history: BoundedHistory::new_const(
                Self::DEFAULT_MAX_LOG_SIZE,
                crate::limits::MAX_HISTORY_BYTES,
            ),
        }
    }

    /// Create a new empty log with custom max entry count (byte
    /// budget stays at the canonical history cap).
    pub fn with_max_size(max_size: usize) -> Self {
        Self::with_limits(max_size, crate::limits::MAX_HISTORY_BYTES)
    }

    /// Create a new empty log with custom entry-count and byte
    /// budgets (TASK-344).
    pub fn with_limits(max_size: usize, max_bytes: usize) -> Self {
        Self {
            history: BoundedHistory::with_limits(max_size, max_bytes),
        }
    }

    /// Explicitly disabled log (TASK-433): retains nothing — every
    /// recorded entry is evicted immediately, so nothing is ever
    /// undoable. The named opt-in for callers that legitimately want
    /// no history; equivalent to `with_limits(0, 0)` /
    /// `with_max_size(0)`. Prefer [`new`](Self::new) (or `default()`)
    /// unless disabling history is the intent.
    pub const fn disabled() -> Self {
        Self {
            history: BoundedHistory::disabled(),
        }
    }

    /// Record a forward command and its inverse after apply.
    pub fn record(&mut self, forward: &AssetCommand, inverse: AssetCommand) {
        let entry = AssetLogEntry {
            forward: forward.clone(),
            inverse,
        };
        let entry_bytes = estimated_serialized_bytes(&entry);
        self.history.record(entry, entry_bytes);
    }

    /// Apply the inverse of the entry at the cursor, moving the cursor back.
    ///
    /// TASK-432: the shared core moves the cursor only after the
    /// apply succeeds. A failed apply returns its
    /// [`AssetCommandError`] unchanged with the cursor untouched (the
    /// entry stays undoable); nothing-to-undo keeps its historical
    /// `JsonError("Nothing to undo")` shape. The production applier
    /// ([`AssetProcessorApply`]) leaves the document unchanged on the
    /// error paths it reports — applier atomicity, pinned separately
    /// by the TASK-432 tests — but the cursor guarantee holds for any
    /// injected applier.
    pub fn undo(
        &mut self,
        doc: &mut SceneAssetDocument,
        apply_fn: &dyn AssetApplyCommandFn,
    ) -> Result<(), AssetCommandError> {
        self.history.transition_undo(
            AssetCommandError::JsonError("Nothing to undo".to_string()),
            |entry| apply_fn.apply(doc, &entry.inverse),
        )?;
        Ok(())
    }

    /// Apply the forward of the entry after the cursor, moving forward.
    ///
    /// TASK-432: the shared core moves the cursor only after the
    /// apply succeeds. (This `redo` previously incremented the cursor
    /// *before* applying, so a failed redo left the log claiming the
    /// entry was applied and silently consumed the redo branch.) A
    /// failed apply returns its [`AssetCommandError`] unchanged with
    /// the cursor untouched (the entry stays redoable);
    /// nothing-to-redo keeps its historical
    /// `JsonError("Nothing to redo")` shape.
    pub fn redo(
        &mut self,
        doc: &mut SceneAssetDocument,
        apply_fn: &dyn AssetApplyCommandFn,
    ) -> Result<(), AssetCommandError> {
        self.history.transition_redo(
            AssetCommandError::JsonError("Nothing to redo".to_string()),
            |entry| apply_fn.apply(doc, &entry.forward),
        )?;
        Ok(())
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    pub fn get_log_size(&self) -> usize {
        self.history.len()
    }

    pub fn get_cursor(&self) -> isize {
        self.history.cursor()
    }

    /// Returns true if there are un-saved changes (entries beyond cursor).
    pub fn is_dirty(&self) -> bool {
        self.history.can_undo()
    }

    /// Estimated retained bytes: sum of the retained entries'
    /// serialized sizes (TASK-344).
    pub fn estimated_bytes(&self) -> usize {
        self.history.estimated_bytes()
    }

    /// Entry-count budget this log was created with.
    pub fn max_entries(&self) -> usize {
        self.history.max_entries()
    }

    /// Byte budget this log was created with (TASK-344).
    pub fn max_bytes(&self) -> usize {
        self.history.max_bytes()
    }

    /// Read-only bounded view of the entries, oldest first
    /// (TASK-344): the same [`HistoryView`] the other log families
    /// expose, never the inner container.
    pub fn get_log(&self) -> HistoryView<'_, AssetLogEntry> {
        self.history.view()
    }

    pub fn clear(&mut self) {
        self.history.clear();
    }

    /// Snapshot all entries (H2.4 — used by recent-change-sets polling).
    pub fn snapshot_entries(&self) -> Vec<AssetLogEntry> {
        self.history.snapshot()
    }
}

impl Default for AssetOperationLog {
    /// Same as [`AssetOperationLog::new`]: empty log retaining up to
    /// [`AssetOperationLog::DEFAULT_MAX_LOG_SIZE`] entries under the
    /// canonical byte cap (TASK-433). Previously this derived through
    /// the core's zero budgets, so a `default()` log silently
    /// retained nothing; use [`AssetOperationLog::disabled`] for no
    /// retention, explicitly.
    fn default() -> Self {
        Self::new()
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Asset command application (TASK-23)
// ─────────────────────────────────────────────────────────────────────────
//
// Production application logic for `AssetCommand`: mutates a
// `SceneAssetDocument` and returns the mechanical inverse. Moved from
// `editor_bevy::asset_command` (TASK-23, mirroring TASK-14's
// `logic_operation_log::apply` move) so asset/undo mutations compile and
// test in `editor-model` without Bevy linkage. Every former Bevy-side
// import was a thin re-export wrapper around these same pure types
// (`crate::scene_asset` → `editor_model::scene_asset`,
// `crate::auto_layer::regenerate` → `editor_model::auto_layer::regenerate`),
// and `rand` was already an `editor-model` dependency.

/// Find a mutable entity by `local_id` (string key).
/// TASK-506: map the shared cardinality policy's rejection
/// (`crate::command`) onto this surface's typed cause. Only
/// `DuplicateComponent` arises from the policy entry points used
/// here; any other cause is unreachable by construction and is
/// carried verbatim rather than mislabeled.
fn cardinality_error(local_id: &str, error: crate::command::CommandError) -> AssetCommandError {
    match error {
        crate::command::CommandError::DuplicateComponent { type_id, .. } => {
            AssetCommandError::DuplicateComponent {
                local_id: local_id.to_string(),
                type_id,
            }
        }
        other => AssetCommandError::JsonError(format!(
            "cardinality policy returned a non-duplicate cause: {other}"
        )),
    }
}

fn find_entity_mut<'a>(
    doc: &'a mut SceneAssetDocument,
    local_id: &str,
) -> Result<&'a mut SceneAssetEntity, AssetCommandError> {
    let key = SceneAssetLocalId(local_id.to_string());
    doc.entities
        .iter_mut()
        .find(|e| e.local_id == key)
        .ok_or_else(|| AssetCommandError::EntityNotFound(local_id.to_string()))
}

/// Set a field at a `Vec<String>` path within a JSON object. Returns the old value.
///
/// Path navigation: split on segments, navigate to parent, set leaf.
/// For `["translation", "x"]` on `{"translation": {"x": 0, "y": 0}}`,
/// the result is `{"translation": {"x": <new>, "y": 0}}`.
///
/// NOTE: This mirrors the scene `processor::set_field_path` pattern but
/// accepts `Vec<String>` instead of a dotted `&str`. Per ADR-0007, the two
/// command surfaces stay independent — no logic unification. TASK-434:
/// only the technical `Value` navigation lives in the shared internal
/// [`json_field_path`] helper; this wrapper keeps the asset surface's
/// public error shape (`FieldNotFound` carrying the whole path, for
/// every navigation failure exactly as before).
pub fn set_field_path_vec(
    value: &mut serde_json::Value,
    path: &[String],
    new: serde_json::Value,
) -> Result<serde_json::Value, AssetCommandError> {
    json_field_path::replace_at_field_path(value, path, new)
        .map_err(|_| AssetCommandError::FieldNotFound(path.to_vec()))
}

/// TASK-78 (asset surface): materialize schema-declared defaults into a
/// component's `values`, inserting only keys that are absent.
///
/// Mirrors `editor_bevy::processor::materialize_schema_defaults` on the
/// scene surface (per ADR-0007 the two command surfaces stay
/// independent): the asset GUI dispatches `AddComponent` with
/// `values = {}` and `SetComponentValue` can only edit pre-existing
/// keys, so a freshly added component would render an empty card.
/// Only non-null `FieldDef.default` values are materialized — null
/// declares "no default" and values are never invented outside the
/// schema. An uninitialized registry or unknown type leaves `values`
/// untouched.
fn materialize_schema_defaults(
    values: &mut serde_json::Value,
    type_id: &str,
    schemas: Option<&std::sync::Arc<std::sync::Mutex<dyn crate::ports::UserSchemaRegistryPort>>>,
) {
    use crate::ports::UserSchemaRegistryPort;

    let Some(registry) = schemas else {
        return;
    };
    let schema = {
        let Ok(guard) = registry.lock() else {
            return;
        };
        guard.get(type_id)
    };
    let Some(schema) = schema else {
        return;
    };
    if values.is_null() && schema.fields.iter().any(|field| !field.default.is_null()) {
        *values = serde_json::Value::Object(serde_json::Map::new());
    }
    if let Some(obj) = values.as_object_mut() {
        for field in &schema.fields {
            if !field.default.is_null() {
                obj.entry(field.name.clone())
                    .or_insert_with(|| field.default.clone());
            }
        }
    }
}

/// Apply an AssetCommand to a SceneAssetDocument, returning the inverse command.
///
/// Validation runs before mutation; failed commands leave the document unchanged.
/// Schema-declared defaults are NOT materialized: this entry point takes
/// no schema registry (TASK-278 — production paths pass theirs
/// explicitly via [`apply_with_user_schemas`]; the model never consults
/// ambient port state).
pub fn apply(
    doc: &mut SceneAssetDocument,
    cmd: &AssetCommand,
) -> Result<AssetCommand, AssetCommandError> {
    apply_with_user_schemas(doc, cmd, None)
}

/// Apply an AssetCommand, materializing schema-declared defaults from
/// the explicitly supplied user-schema registry (TASK-278). `None`
/// behaves exactly like [`apply`]: unknown types and missing defaults
/// leave component `values` untouched.
pub fn apply_with_user_schemas(
    doc: &mut SceneAssetDocument,
    cmd: &AssetCommand,
    schemas: Option<&std::sync::Arc<std::sync::Mutex<dyn crate::ports::UserSchemaRegistryPort>>>,
) -> Result<AssetCommand, AssetCommandError> {
    match cmd {
        AssetCommand::AddEntity {
            local_id,
            name,
            local_path,
            components,
        } => {
            // Check duplicate
            if doc.entities.iter().any(|e| e.local_id.as_str() == local_id) {
                return Err(AssetCommandError::DuplicateLocalId(local_id.clone()));
            }
            // TASK-506: singleton cardinality also bounds creation
            // on the asset surface — an entity cannot be born with
            // two copies of a type (shared policy in `crate::command`).
            crate::command::ensure_singleton_for_new_entity(
                &StableId::new(local_id.as_str()),
                components,
            )
            .map_err(|e| cardinality_error(local_id, e))?;
            // TASK-78: materialize schema defaults (and Sprite2D
            // material keys) so authored components are editable.
            let mut components = components.clone();
            for component in &mut components {
                materialize_schema_defaults(&mut component.values, &component.type_id, schemas);
                if component.type_id == crate::sprite_material::SPRITE2D_TYPE_ID {
                    crate::sprite_material::ensure_sprite_material_fields(&mut component.values);
                }
            }
            doc.entities.push(SceneAssetEntity {
                local_id: SceneAssetLocalId(local_id.clone()),
                local_path: local_path.clone(),
                name: name.clone(),
                components,
                extension_data: BTreeMap::new(),
            });
            Ok(AssetCommand::RemoveEntity {
                local_id: local_id.clone(),
            })
        }

        AssetCommand::RemoveEntity { local_id } => {
            let pos = doc
                .entities
                .iter()
                .position(|e| e.local_id.as_str() == local_id)
                .ok_or_else(|| AssetCommandError::EntityNotFound(local_id.clone()))?;
            let removed = doc.entities.remove(pos);

            // v0.90 PR6: rewritten the v0.86-era ponytail marker. The original
            // marker pointed to a non-scheduled "Validation Center Capability 4"
            // with no concrete trigger. Validation Center is still not in any
            // current roadmap cycle, so the relationship-cleanup work remains
            // deferred. The dangling-relationship lint that the original
            // marker promised to add in that cycle is not yet implemented;
            // consumers should treat the warning as a known limitation.

            Ok(AssetCommand::AddEntity {
                local_id: removed.local_id.as_str().to_string(),
                name: removed.name,
                local_path: removed.local_path,
                components: removed.components,
            })
        }

        AssetCommand::RenameEntity {
            local_id,
            old_name: _,
            new_name,
        } => {
            let entity = find_entity_mut(doc, local_id)?;
            let actual_old = entity.name.clone();
            entity.name = new_name.clone();
            Ok(AssetCommand::RenameEntity {
                local_id: local_id.clone(),
                old_name: Some(actual_old.clone()),
                new_name: actual_old,
            })
        }

        AssetCommand::AddComponent {
            local_id,
            type_id,
            values,
        } => {
            let entity = find_entity_mut(doc, local_id)?;
            // TASK-506: a duplicate high rejects typed via the
            // shared policy — never appended find-first later.
            crate::command::ensure_singleton_for_add(
                &StableId::new(local_id.as_str()),
                &entity.components,
                type_id,
            )
            .map_err(|e| cardinality_error(local_id, e))?;
            // TASK-78: materialize schema defaults so the new card has
            // editable fields; Sprite2D material-preset keys on top
            // (parity with the scene processor).
            let mut values = values.clone();
            materialize_schema_defaults(&mut values, type_id, schemas);
            if type_id == crate::sprite_material::SPRITE2D_TYPE_ID {
                crate::sprite_material::ensure_sprite_material_fields(&mut values);
            }
            entity.components.push(ComponentInstance {
                type_id: type_id.clone(),
                values,
            });
            Ok(AssetCommand::RemoveComponent {
                local_id: local_id.clone(),
                type_id: type_id.clone(),
            })
        }

        AssetCommand::RemoveComponent { local_id, type_id } => {
            let entity = find_entity_mut(doc, local_id)?;
            let pos = entity.components.iter().position(|c| c.type_id == *type_id);
            match pos {
                Some(p) => {
                    let removed = entity.components.remove(p);
                    Ok(AssetCommand::AddComponent {
                        local_id: local_id.clone(),
                        type_id: removed.type_id,
                        values: removed.values,
                    })
                }
                None => {
                    // No-op: inverse is self
                    Ok(AssetCommand::RemoveComponent {
                        local_id: local_id.clone(),
                        type_id: type_id.clone(),
                    })
                }
            }
        }

        AssetCommand::SetComponentValue {
            local_id,
            type_id,
            field_path,
            value,
        } => {
            let entity = find_entity_mut(doc, local_id)?;
            // TASK-506: ambiguous legacy duplicates reject typed
            // via the shared resolution instead of editing the
            // first copy; zero copies keep ComponentNotFound.
            let index = crate::command::unique_component_index(
                &StableId::new(local_id.as_str()),
                &entity.components,
                type_id,
            )
            .map_err(|e| cardinality_error(local_id, e))?
            .ok_or_else(|| AssetCommandError::ComponentNotFound(type_id.as_str().to_string()))?;
            let component = &mut entity.components[index];
            let old_value = set_field_path_vec(&mut component.values, field_path, value.clone())?;
            Ok(AssetCommand::SetComponentValue {
                local_id: local_id.clone(),
                type_id: type_id.clone(),
                field_path: field_path.clone(),
                value: old_value,
            })
        }

        AssetCommand::RegenerateAutoLayer {
            layer_id,
            old_cached,
            old_source_generation,
        } => {
            use crate::auto_layer::AutoLayer;
            use crate::auto_layer::regenerate as auto_regenerate;
            use rand::SeedableRng;

            // ── ALL immutable data collection (before any mutable borrow) ──────────────
            // Find AutoLayer index.
            let auto_idx = doc
                .layers
                .iter()
                .position(
                    |l| matches!(l, LevelLayer::Auto(al) if al.id.as_str() == layer_id.as_str()),
                )
                .ok_or_else(|| AssetCommandError::LayerNotFound(layer_id.0.clone()))?;

            let (source_layer_id, pre_cached, pre_source_gen) = match &doc.layers[auto_idx] {
                LevelLayer::Auto(al) => (
                    al.source_layer_id.clone(),
                    al.cached.clone(),
                    al.source_generation,
                ),
                _ => return Err(AssetCommandError::LayerNotFound(layer_id.0.clone())),
            };

            // Find source TileLayer and clone it so we can drop the borrow.
            let source_clone = {
                let source_idx = doc
                    .layers
                    .iter()
                    .position(|l| matches!(l, LevelLayer::Tile(tl) if tl.id.as_str() == source_layer_id.as_str()))
                    .ok_or_else(|| AssetCommandError::SourceLayerNotFound(source_layer_id.0.clone()))?;
                match &doc.layers[source_idx] {
                    LevelLayer::Tile(tl) => tl.clone(),
                    _ => {
                        return Err(AssetCommandError::SourceLayerNotFound(
                            source_layer_id.0.clone(),
                        ));
                    }
                }
            }; // <-- all immutable borrows end here

            // ── Mutable phase ──────────────────────────────────────────────────────────
            let al_mut = match &mut doc.layers[auto_idx] {
                LevelLayer::Auto(al) => al as &mut AutoLayer,
                _ => return Err(AssetCommandError::LayerNotFound(layer_id.0.clone())),
            };

            // Differentiate undo vs redo/forward by content equality
            // (TASK-769, AC3): the command carries the pre-apply cache in
            // `old_cached`. Applying a forward command when the current
            // cache still equals `old_cached` regenerates; applying an
            // undo/redo command whose `old_cached` differs from the
            // current cache restores `old_cached` verbatim. Comparing
            // content (not length) keeps undo exact when a rule change
            // swaps tiles on the same cells — the previous length
            // heuristic regenerated instead of restoring in that case.
            if *old_cached != al_mut.cached {
                // UNDO/REDO: restore saved values directly, do NOT regenerate
                al_mut.cached = old_cached.clone();
                al_mut.source_generation = *old_source_generation;
            } else {
                // FORWARD: regenerate from source. The seed is the shared
                // PREVIEW_RNG_SEED so the applied cells match `preview()`
                // (TASK-769, AC2); sorted cell traversal inside the engine
                // keeps the stream identical on every run.
                let mut rng = rand::rngs::StdRng::seed_from_u64(
                    crate::auto_layer::PREVIEW_RNG_SEED,
                );
                auto_regenerate(al_mut, &source_clone, &mut rng);
            }

            // Inverse captures the pre-apply state (to restore on undo).
            // Forward captures post-regen state (to restore on redo).
            Ok(AssetCommand::RegenerateAutoLayer {
                layer_id: layer_id.clone(),
                old_cached: pre_cached,
                old_source_generation: pre_source_gen,
            })
        }

        AssetCommand::PaintTile {
            layer_id,
            x,
            y,
            old_tile,
            tileset_id,
            local_index,
        } => {
            // HIGH-10: route tile paint through the command surface so undo/redo
            // captures the previous TileRef (if any) for restoration.
            let coord = TileCoord::new(*x, *y);
            let layer_id_str = layer_id.as_str().to_string();
            let tile_layer_id = LayerId::new(layer_id_str.clone());
            let layer = doc
                .layers
                .iter_mut()
                .find(|l| matches!(l, LevelLayer::Tile(tl) if tl.id == tile_layer_id))
                .ok_or_else(|| AssetCommandError::LayerNotFound(layer_id_str.clone()))?;
            let tl = match layer {
                LevelLayer::Tile(tl) => tl,
                _ => return Err(AssetCommandError::LayerNotFound(layer_id_str)),
            };
            let captured_old = tl.get_tile(&coord).cloned().or_else(|| old_tile.clone());
            let tile_ref = TileRef {
                tileset_id: tileset_id.clone(),
                local_index: *local_index,
            };
            tl.paint_tile(coord, tile_ref.clone());
            // TASK-115: the inverse must restore the pre-paint state
            // when undo applies it. Painting over an existing tile
            // therefore inverts to repainting that tile; only painting
            // an empty cell inverts to an erase. (The previous shape —
            // EraseTile carrying the old tile in `erased_tile` — erased
            // the new tile on undo and lost the overwritten one,
            // because EraseTile only uses `erased_tile` as a fallback
            // when the cell is already empty.)
            match captured_old {
                Some(old) => Ok(AssetCommand::PaintTile {
                    layer_id: layer_id.clone(),
                    x: *x,
                    y: *y,
                    old_tile: Some(tile_ref),
                    tileset_id: old.tileset_id,
                    local_index: old.local_index,
                }),
                None => Ok(AssetCommand::EraseTile {
                    layer_id: layer_id.clone(),
                    x: *x,
                    y: *y,
                    erased_tile: None,
                }),
            }
        }

        AssetCommand::EraseTile {
            layer_id,
            x,
            y,
            erased_tile,
        } => {
            // HIGH-10: route tile erase through the command surface.
            let coord = TileCoord::new(*x, *y);
            let layer_id_str = layer_id.as_str().to_string();
            let tile_layer_id = LayerId::new(layer_id_str.clone());
            let layer = doc
                .layers
                .iter_mut()
                .find(|l| matches!(l, LevelLayer::Tile(tl) if tl.id == tile_layer_id))
                .ok_or_else(|| AssetCommandError::LayerNotFound(layer_id_str.clone()))?;
            let tl = match layer {
                LevelLayer::Tile(tl) => tl,
                _ => return Err(AssetCommandError::LayerNotFound(layer_id_str)),
            };
            let captured = tl.erase_tile(&coord).or_else(|| erased_tile.clone());
            if captured.is_none() {
                return Err(AssetCommandError::TileNotFound {
                    layer_id: layer_id_str,
                    x: *x,
                    y: *y,
                });
            }
            let captured_tile = captured.unwrap();
            Ok(AssetCommand::PaintTile {
                layer_id: layer_id.clone(),
                x: *x,
                y: *y,
                old_tile: None,
                tileset_id: captured_tile.tileset_id,
                local_index: captured_tile.local_index,
            })
        }

        AssetCommand::AddAutoRule { layer_id, rule } => {
            // MED-8: route through command surface for undo/redo.
            let layer_id_str = layer_id.as_str().to_string();
            let auto_layer_id = LayerId::new(layer_id_str.clone());
            let layer = doc
                .layers
                .iter_mut()
                .find(|l| matches!(l, LevelLayer::Auto(al) if al.id == auto_layer_id))
                .ok_or_else(|| AssetCommandError::LayerNotFound(layer_id_str.clone()))?;
            let al = match layer {
                LevelLayer::Auto(al) => al,
                _ => return Err(AssetCommandError::LayerNotFound(layer_id_str)),
            };
            al.rules.push(rule.clone());
            // Inverse is RemoveAutoRule at the original index (= old length).
            Ok(AssetCommand::RemoveAutoRule {
                layer_id: layer_id.clone(),
                index: al.rules.len() - 1,
                removed_rule: Some(rule.clone()),
            })
        }

        AssetCommand::UpdateAutoRule {
            layer_id,
            index,
            old_rule,
            new_rule,
        } => {
            let layer_id_str = layer_id.as_str().to_string();
            let auto_layer_id = LayerId::new(layer_id_str.clone());
            let layer = doc
                .layers
                .iter_mut()
                .find(|l| matches!(l, LevelLayer::Auto(al) if al.id == auto_layer_id))
                .ok_or_else(|| AssetCommandError::LayerNotFound(layer_id_str.clone()))?;
            let al = match layer {
                LevelLayer::Auto(al) => al,
                _ => return Err(AssetCommandError::LayerNotFound(layer_id_str)),
            };
            if *index >= al.rules.len() {
                return Err(AssetCommandError::TileNotFound {
                    layer_id: layer_id_str,
                    x: -1,
                    y: *index as i32,
                });
            }
            let captured = old_rule.clone().unwrap_or_else(|| al.rules[*index].clone());
            al.rules[*index] = new_rule.clone();
            // TASK-769 (AC3): the inverse must restore the captured
            // pre-update rule when applied by undo, so its `new_rule` is
            // the captured rule and its `old_rule` is the rule just
            // written. The previous shape (`old: captured, new: new_rule`)
            // re-applied the new rule on undo — a no-op that never
            // restored the previous rule.
            Ok(AssetCommand::UpdateAutoRule {
                layer_id: layer_id.clone(),
                index: *index,
                old_rule: Some(new_rule.clone()),
                new_rule: captured,
            })
        }

        AssetCommand::RemoveAutoRule {
            layer_id,
            index,
            removed_rule,
        } => {
            let layer_id_str = layer_id.as_str().to_string();
            let auto_layer_id = LayerId::new(layer_id_str.clone());
            let layer = doc
                .layers
                .iter_mut()
                .find(|l| matches!(l, LevelLayer::Auto(al) if al.id == auto_layer_id))
                .ok_or_else(|| AssetCommandError::LayerNotFound(layer_id_str.clone()))?;
            let al = match layer {
                LevelLayer::Auto(al) => al,
                _ => return Err(AssetCommandError::LayerNotFound(layer_id_str)),
            };
            if *index >= al.rules.len() {
                return Err(AssetCommandError::TileNotFound {
                    layer_id: layer_id_str,
                    x: -1,
                    y: *index as i32,
                });
            }
            let captured = removed_rule
                .clone()
                .unwrap_or_else(|| al.rules[*index].clone());
            al.rules.remove(*index);
            Ok(AssetCommand::AddAutoRule {
                layer_id: layer_id.clone(),
                rule: captured,
            })
        }

        AssetCommand::CreateTileLayer { layer } => {
            // Layer ids share one namespace across every LevelLayer
            // variant (TASK-98 list): a tile layer cannot reuse an
            // id already taken by any layer kind.
            if doc.layers.iter().any(|l| match l {
                LevelLayer::SceneInstance(s) => s.id.as_str() == layer.id.as_str(),
                LevelLayer::Tile(t) => t.id.as_str() == layer.id.as_str(),
                LevelLayer::Auto(a) => a.id.as_str() == layer.id.as_str(),
                LevelLayer::IntGrid(i) => i.id.as_str() == layer.id.as_str(),
            }) {
                return Err(AssetCommandError::DuplicateLayerId(
                    layer.id.as_str().to_string(),
                ));
            }
            doc.layers.push(LevelLayer::Tile(layer.clone()));
            Ok(AssetCommand::RemoveTileLayer {
                layer_id: layer.id.clone(),
                removed: None,
            })
        }

        AssetCommand::RemoveTileLayer { layer_id, removed } => {
            let pos = doc
                .layers
                .iter()
                .position(
                    |l| matches!(l, LevelLayer::Tile(t) if t.id.as_str() == layer_id.as_str()),
                )
                .ok_or_else(|| AssetCommandError::LayerNotFound(layer_id.as_str().to_string()))?;
            let removed_layer = match doc.layers.remove(pos) {
                LevelLayer::Tile(t) => t,
                _ => {
                    return Err(AssetCommandError::LayerNotFound(
                        layer_id.as_str().to_string(),
                    ));
                }
            };
            let _ = removed;
            Ok(AssetCommand::CreateTileLayer {
                layer: removed_layer,
            })
        }

        AssetCommand::SetIntGridCell {
            layer_id,
            coord,
            old_value,
            value,
        } => {
            // IntGrid cells are stored on IntGridLayer directly; the apply
            // path delegates to `paint_cell` for the typed lookup.
            use crate::int_grid::{IntGridLayer, IntGridLayerId};
            let layer_id_str = layer_id.as_str().to_string();
            let target = IntGridLayerId::new(layer_id_str.clone());
            let layer = doc
                .layers
                .iter_mut()
                .find(|l| matches!(l, LevelLayer::IntGrid(il) if il.id == target))
                .ok_or_else(|| AssetCommandError::LayerNotFound(layer_id_str.clone()))?;
            let il = match layer {
                LevelLayer::IntGrid(il) => il as &mut IntGridLayer,
                _ => return Err(AssetCommandError::LayerNotFound(layer_id_str)),
            };
            let prior = old_value
                .clone()
                .or_else(|| il.get_cell(coord.x, coord.y).map(|c| c.value));
            il.paint_cell(coord.x, coord.y, *value, None);
            Ok(AssetCommand::SetIntGridCell {
                layer_id: layer_id.clone(),
                coord: coord.clone(),
                old_value: prior,
                value: *value,
            })
        }

        AssetCommand::Batch { label: _, commands } => {
            // CRIT-2: snapshot the doc before the batch. On any command
            // failure, restore the snapshot in O(1) instead of applying
            // inverses in sequence. See processor.rs for rationale.
            let snapshot = doc.clone();
            let mut inverses: Vec<AssetCommand> = Vec::new();
            for (i, c) in commands.iter().enumerate() {
                match apply(doc, c) {
                    Ok(inv) => inverses.push(inv),
                    Err(e) => {
                        *doc = snapshot;
                        return Err(AssetCommandError::BatchFailed {
                            index: i,
                            source: Box::new(e),
                        });
                    }
                }
            }
            inverses.reverse();
            Ok(AssetCommand::Batch {
                label: "inverse".to_string(),
                commands: inverses,
            })
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// AssetProcessorApply — AssetApplyCommandFn impl
// ─────────────────────────────────────────────────────────────────────────

/// Production `AssetApplyCommandFn` callback for `AssetOperationLog::undo` / `redo`.
///
/// Delegates to the [`apply`] function in this module so the log type and
/// its application logic share one source of truth (TASK-23). Callers that
/// apply commands directly (e.g. `editor_bevy::transaction_bridge`) use
/// `apply` itself; both paths agree because they are the same function.
pub struct AssetProcessorApply;

impl AssetApplyCommandFn for AssetProcessorApply {
    fn apply(
        &self,
        doc: &mut SceneAssetDocument,
        cmd: &AssetCommand,
    ) -> Result<AssetCommand, AssetCommandError> {
        apply(doc, cmd)
    }
}

/// Counts of override statuses reported by the resync workflow.
///
/// H2.4: moved from `editor-bevy::scene_instance_overrides` so that
/// `AssetSessionState` (in `editor_model`) can hold
/// `Vec<(StableId, ResyncReport)>` without a back-reference to the Bevy
/// crate. Mirrors the H2.3 migration pattern for the asset operation log.
#[allow(missing_docs)]
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResyncReport {
    /// Number of overrides currently in active (consistent) state.
    pub active: usize,
    /// Number of overrides whose target asset entity is missing.
    pub orphaned: usize,
    /// Number of overrides whose target field path no longer resolves.
    pub stale: usize,
    /// Number of overrides in conflict with the current asset value.
    pub conflict: usize,
    /// Number of overrides that were rebound to a new asset field this cycle.
    pub rebound: usize,
}

// ─────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene_asset::SceneAssetMetadata;
    use crate::scene_asset::SceneAssetRole;

    /// Minimal apply callback that handles AddEntity / RemoveEntity /
    /// RenameEntity / AddComponent / RemoveComponent / SetComponentValue.
    /// Mirrors the production `AssetProcessorApply` shape closely enough for
    /// undo/redo tests; production logic that depends on Bevy sub-systems
    /// (auto-layer regeneration, etc.) is not exercised here.
    struct TestAssetApply;

    impl AssetApplyCommandFn for TestAssetApply {
        fn apply(
            &self,
            doc: &mut SceneAssetDocument,
            cmd: &AssetCommand,
        ) -> Result<AssetCommand, AssetCommandError> {
            match cmd {
                AssetCommand::AddEntity {
                    local_id,
                    name,
                    local_path,
                    components,
                } => {
                    let id = SceneAssetLocalId(local_id.clone());
                    if doc.entities.iter().any(|e| e.local_id == id) {
                        return Err(AssetCommandError::DuplicateLocalId(local_id.clone()));
                    }
                    doc.entities.push(SceneAssetEntity {
                        local_id: id,
                        local_path: local_path.clone(),
                        name: name.clone(),
                        components: components.clone(),
                        extension_data: BTreeMap::new(),
                    });
                    Ok(AssetCommand::RemoveEntity {
                        local_id: local_id.clone(),
                    })
                }
                AssetCommand::RemoveEntity { local_id } => {
                    let id = SceneAssetLocalId(local_id.clone());
                    let idx = doc
                        .entities
                        .iter()
                        .position(|e| e.local_id == id)
                        .ok_or_else(|| AssetCommandError::EntityNotFound(local_id.clone()))?;
                    let removed = doc.entities.remove(idx);
                    Ok(AssetCommand::AddEntity {
                        local_id: removed.local_id.0.clone(),
                        name: removed.name.clone(),
                        local_path: removed.local_path.clone(),
                        components: removed.components.clone(),
                    })
                }
                AssetCommand::RenameEntity {
                    local_id, new_name, ..
                } => {
                    let id = SceneAssetLocalId(local_id.clone());
                    let entity = doc
                        .entities
                        .iter_mut()
                        .find(|e| e.local_id == id)
                        .ok_or_else(|| AssetCommandError::EntityNotFound(local_id.clone()))?;
                    let old_name = entity.name.clone();
                    let original = old_name.clone();
                    entity.name = new_name.clone();
                    Ok(AssetCommand::RenameEntity {
                        local_id: local_id.clone(),
                        old_name: Some(old_name),
                        new_name: original,
                    })
                }
                AssetCommand::AddComponent {
                    local_id,
                    type_id,
                    values,
                } => {
                    let id = SceneAssetLocalId(local_id.clone());
                    let entity = doc
                        .entities
                        .iter_mut()
                        .find(|e| e.local_id == id)
                        .ok_or_else(|| AssetCommandError::EntityNotFound(local_id.clone()))?;
                    entity.components.push(ComponentInstance {
                        type_id: type_id.clone(),
                        values: values.clone(),
                    });
                    Ok(AssetCommand::RemoveComponent {
                        local_id: local_id.clone(),
                        type_id: type_id.clone(),
                    })
                }
                AssetCommand::RemoveComponent { local_id, type_id } => {
                    let id = SceneAssetLocalId(local_id.clone());
                    let entity = doc
                        .entities
                        .iter_mut()
                        .find(|e| e.local_id == id)
                        .ok_or_else(|| AssetCommandError::EntityNotFound(local_id.clone()))?;
                    let idx = entity
                        .components
                        .iter()
                        .position(|c| c.type_id == *type_id)
                        .ok_or_else(|| {
                            AssetCommandError::ComponentNotFound(type_id.as_str().to_string())
                        })?;
                    let captured = entity.components.remove(idx);
                    Ok(AssetCommand::AddComponent {
                        local_id: local_id.clone(),
                        type_id: type_id.clone(),
                        values: captured.values,
                    })
                }
                AssetCommand::SetComponentValue {
                    local_id,
                    type_id,
                    field_path,
                    value,
                } => {
                    let id = SceneAssetLocalId(local_id.clone());
                    let entity = doc
                        .entities
                        .iter_mut()
                        .find(|e| e.local_id == id)
                        .ok_or_else(|| AssetCommandError::EntityNotFound(local_id.clone()))?;
                    let component = entity
                        .components
                        .iter_mut()
                        .find(|c| c.type_id == *type_id)
                        .ok_or_else(|| {
                            AssetCommandError::ComponentNotFound(type_id.as_str().to_string())
                        })?;
                    let prior =
                        stub_set_field_path_vec(&mut component.values, field_path, value.clone());
                    Ok(AssetCommand::SetComponentValue {
                        local_id: local_id.clone(),
                        type_id: type_id.clone(),
                        field_path: field_path.clone(),
                        value: prior,
                    })
                }
                _ => Ok(AssetCommand::Batch {
                    label: "noop".to_string(),
                    commands: vec![],
                }),
            }
        }
    }

    /// Dotted-path setter used by the test stub. Unlike the production
    /// `super::set_field_path_vec` (TASK-23), this stub creates missing
    /// path segments and never errors.
    fn stub_set_field_path_vec(
        root: &mut serde_json::Value,
        path: &[String],
        new: serde_json::Value,
    ) -> serde_json::Value {
        let mut cur = root;
        for seg in path.iter().take(path.len().saturating_sub(1)) {
            match cur {
                serde_json::Value::Object(map) => {
                    let entry = map.entry(seg.clone()).or_insert(serde_json::Value::Null);
                    cur = entry;
                }
                _ => return new,
            }
        }
        if let Some(last) = path.last() {
            if let serde_json::Value::Object(map) = cur {
                let old = map.get(last).cloned().unwrap_or(serde_json::Value::Null);
                map.insert(last.clone(), new.clone());
                return old;
            }
        }
        new
    }

    fn empty_doc() -> SceneAssetDocument {
        SceneAssetDocument {
            layers: vec![],
            asset_id: "id_test".to_string(),
            logical_path: "test/asset".to_string(),
            role: SceneAssetRole::Actor,
            version: 1,
            entities: vec![],
            relationships: vec![],
            exposed_properties: vec![],
            metadata: SceneAssetMetadata::default(),
            extension_data: BTreeMap::new(),
        }
    }

    fn entity(local_id: &str, name: &str, components: Vec<ComponentInstance>) -> SceneAssetEntity {
        SceneAssetEntity {
            local_id: SceneAssetLocalId(local_id.to_string()),
            local_path: format!("./{}", local_id),
            name: name.to_string(),
            components,
            extension_data: BTreeMap::new(),
        }
    }

    #[test]
    fn add_entity_applies_and_inverts_via_log() {
        let mut doc = empty_doc();
        let cmd = AssetCommand::AddEntity {
            local_id: "a1".to_string(),
            name: "A".to_string(),
            local_path: "./a1".to_string(),
            components: vec![],
        };
        let mut log = AssetOperationLog::new();
        let inverse = TestAssetApply.apply(&mut doc, &cmd).unwrap();
        assert_eq!(doc.entities.len(), 1);
        log.record(&cmd, inverse);
        log.undo(&mut doc, &TestAssetApply).unwrap();
        assert_eq!(doc.entities.len(), 0);
        log.redo(&mut doc, &TestAssetApply).unwrap();
        assert_eq!(doc.entities.len(), 1);
    }

    #[test]
    fn rename_entity_round_trip() {
        let mut doc = empty_doc();
        doc.entities.push(entity("a1", "Original", vec![]));
        let cmd = AssetCommand::RenameEntity {
            local_id: "a1".to_string(),
            old_name: None,
            new_name: "Renamed".to_string(),
        };
        let mut log = AssetOperationLog::new();
        let inverse = TestAssetApply.apply(&mut doc, &cmd).unwrap();
        assert_eq!(doc.entities[0].name, "Renamed");
        log.record(&cmd, inverse);
        log.undo(&mut doc, &TestAssetApply).unwrap();
        assert_eq!(doc.entities[0].name, "Original");
    }

    #[test]
    fn cannot_undo_when_empty() {
        let mut doc = empty_doc();
        let mut log = AssetOperationLog::new();
        let err = log.undo(&mut doc, &TestAssetApply).unwrap_err();
        assert!(matches!(err, AssetCommandError::JsonError(_)));
    }

    #[test]
    fn max_size_evicts_oldest() {
        let mut log = AssetOperationLog::with_max_size(2);
        let cmd = AssetCommand::Batch {
            label: "noop".to_string(),
            commands: vec![],
        };
        log.record(&cmd, cmd.clone());
        log.record(&cmd, cmd.clone());
        log.record(&cmd, cmd.clone());
        assert_eq!(log.get_log_size(), 2);
        assert_eq!(log.get_cursor(), 1);
    }

    // ── Constructors (TASK-433) ─────────────────────────────────────────────

    #[test]
    fn default_log_conserves_like_new() {
        // Before TASK-433, derived Default delegated to the core's
        // zero budgets: a default() log evicted every entry. Default
        // must now equal new() — canonical count and byte budgets.
        let mut log = AssetOperationLog::default();
        assert_eq!(log.max_entries(), AssetOperationLog::DEFAULT_MAX_LOG_SIZE);
        assert_eq!(log.max_bytes(), crate::limits::MAX_HISTORY_BYTES);
        assert_eq!(log, AssetOperationLog::new());

        let cmd = AssetCommand::Batch {
            label: "noop".to_string(),
            commands: vec![],
        };
        log.record(&cmd, cmd.clone());
        assert_eq!(log.get_log_size(), 1);
        assert!(log.can_undo());
        assert_eq!(log.get_cursor(), 0);
    }

    #[test]
    fn disabled_log_retains_nothing() {
        // Explicit opt-out: recording evicts immediately; the spelled-
        // out zero budgets behave identically.
        for mut log in [
            AssetOperationLog::disabled(),
            AssetOperationLog::with_limits(0, 0),
            AssetOperationLog::with_max_size(0),
        ] {
            assert_eq!(log.max_entries(), 0);
            let cmd = AssetCommand::Batch {
                label: "noop".to_string(),
                commands: vec![],
            };
            log.record(&cmd, cmd.clone());
            assert_eq!(log.get_log_size(), 0);
            assert!(!log.can_undo());
            assert_eq!(log.get_cursor(), -1);
        }
    }

    #[test]
    fn byte_budget_evicts_oldest_and_keeps_newest() {
        // TASK-344: byte budget binds under a generous count cap, via
        // the shared core's front eviction (not Vec::remove(0)).
        let mut log = AssetOperationLog::with_limits(1000, 1024);
        for i in 0..4 {
            let fwd = AssetCommand::RenameEntity {
                local_id: format!("e{}", i),
                old_name: None,
                new_name: "x".repeat(200),
            };
            let inv = AssetCommand::RenameEntity {
                local_id: format!("e{}", i),
                old_name: Some("x".repeat(200)),
                new_name: "short".to_string(),
            };
            log.record(&fwd, inv);
        }
        assert!(
            log.get_log_size() < 4,
            "byte budget must evict, size={}",
            log.get_log_size()
        );
        assert!(log.get_log_size() >= 1);
        assert!(
            log.estimated_bytes() <= 1024,
            "bytes={}",
            log.estimated_bytes()
        );
        assert_eq!(log.max_bytes(), 1024);
        match &log.get_log()[0].forward {
            AssetCommand::RenameEntity { local_id, .. } => assert_ne!(local_id, "e0"),
            other => panic!("expected RenameEntity, got {:?}", other),
        }
        let last = log.get_log().len() - 1;
        match &log.get_log()[last].forward {
            AssetCommand::RenameEntity { local_id, .. } => assert_eq!(local_id, "e3"),
            other => panic!("expected RenameEntity, got {:?}", other),
        }
        assert!(log.can_undo());
        assert_eq!(log.get_log().iter().count(), log.get_log_size());
    }

    // ── TASK-432: safe history transitions (common suite) ───────────────────
    //
    // Success moves the cursor; a failed apply must leave the cursor
    // untouched (and the entry redoable/undoable) while preserving the
    // public error. Pre-TASK-432 asset `redo` incremented the cursor
    // before applying, so a failed redo left the log claiming an entry
    // was applied when it was not.

    #[test]
    fn task432_failed_redo_preserves_cursor_error_and_redoability() {
        let mut doc = empty_doc();
        let cmd = add_entity_cmd("a1", "A");
        let inverse = TestAssetApply.apply(&mut doc, &cmd).unwrap();
        let mut log = AssetOperationLog::new();
        log.record(&cmd, inverse);
        log.undo(&mut doc, &TestAssetApply).unwrap();
        assert_eq!(log.get_cursor(), -1);
        // External divergence: a1 exists again outside the log.
        TestAssetApply.apply(&mut doc, &cmd).unwrap();
        let err = log.redo(&mut doc, &TestAssetApply).unwrap_err();
        assert!(
            matches!(err, AssetCommandError::DuplicateLocalId(ref id) if id == "a1"),
            "got {err:?}"
        );
        assert_eq!(
            log.get_cursor(),
            -1,
            "failed redo must not advance the cursor"
        );
        assert!(log.can_redo(), "entry stays redoable after a failed redo");
        assert_eq!(
            doc.entities.len(),
            1,
            "failed apply left the document unchanged"
        );
        // Clearing the divergence makes the same redo succeed.
        TestAssetApply
            .apply(
                &mut doc,
                &AssetCommand::RemoveEntity {
                    local_id: "a1".to_string(),
                },
            )
            .unwrap();
        log.redo(&mut doc, &TestAssetApply).unwrap();
        assert_eq!(log.get_cursor(), 0);
        assert_eq!(doc.entities.len(), 1);
    }

    #[test]
    fn task432_failed_undo_preserves_cursor_and_error() {
        let mut doc = empty_doc();
        let cmd = add_entity_cmd("a1", "A");
        let inverse = TestAssetApply.apply(&mut doc, &cmd).unwrap();
        let mut log = AssetOperationLog::new();
        log.record(&cmd, inverse);
        // External divergence: the entity the inverse would remove is gone.
        TestAssetApply
            .apply(
                &mut doc,
                &AssetCommand::RemoveEntity {
                    local_id: "a1".to_string(),
                },
            )
            .unwrap();
        let err = log.undo(&mut doc, &TestAssetApply).unwrap_err();
        assert!(
            matches!(err, AssetCommandError::EntityNotFound(ref id) if id == "a1"),
            "got {err:?}"
        );
        assert_eq!(log.get_cursor(), 0, "failed undo must not move the cursor");
        assert!(log.can_undo());
        assert!(doc.entities.is_empty());
    }

    #[test]
    fn task432_empty_and_at_end_errors_preserve_cursor() {
        let mut doc = empty_doc();
        let mut log = AssetOperationLog::new();
        let err = log.undo(&mut doc, &TestAssetApply).unwrap_err();
        assert!(
            matches!(err, AssetCommandError::JsonError(ref m) if m == "Nothing to undo"),
            "got {err:?}"
        );
        assert_eq!(log.get_cursor(), -1);
        let err = log.redo(&mut doc, &TestAssetApply).unwrap_err();
        assert!(
            matches!(err, AssetCommandError::JsonError(ref m) if m == "Nothing to redo"),
            "got {err:?}"
        );
        assert_eq!(log.get_cursor(), -1);
        let cmd = add_entity_cmd("a1", "A");
        let inverse = TestAssetApply.apply(&mut doc, &cmd).unwrap();
        log.record(&cmd, inverse);
        let err = log.redo(&mut doc, &TestAssetApply).unwrap_err();
        assert!(
            matches!(err, AssetCommandError::JsonError(ref m) if m == "Nothing to redo"),
            "got {err:?}"
        );
        assert_eq!(log.get_cursor(), 0);
    }

    #[test]
    fn task432_record_after_undo_truncates_redo_branch() {
        let mut doc = empty_doc();
        let mut log = AssetOperationLog::new();
        for id in ["a1", "a2"] {
            let cmd = add_entity_cmd(id, id);
            let inverse = TestAssetApply.apply(&mut doc, &cmd).unwrap();
            log.record(&cmd, inverse);
        }
        log.undo(&mut doc, &TestAssetApply).unwrap(); // removes a2, cursor 0
        assert!(log.can_redo());
        let cmd = add_entity_cmd("a3", "A3");
        let inverse = TestAssetApply.apply(&mut doc, &cmd).unwrap();
        log.record(&cmd, inverse);
        assert_eq!(log.get_log_size(), 2);
        assert_eq!(log.get_cursor(), 1);
        assert!(!log.can_redo());
        assert!(log.redo(&mut doc, &TestAssetApply).is_err());
        assert_eq!(
            log.get_cursor(),
            1,
            "redo at end after truncation keeps cursor"
        );
        match &log.get_log()[1].forward {
            AssetCommand::AddEntity { local_id, .. } => assert_eq!(local_id, "a3"),
            other => panic!("expected AddEntity, got {other:?}"),
        }
    }

    #[test]
    fn task432_production_applier_batch_failure_restores_document() {
        // Applier atomicity (separate from cursor safety): the
        // production batch snapshots the document and restores it on
        // failure, so a partially applied batch leaves no trace.
        let mut doc = empty_doc();
        doc.entities.push(entity("keep", "Keep", vec![]));
        let before = doc.clone();
        let batch = AssetCommand::Batch {
            label: "partial".to_string(),
            commands: vec![
                add_entity_cmd("b1", "B1"),
                AssetCommand::RenameEntity {
                    local_id: "missing".to_string(),
                    old_name: None,
                    new_name: "X".to_string(),
                },
            ],
        };
        let err = apply(&mut doc, &batch).unwrap_err();
        assert!(
            matches!(err, AssetCommandError::BatchFailed { index: 1, .. }),
            "got {err:?}"
        );
        assert_eq!(doc, before);
    }

    #[test]
    fn task432_production_applier_single_failure_leaves_document_unchanged() {
        let mut doc = empty_doc();
        doc.entities.push(entity("keep", "Keep", vec![]));
        let before = doc.clone();
        let err = apply(
            &mut doc,
            &AssetCommand::RenameEntity {
                local_id: "missing".to_string(),
                old_name: None,
                new_name: "X".to_string(),
            },
        )
        .unwrap_err();
        assert!(
            matches!(err, AssetCommandError::EntityNotFound(ref id) if id == "missing"),
            "got {err:?}"
        );
        assert_eq!(doc, before);
    }

    // ── TASK-23: production `apply` tests (no Bevy linkage) ─────────────────
    //
    // These exercise the moved production logic (`apply` /
    // `AssetProcessorApply`) directly in `editor-model`, covering every
    // command variant's mutation and mechanical inverse.

    fn tile_doc() -> SceneAssetDocument {
        use crate::tile_layer::TileLayer;
        use crate::tileset::TilesetId;
        let mut doc = empty_doc();
        doc.layers.push(LevelLayer::Tile(TileLayer::new(
            LayerId::new("tiles"),
            "Tiles".to_string(),
            TilesetId::new("ts1"),
        )));
        doc
    }

    fn auto_doc() -> SceneAssetDocument {
        use crate::auto_layer::AutoLayer;
        use crate::tile_layer::TileLayer;
        use crate::tileset::TilesetId;
        let mut doc = empty_doc();
        doc.layers.push(LevelLayer::Tile(TileLayer::new(
            LayerId::new("src"),
            "Source".to_string(),
            TilesetId::new("ts1"),
        )));
        doc.layers.push(LevelLayer::Auto(AutoLayer {
            id: LayerId::new("auto"),
            name: "Auto".to_string(),
            order: 1,
            source_layer_id: LayerId::new("src"),
            tileset_id: TilesetId::new("ts1"),
            rules: vec![],
            cached: TileGrid::default(),
            source_generation: 0,
        }));
        doc
    }

    fn sample_rule() -> AutoRule {
        use crate::auto_layer::PatternCell;
        AutoRule {
            pattern: [[PatternCell::Any; 3]; 3],
            output: vec![TileRef {
                tileset_id: "ts1".to_string(),
                local_index: 7,
            }],
            chance: None,
        }
    }

    fn int_grid_doc() -> SceneAssetDocument {
        use crate::int_grid::{IntGridLayer, IntGridLayerId};
        let mut doc = empty_doc();
        doc.layers.push(LevelLayer::IntGrid(IntGridLayer::new(
            IntGridLayerId::new("ig1".to_string()),
            "Collision".to_string(),
        )));
        doc
    }

    fn tile_at(doc: &SceneAssetDocument, layer: &str, x: i32, y: i32) -> Option<TileRef> {
        let coord = TileCoord::new(x, y);
        for l in &doc.layers {
            if let LevelLayer::Tile(tl) = l {
                if tl.id.as_str() == layer {
                    return tl.get_tile(&coord).cloned();
                }
            }
        }
        None
    }

    fn auto_rules_len(doc: &SceneAssetDocument, layer: &str) -> usize {
        for l in &doc.layers {
            if let LevelLayer::Auto(al) = l {
                if al.id.as_str() == layer {
                    return al.rules.len();
                }
            }
        }
        panic!("auto layer {layer} not found");
    }

    fn add_entity_cmd(id: &str, name: &str) -> AssetCommand {
        AssetCommand::AddEntity {
            local_id: id.to_string(),
            name: name.to_string(),
            local_path: format!("./{id}"),
            components: vec![],
        }
    }

    #[test]
    fn prod_apply_add_entity_inverse_removes() {
        let mut doc = empty_doc();
        let inv = apply(&mut doc, &add_entity_cmd("e1", "Hero")).unwrap();
        assert_eq!(
            inv,
            AssetCommand::RemoveEntity {
                local_id: "e1".to_string()
            }
        );
        assert_eq!(doc.entities.len(), 1);
        let _back = apply(&mut doc, &inv).unwrap();
        assert!(doc.entities.is_empty());
    }

    #[test]
    fn prod_apply_remove_entity_inverse_restores_fields() {
        let mut doc = empty_doc();
        let comp = ComponentInstance {
            type_id: crate::schema::ComponentTypeId::new("health"),
            values: serde_json::json!({"hp": 10}),
        };
        doc.entities.push(entity("e1", "Hero", vec![comp.clone()]));
        let inv = apply(
            &mut doc,
            &AssetCommand::RemoveEntity {
                local_id: "e1".to_string(),
            },
        )
        .unwrap();
        assert!(doc.entities.is_empty());
        match &inv {
            AssetCommand::AddEntity {
                local_id,
                name,
                components,
                ..
            } => {
                assert_eq!(local_id, "e1");
                assert_eq!(name, "Hero");
                assert_eq!(components, &vec![comp]);
            }
            other => panic!("expected AddEntity inverse, got {other:?}"),
        }
        apply(&mut doc, &inv).unwrap();
        assert_eq!(doc.entities.len(), 1);
        assert_eq!(doc.entities[0].name, "Hero");
    }

    #[test]
    fn prod_apply_rename_inverse_captures_actual_old_name() {
        let mut doc = empty_doc();
        doc.entities.push(entity("e1", "Original", vec![]));
        let inv = apply(
            &mut doc,
            &AssetCommand::RenameEntity {
                local_id: "e1".to_string(),
                old_name: None,
                new_name: "Renamed".to_string(),
            },
        )
        .unwrap();
        assert_eq!(doc.entities[0].name, "Renamed");
        assert_eq!(
            inv,
            AssetCommand::RenameEntity {
                local_id: "e1".to_string(),
                old_name: Some("Original".to_string()),
                new_name: "Original".to_string(),
            }
        );
        apply(&mut doc, &inv).unwrap();
        assert_eq!(doc.entities[0].name, "Original");
    }

    #[test]
    fn prod_apply_component_add_remove_inverses_capture_values() {
        let mut doc = empty_doc();
        doc.entities.push(entity("e1", "Hero", vec![]));
        let inv = apply(
            &mut doc,
            &AssetCommand::AddComponent {
                local_id: "e1".to_string(),
                type_id: crate::schema::ComponentTypeId::new("health"),
                values: serde_json::json!({"hp": 3}),
            },
        )
        .unwrap();
        assert_eq!(
            inv,
            AssetCommand::RemoveComponent {
                local_id: "e1".to_string(),
                type_id: crate::schema::ComponentTypeId::new("health"),
            }
        );
        let inv2 = apply(&mut doc, &inv).unwrap();
        assert!(doc.entities[0].components.is_empty());
        assert_eq!(
            inv2,
            AssetCommand::AddComponent {
                local_id: "e1".to_string(),
                type_id: crate::schema::ComponentTypeId::new("health"),
                values: serde_json::json!({"hp": 3}),
            }
        );
    }

    #[test]
    fn prod_apply_remove_missing_component_is_noop_inverse() {
        let mut doc = empty_doc();
        doc.entities.push(entity("e1", "Hero", vec![]));
        let inv = apply(
            &mut doc,
            &AssetCommand::RemoveComponent {
                local_id: "e1".to_string(),
                type_id: crate::schema::ComponentTypeId::new("absent"),
            },
        )
        .unwrap();
        assert_eq!(
            inv,
            AssetCommand::RemoveComponent {
                local_id: "e1".to_string(),
                type_id: crate::schema::ComponentTypeId::new("absent"),
            }
        );
    }

    #[test]
    fn prod_apply_set_component_value_nested_inverse() {
        let mut doc = empty_doc();
        doc.entities.push(entity(
            "e1",
            "Hero",
            vec![ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("transform"),
                values: serde_json::json!({"translation": {"x": 0, "y": 0}}),
            }],
        ));
        let inv = apply(
            &mut doc,
            &AssetCommand::SetComponentValue {
                local_id: "e1".to_string(),
                type_id: crate::schema::ComponentTypeId::new("transform"),
                field_path: vec!["translation".to_string(), "x".to_string()],
                value: serde_json::json!(9),
            },
        )
        .unwrap();
        assert_eq!(
            doc.entities[0].components[0].values,
            serde_json::json!({"translation": {"x": 9, "y": 0}})
        );
        assert_eq!(
            inv,
            AssetCommand::SetComponentValue {
                local_id: "e1".to_string(),
                type_id: crate::schema::ComponentTypeId::new("transform"),
                field_path: vec!["translation".to_string(), "x".to_string()],
                value: serde_json::json!(0),
            }
        );
        apply(&mut doc, &inv).unwrap();
        assert_eq!(
            doc.entities[0].components[0].values,
            serde_json::json!({"translation": {"x": 0, "y": 0}})
        );
    }

    #[test]
    fn prod_set_field_path_vec_direct() {
        let mut v = serde_json::json!({"a": {"b": 1}});
        let old = set_field_path_vec(
            &mut v,
            &["a".to_string(), "b".to_string()],
            serde_json::json!(2),
        )
        .unwrap();
        assert_eq!(old, serde_json::json!(1));
        assert_eq!(v, serde_json::json!({"a": {"b": 2}}));
        assert!(matches!(
            set_field_path_vec(&mut v, &[], serde_json::json!(0)),
            Err(AssetCommandError::FieldNotFound(_))
        ));
        assert!(matches!(
            set_field_path_vec(
                &mut v,
                &["a".to_string(), "missing".to_string()],
                serde_json::json!(0)
            ),
            Err(AssetCommandError::FieldNotFound(_))
        ));
    }

    #[test]
    fn prod_set_field_path_vec_task434_navigation_failures_do_not_create() {
        // TASK-434: empty path, missing intermediate, missing leaf,
        // non-object traversal and non-object leaf parent all keep the
        // historical `FieldNotFound(<whole path>)` shape and leave the
        // value untouched (no absent field is ever created).
        let mut v = serde_json::json!({"a": {"b": 1}, "n": 7});
        let before = v.clone();

        let empty: Vec<String> = Vec::new();
        assert!(matches!(
            set_field_path_vec(&mut v, &empty, serde_json::json!(0)),
            Err(AssetCommandError::FieldNotFound(ref p)) if p.is_empty()
        ));

        let missing_mid = vec!["x".to_string(), "b".to_string()];
        assert!(matches!(
            set_field_path_vec(&mut v, &missing_mid, serde_json::json!(0)),
            Err(AssetCommandError::FieldNotFound(ref p)) if *p == missing_mid
        ));

        let missing_leaf = vec!["a".to_string(), "missing".to_string()];
        assert!(matches!(
            set_field_path_vec(&mut v, &missing_leaf, serde_json::json!(0)),
            Err(AssetCommandError::FieldNotFound(ref p)) if *p == missing_leaf
        ));

        // "n" is a number: traversing into it (intermediate) and using
        // it as the leaf's parent (root itself is fine, "n" is not an
        // object) are both FieldNotFound on the asset surface.
        let through_non_object = vec!["n".to_string(), "b".to_string()];
        assert!(matches!(
            set_field_path_vec(&mut v, &through_non_object, serde_json::json!(0)),
            Err(AssetCommandError::FieldNotFound(ref p)) if *p == through_non_object
        ));

        let mut scalar = serde_json::json!(7);
        let root_non_object = vec!["a".to_string()];
        assert!(matches!(
            set_field_path_vec(&mut scalar, &root_non_object, serde_json::json!(0)),
            Err(AssetCommandError::FieldNotFound(ref p)) if *p == root_non_object
        ));
        assert_eq!(scalar, serde_json::json!(7));

        assert_eq!(v, before, "failed navigation must not create fields");
    }

    #[test]
    fn prod_set_field_path_vec_task434_returned_old_value_is_the_inverse() {
        let mut v = serde_json::json!({"a": {"b": {"c": 1}}});
        let original = v.clone();
        let path = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        let old = set_field_path_vec(&mut v, &path, serde_json::json!(42)).unwrap();
        assert_eq!(old, serde_json::json!(1));
        // Re-applying the returned old value (the inverse payload)
        // restores the document exactly.
        let restored_old = set_field_path_vec(&mut v, &path, old).unwrap();
        assert_eq!(restored_old, serde_json::json!(42));
        assert_eq!(v, original);
    }

    #[test]
    fn prod_apply_errors_leave_doc_unchanged() {
        let mut doc = empty_doc();
        doc.entities.push(entity("e1", "Hero", vec![]));
        let before = doc.clone();

        let dup = apply(&mut doc, &add_entity_cmd("e1", "Copy"));
        assert!(matches!(dup, Err(AssetCommandError::DuplicateLocalId(_))));

        let missing = apply(
            &mut doc,
            &AssetCommand::RenameEntity {
                local_id: "ghost".to_string(),
                old_name: None,
                new_name: "X".to_string(),
            },
        );
        assert!(matches!(missing, Err(AssetCommandError::EntityNotFound(_))));

        let no_comp = apply(
            &mut doc,
            &AssetCommand::SetComponentValue {
                local_id: "e1".to_string(),
                type_id: crate::schema::ComponentTypeId::new("absent"),
                field_path: vec!["x".to_string()],
                value: serde_json::json!(1),
            },
        );
        assert!(matches!(
            no_comp,
            Err(AssetCommandError::ComponentNotFound(_))
        ));

        assert_eq!(doc, before);
    }

    #[test]
    fn prod_apply_paint_tile_inverse_restores_previous_tile_on_overwrite() {
        let mut doc = tile_doc();
        let paint = AssetCommand::PaintTile {
            layer_id: LayerId::new("tiles"),
            x: 1,
            y: 2,
            old_tile: None,
            tileset_id: "ts1".to_string(),
            local_index: 4,
        };
        let inv = apply(&mut doc, &paint).unwrap();
        assert_eq!(
            tile_at(&doc, "tiles", 1, 2),
            Some(TileRef {
                tileset_id: "ts1".to_string(),
                local_index: 4,
            })
        );
        assert_eq!(
            inv,
            AssetCommand::EraseTile {
                layer_id: LayerId::new("tiles"),
                x: 1,
                y: 2,
                erased_tile: None,
            }
        );
        // Painting over an existing tile inverts to repainting the
        // previous ref (TASK-115): applying the inverse must restore
        // local_index 4, not erase the cell.
        let inv2 = apply(
            &mut doc,
            &AssetCommand::PaintTile {
                layer_id: LayerId::new("tiles"),
                x: 1,
                y: 2,
                old_tile: None,
                tileset_id: "ts1".to_string(),
                local_index: 9,
            },
        )
        .unwrap();
        assert_eq!(
            inv2,
            AssetCommand::PaintTile {
                layer_id: LayerId::new("tiles"),
                x: 1,
                y: 2,
                old_tile: Some(TileRef {
                    tileset_id: "ts1".to_string(),
                    local_index: 9,
                }),
                tileset_id: "ts1".to_string(),
                local_index: 4,
            }
        );
        let back = apply(&mut doc, &inv2).unwrap();
        assert_eq!(
            tile_at(&doc, "tiles", 1, 2),
            Some(TileRef {
                tileset_id: "ts1".to_string(),
                local_index: 4,
            })
        );
        assert_eq!(
            back,
            AssetCommand::PaintTile {
                layer_id: LayerId::new("tiles"),
                x: 1,
                y: 2,
                old_tile: Some(TileRef {
                    tileset_id: "ts1".to_string(),
                    local_index: 4,
                }),
                tileset_id: "ts1".to_string(),
                local_index: 9,
            }
        );
    }

    #[test]
    fn prod_apply_create_tile_layer_then_paint_and_remove_roundtrip() {
        use crate::tileset::TilesetId;
        let mut doc = empty_doc();
        let layer = TileLayer::with_dimensions(
            LayerId::new("ground"),
            "Ground".to_string(),
            TilesetId::new("tiles/main"),
            50,
            50,
        );
        let inv = apply(&mut doc, &AssetCommand::CreateTileLayer { layer }).unwrap();
        assert_eq!(
            inv,
            AssetCommand::RemoveTileLayer {
                layer_id: LayerId::new("ground"),
                removed: None,
            }
        );
        // Paint two neighbours; the created layer is paintable (TASK-564).
        for (x, idx) in [(3, 9), (4, 7)] {
            apply(
                &mut doc,
                &AssetCommand::PaintTile {
                    layer_id: LayerId::new("ground"),
                    x,
                    y: 4,
                    old_tile: None,
                    tileset_id: "tiles/main".to_string(),
                    local_index: idx,
                },
            )
            .unwrap();
        }
        // Remove captures the painted layer; undoing the removal
        // restores identity and both cells verbatim.
        let recreate = apply(
            &mut doc,
            &AssetCommand::RemoveTileLayer {
                layer_id: LayerId::new("ground"),
                removed: None,
            },
        )
        .unwrap();
        assert!(doc.layers.is_empty());
        apply(&mut doc, &recreate).unwrap();
        assert_eq!(
            tile_at(&doc, "ground", 3, 4),
            Some(TileRef {
                tileset_id: "tiles/main".to_string(),
                local_index: 9,
            })
        );
        assert_eq!(
            tile_at(&doc, "ground", 4, 4),
            Some(TileRef {
                tileset_id: "tiles/main".to_string(),
                local_index: 7,
            })
        );
    }

    #[test]
    fn prod_apply_create_tile_layer_duplicate_id_errors_unchanged() {
        let mut doc = tile_doc();
        let before = doc.clone();
        let dup = TileLayer::new(
            LayerId::new("tiles"),
            "Copy".to_string(),
            crate::tileset::TilesetId::new("ts1"),
        );
        let err = apply(&mut doc, &AssetCommand::CreateTileLayer { layer: dup });
        assert!(matches!(err, Err(AssetCommandError::DuplicateLayerId(_))));
        assert_eq!(doc, before);
    }

    #[test]
    fn prod_apply_erase_missing_tile_errors() {
        let mut doc = tile_doc();
        let err = apply(
            &mut doc,
            &AssetCommand::EraseTile {
                layer_id: LayerId::new("tiles"),
                x: 5,
                y: 5,
                erased_tile: None,
            },
        );
        assert!(matches!(err, Err(AssetCommandError::TileNotFound { .. })));
        let no_layer = apply(
            &mut doc,
            &AssetCommand::PaintTile {
                layer_id: LayerId::new("nope"),
                x: 0,
                y: 0,
                old_tile: None,
                tileset_id: "ts1".to_string(),
                local_index: 0,
            },
        );
        assert!(matches!(no_layer, Err(AssetCommandError::LayerNotFound(_))));
    }

    #[test]
    fn prod_apply_auto_rule_add_update_remove_inverses() {
        let mut doc = auto_doc();
        let rule = sample_rule();
        let inv = apply(
            &mut doc,
            &AssetCommand::AddAutoRule {
                layer_id: LayerId::new("auto"),
                rule: rule.clone(),
            },
        )
        .unwrap();
        assert_eq!(auto_rules_len(&doc, "auto"), 1);
        assert_eq!(
            inv,
            AssetCommand::RemoveAutoRule {
                layer_id: LayerId::new("auto"),
                index: 0,
                removed_rule: Some(rule.clone()),
            }
        );

        let mut replacement = sample_rule();
        replacement.output[0].local_index = 8;
        let inv2 = apply(
            &mut doc,
            &AssetCommand::UpdateAutoRule {
                layer_id: LayerId::new("auto"),
                index: 0,
                old_rule: None,
                new_rule: replacement.clone(),
            },
        )
        .unwrap();
        // TASK-769: the inverse carries old/new swapped relative to the
        // forward command — applying it (undo) must restore the original
        // rule. The previous expectation pinned the buggy shape whose
        // `new_rule` re-applied the replacement on undo.
        assert_eq!(
            inv2,
            AssetCommand::UpdateAutoRule {
                layer_id: LayerId::new("auto"),
                index: 0,
                old_rule: Some(replacement),
                new_rule: rule.clone(),
            }
        );
        assert_eq!(auto_rules_len(&doc, "auto"), 1);
        // Applying the inverse (undo) restores the original rule (7).
        apply(&mut doc, &inv2).unwrap();
        let restored = doc
            .layers
            .iter()
            .find_map(|l| match l {
                LevelLayer::Auto(al) if al.id.as_str() == "auto" => {
                    Some(al.rules[0].output[0].local_index)
                }
                _ => None,
            })
            .expect("auto layer rule");
        assert_eq!(restored, 7);
        // Re-apply the replacement so the RemoveAutoRule segment below
        // starts from the same state as before this undo check.
        let replacement2 = {
            let mut r = sample_rule();
            r.output[0].local_index = 8;
            r
        };
        apply(
            &mut doc,
            &AssetCommand::UpdateAutoRule {
                layer_id: LayerId::new("auto"),
                index: 0,
                old_rule: None,
                new_rule: replacement2,
            },
        )
        .unwrap();

        let inv3 = apply(
            &mut doc,
            &AssetCommand::RemoveAutoRule {
                layer_id: LayerId::new("auto"),
                index: 0,
                removed_rule: None,
            },
        )
        .unwrap();
        assert_eq!(auto_rules_len(&doc, "auto"), 0);
        match &inv3 {
            AssetCommand::AddAutoRule { rule: restored, .. } => {
                assert_eq!(restored.output[0].local_index, 8);
            }
            other => panic!("expected AddAutoRule inverse, got {other:?}"),
        }
        // Out-of-range update errors without mutating.
        let err = apply(
            &mut doc,
            &AssetCommand::UpdateAutoRule {
                layer_id: LayerId::new("auto"),
                index: 0,
                old_rule: None,
                new_rule: sample_rule(),
            },
        );
        assert!(err.is_err());
    }

    #[test]
    fn prod_apply_regenerate_undo_branch_restores_cached() {
        let mut doc = auto_doc();
        // Seed cached state: one entry, generation 5.
        for l in &mut doc.layers {
            if let LevelLayer::Auto(al) = l {
                al.cached.insert(
                    TileCoord::new(0, 0),
                    TileRef {
                        tileset_id: "ts1".to_string(),
                        local_index: 3,
                    },
                );
                al.source_generation = 5;
            }
        }
        // Length mismatch (0 != 1) selects the UNDO branch: restore directly.
        let inv = apply(
            &mut doc,
            &AssetCommand::RegenerateAutoLayer {
                layer_id: LayerId::new("auto"),
                old_cached: TileGrid::default(),
                old_source_generation: 2,
            },
        )
        .unwrap();
        for l in &doc.layers {
            if let LevelLayer::Auto(al) = l {
                assert!(al.cached.is_empty());
                assert_eq!(al.source_generation, 2);
            }
        }
        match &inv {
            AssetCommand::RegenerateAutoLayer {
                old_cached,
                old_source_generation,
                ..
            } => {
                assert_eq!(old_cached.len(), 1);
                assert_eq!(*old_source_generation, 5);
            }
            other => panic!("expected RegenerateAutoLayer inverse, got {other:?}"),
        }
    }

    #[test]
    fn prod_apply_regenerate_forward_branch_updates_generation() {
        let mut doc = auto_doc();
        // Paint one source tile directly so generation becomes 1.
        for l in &mut doc.layers {
            if let LevelLayer::Tile(tl) = l {
                tl.paint_tile(
                    TileCoord::new(0, 0),
                    TileRef {
                        tileset_id: "ts1".to_string(),
                        local_index: 1,
                    },
                );
            }
        }
        // Equal lengths (0 == 0) select FORWARD: regenerate; no rules → cached
        // stays empty but source_generation advances to the source generation.
        let inv = apply(
            &mut doc,
            &AssetCommand::RegenerateAutoLayer {
                layer_id: LayerId::new("auto"),
                old_cached: TileGrid::default(),
                old_source_generation: 0,
            },
        )
        .unwrap();
        for l in &doc.layers {
            if let LevelLayer::Auto(al) = l {
                assert!(al.cached.is_empty());
                assert_eq!(al.source_generation, 1);
            }
        }
        match &inv {
            AssetCommand::RegenerateAutoLayer {
                old_cached,
                old_source_generation,
                ..
            } => {
                assert!(old_cached.is_empty());
                assert_eq!(*old_source_generation, 0);
            }
            other => panic!("expected RegenerateAutoLayer inverse, got {other:?}"),
        }
        let err = apply(
            &mut doc,
            &AssetCommand::RegenerateAutoLayer {
                layer_id: LayerId::new("missing"),
                old_cached: TileGrid::default(),
                old_source_generation: 0,
            },
        );
        assert!(matches!(err, Err(AssetCommandError::LayerNotFound(_))));
    }

    #[test]
    fn prod_apply_set_int_grid_cell_captures_prior() {
        let mut doc = int_grid_doc();
        let inv = apply(
            &mut doc,
            &AssetCommand::SetIntGridCell {
                layer_id: LayerId::new("ig1"),
                coord: TileCoord::new(2, 3),
                old_value: None,
                value: 5,
            },
        )
        .unwrap();
        assert_eq!(
            inv,
            AssetCommand::SetIntGridCell {
                layer_id: LayerId::new("ig1"),
                coord: TileCoord::new(2, 3),
                old_value: None,
                value: 5,
            }
        );
        let inv2 = apply(
            &mut doc,
            &AssetCommand::SetIntGridCell {
                layer_id: LayerId::new("ig1"),
                coord: TileCoord::new(2, 3),
                old_value: None,
                value: 7,
            },
        )
        .unwrap();
        assert_eq!(
            inv2,
            AssetCommand::SetIntGridCell {
                layer_id: LayerId::new("ig1"),
                coord: TileCoord::new(2, 3),
                old_value: Some(5),
                value: 7,
            }
        );
    }

    #[test]
    fn prod_apply_batch_inverse_reversed_and_applies() {
        let mut doc = empty_doc();
        let batch = AssetCommand::Batch {
            label: "add-two".to_string(),
            commands: vec![add_entity_cmd("e1", "A"), add_entity_cmd("e2", "B")],
        };
        let inv = apply(&mut doc, &batch).unwrap();
        assert_eq!(doc.entities.len(), 2);
        assert_eq!(
            inv,
            AssetCommand::Batch {
                label: "inverse".to_string(),
                commands: vec![
                    AssetCommand::RemoveEntity {
                        local_id: "e2".to_string()
                    },
                    AssetCommand::RemoveEntity {
                        local_id: "e1".to_string()
                    },
                ],
            }
        );
        apply(&mut doc, &inv).unwrap();
        assert!(doc.entities.is_empty());
    }

    #[test]
    fn prod_apply_batch_failure_rolls_back_atomically() {
        let mut doc = empty_doc();
        doc.entities.push(entity("e0", "Keep", vec![]));
        let before = doc.clone();
        let batch = AssetCommand::Batch {
            label: "bad".to_string(),
            commands: vec![
                add_entity_cmd("e9", "Temp"),
                AssetCommand::RemoveEntity {
                    local_id: "missing".to_string(),
                },
            ],
        };
        let err = apply(&mut doc, &batch).unwrap_err();
        match &err {
            AssetCommandError::BatchFailed { index, source } => {
                assert_eq!(*index, 1);
                assert!(matches!(**source, AssetCommandError::EntityNotFound(_)));
            }
            other => panic!("expected BatchFailed, got {other:?}"),
        }
        assert_eq!(doc, before);
    }

    #[test]
    fn prod_log_undo_redo_with_processor_apply() {
        let mut doc = empty_doc();
        let mut log = AssetOperationLog::new();
        let add = add_entity_cmd("e1", "Hero");
        let inv = AssetProcessorApply.apply(&mut doc, &add).unwrap();
        log.record(&add, inv);
        let rename = AssetCommand::RenameEntity {
            local_id: "e1".to_string(),
            old_name: None,
            new_name: "Champion".to_string(),
        };
        let inv2 = AssetProcessorApply.apply(&mut doc, &rename).unwrap();
        log.record(&rename, inv2);
        assert_eq!(doc.entities[0].name, "Champion");

        log.undo(&mut doc, &AssetProcessorApply).unwrap();
        assert_eq!(doc.entities[0].name, "Hero");
        log.undo(&mut doc, &AssetProcessorApply).unwrap();
        assert!(doc.entities.is_empty());

        log.redo(&mut doc, &AssetProcessorApply).unwrap();
        assert_eq!(doc.entities[0].name, "Hero");
        log.redo(&mut doc, &AssetProcessorApply).unwrap();
        assert_eq!(doc.entities[0].name, "Champion");
    }

    // ── TASK-78: schema-default materialization on the asset surface ────

    /// Build a stub user-schema registry carrying the editor.Sprite2D
    /// builtin shape plus a custom schema, passed explicitly to
    /// `apply_with_user_schemas` (TASK-278: no ambient port cell).
    fn stub_schema_registry()
    -> std::sync::Arc<std::sync::Mutex<dyn crate::ports::UserSchemaRegistryPort>> {
        use crate::ports::UserSchemaRegistryPort;
        use crate::schema::{ComponentSchema, ComponentTypeId, FieldDef, FieldType, SchemaError};
        use serde_json::json;
        use std::collections::HashMap;
        use std::sync::{Arc, Mutex};

        struct StubRegistry {
            schemas: HashMap<ComponentTypeId, ComponentSchema>,
        }
        impl UserSchemaRegistryPort for StubRegistry {
            fn register(&mut self, schema: ComponentSchema) -> Result<(), SchemaError> {
                self.schemas.insert(schema.type_id.clone(), schema);
                Ok(())
            }
            fn unregister(&mut self, type_id: &str) -> Result<(), SchemaError> {
                self.schemas.remove(type_id);
                Ok(())
            }
            fn is_builtin(&self, type_id: &str) -> bool {
                type_id.starts_with("editor.")
            }
            fn combined_view(&self) -> Vec<ComponentSchema> {
                self.schemas.values().cloned().collect()
            }
            fn get(&self, type_id: &str) -> Option<ComponentSchema> {
                self.schemas.get(type_id).cloned()
            }
        }

        let field = |name: &str, field_type: FieldType, default: serde_json::Value| FieldDef {
            extra: Default::default(),
            name: name.to_string(),
            field_type,
            default,
            constraints: vec![],
        };
        let mut schemas: HashMap<ComponentTypeId, ComponentSchema> = HashMap::new();
        schemas.insert(
            ComponentTypeId::new("editor.Sprite2D"),
            ComponentSchema {
                extra: Default::default(),
                type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
                display_name: "Sprite 2D".to_string(),
                fields: vec![
                    field("asset", FieldType::AssetReference, json!("")),
                    field(
                        "color",
                        FieldType::Color,
                        json!({"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}),
                    ),
                    field("anchor", FieldType::Anchor, json!("Center")),
                ],
                ..Default::default()
            },
        );
        schemas.insert(
            ComponentTypeId::new("game.Task78Health"),
            ComponentSchema {
                extra: Default::default(),
                type_id: crate::schema::ComponentTypeId::new("game.Task78Health"),
                display_name: "Task78 Health".to_string(),
                fields: vec![
                    field("hp", FieldType::F32, json!(100.0)),
                    field("label", FieldType::String, json!("hero")),
                    // Null default = "no default": never materialized.
                    field("note", FieldType::String, serde_json::Value::Null),
                ],
                ..Default::default()
            },
        );
        Arc::new(Mutex::new(StubRegistry { schemas }))
    }

    #[test]
    fn prod_add_component_materializes_sprite2d_schema_defaults() {
        let schemas = stub_schema_registry();
        let mut doc = empty_doc();
        AssetProcessorApply
            .apply(&mut doc, &add_entity_cmd("e1", "Hero"))
            .unwrap();
        // The asset GUI dispatches empty values.
        let add = AssetCommand::AddComponent {
            local_id: "e1".to_string(),
            type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
            values: serde_json::json!({}),
        };
        apply_with_user_schemas(&mut doc, &add, Some(&schemas)).unwrap();
        let values = &doc.entities[0].components[0].values;
        assert_eq!(values["asset"], serde_json::json!(""));
        assert_eq!(
            values["color"],
            serde_json::json!({"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0})
        );
        assert_eq!(values["anchor"], serde_json::json!("Center"));
        assert_eq!(values["material_preset"], serde_json::json!("None"));

        // Materialized keys accept edits (the picker route).
        let set = AssetCommand::SetComponentValue {
            local_id: "e1".to_string(),
            type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
            field_path: vec!["asset".to_string()],
            value: serde_json::json!("hero.png"),
        };
        apply_with_user_schemas(&mut doc, &set, Some(&schemas)).unwrap();
        assert_eq!(
            doc.entities[0].components[0].values["asset"],
            serde_json::json!("hero.png")
        );
    }

    #[test]
    fn prod_add_component_materializes_custom_schema_defaults() {
        let schemas = stub_schema_registry();
        let mut doc = empty_doc();
        AssetProcessorApply
            .apply(&mut doc, &add_entity_cmd("e1", "Hero"))
            .unwrap();
        let add = AssetCommand::AddComponent {
            local_id: "e1".to_string(),
            type_id: crate::schema::ComponentTypeId::new("game.Task78Health"),
            values: serde_json::json!({"label": "custom"}),
        };
        apply_with_user_schemas(&mut doc, &add, Some(&schemas)).unwrap();
        let values = &doc.entities[0].components[0].values;
        assert_eq!(values["hp"], serde_json::json!(100.0));
        assert_eq!(values["label"], serde_json::json!("custom"));
        assert!(values.get("note").is_none());
    }

    /// TASK-23 AC3: JSON snapshot stability. Goldens captured from the
    /// pre-move tree (enum already canonical in `editor_model`); the move
    /// must not drift a single byte.
    #[test]
    fn golden_json_snapshot_command_and_log_entry() {
        let cmd = AssetCommand::AddEntity {
            local_id: "e1".to_string(),
            name: "Hero".to_string(),
            local_path: "root".to_string(),
            components: vec![ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("transform"),
                values: serde_json::json!({"x": 1, "y": 2}),
            }],
        };
        let cmd_json = serde_json::to_string(&cmd).unwrap();
        assert_eq!(
            cmd_json,
            r#"{"type":"AddEntity","local_id":"e1","name":"Hero","local_path":"root","components":[{"type_id":"transform","values":{"x":1,"y":2}}]}"#
        );
        let parsed_cmd: AssetCommand = serde_json::from_str(&cmd_json).unwrap();
        assert_eq!(parsed_cmd, cmd);

        let entry = AssetLogEntry {
            forward: cmd.clone(),
            inverse: AssetCommand::RemoveEntity {
                local_id: "e1".to_string(),
            },
        };
        let entry_json = serde_json::to_string(&entry).unwrap();
        assert_eq!(
            entry_json,
            r#"{"forward":{"type":"AddEntity","local_id":"e1","name":"Hero","local_path":"root","components":[{"type_id":"transform","values":{"x":1,"y":2}}]},"inverse":{"type":"RemoveEntity","local_id":"e1"}}"#
        );
        let parsed_entry: AssetLogEntry = serde_json::from_str(&entry_json).unwrap();
        assert_eq!(parsed_entry, entry);

        let set = AssetCommand::SetComponentValue {
            local_id: "e1".to_string(),
            type_id: crate::schema::ComponentTypeId::new("transform"),
            field_path: vec!["translation".to_string(), "x".to_string()],
            value: serde_json::json!(5),
        };
        assert_eq!(
            serde_json::to_string(&set).unwrap(),
            r#"{"type":"SetComponentValue","local_id":"e1","type_id":"transform","field_path":["translation","x"],"value":5}"#
        );
    }
}
