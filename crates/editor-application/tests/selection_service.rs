//! TASK-247 (AC1): semantic selection contract across surfaces.
//!
//! - The same selection resolved through the GUI route
//!   (`SelectionServicePort` trait object — the WASM bridge's
//!   seam) and through the native SDK (`SceneService`
//!   `resolve_selection_at`) points at the same objects.
//! - A ref whose observed revision no longer matches fails
//!   with the typed `revision_conflict` on SDK and CLI (exit
//!   4) and resolves/applies nothing.
//! - Creating an annotation over a selection (SDK, port and
//!   CLI routes) never modifies the stored project: stored
//!   bytes and scene revision are byte-identical afterwards.
//!
//! Declared NOT_RUN: real browser GUI/WASM execution (the
//! port route exercised here is the exact trait object the
//! bridge calls; no browser bridge handler is wired yet) and
//! the MCP stdio binary (selection ops derive MCP tools from
//! the inventory passthrough into this same CLI dispatch;
//! proven end-to-end for rig ops in `rig_parity.rs`).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::SelectionService;
use editor_application::scene_cli::{ExecResult, execute};
use editor_application::scene_service::{SceneService, canonical_scene_bytes};
use editor_bevy::operation_log::ProcessorApply;
use editor_model::SceneDocument;
use editor_model::composition::SpaceKind;
use editor_model::document::{Entity, Vec2};
use editor_model::geometry::Bounds;
use editor_model::ids::{AssetId, LocalId, StableId};
use editor_model::ports::{
    SelectionServicePort, register_selection_service, with_selection_service,
};
use editor_model::project_metadata::ProjectMetadata;
use editor_model::rig_studio::RigStudioState;
use editor_model::rig_templates::{RigTemplateKind, RigTemplateParams};
use editor_model::scene_asset::SceneAssetRole;
use editor_model::scene_asset_catalog::{SceneAssetCatalog, SceneAssetCatalogEntry};
use editor_model::semantic_selection::{NewAnnotation, Selection, SemanticIntent, SemanticRef};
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
            "bevy2d-selection-{tag}-{}-{n}-{nanos}",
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

const SCENE: &str = "scenes/main.scene.json";

fn run(args: &[&str]) -> ExecResult {
    execute(args.iter().map(|s| s.to_string()).collect(), ProcessorApply)
}

fn ok(args: &[&str]) -> Value {
    let out = run(args);
    assert_eq!(
        out.exit_code, 0,
        "expected success for {args:?}, stderr: {}",
        out.stderr
    );
    serde_json::from_str(&out.stdout).expect("stdout is JSON")
}

fn err(args: &[&str]) -> (i32, Value) {
    let out = run(args);
    assert_ne!(out.exit_code, 0, "expected failure for {args:?}");
    assert!(out.stdout.is_empty(), "failure writes nothing to stdout");
    let envelope: Value = serde_json::from_str(&out.stderr).expect("stderr is JSON");
    assert_eq!(envelope["ok"], json!(false));
    (out.exit_code, envelope)
}

/// A stored scene carrying one entity and one template rig.
/// Returns (service, parsed doc as stored, instance id, bone id).
fn project_with_scene(dir: &Path) -> (SceneService, SceneDocument, StableId, StableId) {
    let service = SceneService::open_project(dir).expect("open project");
    let info = service.create(SCENE, "main", None).expect("create scene");
    let state = RigStudioState::from_template(
        RigTemplateKind::Biped,
        &RigTemplateParams {
            size: 180.0,
            segments: 2,
            limb_pairs: 0,
            limb_segments: 0,
        },
        42,
    )
    .expect("template rig");
    let instance = state.selected_instance.clone().expect("selected instance");
    let bone = state.definitions[0].skeleton.bones[0].id.clone();
    let mut doc = SceneDocument::default();
    doc.scene_id = "main".to_string();
    doc.name = "main".to_string();
    doc.entities.push(Entity {
        id: StableId::new("hero"),
        local_id: LocalId::new("hero"),
        name: "Hero".to_string(),
        parent: None,
        components: vec![],
        extension_data: Default::default(),
    });
    doc.set_rig_studio(Some(state));
    service
        .save(SCENE, &doc, Some(&info.revision))
        .expect("save scene");
    let (_, parsed) = service.open(SCENE).expect("reopen scene");
    (service, parsed, instance, bone)
}

fn stamped_selection(doc: &SceneDocument, instance: &StableId, bone: &StableId) -> Selection {
    Selection::new(vec![
        SemanticRef::for_entity(doc, StableId::new("hero")),
        SemanticRef::for_bone(doc, instance.clone(), bone.clone()),
        SemanticRef::for_region(
            doc,
            SpaceKind::World,
            Bounds {
                min: Vec2::new(-5.0, -5.0),
                max: Vec2::new(5.0, 5.0),
            },
        ),
    ])
}

#[test]
fn gui_port_and_sdk_resolve_the_same_selection_to_the_same_objects() {
    let dir = TempDir::new("parity");
    let (service, doc, instance, bone) = project_with_scene(dir.path());
    let selection = stamped_selection(&doc, &instance, &bone);

    // SDK route: stored scene + project catalog.
    let sdk_resolved = service
        .resolve_selection_at(SCENE, &selection)
        .expect("sdk resolves");
    assert_eq!(sdk_resolved.len(), 3);

    // GUI route: the registered port trait object, against the
    // in-memory document (the bridge's shape).
    let concrete = Arc::new(SelectionService::new());
    let port: Arc<dyn SelectionServicePort> = concrete.clone();
    register_selection_service(port);
    let gui = with_selection_service().expect("port registered");
    let gui_resolved = gui
        .resolve_selection(&doc, None, &selection)
        .expect("gui resolves");

    assert_eq!(gui_resolved, sdk_resolved);
    for (g, s) in gui_resolved.iter().zip(&sdk_resolved) {
        assert_eq!(g.semantic_target(), s.semantic_target());
    }

    // Intention route resolves the selection it names.
    let intent = SemanticIntent::new(
        StableId::new("hero-walk"),
        "hero walks right",
        selection.clone(),
    );
    let via_intent = service
        .resolve_intent_at(SCENE, &intent)
        .expect("intent resolves");
    assert_eq!(via_intent, sdk_resolved);
}

#[test]
fn stale_reference_is_typed_conflict_on_sdk_and_cli_and_writes_nothing() {
    let dir = TempDir::new("stale");
    let (service, doc, instance, bone) = project_with_scene(dir.path());
    let selection = stamped_selection(&doc, &instance, &bone);
    let selection_json = serde_json::to_string(&selection).expect("selection serializes");

    // Another writer moves the scene (entity renamed): the
    // observed document revision no longer matches.
    let (_, mut moved) = service.open(SCENE).expect("reopen");
    moved.entities[0].name = "HeroMoved".to_string();
    let before = service.get(SCENE).expect("info before move");
    service
        .save(SCENE, &moved, Some(&before.revision))
        .expect("save move");
    let after_move = service.get(SCENE).expect("info after move");
    assert_ne!(before.revision, after_move.revision);

    // SDK: typed conflict, exact model error verbatim.
    let sdk_err = service
        .resolve_selection_at(SCENE, &selection)
        .expect_err("stale sdk");
    match sdk_err {
        editor_application::SelectionStoreError::Selection(e) => {
            assert_eq!(e.code().as_str(), "revision_conflict");
            assert_eq!(e.error_object()["target_kind"], "entity");
            assert_eq!(
                e.error_object()["actual_revision"],
                editor_model::document_revision(&moved)
            );
        }
        other => panic!("expected selection conflict, got {other:?}"),
    }

    // CLI: same typed error object, exit 4, nothing on stdout.
    let (code, envelope) = err(&[
        "selection-resolve",
        "--project-dir",
        dir.path().to_str().unwrap(),
        "--path",
        SCENE,
        "--selection",
        &selection_json,
    ]);
    assert_eq!(code, 4);
    assert_eq!(envelope["command"], "selection-resolve");
    assert_eq!(envelope["error"]["code"], "revision_conflict");
    assert_eq!(envelope["error"]["target_kind"], "entity");
    assert_eq!(
        envelope["error"]["expected_revision"],
        selection.refs[0].observed_revision.as_str()
    );

    // The failed resolutions wrote nothing.
    assert_eq!(
        service.get(SCENE).expect("info after").revision,
        after_move.revision
    );
}

#[test]
fn annotate_never_modifies_the_project_on_any_route() {
    let dir = TempDir::new("annotate");
    let (service, doc, instance, bone) = project_with_scene(dir.path());
    let selection = stamped_selection(&doc, &instance, &bone);
    let note = NewAnnotation {
        id: StableId::new("note1"),
        intent: Some(StableId::new("hero-walk")),
        selection: selection.clone(),
        author: "agent:test".to_string(),
        body: "cape layer sits above the scarf slot".to_string(),
        created_at_ms: 99,
    };

    let scene_file = dir.path().join(SCENE);
    let bytes_before = std::fs::read(&scene_file).expect("scene bytes before");
    let revision_before = service.get(SCENE).expect("revision before").revision;

    // SDK route.
    let ann = service.annotate_at(SCENE, &note).expect("sdk annotates");
    assert_eq!(ann.id.as_str(), "note1");
    assert_eq!(
        std::fs::read(&scene_file).expect("scene bytes after sdk"),
        bytes_before
    );
    assert_eq!(
        service.get(SCENE).expect("revision after sdk").revision,
        revision_before
    );

    // Port (GUI bridge) route: book grows, document bytes do not move.
    let concrete = Arc::new(SelectionService::new());
    let port: Arc<dyn SelectionServicePort> = concrete.clone();
    register_selection_service(port);
    let gui = with_selection_service().expect("port registered");
    let doc_bytes_before = canonical_scene_bytes(&doc);
    gui.annotate(&doc, None, &note).expect("port annotates");
    assert_eq!(concrete.annotations().len(), 1);
    assert_eq!(canonical_scene_bytes(&doc), doc_bytes_before);
    assert_eq!(
        std::fs::read(&scene_file).expect("scene bytes after port"),
        bytes_before
    );

    // CLI route: annotation in the envelope, project untouched.
    let note_json = serde_json::to_string(&note).expect("note serializes");
    let envelope = ok(&[
        "selection-annotate",
        "--project-dir",
        dir.path().to_str().unwrap(),
        "--path",
        SCENE,
        "--annotation",
        &note_json,
    ]);
    assert_eq!(envelope["command"], "selection-annotate");
    assert_eq!(
        envelope["annotation"]["body"],
        "cape layer sits above the scarf slot"
    );
    assert_eq!(
        std::fs::read(&scene_file).expect("scene bytes after cli"),
        bytes_before
    );
    assert_eq!(
        service.get(SCENE).expect("revision after cli").revision,
        revision_before
    );
}

#[test]
fn asset_ref_resolves_against_project_catalog() {
    let dir = TempDir::new("asset");
    let (service, doc, _instance, _bone) = project_with_scene(dir.path());
    let entry = SceneAssetCatalogEntry {
        asset_id: "id_heroasset".to_string(),
        logical_path: "assets/hero".to_string(),
        role: SceneAssetRole::Actor,
        current_version: 1,
        tags: vec![],
        created_at: 0,
        updated_at: 0,
        preview_resource: None,
    };
    let mut meta = ProjectMetadata::default();
    meta.scene_assets.push(entry.clone());
    let mut text = serde_json::to_string_pretty(&meta).expect("metadata serializes");
    text.push('\n');
    std::fs::write(dir.path().join("project.json"), text).expect("write project.json");

    let catalog = SceneAssetCatalog::from_entries(vec![entry]).expect("catalog");
    let selection = Selection::single(SemanticRef::for_asset(
        &catalog,
        AssetId::new("id_heroasset"),
    ));
    let resolved = service
        .resolve_selection_at(SCENE, &selection)
        .expect("asset resolves");
    match &resolved[0].target {
        editor_model::semantic_selection::ResolvedTarget::Asset { logical_path, .. } => {
            assert_eq!(logical_path, "assets/hero");
        }
        other => panic!("expected asset, got {other:?}"),
    }
    let _ = doc;
}
