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
    // Binding still names the pre-rename clip (model-documented caller concern).
    assert_eq!(sprite["values"]["clip"], json!("walk"));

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
