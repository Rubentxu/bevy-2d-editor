//! TASK-506 differential cardinality contract: ONE component
//! fixture driven through every applicable native surface — the
//! GUI command processor (`editor-bevy`, the TASK-486 policy
//! owner) and the native authoring service (`editor-application`,
//! backing CLI/MCP/SDK through `scene_cli::execute`) — comparing
//! normalized snapshots, rejection causes, and persistence.
//!
//! Policy under test (TASK-486, shared since TASK-506): components
//! are singleton per `type_id` on each entity.
//! - Duplicate high (add of an owned type, or a new entity born
//!   with a repeated type) rejects typed, typed cause
//!   `DuplicateComponent` in the processor, the identical message
//!   mapped to `invalid_input` on the native surfaces, and leaves
//!   document and revision untouched.
//! - Editing a legacy document that carries duplicates rejects
//!   typed (never edits the first copy find-first).
//! - Removal reconciles one explicit copy at a time (first
//!   remaining copy per command); absent is a successful no-op.
//! - Multi-edit: the processor rejects a non-owner destination
//!   (`BatchFailed { index, UnknownSchema }`) because its GUI
//!   caller pre-filters owners; the authoring service instead
//!   pre-filters non-owners deliberately at the application layer
//!   (documented public contract) and reports the updated count.
//!   Both reject an ambiguous (duplicated) destination whole,
//!   with no partial write.
//!
//! Declared non-applicable here: the live GUI/WebMCP session
//! (wasm32 + browser; the WebMCP real lane is NOT_RUN without
//! Chrome 151) and Code Mode over MCP (authorized sandbox lane).
//! Those inherit this domain policy through the processor and
//! `scene_cli::execute` respectively; no PASS is claimed for them.

use std::path::{Path, PathBuf};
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

/// Unique temp directory, removed on drop (authoring_cli pattern).
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-cardinality-{tag}-{}-{n}-{nanos}",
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

fn transform(x: f64) -> ComponentInstance {
    ComponentInstance {
        type_id: tid("editor.Transform2D"),
        values: json!({
            "translation": {"x": x, "y": 2.0},
            "rotation": 0.0,
            "scale": {"x": 1.0, "y": 1.0},
        }),
    }
}

fn sprite(asset: &str) -> ComponentInstance {
    ComponentInstance {
        type_id: tid("editor.Sprite2D"),
        values: json!({
            "asset": asset,
            "color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0},
            "anchor": "Center",
        }),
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

/// Shared starting document: `hero` owns one Transform2D,
/// `plain` owns nothing, `legacy` carries two Sprite2D copies
/// (a pre-TASK-486 document shape, seeded raw on both sides).
fn fixture_doc() -> SceneDocument {
    let mut doc = SceneDocument::default();
    doc.scene_id = "main".to_string();
    doc.name = "Main".to_string();
    doc.entities = vec![
        entity("hero", vec![transform(1.0)]),
        entity("plain", vec![]),
        entity("solo", vec![sprite("solo.png")]),
        entity("legacy", vec![sprite("a.png"), sprite("b.png")]),
    ];
    doc
}

fn normalized(doc: &SceneDocument) -> Value {
    serde_json::to_value(doc).expect("document serializes")
}

fn sprite_assets(doc: &SceneDocument, entity_id: &str) -> Vec<Value> {
    doc.entities
        .iter()
        .find(|e| e.id.as_str() == entity_id)
        .expect("entity exists")
        .components
        .iter()
        .filter(|c| c.type_id.as_str() == "editor.Sprite2D")
        .map(|c| c.values["asset"].clone())
        .collect()
}

fn translation_x(doc: &SceneDocument, entity_id: &str) -> Value {
    let entity = doc
        .entities
        .iter()
        .find(|e| e.id.as_str() == entity_id)
        .expect("entity exists");
    let component = entity
        .components
        .iter()
        .find(|c| c.type_id.as_str() == "editor.Transform2D")
        .expect("transform present");
    component.values["translation"]["x"].clone()
}

/// Write `doc` as the stored scene file (the legacy-seeding path:
/// stored bytes are parsed, never rewritten by the service on read).
fn seed_scene(dir: &Path, path: &str, doc: &SceneDocument) {
    let abs = dir.join(path);
    std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
    let mut text = serde_json::to_string_pretty(doc).expect("serializes");
    text.push('\n');
    std::fs::write(abs, text).unwrap();
}

const SCENE: &str = "scenes/main.scene.json";

#[test]
fn duplicate_high_rejected_with_same_cause_processor_and_authoring() {
    editor_bevy::schema::__test_only::register_builtins();
    let dir = TempDir::new("dup-high");
    let service = SceneService::open_project(dir.path()).unwrap();
    let doc = fixture_doc();
    seed_scene(dir.path(), SCENE, &doc);
    let revision_before = service.get(SCENE).unwrap().revision;

    // Processor: adding an owned type rejects typed, doc unchanged.
    let mut proc_doc = doc.clone();
    let add = Command::AddComponent {
        entity_id: StableId::new("hero"),
        type_id: tid("editor.Transform2D"),
        values: json!({"translation": {"x": 9.0, "y": 9.0}}),
    };
    let proc_err = processor::apply(&mut proc_doc, &add).unwrap_err();
    assert!(
        matches!(
            &proc_err,
            CommandError::DuplicateComponent { entity_id, type_id }
                if entity_id.as_str() == "hero" && type_id.as_str() == "editor.Transform2D"
        ),
        "processor must reject typed DuplicateComponent, got {proc_err:?}"
    );
    assert_eq!(normalized(&proc_doc), normalized(&doc));

    // Authoring: same operation, compatible cause (identical
    // message, invalid_input code), revision untouched.
    let auth_err = service
        .add_component(
            SCENE,
            "hero",
            &tid("editor.Transform2D"),
            json!({"translation": {"x": 9.0, "y": 9.0}}),
            None,
        )
        .unwrap_err();
    assert_eq!(
        auth_err.message(),
        proc_err.to_string(),
        "native cause must carry the processor's typed message verbatim"
    );
    assert_eq!(
        auth_err.code().as_str(),
        "invalid_input",
        "duplicate high maps to invalid_input on native surfaces"
    );
    assert_eq!(service.get(SCENE).unwrap().revision, revision_before);
    let (_, stored) = service.open(SCENE).unwrap();
    assert_eq!(normalized(&stored), normalized(&doc));

    // Create born with a repeated type: same parity both surfaces.
    let proc_create = Command::CreateEntity {
        id: StableId::new("born-twice"),
        name: "BornTwice".to_string(),
        components: vec![sprite("a.png"), sprite("b.png")],
    };
    let proc_create_err = processor::apply(&mut proc_doc, &proc_create).unwrap_err();
    assert!(matches!(
        proc_create_err,
        CommandError::DuplicateComponent { .. }
    ));
    let auth_create_err = service
        .create_entity(
            SCENE,
            "born-twice",
            "BornTwice",
            vec![sprite("a.png"), sprite("b.png")],
            None,
        )
        .unwrap_err();
    assert_eq!(auth_create_err.message(), proc_create_err.to_string());
    assert_eq!(service.get(SCENE).unwrap().revision, revision_before);
}

#[test]
fn legacy_duplicates_reject_edits_and_reconcile_one_copy_at_a_time() {
    editor_bevy::schema::__test_only::register_builtins();
    let dir = TempDir::new("legacy");
    let service = SceneService::open_project(dir.path()).unwrap();
    let doc = fixture_doc();
    seed_scene(dir.path(), SCENE, &doc);

    // Processor: ambiguous edit rejects typed; neither copy edited.
    let mut proc_doc = doc.clone();
    let set = Command::SetComponentField {
        entity_id: StableId::new("legacy"),
        type_id: tid("editor.Sprite2D"),
        field_path: "asset".to_string(),
        value: json!("edited.png"),
    };
    let proc_err = processor::apply(&mut proc_doc, &set).unwrap_err();
    assert!(matches!(proc_err, CommandError::DuplicateComponent { .. }));
    assert_eq!(
        sprite_assets(&proc_doc, "legacy"),
        vec![json!("a.png"), json!("b.png")]
    );

    // Authoring: same rejection, same message, stored copies intact.
    let auth_err = service
        .set_component_field(
            SCENE,
            "legacy",
            &tid("editor.Sprite2D"),
            "asset",
            json!("edited.png"),
            None,
        )
        .unwrap_err();
    assert_eq!(auth_err.message(), proc_err.to_string());
    let (_, stored) = service.open(SCENE).unwrap();
    assert_eq!(
        sprite_assets(&stored, "legacy"),
        vec![json!("a.png"), json!("b.png")]
    );

    // Explicit reconciliation: one removal per command, first copy.
    let remove = Command::RemoveComponent {
        entity_id: StableId::new("legacy"),
        type_id: tid("editor.Sprite2D"),
    };
    processor::apply(&mut proc_doc, &remove).unwrap();
    assert_eq!(sprite_assets(&proc_doc, "legacy"), vec![json!("b.png")]);
    let (_, removed) = service
        .remove_component(SCENE, "legacy", &tid("editor.Sprite2D"), None)
        .unwrap();
    assert!(removed);
    let (_, stored) = service.open(SCENE).unwrap();
    assert_eq!(sprite_assets(&stored, "legacy"), vec![json!("b.png")]);

    // Singleton again: the edit unambiguously targets the survivor.
    let set = Command::SetComponentField {
        entity_id: StableId::new("legacy"),
        type_id: tid("editor.Sprite2D"),
        field_path: "asset".to_string(),
        value: json!("reconciled.png"),
    };
    processor::apply(&mut proc_doc, &set).unwrap();
    service
        .set_component_field(
            SCENE,
            "legacy",
            &tid("editor.Sprite2D"),
            "asset",
            json!("reconciled.png"),
            None,
        )
        .unwrap();
    let (_, stored) = service.open(SCENE).unwrap();
    assert_eq!(
        sprite_assets(&stored, "legacy"),
        vec![json!("reconciled.png")]
    );
    assert_eq!(normalized(&stored), normalized(&proc_doc));

    // Removing the last copy succeeds; a further removal is the
    // documented no-op on both surfaces.
    processor::apply(&mut proc_doc, &remove).unwrap();
    let (_, removed) = service
        .remove_component(SCENE, "legacy", &tid("editor.Sprite2D"), None)
        .unwrap();
    assert!(removed);
    processor::apply(&mut proc_doc, &remove).unwrap();
    let (_, removed) = service
        .remove_component(SCENE, "legacy", &tid("editor.Sprite2D"), None)
        .unwrap();
    assert!(!removed, "absent removal stays a successful no-op");
}

#[test]
fn multi_edit_ambiguous_destination_rejects_whole_no_partial_write() {
    editor_bevy::schema::__test_only::register_builtins();
    let dir = TempDir::new("multi-ambig");
    let service = SceneService::open_project(dir.path()).unwrap();
    let doc = fixture_doc();
    seed_scene(dir.path(), SCENE, &doc);
    let revision_before = service.get(SCENE).unwrap().revision;

    // Processor: duplicated destination rejects at its index.
    let mut proc_doc = doc.clone();
    let multi = Command::SetComponentFieldOnMultiple {
        entity_ids: vec![StableId::new("solo"), StableId::new("legacy")],
        type_id: tid("editor.Sprite2D"),
        field_path: "asset".to_string(),
        value: json!("both.png"),
    };
    match processor::apply(&mut proc_doc, &multi) {
        Err(CommandError::BatchFailed { index, source }) => {
            assert_eq!(index, 1);
            assert!(matches!(*source, CommandError::DuplicateComponent { .. }));
        }
        other => panic!("expected BatchFailed(DuplicateComponent), got {other:?}"),
    }
    assert_eq!(normalized(&proc_doc), normalized(&doc), "no partial write");

    // Authoring: solo is a clean owner, legacy is ambiguous and
    // rejects the whole operation before anything is written.
    let auth_err = service
        .set_component_field_on_multiple(
            SCENE,
            &["solo".to_string(), "legacy".to_string()],
            &tid("editor.Sprite2D"),
            "asset",
            json!("both.png"),
            None,
        )
        .unwrap_err();
    assert!(
        auth_err
            .message()
            .starts_with("Duplicate component 'editor.Sprite2D' on entity legacy"),
        "authoring cause names the ambiguous destination: {}",
        auth_err.message()
    );
    assert_eq!(service.get(SCENE).unwrap().revision, revision_before);
    let (_, stored) = service.open(SCENE).unwrap();
    assert_eq!(normalized(&stored), normalized(&doc), "no partial write");
}

#[test]
fn multi_edit_non_owner_processor_rejects_authoring_prefilters() {
    editor_bevy::schema::__test_only::register_builtins();
    let dir = TempDir::new("multi-nonowner");
    let service = SceneService::open_project(dir.path()).unwrap();
    let doc = fixture_doc();
    seed_scene(dir.path(), SCENE, &doc);

    // Processor contract (frontend pre-filters owners): a
    // non-owner destination rejects before anything is written.
    let mut proc_doc = doc.clone();
    let multi = Command::SetComponentFieldOnMultiple {
        entity_ids: vec![StableId::new("hero"), StableId::new("plain")],
        type_id: tid("editor.Transform2D"),
        field_path: "translation.x".to_string(),
        value: json!(7.0),
    };
    match processor::apply(&mut proc_doc, &multi) {
        Err(CommandError::BatchFailed { index, source }) => {
            assert_eq!(index, 1);
            assert!(matches!(
                *source,
                CommandError::UnknownSchema(ref t) if t.as_str() == "editor.Transform2D"
            ));
        }
        other => panic!("expected BatchFailed(UnknownSchema), got {other:?}"),
    }
    assert_eq!(normalized(&proc_doc), normalized(&doc));

    // Authoring contract (deliberate application-layer prefilter,
    // TASK-506): non-owners are skipped, owners updated, count
    // reported. The shared domain rule still rejects ambiguity.
    let (_, updated) = service
        .set_component_field_on_multiple(
            SCENE,
            &["hero".to_string(), "plain".to_string()],
            &tid("editor.Transform2D"),
            "translation.x",
            json!(7.0),
            None,
        )
        .unwrap();
    assert_eq!(updated, 1);
    let (_, stored) = service.open(SCENE).unwrap();
    assert_eq!(translation_x(&stored, "hero"), json!(7.0));
}

#[test]
fn valid_sequence_produces_equivalent_documents_across_surfaces() {
    editor_bevy::schema::__test_only::register_builtins();
    let dir = TempDir::new("valid-seq");
    let service = SceneService::open_project(dir.path()).unwrap();
    let doc = fixture_doc();
    seed_scene(dir.path(), SCENE, &doc);

    // One valid authoring sequence, replayed through both
    // surfaces from the identical starting document.
    let mut proc_doc = doc.clone();
    let add = Command::AddComponent {
        entity_id: StableId::new("hero"),
        type_id: tid("editor.Sprite2D"),
        values: sprite("hero.png").values,
    };
    processor::apply(&mut proc_doc, &add).unwrap();
    service
        .add_component(
            SCENE,
            "hero",
            &tid("editor.Sprite2D"),
            sprite("hero.png").values,
            None,
        )
        .unwrap();

    let set = Command::SetComponentField {
        entity_id: StableId::new("hero"),
        type_id: tid("editor.Sprite2D"),
        field_path: "asset".to_string(),
        value: json!("hero2.png"),
    };
    processor::apply(&mut proc_doc, &set).unwrap();
    service
        .set_component_field(
            SCENE,
            "hero",
            &tid("editor.Sprite2D"),
            "asset",
            json!("hero2.png"),
            None,
        )
        .unwrap();

    let (_, stored) = service.open(SCENE).unwrap();
    assert_eq!(
        normalized(&stored),
        normalized(&proc_doc),
        "valid sequence must land on equivalent documents"
    );
    // Persistence: the stored bytes reopen to the same document.
    let reopened_bytes = std::fs::read(dir.path().join(SCENE)).unwrap();
    let reopened: SceneDocument = serde_json::from_slice(&reopened_bytes).unwrap();
    assert_eq!(normalized(&reopened), normalized(&proc_doc));
}

#[test]
fn asset_entity_creation_rejects_duplicate_types() {
    let dir = TempDir::new("asset-dup");
    let service = SceneService::open_project(dir.path()).unwrap();
    service.create_scene_asset("actors/hero", "actor").unwrap();

    // Model root (GUI asset editor + changeset lane share it):
    // an AddEntity born with a repeated type rejects typed.
    let mut asset = editor_model::scene_asset::SceneAssetDocument {
        asset_id: "a1".to_string(),
        logical_path: "actors/hero".to_string(),
        role: editor_model::scene_asset::SceneAssetRole::Actor,
        version: 1,
        entities: Vec::new(),
        relationships: Vec::new(),
        exposed_properties: Vec::new(),
        metadata: Default::default(),
        layers: Vec::new(),
        extension_data: Default::default(),
    };
    let cmd = editor_model::asset_operation_log::AssetCommand::AddEntity {
        local_id: "root".to_string(),
        name: "Root".to_string(),
        local_path: "root".to_string(),
        components: vec![sprite("a.png"), sprite("b.png")],
    };
    let err = editor_model::asset_operation_log::apply(&mut asset, &cmd).unwrap_err();
    assert!(
        err.to_string().contains("editor.Sprite2D"),
        "asset rejection names the duplicated type: {err}"
    );
    assert!(asset.entities.is_empty());

    // Authoring service over the same rule: nothing persisted.
    let auth_err = service
        .add_scene_asset_entity(
            "actors/hero",
            "root",
            "Root",
            None,
            vec![sprite("a.png"), sprite("b.png")],
            None,
        )
        .unwrap_err();
    assert!(
        matches!(auth_err, SemanticError::InvalidInput(_)),
        "got {auth_err:?}"
    );
    let (_, stored_asset) = service.open_scene_asset("actors/hero").unwrap();
    assert!(stored_asset.entities.is_empty());

    // Valid single-copy creation still lands.
    let (_, created) = service
        .add_scene_asset_entity(
            "actors/hero",
            "root",
            "Root",
            None,
            vec![sprite("a.png")],
            None,
        )
        .unwrap();
    assert_eq!(created.components.len(), 1);
}
