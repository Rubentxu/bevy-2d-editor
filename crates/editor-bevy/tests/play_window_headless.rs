//! TASK-575 — `play-window --headless` reproduces `play-scene` on
//! historical scripts, and the windowed binary documents its
//! controls. The native window itself is NOT_RUN here (no display
//! in CI/sandbox): this test pins the startup route, identity line,
//! RESULT line and exit-code contract both binaries share, using
//! the same scene path argument for both so RESULT lines must be
//! identical byte for byte.

use std::path::PathBuf;
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn run(binary_env: &str, args: &[&str]) -> (i32, String) {
    let binary = match binary_env {
        "play-window" => env!("CARGO_BIN_EXE_play-window"),
        _ => env!("CARGO_BIN_EXE_play-scene"),
    };
    let output = Command::new(binary)
        .args(args)
        .output()
        .expect("binary launches");
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    (
        output.status.code().expect("exit code"),
        format!("{stdout}{stderr}"),
    )
}

fn result_line(output: &str) -> &str {
    output
        .lines()
        .find(|l| l.starts_with("RESULT "))
        .unwrap_or_else(|| panic!("no RESULT line in:\n{output}"))
}

fn check_scene_matches_play_scene(scene_rel: &str, script_rel: &str, expect_exit: i32) {
    let scene = repo_root().join(scene_rel).to_string_lossy().into_owned();
    let script = repo_root().join(script_rel).to_string_lossy().into_owned();
    let (pcode, pout) = run("play-scene", &["--scene", &scene, "--script", &script]);
    assert_eq!(pcode, expect_exit, "play-scene baseline: {pout}");
    let (wcode, wout) = run(
        "play-window",
        &["--scene", &scene, "--headless", "--script", &script],
    );
    assert_eq!(wcode, expect_exit, "play-window headless exit: {wout}");
    assert_eq!(
        result_line(&wout),
        result_line(&pout),
        "RESULT lines must match play-scene exactly"
    );
    // Identity: project/scene/profile printed before the run, with
    // no game name embedded in the binary (all values come from the
    // scene path and its sibling project.json/catalog).
    assert!(
        wout.contains("profile=legacy"),
        "identity line names the legacy profile: {wout}"
    );
    assert!(
        wout.contains(&format!("scene={scene}")),
        "identity line names the scene path: {wout}"
    );
    assert!(
        wout.contains("project="),
        "identity line names the project: {wout}"
    );
    assert!(
        wout.contains("scene_id="),
        "identity line names the scene id: {wout}"
    );
}

#[test]
fn headless_matches_play_scene_on_lumi_nivel1_and_foreign_scene() {
    check_scene_matches_play_scene(
        "examples/lumi/campana/scenes/nivel-1.scene.json",
        "examples/lumi/campana/scripts/nivel-1.win.txt",
        0,
    );
    check_scene_matches_play_scene(
        "examples/forest-adventure/scenes/level1.scene.json",
        "examples/forest-adventure/scripts/win.txt",
        0,
    );
    check_scene_matches_play_scene(
        "examples/forest-adventure/scenes/level1.scene.json",
        "examples/forest-adventure/scripts/lose-hazard.txt",
        1,
    );
}

#[test]
fn headless_still_playing_exit_code_matches_play_scene() {
    let scene = repo_root()
        .join("examples/lumi/campana/scenes/nivel-1.scene.json")
        .to_string_lossy()
        .into_owned();
    let (pcode, pout) = run("play-scene", &["--scene", &scene, "--inputs", "R,R"]);
    let (wcode, wout) = run(
        "play-window",
        &["--scene", &scene, "--headless", "--inputs", "R,R"],
    );
    assert_eq!(pcode, 2, "play-scene still-playing baseline: {pout}");
    assert_eq!(wcode, 2, "play-window still-playing exit: {wout}");
    assert_eq!(result_line(&wout), result_line(&pout));
}

#[test]
fn help_documents_real_keyboard_controls() {
    let (code, out) = run("play-window", &["--help"]);
    assert_eq!(code, 0, "help exit: {out}");
    for needle in [
        "A/D",
        "Space",
        "pause",
        "restart",
        "Esc or Q",
        "no stuck keys",
    ] {
        assert!(out.contains(needle), "help must mention `{needle}`: {out}");
    }
    // Usage errors keep the play-scene contract: exit 3.
    let (code, out) = run(
        "play-window",
        &[
            "--scene",
            "/nonexistent/scene.json",
            "--headless",
            "--inputs",
            "R",
        ],
    );
    assert_eq!(code, 3, "missing scene is a usage/IO error: {out}");
    let (code, _) = run("play-window", &["--bogus"]);
    assert_eq!(code, 3, "unknown argument is a usage error");
}
