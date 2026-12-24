//! TASK-229 (C23): same Lab scenario + same scripted inputs ⇒
//! same positions, states and diagnostics in the headless profile
//! and in the editor preview profile (Play mode) — the TASK-190
//! "one definition, two profiles" contract extended to the Lab
//! chain. Both apps spawn through the one bridge
//! (`editor_bevy::gameplay_lab::spawn_lab_scenario`) from one
//! `editor_model` recipe scenario and run the identical script.
//!
//! Run explicitly:
//! `CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-bevy --test gameplay_lab_parity`

use std::time::Duration;

use bevy::input::InputPlugin;
use bevy::prelude::*;
use editor_bevy::add_preview_gameplay_systems;
use editor_bevy::gameplay_lab::spawn_lab_scenario;
use editor_bevy::PlayMode;
use editor_model::gameplay_lab::{LabBehaviorSpec, LabScenario, ProjectileParams};
use gameplay_runtime::{
    add_manual_update_stack, apply_tick_input, reset_match_state, set_manual_clock, snapshot_scene,
    Door, Goal, Inventory, LabEvent, LabState, MatchOutcome, MatchState, Pickup, PlayerController,
    SceneSnapshot, ShotRequest, TickInput, DEFAULT_TICK_DT_SECS, POSITION_TOLERANCE,
};

fn scenario() -> LabScenario {
    LabScenario::new("lab-parity")
        .with_behavior(LabBehaviorSpec::Player {
            entity: "Player".to_string(),
            at: [0.0, 26.0],
            speed: 200.0,
            jump_force: 400.0,
        })
        .with_behavior(LabBehaviorSpec::MovingPlatform {
            entity: "Platform".to_string(),
            at: [0.0, 0.0],
            speed: 100.0,
            range: 10000.0,
            half_width: 80.0,
            half_height: 10.0,
        })
        .with_behavior(LabBehaviorSpec::ImpactTarget {
            entity: "TargetDummy".to_string(),
            at: [150.0, 26.0],
            half_x: 10.0,
            half_y: 10.0,
            grant_resource: Some("key".to_string()),
            grant_amount: 1,
        })
        .with_behavior(LabBehaviorSpec::Door {
            entity: "Door".to_string(),
            at: [300.0, 26.0],
            resource: "key".to_string(),
            cost: 1,
            half_x: 16.0,
            half_y: 32.0,
        })
        .with_projectile(ProjectileParams {
            velocity: [300.0, 0.0],
            life_ticks: 20,
            half: 4.0,
        })
}

fn finish_spawn(app: &mut App) {
    let world = app.world_mut();
    world.spawn((
        Name::new("Pickup"),
        Transform::from_translation(Vec3::new(10.0, 26.0, 0.0)),
        Pickup,
    ));
    world.spawn((
        Name::new("Goal"),
        Transform::from_translation(Vec3::new(400.0, 26.0, 0.0)),
        Goal,
    ));
    reset_match_state(world);
}

fn build_headless() -> App {
    let mut app = App::new();
    add_manual_update_stack(
        &mut app,
        Duration::from_secs_f32(DEFAULT_TICK_DT_SECS),
        true,
    );
    app.update(); // warm-up, same as the preview builder below
    spawn_lab_scenario(app.world_mut(), &scenario()).expect("scenario spawns");
    finish_spawn(&mut app);
    app
}

fn build_preview() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(InputPlugin);
    app.world_mut().insert_resource(PlayMode::Playing);
    add_preview_gameplay_systems(&mut app);
    set_manual_clock(
        app.world_mut(),
        Duration::from_secs_f32(DEFAULT_TICK_DT_SECS),
    );
    app.update(); // warm-up, same as the headless builder above
    spawn_lab_scenario(app.world_mut(), &scenario()).expect("scenario spawns");
    finish_spawn(&mut app);
    app
}

fn tick(app: &mut App, input: TickInput) {
    apply_tick_input(app.world_mut(), &input);
    set_manual_clock(
        app.world_mut(),
        Duration::from_secs_f32(DEFAULT_TICK_DT_SECS),
    );
    app.update();
}

fn inventory_of(app: &App) -> Inventory {
    for e in app.world().iter_entities() {
        let e = e.id();
        if app.world().get::<PlayerController>(e).is_some() {
            return app.world().get::<Inventory>(e).cloned().unwrap_or_default();
        }
    }
    panic!("player exists");
}

fn key_balance(app: &App) -> i32 {
    inventory_of(app).balance("key")
}

fn door_open(app: &App) -> bool {
    for e in app.world().iter_entities() {
        let e = e.id();
        if app.world().get::<Name>(e).map(|n| n.as_str()) == Some("Door") {
            return app.world().get::<Door>(e).map(|d| d.open).unwrap_or(false);
        }
    }
    panic!("door exists");
}

/// The one scripted input sequence both profiles run: ride one
/// tick, fire one shot (queued from the live player position),
/// wait for the key, walk right through the door to the goal.
fn run_script(app: &mut App) {
    tick(app, TickInput::NONE);
    let px = snapshot_scene(app.world())
        .translation("Player")
        .expect("player exists")[0];
    app.world_mut()
        .resource_mut::<LabState>()
        .queue_shot(ShotRequest {
            behavior: "gun".to_string(),
            from: [px, 26.0],
            velocity: [300.0, 0.0],
            life_ticks: 20,
            half: 4.0,
        });
    for _ in 0..20 {
        tick(app, TickInput::NONE);
        if key_balance(app) >= 1 {
            break;
        }
    }
    assert_eq!(key_balance(app), 1, "script precondition: key earned");
    for _ in 0..60 {
        tick(app, TickInput::RIGHT);
        if door_open(app) {
            break;
        }
    }
    assert!(door_open(app), "script precondition: door opened");
    for _ in 0..60 {
        tick(app, TickInput::RIGHT);
        if app.world().resource::<MatchState>().outcome == MatchOutcome::Win {
            break;
        }
    }
}

fn collect(app: &App) -> (SceneSnapshot, Vec<LabEvent>, Inventory, MatchOutcome) {
    (
        snapshot_scene(app.world()),
        app.world()
            .resource::<LabState>()
            .events()
            .iter()
            .cloned()
            .collect(),
        inventory_of(app),
        app.world().resource::<MatchState>().outcome,
    )
}

#[test]
fn lab_scenario_behaves_identically_headless_and_preview() {
    let mut headless = build_headless();
    run_script(&mut headless);
    let mut preview = build_preview();
    run_script(&mut preview);

    let (snap_h, events_h, inv_h, outcome_h) = collect(&headless);
    let (snap_p, events_p, inv_p, outcome_p) = collect(&preview);

    // Positions/states within the declared replay tolerance.
    snap_h
        .compare(&snap_p, POSITION_TOLERANCE)
        .expect("preview final state must equal headless final state");
    assert_eq!(outcome_h, MatchOutcome::Win);
    assert_eq!(outcome_p, outcome_h);
    assert_eq!(inv_h, inv_p, "balances identical across profiles");
    assert_eq!(inv_h.balance("key"), 0, "key earned and spent in both");

    // Diagnostics: identical event streams (tick, behaviour, kind).
    assert_eq!(
        events_h, events_p,
        "Lab diagnostics identical across profiles"
    );
    assert!(
        events_h
            .iter()
            .any(|e| matches!(e.kind, gameplay_runtime::LabEventKind::RiderCarried { .. })),
        "scenario exercised rider carry"
    );
    assert!(
        events_h.iter().any(|e| matches!(
            e.kind,
            gameplay_runtime::LabEventKind::ProjectileImpact { .. }
        )),
        "scenario exercised projectile impact"
    );
    assert!(
        events_h
            .iter()
            .any(|e| matches!(e.kind, gameplay_runtime::LabEventKind::DoorOpened { .. })),
        "scenario exercised the door"
    );
}

#[test]
fn lab_preview_is_gated_in_edit_mode() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(InputPlugin);
    app.world_mut().insert_resource(PlayMode::Edit);
    add_preview_gameplay_systems(&mut app);
    set_manual_clock(
        app.world_mut(),
        Duration::from_secs_f32(DEFAULT_TICK_DT_SECS),
    );
    app.update();
    spawn_lab_scenario(app.world_mut(), &scenario()).expect("scenario spawns");

    for _ in 0..3 {
        tick(&mut app, TickInput::NONE);
    }
    let player_x = snapshot_scene(app.world()).translation("Player").unwrap()[0];
    assert_eq!(player_x, 0.0, "Lab chain gated off in Edit mode");
    assert!(
        app.world().resource::<LabState>().events().is_empty(),
        "no Lab diagnostics while gated"
    );
}
