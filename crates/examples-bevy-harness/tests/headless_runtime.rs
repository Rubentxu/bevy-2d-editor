//! Integration test (TASK-173): headless Bevy runtime with a
//! controlled clock.
//!
//! The test is marked `#[ignore]` so the default `cargo test` run does
//! not pay the Bevy compile cost (same convention as the other harness
//! tests). To run explicitly:
//!
//! ```text
//! bld rust cargo test -p examples-bevy-harness --test headless_runtime -- --ignored
//! ```
//!
//! What this test proves (AC1):
//!
//! 1. The real `platformer-minimal` scene executes headless — no
//!    window, no renderer, no wall-clock sleeps — through the existing
//!    gameplay plugins (player movement, jump, enemy patrol, pickup
//!    collision), driven by explicit per-tick `TickInput`s on a fixed
//!    0.1 s manual clock.
//! 2. Replaying the same scene + inputs twice yields the same state
//!    within `POSITION_TOLERANCE` (1e-4); discrete state (entity
//!    presence, patrol direction) matches exactly.
//! 3. The simulation does not depend on presentation: after stripping
//!    every `Sprite`/`EditorSpriteAsset`, the same inputs produce the
//!    same snapshot.
//! 4. Different inputs diverge (single RIGHT tick, no jump) and the
//!    snapshot comparison detects it.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use bevy::prelude::*;
use editor_model::scene_asset::SceneAssetDocument;
use examples_bevy_harness::{
    ANALYTIC_TOLERANCE, HeadlessRunner, POSITION_TOLERANCE, TickInput,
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

/// Fixed scenario (dt = 0.1 s/tick, player speed 200, jump_force 400,
/// enemy patrol speed 60 — all schema-declared in the sample JSON):
///   t0 NONE        — player idle at origin; pickup overlaps → despawn
///   t1 RIGHT       — player x = 20
///   t2 RIGHT       — player x = 40
///   t3 RIGHT+JUMP  — player x = 60, y = 400 * 0.1 = 40
///   t4 NONE        — idle; enemy has patrolled 5 * 60 * 0.1 = 30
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

fn run_scenario() -> examples_bevy_harness::SceneSnapshot {
    let assets = load_sample_assets();
    let mut runner = HeadlessRunner::new(&assets);
    runner.run(&SCENARIO);
    runner.snapshot()
}

fn assert_close(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() < ANALYTIC_TOLERANCE,
        "{what}: expected ≈ {expected}, got {actual}"
    );
}

#[test]
#[ignore = "Run explicitly with: bld rust cargo test -p examples-bevy-harness --test headless_runtime -- --ignored"]
fn headless_scenario_matches_analytic_expectations() {
    let assets = load_sample_assets();
    let mut runner = HeadlessRunner::new(&assets);

    // The constructor's warm-up update must not move anything.
    let initial = runner.snapshot();
    assert_close(
        initial.translation("Player").unwrap()[0],
        0.0,
        "player x after construction",
    );
    assert_close(
        initial.translation("Enemy").unwrap()[0],
        0.0,
        "enemy x after construction",
    );
    assert!(
        initial.translation("Pickup").is_some(),
        "pickup exists before tick 0"
    );

    runner.run(&SCENARIO);
    let final_state = runner.snapshot();

    let player = final_state.translation("Player").expect("player exists");
    assert_close(player[0], 60.0, "player x after RIGHT x3");
    assert_close(player[1], 40.0, "player y after one jump impulse");

    let enemy = final_state.translation("Enemy").expect("enemy exists");
    assert_close(enemy[0], 30.0, "enemy x after 5 patrol ticks");
    assert_eq!(
        final_state.entities["Enemy"].enemy_direction,
        Some(1.0),
        "enemy still patrolling right (never reached patrol_range)"
    );

    assert!(
        final_state.translation("Pickup").is_none(),
        "pickup despawned on tick 0 (player overlapped it at the origin)"
    );
    assert!(
        final_state.translation("Ground").is_some(),
        "ground untouched by gameplay"
    );
}

#[test]
#[ignore = "Run explicitly with: bld rust cargo test -p examples-bevy-harness --test headless_runtime -- --ignored"]
fn headless_replay_is_deterministic_within_tolerance() {
    let first = run_scenario();
    let second = run_scenario();
    first
        .compare(&second, POSITION_TOLERANCE)
        .expect("same scene + same inputs must replay to the same state");
}

#[test]
#[ignore = "Run explicitly with: bld rust cargo test -p examples-bevy-harness --test headless_runtime -- --ignored"]
fn headless_simulation_does_not_depend_on_presentation() {
    let with_presentation = run_scenario();

    let assets = load_sample_assets();
    let mut runner = HeadlessRunner::new(&assets);
    runner.strip_presentation();
    let sprites_left = runner
        .world()
        .iter_entities()
        .filter(|e| runner.world().get::<Sprite>(e.id()).is_some())
        .count();
    assert_eq!(
        sprites_left, 0,
        "strip_presentation must remove every Sprite before the replay"
    );

    runner.run(&SCENARIO);
    let without_presentation = runner.snapshot();
    with_presentation
        .compare(&without_presentation, POSITION_TOLERANCE)
        .expect("simulation result must not depend on presentation components");
}

#[test]
#[ignore = "Run explicitly with: bld rust cargo test -p examples-bevy-harness --test headless_runtime -- --ignored"]
fn headless_different_inputs_diverge_and_compare_detects_it() {
    let reference = run_scenario();

    // Move right on tick 0: the player leaves the pickup's hitbox
    // before the collision system runs, so the pickup survives.
    let diverged_inputs = [
        TickInput::RIGHT,
        TickInput::NONE,
        TickInput::NONE,
        TickInput::NONE,
        TickInput::NONE,
    ];
    let assets = load_sample_assets();
    let mut runner = HeadlessRunner::new(&assets);
    runner.run(&diverged_inputs);
    let diverged = runner.snapshot();

    // Player moved right exactly once (x = 200 * 0.1) and never jumped,
    // unlike the reference run (x = 60, y = 40): positions alone prove
    // the inputs drove the simulation. (Pickup survival is not asserted
    // here: whether movement or collision runs first within tick 0 is
    // intentionally not relied upon.)
    let player = diverged.translation("Player").expect("player exists");
    assert_close(player[0], 20.0, "player x after a single RIGHT tick");
    assert_close(player[1], 0.0, "player y without jump");
    assert!(
        reference.compare(&diverged, POSITION_TOLERANCE).is_err(),
        "snapshot comparison must detect the divergent replay"
    );
}
