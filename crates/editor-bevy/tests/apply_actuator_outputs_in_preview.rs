//! Integration tests for apply_actuator_outputs_in_preview system.
//!
//! Tests the Velocity component and logic binding evaluation in edit mode.
//!
//! These tests verify:
//! - Velocity component can be created and serialized
//! - Logic binding evaluation populates the actuator bus
//! - Drain and apply logic for velocity updates

use bevy::prelude::*;

#[path = "support/mod.rs"]
mod support;

/// Test 1: Velocity component can be created with default values
#[test]
fn velocity_default_is_zero() {
    let vel = editor_bevy::preview_runtime::Velocity::default();
    assert_eq!(vel.linvel, Vec2::ZERO);
    // TASK-147: an unspawned Velocity is not grounded; preview spawns
    // set grounded=true (authored placement taken as resting).
    assert!(!vel.grounded);
}

/// Test 2: Velocity component can be created with custom values
#[test]
fn velocity_with_values() {
    let vel = editor_bevy::preview_runtime::Velocity {
        linvel: Vec2::new(1.0, 2.0),
        ..Default::default()
    };
    assert_eq!(vel.linvel.x, 1.0);
    assert_eq!(vel.linvel.y, 2.0);
}

/// Test 3: Velocity is Copy
#[test]
fn velocity_is_copy() {
    let vel = editor_bevy::preview_runtime::Velocity {
        linvel: Vec2::new(3.0, 4.0),
        ..Default::default()
    };
    let vel2 = vel; // Copy
    assert_eq!(vel.linvel, vel2.linvel);
}

/// Test 4: Velocity is PartialEq
#[test]
fn velocity_partial_eq() {
    let vel1 = editor_bevy::preview_runtime::Velocity {
        linvel: Vec2::new(1.0, 2.0),
        ..Default::default()
    };
    let vel2 = editor_bevy::preview_runtime::Velocity {
        linvel: Vec2::new(1.0, 2.0),
        ..Default::default()
    };
    let vel3 = editor_bevy::preview_runtime::Velocity {
        linvel: Vec2::new(1.0, 3.0),
        ..Default::default()
    };
    assert_eq!(vel1, vel2);
    assert_ne!(vel1, vel3);
}

/// Test 5 (TASK-164): Edit-mode parity for `actuator.translate`.
///
/// Play (`actuator_bus::apply_single_output`, field `"translation"`)
/// assigns the Vec2 as an absolute `Transform.translation` destination.
/// Edit (`apply_actuator_outputs_in_preview`) must apply the same
/// semantics instead of adding the Vec2 to `Velocity.linvel`; other
/// fields (e.g. `"impulse"`) keep the pre-existing-velocity behaviour.
///
/// Since TASK-163 the node derives its Vec2 from its own `x`/`y`
/// field_values, gated on a fired `trigger: Action`. The registered
/// graph here (`sensor.animation_marker{never-fires} -> translate`)
/// therefore evaluates to an unfired Action("") and its gated submit
/// contributes nothing, so the Vec2 translations under test are
/// seeded on the session bus exactly as `submit_actuator_output`
/// would deliver them. The schedule runs single-threaded on this
/// thread because the graph registry is thread-local.
#[test]
fn edit_translation_assigns_absolute_transform_like_play() {
    use bevy::ecs::schedule::{Schedule, SingleThreadedExecutor};
    use editor_bevy::actuator_bus::{drain_actuator_outputs, submit_actuator_output};
    use editor_bevy::bevy_logic_binding::LogicBinding;
    use editor_bevy::logic_evaluator::register_logic_graph;
    use editor_bevy::logic_graph::{
        LogicEdge, LogicGraphAsset, LogicNode, LogicNodeRole, NodeId, NodeTypeId, PortId,
    };
    use editor_bevy::preview_runtime::{Velocity, apply_actuator_outputs_in_preview};
    use editor_model::runtime::PortValue;
    use std::sync::{Arc, Mutex};

    // Fresh session-owned bus (same pattern as actuator_parity.rs).
    let session: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
        Arc::new(Mutex::new(support::FakeSessionWithDefaults::default()));
    editor_model::ports::install_composition_root(editor_model::ports::CompositionRoot::new().with_editor_session(session));
    let _ = drain_actuator_outputs();

    register_logic_graph(LogicGraphAsset {
        asset_id: "test/task164/edit-translate".to_string(),
        logical_path: "test/task164/edit-translate".to_string(),
        version: 1,
        nodes: vec![
            LogicNode {
                node_id: NodeId::new("sensor"),
                role: LogicNodeRole::Sensor,
                node_type_id: NodeTypeId::new("sensor.animation_marker"),
                field_values: serde_json::json!({ "marker": "never-fires" }),
                controller_id: None,
            },
            LogicNode {
                node_id: NodeId::new("actuator"),
                role: LogicNodeRole::Actuator,
                node_type_id: NodeTypeId::new("actuator.translate"),
                field_values: serde_json::json!({ "x": 120.0, "y": -40.0 }),
                controller_id: None,
            },
        ],
        edges: vec![LogicEdge {
            from_node: NodeId::new("sensor"),
            from_port: PortId::new("fired"),
            to_node: NodeId::new("actuator"),
            to_port: PortId::new("trigger"),
        }],
        ..Default::default()
    });

    let mut world = World::new();
    let entity = world
        .spawn((
            Transform::from_xyz(10.0, 10.0, 0.0),
            Velocity::default(),
            LogicBinding {
                asset_id: "test/task164/edit-translate".to_string(),
                version: 1,
                dirty: true,
                binding_version: 1,
            },
        ))
        .id();

    let mut schedule = Schedule::default();
    schedule.set_executor(SingleThreadedExecutor::default());
    schedule.add_systems(apply_actuator_outputs_in_preview);

    // Phase 1: Vec2 translation (absolute destination, as in Play)
    // plus an unrelated impulse, which must keep adding to Velocity.
    submit_actuator_output(
        entity,
        "translation",
        PortValue::Vec2 { x: 120.0, y: -40.0 },
    );
    submit_actuator_output(entity, "impulse", PortValue::Vec2 { x: 0.0, y: 5.0 });
    schedule.run(&mut world);

    let transform = world.get::<Transform>(entity).expect("Transform");
    let velocity = world.get::<Velocity>(entity).expect("Velocity");
    assert_eq!(
        transform.translation,
        Vec3::new(120.0, -40.0, 0.0),
        "Edit must assign translation absolutely like Play, got {:?}",
        transform.translation
    );
    assert_eq!(
        velocity.linvel,
        Vec2::new(0.0, 5.0),
        "translation must not touch Velocity; impulse still adds, got {:?}",
        velocity.linvel
    );

    // Phase 2: re-evaluation is idempotent for Vec2 (assignment, not
    // accumulation), and a Float translation sets only X absolutely —
    // the exact `apply_single_output` translation semantics in Play.
    world
        .get_mut::<LogicBinding>(entity)
        .expect("LogicBinding")
        .dirty = true;
    submit_actuator_output(
        entity,
        "translation",
        PortValue::Vec2 { x: 120.0, y: -40.0 },
    );
    submit_actuator_output(entity, "translation", PortValue::Float(7.0));
    schedule.run(&mut world);

    let transform = world.get::<Transform>(entity).expect("Transform");
    let velocity = world.get::<Velocity>(entity).expect("Velocity");
    assert_eq!(
        transform.translation,
        Vec3::new(7.0, -40.0, 0.0),
        "Vec2 re-assigns (no accumulation) and Float sets only X, got {:?}",
        transform.translation
    );
    assert_eq!(
        velocity.linvel,
        Vec2::new(0.0, 5.0),
        "Velocity must stay intact across translation outputs, got {:?}",
        velocity.linvel
    );
}
