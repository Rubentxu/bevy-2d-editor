//! TASK-491: undo/redo restore the document *exactly*.
//!
//! For every relevant operation the round trip
//! `apply(forward)` -> `apply(inverse)` must reproduce the original
//! document byte for byte (`SceneDocument::canonical_bytes`: entity
//! order, component order, values, parent/child relations, and
//! present/absent keys — no schema defaults materialized by the
//! restore), and re-applying the forward command (`redo`) must
//! reproduce the post-forward document byte for byte.
//!
//! The fixture document is deliberately non-trivial: distinct
//! `local_id`s, `extension_data`, a hierarchy, an incomplete
//! component (keys absent), and a legacy entity carrying duplicate
//! singleton types — the shapes the old inverses rebuilt instead of
//! restoring (TASK-485/486 limitations).

#[path = "support/mod.rs"]
mod support;

use editor_bevy::{
    StableId,
    document::{ComponentInstance, Entity, LocalId, SceneDocument},
    processor,
    schema::ComponentTypeId,
};
use editor_model::command::{Command, CommandError};
use serde_json::json;
use std::collections::BTreeMap;

fn init_registry() {
    editor_bevy::schema::__test_only::register_builtins();
}

fn component(type_id: &str, values: serde_json::Value) -> ComponentInstance {
    ComponentInstance {
        type_id: ComponentTypeId::new(type_id),
        values,
    }
}

fn transform() -> ComponentInstance {
    component(
        "editor.Transform2D",
        json!({"translation": {"x": 1.0, "y": 2.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}),
    )
}

fn sprite(asset: &str) -> ComponentInstance {
    // Deliberately incomplete: no color/anchor keys.
    component("editor.Sprite2D", json!({"asset": asset}))
}

fn visible() -> ComponentInstance {
    component("editor.Visible", json!({"visible": true}))
}

fn logic_binding_custom() -> ComponentInstance {
    // Incomplete: only an unrelated key is present.
    component("editor.LogicBinding", json!({"custom": true}))
}

fn entity(
    id: &str,
    local_id: &str,
    name: &str,
    parent: Option<&str>,
    components: Vec<ComponentInstance>,
    extension_data: BTreeMap<String, serde_json::Value>,
) -> Entity {
    Entity {
        id: StableId::new(id),
        local_id: LocalId::new(local_id),
        name: name.to_string(),
        parent: parent.map(StableId::new),
        components,
        extension_data,
    }
}

/// Non-trivial fixture: hierarchy, distinct local_ids, extension
/// data, central/incomplete components, and a legacy entity with
/// duplicated singleton Sprite2D copies.
fn fixture_doc() -> SceneDocument {
    let mut root_ext = BTreeMap::new();
    root_ext.insert("legacy_key".to_string(), json!({"keep": 1}));
    let mut mid_ext = BTreeMap::new();
    mid_ext.insert("note".to_string(), json!("hijo"));
    let mut legacy_ext = BTreeMap::new();
    legacy_ext.insert("origin".to_string(), json!("legacy"));
    SceneDocument {
        version: "0.1".to_string(),
        scene_id: "task491".to_string(),
        name: "Task 491".to_string(),
        entities: vec![
            entity(
                "ent_root",
                "root-local",
                "Root",
                None,
                vec![transform(), sprite("mid.png"), visible()],
                root_ext,
            ),
            entity(
                "ent_mid",
                "mid-local",
                "Mid",
                Some("ent_root"),
                vec![sprite("dup1.png"), transform(), sprite("dup2.png")],
                mid_ext,
            ),
            entity(
                "ent_child",
                "child-local",
                "Child",
                Some("ent_mid"),
                vec![logic_binding_custom(), transform()],
                BTreeMap::new(),
            ),
            entity(
                "ent_legacy",
                "legacy-local",
                "Legacy",
                Some("ent_root"),
                vec![
                    sprite("first.png"),
                    transform(),
                    sprite("second.png"),
                    logic_binding_custom(),
                ],
                legacy_ext,
            ),
        ],
        instances: BTreeMap::new(),
        extension_data: BTreeMap::new(),
    }
}

fn bytes(doc: &SceneDocument) -> Vec<u8> {
    doc.canonical_bytes()
}

fn assert_bytes_eq(context: &str, expected: &[u8], actual: &SceneDocument) {
    let actual_bytes = bytes(actual);
    assert_eq!(
        String::from_utf8_lossy(expected),
        String::from_utf8_lossy(&actual_bytes),
        "{context}: document differs byte for byte\nexpected:\n{}\nactual:\n{}",
        String::from_utf8_lossy(expected),
        String::from_utf8_lossy(&actual_bytes),
    );
}

/// Apply `forward`, then its inverse (undo), then the forward again
/// (redo), asserting exact bytes at every stage. Returns the
/// post-forward bytes.
fn roundtrip_exact(doc: &mut SceneDocument, forward: &Command) {
    let before = bytes(doc);
    let inverse =
        processor::apply(doc, forward).unwrap_or_else(|e| panic!("forward failed: {e:?}"));
    let after = bytes(doc);
    processor::apply(doc, &inverse)
        .unwrap_or_else(|e| panic!("undo (inverse) failed: {e:?}; inverse was {inverse:?}"));
    assert_bytes_eq("undo must restore the exact document", &before, doc);
    processor::apply(doc, forward).unwrap_or_else(|e| panic!("redo failed: {e:?}"));
    assert_bytes_eq("redo must reapply the exact document", &after, doc);
}

#[test]
fn task491_remove_central_component_undo_redo_exact() {
    init_registry();
    let mut doc = fixture_doc();
    // ent_root: [Transform2D, Sprite2D, Visible] — remove the central one.
    let forward = Command::RemoveComponent {
        entity_id: StableId::new("ent_root"),
        type_id: ComponentTypeId::new("editor.Sprite2D"),
    };
    roundtrip_exact(&mut doc, &forward);
}

#[test]
fn task491_remove_incomplete_component_undo_exact_no_materialized_defaults() {
    init_registry();
    let mut doc = fixture_doc();
    // ent_child LogicBinding is {"custom": true} only. Undo must bring
    // back exactly that — not schema defaults such as asset_id:"".
    let forward = Command::RemoveComponent {
        entity_id: StableId::new("ent_child"),
        type_id: ComponentTypeId::new("editor.LogicBinding"),
    };
    roundtrip_exact(&mut doc, &forward);
    // Inverse-of-inverse chain, derived only from returned inverses:
    // apply forward, apply its inverse (exact values back at index 0),
    // then apply the inverse-of-inverse (removes that same instance).
    let mut doc2 = fixture_doc();
    let fwd_inverse = processor::apply(&mut doc2, &forward).unwrap();
    let redo_inverse = processor::apply(&mut doc2, &fwd_inverse).unwrap();
    assert_eq!(
        doc2.entities[2].components[0].type_id.as_str(),
        "editor.LogicBinding"
    );
    assert_eq!(
        doc2.entities[2].components[0].values,
        json!({"custom": true}),
        "restored incomplete component must not gain materialized defaults"
    );
    processor::apply(&mut doc2, &redo_inverse).unwrap();
    assert_eq!(doc2.entities[2].components.len(), 1);
    assert_eq!(
        doc2.entities[2].components[0].type_id.as_str(),
        "editor.Transform2D"
    );
}

#[test]
fn task491_remove_legacy_first_duplicate_undo_exact() {
    init_registry();
    let mut doc = fixture_doc();
    // Legacy reconciliation: ent_legacy carries two Sprite2D copies and
    // one remains after removing the first. Undo recreates a previously
    // existing duplicate — it must not fail typed, and must restore the
    // exact original order/values.
    let forward = Command::RemoveComponent {
        entity_id: StableId::new("ent_legacy"),
        type_id: ComponentTypeId::new("editor.Sprite2D"),
    };
    roundtrip_exact(&mut doc, &forward);
}

#[test]
fn task491_delete_legacy_entity_undo_redo_exact() {
    init_registry();
    let mut doc = fixture_doc();
    // ent_mid (index 1): distinct local_id, extension_data, parent
    // ent_root, child ent_child, and duplicated Sprite2D components.
    // Undo must restore all of it exactly and not be blocked by the
    // singleton policy for data that already existed.
    let forward = Command::DeleteEntity {
        id: StableId::new("ent_mid"),
    };
    roundtrip_exact(&mut doc, &forward);
}

#[test]
fn task491_delete_root_restores_children_parent_exact() {
    init_registry();
    let mut doc = fixture_doc();
    // Deleting ent_root reparents ent_mid/ent_legacy to root; undo must
    // restore their parent pointers (and ent_root's own local_id,
    // extension_data and index 0 position).
    let forward = Command::DeleteEntity {
        id: StableId::new("ent_root"),
    };
    roundtrip_exact(&mut doc, &forward);
}

#[test]
fn task491_set_component_field_undo_redo_exact() {
    init_registry();
    let mut doc = fixture_doc();
    let forward = Command::SetComponentField {
        entity_id: StableId::new("ent_root"),
        type_id: ComponentTypeId::new("editor.Sprite2D"),
        field_path: "asset".to_string(),
        value: json!("edited.png"),
    };
    roundtrip_exact(&mut doc, &forward);
}

#[test]
fn task491_logic_binding_recreate_batch_undo_exact() {
    init_registry();
    let mut doc = fixture_doc();
    // TASK-485 shape: recreate the incomplete LogicBinding in one batch.
    // Undo must restore {"custom": true} at index 0, without defaults.
    let forward = Command::Batch {
        label: "Set logic binding next-graph".to_string(),
        commands: vec![
            Command::RemoveComponent {
                entity_id: StableId::new("ent_child"),
                type_id: ComponentTypeId::new("editor.LogicBinding"),
            },
            Command::AddComponent {
                entity_id: StableId::new("ent_child"),
                type_id: ComponentTypeId::new("editor.LogicBinding"),
                values: json!({"custom": true, "asset_id": "next-graph", "version": 1}),
            },
        ],
    };
    roundtrip_exact(&mut doc, &forward);
}

#[test]
fn task491_add_component_undo_redo_exact() {
    init_registry();
    let mut doc = fixture_doc();
    let forward = Command::AddComponent {
        entity_id: StableId::new("ent_child"),
        type_id: ComponentTypeId::new("editor.Visible"),
        values: json!({"visible": false}),
    };
    roundtrip_exact(&mut doc, &forward);
}

#[test]
fn task491_create_entity_undo_redo_exact() {
    init_registry();
    let mut doc = fixture_doc();
    let forward = Command::CreateEntity {
        id: StableId::new("ent_new"),
        name: "New".to_string(),
        components: vec![sprite("n.png")],
    };
    roundtrip_exact(&mut doc, &forward);
}

#[test]
fn task491_reparent_and_rename_undo_redo_exact() {
    init_registry();
    let mut doc = fixture_doc();
    let reparent = Command::ReparentEntity {
        entity_id: StableId::new("ent_child"),
        old_parent: None,
        new_parent: Some(StableId::new("ent_root")),
    };
    roundtrip_exact(&mut doc, &reparent);
    let rename = Command::RenameEntity {
        entity_id: StableId::new("ent_child"),
        old_name: None,
        new_name: "Renamed".to_string(),
    };
    roundtrip_exact(&mut doc, &rename);
}

#[test]
fn task491_public_duplicate_adds_still_rejected() {
    init_registry();
    let mut doc = fixture_doc();
    let before = bytes(&doc);
    // Public AddComponent of an already-owned type: still typed-rejected.
    let add = Command::AddComponent {
        entity_id: StableId::new("ent_legacy"),
        type_id: ComponentTypeId::new("editor.Sprite2D"),
        values: json!({"asset": "third.png"}),
    };
    assert!(matches!(
        processor::apply(&mut doc, &add),
        Err(CommandError::DuplicateComponent { .. })
    ));
    assert_bytes_eq("rejected duplicate add must not mutate", &before, &doc);
    // Public CreateEntity born with duplicates: still typed-rejected.
    let create = Command::CreateEntity {
        id: StableId::new("ent_dup"),
        name: "Dup".to_string(),
        components: vec![sprite("a.png"), sprite("b.png")],
    };
    assert!(matches!(
        processor::apply(&mut doc, &create),
        Err(CommandError::DuplicateComponent { .. })
    ));
    assert_bytes_eq("rejected duplicate create must not mutate", &before, &doc);
}
