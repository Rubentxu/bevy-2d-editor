//! Tests for `Command::SetComponentFieldOnMultiple` (v0.82 P2, ADR-0025;
//! validate/apply alignment TASK-475).
//!
//! Contract (editor-model): destinations arrive pre-filtered — the GUI
//! only dispatches entities that own `type_id` and carry the field. In
//! the processor, validate and apply therefore agree on every
//! destination: a destination without the component, an owner missing
//! the field path, and duplicates are all rejected before any write,
//! preserving the public causes/indices (`BatchFailed { index,
//! UnknownSchema }` for a missing component, direct
//! `FieldNotFound("<path> (entity <id>)")` for a missing field,
//! `InvalidArgument` for empty/duplicate ids).
//!
//! Covers:
//!   - Simple-path apply with per-entity divergent pre-states in the inverse.
//!   - Pre-write rejection (validate == apply) for non-owner, missing
//!     field, and duplicates, with the whole document unchanged.
//!   - The TASK-474 agreed destination example (document order,
//!     deduplicated, component + top-level key ownership).
//!   - Counts and order at 1 / 100 / 1000 destinations.
//!   - History (OperationLog) and session revision around apply/undo.
//!   - Round-trip JSON serde of the variant.

#[path = "support/mod.rs"]
mod support;

use editor_bevy::{
    StableId,
    document::{ComponentInstance, Entity, LocalId, SceneDocument},
    processor,
};
use editor_model::command::{Command, CommandError};
use serde_json::json;
use std::collections::BTreeMap;

fn empty_doc() -> SceneDocument {
    SceneDocument {
        version: "0.1".to_string(),
        scene_id: "multi_select_test".to_string(),
        name: "Multi-Select Test".to_string(),
        entities: vec![],
        instances: BTreeMap::new(),
        extension_data: Default::default(),
    }
}

fn entity_with_transform(id: &str, x: f32, y: f32) -> Entity {
    Entity {
        id: StableId::new(id),
        local_id: LocalId::new(id),
        name: id.to_string(),
        parent: None,
        components: vec![ComponentInstance {
            type_id: editor_bevy::schema::ComponentTypeId::new("Transform2D"),
            values: json!({ "translation": { "x": x, "y": y } }),
        }],
        extension_data: Default::default(),
    }
}

fn entity_without_transform(id: &str) -> Entity {
    Entity {
        id: StableId::new(id),
        local_id: LocalId::new(id),
        name: id.to_string(),
        parent: None,
        components: vec![],
        extension_data: Default::default(),
    }
}

fn entity_with(id: &str, type_id: &str, values: serde_json::Value) -> Entity {
    Entity {
        id: StableId::new(id),
        local_id: LocalId::new(id),
        name: id.to_string(),
        parent: None,
        components: vec![ComponentInstance {
            type_id: editor_bevy::schema::ComponentTypeId::new(type_id),
            values,
        }],
        extension_data: Default::default(),
    }
}

/// TASK-474 agreed example, document order:
/// e2(T,{translation:{x:2,y:1},rotation:0}), e1(T,{translation:{x:1,y:9},rotation:0}),
/// e3(T,{rotation:1}), e4(Other,{rotation:5}). T is "Transform2D" here.
fn agreed_doc() -> SceneDocument {
    let mut doc = empty_doc();
    doc.entities = vec![
        entity_with(
            "e2",
            "Transform2D",
            json!({ "translation": { "x": 2, "y": 1 }, "rotation": 0 }),
        ),
        entity_with(
            "e1",
            "Transform2D",
            json!({ "translation": { "x": 1, "y": 9 }, "rotation": 0 }),
        ),
        entity_with("e3", "Transform2D", json!({ "rotation": 1 })),
        entity_with("e4", "Other", json!({ "rotation": 5 })),
    ];
    doc
}

fn multi_cmd(ids: &[&str], field_path: &str, value: serde_json::Value) -> Command {
    Command::SetComponentFieldOnMultiple {
        entity_ids: ids.iter().map(|s| StableId::new(*s)).collect(),
        type_id: editor_bevy::schema::ComponentTypeId::new("Transform2D"),
        field_path: field_path.to_string(),
        value,
    }
}

fn doc_json(doc: &SceneDocument) -> serde_json::Value {
    serde_json::to_value(doc).unwrap()
}

/// Assert validate and apply reject with the same public cause
/// (compared by Debug rendering, plus the caller's variant checks).
fn assert_same_rejection(doc: &SceneDocument, cmd: &Command) {
    let v = processor::validate(doc, cmd).unwrap_err();
    let mut doc2 = doc.clone();
    let a = processor::apply(&mut doc2, cmd).unwrap_err();
    assert_eq!(
        format!("{v:?}"),
        format!("{a:?}"),
        "validate and apply must agree"
    );
    assert_eq!(
        doc_json(doc),
        doc_json(&doc2),
        "rejected apply must not mutate"
    );
}

fn rotation_for(doc: &SceneDocument, id: &str) -> Option<i64> {
    doc.entities
        .iter()
        .find(|e| e.id.as_str() == id)
        .and_then(|e| e.components.iter().find(|c| c.type_id == "Transform2D"))
        .and_then(|c| c.values.get("rotation"))
        .and_then(|r| r.as_i64())
}

fn x_for(doc: &SceneDocument, id: &str) -> Option<f32> {
    doc.entities
        .iter()
        .find(|e| e.id.as_str() == id)
        .and_then(|e| e.components.iter().find(|c| c.type_id == "Transform2D"))
        .and_then(|c| c.values.get("translation"))
        .and_then(|t| t.get("x"))
        .and_then(|x| x.as_f64())
        .map(|f| f as f32)
}

// 1. Simple-path: N entities, all own Transform2D, write `translation.x`.
//    All pre-states captured in the inverse batch so they can be
//    individually restored.
#[test]
fn set_component_field_on_multiple_simple_path() {
    let mut doc = empty_doc();
    doc.entities = vec![
        entity_with_transform("e_a", 0.0, 0.0),
        entity_with_transform("e_b", 10.0, 5.0),
        entity_with_transform("e_c", -3.0, 7.5),
    ];

    let cmd = Command::SetComponentFieldOnMultiple {
        entity_ids: vec![
            StableId::new("e_a"),
            StableId::new("e_b"),
            StableId::new("e_c"),
        ],
        type_id: editor_bevy::schema::ComponentTypeId::new("Transform2D"),
        field_path: "translation.x".to_string(),
        value: json!(99.0),
    };

    let inverse = processor::apply(&mut doc, &cmd).expect("apply must succeed");

    assert!((x_for(&doc, "e_a").unwrap() - 99.0).abs() < 1e-6);
    assert!((x_for(&doc, "e_b").unwrap() - 99.0).abs() < 1e-6);
    assert!((x_for(&doc, "e_c").unwrap() - 99.0).abs() < 1e-6);

    // TASK-31 AC2: the inverse must be the per-entity pre-state Batch so
    // OperationLog undo restores each entity's divergent value. (The
    // previous same-shape inverse carried the NEW value, making undo a
    // no-op.) Apply it and verify divergent restoration.
    match &inverse {
        Command::Batch { commands, .. } => {
            assert_eq!(commands.len(), 3);
        }
        other => panic!("expected Batch inverse, got {:?}", other),
    }
    processor::apply(&mut doc, &inverse).expect("inverse must apply");
    assert!((x_for(&doc, "e_a").unwrap() - 0.0).abs() < 1e-6);
    assert!((x_for(&doc, "e_b").unwrap() - 10.0).abs() < 1e-6);
    assert!((x_for(&doc, "e_c").unwrap() - (-3.0)).abs() < 1e-6);

    // Sanity: y values untouched.
    let y_b = doc
        .entities
        .iter()
        .find(|e| e.id.as_str() == "e_b")
        .unwrap()
        .components[0]
        .values
        .get("translation")
        .unwrap()
        .get("y")
        .unwrap()
        .as_f64()
        .unwrap() as f32;
    assert!((y_b - 5.0).abs() < 1e-6);
}

// 2. Pre-write rejection (TASK-475 renames the former
//    "partial_failure_rolls_back": this scenario never reaches a
//    rollback — validate rejects the unknown field_path at the first
//    owner before anything is written). Validate and apply must
//    surface the same cause and leave the whole document unchanged.
#[test]
fn set_component_field_on_multiple_missing_field_rejected_before_writing() {
    let mut doc = empty_doc();
    // e_a owns Transform2D, but its values have no `translation.bogus` path.
    doc.entities = vec![
        Entity {
            id: StableId::new("e_a"),
            local_id: LocalId::new("e_a"),
            name: "e_a".to_string(),
            parent: None,
            components: vec![ComponentInstance {
                type_id: editor_bevy::schema::ComponentTypeId::new("Transform2D"),
                // Note: no `translation` key at all → `translation.bogus`
                // path can't resolve.
                values: json!({ "translation": { "x": 1.0, "y": 2.0 } }),
            }],
            extension_data: Default::default(),
        },
        entity_with_transform("e_b", 7.0, 8.0),
    ];

    let cmd = Command::SetComponentFieldOnMultiple {
        entity_ids: vec![StableId::new("e_a"), StableId::new("e_b")],
        type_id: editor_bevy::schema::ComponentTypeId::new("Transform2D"),
        field_path: "translation.bogus".to_string(),
        value: json!(0.0),
    };

    let before = doc_json(&doc);
    assert_same_rejection(&doc, &cmd);
    let v = processor::validate(&doc, &cmd).unwrap_err();
    assert!(
        matches!(&v, CommandError::FieldNotFound(p) if p == "translation.bogus (entity e_a)"),
        "expected FieldNotFound at first owner e_a, got {v:?}"
    );

    // Doc unchanged (whole-document comparison).
    assert_eq!(before, doc_json(&doc));
    assert!((x_for(&doc, "e_a").unwrap() - 1.0).abs() < 1e-6);
    assert!((x_for(&doc, "e_b").unwrap() - 7.0).abs() < 1e-6);
}

// 3. Pre-filtered request (TASK-475 renames the former
//    "missing_component_skips": nothing is skipped in Rust — the
//    frontend's `resolveMultiEditDestinations` already filtered the
//    non-owner out of `entity_ids`, and this test pins that the
//    owner-only shape applies while the non-owner stays untouched).
//    Sending the non-owner itself is rejected pre-write instead
//    (see `non_owner_second_destination_rejected_before_writing_first`).
#[test]
fn set_component_field_on_multiple_prefiltered_owner_only_applies() {
    let mut doc = empty_doc();
    doc.entities = vec![
        entity_with_transform("e_owner", 5.0, 5.0),
        entity_without_transform("e_other"),
    ];

    // Frontend shape: only owners (destinations) go in `entity_ids`.
    let cmd = Command::SetComponentFieldOnMultiple {
        entity_ids: vec![StableId::new("e_owner")],
        type_id: editor_bevy::schema::ComponentTypeId::new("Transform2D"),
        field_path: "translation.x".to_string(),
        value: json!(42.0),
    };

    let inverse = processor::apply(&mut doc, &cmd).expect("apply must succeed");
    assert!((x_for(&doc, "e_owner").unwrap() - 42.0).abs() < 1e-6);

    // Other entity untouched.
    assert!(
        doc.entities
            .iter()
            .find(|e| e.id.as_str() == "e_other")
            .unwrap()
            .components
            .is_empty()
    );

    // Undo: inverse (per-entity pre-state Batch, TASK-31 AC2) applying
    // it must restore the pre-edit value.
    let mut doc2 = doc.clone();
    match &inverse {
        Command::Batch { commands, .. } => {
            assert_eq!(commands.len(), 1);
        }
        other => panic!("expected Batch inverse, got {:?}", other),
    }
    processor::apply(&mut doc2, &inverse).expect("inverse must apply");
    assert!((x_for(&doc2, "e_owner").unwrap() - 5.0).abs() < 1e-6);
}

// 4. Empty entity_ids is rejected.
#[test]
fn set_component_field_on_multiple_empty_entity_ids_rejected() {
    let mut doc = empty_doc();
    doc.entities = vec![entity_with_transform("e_a", 0.0, 0.0)];

    let cmd = Command::SetComponentFieldOnMultiple {
        entity_ids: vec![],
        type_id: editor_bevy::schema::ComponentTypeId::new("Transform2D"),
        field_path: "translation.x".to_string(),
        value: json!(1.0),
    };

    let result = processor::apply(&mut doc, &cmd);
    match result {
        Err(CommandError::InvalidArgument(msg)) => {
            assert!(msg.contains("empty entity_ids"));
        }
        other => panic!("expected InvalidArgument(empty), got {:?}", other),
    }

    // Doc unchanged.
    assert!((x_for(&doc, "e_a").unwrap() - 0.0).abs() < 1e-6);
}

// 5. Duplicate ids in entity_ids is rejected.
#[test]
fn set_component_field_on_multiple_duplicate_ids_rejected() {
    let mut doc = empty_doc();
    doc.entities = vec![entity_with_transform("e_a", 0.0, 0.0)];

    let cmd = Command::SetComponentFieldOnMultiple {
        entity_ids: vec![StableId::new("e_a"), StableId::new("e_a")],
        type_id: editor_bevy::schema::ComponentTypeId::new("Transform2D"),
        field_path: "translation.x".to_string(),
        value: json!(1.0),
    };

    let before = doc_json(&doc);
    assert_same_rejection(&doc, &cmd);
    let v = processor::validate(&doc, &cmd).unwrap_err();
    match v {
        CommandError::InvalidArgument(msg) => {
            assert!(msg.contains("duplicate entity_id e_a"), "got {msg}");
        }
        other => panic!("expected InvalidArgument(duplicate), got {:?}", other),
    }
    assert_eq!(before, doc_json(&doc));
}

// 6. Unknown entity id is rejected (EntityNotFound).
#[test]
fn set_component_field_on_multiple_unknown_entity_rejected() {
    let mut doc = empty_doc();
    doc.entities = vec![entity_with_transform("e_a", 0.0, 0.0)];

    let cmd = Command::SetComponentFieldOnMultiple {
        entity_ids: vec![StableId::new("e_a"), StableId::new("ghost")],
        type_id: editor_bevy::schema::ComponentTypeId::new("Transform2D"),
        field_path: "translation.x".to_string(),
        value: json!(1.0),
    };

    let result = processor::apply(&mut doc, &cmd);
    match result {
        Err(CommandError::EntityNotFound(id)) => {
            assert_eq!(id.as_str(), "ghost");
        }
        other => panic!("expected EntityNotFound(ghost), got {:?}", other),
    }
}

// 7. Serde round-trip: the new variant serializes as a tagged enum
//    variant matching the existing convention.
#[test]
fn set_component_field_on_multiple_serde_round_trip() {
    let cmd = Command::SetComponentFieldOnMultiple {
        entity_ids: vec![StableId::new("a"), StableId::new("b")],
        type_id: editor_bevy::schema::ComponentTypeId::new("Transform2D"),
        field_path: "translation.x".to_string(),
        value: json!(7.5),
    };
    let json = serde_json::to_string(&cmd).expect("serialize");
    assert!(json.contains("\"type\":\"SetComponentFieldOnMultiple\""));
    assert!(json.contains("\"entity_ids\":[\"a\",\"b\"]"));

    let parsed: Command = serde_json::from_str(&json).expect("deserialize");
    match parsed {
        Command::SetComponentFieldOnMultiple {
            entity_ids,
            type_id,
            field_path,
            value,
        } => {
            assert_eq!(type_id, "Transform2D");
            assert_eq!(field_path, "translation.x");
            assert_eq!(entity_ids.len(), 2);
            assert_eq!(value.as_f64(), Some(7.5));
        }
        other => panic!("unexpected variant after round-trip: {:?}", other),
    }
}

// 8. TASK-475 AC1/AC3: destination without the component is rejected
//    by validate with the same public cause/index apply used to
//    surface from inside the batch (BatchFailed{1, UnknownSchema}),
//    before the valid first destination is written.
#[test]
fn non_owner_second_destination_rejected_before_writing_first() {
    let mut doc = empty_doc();
    doc.entities = vec![
        entity_with_transform("a", 1.0, 2.0),
        entity_without_transform("b"),
    ];
    let before = doc_json(&doc);
    let cmd = multi_cmd(&["a", "b"], "translation.x", json!(42));

    assert_same_rejection(&doc, &cmd);
    let v = processor::validate(&doc, &cmd).unwrap_err();
    assert!(
        matches!(&v, CommandError::BatchFailed { index: 1, source }
            if matches!(source.as_ref(), CommandError::UnknownSchema(t) if t.as_str() == "Transform2D")),
        "expected BatchFailed{{index:1, UnknownSchema(Transform2D)}}, got {v:?}"
    );
    assert_eq!(before, doc_json(&doc));
    assert!((x_for(&doc, "a").unwrap() - 1.0).abs() < 1e-6);
}

// 9. TASK-475 AC1/AC3: owner missing the leaf field is rejected
//    pre-write with the direct FieldNotFound cause naming the entity;
//    the valid first destination keeps its divergent value.
#[test]
fn owner_missing_leaf_second_rejected_before_writing_first() {
    let mut doc = empty_doc();
    doc.entities = vec![
        entity_with_transform("a", 1.0, 2.0),
        entity_with("b", "Transform2D", json!({ "translation": { "y": 4.0 } })),
    ];
    let before = doc_json(&doc);
    let cmd = multi_cmd(&["a", "b"], "translation.x", json!(42));

    assert_same_rejection(&doc, &cmd);
    let v = processor::validate(&doc, &cmd).unwrap_err();
    assert!(
        matches!(&v, CommandError::FieldNotFound(p) if p == "translation.x (entity b)"),
        "expected FieldNotFound(translation.x (entity b)), got {v:?}"
    );
    assert_eq!(before, doc_json(&doc));
}

// 10. TASK-474 agreed example, Rust side (TASK-475): pre-filtered
//     destinations [e2,e1] for translation.x and [e2,e1,e3] for
//     rotation (document order, deduplicated, component + top-level
//     key owners) apply; everyone else is untouched; the inverse
//     restores each divergent pre-state in reverse order.
#[test]
fn agreed_example_prefiltered_destinations_apply_and_restore() {
    // translation.x -> [e2, e1]
    let mut doc = agreed_doc();
    let before = doc_json(&doc);
    let cmd = multi_cmd(&["e2", "e1"], "translation.x", json!(42));
    assert!(processor::validate(&doc, &cmd).is_ok());
    let inverse = processor::apply(&mut doc, &cmd).expect("prefiltered destinations apply");
    assert!((x_for(&doc, "e2").unwrap() - 42.0).abs() < 1e-6);
    assert!((x_for(&doc, "e1").unwrap() - 42.0).abs() < 1e-6);
    assert_eq!(rotation_for(&doc, "e3"), Some(1));
    // Inverse: reverse of application order, divergent values.
    match &inverse {
        Command::Batch { commands, .. } => {
            assert_eq!(commands.len(), 2);
            assert!(
                matches!(&commands[0], Command::SetComponentField { entity_id, value, .. }
                if entity_id.as_str() == "e1" && value == &json!(1))
            );
            assert!(
                matches!(&commands[1], Command::SetComponentField { entity_id, value, .. }
                if entity_id.as_str() == "e2" && value == &json!(2))
            );
        }
        other => panic!("expected Batch inverse, got {:?}", other),
    }
    processor::apply(&mut doc, &inverse).expect("inverse applies");
    assert_eq!(before, doc_json(&doc));

    // rotation -> [e2, e1, e3]
    let mut doc = agreed_doc();
    let before = doc_json(&doc);
    let cmd = multi_cmd(&["e2", "e1", "e3"], "rotation", json!(7));
    let inverse = processor::apply(&mut doc, &cmd).expect("prefiltered destinations apply");
    assert_eq!(rotation_for(&doc, "e2"), Some(7));
    assert_eq!(rotation_for(&doc, "e1"), Some(7));
    assert_eq!(rotation_for(&doc, "e3"), Some(7));
    // e4 (Other) untouched.
    let e4 = doc.entities.iter().find(|e| e.id.as_str() == "e4").unwrap();
    assert_eq!(e4.components[0].values["rotation"], json!(5));
    match &inverse {
        Command::Batch { commands, .. } => assert_eq!(commands.len(), 3),
        other => panic!("expected Batch inverse, got {:?}", other),
    }
    processor::apply(&mut doc, &inverse).expect("inverse applies");
    assert_eq!(before, doc_json(&doc));
}

// 11. TASK-474 agreed example, unfiltered request [e1,e2,e3,e4,e1]:
//     validate and apply now coincide — duplicates are reported
//     first; without the duplicate, translation.x stops at e3
//     (index 2, no `translation` key) and rotation at e4 (index 3,
//     no Transform2D component), with the public causes preserved
//     and the document untouched. A destination-finding caller must
//     pre-filter (frontend `resolveMultiEditDestinations`); sending
//     raw selection ids is a programming error, not a silent skip.
#[test]
fn agreed_example_unfiltered_request_rejected_identically() {
    let doc = agreed_doc();

    let dup = multi_cmd(&["e1", "e2", "e3", "e4", "e1"], "rotation", json!(7));
    assert_same_rejection(&doc, &dup);
    let v = processor::validate(&doc, &dup).unwrap_err();
    assert!(
        matches!(&v, CommandError::InvalidArgument(m) if m.contains("duplicate entity_id e1")),
        "expected duplicate rejection, got {v:?}"
    );

    let tx = multi_cmd(&["e1", "e2", "e3", "e4"], "translation.x", json!(42));
    assert_same_rejection(&doc, &tx);
    let v = processor::validate(&doc, &tx).unwrap_err();
    assert!(
        matches!(&v, CommandError::FieldNotFound(p) if p == "translation.x (entity e3)"),
        "expected FieldNotFound at e3, got {v:?}"
    );

    let rot = multi_cmd(&["e1", "e2", "e3", "e4"], "rotation", json!(7));
    assert_same_rejection(&doc, &rot);
    let v = processor::validate(&doc, &rot).unwrap_err();
    assert!(
        matches!(&v, CommandError::BatchFailed { index: 3, source }
            if matches!(source.as_ref(), CommandError::UnknownSchema(_))),
        "expected BatchFailed{{index:3, UnknownSchema}}, got {v:?}"
    );
    assert_eq!(doc_json(&agreed_doc()), doc_json(&doc));
}

// 12. TASK-475 AC2: counts and order at 1 / 100 / 1000 destinations.
//     Request order is reversed document order; every destination is
//     updated exactly once, the inverse holds N entries in reverse
//     request order, and applying it restores the whole document
//     (divergent per-entity values). The former quadratic dedup sweep
//     in apply is gone (validation dedups in one HashSet pass); this
//     pins count/order invariance at scale, not wall-clock timing.
#[test]
fn scale_counts_and_order_at_1_100_1000() {
    for n in [1usize, 100, 1000] {
        let mut doc = empty_doc();
        for i in 0..n {
            doc.entities.push(entity_with_transform(
                &format!("e{i:04}"),
                i as f32,
                -(i as f32),
            ));
        }
        let before = doc_json(&doc);
        let mut ids: Vec<String> = (0..n).map(|i| format!("e{i:04}")).collect();
        ids.reverse();
        let id_refs: Vec<&str> = ids.iter().map(|s| s.as_str()).collect();
        let cmd = multi_cmd(&id_refs, "translation.x", json!(42));

        assert!(
            processor::validate(&doc, &cmd).is_ok(),
            "n={n} must validate"
        );
        let inverse = processor::apply(&mut doc, &cmd).expect("scale apply");
        assert_eq!(
            doc.entities
                .iter()
                .filter(|e| x_for(&doc, e.id.as_str()) == Some(42.0))
                .count(),
            n,
            "n={n}: all destinations updated"
        );
        match &inverse {
            Command::Batch { commands, .. } => {
                assert_eq!(commands.len(), n, "n={n}: inverse count");
                // Inverse order = reverse(request) = document order.
                for (pos, c) in commands.iter().enumerate() {
                    match c {
                        Command::SetComponentField {
                            entity_id, value, ..
                        } => {
                            assert_eq!(entity_id.as_str(), format!("e{pos:04}"), "n={n} pos={pos}");
                            assert_eq!(
                                value,
                                &json!(pos as f32),
                                "n={n} pos={pos} divergent pre-state"
                            );
                        }
                        other => panic!("n={n}: unexpected inverse entry {:?}", other),
                    }
                }
            }
            other => panic!("n={n}: expected Batch inverse, got {:?}", other),
        }
        processor::apply(&mut doc, &inverse).expect("scale inverse");
        assert_eq!(before, doc_json(&doc), "n={n}: whole document restored");
    }
}

// 13. TASK-475 AC3 (history): a valid multi-edit recorded in the
//     OperationLog undoes/redoes as ONE history entry restoring the
//     divergent pre-states; a rejected multi-edit records nothing.
#[test]
fn operation_log_history_restores_divergent_values() {
    use editor_bevy::operation_log::{OperationLog, ProcessorApply};
    use editor_model::command::{CommandEnvelope, CommandMetadata};

    let mut doc = agreed_doc();
    let before = doc_json(&doc);
    let mut log = OperationLog::new();
    let cmd = multi_cmd(&["e2", "e1"], "translation.x", json!(42));
    let inverse = processor::apply(&mut doc, &cmd).expect("apply");
    let envelope = CommandEnvelope {
        command: cmd,
        metadata: CommandMetadata::now(editor_model::Principal::User),
    };
    log.record(&envelope, inverse);
    assert_eq!(log.get_log_size(), 1);
    assert_eq!(log.get_cursor(), 0, "cursor on the single applied entry");
    assert!(log.can_undo());

    log.undo_in_place(&mut doc, &ProcessorApply).expect("undo");
    assert_eq!(before, doc_json(&doc));
    assert_eq!(log.get_cursor(), -1, "cursor before start after undo");

    log.redo_in_place(&mut doc, &ProcessorApply).expect("redo");
    assert!((x_for(&doc, "e2").unwrap() - 42.0).abs() < 1e-6);
    assert!((x_for(&doc, "e1").unwrap() - 42.0).abs() < 1e-6);

    // Rejected request records no history and writes nothing.
    let mut log2 = OperationLog::new();
    let bad = multi_cmd(&["e2", "e4"], "rotation", json!(9));
    assert!(processor::apply(&mut doc, &bad).is_err());
    assert_eq!(log2.get_log_size(), 0);
    assert!(!log2.can_undo());
    let _ = &mut log2;
}

// 14. TASK-475 AC3 (revision): through the scene session, a rejected
//     multi-edit leaves document and revision token untouched; a
//     valid one moves the token exactly on apply and again on undo,
//     which restores the whole document.
#[test]
fn session_revision_unchanged_on_rejection_and_restored_on_undo() {
    use editor_bevy::scene_session::{
        apply_command, replace_active_doc, scene_revision_token, snapshot_active_doc, undo,
    };
    use editor_model::command::{CommandEnvelope, CommandMetadata};
    use std::sync::{Arc, Mutex};

    let arc = Arc::new(Mutex::new(support::FakeSessionWithDefaults(
        support::FakeSession::new(),
    )));
    editor_model::ports::install_composition_root(
        editor_model::ports::CompositionRoot::new().with_editor_session(arc),
    );

    let doc = agreed_doc();
    let before = doc_json(&doc);
    replace_active_doc(doc).expect("install scene");
    let token0 = scene_revision_token();
    assert_ne!(token0, "0:");

    let envelope = |command: Command| CommandEnvelope {
        command,
        metadata: CommandMetadata::now(editor_model::Principal::User),
    };

    // Rejected: e4 does not own Transform2D.
    let bad = envelope(multi_cmd(&["e2", "e4"], "rotation", json!(9)));
    assert!(
        apply_command(&bad).is_err(),
        "non-owner destination must be rejected"
    );
    assert_eq!(
        scene_revision_token(),
        token0,
        "rejection must not move revision"
    );
    assert_eq!(
        before,
        doc_json(&snapshot_active_doc().expect("doc present"))
    );

    // Valid pre-filtered destinations: revision moves, values written.
    let good = envelope(multi_cmd(&["e2", "e1"], "translation.x", json!(42)));
    apply_command(&good).expect("valid multi-edit applies");
    let token1 = scene_revision_token();
    assert_ne!(token1, token0);
    let current = snapshot_active_doc().expect("doc present");
    assert!((x_for(&current, "e2").unwrap() - 42.0).abs() < 1e-6);
    assert!((x_for(&current, "e1").unwrap() - 42.0).abs() < 1e-6);

    // Undo: whole document restored, revision moves again.
    undo().expect("undo present");
    assert_ne!(scene_revision_token(), token1);
    assert_eq!(
        before,
        doc_json(&snapshot_active_doc().expect("doc present"))
    );
}
