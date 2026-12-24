//! TASK-231 (composable-studio C25): differential replay
//! verification across adapters + C19 world reachability.
//!
//! - **Differential (B14 mechanism, C25 extension):** one
//!   replay recorded on the headless profile
//!   (`gameplay_runtime::add_manual_update_stack`) verifies on
//!   a fresh headless app *and* on the editor preview profile
//!   (`add_preview_gameplay_systems`, Play mode) with identical
//!   per-tick digests — the replay is adapter-neutral because
//!   both profiles register the same systems.
//! - **C19 seam:** a `GeneratedWorld` (seed + overrides through
//!   the declared `apply_overrides` policy) maps to a
//!   `GridWorld` via `is_solid_biome(value_at(...))`; the
//!   possible route is planned *and executed* by the real
//!   controller, the sealed variant is diagnosed unreachable,
//!   and the two worlds' canonical `world_hash`es differ (the
//!   value a replay header would carry as its fingerprint).
//!
//! Run: `CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-bevy --test replay_preview_differential`

use std::time::Duration;

use bevy::input::InputPlugin;
use bevy::prelude::*;
use editor_bevy::{PlayMode, add_preview_gameplay_systems};
use editor_model::principal::Principal;
use editor_model::time::Timestamp;
use editor_model::world_studio::{
    BIOME_EMPTY, BIOME_STONE, CellOverride, GeneratedWorld, WorldGenParams, apply_overrides,
    generate, is_solid_biome,
};
use gameplay_runtime::{
    ControllerConfig, DEFAULT_TICK_DT_SECS, Door, EnemyDirection, EnemyOrigin, EnemyPatrol,
    GridWorld, ImpactTarget, Inventory, MovingPlatform, PlayerController, ReachabilityError,
    ReachabilityParams, ReplayRecorder, ShotRequest, TickInput, add_manual_update_stack,
    assert_no_teleport, execute_route, plan_route, reset_match_state, set_manual_clock,
    verify_replay,
};

const FINGERPRINT: &str = "lab-scenario-world-v1";

fn tick_dt() -> Duration {
    Duration::from_secs_f32(DEFAULT_TICK_DT_SECS)
}

/// The same Lab world in both profiles (identical spawns —
/// the differential premise).
fn spawn_world(app: &mut App) {
    {
        let world = app.world_mut();
        world.spawn((
            Name::new("Player"),
            Transform::from_translation(Vec3::new(0.0, 26.0, 0.0)),
            PlayerController::default(),
            Inventory::default(),
        ));
        world.spawn((
            Name::new("Platform"),
            Transform::from_translation(Vec3::new(0.0, 0.0, 0.0)),
            MovingPlatform::new(100.0, 10_000.0, 80.0, 10.0),
        ));
        world.spawn((
            Name::new("TargetDummy"),
            Transform::from_translation(Vec3::new(150.0, 26.0, 0.0)),
            ImpactTarget {
                half_x: 10.0,
                half_y: 10.0,
                grant_resource: Some("key".to_string()),
                grant_amount: 1,
            },
        ));
        world.spawn((
            Name::new("Door"),
            Transform::from_translation(Vec3::new(300.0, 26.0, 0.0)),
            Door::new("key", 1, 16.0, 32.0),
        ));
        world.spawn((
            Name::new("Enemy"),
            Transform::from_translation(Vec3::new(200.0, 120.0, 0.0)),
            EnemyPatrol::default(),
            EnemyDirection::default(),
            EnemyOrigin(200.0),
        ));
    }
    reset_match_state(app.world_mut());
}

fn build_headless() -> App {
    let mut app = App::new();
    add_manual_update_stack(&mut app, tick_dt(), true);
    app.update(); // warm-up, empty world
    spawn_world(&mut app);
    app
}

fn build_preview() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(InputPlugin);
    app.world_mut().insert_resource(PlayMode::Playing);
    add_preview_gameplay_systems(&mut app);
    set_manual_clock(app.world_mut(), tick_dt());
    app.update(); // warm-up, empty world (same count as headless)
    spawn_world(&mut app);
    app
}

fn script() -> Vec<TickInput> {
    let r = TickInput::RIGHT;
    vec![
        TickInput::NONE,
        r,
        r, // shot queued before tick 2
        r,
        r,
        TickInput::NONE,
        r,
        r, // impact + key grant
        r,
        r,
        r,
        r,
        r,
        r, // door opens
        TickInput {
            left: false,
            right: true,
            jump: true,
        },
        r,
        TickInput::LEFT,
        TickInput::NONE,
    ]
}

fn gun_shot() -> ShotRequest {
    ShotRequest {
        behavior: "gun".to_string(),
        from: [0.0, 26.0],
        velocity: [300.0, 0.0],
        life_ticks: 20,
        half: 4.0,
    }
}

#[test]
fn same_replay_verifies_identically_on_headless_and_preview() {
    // Record once on the headless profile.
    let mut rec_app = build_headless();
    let mut recorder = ReplayRecorder::new(FINGERPRINT, tick_dt());
    for (i, input) in script().iter().enumerate() {
        if i == 2 {
            recorder.queue_shot(&mut rec_app, gun_shot());
        }
        recorder.record_tick(&mut rec_app, *input);
    }
    let replay = recorder.finish_with_app(&rec_app).expect("clean finish");
    let recorded: Vec<String> = replay.ticks.iter().map(|t| t.digest.clone()).collect();

    // Adapter 1: fresh headless app.
    let mut headless = build_headless();
    let v_headless = verify_replay(&mut headless, &replay, FINGERPRINT)
        .expect("headless profile verifies the replay");

    // Adapter 2: editor preview profile (Play mode systems).
    let mut preview = build_preview();
    let v_preview = verify_replay(&mut preview, &replay, FINGERPRINT)
        .expect("preview profile verifies the same replay");

    assert_eq!(v_headless.digests, recorded);
    assert_eq!(
        v_preview.digests, recorded,
        "preview digests equal headless digests tick by tick (B14 differential)"
    );
    assert_eq!(v_headless.final_digest, v_preview.final_digest);
}

// ─────────────────────────────────────────────────────────────────────────
// C19 seam: GeneratedWorld → GridWorld reachability
// ─────────────────────────────────────────────────────────────────────────

/// Deterministic corridor world through the declared C19
/// override policy: generated base (seed 42, no caves/props),
/// then every cell painted to the corridor layout, so the
/// effective grid is exact regardless of generation details.
/// Grid coordinates are IntGrid rows (y down, row 0 top),
/// height 8: floor rows 6-7, west standing row 5, step top
/// row 4 over step bodies at (6..7, row 5), east platform
/// bodies rows 4-5 from x8 (standing row 3). `sealed` paints
/// a full-height wall at x8.
fn corridor_world(sealed: bool) -> GeneratedWorld {
    let mut params = WorldGenParams::new(42, 14, 8);
    params.cave_steps = 0;
    params.max_props = 0;
    let mut world = generate(&params).expect("seeded generation");
    let mut overrides = Vec::new();
    for x in 0..14 {
        for row in 0..8 {
            let value = if sealed && x == 8 {
                BIOME_STONE
            } else if row >= 6 {
                BIOME_STONE // floor
            } else if (x == 6 || x == 7) && row == 5 {
                BIOME_STONE // step body
            } else if x >= 8 && (row == 4 || row == 5) {
                BIOME_STONE // east platform body
            } else {
                BIOME_EMPTY
            };
            overrides.push(CellOverride {
                cell: (x, row),
                value,
                identifier: None,
                author: Principal::User,
                at: Timestamp(0),
                reason: "C25 reachability corridor fixture".to_string(),
            });
        }
    }
    apply_overrides(&mut world, &overrides);
    world
}

/// The declared C19 → GridWorld mapping: GridWorld y-up cell
/// `(x, y)` is solid iff the IntGrid cell `(x, height-1-y)`
/// holds a solid biome.
fn grid_from_c19(world: &GeneratedWorld) -> GridWorld {
    let (w, h) = (world.manifest.width, world.manifest.height);
    GridWorld::from_solid_fn(w, h, |x, y| {
        is_solid_biome(world.value_at(x as i32, h as i32 - 1 - y as i32))
    })
}

#[test]
fn c19_world_route_plans_and_executes_and_sealed_variant_is_unreachable() {
    let open = corridor_world(false);
    let sealed = corridor_world(true);
    assert!(
        !open.world_hash().is_empty() && open.world_hash() != sealed.world_hash(),
        "canonical C19 hashes fingerprint the two worlds distinctly"
    );

    // Y-up cells: west standing (1,2), step top (6..7,3),
    // east platform standing row (8..13,4); goal (12,4).
    let grid = grid_from_c19(&open);
    let start = (1, 2);
    let goal = (12, 4);
    assert!(grid.is_grounded(start) && grid.is_grounded(goal));
    let route = plan_route(&grid, start, goal, &ReachabilityParams::default())
        .expect("ascending corridor route exists on the C19 world");
    assert_eq!(route.first(), Some(&start));
    assert_eq!(route.last(), Some(&goal));

    // Execute with the real controller on the headless stack.
    let mut app = build_headless();
    // Replace the Lab player placement: move the spawned
    // Player to the route start centre is *test staging*;
    // from there the controller only emits TickInputs.
    let centre = grid.cell_center(start);
    let player_entity = app
        .world()
        .iter_entities()
        .map(|e| e.id())
        .find(|e| app.world().get::<Name>(*e).map(|n| n.as_str()) == Some("Player"))
        .expect("player spawned by build_headless");
    app.world_mut()
        .get_mut::<Transform>(player_entity)
        .expect("player transform")
        .translation = Vec3::new(centre[0], centre[1], 0.0);
    let cfg = ControllerConfig::new(tick_dt());
    let report = execute_route(&mut app, &route, &grid, "Player", &cfg)
        .expect("controller executes the C19 route to the goal");
    assert_eq!(report.reached_cell, goal);
    assert_no_teleport(&report.trajectory, 200.0, 400.0, 0.1, 1.0)
        .expect("no teleport anywhere on the executed C19 route");

    // Same world sealed by a full-height wall at x8: BFS
    // exhausts west of the seal; typed, with frontier evidence.
    let sealed_grid = grid_from_c19(&sealed);
    assert!(sealed_grid.is_grounded(goal));
    match plan_route(&sealed_grid, start, goal, &ReachabilityParams::default()) {
        Err(ReachabilityError::Unreachable {
            start: s,
            goal: g,
            visited,
        }) => {
            assert_eq!((s, g), (start, goal));
            assert!(visited.contains(&start));
            assert!(!visited.contains(&goal));
            assert!(
                visited.iter().all(|c| c.0 < 8),
                "frontier stops at the seal: {visited:?}"
            );
        }
        other => panic!("expected typed unreachable on sealed C19 world, got {other:?}"),
    }
}
