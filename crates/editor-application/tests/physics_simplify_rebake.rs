//! TASK-800: one collision-contour case end to end — simplify a
//! contour and recalculate the baked geometry through ONE Rust
//! domain operation, verified by an independent read-back, with
//! equivalent refusals and zero partial writes.
//!
//! Channels accredited here (same revision, same fixture, same
//! footprint oracle computed directly on the model):
//! - Rust service: `PhysicsStudioState::simplify_and_rebake`
//!   (`editor-model::physics`) is the oracle every other channel
//!   must match piece by piece (`bake_hash`, convex piece areas,
//!   total area, vertex count).
//! - CLI: `physics-simplify-rebake` over the shared `scene_cli`
//!   dispatch (the exact function the `editor-scene-cli` binary
//!   and the SDK server run; binary-level parity is pinned in
//!   `capability_channels_793` style tests per channel below in
//!   `mcp_stdio` / `sdk_persistent_server` / `code_mode`).
//! - Discovery: the `capabilities` payload must describe the
//!   operation (input, external-write effect, permission,
//!   surfaces) before use (AC1).
//!
//! Denials (AC3): negative tolerance (invalid input), unknown
//! collider, collapsing tolerance and a stale expected revision
//! all refuse with the scene file byte-identical afterwards and
//! an independent `physics-get` read-back unchanged. Permission
//! denial per channel lives with each channel's test
//! (MCP `--read-only`, Code Mode allowlist).
//! WebMCP is declared NOT_RUN for this operation (native project
//! files; host delivery) and asserted on the passport in
//! `editor-protocol/tests/capability_passport.rs`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::scene_cli::{ExecResult, execute};
use editor_bevy::operation_log::ProcessorApply;
use editor_model::document::Vec2;
use editor_model::geometry::{FillRule, Silhouette};
use editor_model::ids::StableId;
use editor_model::physics::{
    AuthoredCollider, BakeOptions, ColliderRole, ColliderSource, CollisionFilter, LAYER_PLAYER,
    PhysicsMaterial, PhysicsStudioState,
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
            "bevy2d-phys800-{tag}-{}-{n}-{nanos}",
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
const COLLIDER: &str = "hero-collider";

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

/// The TASK-800 fixture: an L contour (area 12) whose edges carry
/// redundant collinear points, baked with convex decomposition.
pub fn fixture_state() -> PhysicsStudioState {
    let pts = vec![
        v(0.0, 0.0),
        v(1.0, 0.0),
        v(2.0, 0.0),
        v(3.0, 0.0),
        v(4.0, 0.0),
        v(4.0, 1.0),
        v(4.0, 2.0),
        v(3.0, 2.0),
        v(2.0, 2.0),
        v(2.0, 3.0),
        v(2.0, 4.0),
        v(1.0, 4.0),
        v(0.0, 4.0),
        v(0.0, 2.0),
    ];
    let sil = Silhouette {
        contours: vec![pts],
        fill_rule: FillRule::NonZero,
    };
    let collider = AuthoredCollider::bake(
        StableId::new(COLLIDER),
        None,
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

/// Independent oracle: the same case on the pure Rust service.
fn oracle() -> (PhysicsStudioState, editor_model::physics::ColliderFootprint) {
    let mut state = fixture_state();
    let footprint = state
        .simplify_and_rebake(&StableId::new(COLLIDER), 0.1)
        .unwrap();
    (state, footprint)
}

fn sorted_areas(values: &[f32]) -> Vec<f32> {
    let mut areas = values.to_vec();
    areas.sort_by(|a, b| a.total_cmp(b));
    areas
}

fn scene_bytes(dir: &Path) -> Vec<u8> {
    std::fs::read(dir.join(SCENE)).unwrap()
}

fn physics_get(dir: &Path) -> Value {
    let pd = dir.to_str().unwrap();
    ok(&["physics-get", "--project-dir", pd, "--path", SCENE])
}

fn get_state(dir: &Path) -> PhysicsStudioState {
    let envelope = physics_get(dir);
    serde_json::from_value(envelope["state"].clone()).expect("state deserializes")
}

fn seed(dir: &Path) -> String {
    let pd = dir.to_str().unwrap();
    let created = ok(&[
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
    let _ = created["revision"].as_str().expect("create revision");
    let set = ok(&[
        "physics-set",
        "--project-dir",
        pd,
        "--path",
        SCENE,
        "--state",
        &serde_json::to_string(&fixture_state()).unwrap(),
    ]);
    set["revision"]
        .as_str()
        .expect("physics-set revision")
        .to_string()
}

#[test]
fn simplify_rebake_cli_matches_rust_service_oracle() {
    let dir = TempDir::new("parity");
    let pd = dir.path().to_str().unwrap().to_string();
    let revision = seed(dir.path());
    let (expected_state, expected_fp) = oracle();

    // Discovery (AC1): the operation describes itself before use.
    let discovery = ok(&["capabilities"]);
    let entry = discovery["capabilities"]
        .as_array()
        .expect("capabilities array")
        .iter()
        .find(|c| c["id"] == json!("physics.simplify_rebake"))
        .expect("physics.simplify_rebake discovered")
        .clone();
    assert_eq!(entry["status"], json!("available"));
    let surfaces = entry["surfaces"].as_array().expect("surfaces");
    for required in ["cli", "sdk", "mcp", "code-mode"] {
        assert!(
            surfaces.iter().any(|s| s == &json!(required)),
            "surface {required} declared: {entry}"
        );
    }
    assert!(
        !surfaces.iter().any(|s| s == &json!("webmcp")),
        "WebMCP declared NOT_RUN (host delivery): {entry}"
    );
    let passport = discovery["passports"]
        .as_array()
        .expect("passports array")
        .iter()
        .find(|p| p["id"] == json!("physics.simplify_rebake"))
        .expect("physics.simplify_rebake passport")
        .clone();
    assert_eq!(
        passport["required_permission"],
        json!("project.external-write"),
        "permission described: {passport}"
    );

    // Happy path: ONE domain request, then an independent read.
    let done = ok(&[
        "physics-simplify-rebake",
        "--project-dir",
        &pd,
        "--path",
        SCENE,
        "--collider",
        COLLIDER,
        "--tolerance",
        "0.1",
        "--expected-revision",
        &revision,
    ]);
    assert_eq!(done["command"], json!("physics-simplify-rebake"));
    let fp = done["footprint"].clone();
    assert_eq!(fp["collider"], json!(COLLIDER));
    assert_eq!(fp["bake_hash"], json!(expected_fp.bake_hash), "hash parity");
    assert_eq!(
        sorted_areas(
            &fp["piece_areas"]
                .as_array()
                .expect("piece areas")
                .iter()
                .map(|a| a.as_f64().unwrap() as f32)
                .collect::<Vec<_>>()
        ),
        sorted_areas(&expected_fp.piece_areas),
        "convex pieces match the oracle areas"
    );
    assert_eq!(
        fp["total_area"].as_f64().unwrap(),
        f64::from(expected_fp.total_area)
    );
    assert_eq!(fp["vertex_count"], json!(expected_fp.vertex_count));

    // Independent read-back: stored state equals the oracle state.
    let read_back = get_state(dir.path());
    assert_eq!(
        read_back, expected_state,
        "CLI effect == Rust service effect"
    );
    let collider = read_back.get_collider(&StableId::new(COLLIDER)).unwrap();
    assert!(!collider.is_stale());
    assert_eq!(collider.source_contours()[0].len(), 6, "contour simplified");
}

#[test]
fn simplify_rebake_denials_are_equivalent_and_write_nothing() {
    let dir = TempDir::new("denials");
    let pd = dir.path().to_str().unwrap().to_string();
    let revision = seed(dir.path());
    let before_bytes = scene_bytes(dir.path());
    let before_state = get_state(dir.path());

    let attempt = |collider: &str, tolerance: &str, expected: &str| {
        err(&[
            "physics-simplify-rebake",
            "--project-dir",
            &pd,
            "--path",
            SCENE,
            "--collider",
            collider,
            "--tolerance",
            tolerance,
            "--expected-revision",
            expected,
        ])
    };

    // Invalid input: negative tolerance (exit 5, invalid_input).
    let (code, envelope) = attempt(COLLIDER, "-1", &revision);
    assert_eq!(code, 5);
    assert_eq!(
        envelope["error"]["code"],
        json!("invalid_input"),
        "{envelope}"
    );
    assert_eq!(scene_bytes(dir.path()), before_bytes, "no partial write");

    // Collapsing tolerance: simplification cannot bake (exit 5).
    let (code, _) = attempt(COLLIDER, "100", &revision);
    assert_eq!(code, 5);
    assert_eq!(scene_bytes(dir.path()), before_bytes, "no partial write");

    // Unknown collider: not-found family (exit 3).
    let (code, _) = attempt("ghost", "0.1", &revision);
    assert_eq!(code, 3);
    assert_eq!(scene_bytes(dir.path()), before_bytes, "no partial write");
    assert_eq!(get_state(dir.path()), before_state, "read-back unchanged");

    // Stale revision: revision_conflict (exit 4), nothing written.
    let (code, envelope) = attempt(COLLIDER, "0.1", &"0".repeat(64));
    assert_eq!(code, 4);
    assert_eq!(
        envelope["error"]["code"],
        json!("revision_conflict"),
        "{envelope}"
    );
    assert_eq!(scene_bytes(dir.path()), before_bytes, "no partial write");

    // The normal path still works after every denial (rev required).
    let done = ok(&[
        "physics-simplify-rebake",
        "--project-dir",
        &pd,
        "--path",
        SCENE,
        "--collider",
        COLLIDER,
        "--tolerance",
        "0.1",
        "--expected-revision",
        &revision,
    ]);
    assert_eq!(done["command"], json!("physics-simplify-rebake"));
    assert_ne!(scene_bytes(dir.path()), before_bytes, "success writes");
    let (_, expected_fp) = oracle();
    assert_eq!(
        done["footprint"]["bake_hash"],
        json!(expected_fp.bake_hash),
        "post-denial success still matches the oracle"
    );
}
