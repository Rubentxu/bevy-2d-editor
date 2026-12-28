//! TASK-734 (R26 b25) — compiled logic plan reuse.
//!
//! The evaluator used to rebuild the graph dialect (adjacency +
//! endpoints), re-run Kahn, re-validate executors and re-scan every
//! edge per node on *every* evaluation, i.e. once per actor per
//! tick. The compiled plan (topological order + typed input/output
//! slots) is now cached per asset keyed by
//! `(asset_id, version, registry generation)` and invalidated when
//! the asset is re-registered (edition) — these tests pin the
//! invalidation, the diagnostics precedence and the version check
//! through the cache, and the ignored benchmark measures the
//! 100-actor / common-graph tick cost before/after.

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use editor_bevy::logic_evaluator::{
    LogicError, evaluate_logic_binding_headless, register_logic_graph, reset_headless_logic_state,
};
use editor_bevy::logic_graph::{
    LogicEdge, LogicGraphAsset, LogicNode, LogicNodeRole, NodeId, NodeTypeId, PortId,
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

fn keys(names: &[&str]) -> HashSet<String> {
    names.iter().map(|n| n.to_string()).collect()
}

fn node(id: &str, role: LogicNodeRole, node_type_id: &str) -> LogicNode {
    LogicNode {
        node_id: NodeId::new(id),
        role,
        node_type_id: NodeTypeId::new(node_type_id),
        field_values: serde_json::json!({}),
        controller_id: None,
    }
}

fn edge(from: &str, from_port: &str, to: &str, to_port: &str) -> LogicEdge {
    LogicEdge {
        from_node: NodeId::new(from),
        from_port: PortId::new(from_port),
        to_node: NodeId::new(to),
        to_port: PortId::new(to_port),
    }
}

/// sensor.always -> actuator.set_velocity (speed 10 to the right):
/// acyclic, submits `velocity_x = 10.0` with sensor.always fired.
fn acyclic_asset(asset_id: &str, version: u32) -> LogicGraphAsset {
    let mut actuator = node("act", LogicNodeRole::Actuator, "actuator.set_velocity");
    actuator.field_values = serde_json::json!({ "direction": "right", "speed": 10.0 });
    LogicGraphAsset {
        asset_id: asset_id.to_string(),
        logical_path: asset_id.to_string(),
        version,
        nodes: vec![
            node("sensor", LogicNodeRole::Sensor, "sensor.always"),
            actuator,
        ],
        edges: vec![edge("sensor", "tick", "act", "trigger")],
        ..Default::default()
    }
}

/// Same id+version re-registered with a back edge: a 2-cycle.
fn cyclic_asset(asset_id: &str, version: u32) -> LogicGraphAsset {
    let mut asset = acyclic_asset(asset_id, version);
    asset.edges.push(edge("act", "value", "sensor", "tick"));
    asset
}

/// Unsupported actuator that also participates in a cycle: the
/// unsupported-node diagnostic must win over the cycle (historical
/// precedence preserved through the cache).
fn unsupported_cyclic_asset(asset_id: &str, version: u32) -> LogicGraphAsset {
    LogicGraphAsset {
        asset_id: asset_id.to_string(),
        logical_path: asset_id.to_string(),
        version,
        nodes: vec![
            node("sensor", LogicNodeRole::Sensor, "sensor.always"),
            node("bogus", LogicNodeRole::Actuator, "actuator.bogus_xyz"),
        ],
        edges: vec![
            edge("sensor", "tick", "bogus", "trigger"),
            edge("bogus", "value", "sensor", "tick"),
        ],
        ..Default::default()
    }
}

fn velocity_x(outputs: &[editor_bevy::actuator_bus::ActuatorOutput]) -> Option<f32> {
    outputs.iter().find_map(|o| {
        if o.field == "velocity_x" {
            if let editor_bevy::logic_evaluator::PortValue::Float(v) = &o.value {
                return Some(*v);
            }
        }
        None
    })
}

#[test]
fn reregister_same_id_and_version_invalidates_cached_plan() {
    fresh_session();
    reset_headless_logic_state();
    let entity = 734_001u64;

    register_logic_graph(acyclic_asset("test/task734/invalidate", 1));
    let ok = evaluate_logic_binding_headless("test/task734/invalidate", 1, entity, &keys(&[]))
        .expect("acyclic graph evaluates");
    assert_eq!(velocity_x(&ok), Some(10.0), "tick outputs: {ok:?}");

    // Edition: same asset_id + version, different topology (cycle).
    // The cached acyclic plan must not leak into this revision.
    register_logic_graph(cyclic_asset("test/task734/invalidate", 1));
    let err = evaluate_logic_binding_headless("test/task734/invalidate", 1, entity, &keys(&[]))
        .expect_err("re-registered cyclic graph must be diagnosed as cycle");
    assert_eq!(
        err,
        LogicError::CycleDetected,
        "cycle after edition: {err:?}"
    );

    // Editing back to the acyclic shape evaluates again (no stale
    // cached error).
    register_logic_graph(acyclic_asset("test/task734/invalidate", 1));
    let ok = evaluate_logic_binding_headless("test/task734/invalidate", 1, entity, &keys(&[]))
        .expect("restored acyclic graph evaluates again");
    assert_eq!(velocity_x(&ok), Some(10.0), "tick outputs: {ok:?}");
}

#[test]
fn unsupported_precedes_cycle_through_cache() {
    fresh_session();
    reset_headless_logic_state();
    let entity = 734_002u64;

    // Warm the cache for this id+version with the cycle error first.
    register_logic_graph(cyclic_asset("test/task734/precedence", 1));
    let err = evaluate_logic_binding_headless("test/task734/precedence", 1, entity, &keys(&[]))
        .expect_err("cyclic graph");
    assert_eq!(err, LogicError::CycleDetected);

    // Re-register with an unsupported node inside the cycle: the
    // unsupported diagnostic has historical precedence over cycle.
    register_logic_graph(unsupported_cyclic_asset("test/task734/precedence", 1));
    let err = evaluate_logic_binding_headless("test/task734/precedence", 1, entity, &keys(&[]))
        .expect_err("unsupported node inside a cycle");
    match &err {
        LogicError::UnsupportedNode { node_id, .. } => {
            assert_eq!(node_id.as_str(), "bogus", "precedence preserved: {err:?}")
        }
        other => panic!("expected UnsupportedNode, got {other:?}"),
    }
    // And it stays stable on a second (cache-hit) evaluation.
    let err2 = evaluate_logic_binding_headless("test/task734/precedence", 1, entity, &keys(&[]))
        .expect_err("unsupported node on cache hit");
    assert_eq!(err, err2, "cached diagnostic is identical");
}

#[test]
fn version_mismatch_still_checked_before_cached_plan() {
    fresh_session();
    reset_headless_logic_state();
    let entity = 734_003u64;

    register_logic_graph(acyclic_asset("test/task734/version", 3));
    evaluate_logic_binding_headless("test/task734/version", 3, entity, &keys(&[]))
        .expect("matching version evaluates (warms the plan cache)");

    let err = evaluate_logic_binding_headless("test/task734/version", 2, entity, &keys(&[]))
        .expect_err("stale expected version must be rejected");
    assert_eq!(
        err,
        LogicError::VersionMismatch {
            asset_id: "test/task734/version".to_string(),
            expected: 2,
            actual: 3,
        }
    );
}

// ───────────────────────── benchmark (TASK-734 AC3) ─────────────────────────

struct CountingAllocator;

static COUNTING_ENABLED: AtomicBool = AtomicBool::new(false);
static COUNTING_ALLOCS: AtomicUsize = AtomicUsize::new(0);
static COUNTING_BYTES: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING_ENABLED.load(Ordering::Relaxed) {
            COUNTING_ALLOCS.fetch_add(1, Ordering::Relaxed);
            COUNTING_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

/// 100 actors sharing the common `lga_recipe_jump` graph (12 nodes):
/// per-tick cost (all 100 actors), allocations and p95, before/after
/// the compiled-plan cache. Run with:
/// `cargo test -p editor-bevy --test task734_logic_plan_cache bench_100_actors -- --ignored --nocapture`
#[test]
#[ignore = "reproducible benchmark; run explicitly with --ignored --nocapture"]
fn bench_100_actors_common_graph() {
    fresh_session();
    reset_headless_logic_state();
    const ACTORS: u64 = 100;
    const WARMUP_TICKS: usize = 10;
    const TICKS: usize = 200;
    let held = keys(&["Space"]);
    let bits = |i: u64| 734_100 + i;

    let mut checksum = 0usize;
    for _ in 0..WARMUP_TICKS {
        for i in 0..ACTORS {
            let out = evaluate_logic_binding_headless("lga_recipe_jump", 1, bits(i), &held)
                .expect("jump recipe evaluates");
            checksum += out.len();
        }
    }

    COUNTING_ALLOCS.store(0, Ordering::Relaxed);
    COUNTING_BYTES.store(0, Ordering::Relaxed);
    COUNTING_ENABLED.store(true, Ordering::Relaxed);
    let mut durations_us: Vec<f64> = Vec::with_capacity(TICKS);
    for _ in 0..TICKS {
        let start = Instant::now();
        for i in 0..ACTORS {
            let out = evaluate_logic_binding_headless("lga_recipe_jump", 1, bits(i), &held)
                .expect("jump recipe evaluates");
            checksum += out.len();
        }
        durations_us.push(start.elapsed().as_secs_f64() * 1e6);
    }
    COUNTING_ENABLED.store(false, Ordering::Relaxed);

    let allocs = COUNTING_ALLOCS.load(Ordering::Relaxed) as f64;
    let bytes = COUNTING_BYTES.load(Ordering::Relaxed) as f64;
    durations_us.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mean = durations_us.iter().sum::<f64>() / durations_us.len() as f64;
    let p50 = durations_us[(durations_us.len() as f64 * 0.50) as usize];
    let p95 = durations_us[(durations_us.len() as f64 * 0.95) as usize];
    println!(
        "TASK734-BENCH actors={ACTORS} ticks={TICKS} mean_us={mean:.1} p50_us={p50:.1} \
         p95_us={p95:.1} allocs_per_tick={:.1} bytes_per_tick={:.1} checksum={checksum}",
        allocs / TICKS as f64,
        bytes / TICKS as f64,
    );
    assert!(checksum > 0, "benchmark actually produced actuator outputs");
}
