//! TASK-231 (composable-studio C25): replay recording,
//! controlled-clock verification with diagnosed divergence,
//! Lab shot-queue capture, typed format errors, reachability
//! planning + closed-loop execution with the anti-teleport
//! invariant, and the honest cost measurement.
//!
//! Run: `CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p gameplay-runtime --test replay`

use std::time::{Duration, Instant};

use bevy::prelude::*;
use gameplay_runtime::{
    ControllerConfig, DEFAULT_TICK_DT_SECS, GridWorld, LabEventKind, LabState, POSITION_TOLERANCE,
    PlayerController, ReachabilityError, ReachabilityParams, Replay, ReplayError, ReplayRecorder,
    ShotRequest, TickInput, add_manual_update_stack, apply_tick_input, assert_no_teleport,
    execute_route, inspect_replay, plan_route, set_manual_clock, snapshot_scene, verify_replay,
};

const FINGERPRINT: &str = "lab-scenario-world-v1";
const TOL: f32 = 1.0;

fn tick_dt() -> Duration {
    Duration::from_secs_f32(DEFAULT_TICK_DT_SECS)
}

/// The shared Lab world (same construction for recording,
/// playback and the manual driver): delegated to the canonical
/// `build_reference_lab_app` (TASK-254) so the CLI/SDK/MCP
/// verification world and this test world cannot drift apart.
/// Player on a moving platform, an impact target granting a
/// key, a key door, and a patrolling enemy — every digest
/// ingredient exercised.
fn build_app() -> App {
    gameplay_runtime::build_reference_lab_app()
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

/// 18-tick script: carried right while on the platform,
/// shot queued before tick 2 (spawns tick 2, impacts tick 7
/// at the static target, grants the key), player outruns the
/// platform span and walks on to the door (opens tick 13),
/// jump after the door (y 26 → 66, no gravity back down).
fn script() -> Vec<TickInput> {
    vec![
        TickInput::NONE,  // 0: platform carry only (x→10)
        TickInput::RIGHT, // 1 (x→40)
        TickInput::RIGHT, // 2: shot queued before this tick (x→70)
        TickInput::RIGHT, // 3: shot spawns (x→100)
        TickInput::RIGHT, // 4 (x→130)
        TickInput::NONE,  // 5: carry only (x→140)
        TickInput::RIGHT, // 6: outruns platform span (x→160)
        TickInput::RIGHT, // 7: impact + key grant (x→180)
        TickInput::RIGHT, // 8 (x→200)
        TickInput::RIGHT, // 9 (x→220)
        TickInput::RIGHT, // 10 (x→240)
        TickInput::RIGHT, // 11 (x→260)
        TickInput::RIGHT, // 12 (x→280, zone edge 284 not reached)
        TickInput::RIGHT, // 13 (x→300): door opens, key spent
        TickInput {
            left: false,
            right: true,
            jump: true,
        }, // 14: jump (x→320, y→66)
        TickInput::RIGHT, // 15 (x→340)
        TickInput::LEFT,  // 16 (x→320)
        TickInput::NONE,  // 17
    ]
}

const SHOT_TICK: usize = 2;

fn record_scenario() -> Replay {
    let mut app = build_app();
    let mut recorder = ReplayRecorder::new(FINGERPRINT, tick_dt());
    for (i, input) in script().iter().enumerate() {
        if i == SHOT_TICK {
            recorder.queue_shot(&mut app, gun_shot());
        }
        recorder.record_tick(&mut app, *input);
    }
    recorder
        .finish_with_app(&app)
        .expect("no shots left pending after the last tick")
}

#[test]
fn record_then_replay_verifies_with_equal_digests() {
    let replay = record_scenario();
    // The recording really captured the Lab story.
    let all_kinds: Vec<&LabEventKind> = replay
        .ticks
        .iter()
        .flat_map(|t| t.lab_events.iter().map(|e| &e.kind))
        .collect();
    assert!(
        all_kinds
            .iter()
            .any(|k| matches!(k, LabEventKind::ProjectileImpact { .. })),
        "shot impacted during the recorded match"
    );
    assert!(
        all_kinds
            .iter()
            .any(|k| matches!(k, LabEventKind::DoorOpened { .. })),
        "door opened during the recorded match; kinds={all_kinds:?}; player_x per tick={:?}",
        replay
            .ticks
            .iter()
            .map(|t| t.snapshot.translation("Player").unwrap()[0])
            .collect::<Vec<_>>()
    );
    assert_eq!(
        replay.ticks[SHOT_TICK].shots,
        vec![gun_shot()],
        "the queued shot is captured on its tick"
    );
    let final_summary = &replay.ticks.last().unwrap().state_summary;
    assert!(
        final_summary.contains("outcome=playing") && final_summary.contains("key=0"),
        "key granted then spent at the door: {final_summary}"
    );

    let mut fresh = build_app();
    let verdict = verify_replay(&mut fresh, &replay, FINGERPRINT)
        .expect("intact replay verifies on a fresh identical world");
    assert_eq!(verdict.ticks_verified, replay.ticks.len() as u64);
    let recorded_digests: Vec<String> = replay.ticks.iter().map(|t| t.digest.clone()).collect();
    assert_eq!(verdict.digests, recorded_digests);
    assert_eq!(verdict.final_digest, *recorded_digests.last().unwrap());
}

#[test]
fn tampered_input_diverges_at_the_tampered_tick_with_diagnostic() {
    let mut replay = record_scenario();
    // Tick 1 recorded RIGHT; playback with LEFT must diverge
    // exactly there (platform carry is identical either way).
    replay.ticks[1].input = TickInput::LEFT;
    let mut fresh = build_app();
    match verify_replay(&mut fresh, &replay, FINGERPRINT) {
        Err(ReplayError::Divergence { tick, detail, .. }) => {
            assert_eq!(tick, 1, "first divergent tick is the tampered one");
            assert!(
                detail.contains("Player"),
                "diagnostic names the differing field: {detail}"
            );
            assert!(
                detail.contains("expected") && detail.contains("actual"),
                "diagnostic shows expected vs actual: {detail}"
            );
        }
        other => panic!("expected typed divergence, got {other:?}"),
    }
}

#[test]
fn dropped_shot_queue_diverges_at_projectile_spawn() {
    let mut replay = record_scenario();
    // The C23 warning as a test: without the captured queue the
    // projectile never exists and playback diverges at the tick
    // the recording first contains it.
    let spawn_tick = replay
        .ticks
        .iter()
        .find(|t| t.snapshot.entities.contains_key("gun-shot1"))
        .map(|t| t.tick)
        .expect("recorded match contains the projectile entity");
    replay.ticks[SHOT_TICK].shots.clear();
    let mut fresh = build_app();
    match verify_replay(&mut fresh, &replay, FINGERPRINT) {
        Err(ReplayError::Divergence { tick, detail, .. }) => {
            assert_eq!(tick, spawn_tick);
            assert!(
                detail.contains("gun-shot1"),
                "diagnostic names the missing projectile: {detail}"
            );
        }
        other => panic!("expected typed divergence, got {other:?}"),
    }
}

/// TASK-267: the core is world-agnostic — a recording taken
/// over a non-Lab world (here a minimal user-project world:
/// player + pickup only) verifies against that world's own
/// fingerprint and refuses the reference-Lab fingerprint typed.
/// Document-derived fingerprints/builders live in
/// `editor-application::playtest`; this pins the core contract
/// they rely on.
#[test]
fn custom_world_recording_verifies_with_its_own_fingerprint() {
    use gameplay_runtime::{InspectionOutcome, Inventory, Pickup, reset_match_state};
    const CUSTOM: &str = "user-project-world-v1";
    fn build_custom_app() -> App {
        let mut app = App::new();
        add_manual_update_stack(&mut app, tick_dt(), true);
        app.update(); // warm-up on the empty world
        {
            let world = app.world_mut();
            world.spawn((
                Name::new("Player"),
                Transform::from_translation(Vec3::new(0.0, 0.0, 0.0)),
                PlayerController::default(),
                Inventory::default(),
            ));
            world.spawn((
                Name::new("Pickup"),
                Transform::from_translation(Vec3::new(60.0, 0.0, 0.0)),
                Pickup,
            ));
        }
        reset_match_state(app.world_mut());
        app
    }

    let mut app = build_custom_app();
    let mut recorder = ReplayRecorder::new(CUSTOM, tick_dt());
    for input in [
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput::NONE,
    ] {
        recorder.record_tick(&mut app, input);
    }
    let replay = recorder
        .finish_with_app(&app)
        .expect("custom recording finishes");

    let mut fresh = build_custom_app();
    match inspect_replay(&mut fresh, &replay, CUSTOM).expect("custom inspect runs") {
        InspectionOutcome::Verified(verdict) => {
            assert_eq!(verdict.ticks_verified, 4);
            assert_eq!(verdict.final_digest, replay.ticks[3].digest);
        }
        other => panic!("expected Verified, got {other:?}"),
    }

    let mut fresh = build_custom_app();
    match verify_replay(&mut fresh, &replay, FINGERPRINT) {
        Err(ReplayError::WorldMismatch { expected, actual }) => {
            assert_eq!(expected, CUSTOM);
            assert_eq!(actual, FINGERPRINT);
        }
        other => panic!("expected typed world mismatch, got {other:?}"),
    }
}

#[test]
fn different_world_fingerprint_diverges_at_tick_zero() {
    let replay = record_scenario();
    let mut fresh = build_app();
    match verify_replay(&mut fresh, &replay, "another-world-hash") {
        Err(ReplayError::WorldMismatch { expected, actual }) => {
            assert_eq!(expected, FINGERPRINT);
            assert_eq!(actual, "another-world-hash");
        }
        other => panic!("expected tick-0 world mismatch, got {other:?}"),
    }
}

#[test]
fn truncated_and_malformed_replays_fail_typed() {
    let replay = record_scenario();
    // Physically truncated JSON document.
    let json = replay.to_json();
    let cut = &json[..json.len() / 2];
    match Replay::from_json(cut) {
        Err(ReplayError::InvalidFormat(_)) => {}
        other => panic!("expected InvalidFormat for cut JSON, got {other:?}"),
    }
    // Logically truncated transcript (header count stale).
    let mut short = replay.clone();
    short.ticks.pop();
    match short.validate() {
        Err(ReplayError::Truncated {
            expected_ticks,
            found_ticks,
        }) => {
            assert_eq!(expected_ticks, replay.ticks.len() as u64);
            assert_eq!(found_ticks, expected_ticks - 1);
        }
        other => panic!("expected Truncated, got {other:?}"),
    }
    let mut fresh = build_app();
    assert!(matches!(
        verify_replay(&mut fresh, &short, FINGERPRINT),
        Err(ReplayError::Truncated { .. })
    ));
    // Non-sequential tick indices.
    let mut broken = replay.clone();
    broken.ticks[3].tick = 99;
    assert!(matches!(
        broken.validate(),
        Err(ReplayError::InvalidFormat(_))
    ));
}

#[test]
fn unsupported_versions_and_bad_headers_fail_typed() {
    let replay = record_scenario();
    let mut v = replay.clone();
    v.header.format_version = 99;
    assert_eq!(
        v.validate(),
        Err(ReplayError::UnsupportedVersion {
            kind: "format".to_string(),
            found: "99".to_string(),
            supported: "1".to_string(),
        })
    );
    let mut v = replay.clone();
    v.header.runtime_version = 99;
    assert!(matches!(
        v.validate(),
        Err(ReplayError::UnsupportedVersion { ref kind, .. }) if kind == "runtime"
    ));
    let mut v = replay.clone();
    v.header.digest_algo = "md5".to_string();
    assert!(matches!(
        v.validate(),
        Err(ReplayError::UnsupportedVersion { ref kind, .. }) if kind == "digest_algo"
    ));
    let mut v = replay.clone();
    v.header.world_fingerprint = String::new();
    assert!(matches!(v.validate(), Err(ReplayError::InvalidFormat(_))));
    let mut v = replay.clone();
    v.header.tick_dt_nanos = 0;
    assert!(matches!(v.validate(), Err(ReplayError::InvalidFormat(_))));
}

#[test]
fn recording_twice_is_deterministic_and_json_roundtrips() {
    let a = record_scenario();
    let b = record_scenario();
    assert_eq!(a, b, "same world + same inputs ⇒ identical replay");
    assert_eq!(a.to_json(), b.to_json());
    let parsed = Replay::from_json(&a.to_json()).expect("own JSON parses");
    assert_eq!(parsed, a);
    let mut fresh = build_app();
    verify_replay(&mut fresh, &parsed, FINGERPRINT).expect("roundtripped replay verifies");
}

#[test]
fn shots_queued_after_last_tick_fail_finish_loudly() {
    let mut app = build_app();
    let mut recorder = ReplayRecorder::new(FINGERPRINT, tick_dt());
    recorder.record_tick(&mut app, TickInput::NONE);
    recorder.queue_shot(&mut app, gun_shot()); // never ticked
    match recorder.finish_with_app(&app) {
        Err(ReplayError::UnrecordedShots { count }) => assert_eq!(count, 1),
        other => panic!("expected UnrecordedShots, got {other:?}"),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Reachability: plan + execute with the real controller
// ─────────────────────────────────────────────────────────────────────────

/// Ascending staircase world (rows top-first, `#` solid):
/// walk west floor, jump onto the step, jump the notch onto
/// the east platform, walk to the goal standing cell.
fn staircase_grid() -> GridWorld {
    GridWorld::from_rows(&[
        "............", // y5
        "............", // y4
        "............", // y3 (east standing row)
        "........####", // y2: notch x7 air, platform top x8-11
        ".....##.....", // y1: west standing row + step bodies x5-6
        "############", // y0 floor
    ])
}

#[test]
fn planned_route_executes_to_goal_without_teleporting() {
    let grid = staircase_grid();
    let start = (0, 1);
    let goal = (11, 3);
    let route = plan_route(&grid, start, goal, &ReachabilityParams::default())
        .expect("staircase route exists");
    assert_eq!(route.first(), Some(&start));
    assert_eq!(route.last(), Some(&goal));

    let mut app = App::new();
    add_manual_update_stack(&mut app, tick_dt(), true);
    app.update();
    let centre = grid.cell_center(start);
    app.world_mut().spawn((
        Name::new("Player"),
        Transform::from_translation(Vec3::new(centre[0], centre[1], 0.0)),
        PlayerController::default(),
    ));
    let cfg = ControllerConfig::new(tick_dt());
    let report = execute_route(&mut app, &route, &grid, "Player", &cfg)
        .expect("closed-loop controller reaches the goal cell");
    assert_eq!(report.reached_cell, goal);
    let goal_centre = grid.cell_center(goal);
    let end = *report.trajectory.last().unwrap();
    assert!(
        (end[0] - goal_centre[0]).abs() <= cfg.tolerance_px
            && (end[1] - goal_centre[1]).abs() <= cfg.tolerance_px,
        "actor stands at the goal centre: {end:?} vs {goal_centre:?}"
    );
    assert!(report.ticks > 0);
    // The anti-teleport invariant over the whole trajectory:
    // no step exceeds speed*dt horizontally or one jump
    // impulse vertically.
    assert_no_teleport(&report.trajectory, 200.0, 400.0, 0.1, 1.0)
        .expect("real controller never teleports");
}

#[test]
fn sealed_goal_is_diagnosed_unreachable_with_frontier_evidence() {
    // Same world with a full-height wall at x8 sealing the
    // east platform (goal cell itself stays grounded-valid).
    let grid = GridWorld::from_rows(&[
        "........#...", // y5 wall
        "........#...", // y4 wall
        "........#...", // y3 wall (goal row)
        "........####", // y2
        ".....##.....", // y1
        "############", // y0
    ]);
    let start = (0, 1);
    let goal = (11, 3);
    assert!(grid.is_grounded(goal), "goal endpoint itself is valid");
    match plan_route(&grid, start, goal, &ReachabilityParams::default()) {
        Err(ReachabilityError::Unreachable {
            start: s,
            goal: g,
            visited,
        }) => {
            assert_eq!(s, start);
            assert_eq!(g, goal);
            assert!(visited.contains(&start), "frontier includes the start");
            assert!(visited.contains(&(6, 2)), "frontier reaches the step top");
            assert!(!visited.contains(&goal), "goal outside the frontier");
            assert!(
                visited.iter().all(|c| c.0 < 8),
                "nothing east of the seal was reached: {visited:?}"
            );
        }
        other => panic!("expected typed unreachable, got {other:?}"),
    }
}

#[test]
fn non_grounded_endpoints_fail_typed() {
    let grid = staircase_grid();
    // (5,1) is solid step body — not standable.
    assert!(matches!(
        plan_route(&grid, (5, 1), (11, 3), &ReachabilityParams::default()),
        Err(ReachabilityError::InvalidEndpoint(_))
    ));
    assert!(matches!(
        plan_route(&grid, (0, 1), (5, 1), &ReachabilityParams::default()),
        Err(ReachabilityError::InvalidEndpoint(_))
    ));
}

#[test]
fn anti_teleport_invariant_rejects_synthetic_jumps() {
    // Legal: walk-steps of 20 (200*0.1) and one 40px jump.
    assert_no_teleport(
        &[[0.0, 0.0], [20.0, 0.0], [20.0, 40.0]],
        200.0,
        400.0,
        0.1,
        0.5,
    )
    .expect("system-realizable steps pass");
    // Teleport horizontally.
    let err = assert_no_teleport(
        &[[0.0, 0.0], [20.0, 0.0], [500.0, 0.0]],
        200.0,
        400.0,
        0.1,
        0.5,
    )
    .unwrap_err();
    assert!(err.contains("step 1"), "names the offending step: {err}");
    // Teleport vertically (two impulses in one tick).
    let err = assert_no_teleport(&[[0.0, 0.0], [0.0, 41.0]], 200.0, 400.0, 0.1, 0.5).unwrap_err();
    assert!(err.contains("step 0"), "names the offending step: {err}");
}

// ─────────────────────────────────────────────────────────────────────────
// Honest cost measurement
// ─────────────────────────────────────────────────────────────────────────

/// What a replay actually saves, measured (warm caches, same
/// machine): verification re-simulates every tick — it saves
/// **no simulation**. It replaces hand-written per-tick
/// assertions (drive the scenario again, snapshot and compare
/// every tick by hand) with one digest comparison per tick
/// plus an automatic first-divergence diagnostic. The manual
/// driver below is that hand-written alternative; timings are
/// printed (`--nocapture`) and only sanity-bound asserted
/// (timing ratios are evidence, never gates, under bld load).
#[test]
fn measure_record_verify_vs_manual_assertion_rerun() {
    // 120-tick long scenario: repeating RIGHT/NONE with jumps.
    let mut inputs = Vec::new();
    for _ in 0..40 {
        inputs.push(TickInput::RIGHT);
        inputs.push(TickInput::RIGHT);
        inputs.push(TickInput::NONE);
    }
    let record = |app: &mut App| {
        let mut recorder = ReplayRecorder::new(FINGERPRINT, tick_dt());
        for (i, input) in inputs.iter().enumerate() {
            if i == 10 {
                recorder.queue_shot(app, gun_shot());
            }
            recorder.record_tick(app, *input);
        }
        recorder.finish_with_app(app).expect("finishes clean")
    };

    let mut rec_app = build_app();
    let t0 = Instant::now();
    let replay = record(&mut rec_app);
    let record_time = t0.elapsed();

    let mut ver_app = build_app();
    let t0 = Instant::now();
    let verdict = verify_replay(&mut ver_app, &replay, FINGERPRINT).expect("verifies");
    let verify_time = t0.elapsed();
    assert_eq!(verdict.ticks_verified, 120);

    // Manual alternative: re-drive the scenario asserting the
    // recorded snapshot at every tick by hand.
    let mut man_app = build_app();
    let t0 = Instant::now();
    for (i, input) in inputs.iter().enumerate() {
        if i == 10 {
            man_app
                .world_mut()
                .get_resource_mut::<LabState>()
                .expect("lab")
                .queue_shot(gun_shot());
        }
        apply_tick_input(man_app.world_mut(), input);
        set_manual_clock(man_app.world_mut(), tick_dt());
        man_app.update();
        let snap = snapshot_scene(man_app.world());
        replay.ticks[i]
            .snapshot
            .compare(&snap, POSITION_TOLERANCE)
            .unwrap_or_else(|e| panic!("manual assertion at tick {i}: {e}"));
    }
    let manual_time = t0.elapsed();

    eprintln!(
        "C25 MEASURE (120 ticks, warm cache): record={record_time:?} \
         verify(re-simulates all ticks)={verify_time:?} \
         manual per-tick assertion rerun={manual_time:?} \
         saving = automated digest+diagnosis replaces hand-written \
         per-tick assertions; simulation cost is NOT saved"
    );
    // Sanity only (shared-machine timing under parallel load):
    // each path completes comfortably; the printed numbers are
    // the evidence, ratios are not asserted.
    assert!(record_time.as_secs() < 30, "record sanity: {record_time:?}");
    assert!(verify_time.as_secs() < 30, "verify sanity: {verify_time:?}");
    assert!(manual_time.as_secs() < 30, "manual sanity: {manual_time:?}");
    let _ = TOL;
}

// ─────────────────────────────────────────────────────────────────────────
// TASK-254: first-divergence inspection, render-window plan,
// declared determinism limits
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn inspect_intact_replay_reports_verified_outcome() {
    use gameplay_runtime::{InspectionOutcome, REFERENCE_LAB_FINGERPRINT};
    assert_eq!(REFERENCE_LAB_FINGERPRINT, FINGERPRINT);
    let replay = record_scenario();
    let mut fresh = build_app();
    match inspect_replay(&mut fresh, &replay, FINGERPRINT) {
        Ok(InspectionOutcome::Verified(verdict)) => {
            assert_eq!(verdict.ticks_verified, replay.ticks.len() as u64);
            assert_eq!(verdict.final_digest, replay.ticks.last().unwrap().digest);
        }
        other => panic!("expected Verified outcome, got {other:?}"),
    }
}

#[test]
fn inspect_tampered_replay_locates_first_divergent_tick() {
    use gameplay_runtime::{FirstDifference, InspectionOutcome, WindowStatus};
    let mut replay = record_scenario();
    // Seeded failure: tick 1 recorded RIGHT, played back LEFT.
    replay.ticks[1].input = TickInput::LEFT;
    let mut fresh = build_app();
    match inspect_replay(&mut fresh, &replay, FINGERPRINT) {
        Ok(InspectionOutcome::Diverged(report)) => {
            assert_eq!(report.tick, 1, "first divergent tick is the seeded one");
            assert_eq!(report.ticks_verified_before, 1);
            assert_eq!(report.expected_digest, replay.ticks[1].digest);
            assert_ne!(report.actual_digest, report.expected_digest);
            match &report.first_difference {
                FirstDifference::EntityAxis {
                    name,
                    axis,
                    expected,
                    actual,
                } => {
                    assert_eq!(name, "Player");
                    assert_eq!(*axis, 0);
                    assert_ne!(expected.to_bits(), actual.to_bits());
                }
                other => panic!("expected EntityAxis(Player, x), got {other:?}"),
            }
            // Expected vs actual snapshots disagree exactly on Player.x.
            let exp_x = report.expected_tick.snapshot.translation("Player").unwrap()[0];
            let act_x = report.actual_snapshot.translation("Player").unwrap()[0];
            assert_ne!(exp_x, act_x);
            // Window ±2 around tick 1: ticks 0..=3 with statuses.
            let window: Vec<(u64, WindowStatus)> = report
                .window
                .iter()
                .map(|w| (w.tick, w.status))
                .collect();
            assert_eq!(
                window,
                vec![
                    (0, WindowStatus::Verified),
                    (1, WindowStatus::Divergent),
                    (2, WindowStatus::NotReached),
                    (3, WindowStatus::NotReached),
                ]
            );
            assert_eq!(report.window[1].expected_digest, replay.ticks[1].digest);
            assert_eq!(
                report.window[1].snapshot,
                replay.ticks[1].snapshot,
                "window carries the recorded (expected) snapshot"
            );
        }
        other => panic!("expected Diverged outcome, got {other:?}"),
    }
}

#[test]
fn inspect_window_clips_at_recording_bounds() {
    use gameplay_runtime::{InspectionOutcome, WindowStatus};
    let mut replay = record_scenario();
    // Seed the very first tick: window must clip at 0, not wrap.
    replay.ticks[0].input = TickInput::LEFT;
    let mut fresh = build_app();
    match inspect_replay(&mut fresh, &replay, FINGERPRINT) {
        Ok(InspectionOutcome::Diverged(report)) => {
            assert_eq!(report.tick, 0);
            assert_eq!(report.ticks_verified_before, 0);
            let ticks: Vec<u64> = report.window.iter().map(|w| w.tick).collect();
            assert_eq!(ticks, vec![0, 1, 2]);
            assert_eq!(report.window[0].status, WindowStatus::Divergent);
        }
        other => panic!("expected Diverged at tick 0, got {other:?}"),
    }
}

#[test]
fn verify_replay_still_maps_divergence_to_typed_error() {
    // The TASK-231 contract is unchanged: verify_replay maps the
    // inspected divergence back to ReplayError::Divergence with
    // the same tick/detail the report carries.
    let mut replay = record_scenario();
    replay.ticks[1].input = TickInput::LEFT;
    let mut fresh = build_app();
    match verify_replay(&mut fresh, &replay, FINGERPRINT) {
        Err(ReplayError::Divergence {
            tick,
            expected_digest,
            actual_digest,
            detail,
        }) => {
            assert_eq!(tick, 1);
            assert_eq!(expected_digest, replay.ticks[1].digest);
            assert_ne!(actual_digest, expected_digest);
            assert!(detail.contains("Player") && detail.contains("expected"));
        }
        other => panic!("expected typed Divergence, got {other:?}"),
    }
}

#[test]
fn render_window_plan_clips_and_labels_relations() {
    use gameplay_runtime::render_window;
    let replay = record_scenario();
    let last = replay.ticks.len() as u64 - 1;
    let plan = render_window(&replay, 1, 2);
    assert_eq!(plan.center_tick, 1);
    assert_eq!(plan.radius, 2);
    let ticks: Vec<(u64, &str)> = plan
        .ticks
        .iter()
        .map(|t| (t.tick, t.relation.as_str()))
        .collect();
    assert_eq!(
        ticks,
        vec![
            (0, "before"),
            (1, "divergence"),
            (2, "after"),
            (3, "after")
        ]
    );
    assert_eq!(plan.ticks[1].expected_digest, replay.ticks[1].digest);
    // Clipping at the end: radius 5 around the last tick ends there.
    let tail = render_window(&replay, last, 5);
    assert_eq!(tail.ticks.last().unwrap().tick, last);
    assert_eq!(tail.ticks.last().unwrap().relation, "divergence");
    // Centre beyond the recording: empty plan, centre reported as given.
    let beyond = render_window(&replay, last + 10, 2);
    assert!(beyond.ticks.is_empty());
    assert_eq!(beyond.center_tick, last + 10);
}

#[test]
fn determinism_limits_are_declared_next_to_the_digest() {
    use gameplay_runtime::{REPLAY_DETERMINISM_LIMITS, REPLAY_DIGEST_ALGO};
    assert_eq!(REPLAY_DIGEST_ALGO, "sha256-canon-v1");
    assert!(REPLAY_DETERMINISM_LIMITS.len() >= 4);
    let joined = REPLAY_DETERMINISM_LIMITS.join("\n");
    assert!(
        joined.contains("NOT promised bit-identical"),
        "cross-platform limit declared: {joined}"
    );
    assert!(joined.contains("no wall clock"), "clock limit: {joined}");
    assert!(
        joined.contains("REPLAY_RUNTIME_VERSION"),
        "version-bump rule declared: {joined}"
    );
    // The header carries the same algorithm id the limits describe.
    let replay = record_scenario();
    assert_eq!(replay.header.digest_algo, REPLAY_DIGEST_ALGO);
}
