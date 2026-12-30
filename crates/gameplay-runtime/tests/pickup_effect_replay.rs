//! TASK-806: examine the pickup effect without changing the
//! simulation.
//!
//! `PickupBurst` is the minimal concrete effect (TASK-569,
//! separated from gameplay by TASK-655): collecting a pickup
//! despawns it and — presentation only — spawns unnamed burst
//! fragments at its position. These tests pin, over one
//! recorded tape and identical world construction (there is no
//! RNG anywhere in the pickup/burst path: burst velocities are
//! a pure function of the fragment index, so "same seed" is
//! the same construction + tape + fingerprint):
//!
//! - AC1: one isolated pickup in the replay is identified with
//!   its collection tick (instant), exact origin and observed
//!   disappearance tick, through the replay playback
//!   observation (`observe_pickup_effects`).
//! - AC2: the same tape verifies bit-for-bit with particle
//!   presentation on and off — score, tick, state summary and
//!   pickup consumption coincide exactly; only the live
//!   fragments differ.
//! - AC3: restart (`restore_match_state`) and begin
//!   (`reset_match_state`) leave no burst remnants.
//!
//! Run: `bld rust cargo test -p gameplay-runtime --test pickup_effect_replay`

use std::time::Duration;

use bevy::prelude::*;
use gameplay_runtime::collision::PickupBurstEnabled;
use gameplay_runtime::{
    BURST_FRAGMENTS, DEFAULT_TICK_DT_SECS, MatchOutcome, MatchState, Pickup, PickupBurst,
    PlayerController, ReplayError, ReplayRecorder, TickInput, add_manual_update_stack,
    apply_tick_input, observe_pickup_effects, reset_match_state, restore_match_state,
    set_manual_clock, snapshot_scene, verify_replay,
};

const FINGERPRINT: &str = "task806-pickup-world-v1";
const TICK_DT_SECS: f32 = DEFAULT_TICK_DT_SECS;

fn tick_dt() -> Duration {
    Duration::from_secs_f32(TICK_DT_SECS)
}

/// One pickup world, built identically for recording and
/// playback (the "seed": same construction order, same
/// fingerprint, no RNG). Player starts 40 units west of the
/// pickup; at 200 u/s over the 0.1 s tick the tape
/// `RIGHT, RIGHT, NONE…` reaches x=-20 (tick 0, outside the
/// 16 px hitbox) then x=0 (tick 1, collection).
fn build_app(effects_enabled: bool) -> App {
    let mut app = App::new();
    add_manual_update_stack(&mut app, tick_dt(), true);
    app.world_mut().insert_resource(PickupBurstEnabled {
        enabled: effects_enabled,
    });
    app.update(); // warm-up on the empty world
    let world = app.world_mut();
    world.spawn((
        Name::new("Player"),
        Transform::from_translation(Vec3::new(-40.0, 0.0, 0.0)),
        PlayerController::default(),
    ));
    world.spawn((
        Name::new("Pickup"),
        Transform::from_translation(Vec3::ZERO),
        Sprite::default(),
        Pickup,
    ));
    reset_match_state(world);
    app
}

fn drive(app: &mut App, input: TickInput) {
    apply_tick_input(app.world_mut(), &input);
    set_manual_clock(app.world_mut(), tick_dt());
    app.update();
}

fn tape() -> Vec<TickInput> {
    vec![
        TickInput::RIGHT, // 0: x -40 -> -20 (outside hitbox)
        TickInput::RIGHT, // 1: x -> 0, collects the pickup
        TickInput::NONE,  // 2: burst ages
        TickInput::NONE,  // 3: burst ages
        TickInput::NONE,  // 4: burst reaches end of life
        TickInput::NONE,  // 5
        TickInput::NONE,  // 6
        TickInput::NONE,  // 7
    ]
}

fn burst_count(app: &App) -> usize {
    let world = app.world();
    world
        .iter_entities()
        .filter(|e| world.get::<PickupBurst>(e.id()).is_some())
        .count()
}

fn pickup_count(app: &App) -> usize {
    let world = app.world();
    world
        .iter_entities()
        .filter(|e| world.get::<Pickup>(e.id()).is_some())
        .count()
}

fn score(app: &App) -> u32 {
    app.world().resource::<MatchState>().score
}

fn record_tape(effects_enabled: bool) -> gameplay_runtime::Replay {
    let mut app = build_app(effects_enabled);
    let mut recorder = ReplayRecorder::new(FINGERPRINT, tick_dt());
    for input in tape() {
        recorder.record_tick(&mut app, input);
    }
    recorder
        .finish_with_app(&app)
        .expect("no shots are ever queued in this world")
}

/// TASK-806 (AC3): restart and begin leave no effect remnants.
/// Red before the fix: `restore_match_state` despawns only
/// named entities, and burst fragments are deliberately
/// unnamed, so a live burst survived a restart.
#[test]
fn restart_clears_pickup_burst_remnants() {
    let mut app = build_app(true);
    drive(&mut app, TickInput::RIGHT);
    assert_eq!(pickup_count(&app), 1, "tick 0: still west of the hitbox");
    drive(&mut app, TickInput::RIGHT);
    assert_eq!(pickup_count(&app), 0, "tick 1: collected");
    assert_eq!(score(&app), 1);
    assert_eq!(
        burst_count(&app),
        BURST_FRAGMENTS,
        "collection spawned exactly one burst"
    );

    restore_match_state(app.world_mut());
    assert_eq!(
        burst_count(&app),
        0,
        "AC3: restart despawns burst remnants immediately"
    );
    assert_eq!(pickup_count(&app), 1, "the pickup itself respawns");
    assert_eq!(score(&app), 0, "score zeroes on restart");

    drive(&mut app, TickInput::RIGHT);
    drive(&mut app, TickInput::RIGHT);
    assert_eq!(score(&app), 1, "recollection scores exactly once");
    assert_eq!(
        burst_count(&app),
        BURST_FRAGMENTS,
        "exactly one fresh burst after restart (no accumulation)"
    );

    reset_match_state(app.world_mut());
    assert_eq!(
        burst_count(&app),
        0,
        "AC3: begin/reset also clears burst remnants"
    );
}

/// TASK-806 (AC1): one isolated pickup in the replay is
/// isolated with its instant (collection tick), exact
/// origin and observed disappearance tick. With
/// presentation off the digest still verifies and the
/// instant/origin still observe — only the fragments are
/// absent (declared scope:
/// `PICKUP_EFFECT_OBSERVATION_SCOPE`).
#[test]
fn replay_observation_isolates_origin_instant_and_disappearance() {
    let replay = record_tape(true);
    // The transcript itself isolates the collection: the
    // named pickup is present after tick 0 and gone after
    // tick 1, and the score flips on that same tick.
    assert!(replay.ticks[0].snapshot.entities.contains_key("Pickup"));
    assert!(!replay.ticks[1].snapshot.entities.contains_key("Pickup"));
    assert!(replay.ticks[0].state_summary.contains("score=0"));
    assert!(replay.ticks[1].state_summary.contains("score=1"));

    let mut on = build_app(true);
    let report = observe_pickup_effects(&mut on, &replay, FINGERPRINT)
        .expect("recorded tape verifies under observation");
    assert_eq!(report.ticks_verified, replay.ticks.len() as u64);
    assert_eq!(report.final_digest, replay.ticks.last().unwrap().digest);
    assert_eq!(
        report.fragment_count_by_tick,
        [
            0,
            BURST_FRAGMENTS,
            BURST_FRAGMENTS,
            BURST_FRAGMENTS,
            0,
            0,
            0,
            0
        ],
        "fragments live on ticks 1..=3 (0.4 s life = 4 ticks incl. expiry)"
    );
    assert_eq!(report.observations.len(), 1, "exactly one isolated pickup");
    let obs = &report.observations[0];
    assert_eq!(obs.pickup_name, "Pickup");
    assert_eq!(obs.collected_tick, 1, "instant: the collecting replay tick");
    assert_eq!(
        obs.origin,
        [0.0, 0.0, 0.0],
        "origin: exact pre-tick transform"
    );
    assert_eq!(obs.fragments_at_collection_tick, BURST_FRAGMENTS);
    assert_eq!(obs.first_present_tick, Some(1));
    assert_eq!(obs.last_present_tick, Some(3));
    assert_eq!(obs.disappeared_tick, Some(4), "observed disappearance tick");

    // Same tape, presentation off: verification and the
    // instant/origin observation are unchanged; the effect
    // window is honestly empty.
    let mut off = build_app(false);
    let off_report = observe_pickup_effects(&mut off, &replay, FINGERPRINT)
        .expect("same tape verifies with presentation off");
    assert_eq!(off_report.final_digest, report.final_digest);
    assert_eq!(off_report.fragment_count_by_tick.iter().sum::<usize>(), 0);
    assert_eq!(off_report.observations.len(), 1);
    let off_obs = &off_report.observations[0];
    assert_eq!(off_obs.collected_tick, obs.collected_tick);
    assert_eq!(off_obs.origin, obs.origin);
    assert_eq!(off_obs.fragments_at_collection_tick, 0);
    assert_eq!(off_obs.first_present_tick, None);
    assert_eq!(off_obs.last_present_tick, None);
    assert_eq!(off_obs.disappeared_tick, None);

    // A diverged tape reports no effect: observation is
    // over verified playback only, failing typed.
    let mut tampered = replay.clone();
    tampered.ticks[1].input = TickInput::LEFT;
    let mut fresh = build_app(true);
    match observe_pickup_effects(&mut fresh, &tampered, FINGERPRINT) {
        Err(ReplayError::Divergence { tick, .. }) => assert_eq!(tick, 1),
        other => panic!("expected typed divergence at tick 1, got {other:?}"),
    }
}

/// TASK-806 (AC2): with the same tape and the same world
/// construction (the seed — no RNG exists in this path),
/// simulation with and without particle presentation
/// coincides exactly: per-tick digests, snapshots (pickup
/// consumption), match summaries (score/tick/state) and the
/// final `MatchState`. Cross-verification both ways proves
/// neither profile's presentation can fork the tape; the
/// manual-drive arm proves the toggle was real (fragments
/// present vs absent on the collection tick).
#[test]
fn same_tape_with_and_without_presentation_coincides_exactly() {
    // Manual drive first: the presentation difference is
    // real, and snapshots already coincide on tick 1.
    let mut on = build_app(true);
    let mut off = build_app(false);
    for input in [TickInput::RIGHT, TickInput::RIGHT] {
        drive(&mut on, input);
        drive(&mut off, input);
    }
    assert_eq!(burst_count(&on), BURST_FRAGMENTS, "effects on: burst live");
    assert_eq!(burst_count(&off), 0, "effects off: no fragments");
    assert_eq!(pickup_count(&on), 0, "consumed with effects on");
    assert_eq!(
        pickup_count(&off),
        0,
        "consumed at the same tick with effects off"
    );
    assert_eq!(
        snapshot_scene(on.world()),
        snapshot_scene(off.world()),
        "unnamed fragments never enter the snapshot"
    );
    assert_eq!(score(&on), score(&off));

    // Recorded tapes coincide field by field.
    let replay_on = record_tape(true);
    let replay_off = record_tape(false);
    let digests =
        |r: &gameplay_runtime::Replay| r.ticks.iter().map(|t| t.digest.clone()).collect::<Vec<_>>();
    assert_eq!(
        digests(&replay_on),
        digests(&replay_off),
        "per-tick digests identical"
    );
    for (a, b) in replay_on.ticks.iter().zip(&replay_off.ticks) {
        assert_eq!(a.snapshot, b.snapshot, "tick {} snapshot", a.tick);
        assert_eq!(a.state_summary, b.state_summary, "tick {} summary", a.tick);
        assert_eq!(
            a.snapshot.entities.contains_key("Pickup"),
            b.snapshot.entities.contains_key("Pickup"),
            "tick {} pickup consumption",
            a.tick
        );
    }
    assert!(
        replay_on.ticks[1]
            .state_summary
            .contains("score=1 total=1 outcome=playing")
    );

    // Cross-verify both ways on fresh worlds.
    let mut verify_off = build_app(false);
    let verdict_off = verify_replay(&mut verify_off, &replay_on, FINGERPRINT)
        .expect("tape recorded with effects verifies without them");
    assert_eq!(verdict_off.digests, digests(&replay_on));
    let mut verify_on = build_app(true);
    let verdict_on = verify_replay(&mut verify_on, &replay_off, FINGERPRINT)
        .expect("tape recorded without effects verifies with them");
    assert_eq!(verdict_on.digests, digests(&replay_off));

    // Final match state coincides exactly.
    let state = |app: &App| {
        let s = app.world().resource::<MatchState>();
        (s.score, s.total_pickups, s.outcome, s.tick)
    };
    assert_eq!(
        state(&verify_on),
        (1, 1, MatchOutcome::Playing, state(&verify_off).3)
    );
    assert_eq!(state(&verify_on), state(&verify_off));
}
