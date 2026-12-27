//! TASK-614 (BR-04): zero health emits exactly one defeat through
//! the shared marker (`MatchOutcome`), inside the existing
//! hazard → enemy → fall → health → goal precedence, and restart
//! restores the authored pool. No alternative marker is created:
//! the defeat is `MatchOutcome::LoseHealth` with its latch tick in
//! `MatchState::outcome_tick` — the same pair the Inspector
//! publishes and the agentic RESULT line prints.

use std::time::Duration;

use bevy::prelude::*;
use gameplay_runtime::components::{EnemyPatrol, Health};
use gameplay_runtime::runtime::DEFAULT_TICK_DT_SECS;
use gameplay_runtime::{
    EnemyDirection, Goal, Hazard, MatchOutcome, MatchState, Pickup, PlayerController, TickInput,
    add_manual_update_stack, apply_tick_input, reset_match_state, restore_match_state,
    set_manual_clock,
};

fn test_app() -> App {
    let mut app = App::new();
    add_manual_update_stack(
        &mut app,
        Duration::from_secs_f32(DEFAULT_TICK_DT_SECS),
        true,
    );
    app.update(); // warm-up on the empty world
    app
}

fn tick(app: &mut App) {
    apply_tick_input(app.world_mut(), &TickInput::NONE);
    set_manual_clock(
        app.world_mut(),
        Duration::from_secs_f32(DEFAULT_TICK_DT_SECS),
    );
    app.update();
}

fn damage(app: &mut App, delta: f32) {
    let world = app.world_mut();
    let player = world
        .iter_entities()
        .map(|e| e.id())
        .find(|e| world.get::<PlayerController>(*e).is_some())
        .expect("player");
    let tick = world.resource::<MatchState>().tick;
    let mut health = world.get_mut::<Health>(player).expect("health pool");
    assert!(health.apply_delta(delta, tick), "test damage must land");
}

/// Player with a 3-pool at the origin and one pickup on top of it
/// (so a win is available once collected). The goal starts far
/// away; tests move it onto the player on the exact tick the
/// lethal damage lands, so defeat and would-be win coincide in
/// one outcome evaluation.
fn coincident_app() -> App {
    let mut app = test_app();
    let world = app.world_mut();
    world.spawn((
        Name::new("Player"),
        Transform::from_translation(Vec3::ZERO),
        PlayerController::default(),
        Health::new(3.0, 3.0),
    ));
    world.spawn((
        Name::new("Pickup"),
        Transform::from_translation(Vec3::ZERO),
        Pickup,
    ));
    world.spawn((
        Name::new("Goal"),
        Transform::from_translation(Vec3::new(500.0, 0.0, 0.0)),
        Goal,
    ));
    reset_match_state(world);
    app
}

fn move_named(app: &mut App, name: &str, x: f32) {
    let world = app.world_mut();
    let entity = world
        .iter_entities()
        .map(|e| e.id())
        .find(|e| world.get::<Name>(*e).is_some_and(|n| n.as_str() == name))
        .expect(name);
    world.get_mut::<Transform>(entity).unwrap().translation.x = x;
}

#[test]
fn zero_health_defeats_once_even_when_goal_is_touched() {
    let mut app = coincident_app();
    tick(&mut app); // collects the pickup; health intact, goal far
    let state = app.world().resource::<MatchState>();
    assert_eq!(state.score, 1, "pickup collected before the lethal hit");
    assert_eq!(state.outcome.as_str(), "playing");

    damage(&mut app, -3.0);
    move_named(&mut app, "Goal", 0.0); // goal contact lands this tick
    tick(&mut app);
    let state = app.world().resource::<MatchState>();
    assert_eq!(
        state.outcome,
        MatchOutcome::LoseHealth,
        "zero health must defeat (not win) on the coincident goal tick"
    );
    assert_eq!(state.outcome.as_str(), "lose_health");
    let latch = state.outcome_tick.expect("terminal tick latched");
    assert_eq!(latch, state.tick, "outcome_tick is the latching tick");

    // Exactly one defeat: further ticks never re-emit or flip it.
    for _ in 0..3 {
        tick(&mut app);
    }
    let state = app.world().resource::<MatchState>();
    assert_eq!(state.outcome, MatchOutcome::LoseHealth);
    assert_eq!(state.outcome_tick, Some(latch), "single latch tick");
}

#[test]
fn alive_player_on_goal_still_wins() {
    let mut app = coincident_app();
    move_named(&mut app, "Goal", 0.0);
    tick(&mut app);
    let state = app.world().resource::<MatchState>();
    assert_eq!(
        state.outcome,
        MatchOutcome::Win,
        "a living player touching the goal with every pickup wins"
    );
}

#[test]
fn enemy_and_hazard_precede_health_without_duplicating_outcome() {
    // Enemy on the player the same tick health empties: the enemy
    // motive keeps precedence, one outcome only.
    let mut app = coincident_app();
    let world = app.world_mut();
    world.spawn((
        Name::new("Enemy"),
        Transform::from_translation(Vec3::new(500.0, 0.0, 0.0)),
        EnemyPatrol::default(),
        EnemyDirection::default(),
    ));
    tick(&mut app); // pickup collected, enemy far
    damage(&mut app, -3.0);
    move_named(&mut app, "Enemy", 0.0); // enemy contact + lethal same tick
    tick(&mut app);
    let state = app.world().resource::<MatchState>();
    assert_eq!(state.outcome, MatchOutcome::LoseEnemy);

    // Hazard likewise precedes health.
    let mut app = coincident_app();
    let world = app.world_mut();
    world.spawn((
        Name::new("Hazard"),
        Transform::from_translation(Vec3::new(500.0, 0.0, 0.0)),
        Hazard,
    ));
    tick(&mut app);
    damage(&mut app, -3.0);
    move_named(&mut app, "Hazard", 0.0);
    tick(&mut app);
    let state = app.world().resource::<MatchState>();
    assert_eq!(state.outcome, MatchOutcome::LoseHazard);
}

#[test]
fn restore_after_health_defeat_restores_pool_and_clears_outcome() {
    let mut app = coincident_app();
    tick(&mut app);
    damage(&mut app, -2.0); // pool 1
    tick(&mut app);
    damage(&mut app, -1.0); // pool 0
    move_named(&mut app, "Goal", 0.0);
    tick(&mut app);
    assert_eq!(
        app.world().resource::<MatchState>().outcome,
        MatchOutcome::LoseHealth
    );

    restore_match_state(app.world_mut());
    let world = app.world();
    let state = world.resource::<MatchState>();
    assert_eq!(state.outcome, MatchOutcome::Playing, "retry clears defeat");
    assert_eq!(state.outcome_tick, None);
    assert_eq!(state.score, 0);
    let player = world
        .iter_entities()
        .map(|e| e.id())
        .find(|e| world.get::<PlayerController>(*e).is_some())
        .expect("player after restore");
    let health = world.get::<Health>(player).expect("pool after restore");
    assert_eq!(health.current, 3.0, "retry restores authored health");

    // And the restored run plays on (pickup respawned, pool alive).
    tick(&mut app);
    assert_eq!(
        app.world().resource::<MatchState>().outcome.as_str(),
        "playing"
    );
}

#[test]
fn declared_immunity_blocks_inside_window_and_expires() {
    let mut pool = Health::new(3.0, 3.0);
    pool.immunity_ticks = 3;
    assert!(pool.apply_delta(-1.0, 10));
    assert_eq!(pool.current, 2.0);
    assert!(!pool.apply_delta(-1.0, 11), "inside window: ignored");
    assert!(!pool.apply_delta(-1.0, 12), "inside window: ignored");
    assert_eq!(pool.current, 2.0);
    assert!(pool.apply_delta(-1.0, 13), "window expired at t+3");
    assert_eq!(pool.current, 1.0);
    // Healing is not damage: immunity never blocks it, clamp holds.
    assert!(pool.apply_delta(99.0, 13));
    assert_eq!(pool.current, 3.0, "heal clamps at max");
    assert!(!pool.apply_delta(f32::NAN, 13), "non-finite rejected");
    assert!(pool.apply_delta(-99.0, 20));
    assert_eq!(pool.current, 0.0, "damage clamps at the floor");
    assert!(pool.is_depleted());
}

#[test]
fn no_pool_keeps_previous_outcomes() {
    // Control: without a Health pool the pre-TASK-614 behaviour is
    // unchanged — hazard defeats, goal wins, nothing reads health.
    let mut app = test_app();
    let world = app.world_mut();
    world.spawn((
        Name::new("Player"),
        Transform::from_translation(Vec3::ZERO),
        PlayerController::default(),
    ));
    world.spawn((
        Name::new("Hazard"),
        Transform::from_translation(Vec3::ZERO),
        Hazard,
    ));
    reset_match_state(world);
    tick(&mut app);
    assert_eq!(
        app.world().resource::<MatchState>().outcome,
        MatchOutcome::LoseHazard
    );
}
