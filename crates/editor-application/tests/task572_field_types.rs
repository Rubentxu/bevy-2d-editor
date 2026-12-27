//! TASK-572: field-value type validation on every
//! `SetComponentField` surface.
//!
//! The shared policy lives in `editor_model::schema::
//! validate_field_value` (schema-declared types only). This matrix
//! drives it through the three real routes that bypassed the GUI's
//! inline validation (TASK-540):
//! - the native authoring service (`set_component_field` and
//!   `set_component_field_on_multiple`, backing CLI/MCP/SDK),
//! - the GUI command processor (`editor-bevy`, backing the live
//!   session and WebMCP) with the builtin registry installed,
//! - the `editor-scene-cli` binary argv path, where a negative
//!   JSON number used to die as `unexpected argument '-3'`.
//!
//! Matrix: non-numeric into numeric fields, malformed bool/enum,
//! constraint breach → typed rejection, stored document and
//! revision untouched (also atomically for multi-edit); legitimate
//! negatives accepted and persisted; undeclared keys stay editable;
//! an unknown CLI flag still errors.

use std::path::{Path, PathBuf};
use std::process::Command as ProcCommand;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::scene_service::{SceneService, SemanticError};
use editor_bevy::processor;
use editor_model::command::{Command, CommandError};
use editor_model::component::ComponentInstance;
use editor_model::document::{Entity, SceneDocument};
use editor_model::ids::{LocalId, StableId};
use editor_model::schema::ComponentTypeId;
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
            "bevy2d-task572-{tag}-{}-{n}-{nanos}",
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

fn tid(raw: &str) -> ComponentTypeId {
    ComponentTypeId::new(raw)
}

fn comp(type_id: &str, values: Value) -> ComponentInstance {
    ComponentInstance {
        type_id: tid(type_id),
        values,
    }
}

fn entity(id: &str, components: Vec<ComponentInstance>) -> Entity {
    Entity {
        id: StableId::new(id),
        local_id: LocalId::new(id),
        name: id.to_string(),
        parent: None,
        components,
        extension_data: Default::default(),
    }
}

fn transform() -> ComponentInstance {
    comp(
        "editor.Transform2D",
        json!({
            "translation": {"x": 1.0, "y": 2.0},
            "rotation": 0.0,
            "scale": {"x": 1.0, "y": 1.0},
        }),
    )
}

fn fixture_doc() -> SceneDocument {
    let mut doc = SceneDocument::default();
    doc.scene_id = "main".to_string();
    doc.name = "Main".to_string();
    doc.entities = vec![
        entity("hero", vec![transform()]),
        entity("sidekick", vec![transform()]),
        entity(
            "sprite",
            vec![comp(
                "editor.Sprite2D",
                json!({
                    "asset": "hero.png",
                    "color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0},
                    "anchor": "Center",
                    "material_preset": "None",
                    "material_intensity": 0.85,
                }),
            )],
        ),
        entity(
            "toggle",
            vec![comp("editor.Visible", json!({"visible": true}))],
        ),
        entity(
            "patrol",
            vec![comp(
                "game.EnemyPatrol",
                json!({"speed": 60.0, "patrol_range": 150.0}),
            )],
        ),
    ];
    doc
}

const SCENE: &str = "scenes/main.scene.json";

fn seed_scene(dir: &Path, doc: &SceneDocument) {
    let abs = dir.join(SCENE);
    std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
    let mut text = serde_json::to_string_pretty(doc).expect("serializes");
    text.push('\n');
    std::fs::write(abs, text).unwrap();
}

fn stored(service: &SceneService) -> SceneDocument {
    service.open(SCENE).unwrap().1
}

fn component_value<'a>(doc: &'a SceneDocument, entity_id: &str, type_id: &str) -> &'a Value {
    let entity = doc
        .entities
        .iter()
        .find(|e| e.id.as_str() == entity_id)
        .expect("entity exists");
    let component = entity
        .components
        .iter()
        .find(|c| c.type_id.as_str() == type_id)
        .expect("component exists");
    &component.values
}

/// Service route: mistyped writes reject typed with the policy
/// cause verbatim and mutate nothing; negatives and declared-type
/// writes persist.
#[test]
fn authoring_rejects_mistyped_values_without_mutating() {
    let dir = TempDir::new("service");
    let service = SceneService::open_project(dir.path()).unwrap();
    let doc = fixture_doc();
    seed_scene(dir.path(), &doc);
    let revision_before = service.get(SCENE).unwrap().revision;

    let cases: Vec<(&str, &str, &str, Value, &str)> = vec![
        // (entity, type, field_path, value, expected cause fragment)
        (
            "hero",
            "editor.Transform2D",
            "rotation",
            json!("abc"),
            "expected a number, got string \"abc\"",
        ),
        (
            "hero",
            "editor.Transform2D",
            "translation.x",
            json!("abc"),
            "expected a number",
        ),
        (
            "hero",
            "editor.Transform2D",
            "translation",
            json!({"x": "a", "y": 1}),
            "expected a number",
        ),
        (
            "hero",
            "editor.Transform2D",
            "rotation",
            Value::Null,
            "expected a number, got null",
        ),
        (
            "toggle",
            "editor.Visible",
            "visible",
            json!("yes"),
            "expected a boolean",
        ),
        (
            "sprite",
            "editor.Sprite2D",
            "color.r",
            json!("red"),
            "expected a number",
        ),
        (
            "sprite",
            "editor.Sprite2D",
            "asset",
            json!(5),
            "expected a string",
        ),
        // Declared constraint breach: EnemyPatrol.speed has Min(0).
        (
            "patrol",
            "game.EnemyPatrol",
            "speed",
            json!(-1),
            "expected a number >= 0",
        ),
    ];
    for (entity_id, type_id, field_path, value, fragment) in &cases {
        let err = service
            .set_component_field(
                SCENE,
                entity_id,
                &tid(type_id),
                field_path,
                value.clone(),
                None,
            )
            .unwrap_err();
        assert_eq!(err.code().as_str(), "invalid_input", "{field_path}");
        assert!(
            matches!(&err, SemanticError::InvalidInput(_)),
            "{field_path}: {err:?}"
        );
        assert!(
            err.message().contains(fragment),
            "{field_path}: cause {:?} must contain {fragment:?}",
            err.message()
        );
        assert_eq!(
            service.get(SCENE).unwrap().revision,
            revision_before,
            "{field_path}: rejection must not move the revision"
        );
    }
    // Nothing landed anywhere.
    assert_eq!(
        serde_json::to_value(stored(&service)).unwrap(),
        serde_json::to_value(&doc).unwrap()
    );

    // A missing field keeps its existing cause ahead of type checks.
    let err = service
        .set_component_field(
            SCENE,
            "hero",
            &tid("editor.Transform2D"),
            "translation.z",
            json!("abc"),
            None,
        )
        .unwrap_err();
    assert!(
        err.message().starts_with("Field not found: translation.z"),
        "{}",
        err.message()
    );

    // Legitimate negatives and boundary values persist.
    let (_, old) = service
        .set_component_field(
            SCENE,
            "hero",
            &tid("editor.Transform2D"),
            "rotation",
            json!(-3),
            None,
        )
        .unwrap();
    assert_eq!(old, json!(0.0));
    service
        .set_component_field(
            SCENE,
            "hero",
            &tid("editor.Transform2D"),
            "translation.x",
            json!(-3),
            None,
        )
        .unwrap();
    service
        .set_component_field(
            SCENE,
            "patrol",
            &tid("game.EnemyPatrol"),
            "speed",
            json!(0),
            None,
        )
        .unwrap();
    let after = stored(&service);
    assert_eq!(
        component_value(&after, "hero", "editor.Transform2D")["rotation"],
        json!(-3)
    );
    assert_eq!(
        component_value(&after, "hero", "editor.Transform2D")["translation"]["x"],
        json!(-3)
    );
    assert_eq!(
        component_value(&after, "patrol", "game.EnemyPatrol")["speed"],
        json!(0)
    );

    // Undeclared keys (Sprite2D material presets) stay editable
    // with any shape — the policy invents no rule for them.
    service
        .set_component_field(
            SCENE,
            "sprite",
            &tid("editor.Sprite2D"),
            "material_intensity",
            json!("high"),
            None,
        )
        .unwrap();
    assert_eq!(
        component_value(&stored(&service), "sprite", "editor.Sprite2D")["material_intensity"],
        json!("high")
    );
}

/// Multi-edit route: one mistyped shared value rejects the whole
/// operation; no owner's field changes.
#[test]
fn authoring_multiple_rejects_atomically_on_mistyped_value() {
    let dir = TempDir::new("multiple");
    let service = SceneService::open_project(dir.path()).unwrap();
    seed_scene(dir.path(), &fixture_doc());
    let revision_before = service.get(SCENE).unwrap().revision;

    let err = service
        .set_component_field_on_multiple(
            SCENE,
            &["hero".to_string(), "sidekick".to_string()],
            &tid("editor.Transform2D"),
            "rotation",
            json!("abc"),
            None,
        )
        .unwrap_err();
    assert_eq!(err.code().as_str(), "invalid_input");
    assert!(
        err.message().contains("expected a number"),
        "{}",
        err.message()
    );
    assert_eq!(service.get(SCENE).unwrap().revision, revision_before);
    let after = stored(&service);
    for id in ["hero", "sidekick"] {
        assert_eq!(
            component_value(&after, id, "editor.Transform2D")["rotation"],
            json!(0.0),
            "{id} must be untouched"
        );
    }

    // A well-typed (negative) shared value still fans out.
    let (_, updated) = service
        .set_component_field_on_multiple(
            SCENE,
            &["hero".to_string(), "sidekick".to_string()],
            &tid("editor.Transform2D"),
            "rotation",
            json!(-3),
            None,
        )
        .unwrap();
    assert_eq!(updated, 2);
    let after = stored(&service);
    for id in ["hero", "sidekick"] {
        assert_eq!(
            component_value(&after, id, "editor.Transform2D")["rotation"],
            json!(-3)
        );
    }
}

/// Processor route (GUI/WebMCP frontier): with the builtin
/// registry installed, `apply` (validate-first) rejects the same
/// mistyped write with the identical policy cause, and accepts
/// negatives.
#[test]
fn processor_rejects_same_mistyped_write_with_same_cause() {
    editor_bevy::schema::__test_only::register_builtins();
    let mut doc = fixture_doc();

    let bad = Command::SetComponentField {
        entity_id: StableId::new("hero"),
        type_id: tid("editor.Transform2D"),
        field_path: "rotation".to_string(),
        value: json!("abc"),
    };
    let err = processor::apply(&mut doc, &bad).unwrap_err();
    assert!(
        matches!(&err, CommandError::InvalidArgument(msg) if msg.contains("expected a number")),
        "processor must reject typed InvalidArgument, got {err:?}"
    );
    assert_eq!(
        component_value(&doc, "hero", "editor.Transform2D")["rotation"],
        json!(0.0)
    );

    // Cause parity with the native service surfaces.
    let dir = TempDir::new("parity");
    let service = SceneService::open_project(dir.path()).unwrap();
    seed_scene(dir.path(), &fixture_doc());
    let native_err = service
        .set_component_field(
            SCENE,
            "hero",
            &tid("editor.Transform2D"),
            "rotation",
            json!("abc"),
            None,
        )
        .unwrap_err();
    assert_eq!(
        native_err.message(),
        err.to_string().replace("Invalid argument: ", "")
    );

    let good = Command::SetComponentField {
        entity_id: StableId::new("hero"),
        type_id: tid("editor.Transform2D"),
        field_path: "translation.x".to_string(),
        value: json!(-3),
    };
    processor::apply(&mut doc, &good).unwrap();
    assert_eq!(
        component_value(&doc, "hero", "editor.Transform2D")["translation"]["x"],
        json!(-3)
    );

    // Multi-edit through the processor: mistyped shared value
    // rejects before applying to any destination.
    let bad_multi = Command::SetComponentFieldOnMultiple {
        entity_ids: vec![StableId::new("hero"), StableId::new("sidekick")],
        type_id: tid("editor.Transform2D"),
        field_path: "rotation".to_string(),
        value: json!("abc"),
    };
    let err = processor::apply(&mut doc, &bad_multi).unwrap_err();
    assert!(
        matches!(&err, CommandError::InvalidArgument(msg) if msg.contains("expected a number")),
        "got {err:?}"
    );
    assert_eq!(
        component_value(&doc, "sidekick", "editor.Transform2D")["rotation"],
        json!(0.0)
    );
}

// ───── CLI binary route (argv) ─────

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

fn run_cli(args: &[&str]) -> std::process::Output {
    ProcCommand::new(binary())
        .args(args)
        .output()
        .expect("spawn cli")
}

fn cli_ok(args: &[&str]) -> Value {
    let out = run_cli(args);
    assert_eq!(
        out.status.code(),
        Some(0),
        "expected success for {args:?}, stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("stdout is JSON")
}

#[test]
fn cli_accepts_negative_values_and_rejects_mistyped_without_mutating() {
    let dir = TempDir::new("cli");
    let pd = dir.path().to_str().unwrap();
    cli_ok(&[
        "create",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--scene-id",
        "main",
        "--name",
        "Main",
    ]);
    cli_ok(&[
        "entity-create",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--id",
        "hero",
        "--name",
        "Hero",
        "--components",
        "[{\"type_id\":\"editor.Transform2D\",\"values\":{}}]",
    ]);

    let set_field = |value: &str| -> Vec<String> {
        vec![
            "component-set-field".to_string(),
            "--project-dir".to_string(),
            pd.to_string(),
            "--path".to_string(),
            SCENE.to_string(),
            "--entity-id".to_string(),
            "hero".to_string(),
            "--type-id".to_string(),
            "editor.Transform2D".to_string(),
            "--field-path".to_string(),
            "translation.x".to_string(),
            "--value".to_string(),
            value.to_string(),
        ]
    };
    let stored_x = |dir: &Path| -> Value {
        let text = std::fs::read_to_string(dir.join(SCENE)).unwrap();
        let doc: Value = serde_json::from_str(&text).unwrap();
        doc["entities"][0]["components"][0]["values"]["translation"]["x"].clone()
    };

    // Bare negative argv token: accepted now (TASK-572 H5).
    let out = cli_ok(
        &set_field("-3")
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
    );
    assert_eq!(out["ok"], json!(true));
    assert_eq!(stored_x(dir.path()), json!(-3));

    // Negative float and attached `--value=-3.5` shape too.
    cli_ok(
        &set_field("-3.5")
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
    );
    assert_eq!(stored_x(dir.path()), json!(-3.5));
    let mut attached = set_field("-3");
    attached.pop(); // "-3"
    attached.pop(); // "--value"
    attached.push("--value=-3".to_string());
    cli_ok(&attached.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(stored_x(dir.path()), json!(-3));

    // Non-numeric JSON string into the numeric leaf: typed
    // invalid_input (exit 5), stored value untouched.
    let out = run_cli(
        &set_field("\"abc\"")
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
    );
    assert_eq!(out.status.code(), Some(5));
    let envelope: Value = serde_json::from_slice(&out.stderr).expect("stderr is JSON envelope");
    assert_eq!(envelope["error"]["code"], json!("invalid_input"));
    assert!(
        envelope["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("expected a number"),
        "{envelope}"
    );
    assert_eq!(stored_x(dir.path()), json!(-3));

    // An unknown flag is still an argv error (exit 2, clap text),
    // not silently swallowed as a value.
    let mut args = set_field("-3");
    args.push("--bogus".to_string());
    args.push("1".to_string());
    let out = run_cli(&args.iter().map(String::as_str).collect::<Vec<_>>());
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("unexpected argument '--bogus'"), "{stderr}");
    assert_eq!(stored_x(dir.path()), json!(-3));
}
