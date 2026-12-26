//! TASK-507: history authority is separated from public editing.
//!
//! The exact-restore variants (`RestoreEntity`, `RestoreComponent`,
//! `RemoveComponentAt`, TASK-491) are history-internal mementos: only
//! the processor's inverse generation creates them and only
//! undo/redo/rollback consumes them. Every public frontier — the
//! processor's `*_public` primitives, the transaction kernel's
//! forward entries, WASM/JSON dispatch (unit-tested in `lib.rs`), the
//! changeset proposal service (unit-tested in editor-application) —
//! rejects them typed, without mutating, batches included. The
//! internal lane (processor primitives, operation-log undo/redo,
//! kernel rollback, persisted-history replay) keeps restoring
//! byte-exactly, legacy duplicates included.

use editor_bevy::{
    StableId,
    document::{ComponentInstance, Entity, LocalId, SceneDocument},
    operation_log::{OperationLog, ProcessorApply},
    processor,
    schema::ComponentTypeId,
};
use editor_model::command::{Command, CommandEnvelope, CommandError, CommandMetadata};
use editor_model::principal::Principal;
use editor_model::session::HistoryScope;
use editor_model::transaction::{Applier, ChangeOrigin, ChangeSet, KernelError};
use serde_json::json;
use std::collections::BTreeMap;

fn init_registry() {
    editor_bevy::schema::__test_only::register_builtins();
}

fn comp(type_id: &str, values: serde_json::Value) -> ComponentInstance {
    ComponentInstance {
        type_id: ComponentTypeId::new(type_id),
        values,
    }
}

fn transform() -> ComponentInstance {
    comp(
        "editor.Transform2D",
        json!({"translation": {"x": 1.0, "y": 2.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}),
    )
}

fn sprite(asset: &str) -> ComponentInstance {
    comp("editor.Sprite2D", json!({"asset": asset}))
}

fn entity(
    id: &str,
    local_id: &str,
    name: &str,
    parent: Option<&str>,
    components: Vec<ComponentInstance>,
) -> Entity {
    Entity {
        id: StableId::new(id),
        local_id: LocalId::new(local_id),
        name: name.to_string(),
        parent: parent.map(StableId::new),
        components,
        extension_data: BTreeMap::from([("k".to_string(), json!("v"))]),
    }
}

/// Root with a singleton Sprite2D, a legacy entity carrying duplicate
/// Sprite2D copies (reconciliation data), and a child for reparenting.
fn fixture_doc() -> SceneDocument {
    SceneDocument {
        version: "0.1".to_string(),
        scene_id: "task507".to_string(),
        name: "Task 507".to_string(),
        entities: vec![
            entity(
                "ent_root",
                "root-local",
                "Root",
                None,
                vec![
                    transform(),
                    sprite("a.png"),
                    comp("editor.Visible", json!({"visible": true})),
                ],
            ),
            entity(
                "ent_child",
                "child-local",
                "Child",
                Some("ent_root"),
                vec![transform()],
            ),
            entity(
                "ent_legacy",
                "legacy-local",
                "Legacy",
                Some("ent_root"),
                vec![sprite("first.png"), transform(), sprite("second.png")],
            ),
        ],
        instances: BTreeMap::new(),
        extension_data: BTreeMap::new(),
    }
}

fn bytes(doc: &SceneDocument) -> Vec<u8> {
    doc.canonical_bytes()
}

fn ghost_entity() -> Entity {
    let mut e = entity(
        "ent_ghost",
        "ghost-local",
        "Ghost",
        Some("ent_root"),
        vec![sprite("g1.png"), sprite("g2.png")],
    );
    e.extension_data = BTreeMap::from([("fabricated".to_string(), json!(true))]);
    e
}

fn restore_variants() -> Vec<(Command, &'static str)> {
    vec![
        (
            Command::RestoreEntity {
                entity: Box::new(ghost_entity()),
                index: 0,
                reparented_children: vec![],
            },
            "RestoreEntity",
        ),
        (
            Command::RestoreComponent {
                entity_id: StableId::new("ent_root"),
                type_id: ComponentTypeId::new("editor.Sprite2D"),
                values: json!({"asset": "fabricated.png"}),
                index: 2,
            },
            "RestoreComponent",
        ),
        (
            Command::RemoveComponentAt {
                entity_id: StableId::new("ent_root"),
                index: 0,
            },
            "RemoveComponentAt",
        ),
    ]
}

fn assert_history_internal(err: &CommandError, kind: &str) {
    assert!(
        matches!(err, CommandError::HistoryInternalCommand { kind: k } if *k == kind),
        "expected HistoryInternalCommand {{ kind: {kind} }}, got {err:?}"
    );
}

/// AC1 (processor lane): every public primitive rejects every restore
/// variant typed, before any mutation.
#[test]
fn task507_public_processor_rejects_each_restore_variant_without_mutating() {
    init_registry();
    for (cmd, kind) in restore_variants() {
        let mut doc = fixture_doc();
        let before = bytes(&doc);

        assert_history_internal(&processor::validate_public(&doc, &cmd).unwrap_err(), kind);
        assert_eq!(
            bytes(&doc),
            before,
            "validate_public({kind}) must not mutate"
        );

        assert_history_internal(&processor::apply_public(&mut doc, &cmd).unwrap_err(), kind);
        assert_eq!(bytes(&doc), before, "apply_public({kind}) must not mutate");

        let ctx = processor::ProcessorContext::empty();
        assert_history_internal(
            &processor::apply_public_with_context(&mut doc, &cmd, &ctx).unwrap_err(),
            kind,
        );
        assert_eq!(
            bytes(&doc),
            before,
            "apply_public_with_context({kind}) must not mutate"
        );
    }
}

/// AC1 (grouped): a batch containing a restore rejects at the
/// offending child — admissible prefixes do not partially apply,
/// at any nesting depth.
#[test]
fn task507_public_batch_grouping_cannot_launder_a_restore() {
    init_registry();
    let mut doc = fixture_doc();
    let before = bytes(&doc);
    let grouped = Command::Batch {
        label: "launder".to_string(),
        commands: vec![
            Command::CreateEntity {
                id: StableId::new("ent_new"),
                name: "New".to_string(),
                components: vec![],
            },
            restore_variants()[1].0.clone(),
        ],
    };
    match processor::apply_public(&mut doc, &grouped) {
        Err(CommandError::BatchFailed { index, source }) => {
            assert_eq!(index, 1);
            assert_history_internal(&source, "RestoreComponent");
        }
        other => panic!("expected BatchFailed at 1, got {other:?}"),
    }
    assert_eq!(
        bytes(&doc),
        before,
        "grouped rejection must not partially apply"
    );
    assert!(processor::validate_public(&doc, &grouped).is_err());

    let nested = Command::Batch {
        label: "outer".to_string(),
        commands: vec![Command::Batch {
            label: "inner".to_string(),
            commands: vec![restore_variants()[2].0.clone()],
        }],
    };
    match processor::apply_public(&mut doc, &nested) {
        Err(CommandError::BatchFailed { index: 0, source }) => match *source {
            CommandError::BatchFailed {
                index: 0,
                source: inner,
            } => assert_history_internal(&inner, "RemoveComponentAt"),
            ref other => panic!("expected inner BatchFailed, got {other:?}"),
        },
        other => panic!("expected outer BatchFailed, got {other:?}"),
    }
    assert_eq!(bytes(&doc), before);
}

fn kernel_changeset(id: &str, ops: Vec<Command>) -> ChangeSet<Command> {
    let mut cs = ChangeSet::new(
        id.to_string(),
        ChangeOrigin::Human,
        Principal::User,
        "TASK-507 authority".to_string(),
    );
    for op in ops {
        cs.push_op(op);
    }
    cs
}

/// AC1 (kernel lane): forward entries — apply_atomic, partial_apply,
/// validate — reject restore ops typed before simulation/apply; the
/// document (and therefore any earlier admissible op in the same set)
/// is untouched.
#[test]
fn task507_kernel_forward_entries_reject_restores_without_mutating() {
    init_registry();
    use editor_bevy::transaction_bridge::scene_transaction_kernel;
    let kernel = scene_transaction_kernel();

    for (cmd, kind) in restore_variants() {
        let mut doc = fixture_doc();
        let before = bytes(&doc);
        let mut history = HistoryScope::new();
        let cs = kernel_changeset("k-restore", vec![cmd.clone()]);
        let err = kernel
            .apply_atomic(&cs, &mut doc, &mut history)
            .unwrap_err();
        assert!(
            matches!(err, KernelError::Preflight(ref m) if m.contains(kind)),
            "apply_atomic({kind}) must reject at preflight naming the kind, got {err:?}"
        );
        assert_eq!(bytes(&doc), before, "apply_atomic({kind}) must not mutate");

        let err = kernel
            .partial_apply(&cs, &[0], &mut doc, &mut history)
            .unwrap_err();
        assert!(
            matches!(err, KernelError::Preflight(ref m) if m.contains(kind)),
            "partial_apply({kind}) must reject typed, got {err:?}"
        );
        assert_eq!(bytes(&doc), before, "partial_apply({kind}) must not mutate");

        let report = kernel.validate(&cs, &doc);
        assert!(
            !report.is_ok(),
            "validate({kind}) must report the authority rejection"
        );
        assert!(
            report.errors[0].contains(kind),
            "validate({kind}) error names the kind: {:?}",
            report.errors
        );
    }

    // An admissible first op is not applied when a later op is a restore.
    let mut doc = fixture_doc();
    let before = bytes(&doc);
    let mut history = HistoryScope::new();
    let cs = kernel_changeset(
        "k-mixed",
        vec![
            Command::CreateEntity {
                id: StableId::new("ent_new"),
                name: "New".to_string(),
                components: vec![],
            },
            restore_variants()[0].0.clone(),
        ],
    );
    assert!(kernel.apply_atomic(&cs, &mut doc, &mut history).is_err());
    assert_eq!(
        bytes(&doc),
        before,
        "no op of a rejected forward set may land"
    );
}

/// AC2 (kernel rollback lane): when a later selected op fails, the
/// kernel rolls back by replaying the captured RestoreComponent
/// inverse through `apply` — the gate must not block the machinery
/// that generated the inverse. Exercised via `partial_apply`, whose
/// step 1 applies selected ops directly (no preflight simulation to
/// pre-empt the failure) and rolls back through the same `apply`
/// lane `apply_atomic` uses internally. Document returns byte-exactly.
#[test]
fn task507_kernel_rollback_still_replays_restore_inverse() {
    init_registry();
    use editor_bevy::transaction_bridge::scene_transaction_kernel;
    let kernel = scene_transaction_kernel();
    let mut doc = fixture_doc();
    let before = bytes(&doc);
    let mut history = HistoryScope::new();
    let cs = kernel_changeset(
        "k-rollback",
        vec![
            Command::RemoveComponent {
                entity_id: StableId::new("ent_root"),
                type_id: ComponentTypeId::new("editor.Sprite2D"),
            },
            Command::RenameEntity {
                entity_id: StableId::new("ent_ghost"),
                old_name: None,
                new_name: "Never".to_string(),
            },
        ],
    );
    let err = kernel
        .partial_apply(&cs, &[0, 1], &mut doc, &mut history)
        .unwrap_err();
    assert!(
        matches!(err, KernelError::ApplyFailed { index: 1, .. }),
        "expected ApplyFailed at the ghost rename, got {err:?}"
    );
    assert_eq!(
        bytes(&doc),
        before,
        "rollback must restore the removed component byte-exactly via the internal inverse"
    );
}

/// AC2 (internal lane intact): legitimate undo/redo through captured
/// inverses restores byte-exactly — including legacy duplicates,
/// which public adds still reject — and public forwards keep working
/// through the gated primitives.
#[test]
fn task507_internal_undo_redo_stays_byte_exact_and_public_singleton_holds() {
    init_registry();
    let mut doc = fixture_doc();
    let before = bytes(&doc);

    // Forward DeleteEntity via the PUBLIC primitive; undo via the
    // captured RestoreEntity through the INTERNAL primitive.
    let delete = Command::DeleteEntity {
        id: StableId::new("ent_legacy"),
    };
    let inverse = processor::apply_public(&mut doc, &delete).expect("public delete applies");
    assert!(matches!(inverse, Command::RestoreEntity { .. }));
    let after_delete = bytes(&doc);
    processor::apply(&mut doc, &inverse).expect("internal undo applies the captured restore");
    assert_eq!(
        bytes(&doc),
        before,
        "undo must restore the legacy entity byte-exactly"
    );
    processor::apply_public(&mut doc, &delete).expect("redo re-applies the public forward");
    assert_eq!(
        bytes(&doc),
        after_delete,
        "redo must reproduce the post-delete document"
    );
    processor::apply(&mut doc, &inverse).expect("second undo applies");
    assert_eq!(bytes(&doc), before);

    // Legacy duplicate reconciliation + exact undo (RestoreComponent
    // recreating a still-duplicated type — internal lane only).
    let remove = Command::RemoveComponent {
        entity_id: StableId::new("ent_legacy"),
        type_id: ComponentTypeId::new("editor.Sprite2D"),
    };
    let inverse = processor::apply_public(&mut doc, &remove).expect("public remove applies");
    assert!(matches!(inverse, Command::RestoreComponent { .. }));
    processor::apply(&mut doc, &inverse).expect("undo recreates the duplicate copy");
    assert_eq!(bytes(&doc), before, "undo of legacy removal is byte-exact");

    // The public singleton policy is NOT weakened by the internal lane.
    let dup_add = Command::AddComponent {
        entity_id: StableId::new("ent_root"),
        type_id: ComponentTypeId::new("editor.Sprite2D"),
        values: json!({"asset": "third.png"}),
    };
    assert!(matches!(
        processor::apply_public(&mut doc, &dup_add),
        Err(CommandError::DuplicateComponent { .. })
    ));
    assert_eq!(bytes(&doc), before);
}

/// AC3 (persisted-history compat): a restore memento persisted in a
/// history envelope still deserializes and replays through the
/// internal lane byte-exactly (operation-log undo after a reload
/// round-trip), while fresh public intake of the same bytes rejects.
#[test]
fn task507_persisted_history_replays_internally_but_not_publicly() {
    init_registry();
    let mut doc = fixture_doc();
    let before = bytes(&doc);

    let forward = Command::DeleteEntity {
        id: StableId::new("ent_root"),
    };
    let inverse = processor::apply(&mut doc, &forward).expect("forward applies");
    let after_delete = bytes(&doc);

    // Persist + reload the inverse envelope exactly as stored history would.
    let envelope = CommandEnvelope {
        command: inverse.clone(),
        metadata: CommandMetadata::now(Principal::User),
    };
    let wire = serde_json::to_string(&envelope).expect("serialize persisted inverse");
    let reloaded: CommandEnvelope =
        serde_json::from_str(&wire).expect("persisted inverse still parses");
    assert_eq!(reloaded.command, inverse);

    // Fresh public intake of those same bytes: rejected, no mutation.
    let mut victim = doc.clone();
    assert_history_internal(
        &processor::apply_public(&mut victim, &reloaded.command).unwrap_err(),
        "RestoreEntity",
    );
    assert_eq!(bytes(&victim), after_delete);

    // Operation-log lane: persist the LogEntry (the serializable
    // history unit), reload it, rebuild the log from the reloaded
    // entry, undo/redo byte-exactly via ProcessorApply.
    let entry = editor_bevy::operation_log::LogEntry::new(
        forward.clone(),
        inverse.clone(),
        CommandMetadata::now(Principal::User),
        None,
        None,
        None,
    );
    let log_wire = serde_json::to_string(&[entry]).expect("serialize log entries");
    assert!(
        log_wire.contains("\"type\":\"RestoreEntity\""),
        "persisted inverse carries the restore memento: {log_wire}"
    );
    let reloaded_entries: Vec<editor_bevy::operation_log::LogEntry> =
        serde_json::from_str(&log_wire).expect("log entries reload");
    assert_eq!(reloaded_entries.len(), 1);
    assert_eq!(reloaded_entries[0].inverse, inverse);
    let mut reloaded_log = OperationLog::new();
    reloaded_log.record(
        &CommandEnvelope {
            command: reloaded_entries[0].forward.clone(),
            metadata: reloaded_entries[0].metadata.clone(),
        },
        reloaded_entries[0].inverse.clone(),
    );
    let mut live = fixture_doc();
    processor::apply(&mut live, &forward).expect("live forward applies");
    assert_eq!(bytes(&live), after_delete);
    reloaded_log
        .undo(&mut live, &ProcessorApply)
        .expect("undo after reload applies the captured restore");
    assert_eq!(bytes(&live), before, "reloaded undo restores byte-exactly");
    reloaded_log
        .redo(&mut live, &ProcessorApply)
        .expect("redo after reload re-applies");
    assert_eq!(bytes(&live), after_delete);
}

/// AC3 (receipt summary coherence): summarize walks batches at any
/// depth and counts restore mementos by their document effect.
#[test]
fn task507_summarize_counts_nested_batches_and_restores() {
    let applier = editor_bevy::transaction_bridge::SceneCommandApplier::new();
    let doc = fixture_doc();
    let ops = vec![Command::Batch {
        label: "nested".to_string(),
        commands: vec![
            restore_variants()[1].0.clone(), // RestoreComponent -> added
            Command::Batch {
                label: "inner".to_string(),
                commands: vec![
                    restore_variants()[2].0.clone(), // RemoveComponentAt -> removed
                    Command::RenameEntity {
                        entity_id: StableId::new("ent_root"),
                        old_name: None,
                        new_name: "R".to_string(),
                    }, // modified
                ],
            },
        ],
    }];
    let (_effects, diff) = applier.summarize(&doc, &ops);
    assert_eq!(
        (diff.added, diff.removed, diff.modified),
        (1, 1, 1),
        "nested batch + restore effects must all be counted"
    );
}

/// Public forwards remain admitted end-to-end (processor + kernel):
/// the gate rejects only history-internal variants.
#[test]
fn task507_public_forwards_still_apply() {
    init_registry();
    use editor_bevy::transaction_bridge::scene_transaction_kernel;
    let kernel = scene_transaction_kernel();
    let mut doc = fixture_doc();
    let mut history = HistoryScope::new();
    let cs = kernel_changeset(
        "k-public",
        vec![Command::CreateEntity {
            id: StableId::new("ent_new"),
            name: "New".to_string(),
            components: vec![sprite("n.png")],
        }],
    );
    let receipt = kernel
        .apply_atomic(&cs, &mut doc, &mut history)
        .expect("public forward applies");
    assert!(matches!(receipt.inverses[0], Command::DeleteEntity { .. }));
    assert!(doc.entities.iter().any(|e| e.id.as_str() == "ent_new"));
}
