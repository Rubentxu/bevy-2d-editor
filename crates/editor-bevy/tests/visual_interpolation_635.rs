//! TASK-635 (SIM-07): visual-only interpolation, bounded
//! suspension recovery, cleanup boundaries and cost measurement.
//!
//! - AC1: at 30/60/120/144 FPS plus irregular intervals, the
//!   shared physics step produces the same events (pickup score
//!   tick) and the same terminal tick/position with the visual
//!   layer installed and without it ("con render y sin él"),
//!   while the interpolated visual position follows the same
//!   rate-independent invariant `speed * (t - tick_dt)`.
//! - AC2: teleport, respawn (match-tick decrease) and scene
//!   change (despawn/new spawn) snap instead of sweeping; one
//!   suspended frame contributes at most
//!   `MAX_VISUAL_FRAME_DT_SECS` to the visual clock.
//! - AC3: prints measured step cost (cold first ticks vs warm)
//!   and accumulated visual lag on this machine; asserts only
//!   loose sanity bounds (timings are evidence, not gates).
//!
//! Run: `bld rust cargo test -p editor-bevy --test visual_interpolation_635 -- --nocapture`
//! (with `CARGO_TARGET_DIR=$PWD/target`).

use std::collections::HashSet;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use editor_bevy::visual_interpolation::{
    MAX_VISUAL_FRAME_DT_SECS, VisualClock, VisualInterpolationState, record_visual_positions,
};
use gameplay_runtime::{
    MatchState, Pickup, PlayerController, TickInput, add_manual_update_stack, apply_tick_input,
    match_outcome_system, player_movement_system, reset_match_state, set_manual_clock,
};

const TICK_SECS: f32 = 0.1;
const SPEED: f32 = 200.0;

/// A real Bevy entity id for pure-state tests (ids are only map
/// keys here; they need not belong to a live world).
fn fake_entity(index: u32) -> Entity {
    let mut world = World::new();
    let mut id = None;
    for _ in 0..=index {
        id = Some(world.spawn_empty().id());
    }
    id.expect("spawned")
}

fn tick() -> Duration {
    Duration::from_secs_f32(TICK_SECS)
}

fn frame_sets() -> Vec<(String, Vec<f32>)> {
    let mut sets: Vec<(String, Vec<f32>)> = Vec::new();
    for fps in [30.0f32, 60.0, 120.0, 144.0] {
        let n = (2.0 * fps) as usize;
        sets.push((format!("{fps}fps"), vec![1.0 / fps; n]));
    }
    let pattern: [f32; 6] = [0.033, 0.008, 0.017, 0.05, 0.004, 0.12];
    let mut frames = Vec::new();
    let mut acc = 0.0f32;
    let mut i = 0usize;
    while acc < 2.0 {
        let dt = pattern[i % pattern.len()].min(2.0 - acc);
        frames.push(dt);
        acc += dt;
        i += 1;
    }
    sets.push(("irregular".to_string(), frames));
    sets
}

/// Pure-clock harness: an actor whose physics position advances
/// `SPEED * TICK_SECS` per crossed tick. Returns
/// `(frame_time, visual_x)` samples after the first tick.
fn pure_samples(frames: &[f32]) -> Vec<(f32, f32)> {
    let mut clock = VisualClock::new(TICK_SECS);
    let mut state = VisualInterpolationState::new(TICK_SECS);
    let entity = fake_entity(7);
    let mut t = 0.0f32;
    let mut crossed_total = 0usize;
    // Mirror the same advance on the state's clock so its
    // alpha is the one `visual_position` interpolates with.
    let mut samples = Vec::new();
    for dt in frames {
        t += *dt;
        let crossed = clock.advance(*dt);
        // Mirror on the state's clock (same tick, same delta).
        let state_crossed = state.clock_mut().advance(*dt);
        assert_eq!(crossed, state_crossed, "mirrored clocks must agree");
        crossed_total += crossed;
        let physics = Vec3::new(SPEED * crossed_total as f32 * TICK_SECS, 0.0, 0.0);
        match crossed {
            0 => state.record_observed(entity, physics, false),
            1 => state.record_observed(entity, physics, true),
            _ => state.snap_entity(entity, physics),
        }
        if crossed_total >= 1 {
            let visual = state.visual_position(entity).expect("tracked");
            samples.push((t, visual.x));
        }
    }
    samples
}

#[test]
fn visual_positions_follow_one_rate_independent_invariant() {
    for (name, frames) in frame_sets() {
        let samples = pure_samples(&frames);
        assert!(!samples.is_empty(), "{name}: samples produced");
        for (t, visual_x) in &samples {
            let expected = SPEED * (*t - TICK_SECS);
            assert!(
                (visual_x - expected).abs() <= 0.5,
                "{name}: t={t:.4} visual={visual_x:.3} expected~{expected:.3}"
            );
        }
    }
}

#[test]
fn suspended_gap_is_discarded_and_resumes_on_invariant() {
    // 1 s at 60 FPS, one 5 s suspended frame, then 1 s more.
    let mut frames = vec![1.0 / 60.0; 60];
    frames.push(5.0);
    frames.extend([1.0 / 60.0; 60]);
    let samples = pure_samples(&frames);
    // Bounded time actually fed to the clock: the gap counts 0.25 s.
    let mut bounded_t = 0.0f32;
    let mut bounded_samples = Vec::new();
    // Recompute the bounded expectation on the same sample grid:
    // samples are indexed by frame; walk frames again cheaply.
    let mut clock = VisualClock::new(TICK_SECS);
    let mut state = VisualInterpolationState::new(TICK_SECS);
    let entity = fake_entity(9);
    let mut crossed_total = 0usize;
    for (i, dt) in frames.iter().enumerate() {
        bounded_t += dt.min(MAX_VISUAL_FRAME_DT_SECS);
        let crossed = clock.advance(*dt);
        let _ = state.clock_mut().advance(*dt);
        crossed_total += crossed;
        let physics = Vec3::new(SPEED * crossed_total as f32 * TICK_SECS, 0.0, 0.0);
        match crossed {
            0 => state.record_observed(entity, physics, false),
            1 => state.record_observed(entity, physics, true),
            _ => state.snap_entity(entity, physics),
        }
        if crossed_total >= 1 && i >= 60 {
            let visual = state.visual_position(entity).expect("tracked");
            bounded_samples.push(visual.x);
            let expected = SPEED * (bounded_t - TICK_SECS);
            // Right after the multi-tick gap frame the pair was
            // snapped to the newest tick; the exact
            // one-tick-delay invariant resumes once the next
            // single-tick shift lands (within one tick at 60 FPS).
            let tol = if i >= 68 {
                0.5
            } else {
                SPEED * TICK_SECS + 0.5
            };
            assert!(
                (visual.x - expected).abs() <= tol,
                "post-suspension frame {i}: visual={:.3} expected~{expected:.3} tol={tol} (bounded_t={bounded_t:.3})",
                visual.x
            );
        }
    }
    assert!(!bounded_samples.is_empty());
    // The 5 s gap moved the visual position by at most the bound
    // plus one tick of travel — never by 5 s worth (1000 px).
    let pre_gap = samples.iter().take(58).last().map(|s| s.1).unwrap_or(0.0);
    let post_gap = samples.get(60).map(|s| s.1).unwrap_or(0.0);
    assert!(
        post_gap - pre_gap <= SPEED * (MAX_VISUAL_FRAME_DT_SECS + TICK_SECS) + 1.0,
        "suspension jump bounded: {pre_gap} -> {post_gap}"
    );
}

#[test]
fn teleport_respawn_and_scene_change_snap_tracks() {
    let mut state = VisualInterpolationState::new(TICK_SECS);
    let a = fake_entity(1);
    let b = fake_entity(2);
    // Ordinary motion: pair spans one tick, visual sits between.
    state.record(a, Vec3::new(0.0, 0.0, 0.0));
    state.record(a, Vec3::new(20.0, 0.0, 0.0));
    state.record(a, Vec3::new(40.0, 0.0, 0.0));
    let track = state.track(a).expect("tracked");
    assert_eq!(track.prev.x, 20.0);
    assert_eq!(track.curr.x, 40.0);
    // Teleport: snaps, no sweep through the gap.
    state.record(a, Vec3::new(1000.0, 0.0, 0.0));
    let track = state.track(a).expect("tracked");
    assert_eq!(track.prev.x, 1000.0);
    assert_eq!(state.visual_position(a).unwrap().x, 1000.0);
    // Explicit snap (respawn owner boundary).
    state.snap_entity(a, Vec3::new(-320.0, 0.0, 0.0));
    assert_eq!(state.visual_position(a).unwrap().x, -320.0);
    // Respawn via match-tick decrease clears every track.
    state.record(b, Vec3::new(5.0, 5.0, 0.0));
    assert!(!state.observe_match_tick(50), "first sight only primes");
    assert!(
        state.observe_match_tick(10),
        "tick decrease is the boundary"
    );
    assert!(state.track(a).is_none() && state.track(b).is_none());
    state.observe_match_tick(50);
    state.record(a, Vec3::new(-320.0, 0.0, 0.0));
    assert_eq!(state.visual_position(a).unwrap().x, -320.0);
    // Scene change: despawned actors pruned, new spawn snaps.
    let seen: HashSet<Entity> = [b].into_iter().collect();
    state.retain_seen(&seen);
    assert!(state.track(a).is_none());
    state.record(a, Vec3::new(300.0, 0.0, 0.0));
    assert_eq!(state.visual_position(a).unwrap().x, 300.0);
    // clear_all (attempt boundary) drops clock and tracks.
    state.clear_all();
    assert!(state.track(a).is_none());
    assert_eq!(state.clock().ticks_crossed_total(), 0);
}

// ── Integration over the shared physics step ───────────────────

struct MatrixResult {
    terminal_x: f32,
    tick: u64,
    score_tick: Option<u64>,
    // (t, visual_x, physics_tick, tolerance_px): the tolerance
    // derives from the frame durations at which the current
    // interpolation pair's endpoints were sampled (a tick
    // boundary is only observed at a frame end) plus the 1/60
    // movement-substep quantization of each endpoint.
    samples: Vec<(f32, f32, u64, f32)>,
}

fn run_matrix(frames: &[f32], with_visual: bool) -> MatrixResult {
    let mut app = App::new();
    add_manual_update_stack(&mut app, tick(), true);
    app.update(); // warm-up on the empty world
    let player = app
        .world_mut()
        .spawn((
            Name::new("Player"),
            Transform::from_translation(Vec3::ZERO),
            PlayerController::default(),
        ))
        .id();
    // Pickup at x=110 (window ±16): placed so no tick-run frame
    // sample at any subdivision lands in the window before tick
    // 5 — the event tick itself is subdivision-invariant, as AC1
    // requires (sampling granularity is physics, TASK-611/576).
    app.world_mut().spawn((
        Name::new("Pickup"),
        Transform::from_translation(Vec3::new(110.0, 0.0, 0.0)),
        Sprite::default(),
        Pickup,
    ));
    reset_match_state(app.world_mut());
    if with_visual {
        app.init_resource::<VisualInterpolationState>();
        app.add_systems(
            Update,
            record_visual_positions
                .after(player_movement_system)
                .after(match_outcome_system),
        );
    }
    let mut t = 0.0f32;
    let mut score_tick = None;
    let mut samples = Vec::new();
    let mut prev_tick_seen = 0u64;
    let mut cross_dt = frames.first().copied().unwrap_or(0.0);
    let mut prev_cross_dt = cross_dt;
    for dt in frames {
        apply_tick_input(app.world_mut(), &TickInput::RIGHT);
        set_manual_clock(app.world_mut(), Duration::from_secs_f32(*dt));
        app.update();
        t += *dt;
        let state = app.world().resource::<MatchState>();
        if score_tick.is_none() && state.score > 0 {
            score_tick = Some(state.tick);
        }
        let physics_x = app.world().get::<Transform>(player).unwrap().translation.x;
        let visual_x = if with_visual {
            app.world()
                .resource::<VisualInterpolationState>()
                .visual_position(player)
                .map(|v| v.x)
                .unwrap_or(physics_x)
        } else {
            physics_x
        };
        if state.tick != prev_tick_seen {
            prev_tick_seen = state.tick;
            prev_cross_dt = cross_dt;
            cross_dt = *dt;
        }
        let tol = SPEED * (cross_dt + prev_cross_dt + 2.0 / 60.0) + 0.5;
        samples.push((t, visual_x, state.tick, tol));
        let _ = physics_x;
    }
    let terminal_x = app.world().get::<Transform>(player).unwrap().translation.x;
    MatrixResult {
        terminal_x,
        tick: app.world().resource::<MatchState>().tick,
        score_tick,
        samples,
    }
}

#[test]
fn physics_events_and_terminal_tick_match_with_and_without_visual_layer() {
    let referencing = run_matrix(&frame_sets()[1].1, false);
    let reference_tick = referencing.tick;
    let reference_score = referencing
        .score_tick
        .expect("pickup must be collected on the way right");
    assert_eq!(reference_tick, 20, "2.0 s at the 0.1 s tick");
    for (name, frames) in frame_sets() {
        for with_visual in [false, true] {
            let result = run_matrix(&frames, with_visual);
            assert!(
                (result.terminal_x - SPEED * 2.0).abs() <= 1.0,
                "{name} visual={with_visual}: terminal_x={:.2}",
                result.terminal_x
            );
            assert_eq!(
                result.tick, reference_tick,
                "{name} visual={with_visual}: terminal tick"
            );
            assert_eq!(
                result.score_tick,
                Some(reference_score),
                "{name} visual={with_visual}: pickup event tick"
            );
            if with_visual {
                // Visual invariant up to observation granularity
                // (per-sample tolerance from the runner).
                for (t, visual_x, physics_tick, tol) in &result.samples {
                    if *physics_tick >= 1 {
                        let expected = SPEED * (*t - TICK_SECS);
                        assert!(
                            (visual_x - expected).abs() <= *tol,
                            "{name}: t={t:.4} visual={visual_x:.3} expected~{expected:.3} tol={tol:.2}"
                        );
                    }
                }
            }
        }
    }
    eprintln!(
        "TASK-635 matrix: pickup_score_tick={reference_score} terminal_tick={reference_tick} (all rates, with/without visual layer)"
    );
}

#[test]
fn measurement_step_cost_visual_cost_and_accumulated_lag() {
    // Cold: first 60 ticks of a fresh app (includes lazy setup).
    let mut app = App::new();
    add_manual_update_stack(&mut app, tick(), true);
    app.update();
    let player = app
        .world_mut()
        .spawn((
            Name::new("Player"),
            Transform::from_translation(Vec3::ZERO),
            PlayerController::default(),
        ))
        .id();
    reset_match_state(app.world_mut());
    let cold_start = Instant::now();
    for _ in 0..60 {
        apply_tick_input(app.world_mut(), &TickInput::RIGHT);
        set_manual_clock(app.world_mut(), tick());
        app.update();
    }
    let cold = cold_start.elapsed();
    // Warm: the same app, 600 more ticks.
    let warm_start = Instant::now();
    for _ in 0..600 {
        apply_tick_input(app.world_mut(), &TickInput::RIGHT);
        set_manual_clock(app.world_mut(), tick());
        app.update();
    }
    let warm = warm_start.elapsed();
    let cold_per_step = cold.as_secs_f64() * 1e6 / 60.0;
    let warm_per_step = warm.as_secs_f64() * 1e6 / 600.0;
    eprintln!(
        "TASK-635 cost/step: cold(first 60)={cold_per_step:.1}us warm(600)={warm_per_step:.1}us physics_x={:.1}",
        app.world().get::<Transform>(player).unwrap().translation.x
    );

    // Visual layer cost + accumulated lag at 60 FPS over 2 s.
    let mut app = App::new();
    add_manual_update_stack(&mut app, tick(), true);
    app.update();
    let player = app
        .world_mut()
        .spawn((
            Name::new("Player"),
            Transform::from_translation(Vec3::ZERO),
            PlayerController::default(),
        ))
        .id();
    // Extra static actors so the recorder walks a realistic set.
    for i in 0..50 {
        app.world_mut().spawn((
            Name::new(format!("Prop{i}")),
            Transform::from_translation(Vec3::new(i as f32 * 10.0, 0.0, 0.0)),
            Sprite::default(),
        ));
    }
    reset_match_state(app.world_mut());
    app.init_resource::<VisualInterpolationState>();
    app.add_systems(
        Update,
        record_visual_positions
            .after(player_movement_system)
            .after(match_outcome_system),
    );
    let mut lags = Vec::new();
    let visual_start = Instant::now();
    // NOTE: this loop times whole App updates (physics + visual);
    // the isolated visual-layer cost is measured separately below
    // on the pure state, without an App around it.
    for _ in 0..120 {
        apply_tick_input(app.world_mut(), &TickInput::RIGHT);
        set_manual_clock(app.world_mut(), Duration::from_secs_f32(1.0 / 60.0));
        app.update();
        let state = app.world().resource::<VisualInterpolationState>();
        let clock = state.clock();
        // Accumulated presentation lag: the visual position
        // trails the newest physics tick by tick_dt - banked.
        lags.push((clock.tick_dt() - clock.accumulator_secs()) * 1000.0);
        let _ = state.visual_position(player);
    }
    let visual_total = visual_start.elapsed();
    let visual_per_frame = visual_total.as_secs_f64() * 1e6 / 120.0;
    let max_lag = lags.iter().copied().fold(0.0f32, f32::max);
    let mean_lag = lags.iter().sum::<f32>() / lags.len() as f32;
    eprintln!(
        "TASK-635 frame cost with visual layer (52 actors, incl. physics step)={visual_per_frame:.1}us accumulated lag: max={max_lag:.2}ms mean={mean_lag:.2}ms (tick=100ms, track={})",
        app.world().resource::<VisualInterpolationState>().tracked()
    );
    // Isolated visual-layer cost: clock advance + record +
    // visual_position over 52 tracks, no App involved.
    let mut pure = VisualInterpolationState::new(TICK_SECS);
    let entities: Vec<Entity> = (0..52).map(fake_entity).collect();
    for &e in &entities {
        pure.record(e, Vec3::new(0.0, 0.0, 0.0));
    }
    let pure_start = Instant::now();
    let mut sink = 0.0f32;
    for frame in 0..2000u32 {
        pure.clock_mut().advance(1.0 / 60.0);
        for (i, &e) in entities.iter().enumerate() {
            pure.record(e, Vec3::new(frame as f32 * 3.0 + i as f32, 0.0, 0.0));
            sink += pure.visual_position(e).map(|v| v.x).unwrap_or(0.0);
        }
    }
    let pure_per_frame = pure_start.elapsed().as_secs_f64() * 1e6 / 2000.0;
    eprintln!(
        "TASK-635 isolated visual cost/frame(52 tracks)={pure_per_frame:.2}us sink={sink:.1}"
    );
    assert!(
        pure_per_frame < 5_000.0,
        "isolated visual cost sane: {pure_per_frame}us"
    );
    // Loose sanity only: costs are evidence printed above, lag is
    // bounded by one tick by construction.
    assert!(
        warm_per_step < 50_000.0,
        "warm step cost sane: {warm_per_step}us"
    );
    assert!(
        visual_per_frame < 50_000.0,
        "visual frame cost sane: {visual_per_frame}us"
    );
    assert!(
        max_lag <= 100.0 + 1.0,
        "lag bounded by one tick: {max_lag}ms"
    );
}
