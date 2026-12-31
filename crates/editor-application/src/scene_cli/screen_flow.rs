//! Screen-flow transition commands (TASK-805).
//!
//! One file-based verb over the pure screen-flow contract
//! ([`editor_model::screen_flow`]: `ScreenFlowConfig`,
//! `validate_config`, TASK-630/778): `screen-flow-set-transition`
//! reads a flow config JSON file, retargets one declared
//! transition (`--from` + `--event` identify the edge) to a new
//! destination/kind, validates the whole resulting document, and
//! writes it back only after validation passed — a dangling
//! destination or an impossible route rejects with the shared
//! error object before anything is written, so there are no
//! partial writes. `--expected-revision` carries the SHA-256 hex
//! digest of the file bytes the caller read (the same revision
//! vocabulary `SceneService` uses for scenes, TASK-172); a moved
//! file rejects as `revision_conflict`. The same dispatch backs
//! the CLI binary, the SDK persistent server, the MCP generic op
//! and the Code Mode data-plan lane (inventory id
//! `screen_flow.set_transition`, effect `external-write`); there
//! is no WebMcp surface because the verb reads/writes host files,
//! so in a browser session the case is delivered to the host
//! instead of gaining filesystem access there.

use clap::Subcommand;
use editor_model::error_code::ErrorCode;
use editor_model::screen_flow::{NavKind, ScreenFlowConfig, ScreenFlowError, validate_config};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

use super::{CliError, Outcome};

#[derive(Debug, Subcommand)]
pub(super) enum ScreenFlowCommand {
    /// Validate and change one declared screen-flow transition in
    /// a config JSON file (TASK-805): retargets the `--from` /
    /// `--event` edge to `--to` with `--kind`
    /// (`push`/`pop`/`pop_to_root`/`replace`), validates the whole
    /// document, and writes it back atomically only on success.
    /// `--expected-revision` is the SHA-256 hex digest of the file
    /// the caller read; a stale revision, a missing edge or an
    /// invalid resulting config rejects before any write.
    ScreenFlowSetTransition {
        /// Screen-flow config JSON file to read and update.
        #[arg(long)]
        config: PathBuf,
        /// Origin screen of the transition edge to change.
        #[arg(long)]
        from: String,
        /// Event name of the transition edge to change.
        #[arg(long)]
        event: String,
        /// New destination screen id.
        #[arg(long)]
        to: String,
        /// New navigation kind: `push`, `pop`, `pop_to_root` or `replace`.
        #[arg(long)]
        kind: String,
        /// SHA-256 hex digest of the config bytes previously read.
        #[arg(long)]
        expected_revision: Option<String>,
    },
}

impl ScreenFlowCommand {
    pub(super) fn name(&self) -> &'static str {
        match self {
            ScreenFlowCommand::ScreenFlowSetTransition { .. } => "screen-flow-set-transition",
        }
    }
}

/// Caller-visible failure in the screen-flow family's own
/// vocabulary: codes mirror the shared scene-service mapping
/// (`revision_conflict` / `not_found` / `invalid_input`), so CLI,
/// SDK, MCP and Code Mode rejections are equivalent by
/// construction.
#[derive(Debug)]
pub(super) enum ScreenFlowCliError {
    /// The config file moved since the caller read it.
    RevisionConflict {
        /// SHA-256 hex digest the caller expected.
        expected: String,
        /// SHA-256 hex digest currently stored.
        actual: String,
    },
    /// No declared transition matches (`--from`, `--event`).
    NotFound(String),
    /// Malformed input, unreadable file, or a resulting config
    /// that fails `validate_config`.
    InvalidInput(String),
}

impl ScreenFlowCliError {
    pub(super) fn code(&self) -> ErrorCode {
        match self {
            Self::RevisionConflict { .. } => ErrorCode::RevisionConflict,
            Self::NotFound(_) => ErrorCode::NotFound,
            Self::InvalidInput(_) => ErrorCode::InvalidInput,
        }
    }

    fn message(&self) -> String {
        match self {
            Self::RevisionConflict { expected, actual } => format!(
                "screen-flow config revision conflict: expected {expected}, actual {actual}"
            ),
            Self::NotFound(message) | Self::InvalidInput(message) => message.clone(),
        }
    }

    pub(super) fn error_object(&self) -> Value {
        let mut error = json!({ "code": self.code().as_str(), "message": self.message() });
        if let Self::RevisionConflict { expected, actual } = self {
            error["expected_revision"] = json!(expected);
            error["actual_revision"] = json!(actual);
        }
        error
    }
}

impl From<ScreenFlowError> for ScreenFlowCliError {
    fn from(error: ScreenFlowError) -> Self {
        match &error {
            ScreenFlowError::NoTransition { from, event } => {
                Self::NotFound(format!("no transition from '{from}' on event '{event}'"))
            }
            _ => Self::InvalidInput(error.to_string()),
        }
    }
}

fn flow_invalid(message: String) -> CliError {
    CliError::ScreenFlow(ScreenFlowCliError::InvalidInput(message))
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

#[allow(clippy::result_large_err)] // shared CliError: same dispatch signature as every scene_cli command
fn parse_kind(raw: &str) -> Result<NavKind, CliError> {
    match raw {
        "push" => Ok(NavKind::Push),
        "pop" => Ok(NavKind::Pop),
        "pop_to_root" => Ok(NavKind::PopToRoot),
        "replace" => Ok(NavKind::Replace),
        other => Err(flow_invalid(format!(
            "unknown --kind {other:?}: expected push, pop, pop_to_root or replace"
        ))),
    }
}

/// Write `text` to `out` via a sibling temp file + rename, so a
/// failed write never leaves a torn config behind.
#[allow(clippy::result_large_err)] // shared CliError: same dispatch signature as every scene_cli command
fn write_config(out: &Path, text: &str) -> Result<(), CliError> {
    let mut tmp_os = out.as_os_str().to_owned();
    tmp_os.push(format!(".tmp{}", std::process::id()));
    let tmp = PathBuf::from(tmp_os);
    std::fs::write(&tmp, text)
        .map_err(|e| flow_invalid(format!("cannot write config {}: {e}", out.display())))?;
    std::fs::rename(&tmp, out).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        flow_invalid(format!("cannot write config {}: {e}", out.display()))
    })
}

#[allow(clippy::result_large_err)] // shared CliError: same dispatch signature as every scene_cli command
pub(super) fn run_screen_flow_command(command: ScreenFlowCommand) -> Result<Outcome, CliError> {
    match command {
        ScreenFlowCommand::ScreenFlowSetTransition {
            config,
            from,
            event,
            to,
            kind,
            expected_revision,
        } => {
            let bytes = std::fs::read(&config).map_err(|e| {
                flow_invalid(format!("cannot read config file {}: {e}", config.display()))
            })?;
            let actual = sha256_hex(&bytes);
            if let Some(expected) = &expected_revision
                && expected != &actual
            {
                return Err(CliError::ScreenFlow(ScreenFlowCliError::RevisionConflict {
                    expected: expected.clone(),
                    actual,
                }));
            }
            let mut flow: ScreenFlowConfig = serde_json::from_slice(&bytes).map_err(|e| {
                flow_invalid(format!(
                    "cannot parse config file {}: {e}",
                    config.display()
                ))
            })?;
            let kind = parse_kind(&kind)?;
            let mut found = false;
            for edge in flow.transitions.iter_mut() {
                if edge.from == from && edge.event == event {
                    edge.to = to.clone();
                    edge.kind = kind;
                    found = true;
                    break;
                }
            }
            if !found {
                return Err(CliError::ScreenFlow(ScreenFlowCliError::NotFound(format!(
                    "no transition from '{from}' on event '{event}'"
                ))));
            }
            validate_config(&flow).map_err(|e| CliError::ScreenFlow(e.into()))?;
            let edge = flow
                .transitions
                .iter()
                .find(|t| t.from == from && t.event == event)
                .expect("edge just retargeted");
            let (resolved_to, resolved_kind) = (edge.to.clone(), edge.kind);
            let resolved_phase = flow
                .screens
                .iter()
                .find(|s| s.id == resolved_to)
                .map(|s| s.phase.clone())
                .unwrap_or_default();
            let written = serde_json::to_string_pretty(&flow)
                .map_err(|e| flow_invalid(format!("cannot serialize config: {e}")))?;
            write_config(&config, &written)?;
            Ok(Outcome::Json(json!({
                "ok": true,
                "command": "screen-flow-set-transition",
                "config_path": config.display().to_string(),
                "from": from,
                "event": event,
                "to": resolved_to,
                "kind": resolved_kind,
                "resolved_phase": resolved_phase,
                "revision": sha256_hex(written.as_bytes()),
                "screens": flow.screens.len(),
                "transitions": flow.transitions.len(),
            })))
        }
    }
}
