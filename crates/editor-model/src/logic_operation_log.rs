//! Logic Command processor for Logic Graph Authoring mode.
//!
//! A separate command surface for mutating `LogicGraphAsset` documents.
//! Uses `NodeId` and `PortId` for node/edge identity.
//!
//! ## TASK-14 (H2.4-parallel) — session ownership
//!
//! These pure types moved from `editor-bevy::logic_command` so that
//! `LogicSessionState` (in this crate) can own the active graph's
//! operation log and binding records on the `EditorSession`. The
//! editor-bevy module is now a re-export shim; call sites are unchanged.
//! `apply` is pure over editor-model types, so no callback inversion
//! (as in `asset_operation_log.rs`) is needed here.

#![allow(missing_docs)]
//!
//! ## Design
//! - Mechanical inverse generation (mirrors `asset_command.rs`)
//! - `field_path: Vec<String>` for unambiguous field addressing
//! - `LogicOperationLog` mirrors `AssetOperationLog` for per-graph undo/redo
//!
//! ## Inverse table (design)
//! | Forward          | Inverse                              |
//! |------------------|--------------------------------------|
//! | `AddNode`       | `RemoveNode { node_id }`             |
//! | `RemoveNode`     | `AddNode { full captured node }`      |
//! | `ConnectPorts`   | `DisconnectPorts { full captured edge }` |
//! | `DisconnectPorts`| `ConnectPorts { from/to/from_port/to_port }` |
//! | `SetNodeField`   | `SetNodeField { old value at field_path }` |
//! | `Batch`          | `Batch { reversed inverses }`         |

use crate::bounded_history::{BoundedHistory, HistoryView, estimated_serialized_bytes};
use crate::ids::StableId;
use crate::logic_graph::{
    LogicEdge, LogicGraphAsset, LogicNode, LogicNodeRole, NodeId, NodeTypeId, PortId,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

// ─────────────────────────────────────────────────────────────────────────
// LogicCommand enum
// ─────────────────────────────────────────────────────────────────────────

/// Typed command enum for Logic Graph document mutations.
///
/// Uses `#[serde(tag = "type")]` so each variant serializes as
/// `{"type": "AddNode", ...}` — self-describing and extensible.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "PascalCase")]
pub enum LogicCommand {
    /// Add a new node to the graph.
    AddNode {
        node_id: NodeId,
        role: LogicNodeRole,
        node_type_id: NodeTypeId,
        #[serde(default)]
        field_values: serde_json::Value,
        #[serde(default)]
        controller_id: Option<String>,
    },
    /// Remove a node from the graph.
    RemoveNode { node_id: NodeId },
    /// Connect two nodes via their ports.
    ConnectPorts {
        from_node: NodeId,
        from_port: PortId,
        to_node: NodeId,
        to_port: PortId,
    },
    /// Disconnect two nodes (identified by their port endpoints).
    DisconnectPorts {
        from_node: NodeId,
        from_port: PortId,
        to_node: NodeId,
        to_port: PortId,
    },
    /// Update a field on a node.
    SetNodeField {
        node_id: NodeId,
        field_path: Vec<String>,
        value: serde_json::Value,
    },
    /// Group multiple commands into a single atomic history entry.
    Batch {
        label: String,
        commands: Vec<LogicCommand>,
    },
}

// ─────────────────────────────────────────────────────────────────────────
// Error types
// ─────────────────────────────────────────────────────────────────────────

#[derive(Debug, Error)]
pub enum LogicCommandError {
    #[error("node not found: {0:?}")]
    NodeNotFound(NodeId),

    #[error("duplicate node_id: {0:?}")]
    DuplicateNodeId(NodeId),

    #[error("edge not found: from_node={0:?} from_port={1:?} to_node={2:?} to_port={3:?}")]
    EdgeNotFound(NodeId, PortId, NodeId, PortId),

    #[error("batch failed at {index}: {source}")]
    BatchFailed {
        index: usize,
        #[source]
        source: Box<LogicCommandError>,
    },

    #[error("JSON error: {0}")]
    JsonError(String),

    /// Returned when a mutation is attempted on a built-in immutable recipe.
    #[error("built-in recipe '{0}' is immutable and cannot be modified")]
    RecipeImmutable(String),

    /// The editor session was unavailable when writing the mutated
    /// graph/log back (TASK-337): the write-back must never be
    /// silently dropped behind an `Ok` result.
    #[error("editor session unavailable")]
    SessionUnavailable,
}

impl From<serde_json::Error> for LogicCommandError {
    fn from(e: serde_json::Error) -> Self {
        LogicCommandError::JsonError(e.to_string())
    }
}

/// Shared public projection of a logic-graph rejection (TASK-797).
///
/// The single mapping from a model-level rejection onto the public
/// `{code, message}` vocabulary every surface exposes: the native
/// `SceneService` (the `SemanticError` objects CLI/MCP/SDK wrap)
/// and the graphic-session logic lane in the WASM bridge
/// (`logic_lane`, TASK-797), following the TASK-795
/// `AnimClipPublicError` / TASK-796 `AssetCommandPublicError`
/// pattern. Keeping the projection here (the root crate,
/// cross-target) lets both surfaces share it instead of maintaining
/// two match arms that could drift.
///
/// `message` is byte-identical to the `SemanticError` message the
/// native service produces for the same rejection: `not_found`
/// carries `scene not found: {id}`, `already_exists` carries
/// `scene already exists: {id}`, and `invalid_input` carries the
/// model error's `Display` verbatim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogicPublicError {
    /// Target graph/node/entity does not exist (native
    /// `not_found` id).
    NotFound(String),
    /// Creation targeted an id that already exists (native
    /// `already_exists` id).
    AlreadyExists(String),
    /// Caller/state rejection (`invalid_input`); carries the
    /// domain cause verbatim.
    InvalidInput(String),
}

impl LogicPublicError {
    /// `not_found` rejection naming the missing graph/node/entity.
    pub fn not_found(id: impl Into<String>) -> Self {
        Self::NotFound(id.into())
    }

    /// `invalid_input` rejection carrying the domain cause verbatim.
    pub fn invalid_input(message: impl Into<String>) -> Self {
        Self::InvalidInput(message.into())
    }

    /// Map a model [`LogicCommandError`] onto the public
    /// projection, in the native service's order (node existence
    /// and duplication first, every other rejection verbatim as
    /// `invalid_input`, including a `BatchFailed` wrapper's full
    /// `Display`).
    pub fn from_logic_command_error(error: &LogicCommandError) -> Self {
        match error {
            LogicCommandError::NodeNotFound(id) => Self::NotFound(id.as_str().to_string()),
            LogicCommandError::DuplicateNodeId(id) => Self::AlreadyExists(id.as_str().to_string()),
            other => Self::InvalidInput(other.to_string()),
        }
    }

    /// Stable machine-readable code.
    pub fn code(&self) -> crate::error_code::ErrorCode {
        match self {
            Self::NotFound(_) => crate::error_code::ErrorCode::NotFound,
            Self::AlreadyExists(_) => crate::error_code::ErrorCode::AlreadyExists,
            Self::InvalidInput(_) => crate::error_code::ErrorCode::InvalidInput,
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
// BindingId and BindError — for LogicOperation (binding lifecycle)
// ─────────────────────────────────────────────────────────────────────────

/// Opaque identifier for a logic binding on a Scene Instance.
/// Uses String to match the existing ID pattern in editor-model.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BindingId(pub String);

impl BindingId {
    /// Construct a new BindingId from a string.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// Borrow the inner string.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for BindingId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Errors that can occur when binding, unbinding, or updating a logic binding.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BindError {
    #[error("recipe not found in catalog: {recipe_id}")]
    RecipeNotFound { recipe_id: String },

    #[error("scene instance already has a binding: {scene_instance_id}")]
    AlreadyBound { scene_instance_id: StableId },

    #[error("unknown field override: {field_path} (recipe schema: {recipe_id})")]
    FieldMismatch {
        field_path: String,
        recipe_id: String,
    },

    #[error("binding not found: {binding_id}")]
    BindingNotFound { binding_id: BindingId },
}

// ─────────────────────────────────────────────────────────────────────────
// LogicOperation — commands for binding lifecycle (separate from graph mutations)
// ─────────────────────────────────────────────────────────────────────────

/// Typed command enum for Logic Binding lifecycle operations.
///
/// These operate on the binding between a Scene Instance and a LogicGraphAsset,
/// separate from the `LogicCommand` which mutates the graph document itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "PascalCase")]
pub enum LogicOperation {
    /// Bind a recipe to a Scene Instance.
    BindLogicGraphToInstance {
        /// Stable ID of the Scene Instance.
        scene_instance_id: StableId,
        /// Recipe ID (e.g., "recipes/platformer_jump").
        recipe_id: String,
        /// Field overrides (e.g., { "jump_force": 1000.0 }).
        #[serde(default)]
        field_overrides: BTreeMap<String, serde_json::Value>,
    },
    /// Inverse of `BindLogicGraphToInstance`. Removes the `LogicBinding` ECS component.
    UnbindLogicGraphFromInstance {
        /// Stable ID of the Scene Instance.
        scene_instance_id: StableId,
        /// Binding ID to remove.
        binding_id: BindingId,
    },
    /// Set a field override on an existing binding.
    SetBindingFieldOverride {
        /// Binding ID.
        binding_id: BindingId,
        /// Field path (e.g., "jump_force").
        field_path: String,
        /// New value.
        value: serde_json::Value,
    },
}

// ─────────────────────────────────────────────────────────────────────────
// BindingRecord — session-owned binding lifecycle state (TASK-14)
// ─────────────────────────────────────────────────────────────────────────

/// Record of a logic binding on a scene instance.
#[derive(Debug, Clone)]
pub struct BindingRecord {
    /// Unique binding identifier.
    pub binding_id: BindingId,
    /// Recipe asset_id being bound.
    pub recipe_id: String,
    /// Recipe version at bind time.
    pub version: u32,
    /// Field overrides applied to the binding.
    pub field_overrides: BTreeMap<String, serde_json::Value>,
    /// Whether this binding needs re-evaluation (R3/R5).
    /// Set to `true` by apply_* operations; cleared after dispatch.
    pub dirty: bool,
    /// Monotonically increasing version counter (R3).
    /// Incremented by every apply_* operation.
    pub binding_version: u64,
}

// ─────────────────────────────────────────────────────────────────────────
// LogicProcessor
// ─────────────────────────────────────────────────────────────────────────

/// Find a mutable node by NodeId.
fn find_node_mut<'a>(
    doc: &'a mut LogicGraphAsset,
    node_id: &NodeId,
) -> Result<&'a mut LogicNode, LogicCommandError> {
    doc.nodes
        .iter_mut()
        .find(|n| n.node_id == *node_id)
        .ok_or_else(|| LogicCommandError::NodeNotFound(node_id.clone()))
}

/// Find a node by NodeId (immutable).
fn find_node<'a>(
    doc: &'a LogicGraphAsset,
    node_id: &NodeId,
) -> Result<&'a LogicNode, LogicCommandError> {
    doc.nodes
        .iter()
        .find(|n| n.node_id == *node_id)
        .ok_or_else(|| LogicCommandError::NodeNotFound(node_id.clone()))
}

/// Set a field at a `Vec<String>` path within a JSON object. Returns the old value.
///
/// Path navigation: split on segments, navigate to parent, set leaf.
///
/// TASK-434: only the technical `Value` navigation lives in the shared
/// internal helper (`crate::asset_operation_log::json_field_path`, no
/// command semantics); this wrapper keeps the logic surface's public
/// error shape, mapping each navigation failure onto the same
/// `JsonError` text as before.
pub fn set_field_path_vec(
    value: &mut serde_json::Value,
    path: &[String],
    new: serde_json::Value,
) -> Result<serde_json::Value, LogicCommandError> {
    use crate::asset_operation_log::json_field_path::JsonFieldPathError;
    crate::asset_operation_log::json_field_path::replace_at_field_path(value, path, new).map_err(
        |e| match e {
            JsonFieldPathError::EmptyPath => {
                LogicCommandError::JsonError("Empty field path".to_string())
            }
            JsonFieldPathError::TraversalThroughNonObject(part) => LogicCommandError::JsonError(
                format!("Cannot navigate through non-object at '{}'", part),
            ),
            JsonFieldPathError::MissingField(part) => {
                LogicCommandError::JsonError(format!("Field not found: '{}'", part))
            }
            JsonFieldPathError::LeafParentNonObject(leaf) => LogicCommandError::JsonError(format!(
                "Cannot set field on non-object at '{}'",
                leaf
            )),
        },
    )
}

/// Apply a LogicCommand to a LogicGraphAsset, returning the inverse command.
///
/// On the error paths this function reports, the document is left
/// unchanged: single commands validate before mutating and `Batch`
/// restores its pre-batch snapshot on failure (TASK-432 applier
/// atomicity tests pin both shapes). This is a property of this
/// applier, separate from the history cursor guarantee.
pub fn apply(
    doc: &mut LogicGraphAsset,
    cmd: &LogicCommand,
) -> Result<LogicCommand, LogicCommandError> {
    // Immutability guard: reject any mutation on a built-in recipe.
    // This mirrors the `is_builtin_type` + `CannotRegisterBuiltin` pattern in schema.rs.
    if doc.builtin {
        return Err(LogicCommandError::RecipeImmutable(doc.asset_id.clone()));
    }

    match cmd {
        LogicCommand::AddNode {
            node_id,
            role,
            node_type_id,
            field_values,
            controller_id,
        } => {
            // Check duplicate
            if doc.nodes.iter().any(|n| n.node_id == *node_id) {
                return Err(LogicCommandError::DuplicateNodeId(node_id.clone()));
            }
            doc.nodes.push(LogicNode {
                node_id: node_id.clone(),
                role: *role,
                node_type_id: node_type_id.clone(),
                field_values: field_values.clone(),
                controller_id: controller_id.clone(),
            });
            Ok(LogicCommand::RemoveNode {
                node_id: node_id.clone(),
            })
        }

        LogicCommand::RemoveNode { node_id } => {
            let pos = doc
                .nodes
                .iter()
                .position(|n| n.node_id == *node_id)
                .ok_or_else(|| LogicCommandError::NodeNotFound(node_id.clone()))?;
            let removed = doc.nodes.remove(pos);

            // Remove any edges connected to this node
            doc.edges
                .retain(|e| e.from_node != *node_id && e.to_node != *node_id);

            Ok(LogicCommand::AddNode {
                node_id: removed.node_id,
                role: removed.role,
                node_type_id: removed.node_type_id,
                field_values: removed.field_values,
                controller_id: removed.controller_id,
            })
        }

        LogicCommand::ConnectPorts {
            from_node,
            from_port,
            to_node,
            to_port,
        } => {
            // Reject if either node doesn't exist
            find_node(doc, from_node)?;
            find_node(doc, to_node)?;

            // Check for duplicate edge
            let is_duplicate = doc.edges.iter().any(|e| {
                e.from_node == *from_node
                    && e.from_port == *from_port
                    && e.to_node == *to_node
                    && e.to_port == *to_port
            });

            if !is_duplicate {
                doc.edges.push(LogicEdge {
                    from_node: from_node.clone(),
                    from_port: from_port.clone(),
                    to_node: to_node.clone(),
                    to_port: to_port.clone(),
                });
            }

            Ok(LogicCommand::DisconnectPorts {
                from_node: from_node.clone(),
                from_port: from_port.clone(),
                to_node: to_node.clone(),
                to_port: to_port.clone(),
            })
        }

        LogicCommand::DisconnectPorts {
            from_node,
            from_port,
            to_node,
            to_port,
        } => {
            // Reject if either node doesn't exist (unknown node)
            find_node(doc, from_node)?;
            find_node(doc, to_node)?;

            let pos = doc.edges.iter().position(|e| {
                e.from_node == *from_node
                    && e.from_port == *from_port
                    && e.to_node == *to_node
                    && e.to_port == *to_port
            });

            match pos {
                Some(p) => {
                    let removed = doc.edges.remove(p);
                    Ok(LogicCommand::ConnectPorts {
                        from_node: removed.from_node,
                        from_port: removed.from_port,
                        to_node: removed.to_node,
                        to_port: removed.to_port,
                    })
                }
                None => {
                    // Edge not found — return self as inverse (no-op)
                    Ok(LogicCommand::DisconnectPorts {
                        from_node: from_node.clone(),
                        from_port: from_port.clone(),
                        to_node: to_node.clone(),
                        to_port: to_port.clone(),
                    })
                }
            }
        }

        LogicCommand::SetNodeField {
            node_id,
            field_path,
            value,
        } => {
            let node = find_node_mut(doc, node_id)?;
            let old_value = set_field_path_vec(&mut node.field_values, field_path, value.clone())?;
            Ok(LogicCommand::SetNodeField {
                node_id: node_id.clone(),
                field_path: field_path.clone(),
                value: old_value,
            })
        }

        LogicCommand::Batch { label: _, commands } => {
            // CRIT-2: snapshot the doc before the batch. On any command
            // failure, restore the snapshot in O(1) instead of applying
            // inverses in sequence. See processor.rs for rationale.
            let snapshot = doc.clone();
            let mut inverses: Vec<LogicCommand> = Vec::new();
            for (i, c) in commands.iter().enumerate() {
                match apply(doc, c) {
                    Ok(inv) => inverses.push(inv),
                    Err(e) => {
                        *doc = snapshot;
                        return Err(LogicCommandError::BatchFailed {
                            index: i,
                            source: Box::new(e),
                        });
                    }
                }
            }
            inverses.reverse();
            Ok(LogicCommand::Batch {
                label: "inverse".to_string(),
                commands: inverses,
            })
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// LogicOperationLog
// ─────────────────────────────────────────────────────────────────────────

/// Single entry in the logic operation log: forward command, inverse, and metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogicLogEntry {
    pub forward: LogicCommand,
    pub inverse: LogicCommand,
}

/// Append-only history with cursor-based undo/redo for logic commands.
///
/// Structure and eviction come from the shared `BoundedHistory` core
/// (TASK-344): O(1) front eviction by count and by estimated
/// serialized bytes, replacing the former `Vec::remove(0)` shift.
#[derive(Debug, Clone)]
pub struct LogicOperationLog {
    history: BoundedHistory<LogicLogEntry>,
}

impl LogicOperationLog {
    /// Create a new empty log with default max size (1000 entries).
    pub fn new() -> Self {
        Self::with_max_size(1000)
    }

    /// Const constructor (session slots initialize lazily).
    pub const fn new_const() -> Self {
        Self {
            history: BoundedHistory::new_const(1000, crate::limits::MAX_HISTORY_BYTES),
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
    pub fn record(&mut self, forward: &LogicCommand, inverse: LogicCommand) {
        let entry = LogicLogEntry {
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
    /// [`LogicCommandError`] unchanged with the cursor untouched
    /// (the entry stays undoable); nothing-to-undo keeps its
    /// historical `JsonError("Nothing to undo")` shape. The
    /// in-module [`apply`] leaves the document unchanged on the
    /// error paths it reports (single commands validate before
    /// mutating; `Batch` restores its pre-batch snapshot) —
    /// applier atomicity, pinned separately by the TASK-432 tests —
    /// but the cursor guarantee comes from the core regardless.
    pub fn undo(&mut self, doc: &mut LogicGraphAsset) -> Result<(), LogicCommandError> {
        self.history.transition_undo(
            LogicCommandError::JsonError("Nothing to undo".to_string()),
            |entry| apply(doc, &entry.inverse),
        )?;
        Ok(())
    }

    /// Apply the forward of the entry after the cursor, moving forward.
    ///
    /// TASK-432: the shared core moves the cursor only after the
    /// apply succeeds. (This `redo` previously incremented the
    /// cursor *before* applying, so a failed redo left the log
    /// claiming the entry was applied and silently consumed the
    /// redo branch.) A failed apply returns its
    /// [`LogicCommandError`] unchanged with the cursor untouched
    /// (the entry stays redoable); nothing-to-redo keeps its
    /// historical `JsonError("Nothing to redo")` shape.
    pub fn redo(&mut self, doc: &mut LogicGraphAsset) -> Result<(), LogicCommandError> {
        self.history.transition_redo(
            LogicCommandError::JsonError("Nothing to redo".to_string()),
            |entry| apply(doc, &entry.forward),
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

    /// Returns true if there are un-saved changes.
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
    pub fn get_log(&self) -> HistoryView<'_, LogicLogEntry> {
        self.history.view()
    }

    pub fn clear(&mut self) {
        self.history.clear();
    }
}

impl Default for LogicOperationLog {
    /// Same as [`LogicOperationLog::new`]: empty log retaining up to
    /// 1000 entries under the canonical byte cap. This log always
    /// defaulted coherently (TASK-433 aligned the scene/asset logs
    /// to it); use [`LogicOperationLog::disabled`] for no retention,
    /// explicitly.
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic_graph::{LogicNodeRole, NodeTypeId};

    fn empty_graph() -> LogicGraphAsset {
        LogicGraphAsset {
            asset_id: "test_graph".to_string(),
            logical_path: "logic/test".to_string(),
            version: 1,
            ..Default::default()
        }
    }

    // ── AddNode tests ───────────────────────────────────────────────────────

    #[test]
    fn test_add_node_applies_and_inverts() {
        let mut doc = empty_graph();
        let cmd = LogicCommand::AddNode {
            node_id: NodeId::new("node_a"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.key_down"),
            field_values: serde_json::json!({"key": "Space"}),
            controller_id: None,
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        assert_eq!(doc.nodes.len(), 1);
        match inverse {
            LogicCommand::RemoveNode { node_id } => assert_eq!(node_id.as_str(), "node_a"),
            _ => panic!("Expected RemoveNode inverse"),
        }
    }

    #[test]
    fn test_add_node_duplicate_error() {
        let mut doc = empty_graph();
        let cmd = LogicCommand::AddNode {
            node_id: NodeId::new("node_a"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.key_down"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        apply(&mut doc, &cmd).unwrap();
        let result = apply(&mut doc, &cmd);
        assert!(matches!(result, Err(LogicCommandError::DuplicateNodeId(_))));
    }

    #[test]
    fn test_add_node_reapply_inverse_leaves_empty() {
        let mut doc = empty_graph();
        let cmd = LogicCommand::AddNode {
            node_id: NodeId::new("node_a"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.key_down"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        assert_eq!(doc.nodes.len(), 1);
        apply(&mut doc, &inverse).unwrap();
        assert_eq!(doc.nodes.len(), 0);
    }

    // ── RemoveNode tests ────────────────────────────────────────────────────

    #[test]
    fn test_remove_node_inverse_contains_full_node() {
        let mut doc = empty_graph();
        doc.nodes.push(LogicNode {
            node_id: NodeId::new("node_a"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.key_down"),
            field_values: serde_json::json!({"key": "Space"}),
            controller_id: None,
        });

        let cmd = LogicCommand::RemoveNode {
            node_id: NodeId::new("node_a"),
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        assert_eq!(doc.nodes.len(), 0);

        match inverse {
            LogicCommand::AddNode {
                node_id,
                role,
                node_type_id,
                field_values,
                controller_id,
            } => {
                assert_eq!(node_id.as_str(), "node_a");
                assert_eq!(role, LogicNodeRole::Sensor);
                assert_eq!(node_type_id.as_str(), "sensor.key_down");
                assert_eq!(field_values["key"], "Space");
                assert!(controller_id.is_none());
            }
            _ => panic!("Expected AddNode inverse"),
        }
    }

    #[test]
    fn test_remove_node_unknown_error() {
        let mut doc = empty_graph();
        let cmd = LogicCommand::RemoveNode {
            node_id: NodeId::new("node_unknown"),
        };
        let result = apply(&mut doc, &cmd);
        assert!(matches!(result, Err(LogicCommandError::NodeNotFound(_))));
    }

    #[test]
    fn test_remove_node_removes_connected_edges() {
        let mut doc = empty_graph();
        doc.nodes.push(LogicNode {
            node_id: NodeId::new("node_a"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.key_down"),
            field_values: serde_json::json!({}),
            controller_id: None,
        });
        doc.nodes.push(LogicNode {
            node_id: NodeId::new("node_b"),
            role: LogicNodeRole::Actuator,
            node_type_id: NodeTypeId::new("actuator.jump"),
            field_values: serde_json::json!({}),
            controller_id: None,
        });
        doc.edges.push(LogicEdge {
            from_node: NodeId::new("node_a"),
            from_port: PortId::new("out"),
            to_node: NodeId::new("node_b"),
            to_port: PortId::new("in"),
        });

        let cmd = LogicCommand::RemoveNode {
            node_id: NodeId::new("node_a"),
        };
        apply(&mut doc, &cmd).unwrap();
        assert_eq!(doc.nodes.len(), 1);
        assert_eq!(doc.edges.len(), 0);
    }

    // ── ConnectPorts / DisconnectPorts tests ─────────────────────────────────

    #[test]
    fn test_connect_ports_applies_and_inverts() {
        let mut doc = empty_graph();
        doc.nodes.push(LogicNode {
            node_id: NodeId::new("node_a"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.key_down"),
            field_values: serde_json::json!({}),
            controller_id: None,
        });
        doc.nodes.push(LogicNode {
            node_id: NodeId::new("node_b"),
            role: LogicNodeRole::Actuator,
            node_type_id: NodeTypeId::new("actuator.jump"),
            field_values: serde_json::json!({}),
            controller_id: None,
        });

        let cmd = LogicCommand::ConnectPorts {
            from_node: NodeId::new("node_a"),
            from_port: PortId::new("out"),
            to_node: NodeId::new("node_b"),
            to_port: PortId::new("in"),
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        assert_eq!(doc.edges.len(), 1);

        match inverse {
            LogicCommand::DisconnectPorts {
                from_node,
                from_port,
                to_node,
                to_port,
            } => {
                assert_eq!(from_node.as_str(), "node_a");
                assert_eq!(from_port.as_str(), "out");
                assert_eq!(to_node.as_str(), "node_b");
                assert_eq!(to_port.as_str(), "in");
            }
            _ => panic!("Expected DisconnectPorts inverse"),
        }
    }

    #[test]
    fn test_connect_ports_deduplicates() {
        let mut doc = empty_graph();
        doc.nodes.push(LogicNode {
            node_id: NodeId::new("node_a"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.key_down"),
            field_values: serde_json::json!({}),
            controller_id: None,
        });
        doc.nodes.push(LogicNode {
            node_id: NodeId::new("node_b"),
            role: LogicNodeRole::Actuator,
            node_type_id: NodeTypeId::new("actuator.jump"),
            field_values: serde_json::json!({}),
            controller_id: None,
        });

        let cmd = LogicCommand::ConnectPorts {
            from_node: NodeId::new("node_a"),
            from_port: PortId::new("out"),
            to_node: NodeId::new("node_b"),
            to_port: PortId::new("in"),
        };
        apply(&mut doc, &cmd).unwrap();
        assert_eq!(doc.edges.len(), 1);

        // Connect again — should not add duplicate
        apply(&mut doc, &cmd).unwrap();
        assert_eq!(doc.edges.len(), 1);
    }

    #[test]
    fn test_connect_ports_unknown_node_error() {
        let mut doc = empty_graph();
        doc.nodes.push(LogicNode {
            node_id: NodeId::new("node_a"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.key_down"),
            field_values: serde_json::json!({}),
            controller_id: None,
        });

        let cmd = LogicCommand::ConnectPorts {
            from_node: NodeId::new("node_a"),
            from_port: PortId::new("out"),
            to_node: NodeId::new("node_unknown"),
            to_port: PortId::new("in"),
        };
        let result = apply(&mut doc, &cmd);
        assert!(matches!(result, Err(LogicCommandError::NodeNotFound(_))));
    }

    #[test]
    fn test_disconnect_ports_removes_edge() {
        let mut doc = empty_graph();
        doc.nodes.push(LogicNode {
            node_id: NodeId::new("node_a"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.key_down"),
            field_values: serde_json::json!({}),
            controller_id: None,
        });
        doc.nodes.push(LogicNode {
            node_id: NodeId::new("node_b"),
            role: LogicNodeRole::Actuator,
            node_type_id: NodeTypeId::new("actuator.jump"),
            field_values: serde_json::json!({}),
            controller_id: None,
        });
        doc.edges.push(LogicEdge {
            from_node: NodeId::new("node_a"),
            from_port: PortId::new("out"),
            to_node: NodeId::new("node_b"),
            to_port: PortId::new("in"),
        });

        let cmd = LogicCommand::DisconnectPorts {
            from_node: NodeId::new("node_a"),
            from_port: PortId::new("out"),
            to_node: NodeId::new("node_b"),
            to_port: PortId::new("in"),
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        assert_eq!(doc.edges.len(), 0);

        match inverse {
            LogicCommand::ConnectPorts {
                from_node,
                from_port,
                to_node,
                to_port,
            } => {
                assert_eq!(from_node.as_str(), "node_a");
                assert_eq!(to_node.as_str(), "node_b");
            }
            _ => panic!("Expected ConnectPorts inverse"),
        }
    }

    #[test]
    fn test_disconnect_ports_unknown_node_error() {
        let mut doc = empty_graph();
        doc.nodes.push(LogicNode {
            node_id: NodeId::new("node_a"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.key_down"),
            field_values: serde_json::json!({}),
            controller_id: None,
        });

        let cmd = LogicCommand::DisconnectPorts {
            from_node: NodeId::new("node_a"),
            from_port: PortId::new("out"),
            to_node: NodeId::new("node_unknown"),
            to_port: PortId::new("in"),
        };
        let result = apply(&mut doc, &cmd);
        assert!(matches!(result, Err(LogicCommandError::NodeNotFound(_))));
    }

    // ── SetNodeField tests ──────────────────────────────────────────────────

    #[test]
    fn test_set_node_field_inverse_restores_old_value() {
        let mut doc = empty_graph();
        doc.nodes.push(LogicNode {
            node_id: NodeId::new("node_a"),
            role: LogicNodeRole::Controller,
            node_type_id: NodeTypeId::new("controller.if"),
            field_values: serde_json::json!({"threshold": 0.5}),
            controller_id: None,
        });

        let cmd = LogicCommand::SetNodeField {
            node_id: NodeId::new("node_a"),
            field_path: vec!["threshold".to_string()],
            value: serde_json::json!(0.9),
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        assert_eq!(
            doc.nodes[0].field_values["threshold"],
            serde_json::json!(0.9)
        );

        apply(&mut doc, &inverse).unwrap();
        assert_eq!(
            doc.nodes[0].field_values["threshold"],
            serde_json::json!(0.5)
        );
    }

    #[test]
    fn test_set_node_field_nested_path() {
        let mut doc = empty_graph();
        doc.nodes.push(LogicNode {
            node_id: NodeId::new("node_a"),
            role: LogicNodeRole::Controller,
            node_type_id: NodeTypeId::new("controller.if"),
            field_values: serde_json::json!({"config": {"threshold": 0.5, "enabled": true}}),
            controller_id: None,
        });

        let cmd = LogicCommand::SetNodeField {
            node_id: NodeId::new("node_a"),
            field_path: vec!["config".to_string(), "threshold".to_string()],
            value: serde_json::json!(0.8),
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        assert_eq!(
            doc.nodes[0].field_values["config"]["threshold"],
            serde_json::json!(0.8)
        );

        apply(&mut doc, &inverse).unwrap();
        assert_eq!(
            doc.nodes[0].field_values["config"]["threshold"],
            serde_json::json!(0.5)
        );
    }

    #[test]
    fn test_set_node_field_unknown_node_error() {
        let mut doc = empty_graph();
        let cmd = LogicCommand::SetNodeField {
            node_id: NodeId::new("node_unknown"),
            field_path: vec!["threshold".to_string()],
            value: serde_json::json!(0.9),
        };
        let result = apply(&mut doc, &cmd);
        assert!(matches!(result, Err(LogicCommandError::NodeNotFound(_))));
    }

    // ── Batch tests ─────────────────────────────────────────────────────────

    #[test]
    fn test_batch_inverse_reverses_order() {
        let mut doc = empty_graph();
        let cmd = LogicCommand::Batch {
            label: "test".to_string(),
            commands: vec![
                LogicCommand::AddNode {
                    node_id: NodeId::new("node_a"),
                    role: LogicNodeRole::Sensor,
                    node_type_id: NodeTypeId::new("sensor.key_down"),
                    field_values: serde_json::json!({}),
                    controller_id: None,
                },
                LogicCommand::AddNode {
                    node_id: NodeId::new("node_b"),
                    role: LogicNodeRole::Actuator,
                    node_type_id: NodeTypeId::new("actuator.jump"),
                    field_values: serde_json::json!({}),
                    controller_id: None,
                },
            ],
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        assert_eq!(doc.nodes.len(), 2);

        apply(&mut doc, &inverse).unwrap();
        assert_eq!(doc.nodes.len(), 0);
    }

    // ── set_field_path_vec tests ─────────────────────────────────────────────

    #[test]
    fn test_set_field_path_vec_simple() {
        let mut v = serde_json::json!({"a": 1});
        let old = set_field_path_vec(&mut v, &["a".to_string()], serde_json::json!(99)).unwrap();
        assert_eq!(old, serde_json::json!(1));
        assert_eq!(v["a"], serde_json::json!(99));
    }

    #[test]
    fn test_set_field_path_vec_nested() {
        let mut v = serde_json::json!({"a": {"b": {"c": 1}}});
        let old = set_field_path_vec(
            &mut v,
            &["a".to_string(), "b".to_string(), "c".to_string()],
            serde_json::json!(42),
        )
        .unwrap();
        assert_eq!(old, serde_json::json!(1));
        assert_eq!(v["a"]["b"]["c"], serde_json::json!(42));
    }

    #[test]
    fn test_set_field_path_vec_task434_navigation_failures_keep_texts_and_do_not_create() {
        // TASK-434: every navigation failure keeps its historical
        // `JsonError` text (naming the offending segment) and leaves
        // the value untouched — no absent field is ever created.
        let mut v = serde_json::json!({"a": {"b": 1}, "n": 7});
        let before = v.clone();

        assert!(matches!(
            set_field_path_vec(&mut v, &[], serde_json::json!(0)),
            Err(LogicCommandError::JsonError(ref m)) if m == "Empty field path"
        ));

        assert!(matches!(
            set_field_path_vec(
                &mut v,
                &["x".to_string(), "b".to_string()],
                serde_json::json!(0)
            ),
            Err(LogicCommandError::JsonError(ref m)) if m == "Field not found: 'x'"
        ));

        assert!(matches!(
            set_field_path_vec(
                &mut v,
                &["a".to_string(), "missing".to_string()],
                serde_json::json!(0)
            ),
            Err(LogicCommandError::JsonError(ref m)) if m == "Field not found: 'missing'"
        ));

        // Traversal through the number at "n": the segment named is
        // the one that was about to be looked up on it ("b").
        assert!(matches!(
            set_field_path_vec(
                &mut v,
                &["n".to_string(), "b".to_string(), "c".to_string()],
                serde_json::json!(0)
            ),
            Err(LogicCommandError::JsonError(ref m))
                if m == "Cannot navigate through non-object at 'b'"
        ));

        // Leaf parent is the number at "n".
        assert!(matches!(
            set_field_path_vec(
                &mut v,
                &["n".to_string(), "b".to_string()],
                serde_json::json!(0)
            ),
            Err(LogicCommandError::JsonError(ref m))
                if m == "Cannot set field on non-object at 'b'"
        ));

        let mut scalar = serde_json::json!(7);
        assert!(matches!(
            set_field_path_vec(&mut scalar, &["a".to_string()], serde_json::json!(0)),
            Err(LogicCommandError::JsonError(ref m))
                if m == "Cannot set field on non-object at 'a'"
        ));
        assert_eq!(scalar, serde_json::json!(7));

        assert_eq!(v, before, "failed navigation must not create fields");
    }

    #[test]
    fn test_set_field_path_vec_task434_returned_old_value_is_the_inverse() {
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

    // ── LogicOperationLog tests ─────────────────────────────────────────────

    #[test]
    fn test_logic_operation_log_record_and_undo() {
        let mut log = LogicOperationLog::new_const();
        let mut doc = empty_graph();

        let cmd = LogicCommand::AddNode {
            node_id: NodeId::new("node_a"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.key_down"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        log.record(&cmd, inverse);

        assert!(log.can_undo());
        assert!(!log.can_redo());

        log.undo(&mut doc).unwrap();
        assert_eq!(doc.nodes.len(), 0);
        assert!(!log.can_undo());
        assert!(log.can_redo());
    }

    #[test]
    fn test_logic_operation_log_redo() {
        let mut log = LogicOperationLog::new_const();
        let mut doc = empty_graph();

        let cmd = LogicCommand::AddNode {
            node_id: NodeId::new("node_a"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.key_down"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        log.record(&cmd, inverse);

        log.undo(&mut doc).unwrap();
        assert_eq!(doc.nodes.len(), 0);

        log.redo(&mut doc).unwrap();
        assert_eq!(doc.nodes.len(), 1);
    }

    #[test]
    fn test_logic_operation_log_is_dirty() {
        let log = LogicOperationLog::new_const();
        assert!(!log.is_dirty());
    }

    #[test]
    fn test_logic_operation_log_clear() {
        let mut log = LogicOperationLog::new_const();
        let mut doc = empty_graph();

        let cmd = LogicCommand::AddNode {
            node_id: NodeId::new("node_a"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.key_down"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        log.record(&cmd, inverse);

        log.clear();
        assert!(!log.can_undo());
        assert!(!log.can_redo());
        assert!(!log.is_dirty());
    }

    #[test]
    fn test_logic_operation_log_undo_redo_roundtrip() {
        let mut log = LogicOperationLog::new_const();
        let mut doc = empty_graph();

        let cmd = LogicCommand::AddNode {
            node_id: NodeId::new("node_a"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.key_down"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        let inverse = apply(&mut doc, &cmd).unwrap();
        log.record(&cmd, inverse);

        log.undo(&mut doc).unwrap();
        assert!(!log.can_undo());
        assert!(log.can_redo());

        log.redo(&mut doc).unwrap();
        assert!(log.can_undo());
        assert!(!log.can_redo());
        assert_eq!(doc.nodes.len(), 1);
    }

    // ── Constructors (TASK-433) ─────────────────────────────────────────────

    #[test]
    fn test_logic_default_log_conserves_like_new() {
        // This log always defaulted coherently (Default == new());
        // TASK-433 aligned the scene/asset logs to it and pinned the
        // shared contract here.
        let mut log = LogicOperationLog::default();
        assert_eq!(log.max_entries(), 1000);
        assert_eq!(log.max_bytes(), crate::limits::MAX_HISTORY_BYTES);
        assert_eq!(log.max_entries(), LogicOperationLog::new().max_entries());
        assert_eq!(log.max_bytes(), LogicOperationLog::new().max_bytes());

        let cmd = LogicCommand::Batch {
            label: "noop".to_string(),
            commands: vec![],
        };
        log.record(&cmd, cmd.clone());
        assert_eq!(log.get_log_size(), 1);
        assert!(log.can_undo());
        assert_eq!(log.get_cursor(), 0);
    }

    #[test]
    fn test_logic_disabled_log_retains_nothing() {
        // Explicit opt-out: recording evicts immediately; the spelled-
        // out zero budgets behave identically.
        for mut log in [
            LogicOperationLog::disabled(),
            LogicOperationLog::with_limits(0, 0),
            LogicOperationLog::with_max_size(0),
        ] {
            assert_eq!(log.max_entries(), 0);
            let cmd = LogicCommand::Batch {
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
    fn test_logic_byte_budget_evicts_oldest_and_keeps_newest() {
        // TASK-344: byte budget binds under a generous count cap, via
        // the shared core's front eviction (not Vec::remove(0)).
        let mut log = LogicOperationLog::with_limits(1000, 512);
        for i in 0..4 {
            let fwd = LogicCommand::Batch {
                label: format!("step{}-{}", i, "x".repeat(200)),
                commands: vec![],
            };
            let inv = LogicCommand::Batch {
                label: "inv".to_string(),
                commands: vec![],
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
            log.estimated_bytes() <= 512,
            "bytes={}",
            log.estimated_bytes()
        );
        assert_eq!(log.max_bytes(), 512);
        match &log.get_log()[0].forward {
            LogicCommand::Batch { label, .. } => {
                assert!(
                    !label.starts_with("step0-"),
                    "oldest evicted, first={label}"
                )
            }
            other => panic!("expected Batch, got {:?}", other),
        }
        let last = log.get_log().len() - 1;
        match &log.get_log()[last].forward {
            LogicCommand::Batch { label, .. } => assert!(label.starts_with("step3-")),
            other => panic!("expected Batch, got {:?}", other),
        }
        assert!(log.can_undo());
        assert_eq!(log.get_log().iter().count(), log.get_log_size());
    }

    // ── TASK-432: safe history transitions (common suite) ───────────────────
    //
    // Success moves the cursor; a failed apply must leave the cursor
    // untouched (and the entry redoable/undoable) while preserving the
    // public error. Pre-TASK-432 logic `redo` incremented the cursor
    // before applying, so a failed redo left the log claiming an entry
    // was applied when it was not.

    fn task432_add_node(id: &str) -> LogicCommand {
        LogicCommand::AddNode {
            node_id: NodeId::new(id),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.key_down"),
            field_values: serde_json::json!({}),
            controller_id: None,
        }
    }

    fn task432_node_ids(doc: &LogicGraphAsset) -> Vec<String> {
        doc.nodes
            .iter()
            .map(|n| n.node_id.as_str().to_string())
            .collect()
    }

    #[test]
    fn task432_failed_redo_preserves_cursor_error_and_redoability() {
        let mut log = LogicOperationLog::new_const();
        let mut doc = empty_graph();
        let cmd = task432_add_node("node_a");
        let inverse = apply(&mut doc, &cmd).unwrap();
        log.record(&cmd, inverse);
        log.undo(&mut doc).unwrap();
        assert_eq!(log.get_cursor(), -1);
        // External divergence: node_a exists again outside the log.
        apply(&mut doc, &cmd).unwrap();
        let err = log.redo(&mut doc).unwrap_err();
        assert!(
            matches!(err, LogicCommandError::DuplicateNodeId(ref id) if id.as_str() == "node_a"),
            "got {err:?}"
        );
        assert_eq!(
            log.get_cursor(),
            -1,
            "failed redo must not advance the cursor"
        );
        assert!(log.can_redo(), "entry stays redoable after a failed redo");
        assert_eq!(
            doc.nodes.len(),
            1,
            "failed apply left the document unchanged"
        );
        // Clearing the divergence makes the same redo succeed.
        apply(
            &mut doc,
            &LogicCommand::RemoveNode {
                node_id: NodeId::new("node_a"),
            },
        )
        .unwrap();
        log.redo(&mut doc).unwrap();
        assert_eq!(log.get_cursor(), 0);
        assert_eq!(doc.nodes.len(), 1);
    }

    #[test]
    fn task432_failed_undo_preserves_cursor_and_error() {
        let mut log = LogicOperationLog::new_const();
        let mut doc = empty_graph();
        let cmd = task432_add_node("node_a");
        let inverse = apply(&mut doc, &cmd).unwrap();
        log.record(&cmd, inverse);
        // External divergence: the node the inverse would remove is gone.
        apply(
            &mut doc,
            &LogicCommand::RemoveNode {
                node_id: NodeId::new("node_a"),
            },
        )
        .unwrap();
        let err = log.undo(&mut doc).unwrap_err();
        assert!(
            matches!(err, LogicCommandError::NodeNotFound(ref id) if id.as_str() == "node_a"),
            "got {err:?}"
        );
        assert_eq!(log.get_cursor(), 0, "failed undo must not move the cursor");
        assert!(log.can_undo());
        assert!(doc.nodes.is_empty());
    }

    #[test]
    fn task432_empty_and_at_end_errors_preserve_cursor() {
        let mut log = LogicOperationLog::new_const();
        let mut doc = empty_graph();
        let err = log.undo(&mut doc).unwrap_err();
        assert!(
            matches!(err, LogicCommandError::JsonError(ref m) if m == "Nothing to undo"),
            "got {err:?}"
        );
        assert_eq!(log.get_cursor(), -1);
        let err = log.redo(&mut doc).unwrap_err();
        assert!(
            matches!(err, LogicCommandError::JsonError(ref m) if m == "Nothing to redo"),
            "got {err:?}"
        );
        assert_eq!(log.get_cursor(), -1);
        let cmd = task432_add_node("node_a");
        let inverse = apply(&mut doc, &cmd).unwrap();
        log.record(&cmd, inverse);
        let err = log.redo(&mut doc).unwrap_err();
        assert!(
            matches!(err, LogicCommandError::JsonError(ref m) if m == "Nothing to redo"),
            "got {err:?}"
        );
        assert_eq!(log.get_cursor(), 0);
    }

    #[test]
    fn task432_record_after_undo_truncates_redo_branch() {
        let mut log = LogicOperationLog::new_const();
        let mut doc = empty_graph();
        for id in ["node_a", "node_b"] {
            let cmd = task432_add_node(id);
            let inverse = apply(&mut doc, &cmd).unwrap();
            log.record(&cmd, inverse);
        }
        log.undo(&mut doc).unwrap(); // removes node_b, cursor 0
        assert!(log.can_redo());
        let cmd = task432_add_node("node_c");
        let inverse = apply(&mut doc, &cmd).unwrap();
        log.record(&cmd, inverse);
        assert_eq!(log.get_log_size(), 2);
        assert_eq!(log.get_cursor(), 1);
        assert!(!log.can_redo());
        assert!(log.redo(&mut doc).is_err());
        assert_eq!(
            log.get_cursor(),
            1,
            "redo at end after truncation keeps cursor"
        );
        match &log.get_log()[1].forward {
            LogicCommand::AddNode { node_id, .. } => assert_eq!(node_id.as_str(), "node_c"),
            other => panic!("expected AddNode, got {other:?}"),
        }
    }

    #[test]
    fn task432_production_applier_batch_failure_restores_document() {
        // Applier atomicity (separate from cursor safety): the
        // production batch snapshots the document and restores it on
        // failure, so a partially applied batch leaves no trace.
        let mut doc = empty_graph();
        apply(&mut doc, &task432_add_node("keep")).unwrap();
        let before = task432_node_ids(&doc);
        let batch = LogicCommand::Batch {
            label: "partial".to_string(),
            commands: vec![task432_add_node("node_b"), task432_add_node("node_b")],
        };
        let err = apply(&mut doc, &batch).unwrap_err();
        assert!(
            matches!(err, LogicCommandError::BatchFailed { index: 1, .. }),
            "got {err:?}"
        );
        assert_eq!(task432_node_ids(&doc), before);
    }

    #[test]
    fn task432_production_applier_single_failure_leaves_document_unchanged() {
        let mut doc = empty_graph();
        doc.nodes.push(LogicNode {
            node_id: NodeId::new("node_a"),
            role: LogicNodeRole::Controller,
            node_type_id: NodeTypeId::new("controller.if"),
            field_values: serde_json::json!({"threshold": 0.5}),
            controller_id: None,
        });
        let err = apply(
            &mut doc,
            &LogicCommand::SetNodeField {
                node_id: NodeId::new("node_a"),
                field_path: vec!["missing".to_string()],
                value: serde_json::json!(1.0),
            },
        )
        .unwrap_err();
        assert!(
            matches!(err, LogicCommandError::JsonError(_)),
            "got {err:?}"
        );
        assert_eq!(
            doc.nodes[0].field_values,
            serde_json::json!({"threshold": 0.5})
        );
    }

    // ── RecipeImmutable guard tests ─────────────────────────────────────────

    fn builtin_graph() -> LogicGraphAsset {
        LogicGraphAsset {
            asset_id: "lga_recipe_jump".to_string(),
            logical_path: "recipes/platformer_jump".to_string(),
            version: 1,
            builtin: true,
            nodes: vec![LogicNode {
                node_id: NodeId::new("sensor_1"),
                role: LogicNodeRole::Sensor,
                node_type_id: NodeTypeId::new("sensor.key_pressed"),
                field_values: serde_json::json!({}),
                controller_id: None,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn add_node_rejected_on_builtin() {
        let mut doc = builtin_graph();
        let cmd = LogicCommand::AddNode {
            node_id: NodeId::new("node_new"),
            role: LogicNodeRole::Actuator,
            node_type_id: NodeTypeId::new("actuator.jump"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        let result = apply(&mut doc, &cmd);
        assert!(matches!(result, Err(LogicCommandError::RecipeImmutable(_))));
    }

    #[test]
    fn remove_node_rejected_on_builtin() {
        let mut doc = builtin_graph();
        let cmd = LogicCommand::RemoveNode {
            node_id: NodeId::new("sensor_1"),
        };
        let result = apply(&mut doc, &cmd);
        assert!(matches!(result, Err(LogicCommandError::RecipeImmutable(_))));
    }

    #[test]
    fn connect_ports_rejected_on_builtin() {
        let mut doc = builtin_graph();
        let cmd = LogicCommand::ConnectPorts {
            from_node: NodeId::new("sensor_1"),
            from_port: PortId::new("out"),
            to_node: NodeId::new("node_new"),
            to_port: PortId::new("in"),
        };
        let result = apply(&mut doc, &cmd);
        assert!(matches!(result, Err(LogicCommandError::RecipeImmutable(_))));
    }

    #[test]
    fn disconnect_ports_rejected_on_builtin() {
        let mut doc = builtin_graph();
        // No edge exists, but we should hit the builtin guard before the edge check
        let cmd = LogicCommand::DisconnectPorts {
            from_node: NodeId::new("sensor_1"),
            from_port: PortId::new("out"),
            to_node: NodeId::new("node_unknown"),
            to_port: PortId::new("in"),
        };
        let result = apply(&mut doc, &cmd);
        assert!(matches!(result, Err(LogicCommandError::RecipeImmutable(_))));
    }

    #[test]
    fn set_node_field_rejected_on_builtin() {
        let mut doc = builtin_graph();
        let cmd = LogicCommand::SetNodeField {
            node_id: NodeId::new("sensor_1"),
            field_path: vec!["key".to_string()],
            value: serde_json::json!("Space"),
        };
        let result = apply(&mut doc, &cmd);
        assert!(matches!(result, Err(LogicCommandError::RecipeImmutable(_))));
    }

    #[test]
    fn batch_rollback_on_builtin() {
        let mut doc = builtin_graph();
        let cmd = LogicCommand::Batch {
            label: "try mutating builtin".to_string(),
            commands: vec![LogicCommand::AddNode {
                node_id: NodeId::new("node_new"),
                role: LogicNodeRole::Actuator,
                node_type_id: NodeTypeId::new("actuator.jump"),
                field_values: serde_json::json!({}),
                controller_id: None,
            }],
        };
        let result = apply(&mut doc, &cmd);
        assert!(matches!(result, Err(LogicCommandError::RecipeImmutable(_))));
        // Batch is atomic — document must be unchanged
        assert_eq!(doc.nodes.len(), 1);
        assert_eq!(doc.nodes[0].node_id.as_str(), "sensor_1");
    }

    #[test]
    fn public_projection_matches_native_service_messages() {
        // TASK-797: the shared projection the graphic-session lane
        // and the native SceneService both emit. Messages are
        // byte-identical to `SemanticError::NotFound` /
        // `AlreadyExists` / `InvalidInput` for the same rejection.
        let missing = LogicPublicError::from_logic_command_error(&LogicCommandError::NodeNotFound(
            NodeId::new("ghost"),
        ));
        assert_eq!(missing.code(), crate::error_code::ErrorCode::NotFound);
        assert_eq!(missing.message(), "scene not found: ghost");
        assert_eq!(
            missing.error_object(),
            serde_json::json!({ "code": "not_found", "message": "scene not found: ghost" })
        );
        let duplicate = LogicPublicError::from_logic_command_error(
            &LogicCommandError::DuplicateNodeId(NodeId::new("sensor_move_right")),
        );
        assert_eq!(
            duplicate.code(),
            crate::error_code::ErrorCode::AlreadyExists
        );
        assert_eq!(
            duplicate.message(),
            "scene already exists: sensor_move_right"
        );
        // A wrapped batch failure keeps the full Display verbatim,
        // exactly like the native invalid_input mapping.
        let batched = LogicPublicError::from_logic_command_error(&LogicCommandError::BatchFailed {
            index: 1,
            source: Box::new(LogicCommandError::DuplicateNodeId(NodeId::new("n2"))),
        });
        assert_eq!(batched.code(), crate::error_code::ErrorCode::InvalidInput);
        assert_eq!(
            batched.message(),
            "batch failed at 1: duplicate node_id: NodeId(\"n2\")"
        );
        let invalid = LogicPublicError::invalid_input("bad command");
        assert_eq!(invalid.code(), crate::error_code::ErrorCode::InvalidInput);
        assert_eq!(invalid.message(), "bad command");
        let absent = LogicPublicError::not_found("logic_graphs/x.logic.json");
        assert_eq!(
            absent.message(),
            "scene not found: logic_graphs/x.logic.json"
        );
    }
}
