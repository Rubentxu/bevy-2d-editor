//! TASK-229 (composable-studio C23): Lab behaviour acceptance over
//! the shared headless profile — known-value assertions per
//! behaviour, the door positive/negative pair, and one integral
//! scripted-inputs scenario exercising everything at once with a
//! deliberate, typed failure diagnosed (never silent).
//!
//! Run: `bld rust cargo test -p gameplay-runtime --test lab_behaviors`
//! (with `CARGO_TARGET_DIR=$PWD/target`).

use std::time::Duration;

use bevy::prelude::*;
use gameplay_runtime::{
    add_manual_update_stack, apply_tick_input, reset_match_state, set_manual_clock, snapshot_scene,
    Door, Goal, ImpactTarget, Inventory, LabEventKind, LabRule, LabState, MatchOutcome, MatchState,
    MovingPlatform, Pickup, PlayerController, ResourcePickup, SeekMover, ShotRequest, TickInput,
    WaypointMover, DEFAULT_TICK_DT_SECS,
};

const TOL: f32 = 0.5;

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

fn tick(app: &mut App, input: TickInput) {
    apply_tick_input(app.world_mut(), &input);
    set_manual_clock(
        app.world_mut(),
        Duration::from_secs_f32(DEFAULT_TICK_DT_SECS),
    );
    app.update();
}

fn spawn_player(app: &mut App, x: f32, y: f32, inventory: Inventory) -> Entity {
    app.world_mut()
        .spawn((
            Name::new("Player"),
            Transform::from_translation(Vec3::new(x, y, 0.0)),
            PlayerController::default(),
            inventory,
        ))
        .id()
}

fn lab(app: &App) -> &LabState {
    app.world().resource::<LabState>()
}

fn x_of(app: &App, name: &str) -> f32 {
    snapshot_scene(app.world())
        .translation(name)
        .unwrap_or_else(|| panic!("{name} exists"))[0]
}

fn player_inventory(app: &App) -> Inventory {
    for e in app.world().iter_entities() {
        let e = e.id();
        if app.world().get::<PlayerController>(e).is_some() {
            return app.world().get::<Inventory>(e).cloned().unwrap_or_default();
        }
    }
    panic!("player exists");
}

fn door_open(app: &App, name: &str) -> bool {
    for e in app.world().iter_entities() {
        let e = e.id();
        if app.world().get::<Name>(e).map(|n| n.as_str()) == Some(name) {
            return app.world().get::<Door>(e).map(|d| d.open).unwrap_or(false);
        }
    }
    panic!("door {name} exists");
}

fn kinds_for(app: &App, behavior: &str) -> Vec<LabEventKind> {
    lab(app)
        .events_for(behavior)
        .iter()
        .map(|e| e.kind.clone())
        .collect()
}

#[test]
fn platform_carries_rider_by_exact_platform_displacement() {
    let mut app = test_app();
    spawn_player(&mut app, 0.0, 26.0, Inventory::default());
    app.world_mut().spawn((
        Name::new("Platform"),
        Transform::from_translation(Vec3::new(0.0, 0.0, 0.0)),
        MovingPlatform::new(100.0, 1000.0, 80.0, 10.0),
    ));
    // Not standing on the platform: must never be carried.
    app.world_mut().spawn((
        Name::new("Bystander"),
        Transform::from_translation(Vec3::new(0.0, 200.0, 0.0)),
    ));

    for _ in 0..3 {
        tick(&mut app, TickInput::NONE);
    }
    let platform_x = x_of(&app, "Platform");
    let player_x = x_of(&app, "Player");
    assert!(
        (platform_x - 30.0).abs() < TOL,
        "platform analytic 30 after 3 ticks, got {platform_x}"
    );
    assert!(
        (player_x - platform_x).abs() < 1e-3,
        "rider displaced by exactly the platform delta: player {player_x} vs platform {platform_x}"
    );
    assert_eq!(x_of(&app, "Bystander"), 0.0, "non-standing actor untouched");

    let carried: Vec<&LabEventKind> = lab(&app)
        .events()
        .iter()
        .filter_map(|e| match &e.kind {
            LabEventKind::RiderCarried { .. } => Some(&e.kind),
            _ => None,
        })
        .collect();
    assert_eq!(carried.len(), 3, "one carry diagnostic per tick");
    for kind in carried {
        match kind {
            LabEventKind::RiderCarried { entity, dx, dy } => {
                assert_eq!(entity, "Player");
                assert!((dx - 10.0).abs() < 0.01, "tick delta 100*0.1, got {dx}");
                assert_eq!(*dy, 0.0);
            }
            _ => unreachable!(),
        }
    }
    // Per-behaviour diagnostic read.
    let diag = lab(&app).diagnostic("Platform");
    assert!(matches!(
        diag.last_event.map(|e| e.kind),
        Some(LabEventKind::RiderCarried { .. })
    ));
}

#[test]
fn waypoint_mover_arrives_and_pingpongs() {
    let mut app = test_app();
    app.world_mut().spawn((
        Name::new("Mover"),
        Transform::default(),
        WaypointMover::new(100.0, vec![[30.0, 0.0], [60.0, 0.0]]),
    ));
    for _ in 0..3 {
        tick(&mut app, TickInput::NONE);
    }
    assert!(
        (x_of(&app, "Mover") - 30.0).abs() < TOL,
        "arrived waypoint 0"
    );
    for _ in 0..3 {
        tick(&mut app, TickInput::NONE);
    }
    assert!(
        (x_of(&app, "Mover") - 60.0).abs() < TOL,
        "arrived waypoint 1"
    );
    tick(&mut app, TickInput::NONE);
    assert!(
        (x_of(&app, "Mover") - 50.0).abs() < TOL,
        "ping-pong heading back"
    );
    let reached: Vec<usize> = kinds_for(&app, "Mover")
        .iter()
        .filter_map(|k| match k {
            LabEventKind::WaypointReached { index, .. } => Some(*index),
            _ => None,
        })
        .collect();
    assert_eq!(reached, vec![0, 1]);
}

#[test]
fn seek_mover_snaps_without_overshoot_and_fires_once() {
    let mut app = test_app();
    app.world_mut().spawn((
        Name::new("Seeker"),
        Transform::default(),
        SeekMover::new(100.0, "Target"),
    ));
    app.world_mut().spawn((
        Name::new("Target"),
        Transform::from_translation(Vec3::new(25.0, 0.0, 0.0)),
    ));
    for _ in 0..4 {
        tick(&mut app, TickInput::NONE);
    }
    assert_eq!(x_of(&app, "Seeker"), 25.0, "snapped exactly, no overshoot");
    let arrivals = kinds_for(&app, "Seeker")
        .iter()
        .filter(|k| matches!(k, LabEventKind::SeekArrived { .. }))
        .count();
    assert_eq!(arrivals, 1, "arrival fires once per approach");
}

#[test]
fn projectile_impacts_at_expected_tick_position_and_grants() {
    let mut app = test_app();
    spawn_player(&mut app, 0.0, 26.0, Inventory::default());
    app.world_mut().spawn((
        Name::new("TargetDummy"),
        Transform::from_translation(Vec3::new(120.0, 26.0, 0.0)),
        ImpactTarget {
            half_x: 10.0,
            half_y: 10.0,
            grant_resource: Some("key".to_string()),
            grant_amount: 1,
        },
    ));
    let start_tick = lab(&app).tick();
    app.world_mut()
        .resource_mut::<LabState>()
        .queue_shot(ShotRequest {
            behavior: "gun".to_string(),
            from: [0.0, 26.0],
            velocity: [300.0, 0.0],
            life_ticks: 10,
            half: 4.0,
        });
    // Tick 1 spawns; movement ticks advance 30/tick: 30, 60, 90,
    // 120 (impact: |120-120| < 4+10). Total 5 ticks after queue.
    for _ in 0..5 {
        tick(&mut app, TickInput::NONE);
    }
    let impacts: Vec<&LabEventKind> = lab(&app)
        .events_for("gun")
        .iter()
        .map(|e| &e.kind)
        .filter(|k| matches!(k, LabEventKind::ProjectileImpact { .. }))
        .collect();
    assert_eq!(impacts.len(), 1, "exactly one impact");
    match impacts[0] {
        LabEventKind::ProjectileImpact { target, x, y, .. } => {
            assert_eq!(target, "TargetDummy");
            assert!((x - 120.0).abs() < TOL, "impact at analytic x=120, got {x}");
            assert!((y - 26.0).abs() < TOL);
        }
        _ => unreachable!(),
    }
    let impact_tick = lab(&app).events_for("gun")[0].tick;
    assert_eq!(
        impact_tick,
        start_tick + 5,
        "spawn tick + 4 movement ticks after queueing"
    );
    assert_eq!(
        player_inventory(&app).balance("key"),
        1,
        "impact granted key"
    );
    assert!(
        snapshot_scene(app.world())
            .translation("gun-shot1")
            .is_none(),
        "shot despawned on impact"
    );
}

#[test]
fn projectile_expires_with_typed_diagnostic() {
    let mut app = test_app();
    spawn_player(&mut app, 0.0, 0.0, Inventory::default());
    app.world_mut()
        .resource_mut::<LabState>()
        .queue_shot(ShotRequest {
            behavior: "gun".to_string(),
            from: [0.0, 0.0],
            velocity: [300.0, 0.0],
            life_ticks: 2,
            half: 4.0,
        });
    for _ in 0..4 {
        tick(&mut app, TickInput::NONE);
    }
    let kinds = kinds_for(&app, "gun");
    assert!(
        kinds
            .iter()
            .any(|k| matches!(k, LabEventKind::ProjectileExpired { .. })),
        "expiry is a typed event: {kinds:?}"
    );
    assert!(
        snapshot_scene(app.world())
            .translation("gun-shot1")
            .is_none(),
        "expired shot despawned"
    );
}

#[test]
fn resource_pickup_credits_and_despawns() {
    let mut app = test_app();
    spawn_player(&mut app, 0.0, 0.0, Inventory::default());
    app.world_mut().spawn((
        Name::new("KeyPickup"),
        Transform::default(),
        ResourcePickup {
            resource: "key".to_string(),
            amount: 2,
        },
    ));
    tick(&mut app, TickInput::NONE);
    assert_eq!(player_inventory(&app).balance("key"), 2);
    assert!(matches!(
        lab(&app).last_for("KeyPickup").map(|e| &e.kind),
        Some(LabEventKind::ResourceGranted {
            amount: 2,
            balance_after: 2,
            ..
        })
    ));
    assert!(
        snapshot_scene(app.world())
            .translation("KeyPickup")
            .is_none(),
        "pickup consumed"
    );
}

#[test]
fn door_with_resource_opens_and_spends() {
    let mut inventory = Inventory::default();
    inventory.add("key", 2);
    let mut app = test_app();
    spawn_player(&mut app, 50.0, 0.0, inventory);
    app.world_mut().spawn((
        Name::new("Door"),
        Transform::from_translation(Vec3::new(50.0, 0.0, 0.0)),
        Door::new("key", 1, 16.0, 32.0),
    ));
    tick(&mut app, TickInput::NONE);
    assert!(door_open(&app, "Door"), "door opened with sufficient key");
    assert_eq!(player_inventory(&app).balance("key"), 1, "cost spent");
    let kinds = kinds_for(&app, "Door");
    assert!(kinds
        .iter()
        .any(|k| matches!(k, LabEventKind::ResourceSpent { .. })));
    assert!(kinds
        .iter()
        .any(|k| matches!(k, LabEventKind::DoorOpened { .. })));
}

#[test]
fn door_without_resource_is_denied_with_typed_diagnostic() {
    let mut app = test_app();
    spawn_player(&mut app, 50.0, 0.0, Inventory::default());
    app.world_mut().spawn((
        Name::new("Door"),
        Transform::from_translation(Vec3::new(50.0, 0.0, 0.0)),
        Door::new("key", 1, 16.0, 32.0),
    ));
    tick(&mut app, TickInput::NONE);
    tick(&mut app, TickInput::NONE); // still inside: no repeat spam
    assert!(!door_open(&app, "Door"), "door stays shut without resource");
    assert_eq!(player_inventory(&app).balance("key"), 0, "nothing spent");
    let door_kinds = kinds_for(&app, "Door");
    let denied: Vec<&LabEventKind> = door_kinds
        .iter()
        .filter(|k| matches!(k, LabEventKind::DoorDenied { .. }))
        .collect();
    assert_eq!(denied.len(), 1, "one denial per entry: {:?}", denied);
    match denied[0] {
        LabEventKind::DoorDenied {
            entity,
            resource,
            have,
            needed,
        } => {
            assert_eq!(entity, "Door");
            assert_eq!(resource, "key");
            assert_eq!((*have, *needed), (0, 1));
        }
        _ => unreachable!(),
    }
    assert!(
        !kinds_for(&app, "Door")
            .iter()
            .any(|k| matches!(k, LabEventKind::DoorOpened { .. })),
        "no false open"
    );
}

#[test]
fn rule_blocked_then_fired_with_grant_and_door_opening() {
    // Blocked: condition unmet → typed RuleBlocked, nothing fires.
    let mut app = test_app();
    spawn_player(&mut app, 0.0, 0.0, Inventory::default());
    app.world_mut().spawn((
        Name::new("Door"),
        Transform::from_translation(Vec3::new(500.0, 0.0, 0.0)),
        Door::new("key", 1, 16.0, 32.0),
    ));
    app.world_mut().spawn((
        Name::new("Shrine"),
        Transform::default(),
        LabRule::new(
            20.0,
            20.0,
            Some(("gem".to_string(), 1)),
            Some(("key".to_string(), 1)),
            Some("Door".to_string()),
        ),
    ));
    tick(&mut app, TickInput::NONE);
    assert!(matches!(
        lab(&app).last_for("Shrine").map(|e| &e.kind),
        Some(LabEventKind::RuleBlocked {
            resource,
            have: 0,
            needed: 1,
            ..
        }) if resource == "gem"
    ));
    assert!(!door_open(&app, "Door"));
    assert_eq!(player_inventory(&app).balance("key"), 0);

    // Fired: condition holds → grant + door opens, latched once.
    let mut inventory = Inventory::default();
    inventory.add("gem", 1);
    let mut app = test_app();
    spawn_player(&mut app, 0.0, 0.0, inventory);
    app.world_mut().spawn((
        Name::new("Door"),
        Transform::from_translation(Vec3::new(500.0, 0.0, 0.0)),
        Door::new("key", 1, 16.0, 32.0),
    ));
    app.world_mut().spawn((
        Name::new("Shrine"),
        Transform::default(),
        LabRule::new(
            20.0,
            20.0,
            Some(("gem".to_string(), 1)),
            Some(("key".to_string(), 1)),
            Some("Door".to_string()),
        ),
    ));
    tick(&mut app, TickInput::NONE);
    tick(&mut app, TickInput::NONE); // latch: no refire while inside
    assert!(door_open(&app, "Door"), "rule consequence opened the door");
    assert_eq!(player_inventory(&app).balance("key"), 1, "rule granted key");
    let fired = kinds_for(&app, "Shrine")
        .iter()
        .filter(|k| matches!(k, LabEventKind::RuleFired { .. }))
        .count();
    assert_eq!(fired, 1, "rule fires exactly once");
}

/// Integral C23 acceptance scenario with real scripted inputs:
/// ride the moving platform, walk to the door WITHOUT a key
/// (deliberate failure → typed diagnostic), fall back, shoot the
/// target to earn the key, spend it at the door, reach the goal.
#[test]
fn integral_scenario_all_behaviors_with_deliberate_failure() {
    let mut app = test_app();
    spawn_player(&mut app, 0.0, 26.0, Inventory::default());
    app.world_mut().spawn((
        Name::new("Platform"),
        Transform::from_translation(Vec3::new(0.0, 0.0, 0.0)),
        MovingPlatform::new(100.0, 100000.0, 80.0, 10.0),
    ));
    app.world_mut().spawn((
        Name::new("Pickup"),
        Transform::from_translation(Vec3::new(10.0, 26.0, 0.0)),
        Pickup,
    ));
    app.world_mut().spawn((
        Name::new("TargetDummy"),
        Transform::from_translation(Vec3::new(150.0, 26.0, 0.0)),
        ImpactTarget {
            half_x: 10.0,
            half_y: 10.0,
            grant_resource: Some("key".to_string()),
            grant_amount: 1,
        },
    ));
    app.world_mut().spawn((
        Name::new("Door"),
        Transform::from_translation(Vec3::new(300.0, 26.0, 0.0)),
        Door::new("key", 1, 16.0, 32.0),
    ));
    app.world_mut().spawn((
        Name::new("Goal"),
        Transform::from_translation(Vec3::new(400.0, 26.0, 0.0)),
        Goal,
    ));
    reset_match_state(app.world_mut());

    // Phase 0: ride the platform; the carry also collects the pickup.
    tick(&mut app, TickInput::NONE);
    assert!(
        snapshot_scene(app.world()).translation("Pickup").is_none(),
        "phase 0: pickup collected while riding"
    );
    assert!(
        (x_of(&app, "Player") - x_of(&app, "Platform")).abs() < 1e-3,
        "phase 0: rider moved with the platform"
    );
    let carried_after_ride = lab(&app).events_for("Platform").len();
    assert!(carried_after_ride >= 1, "phase 0: carry diagnosed");

    // Phase 1 (deliberate failure): walk to the door with no key.
    let mut denied = false;
    for _ in 0..60 {
        tick(&mut app, TickInput::RIGHT);
        if lab(&app)
            .events_for("Door")
            .iter()
            .any(|e| matches!(e.kind, LabEventKind::DoorDenied { .. }))
        {
            denied = true;
            break;
        }
    }
    assert!(denied, "phase 1: typed DoorDenied diagnostic fired");
    assert!(!door_open(&app, "Door"), "phase 1: door stayed shut");
    assert_eq!(player_inventory(&app).balance("key"), 0, "phase 1: no key");

    // Phase 2: walk back left toward the target's firing line.
    for _ in 0..80 {
        if x_of(&app, "Player") <= 60.0 {
            break;
        }
        tick(&mut app, TickInput::LEFT);
    }
    assert!(x_of(&app, "Player") <= 60.0, "phase 2: back at firing line");

    // Phase 3: shoot the target with a real queued shot → key.
    let px = x_of(&app, "Player");
    app.world_mut()
        .resource_mut::<LabState>()
        .queue_shot(ShotRequest {
            behavior: "gun".to_string(),
            from: [px, 26.0],
            velocity: [300.0, 0.0],
            life_ticks: 20,
            half: 4.0,
        });
    let mut earned = false;
    for _ in 0..20 {
        tick(&mut app, TickInput::NONE);
        if player_inventory(&app).balance("key") >= 1 {
            earned = true;
            break;
        }
    }
    assert!(earned, "phase 3: projectile impact granted the key");
    assert!(
        lab(&app)
            .events_for("TargetDummy")
            .iter()
            .any(|e| matches!(e.kind, LabEventKind::ResourceGranted { .. })),
        "phase 3: grant diagnosed on the target"
    );

    // Phase 4: walk to the door with the key → spend + open.
    let mut opened = false;
    for _ in 0..60 {
        tick(&mut app, TickInput::RIGHT);
        if door_open(&app, "Door") {
            opened = true;
            break;
        }
    }
    assert!(opened, "phase 4: door opened with key");
    assert_eq!(
        player_inventory(&app).balance("key"),
        0,
        "phase 4: key spent"
    );

    // Phase 5: reach the goal → shared match outcome wins.
    let mut won = false;
    for _ in 0..60 {
        tick(&mut app, TickInput::RIGHT);
        if app.world().resource::<MatchState>().outcome == MatchOutcome::Win {
            won = true;
            break;
        }
    }
    assert!(won, "phase 5: goal reached, match won");

    // Event ordering across the whole run: carry < denied < impact < opened.
    let idx = |pred: &dyn Fn(&LabEventKind) -> bool| {
        lab(&app)
            .events()
            .iter()
            .position(|e| pred(&e.kind))
            .expect("event present")
    };
    let i_carry = idx(&|k| matches!(k, LabEventKind::RiderCarried { .. }));
    let i_denied = idx(&|k| matches!(k, LabEventKind::DoorDenied { .. }));
    let i_impact = idx(&|k| matches!(k, LabEventKind::ProjectileImpact { .. }));
    let i_opened = idx(&|k| matches!(k, LabEventKind::DoorOpened { .. }));
    assert!(
        i_carry < i_denied && i_denied < i_impact && i_impact < i_opened,
        "diagnostic order carry({i_carry}) < denied({i_denied}) < impact({i_impact}) < opened({i_opened})"
    );
}
