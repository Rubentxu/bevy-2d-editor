//! Logic node registry — pure descriptor/evaluator dispatch types.
//!
//! TASK-24 (H5.02): `PortValueType`, `PortSpec`, `NodeDescriptor`,
//! `ParamSpec`, the `NodeEvaluator` dispatch trait, and
//! `LogicNodeRegistry` moved here from the runtime crate
//! (`logic_evaluator.rs`) so logic graph validation
//! (`crate::logic_validation::validate_logic_graph`) compiles and runs
//! headless with no runtime linkage. The registry holds plain
//! `HashMap`s; `descriptor()` and `get_controller()` are pure lookups.
//!
//! What stayed behind in the runtime crate: the concrete evaluator
//! implementations, the built-in seeding function, the process-global
//! singleton accessor, the in-memory graph-asset store, and evaluation
//! dispatch. Those reach runtime state and are not needed by validation.

use crate::logic_graph::{LogicNode, LogicNodeRole, NodeTypeId};
use crate::runtime::PortValue;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Port specification for a single input or output port.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortSpec {
    /// Stable port identifier used by edges (`LogicEdge.from_port` /
    /// `LogicEdge.to_port`).
    pub port_id: String,
    /// Value type carried by this port.
    pub value_type: PortValueType,
    /// Human-readable label for editor UI.
    pub display_name: String,
}

/// Value type enumeration — mirrors the PortValue variants.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortValueType {
    /// Boolean flag value.
    Bool,
    /// Scalar float value.
    Float,
    /// Two-dimensional vector value.
    Vec2,
    /// Reference to another entity by name.
    EntityRef,
    /// Named action/signal value.
    Action,
}

/// Node descriptor — metadata for a node type used by the registry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeDescriptor {
    /// Node type this descriptor describes.
    pub node_type_id: NodeTypeId,
    /// Role of nodes of this type in the Sensor → Controller → Actuator flow.
    pub role: LogicNodeRole,
    /// Human-readable label for editor UI.
    pub display_name: String,
    /// Palette category grouping this node type.
    pub category: String,
    /// Input ports accepted by nodes of this type.
    pub inputs: Vec<PortSpec>,
    /// Output ports produced by nodes of this type.
    pub outputs: Vec<PortSpec>,
}

/// Parameter specification for a node type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParamSpec {
    /// Parameter name as stored in `LogicNode.field_values`.
    pub name: String,
    /// Value type expected for this parameter.
    pub value_type: PortValueType,
    /// Default value when the parameter is absent, if any.
    pub default: Option<serde_json::Value>,
}

/// NodeEvaluator dispatch trait — ADR-0011 §D2.
///
/// Evaluators are stateless; all configuration lives in `LogicNode.field_values`.
/// The trait is `Send + Sync` to support multi-threaded dispatch schedulers.
pub trait NodeEvaluator: Send + Sync {
    /// Evaluate this node with the given input values.
    /// Returns output values for each output port.
    fn evaluate(&self, node: &LogicNode, inputs: &[PortValue]) -> Vec<PortValue>;
}

// ─────────────────────────────────────────────────────────────────────────────
// Registry — dual-keyed by NodeTypeId and controller_id
// ─────────────────────────────────────────────────────────────────────────────

/// Node registry — dual-keyed by NodeTypeId and controller_id.
pub struct LogicNodeRegistry {
    by_node_type: HashMap<NodeTypeId, Box<dyn NodeEvaluator>>,
    by_controller_id: HashMap<String, Box<dyn NodeEvaluator>>,
    descriptors: HashMap<NodeTypeId, NodeDescriptor>,
}

impl LogicNodeRegistry {
    /// Create a new empty registry.
    pub fn new() -> Self {
        Self {
            by_node_type: HashMap::new(),
            by_controller_id: HashMap::new(),
            descriptors: HashMap::new(),
        }
    }

    /// Get an evaluator by NodeTypeId.
    pub fn get_evaluator(&self, node_type_id: &NodeTypeId) -> Option<&dyn NodeEvaluator> {
        self.by_node_type.get(node_type_id).map(|e| e.as_ref())
    }

    /// Get an evaluator by controller_id (for RustController nodes).
    pub fn get_controller(&self, controller_id: &str) -> Option<&dyn NodeEvaluator> {
        self.by_controller_id.get(controller_id).map(|e| e.as_ref())
    }

    /// Get the descriptor for a node type.
    pub fn descriptor(&self, node_type_id: &NodeTypeId) -> Option<&NodeDescriptor> {
        self.descriptors.get(node_type_id)
    }

    /// Get all descriptors as a slice.
    pub fn all_descriptors(&self) -> &HashMap<NodeTypeId, NodeDescriptor> {
        &self.descriptors
    }

    /// Register a built-in evaluator with its descriptor (OCP insertion point).
    pub fn register_builtin(
        &mut self,
        evaluator: Box<dyn NodeEvaluator>,
        descriptor: NodeDescriptor,
    ) {
        let node_type_id = descriptor.node_type_id.clone();
        self.by_node_type.insert(node_type_id.clone(), evaluator);
        self.descriptors.insert(node_type_id, descriptor);
    }

    /// Register a controller evaluator by controller_id.
    pub fn register_controller(&mut self, controller_id: &str, evaluator: Box<dyn NodeEvaluator>) {
        self.by_controller_id
            .insert(controller_id.to_string(), evaluator);
    }
}

impl Default for LogicNodeRegistry {
    fn default() -> Self {
        Self::new()
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Per-destination support of the built-in node types (TASK-593, BR-01 R22)
// ─────────────────────────────────────────────────────────────────────────────
//
// Derived from the REAL executor, not from the authoring catalog:
//
// - Evaluation: `editor_bevy::logic_evaluator::seed_builtin_evaluators`
//   registers exactly the 15 types in [`builtin_node_support`]; the
//   shared pre-flight (`LogicError::UnsupportedNode`, TASK-579) blocks
//   any graph containing another type before a single node runs, in
//   every destination that evaluates (preview, headless, window).
// - Actuator submission: `submit_actuator_outputs_from_node` maps each
//   actuator type to a bus field (`impulse`, `velocity_x|y`,
//   `translation`, `animation`, `health_delta`, `<signal_id>`).
// - Application per destination:
//   - Editor preview: `actuator_bus::apply_actuator_outputs` consumes
//     translation/rotation/scale/color/animation/impulse/velocity_*;
//     `health_delta` and signal fields fall through its silent
//     unknown-field arm.
//   - SDK/headless: `evaluate_logic_binding_headless` returns the
//     drained bus outputs to the caller (TASK-579 evidence: the jump
//     recipe's impulse/velocity axes) — applying them is the caller's
//     job, so a submitted output counts as delivered there.
//   - Window/Player: `play-window`'s `evaluate_logic_bindings_headless`
//     consumes only `velocity_x|y` and `impulse` on its PlatformBody.
//   - Export: `game_build` packages the precompiled `play-window`
//     binary as the player template, so export applies exactly what
//     the window consumes.
// - Sensor inputs: positional sensors (`sensor.collision`,
//   `sensor.proximity`) read a live snapshot only in the preview
//   (TASK-161); headless/window pass `None` and keep inert evaluator
//   defaults. `sensor.animation_marker` markers are produced only by
//   preview playback. `sensor.key_pressed` has a live source in every
//   destination (preview legacy fallback, headless/window held keys).
//
// This table is the pure-data mirror of that executor behaviour (the
// model crate cannot link the Bevy registry). The integration test
// `logic_destination_support` in editor-application probes the real
// `global_node_registry()` and the authoring descriptors against it,
// so seeding a new evaluator without updating the table fails a test.

/// A destination a logic graph can be authored for, executed in, or
/// shipped to (TASK-593).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LogicDestination {
    /// In-editor Play/edit preview (Bevy `App` in the editor).
    EditorPreview,
    /// SDK/headless evaluation (`evaluate_logic_binding_headless`).
    SdkHeadless,
    /// Standalone window Player (`play-window` binary).
    WindowPlayer,
    /// Exported package: data plus the `play-window` template binary.
    Export,
}

impl LogicDestination {
    /// Stable lowercase token used in plan diagnostics.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::EditorPreview => "preview",
            Self::SdkHeadless => "headless",
            Self::WindowPlayer => "window",
            Self::Export => "export",
        }
    }

    /// Every destination, in inventory order.
    pub const ALL: [Self; 4] = [
        Self::EditorPreview,
        Self::SdkHeadless,
        Self::WindowPlayer,
        Self::Export,
    ];
}

/// How one built-in node type behaves in one destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DestinationSupport {
    /// Evaluates with live inputs and (for actuators) its output is
    /// applied by the destination — or, headless, returned to the
    /// caller. For sensors/controllers: runs on real inputs.
    Works,
    /// The evaluator runs and submits its actuator output, but the
    /// destination has no applier for that bus field, so the effect
    /// is silently dropped there.
    EvaluatesNotApplied,
    /// The evaluator runs on an inert default input (no live sensor
    /// producer in this destination), so it can never fire there.
    EvaluatesInert,
}

/// Per-destination support of one built-in node type (TASK-593).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeTypeSupport {
    /// Built-in node type id (descriptor + seeded evaluator share it).
    pub node_type_id: &'static str,
    /// Sensor / controller / actuator role.
    pub role: LogicNodeRole,
    /// Support in the editor preview.
    pub preview: DestinationSupport,
    /// Support in SDK/headless evaluation.
    pub headless: DestinationSupport,
    /// Support in the window Player.
    pub window: DestinationSupport,
    /// Support in the exported package (play-window template).
    pub export: DestinationSupport,
}

impl NodeTypeSupport {
    /// Support of this type in one destination.
    pub fn support(&self, destination: LogicDestination) -> DestinationSupport {
        match destination {
            LogicDestination::EditorPreview => self.preview,
            LogicDestination::SdkHeadless => self.headless,
            LogicDestination::WindowPlayer => self.window,
            LogicDestination::Export => self.export,
        }
    }
}

use DestinationSupport::{EvaluatesInert as Inert, EvaluatesNotApplied as NotApplied, Works};

/// The 15 built-in node types and their per-destination support,
/// derived from the seeded executor and each destination's actuator
/// applier / sensor producers (see the section header above).
pub fn builtin_node_support() -> &'static [NodeTypeSupport] {
    use LogicNodeRole::{Actuator, Controller, Sensor};
    &[
        // ── Sensors ────────────────────────────────────────────────────
        NodeTypeSupport {
            node_type_id: "sensor.always",
            role: Sensor,
            preview: Works,
            headless: Works,
            window: Works,
            export: Works,
        },
        NodeTypeSupport {
            node_type_id: "sensor.key_pressed",
            role: Sensor,
            preview: Works,
            headless: Works,
            window: Works,
            export: Works,
        },
        NodeTypeSupport {
            node_type_id: "sensor.collision",
            role: Sensor,
            preview: Works,
            headless: Inert,
            window: Inert,
            export: Inert,
        },
        NodeTypeSupport {
            node_type_id: "sensor.proximity",
            role: Sensor,
            preview: Works,
            headless: Inert,
            window: Inert,
            export: Inert,
        },
        NodeTypeSupport {
            node_type_id: "sensor.animation_marker",
            role: Sensor,
            preview: Works,
            headless: Inert,
            window: Inert,
            export: Inert,
        },
        // ── Controllers (pure; live everywhere) ────────────────────────
        NodeTypeSupport {
            node_type_id: "controller.if",
            role: Controller,
            preview: Works,
            headless: Works,
            window: Works,
            export: Works,
        },
        NodeTypeSupport {
            node_type_id: "controller.and",
            role: Controller,
            preview: Works,
            headless: Works,
            window: Works,
            export: Works,
        },
        NodeTypeSupport {
            node_type_id: "controller.gate",
            role: Controller,
            preview: Works,
            headless: Works,
            window: Works,
            export: Works,
        },
        NodeTypeSupport {
            node_type_id: "controller.compare",
            role: Controller,
            preview: Works,
            headless: Works,
            window: Works,
            export: Works,
        },
        // ── Actuators ──────────────────────────────────────────────────
        NodeTypeSupport {
            node_type_id: "actuator.translate",
            role: Actuator,
            preview: Works,
            headless: Works,
            window: NotApplied,
            export: NotApplied,
        },
        NodeTypeSupport {
            node_type_id: "actuator.apply_impulse",
            role: Actuator,
            preview: Works,
            headless: Works,
            window: Works,
            export: Works,
        },
        NodeTypeSupport {
            node_type_id: "actuator.set_velocity",
            role: Actuator,
            preview: Works,
            headless: Works,
            window: Works,
            export: Works,
        },
        NodeTypeSupport {
            node_type_id: "actuator.modify_health",
            role: Actuator,
            preview: NotApplied,
            headless: Works,
            window: NotApplied,
            export: NotApplied,
        },
        NodeTypeSupport {
            node_type_id: "actuator.emit_signal",
            role: Actuator,
            preview: NotApplied,
            headless: Works,
            window: NotApplied,
            export: NotApplied,
        },
        NodeTypeSupport {
            node_type_id: "actuator.set_animation",
            role: Actuator,
            // Preview applies "animation" when the entity has an
            // animation consumer (clip binding + playback resource);
            // without one it diagnoses and drops the intent.
            preview: Works,
            headless: Works,
            window: NotApplied,
            export: NotApplied,
        },
    ]
}

/// Support of one built-in node type, or `None` when the type has no
/// seeded executor (unknown or authoring-only types included).
pub fn node_type_support(node_type_id: &str) -> Option<&'static NodeTypeSupport> {
    builtin_node_support()
        .iter()
        .find(|support| support.node_type_id == node_type_id)
}

#[cfg(test)]
mod support_tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn table_covers_fifteen_types_without_duplicates() {
        let table = builtin_node_support();
        assert_eq!(table.len(), 15);
        let ids: BTreeSet<&str> = table.iter().map(|s| s.node_type_id).collect();
        assert_eq!(ids.len(), table.len(), "node type ids must be unique");
        let count = |role: LogicNodeRole| table.iter().filter(|s| s.role == role).count();
        assert_eq!(count(LogicNodeRole::Sensor), 5);
        assert_eq!(count(LogicNodeRole::Controller), 4);
        assert_eq!(count(LogicNodeRole::Actuator), 6);
    }

    #[test]
    fn unknown_type_has_no_support_entry() {
        assert!(node_type_support("actuator.bogus_xyz").is_none());
        assert!(node_type_support("controller.not").is_none());
        assert!(node_type_support("sensor.always").is_some());
    }

    #[test]
    fn export_applies_only_velocity_and_impulse_actuators() {
        for support in builtin_node_support() {
            if support.role == LogicNodeRole::Actuator {
                let applies =
                    support.support(LogicDestination::Export) == DestinationSupport::Works;
                let expected = matches!(
                    support.node_type_id,
                    "actuator.apply_impulse" | "actuator.set_velocity"
                );
                assert_eq!(applies, expected, "{}", support.node_type_id);
            }
        }
    }
}
