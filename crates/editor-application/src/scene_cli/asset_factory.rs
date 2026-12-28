//! Asset Factory command arms (TASK-228), extracted from `run` for stack hygiene (see the intercept in `run`). Parsing (the `AssetFactoryCommand` subcommand
//! enum), its command-name mapping and its handler live
//! here together (TASK-703); the shared envelope/error/
//! exit-code contract stays in `super` (mod.rs).

use crate::extension::asset_factory::{
    AssetFactory, AssetKind, GenerateRequest, ImportEntry, cli_factory, load_recipe_registry,
    save_recipe_registry,
};
use crate::session::EditorSession;
use clap::Subcommand;
use editor_model::principal::Principal;
use editor_model::recipes::RecipeRegistry;
use editor_model::time::Timestamp;
use serde_json::json;
use std::path::PathBuf;

use super::{CliError, Outcome, invalid_input, kit_session, parse_json_arg};

#[derive(Debug, Subcommand)]
pub(super) enum AssetFactoryCommand {
    /// List Asset Factory providers with capabilities, budgets
    /// and credential references (never secrets) (TASK-228, C22).
    AssetProviderList {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
    },
    /// List Asset Factory candidates with provenance and review
    /// state (TASK-228, C22).
    AssetCandidateList {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
    },
    /// Generate one asset candidate via a provider. NEVER
    /// publishes: the candidate stays pending until
    /// `asset-approve` (TASK-228, C22). The real HTTP provider
    /// (`http.image`) registers only when `ASSET_FACTORY_HTTP_URL`
    /// is configured; credentials resolve from the environment,
    /// never from arguments or the project.
    AssetGenerate {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Provider id, e.g. `fake.image`, `procedural.audio`, `http.image`.
        #[arg(long)]
        provider: String,
        /// Asset kind: `image`, `audio` or `animation`.
        #[arg(long)]
        kind: String,
        /// Intended derivative id published to on approval.
        #[arg(long)]
        derivative: String,
        /// Mandatory seed (determinism anchor).
        #[arg(long)]
        seed: u64,
        /// Optional prompt recorded in provenance.
        #[arg(long)]
        prompt: Option<String>,
        /// Art profile name to apply (`pixel-art`, `retro-sfx`, `sprite-loop`, …).
        #[arg(long)]
        profile: Option<String>,
        /// Caller parameters as a JSON object (overlays the profile).
        #[arg(long)]
        parameters: Option<String>,
        /// Requesting author principal wire string (default `user`).
        #[arg(long)]
        author: Option<String>,
    },
    /// Approve a pending candidate and publish it atomically via
    /// C02 (TASK-228, C22). Generation alone never publishes.
    AssetApprove {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Candidate id to approve.
        #[arg(long)]
        candidate_id: String,
        /// Reviewer principal wire string (default `user`).
        #[arg(long)]
        reviewer: Option<String>,
        /// Expected C02 registry revision (optimistic gate).
        #[arg(long)]
        expected_revision: Option<u64>,
    },
    /// Reject a pending candidate with a recorded reason
    /// (terminal; never publishes) (TASK-228, C22).
    AssetReject {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Candidate id to reject.
        #[arg(long)]
        candidate_id: String,
        /// Recorded rejection reason (non-empty).
        #[arg(long)]
        reason: String,
        /// Reviewer principal wire string (default `user`).
        #[arg(long)]
        reviewer: Option<String>,
    },
    /// Batch-import a directory of existing asset files as
    /// pending candidates with content-hash dedup (TASK-228, C22).
    /// Reports processed/created/duplicates/errors; approval is a
    /// separate per-candidate step.
    AssetImportBatch {
        /// Project directory holding the scene layout.
        #[arg(long)]
        project_dir: PathBuf,
        /// Directory holding the source files (non-recursive).
        #[arg(long)]
        input_dir: PathBuf,
        /// Art profile applied to every imported candidate.
        #[arg(long)]
        profile: Option<String>,
        /// Importing author principal wire string (default `user`).
        #[arg(long)]
        author: Option<String>,
    },
}

impl AssetFactoryCommand {
    pub(super) fn name(&self) -> &'static str {
        match self {
            AssetFactoryCommand::AssetProviderList { .. } => "asset-provider-list",
            AssetFactoryCommand::AssetCandidateList { .. } => "asset-candidate-list",
            AssetFactoryCommand::AssetGenerate { .. } => "asset-generate",
            AssetFactoryCommand::AssetApprove { .. } => "asset-approve",
            AssetFactoryCommand::AssetReject { .. } => "asset-reject",
            AssetFactoryCommand::AssetImportBatch { .. } => "asset-import-batch",
        }
    }
}

/// Wall-clock milliseconds for Asset Factory provenance stamps.
fn asset_factory_now() -> Timestamp {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    Timestamp(ms)
}

/// Parse an author/reviewer principal wire string (default `user`).
fn asset_principal(raw: &Option<String>) -> Result<Principal, CliError> {
    let wire = raw.as_deref().unwrap_or("user");
    Principal::parse(wire).map_err(|e| invalid_input(format!("invalid principal {wire:?}: {e}")))
}

/// Load the Asset Factory + C02 recipe registry from the project
/// store (TASK-228). Providers are host wiring (`cli_factory()`);
/// candidates/ledger/profiles/recipes hydrate from the store.
fn load_asset_factory(session: &EditorSession) -> Result<(AssetFactory, RecipeRegistry), CliError> {
    let mut factory = cli_factory();
    factory.load_from_store(session.store())?;
    let recipes = load_recipe_registry(session.store())?;
    Ok((factory, recipes))
}

/// Persist factory + C02 registry after a mutating Asset Factory
/// command (TASK-228).
fn save_asset_factory(
    session: &EditorSession,
    factory: &AssetFactory,
    recipes: &RecipeRegistry,
) -> Result<(), CliError> {
    factory.save_to_store(session.store())?;
    save_recipe_registry(session.store(), recipes)?;
    Ok(())
}

/// Asset Factory command arms (TASK-228), extracted from `run`
/// for stack hygiene (see the intercept in `run`).
pub(super) fn run_asset_factory_command(command: AssetFactoryCommand) -> Result<Outcome, CliError> {
    match command {
        AssetFactoryCommand::AssetProviderList { project_dir } => {
            let session = kit_session(&project_dir)?;
            let (factory, _recipes) = load_asset_factory(&session)?;
            let providers = factory.list_providers();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "asset-provider-list",
                "count": providers.len(),
                "providers": serde_json::to_value(&providers).expect("summaries serialize"),
                "profiles": serde_json::to_value(factory.list_profiles()).expect("profiles serialize"),
                "offline_policy": factory.offline_policy(),
            })))
        }
        AssetFactoryCommand::AssetCandidateList { project_dir } => {
            let session = kit_session(&project_dir)?;
            let (factory, recipes) = load_asset_factory(&session)?;
            let candidates = factory.candidate_summaries();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "asset-candidate-list",
                "count": candidates.len(),
                "candidates": candidates,
                "ledger": serde_json::to_value(factory.ledger()).expect("ledger serializes"),
                "recipes_revision": recipes.revision(),
            })))
        }
        AssetFactoryCommand::AssetGenerate {
            project_dir,
            provider,
            kind,
            derivative,
            seed,
            prompt,
            profile,
            parameters,
            author,
        } => {
            let session = kit_session(&project_dir)?;
            let (mut factory, recipes) = load_asset_factory(&session)?;
            let kind = AssetKind::parse(&kind).ok_or_else(|| {
                invalid_input(format!(
                    "--kind must be image, audio or animation, got {kind:?}"
                ))
            })?;
            let parameters = match &parameters {
                Some(raw) => parse_json_arg(raw, "parameters")?,
                None => json!({}),
            };
            let candidate = factory.generate(GenerateRequest {
                provider_id: provider,
                kind,
                derivative_id: derivative,
                prompt,
                seed: Some(seed),
                parameters,
                profile,
                author: asset_principal(&author)?,
                created_at: asset_factory_now(),
            })?;
            // Generation is candidate-only: persist the pending
            // candidate; publication requires asset-approve.
            save_asset_factory(&session, &factory, &recipes)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "asset-generate",
                "candidate": candidate.summary(),
                "published": false,
            })))
        }
        AssetFactoryCommand::AssetApprove {
            project_dir,
            candidate_id,
            reviewer,
            expected_revision,
        } => {
            let session = kit_session(&project_dir)?;
            let (mut factory, mut recipes) = load_asset_factory(&session)?;
            let outcome = factory.approve(
                &candidate_id,
                &mut recipes,
                asset_principal(&reviewer)?,
                asset_factory_now(),
                expected_revision,
            )?;
            save_asset_factory(&session, &factory, &recipes)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "asset-approve",
                "candidate_id": outcome.candidate_id,
                "derivative_id": outcome.derivative_id.as_str(),
                "fingerprint": outcome.fingerprint,
                "revision": outcome.publish.revision,
                "already_fresh": outcome.publish.already_fresh,
            })))
        }
        AssetFactoryCommand::AssetReject {
            project_dir,
            candidate_id,
            reason,
            reviewer,
        } => {
            let session = kit_session(&project_dir)?;
            let (mut factory, recipes) = load_asset_factory(&session)?;
            let rejected = factory.reject(
                &candidate_id,
                asset_principal(&reviewer)?,
                asset_factory_now(),
                &reason,
            )?;
            save_asset_factory(&session, &factory, &recipes)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "asset-reject",
                "candidate": rejected.summary(),
            })))
        }
        AssetFactoryCommand::AssetImportBatch {
            project_dir,
            input_dir,
            profile,
            author,
        } => {
            let session = kit_session(&project_dir)?;
            let (mut factory, recipes) = load_asset_factory(&session)?;
            let mut paths: Vec<PathBuf> = Vec::new();
            let read_dir = std::fs::read_dir(&input_dir).map_err(|e| {
                invalid_input(format!(
                    "cannot read --input-dir {}: {e}",
                    input_dir.display()
                ))
            })?;
            for entry in read_dir {
                let entry = entry.map_err(|e| {
                    invalid_input(format!("cannot read input directory entry: {e}"))
                })?;
                if entry.path().is_file() {
                    paths.push(entry.path());
                }
            }
            paths.sort();
            let mut entries = Vec::with_capacity(paths.len());
            for path in &paths {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.display().to_string());
                // A read failure is a CLI-layer IO error (canonical
                // `invalid_input`, exit 5, same as the `read_dir`
                // failure above): an unreadable file must never
                // masquerade as a valid empty file in the importer's
                // per-entry report. A genuinely empty file still
                // reads as zero bytes and keeps that contract.
                let bytes = std::fs::read(path).map_err(|e| {
                    invalid_input(format!("cannot read input file {}: {e}", path.display()))
                })?;
                entries.push(ImportEntry { name, bytes });
            }
            let report = factory.import_batch(
                entries,
                profile.as_deref(),
                asset_principal(&author)?,
                asset_factory_now(),
            )?;
            save_asset_factory(&session, &factory, &recipes)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "asset-import-batch",
                "report": serde_json::to_value(&report).expect("report serializes"),
            })))
        }
    }
}
