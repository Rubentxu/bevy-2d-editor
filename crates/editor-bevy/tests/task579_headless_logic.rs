//! TASK-579 (PG-05 R16) — execute the `lga_recipe_jump` Logic Graph
//! outside the browser/preview: same sensor → gate → actuator
//! translation, same tick, no new physics.
//!
//! Before this task the native/headless routes (`play-scene`,
//! `play-window --headless`) fed `TickInput` straight into
//! `gameplay-runtime` and never evaluated `editor.LogicBinding`:
//! the demo-plataformas player (LogicBinding only, no
//! `game.PlayerController`) stayed immobile outside the preview.
//! The shared interpreter is `logic_evaluator`; these tests drive
//! it headlessly with the held-key set of one tick and compare the
//! actuator pulse/direction/rest against what the Play consumer
//! (`apply_actuator_outputs`, TASK-147 chain in
//! `play_keyboard_chain.rs`) receives for Space/ArrowUp.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use editor_bevy::actuator_bus::{drain_actuator_outputs, ActuatorOutput};
use editor_bevy::keyboard_state::{held_key_names, KEYBOARD_STATE_FALLBACK};
use editor_bevy::logic_evaluator::PortValue;
use editor_bevy::logic_evaluator::{
    evaluate_logic_binding_headless, register_logic_graph, reset_headless_logic_state, LogicError,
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

const ENTITY: u64 = 579_001;

fn keys(names: &[&str]) -> HashSet<String> {
    names.iter().map(|n| n.to_string()).collect()
}

fn impulses(outputs: &[ActuatorOutput]) -> Vec<(f32, f32)> {
    outputs
        .iter()
        .filter(|o| o.field == "impulse")
        .filter_map(|o| match o.value {
            PortValue::Vec2 { x, y } => Some((x, y)),
            _ => None,
        })
        .collect()
}

fn axis(outputs: &[ActuatorOutput], field: &str) -> Option<f32> {
    // Mirror the Play consumer arbitration: last non-zero wins, else 0.
    let mut last_nonzero = None;
    let mut any = false;
    for o in outputs.iter().filter(|o| o.field == field) {
        if let PortValue::Float(v) = o.value {
            any = true;
            if v != 0.0 {
                last_nonzero = Some(v);
            }
        }
    }
    any.then(|| last_nonzero.unwrap_or(0.0))
}

#[test]
fn jump_recipe_space_and_arrow_up_headless_same_pulse_as_play() {
    fresh_session();
    reset_headless_logic_state();

    // Rest: no keys held -> no impulse, lateral axes rest at 0.
    let rest = evaluate_logic_binding_headless("lga_recipe_jump", 1, ENTITY, &keys(&[]))
        .expect("rest tick evaluates");
    assert!(impulses(&rest).is_empty(), "rest must not jump: {rest:?}");
    assert_eq!(axis(&rest, "velocity_x"), Some(0.0), "rest axis x");
    // No set_velocity node drives Y in this recipe, so Play submits
    // no velocity_y at rest either (gravity owns Y until an impulse).
    assert_eq!(axis(&rest, "velocity_y"), None, "rest axis y unsubmitted");

    // Space: one up impulse pulse (direction up, force 1.0 from the
    // recipe — the exact PortValue the Play consumer scales).
    let space = evaluate_logic_binding_headless("lga_recipe_jump", 1, ENTITY, &keys(&["Space"]))
        .expect("Space tick evaluates");
    assert_eq!(impulses(&space), vec![(0.0, 1.0)], "Space pulse: {space:?}");

    // ArrowUp: wired into the same gate (TASK-452) -> identical pulse.
    let up = evaluate_logic_binding_headless("lga_recipe_jump", 1, ENTITY, &keys(&["ArrowUp"]))
        .expect("ArrowUp tick evaluates");
    assert_eq!(impulses(&up), vec![(0.0, 1.0)], "ArrowUp pulse: {up:?}");

    // Both keys at once still one pulse (one gate, one actuator).
    let both =
        evaluate_logic_binding_headless("lga_recipe_jump", 1, ENTITY, &keys(&["Space", "ArrowUp"]))
            .expect("both-keys tick evaluates");
    assert_eq!(impulses(&both), vec![(0.0, 1.0)], "both pulse: {both:?}");
}

#[test]
fn jump_recipe_lateral_drive_and_release_rest_headless() {
    fresh_session();
    reset_headless_logic_state();

    let right =
        evaluate_logic_binding_headless("lga_recipe_jump", 1, ENTITY, &keys(&["ArrowRight"]))
            .expect("right tick evaluates");
    assert_eq!(
        axis(&right, "velocity_x"),
        Some(220.0),
        "held right drives +x"
    );
    assert!(impulses(&right).is_empty(), "lateral must not jump");

    let left = evaluate_logic_binding_headless("lga_recipe_jump", 1, ENTITY, &keys(&["ArrowLeft"]))
        .expect("left tick evaluates");
    assert_eq!(
        axis(&left, "velocity_x"),
        Some(-220.0),
        "held left drives -x"
    );

    // Release (next tick, no keys): the recipe submits the zero axis
    // that stops movement in Play — rest comparable with Play.
    let released = evaluate_logic_binding_headless("lga_recipe_jump", 1, ENTITY, &keys(&[]))
        .expect("released tick evaluates");
    assert_eq!(axis(&released, "velocity_x"), Some(0.0), "release rests x");
    assert!(impulses(&released).is_empty(), "release must not jump");
}

#[test]
fn unsupported_node_blocks_headless_with_node_pointer_and_hint() {
    fresh_session();
    reset_headless_logic_state();

    // A graph whose actuator has no registered executor. The
    // sensor.always predecessor would submit if evaluation ran
    // partially — blocking must happen before any output.
    let graph = LogicGraphAsset {
        asset_id: "test/task579-unsupported".to_string(),
        logical_path: "test/task579-unsupported".to_string(),
        version: 1,
        nodes: vec![
            LogicNode {
                node_id: NodeId::new("sensor_tick"),
                role: LogicNodeRole::Sensor,
                node_type_id: NodeTypeId::new("sensor.always"),
                field_values: serde_json::json!({}),
                controller_id: None,
            },
            LogicNode {
                node_id: NodeId::new("bogus_actuator"),
                role: LogicNodeRole::Actuator,
                node_type_id: NodeTypeId::new("actuator.bogus_xyz"),
                field_values: serde_json::json!({}),
                controller_id: None,
            },
        ],
        edges: vec![LogicEdge {
            from_node: NodeId::new("sensor_tick"),
            from_port: PortId::new("tick"),
            to_node: NodeId::new("bogus_actuator"),
            to_port: PortId::new("trigger"),
        }],
        ..Default::default()
    };
    register_logic_graph(graph);

    let result =
        evaluate_logic_binding_headless("test/task579-unsupported", 1, ENTITY, &keys(&["Space"]));
    let err = result.expect_err("unsupported node must block evaluation");
    match &err {
        LogicError::UnsupportedNode {
            node_id,
            node_type_id,
        } => {
            assert_eq!(node_id.as_str(), "bogus_actuator", "pointer to the node");
            assert_eq!(node_type_id.as_str(), "actuator.bogus_xyz");
        }
        other => panic!("expected UnsupportedNode, got {other:?}"),
    }
    // game.plan vocabulary (TASK-577): blocking unsupported_controller
    // with a remediation suggestion, without changing its contract.
    let text = err.to_string();
    assert!(
        text.contains("bogus_actuator"),
        "diagnostic names node: {text}"
    );
    assert!(
        text.contains("unsupported_controller"),
        "diagnostic code aligns with game.plan: {text}"
    );
    assert!(
        text.contains("supported"),
        "diagnostic carries a suggestion: {text}"
    );
    // Blocking means nothing was submitted for this tick.
    assert!(
        drain_actuator_outputs().is_empty(),
        "blocked evaluation must submit no actuator output"
    );
}

#[test]
fn restart_leaves_no_keyboard_or_bus_state() {
    fresh_session();
    reset_headless_logic_state();

    // Poison the legacy global sensor state as a stuck Play session
    // would leave it, plus a stale queued output.
    KEYBOARD_STATE_FALLBACK.with(|s| s.borrow_mut().insert("Space".to_string()));
    editor_bevy::actuator_bus::submit_actuator_output(
        bevy::prelude::Entity::from_bits(ENTITY),
        "impulse",
        PortValue::Vec2 { x: 0.0, y: 1.0 },
    );

    reset_headless_logic_state();

    assert!(held_key_names().is_empty(), "no held keys survive restart");
    assert!(
        drain_actuator_outputs().is_empty(),
        "bus empty after restart"
    );

    // Headless ticks now observe only their explicit key set:
    // no keys -> no jump despite the previously stuck Space.
    let rest = evaluate_logic_binding_headless("lga_recipe_jump", 1, ENTITY, &keys(&[]))
        .expect("post-restart tick evaluates");
    assert!(
        impulses(&rest).is_empty(),
        "stale Space must not jump after restart"
    );
    // And the explicit API never wrote the legacy fallback back.
    assert!(
        held_key_names().is_empty(),
        "headless evaluation installs no listeners/state"
    );
}
