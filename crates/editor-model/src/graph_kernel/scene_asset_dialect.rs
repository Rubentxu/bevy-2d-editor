//! SceneAssetDialect — adapts `SceneAssetDocument` to the kernel `Graph` trait.
//!
//! Contract (TASK-51, explicit):
//! - Topology is `RelationshipKind::Child` edges only; `Custom`
//!   relationships are stored data, never topology.
//! - `EdgeIndex` is the RAW slot index into `doc.relationships`, shared
//!   by the read and mutable dialects: `edge_count()` counts every stored
//!   slot (Child + Custom), `edge(i)` is `Some` for `i < edge_count()`,
//!   and `edge_endpoints(i)` is `Some` only for Child slots whose both
//!   endpoints resolve to entities (`None` for Custom or dangling Child).
//!   `outgoing`/`incoming` yield raw indices of Child slots only.
//! - The hierarchy is a DAG (`GraphMutStrictness::Dag`), not a
//!   single-parent tree: an entity may have several Child parents.
//!   Self-loops, exact duplicate Child pairs, and cycles are rejected by
//!   `add_edge` and `update_edge` alike; an invalid update mutates
//!   nothing.
//! - `remove_node` cascades relationships of EVERY kind touching the
//!   entity, so no dangling reference survives. `update_node` is
//!   `Unsupported` (entities are immutable by stable id).
//!
//! The dialect is the canonical owner of "scene asset as a graph" semantics. Cycle
//! detection, root finding, descendants, topological sort, and ancestors all flow
//! through this single seam.
//!
//! Two variants are provided:
//! - `SceneAssetDialect<'a>` — read-only view over `&'a SceneAssetDocument`
//! - `SceneAssetDialectMut<'a>` — mutable view over `&'a mut SceneAssetDocument`

use std::borrow::Borrow;
use std::collections::BTreeMap;

use crate::ids::SceneAssetLocalId;
use crate::scene_asset::{
    RelationshipKind, SceneAssetDocument, SceneAssetEntity, SceneAssetRelationship,
};

use super::{
    Adjacency, EdgeIndex, Graph, GraphKernelError, GraphMut, GraphMutStrictness, NodeIndex,
};

/// Adapter that lets `SceneAssetDocument` be read as a `Graph`.
///
/// Dialects are cheap to construct: they pre-compute the index map at binding time.
/// Dialects borrow the underlying asset; they are not owned.
pub struct SceneAssetDialect<'a> {
    asset: &'a SceneAssetDocument,
    node_index: BTreeMap<&'a SceneAssetLocalId, NodeIndex>,
    outgoing_adj: Adjacency,
    incoming_adj: Adjacency,
    endpoints: Vec<Option<(NodeIndex, NodeIndex)>>,
}

/// CSR adjacency and resolved endpoints over Child relationships only.
/// Buckets key on endpoint local id; duplicate ids contribute to every
/// matching bucket, and raw relationship indices are preserved (Custom
/// relationships never index and resolve to no endpoints). Unique ids take
/// a single-index fast path via the dialect's own node index; endpoints
/// resolve through it (last duplicate wins), as before.
fn build_scene_adjacency<K>(
    entities: &[SceneAssetEntity],
    relationships: &[SceneAssetRelationship],
    node_index: &BTreeMap<K, NodeIndex>,
) -> (Adjacency, Adjacency, Vec<Option<(NodeIndex, NodeIndex)>>)
where
    K: Borrow<SceneAssetLocalId> + Ord,
{
    let mut out_entries: Vec<(usize, EdgeIndex)> = Vec::with_capacity(relationships.len());
    let mut in_entries: Vec<(usize, EdgeIndex)> = Vec::with_capacity(relationships.len());
    if node_index.len() == entities.len() {
        for (i, r) in relationships.iter().enumerate() {
            if !matches!(r.kind, RelationshipKind::Child) {
                continue;
            }
            if let Some(n) = node_index.get(&r.from_local_id) {
                out_entries.push((n.0 as usize, EdgeIndex(i as u32)));
            }
            if let Some(n) = node_index.get(&r.to_local_id) {
                in_entries.push((n.0 as usize, EdgeIndex(i as u32)));
            }
        }
    } else {
        let mut by_id: BTreeMap<&SceneAssetLocalId, Vec<usize>> = BTreeMap::new();
        for (i, e) in entities.iter().enumerate() {
            by_id.entry(&e.local_id).or_default().push(i);
        }
        for (i, r) in relationships.iter().enumerate() {
            if !matches!(r.kind, RelationshipKind::Child) {
                continue;
            }
            if let Some(idxs) = by_id.get(&r.from_local_id) {
                out_entries.extend(idxs.iter().map(|&n| (n, EdgeIndex(i as u32))));
            }
            if let Some(idxs) = by_id.get(&r.to_local_id) {
                in_entries.extend(idxs.iter().map(|&n| (n, EdgeIndex(i as u32))));
            }
        }
    }
    let endpoints = relationships
        .iter()
        .map(|r| {
            if !matches!(r.kind, RelationshipKind::Child) {
                return None;
            }
            match (
                node_index.get(&r.from_local_id),
                node_index.get(&r.to_local_id),
            ) {
                (Some(a), Some(b)) => Some((*a, *b)),
                _ => None,
            }
        })
        .collect();
    (
        Adjacency::build(entities.len(), &out_entries),
        Adjacency::build(entities.len(), &in_entries),
        endpoints,
    )
}

impl<'a> SceneAssetDialect<'a> {
    /// Build a dialect view over `asset`. The dialect borrows `asset` for its
    /// lifetime. Adjacency is precomputed here, so queries are O(degree).
    pub fn new(asset: &'a SceneAssetDocument) -> Self {
        let node_index = asset
            .entities
            .iter()
            .enumerate()
            .map(|(i, e)| (&e.local_id, NodeIndex(i as u32)))
            .collect();
        let (outgoing_adj, incoming_adj, endpoints) =
            build_scene_adjacency(&asset.entities, &asset.relationships, &node_index);
        Self {
            asset,
            node_index,
            outgoing_adj,
            incoming_adj,
            endpoints,
        }
    }

    /// Resolve a `SceneAssetLocalId` to its `NodeIndex` inside this dialect view.
    pub fn node_index_of(&self, id: &SceneAssetLocalId) -> Option<NodeIndex> {
        self.node_index.get(id).copied()
    }

    /// Borrow the underlying `SceneAssetDocument`.
    pub fn asset(&self) -> &SceneAssetDocument {
        self.asset
    }
}

impl<'a> Graph for SceneAssetDialect<'a> {
    type NodeData = SceneAssetEntity;
    type EdgeData = SceneAssetRelationship;
    type Error = std::convert::Infallible;

    fn node_count(&self) -> usize {
        self.asset.entities.len()
    }
    fn edge_count(&self) -> usize {
        self.asset.relationships.len()
    }
    fn node(&self, idx: NodeIndex) -> Option<&SceneAssetEntity> {
        self.asset.entities.get(idx.0 as usize)
    }
    fn edge(&self, idx: EdgeIndex) -> Option<&SceneAssetRelationship> {
        self.asset.relationships.get(idx.0 as usize)
    }
    fn edge_endpoints(&self, idx: EdgeIndex) -> Option<(NodeIndex, NodeIndex)> {
        self.endpoints.get(idx.0 as usize).copied().flatten()
    }
    fn outgoing(&self, node: NodeIndex) -> Box<dyn Iterator<Item = EdgeIndex> + '_> {
        Box::new(self.outgoing_adj.edges_of(node).iter().copied())
    }
    fn incoming(&self, node: NodeIndex) -> Box<dyn Iterator<Item = EdgeIndex> + '_> {
        Box::new(self.incoming_adj.edges_of(node).iter().copied())
    }
}

#[cfg(test)]
mod dialect_tests {
    use super::*;
    use crate::graph_kernel::{descendants, has_cycle, roots, topological_sort};
    use crate::scene_asset::{SceneAssetMetadata, SceneAssetRole};
    use std::collections::BTreeMap;

    fn empty_asset() -> SceneAssetDocument {
        SceneAssetDocument {
            asset_id: "asset".to_string(),
            logical_path: "test/asset".to_string(),
            role: SceneAssetRole::Actor,
            version: 1,
            entities: vec![],
            relationships: vec![],
            exposed_properties: vec![],
            metadata: SceneAssetMetadata::default(),
            layers: vec![],
            extension_data: BTreeMap::new(),
        }
    }

    fn entity(id: &str) -> SceneAssetEntity {
        SceneAssetEntity {
            local_id: SceneAssetLocalId::new(id),
            local_path: id.to_string(),
            name: id.to_string(),
            components: vec![],
            extension_data: BTreeMap::new(),
        }
    }

    fn child_edge(from: &str, to: &str) -> SceneAssetRelationship {
        SceneAssetRelationship {
            from_local_id: SceneAssetLocalId::new(from),
            to_local_id: SceneAssetLocalId::new(to),
            kind: RelationshipKind::Child,
            field_path: None,
        }
    }

    fn custom_edge(from: &str, to: &str) -> SceneAssetRelationship {
        SceneAssetRelationship {
            from_local_id: SceneAssetLocalId::new(from),
            to_local_id: SceneAssetLocalId::new(to),
            kind: RelationshipKind::Custom("owns".to_string()),
            field_path: None,
        }
    }

    #[test]
    fn dialect_translates_local_id_to_node_index() {
        let mut asset = empty_asset();
        asset.entities = vec![entity("a"), entity("b")];
        let d = SceneAssetDialect::new(&asset);
        assert_eq!(d.node_count(), 2);
        assert_eq!(
            d.node(d.node_index_of(&SceneAssetLocalId::new("a")).unwrap())
                .unwrap()
                .local_id
                .as_str(),
            "a"
        );
        assert_eq!(d.node_index_of(&SceneAssetLocalId::new("missing")), None);
    }

    #[test]
    fn dialect_skips_non_child_relationships() {
        let mut asset = empty_asset();
        asset.entities = vec![entity("a"), entity("b")];
        asset.relationships = vec![custom_edge("a", "b")];
        let d = SceneAssetDialect::new(&asset);
        // Both entities are roots because the only edge is Custom, not Child.
        let r = roots(&d);
        assert_eq!(r.len(), 2);
    }

    #[test]
    fn dialect_kernel_roots_matches_hierarchy_top_level() {
        let mut asset = empty_asset();
        asset.entities = vec![entity("root"), entity("child"), entity("grandchild")];
        asset.relationships = vec![
            child_edge("root", "child"),
            child_edge("child", "grandchild"),
        ];
        let d = SceneAssetDialect::new(&asset);
        let r = roots(&d);
        assert_eq!(r.len(), 1);
        assert_eq!(d.node(r[0]).unwrap().local_id.as_str(), "root");
    }

    #[test]
    fn dialect_kernel_descendants_chain() {
        let mut asset = empty_asset();
        asset.entities = vec![entity("root"), entity("child"), entity("grandchild")];
        asset.relationships = vec![
            child_edge("root", "child"),
            child_edge("child", "grandchild"),
        ];
        let d = SceneAssetDialect::new(&asset);
        let desc = descendants(
            &d,
            d.node_index_of(&SceneAssetLocalId::new("root")).unwrap(),
        );
        assert_eq!(desc.len(), 3);
    }

    #[test]
    fn dialect_kernel_cycle_detection_returns_true() {
        let mut asset = empty_asset();
        asset.entities = vec![entity("a"), entity("b"), entity("c")];
        asset.relationships = vec![
            child_edge("a", "b"),
            child_edge("b", "c"),
            child_edge("c", "a"),
        ];
        let d = SceneAssetDialect::new(&asset);
        assert!(has_cycle(&d));
    }

    #[test]
    fn dialect_kernel_topological_sort_orders_parents_before_children() {
        let mut asset = empty_asset();
        asset.entities = vec![entity("a"), entity("b"), entity("c")];
        asset.relationships = vec![child_edge("a", "b"), child_edge("b", "c")];
        let d = SceneAssetDialect::new(&asset);
        let sorted = topological_sort(&d).unwrap();
        assert_eq!(sorted.len(), 3);
        let positions: BTreeMap<&str, usize> = (0..3)
            .map(|i| (d.node(sorted[i]).unwrap().local_id.as_str(), i))
            .collect();
        assert!(positions["a"] < positions["b"]);
        assert!(positions["b"] < positions["c"]);
    }

    #[test]
    fn dialect_outgoing_and_incoming_count_child_edges_only() {
        let mut asset = empty_asset();
        asset.entities = vec![entity("a"), entity("b"), entity("c")];
        // Mixed: child a->b, custom a->c, child b->c
        asset.relationships = vec![
            child_edge("a", "b"),
            custom_edge("a", "c"),
            child_edge("b", "c"),
        ];
        let d = SceneAssetDialect::new(&asset);
        let out_a: Vec<EdgeIndex> = d
            .outgoing(d.node_index_of(&SceneAssetLocalId::new("a")).unwrap())
            .collect();
        let out_b: Vec<EdgeIndex> = d
            .outgoing(d.node_index_of(&SceneAssetLocalId::new("b")).unwrap())
            .collect();
        let in_c: Vec<EdgeIndex> = d
            .incoming(d.node_index_of(&SceneAssetLocalId::new("c")).unwrap())
            .collect();
        // a's outgoing = [child(a,b)] only (custom filtered out).
        // Indexes in the relationships vec are 0 (child a->b), 1 (custom a->c), 2 (child b->c).
        assert_eq!(out_a, vec![EdgeIndex(0)]);
        assert_eq!(out_b, vec![EdgeIndex(2)]);
        // c's incoming = [child(b,c)] only (no edge targets c in this graph).
        assert_eq!(in_c, vec![EdgeIndex(2)]);
    }
}

// ============================================================================
// SceneAssetDialectMut — mutable dialect.
// ============================================================================

/// Mutable adapter that owns `&'a mut SceneAssetDocument` and implements `GraphMut`.
///
/// This dialect enforces DAG semantics (Dag strictness): no cycles, no self-loops,
/// no duplicate Child pairs. It is a DAG, not a single-parent tree: one
/// entity may have several Child parents (TASK-51 contract).
pub struct SceneAssetDialectMut<'a> {
    /// The owned mutable reference to the document.
    doc: &'a mut SceneAssetDocument,
    /// Maps stable local ID to NodeIndex. Rebuilt on every mutation.
    entity_index: BTreeMap<SceneAssetLocalId, NodeIndex>,
    /// Maps (from_local_id, to_local_id) to EdgeIndex for Child relationships.
    rel_index: BTreeMap<(SceneAssetLocalId, SceneAssetLocalId), EdgeIndex>,
    /// CSR adjacency per direction. Rebuilt alongside the indexes above on
    /// every mutation, so queries never scan all relationships.
    outgoing_adj: Adjacency,
    incoming_adj: Adjacency,
    /// Resolved endpoints per relationship, rebuilt with the adjacency.
    endpoints: Vec<Option<(NodeIndex, NodeIndex)>>,
}

impl<'a> SceneAssetDialectMut<'a> {
    /// Build a mutable dialect over `doc`. The dialect borrows `doc` for
    /// its lifetime.
    pub fn new(doc: &'a mut SceneAssetDocument) -> Self {
        let entity_index: BTreeMap<SceneAssetLocalId, NodeIndex> = doc
            .entities
            .iter()
            .enumerate()
            .map(|(i, e)| (e.local_id.clone(), NodeIndex(i as u32)))
            .collect();

        let rel_index: BTreeMap<(SceneAssetLocalId, SceneAssetLocalId), EdgeIndex> = doc
            .relationships
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                if matches!(r.kind, RelationshipKind::Child) {
                    Some((
                        (r.from_local_id.clone(), r.to_local_id.clone()),
                        EdgeIndex(i as u32),
                    ))
                } else {
                    None
                }
            })
            .collect();

        let (outgoing_adj, incoming_adj, endpoints) =
            build_scene_adjacency(&doc.entities, &doc.relationships, &entity_index);
        Self {
            doc,
            entity_index,
            rel_index,
            outgoing_adj,
            incoming_adj,
            endpoints,
        }
    }

    /// Resolve a `SceneAssetLocalId` to its `NodeIndex` inside this dialect view.
    pub fn node_index_of(&self, id: &SceneAssetLocalId) -> Option<NodeIndex> {
        self.entity_index.get(id).copied()
    }

    /// Rebuild the entity index from the current doc.entities vec.
    fn rebuild_entity_index(&mut self) {
        self.entity_index = self
            .doc
            .entities
            .iter()
            .enumerate()
            .map(|(i, e)| (e.local_id.clone(), NodeIndex(i as u32)))
            .collect();
    }

    /// Rebuild CSR adjacency from the current doc entities/relationships.
    fn rebuild_adjacency(&mut self) {
        let (outgoing_adj, incoming_adj, endpoints) = build_scene_adjacency(
            &self.doc.entities,
            &self.doc.relationships,
            &self.entity_index,
        );
        self.outgoing_adj = outgoing_adj;
        self.incoming_adj = incoming_adj;
        self.endpoints = endpoints;
    }

    /// Validate a Child payload for `update_edge`: kind must be Child,
    /// both endpoints must resolve to entities, no self-loop, and no
    /// duplicate Child pair outside `exclude` (the slot being replaced).
    /// Returns the resolved `(src, dst)`. On `EndpointMismatch` the
    /// reported pair is the resolved payload side when resolvable, else
    /// the fallback (the replaced slot's current endpoints).
    fn check_child_payload(
        &self,
        data: &SceneAssetRelationship,
        exclude: EdgeIndex,
        fallback_src: NodeIndex,
        fallback_dst: NodeIndex,
    ) -> Result<(NodeIndex, NodeIndex), GraphKernelError> {
        let resolved_src = self.entity_index.get(&data.from_local_id).copied();
        let resolved_dst = self.entity_index.get(&data.to_local_id).copied();
        if !matches!(data.kind, RelationshipKind::Child)
            || resolved_src.is_none()
            || resolved_dst.is_none()
        {
            return Err(GraphKernelError::EndpointMismatch {
                src: resolved_src.unwrap_or(fallback_src),
                dst: resolved_dst.unwrap_or(fallback_dst),
            });
        }
        let (src, dst) = (resolved_src.unwrap(), resolved_dst.unwrap());
        if src == dst {
            return Err(GraphKernelError::SelfLoop { node: src });
        }
        if let Some(&existing) = self
            .rel_index
            .get(&(data.from_local_id.clone(), data.to_local_id.clone()))
        {
            if existing != exclude {
                return Err(GraphKernelError::DuplicateEdge { src, dst });
            }
        }
        Ok((src, dst))
    }

    /// Rebuild the relationship index from the current doc.relationships vec (Child only).
    fn rebuild_rel_index(&mut self) {
        self.rel_index = self
            .doc
            .relationships
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                if matches!(r.kind, RelationshipKind::Child) {
                    Some((
                        (r.from_local_id.clone(), r.to_local_id.clone()),
                        EdgeIndex(i as u32),
                    ))
                } else {
                    None
                }
            })
            .collect();
    }
}

impl<'a> Graph for SceneAssetDialectMut<'a> {
    type NodeData = SceneAssetEntity;
    type EdgeData = SceneAssetRelationship;
    type Error = std::convert::Infallible;

    fn node_count(&self) -> usize {
        self.doc.entities.len()
    }

    fn edge_count(&self) -> usize {
        // Raw stored slots (Child + Custom), matching the read dialect
        // and the raw EdgeIndex space. Topology membership is reported
        // by edge_endpoints/outgoing/incoming, not by the count.
        self.doc.relationships.len()
    }

    fn node(&self, idx: NodeIndex) -> Option<&SceneAssetEntity> {
        self.doc.entities.get(idx.0 as usize)
    }

    fn edge(&self, idx: EdgeIndex) -> Option<&SceneAssetRelationship> {
        self.doc.relationships.get(idx.0 as usize)
    }

    fn edge_endpoints(&self, idx: EdgeIndex) -> Option<(NodeIndex, NodeIndex)> {
        self.endpoints.get(idx.0 as usize).copied().flatten()
    }

    fn outgoing(&self, node: NodeIndex) -> Box<dyn Iterator<Item = EdgeIndex> + '_> {
        Box::new(self.outgoing_adj.edges_of(node).iter().copied())
    }

    fn incoming(&self, node: NodeIndex) -> Box<dyn Iterator<Item = EdgeIndex> + '_> {
        Box::new(self.incoming_adj.edges_of(node).iter().copied())
    }
}

impl<'a> GraphMut for SceneAssetDialectMut<'a> {
    fn strictness(&self) -> GraphMutStrictness {
        GraphMutStrictness::Dag
    }

    fn add_node(&mut self, data: Self::NodeData) -> NodeIndex {
        let idx = NodeIndex(self.doc.entities.len() as u32);
        self.doc.entities.push(data);
        self.rebuild_entity_index();
        self.rebuild_adjacency();
        idx
    }

    fn add_edge(
        &mut self,
        src: NodeIndex,
        dst: NodeIndex,
        data: Self::EdgeData,
    ) -> Result<EdgeIndex, GraphKernelError> {
        if src.0 as usize >= self.doc.entities.len() || dst.0 as usize >= self.doc.entities.len() {
            return Err(GraphKernelError::NodeIndexOutOfRange {
                idx: if src.0 as usize >= self.doc.entities.len() {
                    src
                } else {
                    dst
                },
                total: self.doc.entities.len(),
            });
        }

        let from_id = self
            .doc
            .entities
            .get(src.0 as usize)
            .map(|e| e.local_id.clone());
        let to_id = self
            .doc
            .entities
            .get(dst.0 as usize)
            .map(|e| e.local_id.clone());

        // TASK-35: payload must denote exactly the requested Child edge.
        // Topology is derived from the payload on rebuild (Child only),
        // so a discordant payload — wrong endpoints, or a kind this
        // dialect never exposes as an edge — would silently store a
        // different topology than requested and bypass the checks below.
        if !matches!(data.kind, RelationshipKind::Child)
            || from_id.as_ref() != Some(&data.from_local_id)
            || to_id.as_ref() != Some(&data.to_local_id)
        {
            return Err(GraphKernelError::EndpointMismatch { src, dst });
        }

        // Dag strictness: reject self-loops.
        if src == dst {
            return Err(GraphKernelError::SelfLoop { node: src });
        }

        // Dag strictness: reject duplicate Child edges.
        if let (Some(fid), Some(tid)) = (&from_id, &to_id) {
            if self.rel_index.contains_key(&(fid.clone(), tid.clone())) {
                return Err(GraphKernelError::DuplicateEdge { src, dst });
            }
        }

        // Dag strictness: reject cycles.
        // Check if adding src→dst would create a cycle.
        // This happens if src is reachable from dst (dst →+ src exists).
        // We use the would_create_cycle helper.
        if super::would_create_cycle(self, src, dst) {
            // Compute participating nodes: ancestors of src plus src itself.
            let participating = super::ancestors(self, src);
            return Err(GraphKernelError::WouldCreateCycle { participating });
        }

        let idx = EdgeIndex(self.doc.relationships.len() as u32);
        self.doc.relationships.push(data);
        self.rebuild_rel_index();
        self.rebuild_adjacency();
        Ok(idx)
    }

    fn remove_node(&mut self, idx: NodeIndex) -> Result<(), GraphKernelError> {
        if idx.0 as usize >= self.doc.entities.len() {
            return Err(GraphKernelError::NodeIndexOutOfRange {
                idx,
                total: self.doc.entities.len(),
            });
        }
        let removed_id = self.doc.entities[idx.0 as usize].local_id.clone();
        // Cascade EVERY kind (Child and Custom): no stored relationship
        // may reference the removed entity afterwards (TASK-51).
        self.doc
            .relationships
            .retain(|r| r.from_local_id != removed_id && r.to_local_id != removed_id);
        self.doc.entities.remove(idx.0 as usize);
        self.rebuild_entity_index();
        self.rebuild_rel_index();
        self.rebuild_adjacency();
        Ok(())
    }

    fn remove_edge(&mut self, idx: EdgeIndex) -> Result<(), GraphKernelError> {
        if idx.0 as usize >= self.doc.relationships.len() {
            return Err(GraphKernelError::EdgeIndexOutOfRange {
                idx,
                total: self.doc.relationships.len(),
            });
        }
        self.doc.relationships.remove(idx.0 as usize);
        self.rebuild_rel_index();
        self.rebuild_adjacency();
        Ok(())
    }

    fn update_node(
        &mut self,
        _idx: NodeIndex,
        _data: Self::NodeData,
    ) -> Result<(), GraphKernelError> {
        // SceneAssetEntity is immutable by stable_id; update_node is
        // unsupported. Use AssetCommand::UpdateEntityComponents instead.
        // Return a clear Unsupported, never a fabricated index error.
        Err(GraphKernelError::Unsupported {
            operation: "update_node",
        })
    }

    fn update_edge(
        &mut self,
        idx: EdgeIndex,
        data: Self::EdgeData,
    ) -> Result<(), GraphKernelError> {
        if idx.0 as usize >= self.doc.relationships.len() {
            return Err(GraphKernelError::EdgeIndexOutOfRange {
                idx,
                total: self.doc.relationships.len(),
            });
        }
        // Validate exactly like add_edge (TASK-51), with the replaced
        // slot excluded from duplicate/cycle consideration. Any error
        // path below leaves the document byte-identical.
        let current = self.doc.relationships[idx.0 as usize].clone();
        let fallback_src = self
            .entity_index
            .get(&current.from_local_id)
            .copied()
            .unwrap_or(NodeIndex(0));
        let fallback_dst = self
            .entity_index
            .get(&current.to_local_id)
            .copied()
            .unwrap_or(NodeIndex(0));
        let (src, dst) = self.check_child_payload(&data, idx, fallback_src, fallback_dst)?;

        // Cycle check excluding the replaced slot: temporarily hide it
        // behind a Custom kind (invisible to Child adjacency), rebuild,
        // test, then restore the original relationship verbatim.
        self.doc.relationships[idx.0 as usize].kind =
            RelationshipKind::Custom("hidden-replaced-slot".to_string());
        self.rebuild_adjacency();
        let would_cycle = super::would_create_cycle(self, src, dst);
        let participating = if would_cycle {
            super::ancestors(self, src)
        } else {
            Vec::new()
        };
        self.doc.relationships[idx.0 as usize] = current;
        self.rebuild_adjacency();
        self.rebuild_rel_index();
        if would_cycle {
            return Err(GraphKernelError::WouldCreateCycle { participating });
        }

        self.doc.relationships[idx.0 as usize] = data;
        self.rebuild_rel_index();
        self.rebuild_adjacency();
        Ok(())
    }
}

// ============================================================================
// Tests for SceneAssetDialectMut.
// ============================================================================

#[cfg(test)]
mod scene_asset_dialect_mut_tests {
    use super::*;
    use crate::graph_kernel::{descendants, has_cycle, topological_sort};
    use crate::scene_asset::{SceneAssetMetadata, SceneAssetRole};
    use std::collections::BTreeMap;

    fn empty_doc() -> SceneAssetDocument {
        SceneAssetDocument {
            asset_id: "asset".to_string(),
            logical_path: "test/asset".to_string(),
            role: SceneAssetRole::Actor,
            version: 1,
            entities: vec![],
            relationships: vec![],
            exposed_properties: vec![],
            metadata: SceneAssetMetadata::default(),
            layers: vec![],
            extension_data: BTreeMap::new(),
        }
    }

    fn entity(id: &str) -> SceneAssetEntity {
        SceneAssetEntity {
            local_id: SceneAssetLocalId::new(id),
            local_path: id.to_string(),
            name: id.to_string(),
            components: vec![],
            extension_data: BTreeMap::new(),
        }
    }

    fn child_edge(from: &str, to: &str) -> SceneAssetRelationship {
        SceneAssetRelationship {
            from_local_id: SceneAssetLocalId::new(from),
            to_local_id: SceneAssetLocalId::new(to),
            kind: RelationshipKind::Child,
            field_path: None,
        }
    }

    #[test]
    fn add_node_increments_count() {
        let mut doc = empty_doc();
        let mut d = SceneAssetDialectMut::new(&mut doc);
        assert_eq!(d.node_count(), 0);
        d.add_node(entity("a"));
        assert_eq!(d.node_count(), 1);
        d.add_node(entity("b"));
        assert_eq!(d.node_count(), 2);
        assert_eq!(doc.entities.len(), 2);
    }

    #[test]
    fn add_edge_no_self_loop() {
        let mut doc = empty_doc();
        doc.entities = vec![entity("a"), entity("b")];
        let mut d = SceneAssetDialectMut::new(&mut doc);
        let a_idx = d.node_index_of(&SceneAssetLocalId::new("a")).unwrap();
        // This tests the positive case: valid child edge.
        let result = d.add_edge(a_idx, a_idx, child_edge("a", "a"));
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err(),
            GraphKernelError::SelfLoop { .. }
        ));
    }

    #[test]
    fn add_edge_rejects_self_loop() {
        let mut doc = empty_doc();
        doc.entities = vec![entity("a")];
        let mut d = SceneAssetDialectMut::new(&mut doc);
        let a_idx = d.node_index_of(&SceneAssetLocalId::new("a")).unwrap();
        let result = d.add_edge(a_idx, a_idx, child_edge("a", "a"));
        assert!(
            matches!(result.unwrap_err(), GraphKernelError::SelfLoop { node } if node == a_idx)
        );
    }

    #[test]
    fn add_edge_rejects_duplicate() {
        let mut doc = empty_doc();
        doc.entities = vec![entity("a"), entity("b")];
        let mut d = SceneAssetDialectMut::new(&mut doc);
        let a_idx = d.node_index_of(&SceneAssetLocalId::new("a")).unwrap();
        let b_idx = d.node_index_of(&SceneAssetLocalId::new("b")).unwrap();
        // First add succeeds.
        let first = d.add_edge(a_idx, b_idx, child_edge("a", "b"));
        assert!(first.is_ok());
        // Second add of same edge fails.
        let second = d.add_edge(a_idx, b_idx, child_edge("a", "b"));
        assert!(
            matches!(second.unwrap_err(), GraphKernelError::DuplicateEdge { src, dst }
            if src == a_idx && dst == b_idx)
        );
    }

    #[test]
    fn add_edge_rejects_cycle() {
        // a -> b -> c; adding c -> a should be rejected.
        let mut doc = empty_doc();
        doc.entities = vec![entity("a"), entity("b"), entity("c")];
        doc.relationships = vec![child_edge("a", "b"), child_edge("b", "c")];
        let mut d = SceneAssetDialectMut::new(&mut doc);
        let a_idx = d.node_index_of(&SceneAssetLocalId::new("a")).unwrap();
        let c_idx = d.node_index_of(&SceneAssetLocalId::new("c")).unwrap();
        // Adding c->a would close the cycle.
        let result = d.add_edge(c_idx, a_idx, child_edge("c", "a"));
        assert!(matches!(
            result.unwrap_err(),
            GraphKernelError::WouldCreateCycle { .. }
        ));
    }

    #[test]
    fn add_edge_dag_valid_passes() {
        // a -> b -> c (valid DAG).
        let mut doc = empty_doc();
        doc.entities = vec![entity("a"), entity("b"), entity("c")];
        let mut d = SceneAssetDialectMut::new(&mut doc);
        let a_idx = d.node_index_of(&SceneAssetLocalId::new("a")).unwrap();
        let b_idx = d.node_index_of(&SceneAssetLocalId::new("b")).unwrap();
        let c_idx = d.node_index_of(&SceneAssetLocalId::new("c")).unwrap();
        assert!(d.add_edge(a_idx, b_idx, child_edge("a", "b")).is_ok());
        assert!(d.add_edge(b_idx, c_idx, child_edge("b", "c")).is_ok());
        assert!(!has_cycle(&d));
        let sorted = topological_sort(&d).unwrap();
        assert_eq!(sorted.len(), 3);
    }

    #[test]
    fn remove_node_cascades_child_relationships() {
        // a -> b -> c; remove b should remove both edges.
        let mut doc = empty_doc();
        doc.entities = vec![entity("a"), entity("b"), entity("c")];
        doc.relationships = vec![child_edge("a", "b"), child_edge("b", "c")];
        let mut d = SceneAssetDialectMut::new(&mut doc);
        let b_idx = d.node_index_of(&SceneAssetLocalId::new("b")).unwrap();
        d.remove_node(b_idx).unwrap();
        assert_eq!(d.node_count(), 2);
        assert_eq!(d.edge_count(), 0); // Both Child edges removed via cascade.
    }

    #[test]
    fn remove_node_cascades_parent_relationships() {
        // a -> b -> c; remove b should also remove a->b (where b is child).
        let mut doc = empty_doc();
        doc.entities = vec![entity("a"), entity("b"), entity("c")];
        doc.relationships = vec![child_edge("a", "b"), child_edge("b", "c")];
        let mut d = SceneAssetDialectMut::new(&mut doc);
        let b_idx = d.node_index_of(&SceneAssetLocalId::new("b")).unwrap();
        d.remove_node(b_idx).unwrap();
        // Only entity 'a' and 'c' remain; no Child edges.
        assert_eq!(d.node_count(), 2);
        assert_eq!(d.edge_count(), 0);
    }

    #[test]
    fn remove_node_returns_error_for_out_of_range() {
        let mut doc = empty_doc();
        doc.entities = vec![entity("a")];
        let mut d = SceneAssetDialectMut::new(&mut doc);
        let result = d.remove_node(NodeIndex(99));
        assert!(matches!(
            result.unwrap_err(),
            GraphKernelError::NodeIndexOutOfRange { idx, total }
            if idx == NodeIndex(99) && total == 1
        ));
    }

    #[test]
    fn update_node_returns_unsupported() {
        // update_node is unsupported for SceneAssetEntity (immutable by
        // stable id): the error must say so clearly (TASK-51) instead of
        // fabricating an out-of-range index, and nothing may change.
        let mut doc = empty_doc();
        doc.entities = vec![entity("a")];
        let before = doc.clone();
        let result = {
            let mut d = SceneAssetDialectMut::new(&mut doc);
            let a_idx = d.node_index_of(&SceneAssetLocalId::new("a")).unwrap();
            d.update_node(a_idx, entity("a_updated"))
        };
        assert!(matches!(
            result.unwrap_err(),
            GraphKernelError::Unsupported {
                operation: "update_node"
            }
        ));
        assert_eq!(doc, before, "unsupported update must not mutate");
    }

    #[test]
    fn update_edge_replaces_data() {
        let mut doc = empty_doc();
        doc.entities = vec![entity("a"), entity("b")];
        doc.relationships = vec![child_edge("a", "b")];
        let mut d = SceneAssetDialectMut::new(&mut doc);
        let edge_idx = EdgeIndex(0);
        let mut new_edge = child_edge("a", "b");
        new_edge.field_path = Some(vec!["transform".to_string(), "position".to_string()]);
        d.update_edge(edge_idx, new_edge).unwrap();
        assert!(d.edge(edge_idx).unwrap().field_path.is_some());
    }

    #[test]
    fn strictness_is_dag() {
        let mut doc = empty_doc();
        let d = SceneAssetDialectMut::new(&mut doc);
        assert_eq!(d.strictness(), GraphMutStrictness::Dag);
    }

    #[test]
    fn hierarchy_integrity_after_mutation_via_kernel_has_cycle() {
        // After adding a valid DAG edge, has_cycle should return false and topological sort should succeed.
        let mut doc = empty_doc();
        doc.entities = vec![entity("a"), entity("b"), entity("c")];
        let mut d = SceneAssetDialectMut::new(&mut doc);
        let a_idx = d.node_index_of(&SceneAssetLocalId::new("a")).unwrap();
        let b_idx = d.node_index_of(&SceneAssetLocalId::new("b")).unwrap();
        let c_idx = d.node_index_of(&SceneAssetLocalId::new("c")).unwrap();
        // Add a->b and b->c (valid DAG).
        d.add_edge(a_idx, b_idx, child_edge("a", "b")).unwrap();
        d.add_edge(b_idx, c_idx, child_edge("b", "c")).unwrap();
        assert!(!has_cycle(&d));
        let sorted = topological_sort(&d).unwrap();
        assert_eq!(sorted.len(), 3);
    }
}
