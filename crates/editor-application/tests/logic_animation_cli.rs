//! TASK-193: integration tests against the real `editor-scene-cli`
//! binary for logic graph and animation authoring. No browser: the
//! CLI is the contract surface the TS SDK consumes. Covered: real
//! node types/ports from the runtime catalog, model validation
//! (port types, cycles), model-generated inverse undo restoring the
//! stored bytes exactly (revision equality), entity binding,
//! animation clips/markers/Sprite2D assignment, discriminated error
//! equivalents (not_found / already_exists / invalid_input with
//! their exit codes), and persistence by reopening.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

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
            "bevy2d-logic-anim-{tag}-{}-{n}-{nanos}",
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

fn binary() -> PathBuf {
    if let Some(p) = option_env!("CARGO_BIN_EXE_editor-scene-cli") {
        return PathBuf::from(p);
    }
    let exe = std::env::current_exe().expect("test exe path");
    let candidate = exe
        .parent()
        .and_then(|deps| deps.parent())
        .map(|profile| profile.join("editor-scene-cli"))
        .expect("binary sibling of the test target dir");
    assert!(candidate.exists(), "scene CLI binary at {}", candidate.display());
    candidate
}

fn run(args: &[&str]) -> Output {
    Command::new(binary()).args(args).output().expect("spawn cli")
}

fn ok(args: &[&str]) -> Value {
    let out = run(args);
    assert_eq!(
        out.status.code(),
        Some(0),
        "expected success for {args:?}, stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("stdout is JSON")
}

fn err(args: &[&str]) -> (i32, Value) {
    let out = run(args);
    let code = out.status.code().expect("exit code");
    assert_ne!(code, 0, "expected failure for {args:?}");
    assert!(out.stdout.is_empty(), "failure writes nothing to stdout");
    let envelope: Value = serde_json::from_slice(&out.stderr).expect("stderr is JSON");
    assert_eq!(envelope["ok"], json!(false));
    (code, envelope)
}

const SCENE: &str = "scenes/main.scene.json";
const GRAPH: &str = "logic/jump";

fn pd(dir: &Path) -> String {
    dir.to_str().unwrap().to_string()
}

fn setup_scene(dir: &Path) -> String {
    ok(&[
        "create",
        "--project-dir",
        &pd(dir),
        "--path",
        SCENE,
        "--scene-id",
        "main",
        "--name",
        "Main",
    ]);
    ok(&[
        "entity-create",
        "--project-dir",
        &pd(dir),
        "--path",
        SCENE,
        "--id",
        "hero",
        "--name",
        "Hero",
        "--components",
        r#"[{"type_id":"editor.Transform2D","values":{}},{"type_id":"editor.Sprite2D","values":{"asset":"hero.png"}}]"#,
    ]);
    ok(&[
        "entity-create",
        "--project-dir",
        &pd(dir),
        "--path",
        SCENE,
        "--id",
        "cape",
        "--name",
        "Cape",
    ]);
    SCENE.to_string()
}

#[test]
fn graph_lifecycle_inverses_restore_bytes_and_errors() {
    let dir = TempDir::new("graph");
    let p = pd(dir.path());
    setup_scene(dir.path());

    let created = ok(&["logic-create", "--project-dir", &p, "--logical-path", GRAPH]);
    assert_eq!(created["command"], json!("logic-create"));
    assert_eq!(created["version"], json!(1));
    assert_eq!(created["node_count"], json!(0));
    let _empty_revision = created["revision"].as_str().unwrap().to_string();
    assert!(dir
        .path()
        .join("logic_graphs/logic/jump.logic.json")
        .exists());

    let (code, env) = err(&["logic-create", "--project-dir", &p, "--logical-path", GRAPH]);
    assert_eq!(code, 4);
    assert_eq!(env["error"]["code"], json!("already_exists"));

    // Node-type catalog advertises real runtime types/ports.
    let types = ok(&["logic-node-types", "--project-dir", &p]);
    let key = types["node_types"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["node_type_id"] == "sensor.key_pressed")
        .expect("sensor.key_pressed catalogued");
    assert_eq!(key["role"], json!("sensor"));
    assert_eq!(key["outputs"][0]["port_id"], json!("pressed"));

    // Unknown node type -> invalid_input, writes nothing.
    let (code, env) = err(&[
        "logic-add-node",
        "--project-dir",
        &p,
        "--logical-path",
        GRAPH,
        "--node-id",
        "bogus",
        "--node-type-id",
        "sensor.nope",
    ]);
    assert_eq!(code, 5);
    assert_eq!(env["error"]["code"], json!("invalid_input"));

    // Add the real chain: key_pressed -> apply_impulse, plus marker -> set_animation.
    let mut inverses: Vec<Value> = Vec::new();
    for (node_id, node_type, fields) in [
        ("key", "sensor.key_pressed", r#"{"key":"Space"}"#),
        ("impulse", "actuator.apply_impulse", r#"{"direction":"up","force":3}"#),
        ("marker", "sensor.animation_marker", r#"{"marker":"step"}"#),
        ("setanim", "actuator.set_animation", r#"{"clip":"walk"}"#),
    ] {
        let out = ok(&[
            "logic-add-node",
            "--project-dir",
            &p,
            "--logical-path",
            GRAPH,
            "--node-id",
            node_id,
            "--node-type-id",
            node_type,
            "--field-values",
            fields,
        ]);
        assert_eq!(out["node"]["node_id"], json!(node_id));
        inverses.push(out["inverse"].clone());
    }

    // Duplicate node id -> already_exists.
    let (code, env) = err(&[
        "logic-add-node",
        "--project-dir",
        &p,
        "--logical-path",
        GRAPH,
        "--node-id",
        "key",
        "--node-type-id",
        "sensor.key_pressed",
    ]);
    assert_eq!(code, 4);
    assert_eq!(env["error"]["code"], json!("already_exists"));

    // Missing graph -> not_found.
    let (code, env) = err(&[
        "logic-add-node",
        "--project-dir",
        &p,
        "--logical-path",
        "logic/missing",
        "--node-id",
        "x",
        "--node-type-id",
        "sensor.always",
    ]);
    assert_eq!(code, 3);
    assert_eq!(env["error"]["code"], json!("not_found"));

    // Valid connects (Action -> Action).
    for (from_node, from_port, to_node, to_port) in [
        ("key", "pressed", "impulse", "activate"),
        ("marker", "fired", "setanim", "trigger"),
    ] {
        let out = ok(&[
            "logic-connect",
            "--project-dir",
            &p,
            "--logical-path",
            GRAPH,
            "--from-node",
            from_node,
            "--from-port",
            from_port,
            "--to-node",
            to_node,
            "--to-port",
            to_port,
        ]);
        inverses.push(out["inverse"].clone());
    }

    // Port-type mismatch -> invalid_input (Bool tick -> Action activate).
    let always = ok(&[
        "logic-add-node",
        "--project-dir",
        &p,
        "--logical-path",
        GRAPH,
        "--node-id",
        "always",
        "--node-type-id",
        "sensor.always",
    ]);
    inverses.push(always["inverse"].clone());
    let (code, env) = err(&[
        "logic-connect",
        "--project-dir",
        &p,
        "--logical-path",
        GRAPH,
        "--from-node",
        "always",
        "--from-port",
        "tick",
        "--to-node",
        "impulse",
        "--to-port",
        "activate",
    ]);
    assert_eq!(code, 5);
    assert_eq!(env["error"]["code"], json!("invalid_input"));
    assert!(env["error"]["message"]
        .as_str()
        .unwrap()
        .contains("port type mismatch"));

    // Unknown port -> invalid_input; unknown node -> not_found.
    let (code, env) = err(&[
        "logic-connect",
        "--project-dir",
        &p,
        "--logical-path",
        GRAPH,
        "--from-node",
        "key",
        "--from-port",
        "nope",
        "--to-node",
        "impulse",
        "--to-port",
        "activate",
    ]);
    assert_eq!(code, 5);
    assert_eq!(env["error"]["code"], json!("invalid_input"));
    let (code, env) = err(&[
        "logic-connect",
        "--project-dir",
        &p,
        "--logical-path",
        GRAPH,
        "--from-node",
        "ghost",
        "--from-port",
        "pressed",
        "--to-node",
        "impulse",
        "--to-port",
        "activate",
    ]);
    assert_eq!(code, 3);
    assert_eq!(env["error"]["code"], json!("not_found"));

    // Cycle -> invalid_input: if.done -> gate.trigger, then gate.out -> if.then closes a cycle.
    for (node_id, node_type) in [("if1", "controller.if"), ("gate1", "controller.gate")] {
        let out = ok(&[
            "logic-add-node",
            "--project-dir",
            &p,
            "--logical-path",
            GRAPH,
            "--node-id",
            node_id,
            "--node-type-id",
            node_type,
        ]);
        inverses.push(out["inverse"].clone());
    }
    let first = ok(&[
        "logic-connect",
        "--project-dir",
        &p,
        "--logical-path",
        GRAPH,
        "--from-node",
        "if1",
        "--from-port",
        "done",
        "--to-node",
        "gate1",
        "--to-port",
        "trigger",
    ]);
    inverses.push(first["inverse"].clone());
    let (code, env) = err(&[
        "logic-connect",
        "--project-dir",
        &p,
        "--logical-path",
        GRAPH,
        "--from-node",
        "gate1",
        "--from-port",
        "out",
        "--to-node",
        "if1",
        "--to-port",
        "then",
    ]);
    assert_eq!(code, 5);
    assert_eq!(env["error"]["code"], json!("invalid_input"));
    assert!(env["error"]["message"].as_str().unwrap().contains("cycle"));

    // Set-node-field returns old value + inverse; missing field/node errors.
    let set = ok(&[
        "logic-set-node-field",
        "--project-dir",
        &p,
        "--logical-path",
        GRAPH,
        "--node-id",
        "key",
        "--field-path",
        "key",
        "--value",
        r#""ArrowUp""#,
    ]);
    assert_eq!(set["old_value"], json!("Space"));
    inverses.push(set["inverse"].clone());
    let (code, env) = err(&[
        "logic-set-node-field",
        "--project-dir",
        &p,
        "--logical-path",
        GRAPH,
        "--node-id",
        "key",
        "--field-path",
        "nope",
        "--value",
        "1",
    ]);
    assert_eq!(code, 5);
    assert_eq!(env["error"]["code"], json!("invalid_input"));
    let (code, env) = err(&[
        "logic-set-node-field",
        "--project-dir",
        &p,
        "--logical-path",
        GRAPH,
        "--node-id",
        "ghost",
        "--field-path",
        "key",
        "--value",
        "1",
    ]);
    assert_eq!(code, 3);
    assert_eq!(env["error"]["code"], json!("not_found"));

    // Validate + reopen persistence.
    let validation = ok(&["logic-validate", "--project-dir", &p, "--logical-path", GRAPH]);
    assert_eq!(validation["valid"], json!(true), "issues: {}", validation["issues"]);
    let opened = ok(&["logic-open", "--project-dir", &p, "--logical-path", GRAPH]);
    assert_eq!(opened["graph"]["nodes"].as_array().unwrap().len(), 7);
    assert_eq!(opened["graph"]["edges"].as_array().unwrap().len(), 3);
    let listed = ok(&["logic-list", "--project-dir", &p]);
    assert!(listed["graphs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|g| g["logical_path"] == GRAPH));

    // Disconnect: removed=true, then repeat is a no-op success with removed=false.
    let disc = ok(&[
        "logic-disconnect",
        "--project-dir",
        &p,
        "--logical-path",
        GRAPH,
        "--from-node",
        "key",
        "--from-port",
        "pressed",
        "--to-node",
        "impulse",
        "--to-port",
        "activate",
    ]);
    assert_eq!(disc["removed"], json!(true));
    let disc2 = ok(&[
        "logic-disconnect",
        "--project-dir",
        &p,
        "--logical-path",
        GRAPH,
        "--from-node",
        "key",
        "--from-port",
        "pressed",
        "--to-node",
        "impulse",
        "--to-port",
        "activate",
    ]);
    assert_eq!(disc2["removed"], json!(false));

    // Undo: replay every collected inverse in reverse (the disconnect
    // inverses are re-connects; the no-op disconnect inverse would
    // wrongly disconnect, so replay in exact reverse operation order
    // via a fresh sequence is tested below on a clean graph).
    let dir2 = TempDir::new("graph-undo");
    let p2 = pd(dir2.path());
    let created2 = ok(&["logic-create", "--project-dir", &p2, "--logical-path", GRAPH]);
    let rev0 = created2["revision"].as_str().unwrap().to_string();
    let mut inv: Vec<Value> = Vec::new();
    for (node_id, node_type, fields) in [
        ("key", "sensor.key_pressed", r#"{"key":"Space"}"#),
        ("impulse", "actuator.apply_impulse", r#"{"direction":"up","force":3}"#),
    ] {
        let out = ok(&[
            "logic-add-node",
            "--project-dir",
            &p2,
            "--logical-path",
            GRAPH,
            "--node-id",
            node_id,
            "--node-type-id",
            node_type,
            "--field-values",
            fields,
        ]);
        inv.push(out["inverse"].clone());
    }
    let conn = ok(&[
        "logic-connect",
        "--project-dir",
        &p2,
        "--logical-path",
        GRAPH,
        "--from-node",
        "key",
        "--from-port",
        "pressed",
        "--to-node",
        "impulse",
        "--to-port",
        "activate",
    ]);
    inv.push(conn["inverse"].clone());
    let setf = ok(&[
        "logic-set-node-field",
        "--project-dir",
        &p2,
        "--logical-path",
        GRAPH,
        "--node-id",
        "key",
        "--field-path",
        "key",
        "--value",
        r#""ArrowUp""#,
    ]);
    inv.push(setf["inverse"].clone());

    let mut last = Value::Null;
    for inverse in inv.iter().rev() {
        last = ok(&[
            "logic-apply",
            "--project-dir",
            &p2,
            "--logical-path",
            GRAPH,
            "--command-json",
            &inverse.to_string(),
        ]);
    }
    assert_eq!(
        last["revision"].as_str().unwrap(),
        rev0,
        "inverse replay restores the empty-graph bytes exactly"
    );
    let reopened = ok(&["logic-open", "--project-dir", &p2, "--logical-path", GRAPH]);
    assert_eq!(reopened["graph"]["nodes"].as_array().unwrap().len(), 0);
    assert_eq!(reopened["graph"]["edges"].as_array().unwrap().len(), 0);

    // Remove-node error + success semantics.
    let (code, env) = err(&[
        "logic-remove-node",
        "--project-dir",
        &p2,
        "--logical-path",
        GRAPH,
        "--node-id",
        "ghost",
    ]);
    assert_eq!(code, 3);
    assert_eq!(env["error"]["code"], json!("not_found"));
}

#[test]
fn bind_unbind_and_animation_lifecycle_with_undo() {
    let dir = TempDir::new("anim");
    let p = pd(dir.path());
    setup_scene(dir.path());
    let graph = ok(&["logic-create", "--project-dir", &p, "--logical-path", GRAPH]);
    let asset_id = graph["asset_id"].as_str().unwrap().to_string();

    // Bind: missing graph/entity -> not_found; success writes LogicBinding.
    let (code, env) = err(&[
        "logic-bind",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--entity-id",
        "hero",
        "--logical-path",
        "logic/missing",
    ]);
    assert_eq!(code, 3);
    assert_eq!(env["error"]["code"], json!("not_found"));
    let (code, env) = err(&[
        "logic-bind",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--entity-id",
        "ghost",
        "--logical-path",
        GRAPH,
    ]);
    assert_eq!(code, 3);
    assert_eq!(env["error"]["code"], json!("not_found"));

    let before_bind = ok(&["get", "--project-dir", &p, "--path", SCENE]);
    let bound = ok(&[
        "logic-bind",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--entity-id",
        "hero",
        "--logical-path",
        GRAPH,
    ]);
    assert_eq!(bound["component"]["type_id"], json!("editor.LogicBinding"));
    assert_eq!(bound["component"]["values"]["asset_id"], json!(asset_id));
    assert_eq!(bound["component"]["values"]["version"], json!(1));
    assert_eq!(bound["previous_component"], Value::Null);

    // Re-bind replaces and reports the previous component.
    let rebound = ok(&[
        "logic-bind",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--entity-id",
        "hero",
        "--logical-path",
        GRAPH,
    ]);
    assert_eq!(rebound["previous_component"]["values"]["asset_id"], json!(asset_id));

    // Unbind removes; second unbind is a successful no-op.
    let unbound = ok(&[
        "logic-unbind",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--entity-id",
        "hero",
    ]);
    assert_eq!(unbound["removed_components"].as_array().unwrap().len(), 1);
    let unbound2 = ok(&[
        "logic-unbind",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--entity-id",
        "hero",
    ]);
    assert_eq!(unbound2["removed_components"].as_array().unwrap().len(), 0);
    assert_eq!(
        unbound2["revision"], before_bind["revision"],
        "bind+unbind round-trip restores the scene bytes"
    );

    // Animation: baseline revision after scene setup (bind undone above).
    let baseline = ok(&["get", "--project-dir", &p, "--path", SCENE]);
    let base_revision = baseline["revision"].as_str().unwrap().to_string();

    let clip = json!({
        "name": "walk",
        "atlas": "hero.png",
        "frames": [
            {"x":0,"y":0,"w":64,"h":64},
            {"x":64,"y":0,"w":64,"h":64},
            {"x":128,"y":0,"w":64,"h":64}
        ],
        "frame_duration_ms": 200,
        "loop": true
    });
    let upserted = ok(&[
        "anim-clip-upsert",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--clip",
        &clip.to_string(),
    ]);
    assert_eq!(upserted["clip"]["name"], json!("walk"));
    assert_eq!(upserted["previous_clip"], Value::Null);

    // Invalid clip (no frames) -> invalid_input, nothing written.
    let bad = json!({"name":"bad","frames":[],"frame_duration_ms":100,"loop":true});
    let rev_after_upsert = upserted["revision"].as_str().unwrap().to_string();
    let (code, env) = err(&[
        "anim-clip-upsert",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--clip",
        &bad.to_string(),
    ]);
    assert_eq!(code, 5);
    assert_eq!(env["error"]["code"], json!("invalid_input"));
    let now = ok(&["get", "--project-dir", &p, "--path", SCENE]);
    assert_eq!(now["revision"], json!(rev_after_upsert));

    // Assign: missing clip -> not_found; entity without Sprite2D -> invalid_input.
    let (code, env) = err(&[
        "anim-assign",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--entity-id",
        "hero",
        "--clip-name",
        "nope",
    ]);
    assert_eq!(code, 3);
    assert_eq!(env["error"]["code"], json!("not_found"));
    let (code, env) = err(&[
        "anim-assign",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--entity-id",
        "cape",
        "--clip-name",
        "walk",
    ]);
    assert_eq!(code, 5);
    assert_eq!(env["error"]["code"], json!("invalid_input"));

    let assigned = ok(&[
        "anim-assign",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--entity-id",
        "hero",
        "--clip-name",
        "walk",
    ]);
    assert_eq!(assigned["previous_clip"], Value::Null);
    assert_eq!(assigned["clip"], json!("walk"));
    // TASK-419: assign writes clip_auto_play too (default true).
    assert_eq!(assigned["previous_clip_auto_play"], Value::Null);
    assert_eq!(assigned["clip_auto_play"], json!(true));

    // Markers: valid add; duplicate and out-of-cycle are invalid_input.
    ok(&[
        "anim-marker-add",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--clip-name",
        "walk",
        "--name",
        "step",
        "--elapsed-ms",
        "250",
    ]);
    let (code, env) = err(&[
        "anim-marker-add",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--clip-name",
        "walk",
        "--name",
        "step",
        "--elapsed-ms",
        "100",
    ]);
    assert_eq!(code, 5);
    assert_eq!(env["error"]["code"], json!("invalid_input"));
    let (code, env) = err(&[
        "anim-marker-add",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--clip-name",
        "walk",
        "--name",
        "late",
        "--elapsed-ms",
        "600",
    ]);
    assert_eq!(code, 5);
    assert_eq!(env["error"]["code"], json!("invalid_input"));
    let (code, env) = err(&[
        "anim-marker-add",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--clip-name",
        "ghost",
        "--name",
        "step",
        "--elapsed-ms",
        "10",
    ]);
    assert_eq!(code, 3);
    assert_eq!(env["error"]["code"], json!("not_found"));

    // Rename: to taken name -> already_exists; missing -> not_found; ok path works.
    let refusal = json!({
        "name": "idle",
        "frames": [{"x":0,"y":0,"w":32,"h":32}],
        "frame_duration_ms": 100,
        "loop": false
    });
    ok(&[
        "anim-clip-upsert",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--clip",
        &refusal.to_string(),
    ]);
    let (code, env) = err(&[
        "anim-clip-rename",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--old-name",
        "walk",
        "--new-name",
        "idle",
    ]);
    assert_eq!(code, 4);
    assert_eq!(env["error"]["code"], json!("already_exists"));
    let (code, env) = err(&[
        "anim-clip-rename",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--old-name",
        "ghost",
        "--new-name",
        "run",
    ]);
    assert_eq!(code, 3);
    assert_eq!(env["error"]["code"], json!("not_found"));
    let renamed = ok(&[
        "anim-clip-rename",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--old-name",
        "walk",
        "--new-name",
        "run",
    ]);
    assert_eq!(renamed["renamed"], json!(true));
    assert_eq!(renamed["clip"], json!("run"));
    assert_eq!(renamed["linked_entities"], json!(["hero"]));
    assert_eq!(renamed["linked_instances"], json!([]));

    // Persistence: reopen shows clips, markers and the Sprite2D binding.
    let listed = ok(&["anim-clip-list", "--project-dir", &p, "--path", SCENE]);
    let clips = listed["clips"].as_array().unwrap();
    assert_eq!(clips.len(), 2);
    let run_clip = clips.iter().find(|c| c["name"] == "run").expect("renamed clip");
    assert_eq!(run_clip["markers"][0]["name"], json!("step"));
    assert_eq!(run_clip["markers"][0]["elapsed_ms"], json!(250));
    let opened = ok(&["open", "--project-dir", &p, "--path", SCENE]);
    let hero = opened["scene"]["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == "hero")
        .unwrap();
    let sprite = hero["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["type_id"] == "editor.Sprite2D")
        .unwrap();
    // TASK-412: the rename cascade updated the binding in the same
    // mutation, exactly as the GUI bridge does.
    assert_eq!(sprite["values"]["clip"], json!("run"));

    // Marker remove + missing marker.
    ok(&[
        "anim-marker-remove",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--clip-name",
        "run",
        "--marker-name",
        "step",
    ]);
    let (code, env) = err(&[
        "anim-marker-remove",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--clip-name",
        "run",
        "--marker-name",
        "step",
    ]);
    assert_eq!(code, 3);
    assert_eq!(env["error"]["code"], json!("not_found"));

    // Undo chain on a fresh scene: assign -> clear, marker add -> remove,
    // clip upsert -> remove must restore the baseline bytes exactly.
    let dir2 = TempDir::new("anim-undo");
    let p2 = pd(dir2.path());
    setup_scene(dir2.path());
    let base2 = ok(&["get", "--project-dir", &p2, "--path", SCENE]);
    let rev_b = base2["revision"].as_str().unwrap().to_string();
    ok(&[
        "anim-clip-upsert",
        "--project-dir",
        &p2,
        "--path",
        SCENE,
        "--clip",
        &clip.to_string(),
    ]);
    ok(&[
        "anim-assign",
        "--project-dir",
        &p2,
        "--path",
        SCENE,
        "--entity-id",
        "hero",
        "--clip-name",
        "walk",
    ]);
    ok(&[
        "anim-marker-add",
        "--project-dir",
        &p2,
        "--path",
        SCENE,
        "--clip-name",
        "walk",
        "--name",
        "step",
        "--elapsed-ms",
        "250",
    ]);
    ok(&[
        "anim-marker-remove",
        "--project-dir",
        &p2,
        "--path",
        SCENE,
        "--clip-name",
        "walk",
        "--marker-name",
        "step",
    ]);
    let cleared = ok(&[
        "anim-assign",
        "--project-dir",
        &p2,
        "--path",
        SCENE,
        "--entity-id",
        "hero",
    ]);
    assert_eq!(cleared["previous_clip"], json!("walk"));
    // TASK-419: clear reports the removed auto-play; the stored
    // Sprite2D keeps neither key (proven by the baseline revision
    // check below).
    assert_eq!(cleared["previous_clip_auto_play"], json!(true));
    assert_eq!(cleared["clip_auto_play"], Value::Null);
    let removed = ok(&[
        "anim-clip-remove",
        "--project-dir",
        &p2,
        "--path",
        SCENE,
        "--name",
        "walk",
    ]);
    assert_eq!(removed["clip"]["name"], json!("walk"));
    // Hero was already unassigned above, so the cascade unlinks nobody.
    assert_eq!(removed["linked_entities"], json!([]));
    assert_eq!(removed["linked_instances"], json!([]));
    assert_eq!(removed["previous_autoplays"], json!({}));
    assert_eq!(
        removed["revision"].as_str().unwrap(),
        rev_b,
        "animation undo chain restores the baseline scene bytes"
    );
    let _ = base_revision;

    // Remove missing clip -> not_found.
    let (code, env) = err(&[
        "anim-clip-remove",
        "--project-dir",
        &p2,
        "--path",
        SCENE,
        "--name",
        "walk",
    ]);
    assert_eq!(code, 3);
    assert_eq!(env["error"]["code"], json!("not_found"));
}

/// TASK-767 (AC2/AC3, CLI side): with TWO Sprite2D entities bound to the
/// same scene clip, `anim.clip_upsert` / `anim.assign` / `anim.marker_add`
/// / `anim.clip_rename` keep both references, the references survive a
/// reopen, an out-of-cycle marker is rejected without changing the
/// stored revision (the clip is not corrupted), and none of it touches
/// the skeleton store: a bone clip named `walk` in the rig state stays
/// `walk` while the sprite clip is renamed `walk -> run -> walk -> run`
/// in its own store.
#[test]
fn task767_two_entity_sprite_clip_parity_invalid_marker_and_rig_separation() {
    let dir = TempDir::new("t767");
    let p = pd(dir.path());
    ok(&[
        "create",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--scene-id",
        "t767",
        "--name",
        "T767",
    ]);
    for (id, name) in [("t767-a", "AnimA"), ("t767-b", "AnimB")] {
        ok(&[
            "entity-create",
            "--project-dir",
            &p,
            "--path",
            SCENE,
            "--id",
            id,
            "--name",
            name,
            "--components",
            r#"[{"type_id":"editor.Transform2D","values":{}},{"type_id":"editor.Sprite2D","values":{"asset":"t767-atlas.png"}}]"#,
        ]);
    }

    // Skeleton store first: a bone clip named "walk" (TASK-761 surface),
    // generated through the rig CLI on the same scene document.
    let rig_created = ok(&[
        "rig-create",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--slug",
        "biped",
        "--size",
        "180",
        "--expected-revision",
        "",
    ]);
    let rig_rev = rig_created["rig_revision"]
        .as_str()
        .expect("rig revision after create")
        .to_string();
    ok(&[
        "rig-generate-walk-clip",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--clip-name",
        "walk",
        "--expected-revision",
        &rig_rev,
    ]);
    let rig_before = ok(&["rig-get", "--project-dir", &p, "--path", SCENE]);
    assert_eq!(rig_before["rig"]["clip_names"], json!(["walk"]));
    let rig_revision_before = rig_before["rig"]["rig_revision"]
        .as_str()
        .unwrap()
        .to_string();

    // Sprite clip store: upsert "walk" (same name as the bone clip),
    // assign to BOTH entities, add the marker through its own command.
    let clip = json!({
        "name": "walk",
        "atlas": "t767-atlas.png",
        "frames": [
            {"x":0,"y":0,"w":64,"h":64},
            {"x":64,"y":0,"w":64,"h":64},
            {"x":128,"y":0,"w":64,"h":64},
            {"x":0,"y":64,"w":64,"h":64}
        ],
        "frame_duration_ms": 400,
        "loop": true
    });
    ok(&[
        "anim-clip-upsert",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--clip",
        &clip.to_string(),
    ]);
    for id in ["t767-a", "t767-b"] {
        let assigned = ok(&[
            "anim-assign",
            "--project-dir",
            &p,
            "--path",
            SCENE,
            "--entity-id",
            id,
            "--clip-name",
            "walk",
            "--auto-play",
            "true",
        ]);
        assert_eq!(assigned["clip"], json!("walk"));
        assert_eq!(assigned["clip_auto_play"], json!(true));
    }
    ok(&[
        "anim-marker-add",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--clip-name",
        "walk",
        "--name",
        "step",
        "--elapsed-ms",
        "200",
    ]);

    // AC3 (invalid range): a marker at the cycle boundary (4 x 400 ms)
    // is invalid_input and writes nothing — revision and clip intact.
    let before = ok(&["get", "--project-dir", &p, "--path", SCENE]);
    let (code, env) = err(&[
        "anim-marker-add",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--clip-name",
        "walk",
        "--name",
        "late",
        "--elapsed-ms",
        "1600",
    ]);
    assert_eq!(code, 5);
    assert_eq!(env["error"]["code"], json!("invalid_input"));
    let after = ok(&["get", "--project-dir", &p, "--path", SCENE]);
    assert_eq!(
        after["revision"], before["revision"],
        "invalid marker range must not change the stored scene"
    );

    // Rename cascades to both entities in the same mutation.
    let renamed = ok(&[
        "anim-clip-rename",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--old-name",
        "walk",
        "--new-name",
        "run",
    ]);
    let mut linked: Vec<&str> = renamed["linked_entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    linked.sort_unstable();
    assert_eq!(linked, ["t767-a", "t767-b"]);

    // Persistence: reopen shows one sprite clip "run" with its marker
    // and both Sprite2D references (clip + clip_auto_play).
    let listed = ok(&["anim-clip-list", "--project-dir", &p, "--path", SCENE]);
    let clips = listed["clips"].as_array().unwrap();
    assert_eq!(
        clips.len(),
        1,
        "only the sprite clip, no bone clip mixed in: {clips:?}"
    );
    assert_eq!(clips[0]["name"], json!("run"));
    assert_eq!(
        clips[0]["markers"],
        json!([{"name": "step", "elapsed_ms": 200}])
    );
    assert_eq!(clips[0]["frames"].as_array().unwrap().len(), 4);
    let opened = ok(&["open", "--project-dir", &p, "--path", SCENE]);
    for id in ["t767-a", "t767-b"] {
        let entity = opened["scene"]["entities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == id)
            .unwrap();
        let sprite = entity["components"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["type_id"] == "editor.Sprite2D")
            .unwrap();
        assert_eq!(sprite["values"]["clip"], json!("run"), "{id} binding");
        assert_eq!(
            sprite["values"]["clip_auto_play"],
            json!(true),
            "{id} auto-play"
        );
    }

    // Separation: the bone clip is still "walk" and the rig revision
    // did not move; renaming the sprite clip BACK to "walk" succeeds
    // (separate stores may share a name) and still leaves the rig alone.
    let rig_mid = ok(&["rig-get", "--project-dir", &p, "--path", SCENE]);
    assert_eq!(rig_mid["rig"]["clip_names"], json!(["walk"]));
    assert_eq!(rig_mid["rig"]["rig_revision"], json!(rig_revision_before));
    ok(&[
        "anim-clip-rename",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--old-name",
        "run",
        "--new-name",
        "walk",
    ]);
    ok(&[
        "anim-clip-rename",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--old-name",
        "walk",
        "--new-name",
        "run",
    ]);
    let rig_after = ok(&["rig-get", "--project-dir", &p, "--path", SCENE]);
    assert_eq!(rig_after["rig"]["clip_names"], json!(["walk"]));
    assert_eq!(rig_after["rig"]["rig_revision"], json!(rig_revision_before));
    let listed_again = ok(&["anim-clip-list", "--project-dir", &p, "--path", SCENE]);
    let names: Vec<Value> = listed_again["clips"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].clone())
        .collect();
    assert_eq!(names, [json!("run")]);
}

/// TASK-412 differential contract: the CLI/SDK rename path and the
/// shared document cascade the GUI bridge delegates to
/// (`SceneDocument::rename_animation_clip_cascade`) must produce the
/// identical document and report for the same fixture, the same
/// error categories, and byte-exact undo via the inverse rename.
#[test]
fn anim_clip_rename_cascade_matches_shared_document_semantics() {
    use std::collections::BTreeMap;

    use editor_model::animation_clip::{AnimationClip, ClipRenameError};
    use editor_model::component::ComponentInstance;
    use editor_model::document::{Entity, SceneDocument};
    use editor_model::ids::{LocalId, SceneAssetLocalId, StableId};
    use editor_model::scene_asset::AssetReference;
    use editor_model::scene_instance::{ComponentOverride, ComponentOverrideStatus, SceneInstance};
    use editor_model::schema::ComponentTypeId;

    let component = |type_id: &str, values: Value| ComponentInstance {
        type_id: ComponentTypeId::new(type_id),
        values,
    };
    let entity = |id: &str, components: Vec<ComponentInstance>| Entity {
        id: StableId::new(id),
        local_id: LocalId::new(id),
        name: id.to_string(),
        parent: None,
        components,
        extension_data: BTreeMap::new(),
    };
    let patch = |field_path: &[&str], value: Value| ComponentOverride {
        target_local_id: SceneAssetLocalId::new("local-1"),
        component_type_id: ComponentTypeId::new("editor.Sprite2D"),
        field_path: field_path.iter().map(|s| s.to_string()).collect(),
        value,
        status: ComponentOverrideStatus::Active,
    };

    let mut doc = SceneDocument::default();
    doc.scene_id = "main".to_string();
    doc.name = "Main".to_string();
    doc.upsert_animation_clip(AnimationClip::regular_grid(
        "walk", "hero.png", 64, 64, 3, 0, 4, 200, true,
    ));
    doc.upsert_animation_clip(AnimationClip::regular_grid(
        "idle", "hero.png", 64, 64, 2, 0, 2, 100, false,
    ));
    doc.entities = vec![
        entity(
            "hero",
            vec![component(
                "editor.Sprite2D",
                json!({ "asset": "hero.png", "clip": "walk", "clip_auto_play": false }),
            )],
        ),
        entity(
            "cape",
            vec![component(
                "editor.Sprite2D",
                json!({ "asset": "cape.png", "clip": "idle" }),
            )],
        ),
    ];
    let mut inst = SceneInstance {
        instance_id: StableId::new("inst-1"),
        asset_ref: AssetReference::new("enemies/goblin"),
        asset_version_seen: 1,
        id_map: BTreeMap::new(),
        instance_components: vec![component(
            "editor.Sprite2D",
            json!({ "asset": "g.png", "clip": "walk" }),
        )],
        component_overrides: vec![patch(&["clip"], json!("walk"))],
        orphaned_component_overrides: vec![patch(&["clip"], json!("walk"))],
    };
    inst.component_overrides
        .push(patch(&["asset"], json!("walk")));
    doc.instances.insert(StableId::new("inst-1"), inst);

    // The GUI-side reference: cascade applied in-process to a clone.
    let mut expected = doc.clone();
    let report = expected
        .rename_animation_clip_cascade("walk", " run ")
        .expect("cascade succeeds");

    // The SDK-side path: the same fixture bytes through the real CLI.
    let dir = TempDir::new("anim-rename-cascade");
    let p = pd(dir.path());
    let scene_file = dir.path().join(SCENE);
    std::fs::create_dir_all(scene_file.parent().unwrap()).unwrap();
    let original_bytes = doc.canonical_bytes();
    std::fs::write(&scene_file, &original_bytes).unwrap();
    let rev_before = ok(&["get", "--project-dir", &p, "--path", SCENE])["revision"]
        .as_str()
        .unwrap()
        .to_string();

    let renamed = ok(&[
        "anim-clip-rename",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--old-name",
        "walk",
        "--new-name",
        " run ",
    ]);
    assert_eq!(renamed["renamed"], json!(report.renamed));
    assert_eq!(renamed["clip"], json!(report.new_name));
    assert_eq!(renamed["linked_entities"], json!(report.linked_entities));
    assert_eq!(renamed["linked_instances"], json!(report.linked_instances));
    assert_ne!(
        renamed["revision"].as_str().unwrap(),
        rev_before,
        "rename advances the revision"
    );

    let stored: SceneDocument =
        serde_json::from_slice(&std::fs::read(&scene_file).unwrap()).unwrap();
    assert_eq!(
        stored, expected,
        "CLI result equals the shared cascade result"
    );

    // Undo: the inverse rename through the CLI restores the revision.
    let back = ok(&[
        "anim-clip-rename",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--old-name",
        "run",
        "--new-name",
        "walk",
    ]);
    assert_eq!(back["linked_entities"], json!(["hero"]));
    assert_eq!(back["linked_instances"], json!(["inst-1"]));
    assert_eq!(
        back["revision"].as_str().unwrap(),
        rev_before,
        "inverse rename restores the baseline revision"
    );
    let restored: SceneDocument =
        serde_json::from_slice(&std::fs::read(&scene_file).unwrap()).unwrap();
    assert_eq!(restored, doc);

    // Differential errors: shared categories, CLI codes 5/3/4/4.
    let mut probe = doc.clone();
    assert_eq!(
        probe.rename_animation_clip_cascade("walk", "  "),
        Err(ClipRenameError::EmptyName)
    );
    let (code, env) = err(&[
        "anim-clip-rename",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--old-name",
        "walk",
        "--new-name",
        "  ",
    ]);
    assert_eq!(
        (code, env["error"]["code"].clone()),
        (5, json!("invalid_input"))
    );

    assert_eq!(
        probe.rename_animation_clip_cascade("ghost", "run"),
        Err(ClipRenameError::NotFound("ghost".to_string()))
    );
    let (code, env) = err(&[
        "anim-clip-rename",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--old-name",
        "ghost",
        "--new-name",
        "run",
    ]);
    assert_eq!(
        (code, env["error"]["code"].clone()),
        (3, json!("not_found"))
    );

    assert_eq!(
        probe.rename_animation_clip_cascade("walk", "idle"),
        Err(ClipRenameError::AlreadyExists("idle".to_string()))
    );
    let (code, env) = err(&[
        "anim-clip-rename",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--old-name",
        "walk",
        "--new-name",
        "idle",
    ]);
    assert_eq!(
        (code, env["error"]["code"].clone()),
        (4, json!("already_exists"))
    );

    // Same-name: shared no-op; the stored document is untouched.
    let noop = probe
        .rename_animation_clip_cascade("walk", " walk ")
        .expect("same-name rename is a no-op");
    assert!(!noop.renamed);
    let same = ok(&[
        "anim-clip-rename",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--old-name",
        "walk",
        "--new-name",
        " walk ",
    ]);
    assert_eq!(same["renamed"], json!(false));
    assert_eq!(same["clip"], json!("walk"));
    assert_eq!(same["revision"].as_str().unwrap(), rev_before);

    // Stale expected revision: revision_conflict, nothing written.
    let (code, env) = err(&[
        "anim-clip-rename",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--old-name",
        "walk",
        "--new-name",
        "run",
        "--expected-revision",
        &"0".repeat(64),
    ]);
    assert_eq!(
        (code, env["error"]["code"].clone()),
        (4, json!("revision_conflict"))
    );
    assert_eq!(std::fs::read(&scene_file).unwrap(), original_bytes);
}

/// TASK-419 differential contract: the CLI/SDK delete and assign
/// paths and the shared document operations the GUI bridge delegates
/// to (`SceneDocument::remove_animation_clip_cascade` /
/// `assign_animation_clip`) must produce the identical document and
/// report for the same fixture, the same error categories, exact
/// delete undo via the report payload, and no residual
/// `clip_auto_play` after a clear.
#[test]
fn anim_clip_delete_assign_cascade_matches_shared_document_semantics() {
    use std::collections::BTreeMap;

    use editor_model::animation_clip::{AnimationClip, ClipAssignError, ClipDeleteError};
    use editor_model::component::ComponentInstance;
    use editor_model::document::{Entity, SceneDocument};
    use editor_model::ids::{LocalId, SceneAssetLocalId, StableId};
    use editor_model::scene_asset::AssetReference;
    use editor_model::scene_instance::{ComponentOverride, ComponentOverrideStatus, SceneInstance};
    use editor_model::schema::ComponentTypeId;

    let component = |type_id: &str, values: Value| ComponentInstance {
        type_id: ComponentTypeId::new(type_id),
        values,
    };
    let entity = |id: &str, components: Vec<ComponentInstance>| Entity {
        id: StableId::new(id),
        local_id: LocalId::new(id),
        name: id.to_string(),
        parent: None,
        components,
        extension_data: BTreeMap::new(),
    };
    let patch = |field_path: &[&str], value: Value| ComponentOverride {
        target_local_id: SceneAssetLocalId::new("local-1"),
        component_type_id: ComponentTypeId::new("editor.Sprite2D"),
        field_path: field_path.iter().map(|s| s.to_string()).collect(),
        value,
        status: ComponentOverrideStatus::Active,
    };
    let make_doc = || -> SceneDocument {
        let mut doc = SceneDocument::default();
        doc.scene_id = "main".to_string();
        doc.name = "Main".to_string();
        doc.upsert_animation_clip(AnimationClip::regular_grid(
            "walk", "hero.png", 64, 64, 3, 0, 4, 200, true,
        ));
        doc.upsert_animation_clip(AnimationClip::regular_grid(
            "idle", "hero.png", 64, 64, 2, 0, 2, 100, false,
        ));
        doc.entities = vec![
            entity(
                "hero",
                vec![component(
                    "editor.Sprite2D",
                    json!({ "asset": "hero.png", "clip": "walk", "clip_auto_play": false }),
                )],
            ),
            entity(
                "cape",
                vec![component(
                    "editor.Sprite2D",
                    json!({ "asset": "cape.png", "clip": "idle" }),
                )],
            ),
            // Sprite-less entity carrying a stray "clip" field.
            entity(
                "sign",
                vec![component("editor.Transform2D", json!({ "clip": "walk" }))],
            ),
        ];
        let inst = SceneInstance {
            instance_id: StableId::new("inst-1"),
            asset_ref: AssetReference::new("enemies/goblin"),
            asset_version_seen: 1,
            id_map: BTreeMap::new(),
            instance_components: vec![component(
                "editor.Sprite2D",
                json!({ "asset": "g.png", "clip": "walk", "clip_auto_play": true }),
            )],
            component_overrides: vec![
                patch(&["clip"], json!("walk")),
                patch(&["asset"], json!("walk")),
            ],
            orphaned_component_overrides: vec![patch(&["clip"], json!("walk"))],
        };
        doc.instances.insert(StableId::new("inst-1"), inst);
        doc
    };
    let write_fixture = |dir: &TempDir, doc: &SceneDocument| -> PathBuf {
        let scene_file = dir.path().join(SCENE);
        std::fs::create_dir_all(scene_file.parent().unwrap()).unwrap();
        std::fs::write(&scene_file, doc.canonical_bytes()).unwrap();
        scene_file
    };

    // ── Phase A: delete cascade (document + report + errors) ─────
    let doc = make_doc();
    let mut expected = doc.clone();
    let report = expected
        .remove_animation_clip_cascade("walk")
        .expect("cascade succeeds");

    let dir = TempDir::new("anim-delete-cascade");
    let p = pd(dir.path());
    let scene_file = write_fixture(&dir, &doc);
    let rev_before = ok(&["get", "--project-dir", &p, "--path", SCENE])["revision"]
        .as_str()
        .unwrap()
        .to_string();

    let removed = ok(&[
        "anim-clip-remove",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--name",
        "walk",
    ]);
    assert_eq!(
        removed["clip"],
        serde_json::to_value(&report.removed_clip).unwrap()
    );
    assert_eq!(removed["linked_entities"], json!(report.linked_entities));
    assert_eq!(removed["linked_instances"], json!(report.linked_instances));
    assert_eq!(removed["linked_entities"], json!(["hero"]));
    assert_eq!(removed["linked_instances"], json!(["inst-1"]));
    assert_eq!(removed["previous_autoplays"], json!({ "hero": false }));
    assert_ne!(
        removed["revision"].as_str().unwrap(),
        rev_before,
        "delete advances the revision"
    );

    let stored: SceneDocument =
        serde_json::from_slice(&std::fs::read(&scene_file).unwrap()).unwrap();
    assert_eq!(
        stored, expected,
        "CLI delete result equals the shared cascade result (sign's \
         non-Sprite2D clip field and the asset patch survive)"
    );

    // Differential error: missing clip (model NotFound, CLI code 3),
    // stored bytes untouched.
    let mut probe = doc.clone();
    assert_eq!(
        probe.remove_animation_clip_cascade("ghost"),
        Err(ClipDeleteError::NotFound("ghost".to_string()))
    );
    let bytes_after_delete = std::fs::read(&scene_file).unwrap();
    let (code, env) = err(&[
        "anim-clip-remove",
        "--project-dir",
        &p,
        "--path",
        SCENE,
        "--name",
        "ghost",
    ]);
    assert_eq!(
        (code, env["error"]["code"].clone()),
        (3, json!("not_found"))
    );
    assert_eq!(std::fs::read(&scene_file).unwrap(), bytes_after_delete);

    // ── Phase B: delete undo via the report payload is exact ─────
    let mut doc_b = SceneDocument::default();
    doc_b.scene_id = "main".to_string();
    doc_b.name = "Main".to_string();
    doc_b.upsert_animation_clip(AnimationClip::regular_grid(
        "walk", "hero.png", 64, 64, 3, 0, 4, 200, true,
    ));
    doc_b.entities = vec![entity(
        "hero",
        vec![component(
            "editor.Sprite2D",
            json!({ "asset": "hero.png", "clip": "walk", "clip_auto_play": false }),
        )],
    )];
    let dir_b = TempDir::new("anim-delete-undo");
    let pb = pd(dir_b.path());
    let scene_file_b = write_fixture(&dir_b, &doc_b);
    let rev_b = ok(&["get", "--project-dir", &pb, "--path", SCENE])["revision"]
        .as_str()
        .unwrap()
        .to_string();
    let removed_b = ok(&[
        "anim-clip-remove",
        "--project-dir",
        &pb,
        "--path",
        SCENE,
        "--name",
        "walk",
    ]);
    assert_eq!(removed_b["previous_autoplays"], json!({ "hero": false }));
    ok(&[
        "anim-clip-upsert",
        "--project-dir",
        &pb,
        "--path",
        SCENE,
        "--clip",
        &removed_b["clip"].to_string(),
    ]);
    let restored_b = ok(&[
        "anim-assign",
        "--project-dir",
        &pb,
        "--path",
        SCENE,
        "--entity-id",
        "hero",
        "--clip-name",
        "walk",
        "--auto-play",
        "false",
    ]);
    assert_eq!(
        restored_b["revision"].as_str().unwrap(),
        rev_b,
        "delete undo (re-upsert + re-assign with previous auto-play) \
         restores the exact baseline revision"
    );
    let stored_b: SceneDocument =
        serde_json::from_slice(&std::fs::read(&scene_file_b).unwrap()).unwrap();
    assert_eq!(stored_b, doc_b);

    // ── Phase C: assign (document + envelope + clear + errors) ───
    let doc_c = make_doc();
    let mut expected_c = doc_c.clone();
    let assign_report = expected_c
        .assign_animation_clip("cape", Some(" walk "), false)
        .expect("model assign succeeds");

    let dir_c = TempDir::new("anim-assign-cascade");
    let pc = pd(dir_c.path());
    let scene_file_c = write_fixture(&dir_c, &doc_c);

    let assigned = ok(&[
        "anim-assign",
        "--project-dir",
        &pc,
        "--path",
        SCENE,
        "--entity-id",
        "cape",
        "--clip-name",
        " walk ",
        "--auto-play",
        "false",
    ]);
    assert_eq!(
        assigned["previous_clip"],
        json!(assign_report.previous_clip)
    );
    assert_eq!(
        assigned["previous_clip_auto_play"],
        json!(assign_report.previous_auto_play)
    );
    assert_eq!(assigned["clip"], json!(assign_report.clip));
    assert_eq!(assigned["clip_auto_play"], json!(assign_report.auto_play));
    let stored_c: SceneDocument =
        serde_json::from_slice(&std::fs::read(&scene_file_c).unwrap()).unwrap();
    assert_eq!(
        stored_c, expected_c,
        "CLI assign result equals the shared assign result"
    );

    // Default auto-play: omitted flag writes true (the preview
    // runtime's absent-key default), on the entity's first Sprite2D.
    let assigned_hero = ok(&[
        "anim-assign",
        "--project-dir",
        &pc,
        "--path",
        SCENE,
        "--entity-id",
        "hero",
        "--clip-name",
        "idle",
    ]);
    assert_eq!(assigned_hero["previous_clip"], json!("walk"));
    assert_eq!(assigned_hero["previous_clip_auto_play"], json!(false));
    assert_eq!(assigned_hero["clip_auto_play"], json!(true));

    // Clear: both keys removed (no residual clip_auto_play).
    let cleared = ok(&[
        "anim-assign",
        "--project-dir",
        &pc,
        "--path",
        SCENE,
        "--entity-id",
        "hero",
    ]);
    assert_eq!(cleared["previous_clip"], json!("idle"));
    assert_eq!(cleared["previous_clip_auto_play"], json!(true));
    assert_eq!(cleared["clip"], Value::Null);
    assert_eq!(cleared["clip_auto_play"], Value::Null);
    let stored_c: SceneDocument =
        serde_json::from_slice(&std::fs::read(&scene_file_c).unwrap()).unwrap();
    let hero_values = &stored_c.entities[0].components[0].values;
    assert!(hero_values.get("clip").is_none(), "clear removes clip");
    assert!(
        hero_values.get("clip_auto_play").is_none(),
        "clear removes clip_auto_play (no residual)"
    );

    // Blank clip name clears too (shared model semantics).
    let blank = ok(&[
        "anim-assign",
        "--project-dir",
        &pc,
        "--path",
        SCENE,
        "--entity-id",
        "cape",
        "--clip-name",
        "  ",
    ]);
    assert_eq!(blank["clip"], Value::Null);

    // Differential errors: shared categories, CLI codes 3/3/5.
    let mut probe_c = make_doc();
    assert_eq!(
        probe_c.assign_animation_clip("cape", Some("ghost"), true),
        Err(ClipAssignError::ClipNotFound("ghost".to_string()))
    );
    let (code, env) = err(&[
        "anim-assign",
        "--project-dir",
        &pc,
        "--path",
        SCENE,
        "--entity-id",
        "cape",
        "--clip-name",
        "ghost",
    ]);
    assert_eq!(
        (code, env["error"]["code"].clone()),
        (3, json!("not_found"))
    );

    assert_eq!(
        probe_c.assign_animation_clip("nope", Some("walk"), true),
        Err(ClipAssignError::EntityNotFound("nope".to_string()))
    );
    let (code, env) = err(&[
        "anim-assign",
        "--project-dir",
        &pc,
        "--path",
        SCENE,
        "--entity-id",
        "nope",
        "--clip-name",
        "walk",
    ]);
    assert_eq!(
        (code, env["error"]["code"].clone()),
        (3, json!("not_found"))
    );

    assert_eq!(
        probe_c.assign_animation_clip("sign", Some("walk"), true),
        Err(ClipAssignError::NoSprite2d("sign".to_string()))
    );
    let (code, env) = err(&[
        "anim-assign",
        "--project-dir",
        &pc,
        "--path",
        SCENE,
        "--entity-id",
        "sign",
        "--clip-name",
        "walk",
    ]);
    assert_eq!(
        (code, env["error"]["code"].clone()),
        (5, json!("invalid_input"))
    );

    // Stale expected revision: revision_conflict, nothing written.
    let bytes_c = std::fs::read(&scene_file_c).unwrap();
    let (code, env) = err(&[
        "anim-assign",
        "--project-dir",
        &pc,
        "--path",
        SCENE,
        "--entity-id",
        "cape",
        "--clip-name",
        "walk",
        "--expected-revision",
        &"0".repeat(64),
    ]);
    assert_eq!(
        (code, env["error"]["code"].clone()),
        (4, json!("revision_conflict"))
    );
    assert_eq!(std::fs::read(&scene_file_c).unwrap(), bytes_c);
}
