//! TASK-621 (KIT-01 R22) tests for the playable platformer kit.
//!
//! The library tests drive [`rust_consumer::kit`] in-process and
//! measure jumps on the shared `platform_step` integrator over
//! rects parsed from the authored scene; the binary smoke test
//! launches only this consumer's own `kit-platformer` binary from
//! a foreign working directory. Playable-in-runner evidence
//! (`play-scene --trace`, both jump values) is recorded in
//! README.md — the runner binary is a workspace artifact, not a
//! consumer dependency.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::extension::generator::platformer::build_fragment;
use editor_application::scene_service::SceneService;
use editor_model::component::ComponentInstance;
use editor_model::schema::ComponentTypeId;
use gameplay_runtime::components::{PlatformProfile, parse_platform_profile};
use rust_consumer::kit::{
    HERO_ID, JumpMode, KitPlatformerRequest, SurfaceKind, jump_control_report, measure_jump,
    platform_rects_from_doc, run_kit_platformer, simulate_actor,
};
use serde_json::json;

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Unique temp project directory, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "rust-consumer-kit-{tag}-{}-{n}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("temp project dir");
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

/// Frozen-corpus pin: `revision_of_bytes` of the native fragment
/// for seed 42 + {platform_count 2, pickup_count 1, level_width
/// 800, enemy_speed 60} + version 1.0.0 (measured, TASK-621).
const SEED42_FRAGMENT_REVISION: &str =
    "366d516dd6fdfc7bcc052737fdde10618c50fd8f86a7429d853ce5856fc39a8b";

fn default_request(dir: &TempDir) -> KitPlatformerRequest {
    KitPlatformerRequest::new(dir.path().to_path_buf())
}

fn rect<'a>(
    rects: &'a [(String, gameplay_runtime::jump::PlatformRect)],
    id: &str,
) -> &'a gameplay_runtime::jump::PlatformRect {
    &rects
        .iter()
        .find(|(rid, _)| rid == id)
        .unwrap_or_else(|| panic!("rect {id} missing"))
        .1
}

#[test]
fn kit_scene_has_solid_oneway_decorative_and_authored_jump() {
    let dir = TempDir::new("scene");
    let mut request = default_request(&dir);
    request.jump_velocity = 1000.0;
    let report = run_kit_platformer(&request).expect("kit creation must succeed in-process");

    // AC1 structure: fragment (ground + 2 platforms + enemy +
    // pickup) + decoration + hero.
    assert_eq!(report.entity_count, 7, "surfaces: {:?}", report.surfaces);
    let by_id: std::collections::HashMap<&str, _> = report
        .surfaces
        .iter()
        .map(|s| (s.entity_id.as_str(), s))
        .collect();
    assert_eq!(by_id["ground"].kind, SurfaceKind::Solid);
    assert_eq!(by_id["ground"].one_way, Some(false));
    assert_eq!(by_id["platform_0"].kind, SurfaceKind::OneWay);
    assert_eq!(by_id["platform_0"].one_way, Some(true));
    assert_eq!(by_id["platform_1"].kind, SurfaceKind::Solid);
    assert_eq!(by_id["platform_1"].one_way, Some(false));
    assert_eq!(by_id["decoration"].kind, SurfaceKind::Decorative);
    assert_eq!(by_id["decoration"].one_way, None);

    // AC2 query on the reopened hero: authored velocity wins, the
    // legacy force is visible but inactive and unconverted.
    assert_eq!(report.jump.mode, JumpMode::Profile);
    assert_eq!(report.jump.jump_velocity, Some(1000.0));
    assert_eq!(report.jump.gravity, Some(1400.0));
    assert_eq!(report.jump.max_fall_speed, Some(900.0));
    assert_eq!(
        report.jump.provenance,
        "authored:game.PlatformProfile.jump_velocity"
    );
    assert!(report.jump.jump_unit.contains("world units/s"));
    assert_eq!(report.jump.legacy_jump_force, Some(400.0));
    assert!(!report.jump.legacy_controls_jump);
    assert!(report.undo_verified, "undo must restore the starting value");

    // Stored scene holds the colliders + profile verbatim.
    let text =
        std::fs::read_to_string(dir.path().join(&report.scene_path)).expect("stored kit scene");
    let doc: serde_json::Value = serde_json::from_str(&text).expect("scene JSON");
    let entities = doc["entities"].as_array().expect("entities array");
    let find = |id: &str| {
        entities
            .iter()
            .find(|e| e["id"] == id)
            .unwrap_or_else(|| panic!("entity {id} in stored scene"))
    };
    let has_component = |id: &str, type_id: &str| {
        find(id)["components"]
            .as_array()
            .expect("components array")
            .iter()
            .any(|c| c["type_id"] == type_id)
    };
    assert!(has_component("hero", "game.PlatformProfile"));
    assert!(has_component("hero", "game.PlatformCollider"));
    assert!(has_component("ground", "game.PlatformCollider"));
    assert!(has_component("platform_0", "game.PlatformCollider"));
    assert!(
        !has_component("decoration", "game.PlatformCollider"),
        "decorative surface must carry no collider"
    );
    let hero_profile = find("hero")["components"]
        .as_array()
        .expect("hero components")
        .iter()
        .find(|c| c["type_id"] == "game.PlatformProfile")
        .expect("hero profile");
    assert_eq!(hero_profile["values"]["jump_velocity"], json!(1000.0));
}

#[test]
fn apex_responds_quadratically_to_jump_velocity() {
    // Shared integrator, fixed gravity 1400 (TASK-578 defaults):
    // theory apex = v²/(2g) → 150.9 u at 650, 357.1 u at 1000.
    let low = measure_jump(650.0, 1400.0, 900.0);
    let high = measure_jump(1000.0, 1400.0, 900.0);
    assert!(low.landed && high.landed);
    assert!(
        (low.apex_height - 145.5).abs() < 3.0,
        "650 u/s apex measured {}, theory {}",
        low.apex_height,
        650.0_f64.powi(2) / 2800.0
    );
    assert!(
        (high.apex_height - 348.83).abs() < 3.0,
        "1000 u/s apex measured {}, theory {}",
        high.apex_height,
        1000.0_f64.powi(2) / 2800.0
    );
    // Changing the named parameter changes the jump, observably:
    // +350 u/s take-off → ≈2.4× apex (quadratic law ±10%).
    let ratio = high.apex_height / low.apex_height;
    assert!(
        (2.367..=2.617).contains(&ratio) || (ratio / 2.367 - 1.0).abs() < 0.10,
        "apex ratio {ratio} must track (1000/650)² = 2.367"
    );
    assert!(high.apex_height > low.apex_height + 150.0);
}

#[test]
fn surfaces_land_pass_bonk_and_fall_through_by_kind() {
    let dir = TempDir::new("surfaces");
    let request = default_request(&dir);
    let report = run_kit_platformer(&request).expect("kit creation");
    let service = SceneService::open_project(dir.path()).expect("reopen service");
    let (_, doc) = service.open(&report.scene_path).expect("open kit scene");
    let rects = platform_rects_from_doc(&doc).expect("static rects");
    let rect_values: Vec<gameplay_runtime::jump::PlatformRect> =
        rects.iter().map(|(_, r)| *r).collect();
    let hero = doc
        .entities
        .iter()
        .find(|e| e.id.as_str() == HERO_ID)
        .expect("hero");
    let profile_values = hero
        .components
        .iter()
        .find(|c| c.type_id.as_str() == "game.PlatformProfile")
        .expect("hero profile")
        .values
        .clone();
    let profile: PlatformProfile = parse_platform_profile(&profile_values);
    assert_eq!(profile.jump_velocity, 650.0);
    let half = [16.0, 16.0];
    let anchor = [0.0, 0.0];
    let feet = |step_y: f32| step_y - 16.0;

    // Solid: falls and lands on the ground top (feet = -240).
    let ground = rect(&rects, "ground");
    assert_eq!(ground.top, -240.0);
    let trace = simulate_actor(
        [300.0, -160.0, 0.0],
        [0.0, 0.0],
        half,
        anchor,
        &profile,
        &rect_values,
        600,
    );
    let last = trace.last().expect("land trace");
    assert!(last.grounded, "solid ground must catch the actor");
    assert!(
        (feet(last.y) - (-240.0)).abs() < 0.01,
        "feet {}",
        feet(last.y)
    );

    // One-way (platform_0: top -148, bottom -172 at x=-95):
    // rises through it from below (no bonk), lands on top.
    let oneway = rect(&rects, "platform_0");
    assert!(oneway.one_way);
    assert_eq!((oneway.top, oneway.bottom), (-148.0, -172.0));
    let trace = simulate_actor(
        [-95.0, -194.0, 0.0],
        [0.0, 650.0],
        half,
        anchor,
        &profile,
        &[*oneway],
        600,
    );
    let rose_through = trace
        .iter()
        .any(|s| s.velocity_y > 0.0 && s.y + 16.0 > oneway.bottom);
    let bonked = trace.iter().any(|s| {
        s.velocity_y == 0.0 && s.y + 16.0 > oneway.bottom - 40.0 && s.y + 16.0 < oneway.top
    });
    assert!(rose_through, "must rise through the one-way platform");
    assert!(!bonked, "one-way platform must not bonk a rising actor");
    let last = trace.last().expect("one-way trace");
    assert!(last.grounded);
    assert!(
        (feet(last.y) - (-148.0)).abs() < 0.01,
        "landed on one-way top, feet {}",
        feet(last.y)
    );

    // Solid floating platform (platform_1: bottom -117 at x=122):
    // rising actor bonks the underside (vy zeroed), never crosses.
    let solid = rect(&rects, "platform_1");
    assert!(!solid.one_way);
    assert_eq!(solid.bottom, -117.0);
    let trace = simulate_actor(
        [122.0, -164.0, 0.0],
        [0.0, 650.0],
        half,
        anchor,
        &profile,
        &[*solid],
        600,
    );
    let max_head = trace.iter().map(|s| s.y + 16.0).fold(f32::MIN, f32::max);
    assert!(
        max_head <= solid.bottom + 0.6,
        "solid underside must stop the head (max {max_head})"
    );
    assert!(
        trace.iter().any(|s| s.velocity_y == 0.0),
        "bonk must zero the rising velocity"
    );
    assert!(trace.iter().all(|s| !s.grounded), "bonk is not a landing");

    // Decorative (no rect): falls through the decoration altitude
    // band y in [-160, -80] at x=30 without ever grounding, then
    // lands on the ground below.
    let trace = simulate_actor(
        [30.0, 100.0, 0.0],
        [0.0, 0.0],
        half,
        anchor,
        &profile,
        &rect_values,
        900,
    );
    let in_band: Vec<_> = trace
        .iter()
        .filter(|s| (-160.0..=-80.0).contains(&feet(s.y)))
        .collect();
    assert!(!in_band.is_empty(), "actor must cross the decoration band");
    assert!(
        in_band.iter().all(|s| !s.grounded),
        "decorative band must never ground the actor"
    );
    let last = trace.last().expect("fall-through trace");
    assert!(last.grounded && (feet(last.y) - (-240.0)).abs() < 0.01);
}

#[test]
fn jump_edit_undo_and_reopen_roundtrip() {
    let dir = TempDir::new("undo");
    let mut request = default_request(&dir);
    request.jump_velocity = 1000.0;
    let report = run_kit_platformer(&request).expect("kit creation");
    assert!(report.undo_verified);
    assert_eq!(report.applied_jump_velocity, 1000.0);

    // Independent edit + undo on the reopened scene: 1000 → 700 →
    // (inverse edit with the returned old value) → 1000 persisted.
    let service = SceneService::open_project(dir.path()).expect("service");
    let (info, _) = service.open(&report.scene_path).expect("open");
    let profile_type = ComponentTypeId::new("game.PlatformProfile");
    let (info_edit, old) = service
        .set_component_field(
            &report.scene_path,
            HERO_ID,
            &profile_type,
            "jump_velocity",
            json!(700.0),
            Some(&info.revision),
        )
        .expect("edit to 700");
    assert_eq!(old, json!(1000.0));
    let (info_undo, _) = service
        .set_component_field(
            &report.scene_path,
            HERO_ID,
            &profile_type,
            "jump_velocity",
            old,
            Some(&info_edit.revision),
        )
        .expect("undo edit");
    let reopened = SceneService::open_project(dir.path()).expect("reopen service");
    let (info_re, doc_re) = reopened.open(&report.scene_path).expect("reopen");
    assert_eq!(info_re.revision, info_undo.revision);
    let jump = jump_control_report(&doc_re, HERO_ID).expect("jump query");
    assert_eq!(jump.jump_velocity, Some(1000.0));
    assert_eq!(
        jump.provenance,
        "authored:game.PlatformProfile.jump_velocity"
    );
}

#[test]
fn legacy_jump_force_reported_never_converted() {
    let dir = TempDir::new("legacy");
    let service = SceneService::open_project(dir.path()).expect("service");
    let created = service
        .create(
            "scenes/legacy.scene.json",
            "legacy-main",
            Some("Legacy scene".to_string()),
        )
        .expect("create");
    let mut revision = created.revision.clone();
    let mk = |id: &str, name: &str, comps: Vec<ComponentInstance>, rev: &str| {
        let (info, _) = service
            .create_entity("scenes/legacy.scene.json", id, name, comps, Some(rev))
            .expect("create entity");
        info.revision
    };
    let transform = |y: f64| ComponentInstance {
        type_id: ComponentTypeId::new("editor.Transform2D"),
        values: json!({"translation": {"x": 0, "y": y}}),
    };
    // Legacy-only hero: PlayerController defaults (speed 200,
    // jump_force 400) materialize from the builtin schema.
    revision = mk(
        "legacy_hero",
        "LegacyHero",
        vec![
            transform(0.0),
            ComponentInstance {
                type_id: ComponentTypeId::new("game.PlayerController"),
                values: json!({}),
            },
        ],
        &revision,
    );
    // Profile with {} values: runtime-default provenance (650).
    revision = mk(
        "default_hero",
        "DefaultHero",
        vec![
            transform(100.0),
            ComponentInstance {
                type_id: ComponentTypeId::new("game.PlatformProfile"),
                values: json!({}),
            },
        ],
        &revision,
    );
    let _ = revision;

    let (_, doc) = service.open("scenes/legacy.scene.json").expect("open");
    let legacy = jump_control_report(&doc, "legacy_hero").expect("legacy query");
    assert_eq!(legacy.mode, JumpMode::Legacy);
    assert_eq!(legacy.jump_velocity, None, "no velocity may be derived");
    assert_eq!(legacy.legacy_jump_force, Some(400.0));
    assert!(legacy.legacy_controls_jump);
    assert!(legacy.jump_unit.contains("impulse"));

    let defaulted = jump_control_report(&doc, "default_hero").expect("default query");
    assert_eq!(defaulted.mode, JumpMode::Profile);
    assert_eq!(defaulted.jump_velocity, Some(650.0));
    assert_eq!(
        defaulted.provenance,
        "runtime-default:PlatformProfile::default()"
    );
}

#[test]
fn frozen_corpus_deterministic_across_runs_and_seeds() {
    // Direct generator corpus (native side of TASK-621 AC3):
    // same seed + declared parameters => identical bytes.
    let params = json!({
        "platform_count": 2, "pickup_count": 1,
        "level_width": 800, "enemy_speed": 60,
    });
    let a = serde_json::to_vec(&build_fragment(42, "1.0.0", &params)).expect("fragment a");
    let b = serde_json::to_vec(&build_fragment(42, "1.0.0", &params)).expect("fragment b");
    assert_eq!(a, b, "same seed must reproduce the fragment");
    assert_eq!(
        editor_model::revision::revision_of_bytes(&a),
        SEED42_FRAGMENT_REVISION,
        "seed-42 corpus pin drifted"
    );
    let c = serde_json::to_vec(&build_fragment(43, "1.0.0", &params)).expect("fragment c");
    assert_ne!(a, c, "a different seed must change the fragment");

    // Two independent consumer runs: identical corpus fingerprint.
    let dir_a = TempDir::new("corpus-a");
    let dir_b = TempDir::new("corpus-b");
    let ra = run_kit_platformer(&default_request(&dir_a)).expect("run a");
    let rb = run_kit_platformer(&default_request(&dir_b)).expect("run b");
    assert_eq!(ra.fragment_revision, SEED42_FRAGMENT_REVISION);
    assert_eq!(ra.fragment_revision, rb.fragment_revision);
    assert_eq!(ra.surfaces, rb.surfaces);
}

#[test]
fn binary_runs_from_foreign_cwd_with_jump_parameters() {
    let dir = TempDir::new("binary");
    let out = Command::new(env!("CARGO_BIN_EXE_kit-platformer"))
        .args(["--project-dir", dir.path().to_str().expect("utf8 dir")])
        .args(["--jump-velocity", "1000"])
        .args(["--enemy-speed", "0"])
        .current_dir(std::env::temp_dir())
        .output()
        .expect("run kit-platformer binary");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "kit binary failed: status={} stdout={stdout} stderr={stderr}",
        out.status
    );
    assert!(stdout.contains("jump_velocity=1000"), "stdout: {stdout}");
    assert!(
        stdout.contains("jump_unit=world units/s (take-off velocity)"),
        "stdout: {stdout}"
    );
    assert!(
        stdout.contains("jump_provenance=authored:game.PlatformProfile.jump_velocity"),
        "stdout: {stdout}"
    );
    assert!(
        stdout.contains("legacy_controls_jump=false"),
        "stdout: {stdout}"
    );
    assert!(
        stdout.contains("surface.platform_0=one-way"),
        "stdout: {stdout}"
    );
    assert!(
        stdout.contains("surface.decoration=decorative"),
        "stdout: {stdout}"
    );
    assert!(
        stdout.contains("apex_jump_velocity_650=145.50"),
        "stdout: {stdout}"
    );
    assert!(
        stdout.contains("apex_jump_velocity_declared=348.83"),
        "stdout: {stdout}"
    );
    assert!(stdout.contains("OK kit platformer"), "stdout: {stdout}");
    assert!(
        dir.path().join("scenes/kit621.scene.json").is_file(),
        "binary must create the kit scene under the argument project dir"
    );
}
