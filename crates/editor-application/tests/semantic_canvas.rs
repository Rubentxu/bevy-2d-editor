//! TASK-252 (AC1): a human canvas gesture → semantic proposal →
//! resolve/apply identically headless, through the SDK service
//! and through the existing CLI ops (`selection-resolve`,
//! `change-set-preview`, `change-set-apply`) — no window, no new
//! CLI surface: the canvas builders in `editor_model` emit the
//! same `Selection` / `PendingChangeSet` JSON TASK-247/248
//! already resolve and apply atomically.
//!
//! Witnessed end-to-end (headless, temp project):
//! - viewport pick of the platform stamps an entity ref that
//!   resolves via `SceneService::resolve_selection_at` *and* the
//!   CLI `selection-resolve` op to the identical object;
//! - a screen stroke becomes a trajectory changeset whose
//!   selection resolves the same way, whose preview (SDK + CLI)
//!   writes nothing, and whose apply (SDK route proven in the
//!   editor-bevy witness; CLI here) materializes the waypoint
//!   markers at the *world* positions in the stored scene;
//! - a stale canvas proposal (document moved after the gesture)
//!   conflicts typed on the CLI with exit 4 and writes nothing;
//! - a region drag selection (region + contained entities)
//!   resolves through the same routes.
//!
//! Declared NOT_RUN: real browser GUI/WASM execution and the
//! in-browser stroke capture (no `node_modules`/`dist`/wasm in
//! this workspace — see the module docs in
//! `editor_model::semantic_canvas`); the conversion and proposal
//! core exercised here is the exact code the GUI bridge will
//! call, and Playwright smoke is NOT_RUN for the same reason.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::scene_cli::{ExecResult, execute};
use editor_bevy::operation_log::ProcessorApply;
use editor_application::scene_service::SceneService;
use editor_model::SceneDocument;
use editor_model::component::ComponentInstance;
use editor_model::document::{Entity, Vec2};
use editor_model::ids::{LocalId, StableId};
use editor_model::semantic_canvas::{
    ScreenPoint, SemanticTrajectory, ViewportTransform, pick_ref_at, region_from_screen_drag,
    region_selection, trajectory_change_set,
};
use editor_model::semantic_selection::{ResolutionContext, Selection, resolve_selection};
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
            "bevy2d-canvas-{tag}-{}-{n}-{nanos}",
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

fn entity(id: &str, name: &str, x: f32, y: f32) -> Entity {
    Entity {
        id: StableId::new(id),
        local_id: LocalId::new(id),
        name: name.to_string(),
        parent: None,
        components: vec![
            ComponentInstance {
                type_id: editor_model::schema::ComponentTypeId::new("editor.Transform2D"),
                values: json!({"translation": {"x": x, "y": y}, "rotation": 0.0, "scale": {"x": 4.0, "y": 1.0}}),
            },
            ComponentInstance {
                type_id: editor_model::schema::ComponentTypeId::new("editor.Sprite2D"),
                values: json!({"asset": "tile-platform.png", "color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}}),
            },
        ],
        extension_data: Default::default(),
    }
}

fn platform_doc() -> SceneDocument {
    let mut doc = SceneDocument::default();
    doc.scene_id = "main".to_string();
    doc.name = "main".to_string();
    doc.entities
        .push(entity("platform", "Platform", 40.0, -110.0));
    doc.entities.push(entity("coin", "Coin", 300.0, 200.0));
    doc
}

fn viewport() -> ViewportTransform {
    ViewportTransform::new(100.0, 50.0, 800.0, 600.0, 10.0, -20.0, 2.0).unwrap()
}

fn project_with_scene(dir: &Path) -> (SceneService, SceneDocument) {
    let service = SceneService::open_project(dir).expect("open project");
    let created = service.create(SCENE, "main", None).expect("create scene");
    let doc = platform_doc();
    service
        .save(SCENE, &doc, Some(&created.revision))
        .expect("save scene");
    let (_, parsed) = service.open(SCENE).expect("reopen scene");
    (service, parsed)
}

fn marker_translation(doc: &SceneDocument, id: &str) -> Option<(f32, f32)> {
    let e = doc.entities.iter().find(|e| e.id.as_str() == id)?;
    let c = e
        .components
        .iter()
        .find(|c| c.type_id.ends_with("Transform2D"))?;
    let t = c.values.get("translation")?;
    Some((t.get("x")?.as_f64()? as f32, t.get("y")?.as_f64()? as f32))
}

#[test]
fn canvas_pick_and_trajectory_resolve_and_apply_headless_with_cli_parity() {
    let dir = TempDir::new("headless");
    let (service, doc) = project_with_scene(dir.path());
    let scene_file = dir.path().join(SCENE);
    let vp = viewport();

    // Humano señala la plataforma: pick a píxeles → ref con revisión.
    let screen = vp.world_to_screen(Vec2::new(40.0, -110.0)).unwrap();
    assert_eq!(screen, ScreenPoint::new(990.0, 850.0));
    let picked = pick_ref_at(&doc, &vp, screen)
        .unwrap()
        .expect("platform picked");
    assert_eq!(picked.kind(), "entity");

    // Agente/SDK resuelve la referencia igual que el CLI: misma
    // selección JSON, mismo objeto resuelto (TASK-247).
    let via_model = resolve_selection(
        &doc,
        &ResolutionContext::default(),
        &Selection::single(picked.clone()),
    )
    .expect("model resolves");
    let selection_json = serde_json::to_string(&Selection::single(picked.clone())).unwrap();
    let via_sdk = service
        .resolve_selection_at(SCENE, &Selection::single(picked.clone()))
        .expect("sdk resolves");
    assert_eq!(
        serde_json::to_value(&via_model).unwrap(),
        serde_json::to_value(&via_sdk).unwrap()
    );
    let envelope = ok(&[
        "selection-resolve",
        "--project-dir",
        dir.path().to_str().unwrap(),
        "--path",
        SCENE,
        "--selection",
        &selection_json,
    ]);
    assert_eq!(envelope["command"], "selection-resolve");
    assert_eq!(
        envelope["resolved"],
        serde_json::to_value(&via_sdk).unwrap()
    );

    // Humano traza la trayectoria; se convierte a propuesta en
    // coordenadas de mundo (nunca píxeles de pantalla).
    let stroke: Vec<ScreenPoint> = [
        Vec2::new(40.0, -110.0),
        Vec2::new(120.0, -60.0),
        Vec2::new(200.0, -110.0),
    ]
    .iter()
    .map(|w| vp.world_to_screen(*w).unwrap())
    .collect();
    let trajectory =
        SemanticTrajectory::from_screen_stroke(&doc, &vp, StableId::new("platform"), &stroke)
            .expect("trajectory");
    let cs = trajectory_change_set(&doc, &trajectory, "cs-canvas-1", "wp_platform", 42)
        .expect("changeset");
    let cs_json = serde_json::to_string(&cs).unwrap();
    // Sin píxeles de pantalla: sobre los ops tipados, ninguna
    // traducción lleva los píxeles del trazo y todas son las
    // coordenadas de mundo. Nunca por subcadena del JSON entero:
    // el hash de revisión base puede contener «990».
    let typed_translations: Vec<(f64, f64)> = cs
        .typed_ops()
        .expect("changeset ops are typed Commands")
        .iter()
        .map(|op| match op {
            editor_model::command::Command::CreateEntity { components, .. } => {
                let transform = components
                    .iter()
                    .find(|c| c.type_id.as_str() == "editor.Transform2D")
                    .expect("waypoint carries Transform2D");
                let translation = &transform.values["translation"];
                (
                    translation["x"].as_f64().expect("translation x"),
                    translation["y"].as_f64().expect("translation y"),
                )
            }
            other => panic!("trajectory op must be CreateEntity, got {other:?}"),
        })
        .collect();
    assert_eq!(
        typed_translations,
        vec![(40.0, -110.0), (120.0, -60.0), (200.0, -110.0)],
        "translations must be the world points of the stroke"
    );
    let screen_points: Vec<(f64, f64)> = stroke
        .iter()
        .map(|p| (f64::from(p.x), f64::from(p.y)))
        .collect();
    assert!(
        typed_translations
            .iter()
            .all(|t| !screen_points.contains(t)),
        "screen pixels leaked into translations: {typed_translations:?}"
    );

    // Preview (SDK + CLI): diff inspectable, cero escrituras.
    let bytes_before = std::fs::read(&scene_file).expect("bytes before");
    let preview = service
        .preview_change_set_at(SCENE, &cs, &ProcessorApply)
        .expect("sdk preview");
    assert_eq!(
        preview.diff.added_entities,
        vec![
            StableId::new("wp_platform_0"),
            StableId::new("wp_platform_1"),
            StableId::new("wp_platform_2")
        ]
    );
    let envelope = ok(&[
        "change-set-preview",
        "--project-dir",
        dir.path().to_str().unwrap(),
        "--path",
        SCENE,
        "--change-set",
        &cs_json,
    ]);
    assert_eq!(
        envelope["diff"]["added_entities"],
        json!(["wp_platform_0", "wp_platform_1", "wp_platform_2"])
    );
    assert_eq!(
        std::fs::read(&scene_file).expect("bytes after previews"),
        bytes_before
    );

    // Apply por CLI (sin ventana): los marcadores quedan en la
    // escena almacenada en las posiciones de mundo trazadas.
    let envelope = ok(&[
        "change-set-apply",
        "--project-dir",
        dir.path().to_str().unwrap(),
        "--path",
        SCENE,
        "--change-set",
        &cs_json,
    ]);
    assert_eq!(envelope["command"], "change-set-apply");
    let (_, stored) = service.open(SCENE).expect("reopen after apply");
    assert_eq!(stored.entities.len(), 5);
    assert_eq!(
        marker_translation(&stored, "wp_platform_0"),
        Some((40.0, -110.0))
    );
    assert_eq!(
        marker_translation(&stored, "wp_platform_1"),
        Some((120.0, -60.0))
    );
    assert_eq!(
        marker_translation(&stored, "wp_platform_2"),
        Some((200.0, -110.0))
    );
    assert_eq!(
        stored
            .entities
            .iter()
            .find(|e| e.id.as_str() == "wp_platform_1")
            .map(|e| e.name.as_str()),
        Some("Platform waypoint 1")
    );

    // Y la misma propuesta ya aplicada está stale: exit 4 tipado.
    let out = run(&[
        "change-set-apply",
        "--project-dir",
        dir.path().to_str().unwrap(),
        "--path",
        SCENE,
        "--change-set",
        &cs_json,
    ]);
    assert_eq!(out.exit_code, 4, "stderr: {}", out.stderr);
    let envelope: Value = serde_json::from_str(&out.stderr).expect("error envelope");
    assert_eq!(envelope["error"]["code"], "revision_conflict");
}

#[test]
fn canvas_region_drag_selection_resolves_via_sdk_and_cli() {
    let dir = TempDir::new("region");
    let (service, doc) = project_with_scene(dir.path());
    let vp = viewport();
    // Drag de esquina a esquina (invertido): cubre la plataforma.
    let a = vp.world_to_screen(Vec2::new(200.0, -250.0)).unwrap();
    let b = vp.world_to_screen(Vec2::new(-100.0, 0.0)).unwrap();
    let bounds = region_from_screen_drag(&vp, a, b).expect("region bounds");
    let selection = region_selection(&doc, bounds);
    // Región + plataforma dentro; la coin (300,200) queda fuera.
    assert_eq!(selection.refs.len(), 2);
    assert_eq!(selection.refs[0].kind(), "region");

    let via_sdk = service
        .resolve_selection_at(SCENE, &selection)
        .expect("sdk resolves region");
    assert_eq!(via_sdk.len(), 2);
    let envelope = ok(&[
        "selection-resolve",
        "--project-dir",
        dir.path().to_str().unwrap(),
        "--path",
        SCENE,
        "--selection",
        &serde_json::to_string(&selection).unwrap(),
    ]);
    assert_eq!(
        envelope["resolved"],
        serde_json::to_value(&via_sdk).unwrap()
    );
}
