//! TASK-634 (AF-04): the replay contrast names the first
//! divergent tick, entity and field for the three seeded
//! incompatibilities — recorded input, a platform collider,
//! and the declared simulation-rules revision — over the one
//! existing `inspect_replay` core (no second comparator).
//! Positive control: the intact recording verifies with
//! exact events/result; coordinates compare under the
//! documented `POSITION_TOLERANCE`, never bit-for-bit
//! across platforms.
//!
//! Run: `CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p gameplay-runtime --test task634_contrast`

use std::collections::BTreeMap;
use std::time::Duration;

use bevy::prelude::*;
use gameplay_runtime::components::{PlatformBody, PlatformCollider, PlatformProfile};
use gameplay_runtime::{
    DEFAULT_TICK_DT_SECS, EntitySnapshot, InspectionOutcome, LabEventKind, POSITION_TOLERANCE,
    PlayerController, REPLAY_DETERMINISM_LIMITS, ReplayRecorder, SceneSnapshot, ShotRequest,
    TickInput, WindowStatus, inspect_replay, reset_match_state, verify_replay,
};

const FINGERPRINT: &str = "lab-scenario-world-v1";

fn tick_dt() -> Duration {
    Duration::from_secs_f32(DEFAULT_TICK_DT_SECS)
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

/// Same 18-tick reference-Lab script as `tests/replay.rs`
/// (carried, shot impacts tick 7, door opens tick 13, jump).
fn record_lab() -> gameplay_runtime::Replay {
    let mut app = gameplay_runtime::build_reference_lab_app();
    let mut recorder = ReplayRecorder::new(FINGERPRINT, tick_dt());
    let script = [
        TickInput::NONE,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput::NONE,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput {
            left: false,
            right: true,
            jump: true,
        },
        TickInput::RIGHT,
        TickInput::LEFT,
        TickInput::NONE,
    ];
    for (i, input) in script.iter().enumerate() {
        if i == 2 {
            recorder.queue_shot(&mut app, gun_shot());
        }
        recorder.record_tick(&mut app, *input);
    }
    recorder.finish_with_app(&app).expect("lab recording finishes")
}

#[test]
fn input_incompatibility_names_first_tick_entity_and_field() {
    let mut replay = record_lab();
    // Seeded incompatible entry: tick 1 recorded RIGHT, the
    // recording claims LEFT — playback must diverge exactly
    // there, naming the driven entity and axis.
    replay.ticks[1].input = TickInput::LEFT;
    let mut fresh = gameplay_runtime::build_reference_lab_app();
    match inspect_replay(&mut fresh, &replay, FINGERPRINT).expect("inspect runs") {
        InspectionOutcome::Diverged(report) => {
            assert_eq!(report.tick, 1, "first tick is the tampered entry");
            assert_eq!(report.entity_name(), Some("Player"));
            assert_eq!(report.field_label(), "translation.x");
            assert_eq!(report.contrast_kind(), "entity_axis");
            let window: Vec<(u64, WindowStatus)> =
                report.window.iter().map(|w| (w.tick, w.status)).collect();
            assert_eq!(
                window,
                vec![
                    (0, WindowStatus::Verified),
                    (1, WindowStatus::Divergent),
                    (2, WindowStatus::NotReached),
                    (3, WindowStatus::NotReached),
                ]
            );
        }
        other => panic!("expected Diverged, got {other:?}"),
    }
}

/// Platform world: the player falls from y=0 onto a ground
/// `PlatformCollider` (top at y=-260 with half_height 20).
fn platform_app(ground_half_height: f32) -> App {
    let mut app = App::new();
    gameplay_runtime::add_manual_update_stack(&mut app, tick_dt(), true);
    app.update(); // warm-up on the empty world
    let world = app.world_mut();
    world.spawn((
        Name::new("Player"),
        Transform::from_translation(Vec3::new(0.0, 0.0, 0.0)),
        PlayerController::default(),
        PlatformProfile::default(),
        PlatformBody::default(),
        PlatformCollider::new([16.0, 16.0], [0.0, 0.0], false).unwrap(),
    ));
    world.spawn((
        Name::new("Ground"),
        Transform::from_translation(Vec3::new(0.0, -280.0, 0.0)),
        PlatformCollider::new([400.0, ground_half_height], [0.0, 0.0], false).unwrap(),
    ));
    reset_match_state(world);
    app
}

#[test]
fn collider_incompatibility_names_first_tick_entity_and_field() {
    const PLATFORM_FP: &str = "platform-world-v1";
    let mut app = platform_app(20.0);
    let mut recorder = ReplayRecorder::new(PLATFORM_FP, tick_dt());
    for _ in 0..12 {
        recorder.record_tick(&mut app, TickInput::NONE);
    }
    let replay = recorder.finish_with_app(&app).expect("platform recording");
    // Landing tick: first tick whose recorded y reached the
    // resting plateau (last recorded y).
    let resting_y = replay.ticks.last().unwrap().snapshot.translation("Player").unwrap()[1];
    let landing_tick = replay
        .ticks
        .iter()
        .find(|t| t.snapshot.translation("Player").unwrap()[1] == resting_y)
        .map(|t| t.tick)
        .expect("player lands");
    assert!(landing_tick > 0, "fall takes several ticks");

    // Positive control: intact collider verifies exactly.
    let mut fresh = platform_app(20.0);
    let verdict = verify_replay(&mut fresh, &replay, PLATFORM_FP).expect("intact verifies");
    assert_eq!(verdict.ticks_verified, 12);
    assert_eq!(verdict.final_digest, replay.ticks.last().unwrap().digest);

    // Incompatible collider: ground top rises 20 units
    // (half_height 20 -> 40); the actor lands higher.
    let mut fresh = platform_app(40.0);
    match inspect_replay(&mut fresh, &replay, PLATFORM_FP).expect("inspect runs") {
        InspectionOutcome::Diverged(report) => {
            assert_eq!(
                report.tick, landing_tick,
                "first divergence is the landing tick the collider decides"
            );
            assert_eq!(report.entity_name(), Some("Player"));
            assert_eq!(report.field_label(), "translation.y");
            assert_eq!(report.contrast_kind(), "entity_axis");
            assert_eq!(
                report.window.iter().map(|w| w.tick).collect::<Vec<_>>(),
                vec![
                    landing_tick - 2,
                    landing_tick - 1,
                    landing_tick,
                    landing_tick + 1,
                    landing_tick + 2
                ],
                "window is the bounded ±2 around the landing tick"
            );
        }
        other => panic!("expected Diverged, got {other:?}"),
    }
}

#[test]
fn revision_incompatibility_is_named_at_tick_zero_without_running() {
    let replay = record_lab();
    assert!(
        replay.header.package_incompatibility().is_none(),
        "intact header has no package incompatibility"
    );

    // Unknown declared revision.
    let mut unknown = replay.clone();
    unknown.header.simulation_rules_version = "sim-rules-v9-999hz".to_string();
    let contrast = unknown
        .header
        .package_incompatibility()
        .expect("unknown revision is a package incompatibility");
    assert_eq!(contrast.field, "header.simulation_rules_version");
    assert_eq!(contrast.actual, "sim-rules-v9-999hz");
    assert!(
        contrast.expected.contains("sim-rules-v1-10hz")
            && contrast.expected.contains("sim-rules-v2-60hz"),
        "expected names every supported revision: {}",
        contrast.expected
    );
    // Typed playback contract unchanged: still refused typed.
    let mut fresh = gameplay_runtime::build_reference_lab_app();
    assert!(matches!(
        inspect_replay(&mut fresh, &unknown, FINGERPRINT),
        Err(gameplay_runtime::ReplayError::UnsupportedVersion { .. })
    ));

    // Declared revision contradicts the recorded tick.
    let mut contradicted = replay.clone();
    contradicted.header.simulation_rules_version = "sim-rules-v2-60hz".to_string();
    let contrast = contradicted
        .header
        .package_incompatibility()
        .expect("contradicted revision is a package incompatibility");
    assert_eq!(contrast.field, "header.tick_dt_nanos");
    assert!(
        contrast.expected.contains("sim-rules-v2-60hz"),
        "expected names the declared revision's tick: {}",
        contrast.expected
    );
    assert_eq!(contrast.actual, contradicted.header.tick_dt_nanos.to_string());
}

#[test]
fn intact_replay_keeps_events_and_result_exact_with_documented_tolerance() {
    let replay = record_lab();
    // The recording really carries exact Lab events + result.
    let kinds: Vec<&LabEventKind> = replay
        .ticks
        .iter()
        .flat_map(|t| t.lab_events.iter().map(|e| &e.kind))
        .collect();
    assert!(kinds
        .iter()
        .any(|k| matches!(k, LabEventKind::ProjectileImpact { .. })));
    assert!(kinds
        .iter()
        .any(|k| matches!(k, LabEventKind::DoorOpened { .. })));

    let mut fresh = gameplay_runtime::build_reference_lab_app();
    let verdict = verify_replay(&mut fresh, &replay, FINGERPRINT).expect("intact verifies");
    assert_eq!(verdict.ticks_verified, replay.ticks.len() as u64);
    assert_eq!(
        verdict.digests,
        replay.ticks.iter().map(|t| t.digest.clone()).collect::<Vec<_>>(),
        "every tick digest (events + result included) is exact on this platform"
    );

    // Coordinate tolerance is documented and is the only
    // slack: within POSITION_TOLERANCE compares equal,
    // beyond it diverges naming entity and axis.
    let snap = |x: f32| SceneSnapshot {
        entities: BTreeMap::from([(
            "Player".to_string(),
            EntitySnapshot {
                translation: [x, 26.0, 0.0],
                enemy_direction: None,
            },
        )]),
    };
    assert_eq!(POSITION_TOLERANCE, 1e-4);
    snap(40.0)
        .compare(&snap(40.0 + POSITION_TOLERANCE / 2.0), POSITION_TOLERANCE)
        .expect("within tolerance compares equal");
    let err = snap(40.0)
        .compare(&snap(40.0 + POSITION_TOLERANCE * 10.0), POSITION_TOLERANCE)
        .unwrap_err();
    assert!(err.contains("Player") && err.contains("axis 0"), "names field: {err}");

    // The declared limits carry the tolerance, the exactness
    // of events/result, and the no-binary-equality rule.
    let joined = REPLAY_DETERMINISM_LIMITS.join("\n");
    assert!(joined.contains("POSITION_TOLERANCE"), "tolerance named");
    assert!(joined.contains("compare exactly"), "events/result exact");
    assert!(
        joined.contains("never be required to reproduce it bit-for-bit"),
        "no cross-platform binary equality required"
    );
}
