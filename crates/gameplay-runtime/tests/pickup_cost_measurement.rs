//! TASK-650: real cost of picking objects up in the full Bevy
//! system, in release, at 0 / 100 / 1000 objects.
//!
//! The pre-existing cost test (`collision::tests::relative_sweep_cost_
//! bounded`, TASK-636) times the isolated sweep geometry
//! (`segment_crosses_box`) only. This harness times the production
//! stack (`add_manual_update_stack`: movement, jump, platform,
//! patrol, Lab chain, pickup collision, pickup burst, match
//! outcome) driven by `App::update()` ticks, and separates:
//!
//! - **Preparation** (timed separately, excluded from the sim
//!   samples): building the `App`, spawning the player and the
//!   seeded pickups, `reset_match_state` capture, the per-rep
//!   warm-up ticks, and teleporting the player onto the collectible
//!   cluster between phases. The per-tick driver (`apply_tick_input`,
//!   `set_manual_clock`) is also preparation: only `App::update()` is
//!   inside the timer.
//! - **Simulation** (the reported samples): one timed `App::update()`
//!   per sample — stationary *scan* ticks with every pickup present
//!   and none collected, plus one *collect* tick per rep (despawn +
//!   burst spawn + match recount included).
//!
//! Protocol (bounded, no leaks: a fresh `App` per rep, dropped after
//! [`MEASURED_REPS`] measured reps per object count, on top of
//! [`WARMUP_REPS`] discarded reps; [`WARMUP_TICKS_PER_REP`] empty-history
//! ticks per rep are discarded before sampling):
//!
//! - Rules: current 60 Hz version (`sim-rules-v2-60hz`, tick 1/60 s),
//!   so the relative sweep is active under the strict
//!   [`CONTACT_EDGE_POLICY`] (TASK-646).
//! - Seed [`SEED`] (xorshift64* below, documented here, no RNG
//!   dependency): the first [`COLLECTIBLES`] pickups sit exactly on
//!   the collection pose `(0, 0)`; every other pickup is seeded with
//!   `|x| in [1000, 10000)`, so at neither player pose can it be
//!   collected by endpoint or sweep. The collectible count is fixed
//!   across object counts, so the scan delta between 0/100/1000 is
//!   attributable to scanning/history maintenance, while the collect
//!   tick additionally carries the constant burst cost.
//! - Functional identity (AC1/AC2): every rep predicts the collected
//!   count with the isolated pure geometry (point rule + relative
//!   sweep over the same poses/segment the production system sees)
//!   and asserts full-system collected == predicted, `MatchState`
//!   score == predicted, and bursts == `BURST_FRAGMENTS * predicted`.
//!   Reps whose functional tuple differs from the first rep abort
//!   the measurement instead of being averaged into it.
//! - Allocations per tick: a std-only counting `GlobalAlloc` (no new
//!   dependency) snapshots alloc/alloc-zero calls and requested
//!   bytes immediately around each timed `App::update()`. Run with
//!   the exact filter and `--test-threads=1` so no other test
//!   allocates inside a sample window.
//! - Percentiles are nearest-rank over the pooled per-tick samples.
//! - Release only: debug-profile numbers are printed with an
//!   incompatibility warning and must never be compared with the
//!   release baseline (AC2). Wall-clock measurement stays behind
//!   `#[ignore]` so the fast suite never pays for it; the un-timed
//!   functional twin below pins the same scenario in the fast suite.
//!
//! Run (exact command):
//! `bld rust cargo test --release -p gameplay-runtime --test pickup_cost_measurement -- --ignored --exact --nocapture --test-threads=1 measure_full_pickup_system_cost`

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use gameplay_runtime::collision::{CONTACT_EDGE_POLICY, PICKUP_HITBOX_HALF};
use gameplay_runtime::{
    BURST_FRAGMENTS, MatchState, Pickup, PickupBurst, PlayerController, TickInput,
    add_manual_update_stack, apply_tick_input, reset_match_state, set_manual_clock,
};

// ── Allocation instrumentation (std only, no new dependency) ──────

static ALLOC_CALLS: AtomicU64 = AtomicU64::new(0);
static ALLOC_BYTES: AtomicU64 = AtomicU64::new(0);

struct CountingAllocator;

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOC_CALLS.fetch_add(1, Ordering::Relaxed);
        ALLOC_BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        ALLOC_CALLS.fetch_add(1, Ordering::Relaxed);
        ALLOC_BYTES.fetch_add(layout.size() as u64, Ordering::Relaxed);
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL_ALLOCATOR: CountingAllocator = CountingAllocator;

fn alloc_snapshot() -> (u64, u64) {
    (
        ALLOC_CALLS.load(Ordering::Relaxed),
        ALLOC_BYTES.load(Ordering::Relaxed),
    )
}

// ── Seeded scenario (preparation is identical for every rep) ──────

/// Documented placement seed (TASK-650 AC1): every rep of every
/// object count regenerates the same world from this seed.
const SEED: u64 = 0x6500_17A5_EED0_0001;
/// Pickups placed exactly on the collection pose, fixed across
/// object counts (see the module docs).
const COLLECTIBLES: usize = 10;
/// Player pose for warm-up/scan ticks: 100 px west of the cluster,
/// outside the 16 px hitbox, so scan ticks collect nothing.
const SCAN_PLAYER_X: f32 = -100.0;
const WARMUP_TICKS_PER_REP: usize = 3;
const SCAN_TICKS_PER_REP: usize = 10;
const WARMUP_REPS: usize = 2;
const MEASURED_REPS: usize = 30;
const OBJECT_COUNTS: [usize; 3] = [0, 100, 1000];

fn tick_dt() -> Duration {
    Duration::from_secs_f32(1.0 / 60.0)
}

/// xorshift64*: the only randomness in the harness, fully determined
/// by [`SEED`].
fn next_u64(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x.wrapping_mul(0x2545_F491_4F6C_DD1D)
}

/// Seeded pickup positions: [`COLLECTIBLES`] on the collection pose,
/// the rest far away (`|x| >= 1000`, never collectable from either
/// player pose, by endpoint or by sweep).
fn seeded_positions(n: usize) -> Vec<(f32, f32)> {
    let collectibles = n.min(COLLECTIBLES);
    let mut state = SEED;
    let mut positions = Vec::with_capacity(n);
    for _ in 0..collectibles {
        positions.push((0.0, 0.0));
    }
    for _ in collectibles..n {
        let x_mag = 1000.0 + (next_u64(&mut state) % 9000) as f32;
        let x_sign = if next_u64(&mut state).is_multiple_of(2) {
            -1.0
        } else {
            1.0
        };
        let y = (next_u64(&mut state) % 10001) as f32 - 5000.0;
        positions.push((x_sign * x_mag, y));
    }
    positions
}

/// Isolated-geometry prediction (the TASK-636 measurement's rules,
/// no Bevy): would the production pickup system collect this pickup
/// from the scan pose (stationary ticks), or from the collection
/// pose after the teleport step (endpoint, or relative sweep from
/// the scan pose)?
fn predicted_collected(positions: &[(f32, f32)]) -> usize {
    let half = (PICKUP_HITBOX_HALF, PICKUP_HITBOX_HALF);
    positions
        .iter()
        .filter(|&&(x, y)| {
            let at_scan =
                CONTACT_EDGE_POLICY.point_within_box((SCAN_PLAYER_X - x).abs(), y.abs(), half);
            let scan_sweep = CONTACT_EDGE_POLICY.segment_crosses(
                (x - SCAN_PLAYER_X, y),
                (x - SCAN_PLAYER_X, y),
                half,
            );
            let at_collection = CONTACT_EDGE_POLICY.point_within_box(x.abs(), y.abs(), half);
            let teleport_sweep =
                CONTACT_EDGE_POLICY.segment_crosses((x - SCAN_PLAYER_X, y), (x, y), half);
            at_scan || scan_sweep || at_collection || teleport_sweep
        })
        .count()
}

// ── World builders and tick drivers ───────────────────────────────

fn build_seeded_app(n: usize) -> (App, Vec<(f32, f32)>, Entity) {
    let positions = seeded_positions(n);
    let mut app = App::new();
    add_manual_update_stack(&mut app, tick_dt(), true);
    app.update(); // empty-world warm-up: schedule/resource init
    let world = app.world_mut();
    let player = world
        .spawn((
            Name::new("Player"),
            Transform::from_translation(Vec3::new(SCAN_PLAYER_X, 0.0, 0.0)),
            PlayerController::default(),
        ))
        .id();
    for &(x, y) in &positions {
        world.spawn((
            Name::new("Pickup"),
            Transform::from_translation(Vec3::new(x, y, 0.0)),
            Sprite::default(),
            Pickup,
        ));
    }
    reset_match_state(app.world_mut());
    (app, positions, player)
}

/// One untimed driver tick (preparation + sim, no clock reading):
/// the fast-suite twin uses only this path.
fn tick_once(app: &mut App) {
    apply_tick_input(app.world_mut(), &TickInput::NONE);
    set_manual_clock(app.world_mut(), tick_dt());
    app.update();
}

#[derive(Debug, Clone, Copy)]
struct TickSample {
    elapsed: Duration,
    alloc_calls: u64,
    alloc_bytes: u64,
}

/// One timed tick: driver prep stays outside the timer and outside
/// the allocation snapshot window; only `App::update()` is measured.
fn tick_timed(app: &mut App) -> TickSample {
    apply_tick_input(app.world_mut(), &TickInput::NONE);
    set_manual_clock(app.world_mut(), tick_dt());
    let (calls0, bytes0) = alloc_snapshot();
    let start = Instant::now();
    app.update();
    let elapsed = start.elapsed();
    let (calls1, bytes1) = alloc_snapshot();
    TickSample {
        elapsed,
        alloc_calls: calls1 - calls0,
        alloc_bytes: bytes1 - bytes0,
    }
}

fn pickup_count(app: &App) -> usize {
    let world = app.world();
    world
        .iter_entities()
        .filter(|e| world.get::<Pickup>(e.id()).is_some())
        .count()
}

fn burst_count(app: &App) -> usize {
    let world = app.world();
    world
        .iter_entities()
        .filter(|e| world.get::<PickupBurst>(e.id()).is_some())
        .count()
}

fn score(app: &App) -> u32 {
    app.world().resource::<MatchState>().score
}

fn total_pickups(app: &App) -> u32 {
    app.world().resource::<MatchState>().total_pickups
}

// ── One seeded scenario run (shared by the fast twin and the bench) ──

#[derive(Debug, Clone)]
struct ScenarioRun {
    predicted: usize,
    collected: usize,
    score: u32,
    bursts: usize,
    remaining: usize,
    prep: Option<Duration>,
    scan: Vec<TickSample>,
    collect: Option<TickSample>,
}

impl ScenarioRun {
    /// The functional tuple AC2 compares before any timing is trusted.
    fn functional(&self) -> (usize, usize, u32, usize, usize) {
        (
            self.predicted,
            self.collected,
            self.score,
            self.bursts,
            self.remaining,
        )
    }
}

/// Build the seeded world (preparation), run warm-up + scan ticks,
/// teleport onto the cluster (preparation), run the collect tick,
/// and assert the full-system result equals the isolated-geometry
/// prediction. With `measure`, preparation is timed separately and
/// every sim tick after warm-up yields a [`TickSample`].
fn run_scenario(n: usize, measure: bool) -> ScenarioRun {
    let prep_start = measure.then(Instant::now);
    let (mut app, positions, player) = build_seeded_app(n);
    let prep = prep_start.map(|t| t.elapsed());
    assert_eq!(
        total_pickups(&app),
        n as u32,
        "preparation must count every seeded pickup (n={n})"
    );

    for _ in 0..WARMUP_TICKS_PER_REP {
        tick_once(&mut app);
    }
    assert_eq!(pickup_count(&app), n, "scan pose collects nothing (n={n})");
    assert_eq!(score(&app), 0, "score stays zero during scan (n={n})");

    let mut scan = Vec::new();
    for _ in 0..SCAN_TICKS_PER_REP {
        if measure {
            scan.push(tick_timed(&mut app));
        } else {
            tick_once(&mut app);
        }
    }
    assert_eq!(
        pickup_count(&app),
        n,
        "stationary scan ticks must collect nothing (n={n})"
    );

    // Preparation between phases (never inside a timer): step the
    // player onto the collectible cluster at the origin.
    app.world_mut()
        .get_mut::<Transform>(player)
        .expect("player alive")
        .translation = Vec3::ZERO;

    let collect = if measure {
        Some(tick_timed(&mut app))
    } else {
        tick_once(&mut app);
        None
    };

    let remaining = pickup_count(&app);
    let collected = n - remaining;
    let score = score(&app);
    let bursts = burst_count(&app);
    let predicted = predicted_collected(&positions);
    assert_eq!(
        collected, predicted,
        "full-system collected must equal isolated geometry (n={n})"
    );
    assert_eq!(
        score as usize, predicted,
        "MatchState score must equal isolated-geometry pickups (n={n})"
    );
    assert_eq!(
        bursts,
        predicted * BURST_FRAGMENTS,
        "one burst per collected pickup (n={n})"
    );

    ScenarioRun {
        predicted,
        collected,
        score,
        bursts,
        remaining,
        prep,
        scan,
        collect,
    }
}

// ── Nearest-rank percentiles ──────────────────────────────────────

fn nearest_rank_index(len: usize, pct: usize) -> usize {
    assert!(len > 0, "percentile of an empty sample set");
    ((pct * len).div_ceil(100)).clamp(1, len) - 1
}

fn percentile_duration(samples: &[Duration], pct: usize) -> Duration {
    let mut sorted = samples.to_vec();
    sorted.sort();
    sorted[nearest_rank_index(sorted.len(), pct)]
}

fn percentile_u64(samples: &[u64], pct: usize) -> u64 {
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    sorted[nearest_rank_index(sorted.len(), pct)]
}

fn us(d: Duration) -> f64 {
    d.as_nanos() as f64 / 1000.0
}

// ── Fast-suite functional twin (no clock anywhere) ────────────────

/// TASK-650 (AC1, fast twin): the same seeded scenario the bench
/// times, driven once with no timing at all — the full system must
/// collect exactly what the isolated geometry predicts, and the
/// score must equal that count. The clock lives only in the
/// `#[ignore]`d measurement below (AC2).
#[test]
fn seeded_pickup_scenario_matches_isolated_geometry() {
    let run = run_scenario(37, false);
    assert_eq!(run.predicted, COLLECTIBLES);
    assert_eq!(run.collected, COLLECTIBLES);
    assert_eq!(run.score as usize, COLLECTIBLES);
    assert_eq!(run.bursts, COLLECTIBLES * BURST_FRAGMENTS);
    assert_eq!(run.remaining, 37 - COLLECTIBLES);
}

// ── Wall-clock measurement (release, ignored by the fast suite) ───

/// TASK-650: measure the full pickup system at 0/100/1000 objects.
/// See the module docs for the protocol and the exact run command.
/// Numbers are printed, never gated: ratios under shared load are
/// evidence, not assertions (the functional tuple is asserted).
#[test]
#[ignore = "TASK-650 wall-clock measurement: run explicitly in release (see module docs)"]
fn measure_full_pickup_system_cost() {
    let profile = if cfg!(debug_assertions) {
        "debug-INCOMPATIBLE(do-not-compare-with-release-baseline)"
    } else {
        "release"
    };
    eprintln!(
        "TASK650_HEADER profile={profile} seed=0x{SEED:016X} rules=sim-rules-v2-60hz \
         tick_dt=1/60s warmup_reps={WARMUP_REPS} measured_reps={MEASURED_REPS} \
         warmup_ticks_per_rep={WARMUP_TICKS_PER_REP} scan_ticks_per_rep={SCAN_TICKS_PER_REP} \
         collectibles_fixed={COLLECTIBLES} percentile=nearest-rank \
         alloc_instrument=counting-global-alloc(std-only)"
    );

    for &n in &OBJECT_COUNTS {
        for _ in 0..WARMUP_REPS {
            let _ = run_scenario(n, true); // discarded warm-up rep
        }

        let mut reference: Option<ScenarioRun> = None;
        let mut preps: Vec<Duration> = Vec::new();
        let mut scan: Vec<TickSample> = Vec::new();
        let mut collect: Vec<TickSample> = Vec::new();
        for _ in 0..MEASURED_REPS {
            let run = run_scenario(n, true);
            // AC2: a rep with a different functional result is never
            // averaged into the baseline — abort instead.
            match &reference {
                None => reference = Some(run.clone()),
                Some(first) => assert_eq!(
                    run.functional(),
                    first.functional(),
                    "functional drift across reps at n={n}: timings would be incomparable"
                ),
            }
            preps.push(run.prep.expect("measured rep carries prep time"));
            scan.extend(run.scan);
            collect.push(run.collect.expect("measured rep carries collect tick"));
        }
        let reference = reference.expect("at least one measured rep");

        let scan_us: Vec<Duration> = scan.iter().map(|s| s.elapsed).collect();
        let collect_us: Vec<Duration> = collect.iter().map(|s| s.elapsed).collect();
        let scan_calls: Vec<u64> = scan.iter().map(|s| s.alloc_calls).collect();
        let scan_bytes: Vec<u64> = scan.iter().map(|s| s.alloc_bytes).collect();
        let collect_calls: Vec<u64> = collect.iter().map(|s| s.alloc_calls).collect();
        let collect_bytes: Vec<u64> = collect.iter().map(|s| s.alloc_bytes).collect();

        eprintln!(
            "TASK650_PICKUP_COST n={n} \
             prep_samples={} prep_p50_us={:.1} \
             scan_samples={} scan_p50_us={:.1} scan_p95_us={:.1} \
             scan_alloc_calls_p50={} scan_alloc_calls_p95={} \
             scan_alloc_bytes_p50={} scan_alloc_bytes_p95={} \
             collect_samples={} collect_p50_us={:.1} collect_p95_us={:.1} \
             collect_alloc_calls_p50={} collect_alloc_calls_p95={} \
             collect_alloc_bytes_p50={} collect_alloc_bytes_p95={} \
             predicted={} collected={} score={} bursts={} remaining={}",
            preps.len(),
            us(percentile_duration(&preps, 50)),
            scan.len(),
            us(percentile_duration(&scan_us, 50)),
            us(percentile_duration(&scan_us, 95)),
            percentile_u64(&scan_calls, 50),
            percentile_u64(&scan_calls, 95),
            percentile_u64(&scan_bytes, 50),
            percentile_u64(&scan_bytes, 95),
            collect.len(),
            us(percentile_duration(&collect_us, 50)),
            us(percentile_duration(&collect_us, 95)),
            percentile_u64(&collect_calls, 50),
            percentile_u64(&collect_calls, 95),
            percentile_u64(&collect_bytes, 50),
            percentile_u64(&collect_bytes, 95),
            reference.predicted,
            reference.collected,
            reference.score,
            reference.bursts,
            reference.remaining,
        );
    }
}
