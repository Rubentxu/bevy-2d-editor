//! TASK-559 [LUMI-05] AC3 — replay over the correct document
//! localizes the first divergence; evidence from another world is
//! rejected typed, never verified.
//!
//! Two versioned "El despertar" documents (SDK route TASK-558 and
//! GUI route TASK-557 assisted repetition captured by
//! `frontend/tests/task559-lumi-cross.spec.ts`) each record a
//! replay through the shared document recorder
//! (`record_document_replay`, TASK-267). Each replay then:
//!
//! - verifies over its OWN document (service envelope + the
//!   `editor-playtest-cli` contract code path, exit 0);
//! - is rejected over the OTHER route's document with typed
//!   `world_mismatch` before any tick runs (service + CLI exit 2);
//! - when one recorded input is tampered, diverges at exactly
//!   that tick (`InspectionOutcome::Diverged` report).
//!
//! The recorder is inputs-only: it does not require a terminal
//! match outcome, so the GUI replay legitimately ends `playing`
//! (the GUI layout cannot win headlessly — see
//! `crates/editor-bevy/tests/task559_lumi_cross.rs`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::playtest::{
    document_world_fingerprint, verify_replay_document, verify_replay_document_text,
};
use editor_application::playtest_cli::execute;
use editor_bevy::adapter_impls::playtest_app::BevyDocumentPlayback;
use editor_model::SceneDocument;
use gameplay_runtime::{InspectionOutcome, Replay, TickInput};
use serde_json::{Value, json};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-task559-replay-{tag}-{}-{n}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn lumi_path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/lumi")
        .join(rel)
}

fn load_doc(rel: &str) -> SceneDocument {
    let path = lumi_path(rel);
    let text = std::fs::read_to_string(&path).expect("committed scene readable");
    serde_json::from_str(&text).expect("committed scene parses as a SceneDocument")
}

fn sdk_doc() -> SceneDocument {
    load_doc("sdk/project/scenes/el-despertar.scene.json")
}
fn gui_doc() -> SceneDocument {
    load_doc("gui/project/scenes/el-despertar.scene.json")
}

fn tokens_to_inputs(tokens: &str) -> Vec<TickInput> {
    tokens
        .split(',')
        .map(|t| match t {
            "R" => TickInput::RIGHT,
            "RJ" => TickInput {
                left: false,
                right: true,
                jump: true,
            },
            other => panic!("unexpected token {other}"),
        })
        .collect()
}

fn sdk_win_inputs() -> Vec<TickInput> {
    let mut v = tokens_to_inputs(&["R"].repeat(12).join(","));
    v.extend(tokens_to_inputs("RJ"));
    v.extend(tokens_to_inputs(&["R"].repeat(18).join(",")));
    v
}

fn gui_collect_inputs() -> Vec<TickInput> {
    tokens_to_inputs("R,R,RJ,R,RJ,R,RJ,R,RJ,R,R,R,RJ,R,RJ,R,R,R,R,R,R,R,R,R,R,R,R,R")
}

fn record(doc: &SceneDocument, inputs: &[TickInput]) -> Replay {
    editor_application::playtest::record_document_replay(doc, inputs, &BevyDocumentPlayback)
        .expect("document recording finishes")
}

fn run_cli(args: Vec<&str>) -> (i32, Value, String) {
    let result = execute(
        args.iter().map(|s| s.to_string()).collect(),
        &BevyDocumentPlayback,
    );
    let value: Value = if result.stdout.trim().is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&result.stdout).expect("CLI stdout is one JSON object")
    };
    (result.exit_code, value, result.stderr)
}

fn write_json(path: &Path, value: &Value) {
    std::fs::write(path, serde_json::to_string_pretty(value).unwrap()).expect("write json");
}

/// Persist replay JSONs under `target/task559-replays/` so the
/// compiled `editor-playtest-cli` binary itself can be run over
/// them afterwards (literal binary evidence complementing the
/// in-process contract runs). `target/` is build output, not a
/// versioned artifact.
fn persist_for_binary(tag: &str, replay: &Replay) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/task559-replays");
    std::fs::create_dir_all(&dir).expect("create replay persist dir");
    std::fs::write(dir.join(format!("{tag}.replay.json")), replay.to_json())
        .expect("persist replay json");
}

#[test]
fn sdk_replay_verifies_own_document_and_rejects_gui_world() {
    let tmp = TempDir::new("sdk-own");
    let doc = sdk_doc();
    let gui = gui_doc();
    let inputs = sdk_win_inputs();
    assert_eq!(inputs.len(), 31);
    let replay = record(&doc, &inputs);
    persist_for_binary("sdk-win", &replay);

    assert_eq!(replay.ticks.len(), 31);
    assert!(
        replay.header.world_fingerprint.starts_with("doc-world-v1:"),
        "document fingerprint: {}",
        replay.header.world_fingerprint
    );
    assert_eq!(
        replay.header.world_fingerprint,
        document_world_fingerprint(&doc)
    );
    assert_ne!(
        replay.header.world_fingerprint,
        document_world_fingerprint(&gui),
        "SDK and GUI documents must fingerprint as different worlds"
    );

    // Service envelope over its own document.
    let envelope = verify_replay_document_text(&replay.to_json(), &doc, 2, &BevyDocumentPlayback)
        .expect("own-document verify runs");
    assert_eq!(envelope["ok"], json!(true));
    assert_eq!(envelope["outcome"], json!("verified"), "{envelope}");
    assert_eq!(envelope["world"]["kind"], json!("document"));
    assert_eq!(envelope["ticks_verified"], json!(31));

    // CLI contract over the committed scene file: exit 0.
    let replay_path = tmp.path().join("sdk-win.replay.json");
    write_json(&replay_path, &serde_json::to_value(&replay).unwrap());
    let scene_path = lumi_path("sdk/project/scenes/el-despertar.scene.json");
    let (code, out, stderr) = run_cli(vec![
        "verify",
        "--replay",
        replay_path.to_str().unwrap(),
        "--document",
        scene_path.to_str().unwrap(),
    ]);
    assert_eq!(
        code, 0,
        "sdk replay verifies over sdk scene: {out} {stderr}"
    );
    assert_eq!(out["outcome"], json!("verified"));

    // The GUI document is another world: typed refusal, no verdict.
    let err = verify_replay_document(&replay, &gui, 2, &BevyDocumentPlayback)
        .expect_err("foreign GUI document must not verify the SDK replay");
    assert_eq!(err.code.as_str(), "world_mismatch", "{err}");

    let gui_scene_path = lumi_path("gui/project/scenes/el-despertar.scene.json");
    let (code, out, stderr) = run_cli(vec![
        "verify",
        "--replay",
        replay_path.to_str().unwrap(),
        "--document",
        gui_scene_path.to_str().unwrap(),
    ]);
    assert_eq!(code, 2, "sdk replay over gui scene refuses: {stderr}");
    assert!(stderr.contains("world_mismatch"), "typed code: {stderr}");
    assert_ne!(out["outcome"], json!("verified"));
}

#[test]
fn gui_replay_verifies_own_document_and_rejects_sdk_world() {
    let tmp = TempDir::new("gui-own");
    let doc = gui_doc();
    let sdk = sdk_doc();
    let inputs = gui_collect_inputs();
    assert_eq!(inputs.len(), 28);
    let replay = record(&doc, &inputs);
    persist_for_binary("gui-collect3", &replay);

    assert_eq!(replay.ticks.len(), 28);
    assert_eq!(
        replay.header.world_fingerprint,
        document_world_fingerprint(&doc)
    );
    assert_ne!(
        replay.header.world_fingerprint,
        document_world_fingerprint(&sdk)
    );

    let envelope = verify_replay_document_text(&replay.to_json(), &doc, 2, &BevyDocumentPlayback)
        .expect("own-document verify runs");
    assert_eq!(envelope["outcome"], json!("verified"), "{envelope}");
    assert_eq!(envelope["ticks_verified"], json!(28));

    let replay_path = tmp.path().join("gui-collect3.replay.json");
    write_json(&replay_path, &serde_json::to_value(&replay).unwrap());
    let scene_path = lumi_path("gui/project/scenes/el-despertar.scene.json");
    let (code, out, stderr) = run_cli(vec![
        "verify",
        "--replay",
        replay_path.to_str().unwrap(),
        "--document",
        scene_path.to_str().unwrap(),
    ]);
    assert_eq!(
        code, 0,
        "gui replay verifies over gui scene: {out} {stderr}"
    );
    assert_eq!(out["outcome"], json!("verified"));

    let err = verify_replay_document(&replay, &sdk, 2, &BevyDocumentPlayback)
        .expect_err("foreign SDK document must not verify the GUI replay");
    assert_eq!(err.code.as_str(), "world_mismatch", "{err}");

    let sdk_scene_path = lumi_path("sdk/project/scenes/el-despertar.scene.json");
    let (code, _out, stderr) = run_cli(vec![
        "verify",
        "--replay",
        replay_path.to_str().unwrap(),
        "--document",
        sdk_scene_path.to_str().unwrap(),
    ]);
    assert_eq!(code, 2, "gui replay over sdk scene refuses: {stderr}");
    assert!(stderr.contains("world_mismatch"), "typed code: {stderr}");
}

#[test]
fn tampered_input_diverges_at_first_affected_tick_on_correct_document() {
    let doc = sdk_doc();
    let mut replay = record(&doc, &sdk_win_inputs());
    // Tick 2 was recorded RIGHT (third token); flipping it must
    // localize the divergence at tick 2 over the correct document.
    assert_eq!(replay.ticks[2].input, TickInput::RIGHT);
    replay.ticks[2].input = TickInput::LEFT;

    let outcome = verify_replay_document(&replay, &doc, 2, &BevyDocumentPlayback)
        .expect("tampered verify still runs playback");
    match outcome {
        InspectionOutcome::Diverged(report) => {
            assert_eq!(report.tick, 2, "first divergent tick: {report:?}");
        }
        other => panic!("expected Diverged at tick 2, got {other:?}"),
    }

    let envelope = verify_replay_document_text(&replay.to_json(), &doc, 2, &BevyDocumentPlayback)
        .expect("tampered envelope runs");
    assert_eq!(envelope["outcome"], json!("diverged"), "{envelope}");
    assert_eq!(envelope["first_divergent_tick"], json!(2));
}
