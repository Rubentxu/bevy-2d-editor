//! Logic Graph data model for visual behavior authoring.
//!
//! ADR-0047 split complete:
//! - Pure types (NodeId, PortId, NodeTypeId, LogicNodeRole, LogicNode, LogicEdge,
//!   LogicGraphAsset, LogicInstance, helper functions) live in `editor_model::logic_graph`.
//! - `LogicBinding` with `#[derive(Component)]` lives in `bevy_logic_binding.rs`.
//!
//! This module is now a thin re-export wrapper. All pure types are re-exported
//! from `editor_model::logic_graph` so existing call sites are unaffected.
//! The WASM persistence helpers (save/load) remain here as they need Bevy/WASM.

pub use editor_model::logic_graph::{
    LogicEdge, LogicGraphAsset, LogicGraphCatalogEntry, LogicInstance, LogicNode, LogicNodeRole,
    NodeId, NodeTypeId, PortId, count_logic_bindings, editor_logic_binding_component,
    find_dangling_edge_nodes, find_duplicate_node_id,
};

// `LogicGraphCatalogEntry` lives in `editor_model::logic_graph` (TASK-14)
// and is re-exported above so existing `crate::logic_graph::` paths hold.

// ─────────────────────────────────────────────────────────────────────────────
// OPFS persistence helpers (parallel to scene_asset persistence patterns)
// ─────────────────────────────────────────────────────────────────────────────

/// Save a LogicGraphAsset body to OPFS at `logic_graphs/<logical_path>.logic.json`.
/// The catalog entry must be saved separately first (ADR-0019: catalog-first).
#[cfg(target_arch = "wasm32")]
pub async fn save_logic_graph_body(asset: &LogicGraphAsset) -> Result<(), String> {
    let path = crate::persistence::logic_graph_path(&asset.logical_path);
    let json = serde_json::to_string(asset).map_err(|e| e.to_string())?;
    crate::js_save_file(&path, &json).await
}

/// Load a LogicGraphAsset body from OPFS by logical_path.
#[cfg(target_arch = "wasm32")]
pub async fn load_logic_graph_body(logical_path: &str) -> Result<LogicGraphAsset, String> {
    let path = crate::persistence::logic_graph_path(logical_path);
    let json = crate::js_load_file(&path).await?;
    serde_json::from_str(&json).map_err(|e| e.to_string())
}

/// Non-WASM targets have no OPFS persistence: fail closed instead of
/// reporting a successful save that persisted nothing (TASK-715). The
/// WASM `create_logic_graph_asset` caller already treats an `Err` here
/// as a logged, non-fatal OPFS failure.
#[cfg(not(target_arch = "wasm32"))]
pub async fn save_logic_graph_body(_asset: &LogicGraphAsset) -> Result<(), String> {
    Err("save_logic_graph_body unsupported on non-WASM target: no OPFS persistence available"
        .to_string())
}

/// Placeholder for non-WASM targets.
#[cfg(not(target_arch = "wasm32"))]
pub async fn load_logic_graph_body(_logical_path: &str) -> Result<LogicGraphAsset, String> {
    Err("load_logic_graph_body not available on non-WASM target".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Pure serde roundtrips live in the owner module
    // (`editor_model::logic_graph` tests); this shim keeps only tests
    // that accredit the bevy re-export/adapter surface (TASK-715 AC4).

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn native_save_does_not_report_false_success() {
        // Regression (TASK-715): the non-WASM shim used to return Ok(())
        // without persisting anything. It must fail closed, like load.
        let asset = LogicGraphAsset {
            asset_id: "lga_native".to_string(),
            logical_path: "logic/native".to_string(),
            version: 1,
            ..Default::default()
        };
        // The native shim future is ready immediately; poll once with a
        // no-op waker instead of pulling in an executor dependency.
        use std::future::Future;
        use std::task::{Context, Poll};
        let mut fut = Box::pin(save_logic_graph_body(&asset));
        let waker = std::task::Waker::noop().clone();
        let result = match fut.as_mut().poll(&mut Context::from_waker(&waker)) {
            Poll::Ready(r) => r,
            Poll::Pending => panic!("native save shim must resolve immediately"),
        };
        assert!(result.is_err(), "native save must not report success");
    }

    #[test]
    fn node_carries_role_type_id_and_field_values() {
        let node = LogicNode {
            node_id: NodeId::new("sensor_1"),
            role: LogicNodeRole::Controller,
            node_type_id: NodeTypeId::new("controller.if"),
            field_values: serde_json::json!({"condition": "health < 0"}),
            controller_id: None,
        };
        let json = serde_json::to_string(&node).unwrap();
        let parsed: LogicNode = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.role, LogicNodeRole::Controller);
        assert_eq!(parsed.node_type_id.as_str(), "controller.if");
        assert_eq!(parsed.field_values["condition"], "health < 0");
    }

    #[test]
    fn rust_controller_node_carries_controller_id_when_present() {
        let node = LogicNode {
            node_id: NodeId::new("ctrl_1"),
            role: LogicNodeRole::Controller,
            node_type_id: NodeTypeId::new("rust-controller"),
            field_values: serde_json::json!({}),
            controller_id: Some("if_controller".to_string()),
        };
        let json = serde_json::to_string(&node).unwrap();
        let parsed: LogicNode = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.controller_id.as_deref(), Some("if_controller"));
    }

    #[test]
    fn logic_instance_projects_to_editor_logic_binding_component() {
        let instance = LogicInstance {
            asset_id: "lga_jump".to_string(),
            version: 3,
        };
        let component = editor_logic_binding_component(&instance);
        assert_eq!(component.type_id, "editor.LogicBinding");
        assert_eq!(component.values["asset_id"], "lga_jump");
        assert_eq!(component.values["version"], 3);
    }

    #[test]
    fn find_duplicate_node_id_detects_duplicates() {
        let node_a = LogicNode {
            node_id: NodeId::new("node_x"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.key_down"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        let node_b = LogicNode {
            node_id: NodeId::new("node_x"), // duplicate!
            role: LogicNodeRole::Actuator,
            node_type_id: NodeTypeId::new("actuator.jump"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        let asset = LogicGraphAsset {
            asset_id: "lga_test".to_string(),
            logical_path: "logic/test".to_string(),
            version: 1,
            nodes: vec![node_a, node_b],
            ..Default::default()
        };
        let dups = find_duplicate_node_id(&asset);
        assert_eq!(dups.len(), 1);
        assert_eq!(dups[0].as_str(), "node_x");
    }

    #[test]
    fn find_duplicate_node_id_returns_empty_when_unique() {
        let node_a = LogicNode {
            node_id: NodeId::new("node_a"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.key_down"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        let node_b = LogicNode {
            node_id: NodeId::new("node_b"),
            role: LogicNodeRole::Actuator,
            node_type_id: NodeTypeId::new("actuator.jump"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        let asset = LogicGraphAsset {
            asset_id: "lga_test".to_string(),
            logical_path: "logic/test".to_string(),
            version: 1,
            nodes: vec![node_a, node_b],
            ..Default::default()
        };
        let dups = find_duplicate_node_id(&asset);
        assert!(dups.is_empty());
    }

    #[test]
    fn find_dangling_edge_nodes_detects_missing_target() {
        let node_a = LogicNode {
            node_id: NodeId::new("node_a"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.key_down"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        let edge = LogicEdge {
            from_node: NodeId::new("node_a"),
            from_port: PortId::new("out"),
            to_node: NodeId::new("node_b"), // does not exist!
            to_port: PortId::new("in"),
        };
        let asset = LogicGraphAsset {
            asset_id: "lga_test".to_string(),
            logical_path: "logic/test".to_string(),
            version: 1,
            nodes: vec![node_a],
            edges: vec![edge],
            ..Default::default()
        };
        let dangling = find_dangling_edge_nodes(&asset);
        assert_eq!(dangling.len(), 1);
        assert_eq!(dangling[0].as_str(), "node_b");
    }

    #[test]
    fn find_dangling_edge_nodes_returns_empty_when_all_valid() {
        let node_a = LogicNode {
            node_id: NodeId::new("node_a"),
            role: LogicNodeRole::Sensor,
            node_type_id: NodeTypeId::new("sensor.key_down"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        let node_b = LogicNode {
            node_id: NodeId::new("node_b"),
            role: LogicNodeRole::Actuator,
            node_type_id: NodeTypeId::new("actuator.jump"),
            field_values: serde_json::json!({}),
            controller_id: None,
        };
        let edge = LogicEdge {
            from_node: NodeId::new("node_a"),
            from_port: PortId::new("out"),
            to_node: NodeId::new("node_b"),
            to_port: PortId::new("in"),
        };
        let asset = LogicGraphAsset {
            asset_id: "lga_test".to_string(),
            logical_path: "logic/test".to_string(),
            version: 1,
            nodes: vec![node_a, node_b],
            edges: vec![edge],
            ..Default::default()
        };
        let dangling = find_dangling_edge_nodes(&asset);
        assert!(dangling.is_empty());
    }

    #[test]
    fn count_logic_bindings_counts_editor_logic_binding() {
        use editor_model::ComponentInstance;
        let components = vec![
            ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
                values: serde_json::json!({}),
            },
            ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("editor.LogicBinding"),
                values: serde_json::json!({"asset_id": "lga_1"}),
            },
            ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("editor.Name"),
                values: serde_json::json!({"name": "Bob"}),
            },
            ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("editor.LogicBinding"),
                values: serde_json::json!({"asset_id": "lga_2"}),
            },
        ];
        let count = count_logic_bindings(&components);
        assert_eq!(count, 2);
    }

    #[test]
    fn count_logic_bindings_returns_zero_when_none() {
        use editor_model::ComponentInstance;
        let components = vec![
            ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
                values: serde_json::json!({}),
            },
            ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("editor.Name"),
                values: serde_json::json!({"name": "Bob"}),
            },
        ];
        let count = count_logic_bindings(&components);
        assert_eq!(count, 0);
    }

    #[test]
    fn builtin_field_defaults_to_false_when_absent() {
        let json = r#"{
            "asset_id": "lga_jump",
            "logical_path": "logic/jump",
            "version": 1,
            "nodes": [],
            "edges": []
        }"#;
        let parsed: LogicGraphAsset = serde_json::from_str(json).unwrap();
        assert!(!parsed.builtin);
    }

    #[test]
    fn builtin_field_round_trips_true() {
        let asset = LogicGraphAsset {
            asset_id: "lga_recipe_jump".to_string(),
            logical_path: "recipes/platformer_jump".to_string(),
            version: 1,
            builtin: true,
            ..Default::default()
        };
        let json = serde_json::to_string(&asset).unwrap();
        let parsed: LogicGraphAsset = serde_json::from_str(&json).unwrap();
        assert!(parsed.builtin);
    }

    #[test]
    fn builtin_field_round_trips_false() {
        let asset = LogicGraphAsset {
            asset_id: "lga_user".to_string(),
            logical_path: "logic/my_graph".to_string(),
            version: 1,
            builtin: false,
            ..Default::default()
        };
        let json = serde_json::to_string(&asset).unwrap();
        let parsed: LogicGraphAsset = serde_json::from_str(&json).unwrap();
        assert!(!parsed.builtin);
    }
}
