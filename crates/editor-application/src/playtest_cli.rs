//! `playtest_cli` — batch playtest over replay JSON files
//! (TASK-254).
//!
//! Native-only batch surface over the [`crate::playtest`] service
//! (the same core the SDK server and MCP tools call):
//!
//! - `verify --replay F [--document D] [--radius N]`: plays the
//!   recording back over Bevy headless — the canonical reference
//!   Lab world by default, or the world built from scene
//!   document `D` when given (TASK-267: user projects; the world
//!   fingerprint is derived from `D` and a replay recorded
//!   against a different world fails typed `world_mismatch`).
//!   Exit 0 when verified, 1 when diverged (the JSON carries the
//!   first divergent tick, expected-vs-actual report, render
//!   window plan and the declared determinism limits).
//! - `inspect --replay F [--document D] [--tick N] [--radius N]`:
//!   recorded-side inspection; with `--document` it also plays
//!   the recording back over that document's world and reports
//!   the playback outcome. Exit 0.
//! - `render-window --replay F [--tick N] [--radius N]`: the
//!   capture plan around a tick (default: last). Pixel capture
//!   is declared NOT_RUN with its cause — see
//!   [`crate::playtest::render_window_text`]. Exit 0.
//! - `propose-correction --replay F --document F [--radius N]
//!   [--entity-id STABLE_ID]`: verifies, then diagnoses a
//!   divergence causally (TASK-268: observation by StableId,
//!   ranked hypotheses, correction). Only when document
//!   translation drift is sufficiently supported does it build
//!   and stage (never apply) a TASK-248 ChangeSet aligning the
//!   resolved entity's axis with the recording; otherwise the
//!   proposal is refused typed (`correction.status: refused`
//!   with its code/reason) — a position symptom alone never
//!   becomes an authoring edit. `--entity-id` targets one
//!   entity by StableId when names are duplicated. Exit 0 when
//!   staged (or when the replay verified cleanly — nothing to
//!   correct), 1 when diverged without a supported correction.
//!   The document file is only ever read.
//!
//! Usage/io/format failures exit 2 with `{ok:false,error}` on
//! stderr. Replay GUI playback is NOT_RUN in this slice: no GUI
//! scrub surface exists yet; headless verification over the
//! shared systems bundle is the contrasted path.

use std::collections::HashMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use editor_model::document::SceneDocument;
use editor_model::error_code::ErrorCode;
use serde_json::{Value, json};

use crate::changeset_service::ChangeSetService;
use crate::playtest::{
    CorrectionOutcome, DocumentPlayback, diagnose_divergence, diagnose_divergence_for_entity,
    inspect_replay_document_text, inspect_replay_text, parse_replay_text, render_window_text,
    verify_replay, verify_replay_document_text,
};
use editor_model::ids::StableId;
use gameplay_runtime::InspectionOutcome;

/// Outcome of one `playtest_cli::execute` call (doctor_cli pattern).
pub struct PlaytestExecResult {
    /// Process exit code.
    pub exit_code: i32,
    /// Stdout text (success JSON).
    pub stdout: String,
    /// Stderr text (error JSON).
    pub stderr: String,
}

fn err(code: i32, message: String) -> PlaytestExecResult {
    PlaytestExecResult {
        exit_code: code,
        stdout: String::new(),
        stderr: format!(
            "{}\n",
            json!({"ok": false, "error": {"code": ErrorCode::PlaytestError, "message": message}})
        ),
    }
}

fn err_typed(error: &crate::playtest::PlaytestError) -> PlaytestExecResult {
    PlaytestExecResult {
        exit_code: 2,
        stdout: String::new(),
        stderr: format!("{}\n", json!({"ok": false, "error": error.error_object()})),
    }
}

fn ok(value: Value, code: i32) -> PlaytestExecResult {
    PlaytestExecResult {
        exit_code: code,
        stdout: format!(
            "{}\n",
            serde_json::to_string(&value).expect("playtest payload always serializes")
        ),
        stderr: String::new(),
    }
}

fn read_text(path: &Path, what: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("cannot read {what} {}: {e}", path.display()))
}

fn parse_opts(args: &[String]) -> Result<(String, HashMap<String, String>), String> {
    let Some(command) = args.first() else {
        return Err(
            "usage: editor-playtest-cli <verify|inspect|render-window|propose-correction> \
             --replay <replay.json> [--document <scene.json>] [...]"
                .to_string(),
        );
    };
    let mut opts: HashMap<String, String> = HashMap::new();
    let mut i = 1;
    while i < args.len() {
        let flag = &args[i];
        if !flag.starts_with("--") {
            return Err(format!(
                "unexpected argument '{flag}' (expected --flag value)"
            ));
        }
        let value = args
            .get(i + 1)
            .ok_or_else(|| format!("missing value for {flag}"))?;
        opts.insert(flag.trim_start_matches("--").to_string(), value.clone());
        i += 2;
    }
    Ok((command.clone(), opts))
}

/// Parse `--radius`/`--tick` as u64 (absent = `None`/default).
fn opt_u64(opts: &HashMap<String, String>, key: &str) -> Result<Option<u64>, String> {
    match opts.get(key) {
        None => Ok(None),
        Some(raw) => raw
            .parse::<u64>()
            .map(Some)
            .map_err(|_| format!("--{key} must be a non-negative integer, got '{raw}'")),
    }
}

fn radius(opts: &HashMap<String, String>) -> Result<u64, String> {
    let value = opt_u64(opts, "radius")?.unwrap_or_else(crate::playtest::default_window_radius);
    if value > 10_000 {
        return Err(format!(
            "--radius {value} exceeds the 10000 sanity cap (window snapshots are cloned)"
        ));
    }
    Ok(value)
}

fn replay_path(opts: &HashMap<String, String>) -> Result<&String, String> {
    opts.get("replay")
        .ok_or_else(|| "missing required --replay <replay.json>".to_string())
}

/// Execute one `editor-playtest-cli` invocation in-process. `args`
/// excludes the program name. `playback` is the document-world
/// port the calling borde supplies (TASK-283; the Bevy adapter
/// implements it — this crate never builds the `App`).
pub fn execute(args: Vec<String>, playback: &dyn DocumentPlayback) -> PlaytestExecResult {
    let (command, opts) = match parse_opts(&args) {
        Ok(parsed) => parsed,
        Err(message) => return err(2, message),
    };
    match command.as_str() {
        "verify" => run_verify(&opts, playback),
        "inspect" => run_inspect(&opts, playback),
        "render-window" => run_render_window(&opts),
        "propose-correction" => run_propose_correction(&opts),
        other => err(
            2,
            format!(
                "unknown playtest subcommand '{other}' \
                 (valid: verify, inspect, render-window, propose-correction)"
            ),
        ),
    }
}

fn load_replay(opts: &HashMap<String, String>) -> Result<String, PlaytestExecResult> {
    let path = match replay_path(opts) {
        Ok(p) => p,
        Err(message) => return Err(err(2, message)),
    };
    read_text(Path::new(path), "replay").map_err(|m| err(2, m))
}

/// Optional `--document <scene.json>` (TASK-267): the user
/// project whose world the replay is verified against. Absent
/// keeps the reference-Lab default world.
fn load_document(
    opts: &HashMap<String, String>,
) -> Result<Option<SceneDocument>, PlaytestExecResult> {
    let Some(path) = opts.get("document") else {
        return Ok(None);
    };
    let text = read_text(Path::new(path), "scene document").map_err(|m| err(2, m))?;
    let doc: SceneDocument = serde_json::from_str(&text).map_err(|e| {
        err_typed(&crate::playtest::PlaytestError::invalid_input(format!(
            "scene document {} is not valid editor JSON: {e}",
            Path::new(path).display()
        )))
    })?;
    Ok(Some(doc))
}

fn run_verify(
    opts: &HashMap<String, String>,
    playback: &dyn DocumentPlayback,
) -> PlaytestExecResult {
    let text = match load_replay(opts) {
        Ok(t) => t,
        Err(e) => return e,
    };
    let radius = match radius(opts) {
        Ok(r) => r,
        Err(message) => return err(2, message),
    };
    let document = match load_document(opts) {
        Ok(d) => d,
        Err(e) => return e,
    };
    let verified = match &document {
        Some(doc) => verify_replay_document_text(&text, doc, radius, playback),
        None => crate::playtest::verify_replay_text(&text, radius),
    };
    match verified {
        Ok(mut envelope) => {
            let code = if envelope["outcome"] == json!("verified") {
                0
            } else {
                1
            };
            envelope["command"] = json!("verify");
            ok(envelope, code)
        }
        Err(error) => err_typed(&error),
    }
}

fn run_inspect(
    opts: &HashMap<String, String>,
    playback: &dyn DocumentPlayback,
) -> PlaytestExecResult {
    let text = match load_replay(opts) {
        Ok(t) => t,
        Err(e) => return e,
    };
    let tick = match opt_u64(opts, "tick") {
        Ok(v) => v,
        Err(message) => return err(2, message),
    };
    let radius = match radius(opts) {
        Ok(r) => r,
        Err(message) => return err(2, message),
    };
    let document = match load_document(opts) {
        Ok(d) => d,
        Err(e) => return e,
    };
    let inspected = match &document {
        Some(doc) => inspect_replay_document_text(&text, doc, tick, radius, playback),
        None => inspect_replay_text(&text, tick, radius),
    };
    match inspected {
        Ok(mut envelope) => {
            envelope["command"] = json!("inspect");
            ok(envelope, 0)
        }
        Err(error) => err_typed(&error),
    }
}

fn run_render_window(opts: &HashMap<String, String>) -> PlaytestExecResult {
    let text = match load_replay(opts) {
        Ok(t) => t,
        Err(e) => return e,
    };
    let tick = match opt_u64(opts, "tick") {
        Ok(v) => v,
        Err(message) => return err(2, message),
    };
    let radius = match radius(opts) {
        Ok(r) => r,
        Err(message) => return err(2, message),
    };
    match render_window_text(&text, tick, radius) {
        Ok(mut envelope) => {
            envelope["command"] = json!("render-window");
            ok(envelope, 0)
        }
        Err(error) => err_typed(&error),
    }
}

fn run_propose_correction(opts: &HashMap<String, String>) -> PlaytestExecResult {
    let replay_text = match load_replay(opts) {
        Ok(t) => t,
        Err(e) => return e,
    };
    let document_path = match opts.get("document") {
        Some(p) => p,
        None => return err(2, "missing required --document <scene.json>".to_string()),
    };
    let radius = match radius(opts) {
        Ok(r) => r,
        Err(message) => return err(2, message),
    };
    let doc_text = match read_text(Path::new(document_path), "scene document") {
        Ok(t) => t,
        Err(message) => return err(2, message),
    };
    let doc: SceneDocument = match serde_json::from_str(&doc_text) {
        Ok(d) => d,
        Err(e) => {
            return err(
                2,
                format!(
                    "scene document {} is not valid editor JSON: {e}",
                    Path::new(document_path).display()
                ),
            );
        }
    };
    let replay = match parse_replay_text(&replay_text) {
        Ok(r) => r,
        Err(error) => return err_typed(&error),
    };
    let outcome = match verify_replay(&replay, radius) {
        Ok(o) => o,
        Err(error) => return err_typed(&error),
    };
    match outcome {
        InspectionOutcome::Verified(verdict) => ok(
            json!({
                "ok": true,
                "command": "propose-correction",
                "outcome": "verified",
                "ticks_verified": verdict.ticks_verified,
                "final_digest": verdict.final_digest,
                "correction": Value::Null,
                "reason": "replay verified against the reference world; no divergence to correct",
                "applied": false,
            }),
            0,
        ),
        InspectionOutcome::Diverged(report) => {
            let now_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0);
            let entity_id_hint = match opts.get("entity-id") {
                Some(raw) if !raw.is_empty() => Some(StableId::new(raw.clone())),
                _ => None,
            };
            let diagnosis = match &entity_id_hint {
                Some(id) => diagnose_divergence_for_entity(&doc, &report, id, now_ms),
                None => diagnose_divergence(&doc, &report, now_ms),
            };
            let diagnosis = match diagnosis {
                Ok(d) => d,
                Err(error) => return err_typed(&error),
            };
            match &diagnosis.correction {
                CorrectionOutcome::Proposed(change_set) => {
                    // Stage through the one TASK-248 service: shape,
                    // CAS and selection are re-validated against the
                    // document; nothing is applied or written.
                    //
                    // TASK-288 one-shot exception, exact reason: this
                    // CLI process stages exactly one proposal and exits;
                    // there is no cross-call session whose book could be
                    // shared — the proposal leaves via the stdout JSON
                    // (`apply_via` names the scene-cli apply that
                    // re-proposes it). An ephemeral service is therefore
                    // the lifecycle-correct instance here; long-lived
                    // servers (MCP/SDK) pass their session service to
                    // `propose_correction_with_service` instead.
                    let service = ChangeSetService::new();
                    match service.propose(&doc, None, &change_set) {
                        Ok(summary) => ok(
                            json!({
                                "ok": true,
                                "command": "propose-correction",
                                "outcome": "diverged",
                                "first_divergent_tick": report.tick,
                                "detail": report.detail,
                                "first_difference": serde_json::to_value(&report.first_difference)
                                    .expect("first difference always serializes"),
                                "diagnosis": diagnosis.to_value(),
                                "correction": {
                                    "change_set": serde_json::to_value(&change_set)
                                        .expect("change set always serializes"),
                                    "summary": serde_json::to_value(&summary)
                                        .expect("summary always serializes"),
                                    "staged": true,
                                },
                                "applied": false,
                                "apply_via": "editor-scene-cli change-set-apply --change-set <this PendingChangeSet>",
                            }),
                            0,
                        ),
                        Err(error) => {
                            let typed = crate::playtest::PlaytestError::from(error);
                            err_typed(&typed)
                        }
                    }
                }
                CorrectionOutcome::Refused(refusal) => ok(
                    json!({
                        "ok": true,
                        "command": "propose-correction",
                        "outcome": "diverged",
                        "first_divergent_tick": report.tick,
                        "detail": report.detail,
                        "first_difference": serde_json::to_value(&report.first_difference)
                            .expect("first difference always serializes"),
                        "diagnosis": diagnosis.to_value(),
                        "correction": {
                            "status": "refused",
                            "code": refusal.code(),
                            "reason": refusal.reason,
                            "candidate_entity_ids": refusal.candidate_ids
                                .iter().map(|id| id.as_str()).collect::<Vec<_>>(),
                        },
                        "reason": refusal.reason,
                        "applied": false,
                    }),
                    1,
                ),
            }
        }
    }
}
