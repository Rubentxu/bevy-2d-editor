//! `game_build_cli` — the `editor-build-cli` command dispatch as a
//! library function (TASK-580, `game_plan_cli` pattern).
//!
//! Native-only surface over [`crate::doctor::game_build`]:
//!
//! - `build --project-dir <dir> --out <dir> [--template <host-path>]`
//!   `[--profile <name>] [--target <t>] [--start-scene <id-or-path>]`
//!   `[--expected-template-digest <sha256>] [--run]`:
//!   assembles the playable Linux folder at `--out` from the
//!   precompiled player template and prints one JSON report on
//!   stdout. **Nothing is executed** unless `--run` is given: that
//!   flag is the separate, explicit permission to launch the built
//!   game (windowed, inheriting stdio); the process exit code then
//!   propagates the game's exit code.
//!
//! - `export --build-dir <built-folder> --out <file.tar.gz>`
//!   `[--id <build-info-sha256|plan-fingerprint>] [--force]`
//!   (TASK-582): packs an EXISTING built folder — never rebuilds
//!   anything — into a portable Linux tar.gz after verifying
//!   every file against its `BUILD-INFO.json` digests. The
//!   immutable build id is the SHA-256 of `BUILD-INFO.json`
//!   (the plan fingerprint is accepted too); a mismatched `--id`,
//!   a tampered/missing file or an incompatible target refuses
//!   before packing. The build folder is never modified: the
//!   tar is assembled from a staging copy that gains
//!   `EXPORT-INFO.json` (icon, controls, declared dependencies,
//!   licence, per-file digests, template digest) and the
//!   `<tar>.sha256` sidecar lands next to the archive. An
//!   existing `--out` is refused unless `--force`. Nothing is
//!   published anywhere.
//! - `verify --tar <file.tar.gz>`: consumer-side pre-flight
//!   (TASK-582 AC#3) — extracts to a private temp dir and checks
//!   `EXPORT-INFO.json`/`BUILD-INFO.json` consistency, every
//!   recorded digest, essential files, executable bits and
//!   target compatibility with THIS host, naming the cause in
//!   the JSON error before anything is started. Success reports
//!   this package as verified on this host only; other hosts
//!   stay NOT_RUN until run there.
//!
//! Exit codes: `0` build/export/verify OK (or OK + game win when
//! `--run`); `1` build refused by plan state (`blocked_plan`,
//! `stale_revision`, `no_start_scene` — previous build
//! preserved), or export/verify refused by integrity,
//! compatibility or a named build id; `2` usage,
//! missing/incompatible template, path collision, forbidden
//! inclusion or IO/store failure (all named in the JSON error
//! on stderr). The project directory must already exist;
//! opening the store never creates it.
//!
//! TASK-587: the same dispatcher is the unified typed game
//! operation for CLI and TypeScript SDK (`plan`, `play`, `stop`,
//! `build`, `status`, `cancel`, `export`, `verify`). Every
//! response carries the stable envelope `{ok, operation, phase,
//! identity, error, next_action, progress}` (additive over the
//! TASK-580/582 fields): `identity.revision` is the `game.plan`
//! fingerprint every surface agrees on, `identity.build_id` the
//! SHA-256 of `BUILD-INFO.json`. `play` spawns the built game's
//! launcher detached and records a session under the ops dir
//! (`--ops-dir`, else `$BEVY2D_GAME_OPS_DIR`, else
//! `$XDG_RUNTIME_DIR/bevy2d-game-ops`, else
//! `<temp>/bevy2d-game-ops`), keyed by the canonical project
//! path, so `status`/`stop`/`cancel` from a later invocation
//! (or the SDK over this same CLI) manage exactly that process:
//! stop/cancel verify the pid's `/proc` start time before
//! signalling, so a reused pid is never killed. `build` takes a
//! per-project lock in the same ops dir (a live holder conflicts;
//! a stale lock from a dead pid is stolen) and accepts
//! `--expected-revision <fingerprint>` plus `--progress-file`.
//! `runtime.launch` (simulation) and `play-scene` (regression)
//! are unchanged separate surfaces.
//!
//! TASK-605: [`translate_operation_result`] is the single
//! per-operation translation of this output. Every adapter
//! (MCP server, Code Mode over MCP, typed Rust callers) must go
//! through it instead of branching on the exit code: a blocked
//! plan is a successful envelope (`phase: "blocked"`, exit 1),
//! while an infrastructure failure stays a failure envelope.
//!
//! TASK-662: `build` argv parsing is the pure, typed
//! [`parse_build_request`] — no filesystem, template or
//! destination access and no processes — and `execute_build`
//! only executes the parsed [`BuildCliRequest`], keeping the
//! former usage diagnostics (`usage_err`, exit 2).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use editor_model::error_code::ErrorCode;
use serde_json::json;

use crate::adapters::filesystem::FilesystemProjectStore;
use crate::doctor::game_build::{GameBuildError, GameBuildRequest, build_game, resolve_template};
use crate::doctor::game_plan::{GamePlanRequest, TemplateRequest, build_game_plan};

/// Outcome of one `game_build_cli::execute` call.
#[derive(Debug)]
pub struct GameBuildExecResult {
    /// Process exit code.
    pub exit_code: i32,
    /// Stdout text (success JSON; with `--run`, the game's own
    /// output precedes it on the inherited terminal).
    pub stdout: String,
    /// Stderr text (error JSON).
    pub stderr: String,
}

const USAGE: &str = "usage: editor-build-cli build --project-dir <dir> --out <dir> [--template <host-path>] [--profile <name>] [--target <t>] [--start-scene <id-or-path>] [--expected-template-digest <sha256>] [--expected-revision <fingerprint>] [--progress-file <path>] [--ops-dir <dir>] [--run]";
const PLAN_USAGE: &str = "usage: editor-build-cli plan --project-dir <dir> [--profile <name>] [--target <t>] [--template <host-path>] [--start-scene <id-or-path>] [--expected-revision <fingerprint>]";
const PLAY_USAGE: &str = "usage: editor-build-cli play --project-dir <dir> --build-dir <built-folder> [--expected-revision <fingerprint|build-id>] [--ops-dir <dir>]";
const STATUS_USAGE: &str =
    "usage: editor-build-cli status --project-dir <dir> [--operation-id <id>] [--ops-dir <dir>]";
const STOP_USAGE: &str =
    "usage: editor-build-cli stop --project-dir <dir> [--operation-id <id>] [--ops-dir <dir>]";
const CANCEL_USAGE: &str =
    "usage: editor-build-cli cancel --project-dir <dir> [--operation-id <id>] [--ops-dir <dir>]";

/// TASK-587 stable envelope pieces. `progress` always has the
/// same keys (null when not applicable to the operation).
/// `pub(crate)` so the standalone `editor-game-plan-cli`
/// (`game_plan_cli`) emits the identical plan envelope fields
/// (TASK-605) instead of its own divergent subset.
pub(crate) fn progress_json(
    percent: Option<u64>,
    completed: Option<u64>,
    total: Option<u64>,
) -> serde_json::Value {
    json!({
        "percent": percent,
        "completed_files": completed,
        "total_files": total,
        "elapsed_secs": serde_json::Value::Null,
    })
}

pub(crate) fn null_progress() -> serde_json::Value {
    progress_json(None, None, None)
}

/// Insert the TASK-587 envelope (`operation`, `phase`, `identity`,
/// `error: null`, `next_action`, `progress`) into a success payload.
pub(crate) fn with_envelope(
    mut payload: serde_json::Value,
    operation: &str,
    phase: &str,
    identity: serde_json::Value,
    next_action: &str,
    progress: serde_json::Value,
) -> serde_json::Value {
    payload["operation"] = json!(operation);
    payload["phase"] = json!(phase);
    payload["identity"] = identity;
    payload["error"] = serde_json::Value::Null;
    payload["next_action"] = json!(next_action);
    payload["progress"] = progress;
    payload
}

/// The success payload of a resolved game plan (TASK-718):
/// the single serializer behind `editor-build-cli plan` and
/// the standalone `editor-game-plan-cli plan`, so both
/// surfaces emit byte-identical envelopes for the same plan.
/// Command policies stay separate: `--expected-revision`
/// conflicts and error envelopes belong to `execute_plan`,
/// the unknown-option check to `game_plan_cli`.
pub(crate) fn plan_payload(
    plan: &crate::doctor::game_plan::GamePlan,
    project_dir: &str,
) -> serde_json::Value {
    let blocked = plan.is_blocked();
    with_envelope(
        json!({
            "ok": true,
            "command": "plan",
            "fingerprint": plan.fingerprint.clone(),
            "blocked": blocked,
            "summary": serde_json::to_value(&plan.summary).expect("summary serializes"),
            "plan": serde_json::to_value(&plan).expect("plan serializes"),
        }),
        "plan",
        if blocked { "blocked" } else { "planned" },
        json!({"project_dir": project_dir, "revision": plan.fingerprint.clone(),
               "fingerprint": plan.fingerprint.clone()}),
        if blocked { "fix_plan" } else { "build" },
        progress_json(Some(100), None, None),
    )
}

/// One typed operation failure: exit class, stable `code`, phase,
/// identity known so far and the next action the caller should take.
fn error_result(
    exit_code: i32,
    operation: &str,
    phase: &str,
    identity: serde_json::Value,
    code: &str,
    message: String,
    next_action: &str,
) -> GameBuildExecResult {
    GameBuildExecResult {
        exit_code,
        stdout: String::new(),
        stderr: format!(
            "{}\n",
            json!({
                "ok": false,
                "command": operation,
                "operation": operation,
                "phase": phase,
                "identity": identity,
                "error": {"code": code, "message": message},
                "next_action": next_action,
                "progress": null_progress(),
            })
        ),
    }
}

fn err(code: i32, error_code: ErrorCode, message: String) -> GameBuildExecResult {
    GameBuildExecResult {
        exit_code: code,
        stdout: String::new(),
        stderr: format!(
            "{}\n",
            json!({"ok": false, "operation": "unknown", "phase": "failed",
                   "identity": {}, "next_action": "fix_input",
                   "progress": null_progress(),
                   "error": {"code": error_code, "message": message}})
        ),
    }
}

fn usage_err(message: String) -> GameBuildExecResult {
    err(2, ErrorCode::InvalidInput, message)
}

fn build_err(error: GameBuildError) -> GameBuildExecResult {
    let (exit_code, phase, next_action) = match &error {
        GameBuildError::BlockedPlan { .. } | GameBuildError::NoStartScene => {
            (1, "blocked", "fix_plan")
        }
        GameBuildError::StaleRevision { .. } => (1, "conflict", "replan"),
        GameBuildError::MissingTemplate(_) | GameBuildError::IncompatibleTemplate(_) => {
            (2, "failed", "provide_template")
        }
        GameBuildError::ForbiddenInclusion(_) => (2, "failed", "fix_plan"),
        _ => (2, "failed", "retry"),
    };
    let mut payload = json!({
        "ok": false,
        "command": "build",
        "operation": "build",
        "phase": phase,
        "identity": {},
        "error": {"code": error.code(), "message": error.to_string()},
        "next_action": next_action,
        "progress": null_progress(),
    });
    if let GameBuildError::BlockedPlan { lines } = &error {
        payload["error"]["diagnostics"] = json!(lines);
    }
    GameBuildExecResult {
        exit_code,
        stdout: String::new(),
        stderr: format!("{payload}\n"),
    }
}

/// TASK-605: the ONE per-operation output translation every
/// surface consumes after [`execute`] — CLI contract, typed Rust
/// API (`game_operation`), MCP (`editor-mcp-server`) and Code
/// Mode (over MCP). Delegates to
/// [`crate::doctor::game_operation::parse_operation_result`] so
/// there is exactly one reading of the TASK-587 envelope:
///
/// - `Ok(payload)` is a successful envelope, INCLUDING a blocked
///   plan (`ok: true`, `phase: "blocked"`, exit 1 on stdout): the
///   payload carries the same `plan.diagnostics` causes and the
///   same `identity.revision` fingerprint the CLI printed.
/// - `Err(payload)` is a failure envelope (`ok: false`): an
///   infrastructure/usage/integrity failure stays an error, with
///   its stable `error.code`, `phase`, `identity`, `next_action`
///   and any `error.diagnostics` untouched — never disguised as
///   a blocked plan. Envelope-shape failures the parser cannot
///   attribute to the operation (empty/malformed/crossed/no
///   session id) become a `failed` envelope with a stable code
///   (`empty_response`, `malformed_response`,
///   `crossed_operation`, `missing_session_id`).
pub fn translate_operation_result(
    expected_operation: &str,
    result: &GameBuildExecResult,
) -> Result<serde_json::Value, serde_json::Value> {
    use crate::doctor::game_operation::{GameOperationError, parse_operation_result};

    match parse_operation_result(expected_operation, result) {
        Ok(outcome) => Ok(outcome.payload),
        Err(GameOperationError::OperationFailed { payload, .. }) => Err(payload),
        Err(other) => {
            let (code, message, next_action) = match &other {
                GameOperationError::EmptyResponse { .. } => {
                    ("empty_response", other.to_string(), "retry")
                }
                GameOperationError::MalformedResponse { .. } => {
                    ("malformed_response", other.to_string(), "retry")
                }
                GameOperationError::CrossedOperation { .. } => {
                    ("crossed_operation", other.to_string(), "retry")
                }
                GameOperationError::MissingSessionId { .. } => {
                    ("missing_session_id", other.to_string(), "replan")
                }
                GameOperationError::OperationFailed { .. } => unreachable!("handled above"),
            };
            Err(json!({
                "ok": false,
                "command": expected_operation,
                "operation": expected_operation,
                "phase": "failed",
                "identity": {},
                "error": {"code": code, "message": message},
                "next_action": next_action,
                "progress": null_progress(),
            }))
        }
    }
}

/// Execute one `editor-build-cli` invocation in-process. `args`
/// excludes the program name.
pub fn execute(args: Vec<String>) -> GameBuildExecResult {
    let Some(command) = args.first() else {
        return usage_err(USAGE.to_string());
    };
    match command.as_str() {
        "plan" => execute_plan(&args[1..]),
        "play" => execute_play(&args[1..]),
        "stop" => execute_terminate("stop", &args[1..]),
        "build" => execute_build(&args[1..]),
        "status" => execute_status(&args[1..]),
        "cancel" => execute_terminate("cancel", &args[1..]),
        "export" => execute_export(&args[1..]),
        "verify" => execute_verify(&args[1..]),
        other => usage_err(format!(
            "unknown game-build subcommand '{other}' (valid: plan, play, stop, build, status, cancel, export, verify)\n{USAGE}\n{EXPORT_USAGE}\n{VERIFY_USAGE}\n{PLAN_USAGE}\n{PLAY_USAGE}\n{STATUS_USAGE}\n{STOP_USAGE}\n{CANCEL_USAGE}"
        )),
    }
}

/// Typed `build` request parsed from argv (TASK-662,
/// R24-09d): the options `execute_build` used to read inline,
/// now built by the pure [`parse_build_request`] — no
/// filesystem access, no template resolution, no destination,
/// no processes — so usage validation is testable without
/// packaging anything. `execute_build` only executes one.
#[derive(Debug, Clone)]
pub struct BuildCliRequest {
    /// Raw `--project-dir` value as passed; reused verbatim in
    /// identity payloads and messages. `request.project_root`
    /// starts as this path and is canonicalized by
    /// `execute_build` after its existence check.
    pub project_dir: String,
    /// The build itself: `--out`, `--template`, `--profile`,
    /// `--target`, `--start-scene`, `--expected-template-digest`.
    pub request: GameBuildRequest,
    /// `--run`: the separate, explicit permission to launch
    /// the built game after assembling it.
    pub run: bool,
    /// `--expected-revision`: optimistic-concurrency pin
    /// checked against the freshly resolved plan fingerprint.
    pub expected_revision: Option<String>,
    /// `--progress-file`: progress JSON sink path.
    pub progress_file: Option<PathBuf>,
    /// `--ops-dir`: override for the per-project ops/lock dir.
    pub ops_dir: Option<String>,
}

/// Parse `build` argv (without the `build` subcommand itself)
/// into a [`BuildCliRequest`]. Pure: no filesystem, template
/// or destination access. Usage failures return the exact
/// pre-extraction `usage_err` diagnostics (exit 2): the loop
/// shape is the former inline one — `--run` first-class,
/// `--flag value` pairs collected, unknown-option check after
/// the loop (first unknown in argv order), then the required
/// `--project-dir`/`--out` check.
pub fn parse_build_request(args: &[String]) -> Result<BuildCliRequest, GameBuildExecResult> {
    let mut opts: HashMap<String, String> = HashMap::new();
    let mut seen: Vec<String> = Vec::new();
    let mut run = false;
    let mut i = 0;
    while i < args.len() {
        let flag = &args[i];
        if flag == "--run" {
            run = true;
            i += 1;
            continue;
        }
        if !flag.starts_with("--") {
            return Err(usage_err(format!(
                "unexpected argument '{flag}' (expected --flag value)\n{USAGE}"
            )));
        }
        let Some(value) = args.get(i + 1) else {
            return Err(usage_err(format!("missing value for {flag}\n{USAGE}")));
        };
        seen.push(flag.trim_start_matches("--").to_string());
        opts.insert(flag.trim_start_matches("--").to_string(), value.clone());
        i += 2;
    }
    for flag in &seen {
        if !matches!(
            flag.as_str(),
            "project-dir"
                | "out"
                | "template"
                | "profile"
                | "target"
                | "start-scene"
                | "expected-template-digest"
                | "expected-revision"
                | "progress-file"
                | "ops-dir"
        ) {
            return Err(usage_err(format!("unknown option --{flag}\n{USAGE}")));
        }
    }
    let (Some(project_dir), Some(out)) = (opts.get("project-dir"), opts.get("out")) else {
        return Err(usage_err(format!(
            "missing required --project-dir <dir> and --out <dir>\n{USAGE}"
        )));
    };
    Ok(BuildCliRequest {
        project_dir: project_dir.clone(),
        request: GameBuildRequest {
            // Raw path as passed; `execute_build` canonicalizes
            // it once the directory is known to exist.
            project_root: PathBuf::from(project_dir),
            out_dir: PathBuf::from(out),
            template: opts.get("template").map(PathBuf::from),
            profile: opts.get("profile").cloned(),
            target: opts.get("target").cloned(),
            start_scene: opts.get("start-scene").cloned(),
            expected_template_digest: opts.get("expected-template-digest").cloned(),
        },
        run,
        expected_revision: opts.get("expected-revision").cloned(),
        progress_file: opts.get("progress-file").map(PathBuf::from),
        ops_dir: opts.get("ops-dir").cloned(),
    })
}

fn execute_build(args: &[String]) -> GameBuildExecResult {
    let parsed = match parse_build_request(args) {
        Ok(parsed) => parsed,
        Err(error) => return error,
    };
    let BuildCliRequest {
        project_dir,
        mut request,
        run,
        expected_revision,
        progress_file: progress_path,
        ops_dir,
    } = parsed;
    let root = Path::new(&project_dir);
    if !root.is_dir() {
        return usage_err(format!(
            "project directory {} does not exist (build creates nothing inside the project; nothing changed)",
            root.display()
        ));
    }
    let project_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let store = match FilesystemProjectStore::new(root) {
        Ok(store) => Arc::new(store),
        Err(error) => return usage_err(format!("cannot open project store: {error}")),
    };
    request.project_root = project_root.clone();
    let write_progress = |value: serde_json::Value| {
        if let Some(path) = &progress_path {
            write_progress_file(path, &value);
        }
    };
    // TASK-587 optimistic concurrency: a named expected revision
    // must equal the freshly resolved plan fingerprint, else the
    // build conflicts before anything is assembled (the previous
    // build stays byte-identical).
    if let Some(expected) = &expected_revision {
        let template_path = match resolve_template(request.template.as_deref()) {
            Ok(path) => path,
            Err(error) => return build_err(error),
        };
        let plan_request = GamePlanRequest {
            profile: request.profile.clone(),
            target: request.target.clone(),
            template: Some(TemplateRequest::HostPath(template_path)),
            start_scene: request.start_scene.clone(),
        };
        match build_game_plan(store.as_ref(), &plan_request) {
            Ok(plan) if &plan.fingerprint != expected => {
                write_progress(json!({
                    "operation": "build", "phase": "conflict", "percent": 0,
                    "revision": plan.fingerprint, "error": "revision_conflict",
                }));
                return error_result(
                    1,
                    "build",
                    "conflict",
                    json!({"project_dir": project_dir.clone(), "revision": plan.fingerprint,
                           "expected_revision": expected.clone()}),
                    "revision_conflict",
                    format!(
                        "expected revision {expected} but the project now resolves to {}; re-plan before building (previous build preserved)",
                        plan.fingerprint
                    ),
                    "replan",
                );
            }
            Ok(_) => {}
            Err(error) => {
                return build_err(GameBuildError::Store(error.to_string()));
            }
        }
    }
    // TASK-587 per-project build lock: a live holder conflicts,
    // a lock left by a dead pid is stale and stolen. Other
    // projects lock independently, so builds stay parallel
    // across projects.
    let ops_root = ops_root_dir(ops_dir.as_deref());
    let lock = match acquire_build_lock(&ops_root, &project_root) {
        Ok(lock) => lock,
        Err(holder_pid) => {
            write_progress(json!({
                "operation": "build", "phase": "conflict", "percent": 0,
                "error": "operation_conflict",
            }));
            return error_result(
                1,
                "build",
                "conflict",
                json!({"project_dir": project_dir.clone()}),
                "operation_conflict",
                format!(
                    "another build of this project is already running (holder pid {holder_pid}); retry when it finishes (nothing built)"
                ),
                "retry",
            );
        }
    };
    write_progress(json!({
        "operation": "build", "phase": "building", "percent": 0,
        "revision": expected_revision.clone().unwrap_or_default(),
    }));
    let build_outcome = build_game(store.as_ref(), &request);
    drop(lock);
    let report = match build_outcome {
        Ok(report) => report,
        Err(error) => {
            write_progress(json!({
                "operation": "build", "phase": "failed", "percent": 0,
                "error": error.code(),
            }));
            return build_err(error);
        }
    };
    write_progress(json!({
        "operation": "build", "phase": "built", "percent": 100,
        "completed_files": report.files.len(), "total_files": report.files.len(),
        "revision": report.plan_fingerprint,
        "build_id": report.build_info_sha256,
    }));

    let mut run_exit_code: Option<i32> = None;
    if run {
        // --run is the separate explicit permission to execute.
        let executable = report.out_dir.join(&report.executable);
        match Command::new(&executable).status() {
            Ok(status) => run_exit_code = status.code(),
            Err(error) => {
                return build_err(GameBuildError::Io(format!(
                    "build succeeded at {} but --run could not execute {}: {error}",
                    report.out_dir.display(),
                    executable.display()
                )));
            }
        }
    }
    let exit_code = run_exit_code.unwrap_or(0);
    let files_count = report.files.len() as u64;
    let payload = with_envelope(
        json!({
            "ok": true,
            "command": "build",
            "out_dir": report.out_dir,
            "executable": report.executable,
            "start_scene": report.start_scene_path,
            "plan_fingerprint": report.plan_fingerprint.clone(),
            "profile": report.profile,
            "target": report.target,
            "project_name": report.project_name,
            "template": report.template,
            "files": report.files,
            "total_bytes": report.total_bytes,
            "build_info_sha256": report.build_info_sha256,
            "ran": run,
            "run_exit_code": run_exit_code,
        }),
        "build",
        "built",
        json!({"project_dir": project_dir.clone(), "revision": report.plan_fingerprint.clone(),
               "plan_fingerprint": report.plan_fingerprint.clone(),
               "build_id": report.build_info_sha256.clone(), "out_dir": report.out_dir.clone()}),
        "play",
        progress_json(Some(100), Some(files_count), Some(files_count)),
    );
    GameBuildExecResult {
        exit_code,
        stdout: format!("{payload}\n"),
        stderr: String::new(),
    }
}

// ─── TASK-587: unified typed game operation ────────────────────

fn unix_now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn ops_root_dir(explicit: Option<&str>) -> PathBuf {
    if let Some(dir) = explicit {
        return PathBuf::from(dir);
    }
    if let Ok(dir) = std::env::var("BEVY2D_GAME_OPS_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    if let Ok(dir) = std::env::var("XDG_RUNTIME_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir).join("bevy2d-game-ops");
        }
    }
    std::env::temp_dir().join("bevy2d-game-ops")
}

fn project_key(project_canonical: &Path) -> String {
    sha256_hex(project_canonical.to_string_lossy().as_bytes())[..16].to_string()
}

fn project_ops_dir(ops_root: &Path, project_canonical: &Path) -> PathBuf {
    ops_root.join(project_key(project_canonical))
}

fn canonical_project(root: &Path) -> PathBuf {
    std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf())
}

fn write_progress_file(path: &Path, value: &serde_json::Value) {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    let _ = std::fs::write(path, format!("{value}\n"));
}

fn pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    // A zombie is dead even though kill(pid, 0) still succeeds
    // until its (possibly long-lived) parent reaps it — relevant
    // when play/stop run in-process (tests, embedded callers).
    if let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        if let Some(close) = stat.rfind(')') {
            let state = stat[close + 2..]
                .split_whitespace()
                .next()
                .unwrap_or_default();
            if state == "Z" {
                return false;
            }
        }
    }
    #[cfg(unix)]
    {
        // SAFETY: kill(pid, 0) only probes existence/permissions.
        return unsafe { libc::kill(pid as libc::pid_t, 0) } == 0;
    }
    #[cfg(not(unix))]
    {
        Path::new(&format!("/proc/{pid}")).exists()
    }
}

/// `/proc/<pid>/stat` start time (field 22): stable across `exec`,
/// unique per pid incarnation, so it fingerprints the exact
/// process a session spawned even after the launcher execs the
/// player (whose argv changes under it).
fn pid_start_time(pid: u32) -> String {
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return String::new();
    };
    let Some(close) = stat.rfind(')') else {
        return String::new();
    };
    // Fields after comm: field3 (state) is index 0, so field22 is
    // index 19 in the remainder.
    stat[close + 2..]
        .split_whitespace()
        .nth(19)
        .unwrap_or_default()
        .to_string()
}

fn pid_cmdline_contains(pid: u32, needle: &str) -> bool {
    std::fs::read(format!("/proc/{pid}/cmdline"))
        .map(|bytes| String::from_utf8_lossy(&bytes).contains(needle))
        .unwrap_or(false)
}

fn signal_pid(pid: u32, signal: &str) -> bool {
    #[cfg(unix)]
    {
        let sig = match signal {
            "TERM" => libc::SIGTERM,
            "KILL" => libc::SIGKILL,
            _ => return false,
        };
        // SAFETY: signalling a verified pid of our own session.
        return unsafe { libc::kill(pid as libc::pid_t, sig) } == 0;
    }
    #[cfg(not(unix))]
    {
        let _ = (pid, signal);
        false
    }
}

/// Per-project build lock (`build.lock` beside the play
/// sessions). Dropped locks remove themselves only when the
/// token is still ours.
struct BuildLock {
    path: PathBuf,
    token: String,
}

impl Drop for BuildLock {
    fn drop(&mut self) {
        if let Ok(text) = std::fs::read_to_string(&self.path) {
            if text.contains(&self.token) {
                let _ = std::fs::remove_file(&self.path);
            }
        }
    }
}

fn acquire_build_lock(ops_root: &Path, project_canonical: &Path) -> Result<BuildLock, u32> {
    let dir = project_ops_dir(ops_root, project_canonical);
    std::fs::create_dir_all(&dir).expect("create ops dir");
    let path = dir.join("build.lock");
    let token = format!(
        "{}-{}-{}",
        std::process::id(),
        unix_now_secs(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0)
    );
    for _ in 0..2 {
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                use std::io::Write;
                let _ = write!(
                    file,
                    "{}",
                    json!({"pid": std::process::id(), "token": token, "started_at_unix": unix_now_secs()})
                );
                return Ok(BuildLock { path, token });
            }
            Err(_) => {
                let holder_pid = std::fs::read_to_string(&path)
                    .ok()
                    .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                    .and_then(|v| v.get("pid").and_then(|p| p.as_u64()))
                    .unwrap_or(0) as u32;
                if holder_pid != 0 && pid_alive(holder_pid) {
                    return Err(holder_pid);
                }
                // Stale (dead or unparsable holder): steal it.
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    Err(std::process::id())
}

/// One recorded `play` session (TASK-587). Lives at
/// `<ops>/<project-key>/<operation_id>.json`; the pid identity
/// (`pid_start_time`) is what lets stop/cancel prove the pid
/// still is the process this play spawned before signalling it.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct PlaySession {
    format_version: u32,
    operation_id: String,
    operation: String,
    state: String,
    project_dir: PathBuf,
    revision: String,
    build_id: String,
    build_dir: PathBuf,
    executable: PathBuf,
    pid: u32,
    pid_start_time: String,
    started_at_unix: u64,
    stopped_at_unix: Option<u64>,
}

impl PlaySession {
    fn identity(&self) -> serde_json::Value {
        json!({
            "project_dir": self.project_dir,
            "revision": self.revision,
            "plan_fingerprint": self.revision,
            "build_id": self.build_id,
            "operation_id": self.operation_id,
            "pid": self.pid,
            "executable": self.executable,
            "build_dir": self.build_dir,
        })
    }

    /// Alive AND still the very process recorded at spawn.
    fn is_own_live_pid(&self) -> bool {
        if !pid_alive(self.pid) {
            return false;
        }
        let current_start = pid_start_time(self.pid);
        if !self.pid_start_time.is_empty() && !current_start.is_empty() {
            return current_start == self.pid_start_time;
        }
        // Fallback where /proc start times are unavailable.
        match self.executable.file_name().and_then(|n| n.to_str()) {
            Some(name) => pid_cmdline_contains(self.pid, name),
            None => false,
        }
    }

    fn elapsed_secs(&self) -> u64 {
        unix_now_secs().saturating_sub(self.started_at_unix)
    }
}

fn save_session(dir: &Path, session: &PlaySession) {
    let _ = std::fs::create_dir_all(dir);
    let tmp = dir.join(format!(
        ".{}.{}.tmp",
        session.operation_id,
        std::process::id()
    ));
    let target = dir.join(format!("{}.json", session.operation_id));
    let text = serde_json::to_string_pretty(session).unwrap_or_default();
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, &target);
    }
}

fn load_session(path: &Path) -> Option<PlaySession> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Find a play session by id, or the latest by start time.
fn find_session(dir: &Path, operation_id: Option<&str>) -> Option<PlaySession> {
    if let Some(id) = operation_id {
        return load_session(&dir.join(format!("{id}.json")));
    }
    let entries = std::fs::read_dir(dir).ok()?;
    let mut latest: Option<PlaySession> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Some(session) = load_session(&path) else {
            continue;
        };
        if session.operation != "play" {
            continue;
        }
        let better = match &latest {
            None => true,
            Some(current) => {
                (session.started_at_unix, session.pid) >= (current.started_at_unix, current.pid)
            }
        };
        if better {
            latest = Some(session);
        }
    }
    latest
}

fn require_project_dir(
    operation: &str,
    opts: &HashMap<String, String>,
    usage: &str,
) -> Result<PathBuf, GameBuildExecResult> {
    let Some(project_dir) = opts.get("project-dir") else {
        return Err(error_result(
            2,
            operation,
            "failed",
            json!({}),
            "invalid_input",
            format!("missing required --project-dir <dir>\n{usage}"),
            "fix_input",
        ));
    };
    let root = Path::new(project_dir);
    if !root.is_dir() {
        return Err(error_result(
            2,
            operation,
            "failed",
            json!({"project_dir": project_dir.clone()}),
            "invalid_input",
            format!(
                "project directory {} does not exist (the operation requires an explicit existing project; nothing changed)",
                root.display()
            ),
            "fix_input",
        ));
    }
    Ok(root.to_path_buf())
}

fn execute_plan(args: &[String]) -> GameBuildExecResult {
    let (opts, _force) = match parse_opts(
        args,
        &[
            "project-dir",
            "profile",
            "target",
            "template",
            "start-scene",
            "expected-revision",
        ],
        PLAN_USAGE,
    ) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let root = match require_project_dir("plan", &opts, PLAN_USAGE) {
        Ok(root) => root,
        Err(e) => return e,
    };
    let project_dir = opts.get("project-dir").cloned().unwrap_or_default();
    let store = match FilesystemProjectStore::new(&root) {
        Ok(store) => Arc::new(store),
        Err(error) => {
            return error_result(
                2,
                "plan",
                "failed",
                json!({"project_dir": project_dir.clone()}),
                "invalid_input",
                format!("cannot open project store: {error}"),
                "fix_input",
            );
        }
    };
    let request = GamePlanRequest {
        profile: opts.get("profile").cloned(),
        target: opts.get("target").cloned(),
        template: opts
            .get("template")
            .map(|path| TemplateRequest::HostPath(PathBuf::from(path))),
        start_scene: opts.get("start-scene").cloned(),
    };
    match build_game_plan(store.as_ref(), &request) {
        Ok(plan) => {
            if let Some(expected) = opts.get("expected-revision") {
                if &plan.fingerprint != expected {
                    return error_result(
                        1,
                        "plan",
                        "conflict",
                        json!({"project_dir": project_dir.clone(), "revision": plan.fingerprint,
                               "expected_revision": expected.clone()}),
                        "revision_conflict",
                        format!(
                            "expected revision {expected} but the project now resolves to {}",
                            plan.fingerprint
                        ),
                        "replan",
                    );
                }
            }
            let blocked = plan.is_blocked();
            let payload = plan_payload(&plan, &project_dir);
            GameBuildExecResult {
                exit_code: if blocked { 1 } else { 0 },
                stdout: format!("{payload}\n"),
                stderr: String::new(),
            }
        }
        Err(error) => error_result(
            2,
            "plan",
            "failed",
            json!({"project_dir": project_dir}),
            "invalid_input",
            error.to_string(),
            "fix_input",
        ),
    }
}

fn session_progress(session: &PlaySession) -> serde_json::Value {
    json!({
        "percent": serde_json::Value::Null,
        "completed_files": serde_json::Value::Null,
        "total_files": serde_json::Value::Null,
        "elapsed_secs": session.elapsed_secs(),
    })
}

fn execute_play(args: &[String]) -> GameBuildExecResult {
    let (opts, _force) = match parse_opts(
        args,
        &["project-dir", "build-dir", "expected-revision", "ops-dir"],
        PLAY_USAGE,
    ) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let root = match require_project_dir("play", &opts, PLAY_USAGE) {
        Ok(root) => root,
        Err(e) => return e,
    };
    let project_dir = opts.get("project-dir").cloned().unwrap_or_default();
    let Some(build_dir) = opts.get("build-dir") else {
        return error_result(
            2,
            "play",
            "failed",
            json!({"project_dir": project_dir.clone()}),
            "invalid_input",
            format!("missing required --build-dir <built-folder>\n{PLAY_USAGE}"),
            "fix_input",
        );
    };
    let build_root = crate::doctor::game_build::normalize_abs(Path::new(build_dir));
    let identity = match inspect_build(&build_root) {
        Ok(identity) => identity,
        Err(failure) => {
            return error_result(
                failure.exit_code,
                "play",
                "failed",
                json!({"project_dir": project_dir.clone()}),
                failure.code,
                failure.message,
                "build",
            );
        }
    };
    if let Some(expected) = opts.get("expected-revision") {
        if expected != &identity.build_id && expected != &identity.plan_fingerprint {
            return error_result(
                1,
                "play",
                "conflict",
                json!({"project_dir": project_dir.clone(), "revision": identity.plan_fingerprint,
                       "build_id": identity.build_id, "expected_revision": expected.clone()}),
                "revision_conflict",
                format!(
                    "--expected-revision {expected} matches neither this build's id {} nor its plan fingerprint {}; refusing to play a different revision than named",
                    identity.build_id, identity.plan_fingerprint
                ),
                "replan",
            );
        }
    }
    let executable = build_root.join(&identity.executable);
    if !is_executable(&executable) {
        return error_result(
            1,
            "play",
            "failed",
            json!({"project_dir": project_dir.clone(), "build_id": identity.build_id}),
            "integrity_mismatch",
            format!(
                "built game executable '{}' is missing or not executable; refusing to play (re-run build)",
                executable.display()
            ),
            "build",
        );
    }
    let project_canonical = canonical_project(&root);
    let ops_root = ops_root_dir(opts.get("ops-dir").map(String::as_str));
    let dir = project_ops_dir(&ops_root, &project_canonical);

    // Idempotent play: a live session for this same build is
    // returned as-is instead of spawning a second process.
    if let Some(existing) = find_session(&dir, None) {
        if existing.build_id == identity.build_id && existing.state == "running" {
            if existing.is_own_live_pid() {
                let payload = with_envelope(
                    json!({"ok": true, "command": "play", "idempotent": true}),
                    "play",
                    "running",
                    existing.identity(),
                    "status",
                    session_progress(&existing),
                );
                return GameBuildExecResult {
                    exit_code: 0,
                    stdout: format!("{payload}\n"),
                    stderr: String::new(),
                };
            }
            if pid_alive(existing.pid) {
                return error_result(
                    1,
                    "play",
                    "conflict",
                    existing.identity(),
                    "pid_identity_mismatch",
                    format!(
                        "previous play session {} claims pid {} but its identity no longer matches; refusing to spawn over it or kill it (inspect with status)",
                        existing.operation_id, existing.pid
                    ),
                    "status",
                );
            }
        }
    }

    let mut child = match Command::new(&executable)
        .current_dir(&build_root)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            return error_result(
                2,
                "play",
                "failed",
                json!({"project_dir": project_dir.clone(), "build_id": identity.build_id}),
                "io",
                format!("cannot start '{}': {error}", executable.display()),
                "retry",
            );
        }
    };
    let pid = child.id();
    let operation_id = sha256_hex(
        format!(
            "play|{}|{}|{pid}",
            project_canonical.display(),
            identity.build_id
        )
        .as_bytes(),
    );
    let mut session = PlaySession {
        format_version: 1,
        operation_id: operation_id.clone(),
        operation: "play".to_string(),
        state: "running".to_string(),
        project_dir: project_canonical.clone(),
        revision: identity.plan_fingerprint.clone(),
        build_id: identity.build_id.clone(),
        build_dir: build_root.clone(),
        executable: executable.clone(),
        pid,
        pid_start_time: pid_start_time(pid),
        started_at_unix: unix_now_secs(),
        stopped_at_unix: None,
    };
    // Brief startup probe: a game that exits immediately (bad
    // build, no display) is reported as exited, never as running.
    for _ in 0..8 {
        match child.try_wait() {
            Ok(Some(status)) => {
                session.state = "exited".to_string();
                save_session(&dir, &session);
                return error_result(
                    1,
                    "play",
                    "exited",
                    session.identity(),
                    "play_failed",
                    format!(
                        "game '{}' (pid {pid}) exited during startup ({status}); see build output / SYSTEM-REQUIREMENTS.txt (nothing is left running)",
                        executable.display()
                    ),
                    "build",
                );
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(25)),
            Err(error) => {
                return error_result(
                    2,
                    "play",
                    "failed",
                    session.identity(),
                    "io",
                    format!("cannot probe started game pid {pid}: {error}"),
                    "status",
                );
            }
        }
    }
    if session.pid_start_time.is_empty() {
        session.pid_start_time = pid_start_time(pid);
    }
    save_session(&dir, &session);
    let payload = with_envelope(
        json!({"ok": true, "command": "play", "idempotent": false}),
        "play",
        "running",
        session.identity(),
        "status",
        session_progress(&session),
    );
    GameBuildExecResult {
        exit_code: 0,
        stdout: format!("{payload}\n"),
        stderr: String::new(),
    }
}

fn execute_status(args: &[String]) -> GameBuildExecResult {
    let (opts, _force) = match parse_opts(
        args,
        &["project-dir", "operation-id", "ops-dir"],
        STATUS_USAGE,
    ) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let root = match require_project_dir("status", &opts, STATUS_USAGE) {
        Ok(root) => root,
        Err(e) => return e,
    };
    let project_dir = opts.get("project-dir").cloned().unwrap_or_default();
    let ops_root = ops_root_dir(opts.get("ops-dir").map(String::as_str));
    let dir = project_ops_dir(&ops_root, &canonical_project(&root));
    let operation_id = opts.get("operation-id").map(String::as_str);
    let Some(session) = find_session(&dir, operation_id) else {
        if operation_id.is_some() {
            return error_result(
                1,
                "status",
                "not_running",
                json!({"project_dir": project_dir.clone(),
                       "operation_id": operation_id.unwrap_or_default()}),
                "not_found",
                format!(
                    "no play session '{}' recorded for this project",
                    operation_id.unwrap_or_default()
                ),
                "status",
            );
        }
        let payload = with_envelope(
            json!({"ok": true, "command": "status"}),
            "status",
            "not_running",
            json!({"project_dir": project_dir.clone()}),
            "play",
            null_progress(),
        );
        return GameBuildExecResult {
            exit_code: 0,
            stdout: format!("{payload}\n"),
            stderr: String::new(),
        };
    };
    if pid_alive(session.pid) && !session.is_own_live_pid() {
        return error_result(
            1,
            "status",
            "conflict",
            session.identity(),
            "pid_identity_mismatch",
            format!(
                "recorded pid {} for session {} no longer matches that process (pid reused?); the session is stale and nothing was signalled",
                session.pid, session.operation_id
            ),
            "play",
        );
    }
    let phase = if session.is_own_live_pid() {
        if session.state == "running" {
            "running"
        } else {
            session.state.as_str()
        }
    } else {
        match session.state.as_str() {
            "stopped" => "stopped",
            "cancelled" => "cancelled",
            _ => "exited",
        }
    };
    let next_action = match phase {
        "running" => "stop",
        "stopped" | "cancelled" | "exited" => "play",
        _ => "status",
    };
    let payload = with_envelope(
        json!({"ok": true, "command": "status"}),
        "status",
        phase,
        session.identity(),
        next_action,
        session_progress(&session),
    );
    GameBuildExecResult {
        exit_code: 0,
        stdout: format!("{payload}\n"),
        stderr: String::new(),
    }
}

/// Shared `stop` (end the latest play of this project) and
/// `cancel` (abort one operation by id) mechanics. Only a pid
/// whose `/proc` start time still matches the session record is
/// ever signalled; anything else is refused untouched.
fn execute_terminate(operation: &str, args: &[String]) -> GameBuildExecResult {
    let usage = if operation == "cancel" {
        CANCEL_USAGE
    } else {
        STOP_USAGE
    };
    let final_state = if operation == "cancel" {
        "cancelled"
    } else {
        "stopped"
    };
    let (opts, _force) = match parse_opts(args, &["project-dir", "operation-id", "ops-dir"], usage)
    {
        Ok(v) => v,
        Err(e) => return e,
    };
    let root = match require_project_dir(operation, &opts, usage) {
        Ok(root) => root,
        Err(e) => return e,
    };
    let project_dir = opts.get("project-dir").cloned().unwrap_or_default();
    let ops_root = ops_root_dir(opts.get("ops-dir").map(String::as_str));
    let dir = project_ops_dir(&ops_root, &canonical_project(&root));
    let operation_id = opts.get("operation-id").map(String::as_str);
    let Some(mut session) = find_session(&dir, operation_id) else {
        if operation_id.is_some() {
            return error_result(
                1,
                operation,
                "not_running",
                json!({"project_dir": project_dir.clone(),
                       "operation_id": operation_id.unwrap_or_default()}),
                "not_found",
                format!(
                    "no operation '{}' recorded for this project; nothing cancelled",
                    operation_id.unwrap_or_default()
                ),
                "status",
            );
        }
        let payload = with_envelope(
            json!({"ok": true, "command": operation, "idempotent": true}),
            operation,
            if operation == "cancel" {
                "cancelled"
            } else {
                "not_running"
            },
            json!({"project_dir": project_dir.clone()}),
            "play",
            null_progress(),
        );
        return GameBuildExecResult {
            exit_code: 0,
            stdout: format!("{payload}\n"),
            stderr: String::new(),
        };
    };

    if pid_alive(session.pid) {
        if !session.is_own_live_pid() {
            return error_result(
                1,
                operation,
                "conflict",
                session.identity(),
                "pid_identity_mismatch",
                format!(
                    "pid {} recorded for session {} is no longer that process (start time differs); refusing to signal a process this operation did not spawn",
                    session.pid, session.operation_id
                ),
                "status",
            );
        }
        signal_pid(session.pid, "TERM");
        for _ in 0..40 {
            if !pid_alive(session.pid) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if pid_alive(session.pid) {
            signal_pid(session.pid, "KILL");
            for _ in 0..20 {
                if !pid_alive(session.pid) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
        if pid_alive(session.pid) {
            return error_result(
                2,
                operation,
                "failed",
                session.identity(),
                "io",
                format!(
                    "pid {} did not exit after TERM+KILL; inspect it manually (session left marked running)",
                    session.pid
                ),
                "status",
            );
        }
    }
    session.state = final_state.to_string();
    session.stopped_at_unix = Some(unix_now_secs());
    save_session(&dir, &session);
    let payload = with_envelope(
        json!({"ok": true, "command": operation, "idempotent": false}),
        operation,
        final_state,
        session.identity(),
        "play",
        session_progress(&session),
    );
    GameBuildExecResult {
        exit_code: 0,
        stdout: format!("{payload}\n"),
        stderr: String::new(),
    }
}

// ─── TASK-582: export (immutable build id -> tar.gz) + verify ───

const EXPORT_USAGE: &str = "usage: editor-build-cli export --build-dir <built-folder> --out <file.tar.gz> [--id <build-info-sha256|plan-fingerprint>] [--force]";
const VERIFY_USAGE: &str = "usage: editor-build-cli verify --tar <file.tar.gz>";

/// Named refusal for export/verify: stable machine `code`, a
/// human cause, and the process exit class (1 integrity /
/// compatibility / id, 2 usage / IO).
struct ExportFailure {
    code: &'static str,
    message: String,
    exit_code: i32,
}

impl ExportFailure {
    fn integrity(message: String) -> Self {
        Self {
            code: "integrity_mismatch",
            message,
            exit_code: 1,
        }
    }
    fn incompatible(message: String) -> Self {
        Self {
            code: "incompatible_target",
            message,
            exit_code: 1,
        }
    }
    fn io(message: String) -> Self {
        Self {
            code: "io",
            message,
            exit_code: 2,
        }
    }
}

fn export_err(command: &str, failure: ExportFailure) -> GameBuildExecResult {
    let (phase, next_action) = match failure.code {
        "build_id_mismatch" => ("conflict", "replan"),
        "integrity_mismatch" => ("failed", "build"),
        "incompatible_target" => ("failed", "provide_template"),
        _ => ("failed", "retry"),
    };
    GameBuildExecResult {
        exit_code: failure.exit_code,
        stdout: String::new(),
        stderr: format!(
            "{}\n",
            json!({"ok": false, "command": command, "operation": command,
                   "phase": phase, "identity": {}, "next_action": next_action,
                   "progress": null_progress(),
                   "error": {"code": failure.code, "message": failure.message}})
        ),
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    editor_model::revision::revision_of_bytes(bytes)
}

fn read_file_named(path: &Path, what: &str) -> Result<Vec<u8>, ExportFailure> {
    std::fs::read(path).map_err(|e| {
        ExportFailure::integrity(format!(
            "essential {what} '{}' cannot be read ({e}); the package is incomplete — re-export or rebuild the game",
            path.display()
        ))
    })
}

/// Identity read back from a built folder's `BUILD-INFO.json`.
struct BuildIdentity {
    build_id: String,
    plan_fingerprint: String,
    project_name: Option<String>,
    executable: String,
    start_scene: String,
    profile: String,
    target: String,
    template_sha256: String,
    template_bytes: u64,
    files: Vec<serde_json::Value>,
    icon: Option<serde_json::Value>,
    controls: String,
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

fn find_icon(root: &Path, files: &[serde_json::Value]) -> Option<serde_json::Value> {
    let is_icon = |rel: &str| {
        let base = rel.rsplit('/').next().unwrap_or(rel).to_ascii_lowercase();
        base == "icon.png"
            || base == "icon.svg"
            || base == "icon.ico"
            || (base.starts_with("icon.") && base.len() <= "icon.webp".len())
    };
    // Prefer an icon the build itself shipped (recorded file).
    for file in files {
        if let Some(rel) = file.get("path").and_then(|p| p.as_str()) {
            if is_icon(rel) {
                return Some(file.clone());
            }
        }
    }
    // Otherwise any top-level icon file present in the folder.
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_icon(&name) && entry.path().is_file() {
                if let Ok(bytes) = std::fs::read(entry.path()) {
                    return Some(json!({"path": name, "bytes": bytes.len(),
                                        "sha256": sha256_hex(&bytes)}));
                }
            }
        }
    }
    None
}

fn extract_controls(root: &Path) -> String {
    if let Ok(text) = std::fs::read_to_string(root.join("README.txt")) {
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("Controls") {
                return trimmed.trim_end_matches(':').to_string();
            }
        }
    }
    "Controls (window): Left/Right arrows or A/D move, Space jump, P pause/resume, R restart, Esc/Q quit (declared by the BUILD-INFO README of TASK-580; see packaged README.txt)".to_string()
}

/// Verify a built folder against its own BUILD-INFO before any
/// packing/starting: digests, essentials, exec bits, target.
fn inspect_build(root: &Path) -> Result<BuildIdentity, ExportFailure> {
    let info_path = root.join("BUILD-INFO.json");
    let info_bytes = read_file_named(&info_path, "BUILD-INFO.json")?;
    let info: serde_json::Value = serde_json::from_slice(&info_bytes).map_err(|e| {
        ExportFailure::integrity(format!(
            "BUILD-INFO.json in '{}' does not parse ({e}); refusing to export an unidentified build",
            root.display()
        ))
    })?;
    let str_field = |key: &str| -> Result<String, ExportFailure> {
        info.get(key)
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .ok_or_else(|| {
                ExportFailure::integrity(format!(
                    "BUILD-INFO.json lacks string field '{key}'; refusing an unidentified build"
                ))
            })
    };
    let executable = str_field("executable")?;
    let start_scene = str_field("start_scene")?;
    let target = str_field("target")?;
    let files = info
        .get("files")
        .and_then(|v| v.as_array())
        .cloned()
        .ok_or_else(|| {
            ExportFailure::integrity(
                "BUILD-INFO.json lacks the files array; refusing to export".to_string(),
            )
        })?;
    // Every recorded file must exist with the recorded size+digest.
    for file in &files {
        let rel = file
            .get("path")
            .and_then(|p| p.as_str())
            .unwrap_or_default();
        let want_sha = file
            .get("sha256")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        let want_bytes = file
            .get("bytes")
            .and_then(|v| v.as_u64())
            .unwrap_or(u64::MAX);
        let path = root.join(rel);
        let bytes = read_file_named(&path, "recorded file")?;
        if bytes.len() as u64 != want_bytes || sha256_hex(&bytes) != want_sha {
            return Err(ExportFailure::integrity(format!(
                "integrity mismatch on '{rel}': BUILD-INFO records {} bytes sha256 {want_sha} but the folder holds {} bytes sha256 {}; re-export from the untouched build folder (nothing was packed)",
                want_bytes,
                bytes.len(),
                sha256_hex(&bytes)
            )));
        }
    }
    // Essentials: player + launcher executable, start scene, docs.
    for rel in [
        "player".to_string(),
        executable.clone(),
        format!("data/{start_scene}"),
        "LICENSES.txt".to_string(),
        "SYSTEM-REQUIREMENTS.txt".to_string(),
        "README.txt".to_string(),
    ] {
        if !root.join(&rel).is_file() {
            return Err(ExportFailure::integrity(format!(
                "essential file '{rel}' is missing from the build folder; refusing before packing (re-run build, then export)"
            )));
        }
    }
    for rel in ["player", executable.as_str()] {
        if !is_executable(&root.join(rel)) {
            return Err(ExportFailure::integrity(format!(
                "essential executable '{rel}' has no executable bit in the build folder; refusing (permissions are part of the portable package)"
            )));
        }
    }
    crate::doctor::game_build::check_target_strings(
        &target,
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
    .map_err(|e| ExportFailure::incompatible(e.to_string()))?;
    Ok(BuildIdentity {
        build_id: sha256_hex(&info_bytes),
        plan_fingerprint: str_field("plan_fingerprint").unwrap_or_default(),
        project_name: info
            .get("project_name")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        executable,
        start_scene,
        profile: str_field("profile").unwrap_or_default(),
        target,
        template_sha256: info
            .get("template")
            .and_then(|t| t.get("sha256"))
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        template_bytes: info
            .get("template")
            .and_then(|t| t.get("bytes"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
        icon: find_icon(root, &files),
        controls: extract_controls(root),
        files,
    })
}

fn copy_tree(src: &Path, dst: &Path) -> Result<(), ExportFailure> {
    std::fs::create_dir_all(dst)
        .map_err(|e| ExportFailure::io(format!("create {}: {e}", dst.display())))?;
    for entry in std::fs::read_dir(src)
        .map_err(|e| ExportFailure::io(format!("read {}: {e}", src.display())))?
    {
        let entry = entry.map_err(|e| ExportFailure::io(format!("read {}: {e}", src.display())))?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        let kind = entry
            .file_type()
            .map_err(|e| ExportFailure::io(format!("stat {}: {e}", from.display())))?;
        if kind.is_dir() {
            copy_tree(&from, &to)?;
        } else if kind.is_file() {
            std::fs::copy(&from, &to).map_err(|e| {
                ExportFailure::io(format!("copy {} -> {}: {e}", from.display(), to.display()))
            })?;
        } else {
            return Err(ExportFailure::io(format!(
                "refusing non-regular entry '{}' in the build folder",
                from.display()
            )));
        }
    }
    Ok(())
}

fn unique_temp(tag: &str) -> PathBuf {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!("bevy2d-{tag}-{}-{n}", std::process::id()))
}

fn run_tar(args: &[String]) -> Result<(), ExportFailure> {
    let output = Command::new("tar").args(args).output().map_err(|e| {
        ExportFailure::io(format!(
            "cannot run system tar (needed to pack/extract the portable package): {e}"
        ))
    })?;
    if output.status.success() {
        Ok(())
    } else {
        Err(ExportFailure::io(format!(
            "system tar failed (exit {}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

/// Pack `root` (already inspected) into `out_tar`. Assembled in a
/// staging copy so the build folder stays byte-identical; the
/// archive is written to a sibling temp file and renamed in.
fn pack_build(
    root: &Path,
    identity: &BuildIdentity,
    out_tar: &Path,
) -> Result<(u64, String), ExportFailure> {
    let top = if identity.executable.is_empty() {
        "game".to_string()
    } else {
        identity.executable.clone()
    };
    let staging = unique_temp("export-staging");
    let cleanup = |staging: &Path| {
        let _ = std::fs::remove_dir_all(staging);
    };
    let staged_root = staging.join(&top);
    if let Err(e) = copy_tree(root, &staged_root) {
        cleanup(&staging);
        return Err(e);
    }
    let export_info = json!({
        "format_version": "1",
        "task": "TASK-582",
        "package_status": "created_not_verified_on_target",
        "build_id": identity.build_id,
        "plan_fingerprint": identity.plan_fingerprint,
        "project_name": identity.project_name,
        "executable": identity.executable,
        "start_scene": identity.start_scene,
        "profile": identity.profile,
        "target": identity.target,
        "template": {"sha256": identity.template_sha256, "bytes": identity.template_bytes},
        "icon": identity.icon,
        "controls": identity.controls,
        "dependencies_declared": "SYSTEM-REQUIREMENTS.txt in this package (Linux host graphics stack for the window; no editor, Rust, Node or network needed)",
        "license_file": "LICENSES.txt",
        "system_requirements_file": "SYSTEM-REQUIREMENTS.txt",
        "build_info_sha256": identity.build_id,
        "files": identity.files,
        "created_on_host": {"os": std::env::consts::OS, "arch": std::env::consts::ARCH},
    });
    let info_text = format!(
        "{}\n",
        serde_json::to_string_pretty(&export_info).unwrap_or_default()
    );
    if let Err(e) = std::fs::write(staged_root.join("EXPORT-INFO.json"), info_text.as_bytes()) {
        cleanup(&staging);
        return Err(ExportFailure::io(format!("write EXPORT-INFO.json: {e}")));
    }
    #[cfg(unix)]
    for rel in ["player", identity.executable.as_str()] {
        use std::os::unix::fs::PermissionsExt;
        let path = staged_root.join(rel);
        if let Ok(meta) = std::fs::metadata(&path) {
            let mut perm = meta.permissions();
            perm.set_mode(perm.mode() | 0o755);
            let _ = std::fs::set_permissions(&path, perm);
        }
    }
    let parent = out_tar
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    std::fs::create_dir_all(&parent)
        .map_err(|e| ExportFailure::io(format!("create {}: {e}", parent.display())))?;
    let tmp_tar = parent.join(format!(
        ".{}.{}.tmp",
        out_tar
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "package.tar.gz".into()),
        std::process::id()
    ));
    let args: Vec<String> = vec![
        "--sort=name".to_string(),
        "--owner=0".to_string(),
        "--group=0".to_string(),
        "--numeric-owner".to_string(),
        "--mtime=@0".to_string(),
        "-I".to_string(),
        "gzip -n".to_string(),
        "-cf".to_string(),
        tmp_tar.display().to_string(),
        "-C".to_string(),
        staging.display().to_string(),
        top.clone(),
    ];
    if let Err(e) = run_tar(&args) {
        let _ = std::fs::remove_file(&tmp_tar);
        cleanup(&staging);
        return Err(e);
    }
    cleanup(&staging);
    std::fs::rename(&tmp_tar, out_tar)
        .map_err(|e| ExportFailure::io(format!("install {} : {e}", out_tar.display())))?;
    let bytes = std::fs::read(out_tar)
        .map_err(|e| ExportFailure::io(format!("read {}: {e}", out_tar.display())))?;
    Ok((bytes.len() as u64, sha256_hex(&bytes)))
}

fn parse_opts(
    args: &[String],
    allowed: &[&str],
    usage: &str,
) -> Result<(std::collections::HashMap<String, String>, bool), GameBuildExecResult> {
    let mut opts: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    let mut force = false;
    let mut i = 0;
    while i < args.len() {
        let flag = &args[i];
        if flag == "--force" {
            force = true;
            i += 1;
            continue;
        }
        if !flag.starts_with("--") {
            return Err(usage_err(format!(
                "unexpected argument '{flag}' (expected --flag value)\n{usage}"
            )));
        }
        let name = flag.trim_start_matches("--");
        if !allowed.contains(&name) {
            return Err(usage_err(format!("unknown option --{name}\n{usage}")));
        }
        let Some(value) = args.get(i + 1) else {
            return Err(usage_err(format!("missing value for {flag}\n{usage}")));
        };
        opts.insert(name.to_string(), value.clone());
        i += 2;
    }
    Ok((opts, force))
}

fn execute_export(args: &[String]) -> GameBuildExecResult {
    let (opts, force) = match parse_opts(args, &["build-dir", "out", "id"], EXPORT_USAGE) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let (Some(build_dir), Some(out)) = (opts.get("build-dir"), opts.get("out")) else {
        return usage_err(format!(
            "missing required --build-dir <built-folder> and --out <file.tar.gz>\n{EXPORT_USAGE}"
        ));
    };
    let root = Path::new(build_dir);
    if !root.is_dir() {
        return export_err(
            "export",
            ExportFailure::integrity(format!(
                "build directory '{}' does not exist or is not a directory; export packs an existing TASK-580 build folder and never rebuilds a different project (nothing packed)",
                root.display()
            )),
        );
    }
    let root_abs = crate::doctor::game_build::normalize_abs(root);
    let identity = match inspect_build(&root_abs) {
        Ok(i) => i,
        Err(f) => return export_err("export", f),
    };
    if let Some(want) = opts.get("id") {
        if want.as_str() != identity.build_id && want.as_str() != identity.plan_fingerprint {
            return export_err(
                "export",
                ExportFailure {
                    code: "build_id_mismatch",
                    message: format!(
                        "--id {want} does not match this build (build_id {} / plan_fingerprint {}); refusing to export a different build than the immutable id named",
                        identity.build_id, identity.plan_fingerprint
                    ),
                    exit_code: 1,
                },
            );
        }
    }
    let out_path = PathBuf::from(out);
    if out_path.exists() && !force {
        return export_err(
            "export",
            ExportFailure::io(format!(
                "output '{}' already exists; refusing to overwrite an earlier export (choose a new name or pass --force)",
                out_path.display()
            )),
        );
    }
    match pack_build(&root_abs, &identity, &out_path) {
        Ok((tar_bytes, tar_sha256)) => {
            let sidecar = PathBuf::from(format!("{}.sha256", out_path.display()));
            let line = format!(
                "{}  {}\n",
                tar_sha256,
                out_path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            );
            let _ = std::fs::write(&sidecar, line);
            let files_count = identity.files.len() as u64;
            let payload = with_envelope(
                json!({
                    "ok": true, "command": "export",
                    "status": "created_not_verified_on_target",
                    "build_id": identity.build_id,
                    "plan_fingerprint": identity.plan_fingerprint,
                    "tar": out_path, "tar_bytes": tar_bytes, "tar_sha256": tar_sha256,
                    "sidecar": sidecar,
                    "executable": identity.executable,
                    "target": identity.target,
                    "icon": identity.icon.as_ref().and_then(|v| v.get("path")).cloned(),
                    "files": identity.files.len(),
                }),
                "export",
                "exported",
                json!({"revision": identity.plan_fingerprint, "plan_fingerprint": identity.plan_fingerprint,
                       "build_id": identity.build_id}),
                "verify",
                progress_json(Some(100), Some(files_count), Some(files_count)),
            );
            GameBuildExecResult {
                exit_code: 0,
                stdout: format!("{payload}\n"),
                stderr: String::new(),
            }
        }
        Err(f) => export_err("export", f),
    }
}

fn execute_verify(args: &[String]) -> GameBuildExecResult {
    let (opts, _force) = match parse_opts(args, &["tar"], VERIFY_USAGE) {
        Ok(v) => v,
        Err(e) => return e,
    };
    let Some(tar_path) = opts.get("tar") else {
        return usage_err(format!(
            "missing required --tar <file.tar.gz>\n{VERIFY_USAGE}"
        ));
    };
    match verify_tar(Path::new(tar_path)) {
        Ok(report) => GameBuildExecResult {
            exit_code: 0,
            stdout: format!("{report}\n"),
            stderr: String::new(),
        },
        Err(f) => export_err("verify", f),
    }
}

/// Consumer pre-flight over an extracted package copy: re-runs
/// the same BUILD-INFO inspection used at export time, plus the
/// EXPORT-INFO <-> BUILD-INFO binding and this host's target.
fn verify_tar(tar_path: &Path) -> Result<String, ExportFailure> {
    if !tar_path.is_file() {
        return Err(ExportFailure::integrity(format!(
            "package '{}' does not exist; nothing verified (create it with export first)",
            tar_path.display()
        )));
    }
    let extract_root = unique_temp("verify-extract");
    std::fs::create_dir_all(&extract_root)
        .map_err(|e| ExportFailure::io(format!("create {}: {e}", extract_root.display())))?;
    let args = vec![
        "-xzf".to_string(),
        tar_path.display().to_string(),
        "-C".to_string(),
        extract_root.display().to_string(),
    ];
    let outcome = run_tar(&args);
    if let Err(e) = outcome {
        let _ = std::fs::remove_dir_all(&extract_root);
        return Err(ExportFailure::integrity(format!(
            "package '{}' cannot be extracted ({}) — corrupt or truncated archive; cause shown before starting anything",
            tar_path.display(),
            e.message
        )));
    }
    // Package root = the directory holding BUILD-INFO.json.
    fn find_build_info(dir: &Path, depth: usize) -> Option<PathBuf> {
        if depth > 4 {
            return None;
        }
        let candidate = dir.join("BUILD-INFO.json");
        if candidate.is_file() {
            return Some(dir.to_path_buf());
        }
        for entry in std::fs::read_dir(dir).ok()?.flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                if let Some(found) = find_build_info(&entry.path(), depth + 1) {
                    return Some(found);
                }
            }
        }
        None
    }
    let Some(package_root) = find_build_info(&extract_root, 0) else {
        let _ = std::fs::remove_dir_all(&extract_root);
        return Err(ExportFailure::integrity(
            "extracted package has no BUILD-INFO.json; it is not a TASK-580/582 game package — refusing before starting".to_string(),
        ));
    };
    let export_info_path = package_root.join("EXPORT-INFO.json");
    let export_info_bytes = match std::fs::read(&export_info_path) {
        Ok(b) => b,
        Err(_) => {
            let _ = std::fs::remove_dir_all(&extract_root);
            return Err(ExportFailure::integrity(
                "extracted package has no EXPORT-INFO.json; it was not created by TASK-582 export (or lost its manifest) — refusing before starting".to_string(),
            ));
        }
    };
    let export_info: serde_json::Value =
        serde_json::from_slice(&export_info_bytes).unwrap_or_default();
    let identity = inspect_build(&package_root);
    let icon_missing = match &identity {
        Ok(id) => id
            .icon
            .as_ref()
            .map(|icon| {
                let rel = icon
                    .get("path")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                (!rel.is_empty() && !package_root.join(rel).is_file()).then(|| rel.to_string())
            })
            .flatten(),
        Err(_) => None,
    };
    let _ = std::fs::remove_dir_all(&extract_root);
    let identity = identity?;
    if let Some(rel) = icon_missing {
        return Err(ExportFailure::integrity(format!(
            "declared icon '{rel}' is missing from the package; refusing before starting"
        )));
    }
    let declared = export_info
        .get("build_id")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    if declared != identity.build_id {
        return Err(ExportFailure::integrity(format!(
            "EXPORT-INFO build_id {declared} does not match BUILD-INFO sha256 {}; the package manifest and payload disagree — refusing before starting",
            identity.build_id
        )));
    }
    let files_verified = identity.files.len() as u64;
    Ok(with_envelope(json!({
        "ok": true, "command": "verify",
        "status": "verified_on_this_host",
        "package_status": export_info.get("package_status").cloned().unwrap_or(json!("created_not_verified_on_target")),
        "build_id": identity.build_id,
        "plan_fingerprint": identity.plan_fingerprint,
        "target": identity.target,
        "executable": identity.executable,
        "host": {"os": std::env::consts::OS, "arch": std::env::consts::ARCH},
        "graphics": {
            "DISPLAY": std::env::var_os("DISPLAY").is_some(),
            "WAYLAND_DISPLAY": std::env::var_os("WAYLAND_DISPLAY").is_some(),
        },
        "files_verified": identity.files.len(),
        "icon": identity.icon.as_ref().and_then(|v| v.get("path")).cloned(),
        "note": "verified on this host only; other hosts (e.g. Bazzite, minimal Linux) remain NOT_RUN until run there",
    }),
    "verify", "verified",
    json!({"revision": identity.plan_fingerprint, "plan_fingerprint": identity.plan_fingerprint,
           "build_id": identity.build_id}),
    "play",
    progress_json(Some(100), Some(files_verified), Some(files_verified)),
    )
    .to_string())
}

#[cfg(test)]
mod export_verify_tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_root(tag: &str) -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("game-export-test-{tag}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&root).expect("temp root");
        root
    }

    fn set_exec(path: &Path) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        }
    }

    /// Hand-built TASK-580-shaped folder with a correct
    /// BUILD-INFO (digests recomputed over the written bytes).
    fn fake_build(dir: &Path, target: &str, with_icon: bool) -> PathBuf {
        let root = dir.join("test-game-build");
        std::fs::create_dir_all(root.join("data/scenes")).unwrap();
        std::fs::create_dir_all(root.join("data/resources")).unwrap();
        let mut contents: Vec<(String, Vec<u8>)> = vec![
            ("player".into(), b"#!/bin/sh\necho fake player \"$@\"\n".to_vec()),
            ("test-game".into(), b"#!/bin/sh\nexec \"$(dirname \"$0\")/player\" \"$@\"\n".to_vec()),
            ("data/scenes/main.scene.json".into(), b"{\"scene_id\":\"main\"}\n".to_vec()),
            ("data/resources/hero.png".into(), b"png-bytes".to_vec()),
            ("LICENSES.txt".into(), b"MIT OR Apache-2.0\n".to_vec()),
            ("SYSTEM-REQUIREMENTS.txt".into(), b"Linux x86_64, graphics stack\n".to_vec()),
            ("README.txt".into(), b"Test Game\nRun: ./test-game\n\nControls (window): Left/Right move, Space jump, R restart.\n".to_vec()),
        ];
        if with_icon {
            contents.push(("icon.png".into(), b"fake-png-icon".to_vec()));
        }
        let mut files = Vec::new();
        for (rel, bytes) in &contents {
            let path = root.join(rel);
            std::fs::write(&path, bytes).unwrap();
            if rel == "player" || rel == "test-game" {
                set_exec(&path);
            }
            files.push(json!({"path": rel, "bytes": bytes.len(), "sha256": sha256_hex(bytes)}));
        }
        files.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
        let player_sha = files.iter().find(|f| f["path"] == "player").unwrap()["sha256"]
            .as_str()
            .unwrap()
            .to_string();
        let info = json!({
            "format_version": "1", "task": "TASK-580", "project_name": "Test Game",
            "executable": "test-game", "start_scene": "scenes/main.scene.json",
            "plan_fingerprint": "fingerprint-test-582", "profile": "linux",
            "target": target,
            "template": {"sha256": player_sha, "bytes": 42, "capabilities": ["play-window"]},
            "files": files,
        });
        std::fs::write(
            root.join("BUILD-INFO.json"),
            format!("{}\n", serde_json::to_string_pretty(&info).unwrap()),
        )
        .unwrap();
        root
    }

    fn host_target() -> String {
        format!("linux-{}", std::env::consts::ARCH)
    }

    fn tar_extract(tar_path: &Path, dest: &Path) {
        std::fs::create_dir_all(dest).unwrap();
        let status = Command::new("tar")
            .args([
                "-xzf",
                &tar_path.display().to_string(),
                "-C",
                &dest.display().to_string(),
            ])
            .status()
            .expect("tar runs");
        assert!(status.success(), "tar extract ok");
    }

    #[test]
    fn game_build_export_packs_immutable_build_with_manifest() {
        let root = temp_root("pack");
        let build = fake_build(&root, &host_target(), true);
        let build_info_before = std::fs::read(build.join("BUILD-INFO.json")).unwrap();
        let player_before = std::fs::read(build.join("player")).unwrap();
        let out = root.join("exports/test-game.tar.gz");
        let result = execute(vec![
            "export".into(),
            "--build-dir".into(),
            build.display().to_string(),
            "--out".into(),
            out.display().to_string(),
        ]);
        assert_eq!(result.exit_code, 0, "stderr: {}", result.stderr);
        let report: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
        assert_eq!(report["status"], "created_not_verified_on_target");
        assert_eq!(report["icon"], "icon.png");
        assert!(!report["tar_sha256"].as_str().unwrap().is_empty());
        // Sidecar digest matches the archive bytes.
        let tar_bytes = std::fs::read(&out).unwrap();
        let sidecar = std::fs::read_to_string(format!("{}.sha256", out.display())).unwrap();
        assert!(sidecar.starts_with(&sha256_hex(&tar_bytes)), "{sidecar}");
        // The build folder is byte-identical (never rebuilt/modified).
        assert_eq!(
            std::fs::read(build.join("BUILD-INFO.json")).unwrap(),
            build_info_before
        );
        assert_eq!(std::fs::read(build.join("player")).unwrap(), player_before);
        assert!(
            !build.join("EXPORT-INFO.json").exists(),
            "manifest goes in the tar, not the build"
        );
        // Extracted package: manifest binds the same build id,
        // player keeps its executable bit, icon ships.
        let extract = root.join("extracted");
        tar_extract(&out, &extract);
        let pkg = extract.join("test-game");
        let export_info: serde_json::Value =
            serde_json::from_slice(&std::fs::read(pkg.join("EXPORT-INFO.json")).unwrap()).unwrap();
        assert_eq!(export_info["build_id"], sha256_hex(&build_info_before));
        assert_eq!(
            export_info["controls"]
                .as_str()
                .unwrap()
                .contains("Left/Right"),
            true
        );
        assert!(pkg.join("icon.png").is_file());
        assert!(is_executable(&pkg.join("player")));
        assert!(is_executable(&pkg.join("test-game")));
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn game_build_export_refuses_wrong_id_tamper_and_overwrite() {
        let root = temp_root("refuse");
        let build = fake_build(&root, &host_target(), false);
        let out = root.join("out.tar.gz");
        // Wrong immutable id: pack nothing.
        let wrong = execute(vec![
            "export".into(),
            "--build-dir".into(),
            build.display().to_string(),
            "--out".into(),
            out.display().to_string(),
            "--id".into(),
            "0".repeat(64),
        ]);
        assert_eq!(wrong.exit_code, 1);
        assert!(
            wrong.stderr.contains("build_id_mismatch"),
            "{}",
            wrong.stderr
        );
        assert!(!out.exists());
        // plan_fingerprint is accepted as the id too.
        let by_fingerprint = execute(vec![
            "export".into(),
            "--build-dir".into(),
            build.display().to_string(),
            "--out".into(),
            out.display().to_string(),
            "--id".into(),
            "fingerprint-test-582".into(),
        ]);
        assert_eq!(by_fingerprint.exit_code, 0, "{}", by_fingerprint.stderr);
        // Existing output refused without --force.
        let again = execute(vec![
            "export".into(),
            "--build-dir".into(),
            build.display().to_string(),
            "--out".into(),
            out.display().to_string(),
        ]);
        assert_eq!(again.exit_code, 2);
        assert!(again.stderr.contains("already exists"), "{}", again.stderr);
        // Tampered payload asset: integrity cause, nothing packed.
        std::fs::write(build.join("data/resources/hero.png"), b"tampered").unwrap();
        let out2 = root.join("out2.tar.gz");
        let tampered = execute(vec![
            "export".into(),
            "--build-dir".into(),
            build.display().to_string(),
            "--out".into(),
            out2.display().to_string(),
        ]);
        assert_eq!(tampered.exit_code, 1);
        assert!(
            tampered.stderr.contains("integrity mismatch"),
            "{}",
            tampered.stderr
        );
        assert!(tampered.stderr.contains("hero.png"), "{}", tampered.stderr);
        assert!(!out2.exists());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn game_build_export_is_deterministic_for_same_build_id() {
        let root = temp_root("deterministic");
        let build = fake_build(&root, &host_target(), true);
        let mut shas = Vec::new();
        for name in ["a.tar.gz", "b.tar.gz"] {
            let out = root.join(name);
            let result = execute(vec![
                "export".into(),
                "--build-dir".into(),
                build.display().to_string(),
                "--out".into(),
                out.display().to_string(),
            ]);
            assert_eq!(result.exit_code, 0, "{}", result.stderr);
            let report: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
            shas.push(report["tar_sha256"].as_str().unwrap().to_string());
            // Same build exported elsewhere carries the same id.
            assert_eq!(report["build_id"].as_str().unwrap().len(), 64);
        }
        assert_eq!(
            shas[0], shas[1],
            "same immutable build -> identical portable package"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn game_build_verify_accepts_good_package_and_names_tamper() {
        let root = temp_root("verify");
        let build = fake_build(&root, &host_target(), true);
        let out = root.join("pkg.tar.gz");
        let exported = execute(vec![
            "export".into(),
            "--build-dir".into(),
            build.display().to_string(),
            "--out".into(),
            out.display().to_string(),
        ]);
        assert_eq!(exported.exit_code, 0, "{}", exported.stderr);
        let verified = execute(vec![
            "verify".into(),
            "--tar".into(),
            out.display().to_string(),
        ]);
        assert_eq!(verified.exit_code, 0, "{}", verified.stderr);
        let report: serde_json::Value = serde_json::from_str(&verified.stdout).unwrap();
        assert_eq!(report["status"], "verified_on_this_host");
        assert_eq!(report["host"]["arch"], std::env::consts::ARCH);
        // Tamper inside a copy: verify names the cause pre-start.
        let extract = root.join("tamper-extract");
        tar_extract(&out, &extract);
        std::fs::write(extract.join("test-game/player"), b"evil").unwrap();
        let bad_tar = root.join("bad.tar.gz");
        let status = Command::new("tar")
            .args([
                "--sort=name",
                "--owner=0",
                "--group=0",
                "--numeric-owner",
                "-czf",
                &bad_tar.display().to_string(),
                "-C",
                &extract.display().to_string(),
                "test-game",
            ])
            .status()
            .expect("tar runs");
        assert!(status.success());
        let refused = execute(vec![
            "verify".into(),
            "--tar".into(),
            bad_tar.display().to_string(),
        ]);
        assert_eq!(refused.exit_code, 1);
        assert!(
            refused.stderr.contains("integrity mismatch"),
            "{}",
            refused.stderr
        );
        assert!(refused.stderr.contains("player"), "{}", refused.stderr);
        // Missing archive: named, exit 1.
        let missing = execute(vec![
            "verify".into(),
            "--tar".into(),
            root.join("nope.tar.gz").display().to_string(),
        ]);
        assert_eq!(missing.exit_code, 1);
        assert!(
            missing.stderr.contains("does not exist"),
            "{}",
            missing.stderr
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn game_build_verify_names_incompatible_target_before_start() {
        let root = temp_root("incompat");
        let other_arch = if std::env::consts::ARCH == "x86_64" {
            "aarch64"
        } else {
            "x86_64"
        };
        let build = fake_build(&root, &format!("linux-{other_arch}"), false);
        // Export itself refuses the foreign-arch build.
        let out = root.join("pkg.tar.gz");
        let refused_export = execute(vec![
            "export".into(),
            "--build-dir".into(),
            build.display().to_string(),
            "--out".into(),
            out.display().to_string(),
        ]);
        assert_eq!(refused_export.exit_code, 1);
        assert!(
            refused_export.stderr.contains("incompatible"),
            "{}",
            refused_export.stderr
        );
        assert!(!out.exists());
        // A hand-packed foreign package is named by verify too.
        let hand = root.join("hand.tar.gz");
        let status = Command::new("tar")
            .args([
                "-czf",
                &hand.display().to_string(),
                "-C",
                &root.display().to_string(),
                "test-game-build",
            ])
            .status()
            .expect("tar runs");
        assert!(status.success());
        let refused = execute(vec![
            "verify".into(),
            "--tar".into(),
            hand.display().to_string(),
        ]);
        assert_eq!(refused.exit_code, 1);
        assert!(
            refused.stderr.contains("EXPORT-INFO") || refused.stderr.contains("incompatible"),
            "{}",
            refused.stderr
        );
        std::fs::remove_dir_all(&root).ok();
    }

    // ─── TASK-587: unified typed game operation (plan/play/stop/
    // build/status/cancel/export/verify) ─────────────────────────

    fn write_real_project(root: &Path, name: &str) -> PathBuf {
        let project = root.join("project");
        std::fs::create_dir_all(project.join("scenes")).unwrap();
        std::fs::create_dir_all(project.join("resources")).unwrap();
        std::fs::write(
            project.join("project.json"),
            format!(
                "{{\"version\":\"0.1\",\"name\":\"{name}\",\"scenes\":[\"main\"],\"active_scene\":\"main\"}}"
            ),
        )
        .unwrap();
        std::fs::write(
            project.join("scenes/main.scene.json"),
            b"{\"version\":\"0.1\",\"scene_id\":\"main\",\"name\":\"Main\",\"entities\":[{\"id\":\"p\",\"local_id\":\"p\",\"name\":\"Player\",\"components\":[{\"type_id\":\"editor.Transform2D\",\"values\":{\"x\":0,\"y\":0}},{\"type_id\":\"editor.Sprite2D\",\"values\":{\"asset\":\"hero.png\"}}]}]}\n",
        )
        .unwrap();
        std::fs::write(project.join("resources/hero.png"), b"png-bytes").unwrap();
        project
    }

    fn fake_template_sleep(dir: &Path) -> PathBuf {
        let path = dir.join("play-window");
        std::fs::write(
            &path,
            "#!/bin/sh\nif [ \"$1\" = \"--help\" ]; then echo \"play-window fake\"; exit 0; fi\nexec sleep 30\n",
        )
        .unwrap();
        set_exec(&path);
        path
    }

    fn pid_alive(pid: u64) -> bool {
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
            return false;
        };
        let Some(close) = stat.rfind(')') else {
            return true;
        };
        stat[close + 2..].split_whitespace().next() != Some("Z")
    }

    fn wait_dead(pid: u64) {
        for _ in 0..40 {
            if !pid_alive(pid) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("pid {pid} still alive after stop/cancel (orphan)");
    }

    fn stdout_json(result: &GameBuildExecResult) -> serde_json::Value {
        serde_json::from_str(&result.stdout)
            .unwrap_or_else(|e| panic!("stdout not JSON ({e}): {}", result.stdout))
    }

    fn stderr_json(result: &GameBuildExecResult) -> serde_json::Value {
        serde_json::from_str(&result.stderr)
            .unwrap_or_else(|e| panic!("stderr not JSON ({e}): {}", result.stderr))
    }

    fn project_key(project: &Path) -> String {
        let canonical = std::fs::canonicalize(project).unwrap_or_else(|_| project.to_path_buf());
        sha256_hex(canonical.to_string_lossy().as_bytes())[..16].to_string()
    }

    #[test]
    fn game_op_plan_build_envelope_idempotent_and_progress() {
        let root = temp_root("op-plan-build");
        let project = write_real_project(&root, "Test Game");
        let template = fake_template_sleep(&root);
        let ops = root.join("ops");
        let pd = project.display().to_string();
        let tpl = template.display().to_string();

        let plan = execute(vec![
            "plan".into(),
            "--project-dir".into(),
            pd.clone(),
            "--template".into(),
            tpl.clone(),
        ]);
        assert_eq!(plan.exit_code, 0, "{}", plan.stderr);
        let plan_v = stdout_json(&plan);
        assert_eq!(plan_v["operation"], "plan");
        assert_eq!(plan_v["phase"], "planned");
        assert_eq!(plan_v["error"], serde_json::Value::Null);
        assert_eq!(plan_v["next_action"], "build");
        assert_eq!(plan_v["progress"]["percent"], 100);
        let revision = plan_v["identity"]["revision"].as_str().unwrap().to_string();
        assert_eq!(revision.len(), 64);
        assert_eq!(plan_v["identity"]["project_dir"], pd);

        let out = root.join("dist/game");
        let progress = root.join("progress.json");
        let build = execute(vec![
            "build".into(),
            "--project-dir".into(),
            pd.clone(),
            "--out".into(),
            out.display().to_string(),
            "--template".into(),
            tpl.clone(),
            "--expected-revision".into(),
            revision.clone(),
            "--ops-dir".into(),
            ops.display().to_string(),
            "--progress-file".into(),
            progress.display().to_string(),
        ]);
        assert_eq!(build.exit_code, 0, "{}", build.stderr);
        let build_v = stdout_json(&build);
        assert_eq!(build_v["operation"], "build");
        assert_eq!(build_v["phase"], "built");
        assert_eq!(build_v["identity"]["revision"], revision);
        assert_eq!(build_v["next_action"], "play");
        assert_eq!(build_v["progress"]["percent"], 100);
        let build_id = build_v["identity"]["build_id"]
            .as_str()
            .unwrap()
            .to_string();
        let info_before = std::fs::read(out.join("BUILD-INFO.json")).unwrap();
        let prog: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&progress).unwrap()).unwrap();
        assert_eq!(prog["phase"], "built");
        assert_eq!(prog["percent"], 100);
        assert_eq!(prog["revision"], revision);

        // Idempotent: same project+revision builds the same identity.
        let again = execute(vec![
            "build".into(),
            "--project-dir".into(),
            pd.clone(),
            "--out".into(),
            out.display().to_string(),
            "--template".into(),
            tpl.clone(),
            "--ops-dir".into(),
            ops.display().to_string(),
        ]);
        assert_eq!(again.exit_code, 0, "{}", again.stderr);
        let again_id = stdout_json(&again)["identity"]["build_id"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(again_id, build_id);
        assert_eq!(
            std::fs::read(out.join("BUILD-INFO.json")).unwrap(),
            info_before
        );
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn game_op_expected_revision_conflict_preserves_previous_build() {
        let root = temp_root("op-conflict");
        let project = write_real_project(&root, "Test Game");
        let template = fake_template_sleep(&root);
        let ops = root.join("ops");
        let pd = project.display().to_string();
        let tpl = template.display().to_string();
        let out = root.join("dist/game");
        let first = execute(vec![
            "build".into(),
            "--project-dir".into(),
            pd.clone(),
            "--out".into(),
            out.display().to_string(),
            "--template".into(),
            tpl.clone(),
            "--ops-dir".into(),
            ops.display().to_string(),
        ]);
        assert_eq!(first.exit_code, 0, "{}", first.stderr);
        let info_before = std::fs::read(out.join("BUILD-INFO.json")).unwrap();

        let conflict = execute(vec![
            "build".into(),
            "--project-dir".into(),
            pd.clone(),
            "--out".into(),
            out.display().to_string(),
            "--template".into(),
            tpl.clone(),
            "--expected-revision".into(),
            "0".repeat(64),
            "--ops-dir".into(),
            ops.display().to_string(),
        ]);
        assert_eq!(conflict.exit_code, 1, "{}", conflict.stdout);
        let err = stderr_json(&conflict);
        assert_eq!(err["ok"], false);
        assert_eq!(err["operation"], "build");
        assert_eq!(err["phase"], "conflict");
        assert_eq!(err["error"]["code"], "revision_conflict");
        assert_eq!(err["next_action"], "replan");
        assert_eq!(
            std::fs::read(out.join("BUILD-INFO.json")).unwrap(),
            info_before
        );

        let plan_conflict = execute(vec![
            "plan".into(),
            "--project-dir".into(),
            pd.clone(),
            "--template".into(),
            tpl.clone(),
            "--expected-revision".into(),
            "0".repeat(64),
        ]);
        assert_eq!(plan_conflict.exit_code, 1);
        let perr = stderr_json(&plan_conflict);
        assert_eq!(perr["phase"], "conflict");
        assert_eq!(perr["error"]["code"], "revision_conflict");
        assert!(perr["identity"]["revision"].as_str().unwrap().len() == 64);
        std::fs::remove_dir_all(&root).ok();
    }

    /// TASK-791 AC2/AC3 at the CLI route: an incompatible
    /// template (pinned digest mismatch) and an output inside
    /// the project tree are both refused by name, and the
    /// previously built folder stays byte-identical — the same
    /// preservation the web dialog promises when its rebuild
    /// fails. The expected-revision sibling case is pinned by
    /// `game_op_expected_revision_conflict_preserves_previous_build`.
    #[test]
    fn game_op_incompatible_template_and_inside_out_preserve_previous_build() {
        let root = temp_root("op-791-preserve");
        let project = write_real_project(&root, "Test Game");
        let template = fake_template_sleep(&root);
        let ops = root.join("ops");
        let pd = project.display().to_string();
        let tpl = template.display().to_string();
        let out = root.join("dist/game");
        let first = execute(vec![
            "build".into(),
            "--project-dir".into(),
            pd.clone(),
            "--out".into(),
            out.display().to_string(),
            "--template".into(),
            tpl.clone(),
            "--ops-dir".into(),
            ops.display().to_string(),
        ]);
        assert_eq!(first.exit_code, 0, "{}", first.stderr);
        let info_before = std::fs::read(out.join("BUILD-INFO.json")).unwrap();

        // Incompatible template: digest pin does not match.
        let bad_tpl = execute(vec![
            "build".into(),
            "--project-dir".into(),
            pd.clone(),
            "--out".into(),
            out.display().to_string(),
            "--template".into(),
            tpl.clone(),
            "--expected-template-digest".into(),
            "0".repeat(64),
            "--ops-dir".into(),
            ops.display().to_string(),
        ]);
        // `build_err` maps template failures to exit class 2
        // (usage/IO) with phase `failed` / next `provide_template`.
        assert_eq!(bad_tpl.exit_code, 2, "{}", bad_tpl.stdout);
        let err = stderr_json(&bad_tpl);
        assert_eq!(err["ok"], false);
        assert_eq!(err["operation"], "build");
        assert_eq!(err["phase"], "failed");
        assert_eq!(err["error"]["code"], "incompatible_template");
        assert_eq!(
            std::fs::read(out.join("BUILD-INFO.json")).unwrap(),
            info_before,
            "incompatible template must preserve the previous build"
        );

        // Output inside the project tree: path collision.
        let inside = project.join("dist/game");
        let colliding = execute(vec![
            "build".into(),
            "--project-dir".into(),
            pd.clone(),
            "--out".into(),
            inside.display().to_string(),
            "--template".into(),
            tpl.clone(),
            "--ops-dir".into(),
            ops.display().to_string(),
        ]);
        assert_eq!(colliding.exit_code, 2, "{}", colliding.stdout);
        let err = stderr_json(&colliding);
        assert_eq!(err["error"]["code"], "path_collision");
        assert!(!inside.exists(), "colliding build creates nothing");
        assert_eq!(
            std::fs::read(out.join("BUILD-INFO.json")).unwrap(),
            info_before,
            "path collision must preserve the previous build"
        );
        std::fs::remove_dir_all(&root).ok();
    }

    fn build_sleep_game(root: &Path, name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let project = write_real_project(root, name);
        let template = fake_template_sleep(root);
        let ops = root.join("ops");
        let out = root.join("dist/game");
        let built = execute(vec![
            "build".into(),
            "--project-dir".into(),
            project.display().to_string(),
            "--out".into(),
            out.display().to_string(),
            "--template".into(),
            template.display().to_string(),
            "--ops-dir".into(),
            ops.display().to_string(),
        ]);
        assert_eq!(built.exit_code, 0, "{}", built.stderr);
        (project, out, ops)
    }

    #[test]
    fn game_op_play_status_stop_without_orphans() {
        let root = temp_root("op-play-stop");
        let (project, out, ops) = build_sleep_game(&root, "Test Game");
        let pd = project.display().to_string();
        let od = ops.display().to_string();

        let played = execute(vec![
            "play".into(),
            "--project-dir".into(),
            pd.clone(),
            "--build-dir".into(),
            out.display().to_string(),
            "--ops-dir".into(),
            od.clone(),
        ]);
        assert_eq!(played.exit_code, 0, "{}", played.stderr);
        let pv = stdout_json(&played);
        assert_eq!(pv["phase"], "running");
        assert_eq!(pv["next_action"], "status");
        let pid = pv["identity"]["pid"].as_u64().unwrap();
        let op_id = pv["identity"]["operation_id"].as_str().unwrap().to_string();
        assert!(pid_alive(pid), "played pid {pid} must be alive");

        // Idempotent play: same project+build returns the same session.
        let again = execute(vec![
            "play".into(),
            "--project-dir".into(),
            pd.clone(),
            "--build-dir".into(),
            out.display().to_string(),
            "--ops-dir".into(),
            od.clone(),
        ]);
        assert_eq!(again.exit_code, 0, "{}", again.stderr);
        let av = stdout_json(&again);
        assert_eq!(av["identity"]["pid"].as_u64().unwrap(), pid);
        assert_eq!(av["identity"]["operation_id"].as_str().unwrap(), op_id);
        assert_eq!(av["idempotent"], true);

        let status = execute(vec![
            "status".into(),
            "--project-dir".into(),
            pd.clone(),
            "--ops-dir".into(),
            od.clone(),
        ]);
        assert_eq!(status.exit_code, 0, "{}", status.stderr);
        let sv = stdout_json(&status);
        assert_eq!(sv["phase"], "running");
        assert_eq!(sv["identity"]["pid"].as_u64().unwrap(), pid);

        let stopped = execute(vec![
            "stop".into(),
            "--project-dir".into(),
            pd.clone(),
            "--ops-dir".into(),
            od.clone(),
        ]);
        assert_eq!(stopped.exit_code, 0, "{}", stopped.stderr);
        assert_eq!(stdout_json(&stopped)["phase"], "stopped");
        wait_dead(pid);

        // Stopping again is an idempotent no-op success.
        let stopped2 = execute(vec![
            "stop".into(),
            "--project-dir".into(),
            pd.clone(),
            "--ops-dir".into(),
            od.clone(),
        ]);
        assert_eq!(stopped2.exit_code, 0, "{}", stopped2.stderr);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn game_op_cancel_named_operation_only() {
        let root = temp_root("op-cancel");
        let (project, out, ops) = build_sleep_game(&root, "Test Game");
        let pd = project.display().to_string();
        let od = ops.display().to_string();
        let played = execute(vec![
            "play".into(),
            "--project-dir".into(),
            pd.clone(),
            "--build-dir".into(),
            out.display().to_string(),
            "--ops-dir".into(),
            od.clone(),
        ]);
        assert_eq!(played.exit_code, 0, "{}", played.stderr);
        let pv = stdout_json(&played);
        let pid = pv["identity"]["pid"].as_u64().unwrap();
        let op_id = pv["identity"]["operation_id"].as_str().unwrap().to_string();

        let wrong = execute(vec![
            "cancel".into(),
            "--project-dir".into(),
            pd.clone(),
            "--operation-id".into(),
            "0".repeat(64),
            "--ops-dir".into(),
            od.clone(),
        ]);
        assert_eq!(wrong.exit_code, 1);
        assert_eq!(stderr_json(&wrong)["error"]["code"], "not_found");
        assert!(pid_alive(pid), "unknown cancel must kill nothing");

        let cancelled = execute(vec![
            "cancel".into(),
            "--project-dir".into(),
            pd.clone(),
            "--operation-id".into(),
            op_id,
            "--ops-dir".into(),
            od.clone(),
        ]);
        assert_eq!(cancelled.exit_code, 0, "{}", cancelled.stderr);
        assert_eq!(stdout_json(&cancelled)["phase"], "cancelled");
        wait_dead(pid);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn game_op_stop_refuses_to_kill_reused_pid() {
        let root = temp_root("op-pid-reuse");
        let project = write_real_project(&root, "Test Game");
        let ops = root.join("ops");
        let mut innocent = Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("innocent sleep");
        let innocent_pid = innocent.id() as u64;
        // Plant a session claiming that pid with a bogus start time:
        // stop must refuse (identity mismatch) and kill nothing.
        let dir = ops.join(project_key(&project));
        std::fs::create_dir_all(&dir).unwrap();
        let bogus_id = "a".repeat(64);
        std::fs::write(
            dir.join(format!("{bogus_id}.json")),
            serde_json::to_string_pretty(&json!({
                "format_version": 1,
                "operation_id": bogus_id,
                "operation": "play",
                "state": "running",
                "project_dir": project,
                "revision": "r".repeat(64),
                "build_id": "b".repeat(64),
                "build_dir": root.join("dist/game"),
                "executable": root.join("dist/game/test-game"),
                "pid": innocent_pid,
                "pid_start_time": "1",
                "started_at_unix": 1,
                "stopped_at_unix": null,
            }))
            .unwrap(),
        )
        .unwrap();
        let stopped = execute(vec![
            "stop".into(),
            "--project-dir".into(),
            project.display().to_string(),
            "--ops-dir".into(),
            ops.display().to_string(),
        ]);
        assert_eq!(stopped.exit_code, 1, "{}", stopped.stdout);
        assert_eq!(
            stderr_json(&stopped)["error"]["code"],
            "pid_identity_mismatch"
        );
        assert!(pid_alive(innocent_pid), "innocent process must survive");
        innocent.kill().ok();
        let _ = innocent.wait();
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn game_op_two_projects_simultaneous() {
        let root_a = temp_root("op-two-a");
        let root_b = temp_root("op-two-b");
        let (proj_a, out_a, ops_a) = build_sleep_game(&root_a, "Alpha Game");
        let (proj_b, out_b, ops_b) = build_sleep_game(&root_b, "Beta Game");
        let play = |project: &Path, out: &Path, ops: &Path| {
            execute(vec![
                "play".into(),
                "--project-dir".into(),
                project.display().to_string(),
                "--build-dir".into(),
                out.display().to_string(),
                "--ops-dir".into(),
                ops.display().to_string(),
            ])
        };
        let (ra, rb) = std::thread::scope(|s| {
            let a = s.spawn(|| play(&proj_a, &out_a, &ops_a));
            let b = s.spawn(|| play(&proj_b, &out_b, &ops_b));
            (a.join().unwrap(), b.join().unwrap())
        });
        assert_eq!(ra.exit_code, 0, "{}", ra.stderr);
        assert_eq!(rb.exit_code, 0, "{}", rb.stderr);
        let pid_a = stdout_json(&ra)["identity"]["pid"].as_u64().unwrap();
        let pid_b = stdout_json(&rb)["identity"]["pid"].as_u64().unwrap();
        assert_ne!(pid_a, pid_b);

        let stop_a = execute(vec![
            "stop".into(),
            "--project-dir".into(),
            proj_a.display().to_string(),
            "--ops-dir".into(),
            ops_a.display().to_string(),
        ]);
        assert_eq!(stop_a.exit_code, 0, "{}", stop_a.stderr);
        wait_dead(pid_a);
        assert!(pid_alive(pid_b), "stopping A must not touch B");

        let stop_b = execute(vec![
            "stop".into(),
            "--project-dir".into(),
            proj_b.display().to_string(),
            "--ops-dir".into(),
            ops_b.display().to_string(),
        ]);
        assert_eq!(stop_b.exit_code, 0, "{}", stop_b.stderr);
        wait_dead(pid_b);
        std::fs::remove_dir_all(&root_a).ok();
        std::fs::remove_dir_all(&root_b).ok();
    }

    #[test]
    fn game_op_build_lock_conflict_and_stale_steal() {
        let root = temp_root("op-lock");
        let project = write_real_project(&root, "Test Game");
        let template = fake_template_sleep(&root);
        let ops = root.join("ops");
        let pd = project.display().to_string();
        let out = root.join("dist/game");
        let lock = ops.join(project_key(&project)).join("build.lock");
        std::fs::create_dir_all(lock.parent().unwrap()).unwrap();

        // Live holder (this test process): build conflicts, builds nothing.
        std::fs::write(
            &lock,
            json!({"pid": std::process::id(), "token": "holder", "started_at_unix": 1}).to_string(),
        )
        .unwrap();
        let conflict = execute(vec![
            "build".into(),
            "--project-dir".into(),
            pd.clone(),
            "--out".into(),
            out.display().to_string(),
            "--template".into(),
            template.display().to_string(),
            "--ops-dir".into(),
            ops.display().to_string(),
        ]);
        assert_eq!(conflict.exit_code, 1, "{}", conflict.stdout);
        let err = stderr_json(&conflict);
        assert_eq!(err["error"]["code"], "operation_conflict");
        assert_eq!(err["phase"], "conflict");
        assert!(!out.exists(), "conflicting build creates nothing");

        // Dead holder: stale lock is stolen and the build proceeds.
        let mut sleeper = Command::new("sleep").arg("30").spawn().expect("sleeper");
        let dead_pid = sleeper.id();
        sleeper.kill().ok();
        let _ = sleeper.wait();
        std::fs::write(
            &lock,
            json!({"pid": dead_pid, "token": "stale", "started_at_unix": 1}).to_string(),
        )
        .unwrap();
        let built = execute(vec![
            "build".into(),
            "--project-dir".into(),
            pd.clone(),
            "--out".into(),
            out.display().to_string(),
            "--template".into(),
            template.display().to_string(),
            "--ops-dir".into(),
            ops.display().to_string(),
        ]);
        assert_eq!(built.exit_code, 0, "{}", built.stderr);
        assert!(out.join("BUILD-INFO.json").is_file());
        assert!(!lock.exists(), "build lock released on completion");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn game_op_export_verify_envelope() {
        let root = temp_root("op-export-verify");
        let build = fake_build(&root, &host_target(), true);
        let out = root.join("pkg.tar.gz");
        let exported = execute(vec![
            "export".into(),
            "--build-dir".into(),
            build.display().to_string(),
            "--out".into(),
            out.display().to_string(),
        ]);
        assert_eq!(exported.exit_code, 0, "{}", exported.stderr);
        let ev = stdout_json(&exported);
        assert_eq!(ev["operation"], "export");
        assert_eq!(ev["phase"], "exported");
        assert_eq!(ev["error"], serde_json::Value::Null);
        assert_eq!(ev["next_action"], "verify");
        assert_eq!(ev["progress"]["percent"], 100);

        let verified = execute(vec![
            "verify".into(),
            "--tar".into(),
            out.display().to_string(),
        ]);
        assert_eq!(verified.exit_code, 0, "{}", verified.stderr);
        let vv = stdout_json(&verified);
        assert_eq!(vv["operation"], "verify");
        assert_eq!(vv["phase"], "verified");
        assert_eq!(vv["identity"]["build_id"], ev["identity"]["build_id"]);
        assert_eq!(vv["identity"]["revision"], ev["identity"]["revision"]);
        assert_eq!(vv["next_action"], "play");
        std::fs::remove_dir_all(&root).ok();
    }
}

#[cfg(test)]
mod build_cli_parse_tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn argv(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|p| p.to_string()).collect()
    }

    fn parse_err(parts: &[&str]) -> GameBuildExecResult {
        match parse_build_request(&argv(parts)) {
            Ok(parsed) => panic!("expected usage error, parsed {parsed:?}"),
            Err(error) => error,
        }
    }

    const FULL: &[&str] = &[
        "--project-dir",
        "/proj",
        "--out",
        "/out",
        "--template",
        "/tpl/play-window",
        "--profile",
        "linux",
        "--target",
        "linux-x86_64",
        "--start-scene",
        "main",
        "--expected-template-digest",
        "abc123",
        "--expected-revision",
        "rev1",
        "--progress-file",
        "/prog.json",
        "--ops-dir",
        "/ops",
    ];

    /// TASK-662 AC#1: the same project with and without `--run`
    /// parses to the same previous options, differing only in
    /// `run` — in a test without processes (pure parse of argv
    /// strings that point nowhere: no filesystem, template or
    /// destination access).
    #[test]
    fn game_build_parse_same_project_with_and_without_run() {
        let without = parse_build_request(&argv(FULL)).expect("parses without --run");
        let mut with_run_args = argv(FULL);
        with_run_args.push("--run".to_string());
        let with_run = parse_build_request(&with_run_args).expect("parses with --run");
        assert!(!without.run);
        assert!(with_run.run);
        assert_eq!(without.project_dir, with_run.project_dir);
        assert_eq!(without.request.project_root, with_run.request.project_root);
        assert_eq!(without.request.out_dir, with_run.request.out_dir);
        assert_eq!(without.request.template, with_run.request.template);
        assert_eq!(without.request.profile, with_run.request.profile);
        assert_eq!(without.request.target, with_run.request.target);
        assert_eq!(without.request.start_scene, with_run.request.start_scene);
        assert_eq!(
            without.request.expected_template_digest,
            with_run.request.expected_template_digest
        );
        assert_eq!(without.expected_revision, with_run.expected_revision);
        assert_eq!(without.progress_file, with_run.progress_file);
        assert_eq!(without.ops_dir, with_run.ops_dir);
        // The concrete options the pre-extraction parser built.
        assert_eq!(without.project_dir, "/proj");
        assert_eq!(without.request.project_root, PathBuf::from("/proj"));
        assert_eq!(without.request.out_dir, PathBuf::from("/out"));
        assert_eq!(
            without.request.template.as_deref(),
            Some(Path::new("/tpl/play-window"))
        );
        assert_eq!(without.request.profile.as_deref(), Some("linux"));
        assert_eq!(without.request.target.as_deref(), Some("linux-x86_64"));
        assert_eq!(without.request.start_scene.as_deref(), Some("main"));
        assert_eq!(
            without.request.expected_template_digest.as_deref(),
            Some("abc123")
        );
        assert_eq!(without.expected_revision.as_deref(), Some("rev1"));
        assert_eq!(
            without.progress_file.as_deref(),
            Some(Path::new("/prog.json"))
        );
        assert_eq!(without.ops_dir.as_deref(), Some("/ops"));
        // `--run` works in any position, like the former parser.
        let mut run_first = argv(&["--run"]);
        run_first.extend(argv(FULL));
        assert!(parse_build_request(&run_first).expect("parses").run);
    }

    #[test]
    fn game_build_parse_minimal_argv_defaults_to_none() {
        let parsed = parse_build_request(&argv(&["--project-dir", "/p", "--out", "/o"]))
            .expect("minimal argv parses");
        assert!(!parsed.run);
        assert_eq!(parsed.request.template, None);
        assert_eq!(parsed.request.profile, None);
        assert_eq!(parsed.request.target, None);
        assert_eq!(parsed.request.start_scene, None);
        assert_eq!(parsed.request.expected_template_digest, None);
        assert_eq!(parsed.expected_revision, None);
        assert_eq!(parsed.progress_file, None);
        assert_eq!(parsed.ops_dir, None);
    }

    /// TASK-662 AC#2: a missing value and an unknown flag keep
    /// the former usage diagnostics (exit 2, message + USAGE).
    #[test]
    fn game_build_parse_missing_value_and_unknown_flag_keep_usage() {
        let missing = parse_err(&["--project-dir", "/p", "--out"]);
        assert_eq!(missing.exit_code, 2);
        assert!(missing.stdout.is_empty());
        assert!(
            missing.stderr.contains("missing value for --out"),
            "{}",
            missing.stderr
        );
        assert!(missing.stderr.contains(USAGE), "{}", missing.stderr);

        let unknown = parse_err(&["--project-dir", "/p", "--out", "/o", "--bogus", "x"]);
        assert_eq!(unknown.exit_code, 2);
        assert!(
            unknown.stderr.contains("unknown option --bogus"),
            "{}",
            unknown.stderr
        );
        assert!(unknown.stderr.contains(USAGE), "{}", unknown.stderr);

        // Precedence preserved from the inline parser: a flag
        // without a value reports the missing value even when
        // the flag itself is unknown.
        let unknown_no_value = parse_err(&["--bogus"]);
        assert!(
            unknown_no_value
                .stderr
                .contains("missing value for --bogus"),
            "{}",
            unknown_no_value.stderr
        );

        let positional = parse_err(&["extra"]);
        assert_eq!(positional.exit_code, 2);
        assert!(
            positional
                .stderr
                .contains("unexpected argument 'extra' (expected --flag value)"),
            "{}",
            positional.stderr
        );

        let missing_required = parse_err(&["--project-dir", "/p"]);
        assert_eq!(missing_required.exit_code, 2);
        assert!(
            missing_required
                .stderr
                .contains("missing required --project-dir <dir> and --out <dir>"),
            "{}",
            missing_required.stderr
        );
    }

    /// TASK-662 AC#2 through `execute`: usage failures return
    /// before any template resolution or destination creation
    /// (the template path does not exist, so opening it would
    /// have produced `missing_template` instead).
    #[test]
    fn game_build_usage_errors_open_neither_template_nor_destination() {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("game-build-parse-test-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("temp root");
        let out = root.join("dist/game");
        let template = root.join("nope/play-window");
        let base = |extra: &[&str]| {
            let mut args = vec![
                "build".to_string(),
                "--project-dir".to_string(),
                "/proj".to_string(),
                "--out".to_string(),
                out.display().to_string(),
                "--template".to_string(),
                template.display().to_string(),
            ];
            args.extend(argv(extra));
            args
        };
        let missing = execute(base(&["--profile"]));
        assert_eq!(missing.exit_code, 2, "{}", missing.stdout);
        assert!(
            missing.stderr.contains("missing value for --profile"),
            "{}",
            missing.stderr
        );
        assert!(
            !missing.stderr.contains("missing_template"),
            "usage error wins over template resolution: {}",
            missing.stderr
        );
        assert!(!out.exists(), "destination not created");
        let unknown = execute(base(&["--bogus", "x"]));
        assert_eq!(unknown.exit_code, 2, "{}", unknown.stdout);
        assert!(
            unknown.stderr.contains("unknown option --bogus"),
            "{}",
            unknown.stderr
        );
        assert!(!out.exists(), "destination not created");
        std::fs::remove_dir_all(&root).ok();
    }
}
