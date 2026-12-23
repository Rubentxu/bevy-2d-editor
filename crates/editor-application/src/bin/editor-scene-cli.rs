//! `editor-scene-cli` — non-interactive native scene CLI (TASK-172).
//!
//! Creates, saves, reopens and queries editor scenes stored in a real
//! project directory through the shared native semantic service
//! ([`SceneService`], TASK-191) — the same service `editor-mcp-server`
//! consumes — over the filesystem [`ProjectStore`] adapter. Stored
//! bytes are the editor JSON format, identical to what the web store
//! (`editor-storage-web`) keeps, so native and web projects round-trip.
//! Only argument decoding, envelope keys and exit codes live here;
//! commands, revision resolution and error codes are the service's.
//!
//! Output contract (agent-first):
//! - Success: one JSON object on stdout, exit code 0. `capabilities`
//!   prints the TASK-171 inventory JSON verbatim.
//! - Failure: nothing on stdout; one JSON object on stderr shaped as
//!   `{"ok": false, "command": ..., "error": {"code": ..., "message": ...}}`
//!   (plus `expected_revision`/`actual_revision` on revision conflicts).
//!
//! Exit codes:
//! - `0` — success.
//! - `2` — command-line usage error (Clap).
//! - `3` — `not_found`: the scene does not exist in the project.
//! - `4` — conflict: `already_exists` (create over an existing scene)
//!   or `revision_conflict` (save whose `--expected-revision` does not
//!   match the stored content; the stored scene is left untouched).
//! - `5` — `invalid_input`: unreadable `--from` file, or a document
//!   that is not valid editor JSON. Nothing is written. Kit commands
//!   also exit `5` with codes `incompatible_kit` (unsupported manifest
//!   format/domain version or unsatisfied dependency; nothing is
//!   installed) and `permission_denied` (kit source outside the
//!   authorized `--project-dir`).
//! - `6` — `store_error`: the underlying project store failed.
//!
//! A scene's revision is the SHA-256 hex digest of its stored bytes
//! (see the shared [`SceneService`]). `open`/`get`/`create`/`save`
//! report it, and `save --expected-revision <rev>` refuses to
//! overwrite a scene whose revision has moved on — atomically across
//! processes, so exactly one of two writers holding the same
//! revision wins and the conflict path never loses data.

use std::path::PathBuf;
use std::sync::Arc;

use clap::{Parser, Subcommand};
use editor_application::adapters::filesystem::{FilesystemProjectStore, SystemClock};
use editor_application::extension::kit::{
    KitError, ensure_source_within_project, install_kit, list_kits, uninstall_kit,
};
use editor_application::ports::project_store::StoreError;
use editor_application::scene_service::{SceneService, SemanticError, parse_scene_document};
use editor_application::session::EditorSession;
use serde_json::{Value, json};

/// Native, non-interactive CLI for editor scenes in a project directory.
#[derive(Debug, Parser)]
#[command(name = "editor-scene-cli", version, about, long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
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
    /// Install a kit package located inside the project directory
    /// (TASK-182). `--from` may be the kit directory (holding
    /// `kit.json`) or the manifest file itself. Incompatible kits
    /// are rejected with `incompatible_kit` and install nothing.
    KitInstall {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Kit directory or `kit.json` file inside the project.
        #[arg(long)]
        from: PathBuf,
    },
    /// List kits installed in the project (TASK-182).
    KitList {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
    },
    /// Uninstall a kit by id (TASK-182). Scenes created with the kit
    /// are ordinary documents and remain untouched.
    KitUninstall {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Installed kit id, e.g. `kit.platformer`.
        #[arg(long)]
        id: String,
    },
}

impl Command {
    fn name(&self) -> &'static str {
        match self {
            Command::Create { .. } => "create",
            Command::Save { .. } => "save",
            Command::Open { .. } => "open",
            Command::Get { .. } => "get",
            Command::List { .. } => "list",
            Command::Capabilities => "capabilities",
            Command::KitInstall { .. } => "kit-install",
            Command::KitList { .. } => "kit-list",
            Command::KitUninstall { .. } => "kit-uninstall",
        }
    }
}

/// Errors reported to the caller as structured JSON with a stable code.
/// Scene errors are the shared service's [`SemanticError`]; only the
/// CLI-only kit codes (`incompatible_kit`, `permission_denied`) are
/// defined here, keeping their exit-5 mapping.
enum CliError {
    Semantic(SemanticError),
    IncompatibleKit(String),
    KitPermissionDenied(String),
}

impl From<SemanticError> for CliError {
    fn from(error: SemanticError) -> Self {
        CliError::Semantic(error)
    }
}

impl From<KitError> for CliError {
    fn from(error: KitError) -> Self {
        match error {
            KitError::Incompatible(message) => CliError::IncompatibleKit(message),
            KitError::PermissionDenied(message) => CliError::KitPermissionDenied(message),
            KitError::DuplicateId(id) => CliError::Semantic(SemanticError::AlreadyExists(id)),
            KitError::NotFound(id) => CliError::Semantic(SemanticError::NotFound(id)),
            KitError::InvalidManifest(message) => {
                CliError::Semantic(SemanticError::InvalidInput(message))
            }
            KitError::Store(store) => CliError::Semantic(SemanticError::Store(store)),
        }
    }
}

impl CliError {
    fn exit_code(&self) -> i32 {
        match self {
            CliError::Semantic(error) => match error.code() {
                "not_found" => 3,
                "already_exists" | "revision_conflict" => 4,
                "invalid_input" => 5,
                _ => 6,
            },
            CliError::IncompatibleKit(_) | CliError::KitPermissionDenied(_) => 5,
        }
    }

    fn to_json(&self, command: &str) -> Value {
        let error = match self {
            CliError::Semantic(error) => error.error_object(),
            CliError::IncompatibleKit(message) => {
                json!({ "code": "incompatible_kit", "message": message })
            }
            CliError::KitPermissionDenied(message) => {
                json!({ "code": "permission_denied", "message": message })
            }
        };
        json!({ "ok": false, "command": command, "error": error })
    }
}

/// Adapter for the service error constructor used by kit arms.
fn invalid_input(message: String) -> CliError {
    CliError::Semantic(SemanticError::InvalidInput(message))
}

enum Outcome {
    Json(Value),
    Raw(String),
}

/// Open a native session rooted at `project_dir` with the built-in
/// extension registry, for kit install/list/uninstall (TASK-182).
/// Kit dependencies may resolve against built-in extensions, so this
/// uses `EditorSession::with_builtins`. Scene operations go through
/// the shared [`SceneService`] instead (TASK-191).
fn kit_session(project_dir: &PathBuf) -> Result<EditorSession, CliError> {
    let store = Arc::new(
        FilesystemProjectStore::new(project_dir)
            .map_err(|e| CliError::Semantic(SemanticError::from_store(e)))?,
    );
    Ok(EditorSession::with_builtins(store, Arc::new(SystemClock)))
}

fn run(cli: Cli) -> Result<Outcome, CliError> {
    match cli.command {
        Command::Create {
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
        Command::Save {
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
        Command::Open { project_dir, path } => {
            let service = SceneService::open_project(&project_dir)?;
            let (info, doc) = service.open(&path)?;
            let mut out = info.to_json();
            out["ok"] = json!(true);
            out["command"] = json!("open");
            out["scene"] = serde_json::to_value(&doc).expect("a SceneDocument always serializes");
            Ok(Outcome::Json(out))
        }
        Command::Get { project_dir, path } => {
            let service = SceneService::open_project(&project_dir)?;
            let info = service.get(&path)?;
            let mut out = info.to_json();
            out["ok"] = json!(true);
            out["command"] = json!("get");
            Ok(Outcome::Json(out))
        }
        Command::List {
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
        Command::Capabilities => Ok(Outcome::Raw(editor_protocol::inventory_json())),
        Command::KitInstall { project_dir, from } => {
            let session = kit_session(&project_dir)?;
            let source = ensure_source_within_project(&project_dir, &from)?;
            let manifest_path = if source.is_dir() {
                source.join("kit.json")
            } else {
                source
            };
            let bytes = std::fs::read(&manifest_path).map_err(|e| {
                invalid_input(format!(
                    "cannot read kit manifest {}: {e}",
                    manifest_path.display()
                ))
            })?;
            let registry = session.extension_registry();
            let mut guard = registry.lock().map_err(|_| {
                CliError::Semantic(SemanticError::Store(StoreError::Io(
                    "extension registry lock poisoned".to_string(),
                )))
            })?;
            let summary = install_kit(session.store(), &mut *guard, &bytes)?;
            drop(guard);
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "kit-install",
                "id": summary.id,
                "version": summary.version,
                "format_version": summary.format_version,
                "required_domain_version": summary.required_domain_version,
            })))
        }
        Command::KitList { project_dir } => {
            let session = kit_session(&project_dir)?;
            let registry = session.extension_registry();
            let mut guard = registry.lock().map_err(|_| {
                CliError::Semantic(SemanticError::Store(StoreError::Io(
                    "extension registry lock poisoned".to_string(),
                )))
            })?;
            let kits = list_kits(session.store(), &mut *guard)?;
            drop(guard);
            let listed: Vec<Value> = kits
                .iter()
                .map(|k| {
                    json!({
                        "id": k.id,
                        "version": k.version,
                        "format_version": k.format_version,
                        "required_domain_version": k.required_domain_version,
                    })
                })
                .collect();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "kit-list",
                "count": listed.len(),
                "kits": listed,
            })))
        }
        Command::KitUninstall { project_dir, id } => {
            let session = kit_session(&project_dir)?;
            let registry = session.extension_registry();
            let mut guard = registry.lock().map_err(|_| {
                CliError::Semantic(SemanticError::Store(StoreError::Io(
                    "extension registry lock poisoned".to_string(),
                )))
            })?;
            uninstall_kit(session.store(), &mut *guard, &id)?;
            drop(guard);
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "kit-uninstall",
                "id": id,
            })))
        }
    }
}

fn main() {
    let cli = Cli::parse();
    let command = cli.command.name();
    match run(cli) {
        Ok(Outcome::Json(value)) => {
            println!(
                "{}",
                serde_json::to_string(&value).expect("success envelope always serializes")
            );
        }
        Ok(Outcome::Raw(text)) => println!("{text}"),
        Err(error) => {
            eprintln!(
                "{}",
                serde_json::to_string(&error.to_json(command))
                    .expect("error envelope always serializes")
            );
            std::process::exit(error.exit_code());
        }
    }
}
