//! TASK-172: integration tests against the real `editor-scene-cli`
//! binary (not library calls). Covers create/save/reopen/query from a
//! native project directory, round-trip with the web store format
//! (`editor-storage-web` in-memory store holding the same editor JSON
//! bytes), and the revision-conflict path proving a stale save never
//! loses the stored scene.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_model::ids::{LocalId, StableId};
use editor_model::ports::ProjectStore as _;
use editor_model::{ComponentInstance, Entity, SceneDocument};
use editor_storage_web::InMemoryProjectStore;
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
            "bevy2d-scene-cli-{tag}-{}-{n}-{nanos}",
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

/// Locate the compiled binary: Cargo sets `CARGO_BIN_EXE_<name>` for
/// integration tests of the owning crate; fall back to the sibling of
/// the test executable's directory (target/<profile>/).
fn binary() -> PathBuf {
    if let Some(p) = option_env!("CARGO_BIN_EXE_editor-scene-cli") {
        return PathBuf::from(p);
    }
    if let Some(p) = option_env!("CARGO_BIN_EXE_editor_scene_cli") {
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
        .expect("spawn editor-scene-cli")
}

fn stdout_json(output: &Output) -> Value {
    assert_eq!(
        output.status.code(),
        Some(0),
        "expected success, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "stderr must stay clean on success"
    );
    serde_json::from_slice(&output.stdout).expect("stdout is one JSON object")
}

fn stderr_json(output: &Output) -> Value {
    assert!(
        output.stdout.is_empty(),
        "stdout must stay clean on failure"
    );
    serde_json::from_slice(&output.stderr).expect("stderr is one JSON object")
}

fn scene_with_entity(name: &str, entity_name: &str) -> SceneDocument {
    let mut extension_data = BTreeMap::new();
    extension_data.insert("task172_probe".to_string(), json!(true));
    SceneDocument {
        version: "0.1".to_string(),
        scene_id: "scene-main".to_string(),
        name: name.to_string(),
        entities: vec![Entity {
            id: StableId::new("ent_hero"),
            local_id: LocalId::new("ent_hero"),
            name: entity_name.to_string(),
            parent: None,
            components: vec![ComponentInstance {
                type_id: editor_model::schema::ComponentTypeId::new("editor.Transform2D"),
                values: json!({ "translation": { "x": 1.0, "y": 2.0 } }),
            }],
            extension_data: BTreeMap::new(),
        }],
        instances: BTreeMap::new(),
        extension_data,
    }
}

/// Write `doc` as a JSON input file outside the project and return its path.
fn write_input(dir: &Path, file: &str, doc: &SceneDocument) -> PathBuf {
    let path = dir.join(file);
    std::fs::write(&path, serde_json::to_string_pretty(doc).unwrap()).unwrap();
    path
}

#[test]
fn create_open_get_list_and_save_roundtrip() {
    let tmp = TempDir::new("roundtrip");
    let project = tmp.path().join("project");
    let scene_path = "scenes/main.scene.json";

    let created = run(&[
        "create",
        "--project-dir",
        project.to_str().unwrap(),
        "--path",
        scene_path,
        "--scene-id",
        "scene-main",
        "--name",
        "Main",
    ]);
    let created = stdout_json(&created);
    assert_eq!(created["scene_id"], "scene-main");
    assert_eq!(created["name"], "Main");
    assert_eq!(created["entity_count"], 0);
    let rev0 = created["revision"].as_str().unwrap().to_string();
    assert_eq!(rev0.len(), 64, "revision is a SHA-256 hex digest");

    // Query: metadata without the document body.
    let got = run(&[
        "get",
        "--project-dir",
        project.to_str().unwrap(),
        "--path",
        scene_path,
    ]);
    let got = stdout_json(&got);
    assert_eq!(got["revision"], rev0);
    assert!(got.get("scene").is_none());

    // Reopen: full document, same revision.
    let opened = run(&[
        "open",
        "--project-dir",
        project.to_str().unwrap(),
        "--path",
        scene_path,
    ]);
    let opened = stdout_json(&opened);
    assert_eq!(opened["revision"], rev0);
    assert_eq!(opened["scene"]["name"], "Main");

    // List under the web layout prefix.
    let listed = run(&[
        "list",
        "--project-dir",
        project.to_str().unwrap(),
        "--prefix",
        "scenes/",
    ]);
    let listed = stdout_json(&listed);
    assert_eq!(listed["count"], 1);
    assert_eq!(listed["entries"][0]["path"], scene_path);

    // Save a populated scene, guarded by the revision from `open`.
    let input = write_input(tmp.path(), "v2.json", &scene_with_entity("Main", "Hero"));
    let saved = run(&[
        "save",
        "--project-dir",
        project.to_str().unwrap(),
        "--path",
        scene_path,
        "--from",
        input.to_str().unwrap(),
        "--expected-revision",
        &rev0,
    ]);
    let saved = stdout_json(&saved);
    let rev1 = saved["revision"].as_str().unwrap().to_string();
    assert_ne!(rev1, rev0);
    assert_eq!(saved["entity_count"], 1);

    // Reopen proves the saved content is what is stored now.
    let reopened = run(&[
        "open",
        "--project-dir",
        project.to_str().unwrap(),
        "--path",
        scene_path,
    ]);
    let reopened = stdout_json(&reopened);
    assert_eq!(reopened["revision"], rev1);
    assert_eq!(reopened["scene"]["entities"][0]["name"], "Hero");
    assert_eq!(reopened["scene"]["task172_probe"], true);
}

#[test]
fn native_bytes_roundtrip_through_web_store() {
    let tmp = TempDir::new("web-roundtrip");
    let project = tmp.path().join("project");
    let scene_path = "scenes/main.scene.json";

    run(&[
        "create",
        "--project-dir",
        project.to_str().unwrap(),
        "--path",
        scene_path,
        "--scene-id",
        "scene-main",
        "--name",
        "Main",
    ]);
    let input = write_input(tmp.path(), "v1.json", &scene_with_entity("Main", "Hero"));
    run(&[
        "save",
        "--project-dir",
        project.to_str().unwrap(),
        "--path",
        scene_path,
        "--from",
        input.to_str().unwrap(),
    ]);

    // Native -> web: the exact on-disk bytes are the web store format.
    let native_bytes = std::fs::read(project.join(scene_path)).unwrap();
    let web = InMemoryProjectStore::new();
    web.write(scene_path, &native_bytes, false).unwrap();
    let web_bytes = web.read(scene_path).unwrap();
    assert_eq!(web_bytes, native_bytes);
    let web_doc: SceneDocument = serde_json::from_slice(&web_bytes).unwrap();
    let native_doc: SceneDocument = serde_json::from_slice(&native_bytes).unwrap();
    assert_eq!(web_doc, native_doc);
    assert_eq!(web_doc.entities[0].name, "Hero");

    // Web -> native: bytes produced by the web store land in a project
    // directory and reopen unchanged through the CLI.
    let web2 = InMemoryProjectStore::new();
    let web_doc2 = scene_with_entity("Web Scene", "FromWeb");
    web2.write(
        "scenes/web.scene.json",
        serde_json::to_string(&web_doc2).unwrap().as_bytes(),
        false,
    )
    .unwrap();
    let exported = web2.read("scenes/web.scene.json").unwrap();
    let project2 = tmp.path().join("project2");
    std::fs::create_dir_all(project2.join("scenes")).unwrap();
    std::fs::write(project2.join("scenes/web.scene.json"), &exported).unwrap();

    let opened = run(&[
        "open",
        "--project-dir",
        project2.to_str().unwrap(),
        "--path",
        "scenes/web.scene.json",
    ]);
    let opened = stdout_json(&opened);
    assert_eq!(opened["scene"]["name"], "Web Scene");
    assert_eq!(opened["scene"]["entities"][0]["name"], "FromWeb");
    assert_eq!(opened["scene"]["task172_probe"], true);
}

#[test]
fn stale_revision_save_conflicts_without_losing_data() {
    let tmp = TempDir::new("conflict");
    let project = tmp.path().join("project");
    let scene_path = "scenes/main.scene.json";
    let pd = project.to_str().unwrap();

    let created = stdout_json(&run(&[
        "create",
        "--project-dir",
        pd,
        "--path",
        scene_path,
        "--scene-id",
        "scene-main",
    ]));
    let rev0 = created["revision"].as_str().unwrap().to_string();

    let v2 = write_input(tmp.path(), "v2.json", &scene_with_entity("Main", "Hero"));
    let saved = stdout_json(&run(&[
        "save",
        "--project-dir",
        pd,
        "--path",
        scene_path,
        "--from",
        v2.to_str().unwrap(),
        "--expected-revision",
        &rev0,
    ]));
    let rev1 = saved["revision"].as_str().unwrap().to_string();

    // A writer still holding rev0 must be refused and lose nothing.
    let v3 = write_input(tmp.path(), "v3.json", &scene_with_entity("Main", "Villain"));
    let stale = run(&[
        "save",
        "--project-dir",
        pd,
        "--path",
        scene_path,
        "--from",
        v3.to_str().unwrap(),
        "--expected-revision",
        &rev0,
    ]);
    assert_eq!(stale.status.code(), Some(4), "revision conflict exit code");
    let error = stderr_json(&stale);
    assert_eq!(error["ok"], false);
    assert_eq!(error["error"]["code"], "revision_conflict");
    assert_eq!(error["error"]["expected_revision"], rev0);
    assert_eq!(error["error"]["actual_revision"], rev1);

    // The stored scene is still v2, byte for byte.
    let reopened = stdout_json(&run(&["open", "--project-dir", pd, "--path", scene_path]));
    assert_eq!(reopened["revision"], rev1);
    assert_eq!(reopened["scene"]["entities"][0]["name"], "Hero");
}

#[test]
fn errors_are_structured_with_meaningful_exit_codes() {
    let tmp = TempDir::new("errors");
    let project = tmp.path().join("project");
    let scene_path = "scenes/main.scene.json";
    let pd = project.to_str().unwrap();

    // Missing scene -> not_found (3).
    let missing = run(&["get", "--project-dir", pd, "--path", scene_path]);
    assert_eq!(missing.status.code(), Some(3));
    assert_eq!(stderr_json(&missing)["error"]["code"], "not_found");

    // Create, then create again -> already_exists (4), original kept.
    stdout_json(&run(&[
        "create",
        "--project-dir",
        pd,
        "--path",
        scene_path,
        "--scene-id",
        "scene-main",
        "--name",
        "Original",
    ]));
    let again = run(&[
        "create",
        "--project-dir",
        pd,
        "--path",
        scene_path,
        "--scene-id",
        "scene-other",
    ]);
    assert_eq!(again.status.code(), Some(4));
    assert_eq!(stderr_json(&again)["error"]["code"], "already_exists");
    let after = stdout_json(&run(&["get", "--project-dir", pd, "--path", scene_path]));
    assert_eq!(after["name"], "Original");

    // Invalid JSON input -> invalid_input (5), stored scene untouched.
    let bad = tmp.path().join("bad.json");
    std::fs::write(&bad, "{not json").unwrap();
    let invalid = run(&[
        "save",
        "--project-dir",
        pd,
        "--path",
        scene_path,
        "--from",
        bad.to_str().unwrap(),
    ]);
    assert_eq!(invalid.status.code(), Some(5));
    assert_eq!(stderr_json(&invalid)["error"]["code"], "invalid_input");
    let after = stdout_json(&run(&["get", "--project-dir", pd, "--path", scene_path]));
    assert_eq!(after["name"], "Original");
}

#[test]
fn capabilities_command_serves_task171_inventory() {
    let out = run(&["capabilities"]);
    assert_eq!(out.status.code(), Some(0));
    let served: Value = serde_json::from_slice(&out.stdout).unwrap();
    // The CLI consumes the editor-protocol contract verbatim.
    let contract: Value = serde_json::from_str(&editor_protocol::inventory_json()).unwrap();
    assert_eq!(served, contract);
    let cli_entries: Vec<&Value> = served["capabilities"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["api"] == "editor-cli")
        .collect();
    // 6 base scene commands + 21 TASK-192 authoring operations
    // + 20 TASK-193 logic/animation operations + 2 TASK-215
    // generator discovery operations + 13 TASK-238 rigging ops
    // + 2 TASK-247 selection ops + 3 TASK-248 ChangeSet ops
    // + 2 TASK-249 discovery ops + 5 TASK-255 gallery ops
    // + 2 TASK-256 playground ops + 1 TASK-564 tile-layer op
    // (asset.create_tile_layer; pin refreshed by TASK-592 after a
    // fresh-binary served==contract count of 77). TASK-810 adds
    // `entity.templates` (78). TASK-799 adds `atlas.pack` (79):
    // the existing batch `atlas-pack` dispatch inventoried.
    // TASK-798 adds `sprite.compose_export` (80). TASK-801 adds
    // `illuminator.pack_set` (81): the existing batch
    // `illuminator-pack-set` dispatch inventoried. TASK-800 adds
    // `physics.simplify_rebake` (82). TASK-803 adds
    // `audio.render` (83): the existing `audio-render` dispatch
    // inventoried.
        // TASK-802 adds `localization.apply_batch` (84).
    // TASK-804 adds `world.generate` (85): the seeded
    // `world-generate` dispatch inventoried.
    // TASK-805 adds `screen_flow.set_transition` (86).
    assert_eq!(cli_entries.len(), 86);
    assert!(
        cli_entries
            .iter()
            .all(|e| e["status"] == "available" && e["adapter"] == "editor-application")
    );
}

/// TASK-391: a genuinely empty input file keeps its per-entry
/// importer contract — exit 0, `ok: true`, and the entry reported
/// as an `empty` error in the batch report (never a whole-call
/// failure).
#[test]
fn asset_import_batch_empty_file_keeps_per_entry_error() {
    let tmp = TempDir::new("batch-empty");
    let project = tmp.path().join("project");
    let input = tmp.path().join("input");
    std::fs::create_dir_all(&input).unwrap();
    std::fs::write(input.join("empty.png"), b"").unwrap();

    let out = stdout_json(&run(&[
        "asset-import-batch",
        "--project-dir",
        project.to_str().unwrap(),
        "--input-dir",
        input.to_str().unwrap(),
    ]));
    assert_eq!(out["ok"], json!(true));
    assert_eq!(out["command"], json!("asset-import-batch"));
    assert_eq!(out["report"]["processed"], json!(1));
    assert_eq!(out["report"]["created"], json!(0));
    assert_eq!(out["report"]["errors"], json!(1));
    let entry = &out["report"]["entries"][0];
    assert_eq!(entry["name"], json!("empty.png"));
    assert_eq!(entry["outcome"]["status"], json!("error"));
    let reason = entry["outcome"]["reason"].as_str().unwrap();
    assert!(
        reason.contains("empty.png is empty"),
        "empty-file reason must stay verbatim, got: {reason}"
    );
}

/// TASK-391: an unreadable input file is a CLI-layer IO failure,
/// not an empty entry — canonical `invalid_input` (exit 5) naming
/// the file and the OS cause, with nothing reported as a batch
/// success.
#[cfg(unix)]
#[test]
fn asset_import_batch_unreadable_file_is_invalid_input_not_empty() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = TempDir::new("batch-unreadable");
    let project = tmp.path().join("project");
    let input = tmp.path().join("input");
    std::fs::create_dir_all(&input).unwrap();
    let secret = input.join("secret.png");
    std::fs::write(&secret, b"PNGDATA").unwrap();
    std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o000)).unwrap();

    let out = run(&[
        "asset-import-batch",
        "--project-dir",
        project.to_str().unwrap(),
        "--input-dir",
        input.to_str().unwrap(),
    ]);
    // Restore permissions so TempDir cleanup can delete the file.
    let _ = std::fs::set_permissions(&secret, std::fs::Permissions::from_mode(0o644));

    assert_eq!(out.status.code(), Some(5));
    let envelope = stderr_json(&out);
    assert_eq!(envelope["ok"], json!(false));
    assert_eq!(envelope["command"], json!("asset-import-batch"));
    assert_eq!(envelope["error"]["code"], json!("invalid_input"));
    let message = envelope["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("cannot read input file"),
        "message must name the read failure, got: {message}"
    );
    assert!(
        message.contains("secret.png"),
        "message must name the unreadable file, got: {message}"
    );
    assert!(
        !message.contains("is empty"),
        "a read failure must not masquerade as an empty file, got: {message}"
    );
}

/// TASK-810: canonical entity creation templates resolve in Rust.
/// `entity-templates` announces composition + materialized defaults;
/// `entity-create --template visible` creates the GUI starter entity
/// in one call; `--template` and `--components` are mutually
/// exclusive; an unknown component schema rejects typed without any
/// partial write; and a fresh-process `entity-get` observes the same
/// components (reopen).
#[test]
fn task810_entity_templates_resolve_and_create_without_partial_writes() {
    let tmp = TempDir::new("task810");
    let project = tmp.path().join("project");
    let pd = project.to_str().unwrap();
    let scene_path = "scenes/main.scene.json";
    std::fs::create_dir_all(&project).unwrap();

    let created_scene = stdout_json(&run(&[
        "create",
        "--project-dir",
        pd,
        "--path",
        scene_path,
        "--scene-id",
        "main",
        "--name",
        "Main",
    ]));
    assert_eq!(created_scene["ok"], json!(true));

    // Composition + defaults come from the built-in schemas.
    let templates = stdout_json(&run(&["entity-templates", "--project-dir", pd]));
    assert_eq!(templates["ok"], json!(true));
    assert_eq!(templates["command"], json!("entity-templates"));
    assert_eq!(templates["count"], json!(2));
    let listed = templates["templates"].as_array().unwrap();
    let ids: Vec<&str> = listed.iter().map(|t| t["id"].as_str().unwrap()).collect();
    assert_eq!(ids, vec!["empty", "visible"]);
    let visible = listed.iter().find(|t| t["id"] == "visible").unwrap();
    let type_ids: Vec<&str> = visible["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["type_id"].as_str().unwrap())
        .collect();
    assert_eq!(type_ids, vec!["editor.Transform2D", "editor.Sprite2D"]);

    // Template create: created components equal the template exactly.
    let created = stdout_json(&run(&[
        "entity-create",
        "--project-dir",
        pd,
        "--path",
        scene_path,
        "--id",
        "starter",
        "--name",
        "Starter",
        "--template",
        "visible",
    ]));
    assert_eq!(created["ok"], json!(true));
    assert_eq!(created["entity"]["components"], visible["components"]);

    // Reopen in a fresh process: identical components.
    let reopened = stdout_json(&run(&[
        "entity-get",
        "--project-dir",
        pd,
        "--path",
        scene_path,
        "--id",
        "starter",
    ]));
    assert_eq!(reopened["entity"]["components"], visible["components"]);

    // Historical minimal contract: no template -> no components.
    let bare = stdout_json(&run(&[
        "entity-create",
        "--project-dir",
        pd,
        "--path",
        scene_path,
        "--id",
        "bare",
        "--name",
        "Bare",
    ]));
    assert_eq!(bare["entity"]["components"], json!([]));

    // Mutually exclusive inputs reject typed, writing nothing.
    let conflict = run(&[
        "entity-create",
        "--project-dir",
        pd,
        "--path",
        scene_path,
        "--id",
        "conflict",
        "--name",
        "Conflict",
        "--template",
        "visible",
        "--components",
        "[]",
    ]);
    assert_ne!(conflict.status.code(), Some(0));
    assert_eq!(
        stderr_json(&conflict)["error"]["code"],
        json!("invalid_input")
    );

    // Unknown template id rejects typed.
    let unknown = run(&[
        "entity-create",
        "--project-dir",
        pd,
        "--path",
        scene_path,
        "--id",
        "unknown",
        "--name",
        "Unknown",
        "--template",
        "nope",
    ]);
    assert_ne!(unknown.status.code(), Some(0));
    assert_eq!(
        stderr_json(&unknown)["error"]["code"],
        json!("invalid_input")
    );

    // Invalid component schema rejects before writing anything.
    let before = stdout_json(&run(&[
        "entity-list",
        "--project-dir",
        pd,
        "--path",
        scene_path,
    ]));
    let bad = run(&[
        "entity-create",
        "--project-dir",
        pd,
        "--path",
        scene_path,
        "--id",
        "ghost",
        "--name",
        "Ghost",
        "--components",
        r#"[{"type_id":"editor.Nope","values":{}}]"#,
    ]);
    assert_ne!(bad.status.code(), Some(0));
    let error = stderr_json(&bad);
    assert_eq!(error["error"]["code"], json!("invalid_input"));
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Unknown schema")
    );
    let after = stdout_json(&run(&[
        "entity-list",
        "--project-dir",
        pd,
        "--path",
        scene_path,
    ]));
    assert_eq!(after["count"], before["count"]);
    let ghost = run(&[
        "entity-get",
        "--project-dir",
        pd,
        "--path",
        scene_path,
        "--id",
        "ghost",
    ]);
    assert_ne!(ghost.status.code(), Some(0));
    assert_eq!(stderr_json(&ghost)["error"]["code"], json!("not_found"));
}
