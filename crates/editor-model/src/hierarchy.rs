//! Shared scene-hierarchy walks (TASK-683).
//!
//! The GUI command processor (`editor-bevy`) and the native
//! authoring service backing CLI/MCP/SDK (`editor-application`)
//! both validate a reparent by walking the proposed parent's
//! ancestor chain. That walk lives here once, over
//! [`SceneDocument`] parent pointers, so every frontier judges
//! identically:
//!
//! - Building a [`HierarchyIndex`] costs O(entities); each check
//!   then follows parent pointers in O(depth) through the index
//!   instead of the former linear scan per ancestor
//!   (O(depth × entities)). Build the index once and reuse it when
//!   many reparents are checked against the same document
//!   snapshot (batch validation); use the free [`check_reparent`]
//!   for a single check.
//! - The walk carries a visited set, so it always terminates and
//!   distinguishes the three rejection causes the former duplicated
//!   boolean conflated (see [`ReparentError`]): a missing parent
//!   id, a cycle the move itself introduces, and a cycle already
//!   present in the stored document.
//!
//! Callers keep their own existence pre-check for the moved entity
//! (their entity-not-found diagnostics); this module judges only
//! the proposed parent's ancestor chain.

use std::collections::{HashMap, HashSet};
use std::fmt;

use crate::document::SceneDocument;
use crate::ids::StableId;

/// Why reparenting an entity under a proposed parent is rejected.
///
/// The three causes were conflated by the former duplicated
/// `would_create_cycle` booleans in the GUI processor and the
/// native authoring service (TASK-683): a dangling ancestor read
/// as "no cycle" (valid), and a pre-existing cycle in the walked
/// chain looped forever.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReparentError {
    /// A parent id in the proposed parent's ancestor chain is not
    /// present in the document: the proposed parent itself, or a
    /// dangling ancestor reference. Carries the missing id.
    MissingParent(StableId),
    /// The move itself closes a cycle: the proposed parent is the
    /// entity (self-parent) or one of its descendants, so walking
    /// up from it reaches the entity and the new parent edge would
    /// loop back to it.
    IntroducedCycle,
    /// The proposed parent's ancestor chain already cycles in the
    /// stored document, independently of this move: the walk
    /// revisits an id that is not the moved entity. Carries the
    /// repeated id where the loop closes.
    PreExistingCycle(StableId),
}

impl fmt::Display for ReparentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReparentError::MissingParent(id) => write!(f, "Parent not found: {id}"),
            ReparentError::IntroducedCycle => write!(f, "Reparent would create cycle"),
            ReparentError::PreExistingCycle(id) => {
                write!(f, "Hierarchy already contains a cycle at {id}")
            }
        }
    }
}

impl std::error::Error for ReparentError {}

/// Parent-pointer index over a scene document, built in
/// O(entities) and reusable across any number of reparent checks
/// against the same snapshot (TASK-683). Duplicate entity ids
/// resolve first-wins, matching the linear `find` scans this
/// replaces.
#[derive(Debug, Clone)]
pub struct HierarchyIndex<'a> {
    parent_of: HashMap<&'a str, Option<&'a StableId>>,
}

impl<'a> HierarchyIndex<'a> {
    /// Build the index over `doc`'s entities.
    pub fn new(doc: &'a SceneDocument) -> Self {
        let mut parent_of = HashMap::with_capacity(doc.entities.len());
        for entity in &doc.entities {
            parent_of
                .entry(entity.id.as_str())
                .or_insert(entity.parent.as_ref());
        }
        Self { parent_of }
    }

    /// Number of indexed entities (duplicate ids count once).
    pub fn len(&self) -> usize {
        self.parent_of.len()
    }

    /// Whether the index is empty.
    pub fn is_empty(&self) -> bool {
        self.parent_of.is_empty()
    }

    /// Whether `id` is present in the indexed document.
    pub fn contains(&self, id: &StableId) -> bool {
        self.parent_of.contains_key(id.as_str())
    }

    /// The indexed parent of `id`: outer `None` when `id` is
    /// absent, `Some(None)` for a root, `Some(Some(parent))`
    /// otherwise.
    pub fn parent_of(&self, id: &StableId) -> Option<Option<&'a StableId>> {
        self.parent_of.get(id.as_str()).copied()
    }

    /// Judge reparenting `entity_id` under `proposed_parent` by
    /// walking the proposed parent's ancestor chain through the
    /// index, with a visited set.
    ///
    /// Precondition (kept by callers, as before TASK-683): the moved
    /// entity exists; walking a chain that never reaches it judges
    /// the proposed parentage only.
    pub fn check_reparent(
        &self,
        entity_id: &StableId,
        proposed_parent: &StableId,
    ) -> Result<(), ReparentError> {
        let entity = entity_id.as_str();
        let mut visited: HashSet<&str> = HashSet::new();
        let mut current = proposed_parent.as_str();
        loop {
            if current == entity {
                return Err(ReparentError::IntroducedCycle);
            }
            if !visited.insert(current) {
                return Err(ReparentError::PreExistingCycle(StableId::new(current)));
            }
            match self.parent_of.get(current).copied() {
                None => return Err(ReparentError::MissingParent(StableId::new(current))),
                Some(None) => return Ok(()),
                Some(Some(parent)) => current = parent.as_str(),
            }
        }
    }
}

/// Single-check convenience: builds a [`HierarchyIndex`] over
/// `doc` and judges the reparent (TASK-683). Prefer an explicit
/// index when checking many reparents against one snapshot.
pub fn check_reparent(
    doc: &SceneDocument,
    entity_id: &StableId,
    proposed_parent: &StableId,
) -> Result<(), ReparentError> {
    HierarchyIndex::new(doc).check_reparent(entity_id, proposed_parent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Entity;
    use crate::ids::LocalId;
    use std::collections::BTreeMap;

    fn entity(id: &str, parent: Option<&str>) -> Entity {
        Entity {
            id: StableId::new(id),
            local_id: LocalId::new(id),
            name: id.to_string(),
            parent: parent.map(StableId::new),
            components: vec![],
            extension_data: BTreeMap::new(),
        }
    }

    fn doc_with(entities: Vec<Entity>) -> SceneDocument {
        SceneDocument {
            version: "0.1".to_string(),
            scene_id: "test".to_string(),
            name: "Test".to_string(),
            entities,
            instances: BTreeMap::new(),
            extension_data: BTreeMap::new(),
        }
    }

    /// root <- a <- b <- c (each entity's parent is the previous).
    fn valid_tree() -> SceneDocument {
        doc_with(vec![
            entity("root", None),
            entity("a", Some("root")),
            entity("b", Some("a")),
            entity("c", Some("b")),
            entity("other", None),
        ])
    }

    /// Chain of `n` entities: e0 is the root, ei's parent is e(i-1).
    fn long_chain(n: usize) -> SceneDocument {
        let mut entities = Vec::with_capacity(n);
        for i in 0..n {
            let parent = if i == 0 {
                None
            } else {
                Some(format!("e{}", i - 1))
            };
            entities.push(entity(&format!("e{i}"), parent.as_deref()));
        }
        doc_with(entities)
    }

    #[test]
    fn valid_tree_moves_are_accepted() {
        let doc = valid_tree();
        // Root under an unrelated node, and a leaf back under the
        // root: neither closes a cycle.
        assert_eq!(
            check_reparent(&doc, &StableId::new("root"), &StableId::new("other")),
            Ok(())
        );
        assert_eq!(
            check_reparent(&doc, &StableId::new("c"), &StableId::new("root")),
            Ok(())
        );
        assert_eq!(
            check_reparent(&doc, &StableId::new("b"), &StableId::new("other")),
            Ok(())
        );
    }

    #[test]
    fn self_parent_is_an_introduced_cycle() {
        let doc = valid_tree();
        assert_eq!(
            check_reparent(&doc, &StableId::new("a"), &StableId::new("a")),
            Err(ReparentError::IntroducedCycle)
        );
    }

    #[test]
    fn descendant_parent_is_an_introduced_cycle() {
        let doc = valid_tree();
        // a is an ancestor of c: putting a under c closes a cycle.
        assert_eq!(
            check_reparent(&doc, &StableId::new("a"), &StableId::new("c")),
            Err(ReparentError::IntroducedCycle)
        );
        assert_eq!(
            check_reparent(&doc, &StableId::new("root"), &StableId::new("b")),
            Err(ReparentError::IntroducedCycle)
        );
    }

    #[test]
    fn missing_direct_parent_is_distinguished() {
        let doc = valid_tree();
        assert_eq!(
            check_reparent(&doc, &StableId::new("a"), &StableId::new("ghost")),
            Err(ReparentError::MissingParent(StableId::new("ghost")))
        );
    }

    #[test]
    fn dangling_ancestor_is_a_missing_parent_not_valid() {
        // b's parent id is absent from the document: judging a
        // reparent under b must name the dangling id, not pass.
        let doc = doc_with(vec![entity("root", None), entity("b", Some("ghost"))]);
        assert_eq!(
            check_reparent(&doc, &StableId::new("root"), &StableId::new("b")),
            Err(ReparentError::MissingParent(StableId::new("ghost")))
        );
    }

    #[test]
    fn pre_existing_cycle_is_distinguished_and_terminates() {
        // x <-> y already cycles in the stored document, unrelated
        // to the moved entity. The former walk looped forever here.
        let doc = doc_with(vec![
            entity("mover", None),
            entity("x", Some("y")),
            entity("y", Some("x")),
        ]);
        assert_eq!(
            check_reparent(&doc, &StableId::new("mover"), &StableId::new("x")),
            Err(ReparentError::PreExistingCycle(StableId::new("x")))
        );
    }

    #[test]
    fn pre_existing_self_loop_ancestor_is_not_introduced() {
        // x is its own parent in the stored document; moving an
        // unrelated entity under x hits the stored loop, not a
        // cycle this move creates.
        let doc = doc_with(vec![entity("mover", None), entity("x", Some("x"))]);
        assert_eq!(
            check_reparent(&doc, &StableId::new("mover"), &StableId::new("x")),
            Err(ReparentError::PreExistingCycle(StableId::new("x")))
        );
        // ...while x under itself stays the introduced self-parent.
        assert_eq!(
            check_reparent(&doc, &StableId::new("x"), &StableId::new("x")),
            Err(ReparentError::IntroducedCycle)
        );
    }

    #[test]
    fn long_chain_judged_through_one_index() {
        let doc = long_chain(5000);
        let index = HierarchyIndex::new(&doc);
        assert_eq!(index.len(), 5000);
        // Leaf back under the root: valid, one O(depth) walk.
        assert_eq!(
            index.check_reparent(&StableId::new("e4999"), &StableId::new("e0")),
            Ok(())
        );
        // Root under the leaf: introduced cycle.
        assert_eq!(
            index.check_reparent(&StableId::new("e0"), &StableId::new("e4999")),
            Err(ReparentError::IntroducedCycle)
        );
    }

    #[test]
    fn index_is_reusable_across_checks_and_verdicts() {
        let doc = doc_with(vec![
            entity("root", None),
            entity("a", Some("root")),
            entity("x", Some("y")),
            entity("y", Some("x")),
            entity("dangling", Some("ghost")),
        ]);
        let index = HierarchyIndex::new(&doc);
        assert_eq!(
            index.check_reparent(&StableId::new("a"), &StableId::new("root")),
            Ok(())
        );
        assert_eq!(
            index.check_reparent(&StableId::new("root"), &StableId::new("a")),
            Err(ReparentError::IntroducedCycle)
        );
        assert_eq!(
            index.check_reparent(&StableId::new("root"), &StableId::new("x")),
            Err(ReparentError::PreExistingCycle(StableId::new("x")))
        );
        assert_eq!(
            index.check_reparent(&StableId::new("root"), &StableId::new("dangling")),
            Err(ReparentError::MissingParent(StableId::new("ghost")))
        );
        assert!(index.contains(&StableId::new("a")));
        assert!(!index.contains(&StableId::new("ghost")));
        assert_eq!(
            index.parent_of(&StableId::new("a")),
            Some(Some(&StableId::new("root")))
        );
        assert_eq!(index.parent_of(&StableId::new("root")), Some(None));
        assert_eq!(index.parent_of(&StableId::new("ghost")), None);
    }

    #[test]
    fn duplicate_ids_resolve_first_wins() {
        // Legacy documents may carry duplicate ids; the index keeps
        // the first occurrence, matching the linear find semantics.
        let doc = doc_with(vec![
            entity("dup", None),
            entity("dup", Some("ghost")),
            entity("mover", None),
        ]);
        let index = HierarchyIndex::new(&doc);
        assert_eq!(index.len(), 2);
        assert_eq!(
            index.check_reparent(&StableId::new("mover"), &StableId::new("dup")),
            Ok(())
        );
    }
}
