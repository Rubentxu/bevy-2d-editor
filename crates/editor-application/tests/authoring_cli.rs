//! TASK-192: integration tests against the real `editor-scene-cli`
//! binary for the semantic authoring operations (entities,
//! components, instances, Scene Assets, binary import, tile
//! paint/erase). No browser: the CLI is the contract surface the TS
//! SDK consumes. Covered: GUI-parity success semantics (schema
//! defaults, material keys, reparent-on-delete, remove no-op),
//! discriminated error equivalents (not_found / already_exists /
//! invalid_input / revision_conflict with their exit codes), and
//! persistence proven by reopening through `open`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Unique temp directory, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-authoring-{tag}-{}-{n}-{nanos}",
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

#[test]
fn entity_lifecycle_defaults_and_errors() {
    let dir = TempDir::new("lifecycle");
    let path = create_scene(dir.path());
    let pd = dir.path().to_str().unwrap();

    // Create with an empty-values Transform2D: schema defaults materialize.
    let created = ok(&[
        "entity-create",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--id",
        "hero",
        "--name",
        "Hero",
        "--components",
        "[{\"type_id\":\"editor.Transform2D\",\"values\":{}}]",
    ]);
    let translation = &created["entity"]["components"][0]["values"]["translation"];
    assert_eq!(translation["x"], json!(0.0));
    assert_eq!(translation["y"], json!(0.0));

    // Duplicate id -> already_exists (exit 4).
    let (code, envelope) = err(&[
        "entity-create",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--id",
        "hero",
        "--name",
        "Again",
    ]);
    assert_eq!(code, 4);
    assert_eq!(envelope["error"]["code"], json!("already_exists"));

    // Sprite2D add materializes material-preset keys (GUI TASK-58 parity).
    let added = ok(&[
        "component-add",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--entity-id",
        "hero",
        "--type-id",
        "editor.Sprite2D",
        "--values",
        "{\"asset\":\"hero.png\"}",
    ]);
    let values = &added["component"]["values"];
    assert_eq!(values["material_preset"], json!("None"));
    assert!(values["material_intensity"].is_number());

    // Unknown component type -> invalid_input (exit 5).
    let (code, envelope) = err(&[
        "component-add",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--entity-id",
        "hero",
        "--type-id",
        "editor.Nope",
    ]);
    assert_eq!(code, 5);
    assert_eq!(envelope["error"]["code"], json!("invalid_input"));

    // Set-field on a missing entity -> not_found (exit 3).
    let (code, envelope) = err(&[
        "component-set-field",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--entity-id",
        "ghost",
        "--type-id",
        "editor.Transform2D",
        "--field-path",
        "translation.x",
        "--value",
        "1",
    ]);
    assert_eq!(code, 3);
    assert_eq!(envelope["error"]["code"], json!("not_found"));

    // Set-field on a missing field -> invalid_input (exit 5).
    let (code, _) = err(&[
        "component-set-field",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--entity-id",
        "hero",
        "--type-id",
        "editor.Transform2D",
        "--field-path",
        "translation.z",
        "--value",
        "1",
    ]);
    assert_eq!(code, 5);

    // Dotted set works and reports the old value.
    let set = ok(&[
        "component-set-field",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--entity-id",
        "hero",
        "--type-id",
        "editor.Transform2D",
        "--field-path",
        "translation.x",
        "--value",
        "42",
    ]);
    assert_eq!(set["old_value"], json!(0.0));

    // Rename keeps the id; the edit is visible through entity-get.
    ok(&[
        "entity-create",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--id",
        "cape",
        "--name",
        "Cape",
    ]);
    ok(&[
        "entity-reparent",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--id",
        "cape",
        "--new-parent",
        "hero",
    ]);
    let renamed = ok(&[
        "entity-rename",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--id",
        "hero",
        "--new-name",
        "HeroPrime",
    ]);
    assert_eq!(renamed["entity"]["name"], json!("HeroPrime"));
    assert_eq!(renamed["entity"]["id"], json!("hero"));

    // Delete reparents children to root (GUI processor parity).
    ok(&[
        "entity-delete",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--id",
        "hero",
    ]);
    let cape = ok(&[
        "entity-get",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--id",
        "cape",
    ]);
    assert!(cape["entity"].get("parent").is_none());

    // Gone entity -> not_found.
    let (code, _) = err(&[
        "entity-get",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--id",
        "hero",
    ]);
    assert_eq!(code, 3);
}

#[test]
fn reparent_cycle_and_remove_noop() {
    let dir = TempDir::new("cycle");
    let path = create_scene(dir.path());
    let pd = dir.path().to_str().unwrap();
    for id in ["a", "b"] {
        ok(&[
            "entity-create",
            "--project-dir",
            pd,
            "--path",
            &path,
            "--id",
            id,
            "--name",
            id,
        ]);
    }
    ok(&[
        "entity-reparent",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--id",
        "b",
        "--new-parent",
        "a",
    ]);
    // a under b would cycle -> invalid_input (exit 5), nothing written.
    let (code, envelope) = err(&[
        "entity-reparent",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--id",
        "a",
        "--new-parent",
        "b",
    ]);
    assert_eq!(code, 5);
    assert_eq!(envelope["error"]["code"], json!("invalid_input"));
    let a = ok(&[
        "entity-get",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--id",
        "a",
    ]);
    assert!(a["entity"].get("parent").is_none());

    // Removing an absent component is a successful no-op (GUI parity).
    let removed = ok(&[
        "component-remove",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--entity-id",
        "a",
        "--type-id",
        "editor.Sprite2D",
    ]);
    assert_eq!(removed["removed"], json!(false));
}

#[test]
fn stale_expected_revision_conflicts() {
    let dir = TempDir::new("conflict");
    let path = create_scene(dir.path());
    let pd = dir.path().to_str().unwrap();
    let before = ok(&["get", "--project-dir", pd, "--path", &path]);
    let stale = before["revision"].as_str().unwrap().to_string();

    let created = ok(&[
        "entity-create",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--id",
        "first",
        "--name",
        "First",
    ]);
    // A writer holding the pre-create revision loses; nothing is written.
    let (code, envelope) = err(&[
        "entity-create",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--id",
        "second",
        "--name",
        "Second",
        "--expected-revision",
        &stale,
    ]);
    assert_eq!(code, 4);
    assert_eq!(envelope["error"]["code"], json!("revision_conflict"));
    assert_eq!(
        envelope["error"]["actual_revision"],
        json!(created["revision"].as_str().unwrap())
    );
    let (code, _) = err(&[
        "entity-get",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--id",
        "second",
    ]);
    assert_eq!(code, 3);
}

#[test]
fn multi_set_field_schemas_and_scene_rename() {
    let dir = TempDir::new("multi");
    let path = create_scene(dir.path());
    let pd = dir.path().to_str().unwrap();
    for id in ["a", "b", "c"] {
        ok(&[
            "entity-create",
            "--project-dir",
            pd,
            "--path",
            &path,
            "--id",
            id,
            "--name",
            id,
            "--components",
            "[{\"type_id\":\"editor.Transform2D\",\"values\":{}}]",
        ]);
    }
    // c is not a target here; a and b own the component.
    let multi = ok(&[
        "component-set-field-multiple",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--entity-ids",
        "a,b",
        "--type-id",
        "editor.Transform2D",
        "--field-path",
        "translation.x",
        "--value",
        "9",
    ]);
    assert_eq!(multi["updated_count"], json!(2));

    let schemas = ok(&["schemas-list", "--project-dir", pd]);
    let type_ids: Vec<&str> = schemas["schemas"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|s| s["type_id"].as_str())
        .collect();
    assert!(type_ids.contains(&"editor.Transform2D"));
    assert!(type_ids.contains(&"editor.Sprite2D"));

    let listed = ok(&["entity-list", "--project-dir", pd, "--path", &path]);
    assert_eq!(listed["count"], json!(3));

    ok(&[
        "scene-rename",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--name",
        "Renamed Main",
    ]);
    let opened = ok(&["open", "--project-dir", pd, "--path", &path]);
    assert_eq!(opened["scene"]["name"], json!("Renamed Main"));
    assert_eq!(
        opened["scene"]["entities"][0]["components"][0]["values"]["translation"]["x"],
        json!(9)
    );
}

/// TASK-782: a resource whose role cannot be instantiated (role "logic")
/// is refused at instance-place with the shared domain reason, and the
/// scene is left untouched.
#[test]
fn instance_place_refuses_incompatible_role() {
    let dir = TempDir::new("role-gate");
    let scene = create_scene(dir.path());
    let pd = dir.path().to_str().unwrap();

    ok(&[
        "asset-create",
        "--project-dir",
        pd,
        "--logical-path",
        "logic/rules",
        "--role",
        "actor",
    ]);
    ok(&[
        "asset-add-entity",
        "--project-dir",
        pd,
        "--logical-path",
        "logic/rules",
        "--local-id",
        "root",
        "--name",
        "RulesRoot",
        "--components",
        "[{\"type_id\":\"editor.Transform2D\",\"values\":{}}]",
    ]);

    // Fixture: the stored body carries role "logic" (public create paths
    // only mint composable roles; the body role drives the domain gate).
    let body_path = dir.path().join("assets/logic/rules.asset.json");
    let mut body: Value = serde_json::from_slice(&std::fs::read(&body_path).unwrap()).unwrap();
    body["role"] = json!("logic");
    std::fs::write(&body_path, serde_json::to_vec(&body).unwrap()).unwrap();
    assert_eq!(
        ok(&[
            "asset-open",
            "--project-dir",
            pd,
            "--logical-path",
            "logic/rules",
        ])["role"],
        json!("logic"),
        "fixture asset carries the incompatible role"
    );

    let (code, envelope) = err(&[
        "instance-place",
        "--project-dir",
        pd,
        "--path",
        &scene,
        "--asset-ref",
        "logic/rules",
        "--translation",
        "{\"x\":1,\"y\":2}",
    ]);
    assert_eq!(code, 5);
    assert_eq!(envelope["error"]["code"], json!("invalid_input"));
    let message = envelope["error"]["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("Role 'logic' cannot be placed as a scene instance"),
        "shared domain reason, got: {message}"
    );

    // Scene unchanged: no instance was placed (empty instances are omitted).
    let opened = ok(&["open", "--project-dir", pd, "--path", &scene]);
    assert!(
        opened["scene"].get("instances").is_none() || opened["scene"]["instances"] == json!({}),
        "no instance landed in the scene: {}",
        opened["scene"]
    );
    assert_eq!(opened["entity_count"], json!(0));
}

#[test]
fn asset_import_create_place_and_tiles() {
    let dir = TempDir::new("assets");
    let scene = create_scene(dir.path());
    let pd = dir.path().to_str().unwrap();

    // Real binary import: bytes + sidecar land in the project store.
    let src = dir.path().join("hero-src.png");
    let png_bytes: &[u8] = b"\x89PNG\r\n\x1a\nfake-png-payload";
    std::fs::write(&src, png_bytes).unwrap();
    let imported = ok(&[
        "asset-import",
        "--project-dir",
        pd,
        "--from",
        src.to_str().unwrap(),
        "--name",
        "hero.png",
        "--mime-type",
        "image/png",
    ]);
    assert_eq!(imported["size_bytes"], json!(png_bytes.len()));
    assert_eq!(imported["kind"], json!("Texture"));
    let stored = std::fs::read(dir.path().join("resources/hero.png")).unwrap();
    assert_eq!(stored, png_bytes);
    let sidecar: Value = serde_json::from_slice(
        &std::fs::read(dir.path().join("resources/hero.png.meta.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(sidecar["mime_type"], json!("image/png"));
    assert_eq!(sidecar["size_bytes"], json!(png_bytes.len()));

    // Unsupported MIME writes nothing (exit 5).
    let (code, _) = err(&[
        "asset-import",
        "--project-dir",
        pd,
        "--from",
        src.to_str().unwrap(),
        "--name",
        "notes.txt",
        "--mime-type",
        "text/plain",
    ]);
    assert_eq!(code, 5);
    assert!(!dir.path().join("resources/notes.txt").exists());

    // Scene Asset create + duplicate guard.
    let asset = ok(&[
        "asset-create",
        "--project-dir",
        pd,
        "--logical-path",
        "characters/hero",
        "--role",
        "actor",
    ]);
    assert_eq!(asset["version"], json!(1));
    assert_eq!(asset["entity_count"], json!(0));
    let (code, envelope) = err(&[
        "asset-create",
        "--project-dir",
        pd,
        "--logical-path",
        "characters/hero",
        "--role",
        "actor",
    ]);
    assert_eq!(code, 4);
    assert_eq!(envelope["error"]["code"], json!("already_exists"));

    // Placing the still-empty asset hits the single-root gate (exit 5).
    let (code, envelope) = err(&[
        "instance-place",
        "--project-dir",
        pd,
        "--path",
        &scene,
        "--asset-ref",
        "characters/hero",
    ]);
    assert_eq!(code, 5);
    assert_eq!(envelope["error"]["code"], json!("invalid_input"));

    // Add the root entity, then placement succeeds with id_map.
    ok(&[
        "asset-add-entity",
        "--project-dir",
        pd,
        "--logical-path",
        "characters/hero",
        "--local-id",
        "root",
        "--name",
        "HeroRoot",
        "--components",
        "[{\"type_id\":\"editor.Transform2D\",\"values\":{}}]",
    ]);
    let placed = ok(&[
        "instance-place",
        "--project-dir",
        pd,
        "--path",
        &scene,
        "--asset-ref",
        "characters/hero",
        "--translation",
        "{\"x\":5,\"y\":6}",
    ]);
    let instance_id = placed["instance"]["instance_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(instance_id.starts_with("inst_"));
    assert_eq!(
        placed["instance"]["id_map"]["root"],
        json!(format!("{instance_id}_root"))
    );
    assert_eq!(
        placed["instance"]["instance_components"][0]["values"]["translation"]["x"],
        json!(5)
    );

    // Missing asset -> not_found (exit 3).
    let (code, _) = err(&[
        "instance-place",
        "--project-dir",
        pd,
        "--path",
        &scene,
        "--asset-ref",
        "no/such-asset",
    ]);
    assert_eq!(code, 3);

    // Instance persists and removal works exactly once.
    let opened = ok(&["open", "--project-dir", pd, "--path", &scene]);
    assert!(opened["scene"]["instances"][&instance_id].is_object());
    ok(&[
        "instance-remove",
        "--project-dir",
        pd,
        "--path",
        &scene,
        "--instance-id",
        &instance_id,
    ]);
    let (code, _) = err(&[
        "instance-remove",
        "--project-dir",
        pd,
        "--path",
        &scene,
        "--instance-id",
        &instance_id,
    ]);
    assert_eq!(code, 3);

    // Tile layer creation + paint/erase on a level asset, entirely
    // through public CLI operations (TASK-564): no TileLayer is
    // injected into the stored body by hand.
    ok(&[
        "asset-create",
        "--project-dir",
        pd,
        "--logical-path",
        "levels/demo",
        "--role",
        "level",
    ]);
    // Pure attempt first: painting before creating the layer is
    // `not_found` (exit 3) — the TASK-558 H6 hole.
    let (code, _) = err(&[
        "asset-paint-tile",
        "--project-dir",
        pd,
        "--logical-path",
        "levels/demo",
        "--layer-id",
        "ground",
        "--x",
        "3",
        "--y",
        "4",
        "--tileset-id",
        "tiles/main",
        "--local-index",
        "9",
    ]);
    assert_eq!(code, 3);

    let created = ok(&[
        "asset-create-tile-layer",
        "--project-dir",
        pd,
        "--logical-path",
        "levels/demo",
        "--layer-id",
        "ground",
        "--name",
        "Ground",
        "--tileset-id",
        "tiles/main",
    ]);
    assert_eq!(created["layer_id"], json!("ground"));
    // Duplicate layer id -> already_exists (exit 4), writes nothing.
    let (code, _) = err(&[
        "asset-create-tile-layer",
        "--project-dir",
        pd,
        "--logical-path",
        "levels/demo",
        "--layer-id",
        "ground",
        "--name",
        "Ground Again",
        "--tileset-id",
        "tiles/main",
    ]);
    assert_eq!(code, 4);

    // Paint two neighbouring cells.
    for (x, idx) in [("3", "9"), ("4", "7")] {
        ok(&[
            "asset-paint-tile",
            "--project-dir",
            pd,
            "--logical-path",
            "levels/demo",
            "--layer-id",
            "ground",
            "--x",
            x,
            "--y",
            "4",
            "--tileset-id",
            "tiles/main",
            "--local-index",
            idx,
        ]);
    }
    // Reopen (fresh read of the stored body): layer identity and
    // both cells survive the save/reopen round-trip.
    let opened_asset = ok(&[
        "asset-open",
        "--project-dir",
        pd,
        "--logical-path",
        "levels/demo",
    ]);
    let layer = &opened_asset["asset"]["layers"][0];
    assert_eq!(layer["kind"], json!("tile"));
    assert_eq!(layer["id"], json!("ground"));
    assert_eq!(layer["name"], json!("Ground"));
    assert_eq!(layer["tileset_id"], json!("tiles/main"));
    assert_eq!(layer["grid"]["3,4"]["local_index"], json!(9));
    assert_eq!(layer["grid"]["4,4"]["local_index"], json!(7));

    // Erase one cell; the neighbour must survive a reopen.
    ok(&[
        "asset-erase-tile",
        "--project-dir",
        pd,
        "--logical-path",
        "levels/demo",
        "--layer-id",
        "ground",
        "--x",
        "3",
        "--y",
        "4",
    ]);
    let reopened = ok(&[
        "asset-open",
        "--project-dir",
        pd,
        "--logical-path",
        "levels/demo",
    ]);
    assert_eq!(reopened["asset"]["layers"][0]["id"], json!("ground"));
    assert!(reopened["asset"]["layers"][0]["grid"].get("3,4").is_none());
    assert_eq!(
        reopened["asset"]["layers"][0]["grid"]["4,4"]["local_index"],
        json!(7)
    );
    // Erasing an empty cell -> not_found (exit 3).
    let (code, _) = err(&[
        "asset-erase-tile",
        "--project-dir",
        pd,
        "--logical-path",
        "levels/demo",
        "--layer-id",
        "ground",
        "--x",
        "3",
        "--y",
        "4",
    ]);
    assert_eq!(code, 3);

    // Catalog listing derives from stored bodies.
    let listed = ok(&["asset-list", "--project-dir", pd]);
    let paths: Vec<&str> = listed["assets"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["logical_path"].as_str())
        .collect();
    assert!(paths.contains(&"characters/hero"));
    assert!(paths.contains(&"levels/demo"));
}

/// TASK-506: the CLI rejects a duplicate component high with the
/// shared cardinality cause (`invalid_input`, domain message) and
/// writes nothing — the same rule the GUI processor enforces.
#[test]
fn duplicate_component_high_rejected_and_unchanged() {
    let dir = TempDir::new("dup-high");
    let path = create_scene(dir.path());
    let pd = dir.path().to_str().unwrap();

    ok(&[
        "entity-create",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--id",
        "hero",
        "--name",
        "Hero",
        "--components",
        "[{\"type_id\":\"editor.Transform2D\",\"values\":{}}]",
    ]);

    // Second copy of an owned type -> invalid_input (exit 5) with
    // the processor's DuplicateComponent message verbatim.
    let (code, envelope) = err(&[
        "component-add",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--entity-id",
        "hero",
        "--type-id",
        "editor.Transform2D",
        "--values",
        "{}",
    ]);
    assert_eq!(code, 5);
    assert_eq!(envelope["error"]["code"], json!("invalid_input"));
    let message = envelope["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("Duplicate component 'editor.Transform2D' on entity hero"),
        "cause must name entity and type: {message}"
    );

    // An entity born with a repeated type in its list rejects too.
    let (code, envelope) = err(&[
        "entity-create",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--id",
        "twice",
        "--name",
        "Twice",
        "--components",
        "[{\"type_id\":\"editor.Sprite2D\",\"values\":{}},{\"type_id\":\"editor.Sprite2D\",\"values\":{}}]",
    ]);
    assert_eq!(code, 5);
    assert_eq!(envelope["error"]["code"], json!("invalid_input"));

    // Nothing was written by either rejection.
    let hero = ok(&[
        "entity-get",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--id",
        "hero",
    ]);
    assert_eq!(hero["entity"]["components"].as_array().unwrap().len(), 1);
    let (code, _) = err(&[
        "entity-get",
        "--project-dir",
        pd,
        "--path",
        &path,
        "--id",
        "twice",
    ]);
    assert_eq!(code, 3);
}
