//! TASK-651 (R24-17b): latency of inspection as the recorded
//! history grows — 60 and 3600 unitary advances with inspection,
//! in release, separating simulation, fingerprint and
//! serialization.
//!
//! Why this exists: `RuntimeService::snapshot_json`
//! (`crates/editor-bevy/src/runtime_service.rs`, the anchor named
//! by the card) recomputes `inputs_hash(runner.inputs())` on
//! every snapshot — for `runtime.step` results and for
//! `runtime.inspect` alike. `inputs_hash`
//! (`examples-bevy-harness/src/observability.rs`) frames the tick
//! count and then hashes one byte per recorded input, so each
//! inspection (and each unitary step, which returns a snapshot)
//! walks the whole tape: O(history) per call, O(history^2) over a
//! unitary build. Whether observation dominates an interactive
//! session is exactly what TASK-654 (the summarized snapshot)
//! must compare against, so this file is the reusable baseline
//! case: same constants, same script, new summary mode later.
//!
//! Phases (timed separately; preparation is never inside a
//! sample):
//!
//! - **Preparation** (timed apart, reported only): writing the
//!   scene temp dir (once per run), building the `App`/launching
//!   the service session, building the pure-simulation twin
//!   runner, pre-building every step's params, and the discarded
//!   warm-up ticks/inspects/fingerprints per rep.
//! - **Simulation, pure** (`sim_pure_*`): `HeadlessRunner::tick`
//!   over the script on a twin runner built from the same scene
//!   — no snapshot, no fingerprint. Per-tick samples exclude the
//!   first [`WARMUP_TICKS_PER_REP`] ticks of each rep (TASK-650
//!   protocol); the whole-loop total is reported as `sim_build`.
//! - **Unitary advances with inspection** (`unitary_build_*`):
//!   one `runtime.step {ticks: 1}` dispatch per tick through
//!   `RuntimeService` (the sonda pattern), each returning a
//!   snapshot. This is the production path whose snapshot
//!   recomputes the fingerprint at every step: entries walked
//!   for the fingerprint over the build are `1 + 2 + … + n =
//!   n(n+1)/2`, reported as `unitary_build_entries`.
//! - **Fingerprint** (`fingerprint_*`): `inputs_hash(&script[..n])`
//!   timed standalone — the exact function `snapshot_json`
//!   calls, over the harness-known tape (the runner's recorded
//!   inputs are asserted equal to that prefix). Entries walked
//!   per call: `n` (`fingerprint_entries_per_call`).
//! - **Inspection total** (`inspect_*`): `runtime.inspect`
//!   dispatch on the frozen history (snapshot + metrics +
//!   fingerprint + `Value` construction, dispatcher `call_cost`
//!   accounting aside — TASK-653 read-only path).
//! - **Serialization** (`serial_*`): `serde_json::to_string` of
//!   one inspection `Value`, repeated verbatim; byte length is
//!   part of the functional tuple.
//!
//! Protocol (TASK-650 pattern, bounded — fresh service/runner
//! per rep, dropped after the rep; nothing accumulates):
//!
//! - Warm-up: [`WARMUP_REPS`] full discarded reps per history
//!   size, then, per measured rep, [`WARMUP_TICKS_PER_REP`]
//!   discarded sim ticks and [`WARMUP_INSPECTS_PER_REP`] discarded
//!   inspects/fingerprints before sampling (TASK-650 used the
//!   same 2 warm-up reps and 3 warm-up ticks).
//! - Measured reps: [`MEASURED_REPS_60`] for the 60 case and
//!   [`MEASURED_REPS_3600`] for the 3600 case (the large history
//!   is built per rep, so its rep count is bounded to keep the
//!   run finite; pooled samples stay ≥100 per timed phase).
//!   Per rep: [`INSPECT_SAMPLES_PER_REP`] inspect, fingerprint
//!   and serialization samples.
//! - Percentiles are nearest-rank over the pooled samples
//!   (TASK-650 rule). Numbers are printed, never gated: ratios
//!   under shared load are evidence, not assertions.
//!
//! Constant case (AC1 — changing any of these invalidates the
//! comparison, AC2):
//!
//! - Seed [`SEED`] drives the script via xorshift64* (the
//!   TASK-650 generator, no RNG dependency): per tick,
//!   `left`=bit0, `right`=bit1, `jump`=bit2 of the next output.
//!   The 3600 script's first 60 entries are the 60 case (nested
//!   tapes, generated once and sliced).
//! - Scene: [`scene_doc`] — one `Player` entity
//!   (`editor.Name` + `editor.Transform2D` + `game.PlayerController`
//!   speed 200 / jump_force 400), no pickups, no goal.
//! - Final receipt (asserted identical on every rep, AC1):
//!   `inputs_hash` hex + `tick_count` + `revision` (== n: each
//!   unitary step executes one tick, so the TASK-647 confirm
//!   bumps once per step). The service snapshot hash, the twin
//!   runner hash and `inputs_hash(script)` must all agree.
//!   `run_id` is a per-launch correlation id and is deliberately
//!   excluded: it identifies the launch, not the tape (its digit
//!   count also makes the serialized byte length vary by a byte
//!   across reps, so `serial_bytes` is a within-rep invariant —
//!   same `Value`, same bytes — reported from the reference rep,
//!   never part of the cross-rep tuple).
//!
//! Release only: debug-profile numbers are printed with an
//! incompatibility warning and must never be compared with the
//! release baseline (AC2). Wall-clock measurement stays behind
//! `#[ignore]` so the fast suite (quick) never pays for it; the
//! un-timed twin below pins the same scenario without any clock.
//! TASK-654 (R24-05) reuses this exact case in summary mode:
//! after the full phase above (constants and protocol
//! unchanged), the same unitary build runs again per measured
//! rep with `summary: true` on every step/inspect, reported as
//! `TASK654_SUMMARY_COST` with zero fingerprint entries
//! visited; the final full receipt must still equal
//! `final_hash` and tick/revision above.
//!
//! Run (exact command):
//! `bld rust cargo test --release -p editor-bevy --test task651_inspect_cost_measurement -- --ignored --exact --nocapture --test-threads=1 measure_inspect_latency_growing_history`

use std::collections::BTreeMap;
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use editor_bevy::runtime_service::RuntimeService;
use examples_bevy_harness::{
    HeadlessOptions, HeadlessRunner, TickInput, inputs_hash, scene_asset_from_editor_scene_json,
};
use serde_json::{Map, Value, json};

// ── Constant case (AC1) ───────────────────────────────────────────

/// Documented script seed (TASK-651 AC1): the tape below is fully
/// determined by it; any other seed/scene/script is another case
/// and incomparable (AC2).
const SEED: u64 = 0x6510_17B5_0000_0001;
/// The two history sizes of the card: 60 and 3600 unitary advances.
const HISTORY_SIZES: [usize; 2] = [60, 3600];
const WARMUP_REPS: usize = 2;
const MEASURED_REPS_60: usize = 30;
const MEASURED_REPS_3600: usize = 5;
/// Discarded sim ticks at the start of every rep (TASK-650: 3).
const WARMUP_TICKS_PER_REP: usize = 3;
/// Discarded inspects/fingerprints before sampling, per rep.
const WARMUP_INSPECTS_PER_REP: usize = 3;
const INSPECT_SAMPLES_PER_REP: usize = 20;
const FINGERPRINT_SAMPLES_PER_REP: usize = 20;
const SERIAL_SAMPLES_PER_REP: usize = 20;

fn measured_reps(n: usize) -> usize {
    if n <= 60 {
        MEASURED_REPS_60
    } else {
        MEASURED_REPS_3600
    }
}

/// xorshift64*: the only randomness in the harness, fully
/// determined by [`SEED`] (same generator as TASK-650).
fn next_u64(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x.wrapping_mul(0x2545_F491_4F6C_DD1D)
}

/// The constant tape: maximum-history length from [`SEED`];
/// history case `n` is its prefix `&script[..n]`.
fn script() -> Vec<TickInput> {
    let mut state = SEED;
    (0..HISTORY_SIZES[HISTORY_SIZES.len() - 1])
        .map(|_| {
            let bits = next_u64(&mut state);
            TickInput {
                left: bits & 1 == 1,
                right: bits & 2 == 2,
                jump: bits & 4 == 4,
            }
        })
        .collect()
}

/// The constant scene: one Player, no pickups/goal (same shape
/// the TASK-627/653 service tests launch).
fn scene_doc() -> Value {
    json!({
        "version": "0.1",
        "scene_id": "task651",
        "name": "Task651",
        "entities": [{
            "id": "player", "name": "Player", "components": [
                {"type_id": "editor.Name",
                 "values": {"name": "Player"}},
                {"type_id": "editor.Transform2D", "values": {
                    "translation": {"x": 0.0, "y": 0.0},
                    "rotation": 0.0,
                    "scale": {"x": 1.0, "y": 1.0}}},
                {"type_id": "game.PlayerController",
                 "values": {"speed": 200.0, "jump_force": 400.0}}
            ]
        }]
    })
}

// ── Temp project (preparation, once per run) ──────────────────────

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path =
            std::env::temp_dir().join(format!("bevy2d-651-{tag}-{}-{nanos}", std::process::id()));
        let scenes = path.join("scenes");
        std::fs::create_dir_all(&scenes).unwrap();
        std::fs::write(scenes.join("a.scene.json"), format!("{}\n", scene_doc())).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn params(value: Value) -> Map<String, Value> {
    value.as_object().expect("params object").clone()
}

fn input_value(input: &TickInput) -> Value {
    json!({ "left": input.left, "right": input.right, "jump": input.jump })
}

// ── One seeded scenario rep (shared by twin and bench) ────────────

#[derive(Debug, Clone)]
struct RepRun {
    /// The functional tuple AC1/AC2 compare before any timing is
    /// trusted: final receipt hash, tick count and revision.
    /// (`serial_bytes` is within-rep only: the per-launch
    /// `run_id` digit count can shift it by a byte across reps.)
    final_hash: String,
    tick_count: u64,
    revision: u64,
    serial_bytes: usize,
    prep: Option<Duration>,
    unitary_build: Option<Duration>,
    sim_build: Option<Duration>,
    sim_ticks: Vec<Duration>,
    fingerprint: Vec<Duration>,
    inspect: Vec<Duration>,
    serial: Vec<Duration>,
}

impl RepRun {
    fn functional(&self) -> (String, u64, u64) {
        (self.final_hash.clone(), self.tick_count, self.revision)
    }
}

/// Build the seeded world (preparation), advance `n` unitary
/// steps through the service, tick a pure-simulation twin, then
/// sample fingerprint / inspection / serialization on the frozen
/// history. With `measure`, preparation is timed apart and every
/// phase after warm-up yields samples; without it, no clock is
/// read anywhere (the fast twin drives exactly this path).
fn run_rep(dir: &Path, tape: &[TickInput], n: usize, measure: bool) -> RepRun {
    let script = &tape[..n];
    let expected_hash = inputs_hash(script);

    let prep_start = measure.then(Instant::now);
    let mut service = RuntimeService::new(Some(dir.to_path_buf()));
    let launched = service
        .dispatch_method(
            "runtime.launch",
            &params(json!({ "path": "scenes/a.scene.json" })),
        )
        .expect("launch");
    let session_id = launched["session_id"]
        .as_str()
        .expect("session id")
        .to_string();
    let prep = prep_start.map(|t| t.elapsed());

    // Unitary advances with inspection (production step path).
    // Params are pre-built here (preparation) so JSON building
    // stays outside the timed build region below.
    let step_maps: Vec<Map<String, Value>> = script
        .iter()
        .map(|input| {
            params(json!({
                "session_id": session_id,
                "ticks": 1,
                "input": input_value(input),
            }))
        })
        .collect();
    let build_start = measure.then(Instant::now);
    let mut last_snapshot_hash = String::new();
    for step in &step_maps {
        let result = service
            .dispatch_method("runtime.step", step)
            .expect("unitary step");
        last_snapshot_hash = result["snapshot"]["inputs_hash"]
            .as_str()
            .expect("snapshot inputs_hash")
            .to_string();
    }
    let unitary_build = build_start.map(|t| t.elapsed());
    assert_eq!(
        last_snapshot_hash, expected_hash,
        "service snapshot receipt must equal the constant tape hash (n={n})"
    );

    // Pure simulation twin: same scene, same tape, tick() only.
    let doc = scene_doc();
    let asset = scene_asset_from_editor_scene_json(&doc, "scenes/a.scene.json");
    let mut assets = BTreeMap::new();
    assets.insert("scenes/a.scene.json".to_string(), asset);
    let mut runner = HeadlessRunner::with_options(&assets, HeadlessOptions::default());
    let mut sim_ticks: Vec<Duration> = Vec::new();
    let sim_start = measure.then(Instant::now);
    for (i, input) in script.iter().enumerate() {
        if measure && i >= WARMUP_TICKS_PER_REP {
            let t0 = Instant::now();
            runner.tick(*input);
            sim_ticks.push(t0.elapsed());
        } else {
            runner.tick(*input);
        }
    }
    let sim_build = sim_start.map(|t| t.elapsed());
    assert_eq!(
        runner.tick_count(),
        n as u64,
        "twin must execute the whole tape (n={n})"
    );
    assert_eq!(
        inputs_hash(runner.inputs()),
        expected_hash,
        "twin receipt must equal the constant tape hash (n={n})"
    );
    drop(runner);
    drop(assets);

    // Frozen-history sampling: fingerprint, inspection, wire bytes.
    let mut fingerprint: Vec<Duration> = Vec::new();
    let mut inspect: Vec<Duration> = Vec::new();
    let mut serial: Vec<Duration> = Vec::new();
    let mut serial_bytes = 0usize;
    let mut inspected: Option<Value> = None;

    // Discarded warm-up on the frozen history (never sampled).
    for _ in 0..WARMUP_INSPECTS_PER_REP {
        black_box(inputs_hash(script));
        let warm = service
            .dispatch_method(
                "runtime.inspect",
                &params(json!({ "session_id": session_id })),
            )
            .expect("warm-up inspect");
        black_box(&warm);
    }

    if measure {
        for _ in 0..FINGERPRINT_SAMPLES_PER_REP {
            let t0 = Instant::now();
            let hash = black_box(inputs_hash(script));
            fingerprint.push(t0.elapsed());
            assert_eq!(hash, expected_hash);
        }
        for _ in 0..INSPECT_SAMPLES_PER_REP {
            let inspect_params = params(json!({ "session_id": session_id }));
            let t0 = Instant::now();
            let value = service
                .dispatch_method("runtime.inspect", &inspect_params)
                .expect("inspect");
            inspect.push(t0.elapsed());
            black_box(&value);
            assert_eq!(
                value["inputs_hash"].as_str().expect("inspect hash"),
                expected_hash.as_str(),
                "every inspection must report the constant receipt (n={n})"
            );
            assert_eq!(value["tick_count"].as_u64(), Some(n as u64));
            assert_eq!(value["revision"].as_u64(), Some(n as u64));
            inspected = Some(value);
        }
        let value = inspected.expect("measured inspect");
        for _ in 0..SERIAL_SAMPLES_PER_REP {
            let t0 = Instant::now();
            let text = black_box(serde_json::to_string(&value).expect("serialize inspect"));
            serial.push(t0.elapsed());
            if serial_bytes == 0 {
                serial_bytes = text.len();
            } else {
                assert_eq!(text.len(), serial_bytes, "same Value, same wire bytes");
            }
        }
    } else {
        let value = service
            .dispatch_method(
                "runtime.inspect",
                &params(json!({ "session_id": session_id })),
            )
            .expect("inspect");
        assert_eq!(
            value["inputs_hash"].as_str().expect("inspect hash"),
            expected_hash.as_str()
        );
        assert_eq!(value["tick_count"].as_u64(), Some(n as u64));
        assert_eq!(value["revision"].as_u64(), Some(n as u64));
        let text = serde_json::to_string(&value).expect("serialize inspect");
        serial_bytes = text.len();
        let parsed: Value = serde_json::from_str(&text).expect("inspect round-trips");
        assert_eq!(parsed["inputs_hash"], value["inputs_hash"]);
    }

    RepRun {
        final_hash: expected_hash,
        tick_count: n as u64,
        revision: n as u64,
        serial_bytes,
        prep,
        unitary_build,
        sim_build,
        sim_ticks,
        fingerprint,
        inspect,
        serial,
    }
}

/// TASK-654 (R24-05) summary phase: the same unitary build as
/// [`run_rep`] but with `summary: true` on every step and
/// inspect — no snapshot recomputes the fingerprint. Asserts
/// the summary contract per call (null hash, unverified, zero
/// entries visited) and that the closing full inspection over
/// the same tape still yields the constant receipt. Returns
/// the timed build, the summary-inspect samples and the final
/// full hash (`tick_count`/`revision` asserted == `n` inside).
fn run_rep_summarized(
    dir: &Path,
    tape: &[TickInput],
    n: usize,
) -> (Duration, Vec<Duration>, String) {
    let script = &tape[..n];
    let expected_hash = inputs_hash(script);
    let mut service = RuntimeService::new(Some(dir.to_path_buf()));
    let launched = service
        .dispatch_method(
            "runtime.launch",
            &params(json!({ "path": "scenes/a.scene.json" })),
        )
        .expect("launch");
    let session_id = launched["session_id"]
        .as_str()
        .expect("session id")
        .to_string();
    let step_maps: Vec<Map<String, Value>> = script
        .iter()
        .map(|input| {
            params(json!({
                "session_id": session_id,
                "ticks": 1,
                "input": input_value(input),
                "summary": true,
            }))
        })
        .collect();
    let build_start = Instant::now();
    for step in &step_maps {
        let result = service
            .dispatch_method("runtime.step", step)
            .expect("summarized unitary step");
        let snapshot = &result["snapshot"];
        assert_eq!(snapshot["inputs_hash"], Value::Null, "{snapshot}");
        assert_eq!(snapshot["inputs_hash_verified"], json!(false), "{snapshot}");
        assert_eq!(
            snapshot["inputs_hash_entries_visited"],
            json!(0),
            "{snapshot}"
        );
    }
    let unitary_build = build_start.elapsed();

    let full = service
        .dispatch_method(
            "runtime.inspect",
            &params(json!({ "session_id": session_id })),
        )
        .expect("closing full inspect");
    assert_eq!(
        full["inputs_hash"].as_str(),
        Some(expected_hash.as_str()),
        "summary build must land on the same tape (n={n})"
    );
    assert_eq!(full["tick_count"].as_u64(), Some(n as u64));
    assert_eq!(full["revision"].as_u64(), Some(n as u64));

    for _ in 0..WARMUP_INSPECTS_PER_REP {
        let warm = service
            .dispatch_method(
                "runtime.inspect",
                &params(json!({ "session_id": session_id, "summary": true })),
            )
            .expect("warm-up summary inspect");
        black_box(&warm);
    }
    let mut inspect_samples: Vec<Duration> = Vec::new();
    for _ in 0..INSPECT_SAMPLES_PER_REP {
        let inspect_params = params(json!({
            "session_id": session_id,
            "summary": true,
        }));
        let t0 = Instant::now();
        let value = service
            .dispatch_method("runtime.inspect", &inspect_params)
            .expect("summary inspect");
        inspect_samples.push(t0.elapsed());
        black_box(&value);
        assert_eq!(value["inputs_hash"], Value::Null, "{value}");
        assert_eq!(value["inputs_hash_entries_visited"], json!(0), "{value}");
    }
    (unitary_build, inspect_samples, expected_hash)
}

// ── Nearest-rank percentiles (TASK-650 rule) ──────────────────────

fn nearest_rank_index(len: usize, pct: usize) -> usize {
    assert!(len > 0, "percentile of an empty sample set");
    ((pct * len).div_ceil(100)).clamp(1, len) - 1
}

fn percentile_duration(samples: &[Duration], pct: usize) -> Duration {
    let mut sorted = samples.to_vec();
    sorted.sort();
    sorted[nearest_rank_index(sorted.len(), pct)]
}

fn us(d: Duration) -> f64 {
    d.as_nanos() as f64 / 1000.0
}

// ── Fast-suite functional twin (no clock anywhere) ────────────────

/// TASK-651 (AC1, fast twin): the same constant case the bench
/// times, driven once with no timing at all — service snapshot,
/// twin runner and `inputs_hash(script)` must agree on the final
/// receipt, two inspections must observe the same receipt (only
/// the dispatcher's `call_cost` advances, TASK-653), the wire
/// round-trip must preserve the hash, and mutating the last tape
/// entry must change the receipt. The clock lives only in the
/// `#[ignore]`d measurement below (AC2).
#[test]
fn seeded_inspect_scenario_receipt_is_constant() {
    let project = TempDir::new("twin");
    let dir = project.0.clone();
    let tape = script();
    let n = HISTORY_SIZES[0];
    let run = run_rep(&dir, &tape, n, false);
    assert_eq!(run.tick_count, n as u64);
    assert_eq!(run.revision, n as u64);
    assert_eq!(run.final_hash, inputs_hash(&tape[..n]));
    assert!(run.serial_bytes > 0);

    // Changing the last input changes the receipt (the property
    // TASK-654's summary must preserve, never stale).
    let mut mutated = tape[..n].to_vec();
    let last = mutated.last_mut().expect("non-empty tape");
    *last = TickInput {
        left: !last.left,
        right: last.right,
        jump: last.jump,
    };
    assert_ne!(inputs_hash(&mutated), run.final_hash);

    // Read-only stability on a fresh session over the same tape:
    // same hash/tick/revision, call accounting +1 (TASK-653).
    let mut service = RuntimeService::new(Some(dir.clone()));
    let session_id = service
        .dispatch_method(
            "runtime.launch",
            &params(json!({ "path": "scenes/a.scene.json" })),
        )
        .expect("launch")["session_id"]
        .as_str()
        .expect("session id")
        .to_string();
    for input in &tape[..n] {
        service
            .dispatch_method(
                "runtime.step",
                &params(json!({
                    "session_id": session_id,
                    "ticks": 1,
                    "input": input_value(input),
                })),
            )
            .expect("unitary step");
    }
    let inspect_params = params(json!({ "session_id": session_id }));
    let first = service
        .dispatch_method("runtime.inspect", &inspect_params)
        .expect("first inspect");
    let second = service
        .dispatch_method("runtime.inspect", &inspect_params)
        .expect("second inspect");
    assert_eq!(first["inputs_hash"].as_str(), Some(run.final_hash.as_str()));
    assert_eq!(second["inputs_hash"], first["inputs_hash"]);
    assert_eq!(second["tick_count"], first["tick_count"]);
    assert_eq!(second["revision"], first["revision"]);
    assert_eq!(
        second["call_cost"]["calls"].as_u64().unwrap(),
        first["call_cost"]["calls"].as_u64().unwrap() + 1
    );
}

// ── Wall-clock measurement (release, ignored by the fast suite) ───

/// TASK-651: measure inspection latency at 60 and 3600 unitary
/// advances, separating simulation, fingerprint and
/// serialization. See the module docs for the protocol, the
/// constant case and the exact run command. Numbers are printed,
/// never gated (the functional tuple is asserted).
#[test]
#[ignore = "TASK-651 wall-clock measurement: run explicitly in release (see module docs)"]
fn measure_inspect_latency_growing_history() {
    let profile = if cfg!(debug_assertions) {
        "debug-INCOMPATIBLE(do-not-compare-with-release-baseline)"
    } else {
        "release"
    };
    let project = TempDir::new("bench");
    let dir = project.0.clone();
    let tape = script();
    eprintln!(
        "TASK651_HEADER profile={profile} seed=0x{SEED:016X} \
         script=xorshift64*(left=bit0,right=bit1,jump=bit2) scene=task651-single-player \
         warmup_reps={WARMUP_REPS} measured_reps_60={MEASURED_REPS_60} \
         measured_reps_3600={MEASURED_REPS_3600} warmup_ticks_per_rep={WARMUP_TICKS_PER_REP} \
         warmup_inspects_per_rep={WARMUP_INSPECTS_PER_REP} \
         inspect_per_rep={INSPECT_SAMPLES_PER_REP} fingerprint_per_rep={FINGERPRINT_SAMPLES_PER_REP} \
         serial_per_rep={SERIAL_SAMPLES_PER_REP} percentile=nearest-rank"
    );

    for &n in &HISTORY_SIZES {
        for _ in 0..WARMUP_REPS {
            let _ = run_rep(&dir, &tape, n, true); // discarded warm-up rep
        }

        let reps = measured_reps(n);
        let mut reference: Option<RepRun> = None;
        let mut preps: Vec<Duration> = Vec::new();
        let mut unitary: Vec<Duration> = Vec::new();
        let mut sim_builds: Vec<Duration> = Vec::new();
        let mut sim_ticks: Vec<Duration> = Vec::new();
        let mut fingerprint: Vec<Duration> = Vec::new();
        let mut inspect: Vec<Duration> = Vec::new();
        let mut serial: Vec<Duration> = Vec::new();
        for _ in 0..reps {
            let run = run_rep(&dir, &tape, n, true);
            // AC2: a rep with a different functional receipt is
            // never averaged into the baseline — abort instead.
            match &reference {
                None => reference = Some(run.clone()),
                Some(first) => assert_eq!(
                    run.functional(),
                    first.functional(),
                    "receipt drift across reps at n={n}: timings would be incomparable"
                ),
            }
            preps.push(run.prep.expect("measured rep carries prep time"));
            unitary.push(run.unitary_build.expect("measured rep carries build"));
            sim_builds.push(run.sim_build.expect("measured rep carries sim build"));
            sim_ticks.extend(run.sim_ticks);
            fingerprint.extend(run.fingerprint);
            inspect.extend(run.inspect);
            serial.extend(run.serial);
        }
        let reference = reference.expect("at least one measured rep");
        let unitary_build_entries = (n as u64) * (n as u64 + 1) / 2;

        eprintln!(
            "TASK651_INSPECT_COST n={n} \
             prep_samples={} prep_p50_us={:.1} \
             unitary_build_samples={} unitary_build_p50_us={:.1} unitary_build_p95_us={:.1} \
             unitary_build_entries={unitary_build_entries} \
             sim_build_samples={} sim_build_p50_us={:.1} sim_build_p95_us={:.1} \
             sim_tick_samples={} sim_pure_p50_us={:.1} sim_pure_p95_us={:.1} \
             fingerprint_samples={} fingerprint_p50_us={:.1} fingerprint_p95_us={:.1} \
             fingerprint_entries_per_call={n} \
             inspect_samples={} inspect_p50_us={:.1} inspect_p95_us={:.1} \
             serial_samples={} serial_p50_us={:.1} serial_p95_us={:.1} serial_bytes={} \
             final_hash={} tick_count={} revision={}",
            preps.len(),
            us(percentile_duration(&preps, 50)),
            unitary.len(),
            us(percentile_duration(&unitary, 50)),
            us(percentile_duration(&unitary, 95)),
            sim_builds.len(),
            us(percentile_duration(&sim_builds, 50)),
            us(percentile_duration(&sim_builds, 95)),
            sim_ticks.len(),
            us(percentile_duration(&sim_ticks, 50)),
            us(percentile_duration(&sim_ticks, 95)),
            fingerprint.len(),
            us(percentile_duration(&fingerprint, 50)),
            us(percentile_duration(&fingerprint, 95)),
            inspect.len(),
            us(percentile_duration(&inspect, 50)),
            us(percentile_duration(&inspect, 95)),
            serial.len(),
            us(percentile_duration(&serial, 50)),
            us(percentile_duration(&serial, 95)),
            reference.serial_bytes,
            reference.final_hash,
            reference.tick_count,
            reference.revision,
        );

        // TASK-654 (R24-05) summary phase (additive; the full
        // protocol above is unchanged): one discarded warm-up
        // summarized build, then the same measured-rep count
        // with the frequent unitary consumer in summary mode.
        // Zero fingerprint entries are visited per call; the
        // closing full receipt must equal the full-route
        // `final_hash` for the same tape.
        let _ = run_rep_summarized(&dir, &tape, n);
        let mut summary_builds: Vec<Duration> = Vec::new();
        let mut summary_inspects: Vec<Duration> = Vec::new();
        for _ in 0..reps {
            let (build, samples, final_hash) =
                run_rep_summarized(&dir, &tape, n);
            assert_eq!(
                final_hash, reference.final_hash,
                "summarized receipt drifted from the full route at n={n}"
            );
            summary_builds.push(build);
            summary_inspects.extend(samples);
        }
        eprintln!(
            "TASK654_SUMMARY_COST n={n} \
             unitary_build_samples={} unitary_build_p50_us={:.1} unitary_build_p95_us={:.1} \
             unitary_build_entries=0 \
             inspect_samples={} inspect_summary_p50_us={:.1} inspect_summary_p95_us={:.1} \
             inspect_entries_per_call=0 \
             final_hash={} tick_count={} revision={}",
            summary_builds.len(),
            us(percentile_duration(&summary_builds, 50)),
            us(percentile_duration(&summary_builds, 95)),
            summary_inspects.len(),
            us(percentile_duration(&summary_inspects, 50)),
            us(percentile_duration(&summary_inspects, 95)),
            reference.final_hash,
            reference.tick_count,
            reference.revision,
        );
    }
}
