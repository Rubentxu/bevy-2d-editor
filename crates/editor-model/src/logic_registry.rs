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
