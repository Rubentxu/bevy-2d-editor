//! Scene-document commands: create/save/open/get/list plus the capability inventory. Parsing (the `SceneCommand` subcommand
//! enum), its command-name mapping and its handler live
//! here together (TASK-703); the shared envelope/error/
//! exit-code contract stays in `super` (mod.rs).

use crate::scene_service::{SceneService, parse_scene_document};
use clap::Subcommand;
use serde_json::{Value, json};
use std::path::PathBuf;

use super::{CliError, Outcome, invalid_input};

#[derive(Debug, Subcommand)]
pub(super) enum SceneCommand {
    /// Create a new empty scene. Fails with `already_exists` (exit 4)
    /// if the path already holds a scene; nothing is overwritten.
    Create {
        /// Project directory holding the scene layout (e.g. `scenes/*.scene.json`).
        #[arg(long)]
        project_dir: PathBuf,
        /// Logical store path of the scene, e.g. `scenes/main.scene.json`.
        #[arg(long)]
        path: String,
        /// Stable identifier stored in the new scene document.
        #[arg(long)]
        scene_id: String,
        /// Human-readable scene name (defaults to the scene id).
        #[arg(long)]
        name: Option<String>,
    },
    /// Save a scene document from a JSON file into the project.
    /// With `--expected-revision`, refuses to write (exit 4,
    /// `revision_conflict`) when the stored scene has moved on.
    Save {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Logical store path of the scene, e.g. `scenes/main.scene.json`.
        #[arg(long)]
        path: String,
        /// JSON file holding the scene document to store.
        #[arg(long)]
        from: PathBuf,
        /// Expected current revision (SHA-256 hex from `open`/`get`).
        #[arg(long)]
        expected_revision: Option<String>,
    },
    /// Reopen a scene and print its full document plus revision.
    Open {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Logical store path of the scene, e.g. `scenes/main.scene.json`.
        #[arg(long)]
        path: String,
    },
    /// Query scene metadata (id, name, version, entity count, revision)
    /// without the document body.
    Get {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Logical store path of the scene, e.g. `scenes/main.scene.json`.
        #[arg(long)]
        path: String,
    },
    /// List stored entries under a logical prefix.
    List {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Logical path prefix (default: the whole project).
        #[arg(long, default_value = "")]
        prefix: String,
    },
    /// Print the executable capability inventory (TASK-171 contract).
    Capabilities,
}

impl SceneCommand {
    pub(super) fn name(&self) -> &'static str {
        match self {
            SceneCommand::Create { .. } => "create",
            SceneCommand::Save { .. } => "save",
            SceneCommand::Open { .. } => "open",
            SceneCommand::Get { .. } => "get",
            SceneCommand::List { .. } => "list",
            SceneCommand::Capabilities => "capabilities",
        }
    }
}

/// Scene-document commands: create/save/open/get/list plus the capability inventory.
///
/// Group handler for the TASK-279 dispatch table in `run`: owns
/// exactly these variants; arm bodies are unchanged from the
/// former single `run` match (observable output is identical).
pub(super) fn run_scene_command(command: SceneCommand) -> Result<Outcome, CliError> {
    match command {
        SceneCommand::Create {
            project_dir,
            path,
            scene_id,
            name,
        } => {
            let service = SceneService::open_project(&project_dir)?;
            let info = service.create(&path, &scene_id, name)?;
            let mut out = info.to_json();
            out["ok"] = json!(true);
            out["command"] = json!("create");
            Ok(Outcome::Json(out))
        }
        SceneCommand::Save {
            project_dir,
            path,
            from,
            expected_revision,
        } => {
            let input = std::fs::read(&from).map_err(|e| {
                invalid_input(format!("cannot read --from {}: {e}", from.display()))
            })?;
            let doc = parse_scene_document(&input).map_err(|e| {
                invalid_input(format!(
                    "scene {} is not valid editor JSON: {e}",
                    from.display()
                ))
            })?;
            let service = SceneService::open_project(&project_dir)?;
            let info = service.save(&path, &doc, expected_revision.as_deref())?;
            let mut out = info.to_json();
            out["ok"] = json!(true);
            out["command"] = json!("save");
            Ok(Outcome::Json(out))
        }
        SceneCommand::Open { project_dir, path } => {
            let service = SceneService::open_project(&project_dir)?;
            let (info, doc) = service.open(&path)?;
            let mut out = info.to_json();
            out["ok"] = json!(true);
            out["command"] = json!("open");
            out["scene"] = serde_json::to_value(&doc).expect("a SceneDocument always serializes");
            Ok(Outcome::Json(out))
        }
        SceneCommand::Get { project_dir, path } => {
            let service = SceneService::open_project(&project_dir)?;
            let info = service.get(&path)?;
            let mut out = info.to_json();
            out["ok"] = json!(true);
            out["command"] = json!("get");
            Ok(Outcome::Json(out))
        }
        SceneCommand::List {
            project_dir,
            prefix,
        } => {
            let service = SceneService::open_project(&project_dir)?;
            let entries = service.list(&prefix)?;
            let listed: Vec<Value> = entries
                .iter()
                .map(|e| {
                    json!({
                        "path": e.path,
                        "size_bytes": e.size,
                        "modified_ms": e.modified_ms,
                    })
                })
                .collect();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "list",
                "prefix": prefix,
                "count": listed.len(),
                "entries": listed,
            })))
        }
        SceneCommand::Capabilities => Ok(Outcome::Raw(editor_protocol::inventory_json())),
    }
}
