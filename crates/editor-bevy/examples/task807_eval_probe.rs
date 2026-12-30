//! TASK-807 — independent first-effect probe for the stored rule.
//!
//! Reads ONE stored logic-graph body (the file a channel produced),
//! registers it in the shared evaluator exactly as the Player route
//! does (`register_project_logic_graphs`, play-window), and evaluates
//! the binding headlessly with `ArrowRight` held and with no key
//! held (the TASK-780 AC2 pattern). Prints one `TASK807EVAL` JSON
//! line with the decided `velocity_x` action (or its absence).
//!
//! This is the evaluator-level first effect: the shipped headless
//! replay paths (`play-scene`, SDK runtime playback) do not register
//! user graphs (TASK-555 declared limit; playback registers only
//! builtins), so no binary replay on this machine shows the rule
//! moving the actor — the harness records that separately and
//! verbatim instead of pretending otherwise.
//!
//! Usage: task807_eval_probe <graph.logic.json> [entity_bits]

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use editor_bevy::logic_evaluator::{
    evaluate_logic_binding_headless, register_logic_graph, PortValue,
};
use editor_bevy::logic_graph::LogicGraphAsset;
use editor_bevy::ports_bridge::{ActuatorDeliveryPort, SessionActuatorDelivery};
use editor_model::runtime::ActuatorOutput;

fn velocity_of(outputs: &[ActuatorOutput]) -> Option<f32> {
    outputs
        .iter()
        .find_map(|o| match (o.field.as_str(), &o.value) {
            ("velocity_x", PortValue::Float(v)) => Some(*v),
            _ => None,
        })
}

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(path) = args.next() else {
        eprintln!("usage: task807_eval_probe <graph.logic.json> [entity_bits]");
        std::process::exit(2);
    };
    let entity_bits: u64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(807_001);

    let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        eprintln!("cannot read {path}: {e}");
        std::process::exit(1);
    });
    let graph: LogicGraphAsset = serde_json::from_str(&raw).unwrap_or_else(|e| {
        eprintln!("cannot parse {path}: {e}");
        std::process::exit(1);
    });

    // Session-backed delivery leg (TASK-780 AC2): an empty project
    // session owns the actuator bus the headless drain reads.
    editor_model::ports::install_composition_root(editor_model::ports::CompositionRoot::new());
    let session_arc: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
        Arc::new(Mutex::new(editor_application::EditorSession::new(
            Arc::new(editor_application::InMemoryProjectStore::new()),
            Arc::new(editor_model::time::FakeClock::new()),
        )));
    let delivery: Arc<Mutex<dyn ActuatorDeliveryPort>> =
        Arc::new(Mutex::new(SessionActuatorDelivery::new(session_arc)));
    editor_bevy::ports_bridge::install_actuator_delivery_port(delivery);
    let _ = editor_bevy::actuator_bus::drain_actuator_outputs();

    register_logic_graph(graph.clone());

    let held: HashSet<String> = ["ArrowRight".to_string()].into_iter().collect();
    let held_outputs =
        evaluate_logic_binding_headless(&graph.asset_id, graph.version, entity_bits, &held)
            .unwrap_or_else(|e| {
                eprintln!("held evaluation failed: {e:?}");
                std::process::exit(1);
            });
    let idle_outputs = evaluate_logic_binding_headless(
        &graph.asset_id,
        graph.version,
        entity_bits,
        &HashSet::new(),
    )
    .unwrap_or_else(|e| {
        eprintln!("idle evaluation failed: {e:?}");
        std::process::exit(1);
    });

    println!(
        "TASK807EVAL {}",
        serde_json::json!({
            "graph": graph.logical_path,
            "asset_id": graph.asset_id,
            "nodes": graph.nodes.len(),
            "edges": graph.edges.len(),
            "held_velocity_x": velocity_of(&held_outputs),
            "idle_velocity_x": velocity_of(&idle_outputs),
            "held_outputs": held_outputs.len(),
            "idle_outputs": idle_outputs.len(),
        })
    );
}
