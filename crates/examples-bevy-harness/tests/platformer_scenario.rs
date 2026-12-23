//! Integration test (TASK-175): headless testing SDK over the real
//! platformer gameplay state — the agent-first scenario.
//!
//! Marked `#[ignore]` like the other harness tests (default runs do
//! not pay the Bevy compile cost). Run explicitly:
//!
//! ```text
//! bld rust cargo test -p examples-bevy-harness --test platformer_scenario -- --ignored
//! ```
//!
//! ## What this proves (AC1)
//!
//! An agent with no GUI creates the runtime, drives explicit tick
//! inputs and validates — over real simulated state, through the
//! typed assertions in `src/testing.rs`:
//!
//! - **movement**: `ArrowRight` ticks move the player
//!   `speed * dt` = 200 * 0.1 = 20 units/tick; implied velocity
//!   recovers the schema-declared 200 px/s.
//! - **jump**: one `Space` rising-edge tick raises the player by
//!   `jump_force * dt` = 400 * 0.1 = 40 units (implied vy = 400 px/s
//!   on that tick); uninvolved entities (Enemy patrol, Ground) are
//!   unaffected by player input.
//! - **grounding/landing contact**: the player starts grounded
//!   (`y = ground_y`) and stays grounded while running without
//!   jumping; after the jump tick it is airborne. See "Landing
//!   limit" below for what is *not* claimed.
//! - **pickup event**: the overlapping `Pickup` despawns on the
//!   first idle tick (entity absence is asserted state).
//!
//! ## Deliberate failure
//!
//! `deliberate_false_expectations_are_detected` passes precisely
//! because false expectations *fail*: expecting a landing right
//! after the jump, expecting the player at x = 999, and expecting
//! the despawned pickup to still exist all return `Err`. The SDK
//! cannot give green to any expectation.
//!
//! ## Comparison with the GUI journey (TASK-41)
//!
//! `frontend/tests/task41-canonical-game.spec.ts` (UAT-SHARED-001)
//! drives a newcomer from an empty project through the real UI and
//! asserts: two actors created/named with distinct ids; `Sprite2D`
//! on both; the built-in jump recipe opens a graph containing
//! `sensor.key_pressed` + `actuator.apply_impulse`; Play mode is
//! entered and stopped; save/reopen preserves ids, names and
//! sprites. It does **not** assert numeric movement/jump results —
//! play is checked by mode transitions and entity visibility only.
//!
//! This headless scenario covers the complementary half: the same
//! named actors (`Player`, `Enemy`, `Ground`, `Pickup`) exist in a
//! real loaded scene, and the behaviour behind that jump recipe —
//! key input produces horizontal velocity and an upward jump
//! impulse — is asserted numerically over simulated state. What
//! the GUI spec covers that headless does not: authoring from
//! empty, sprite/logic wiring through the editor, save/reopen
//! persistence (its layer-after-reload case is NOT_RUN by design).
//! The two are complementary, neither replaces the other; per
//! instructions the Playwright spec was not re-run here — the
//! comparison is against its stated expectations.
//!
//! ## Scene anchor and landing limit (declared differences)
//!
//! The anchor `examples/demo-plataformas` is an editor main-scene
//! JSON whose Player carries an `editor.LogicBinding` to frontend
//! logic graphs, not the `game.PlayerController` component the
//! harness plugins query (`movement.rs`/`jump.rs` are
//! `With<PlayerController>`), and its format is not the
//! `SceneAssetDocument` the `HeadlessRunner` spawns. It therefore
//! cannot execute movement headless as-is; this scenario uses
//! `examples/platformer-minimal` — the real scene the harness and
//! TASK-173 already execute — and declares that substitution.
//!
//! Landing: the harness jump is an impulse-only witness (no
//! gravity; see `src/jump.rs`), so the player remains airborne
//! after jumping instead of falling back. Gravity + floor landing
//! is frontend Play behaviour (TASK-147). The SDK's
//! grounded/airborne checks are pure state assertions, so a real
//! fall-and-land validates through them unchanged when a gravity
//! system exists; today the false-landing detection test proves
//! the assertion cannot silently pass. Export (TASK-61) is out of
//! this cut: it is already covered by `export_minimal` /
//! `export_character`, and the headless runner exposes no export
//! surface.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use editor_model::scene_asset::SceneAssetDocument;
use examples_bevy_harness::{
    ANALYTIC_TOLERANCE, HeadlessRunner, TickInput, assert_airborne, assert_delta_near,
    assert_entity_absent, assert_entity_present, assert_grounded, assert_position_near,
    implied_velocity,
};

/// Player starts at the origin on the ground plane (y = 0).
const GROUND_Y: f32 = 0.0;
/// Schema-declared in `player.actor.json` (`game.PlayerController`).
const PLAYER_SPEED: f32 = 200.0;
const JUMP_FORCE: f32 = 400.0;
/// Fixed headless tick (TASK-173 `DEFAULT_TICK_DT_SECS`).
const DT: f32 = 0.1;

fn load_sample_assets() -> BTreeMap<String, SceneAssetDocument> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("examples")
        .join("platformer-minimal");
    let mut assets_by_path: BTreeMap<String, SceneAssetDocument> = BTreeMap::new();
    for (logical_path, rel) in [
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
    ] {
        let abs = dir.join(rel);
        let raw =
            fs::read_to_string(&abs).unwrap_or_else(|e| panic!("read {}: {}", abs.display(), e));
        let doc: SceneAssetDocument =
            serde_json::from_str(&raw).unwrap_or_else(|e| panic!("parse {}: {}", abs.display(), e));
        assets_by_path.insert(logical_path.to_string(), doc);
    }
    assets_by_path
}

/// Fail the test with the SDK's descriptive error when an
/// expectation that must hold does not.
fn expect_ok(result: Result<(), String>, what: &str) {
    if let Err(e) = result {
        panic!("{what}: {e}");
    }
}

#[test]
#[ignore = "Run explicitly with: bld rust cargo test -p examples-bevy-harness --test platformer_scenario -- --ignored"]
fn agent_validates_movement_jump_and_grounding_headless() {
    let assets = load_sample_assets();
    let mut runner = HeadlessRunner::new(&assets);

    // t0 (construction moves nothing): the real scene is loaded,
    // the player rests grounded on the ground plane.
    let start = runner.snapshot();
    for name in ["Player", "Enemy", "Ground", "Pickup"] {
        expect_ok(
            assert_entity_present(&start, name),
            "scene entities present at t0",
        );
    }
    expect_ok(
        assert_grounded(&start, "Player", GROUND_Y, ANALYTIC_TOLERANCE),
        "player grounded at start",
    );

    // t1 NONE: idle tick; the pickup overlapping the player at the
    // origin despawns (pickup event as entity absence).
    runner.tick(TickInput::NONE);
    let after_idle = runner.snapshot();
    expect_ok(
        assert_entity_absent(&after_idle, "Pickup"),
        "pickup collected on idle tick",
    );
    expect_ok(
        assert_grounded(&after_idle, "Player", GROUND_Y, ANALYTIC_TOLERANCE),
        "player still grounded after idle tick",
    );

    // t2–t3 RIGHT ×2: movement at the declared speed, still
    // grounded; implied velocity over the two ticks is 200 px/s.
    runner.run(&[TickInput::RIGHT, TickInput::RIGHT]);
    let after_run = runner.snapshot();
    expect_ok(
        assert_delta_near(
            &after_idle,
            &after_run,
            "Player",
            [2.0 * PLAYER_SPEED * DT, 0.0],
            ANALYTIC_TOLERANCE,
        ),
        "player moved right at declared speed",
    );
    expect_ok(
        assert_grounded(&after_run, "Player", GROUND_Y, ANALYTIC_TOLERANCE),
        "player grounded while running",
    );
    let v = implied_velocity(&after_idle, &after_run, "Player", 2.0 * DT)
        .expect("velocity computable for present entities");
    assert!(
        (v[0] - PLAYER_SPEED).abs() < ANALYTIC_TOLERANCE && v[1].abs() < ANALYTIC_TOLERANCE,
        "implied run velocity ≈ ({PLAYER_SPEED}, 0), got {v:?}"
    );

    // t4 RIGHT+JUMP: one jump impulse tick — x advances one more
    // step, y rises by jump_force * dt; player now airborne.
    runner.tick(TickInput {
        left: false,
        right: true,
        jump: true,
    });
    let after_jump = runner.snapshot();
    expect_ok(
        assert_position_near(
            &after_jump,
            "Player",
            [3.0 * PLAYER_SPEED * DT, JUMP_FORCE * DT],
            ANALYTIC_TOLERANCE,
        ),
        "player position after jump tick",
    );
    expect_ok(
        assert_airborne(&after_jump, "Player", GROUND_Y, 1.0),
        "player airborne after jump",
    );
    let v_jump =
        implied_velocity(&after_run, &after_jump, "Player", DT).expect("jump velocity computable");
    assert!(
        (v_jump[0] - PLAYER_SPEED).abs() < ANALYTIC_TOLERANCE
            && (v_jump[1] - JUMP_FORCE).abs() < ANALYTIC_TOLERANCE,
        "implied jump-tick velocity ≈ ({PLAYER_SPEED}, {JUMP_FORCE}), got {v_jump:?}"
    );

    // t5–t6 NONE ×2: harness has no gravity (declared limit), so
    // the player holds altitude; the Enemy has patrolled freely
    // for 6 ticks (6 * 60 * 0.1) and Ground never moved.
    runner.run(&[TickInput::NONE, TickInput::NONE]);
    let settled = runner.snapshot();
    expect_ok(
        assert_airborne(&settled, "Player", GROUND_Y, 1.0),
        "player holds altitude without gravity (no false landing)",
    );
    expect_ok(
        assert_position_near(&settled, "Enemy", [36.0, GROUND_Y], ANALYTIC_TOLERANCE),
        "enemy patrolled 6 ticks unaffected by player input",
    );
    expect_ok(
        assert_position_near(&settled, "Ground", [0.0, GROUND_Y], ANALYTIC_TOLERANCE),
        "ground untouched by gameplay",
    );
}

#[test]
#[ignore = "Run explicitly with: bld rust cargo test -p examples-bevy-harness --test platformer_scenario -- --ignored"]
fn deliberate_false_expectations_are_detected() {
    let assets = load_sample_assets();
    let mut runner = HeadlessRunner::new(&assets);
    runner.run(&[
        TickInput::NONE,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput {
            left: false,
            right: true,
            jump: true,
        },
    ]);
    let airborne = runner.snapshot();

    // True expectations pass (detection is selective, not "always Err").
    expect_ok(
        assert_airborne(&airborne, "Player", GROUND_Y, 1.0),
        "airborne expectation holds",
    );
    expect_ok(
        assert_entity_absent(&airborne, "Pickup"),
        "pickup absence holds",
    );

    // False expectations must each be detected as Err:
    // 1. Claiming a landing immediately after the jump.
    let err = assert_grounded(&airborne, "Player", GROUND_Y, ANALYTIC_TOLERANCE)
        .expect_err("false landing after jump must be detected");
    assert!(err.contains("Player"), "error names the entity: {err}");
    // 2. Expecting the player somewhere it never reached.
    assert!(
        assert_position_near(&airborne, "Player", [999.0, 40.0], ANALYTIC_TOLERANCE).is_err(),
        "false position must be detected"
    );
    // 3. Expecting no movement from input that did move the player.
    let start = HeadlessRunner::new(&load_sample_assets()).snapshot();
    assert!(
        assert_delta_near(&start, &airborne, "Player", [0.0, 0.0], ANALYTIC_TOLERANCE).is_err(),
        "false 'no movement' must be detected"
    );
    // 4. Expecting the collected pickup to still exist.
    assert!(
        assert_entity_present(&airborne, "Pickup").is_err(),
        "false pickup presence must be detected"
    );
}
