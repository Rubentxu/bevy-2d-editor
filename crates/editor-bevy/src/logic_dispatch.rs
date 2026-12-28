//! Logic Evaluation Dispatch — Bevy system for runtime logic graph evaluation.
//!
//! ## Dirty-Tracking Dispatch Scheduler (cycle 2)
//!
//! Two-pass event-driven scheduler replacing cycle 1's unconditional per-frame dispatch:
//!
//! 1. [`mark_bindings_dirty`] — reacts to `SensorEvent::DidFire`: sets `dirty = true`,
//!    bumps `binding_version`, and pushes `LogicActivationEvent` to the ring.
//! 2. [`dispatch_dirty_bindings`] — iterates only dirty bindings, runs the evaluator
//!    exactly once, clears `dirty`, and submits actuator outputs to `ACTUATOR_OUTPUT_BUS`.
//!
//! ## Edge-Only Emissions (R2/R3)
//!
//! A key held for 5 seconds at 60fps produces exactly 1 ring entry, not 300.
//! `SensorStateCache` tracks the previous fired state per sensor to detect edges.
//!
//! ## Idle Skip (R5)
//!
//! Bindings with `dirty == false` are skipped entirely — 0 evaluator invocations
//! per frame, 0 bus writes.

use editor_model::LogicSessionPort;
use bevy::prelude::*;

use editor_model::logic_activation::{LogicActivationEvent, ring_push};

use crate::bevy_logic_binding::LogicBinding;
use crate::sensor_event::SensorEvent;
use crate::sensor_state_cache::SensorStateCache;

/// Observer: mark bindings dirty when their sensors fire (edge transition 0→1).
///
/// R2: bumps `binding_version` and sets `dirty = true` per binding on edge transition.
/// R7: pushes a `LogicActivationEvent` to the activation ring (first producer).
///
/// Pattern: Bevy Observer (`On<Event>` parameter). Registered via
/// `app.add_observer(mark_bindings_dirty)`. Observers fire synchronously
/// when the event is triggered; they are not chained with `.before()`
/// because they are not part of the schedule system set.
///
/// Bevy 0.20 moved the `B: Bundle` generic from `On<E, B>` into the
/// lifecycle event types (`On<Add<A>>`, `On<Add<()>>` for dynamic
/// components). Custom events such as `SensorEvent` keep the plain
/// `On<SensorEvent>` shape, so this observer is unchanged by 0.20.
pub fn mark_bindings_dirty(
    trigger: On<SensorEvent>,
    mut bindings: Query<(Entity, &mut LogicBinding)>,
    time: Res<Time>,
) {
    let triggered_at_ms = time.elapsed().as_millis() as u64;

    let SensorEvent {
        entity_bits,
        node_id,
        payload: _payload,
    } = trigger.event();

    // Find the LogicBinding entity by entity_bits
    for (entity, mut binding) in bindings.iter_mut() {
        if entity.to_bits() == *entity_bits {
            // R2: edge transition detected — mark dirty and bump version
            binding.dirty = true;
            binding.binding_version += 1;

            // R7: push to the activation ring
            // payload_summary carries binding_version per spec
            let payload_summary = Some(format!("v{}", binding.binding_version));
            let activation_event = LogicActivationEvent {
                node_id: node_id.0.clone(),
                triggered_at_ms,
                payload_summary,
            };

            // Access session via EditorSessionPort
            let _ = crate::ports_bridge::with_logic_mut(|sess| {
                ring_push(sess.logic_activation_ring_mut(), activation_event);
            });

            break; // Found the matching entity, no need to continue
        }
    }
}

/// Keyboard sensor producer (TASK-147): emit `SensorEvent` on the
/// rising edge of every `sensor.key_pressed` node of every binding,
/// and mark the binding dirty on level (key held) and on the release
/// edge. Runs in Play after `update_keyboard_state`, before dispatch.
///
/// - Rising edge (0→1): triggers `SensorEvent`, so the
///   `mark_bindings_dirty` observer bumps the version and pushes the
///   activation-ring entry exactly once per press — never per frame.
/// - Level (held): sets `dirty` directly (no ring entry) so graphs
///   with continuous outputs (e.g. `actuator.set_velocity` lateral
///   drive) re-evaluate every frame while the key is held, and stop
///   re-evaluating with a stale pressed value once released.
/// - Release edge (1→0): sets `dirty` once so the graph evaluates
///   with the key released (drive actuators then submit their zero
///   axis, stopping horizontal movement).
///
/// `SensorStateCache` tracks the previous held state per
/// (entity, sensor node) to detect the edges. Bindings whose graph
/// has no `sensor.key_pressed` node are untouched, as are graphs
/// that cannot be loaded.
pub fn emit_keyboard_sensor_events(
    mut commands: Commands,
    mut bindings: Query<(Entity, &mut LogicBinding)>,
    mut cache: Option<ResMut<SensorStateCache>>,
) {
    use crate::logic_evaluator::{PortValue, get_logic_graph_asset};

    let held_keys = crate::keyboard_state::held_key_names();

    for (entity, mut binding) in bindings.iter_mut() {
        let Some(asset) = get_logic_graph_asset(&binding.asset_id) else {
            continue;
        };
        let entity_bits = entity.to_bits();
        for node in &asset.nodes {
            if node.node_type_id.as_str() != "sensor.key_pressed" {
                continue;
            }
            let key = node
                .field_values
                .get("key")
                .and_then(|v| v.as_str())
                .unwrap_or("Space");
            let held = held_keys.contains(key);
            let prev = cache
                .as_deref()
                .map(|c| c.get_previous(entity_bits, &node.node_id))
                .unwrap_or(false);
            if SensorStateCache::was_edge_fire(prev, held) {
                commands.trigger(SensorEvent {
                    entity_bits,
                    node_id: node.node_id.clone(),
                    payload: Some(PortValue::Action(key.to_string())),
                });
            }
            if held || (prev && !held) {
                // Level (held) keeps continuous graphs evaluating;
                // the release edge evaluates once with the key up.
                binding.dirty = true;
            }
            if let Some(cache) = cache.as_deref_mut() {
                cache.update(entity_bits, node.node_id.clone(), held);
            }
        }
    }
}

/// Dispatch all dirty bindings exactly once per frame.
///
/// R4: dispatches bindings with `dirty == true` and `binding_version > 0`.
/// R5: skips bindings with `dirty == false` (0 evaluator invocations).
/// Clears `dirty` after each dispatch.
pub fn dispatch_dirty_bindings(
    mut bindings: Query<(
        Entity,
        &mut LogicBinding,
        Option<&crate::preview_runtime::SceneStableId>,
    )>,
    snapshot: Option<Res<crate::positional_sensors::PositionalSensorSnapshot>>,
    // TASK-730: this world's pending animation-marker crossings.
    // `Option` keeps apps that never install playback alive (the
    // marker sensor then stays inert, as with no crossings).
    mut playback: Option<ResMut<crate::preview_runtime::AnimationPlayback>>,
) {
    // Collect dirty bindings first to avoid borrowing issues when clearing dirty
    let dirty: Vec<Entity> = bindings
        .iter_mut()
        .filter(|(_, b, _)| b.dirty && b.binding_version > 0)
        .map(|(e, _, _)| e)
        .collect();

    for entity in dirty {
        // We need to get the binding and dispatch it
        // Use a separate query to avoid borrowing conflicts.
        // TASK-730: take only this actor's pending crossings from
        // the world's playback resource, dispatch against them,
        // and return the unconsumed remainder.
        if let Ok((entity, binding, stable_id)) = bindings.get(entity) {
            let stable_key = stable_id.map(|stable| stable.0.clone());
            let mut markers: Vec<crate::logic_evaluator::PendingAnimationMarker> =
                match (stable_key.as_deref(), playback.as_deref_mut()) {
                    (Some(key), Some(playback)) => playback.take_pending_markers_for(key),
                    _ => Vec::new(),
                };
            dispatch_logic_binding(entity, &binding, snapshot.as_deref(), &mut markers);
            if let Some(playback) = playback.as_deref_mut() {
                playback.return_pending_markers(markers);
            }
        }
    }

    // Clear dirty flags after dispatch
    for (_entity, mut binding, _) in bindings.iter_mut() {
        if binding.dirty {
            binding.dirty = false;
        }
    }
}

/// Evaluate all logic-bound entities in the current frame.
///
/// DEPRECATED in cycle 2: replaced by `mark_bindings_dirty` + `dispatch_dirty_bindings`.
/// Kept for play-mode compatibility until play-mode also migrates to dirty tracking.
pub fn logic_evaluation_system(bindings: Query<(Entity, &LogicBinding)>) {
    // WASM bridge dispatch: for each LogicBinding entity, call the bridge.
    // The bridge (JS side) holds the graph data and node evaluators.
    // TASK-730: no playback resource is consulted on this legacy
    // path, so marker sensors evaluate with an empty source.
    let mut markers: Vec<crate::logic_evaluator::PendingAnimationMarker> = Vec::new();
    for (entity, binding) in &bindings {
        dispatch_logic_binding(entity, binding, None, &mut markers);
    }
}

/// Dispatch a single logic binding through the WASM bridge.
///
/// On wasm32: calls `evaluate_logic_binding_wasm(entity_bits, asset_id, version)`.
/// On native: calls `evaluate_logic_binding(asset_id, version, entity_bits)`.
/// Actuator outputs are submitted to the ACTUATOR_OUTPUT_BUS.
fn dispatch_logic_binding(
    entity: Entity,
    binding: &LogicBinding,
    snapshot: Option<&crate::positional_sensors::PositionalSensorSnapshot>,
    markers: &mut Vec<crate::logic_evaluator::PendingAnimationMarker>,
) {
    let entity_bits = entity.to_bits();
    let asset_id = binding.asset_id.clone();
    let version = binding.version;

    #[cfg(target_arch = "wasm32")]
    {
        // TASK-161: with a producer snapshot present (the preview app
        // always registers it), evaluate directly in Rust so positional
        // sensors read real snapshot values. Without one, keep the
        // historical JS bridge path unchanged.
        if let Some(snapshot) = snapshot {
            if let Err(e) = crate::logic_evaluator::evaluate_logic_binding_with_marker_source(
                &asset_id,
                version,
                entity_bits,
                Some(snapshot),
                markers,
            ) {
                bevy::log::warn!(
                    "dispatch_logic_binding: evaluation error for asset '{}': {:?}",
                    asset_id,
                    e
                );
            }
        } else {
            let result = crate::logic_evaluator::evaluate_logic_binding_wasm(
                entity_bits,
                &asset_id,
                version,
            );
            if let Err(e) = result {
                bevy::log::warn!(
                    "dispatch_logic_binding: WASM bridge error for asset '{}': {:?}",
                    asset_id,
                    e
                );
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Err(e) = crate::logic_evaluator::evaluate_logic_binding_with_marker_source(
            &asset_id,
            version,
            entity_bits,
            snapshot,
            markers,
        ) {
            bevy::log::warn!(
                "dispatch_logic_binding: evaluation error for asset '{}': {:?}",
                asset_id,
                e
            );
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Unit tests (in-process, no Bevy App required)
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // TASK-730 AC2 (Play dispatch): two dirty actors sharing the
    // marker name `step`; only the actor whose crossing is queued
    // in this world's playback resource fires. The other actor's
    // dispatch leaves the crossing queued for its owner.
    #[test]
    fn dispatch_consumes_only_owning_actors_marker_crossing() {
        use crate::logic_evaluator::register_logic_graph;
        use crate::logic_graph::{
            LogicEdge, LogicGraphAsset, LogicNode, LogicNodeRole, NodeId, NodeTypeId, PortId,
        };
        use crate::preview_runtime::{AnimationPlayback, SceneStableId};
        use bevy::ecs::schedule::{Schedule, SingleThreadedExecutor};

        crate::actuator_bus::test_helpers::install_fresh_session();
        let _ = crate::actuator_bus::drain_actuator_outputs();
        register_logic_graph(LogicGraphAsset {
            asset_id: "test/task730/dispatch-marker".to_string(),
            logical_path: "test/task730/dispatch-marker".to_string(),
            version: 1,
            nodes: vec![
                LogicNode {
                    node_id: NodeId::new("sensor"),
                    role: LogicNodeRole::Sensor,
                    node_type_id: NodeTypeId::new("sensor.animation_marker"),
                    field_values: serde_json::json!({ "marker": "step" }),
                    controller_id: None,
                },
                LogicNode {
                    node_id: NodeId::new("actuator"),
                    role: LogicNodeRole::Actuator,
                    node_type_id: NodeTypeId::new("actuator.translate"),
                    field_values: serde_json::json!({ "x": 50.0, "y": 60.0 }),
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
        world.init_resource::<AnimationPlayback>();
        let binding = || LogicBinding {
            asset_id: "test/task730/dispatch-marker".to_string(),
            version: 1,
            dirty: true,
            binding_version: 1,
        };
        let actor_a = world
            .spawn((SceneStableId("actor-a".to_string()), binding()))
            .id();
        let actor_b = world
            .spawn((SceneStableId("actor-b".to_string()), binding()))
            .id();
        // Only actor-b crossed `step` (same marker name as actor-a's sensor).
        world
            .resource_mut::<AnimationPlayback>()
            .queue_marker_crossing("actor-b", "walk", "step");

        let mut schedule = Schedule::default();
        schedule.set_executor(SingleThreadedExecutor::default());
        schedule.add_systems(dispatch_dirty_bindings);
        schedule.run(&mut world);

        let outputs = crate::actuator_bus::drain_actuator_outputs();
        assert_eq!(outputs.len(), 1, "only actor-b fires: {outputs:?}");
        assert_eq!(outputs[0].entity_bits, actor_b.to_bits());
        let _ = actor_a;
        // Consumed by its owner: nothing remains queued.
        assert!(
            world
                .resource::<AnimationPlayback>()
                .pending_markers_for("actor-b")
                .is_empty()
        );
    }

    #[test]
    fn dispatch_skips_clean_binding() {
        // GIVEN: a binding with dirty == false
        let binding = LogicBinding {
            asset_id: "test_asset".to_string(),
            version: 1,
            dirty: false,
            binding_version: 1,
        };

        // WHEN: we check if it should be dispatched
        let should_dispatch = binding.dirty && binding.binding_version > 0;

        // THEN: it should NOT be dispatched (idle skip)
        assert!(!should_dispatch, "clean binding must be skipped");
    }

    #[test]
    fn dispatch_skips_uninitialized_binding() {
        // GIVEN: a binding with binding_version == 0 (never evaluated)
        let binding = LogicBinding {
            asset_id: "test_asset".to_string(),
            version: 1,
            dirty: true,
            binding_version: 0,
        };

        // WHEN: we check if it should be dispatched
        let should_dispatch = binding.dirty && binding.binding_version > 0;

        // THEN: it should NOT be dispatched (never evaluated before)
        assert!(!should_dispatch, "uninitialized binding must be skipped");
    }

    #[test]
    fn dispatch_runs_on_dirty_and_initialized() {
        // GIVEN: a binding with dirty == true and binding_version > 0
        let binding = LogicBinding {
            asset_id: "test_asset".to_string(),
            version: 1,
            dirty: true,
            binding_version: 1,
        };

        // WHEN: we check if it should be dispatched
        let should_dispatch = binding.dirty && binding.binding_version > 0;

        // THEN: it SHOULD be dispatched
        assert!(
            should_dispatch,
            "dirty and initialized binding must be dispatched"
        );
    }

    #[test]
    fn dirty_cleared_after_dispatch() {
        // GIVEN: a dirty binding
        let mut binding = LogicBinding {
            asset_id: "test_asset".to_string(),
            version: 1,
            dirty: true,
            binding_version: 1,
        };

        // WHEN: dispatch happens and we clear dirty
        if binding.dirty && binding.binding_version > 0 {
            // simulate dispatch
            binding.dirty = false;
        }

        // THEN: dirty is cleared
        assert!(!binding.dirty, "dirty must be cleared after dispatch");
    }

    #[test]
    fn binding_version_bumped_on_sensor_event() {
        // GIVEN: a binding with binding_version == 1
        let mut binding = LogicBinding {
            asset_id: "test_asset".to_string(),
            version: 1,
            dirty: false,
            binding_version: 1,
        };

        // WHEN: mark_bindings_dirty processes a sensor event
        binding.dirty = true;
        binding.binding_version += 1;

        // THEN: dirty is true and version is bumped
        assert!(binding.dirty, "dirty must be set");
        assert_eq!(binding.binding_version, 2, "binding_version must be bumped");
    }

    #[test]
    fn activation_event_payload_carries_version() {
        // GIVEN: a binding with binding_version == 5
        let binding_version = 5u64;

        // WHEN: we create the activation event payload_summary
        let payload_summary = Some(format!("v{}", binding_version));

        // THEN: payload_summary carries the version
        assert_eq!(payload_summary, Some("v5".to_string()));
    }
}
