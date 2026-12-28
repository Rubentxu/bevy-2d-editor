//! TASK-718 focal goldens: one plan serializer and one flag
//! parser behind the affine CLIs, exact output preserved.
//!
//! - The same project resolved through `editor-game-plan-cli
//!   plan` and `editor-build-cli plan` emits byte-identical
//!   stdout (success and blocked), while both commands keep
//!   existing as separate surfaces (Build is not merged into
//!   Plan).
//! - The shared `--flag value` parser keeps its exact usage
//!   diagnostics (empty argv, unexpected positional, missing
//!   value) on `doctor_cli`, `game_plan_cli` and
//!   `playtest_cli`; `game_plan_cli` additionally keeps its
//!   own unknown-option policy.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::doctor::game_build_cli::execute as build_execute;
use editor_application::doctor::game_plan_cli::execute as plan_execute;
use editor_application::doctor_cli::execute as doctor_execute;
use editor_application::playtest::{DocumentPlayback, PlaytestError};
use editor_application::playtest_cli::execute as playtest_execute;
use editor_model::document::SceneDocument;
use gameplay_runtime::{InspectionOutcome, Replay, TickInput};
use serde_json::{json, Value};

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_project(tag: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let root = std::env::temp_dir().join(format!(
        "bevy2d-task718-{tag}-{}-{n}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(root.join("scenes")).unwrap();
    std::fs::create_dir_all(root.join("resources")).unwrap();
    std::fs::write(root.join("resources/tpl.bin"), b"template").unwrap();
    std::fs::write(
        root.join("scenes/main.scene.json"),
        br#"{"version":"0.1","scene_id":"main","name":"main","entities":[]}"#,
    )
    .unwrap();
    root
}

fn argv(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|p| p.to_string()).collect()
}

fn plan_args(root: &Path) -> Vec<String> {
    vec![
        "plan".to_string(),
        "--project-dir".to_string(),
        root.to_string_lossy().into_owned(),
        "--template".to_string(),
        root.join("resources/tpl.bin")
            .to_string_lossy()
            .into_owned(),
    ]
}

/// Success golden: both plan surfaces emit the identical
/// planned envelope for the same project.
#[test]
fn plan_success_envelope_identical_on_both_surfaces() {
    let root = temp_project("ok");
    let args = plan_args(&root);

    let standalone = plan_execute(args.clone());
    let build = build_execute(args);

    assert_eq!(standalone.exit_code, 0, "{}", standalone.stderr);
    assert_eq!(build.exit_code, standalone.exit_code, "{}", build.stderr);
    assert_eq!(build.stdout, standalone.stdout, "plan stdout diverged");

    let value: Value = serde_json::from_str(&standalone.stdout).expect("plan json");
    assert_eq!(value["ok"], json!(true));
    assert_eq!(value["command"], json!("plan"));
    assert_eq!(value["blocked"], json!(false));
    assert_eq!(value["operation"], json!("plan"));
    assert_eq!(value["phase"], json!("planned"));
    assert_eq!(value["next_action"], json!("build"));
    assert_eq!(value["error"], Value::Null);
    assert_eq!(value["progress"]["percent"], json!(100));
    assert_eq!(
        value["identity"],
        json!({
            "project_dir": root.to_string_lossy(),
            "revision": value["fingerprint"],
            "fingerprint": value["fingerprint"],
        })
    );
    std::fs::remove_dir_all(&root).ok();
}

/// Blocked golden: an invalid active scene blocks the plan on
/// both surfaces with the identical blocked envelope (exit 1,
/// plan still printed, `fix_plan` next action).
#[test]
fn plan_blocked_envelope_identical_on_both_surfaces() {
    let root = temp_project("blocked");
    std::fs::write(
        root.join("project.json"),
        br#"{"version":"0.1","name":"Test","scenes":["main"],"active_scene":"ghost"}"#,
    )
    .unwrap();
    let args = plan_args(&root);

    let standalone = plan_execute(args.clone());
    let build = build_execute(args);

    assert_eq!(standalone.exit_code, 1, "{}", standalone.stdout);
    assert_eq!(build.exit_code, standalone.exit_code, "{}", build.stderr);
    assert_eq!(
        build.stdout, standalone.stdout,
        "blocked plan stdout diverged"
    );

    let value: Value = serde_json::from_str(&standalone.stdout).expect("plan json");
    assert_eq!(value["blocked"], json!(true));
    assert_eq!(value["phase"], json!("blocked"));
    assert_eq!(value["next_action"], json!("fix_plan"));
    assert_eq!(
        value["identity"]["revision"], value["fingerprint"],
        "blocked plan keeps its fingerprint identity"
    );
    std::fs::remove_dir_all(&root).ok();
}

fn err_message(exit_code: i32, stdout: &str, stderr: &str, expected_exit: i32) -> String {
    assert_eq!(exit_code, expected_exit, "stdout: {stdout}");
    assert!(stdout.is_empty(), "usage errors print nothing on stdout");
    let value: Value = serde_json::from_str(stderr).expect("error json on stderr");
    assert_eq!(value["ok"], json!(false));
    value["error"]["message"]
        .as_str()
        .expect("error message")
        .to_string()
}

/// Parser goldens shared by the three affine CLIs: empty argv
/// reports each CLI's own usage verbatim; an unexpected
/// positional and a missing flag value keep the exact shared
/// diagnostics (exit 2).
#[test]
fn shared_flag_parser_goldens() {
    let plan_usage = "usage: editor-game-plan-cli plan --project-dir <dir> [--profile <name>] [--target <t>] [--template <host-path>] [--start-scene <id-or-path>]";
    let r = plan_execute(vec![]);
    assert_eq!(
        err_message(r.exit_code, &r.stdout, &r.stderr, 2),
        plan_usage
    );
    let r = plan_execute(argv(&["plan", "extra"]));
    assert_eq!(
        err_message(r.exit_code, &r.stdout, &r.stderr, 2),
        "unexpected argument 'extra' (expected --flag value)"
    );
    let r = plan_execute(argv(&["plan", "--project-dir"]));
    assert_eq!(
        err_message(r.exit_code, &r.stdout, &r.stderr, 2),
        "missing value for --project-dir"
    );
    // `game_plan_cli` keeps its own unknown-option policy.
    let r = plan_execute(argv(&["plan", "--project-dir", "/tmp", "--bogus", "x"]));
    assert_eq!(
        err_message(r.exit_code, &r.stdout, &r.stderr, 2),
        "unknown option --bogus"
    );

    let doctor_usage =
        "usage: editor-doctor-cli <check|correct|impact> --document <scene.json> [...]";
    let r = doctor_execute(vec![]);
    assert_eq!(
        err_message(r.exit_code, &r.stdout, &r.stderr, 2),
        doctor_usage
    );
    let r = doctor_execute(argv(&["check", "extra"]));
    assert_eq!(
        err_message(r.exit_code, &r.stdout, &r.stderr, 2),
        "unexpected argument 'extra' (expected --flag value)"
    );
    let r = doctor_execute(argv(&["check", "--document"]));
    assert_eq!(
        err_message(r.exit_code, &r.stdout, &r.stderr, 2),
        "missing value for --document"
    );

    struct NoPlayback;
    impl DocumentPlayback for NoPlayback {
        fn record_document(
            &self,
            _doc: &SceneDocument,
            _inputs: &[TickInput],
        ) -> Result<Replay, PlaytestError> {
            Err(PlaytestError::invalid_input("stub playback"))
        }
        fn inspect_document(
            &self,
            _replay: &Replay,
            _doc: &SceneDocument,
            _window_radius: u64,
        ) -> Result<InspectionOutcome, PlaytestError> {
            Err(PlaytestError::invalid_input("stub playback"))
        }
    }
    let playback = NoPlayback;
    let playtest_usage = "usage: editor-playtest-cli <verify|inspect|render-window|propose-correction> --replay <replay.json> [--document <scene.json>] [...]";
    let r = playtest_execute(vec![], &playback);
    assert_eq!(
        err_message(r.exit_code, &r.stdout, &r.stderr, 2),
        playtest_usage
    );
    let r = playtest_execute(argv(&["verify", "extra"]), &playback);
    assert_eq!(
        err_message(r.exit_code, &r.stdout, &r.stderr, 2),
        "unexpected argument 'extra' (expected --flag value)"
    );
    let r = playtest_execute(argv(&["verify", "--replay"]), &playback);
    assert_eq!(
        err_message(r.exit_code, &r.stdout, &r.stderr, 2),
        "missing value for --replay"
    );
}
