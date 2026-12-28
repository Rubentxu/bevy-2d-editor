//! TASK-602 (L17-05 R22): typed Rust consumption of the
//! `editor-build-cli` envelope (TASK-587), porting the negative
//! cases `GameSdk` (frontend/src/sdk/game.ts) only handled
//! implicitly — blocked plan with exit 1 keeping its diagnostics,
//! empty/non-JSON response — plus the crossed-operation and
//! session-without-identifier cases the TASK-602 acceptance
//! criteria name explicitly. The Rust service is invoked
//! in-process (`game_build_cli::execute` + `game_operation::
//! parse_operation_result`); no npm surface is widened.
//!
//! Run: `CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-application --test game_build`

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use editor_application::adapters::filesystem::FilesystemProjectStore;
use editor_application::doctor::game_build_cli::{
    GameBuildExecResult, execute, translate_operation_result,
};
use editor_application::doctor::game_operation::{GameOperationError, parse_operation_result};
use editor_application::doctor::game_plan::{GamePlanRequest, TemplateRequest, build_game_plan};
use serde_json::{Value, json};

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_root(tag: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let root =
        std::env::temp_dir().join(format!("game-build-602-{tag}-{}-{n}", std::process::id()));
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

/// Real on-disk project (same shape as the TASK-587 unit tests):
/// `active_scene` selects the healthy (`main`) or blocked
/// (`ghost`) fixture.
fn write_real_project(root: &Path, name: &str, active_scene: &str) -> PathBuf {
    let project = root.join("project");
    std::fs::create_dir_all(project.join("scenes")).unwrap();
    std::fs::create_dir_all(project.join("resources")).unwrap();
    std::fs::write(
        project.join("project.json"),
        format!(
            "{{\"version\":\"0.1\",\"name\":\"{name}\",\"scenes\":[\"main\"],\"active_scene\":\"{active_scene}\"}}"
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

fn args(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|p| p.to_string()).collect()
}

/// AC#3 + AC#1: the eight TASK-587 operations keep their envelope
/// format when invoked from Rust in-process, and the typed
/// outcome's revision fields (plan revision A, build id B) reflect
/// `identity` while the legacy top-level fields stay untouched in
/// `payload`.
#[test]
fn game_build_all_eight_operations_keep_format_and_identity_revisions() {
    let root = temp_root("journey");
    let project = write_real_project(&root, "Test Game", "main");
    let template = fake_template_sleep(&root);
    let ops = root.join("ops");
    let pd = project.display().to_string();
    let tpl = template.display().to_string();
    let od = ops.display().to_string();
    let check_envelope =
        |outcome: &editor_application::doctor::game_operation::GameOperationOutcome,
         operation: &str| {
            assert_eq!(outcome.operation, operation);
            assert_eq!(outcome.payload["operation"], operation);
            assert_eq!(outcome.payload["phase"], outcome.phase);
            assert_eq!(outcome.payload["identity"], outcome.identity);
            assert_eq!(outcome.payload["next_action"], outcome.next_action);
            assert!(outcome.payload.get("progress").is_some(), "progress kept");
            assert!(outcome.payload.get("error").is_some(), "error slot kept");
        };

    // plan
    let plan_raw = execute(args(&["plan", "--project-dir", &pd, "--template", &tpl]));
    assert_eq!(plan_raw.exit_code, 0, "{}", plan_raw.stderr);
    let plan = parse_operation_result("plan", &plan_raw).expect("plan parses");
    check_envelope(&plan, "plan");
    assert_eq!(plan.phase, "planned");
    assert!(!plan.blocked);
    let revision_a = plan.revision.clone().expect("plan revision from identity");
    assert_eq!(revision_a.len(), 64);
    assert_eq!(plan.plan_fingerprint.as_deref(), Some(revision_a.as_str()));
    assert_eq!(plan.payload["fingerprint"], revision_a.as_str());
    assert_eq!(plan.payload["identity"]["revision"], revision_a.as_str());
    assert_eq!(plan.build_id, None);

    // build (expected-revision = A)
    let out = root.join("dist/game");
    let build_raw = execute(args(&[
        "build",
        "--project-dir",
        &pd,
        "--out",
        &out.display().to_string(),
        "--template",
        &tpl,
        "--expected-revision",
        &revision_a,
        "--ops-dir",
        &od,
    ]));
    assert_eq!(build_raw.exit_code, 0, "{}", build_raw.stderr);
    let built = parse_operation_result("build", &build_raw).expect("build parses");
    check_envelope(&built, "build");
    assert_eq!(built.phase, "built");
    assert_eq!(built.revision.as_deref(), Some(revision_a.as_str()));
    assert_eq!(built.payload["plan_fingerprint"], revision_a.as_str());
    let build_id_b = built.build_id.clone().expect("build id from identity");
    assert_eq!(build_id_b.len(), 64);
    assert_eq!(built.payload["build_info_sha256"], build_id_b.as_str());
    assert_eq!(built.payload["identity"]["build_id"], build_id_b.as_str());

    // play
    let play_raw = execute(args(&[
        "play",
        "--project-dir",
        &pd,
        "--build-dir",
        &out.display().to_string(),
        "--ops-dir",
        &od,
    ]));
    assert_eq!(play_raw.exit_code, 0, "{}", play_raw.stderr);
    let played = parse_operation_result("play", &play_raw).expect("play parses");
    check_envelope(&played, "play");
    assert_eq!(played.phase, "running");
    let operation_id = played
        .operation_id
        .clone()
        .expect("play session carries operation_id");
    assert_eq!(played.revision.as_deref(), Some(revision_a.as_str()));
    assert_eq!(played.build_id.as_deref(), Some(build_id_b.as_str()));
    let pid = played.identity["pid"].as_u64().expect("session pid");
    assert!(pid_alive(pid), "played pid {pid} must be alive");

    // status (same session)
    let status_raw = execute(args(&["status", "--project-dir", &pd, "--ops-dir", &od]));
    assert_eq!(status_raw.exit_code, 0, "{}", status_raw.stderr);
    let status = parse_operation_result("status", &status_raw).expect("status parses");
    check_envelope(&status, "status");
    assert_eq!(status.operation_id.as_deref(), Some(operation_id.as_str()));

    // stop (the real session ends; no orphan)
    let stop_raw = execute(args(&["stop", "--project-dir", &pd, "--ops-dir", &od]));
    assert_eq!(stop_raw.exit_code, 0, "{}", stop_raw.stderr);
    let stopped = parse_operation_result("stop", &stop_raw).expect("stop parses");
    check_envelope(&stopped, "stop");
    assert_eq!(stopped.phase, "stopped");
    assert_eq!(stopped.operation_id.as_deref(), Some(operation_id.as_str()));
    assert!(!pid_alive(pid), "stopped pid {pid} must be dead");

    // cancel (named operation, already stopped -> cancelled)
    let cancel_raw = execute(args(&[
        "cancel",
        "--project-dir",
        &pd,
        "--operation-id",
        &operation_id,
        "--ops-dir",
        &od,
    ]));
    assert_eq!(cancel_raw.exit_code, 0, "{}", cancel_raw.stderr);
    let cancelled = parse_operation_result("cancel", &cancel_raw).expect("cancel parses");
    check_envelope(&cancelled, "cancel");
    assert_eq!(cancelled.phase, "cancelled");
    assert_eq!(
        cancelled.operation_id.as_deref(),
        Some(operation_id.as_str())
    );

    // export (packed from the real built folder)
    let tar = root.join("pkg.tar.gz");
    let export_raw = execute(args(&[
        "export",
        "--build-dir",
        &out.display().to_string(),
        "--out",
        &tar.display().to_string(),
    ]));
    assert_eq!(export_raw.exit_code, 0, "{}", export_raw.stderr);
    let exported = parse_operation_result("export", &export_raw).expect("export parses");
    check_envelope(&exported, "export");
    assert_eq!(exported.phase, "exported");
    assert_eq!(exported.build_id.as_deref(), Some(build_id_b.as_str()));
    assert_eq!(exported.revision.as_deref(), Some(revision_a.as_str()));
    assert_eq!(exported.payload["build_id"], build_id_b.as_str());
    assert_eq!(exported.payload["plan_fingerprint"], revision_a.as_str());

    // verify (same A/B identities)
    let verify_raw = execute(args(&["verify", "--tar", &tar.display().to_string()]));
    assert_eq!(verify_raw.exit_code, 0, "{}", verify_raw.stderr);
    let verified = parse_operation_result("verify", &verify_raw).expect("verify parses");
    check_envelope(&verified, "verify");
    assert_eq!(verified.phase, "verified");
    assert_eq!(verified.build_id.as_deref(), Some(build_id_b.as_str()));
    assert_eq!(verified.revision.as_deref(), Some(revision_a.as_str()));

    std::fs::remove_dir_all(&root).ok();
}

/// AC#3 (blocked plan): exit 1 from Rust in-process keeps every
/// structured diagnostic, identical to the `build_game_plan`
/// service result on the same store (not only the CLI text).
#[test]
fn game_build_blocked_plan_exit1_preserves_diagnostics_in_process() {
    let root = temp_root("blocked");
    let project = write_real_project(&root, "Test Game", "ghost");
    let template = fake_template_sleep(&root);
    let pd = project.display().to_string();
    let tpl = template.display().to_string();

    let raw = execute(args(&["plan", "--project-dir", &pd, "--template", &tpl]));
    assert_eq!(raw.exit_code, 1, "blocked plan exits 1: {}", raw.stderr);
    assert!(
        raw.stderr.is_empty(),
        "diagnostics ride stdout, like the TS SDK reads them"
    );
    let outcome = parse_operation_result("plan", &raw)
        .expect("blocked plan is a typed outcome, not a bare failure");
    assert_eq!(outcome.exit_code, 1);
    assert_eq!(outcome.phase, "blocked");
    assert_eq!(outcome.next_action, "fix_plan");
    assert!(outcome.blocked);
    let revision = outcome.revision.clone().expect("blocked revision A");
    assert_eq!(outcome.payload["identity"]["revision"], revision.as_str());
    assert_eq!(outcome.payload["fingerprint"], revision.as_str());

    let diag = outcome
        .diagnostics
        .iter()
        .find(|d| d["code"] == "invalid_start_scene")
        .expect("invalid_start_scene diagnostic preserved");
    assert_eq!(diag["severity"], "error");
    assert_eq!(diag["blocking"], true);
    assert_eq!(diag["reference"], "ghost");
    assert_eq!(diag["origin_path"], "project.json");
    assert!(!diag["hint"].as_str().unwrap_or_default().is_empty());

    // Service parity: same store + same request -> same ordered
    // diagnostic codes and fingerprint, in-process.
    let store = FilesystemProjectStore::new(&project).expect("store");
    let request = GamePlanRequest {
        template: Some(TemplateRequest::HostPath(template.clone())),
        ..Default::default()
    };
    let service_plan = build_game_plan(&store, &request).expect("service plan");
    assert!(service_plan.is_blocked());
    assert_eq!(service_plan.fingerprint, revision);
    let service_codes: Vec<String> = service_plan
        .diagnostics
        .iter()
        .map(|d| d.code.clone())
        .collect();
    let outcome_codes: Vec<String> = outcome
        .diagnostics
        .iter()
        .map(|d| d["code"].as_str().expect("diagnostic code").to_string())
        .collect();
    assert_eq!(outcome_codes, service_codes);
    std::fs::remove_dir_all(&root).ok();
}

/// TASK-605: `translate_operation_result` is the single
/// per-operation translation CLI/MCP/Code Mode share: a blocked
/// plan is an `Ok` payload byte-identical to the CLI stdout
/// envelope (same causes, same identity), while an
/// infrastructure failure (missing project dir) stays an `Err`
/// failure envelope — never disguised as a blocked plan.
#[test]
fn game_build_translate_centralizes_blocked_plan_and_infra_failure() {
    let root = temp_root("translate605");
    let project = write_real_project(&root, "Test Game", "ghost");
    let template = fake_template_sleep(&root);
    let pd = project.display().to_string();
    let tpl = template.display().to_string();

    let raw = execute(args(&["plan", "--project-dir", &pd, "--template", &tpl]));
    assert_eq!(raw.exit_code, 1, "blocked plan exits 1: {}", raw.stderr);
    let payload = translate_operation_result("plan", &raw)
        .expect("blocked plan translates to a successful outcome");
    let cli_value: Value = serde_json::from_str(raw.stdout.trim()).expect("CLI stdout json");
    assert_eq!(
        payload, cli_value,
        "translation must not alter the envelope"
    );
    assert_eq!(payload["phase"], "blocked");
    assert_eq!(payload["blocked"], true);
    assert_eq!(payload["next_action"], "fix_plan");
    let revision = payload["identity"]["revision"]
        .as_str()
        .expect("revision A");
    assert_eq!(payload["fingerprint"], revision);
    let codes: Vec<&str> = payload["plan"]["diagnostics"]
        .as_array()
        .expect("diagnostics array")
        .iter()
        .filter_map(|d| d["code"].as_str())
        .collect();
    assert!(
        codes.contains(&"invalid_start_scene"),
        "blocked causes preserved: {codes:?}"
    );

    // Infrastructure failure: missing project directory.
    let missing = root.join("no-such-project");
    let raw = execute(args(&[
        "plan",
        "--project-dir",
        &missing.display().to_string(),
        "--template",
        &tpl,
    ]));
    assert_eq!(raw.exit_code, 2, "{}", raw.stdout);
    let failure = translate_operation_result("plan", &raw)
        .expect_err("infra failure must stay an error, not a blocked outcome");
    assert_eq!(failure["ok"], false);
    assert_eq!(failure["operation"], "plan");
    assert_eq!(failure["phase"], "failed");
    assert_eq!(failure["error"]["code"], "invalid_input");
    assert_ne!(failure["phase"], "blocked");
    std::fs::remove_dir_all(&root).ok();
}

/// AC#2: an empty response is a typed error (TS `transport`
/// case), never a panic or an ambiguous raw string.
#[test]
fn game_build_empty_response_is_typed_error() {
    for stdout in ["", "  \n"] {
        let raw = GameBuildExecResult {
            exit_code: 0,
            stdout: stdout.to_string(),
            stderr: String::new(),
        };
        let err =
            parse_operation_result("plan", &raw).expect_err("empty response must fail typedly");
        assert!(
            matches!(err, GameOperationError::EmptyResponse { ref operation, exit_code: 0 } if operation == "plan"),
            "got {err:?}"
        );
    }
}

/// AC#2: a crossed operation (the envelope answers a different
/// operation than the one invoked) is a typed error naming both.
#[test]
fn game_build_crossed_operation_is_typed_error() {
    let raw = GameBuildExecResult {
        exit_code: 0,
        stdout: format!(
            "{}\n",
            json!({
                "ok": true, "command": "build", "operation": "build",
                "phase": "built", "identity": {"revision": "a".repeat(64)},
                "error": null, "next_action": "play", "progress": {}
            })
        ),
        stderr: String::new(),
    };
    let err =
        parse_operation_result("plan", &raw).expect_err("crossed operation must fail typedly");
    assert!(
        matches!(err, GameOperationError::CrossedOperation { ref expected, ref actual } if expected == "plan" && actual == "build"),
        "got {err:?}"
    );
}

/// AC#2: a session phase without `identity.operation_id` is a
/// typed error — an agent cannot tell a real session from a
/// stale claim without the identifier.
#[test]
fn game_build_session_without_identifier_is_typed_error() {
    let raw = GameBuildExecResult {
        exit_code: 0,
        stdout: format!(
            "{}\n",
            json!({
                "ok": true, "command": "status", "operation": "status",
                "phase": "running",
                "identity": {"revision": "a".repeat(64), "pid": 4242},
                "error": null, "next_action": "stop", "progress": {}
            })
        ),
        stderr: String::new(),
    };
    let err =
        parse_operation_result("status", &raw).expect_err("session without id must fail typedly");
    assert!(
        matches!(err, GameOperationError::MissingSessionId { ref operation, ref phase } if operation == "status" && phase == "running"),
        "got {err:?}"
    );
}

/// Non-JSON stdout on exit 0 (TS port): typed malformed error.
#[test]
fn game_build_malformed_response_is_typed_error() {
    let raw = GameBuildExecResult {
        exit_code: 0,
        stdout: "not json\n".to_string(),
        stderr: String::new(),
    };
    let err =
        parse_operation_result("verify", &raw).expect_err("non-JSON response must fail typedly");
    assert!(
        matches!(err, GameOperationError::MalformedResponse { ref operation, .. } if operation == "verify"),
        "got {err:?}"
    );
}

/// A failed operation keeps its stable code, phase, next action
/// and identity (revision A) in the typed error: `replan` is
/// distinguishable from a blocked plan or a real session.
#[test]
fn game_build_failed_operation_preserves_code_and_identity() {
    let root = temp_root("conflict");
    let project = write_real_project(&root, "Test Game", "main");
    let template = fake_template_sleep(&root);
    let raw = execute(args(&[
        "plan",
        "--project-dir",
        &project.display().to_string(),
        "--template",
        &template.display().to_string(),
        "--expected-revision",
        &"0".repeat(64),
    ]));
    assert_eq!(raw.exit_code, 1);
    let err = parse_operation_result("plan", &raw)
        .expect_err("revision conflict must be a typed failure");
    match &err {
        GameOperationError::OperationFailed {
            operation,
            phase,
            code,
            next_action,
            identity,
            payload,
            ..
        } => {
            assert_eq!(operation, "plan");
            assert_eq!(phase, "conflict");
            assert_eq!(code, "revision_conflict");
            assert_eq!(next_action, "replan");
            assert_eq!(identity["revision"].as_str().unwrap().len(), 64);
            assert_eq!(payload["operation"], "plan");
        }
        other => panic!("expected OperationFailed, got {other:?}"),
    }
    std::fs::remove_dir_all(&root).ok();
}

/// TASK-649 AC1 (CLI/GUI entry): a counting template records
/// exactly one `--help` for a valid build through
/// `execute` → `build_game`, and the probed template ships as
/// the folder's `player`, reused byte-identical.
#[test]
fn game_build_valid_build_probes_template_once_via_cli_entry() {
    let root = temp_root("probe-once-cli");
    let project = write_real_project(&root, "Test Game", "main");
    let count = root.join("help-count");
    let template = root.join("play-window");
    std::fs::write(
        &template,
        format!(
            "#!/bin/sh\necho help >> \"{}\"\nif [ \"$1\" = \"--help\" ]; then echo \"play-window counting\"; exit 0; fi\necho \"fake player $@\"\n",
            count.display()
        ),
    )
    .unwrap();
    set_exec(&template);
    let template_bytes = std::fs::read(&template).unwrap();
    let out = root.join("dist/game");

    let raw = execute(args(&[
        "build",
        "--project-dir",
        &project.display().to_string(),
        "--out",
        &out.display().to_string(),
        "--template",
        &template.display().to_string(),
    ]));
    assert_eq!(raw.exit_code, 0, "{}", raw.stdout);
    assert_eq!(
        std::fs::read_to_string(&count).unwrap().lines().count(),
        1,
        "exactly one --help per valid build"
    );
    assert_eq!(
        std::fs::read(out.join("player")).unwrap(),
        template_bytes,
        "player reused as-is, never recompiled"
    );
    std::fs::remove_dir_all(&root).ok();
}

/// TASK-649 AC2: an incompatible template yields the same typed
/// diagnostic (`incompatible_template` code + message) through
/// the in-process CLI/GUI entry as through the direct probe —
/// the single probe `scripts/build-game.sh` delegates to — and
/// builds no folder (no partial package).
#[test]
fn game_build_incompatible_template_diagnostic_is_entry_independent() {
    let root = temp_root("incompatible649");
    let project = write_real_project(&root, "Test Game", "main");
    let impostor = root.join("play-window");
    std::fs::write(
        &impostor,
        "#!/bin/sh\nif [ \"$1\" = \"--help\" ]; then echo \"something else entirely\"; exit 0; fi\necho \"fake player $@\"\n",
    )
    .unwrap();
    set_exec(&impostor);

    let direct = editor_application::doctor::game_build::probe_template(&impostor)
        .expect_err("impostor probe must fail");
    assert_eq!(direct.code(), "incompatible_template");

    let out = root.join("dist/game");
    let raw = execute(args(&[
        "build",
        "--project-dir",
        &project.display().to_string(),
        "--out",
        &out.display().to_string(),
        "--template",
        &impostor.display().to_string(),
    ]));
    assert_eq!(raw.exit_code, 2, "{}", raw.stderr);
    // Failure envelopes ride stderr (build_err); stdout stays empty.
    let payload: Value = serde_json::from_str(raw.stderr.trim()).expect("error envelope json");
    assert_eq!(payload["error"]["code"], direct.code());
    assert_eq!(payload["error"]["message"], direct.to_string());
    assert!(!out.exists(), "incompatible template builds no folder");
    std::fs::remove_dir_all(&root).ok();
}
