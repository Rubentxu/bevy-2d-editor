//! Native preview-profile test (TASK-190): the registration path
//! `start_engine` consumes (`add_preview_gameplay_systems`) runs the
//! shared `gameplay-runtime` systems over entities constructed
//! through the shared parsers/markers, reaching the same analytic
//! state the headless and export profiles reach in
//! `examples-bevy-harness/tests/shared_runtime_equivalence.rs`
//! (player (60, 40), enemy x = 30 heading right, pickup collected).
//!
//! The wasm `start_engine` entry point itself cannot run natively
//! (`#[cfg(target_arch = "wasm32")]`, DefaultPlugins + window +
//! browser); what runs here is the exact registration function it
//! calls via `PreviewGameplayPlugin`, plus a PlayMode-gating check:
//! in Edit mode the shared systems stay off, unlike the ungated
//! headless/export manual-tick profiles (declared schedule-policy
//! difference, not a gameplay difference).
//!
//! Run explicitly:
//!
//! ```text
//! bld rust cargo test -p editor-bevy --test shared_gameplay_preview
//! ```

use std::collections::BTreeMap;
use std::time::Duration;

use bevy::input::InputPlugin;
use bevy::prelude::*;
use editor_bevy::{PlayMode, add_preview_gameplay_systems};
use gameplay_runtime::{
    ANALYTIC_TOLERANCE, DEFAULT_TICK_DT_SECS, EnemyDirection, EntitySnapshot, POSITION_TOLERANCE,
    Pickup, SceneSnapshot, TickInput, apply_tick_input, parse_enemy_patrol,
    parse_player_controller, set_manual_clock, snapshot_scene,
};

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

fn build_app(play_mode: PlayMode) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(InputPlugin);
    app.world_mut().insert_resource(play_mode);
    add_preview_gameplay_systems(&mut app);
    let tick_dt = Duration::from_secs_f32(DEFAULT_TICK_DT_SECS);
    set_manual_clock(app.world_mut(), tick_dt);
    // Warm-up on the still-empty world (zero effective delta), then
    // spawn through the shared construction — same order as
    // `HeadlessRunner::with_options`.
    app.update();
    let world = app.world_mut();
    world.spawn((
        Name::new("Player"),
        Transform::default(),
        parse_player_controller(&serde_json::json!({"speed": 200.0, "jump_force": 400.0})),
    ));
    world.spawn((
        Name::new("Enemy"),
        Transform::default(),
        parse_enemy_patrol(&serde_json::json!({"speed": 60.0, "patrol_range": 150.0})),
        EnemyDirection::default(),
    ));
    world.spawn((Name::new("Pickup"), Transform::default(), Pickup));
    world.spawn((Name::new("Ground"), Transform::default()));
    app
}

fn run_scenario(app: &mut App) {
    let tick_dt = Duration::from_secs_f32(DEFAULT_TICK_DT_SECS);
    for input in &SCENARIO {
        apply_tick_input(app.world_mut(), input);
        set_manual_clock(app.world_mut(), tick_dt);
        app.update();
    }
}

fn expected_final() -> SceneSnapshot {
    SceneSnapshot {
        entities: BTreeMap::from([
            (
                "Player".to_string(),
                EntitySnapshot {
                    translation: [60.0, 40.0, 0.0],
                    enemy_direction: None,
                },
            ),
            (
                "Enemy".to_string(),
                EntitySnapshot {
                    translation: [30.0, 0.0, 0.0],
                    enemy_direction: Some(1.0),
                },
            ),
            (
                "Ground".to_string(),
                EntitySnapshot {
                    translation: [0.0, 0.0, 0.0],
                    enemy_direction: None,
                },
            ),
        ]),
    }
}

#[test]
fn preview_registration_runs_shared_gameplay_in_play_mode() {
    let mut app = build_app(PlayMode::Playing);
    run_scenario(&mut app);
    let snap = snapshot_scene(app.world());

    // Analytic expectations (same numbers as headless/export).
    let player = snap.translation("Player").expect("player exists");
    assert!(
        (player[0] - 60.0).abs() < ANALYTIC_TOLERANCE && (player[1] - 40.0).abs() < ANALYTIC_TOLERANCE,
        "player analytic (60, 40), got {player:?}"
    );
    let enemy = snap.translation("Enemy").expect("enemy exists");
    assert!(
        (enemy[0] - 30.0).abs() < ANALYTIC_TOLERANCE,
        "enemy analytic x=30, got {enemy:?}"
    );
    assert!(snap.translation("Pickup").is_none(), "pickup collected");

    // Cross-profile equivalence form: snapshot comparison against
    // the expected state at the replay tolerance succeeds, and a
    // deliberately wrong expectation is detected (preview profile
    // deliberate-failure detection, TASK-190 AC1).
    snap.compare(&expected_final(), POSITION_TOLERANCE)
        .expect("preview final state must match the shared expected state");

    let mut wrong = expected_final();
    wrong.entities.get_mut("Player").unwrap().translation[1] = 999.0;
    let err = snap
        .compare(&wrong, POSITION_TOLERANCE)
        .expect_err("deliberately wrong expectation must be detected in the preview profile");
    assert!(err.contains("Player"), "error names the entity: {err}");
}

#[test]
fn preview_registration_is_gated_in_edit_mode() {
    let mut app = build_app(PlayMode::Edit);
    run_scenario(&mut app);
    let snap = snapshot_scene(app.world());

    // Gated off in Edit: nothing moves, nothing is collected. This
    // is the preview's schedule policy only — the systems and
    // construction are identical to the ungated profiles.
    assert_eq!(snap.translation("Player"), Some([0.0, 0.0, 0.0]));
    assert_eq!(snap.translation("Enemy"), Some([0.0, 0.0, 0.0]));
    assert_eq!(snap.entities["Enemy"].enemy_direction, Some(1.0));
    assert!(
        snap.translation("Pickup").is_some(),
        "pickup untouched while gated in Edit mode"
    );
}
