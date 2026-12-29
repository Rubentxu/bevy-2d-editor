//! TASK-772 AC2/AC3: the native physics CLI dispatch
//! (`physics-get` / `physics-set` / `physics-move-vertex` over
//! `scene_cli::execute`, the exact function the `editor-scene-cli`
//! binary and the SDK server run) confronted with the GUI document
//! command (`SetPhysicsStudioState` through the production
//! processor) on the same revision: geometry, `is_stale` and
//! `bake_hash` must agree field by field, an invalid vertex move or
//! state must be refused without touching the stored scene, and the
//! refusal names the vertex (AC3). Coordinates are model y-up
//! source units on both lanes — Y converts only once, at the GUI
//! trace/display boundary (TASK-223 `trace_alpha`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::scene_cli::{ExecResult, execute};
use editor_bevy::operation_log::ProcessorApply;
use editor_bevy::processor;
use editor_model::command::Command;
use editor_model::document::{SceneDocument, Vec2};
use editor_model::ids::StableId;
use editor_model::physics::{
    AlphaImage, AuthoredCollider, BakeOptions, ColliderRole, ColliderSource, CollisionFilter,
    LAYER_PLAYER, PhysicsMaterial, PhysicsStudioState, TraceOptions, trace_alpha,
};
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
            "bevy2d-physcli-{tag}-{}-{n}-{nanos}",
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

const SCENE: &str = "scenes/main.scene.json";

fn create_scene(dir: &Path) {
    let pd = dir.to_str().unwrap();
    ok(&[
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
}

/// The asymmetric sprite silhouette both lanes start from (TASK-772
/// AC1 fixture shape): an L traced from a 6x6 y-down alpha image —
/// vertical bar cols 0..2, foot rows 4..6 (opaque count 20).
fn traced_l_state() -> PhysicsStudioState {
    let mut alpha = vec![0u8; 36];
    for row in 0..6u32 {
        for col in 0..6u32 {
            if col < 2 || row >= 4 {
                alpha[(row * 6 + col) as usize] = 255;
            }
        }
    }
    let image = AlphaImage::new(6, 6, alpha).unwrap();
    let sil = trace_alpha(&image, &TraceOptions::default()).unwrap();
    let collider = AuthoredCollider::bake(
        StableId::new("physics-hero"),
        Some(StableId::new("hero")),
        ColliderRole::Solid,
        PhysicsMaterial::default(),
        CollisionFilter::permissive(LAYER_PLAYER).unwrap(),
        ColliderSource::Silhouette(sil),
        BakeOptions {
            simplify_tolerance: None,
            decompose_convex: true,
        },
    )
    .unwrap();
    let mut state = PhysicsStudioState::default();
    state.add_collider(collider).unwrap();
    state
}

fn physics_get(dir: &Path) -> Value {
    let pd = dir.to_str().unwrap();
    ok(&["physics-get", "--project-dir", pd, "--path", SCENE])
}

fn get_state(dir: &Path) -> PhysicsStudioState {
    let envelope = physics_get(dir);
    assert_eq!(envelope["command"], json!("physics-get"));
    serde_json::from_value(envelope["state"].clone()).expect("state deserializes")
}

fn summary_of<'a>(envelope: &'a Value, id: &str) -> &'a Value {
    envelope["colliders"]
        .as_array()
        .expect("colliders array")
        .iter()
        .find(|c| c["id"] == json!(id))
        .expect("collider summary present")
}

#[test]
fn physics_cli_and_processor_agree_on_geometry_stale_and_hash() {
    let dir = TempDir::new("parity");
    let pd = dir.path().to_str().unwrap();
    create_scene(dir.path());

    // Empty store: get reports no state, move is refused (exit 5)
    // without writing anything.
    let empty = physics_get(dir.path());
    assert_eq!(empty["state"], Value::Null);
    assert_eq!(empty["colliders"], json!([]));
    let (code, envelope) = err(&[
        "physics-move-vertex",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--collider",
        "physics-hero",
        "--contour",
        "0",
        "--vertex",
        "0",
        "--x",
        "0.5",
        "--y",
        "0",
    ]);
    assert_eq!(code, 5);
    assert_eq!(envelope["command"], json!("physics-move-vertex"));

    let initial = traced_l_state();
    let initial_json = serde_json::to_string(&initial).unwrap();

    // GUI lane: the document processor commits the state.
    let mut gui_doc = SceneDocument::default();
    processor::apply(
        &mut gui_doc,
        &Command::SetPhysicsStudioState {
            state: Some(initial.clone()),
        },
    )
    .expect("GUI commit");
    let gui_state = gui_doc.physics_studio().expect("GUI state stored");

    // Agent lane: physics-set on the stored scene, then physics-get.
    let set = ok(&[
        "physics-set",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--state",
        &initial_json,
    ]);
    assert_eq!(set["command"], json!("physics-set"));
    let cli_state = get_state(dir.path());
    assert_eq!(cli_state, gui_state, "set/get round-trip equals GUI state");
    let gui_c = gui_state.get_collider(&StableId::new("physics-hero")).unwrap();
    let cli_c = cli_state.get_collider(&StableId::new("physics-hero")).unwrap();
    assert_eq!(cli_c.baked_polygons, gui_c.baked_polygons, "geometry parity");
    assert_eq!(cli_c.bake_hash, gui_c.bake_hash, "bake_hash parity");
    assert_eq!(cli_c.is_stale(), gui_c.is_stale(), "is_stale parity");
    assert!(!cli_c.is_stale());
    let binding = physics_get(dir.path());
    let summary = summary_of(&binding, "physics-hero");
    assert_eq!(summary["bake_hash"], json!(gui_c.bake_hash));
    assert_eq!(summary["is_stale"], json!(false));
    assert_eq!(summary["owner_entity"], json!("hero"));

    // Vertex move on both lanes from the same state: contour 0
    // vertex 0 is the traced (0,0) corner; nudge it to (0.5, 0).
    let mut gui_next = gui_state.clone();
    gui_next
        .move_collider_vertex(&StableId::new("physics-hero"), 0, 0, Vec2::new(0.5, 0.0))
        .unwrap();
    processor::apply(
        &mut gui_doc,
        &Command::SetPhysicsStudioState {
            state: Some(gui_next.clone()),
        },
    )
    .expect("GUI move commit");
    let gui_after = gui_doc.physics_studio().unwrap();

    let moved = ok(&[
        "physics-move-vertex",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--collider",
        "physics-hero",
        "--contour",
        "0",
        "--vertex",
        "0",
        "--x",
        "0.5",
        "--y",
        "0",
    ]);
    assert_eq!(moved["command"], json!("physics-move-vertex"));
    let cli_after = get_state(dir.path());
    assert_eq!(cli_after, gui_after, "post-move states identical");
    let gui_hash = gui_after
        .get_collider(&StableId::new("physics-hero"))
        .unwrap()
        .bake_hash
        .clone();
    assert_ne!(gui_hash, initial.colliders[0].bake_hash);
    assert_eq!(
        summary_of(&moved, "physics-hero")["bake_hash"],
        json!(gui_hash)
    );

    // AC3 on the CLI lane: dragging vertex 2 onto vertex 0 cannot
    // bake — refused (exit 5), the message names vertex 2, and the
    // stored scene keeps the last valid hash.
    let (code, envelope) = err(&[
        "physics-move-vertex",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--collider",
        "physics-hero",
        "--contour",
        "0",
        "--vertex",
        "2",
        "--x",
        "0",
        "--y",
        "0",
    ]);
    assert_eq!(code, 5);
    let message = envelope["error"]["message"].as_str().expect("message");
    assert!(
        message.contains("vertex 2"),
        "refusal names the vertex: {message}"
    );
    assert_eq!(
        get_state(dir.path())
            .get_collider(&StableId::new("physics-hero"))
            .unwrap()
            .bake_hash,
        gui_hash,
        "last valid result preserved"
    );

    // Unknown collider is the not-found family (exit 3).
    let (code, _) = err(&[
        "physics-move-vertex",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--collider",
        "ghost",
        "--contour",
        "0",
        "--vertex",
        "0",
        "--x",
        "1",
        "--y",
        "1",
    ]);
    assert_eq!(code, 3);

    // A tampered state is refused by the same gate as the
    // processor (exit 5) and writes nothing.
    let mut tampered = gui_after.clone();
    tampered.colliders[0].bake_hash = "ff".repeat(32);
    let tampered_json = serde_json::to_string(&tampered).unwrap();
    let (code, envelope) = err(&[
        "physics-set",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--state",
        &tampered_json,
    ]);
    assert_eq!(code, 5);
    assert!(
        envelope["error"]["message"]
            .as_str()
            .expect("message")
            .contains("invalid physics studio state"),
        "processor-equivalent gate wording: {envelope}"
    );
    assert_eq!(
        get_state(dir.path())
            .get_collider(&StableId::new("physics-hero"))
            .unwrap()
            .bake_hash,
        gui_hash,
        "refused set writes nothing"
    );

    // --clear removes the state (the CLI twin of committing None).
    ok(&[
        "physics-set",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--clear",
    ]);
    let cleared = physics_get(dir.path());
    assert_eq!(cleared["state"], Value::Null);
    assert_eq!(cleared["colliders"], json!([]));
}
