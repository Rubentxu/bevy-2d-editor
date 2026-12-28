//! Gallery composition and playground flow commands (TASK-255/256). Parsing (the `GalleryPlaygroundCommand` subcommand
//! enum), its command-name mapping and its handler live
//! here together (TASK-703); the shared envelope/error/
//! exit-code contract stays in `super` (mod.rs).

use crate::extension::kit::ensure_source_within_project;
use crate::gallery::{
    GalleryInstantiateRequest, GalleryPreviewRequest, GalleryQuery, GalleryRemixRequest,
};
use crate::playground::{PlaygroundFlow, PlaygroundSession};
use clap::Subcommand;
use editor_model::operation_log::ApplyCommandFn;
use serde_json::json;
use std::path::PathBuf;

use super::{CliError, Outcome, authoring_service, invalid_input, optional_json_arg};

#[derive(Debug, Subcommand)]
pub(super) enum GalleryPlaygroundCommand {
    /// List compositions in the local gallery (TASK-255). Read-only.
    GalleryList {
        #[arg(long)]
        project_dir: PathBuf,
        /// Local gallery checkout root (default: the project dir);
        /// must live inside the project (TASK-182 rule).
        #[arg(long)]
        gallery_root: Option<PathBuf>,
        /// `GalleryQuery` JSON (default: everything, first page).
        #[arg(long)]
        query: Option<String>,
    },
    /// Describe one gallery composition with its resolution verdict (TASK-255). Read-only.
    GalleryDescribe {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        gallery_root: Option<PathBuf>,
        /// Gallery entry id, e.g. `gallery.composition-lab`.
        #[arg(long)]
        id: String,
    },
    /// Preview a gallery composition against this project (TASK-255); writes nothing.
    GalleryPreview {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        gallery_root: Option<PathBuf>,
        /// Gallery entry id.
        #[arg(long)]
        id: String,
        /// Parameter object JSON (default: schema defaults).
        #[arg(long)]
        params: Option<String>,
        /// Execution seed (required for generator entries).
        #[arg(long)]
        seed: Option<u64>,
        /// Scene target path (scene entries).
        #[arg(long)]
        target_path: Option<String>,
    },
    /// Instantiate a gallery composition into this project (TASK-255); a blocked preview refuses before any write.
    GalleryInstantiate {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        gallery_root: Option<PathBuf>,
        /// Gallery entry id.
        #[arg(long)]
        id: String,
        /// Parameter object JSON (default: schema defaults).
        #[arg(long)]
        params: Option<String>,
        /// Execution seed (required for generator entries).
        #[arg(long)]
        seed: Option<u64>,
        /// Scene target path (scene entries).
        #[arg(long)]
        target_path: Option<String>,
    },
    /// Remix a scene gallery composition as an independent copy with provenance (TASK-255).
    GalleryRemix {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        gallery_root: Option<PathBuf>,
        /// Gallery entry id (scene entries only).
        #[arg(long)]
        id: String,
        /// Store path the copy is written to.
        #[arg(long)]
        target_path: String,
        /// Scene id the copy carries.
        #[arg(long)]
        new_scene_id: String,
        /// Author wire string (`agent:<id>`, `user`, ...).
        #[arg(long, default_value = "agent:gallery")]
        author: String,
        /// Remix time, ms since the unix epoch (default: now).
        #[arg(long)]
        at_ms: Option<u64>,
        /// Why the remix exists.
        #[arg(long, default_value = "")]
        reason: String,
    },
    /// Run one playground composition flow (TASK-256) over a stored scene: discovery, experiment variants, publish/preview/annotate/approve, playtest — the same shared cores an SDK session runs. An incomplete flow exits non-zero with the full report in the error object.
    PlaygroundRun {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        /// `PlaygroundFlow` JSON.
        #[arg(long)]
        flow: String,
    },
    /// Playground workspace diagnosis (TASK-256): stored scene summary plus the (one-shot: empty) session books and declared NOT_RUN surfaces. Read-only.
    PlaygroundSnapshot {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
    },
}

impl GalleryPlaygroundCommand {
    pub(super) fn name(&self) -> &'static str {
        match self {
            GalleryPlaygroundCommand::GalleryList { .. } => "gallery-list",
            GalleryPlaygroundCommand::GalleryDescribe { .. } => "gallery-describe",
            GalleryPlaygroundCommand::GalleryPreview { .. } => "gallery-preview",
            GalleryPlaygroundCommand::GalleryInstantiate { .. } => "gallery-instantiate",
            GalleryPlaygroundCommand::GalleryRemix { .. } => "gallery-remix",
            GalleryPlaygroundCommand::PlaygroundRun { .. } => "playground-run",
            GalleryPlaygroundCommand::PlaygroundSnapshot { .. } => "playground-snapshot",
        }
    }
}

/// Resolve the gallery root for one command (TASK-255):
/// the explicit `--gallery-root` or the project dir itself,
/// canonicalized and required to live inside the project —
/// the same source-authorization rule `kit-install` applies
/// (TASK-182). The SDK surface takes the root as a caller-
/// authorized path; the CLI enforces containment here.
fn gallery_root(
    project_dir: &PathBuf,
    gallery_root: &Option<PathBuf>,
) -> Result<PathBuf, CliError> {
    let root = gallery_root.clone().unwrap_or_else(|| project_dir.clone());
    Ok(ensure_source_within_project(project_dir, &root)?)
}

/// Gallery composition and playground flow commands (TASK-255/256).
///
/// Group handler for the TASK-279 dispatch table in `run`: owns
/// exactly these variants; arm bodies are unchanged from the
/// former single `run` match (observable output is identical).
pub(super) fn run_gallery_command(
    command: GalleryPlaygroundCommand,
    apply: &dyn ApplyCommandFn,
) -> Result<Outcome, CliError> {
    match command {
        GalleryPlaygroundCommand::GalleryList {
            project_dir,
            gallery_root: root_arg,
            query,
        } => {
            let service = authoring_service(&project_dir)?;
            let root = gallery_root(&project_dir, &root_arg)?;
            let query: GalleryQuery = match &query {
                Some(raw) => serde_json::from_str(raw)
                    .map_err(|e| invalid_input(format!("--query is not a GalleryQuery: {e}")))?,
                None => GalleryQuery::default(),
            };
            let result = service.gallery_list(&root, &query)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "gallery-list",
                "result": serde_json::to_value(&result).expect("gallery list serializes"),
            })))
        }
        GalleryPlaygroundCommand::GalleryDescribe {
            project_dir,
            gallery_root: root_arg,
            id,
        } => {
            let service = authoring_service(&project_dir)?;
            let root = gallery_root(&project_dir, &root_arg)?;
            let entry = service.gallery_describe(&root, &id)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "gallery-describe",
                "entry": serde_json::to_value(&entry).expect("gallery entry serializes"),
            })))
        }
        GalleryPlaygroundCommand::GalleryPreview {
            project_dir,
            gallery_root: root_arg,
            id,
            params,
            seed,
            target_path,
        } => {
            let service = authoring_service(&project_dir)?;
            let root = gallery_root(&project_dir, &root_arg)?;
            let request = GalleryPreviewRequest {
                params: optional_json_arg(&params, "--params")?,
                seed,
                target_path,
            };
            let preview = service.gallery_preview(&root, &id, &request)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "gallery-preview",
                "preview": serde_json::to_value(&preview).expect("gallery preview serializes"),
            })))
        }
        GalleryPlaygroundCommand::GalleryInstantiate {
            project_dir,
            gallery_root: root_arg,
            id,
            params,
            seed,
            target_path,
        } => {
            let service = authoring_service(&project_dir)?;
            let root = gallery_root(&project_dir, &root_arg)?;
            let request = GalleryInstantiateRequest {
                entry_id: id,
                preview: GalleryPreviewRequest {
                    params: optional_json_arg(&params, "--params")?,
                    seed,
                    target_path,
                },
            };
            let outcome = service.gallery_instantiate(&root, &request)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "gallery-instantiate",
                "outcome": serde_json::to_value(&outcome).expect("gallery outcome serializes"),
            })))
        }
        GalleryPlaygroundCommand::GalleryRemix {
            project_dir,
            gallery_root: root_arg,
            id,
            target_path,
            new_scene_id,
            author,
            at_ms,
            reason,
        } => {
            let service = authoring_service(&project_dir)?;
            let root = gallery_root(&project_dir, &root_arg)?;
            let at_ms = at_ms.unwrap_or_else(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0)
            });
            let request = GalleryRemixRequest {
                entry_id: id,
                target_path,
                new_scene_id,
                author,
                at_ms,
                reason,
            };
            let outcome = service.gallery_remix(&root, &request)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "gallery-remix",
                "remix": serde_json::to_value(&outcome).expect("gallery remix serializes"),
            })))
        }
        GalleryPlaygroundCommand::PlaygroundRun {
            project_dir,
            path,
            flow,
        } => {
            let service = authoring_service(&project_dir)?;
            let flow: PlaygroundFlow = serde_json::from_str(&flow)
                .map_err(|e| invalid_input(format!("--flow is not a PlaygroundFlow: {e}")))?;
            // One-shot surface: the session books live for this
            // invocation only, but the whole flow runs inside it
            // — the same cores and semantics as an SDK session.
            let session = PlaygroundSession::new();
            let report = service.playground_run_at(&path, &flow, &session, apply)?;
            if report.completed {
                Ok(Outcome::Json(json!({
                    "ok": true,
                    "command": "playground-run",
                    "report": serde_json::to_value(&report).expect("report serializes"),
                })))
            } else {
                Err(CliError::PlaygroundIncomplete(report))
            }
        }
        GalleryPlaygroundCommand::PlaygroundSnapshot { project_dir, path } => {
            let service = authoring_service(&project_dir)?;
            let session = PlaygroundSession::new();
            let snapshot = service.playground_snapshot_at(&path, &session)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "playground-snapshot",
                "snapshot": serde_json::to_value(&snapshot).expect("snapshot serializes"),
            })))
        }
    }
}
