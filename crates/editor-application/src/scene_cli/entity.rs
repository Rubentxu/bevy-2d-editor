//! Entity commands and scene rename (TASK-192). Parsing (the `EntityCommand` subcommand
//! enum), its command-name mapping and its handler live
//! here together (TASK-703); the shared envelope/error/
//! exit-code contract stays in `super` (mod.rs).

use clap::Subcommand;
use serde_json::{Value, json};
use std::path::PathBuf;

use super::{
    CliError, Outcome, authoring_service, invalid_input, parse_components, scene_envelope,
};

#[derive(Debug, Subcommand)]
pub(super) enum EntityCommand {
    /// Create an entity in a stored scene (TASK-192). `--components`
    /// is a JSON array of `{type_id, values}` objects; schema
    /// defaults are materialized by the service. `--template` names
    /// a canonical creation template (TASK-810, mutually exclusive
    /// with `--components`).
    EntityCreate {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        id: String,
        #[arg(long)]
        name: String,
        /// JSON array of component instances (default: none).
        #[arg(long)]
        components: Option<String>,
        /// Entity creation template id (`entity-templates` lists them).
        #[arg(long)]
        template: Option<String>,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// List the canonical entity creation templates with their
    /// initial components (TASK-810).
    EntityTemplates {
        #[arg(long)]
        project_dir: PathBuf,
    },
    /// Rename an entity in a stored scene (TASK-192).
    EntityRename {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        id: String,
        #[arg(long)]
        new_name: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Delete an entity; its children move to the scene root (TASK-192).
    EntityDelete {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        id: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Read one entity from a stored scene (TASK-192).
    EntityGet {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        id: String,
    },
    /// List entity summaries of a stored scene (TASK-192).
    EntityList {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
    },
    /// Move an entity under a new parent; omit `--new-parent` for the
    /// scene root (TASK-192).
    EntityReparent {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        id: String,
        #[arg(long)]
        new_parent: Option<String>,
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Rename the scene document's display name (TASK-192).
    SceneRename {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        expected_revision: Option<String>,
    },
}

impl EntityCommand {
    pub(super) fn name(&self) -> &'static str {
        match self {
            EntityCommand::EntityCreate { .. } => "entity-create",
            EntityCommand::EntityTemplates { .. } => "entity-templates",
            EntityCommand::EntityRename { .. } => "entity-rename",
            EntityCommand::EntityDelete { .. } => "entity-delete",
            EntityCommand::EntityGet { .. } => "entity-get",
            EntityCommand::EntityList { .. } => "entity-list",
            EntityCommand::EntityReparent { .. } => "entity-reparent",
            EntityCommand::SceneRename { .. } => "scene-rename",
        }
    }
}

/// Entity commands and scene rename (TASK-192).
///
/// Group handler for the TASK-279 dispatch table in `run`: owns
/// exactly these variants; arm bodies are unchanged from the
/// former single `run` match (observable output is identical).
pub(super) fn run_entity_command(command: EntityCommand) -> Result<Outcome, CliError> {
    match command {
        EntityCommand::EntityCreate {
            project_dir,
            path,
            id,
            name,
            components,
            template,
            expected_revision,
        } => {
            if template.is_some() && components.is_some() {
                return Err(invalid_input(
                    "--template and --components are mutually exclusive".to_string(),
                ));
            }
            let service = authoring_service(&project_dir)?;
            let components = match template {
                Some(template_id) => service.resolve_entity_template(&template_id)?.components,
                None => parse_components(components)?,
            };
            let (info, entity) = service.create_entity(
                &path,
                &id,
                &name,
                components,
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "entity-create",
                json!({ "entity": serde_json::to_value(&entity).expect("entity serializes") }),
            )))
        }
        EntityCommand::EntityTemplates { project_dir } => {
            let service = authoring_service(&project_dir)?;
            let templates = service.entity_templates()?;
            let listed: Vec<Value> = templates
                .iter()
                .map(|t| serde_json::to_value(t).expect("template serializes"))
                .collect();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "entity-templates",
                "count": listed.len(),
                "templates": listed,
            })))
        }
        EntityCommand::EntityRename {
            project_dir,
            path,
            id,
            new_name,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, entity) =
                service.rename_entity(&path, &id, &new_name, expected_revision.as_deref())?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "entity-rename",
                json!({ "entity": serde_json::to_value(&entity).expect("entity serializes") }),
            )))
        }
        EntityCommand::EntityDelete {
            project_dir,
            path,
            id,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, entity) = service.delete_entity(&path, &id, expected_revision.as_deref())?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "entity-delete",
                json!({ "entity": serde_json::to_value(&entity).expect("entity serializes") }),
            )))
        }
        EntityCommand::EntityGet {
            project_dir,
            path,
            id,
        } => {
            let service = authoring_service(&project_dir)?;
            let entity = service.get_entity(&path, &id)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "entity-get",
                "path": path,
                "entity": serde_json::to_value(&entity).expect("entity serializes"),
            })))
        }
        EntityCommand::EntityList { project_dir, path } => {
            let service = authoring_service(&project_dir)?;
            let entities = service.list_entities(&path)?;
            let listed: Vec<Value> = entities
                .iter()
                .map(|e| serde_json::to_value(e).expect("summary serializes"))
                .collect();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "entity-list",
                "path": path,
                "count": listed.len(),
                "entities": listed,
            })))
        }
        EntityCommand::EntityReparent {
            project_dir,
            path,
            id,
            new_parent,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let (info, entity) = service.reparent_entity(
                &path,
                &id,
                new_parent.as_deref(),
                expected_revision.as_deref(),
            )?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "entity-reparent",
                json!({ "entity": serde_json::to_value(&entity).expect("entity serializes") }),
            )))
        }
        EntityCommand::SceneRename {
            project_dir,
            path,
            name,
            expected_revision,
        } => {
            let service = authoring_service(&project_dir)?;
            let info = service.rename_scene(&path, &name, expected_revision.as_deref())?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "scene-rename",
                json!({}),
            )))
        }
    }
}
