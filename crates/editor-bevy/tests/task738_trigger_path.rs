//! TASK-738 — runtime trigger-path compression.
//!
//! The compiled logic plan (TASK-734) cached the Kahn order and the
//! value slots, but the trigger path still re-parsed every node's
//! `field_values` (string-keyed JSON), re-resolved the evaluator by
//! node-type hash and cloned the whole graph asset on every tick.
//! This suite pins the wire semantics of the trigger path — the
//! typed `Trigger` gates and `ActuatorIntent` outputs of TASK-724 —
//! across the pre-compaction change (per-node sensor/actuator
//! templates resolved once at plan-compile time, graph asset shared
//! as an `Rc` snapshot instead of cloned per evaluation), and its
//! ignored benchmark measures the headless trigger path
//! before/after: 100 actors, 200 ticks, fan-out graph covering
//! `apply_impulse`, `set_velocity`, `modify_health`, `emit_signal`,
//! `set_animation` and `translate`.
//!
//! Run the benchmark with:
//! `cargo test -p editor-bevy --test task738_trigger_path bench_trigger_path -- --ignored --nocapture`

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use editor_bevy::logic_evaluator::{
    evaluate_logic_binding_headless, register_logic_graph, reset_headless_logic_state,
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

fn node_fields(
    id: &str,
    role: LogicNodeRole,
    node_type_id: &str,
    fields: serde_json::Value,
) -> LogicNode {
    LogicNode {
        field_values: fields,
        ..node(id, role, node_type_id)
    }
}

fn edge(from: &str, to: &str) -> LogicEdge {
    LogicEdge {
        from_node: NodeId::new(from),
        from_port: PortId::new("out"),
        to_node: NodeId::new(to),
        to_port: PortId::new("trigger"),
    }
}

/// Sorted `(field, value-debug)` projection of one tick's wire
/// outputs, so assertions pin the exact `ActuatorOutput` set
/// regardless of topological emission order.
fn wire(outputs: &[editor_bevy::actuator_bus::ActuatorOutput]) -> Vec<(String, String)> {
    let mut projected: Vec<(String, String)> = outputs
        .iter()
        .map(|o| (o.field.clone(), format!("{:?}", o.value)))
        .collect();
    projected.sort();
    projected
}

fn expected(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut projected: Vec<(String, String)> = pairs
        .iter()
        .map(|(f, v)| (f.to_string(), v.to_string()))
        .collect();
    projected.sort();
    projected
}

/// One sensor -> one actuator graph (version 1).
fn single_actuator_asset(
    asset_id: &str,
    sensor_type: &str,
    sensor_fields: serde_json::Value,
    actuator_type: &str,
    actuator_fields: serde_json::Value,
) -> LogicGraphAsset {
    LogicGraphAsset {
        asset_id: asset_id.to_string(),
        logical_path: asset_id.to_string(),
        version: 1,
        nodes: vec![
            node_fields("s", LogicNodeRole::Sensor, sensor_type, sensor_fields),
            node_fields("a", LogicNodeRole::Actuator, actuator_type, actuator_fields),
        ],
        edges: vec![edge("s", "a")],
        ..Default::default()
    }
}

/// Trigger fan-out covering every typed actuator branch:
/// `s_key` (Space) drives impulse/velocity/signal/animation and
/// `s_always` drives health/translate plus a signal that must
/// never fire through the Bool gate (TASK-724 matrix).
fn fanout_asset(asset_id: &str) -> LogicGraphAsset {
    let mut nodes = vec![
        node_fields(
            "s_key",
            LogicNodeRole::Sensor,
            "sensor.key_pressed",
            serde_json::json!({ "key": "Space" }),
        ),
        node("s_always", LogicNodeRole::Sensor, "sensor.always"),
    ];
    nodes.extend([
        node_fields(
            "a_impulse",
            LogicNodeRole::Actuator,
            "actuator.apply_impulse",
            serde_json::json!({ "direction": "up", "force": 1.5 }),
        ),
        node_fields(
            "a_vel",
            LogicNodeRole::Actuator,
            "actuator.set_velocity",
            serde_json::json!({ "direction": "right", "speed": 120.0 }),
        ),
        node_fields(
            "a_health",
            LogicNodeRole::Actuator,
            "actuator.modify_health",
            serde_json::json!({ "delta": -2.0 }),
        ),
        node_fields(
            "a_signal",
            LogicNodeRole::Actuator,
            "actuator.emit_signal",
            serde_json::json!({ "signal_id": "coin" }),
        ),
        node_fields(
            "a_signal_always",
            LogicNodeRole::Actuator,
            "actuator.emit_signal",
            serde_json::json!({ "signal_id": "never" }),
        ),
        node_fields(
            "a_anim",
            LogicNodeRole::Actuator,
            "actuator.set_animation",
            serde_json::json!({ "clip": " jump " }),
        ),
        node_fields(
            "a_anim_empty",
            LogicNodeRole::Actuator,
            "actuator.set_animation",
            serde_json::json!({ "clip": "  " }),
        ),
        node_fields(
            "a_trans",
            LogicNodeRole::Actuator,
            "actuator.translate",
            serde_json::json!({ "x": 3.0, "y": 4.0 }),
        ),
    ]);
    let mut edges: Vec<LogicEdge> = ["a_impulse", "a_vel", "a_signal", "a_anim", "a_anim_empty"]
        .iter()
        .map(|a| edge("s_key", a))
        .collect();
    edges.extend(
        ["a_health", "a_signal_always", "a_trans"]
            .iter()
            .map(|a| edge("s_always", a)),
    );
    LogicGraphAsset {
        asset_id: asset_id.to_string(),
        logical_path: asset_id.to_string(),
        version: 1,
        nodes,
        edges,
        ..Default::default()
    }
}

#[test]
fn fanout_held_space_matches_expected_wire() {
    fresh_session();
    reset_headless_logic_state();
    register_logic_graph(fanout_asset("test/task738/fanout-held"));
    let out =
        evaluate_logic_binding_headless("test/task738/fanout-held", 1, 738_001, &keys(&["Space"]))
            .expect("fan-out graph evaluates");
    assert_eq!(
        wire(&out),
        expected(&[
            ("impulse", "Vec2 { x: 0.0, y: 1.5 }"),
            ("velocity_x", "Float(120.0)"),
            ("health_delta", "Float(-2.0)"),
            ("coin", "Action(\"coin\")"),
            ("animation", "Action(\"jump\")"),
            ("translation", "Vec2 { x: 3.0, y: 4.0 }"),
        ]),
        "held tick wire outputs: {out:?}"
    );
}

#[test]
fn fanout_released_matches_expected_wire() {
    fresh_session();
    reset_headless_logic_state();
    register_logic_graph(fanout_asset("test/task738/fanout-released"));
    let out =
        evaluate_logic_binding_headless("test/task738/fanout-released", 1, 738_002, &keys(&[]))
            .expect("fan-out graph evaluates");
    // Key-gated branches go quiet; the continuous velocity axis
    // submits its 0.0 stop value, and the `sensor.always` branches
    // (health, translate) still fire. `emit_signal` stays silent
    // under Bool(true) in both ticks.
    assert_eq!(
        wire(&out),
        expected(&[
            ("velocity_x", "Float(0.0)"),
            ("health_delta", "Float(-2.0)"),
            ("translation", "Vec2 { x: 3.0, y: 4.0 }"),
        ]),
        "released tick wire outputs: {out:?}"
    );
}

#[test]
fn impulse_direction_matrix_matches_wire() {
    fresh_session();
    let cases: [(&str, &str, &str); 5] = [
        ("up", "Vec2 { x: 0.0, y: 2.0 }", "up"),
        ("down", "Vec2 { x: 0.0, y: -2.0 }", "down"),
        ("left", "Vec2 { x: -2.0, y: 0.0 }", "left"),
        ("right", "Vec2 { x: 2.0, y: 0.0 }", "right"),
        ("bogus", "Vec2 { x: 0.0, y: 2.0 }", "bogus-defaults-up"),
    ];
    for (direction, value, tag) in cases {
        reset_headless_logic_state();
        let asset_id = format!("test/task738/impulse-{tag}");
        register_logic_graph(single_actuator_asset(
            &asset_id,
            "sensor.key_pressed",
            serde_json::json!({ "key": "Space" }),
            "actuator.apply_impulse",
            serde_json::json!({ "direction": direction, "force": 2.0 }),
        ));
        let out = evaluate_logic_binding_headless(&asset_id, 1, 738_010, &keys(&["Space"]))
            .expect("impulse graph evaluates");
        assert_eq!(
            wire(&out),
            expected(&[("impulse", value)]),
            "direction {direction}: {out:?}"
        );
    }
}

#[test]
fn set_velocity_direction_matrix_matches_wire() {
    fresh_session();
    let cases: [(&str, &str, &str); 4] = [
        ("right", "velocity_x", "Float(50.0)"),
        ("left", "velocity_x", "Float(-50.0)"),
        ("up", "velocity_y", "Float(50.0)"),
        ("down", "velocity_y", "Float(-50.0)"),
    ];
    for (direction, field, value) in cases {
        reset_headless_logic_state();
        let asset_id = format!("test/task738/vel-{direction}");
        register_logic_graph(single_actuator_asset(
            &asset_id,
            "sensor.always",
            serde_json::json!({}),
            "actuator.set_velocity",
            serde_json::json!({ "direction": direction, "speed": 50.0 }),
        ));
        let out = evaluate_logic_binding_headless(&asset_id, 1, 738_020, &keys(&[]))
            .expect("velocity graph evaluates");
        assert_eq!(
            wire(&out),
            expected(&[(field, value)]),
            "direction {direction}: {out:?}"
        );
    }
}

#[test]
fn emit_signal_gate_matrix_matches_wire() {
    fresh_session();
    // Fired Action emits the named signal.
    reset_headless_logic_state();
    register_logic_graph(single_actuator_asset(
        "test/task738/signal-action",
        "sensor.key_pressed",
        serde_json::json!({ "key": "Space" }),
        "actuator.emit_signal",
        serde_json::json!({ "signal_id": "coin" }),
    ));
    let out = evaluate_logic_binding_headless(
        "test/task738/signal-action",
        1,
        738_030,
        &keys(&["Space"]),
    )
    .expect("signal graph evaluates");
    assert_eq!(
        wire(&out),
        expected(&[("coin", "Action(\"coin\")")]),
        "Action gate: {out:?}"
    );

    // Bool(true) from sensor.always must NOT emit (distinct legacy
    // gate, TASK-724 AC2).
    reset_headless_logic_state();
    register_logic_graph(single_actuator_asset(
        "test/task738/signal-bool",
        "sensor.always",
        serde_json::json!({}),
        "actuator.emit_signal",
        serde_json::json!({ "signal_id": "coin" }),
    ));
    let out = evaluate_logic_binding_headless("test/task738/signal-bool", 1, 738_031, &keys(&[]))
        .expect("signal graph evaluates");
    assert!(out.is_empty(), "Bool gate must not emit: {out:?}");

    // Whitespace-only id submits nothing even when fired.
    reset_headless_logic_state();
    register_logic_graph(single_actuator_asset(
        "test/task738/signal-blank",
        "sensor.key_pressed",
        serde_json::json!({ "key": "Space" }),
        "actuator.emit_signal",
        serde_json::json!({ "signal_id": "  " }),
    ));
    let out =
        evaluate_logic_binding_headless("test/task738/signal-blank", 1, 738_032, &keys(&["Space"]))
            .expect("signal graph evaluates");
    assert!(out.is_empty(), "blank signal id must not emit: {out:?}");

    // Missing id falls back to "unknown".
    reset_headless_logic_state();
    register_logic_graph(single_actuator_asset(
        "test/task738/signal-missing",
        "sensor.key_pressed",
        serde_json::json!({ "key": "Space" }),
        "actuator.emit_signal",
        serde_json::json!({}),
    ));
    let out = evaluate_logic_binding_headless(
        "test/task738/signal-missing",
        1,
        738_033,
        &keys(&["Space"]),
    )
    .expect("signal graph evaluates");
    assert_eq!(
        wire(&out),
        expected(&[("unknown", "Action(\"unknown\")")]),
        "missing id default: {out:?}"
    );
}

#[test]
fn set_animation_and_defaults_match_wire() {
    fresh_session();
    // Trimmed clip name reaches the wire verbatim-trimmed.
    reset_headless_logic_state();
    register_logic_graph(single_actuator_asset(
        "test/task738/anim-trim",
        "sensor.always",
        serde_json::json!({}),
        "actuator.set_animation",
        serde_json::json!({ "clip": " run " }),
    ));
    let out = evaluate_logic_binding_headless("test/task738/anim-trim", 1, 738_040, &keys(&[]))
        .expect("animation graph evaluates");
    assert_eq!(
        wire(&out),
        expected(&[("animation", "Action(\"run\")")]),
        "trimmed clip: {out:?}"
    );

    // Missing clip: diagnosed no-op, nothing submitted.
    reset_headless_logic_state();
    register_logic_graph(single_actuator_asset(
        "test/task738/anim-missing",
        "sensor.always",
        serde_json::json!({}),
        "actuator.set_animation",
        serde_json::json!({}),
    ));
    let out = evaluate_logic_binding_headless("test/task738/anim-missing", 1, 738_041, &keys(&[]))
        .expect("animation graph evaluates");
    assert!(out.is_empty(), "missing clip must not submit: {out:?}");

    // Missing translate/health fields fall back to 0.0 payloads
    // when the standard gate fires.
    reset_headless_logic_state();
    register_logic_graph(single_actuator_asset(
        "test/task738/trans-defaults",
        "sensor.always",
        serde_json::json!({}),
        "actuator.translate",
        serde_json::json!({}),
    ));
    let out =
        evaluate_logic_binding_headless("test/task738/trans-defaults", 1, 738_042, &keys(&[]))
            .expect("translate graph evaluates");
    assert_eq!(
        wire(&out),
        expected(&[("translation", "Vec2 { x: 0.0, y: 0.0 }")]),
        "translate defaults: {out:?}"
    );

    reset_headless_logic_state();
    register_logic_graph(single_actuator_asset(
        "test/task738/health-defaults",
        "sensor.always",
        serde_json::json!({}),
        "actuator.modify_health",
        serde_json::json!({}),
    ));
    let out =
        evaluate_logic_binding_headless("test/task738/health-defaults", 1, 738_043, &keys(&[]))
            .expect("health graph evaluates");
    assert_eq!(
        wire(&out),
        expected(&[("health_delta", "Float(0.0)")]),
        "health defaults: {out:?}"
    );
}

// ───────────────── benchmark (TASK-738) ─────────────────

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

/// 100 actors sharing the trigger fan-out graph (10 nodes), Space
/// held: per-tick cost (all 100 actors), allocations and p95 on
/// the headless trigger path. Run with:
/// `cargo test -p editor-bevy --test task738_trigger_path bench_trigger_path -- --ignored --nocapture`
#[test]
#[ignore = "reproducible benchmark; run explicitly with --ignored --nocapture"]
fn bench_trigger_path() {
    fresh_session();
    reset_headless_logic_state();
    register_logic_graph(fanout_asset("test/task738/bench-fanout"));
    const ACTORS: u64 = 100;
    const WARMUP_TICKS: usize = 10;
    const TICKS: usize = 200;
    let held = keys(&["Space"]);
    let bits = |i: u64| 738_100 + i;

    let mut checksum = 0usize;
    for _ in 0..WARMUP_TICKS {
        for i in 0..ACTORS {
            let out =
                evaluate_logic_binding_headless("test/task738/bench-fanout", 1, bits(i), &held)
                    .expect("fan-out graph evaluates");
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
            let out =
                evaluate_logic_binding_headless("test/task738/bench-fanout", 1, bits(i), &held)
                    .expect("fan-out graph evaluates");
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
        "TASK738-BENCH actors={ACTORS} ticks={TICKS} mean_us={mean:.1} p50_us={p50:.1} \
         p95_us={p95:.1} allocs_per_tick={:.1} bytes_per_tick={:.1} checksum={checksum}",
        allocs / TICKS as f64,
        bytes / TICKS as f64,
    );
    assert!(checksum > 0, "benchmark actually produced actuator outputs");
}
