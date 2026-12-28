//! Component edits and the component-schema catalog (TASK-192). Parsing (the `ComponentCommand` subcommand
//! enum), its command-name mapping and its handler live
//! here together (TASK-703); the shared envelope/error/
//! exit-code contract stays in `super` (mod.rs).

use clap::Subcommand;
use serde_json::{Value, json};
use std::path::PathBuf;

use super::{CliError, Outcome, authoring_service, parse_json_arg, scene_envelope};

#[derive(Debug, Subcommand)]
pub(super) enum ComponentCommand {
    /// Attach a component to an entity (TASK-192). `--values` is a
    /// JSON object (default `{}`); schema defaults are materialized.
    ComponentAdd {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        entity_id: String,
        #[arg(long)]
        type_id: String,
        #[arg(long)]
        values: Option<String>,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Remove a component from an entity (TASK-192). Removing an
    /// absent component succeeds with `"removed": false`.
    ComponentRemove {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        entity_id: String,
        #[arg(long)]
        type_id: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Set one component field by dotted path, e.g.
    /// `--field-path translation.x` (TASK-192).
    ComponentSetField {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        entity_id: String,
        #[arg(long)]
        type_id: String,
        #[arg(long)]
        field_path: String,
        /// JSON value to store at the field. Negative numbers are
        /// values, not flags (TASK-572: `--value -3`).
        #[arg(long, allow_negative_numbers = true)]
        value: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Set the same field on several entities at once (TASK-192).
    /// `--entity-ids` is comma-separated.
    ComponentSetFieldMultiple {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long, value_delimiter = ',')]
        entity_ids: Vec<String>,
        #[arg(long)]
        type_id: String,
        #[arg(long)]
        field_path: String,
        /// Negative numbers are values, not flags (TASK-572).
        #[arg(long, allow_negative_numbers = true)]
        value: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// List component schemas attachable in this project (TASK-192).
    SchemasList {
        #[arg(long)]
        project_dir: PathBuf,
    },
}

impl ComponentCommand {
    pub(super) fn name(&self) -> &'static str {
        match self {
            ComponentCommand::ComponentAdd { .. } => "component-add",
            ComponentCommand::ComponentRemove { .. } => "component-remove",
            ComponentCommand::ComponentSetField { .. } => "component-set-field",
            ComponentCommand::ComponentSetFieldMultiple { .. } => "component-set-field-multiple",
            ComponentCommand::SchemasList { .. } => "schemas-list",
        }
    }
}

/// Component edits and the component-schema catalog (TASK-192).
///
/// Group handler for the TASK-279 dispatch table in `run`: owns
/// exactly these variants; arm bodies are unchanged from the
/// former single `run` match (observable output is identical).
pub(super) fn run_component_command(command: ComponentCommand) -> Result<Outcome, CliError> {
    match command {
        ComponentCommand::ComponentAdd {
            project_dir,
            path,
            entity_id,
            type_id,
            values,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let values = match &values {
                Some(text) => parse_json_arg(text, "values")?,
                None => json!({}),
            };
            let (info, component) = service.add_component(
                &path,
                &entity_id,
                &editor_model::schema::ComponentTypeId::new(type_id.as_str()),
                values,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "component-add",
                json!({ "component": serde_json::to_value(&component).expect("component serializes") }),
            )))
        }
        ComponentCommand::ComponentRemove {
            project_dir,
            path,
            entity_id,
            type_id,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, removed) = service.remove_component(
                &path,
                &entity_id,
                &editor_model::schema::ComponentTypeId::new(type_id.as_str()),
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "component-remove",
                json!({ "removed": removed }),
            )))
        }
        ComponentCommand::ComponentSetField {
            project_dir,
            path,
            entity_id,
            type_id,
            field_path,
            value,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let value = parse_json_arg(&value, "value")?;
            let (info, old_value) = service.set_component_field(
                &path,
                &entity_id,
                &editor_model::schema::ComponentTypeId::new(type_id.as_str()),
                &field_path,
                value,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "component-set-field",
                json!({ "old_value": old_value }),
            )))
        }
        ComponentCommand::ComponentSetFieldMultiple {
            project_dir,
            path,
            entity_ids,
            type_id,
            field_path,
            value,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let value = parse_json_arg(&value, "value")?;
            let (info, updated_count) = service.set_component_field_on_multiple(
                &path,
                &entity_ids,
                &editor_model::schema::ComponentTypeId::new(type_id.as_str()),
                &field_path,
                value,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "component-set-field-multiple",
                json!({ "updated_count": updated_count }),
            )))
        }
        ComponentCommand::SchemasList { project_dir } => {
            let service = authoring_service(&project_dir)?;
            let schemas = service.list_component_schemas()?;
            let listed: Vec<Value> = schemas
                .iter()
                .map(|s| serde_json::to_value(s).expect("schema serializes"))
                .collect();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "schemas-list",
                "count": listed.len(),
                "schemas": listed,
            })))
        }
    }
}
