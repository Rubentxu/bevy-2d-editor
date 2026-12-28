//! Selection, ChangeSet and discovery proposal commands (TASK-247/248/249). Parsing (the `ProposalCommand` subcommand
//! enum), its command-name mapping and its handler live
//! here together (TASK-703); the shared envelope/error/
//! exit-code contract stays in `super` (mod.rs).

use crate::discovery::{CompositionPlan, DiscoveryQuery};
use clap::Subcommand;
use editor_model::operation_log::ApplyCommandFn;
use editor_model::pending_change_set::PendingChangeSet;
use editor_model::semantic_selection::{NewAnnotation, Selection};
use serde_json::json;
use std::path::PathBuf;

use super::{CliError, Outcome, authoring_service, invalid_input, scene_envelope};

#[derive(Debug, Subcommand)]
pub(super) enum ProposalCommand {
    /// Resolve a semantic selection (TASK-247) against a
    /// stored scene. `--selection` is a `Selection` JSON
    /// document whose refs carry the revision the caller
    /// observed; a stale ref fails with the typed
    /// `revision_conflict` error and resolves nothing. The
    /// operation is read-only: nothing is written.
    SelectionResolve {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        /// `Selection` JSON (`{"refs":[{target, observed_revision}]}`).
        #[arg(long)]
        selection: String,
    },
    /// Create an annotation over a selection (TASK-247).
    /// `--annotation` is a `NewAnnotation` JSON document; the
    /// annotation is returned in the envelope and is **not**
    /// persisted — creating it never modifies the project.
    SelectionAnnotate {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        /// `NewAnnotation` JSON.
        #[arg(long)]
        annotation: String,
    },
    /// Preview a transactional ChangeSet proposal (TASK-248) on a clone; stored scene never written.
    ChangeSetPreview {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        /// `PendingChangeSet` JSON.
        #[arg(long)]
        change_set: String,
    },
    /// Apply a transactional ChangeSet proposal atomically (TASK-248); any failure leaves the stored scene byte-identical.
    ChangeSetApply {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        /// `PendingChangeSet` JSON.
        #[arg(long)]
        change_set: String,
    },
    /// Reject a ChangeSet proposal (TASK-248) without writing anything.
    ChangeSetReject {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        /// `PendingChangeSet` JSON.
        #[arg(long)]
        change_set: String,
    },
    /// Run a contextual discovery query (TASK-249) over a stored scene. Read-only.
    DiscoveryQuery {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        /// `DiscoveryQuery` JSON.
        #[arg(long)]
        query: String,
    },
    /// Validate a composition plan (TASK-249); the report names blocked steps and executes nothing.
    DiscoveryPlan {
        #[arg(long)]
        project_dir: PathBuf,
        #[arg(long)]
        path: String,
        /// `CompositionPlan` JSON.
        #[arg(long)]
        plan: String,
    },
}

impl ProposalCommand {
    pub(super) fn name(&self) -> &'static str {
        match self {
            ProposalCommand::SelectionResolve { .. } => "selection-resolve",
            ProposalCommand::SelectionAnnotate { .. } => "selection-annotate",
            ProposalCommand::ChangeSetPreview { .. } => "change-set-preview",
            ProposalCommand::ChangeSetApply { .. } => "change-set-apply",
            ProposalCommand::ChangeSetReject { .. } => "change-set-reject",
            ProposalCommand::DiscoveryQuery { .. } => "discovery-query",
            ProposalCommand::DiscoveryPlan { .. } => "discovery-plan",
        }
    }
}

/// Selection, ChangeSet and discovery proposal commands (TASK-247/248/249).
///
/// Group handler for the TASK-279 dispatch table in `run`: owns
/// exactly these variants; arm bodies are unchanged from the
/// former single `run` match (observable output is identical).
pub(super) fn run_proposal_command(
    command: ProposalCommand,
    apply: &dyn ApplyCommandFn,
) -> Result<Outcome, CliError> {
    match command {
        ProposalCommand::SelectionResolve {
            project_dir,
            path,
            selection,
        } => {
            let service = authoring_service(&project_dir)?;
            let selection: Selection = serde_json::from_str(&selection)
                .map_err(|e| invalid_input(format!("--selection is not a Selection: {e}")))?;
            let resolved = service.resolve_selection_at(&path, &selection)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "selection-resolve",
                "resolved": serde_json::to_value(&resolved).expect("resolved refs serialize"),
            })))
        }
        ProposalCommand::SelectionAnnotate {
            project_dir,
            path,
            annotation,
        } => {
            let service = authoring_service(&project_dir)?;
            let new_annotation: NewAnnotation = serde_json::from_str(&annotation)
                .map_err(|e| invalid_input(format!("--annotation is not a NewAnnotation: {e}")))?;
            let created = service.annotate_at(&path, &new_annotation)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "selection-annotate",
                "annotation": serde_json::to_value(&created).expect("annotation serializes"),
            })))
        }
        ProposalCommand::ChangeSetPreview {
            project_dir,
            path,
            change_set,
        } => {
            let service = authoring_service(&project_dir)?;
            let cs: PendingChangeSet = serde_json::from_str(&change_set).map_err(|e| {
                invalid_input(format!("--change-set is not a PendingChangeSet: {e}"))
            })?;
            let preview = service.preview_change_set_at(&path, &cs, apply)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "change-set-preview",
                "change_id": preview.change_id,
                "base_revision": preview.base_revision,
                "preview_revision": preview.preview_revision,
                "diff": serde_json::to_value(&preview.diff).expect("diff serializes"),
            })))
        }
        ProposalCommand::ChangeSetApply {
            project_dir,
            path,
            change_set,
        } => {
            let service = authoring_service(&project_dir)?;
            let cs: PendingChangeSet = serde_json::from_str(&change_set).map_err(|e| {
                invalid_input(format!("--change-set is not a PendingChangeSet: {e}"))
            })?;
            let (info, applied) = service.apply_change_set_at(&path, &cs, apply)?;
            let recorded = service.change_set_history().get_log_size();
            Ok(Outcome::Json(scene_envelope(
                &info,
                "change-set-apply",
                json!({
                    "change_id": applied.change_id,
                    "base_revision": applied.base_revision,
                    "new_revision": applied.new_revision,
                    "diff": serde_json::to_value(&applied.diff).expect("diff serializes"),
                    "op_count": applied.ops.len(),
                    // TASK-263: the applied proposal is recorded in the
                    // shared OperationLog history on this path too;
                    // the count proves the recording happened.
                    "recorded_history_entries": recorded,
                }),
            )))
        }
        ProposalCommand::ChangeSetReject {
            project_dir,
            path,
            change_set,
        } => {
            let service = authoring_service(&project_dir)?;
            let cs: PendingChangeSet = serde_json::from_str(&change_set).map_err(|e| {
                invalid_input(format!("--change-set is not a PendingChangeSet: {e}"))
            })?;
            let (info, rejected_id) = service.reject_change_set_at(&path, &cs)?;
            Ok(Outcome::Json(scene_envelope(
                &info,
                "change-set-reject",
                json!({ "rejected": true, "change_id": rejected_id }),
            )))
        }
        ProposalCommand::DiscoveryQuery {
            project_dir,
            path,
            query,
        } => {
            let service = authoring_service(&project_dir)?;
            let query: DiscoveryQuery = serde_json::from_str(&query)
                .map_err(|e| invalid_input(format!("--query is not a DiscoveryQuery: {e}")))?;
            let result = service.discover_at(&path, &query)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "discovery-query",
                "result": serde_json::to_value(&result).expect("discovery result serializes"),
            })))
        }
        ProposalCommand::DiscoveryPlan {
            project_dir,
            path,
            plan,
        } => {
            let service = authoring_service(&project_dir)?;
            let plan: CompositionPlan = serde_json::from_str(&plan)
                .map_err(|e| invalid_input(format!("--plan is not a CompositionPlan: {e}")))?;
            let report = service.plan_at(&path, &plan)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "discovery-plan",
                "report": serde_json::to_value(&report).expect("plan report serializes"),
            })))
        }
    }
}
