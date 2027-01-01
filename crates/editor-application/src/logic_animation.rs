//! Semantic logic-graph and animation authoring operations (TASK-193).
//!
//! Logic graphs are `editor_model::LogicGraphAsset` bodies stored at
//! `logic_graphs/<logical>.logic.json` (the GUI persistence layout,
//! `editor-bevy` `persistence::logic_graph_path`) and mutated through
//! the model's own `logic_operation_log::apply`, which returns the
//! mechanical inverse of every command — the same inverse the GUI
//! session's `LogicOperationLog` records for undo. The native service
//! is stateless, so no history is kept here: each mutation returns
//! its inverse in the result envelope, and applying the inverses in
//! reverse order (via [`SceneService::apply_logic_command`]) restores
//! the stored bytes exactly. That is the undo mechanism reachable
//! from the native session; the GUI's own undo history stays in the
//! `editor-bevy` session and is not claimed here.
//!
//! Connection validation reuses the model's `validate_logic_graph`
//! (duplicate ids, dangling endpoints, port-type pairing, cycles,
//! controller refs) against a descriptor catalog mirroring
//! `editor-bevy`'s `seed_builtin_evaluators` field-for-field — the
//! same metadata pattern `frontend/logicNodeFields.ts` already uses
//! for field specs. Evaluators and runtime dispatch stay in
//! `editor-bevy`; this crate only validates authored data. There is
//! no parallel logic or animation engine.
//!
//! Animation clips are scene-level data in
//! `SceneDocument.extension_data["animation_clips"]`
//! (`editor_model::animation_clip`), edited through the model's own
//! upsert/remove/rename helpers and `AnimationClip::validate`.
//! Rename goes through the model's `rename_animation_clip_cascade`
//! (TASK-412) and remove/assign through `remove_animation_clip_cascade`
//! / `assign_animation_clip` (TASK-419), the same document operations
//! the GUI WASM bridge delegates to, so GUI and SDK/CLI/MCP clip
//! operations propagate entity and instance bindings identically:
//! delete unbinds every `Sprite2D.clip` binding (with its
//! `clip_auto_play`) and reports the linked entities/instances,
//! assign writes `clip` + `clip_auto_play` together (clearing
//! removes both) and requires a defined clip.
//! Assigning a clip writes `editor.Sprite2D` values `clip` (absent
//! key = no clip, mirroring the preview runtime). The model has no
//! clip-transition concept: switching clips at runtime is the
//! `actuator.set_animation` node's job, so transitions are a
//! declared exception, not invented data.
//!
//! Error mapping onto the shared [`SemanticError`] codes mirrors
//! TASK-192: missing graph/scene/entity/node/clip → `not_found`;
//! duplicate graph/node/clip → `already_exists`; unknown node type,
//! invalid clip, invalid connection (port type, cycle), missing
//! Sprite2D → `invalid_input` (the GUI surfaces the same rejections
//! as command/validation errors).

use editor_model::animation_clip::{
    AnimClipPublicError, AnimationClip, AnimationMarker, AtlasRect, ClipAssignReport,
    ClipDeleteError, ClipDeleteReport, ClipLoadDiagnostic, ClipRenameError, ClipRenameReport,
};
use editor_model::component::ComponentInstance;
use editor_model::ids::StableId;
use editor_model::logic_graph::{
    LogicGraphAsset, LogicNode, LogicNodeRole, NodeId, NodeTypeId, PortId,
};
use editor_model::logic_operation_log::{LogicCommand, LogicCommandError, LogicPublicError};
use editor_model::logic_registry::{
    LogicNodeRegistry, NodeDescriptor, NodeEvaluator, PortSpec, PortValueType,
};
use editor_model::logic_validation::{LogicValidationIssue, LogicValidationIssueCode};
use editor_model::ports::{ProjectStore as _, ReconcileBase};
use editor_model::runtime::PortValue;
use editor_model::scene_asset_catalog::{
    mint_asset_id, normalize_logical_path, random_hex_8, validate_logical_path,
};
use serde::Serialize;
use serde_json::{Value, json};

use crate::adapters::filesystem::{CreateOutcome, ReplaceOutcome, SystemClock, content_revision};
use crate::scene_service::{SceneInfo, SceneService, SemanticError};

/// Directory holding Logic Graph bodies (mirrors `LOGIC_GRAPHS_DIR`).
pub const LOGIC_GRAPHS_DIR: &str = "logic_graphs";

/// Component type id of an entity's logic binding.
pub const LOGIC_BINDING_TYPE_ID: &str = "editor.LogicBinding";

/// Identity summary of one stored Logic Graph body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogicGraphInfo {
    /// Stable asset identifier minted/stored in the body.
    pub asset_id: String,
    /// Normalized logical project path.
    pub logical_path: String,
    /// Store path of the body (`logic_graphs/<logical>.logic.json`).
    pub path: String,
    /// SHA-256 hex digest of the stored body bytes.
    pub revision: String,
    /// Body version.
    pub version: u32,
    /// Whether the body is a built-in (immutable) recipe.
    pub builtin: bool,
    /// Number of nodes defined in the body.
    pub node_count: usize,
    /// Number of edges defined in the body.
    pub edge_count: usize,
    /// Stored byte length.
    pub size_bytes: usize,
}

/// One catalog row derived from a stored Logic Graph body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogicGraphCatalogRow {
    /// Stable asset identifier from the body.
    pub asset_id: String,
    /// Normalized logical project path from the body.
    pub logical_path: String,
    /// Current body version.
    pub current_version: u32,
    /// Whether the body is a built-in recipe.
    pub builtin: bool,
}

fn not_found(id: &str) -> SemanticError {
    SemanticError::NotFound(id.to_string())
}

fn invalid(message: String) -> SemanticError {
    SemanticError::InvalidInput(message)
}

/// Lift the shared anim-clip public projection (TASK-795,
/// `editor_model::AnimClipPublicError`) onto the `SemanticError`
/// vocabulary CLI/MCP wrap — the same single mapping the
/// graphic-session animation lane emits, so both surfaces name
/// the same cause with byte-identical messages.
fn anim_public_error(error: AnimClipPublicError) -> SemanticError {
    match error {
        AnimClipPublicError::NotFound(id) => not_found(&id),
        AnimClipPublicError::InvalidInput(message) => invalid(message),
    }
}

/// Canonical stored form of a Logic Graph body: pretty JSON plus a
/// final newline, the native counterpart of the canonical scene bytes.
pub fn canonical_graph_bytes(doc: &LogicGraphAsset) -> Vec<u8> {
    let mut text = serde_json::to_string_pretty(doc).expect("a LogicGraphAsset always serializes");
    text.push('\n');
    text.into_bytes()
}

fn logic_store_path(logical_path: &str) -> String {
    format!("{LOGIC_GRAPHS_DIR}/{logical_path}.logic.json")
}

/// Stateless stand-in evaluator: validation only reads descriptors,
/// never dispatches (evaluation stays in `editor-bevy`).
struct DescriptorOnlyEvaluator;

impl NodeEvaluator for DescriptorOnlyEvaluator {
    fn evaluate(&self, _node: &LogicNode, _inputs: &[PortValue]) -> Vec<PortValue> {
        Vec::new()
    }
}

fn port(id: &str, value_type: PortValueType, display_name: &str) -> PortSpec {
    PortSpec {
        port_id: id.to_string(),
        value_type,
        display_name: display_name.to_string(),
    }
}

/// Built-in node descriptor catalog, mirroring `editor-bevy`'s
/// `seed_builtin_evaluators` field-for-field (node type, role,
/// display name, category, input/output ports). Keep in sync when
/// the runtime seeding changes.
pub fn builtin_node_descriptors() -> Vec<NodeDescriptor> {
    use PortValueType::{Action, Bool, Float};
    let spec = |node_type_id: &str,
                role: LogicNodeRole,
                display_name: &str,
                inputs: Vec<PortSpec>,
                outputs: Vec<PortSpec>| NodeDescriptor {
        node_type_id: NodeTypeId::new(node_type_id),
        role,
        display_name: display_name.to_string(),
        category: match role {
            LogicNodeRole::Sensor => "sensor".to_string(),
            LogicNodeRole::Controller => "controller".to_string(),
            LogicNodeRole::Actuator => "actuator".to_string(),
        },
        inputs,
        outputs,
    };
    vec![
        spec(
            "controller.if",
            LogicNodeRole::Controller,
            "If",
            vec![
                port("condition", Bool, "Condition"),
                port("then", Action, "Then"),
                port("else", Action, "Else"),
            ],
            vec![port("done", Action, "Done")],
        ),
        spec(
            "controller.and",
            LogicNodeRole::Controller,
            "And",
            vec![port("a", Bool, "A"), port("b", Bool, "B")],
            vec![port("out", Bool, "Out")],
        ),
        spec(
            "sensor.always",
            LogicNodeRole::Sensor,
            "Always",
            vec![],
            vec![port("tick", Bool, "Tick")],
        ),
        spec(
            "actuator.translate",
            LogicNodeRole::Actuator,
            "Set Position",
            vec![port("trigger", Action, "Trigger")],
            vec![port("done", Action, "Done")],
        ),
        spec(
            "sensor.key_pressed",
            LogicNodeRole::Sensor,
            "Key Pressed",
            vec![],
            vec![port("pressed", Action, "Pressed")],
        ),
        spec(
            "controller.gate",
            LogicNodeRole::Controller,
            "Gate",
            vec![
                port("condition", Bool, "Condition"),
                port("trigger", Action, "Trigger"),
            ],
            vec![port("out", Action, "Out")],
        ),
        spec(
            "actuator.apply_impulse",
            LogicNodeRole::Actuator,
            "Apply Impulse",
            vec![port("activate", Action, "Activate")],
            vec![port("done", Action, "Done")],
        ),
        spec(
            "actuator.set_velocity",
            LogicNodeRole::Actuator,
            "Set Velocity",
            vec![port("trigger", Action, "Trigger")],
            vec![port("done", Action, "Done")],
        ),
        spec(
            "sensor.collision",
            LogicNodeRole::Sensor,
            "Collision",
            vec![],
            vec![port("collision", Float, "Collision")],
        ),
        spec(
            "controller.compare",
            LogicNodeRole::Controller,
            "Compare",
            vec![port("a", Float, "A")],
            vec![port("result", Action, "Result")],
        ),
        spec(
            "actuator.modify_health",
            LogicNodeRole::Actuator,
            "Modify Health",
            vec![port("apply", Action, "Apply")],
            vec![port("done", Action, "Done")],
        ),
        spec(
            "sensor.proximity",
            LogicNodeRole::Sensor,
            "Proximity",
            vec![],
            vec![port("distance", Float, "Distance")],
        ),
        spec(
            "actuator.emit_signal",
            LogicNodeRole::Actuator,
            "Emit Signal",
            vec![port("trigger", Action, "Trigger")],
            vec![port("done", Action, "Done")],
        ),
        spec(
            "sensor.animation_marker",
            LogicNodeRole::Sensor,
            "Animation Marker",
            vec![],
            vec![port("fired", Action, "Fired")],
        ),
        spec(
            "actuator.set_animation",
            LogicNodeRole::Actuator,
            "Set Animation",
            vec![port("trigger", Action, "Trigger")],
            vec![port("done", Action, "Done")],
        ),
    ]
}

/// Registry carrying only the built-in descriptors, for
/// `validate_logic_graph` (the model's own validation).
fn validation_registry() -> LogicNodeRegistry {
    let mut registry = LogicNodeRegistry::new();
    for descriptor in builtin_node_descriptors() {
        registry.register_builtin(Box::new(DescriptorOnlyEvaluator), descriptor);
    }
    registry
}

/// Lift the shared logic public projection (TASK-797,
/// `editor_model::LogicPublicError`) onto the `SemanticError`
/// vocabulary CLI/MCP wrap — the same single mapping the
/// graphic-session logic lane emits, so both surfaces name the
/// same cause with byte-identical messages.
fn logic_public_error(error: LogicPublicError) -> SemanticError {
    match error {
        LogicPublicError::NotFound(id) => not_found(&id),
        LogicPublicError::AlreadyExists(id) => SemanticError::AlreadyExists(id),
        LogicPublicError::InvalidInput(message) => invalid(message),
    }
}

fn from_logic_error(error: LogicCommandError) -> SemanticError {
    logic_public_error(LogicPublicError::from_logic_command_error(&error))
}

/// Issues introduced by a candidate document relative to `before`,
/// restricted to the codes a *connection* can be responsible for
/// (port-type pairing and cycles). Pre-existing issues elsewhere in
/// the graph (e.g. a dangling controller ref) never block connecting.
fn new_connection_issues(
    before: &LogicGraphAsset,
    candidate: &LogicGraphAsset,
) -> Vec<LogicValidationIssue> {
    let registry = validation_registry();
    let before_keys: Vec<(LogicValidationIssueCode, String)> =
        editor_model::logic_validation::validate_logic_graph(before, &registry)
            .into_iter()
            .map(|issue| (issue.code, issue.message))
            .collect();
    editor_model::logic_validation::validate_logic_graph(candidate, &registry)
        .into_iter()
        .filter(|issue| {
            matches!(
                issue.code,
                LogicValidationIssueCode::InvalidPortType | LogicValidationIssueCode::Cycle
            ) && !before_keys.contains(&(issue.code.clone(), issue.message.clone()))
        })
        .collect()
}

impl SceneService {
    // ── Logic Graph documents ──────────────────────────────────────────

    pub(crate) fn read_graph_document(
        &self,
        logical_path: &str,
    ) -> Result<(Vec<u8>, LogicGraphAsset), SemanticError> {
        let store_path = logic_store_path(logical_path);
        let bytes = self
            .store()
            .read(&store_path)
            .map_err(SemanticError::from_store)?;
        let doc = serde_json::from_slice(&bytes).map_err(|e| {
            invalid(format!(
                "logic graph {logical_path} is not valid editor JSON: {e}"
            ))
        })?;
        Ok((bytes, doc))
    }

    fn graph_info(logical_path: &str, bytes: &[u8], doc: &LogicGraphAsset) -> LogicGraphInfo {
        LogicGraphInfo {
            asset_id: doc.asset_id.clone(),
            logical_path: logical_path.to_string(),
            path: logic_store_path(logical_path),
            revision: content_revision(bytes),
            version: doc.version,
            builtin: doc.builtin,
            node_count: doc.nodes.len(),
            edge_count: doc.edges.len(),
            size_bytes: bytes.len(),
        }
    }

    /// Read-modify-write one Logic Graph body under the same
    /// optimistic revision guard as scenes (optional caller guard,
    /// else the revision read at operation start). The closure
    /// returns the model's inverse command alongside its result.
    fn mutate_graph<T>(
        &self,
        logical_path: &str,
        expected_revision: Option<&str>,
        apply: impl FnOnce(&mut LogicGraphAsset) -> Result<(T, LogicCommand), SemanticError>,
    ) -> Result<(LogicGraphInfo, T, LogicCommand), SemanticError> {
        let logical = normalize_logical_path(logical_path);
        let (bytes, mut doc) = self.read_graph_document(&logical)?;
        let read_revision = content_revision(&bytes);
        let expected = expected_revision
            .map(str::to_string)
            .unwrap_or_else(|| read_revision.clone());
        let (result, inverse) = apply(&mut doc)?;
        let new_bytes = canonical_graph_bytes(&doc);
        let store_path = logic_store_path(&logical);
        // TASK-426: reconcile an uncertain commit by re-reading
        // stored state before any retry/revision bookkeeping.
        match self.reconcile_replace(
            &store_path,
            &new_bytes,
            ReconcileBase::Guarded(Some(&expected)),
            self.store()
                .replace_if_revision(&store_path, Some(&expected), &new_bytes),
        )? {
            ReplaceOutcome::Written => Ok((
                Self::graph_info(&logical, &new_bytes, &doc),
                result,
                inverse,
            )),
            ReplaceOutcome::RevisionConflict { actual } => Err(SemanticError::RevisionConflict {
                path: store_path,
                expected,
                actual,
            }),
        }
    }

    /// Create an empty Logic Graph body (GUI
    /// `create_logic_graph_asset`): mints the asset id, version 1,
    /// not built-in. Duplicate logical path is `already_exists`.
    pub fn create_logic_graph(&self, logical_path: &str) -> Result<LogicGraphInfo, SemanticError> {
        let logical = normalize_logical_path(logical_path);
        validate_logical_path(&logical).map_err(|e| invalid(e.to_string()))?;
        let store_path = logic_store_path(&logical);
        if self
            .store()
            .exists(&store_path)
            .map_err(SemanticError::from_store)?
        {
            return Err(SemanticError::AlreadyExists(logical.clone()));
        }
        let asset_id = mint_asset_id(&SystemClock, &random_hex_8(&SystemClock));
        let doc = LogicGraphAsset {
            asset_id,
            logical_path: logical.clone(),
            version: 1,
            ..Default::default()
        };
        let bytes = canonical_graph_bytes(&doc);
        match self
            .store()
            .create_new(&store_path, &bytes)
            .map_err(SemanticError::from_store)?
        {
            CreateOutcome::Created => Ok(Self::graph_info(&logical, &bytes, &doc)),
            CreateOutcome::AlreadyExists => Err(SemanticError::AlreadyExists(logical)),
        }
    }

    /// Reopen a Logic Graph body: identity summary plus the document.
    pub fn open_logic_graph(
        &self,
        logical_path: &str,
    ) -> Result<(LogicGraphInfo, LogicGraphAsset), SemanticError> {
        let logical = normalize_logical_path(logical_path);
        let (bytes, doc) = self.read_graph_document(&logical)?;
        let info = Self::graph_info(&logical, &bytes, &doc);
        Ok((info, doc))
    }

    /// Catalog rows derived from the stored Logic Graph bodies under
    /// `logic_graphs/` (the native catalog source, mirroring
    /// `list_scene_assets`), sorted by logical path.
    pub fn list_logic_graphs(&self) -> Result<Vec<LogicGraphCatalogRow>, SemanticError> {
        let entries = self
            .store()
            .list(LOGIC_GRAPHS_DIR)
            .map_err(SemanticError::from_store)?;
        let mut rows = Vec::new();
        for entry in entries {
            if !entry.path.ends_with(".logic.json") {
                continue;
            }
            let bytes = self
                .store()
                .read(&entry.path)
                .map_err(SemanticError::from_store)?;
            let doc: LogicGraphAsset = serde_json::from_slice(&bytes).map_err(|e| {
                invalid(format!(
                    "logic graph {} is not valid editor JSON: {e}",
                    entry.path
                ))
            })?;
            rows.push(LogicGraphCatalogRow {
                asset_id: doc.asset_id.clone(),
                logical_path: doc.logical_path.clone(),
                current_version: doc.version,
                builtin: doc.builtin,
            });
        }
        rows.sort_by(|a, b| a.logical_path.cmp(&b.logical_path));
        Ok(rows)
    }

    /// Node types this service can author: the built-in descriptor
    /// catalog (mirrors the runtime seeding; see module docs).
    pub fn list_logic_node_types(&self) -> Vec<NodeDescriptor> {
        builtin_node_descriptors()
    }

    /// Validate one stored Logic Graph with the model's own
    /// `validate_logic_graph` (read-only; empty issues = valid).
    pub fn validate_logic_graph(
        &self,
        logical_path: &str,
    ) -> Result<Vec<LogicValidationIssue>, SemanticError> {
        let logical = normalize_logical_path(logical_path);
        let (_, doc) = self.read_graph_document(&logical)?;
        let registry = validation_registry();
        Ok(editor_model::logic_validation::validate_logic_graph(
            &doc, &registry,
        ))
    }

    /// Apply one model `LogicCommand` verbatim (the inverse-replay
    /// path for undo, and the GUI processor's own command shape).
    /// Returns the model's mechanical inverse. A `Batch` is atomic
    /// via the model's snapshot semantics.
    pub fn apply_logic_command(
        &self,
        logical_path: &str,
        command: &LogicCommand,
        expected_revision: Option<&str>,
    ) -> Result<(LogicGraphInfo, LogicCommand), SemanticError> {
        let (info, (), inverse) = self.mutate_graph(logical_path, expected_revision, |doc| {
            let inverse =
                editor_model::logic_operation_log::apply(doc, command).map_err(from_logic_error)?;
            Ok(((), inverse))
        })?;
        Ok((info, inverse))
    }

    /// Add a node of a known built-in type (GUI `AddNode`): the role
    /// comes from the descriptor catalog, unknown types are
    /// `invalid_input`, duplicate node ids `already_exists`.
    /// `rust-controller` nodes take a `controller_id` instead and
    /// carry the Controller role (no descriptor; port validation
    /// skips them exactly as the model validator does).
    #[allow(clippy::too_many_arguments)]
    pub fn add_logic_node(
        &self,
        logical_path: &str,
        node_id: &str,
        node_type_id: &str,
        field_values: Value,
        controller_id: Option<&str>,
        expected_revision: Option<&str>,
    ) -> Result<(LogicGraphInfo, LogicNode, LogicCommand), SemanticError> {
        let role = if node_type_id == "rust-controller" {
            if controller_id.map(str::trim).unwrap_or("").is_empty() {
                return Err(invalid(
                    "rust-controller node requires a controller_id".to_string(),
                ));
            }
            LogicNodeRole::Controller
        } else {
            builtin_node_descriptors()
                .into_iter()
                .find(|d| d.node_type_id.as_str() == node_type_id)
                .map(|d| d.role)
                .ok_or_else(|| invalid(format!("Unknown node type: {node_type_id}")))?
        };
        let command = LogicCommand::AddNode {
            node_id: NodeId::new(node_id),
            role,
            node_type_id: NodeTypeId::new(node_type_id),
            field_values: if field_values.is_null() {
                json!({})
            } else {
                field_values
            },
            controller_id: controller_id.map(str::to_string),
        };
        let (info, node, inverse) = self.mutate_graph(logical_path, expected_revision, |doc| {
            let inverse = editor_model::logic_operation_log::apply(doc, &command)
                .map_err(from_logic_error)?;
            let node = doc
                .nodes
                .iter()
                .find(|n| n.node_id.as_str() == node_id)
                .cloned()
                .ok_or_else(|| not_found(node_id))?;
            Ok((node, inverse))
        })?;
        Ok((info, node, inverse))
    }

    /// Remove a node (GUI `RemoveNode`); unknown nodes are
    /// `not_found`. Mirrors the model: edges touching the node are
    /// dropped too, and the returned inverse re-adds the node only
    /// (the model's own inverse — dropped edges are not restored).
    pub fn remove_logic_node(
        &self,
        logical_path: &str,
        node_id: &str,
        expected_revision: Option<&str>,
    ) -> Result<(LogicGraphInfo, LogicNode, LogicCommand), SemanticError> {
        let command = LogicCommand::RemoveNode {
            node_id: NodeId::new(node_id),
        };
        self.mutate_graph(logical_path, expected_revision, |doc| {
            let removed = doc
                .nodes
                .iter()
                .find(|n| n.node_id.as_str() == node_id)
                .cloned()
                .ok_or_else(|| not_found(node_id))?;
            let inverse = editor_model::logic_operation_log::apply(doc, &command)
                .map_err(from_logic_error)?;
            Ok((removed, inverse))
        })
    }

    /// Set one node field by dotted path (GUI `SetNodeField`):
    /// unknown node is `not_found`, missing field `invalid_input`.
    /// Returns the old value (the inverse payload).
    pub fn set_logic_node_field(
        &self,
        logical_path: &str,
        node_id: &str,
        field_path: &str,
        value: Value,
        expected_revision: Option<&str>,
    ) -> Result<(LogicGraphInfo, Value, LogicCommand), SemanticError> {
        let path: Vec<String> = field_path.split('.').map(str::to_string).collect();
        let command = LogicCommand::SetNodeField {
            node_id: NodeId::new(node_id),
            field_path: path,
            value,
        };
        self.mutate_graph(logical_path, expected_revision, |doc| {
            let inverse = editor_model::logic_operation_log::apply(doc, &command)
                .map_err(Self::from_logic_field_error)?;
            let LogicCommand::SetNodeField {
                value: old_value, ..
            } = &inverse
            else {
                return Err(invalid("internal: inverse is not SetNodeField".to_string()));
            };
            Ok((old_value.clone(), inverse))
        })
    }

    fn from_logic_field_error(error: LogicCommandError) -> SemanticError {
        // TASK-797: same shared projection. `SetNodeField` apply
        // only ever yields `NodeNotFound` / `JsonError`, so the
        // projection's `AlreadyExists` arm is unreachable here and
        // every reachable mapping stays byte-identical.
        logic_public_error(LogicPublicError::from_logic_command_error(&error))
    }

    /// Connect two ports (GUI `ConnectPorts`), with the model's
    /// validation applied to the candidate graph: unknown nodes are
    /// `not_found`; a new port-type mismatch or cycle is
    /// `invalid_input`. Reconnecting an existing edge succeeds as a
    /// no-op, exactly as the model's `apply` treats duplicates.
    #[allow(clippy::too_many_arguments)]
    pub fn connect_logic_ports(
        &self,
        logical_path: &str,
        from_node: &str,
        from_port: &str,
        to_node: &str,
        to_port: &str,
        expected_revision: Option<&str>,
    ) -> Result<(LogicGraphInfo, LogicCommand), SemanticError> {
        let command = LogicCommand::ConnectPorts {
            from_node: NodeId::new(from_node),
            from_port: PortId::new(from_port),
            to_node: NodeId::new(to_node),
            to_port: PortId::new(to_port),
        };
        self.mutate_graph(logical_path, expected_revision, |doc| {
            if !doc.nodes.iter().any(|n| n.node_id.as_str() == from_node) {
                return Err(not_found(from_node));
            }
            if !doc.nodes.iter().any(|n| n.node_id.as_str() == to_node) {
                return Err(not_found(to_node));
            }
            let mut candidate = doc.clone();
            editor_model::logic_operation_log::apply(&mut candidate, &command)
                .map_err(from_logic_error)?;
            if let Some(issue) = new_connection_issues(doc, &candidate).into_iter().next() {
                return Err(invalid(format!("invalid connection: {}", issue.message)));
            }
            let inverse = editor_model::logic_operation_log::apply(doc, &command)
                .map_err(from_logic_error)?;
            Ok(((), inverse))
        })
        .map(|(info, (), inverse)| (info, inverse))
    }

    /// Disconnect two ports (GUI `DisconnectPorts`): unknown nodes
    /// are `not_found`; a missing edge is a successful no-op with
    /// `removed == false`, mirroring the model's `apply`. Returns
    /// the inverse alongside.
    #[allow(clippy::too_many_arguments)]
    pub fn disconnect_logic_ports(
        &self,
        logical_path: &str,
        from_node: &str,
        from_port: &str,
        to_node: &str,
        to_port: &str,
        expected_revision: Option<&str>,
    ) -> Result<(LogicGraphInfo, bool, LogicCommand), SemanticError> {
        let command = LogicCommand::DisconnectPorts {
            from_node: NodeId::new(from_node),
            from_port: PortId::new(from_port),
            to_node: NodeId::new(to_node),
            to_port: PortId::new(to_port),
        };
        self.mutate_graph(logical_path, expected_revision, |doc| {
            if !doc.nodes.iter().any(|n| n.node_id.as_str() == from_node) {
                return Err(not_found(from_node));
            }
            if !doc.nodes.iter().any(|n| n.node_id.as_str() == to_node) {
                return Err(not_found(to_node));
            }
            let removed = doc.edges.iter().any(|e| {
                e.from_node.as_str() == from_node
                    && e.from_port.as_str() == from_port
                    && e.to_node.as_str() == to_node
                    && e.to_port.as_str() == to_port
            });
            let inverse = editor_model::logic_operation_log::apply(doc, &command)
                .map_err(from_logic_error)?;
            Ok((removed, inverse))
        })
    }

    // ── Entity binding ─────────────────────────────────────────────────

    /// Bind a stored Logic Graph to one scene entity: writes (or
    /// replaces) the entity's `editor.LogicBinding` component with
    /// `{asset_id, version}` at the graph's current version — the
    /// model's `editor_logic_binding_component` projection. Missing
    /// graph or entity is `not_found`. Returns the written component
    /// and the component it replaced (`None` when newly attached),
    /// which together are the undo payload.
    pub fn bind_logic_to_entity(
        &self,
        path: &str,
        entity_id: &str,
        logical_path: &str,
        expected_revision: Option<&str>,
    ) -> Result<(SceneInfo, ComponentInstance, Option<ComponentInstance>), SemanticError> {
        let logical = normalize_logical_path(logical_path);
        let (_, graph) = self.read_graph_document(&logical)?;
        let component = ComponentInstance {
            type_id: editor_model::schema::ComponentTypeId::new(LOGIC_BINDING_TYPE_ID),
            values: json!({
                "asset_id": graph.asset_id,
                "version": graph.version,
            }),
        };
        self.mutate_scene(path, expected_revision, |doc| {
            let stable = StableId::new(entity_id);
            let entity = doc
                .entities
                .iter_mut()
                .find(|e| e.id == stable)
                .ok_or_else(|| not_found(entity_id))?;
            let previous = match entity
                .components
                .iter_mut()
                .find(|c| c.type_id == LOGIC_BINDING_TYPE_ID)
            {
                Some(existing) => {
                    let old = existing.clone();
                    existing.values = component.values.clone();
                    Some(old)
                }
                None => {
                    entity.components.push(component.clone());
                    None
                }
            };
            Ok((component, previous))
        })
        .map(|(info, (component, previous))| (info, component, previous))
    }

    /// Remove an entity's `editor.LogicBinding` component(s).
    /// Absent binding is a successful no-op (`removed` empty),
    /// mirroring GUI `RemoveComponent`. Returns the removed
    /// components (the undo payload: re-bind to restore).
    pub fn unbind_logic_from_entity(
        &self,
        path: &str,
        entity_id: &str,
        expected_revision: Option<&str>,
    ) -> Result<(SceneInfo, Vec<ComponentInstance>), SemanticError> {
        self.mutate_scene(path, expected_revision, |doc| {
            let stable = StableId::new(entity_id);
            let entity = doc
                .entities
                .iter_mut()
                .find(|e| e.id == stable)
                .ok_or_else(|| not_found(entity_id))?;
            let mut removed = Vec::new();
            let mut kept = Vec::new();
            for component in entity.components.drain(..) {
                if component.type_id == LOGIC_BINDING_TYPE_ID {
                    removed.push(component);
                } else {
                    kept.push(component);
                }
            }
            entity.components = kept;
            Ok(removed)
        })
    }

    // ── Animation clips (scene-level) ──────────────────────────────────

    /// All animation clips stored with a scene (empty when none).
    pub fn list_animation_clips(&self, path: &str) -> Result<Vec<AnimationClip>, SemanticError> {
        let (_, doc) = self.read_scene(path)?;
        Ok(doc.animation_clips())
    }

    /// Animation clips plus one diagnostic per corrupt entry
    /// (TASK-822/E3-01 negative control): a broken clip names its
    /// index, id and field while sibling clips stay listed — the
    /// list is never silently emptied by one bad entry.
    pub fn list_animation_clips_with_diagnostics(
        &self,
        path: &str,
    ) -> Result<(Vec<AnimationClip>, Vec<ClipLoadDiagnostic>), SemanticError> {
        let (_, doc) = self.read_scene(path)?;
        Ok(doc.animation_clips_with_diagnostics())
    }

    /// Create or replace one animation clip (the model's
    /// `upsert_animation_clip` semantics): invalid clips are
    /// `invalid_input` with the model's own validation message and
    /// write nothing. Returns the stored clip and the clip it
    /// replaced (`None` when new) — the undo payload.
    pub fn upsert_animation_clip(
        &self,
        path: &str,
        clip: AnimationClip,
        expected_revision: Option<&str>,
    ) -> Result<(SceneInfo, AnimationClip, Option<AnimationClip>), SemanticError> {
        clip.validate()
            .map_err(|e| anim_public_error(AnimClipPublicError::invalid_input(e)))?;
        self.mutate_scene(path, expected_revision, |doc| {
            let previous = doc.animation_clip(&clip.name);
            doc.upsert_animation_clip(clip.clone());
            Ok((clip, previous))
        })
        .map(|(info, (clip, previous))| (info, clip, previous))
    }

    /// Remove one animation clip by name (TASK-82 delete semantics)
    /// with its bindings, via the model's shared cascade (TASK-419):
    /// the definition is removed and every by-name binding in the
    /// scene document — entity `editor.Sprite2D` `clip` values (with
    /// `clip_auto_play`), Scene Instance components and
    /// `editor.Sprite2D.clip` overrides — is unbound in the same
    /// mutation, exactly as the GUI bridge does; no binding dangles.
    /// Unknown clips are `not_found`. Returns the cascade report:
    /// the removed clip plus the linked entities/instances and each
    /// linked entity's previous auto-play — the undo payload
    /// (re-upsert the clip and re-assign the linked entities).
    pub fn remove_animation_clip(
        &self,
        path: &str,
        name: &str,
        expected_revision: Option<&str>,
    ) -> Result<(SceneInfo, ClipDeleteReport), SemanticError> {
        self.mutate_scene(path, expected_revision, |doc| {
            doc.remove_animation_clip_cascade(name)
                .map_err(|error| match error {
                    ClipDeleteError::NotFound(name) => not_found(&name),
                })
        })
    }

    /// Rename one animation clip (TASK-94) with its bindings, via the
    /// model's shared cascade (TASK-412): the definition keeps its
    /// content and position, and every by-name binding in the scene
    /// document — entity `editor.Sprite2D` `clip` values, Scene
    /// Instance components and `editor.Sprite2D.clip` overrides —
    /// follows in the same mutation, exactly as the GUI bridge does.
    /// Unknown old name is `not_found`, a taken new name is
    /// `already_exists`, an empty new name is `invalid_input`;
    /// renaming to the same name is a no-op (`renamed == false`).
    /// Returns the cascade report; renaming back with the inverse
    /// pair is the undo and restores the stored bytes exactly.
    pub fn rename_animation_clip(
        &self,
        path: &str,
        old_name: &str,
        new_name: &str,
        expected_revision: Option<&str>,
    ) -> Result<(SceneInfo, ClipRenameReport), SemanticError> {
        self.mutate_scene(path, expected_revision, |doc| {
            doc.rename_animation_clip_cascade(old_name, new_name)
                .map_err(|error| match error {
                    ClipRenameError::EmptyName => invalid(error.to_string()),
                    ClipRenameError::NotFound(name) => not_found(&name),
                    ClipRenameError::AlreadyExists(name) => SemanticError::AlreadyExists(name),
                })
        })
    }

    /// Add one timed marker to a clip (TASK-60 authored data):
    /// unknown clip is `not_found`; duplicate marker names and
    /// markers outside the clip cycle are `invalid_input` via the
    /// model's `validate`. Returns the updated clip.
    pub fn add_animation_marker(
        &self,
        path: &str,
        clip_name: &str,
        marker: AnimationMarker,
        expected_revision: Option<&str>,
    ) -> Result<(SceneInfo, AnimationClip), SemanticError> {
        self.mutate_scene(path, expected_revision, |doc| {
            let mut clips = doc.animation_clips();
            let clip = clips
                .iter_mut()
                .find(|c| c.name == clip_name)
                .ok_or_else(|| not_found(clip_name))?;
            clip.markers.push(marker);
            clip.validate()
                .map_err(|e| anim_public_error(AnimClipPublicError::invalid_input(e)))?;
            let updated = clip.clone();
            doc.set_animation_clips(clips);
            Ok(updated)
        })
    }

    /// Remove one timed marker from a clip: unknown clip or marker
    /// is `not_found`. Returns the updated clip.
    pub fn remove_animation_marker(
        &self,
        path: &str,
        clip_name: &str,
        marker_name: &str,
        expected_revision: Option<&str>,
    ) -> Result<(SceneInfo, AnimationClip), SemanticError> {
        self.mutate_scene(path, expected_revision, |doc| {
            let mut clips = doc.animation_clips();
            let clip = clips
                .iter_mut()
                .find(|c| c.name == clip_name)
                .ok_or_else(|| not_found(clip_name))?;
            if !clip.markers.iter().any(|m| m.name == marker_name) {
                return Err(not_found(marker_name));
            }
            clip.markers.retain(|m| m.name != marker_name);
            let updated = clip.clone();
            doc.set_animation_clips(clips);
            Ok(updated)
        })
    }

    /// TASK-822/E3-01 frame-edit ops. Each returns the updated clip
    /// plus the clip it replaced (the undo payload: re-upserting the
    /// previous clip restores order, exposures, loop and markers
    /// exactly, with siblings untouched). Unknown clip is
    /// `not_found`; out-of-range frames/exposures and clips left
    /// invalid by the edit (e.g. a marker pushed outside a shrunken
    /// cycle) are `invalid_input` naming clip and field, and write
    /// nothing.
    fn mutate_one_clip(
        &self,
        path: &str,
        clip_name: &str,
        expected_revision: Option<&str>,
        apply: impl FnOnce(&mut AnimationClip) -> Result<(), String>,
    ) -> Result<(SceneInfo, AnimationClip, AnimationClip), SemanticError> {
        self.mutate_scene(path, expected_revision, |doc| {
            let mut clips = doc.animation_clips();
            let clip = clips
                .iter_mut()
                .find(|c| c.name == clip_name)
                .ok_or_else(|| not_found(clip_name))?;
            let previous = clip.clone();
            apply(clip).map_err(|e| invalid(e))?;
            clip.validate()
                .map_err(|e| anim_public_error(AnimClipPublicError::invalid_input(e)))?;
            let updated = clip.clone();
            doc.set_animation_clips(clips);
            Ok((updated, previous))
        })
        .map(|(info, (updated, previous))| (info, updated, previous))
    }

    /// Move one frame to a new position, carrying its exposure
    /// (REF-OT-01). Returns (updated, previous).
    pub fn move_animation_frame(
        &self,
        path: &str,
        clip_name: &str,
        from: usize,
        to: usize,
        expected_revision: Option<&str>,
    ) -> Result<(SceneInfo, AnimationClip, AnimationClip), SemanticError> {
        self.mutate_one_clip(path, clip_name, expected_revision, |clip| {
            clip.move_frame(from, to)
        })
    }

    /// Set one frame's exposure from authoring ticks at 60 Hz
    /// (1..=120; UI-A07/A08). First use materializes per-frame
    /// durations preserving every other frame's exact exposure.
    /// Returns (updated, previous).
    pub fn set_animation_frame_duration_ticks(
        &self,
        path: &str,
        clip_name: &str,
        frame_index: usize,
        ticks: u32,
        expected_revision: Option<&str>,
    ) -> Result<(SceneInfo, AnimationClip, AnimationClip), SemanticError> {
        self.mutate_one_clip(path, clip_name, expected_revision, |clip| {
            clip.set_frame_duration_ticks(frame_index, ticks)
                .map(|_| ())
        })
    }

    /// Insert a frame rect at `at` (`frames.len()` appends);
    /// re-inserting an existing rect exposes the same source cell
    /// again without duplicating any file (REF-OT-03). Returns
    /// (updated, previous).
    pub fn insert_animation_frame(
        &self,
        path: &str,
        clip_name: &str,
        at: usize,
        rect: AtlasRect,
        duration_ms: Option<u32>,
        expected_revision: Option<&str>,
    ) -> Result<(SceneInfo, AnimationClip, AnimationClip), SemanticError> {
        self.mutate_one_clip(path, clip_name, expected_revision, |clip| {
            clip.insert_frame(at, rect, duration_ms)
        })
    }

    /// Rename and/or retime one marker (UI-A10). Returns (updated,
    /// previous).
    pub fn update_animation_marker(
        &self,
        path: &str,
        clip_name: &str,
        old_name: &str,
        new_name: &str,
        elapsed_ms: u32,
        expected_revision: Option<&str>,
    ) -> Result<(SceneInfo, AnimationClip, AnimationClip), SemanticError> {
        self.mutate_one_clip(path, clip_name, expected_revision, |clip| {
            clip.update_marker(old_name, new_name, elapsed_ms)
        })
    }

    /// Assign a clip to an entity's `editor.Sprite2D` binding, or
    /// clear the assignment when `clip_name` is `None`/blank, via
    /// the model's shared assign (TASK-419): assigning writes both
    /// `clip` and `clip_auto_play` (`auto_play`), clearing removes
    /// both keys — exactly as the GUI bridge does, so no residual
    /// `clip_auto_play` survives a clear. Unknown clip/entity is
    /// `not_found` (clip validation first, the model's order); an
    /// entity without a Sprite2D component is `invalid_input`.
    /// Returns the assign report: the previous binding
    /// (`previous_clip`/`previous_auto_play`, the undo payload —
    /// re-assign it or clear to restore) and the written one.
    pub fn assign_animation_clip(
        &self,
        path: &str,
        entity_id: &str,
        clip_name: Option<&str>,
        auto_play: bool,
        expected_revision: Option<&str>,
    ) -> Result<(SceneInfo, ClipAssignReport), SemanticError> {
        self.mutate_scene(path, expected_revision, |doc| {
            doc.assign_animation_clip(entity_id, clip_name, auto_play)
                .map_err(|error| {
                    anim_public_error(AnimClipPublicError::from_clip_assign_error(&error))
                })
        })
    }
}

/// Extension-data key under which scene clips are stored. Re-exported
/// for SDK/CLI callers that probe raw documents (the model owns the
/// constant; this alias keeps module docs honest about the source).
pub use editor_model::animation_clip::ANIMATION_CLIPS_KEY;

/// Wire helper: a clip's markers keyed by name, for envelopes that
/// want the compact summary. Kept internal to this module's tests.
#[cfg(test)]
fn marker_names(clip: &AnimationClip) -> Vec<String> {
    clip.markers.iter().map(|m| m.name.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_covers_runtime_node_types() {
        let descriptors = builtin_node_descriptors();
        for expected in [
            "sensor.key_pressed",
            "actuator.apply_impulse",
            "sensor.animation_marker",
            "actuator.set_animation",
            "controller.if",
        ] {
            assert!(
                descriptors
                    .iter()
                    .any(|d| d.node_type_id.as_str() == expected),
                "missing {expected}"
            );
        }
        let impulse = descriptors
            .iter()
            .find(|d| d.node_type_id.as_str() == "actuator.apply_impulse")
            .unwrap();
        assert_eq!(impulse.role, LogicNodeRole::Actuator);
        assert_eq!(impulse.inputs[0].port_id, "activate");
    }

    #[test]
    fn marker_names_lists_authored_markers() {
        let mut clip = AnimationClip::regular_grid("walk", "", 16, 16, 2, 0, 2, 100, true);
        clip.markers.push(AnimationMarker {
            name: "step".to_string(),
            elapsed_ms: 50,
        });
        assert_eq!(marker_names(&clip), vec!["step".to_string()]);
    }

    #[test]
    fn extension_data_starts_empty_for_new_graph() {
        let doc = LogicGraphAsset {
            asset_id: "x".to_string(),
            logical_path: "logic/x".to_string(),
            version: 1,
            ..Default::default()
        };
        assert!(doc.extension_data.is_empty());
        let _: std::collections::BTreeMap<String, Value> = doc.extension_data.clone();
    }

    // TASK-822/E3-01: service frame edits with undo payloads.
    #[test]
    fn frame_edits_roundtrip_and_undo_restores_previous_clip() {
        use std::sync::Arc;

        use editor_model::animation_clip::ANIMATION_CLIPS_KEY;
        use editor_model::SceneDocument;

        use crate::adapters::filesystem::FilesystemProjectStore;

        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "bevy2d-task822-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let store = Arc::new(FilesystemProjectStore::new(&dir).expect("temp store"));
        let service = SceneService::new(store).expect("service");
        let path = "main.scene.json";

        let mut run = AnimationClip::regular_grid("run", "sheet.png", 32, 32, 12, 0, 12, 50, true);
        run.markers = vec![AnimationMarker {
            name: "paso".to_string(),
            elapsed_ms: 0,
        }];
        let idle = AnimationClip::regular_grid("idle", "sheet.png", 32, 32, 6, 0, 6, 100, false);
        let mut doc = SceneDocument::default();
        doc.upsert_animation_clip(run.clone());
        doc.upsert_animation_clip(idle.clone());
        service.save(path, &doc, None).expect("seed scene");

        // AC5/UI-A07: 9 ticks on frame 0 -> 42-tick, 700 ms cycle.
        let (_, updated, previous) = service
            .set_animation_frame_duration_ticks(path, "run", 0, 9, None)
            .expect("nine ticks accepted");
        assert_eq!(updated.cycle_ticks(), 42);
        assert_eq!(updated.cycle_duration_ms(), 700);
        assert_eq!(previous, run, "previous clip is the exact undo payload");

        // Reorder carries the exposure; marker rename/retime lands.
        let (_, moved, _) = service
            .move_animation_frame(path, "run", 0, 1, None)
            .expect("move accepted");
        assert_eq!(moved.frame_duration_at(0), 50);
        assert_eq!(moved.frame_duration_at(1), 150);
        let (_, renamed, _) = service
            .update_animation_marker(path, "run", "paso", "step", 150, None)
            .expect("marker update accepted");
        assert_eq!(renamed.markers[0].name, "step");
        assert_eq!(renamed.marker_frame_index(150), Some(1));

        // Insert a repeated source cell (REF-OT-03): 13 frames, aligned.
        let rect = moved.frames[0];
        let (_, inserted, _) = service
            .insert_animation_frame(path, "run", 12, rect, None, None)
            .expect("insert accepted");
        assert_eq!(inserted.frames.len(), 13);
        assert_eq!(inserted.frame_durations_ms.len(), 13);
        assert_eq!(inserted.frames[12], inserted.frames[0]);

        // Rejections write nothing and name clip/field.
        let err = service
            .set_animation_frame_duration_ticks(path, "run", 0, 0, None)
            .expect_err("zero ticks rejected");
        assert!(matches!(err, SemanticError::InvalidInput(_)), "got {err:?}");
        let err = service
            .update_animation_marker(path, "run", "step", "step", 99_999, None)
            .expect_err("marker outside cycle rejected");
        assert!(matches!(err, SemanticError::InvalidInput(_)), "got {err:?}");
        let err = service
            .move_animation_frame(path, "ghost", 0, 1, None)
            .expect_err("unknown clip");
        assert!(matches!(err, SemanticError::NotFound(_)), "got {err:?}");
        let stored = service
            .list_animation_clips(path)
            .expect("stored clips")
            .into_iter()
            .find(|c| c.name == "run")
            .expect("stored run");
        assert_eq!(
            stored.frames.len(),
            13,
            "rejections left the stored clip intact"
        );

        // Undo payload restores the original definition exactly;
        // the sibling clip is untouched throughout.
        service
            .upsert_animation_clip(path, previous, None)
            .expect("undo upsert");
        let clips = service.list_animation_clips(path).expect("list after undo");
        assert_eq!(clips.len(), 2);
        assert_eq!(clips[0], run);
        assert_eq!(clips[1], idle);

        // AC4: a corrupt stored entry is diagnosed by index/id/field
        // while the valid sibling stays listed.
        let mut corrupt = SceneDocument::default();
        corrupt.extension_data.insert(
            ANIMATION_CLIPS_KEY.to_string(),
            json!([
                {"name":"broken","frames":"nope","frame_duration_ms":100,"loop":true},
                {"name":"idle","atlas":"sheet.png","frames":[{"x":0,"y":0,"w":32,"h":32}],"frame_duration_ms":100,"loop":false},
            ]),
        );
        service
            .save(path, &corrupt, None)
            .expect("store corrupt fixture");
        let (clips, diagnostics) = service
            .list_animation_clips_with_diagnostics(path)
            .expect("diagnostic list");
        assert_eq!(clips.len(), 1);
        assert_eq!(clips[0].name, "idle");
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].index, 0);
        assert_eq!(diagnostics[0].clip_id.as_deref(), Some("broken"));
        assert_eq!(diagnostics[0].field, "animation_clips[0]");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
