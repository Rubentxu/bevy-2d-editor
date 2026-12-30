//! TASK-783: integration tests against the real `editor-scene-cli`
//! binary for the `entity-get` / `component-set-field` routes under a
//! transformed parent (AC2 parity with the GUI canvas drag) and the
//! deleted-entity / mistyped-value rejections (AC3).
//!
//! Parity contract under test: the stored document speaks in LOCAL
//! values. The GUI canvas drag under a rotated/scaled parent inverts
//! its world gesture through the ancestor affine and stores the
//! resulting own translation; `component-set-field` writing that same
//! own pair from the same starting document must land on the exact
//! same stored values `entity-get` reads back — and composing those
//! stored values through the parent affine must reproduce the world
//! point the gesture targeted. Expected world points below are
//! hand-computed from T·R·S (rotation in radians), independent of
//! both implementations.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{json, Value};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Unique temp directory, removed on drop (authoring_cli.rs pattern).
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-entity-component-{tag}-{}-{n}-{nanos}",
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
    assert!(
        candidate.exists(),
        "scene CLI binary at {}",
        candidate.display()
    );
    candidate
}

fn run(args: &[&str]) -> Output {
    Command::new(binary())
        .args(args)
        .output()
        .expect("spawn cli")
}

/// Run expecting success; returns the parsed stdout envelope.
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

/// Run expecting failure; returns (exit code, parsed stderr envelope).
fn err(args: &[&str]) -> (i32, Value) {
    let out = run(args);
    let code = out.status.code().expect("exit code");
    assert_ne!(code, 0, "expected failure for {args:?}");
    assert!(out.stdout.is_empty(), "failure writes nothing to stdout");
    let envelope: Value = serde_json::from_slice(&out.stderr).expect("stderr is JSON");
    assert_eq!(envelope["ok"], json!(false));
    (code, envelope)
}

fn create_scene(dir: &Path) -> String {
    let path = "scenes/main.scene.json";
    let out = ok(&[
        "create",
        "--project-dir",
        dir.to_str().unwrap(),
        "--path",
        path,
        "--scene-id",
        "main",
        "--name",
        "Main",
    ]);
    assert_eq!(out["entity_count"], json!(0));
    path.to_string()
}

fn transform_values(entity: &Value) -> Value {
    entity["components"]
        .as_array()
        .expect("components array")
        .iter()
        .find(|c| c["type_id"] == json!("editor.Transform2D"))
        .expect("Transform2D present")["values"]
        .clone()
}

fn entity_get(pd: &str, path: &str, id: &str) -> Value {
    ok(&[
        "entity-get",
        "--project-dir",
        pd,
        "--path",
        path,
        "--id",
        id,
    ])["entity"]
        .clone()
}

/// Parent rot π scale ×3 at (100,50) + child own (20,0) reparented
/// under it. World of the child origin by hand:
/// (100,50) + R(π)·S(3)·(20,0) = (100,50) + (-60,0) = (40,50).
fn parent_child(pd: &str, path: &str) -> String {
    ok(&[
        "entity-create",
        "--project-dir",
        pd,
        "--path",
        path,
        "--id",
        "parent783",
        "--name",
        "Parent",
        "--components",
        "[{\"type_id\":\"editor.Transform2D\",\"values\":{\"translation\":{\"x\":100,\"y\":50},\"rotation\":3.141592653589793,\"scale\":{\"x\":3,\"y\":3}}}]",
    ]);
    ok(&[
        "entity-create",
        "--project-dir",
        pd,
        "--path",
        path,
        "--id",
        "child783",
        "--name",
        "Child",
        "--components",
        "[{\"type_id\":\"editor.Transform2D\",\"values\":{\"translation\":{\"x\":20,\"y\":0},\"rotation\":0,\"scale\":{\"x\":1,\"y\":1}}}]",
    ]);
    let reparented = ok(&[
        "entity-reparent",
        "--project-dir",
        pd,
        "--path",
        path,
        "--id",
        "child783",
        "--new-parent",
        "parent783",
    ]);
    assert_eq!(reparented["entity"]["parent"], json!("parent783"));
    reparented["revision"]
        .as_str()
        .expect("revision")
        .to_string()
}

#[test]
fn entity_get_and_set_field_parity_under_transformed_parent() {
    let dir = TempDir::new("parity");
    let path = create_scene(dir.path());
    let pd = dir.path().to_str().unwrap();
    let reparent_revision = parent_child(pd, &path);

    // entity.get reads back the stored LOCAL values, untouched by
    // the parent's rotation/scale — the same values the Inspector
    // translation fields show and edit.
    let child = entity_get(pd, &path, "child783");
    let values = transform_values(&child);
    assert_eq!(values["translation"]["x"], json!(20));
    assert_eq!(values["translation"]["y"], json!(0));
    assert_eq!(values["rotation"], json!(0));

    // The GUI canvas drag for the world gesture "child origin →
    // (130,50)" inverts through the parent affine and stores own
    // (-10,0): S⁻¹·R(π)⁻¹·((130,50)-(100,50)) = (1/3)·(-30,0).
    // component.set_field must store exactly that pair.
    let set_x = ok(&[
        "component-set-field",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--entity-id",
        "child783",
        "--type-id",
        "editor.Transform2D",
        "--field-path",
        "translation.x",
        "--value",
        "-10",
    ]);
    assert_eq!(set_x["old_value"], json!(20));
    let set_y = ok(&[
        "component-set-field",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--entity-id",
        "child783",
        "--type-id",
        "editor.Transform2D",
        "--field-path",
        "translation.y",
        "--value",
        "0",
    ]);
    assert_eq!(set_y["old_value"], json!(0));
    // Revisions are content-addressed: the x write changed the
    // document (revision moved past the reparent revision), while
    // the y write was a no-op (0 over 0) and the revision did not
    // advance — exactly one content change for the gesture's pair.
    assert_ne!(set_x["revision"], json!(reparent_revision));
    assert_eq!(set_y["revision"], set_x["revision"]);

    // entity.get now reads the GUI-drag stored pair back verbatim.
    let child = entity_get(pd, &path, "child783");
    let values = transform_values(&child);
    assert_eq!(values["translation"]["x"], json!(-10));
    assert_eq!(values["translation"]["y"], json!(0));

    // Composing the stored own pair through the parent affine by
    // hand reproduces the world point the gesture targeted:
    // (100,50) + R(π)·S(3)·(-10,0) = (100,50) + (30,0) = (130,50).
    let parent = entity_get(pd, &path, "parent783");
    let pv = transform_values(&parent);
    let (px, py) = (
        pv["translation"]["x"].as_f64().unwrap(),
        pv["translation"]["y"].as_f64().unwrap(),
    );
    let rot = pv["rotation"].as_f64().unwrap();
    let (psx, psy) = (
        pv["scale"]["x"].as_f64().unwrap(),
        pv["scale"]["y"].as_f64().unwrap(),
    );
    let (ox, oy) = (
        values["translation"]["x"].as_f64().unwrap(),
        values["translation"]["y"].as_f64().unwrap(),
    );
    let world_x = px + rot.cos() * (psx * ox) - rot.sin() * (psy * oy);
    let world_y = py + rot.sin() * (psx * ox) + rot.cos() * (psy * oy);
    assert!((world_x - 130.0).abs() < 1e-9, "world x = {world_x}");
    assert!((world_y - 50.0).abs() < 1e-9, "world y = {world_y}");

    // The parent's own stored values were never touched.
    let parent = entity_get(pd, &path, "parent783");
    let pv = transform_values(&parent);
    assert_eq!(pv["translation"]["x"], json!(100));
    assert_eq!(pv["translation"]["y"], json!(50));
}

#[test]
fn writes_on_deleted_entity_reject_typed_without_mutating() {
    let dir = TempDir::new("deleted");
    let path = create_scene(dir.path());
    let pd = dir.path().to_str().unwrap();
    parent_child(pd, &path);

    ok(&[
        "entity-delete",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--id",
        "child783",
    ]);

    // entity.get on the deleted entity: typed not_found.
    let (code, envelope) = err(&[
        "entity-get",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--id",
        "child783",
    ]);
    assert_eq!(code, 3);
    assert_eq!(envelope["error"]["code"], json!("not_found"));

    // component.set_field on the deleted entity: typed not_found,
    // nothing written (no resurrection, no partial field).
    let (code, envelope) = err(&[
        "component-set-field",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--entity-id",
        "child783",
        "--type-id",
        "editor.Transform2D",
        "--field-path",
        "translation.x",
        "--value",
        "5",
    ]);
    assert_eq!(code, 3);
    assert_eq!(envelope["error"]["code"], json!("not_found"));

    // component-add on the deleted entity: same typed rejection —
    // the add-component route must never report success for an
    // entity the document does not hold (AC3).
    let (code, envelope) = err(&[
        "component-add",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--entity-id",
        "child783",
        "--type-id",
        "editor.Sprite2D",
        "--values",
        "{}",
    ]);
    assert_eq!(code, 3);
    assert_eq!(envelope["error"]["code"], json!("not_found"));

    // The document still holds exactly the parent, unchanged.
    let listed = ok(&["entity-list", "--project-dir", pd, "--path", &path]);
    assert_eq!(listed["count"], json!(1));
    let parent = entity_get(pd, &path, "parent783");
    let pv = transform_values(&parent);
    assert_eq!(pv["translation"]["x"], json!(100));
    assert_eq!(pv["translation"]["y"], json!(50));
}

#[test]
fn mistyped_set_field_rejects_without_writing() {
    let dir = TempDir::new("mistyped");
    let path = create_scene(dir.path());
    let pd = dir.path().to_str().unwrap();
    parent_child(pd, &path);

    // TASK-572 shared policy on the CLI route: a string written to
    // the numeric translation.x rejects typed (invalid_input) and
    // the stored document keeps the previous value.
    let (code, envelope) = err(&[
        "component-set-field",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--entity-id",
        "child783",
        "--type-id",
        "editor.Transform2D",
        "--field-path",
        "translation.x",
        "--value",
        "\"abc\"",
    ]);
    assert_eq!(code, 5);
    assert_eq!(envelope["error"]["code"], json!("invalid_input"));

    let child = entity_get(pd, &path, "child783");
    let values = transform_values(&child);
    assert_eq!(values["translation"]["x"], json!(20));
    assert_eq!(values["translation"]["y"], json!(0));
}
