//! `game_plan_cli` — the `editor-game-plan-cli` command dispatch
//! as a library function (TASK-577, doctor_cli pattern).
//!
//! Native-only batch surface over [`crate::doctor::game_plan`]:
//!
//! - `plan --project-dir <dir> [--profile <name>] [--target <t>]`
//!   `[--template <host-path>] [--start-scene <id-or-path>]`:
//!   resolves a dry-run distribution plan from the project
//!   snapshot and prints it as one JSON object on stdout.
//!   Exit 0 when no blocking diagnostic exists, 1 when at least
//!   one blocking error is present (the plan is still printed).
//!   The success payload carries the same TASK-587 envelope as
//!   `editor-build-cli plan` (`operation`/`phase`/`identity`/
//!   `next_action`/`progress`, TASK-605), additive over the
//!   legacy `fingerprint`/`blocked`/`summary`/`plan` fields.
//!
//! Dry run: the project directory must already exist (it is
//! never created), the store is only listed/read, no output
//! file or directory is created and no window is started.
//! Usage/store failures exit 2 with `{ok:false,error}` on
//! stderr, mirroring `editor-doctor-cli`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use editor_model::error_code::ErrorCode;
use serde_json::json;

use crate::adapters::filesystem::FilesystemProjectStore;
use crate::doctor::game_build_cli::{progress_json, with_envelope};
use crate::doctor::game_plan::{GamePlanRequest, TemplateRequest, build_game_plan};

/// Outcome of one `game_plan_cli::execute` call.
pub struct GamePlanExecResult {
    /// Process exit code.
    pub exit_code: i32,
    /// Stdout text (success JSON).
    pub stdout: String,
    /// Stderr text (error JSON).
    pub stderr: String,
}

fn err(code: i32, message: String) -> GamePlanExecResult {
    GamePlanExecResult {
        exit_code: code,
        stdout: String::new(),
        stderr: format!(
            "{}\n",
            json!({"ok": false, "error": {"code": ErrorCode::InvalidInput, "message": message}})
        ),
    }
}

fn parse_opts(args: &[String]) -> Result<(String, HashMap<String, String>), String> {
    let Some(command) = args.first() else {
        return Err(
            "usage: editor-game-plan-cli plan --project-dir <dir> [--profile <name>] [--target <t>] [--template <host-path>] [--start-scene <id-or-path>]"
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

/// Execute one `editor-game-plan-cli` invocation in-process.
/// `args` excludes the program name.
pub fn execute(args: Vec<String>) -> GamePlanExecResult {
    let (command, opts) = match parse_opts(&args) {
        Ok(parsed) => parsed,
        Err(message) => return err(2, message),
    };
    match command.as_str() {
        "plan" => run_plan(&opts),
        other => err(
            2,
            format!("unknown game-plan subcommand '{other}' (valid: plan)"),
        ),
    }
}

fn run_plan(opts: &HashMap<String, String>) -> GamePlanExecResult {
    let Some(project_dir) = opts.get("project-dir") else {
        return err(2, "missing required --project-dir <dir>".to_string());
    };
    for flag in opts.keys() {
        if !matches!(
            flag.as_str(),
            "project-dir" | "profile" | "target" | "template" | "start-scene"
        ) {
            return err(2, format!("unknown option --{flag}"));
        }
    }
    let root = Path::new(project_dir);
    // Dry-run guard: `FilesystemProjectStore::new` creates the
    // root tree, so refuse a missing directory up front instead
    // of creating output the caller never asked for.
    if !root.is_dir() {
        return err(
            2,
            format!(
                "project directory {} does not exist (plan is a dry run and creates nothing)",
                root.display()
            ),
        );
    }
    let request = GamePlanRequest {
        profile: opts.get("profile").cloned(),
        target: opts.get("target").cloned(),
        template: opts
            .get("template")
            .map(|path| TemplateRequest::HostPath(PathBuf::from(path))),
        start_scene: opts.get("start-scene").cloned(),
    };
    let store = match FilesystemProjectStore::new(root) {
        Ok(store) => Arc::new(store),
        Err(error) => return err(2, format!("cannot open project store: {error}")),
    };
    match build_game_plan(store.as_ref(), &request) {
        Ok(plan) => {
            let blocked = plan.is_blocked();
            let code = if blocked { 1 } else { 0 };
            // TASK-605: same TASK-587 envelope `editor-build-cli
            // plan` emits (shared helpers in `game_build_cli`),
            // additive over the legacy fields below: a blocked
            // plan keeps its diagnostics and fingerprint identity
            // identical on every CLI surface.
            let payload = with_envelope(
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
                json!({"project_dir": project_dir.clone(), "revision": plan.fingerprint.clone(),
                       "fingerprint": plan.fingerprint.clone()}),
                if blocked { "fix_plan" } else { "build" },
                progress_json(Some(100), None, None),
            );
            GamePlanExecResult {
                exit_code: code,
                stdout: format!("{payload}\n"),
                stderr: String::new(),
            }
        }
        Err(error) => err(2, error.to_string()),
    }
}
