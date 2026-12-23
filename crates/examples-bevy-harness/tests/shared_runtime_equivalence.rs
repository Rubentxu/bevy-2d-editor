//! Integration test (TASK-190): the shared production gameplay
//! runtime (`gameplay-runtime`) drives identical results in the two
//! natively executable profiles over the same scene and inputs:
//!
//! - **Headless profile** — `HeadlessRunner` over the
//!   `platformer-minimal` sample JSON (loader construction).
//! - **Export profile** — the committed generated BSN spawn code for
//!   the same sample (`bsn_generated`, TASK-64 output) compiled into
//!   an `App` and run under the same shared bundle, controlled clock
//!   and tick inputs. The generated code emits the typed `game.*`
//!   components but not the runtime markers (`EnemyDirection`,
//!   `Pickup`), so the profile seeds them through the shared
//!   `insert_missing_gameplay_markers` construction step — the same
//!   name rules the loader applies at spawn.
//!
//! The editor preview registers the same four systems in Play mode
//! (`editor-bevy`'s `add_preview_gameplay_systems`, wasm32-only entry
//! point); its native registration path is exercised separately in
//! `editor-bevy/tests/shared_gameplay_preview.rs` against the same
//! analytic expectations. The wasm browser run itself is NOT_RUN
//! here (no browser in this environment).
//!
//! Marked `#[ignore]` per harness convention. Run explicitly:
//!
//! ```text
//! bld rust cargo test -p examples-bevy-harness --test shared_runtime_equivalence -- --ignored
//! ```
//!
//! Tolerances (TASK-173/175, reused unchanged): cross-profile
//! comparison at `POSITION_TOLERANCE` (1e-4); analytic expectations
//! (hand-computed `speed * dt * ticks`) at `ANALYTIC_TOLERANCE`
//! (0.5); entity presence and patrol direction exact.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use bevy::asset::AssetPlugin;
use bevy::prelude::*;
use bevy::scene::ScenePlugin as BevyScenePlugin;
use editor_model::scene_asset::SceneAssetDocument;
use examples_bevy_harness::{
    ANALYTIC_TOLERANCE, DEFAULT_TICK_DT_SECS, HeadlessOptions, HeadlessRunner, POSITION_TOLERANCE,
    SceneSnapshot, TickInput, add_gameplay_plugins, apply_tick_input, assert_grounded,
    assert_position_near, insert_missing_gameplay_markers, set_manual_clock, snapshot_scene,
    spawn_platformer_minimal_enemy, spawn_platformer_minimal_ground,
    spawn_platformer_minimal_pickup, spawn_platformer_minimal_player,
};

fn sample_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("examples")
        .join("platformer-minimal")
}

fn load_sample_assets() -> BTreeMap<String, SceneAssetDocument> {
    let dir = sample_dir();
    let asset_paths = [
        (
            "characters/player",
            "scene-assets/characters/player.actor.json",
        ),
        (
            "characters/enemy",
            "scene-assets/characters/enemy.actor.json",
        ),
        (
            "environment/ground",
            "scene-assets/environment/ground.fragment.json",
        ),
        ("effects/pickup", "scene-assets/effects/pickup.actor.json"),
    ];
    let mut assets_by_path: BTreeMap<String, SceneAssetDocument> = BTreeMap::new();
    for (logical_path, rel) in asset_paths.iter() {
        let abs = dir.join(rel);
        let raw =
            fs::read_to_string(&abs).unwrap_or_else(|e| panic!("read {}: {}", abs.display(), e));
        let doc: SceneAssetDocument =
            serde_json::from_str(&raw).unwrap_or_else(|e| panic!("parse {}: {}", abs.display(), e));
        assets_by_path.insert(logical_path.to_string(), doc);
    }
    assets_by_path
}

/// Same fixed scenario as `headless_runtime` (dt = 0.1 s/tick, player
/// speed 200, jump_force 400, enemy patrol speed 60 — schema-declared
/// in the sample JSON): final analytic state player (60, 40), enemy
/// x = 30 heading right, pickup collected on tick 0.
const SCENARIO: [TickInput; 5] = [
    TickInput::NONE,
    TickInput::RIGHT,
    TickInput::RIGHT,
    TickInput {
        left: false,
        right: true,
        jump: true,
    },
    TickInput::NONE,
];

fn spawn_all_generated(mut commands: Commands) {
    spawn_platformer_minimal_player(commands.reborrow());
    spawn_platformer_minimal_enemy(commands.reborrow());
    spawn_platformer_minimal_ground(commands.reborrow());
    spawn_platformer_minimal_pickup(commands);
}

/// Run the export profile; returns (initial, final) snapshots.
fn run_export_profile(jump_enabled: bool) -> (SceneSnapshot, SceneSnapshot) {
    let tick_dt = Duration::from_secs_f32(DEFAULT_TICK_DT_SECS);
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(bevy::input::InputPlugin);
    app.add_plugins((AssetPlugin::default(), BevyScenePlugin));
    add_gameplay_plugins(&mut app, jump_enabled);
    app.add_systems(Startup, spawn_all_generated);
    // Warm-up + spawn update at zero duration: the generated Startup
    // spawner runs, but no gameplay system advances (mirrors the
    // headless runner's empty-world warm-up; here the world is
    // populated by Startup, so the zero-duration clock is what
    // guarantees construction itself moves nothing).
    set_manual_clock(app.world_mut(), Duration::ZERO);
    app.update();
    insert_missing_gameplay_markers(app.world_mut());
    let initial = snapshot_scene(app.world());
    for input in &SCENARIO {
        apply_tick_input(app.world_mut(), input);
        set_manual_clock(app.world_mut(), tick_dt);
        app.update();
    }
    (initial, snapshot_scene(app.world()))
}

fn run_headless_profile(jump_enabled: bool) -> (SceneSnapshot, SceneSnapshot) {
    let assets = load_sample_assets();
    let mut runner = HeadlessRunner::with_options(
        &assets,
        HeadlessOptions {
            jump_enabled,
            ..HeadlessOptions::default()
        },
    );
    let initial = runner.snapshot();
    runner.run(&SCENARIO);
    (initial, runner.snapshot())
}

fn assert_analytic_final(snap: &SceneSnapshot, profile: &str) {
    assert_position_near(snap, "Player", [60.0, 40.0], ANALYTIC_TOLERANCE)
        .unwrap_or_else(|e| panic!("{profile}: {e}"));
    assert_position_near(snap, "Enemy", [30.0, 0.0], ANALYTIC_TOLERANCE)
        .unwrap_or_else(|e| panic!("{profile}: {e}"));
    assert_eq!(
        snap.entities["Enemy"].enemy_direction,
        Some(1.0),
        "{profile}: enemy still patrolling right"
    );
    assert!(
        snap.translation("Pickup").is_none(),
        "{profile}: pickup collected on tick 0"
    );
    assert!(
        snap.translation("Ground").is_some(),
        "{profile}: ground untouched by gameplay"
    );
}

#[test]
#[ignore = "Run explicitly with: bld rust cargo test -p examples-bevy-harness --test shared_runtime_equivalence -- --ignored"]
fn headless_and_export_profiles_are_equivalent() {
    let (headless_initial, headless_final) = run_headless_profile(true);
    let (export_initial, export_final) = run_export_profile(true);

    // Same construction: identical initial snapshots (all four sample
    // entities at their authored transforms, markers seeded).
    headless_initial
        .compare(&export_initial, POSITION_TOLERANCE)
        .expect("headless and export must construct the same initial state");

    // Same scene + same inputs + shared systems/clock/inputs:
    // identical final state within the replay tolerance.
    headless_final
        .compare(&export_final, POSITION_TOLERANCE)
        .expect("headless and export must produce equivalent final state");

    // Both profiles also match the hand-computed analytic state.
    assert_analytic_final(&headless_final, "headless");
    assert_analytic_final(&export_final, "export");
}

#[test]
#[ignore = "Run explicitly with: bld rust cargo test -p examples-bevy-harness --test shared_runtime_equivalence -- --ignored"]
fn deliberate_failure_is_detected_in_both_profiles() {
    let (_, reference) = run_headless_profile(true);

    // Deliberate divergence: jump gate off — the JUMP input is still
    // applied every tick, but no impulse fires (player y stays 0
    // instead of 40). Detected by snapshot comparison in each
    // profile against the jump-enabled reference.
    let (_, headless_no_jump) = run_headless_profile(false);
    let err = reference
        .compare(&headless_no_jump, POSITION_TOLERANCE)
        .expect_err("headless profile must detect the missing jump impulse");
    assert!(err.contains("Player"), "error names the entity: {err}");

    let (_, export_no_jump) = run_export_profile(false);
    let err = reference
        .compare(&export_no_jump, POSITION_TOLERANCE)
        .expect_err("export profile must detect the missing jump impulse");
    assert!(err.contains("Player"), "error names the entity: {err}");

    // TASK-175 deliberate-failure contract in each profile: claiming
    // the player landed (grounded at y=0) after the jump must fail
    // loudly in both, never pass.
    assert!(
        assert_grounded(&reference, "Player", 0.0, ANALYTIC_TOLERANCE).is_err(),
        "headless: false 'landed' expectation must be detected"
    );
    let (_, export_final) = run_export_profile(true);
    assert!(
        assert_grounded(&export_final, "Player", 0.0, ANALYTIC_TOLERANCE).is_err(),
        "export: false 'landed' expectation must be detected"
    );
}
