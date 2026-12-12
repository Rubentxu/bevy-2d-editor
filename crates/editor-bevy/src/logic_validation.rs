//! Logic Graph Validation — detects graph-shape and type-boundary defects.
//!
//! TASK-24 (H5.02, mirrors TASK-14/23): the pure validation logic
//! (`validate_logic_graph`, `LogicValidationIssue`, `LogicValidationIssueCode`)
//! moved to `editor_model::logic_validation` so it compiles and runs
//! headless with no runtime linkage. This module is now a re-export shim
//! so existing `crate::logic_validation::*` call sites (`lib.rs`
//! `get_validation_issues_wasm`, `logic_recipes` tests) are unchanged.
//! The unit tests moved with the logic; the contract tests below pin the
//! shim path (production global registry) to the golden issue lists
//! captured from the pre-move implementation.

pub use editor_model::logic_validation::{
    LogicValidationIssue, LogicValidationIssueCode, validate_logic_graph,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic_evaluator::global_node_registry;
    use crate::logic_graph::{
        LogicEdge, LogicGraphAsset, LogicNode, LogicNodeRole, NodeId, NodeTypeId, PortId,
    };

    fn make_asset(nodes: Vec<LogicNode>, edges: Vec<LogicEdge>) -> LogicGraphAsset {
        LogicGraphAsset {
            asset_id: "test_asset".to_string(),
            logical_path: "logic/test".to_string(),
            version: 1,
            nodes,
            edges,
            ..Default::default()
        }
    }

    fn contract_node(id: &str, role: LogicNodeRole, ty: &str) -> LogicNode {
        LogicNode {
            node_id: NodeId::new(id),
            role,
            node_type_id: NodeTypeId::new(ty),
            field_values: serde_json::json!({}),
            controller_id: None,
        }
    }

    fn contract_edge(from: &str, from_port: &str, to: &str, to_port: &str) -> LogicEdge {
        LogicEdge {
            from_node: NodeId::new(from),
            from_port: PortId::new(from_port),
            to_node: NodeId::new(to),
            to_port: PortId::new(to_port),
        }
    }

    fn dump(asset: &LogicGraphAsset) -> String {
        serde_json::to_string_pretty(&validate_logic_graph(asset, global_node_registry())).unwrap()
    }

    #[test]
    fn task24_contract_duplicate_node() {
        let asset = make_asset(
            vec![
                contract_node("node_x", LogicNodeRole::Sensor, "sensor.always"),
                contract_node("node_x", LogicNodeRole::Actuator, "actuator.jump"),
            ],
            vec![],
        );
        assert_eq!(
            dump(&asset),
            r#"[
  {
    "code": "duplicate-node-id",
    "asset_id": "test_asset",
    "message": "duplicate node id 'node_x'",
    "affected_node_ids": [
      "node_x"
    ]
  }
]"#
        );
    }

    #[test]
    fn task24_contract_dangling_edge() {
        let asset = make_asset(
            vec![contract_node(
                "node_a",
                LogicNodeRole::Sensor,
                "sensor.always",
            )],
            vec![contract_edge("node_a", "tick", "node_b", "cond")],
        );
        assert_eq!(
            dump(&asset),
            r#"[
  {
    "code": "dangling-edge-endpoint",
    "asset_id": "test_asset",
    "message": "edge references undefined node 'node_b'",
    "affected_node_ids": [
      "node_b"
    ]
  }
]"#
        );
    }

    #[test]
    fn task24_contract_invalid_port_missing() {
        let asset = make_asset(
            vec![
                contract_node("node_a", LogicNodeRole::Sensor, "sensor.always"),
                contract_node("node_b", LogicNodeRole::Controller, "controller.and"),
            ],
            vec![contract_edge("node_a", "nonexistent_out", "node_b", "a")],
        );
        assert_eq!(
            dump(&asset),
            r#"[
  {
    "code": "invalid-port-type",
    "asset_id": "test_asset",
    "message": "port 'nonexistent_out' not found in outputs of node 'node_a'",
    "affected_node_ids": [
      "node_a",
      "node_b"
    ]
  }
]"#
        );
    }

    #[test]
    fn task24_contract_invalid_port_mismatch() {
        let asset = make_asset(
            vec![
                contract_node("node_a", LogicNodeRole::Sensor, "sensor.collision"),
                contract_node("node_b", LogicNodeRole::Controller, "controller.and"),
            ],
            vec![contract_edge("node_a", "collision", "node_b", "a")],
        );
        assert_eq!(
            dump(&asset),
            r#"[
  {
    "code": "invalid-port-type",
    "asset_id": "test_asset",
    "message": "port type mismatch: 'float' (source output) vs 'bool' (target input) on edge node_a -> node_b",
    "affected_node_ids": [
      "node_a",
      "node_b"
    ]
  }
]"#
        );
    }

    #[test]
    fn task24_contract_cycle() {
        let asset = make_asset(
            vec![
                contract_node("node_a", LogicNodeRole::Controller, "controller.and"),
                contract_node("node_b", LogicNodeRole::Controller, "controller.if"),
            ],
            vec![
                contract_edge("node_a", "out", "node_b", "condition"),
                contract_edge("node_b", "done", "node_a", "a"),
            ],
        );
        assert_eq!(
            dump(&asset),
            r#"[
  {
    "code": "invalid-port-type",
    "asset_id": "test_asset",
    "message": "port type mismatch: 'action' (source output) vs 'bool' (target input) on edge node_b -> node_a",
    "affected_node_ids": [
      "node_b",
      "node_a"
    ]
  },
  {
    "code": "cycle",
    "asset_id": "test_asset",
    "message": "cycle detected in logic graph",
    "affected_node_ids": []
  }
]"#
        );
    }

    #[test]
    fn task24_contract_dangling_controller() {
        let mut ctrl = contract_node("ctrl_1", LogicNodeRole::Controller, "rust-controller");
        ctrl.controller_id = Some("ghost.controller".to_string());
        let asset = make_asset(vec![ctrl], vec![]);
        assert_eq!(
            dump(&asset),
            r#"[
  {
    "code": "dangling-controller-ref",
    "asset_id": "test_asset",
    "message": "rust-controller node 'ctrl_1' references unknown controller 'ghost.controller'",
    "affected_node_ids": [
      "ctrl_1"
    ]
  }
]"#
        );
    }

    #[test]
    fn task24_contract_clean_graph() {
        let asset = make_asset(
            vec![
                contract_node("sensor", LogicNodeRole::Sensor, "sensor.always"),
                contract_node("and", LogicNodeRole::Controller, "controller.and"),
                contract_node("if", LogicNodeRole::Controller, "controller.if"),
            ],
            vec![
                contract_edge("sensor", "tick", "and", "a"),
                contract_edge("and", "out", "if", "condition"),
            ],
        );
        assert_eq!(dump(&asset), "[]");
    }
}
