//! `game_operation` — typed Rust consumption of one
//! `editor-build-cli` result (TASK-602, L17-05 R22).
//!
//! [`crate::doctor::game_build_cli::execute`] returns the raw
//! TASK-587 envelope as stdout/stderr text plus an exit code —
//! the format CLI binaries print verbatim. An in-process Rust
//! caller needs the same guarantees the TypeScript `GameSdk`
//! (`frontend/src/sdk/game.ts`) gives its callers, without
//! re-deriving them per call site:
//!
//! - A blocked plan is a *successful* envelope on stdout with
//!   exit 1 (`ok: true`, `phase: "blocked"`): the parser returns
//!   it as an outcome carrying every structured diagnostic, so
//!   "re-plan" is distinguishable from a failed operation.
//! - Revision fields reflect the two identities from
//!   `identity` — A: `revision`/`plan_fingerprint` (the
//!   `game.plan` fingerprint) and B: `build_id` (the SHA-256 of
//!   `BUILD-INFO.json`) — while the full legacy payload stays
//!   untouched in `payload` (top-level `fingerprint`,
//!   `plan_fingerprint`, `build_info_sha256`, …), so existing
//!   consumers of the TASK-580/582/587 format keep working.
//! - An empty or non-JSON response, a crossed operation (the
//!   envelope answers a different operation than the one
//!   invoked) and a session phase without
//!   `identity.operation_id` are explicit
//!   [`GameOperationError`] variants — never a panic and never
//!   an ambiguous raw string. A failed operation keeps its
//!   stable `code`, `phase`, `next_action`, `identity` and any
//!   `error.diagnostics` in [`GameOperationError::OperationFailed`].
//!
//! The parser is transport-free: it validates one already
//! produced [`GameBuildExecResult`], whether it came from
//! `execute` in-process or was captured from the CLI binary.

use serde_json::{Value, json};

use crate::doctor::game_build_cli::GameBuildExecResult;

/// Successful typed outcome of one game operation. `payload`
/// is the complete TASK-587 envelope, byte-for-byte the value
/// the CLI printed; the scalar fields are typed views over it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameOperationOutcome {
    /// Exit code of the underlying invocation. A blocked plan
    /// carries 1 here while still being an outcome (see module
    /// docs); check `blocked`/`phase`, not only the exit code.
    pub exit_code: i32,
    /// Envelope `operation` (== the expected operation).
    pub operation: String,
    /// Envelope `phase` (`planned`, `blocked`, `built`, …).
    pub phase: String,
    /// Envelope `identity` object, verbatim.
    pub identity: Value,
    /// Revision A from `identity`: `revision`, falling back to
    /// `plan_fingerprint`, then `fingerprint`.
    pub revision: Option<String>,
    /// Plan fingerprint from `identity`: `plan_fingerprint`,
    /// falling back to `revision`, then `fingerprint`. Same
    /// value as `revision` on every current producer.
    pub plan_fingerprint: Option<String>,
    /// Build identity B from `identity.build_id` (falling back
    /// to the legacy top-level `build_info_sha256`/`build_id`
    /// fields when identity lacks it).
    pub build_id: Option<String>,
    /// `identity.operation_id` for session operations.
    pub operation_id: Option<String>,
    /// Envelope `next_action` (`build`, `replan`, `play`, …).
    pub next_action: String,
    /// Envelope `progress` object, verbatim.
    pub progress: Value,
    /// True when the response reports a blocked plan
    /// (`blocked: true` or `phase: "blocked"`).
    pub blocked: bool,
    /// Structured diagnostics preserved from the payload:
    /// `plan.diagnostics` for a (blocked) plan, else
    /// `error.diagnostics` when present, else empty. Objects
    /// for plan diagnostics; strings for build `blocked_plan`
    /// lines.
    pub diagnostics: Vec<Value>,
    /// The complete envelope value, unchanged.
    pub payload: Value,
}

/// Typed failure to interpret or execute one game operation.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GameOperationError {
    /// Neither stdout nor stderr carried any text.
    #[error("game operation '{operation}' returned an empty response (exit {exit_code})")]
    EmptyResponse {
        /// Operation the caller invoked.
        operation: String,
        /// Exit code of the empty invocation.
        exit_code: i32,
    },
    /// The response text was not the documented envelope:
    /// non-JSON, not an object, or missing `ok`/`operation`.
    #[error(
        "game operation '{operation}' returned a malformed response (exit {exit_code}): {detail}"
    )]
    MalformedResponse {
        /// Operation the caller invoked.
        operation: String,
        /// Exit code of the invocation.
        exit_code: i32,
        /// What was wrong with the response text.
        detail: String,
    },
    /// The envelope answers a different operation than the one
    /// invoked (crossed responses must never be consumed as
    /// the requested operation's result).
    #[error("game operation '{expected}' received a response for crossed operation '{actual}'")]
    CrossedOperation {
        /// Operation the caller invoked.
        expected: String,
        /// Operation the envelope actually names.
        actual: String,
    },
    /// A session phase (`running`, `stopped`, `cancelled`,
    /// `exited`) arrived without `identity.operation_id`: the
    /// caller cannot manage or even name that session.
    #[error(
        "game operation '{operation}' phase '{phase}' claims a session without identity.operation_id"
    )]
    MissingSessionId {
        /// Operation the caller invoked.
        operation: String,
        /// Phase that claims a session.
        phase: String,
    },
    /// The operation ran and failed: stable code, phase, next
    /// action, identity and diagnostics preserved from the
    /// error envelope.
    #[error(
        "game operation '{operation}' failed ({code}, phase {phase}, next_action {next_action}): {message}"
    )]
    OperationFailed {
        /// Operation the envelope names (`"unknown"` for
        /// pre-dispatch usage failures).
        operation: String,
        /// Envelope `phase`.
        phase: String,
        /// Stable machine `error.code`.
        code: String,
        /// Human-readable `error.message`.
        message: String,
        /// Envelope `next_action`.
        next_action: String,
        /// Envelope `identity` object (revision known so far).
        identity: Value,
        /// `error.diagnostics` when the producer sent them.
        diagnostics: Vec<Value>,
        /// The complete error envelope, unchanged.
        payload: Value,
    },
}

fn non_empty_str(value: &Value) -> Option<String> {
    value.as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

fn identity_string(identity: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| identity.get(*key).and_then(non_empty_str))
}

fn payload_string(payload: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| payload.get(*key).and_then(non_empty_str))
}

fn diagnostics_of(payload: &Value) -> Vec<Value> {
    for source in [
        payload.pointer("/plan/diagnostics"),
        payload.pointer("/error/diagnostics"),
        payload.get("diagnostics"),
    ] {
        if let Some(items) = source.and_then(Value::as_array) {
            return items.clone();
        }
    }
    Vec::new()
}

/// Phases that only make sense for a concrete play session;
/// such responses must name it via `identity.operation_id`.
fn phase_requires_session_id(operation: &str, phase: &str) -> bool {
    matches!(
        (operation, phase),
        ("play", "running")
            | ("status", "running" | "stopped" | "cancelled" | "exited")
            | ("stop", "stopped")
            | ("cancel", "cancelled")
    )
}

/// Parse one [`GameBuildExecResult`] as the typed response of
/// `expected_operation` (one of `plan`, `play`, `stop`, `build`,
/// `status`, `cancel`, `export`, `verify`).
///
/// Selection mirrors the TS `GameSdk`: stdout wins when it
/// carries text (a blocked plan rides stdout with exit 1);
/// otherwise the stderr error envelope is read. An `ok: true`
/// envelope is an outcome regardless of exit code — the exit
/// code is preserved in the outcome for callers that need it
/// (e.g. `build --run` propagating the game's exit).
pub fn parse_operation_result(
    expected_operation: &str,
    result: &GameBuildExecResult,
) -> Result<GameOperationOutcome, GameOperationError> {
    let text = if !result.stdout.trim().is_empty() {
        &result.stdout
    } else if !result.stderr.trim().is_empty() {
        &result.stderr
    } else {
        return Err(GameOperationError::EmptyResponse {
            operation: expected_operation.to_string(),
            exit_code: result.exit_code,
        });
    };
    let malformed = |detail: String| GameOperationError::MalformedResponse {
        operation: expected_operation.to_string(),
        exit_code: result.exit_code,
        detail,
    };
    let payload: Value = serde_json::from_str(text)
        .map_err(|e| malformed(format!("stdout/stderr is not JSON: {e}")))?;
    if !payload.is_object() {
        return Err(malformed("response JSON is not an object".to_string()));
    }
    let Some(ok) = payload.get("ok").and_then(Value::as_bool) else {
        return Err(malformed("response lacks boolean 'ok'".to_string()));
    };
    let Some(actual) = payload.get("operation").and_then(non_empty_str) else {
        return Err(malformed("response lacks 'operation'".to_string()));
    };
    // Pre-dispatch usage failures carry operation "unknown";
    // they still describe the expected operation's failure, so
    // they fall through to OperationFailed below instead of
    // being reported as crossed.
    if actual != expected_operation && actual != "unknown" {
        return Err(GameOperationError::CrossedOperation {
            expected: expected_operation.to_string(),
            actual,
        });
    }
    let phase = payload
        .get("phase")
        .and_then(non_empty_str)
        .unwrap_or_default();
    let next_action = payload
        .get("next_action")
        .and_then(non_empty_str)
        .unwrap_or_default();
    let identity = payload
        .get("identity")
        .cloned()
        .unwrap_or_else(|| json!({}));
    if !ok {
        let error = payload.get("error").cloned().unwrap_or(Value::Null);
        return Err(GameOperationError::OperationFailed {
            operation: actual,
            phase,
            code: error
                .get("code")
                .and_then(non_empty_str)
                .unwrap_or_else(|| "failed".to_string()),
            message: error
                .get("message")
                .and_then(non_empty_str)
                .unwrap_or_else(|| "operation failed without a message".to_string()),
            next_action,
            identity,
            diagnostics: diagnostics_of(&payload),
            payload,
        });
    }
    if phase.is_empty() {
        return Err(malformed("successful response lacks 'phase'".to_string()));
    }
    if phase_requires_session_id(expected_operation, &phase)
        && identity_string(&identity, &["operation_id"]).is_none()
    {
        return Err(GameOperationError::MissingSessionId {
            operation: expected_operation.to_string(),
            phase,
        });
    }
    let revision = identity_string(&identity, &["revision", "plan_fingerprint", "fingerprint"]);
    let plan_fingerprint =
        identity_string(&identity, &["plan_fingerprint", "revision", "fingerprint"]);
    let build_id = identity_string(&identity, &["build_id"])
        .or_else(|| payload_string(&payload, &["build_info_sha256", "build_id"]));
    let blocked = payload
        .get("blocked")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || phase == "blocked";
    let operation_id = identity_string(&identity, &["operation_id"]);
    let diagnostics = diagnostics_of(&payload);
    let progress = payload.get("progress").cloned().unwrap_or(Value::Null);
    Ok(GameOperationOutcome {
        exit_code: result.exit_code,
        operation: actual,
        phase,
        identity,
        revision,
        plan_fingerprint,
        build_id,
        operation_id,
        next_action,
        progress,
        blocked,
        diagnostics,
        payload,
    })
}
