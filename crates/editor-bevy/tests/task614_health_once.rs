//! TASK-614 (BR-04) — daño una sola vez y causa al morir, en los
//! recorridos compartidos:
//!
//! - **Evaluador compartido** (Player/harness, `evaluate_logic_*`):
//!   la receta `lga_recipe_health` daña solo al actor vinculado,
//!   el contacto sostenido no reaplica (borde ascendente), la
//!   re-entrada sí daña, la inmunidad declarada bloquea dentro de
//!   su ventana y expira, y salud cero emite una sola
//!   `lose_health` aunque la meta se toque ese tick. El reintento
//!   restaura la salud capturada.
//! - **Inspector vs agente**: el par motivo+tick publicado en
//!   `PreviewMetrics` (`set_match_state_with_tick`) es el mismo
//!   par que imprime la línea RESULT agéntica desde `MatchState`
//!   (`outcome` + `outcome_tick`).
//! - **Preview** (productor + dispatch + bus): el contacto
//!   sostenido dispara una vez y dos deltas en el mismo drenaje
//!   resuelven un solo daño.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bevy::prelude::*;
use editor_bevy::actuator_bus::{apply_actuator_outputs, submit_actuator_output};
use editor_bevy::bevy_logic_binding::LogicBinding;
use editor_bevy::logic_dispatch::{dispatch_dirty_bindings, mark_bindings_dirty};
use editor_bevy::logic_evaluator::{
    PortValue, evaluate_logic_bindings_system, reset_headless_logic_state,
};
use editor_bevy::positional_sensors::{
    PositionalSensorSnapshot, SensorActivationLog, update_positional_sensors,
};
use editor_bevy::preview_inspector;
use editor_bevy::sensor_state_cache::SensorStateCache;
use gameplay_runtime::components::{Health, PlatformBody};
use gameplay_runtime::jump::platform_profile_system;
use gameplay_runtime::{
    Goal, MatchState, MovementOwner, Pickup, PlayerController, TickInput, add_manual_update_stack,
    apply_tick_input, reset_match_state, restore_match_state, set_manual_clock,
};

#[path = "support/mod.rs"]
mod support;

fn fresh_session() {
    let session: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
        Arc::new(Mutex::new(support::FakeSessionWithDefaults::default()));
    editor_model::ports::install_composition_root(
        editor_model::ports::CompositionRoot::new().with_editor_session(session),
    );
}

fn sprite40() -> Sprite {
    Sprite {
        custom_size: Some(Vec2::splat(40.0)),
        ..default()
    }
}

fn binding() -> LogicBinding {
    LogicBinding {
        asset_id: "lga_recipe_health".to_string(),
        version: 1,
        dirty: false,
        binding_version: 1,
    }
}

fn health_of(app: &App, name: &str) -> f32 {
    let world = app.world();
    let entity = world
        .iter_entities()
        .map(|e| e.id())
        .find(|e| world.get::<Name>(*e).is_some_and(|n| n.as_str() == name))
        .expect(name);
    world
        .get::<Health>(entity)
        .unwrap_or_else(|| panic!("{name} health"))
        .current
}

/// Move the `Hazard`-named source currently at `from_x` (the
/// recipe tag matches the exact name `Hazard`; two sources share
/// it, positions distinguish them).
fn move_hazard_from(app: &mut App, from_x: f32, to_x: f32) {
    let world = app.world_mut();
    let entity = world
        .iter_entities()
        .map(|e| e.id())
        .find(|e| {
            world
                .get::<Name>(*e)
                .is_some_and(|n| n.as_str() == "Hazard")
                && (world.get::<Transform>(*e).unwrap().translation.x - from_x).abs() < 0.01
        })
        .unwrap_or_else(|| panic!("Hazard at {from_x}"));
    world.get_mut::<Transform>(entity).unwrap().translation.x = to_x;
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

fn tick(app: &mut App) {
    apply_tick_input(app.world_mut(), &TickInput::NONE);
    set_manual_clock(
        app.world_mut(),
        Duration::from_secs_f32(gameplay_runtime::runtime::DEFAULT_TICK_DT_SECS),
    );
    app.update();
}

/// Shared-evaluator tape (Player/harness wiring: manual stack +
/// positional producer + shared binding evaluation before the
/// platform integrator, same registration as `play-window`).
#[test]
fn shared_evaluator_sustained_once_immunity_single_defeat_retry_and_inspector_parity() {
    fresh_session();
    reset_headless_logic_state();

    let mut app = App::new();
    add_manual_update_stack(
        &mut app,
        Duration::from_secs_f32(gameplay_runtime::runtime::DEFAULT_TICK_DT_SECS),
        true,
    );
    app.init_resource::<PositionalSensorSnapshot>();
    app.init_resource::<SensorActivationLog>();
    app.init_resource::<SensorStateCache>();
    app.init_resource::<Assets<Image>>();
    app.edit_schedule(Update, |schedule| {
        schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
    });
    app.add_systems(
        Update,
        (
            update_positional_sensors.before(evaluate_logic_bindings_system),
            evaluate_logic_bindings_system.before(platform_profile_system),
        ),
    );
    app.update(); // warm-up on the empty world

    let world = app.world_mut();
    // Hero: the match player, logic-owned (explicit owner) so the
    // shared evaluator runs its bound health recipe on it.
    world.spawn((
        Name::new("Hero"),
        Transform::from_translation(Vec3::ZERO),
        sprite40(),
        PlayerController::default(),
        MovementOwner::Logic,
        binding(),
        Health::new(3.0, 3.0),
        PlatformBody::default(),
    ));
    // Bystander: second bound actor with declared immunity; its
    // hazard must never touch the hero and vice versa.
    let mut immune_pool = Health::new(3.0, 3.0);
    immune_pool.immunity_ticks = 3;
    world.spawn((
        Name::new("Bystander"),
        Transform::from_translation(Vec3::new(600.0, 0.0, 0.0)),
        sprite40(),
        MovementOwner::Logic,
        binding(),
        immune_pool,
        PlatformBody::default(),
    ));
    world.spawn((
        Name::new("Hazard"),
        Transform::from_translation(Vec3::new(200.0, 0.0, 0.0)),
        sprite40(),
    ));
    world.spawn((
        Name::new("Hazard"),
        Transform::from_translation(Vec3::new(800.0, 0.0, 0.0)),
        sprite40(),
    ));
    world.spawn((
        Name::new("Pickup"),
        Transform::from_translation(Vec3::ZERO),
        Pickup,
    ));
    world.spawn((
        Name::new("Goal"),
        Transform::from_translation(Vec3::new(2000.0, 0.0, 0.0)),
        Goal,
    ));
    reset_match_state(world);

    // Baseline: pickup collected, nobody damaged, still playing.
    tick(&mut app);
    assert_eq!(app.world().resource::<MatchState>().score, 1);
    assert_eq!(health_of(&app, "Hero"), 3.0);
    assert_eq!(health_of(&app, "Bystander"), 3.0);

    // ── Declared immunity on the bystander (actor correcto) ──
    move_hazard_from(&mut app, 800.0, 600.0);
    tick(&mut app);
    assert_eq!(health_of(&app, "Bystander"), 2.0, "entry edge hits once");
    assert_eq!(
        health_of(&app, "Hero"),
        3.0,
        "hero untouched by other's hazard"
    );
    move_hazard_from(&mut app, 600.0, 800.0);
    tick(&mut app); // exit
    move_hazard_from(&mut app, 800.0, 600.0);
    tick(&mut app); // re-entry inside immunity window
    assert_eq!(
        health_of(&app, "Bystander"),
        2.0,
        "declared immunity blocks the in-window re-entry"
    );
    move_hazard_from(&mut app, 600.0, 800.0);
    tick(&mut app); // exit
    tick(&mut app); // wait the window out
    move_hazard_from(&mut app, 800.0, 600.0);
    tick(&mut app); // re-entry after expiry
    assert_eq!(
        health_of(&app, "Bystander"),
        1.0,
        "immunity expired: hit lands"
    );

    // ── Sustained contact on the hero: once, not per tick ──
    move_hazard_from(&mut app, 200.0, 0.0);
    tick(&mut app);
    assert_eq!(health_of(&app, "Hero"), 2.0, "entry edge damages once");
    for _ in 0..3 {
        tick(&mut app);
    }
    assert_eq!(
        health_of(&app, "Hero"),
        2.0,
        "sustained contact must not re-apply damage"
    );
    move_hazard_from(&mut app, 0.0, 200.0);
    tick(&mut app); // exit: no damage
    assert_eq!(health_of(&app, "Hero"), 2.0);
    move_hazard_from(&mut app, 200.0, 0.0);
    tick(&mut app); // re-entry edge
    assert_eq!(health_of(&app, "Hero"), 1.0, "re-entry damages again");
    move_hazard_from(&mut app, 0.0, 200.0);
    tick(&mut app);

    // ── Lethal entry coincident with the goal: one defeat ──
    move_hazard_from(&mut app, 200.0, 0.0);
    move_named(&mut app, "Goal", 0.0);
    tick(&mut app);
    assert_eq!(health_of(&app, "Hero"), 0.0);
    let (agent_outcome, agent_tick) = {
        let state = app.world().resource::<MatchState>();
        (state.outcome.as_str().to_string(), state.outcome_tick)
    };
    assert_eq!(
        agent_outcome, "lose_health",
        "zero health defeats even with the goal touched (no win, no playing)"
    );
    let agent_tick = agent_tick.expect("latch tick");
    for _ in 0..2 {
        tick(&mut app);
    }
    let state = app.world().resource::<MatchState>();
    assert_eq!(state.outcome.as_str(), "lose_health");
    assert_eq!(state.outcome_tick, Some(agent_tick), "single latch");

    // ── Inspector sees the same motive and tick as the agent ──
    preview_inspector::set_match_state_with_tick(
        &agent_outcome,
        state.score,
        state.total_pickups,
        Some(agent_tick),
    );
    let metrics = preview_inspector::get_metrics();
    assert_eq!(metrics.match_outcome, agent_outcome, "Inspector motive");
    assert_eq!(
        metrics.match_outcome_tick,
        Some(agent_tick),
        "Inspector tick == RESULT ticks= (MatchState::outcome_tick)"
    );

    // ── Retry restores health ──
    restore_match_state(app.world_mut());
    assert_eq!(
        health_of(&app, "Hero"),
        3.0,
        "retry restores authored health"
    );
    let state = app.world().resource::<MatchState>();
    assert_eq!(state.outcome.as_str(), "playing");
    assert_eq!(state.outcome_tick, None);
}

#[derive(Debug, Hash, PartialEq, Eq, Clone)]
struct TapeChain614;
impl bevy::ecs::schedule::ScheduleLabel for TapeChain614 {
    fn dyn_clone(&self) -> Box<dyn bevy::ecs::schedule::ScheduleLabel + 'static> {
        Box::new(self.clone())
    }
}

/// Preview tape (producer + dirty dispatch + actuator bus, the
/// TASK-613 preview wiring): sustained hazard contact dispatches
/// damage once, a duplicated emitter in one drain still resolves
/// once, and exit/re-entry damages again.
#[test]
fn preview_bus_sustained_once_and_duplicate_drain_once() {
    fresh_session();
    reset_headless_logic_state();

    let mut app = App::new();
    app.init_resource::<SensorStateCache>();
    app.init_resource::<PositionalSensorSnapshot>();
    app.init_resource::<SensorActivationLog>();
    app.init_resource::<Assets<Image>>();
    app.world_mut().insert_resource(Time::<Virtual>::default());
    app.world_mut().insert_resource(Time::<()>::default());
    app.edit_schedule(TapeChain614, |schedule| {
        schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
    });
    app.add_observer(mark_bindings_dirty);
    app.add_systems(
        TapeChain614,
        (
            update_positional_sensors,
            dispatch_dirty_bindings,
            apply_actuator_outputs,
        )
            .chain(),
    );

    let hero = app
        .world_mut()
        .spawn((
            Name::new("Hero"),
            Transform::from_translation(Vec3::ZERO),
            sprite40(),
            binding(),
            Health::new(3.0, 3.0),
        ))
        .id();
    let hazard = app
        .world_mut()
        .spawn((
            Name::new("Hazard"),
            Transform::from_translation(Vec3::ZERO),
            sprite40(),
        ))
        .id();
    let hero_health = |app: &App| app.world().get::<Health>(hero).unwrap().current;

    // Sustained overlap: producer edge → one dispatch → one hit.
    for _ in 0..4 {
        app.world_mut().run_schedule(TapeChain614);
    }
    assert_eq!(hero_health(&app), 2.0, "sustained contact hits once");

    // Two health deltas in a single drain resolve as one damage.
    submit_actuator_output(hero, "health_delta", PortValue::Float(-1.0));
    submit_actuator_output(hero, "health_delta", PortValue::Float(-1.0));
    app.world_mut().run_schedule(TapeChain614);
    assert_eq!(hero_health(&app), 1.0, "one drain, one damage resolution");

    // Exit (no damage), re-entry (new edge: damage lands, pool 0).
    app.world_mut()
        .get_mut::<Transform>(hazard)
        .unwrap()
        .translation
        .x = 200.0;
    app.world_mut().run_schedule(TapeChain614);
    assert_eq!(hero_health(&app), 1.0, "exit does not damage");
    app.world_mut()
        .get_mut::<Transform>(hazard)
        .unwrap()
        .translation
        .x = 0.0;
    app.world_mut().run_schedule(TapeChain614);
    assert_eq!(hero_health(&app), 0.0, "re-entry edge damages again");
    assert!(
        app.world().get::<Health>(hero).unwrap().is_depleted(),
        "pool depleted after the third entry"
    );
}
