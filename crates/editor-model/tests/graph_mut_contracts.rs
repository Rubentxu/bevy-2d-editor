//! TASK-35 — GraphMut endpoint contract tests.
//!
//! An edge whose topology contradicts its payload must not be storable:
//! `add_edge(src, dst, data)` where the endpoint-carrying payload names
//! different nodes than `src`/`dst` must be rejected and nothing stored.
use std::collections::BTreeMap;

use editor_model::graph_kernel::scene_asset_dialect::SceneAssetDialectMut;
use editor_model::graph_kernel::world_dialect::WorldGraphDialectMut;
use editor_model::scene_asset::SceneAssetMetadata;
use editor_model::{
    Graph, GraphKernelError, GraphMut, LayoutPolicy, LinkDirection, LogicEdge, LogicGraphAsset,
    LogicGraphDialectMut, LogicNode, LogicNodeRole, NodeId, NodeTypeId, PortId, RelationshipKind,
    SceneAssetDocument, SceneAssetEntity, SceneAssetLocalId, SceneAssetRelationship,
    SceneAssetRole, StreamingPolicy, WorldDocument, WorldId, WorldLevelRef, WorldLink,
    WorldLinkKind,
};

fn logic_node(id: &str) -> LogicNode {
    LogicNode {
        node_id: NodeId::new(id),
        role: LogicNodeRole::Sensor,
        node_type_id: NodeTypeId::new("sensor.generic"),
        field_values: serde_json::Value::Null,
        controller_id: None,
    }
}

fn logic_edge(from: &str, to: &str) -> LogicEdge {
    LogicEdge {
        from_node: NodeId::new(from),
        from_port: PortId::new("out"),
        to_node: NodeId::new(to),
        to_port: PortId::new("in"),
    }
}

fn logic_asset(ids: &[&str]) -> LogicGraphAsset {
    let mut asset = LogicGraphAsset::default();
    asset.nodes = ids.iter().map(|id| logic_node(id)).collect();
    asset
}

fn scene_entity(id: &str) -> SceneAssetEntity {
    SceneAssetEntity {
        local_id: SceneAssetLocalId::new(id),
        local_path: id.to_string(),
        name: id.to_string(),
        components: vec![],
        extension_data: BTreeMap::new(),
    }
}

fn scene_rel(from: &str, to: &str, kind: RelationshipKind) -> SceneAssetRelationship {
    SceneAssetRelationship {
        from_local_id: SceneAssetLocalId::new(from),
        to_local_id: SceneAssetLocalId::new(to),
        kind,
        field_path: None,
    }
}

fn scene_doc(ids: &[&str]) -> SceneAssetDocument {
    SceneAssetDocument {
        asset_id: "asset".to_string(),
        logical_path: "test/asset".to_string(),
        role: SceneAssetRole::Actor,
        version: 1,
        entities: ids.iter().map(|id| scene_entity(id)).collect(),
        relationships: vec![],
        exposed_properties: vec![],
        metadata: SceneAssetMetadata::default(),
        layers: vec![],
        extension_data: BTreeMap::new(),
    }
}

fn world_level(id: &str) -> WorldLevelRef {
    WorldLevelRef {
        level_id: id.to_string(),
        asset_ref: format!("levels/{id}"),
        position: [0.0, 0.0],
        dimensions: None,
        tags: Vec::new(),
        streaming: StreamingPolicy::AlwaysResident,
    }
}

fn world_link(from: &str, to: &str) -> WorldLink {
    WorldLink {
        id: format!("{from}-{to}"),
        from: from.to_string(),
        to: to.to_string(),
        direction: LinkDirection::East,
        kind: WorldLinkKind::OneWay,
        entrance: None,
        exit: None,
    }
}

fn world_doc(ids: &[&str]) -> WorldDocument {
    WorldDocument {
        id: WorldId::new("test-world"),
        name: "Test".to_string(),
        version: 1,
        layout_policy: LayoutPolicy::Free,
        levels: ids.iter().map(|id| world_level(id)).collect(),
        links: vec![],
        updated_at: 0,
        extension_data: BTreeMap::new(),
    }
}

#[test]
fn logic_add_edge_rejects_payload_endpoints_discordant_with_args() {
    let mut asset = logic_asset(&["a", "b", "c"]);
    let mut d = LogicGraphDialectMut::new(&mut asset);
    let a = d.node_index_of(&NodeId::new("a")).unwrap();
    let b = d.node_index_of(&NodeId::new("b")).unwrap();
    // Args say a->b; payload says c->a.
    let result = d.add_edge(a, b, logic_edge("c", "a"));
    assert!(
        matches!(result, Err(GraphKernelError::EndpointMismatch { src, dst }) if src == a && dst == b),
        "discordant edge must be rejected as EndpointMismatch, got {result:?}"
    );
    assert_eq!(d.edge_count(), 0, "nothing must be stored");
}

#[test]
fn logic_add_edge_rejects_ghost_payload_endpoint() {
    let mut asset = logic_asset(&["a", "b"]);
    let mut d = LogicGraphDialectMut::new(&mut asset);
    let a = d.node_index_of(&NodeId::new("a")).unwrap();
    let b = d.node_index_of(&NodeId::new("b")).unwrap();
    let result = d.add_edge(a, b, logic_edge("ghost", "b"));
    assert!(
        matches!(result, Err(GraphKernelError::EndpointMismatch { .. })),
        "payload naming an unknown node must be rejected, got {result:?}"
    );
    assert_eq!(d.edge_count(), 0);
}

#[test]
fn logic_add_edge_concordant_still_accepted() {
    let mut asset = logic_asset(&["a", "b"]);
    let mut d = LogicGraphDialectMut::new(&mut asset);
    let a = d.node_index_of(&NodeId::new("a")).unwrap();
    let b = d.node_index_of(&NodeId::new("b")).unwrap();
    let idx = d
        .add_edge(a, b, logic_edge("a", "b"))
        .expect("concordant edge");
    assert_eq!(d.edge_endpoints(idx), Some((a, b)));
}

#[test]
fn scene_add_edge_rejects_payload_endpoints_discordant_with_args() {
    let mut doc = scene_doc(&["a", "b", "c"]);
    {
        let mut d = SceneAssetDialectMut::new(&mut doc);
        let a = d.node_index_of(&SceneAssetLocalId::new("a")).unwrap();
        let b = d.node_index_of(&SceneAssetLocalId::new("b")).unwrap();
        // Args say a->b; payload says b->c.
        let result = d.add_edge(a, b, scene_rel("b", "c", RelationshipKind::Child));
        assert!(
            matches!(result, Err(GraphKernelError::EndpointMismatch { src, dst }) if src == a && dst == b),
            "discordant edge must be rejected as EndpointMismatch, got {result:?}"
        );
        assert_eq!(d.edge_count(), 0);
    }
    assert_eq!(doc.relationships.len(), 0, "nothing must be stored");
}

#[test]
fn scene_add_edge_rejects_non_child_payload() {
    let mut doc = scene_doc(&["a", "b"]);
    {
        let mut d = SceneAssetDialectMut::new(&mut doc);
        let a = d.node_index_of(&SceneAssetLocalId::new("a")).unwrap();
        let b = d.node_index_of(&SceneAssetLocalId::new("b")).unwrap();
        // Endpoints agree, but a Custom payload never enters the Child topology
        // this dialect exposes, so storing it as the requested edge contradicts it.
        let result = d.add_edge(
            a,
            b,
            scene_rel("a", "b", RelationshipKind::Custom("owns".into())),
        );
        assert!(
            matches!(result, Err(GraphKernelError::EndpointMismatch { .. })),
            "non-Child payload must be rejected, got {result:?}"
        );
        assert_eq!(d.edge_count(), 0);
    }
    assert_eq!(doc.relationships.len(), 0, "nothing must be stored");
}

#[test]
fn scene_add_edge_concordant_still_accepted() {
    let mut doc = scene_doc(&["a", "b"]);
    let mut d = SceneAssetDialectMut::new(&mut doc);
    let a = d.node_index_of(&SceneAssetLocalId::new("a")).unwrap();
    let b = d.node_index_of(&SceneAssetLocalId::new("b")).unwrap();
    let idx = d
        .add_edge(a, b, scene_rel("a", "b", RelationshipKind::Child))
        .expect("concordant edge");
    assert_eq!(d.edge_endpoints(idx), Some((a, b)));
}

#[test]
fn world_add_edge_rejects_payload_endpoints_discordant_with_args() {
    let mut doc = world_doc(&["a", "b", "c"]);
    {
        let mut d = WorldGraphDialectMut::new(&mut doc);
        let a = d.node_index_of("a").unwrap();
        let b = d.node_index_of("b").unwrap();
        // Args say a->b; payload says c->a. Free strictness must not waive this.
        let result = d.add_edge(a, b, world_link("c", "a"));
        assert!(
            matches!(result, Err(GraphKernelError::EndpointMismatch { src, dst }) if src == a && dst == b),
            "discordant edge must be rejected as EndpointMismatch, got {result:?}"
        );
        assert_eq!(d.edge_count(), 0);
    }
    assert_eq!(doc.links.len(), 0, "nothing must be stored");
}

#[test]
fn world_add_edge_concordant_still_accepted() {
    let mut doc = world_doc(&["a", "b"]);
    let mut d = WorldGraphDialectMut::new(&mut doc);
    let a = d.node_index_of("a").unwrap();
    let b = d.node_index_of("b").unwrap();
    let idx = d
        .add_edge(a, b, world_link("a", "b"))
        .expect("concordant edge");
    assert_eq!(d.edge_endpoints(idx), Some((a, b)));
}

// TASK-35 AC3: serialization compatibility. This change touches no serde
// types or fields; prove representative LogicGraphAsset and
// SceneAssetDocument JSON is byte-stable through a save/load round-trip.

#[test]
fn logic_graph_json_round_trip_is_byte_stable() {
    let mut asset = logic_asset(&["a", "b", "c"]);
    asset.edges = vec![logic_edge("a", "b"), logic_edge("b", "c")];
    let first = serde_json::to_string_pretty(&asset).unwrap();
    let back: LogicGraphAsset = serde_json::from_str(&first).unwrap();
    let second = serde_json::to_string_pretty(&back).unwrap();
    assert_eq!(first, second);
    assert_eq!(back, asset);
}

#[test]
fn scene_asset_json_round_trip_is_byte_stable() {
    let mut doc = scene_doc(&["a", "b", "c"]);
    doc.relationships = vec![
        scene_rel("a", "b", RelationshipKind::Child),
        scene_rel("a", "c", RelationshipKind::Custom("owns".into())),
    ];
    let first = serde_json::to_string_pretty(&doc).unwrap();
    let back: SceneAssetDocument = serde_json::from_str(&first).unwrap();
    let second = serde_json::to_string_pretty(&back).unwrap();
    assert_eq!(first, second);
    assert_eq!(back, doc);
}
