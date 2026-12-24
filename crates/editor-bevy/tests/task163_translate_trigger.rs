//! TASK-163: `actuator.translate` trigger contract (spike TASK-159, F1/F2/F3/F7).
//!
//! The node takes a `trigger: Action` input and derives the absolute
//! Vec2 destination from its scalar `x`/`y` field_values at submit
//! time, gated on the trigger having fired (the `set_animation`
//! pattern). No Vec2 producer is needed in the catalogue, and an
//! untriggered or disconnected node never snaps an entity to (0, 0).

use bevy::prelude::*;
use std::sync::{Arc, Mutex};

#[path = "support/mod.rs"]
mod support;

use editor_bevy::actuator_bus::{apply_actuator_outputs, drain_actuator_outputs};
use editor_bevy::keyboard_state::KEYBOARD_STATE_FALLBACK;
use editor_bevy::logic_evaluator::{evaluate_logic_binding, register_logic_graph};
use editor_bevy::logic_graph::{
    LogicEdge, LogicGraphAsset, LogicNode, LogicNodeRole, NodeId, NodeTypeId, PortId,
};
use editor_bevy::{
    LogicValidationIssueCode, PortValueType, global_node_registry, validate_logic_graph,
};
use editor_model::EditorSessionPort;
use editor_model::runtime::PortValue;

fn fresh_session() {
    let session: Arc<Mutex<dyn EditorSessionPort>> =
        Arc::new(Mutex::new(support::FakeSessionWithDefaults::default()));
    editor_model::ports::install_composition_root(editor_model::ports::CompositionRoot::new().with_editor_session(session));
    let _ = drain_actuator_outputs();
}

fn set_key_held(key: &str, held: bool) {
    KEYBOARD_STATE_FALLBACK.with(|state| {
        let mut state = state.borrow_mut();
        state.clear();
        if held {
            state.insert(key.to_string());
        }
    });
}

fn key_pressed_node(id: &str) -> LogicNode {
    LogicNode {
        node_id: NodeId::new(id),
        role: LogicNodeRole::Sensor,
        node_type_id: NodeTypeId::new("sensor.key_pressed"),
        field_values: serde_json::json!({ "key": "ArrowRight" }),
        controller_id: None,
    }
}

fn translate_node(id: &str, x: f64, y: f64) -> LogicNode {
    LogicNode {
        node_id: NodeId::new(id),
        role: LogicNodeRole::Actuator,
        node_type_id: NodeTypeId::new("actuator.translate"),
        field_values: serde_json::json!({ "x": x, "y": y }),
        controller_id: None,
    }
}

fn key_to_translate_asset(asset_id: &str) -> LogicGraphAsset {
    LogicGraphAsset {
        asset_id: asset_id.to_string(),
        logical_path: asset_id.to_string(),
        version: 1,
        nodes: vec![
            key_pressed_node("sensor"),
            translate_node("actuator", 120.0, -40.0),
        ],
        edges: vec![LogicEdge {
            from_node: NodeId::new("sensor"),
            from_port: PortId::new("pressed"),
            to_node: NodeId::new("actuator"),
            to_port: PortId::new("trigger"),
        }],
        ..Default::default()
    }
}

/// F1 + F7: descriptor is `trigger: Action` in / `done: Action` out
/// (no Vec2 port anywhere on the node); `key_pressed.pressed ->
/// translate.trigger` validates with 0 issues, while
/// `always.tick -> translate.trigger` is exactly one InvalidPortType
/// (Bool -> Action), per the spike decision.
#[test]
fn translate_trigger_descriptor_and_validation_f1() {
    let descriptor = global_node_registry()
        .descriptor(&NodeTypeId::new("actuator.translate"))
        .expect("actuator.translate descriptor");
    assert_eq!(descriptor.display_name, "Set Position");
    assert_eq!(
        descriptor.inputs.len(),
        1,
        "inputs: {:?}",
        descriptor.inputs
    );
    assert_eq!(descriptor.inputs[0].port_id, "trigger");
    assert_eq!(descriptor.inputs[0].value_type, PortValueType::Action);
    assert_eq!(
        descriptor.outputs.len(),
        1,
        "outputs: {:?}",
        descriptor.outputs
    );
    assert_eq!(descriptor.outputs[0].port_id, "done");
    assert_eq!(descriptor.outputs[0].value_type, PortValueType::Action);

    let good = key_to_translate_asset("test/task163/f1-good");
    let issues = validate_logic_graph(&good, global_node_registry());
    assert!(
        issues.is_empty(),
        "key->trigger must validate clean, got {issues:?}"
    );

    let always_chain = LogicGraphAsset {
        asset_id: "test/task163/f1-always".to_string(),
        logical_path: "test/task163/f1-always".to_string(),
        version: 1,
        nodes: vec![
            LogicNode {
                node_id: NodeId::new("sensor"),
                role: LogicNodeRole::Sensor,
                node_type_id: NodeTypeId::new("sensor.always"),
                field_values: serde_json::json!({}),
                controller_id: None,
            },
            translate_node("actuator", 120.0, -40.0),
        ],
        edges: vec![LogicEdge {
            from_node: NodeId::new("sensor"),
            from_port: PortId::new("tick"),
            to_node: NodeId::new("actuator"),
            to_port: PortId::new("trigger"),
        }],
        ..Default::default()
    };
    let issues = validate_logic_graph(&always_chain, global_node_registry());
    let type_issues: Vec<_> = issues
        .iter()
        .filter(|i| i.code == LogicValidationIssueCode::InvalidPortType)
        .collect();
    assert_eq!(
        type_issues.len(),
        1,
        "always->trigger must be exactly one InvalidPortType, got {issues:?}"
    );
}

/// F2: with the trigger fired and x=120, y=-40, evaluation emits
/// exactly one `{field: "translation", Vec2{120,-40}}` for the bound
/// entity; with the key released (Action("")) or the node
/// disconnected it emits nothing — never a snap to (0, 0).
#[test]
fn translate_triggered_submits_absolute_vec2_f2() {
    fresh_session();
    set_key_held("ArrowRight", true);
    register_logic_graph(key_to_translate_asset("test/task163/f2"));

    let result = evaluate_logic_binding("test/task163/f2", 1, 4242);
    assert!(result.is_ok(), "expected ok, got {result:?}");
    let outputs = drain_actuator_outputs();
    assert_eq!(outputs.len(), 1, "got: {outputs:?}");
    assert_eq!(outputs[0].entity_bits, 4242);
    assert_eq!(outputs[0].field, "translation");
    assert!(matches!(&outputs[0].value, PortValue::Vec2 { x, y } if *x == 120.0 && *y == -40.0));

    // Key released: the sensor emits Action("") and the submit gate
    // must stay shut.
    set_key_held("ArrowRight", false);
    let _ = evaluate_logic_binding("test/task163/f2", 1, 4242);
    assert!(
        drain_actuator_outputs().is_empty(),
        "untriggered translate must not submit (no snap to origin)"
    );

    // Disconnected node (no edges at all): also no output, even
    // though x/y are set.
    register_logic_graph(LogicGraphAsset {
        asset_id: "test/task163/f2-disconnected".to_string(),
        logical_path: "test/task163/f2-disconnected".to_string(),
        version: 1,
        nodes: vec![translate_node("actuator", 120.0, -40.0)],
        edges: vec![],
        ..Default::default()
    });
    let _ = evaluate_logic_binding("test/task163/f2-disconnected", 1, 4242);
    assert!(drain_actuator_outputs().is_empty());
    set_key_held("ArrowRight", false);
}

/// F1 residual (runtime half): `always -> translate` still validates
/// red (Bool vs Action, asserted above), but at runtime Bool(true)
/// is a fired trigger under the set_animation gate pattern, so the
/// chain now emits the node's absolute Vec2 — not the useless
/// Bool(true) passthrough it emitted before TASK-163.
#[test]
fn translate_always_chain_emits_vec2_not_bool() {
    fresh_session();
    set_key_held("ArrowRight", false);
    register_logic_graph(LogicGraphAsset {
        asset_id: "test/task163/always".to_string(),
        logical_path: "test/task163/always".to_string(),
        version: 1,
        nodes: vec![
            LogicNode {
                node_id: NodeId::new("sensor"),
                role: LogicNodeRole::Sensor,
                node_type_id: NodeTypeId::new("sensor.always"),
                field_values: serde_json::json!({}),
                controller_id: None,
            },
            translate_node("actuator", 120.0, -40.0),
        ],
        edges: vec![LogicEdge {
            from_node: NodeId::new("sensor"),
            from_port: PortId::new("tick"),
            to_node: NodeId::new("actuator"),
            to_port: PortId::new("trigger"),
        }],
        ..Default::default()
    });

    let _ = evaluate_logic_binding("test/task163/always", 1, 777);
    let outputs = drain_actuator_outputs();
    assert_eq!(outputs.len(), 1, "got: {outputs:?}");
    assert_eq!(outputs[0].field, "translation");
    assert!(
        matches!(&outputs[0].value, PortValue::Vec2 { x, y } if *x == 120.0 && *y == -40.0),
        "always chain must emit the field-derived Vec2, got {:?}",
        outputs[0].value
    );
}

/// F3: Play consumer end-to-end — an entity at (10, 10) driven by
/// the fired key chain lands at (120, -40, 0), and re-evaluating
/// the same graph keeps it there (absolute assignment, idempotent,
/// never accumulated to (240, -80)).
#[test]
fn translate_play_consumer_assigns_absolute_idempotent_f3() {
    use bevy::ecs::schedule::{Schedule, SingleThreadedExecutor};

    fresh_session();
    set_key_held("ArrowRight", true);
    register_logic_graph(key_to_translate_asset("test/task163/f3"));

    let mut world = World::new();
    let entity = world.spawn(Transform::from_xyz(10.0, 10.0, 0.0)).id();
    let entity_bits = entity.to_bits();

    let mut schedule = Schedule::default();
    schedule.set_executor(SingleThreadedExecutor::default());
    schedule.add_systems(apply_actuator_outputs);

    for _ in 0..2 {
        let result = evaluate_logic_binding("test/task163/f3", 1, entity_bits);
        assert!(result.is_ok(), "expected ok, got {result:?}");
        schedule.run(&mut world);
        let transform = world.get::<Transform>(entity).expect("Transform");
        assert_eq!(
            transform.translation,
            Vec3::new(120.0, -40.0, 0.0),
            "Play must assign the absolute destination (idempotent), got {:?}",
            transform.translation
        );
    }
    set_key_held("ArrowRight", false);
}
