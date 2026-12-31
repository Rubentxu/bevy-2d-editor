//! Localization batch commands (TASK-802).
//!
//! One file-based verb over the shared
//! [`crate::localization_service::LocalizationService`] (TASK-227):
//! `localization-apply-batch` reads a catalog JSON file, merges one
//! batch file (JSON/YAML full catalog, PO/XLIFF locale slice) under
//! an expected revision through `import_batch_idempotent`, and
//! writes the merged catalog back only after the whole merge
//! validated — a malformed batch, a stale revision or a scope
//! mismatch rejects with the service's shared error object before
//! anything is written, so there are no partial writes. The same
//! dispatch backs the CLI binary, the SDK persistent server, the
//! MCP generic op and the Code Mode data-plan lane (inventory id
//! `localization.apply_batch`, effect `external-write`); there is
//! no WebMcp surface because the verb reads/writes host files, so
//! in a browser session the case is delivered to the host instead
//! of gaining filesystem access there.

use clap::Subcommand;
use editor_model::localization::{LocalizationCatalog, LocalizationFormat};
use serde_json::json;
use std::path::{Path, PathBuf};

use super::{CliError, Outcome};
use crate::localization_service::{LocalizationService, LocalizationServiceError};

#[derive(Debug, Subcommand)]
pub(super) enum LocalizationCommand {
    /// Validate and apply one localization batch file to a catalog
    /// JSON file (TASK-802): merges en/es (or any locale slice)
    /// under `--expected-revision`, writes the merged catalog to
    /// `--out` (default: in place over `--catalog`) atomically, and
    /// reports touched entries, the resulting revision and the
    /// placeholder gaps against the catalog default locale. A
    /// stale revision or a malformed batch rejects before any
    /// write; reimporting an identical batch changes nothing.
    LocalizationApplyBatch {
        /// Catalog JSON file to read (and update in place by default).
        #[arg(long)]
        catalog: PathBuf,
        /// Batch file to merge (JSON/YAML full catalog or PO/XLIFF slice).
        #[arg(long)]
        batch: PathBuf,
        /// Batch format: `json` (default), `yaml`, `po` or `xliff`.
        #[arg(long)]
        format: Option<String>,
        /// Catalog revision the caller read before composing the batch.
        #[arg(long)]
        expected_revision: u64,
        /// Output catalog path (default: the `--catalog` path itself).
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

impl LocalizationCommand {
    pub(super) fn name(&self) -> &'static str {
        match self {
            LocalizationCommand::LocalizationApplyBatch { .. } => "localization-apply-batch",
        }
    }
}

/// Caller-input failure in the localization family's own vocabulary
/// (file reads, format spelling): the shared service error object,
/// so CLI/SDK/MCP/Code Mode codes match by construction.
fn loc_invalid(message: String) -> CliError {
    CliError::Localization(LocalizationServiceError::InvalidInput(message))
}

#[allow(clippy::result_large_err)] // shared CliError: same dispatch signature as every scene_cli command
fn read_file(path: &Path, label: &str) -> Result<String, CliError> {
    std::fs::read_to_string(path)
        .map_err(|e| loc_invalid(format!("cannot read {label} file {}: {e}", path.display())))
}

/// Write `text` to `out` via a sibling temp file + rename, so a
/// failed write never leaves a torn catalog behind.
#[allow(clippy::result_large_err)] // shared CliError: same dispatch signature as every scene_cli command
fn write_catalog(out: &Path, text: &str) -> Result<(), CliError> {
    let mut tmp_os = out.as_os_str().to_owned();
    tmp_os.push(format!(".tmp{}", std::process::id()));
    let tmp = PathBuf::from(tmp_os);
    std::fs::write(&tmp, text)
        .map_err(|e| loc_invalid(format!("cannot write catalog {}: {e}", out.display())))?;
    std::fs::rename(&tmp, out).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        loc_invalid(format!("cannot write catalog {}: {e}", out.display()))
    })
}

#[allow(clippy::result_large_err)] // shared CliError: same dispatch signature as every scene_cli command
pub(super) fn run_localization_command(command: LocalizationCommand) -> Result<Outcome, CliError> {
    match command {
        LocalizationCommand::LocalizationApplyBatch {
            catalog,
            batch,
            format,
            expected_revision,
            out,
        } => {
            let format = match format {
                Some(raw) => LocalizationFormat::parse(&raw)
                    .map_err(|e| loc_invalid(format!("unknown --format {raw:?}: {e}")))?,
                None => LocalizationFormat::Json,
            };
            let catalog_text = read_file(&catalog, "catalog")?;
            let seed = LocalizationCatalog::from_json(&catalog_text).map_err(CliError::from)?;
            let batch_text = read_file(&batch, "batch")?;
            let mut service = LocalizationService::new(seed);
            let outcome = service
                .import_batch_idempotent(&batch_text, format, expected_revision)
                .map_err(CliError::from)?;
            let report = service
                .placeholder_report(&service.catalog().default_locale.clone())
                .map_err(CliError::from)?;
            let out_path = out.unwrap_or_else(|| catalog.clone());
            if outcome.changed || out_path != catalog {
                let written = service.catalog().to_json().map_err(CliError::from)?;
                write_catalog(&out_path, &written)?;
            }
            let mut keys: Vec<String> = service.catalog().entries.keys().cloned().collect();
            keys.sort();
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "localization-apply-batch",
                "catalog_path": out_path.display().to_string(),
                "touched": outcome.touched,
                "changed": outcome.changed,
                "revision": outcome.revision,
                "entries": keys.len(),
                "keys": keys,
                "placeholder_issues": serde_json::to_value(&report.issues)
                    .expect("placeholder issues serialize"),
            })))
        }
    }
}
