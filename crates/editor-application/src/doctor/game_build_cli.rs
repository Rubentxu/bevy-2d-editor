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
//! Exit codes: `0` build OK (or OK + game win when `--run`);
//! `1` build refused by plan state (`blocked_plan`,
//! `stale_revision`, `no_start_scene` — previous build preserved);
//! `2` usage, missing/incompatible template, path collision,
//! forbidden inclusion or IO/store failure (all named in the
//! JSON error on stderr). The project directory must already
//! exist; opening the store never creates it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use editor_model::error_code::ErrorCode;
use serde_json::json;

use crate::adapters::filesystem::FilesystemProjectStore;
use crate::doctor::game_build::{GameBuildError, GameBuildRequest, build_game};

/// Outcome of one `game_build_cli::execute` call.
pub struct GameBuildExecResult {
    /// Process exit code.
    pub exit_code: i32,
    /// Stdout text (success JSON; with `--run`, the game's own
    /// output precedes it on the inherited terminal).
    pub stdout: String,
    /// Stderr text (error JSON).
    pub stderr: String,
}

const USAGE: &str = "usage: editor-build-cli build --project-dir <dir> --out <dir> [--template <host-path>] [--profile <name>] [--target <t>] [--start-scene <id-or-path>] [--expected-template-digest <sha256>] [--run]";

fn err(code: i32, error_code: ErrorCode, message: String) -> GameBuildExecResult {
    GameBuildExecResult {
        exit_code: code,
        stdout: String::new(),
        stderr: format!(
            "{}\n",
            json!({"ok": false, "error": {"code": error_code, "message": message}})
        ),
    }
}

fn usage_err(message: String) -> GameBuildExecResult {
    err(2, ErrorCode::InvalidInput, message)
}

fn build_err(error: GameBuildError) -> GameBuildExecResult {
    let exit_code = match &error {
        GameBuildError::BlockedPlan { .. }
        | GameBuildError::StaleRevision { .. }
        | GameBuildError::NoStartScene => 1,
        _ => 2,
    };
    let mut payload = json!({
        "ok": false,
        "command": "build",
        "error": {"code": error.code(), "message": error.to_string()},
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

/// Execute one `editor-build-cli` invocation in-process. `args`
/// excludes the program name.
pub fn execute(args: Vec<String>) -> GameBuildExecResult {
    let Some(command) = args.first() else {
        return usage_err(USAGE.to_string());
    };
    if command != "build" {
        return usage_err(format!(
            "unknown game-build subcommand '{command}' (valid: build)\n{USAGE}"
        ));
    }
    let mut opts: HashMap<String, String> = HashMap::new();
    let mut run = false;
    let mut i = 1;
    while i < args.len() {
        let flag = &args[i];
        if flag == "--run" {
            run = true;
            i += 1;
            continue;
        }
        if !flag.starts_with("--") {
            return usage_err(format!(
                "unexpected argument '{flag}' (expected --flag value)\n{USAGE}"
            ));
        }
        let Some(value) = args.get(i + 1) else {
            return usage_err(format!("missing value for {flag}\n{USAGE}"));
        };
        opts.insert(flag.trim_start_matches("--").to_string(), value.clone());
        i += 2;
    }
    for flag in opts.keys() {
        if !matches!(
            flag.as_str(),
            "project-dir"
                | "out"
                | "template"
                | "profile"
                | "target"
                | "start-scene"
                | "expected-template-digest"
        ) {
            return usage_err(format!("unknown option --{flag}\n{USAGE}"));
        }
    }
    let (Some(project_dir), Some(out)) = (opts.get("project-dir"), opts.get("out")) else {
        return usage_err(format!(
            "missing required --project-dir <dir> and --out <dir>\n{USAGE}"
        ));
    };
    let root = Path::new(project_dir);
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
    let request = GameBuildRequest {
        project_root,
        out_dir: PathBuf::from(out),
        template: opts.get("template").map(PathBuf::from),
        profile: opts.get("profile").cloned(),
        target: opts.get("target").cloned(),
        start_scene: opts.get("start-scene").cloned(),
        expected_template_digest: opts.get("expected-template-digest").cloned(),
    };
    let report = match build_game(store.as_ref(), &request) {
        Ok(report) => report,
        Err(error) => return build_err(error),
    };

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
    GameBuildExecResult {
        exit_code,
        stdout: format!(
            "{}\n",
            json!({
                "ok": true,
                "command": "build",
                "out_dir": report.out_dir,
                "executable": report.executable,
                "start_scene": report.start_scene_path,
                "plan_fingerprint": report.plan_fingerprint,
                "profile": report.profile,
                "target": report.target,
                "project_name": report.project_name,
                "template": report.template,
                "files": report.files,
                "total_bytes": report.total_bytes,
                "build_info_sha256": report.build_info_sha256,
                "ran": run,
                "run_exit_code": run_exit_code,
            })
        ),
        stderr: String::new(),
    }
}
