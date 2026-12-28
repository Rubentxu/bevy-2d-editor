//! Logic Graph authoring commands (TASK-193). Parsing (the `LogicGraphCommand` subcommand
//! enum), its command-name mapping and its handler live
//! here together (TASK-703); the shared envelope/error/
//! exit-code contract stays in `super` (mod.rs).

use clap::Subcommand;
use editor_model::logic_operation_log::LogicCommand;
use serde_json::{Value, json};
use std::path::PathBuf;

use super::{
    CliError, Outcome, authoring_service, graph_envelope, invalid_input, parse_json_arg,
    scene_envelope,
};

#[derive(Debug, Subcommand)]
pub(super) enum LogicGraphCommand {
    /// Create an empty Logic Graph body (TASK-193).
    LogicCreate {
        #[arg(long)]
        project_dir: PathBuf,
        /// Logical path, e.g. `logic/jump`.
        #[arg(long)]
        logical_path: String,
    },
    /// Reopen a Logic Graph body (TASK-193).
    LogicOpen {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
    },
    /// List stored Logic Graph bodies (TASK-193).
    LogicList {
        #[arg(long)]
        project_dir: PathBuf,
    },
    /// List authorable built-in node types with ports (TASK-193).
    LogicNodeTypes {
        #[arg(long)]
        project_dir: PathBuf,
    },
    /// Validate a stored Logic Graph; issues list is empty when valid (TASK-193).
    LogicValidate {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
    },
    /// Add a node of a known type to a Logic Graph (TASK-193).
    /// `--field-values` is a JSON object (default `{}`).
    LogicAddNode {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
        #[arg(long)]
        node_id: String,
        #[arg(long)]
        node_type_id: String,
        #[arg(long)]
        field_values: Option<String>,
        /// Required for `rust-controller` nodes.
        #[arg(long)]
        controller_id: Option<String>,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Remove a node (and its touching edges) from a Logic Graph (TASK-193).
    LogicRemoveNode {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
        #[arg(long)]
        node_id: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Set one node field by dotted path (TASK-193).
    LogicSetNodeField {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
        #[arg(long)]
        node_id: String,
        #[arg(long)]
        field_path: String,
        /// JSON value to store at the field. Negative numbers are
        /// values, not flags (TASK-572: `--value -3`).
        #[arg(long, allow_negative_numbers = true)]
        value: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Connect two ports; port-type and cycle validation apply (TASK-193).
    LogicConnect {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
        #[arg(long)]
        from_node: String,
        #[arg(long)]
        from_port: String,
        #[arg(long)]
        to_node: String,
        #[arg(long)]
        to_port: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Disconnect two ports; a missing edge succeeds with `"removed": false` (TASK-193).
    LogicDisconnect {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
        #[arg(long)]
        from_node: String,
        #[arg(long)]
        from_port: String,
        #[arg(long)]
        to_node: String,
        #[arg(long)]
        to_port: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Apply one raw model LogicCommand JSON (inverse replay for undo) (TASK-193).
    LogicApply {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        logical_path: String,
        /// JSON LogicCommand, e.g. `{"type":"RemoveNode","node_id":"n1"}`.
        #[arg(long)]
        command_json: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Bind a Logic Graph to a scene entity (TASK-193).
    LogicBind {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        entity_id: String,
        #[arg(long)]
        logical_path: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Remove an entity's logic binding (TASK-193).
    LogicUnbind {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        entity_id: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
}

impl LogicGraphCommand {
    pub(super) fn name(&self) -> &'static str {
        match self {
            LogicGraphCommand::LogicCreate { .. } => "logic-create",
            LogicGraphCommand::LogicOpen { .. } => "logic-open",
            LogicGraphCommand::LogicList { .. } => "logic-list",
            LogicGraphCommand::LogicNodeTypes { .. } => "logic-node-types",
            LogicGraphCommand::LogicValidate { .. } => "logic-validate",
            LogicGraphCommand::LogicAddNode { .. } => "logic-add-node",
            LogicGraphCommand::LogicRemoveNode { .. } => "logic-remove-node",
            LogicGraphCommand::LogicSetNodeField { .. } => "logic-set-node-field",
            LogicGraphCommand::LogicConnect { .. } => "logic-connect",
            LogicGraphCommand::LogicDisconnect { .. } => "logic-disconnect",
            LogicGraphCommand::LogicApply { .. } => "logic-apply",
            LogicGraphCommand::LogicBind { .. } => "logic-bind",
            LogicGraphCommand::LogicUnbind { .. } => "logic-unbind",
        }
    }
}

/// Logic Graph authoring commands (TASK-193).
///
/// Group handler for the TASK-279 dispatch table in `run`: owns
/// exactly these variants; arm bodies are unchanged from the
/// former single `run` match (observable output is identical).
pub(super) fn run_logic_command(command: LogicGraphCommand) -> Result<Outcome, CliError> {
    match command {
        LogicGraphCommand::LogicCreate {
            project_dir,
            logical_path,
        } => {
            let service = authoring_service(&project_dir)?;
            let info = service.create_logic_graph(&logical_path)?;
            Ok(Outcome::Json(graph_envelope(
                &info,
                "logic-create",
                json!({}),
            )))
        }
        LogicGraphCommand::LogicOpen {
            project_dir,
            logical_path,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, doc) = service.open_logic_graph(&logical_path)?;
            Ok(Outcome::Json(graph_envelope(
                &info,
                "logic-open",
                json!({ "graph": serde_json::to_value(&doc).expect("graph serializes") }),
            )))
        }
        LogicGraphCommand::LogicList { project_dir } => {
            let service = authoring_service(&project_dir)?;
            let graphs = service.list_logic_graphs()?;
            let listed: Vec<Value> = graphs
                .iter()
                .map(|g| serde_json::to_value(g).expect("graph row serializes"))
                .collect();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "logic-list",
                "count": listed.len(),
                "graphs": listed,
            })))
        }
        LogicGraphCommand::LogicNodeTypes { project_dir } => {
            let service = authoring_service(&project_dir)?;
            let types = service.list_logic_node_types();
            let listed: Vec<Value> = types
                .iter()
                .map(|t| serde_json::to_value(t).expect("descriptor serializes"))
                .collect();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "logic-node-types",
                "count": listed.len(),
                "node_types": listed,
            })))
        }
        LogicGraphCommand::LogicValidate {
            project_dir,
            logical_path,
        } => {
            let service = authoring_service(&project_dir)?;
            let issues = service.validate_logic_graph(&logical_path)?;
            let listed: Vec<Value> = issues
                .iter()
                .map(|i| serde_json::to_value(i).expect("issue serializes"))
                .collect();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "logic-validate",
                "logical_path": logical_path,
                "valid": listed.is_empty(),
                "issues": listed,
            })))
        }
        LogicGraphCommand::LogicAddNode {
            project_dir,
            logical_path,
            node_id,
            node_type_id,
            field_values,
            controller_id,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let field_values = match &field_values {
                Some(text) => parse_json_arg(text, "field-values")?,
                None => json!({}),
            };
            let (info, node, inverse) = service.add_logic_node(
                &logical_path,
                &node_id,
                &node_type_id,
                field_values,
                controller_id.as_deref(),
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(graph_envelope(
                &info,
                "logic-add-node",
                json!({
                    "node": serde_json::to_value(&node).expect("node serializes"),
                    "inverse": serde_json::to_value(&inverse).expect("inverse serializes"),
                }),
            )))
        }
        LogicGraphCommand::LogicRemoveNode {
            project_dir,
            logical_path,
            node_id,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, removed, inverse) =
                service.remove_logic_node(&logical_path, &node_id, expected_revision.as_deref())?;
            Ok(Outcome::Json(graph_envelope(
                &info,
                "logic-remove-node",
                json!({
                    "removed_node": serde_json::to_value(&removed).expect("node serializes"),
                    "inverse": serde_json::to_value(&inverse).expect("inverse serializes"),
                }),
            )))
        }
        LogicGraphCommand::LogicSetNodeField {
            project_dir,
            logical_path,
            node_id,
            field_path,
            value,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let value = parse_json_arg(&value, "value")?;
            let (info, old_value, inverse) = service.set_logic_node_field(
                &logical_path,
                &node_id,
                &field_path,
                value,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(graph_envelope(
                &info,
                "logic-set-node-field",
                json!({
                    "old_value": old_value,
                    "inverse": serde_json::to_value(&inverse).expect("inverse serializes"),
                }),
            )))
        }
        LogicGraphCommand::LogicConnect {
            project_dir,
            logical_path,
            from_node,
            from_port,
            to_node,
            to_port,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, inverse) = service.connect_logic_ports(
                &logical_path,
                &from_node,
                &from_port,
                &to_node,
                &to_port,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(graph_envelope(
                &info,
                "logic-connect",
                json!({ "inverse": serde_json::to_value(&inverse).expect("inverse serializes") }),
            )))
        }
        LogicGraphCommand::LogicDisconnect {
            project_dir,
            logical_path,
            from_node,
            from_port,
            to_node,
            to_port,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, removed, inverse) = service.disconnect_logic_ports(
                &logical_path,
                &from_node,
                &from_port,
                &to_node,
                &to_port,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(graph_envelope(
                &info,
                "logic-disconnect",
                json!({
                    "removed": removed,
                    "inverse": serde_json::to_value(&inverse).expect("inverse serializes"),
                }),
            )))
        }
        LogicGraphCommand::LogicApply {
            project_dir,
            logical_path,
            command_json,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let command: LogicCommand = serde_json::from_str(&command_json)
                .map_err(|e| invalid_input(format!("--command-json is not a LogicCommand: {e}")))?;
            let (info, inverse) = service.apply_logic_command(
                &logical_path,
                &command,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(graph_envelope(
                &info,
                "logic-apply",
                json!({ "inverse": serde_json::to_value(&inverse).expect("inverse serializes") }),
            )))
        }
        LogicGraphCommand::LogicBind {
            project_dir,
            path,
            entity_id,
            logical_path,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, component, previous) = service.bind_logic_to_entity(
                &path,
                &entity_id,
                &logical_path,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "logic-bind",
                json!({
                    "component": serde_json::to_value(&component).expect("component serializes"),
                    "previous_component": serde_json::to_value(&previous).expect("previous serializes"),
                }),
            )))
        }
        LogicGraphCommand::LogicUnbind {
            project_dir,
            path,
            entity_id,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, removed) = service.unbind_logic_from_entity(
                &path,
                &entity_id,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "logic-unbind",
                json!({ "removed_components": serde_json::to_value(&removed).expect("removed serializes") }),
            )))
        }
    }
}
