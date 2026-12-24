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
    EdgeIndex, Graph, GraphKernelError, GraphMut, LayoutPolicy, LinkDirection, LogicEdge,
    LogicGraphAsset, LogicGraphDialectMut, LogicNode, LogicNodeRole, NodeId, NodeTypeId, PortId,
    RelationshipKind, SceneAssetDialect, SceneAssetDocument, SceneAssetEntity, SceneAssetLocalId,
    SceneAssetRelationship, SceneAssetRole, StreamingPolicy, WorldDocument, WorldId, WorldLevelRef,
    WorldLink, WorldLinkKind, has_cycle,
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
        asset_ref: editor_model::ids::DocumentPath::new(format!("levels/{id}")),
        position: editor_model::composition::WorldPoint::new(0.0, 0.0),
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

// ============================================================================
// TASK-51 — update_edge/remove_node hardening (A04).
//
// Contract under test (see each dialect's module docs):
// - `update_edge` validates like `add_edge` for the dialect's strictness
//   (endpoints resolve, kind, self-loop, duplicate, cycle; replaced slot
//   excluded). An invalid replacement mutates nothing.
// - Scene `EdgeIndex` is the raw relationship slot: `edge_count` counts
//   stored slots (Child + Custom) in BOTH dialects, `edge(i)` is `Some`
//   for `i < edge_count`, `edge_endpoints(i)` is `Some` only for Child
//   slots whose endpoints resolve. `remove_node` cascades every kind.
// - Scene `update_node` returns `Unsupported`. The scene hierarchy is a
//   DAG, not a single-parent tree: multiple Child parents are allowed.
// ============================================================================

fn scene_rel_child(from: &str, to: &str) -> SceneAssetRelationship {
    scene_rel(from, to, RelationshipKind::Child)
}

fn scene_rel_custom(from: &str, to: &str) -> SceneAssetRelationship {
    scene_rel(from, to, RelationshipKind::Custom("owns".into()))
}

#[test]
fn scene_update_edge_rejects_custom_kind_without_mutating() {
    let mut doc = scene_doc(&["a", "b"]);
    doc.relationships = vec![scene_rel_child("a", "b")];
    let before = doc.clone();
    let result = {
        let mut d = SceneAssetDialectMut::new(&mut doc);
        // Endpoints agree, but Custom never enters the Child topology
        // this dialect exposes — same rule as add_edge (TASK-35).
        d.update_edge(EdgeIndex(0), scene_rel_custom("a", "b"))
    };
    assert!(
        matches!(result, Err(GraphKernelError::EndpointMismatch { .. })),
        "Custom payload must be rejected, got {result:?}"
    );
    assert_eq!(doc, before, "invalid update must not mutate the document");
}

#[test]
fn scene_update_edge_rejects_ghost_endpoint_without_mutating() {
    let mut doc = scene_doc(&["a", "b"]);
    doc.relationships = vec![scene_rel_child("a", "b")];
    let before = doc.clone();
    let result = {
        let mut d = SceneAssetDialectMut::new(&mut doc);
        d.update_edge(EdgeIndex(0), scene_rel_child("a", "ghost"))
    };
    assert!(
        matches!(result, Err(GraphKernelError::EndpointMismatch { .. })),
        "ghost endpoint must be rejected, got {result:?}"
    );
    assert_eq!(doc, before);
}

#[test]
fn scene_update_edge_rejects_self_loop_without_mutating() {
    let mut doc = scene_doc(&["a", "b"]);
    doc.relationships = vec![scene_rel_child("a", "b")];
    let before = doc.clone();
    let result = {
        let mut d = SceneAssetDialectMut::new(&mut doc);
        let a = d.node_index_of(&SceneAssetLocalId::new("a")).unwrap();
        let r = d.update_edge(EdgeIndex(0), scene_rel_child("a", "a"));
        (a, r)
    };
    let (a, result) = result;
    assert!(
        matches!(result, Err(GraphKernelError::SelfLoop { node }) if node == a),
        "self-loop must be rejected, got {result:?}"
    );
    assert_eq!(doc, before);
}

#[test]
fn scene_update_edge_rejects_duplicate_without_mutating() {
    let mut doc = scene_doc(&["a", "b", "c"]);
    doc.relationships = vec![scene_rel_child("a", "b"), scene_rel_child("a", "c")];
    let before = doc.clone();
    let result = {
        let mut d = SceneAssetDialectMut::new(&mut doc);
        // Retargeting slot 1 onto slot 0's pair duplicates a->b.
        d.update_edge(EdgeIndex(1), scene_rel_child("a", "b"))
    };
    assert!(
        matches!(result, Err(GraphKernelError::DuplicateEdge { .. })),
        "duplicate must be rejected, got {result:?}"
    );
    assert_eq!(doc, before);
}

#[test]
fn scene_update_edge_rejects_cycle_without_mutating() {
    let mut doc = scene_doc(&["a", "b", "c"]);
    doc.relationships = vec![scene_rel_child("a", "b"), scene_rel_child("b", "c")];
    let before = doc.clone();
    let result = {
        let mut d = SceneAssetDialectMut::new(&mut doc);
        // Retargeting slot 0 (a->b) to c->b closes b->c->b through the
        // kept slot 1 (b->c): a genuine WouldCreateCycle.
        let r = d.update_edge(EdgeIndex(0), scene_rel_child("c", "b"));
        let cyclic = has_cycle(&d);
        (r, cyclic)
    };
    let (result, cyclic) = result;
    assert!(
        matches!(result, Err(GraphKernelError::WouldCreateCycle { .. })),
        "cycle-closing update must be rejected, got {result:?}"
    );
    assert!(!cyclic, "rejected update must leave the graph acyclic");
    assert_eq!(doc, before);
}

#[test]
fn scene_update_edge_retargets_to_valid_endpoints() {
    let mut doc = scene_doc(&["a", "b", "c"]);
    doc.relationships = vec![scene_rel_child("a", "b")];
    {
        let mut d = SceneAssetDialectMut::new(&mut doc);
        let a = d.node_index_of(&SceneAssetLocalId::new("a")).unwrap();
        let c = d.node_index_of(&SceneAssetLocalId::new("c")).unwrap();
        d.update_edge(EdgeIndex(0), scene_rel_child("a", "c"))
            .expect("valid retarget");
        assert_eq!(d.edge_endpoints(EdgeIndex(0)), Some((a, c)));
        assert_eq!(d.edge_count(), 1);
        assert!(!has_cycle(&d));
    }
    assert_eq!(doc.relationships[0].to_local_id.as_str(), "c");
}

#[test]
fn scene_update_edge_same_endpoints_is_not_a_self_duplicate() {
    // Changing only field_path on slot 0 must succeed: the replaced slot
    // is excluded from the duplicate (and cycle) consideration.
    let mut doc = scene_doc(&["a", "b"]);
    doc.relationships = vec![scene_rel_child("a", "b")];
    let mut replacement = scene_rel_child("a", "b");
    replacement.field_path = Some(vec!["transform".to_string()]);
    let mut d = SceneAssetDialectMut::new(&mut doc);
    d.update_edge(EdgeIndex(0), replacement)
        .expect("same-endpoints update must succeed");
    assert_eq!(
        d.edge(EdgeIndex(0)).unwrap().field_path,
        Some(vec!["transform".to_string()])
    );
}

#[test]
fn scene_update_edge_converts_custom_slot_only_to_valid_child() {
    let mut doc = scene_doc(&["a", "b", "c"]);
    doc.relationships = vec![scene_rel_child("a", "b"), scene_rel_custom("b", "c")];
    let before = doc.clone();
    let dup_result = {
        let mut d = SceneAssetDialectMut::new(&mut doc);
        // Converting raw slot 1 onto the existing Child pair a->b duplicates.
        d.update_edge(EdgeIndex(1), scene_rel_child("a", "b"))
    };
    assert!(
        matches!(dup_result, Err(GraphKernelError::DuplicateEdge { .. })),
        "conversion onto an existing Child pair must be rejected, got {dup_result:?}"
    );
    assert_eq!(doc, before, "rejected conversion must not mutate");
    // Now the valid conversion itself.
    let mut d = SceneAssetDialectMut::new(&mut doc);
    d.update_edge(EdgeIndex(1), scene_rel_child("b", "c"))
        .expect("Custom slot converting to a valid Child edge must succeed");
    let b = d.node_index_of(&SceneAssetLocalId::new("b")).unwrap();
    let c = d.node_index_of(&SceneAssetLocalId::new("c")).unwrap();
    assert_eq!(d.edge_endpoints(EdgeIndex(1)), Some((b, c)));
}

#[test]
fn scene_update_edge_out_of_range_errors_without_mutating() {
    let mut doc = scene_doc(&["a", "b"]);
    doc.relationships = vec![scene_rel_child("a", "b")];
    let before = doc.clone();
    let result = {
        let mut d = SceneAssetDialectMut::new(&mut doc);
        d.update_edge(EdgeIndex(99), scene_rel_child("a", "b"))
    };
    assert!(
        matches!(result, Err(GraphKernelError::EdgeIndexOutOfRange { idx, total })
        if idx == EdgeIndex(99) && total == 1),
        "got {result:?}"
    );
    assert_eq!(doc, before);
}

#[test]
fn scene_update_edge_excludes_replaced_slot_from_cycle_check() {
    // Chain a->b->c. Retargeting slot 1 (b->c) to c->a is acyclic once
    // slot 1 is replaced (kept: a->b; new: c->a). A check that wrongly
    // included the old b->c edge would see a reaching c and reject.
    let mut doc = scene_doc(&["a", "b", "c"]);
    doc.relationships = vec![scene_rel_child("a", "b"), scene_rel_child("b", "c")];
    let mut d = SceneAssetDialectMut::new(&mut doc);
    d.update_edge(EdgeIndex(1), scene_rel_child("c", "a"))
        .expect("retarget excluding replaced slot must succeed");
    assert!(!has_cycle(&d));
    let c = d.node_index_of(&SceneAssetLocalId::new("c")).unwrap();
    let a = d.node_index_of(&SceneAssetLocalId::new("a")).unwrap();
    assert_eq!(d.edge_endpoints(EdgeIndex(1)), Some((c, a)));
}

#[test]
fn scene_mixed_child_custom_share_one_raw_edge_contract() {
    // Both scene dialects expose the same edge-index space: raw
    // relationship slots. edge_count counts stored slots (Child +
    // Custom); edge(i) is Some for i < edge_count; edge_endpoints is
    // Some only for Child slots with resolvable endpoints; adjacency
    // yields Child slots only.
    let mut doc = scene_doc(&["a", "b", "c"]);
    doc.relationships = vec![
        scene_rel_child("a", "b"),  // slot 0: Child topology edge
        scene_rel_custom("a", "c"), // slot 1: stored, not topology
        scene_rel_child("b", "c"),  // slot 2: Child topology edge
    ];
    // Capture the read dialect's answers first: it borrows `doc`
    // immutably, so the mutable dialect cannot coexist with it.
    let (read_count, read_edges, read_endpoints): (
        usize,
        Vec<Option<SceneAssetRelationship>>,
        Vec<Option<(editor_model::NodeIndex, editor_model::NodeIndex)>>,
    ) = {
        let read = SceneAssetDialect::new(&doc);
        let slots: Vec<Option<SceneAssetRelationship>> = (0u32..3)
            .map(|i| read.edge(EdgeIndex(i)).cloned())
            .collect();
        let ends: Vec<_> = (0u32..3)
            .map(|i| read.edge_endpoints(EdgeIndex(i)))
            .collect();
        (read.edge_count(), slots, ends)
    };
    assert_eq!(read_count, 3, "read dialect counts stored slots");
    let mut d = SceneAssetDialectMut::new(&mut doc);
    assert_eq!(d.edge_count(), 3, "mut dialect must match read dialect");
    assert_eq!(read_count, d.edge_count());
    for (slot, raw) in [0u32, 1, 2].iter().zip(read_edges.iter()) {
        let idx = EdgeIndex(*slot);
        assert!(d.edge(idx).is_some(), "slot {idx:?} must be stored");
        assert_eq!(&d.edge(idx).cloned(), raw);
        assert_eq!(&d.edge_endpoints(idx), &read_endpoints[*slot as usize]);
    }
    assert!(d.edge(EdgeIndex(3)).is_none());
    let a = d.node_index_of(&SceneAssetLocalId::new("a")).unwrap();
    let b = d.node_index_of(&SceneAssetLocalId::new("b")).unwrap();
    let c = d.node_index_of(&SceneAssetLocalId::new("c")).unwrap();
    assert_eq!(d.edge_endpoints(EdgeIndex(0)), Some((a, b)));
    assert_eq!(
        d.edge_endpoints(EdgeIndex(1)),
        None,
        "Custom has no endpoints"
    );
    assert_eq!(d.edge_endpoints(EdgeIndex(2)), Some((b, c)));
    let out_a: Vec<EdgeIndex> = d.outgoing(a).collect();
    assert_eq!(out_a, vec![EdgeIndex(0)], "adjacency is Child-only");
    let in_c: Vec<EdgeIndex> = d.incoming(c).collect();
    assert_eq!(in_c, vec![EdgeIndex(2)]);
}

#[test]
fn scene_remove_node_leaves_no_dangling_references_of_any_kind() {
    let mut doc = scene_doc(&["a", "b", "c"]);
    doc.relationships = vec![
        scene_rel_child("a", "b"),
        scene_rel_custom("b", "c"),
        scene_rel_custom("c", "b"),
        scene_rel_child("c", "a"),
        scene_rel_custom("c", "a"),
    ];
    {
        let mut d = SceneAssetDialectMut::new(&mut doc);
        let b = d.node_index_of(&SceneAssetLocalId::new("b")).unwrap();
        d.remove_node(b).expect("remove b");
        assert_eq!(d.node_count(), 2);
    }
    assert!(
        doc.relationships
            .iter()
            .all(|r| r.from_local_id.as_str() != "b" && r.to_local_id.as_str() != "b"),
        "no relationship of any kind may reference removed b: {:?}",
        doc.relationships
    );
    // Relationships not touching b survive untouched.
    assert_eq!(
        doc.relationships,
        vec![scene_rel_child("c", "a"), scene_rel_custom("c", "a")]
    );
}

#[test]
fn scene_update_node_returns_unsupported_without_mutating() {
    let mut doc = scene_doc(&["a"]);
    let before = doc.clone();
    let result = {
        let mut d = SceneAssetDialectMut::new(&mut doc);
        let a = d.node_index_of(&SceneAssetLocalId::new("a")).unwrap();
        d.update_node(a, scene_entity("a-renamed"))
    };
    assert!(
        matches!(
            result,
            Err(GraphKernelError::Unsupported {
                operation: "update_node"
            })
        ),
        "update_node must return a clear Unsupported, got {result:?}"
    );
    assert_eq!(doc, before);
}

#[test]
fn scene_hierarchy_is_dag_multiple_parents_allowed() {
    // Defined contract (TASK-51 AC3): the scene hierarchy is a DAG under
    // GraphMutStrictness::Dag, NOT a single-parent tree. Two distinct
    // Child parents for one entity are accepted by add_edge and by
    // update_edge retargeting; only the exact duplicate pair is rejected.
    let mut doc = scene_doc(&["a", "b", "c", "x"]);
    doc.relationships = vec![scene_rel_child("x", "a")];
    let mut d = SceneAssetDialectMut::new(&mut doc);
    let a = d.node_index_of(&SceneAssetLocalId::new("a")).unwrap();
    let b = d.node_index_of(&SceneAssetLocalId::new("b")).unwrap();
    let c = d.node_index_of(&SceneAssetLocalId::new("c")).unwrap();
    d.add_edge(a, c, scene_rel_child("a", "c"))
        .expect("first parent");
    d.add_edge(b, c, scene_rel_child("b", "c"))
        .expect("second parent must be allowed in a DAG");
    let dup = d.add_edge(a, c, scene_rel_child("a", "c"));
    assert!(
        matches!(dup, Err(GraphKernelError::DuplicateEdge { .. })),
        "exact duplicate pair still rejected, got {dup:?}"
    );
    assert_eq!(d.incoming(c).count(), 2);
    // Retargeting x->a onto x->c (c already has two parents) also works.
    d.update_edge(EdgeIndex(0), scene_rel_child("x", "c"))
        .expect("retarget to multi-parent node must succeed");
    assert_eq!(d.incoming(c).count(), 3);
    assert!(!has_cycle(&d));
}

// --- Logic (CyclicNoSelfLoop): cycles allowed, self-loop/duplicate not ---

#[test]
fn logic_update_edge_rejects_ghost_endpoint_without_mutating() {
    let mut asset = logic_asset(&["a", "b"]);
    asset.edges = vec![logic_edge("a", "b")];
    let before = asset.clone();
    let result = {
        let mut d = LogicGraphDialectMut::new(&mut asset);
        d.update_edge(EdgeIndex(0), logic_edge("a", "ghost"))
    };
    assert!(
        matches!(result, Err(GraphKernelError::EndpointMismatch { .. })),
        "ghost endpoint must be rejected, got {result:?}"
    );
    assert_eq!(asset, before);
}

#[test]
fn logic_update_edge_rejects_self_loop_without_mutating() {
    let mut asset = logic_asset(&["a", "b"]);
    asset.edges = vec![logic_edge("a", "b")];
    let before = asset.clone();
    let result = {
        let mut d = LogicGraphDialectMut::new(&mut asset);
        let a = d.node_index_of(&NodeId::new("a")).unwrap();
        let r = d.update_edge(EdgeIndex(0), logic_edge("a", "a"));
        (a, r)
    };
    let (a, result) = result;
    assert!(
        matches!(result, Err(GraphKernelError::SelfLoop { node }) if node == a),
        "self-loop must be rejected, got {result:?}"
    );
    assert_eq!(asset, before);
}

#[test]
fn logic_update_edge_rejects_duplicate_but_not_itself() {
    let mut asset = logic_asset(&["a", "b", "c"]);
    asset.edges = vec![logic_edge("a", "b"), logic_edge("b", "c")];
    let before = asset.clone();
    let dup_result = {
        let mut d = LogicGraphDialectMut::new(&mut asset);
        // Retargeting slot 1 onto slot 0's pair duplicates a->b.
        d.update_edge(EdgeIndex(1), logic_edge("a", "b"))
    };
    assert!(
        matches!(dup_result, Err(GraphKernelError::DuplicateEdge { .. })),
        "duplicate must be rejected, got {dup_result:?}"
    );
    assert_eq!(asset, before);
    // Same endpoints as the slot itself (only a port changes): not a dup.
    let mut d = LogicGraphDialectMut::new(&mut asset);
    let mut same = logic_edge("a", "b");
    same.from_port = PortId::new("out2");
    d.update_edge(EdgeIndex(0), same)
        .expect("updating a slot to its own endpoints must succeed");
    assert_eq!(d.edge(EdgeIndex(0)).unwrap().from_port.as_str(), "out2");
}

#[test]
fn logic_update_edge_allows_cycle_like_add_edge() {
    // CyclicNoSelfLoop: retargeting slot 0 (a->b) to c->b closes
    // b->c->b through the kept slot 1, and is accepted — exactly as
    // add_edge allows cycles in this dialect.
    let mut asset = logic_asset(&["a", "b", "c"]);
    asset.edges = vec![logic_edge("a", "b"), logic_edge("b", "c")];
    let mut d = LogicGraphDialectMut::new(&mut asset);
    d.update_edge(EdgeIndex(0), logic_edge("c", "b"))
        .expect("cycle-forming update must succeed under CyclicNoSelfLoop");
    assert!(has_cycle(&d));
}

#[test]
fn logic_update_edge_retargets_to_valid_endpoints() {
    let mut asset = logic_asset(&["a", "b", "c"]);
    asset.edges = vec![logic_edge("a", "b")];
    let mut d = LogicGraphDialectMut::new(&mut asset);
    let a = d.node_index_of(&NodeId::new("a")).unwrap();
    let c = d.node_index_of(&NodeId::new("c")).unwrap();
    d.update_edge(EdgeIndex(0), logic_edge("a", "c"))
        .expect("valid retarget");
    assert_eq!(d.edge_endpoints(EdgeIndex(0)), Some((a, c)));
}

// --- World (Free): only resolving endpoints are required ---

#[test]
fn world_update_edge_rejects_ghost_endpoint_without_mutating() {
    let mut doc = world_doc(&["a", "b"]);
    doc.links = vec![world_link("a", "b")];
    let before = doc.clone();
    let result = {
        let mut d = WorldGraphDialectMut::new(&mut doc);
        d.update_edge(EdgeIndex(0), world_link("a", "ghost"))
    };
    assert!(
        matches!(result, Err(GraphKernelError::EndpointMismatch { .. })),
        "ghost endpoint must be rejected even under Free, got {result:?}"
    );
    assert_eq!(doc, before);
}

#[test]
fn world_update_edge_allows_self_loop_duplicate_and_cycle() {
    // Free strictness waives topology rules (not endpoint resolution):
    // updates may create self-loops, duplicates, and cycles, like add_edge.
    let mut doc = world_doc(&["a", "b", "c"]);
    doc.links = vec![world_link("a", "b"), world_link("b", "c")];
    let mut d = WorldGraphDialectMut::new(&mut doc);
    d.update_edge(EdgeIndex(0), world_link("a", "a"))
        .expect("Free allows self-loop update");
    d.update_edge(EdgeIndex(1), world_link("a", "a"))
        .expect("Free allows duplicate update");
    assert_eq!(d.edge_count(), 2);
    d.update_edge(EdgeIndex(1), world_link("c", "a"))
        .expect("Free allows cycle-forming update");
    assert_eq!(d.edge_count(), 2);
}

#[test]
fn world_update_edge_retargets_to_valid_endpoints() {
    let mut doc = world_doc(&["a", "b", "c"]);
    doc.links = vec![world_link("a", "b")];
    let mut d = WorldGraphDialectMut::new(&mut doc);
    let a = d.node_index_of("a").unwrap();
    let c = d.node_index_of("c").unwrap();
    d.update_edge(EdgeIndex(0), world_link("a", "c"))
        .expect("valid retarget");
    assert_eq!(d.edge_endpoints(EdgeIndex(0)), Some((a, c)));
}
