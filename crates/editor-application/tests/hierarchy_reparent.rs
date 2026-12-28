//! TASK-683 differential hierarchy contract: ONE reparent fixture
//! driven through every applicable native surface — the GUI command
//! processor (`editor-bevy`) and the native authoring service
//! (`editor-application`, backing CLI/MCP/SDK through
//! `scene_cli::execute`) — comparing the shared hierarchy verdicts
//! of `editor_model::hierarchy::check_reparent`:
//!
//! - valid tree move: accepted identically, parent updated;
//! - self-parent / descendant parent: the cycle this move itself
//!   introduces — GUI `WouldCreateCycle`, authoring `invalid_input`
//!   with the historical message, nothing written;
//! - missing parent id (proposed parent absent, or dangling
//!   ancestor reference): GUI `EntityNotFound`, authoring
//!   `not_found`, both naming the missing id (the former duplicated
//!   walks conflated a dangling ancestor with a valid tree);
//! - pre-existing cycle in the stored document: GUI
//!   `InvalidArgument`, authoring `invalid_input`, each with its
//!   own message (the former walks looped forever on this shape);
//! - long chain: judged correctly on both surfaces.
//!
//! Legacy shapes (dangling ancestor, stored cycle) are seeded raw
//! on both sides, exactly as a pre-existing document could carry
//! them; stored bytes are parsed, never rewritten on read.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::scene_service::{SceneService, SemanticError};
use editor_bevy::processor;
use editor_model::command::{Command, CommandError};
use editor_model::document::{Entity, SceneDocument};
use editor_model::ids::{LocalId, StableId};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Unique temp directory, removed on drop (cardinality pattern).
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-hierarchy-{tag}-{}-{n}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const SCENE: &str = "scenes/main.scene.json";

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
    let mut doc = SceneDocument::default();
    doc.scene_id = "main".to_string();
    doc.name = "Main".to_string();
    doc.entities = entities;
    doc
}

/// root <- a <- b, plus an unrelated root `other`.
fn valid_tree() -> SceneDocument {
    doc_with(vec![
        entity("root", None),
        entity("a", Some("root")),
        entity("b", Some("a")),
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

/// Write `doc` as the stored scene file (the legacy-seeding path).
fn seed_scene(dir: &Path, path: &str, doc: &SceneDocument) {
    let abs = dir.join(path);
    std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
    let mut text = serde_json::to_string_pretty(doc).expect("serializes");
    text.push('\n');
    std::fs::write(abs, text).unwrap();
}

fn service_with(tag: &str, doc: &SceneDocument) -> (TempDir, SceneService) {
    let dir = TempDir::new(tag);
    let service = SceneService::open_project(dir.path()).unwrap();
    seed_scene(dir.path(), SCENE, doc);
    (dir, service)
}

fn reparent_cmd(entity_id: &str, new_parent: &str) -> Command {
    Command::ReparentEntity {
        entity_id: StableId::new(entity_id),
        old_parent: None,
        new_parent: Some(StableId::new(new_parent)),
    }
}

fn parent_of(doc: &SceneDocument, id: &str) -> Option<String> {
    doc.entities
        .iter()
        .find(|e| e.id.as_str() == id)
        .expect("entity exists")
        .parent
        .as_ref()
        .map(|p| p.as_str().to_string())
}

#[test]
fn valid_tree_and_introduced_cycle_agree_on_both_surfaces() {
    let doc = valid_tree();

    // Valid move: accepted on both surfaces, parent updated.
    let (_dir, service) = service_with("valid", &doc);
    let (_, moved) = service
        .reparent_entity(SCENE, "root", Some("other"), None)
        .unwrap();
    assert_eq!(moved.parent, Some(StableId::new("other")));
    let mut proc_doc = doc.clone();
    processor::apply(&mut proc_doc, &reparent_cmd("root", "other")).unwrap();
    assert_eq!(parent_of(&proc_doc, "root").as_deref(), Some("other"));

    // Self-parent: the cycle the move itself introduces.
    let (_dir, service) = service_with("self", &doc);
    let revision_before = service.get(SCENE).unwrap().revision;
    let err = service
        .reparent_entity(SCENE, "a", Some("a"), None)
        .unwrap_err();
    assert!(
        matches!(&err, SemanticError::InvalidInput(msg) if msg == "Reparent would create cycle through a")
    );
    assert_eq!(service.get(SCENE).unwrap().revision, revision_before);
    let mut proc_doc = doc.clone();
    let proc_err = processor::apply(&mut proc_doc, &reparent_cmd("a", "a")).unwrap_err();
    assert!(matches!(&proc_err, CommandError::WouldCreateCycle(id) if id.as_str() == "a"));
    assert_eq!(parent_of(&proc_doc, "a").as_deref(), Some("root"));

    // Descendant parent: same introduced-cycle verdict.
    let (_dir, service) = service_with("descendant", &doc);
    let err = service
        .reparent_entity(SCENE, "root", Some("b"), None)
        .unwrap_err();
    assert!(
        matches!(&err, SemanticError::InvalidInput(msg) if msg == "Reparent would create cycle through root")
    );
    let mut proc_doc = doc.clone();
    let proc_err = processor::apply(&mut proc_doc, &reparent_cmd("root", "b")).unwrap_err();
    assert!(matches!(&proc_err, CommandError::WouldCreateCycle(id) if id.as_str() == "root"));
    assert_eq!(parent_of(&proc_doc, "root"), None);
}

#[test]
fn missing_parent_and_dangling_ancestor_agree_on_both_surfaces() {
    let doc = valid_tree();

    // Proposed parent absent: not_found / EntityNotFound naming it.
    let (_dir, service) = service_with("missing-direct", &doc);
    let revision_before = service.get(SCENE).unwrap().revision;
    let err = service
        .reparent_entity(SCENE, "a", Some("ghost"), None)
        .unwrap_err();
    assert!(matches!(&err, SemanticError::NotFound(id) if id == "ghost"));
    assert_eq!(service.get(SCENE).unwrap().revision, revision_before);
    let mut proc_doc = doc.clone();
    let proc_err = processor::apply(&mut proc_doc, &reparent_cmd("a", "ghost")).unwrap_err();
    assert!(matches!(&proc_err, CommandError::EntityNotFound(id) if id.as_str() == "ghost"));

    // Dangling ancestor: b's parent id is absent. The former walks
    // accepted this as valid; both surfaces now name the ghost.
    let dangling = doc_with(vec![entity("root", None), entity("b", Some("ghost"))]);
    let (_dir, service) = service_with("dangling", &dangling);
    let err = service
        .reparent_entity(SCENE, "root", Some("b"), None)
        .unwrap_err();
    assert!(matches!(&err, SemanticError::NotFound(id) if id == "ghost"));
    let mut proc_doc = dangling.clone();
    let proc_err = processor::apply(&mut proc_doc, &reparent_cmd("root", "b")).unwrap_err();
    assert!(matches!(&proc_err, CommandError::EntityNotFound(id) if id.as_str() == "ghost"));
    assert_eq!(parent_of(&proc_doc, "root"), None);
}

#[test]
fn pre_existing_cycle_rejected_distinctly_on_both_surfaces() {
    // x <-> y already cycles in the stored document, unrelated to
    // the moved entity: the move creates no cycle, but the walked
    // chain never terminates. Both surfaces reject typed with
    // their own pre-existing-cycle message; nothing is written.
    // (The former duplicated walks looped forever on this shape.)
    let doc = doc_with(vec![
        entity("mover", None),
        entity("x", Some("y")),
        entity("y", Some("x")),
    ]);
    let (_dir, service) = service_with("preexisting", &doc);
    let revision_before = service.get(SCENE).unwrap().revision;
    let err = service
        .reparent_entity(SCENE, "mover", Some("x"), None)
        .unwrap_err();
    assert!(
        matches!(&err, SemanticError::InvalidInput(msg) if msg.contains("existing hierarchy cycle"))
    );
    assert_eq!(service.get(SCENE).unwrap().revision, revision_before);

    let mut proc_doc = doc.clone();
    let proc_err = processor::apply(&mut proc_doc, &reparent_cmd("mover", "x")).unwrap_err();
    assert!(
        matches!(&proc_err, CommandError::InvalidArgument(msg) if msg.contains("already contains a cycle"))
    );
    assert_eq!(parent_of(&proc_doc, "mover"), None);
}

#[test]
fn long_chain_valid_reparent_on_both_surfaces() {
    let doc = long_chain(300);

    // Leaf back under the root: valid on both surfaces.
    let (_dir, service) = service_with("long-valid", &doc);
    let (_, moved) = service
        .reparent_entity(SCENE, "e299", Some("e0"), None)
        .unwrap();
    assert_eq!(moved.parent, Some(StableId::new("e0")));
    let mut proc_doc = doc.clone();
    processor::apply(&mut proc_doc, &reparent_cmd("e299", "e0")).unwrap();
    assert_eq!(parent_of(&proc_doc, "e299").as_deref(), Some("e0"));

    // Root under a deep descendant: introduced cycle on both.
    let (_dir, service) = service_with("long-cycle", &doc);
    let err = service
        .reparent_entity(SCENE, "e0", Some("e298"), None)
        .unwrap_err();
    assert!(
        matches!(&err, SemanticError::InvalidInput(msg) if msg == "Reparent would create cycle through e0")
    );
    let mut proc_doc = doc.clone();
    let proc_err = processor::apply(&mut proc_doc, &reparent_cmd("e0", "e298")).unwrap_err();
    assert!(matches!(&proc_err, CommandError::WouldCreateCycle(id) if id.as_str() == "e0"));
}
