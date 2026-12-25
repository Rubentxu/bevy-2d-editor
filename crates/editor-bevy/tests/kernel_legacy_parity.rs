//! TASK-20 — kernel vs legacy parity corpus (AC1/AC2).
//!
//! ## Reachability verdict (characterized first, TASK-20 §1)
//! The dual-dispatch toggle is DEAD CODE today:
//! - `DISPATCH_VIA_KERNEL` / `is_dispatch_via_kernel()` have ZERO readers in
//!   the tree (grep: only the definition + one comment in `lib.rs`).
//! - `set_dispatch_mode_wasm` has ZERO callers (no frontend/TS/wasm calls).
//! - All three seams route unconditionally through their kernel since
//!   v0.91 PR5 (`dispatch_command`, `dispatch_asset_command`,
//!   `dispatch_logic_command`); the `dispatch_*_legacy` fns were deleted.
//! - The `dispatch-via-kernel` Cargo feature only seeded the dead static's
//!   initial value, so feature on/off never changed behavior.
//! AC3 therefore removes the toggle (static, getter, wasm setter, feature);
//! see `tools/archcheck-globals/globals-inventory.yaml` (retired, TASK-20).
//! What remains "legacy" and reachable is the primitive both routes share:
//! `processor::apply` (the kernel's `SceneCommandApplier` delegates to it)
//! and `scene_session::apply_command` (still used by
//! `apply_envelope_internal`). This corpus pins kernel == legacy-primitive
//! semantics so the removal cannot drift silently.
//!
//! ## Classification vocabulary (AC2, pinned in test names)
//! - `equivalent_*`: snapshot + inverse + log state byte-equal.
//! - `divergent_declared_*`: pinned difference with authority (ADR-0032 /
//!   ADR-0059 / TASK-4). `partial_apply` MUST stay here: TASK-4 adopted
//!   explicit-partial semantics for the WASM approval path and documented
//!   kernel `partial_apply` as divergent-but-unused; ADR-0032 permits
//!   declaring partial-failure divergence where no prepare/commit exists.
//! - No `BUG` was found: every difference below is either equivalent or
//!   declared. Falsation (TASK-20): a kernel-side-only mutation (double
//!   apply in `SceneCommandApplier`) makes `equivalent_rename_entity` and
//!   `equivalent_undo_redo_after_batch` FAIL; reverted after verification.
//!   Note the corpus cannot see drift inside the shared primitive itself
//!   (both routes delegate to `processor::apply` by design — that
//!   delegation is the equivalence mechanism, covered by the processor's
//!   own suites).

#[path = "support/mod.rs"]
mod support;

use std::sync::{Arc, Mutex};

use editor_bevy::asset_command::{AssetCommand, AssetOperationLog, apply as asset_apply};
use editor_bevy::asset_state::with_asset_doc;
use editor_bevy::document::{ComponentInstance, Entity, LocalId, SceneDocument, StableId};
use editor_bevy::operation_log::{OperationLog, ProcessorApply};
use editor_bevy::processor;
use editor_bevy::scene_asset::{SceneAssetDocument, SceneAssetEntity, SceneAssetRole};
use editor_bevy::scene_session::{
    apply_command, replace_active_doc, snapshot_active_doc, with_log,
};
use editor_bevy::transaction_bridge::scene_transaction_kernel;
use editor_model::EditorSessionPort;
use editor_model::command::{Command, CommandEnvelope, CommandError, CommandMetadata};
use editor_model::ids::SceneAssetLocalId as AssetLocalId;
use editor_model::session::HistoryScope;
use editor_model::transaction::{ChangeOrigin, ChangeSet, KernelError};

// ─────────────────────────────────────────────────────────────────────────────
// Helpers (mirrors dispatch_kernel_regression.rs idiom)
// ─────────────────────────────────────────────────────────────────────────────

fn empty_doc() -> SceneDocument {
    SceneDocument {
        version: "0.1".to_string(),
        scene_id: "test-scene".to_string(),
        name: "Test Scene".to_string(),
        entities: Vec::new(),
        instances: Default::default(),
        extension_data: Default::default(),
    }
}

/// Parent `ent-1` (Transform2D at 10,10) + child `ent-2` parented under it.
fn doc_with_entities() -> SceneDocument {
    let mut doc = empty_doc();
    doc.entities.push(Entity {
        id: StableId::new("ent-1"),
        local_id: LocalId::new("ent-1"),
        name: "Parent".to_string(),
        parent: None,
        components: vec![ComponentInstance {
            type_id: editor_bevy::schema::ComponentTypeId::new("editor.Transform2D"),
            values: serde_json::json!({ "translation": { "x": 10.0, "y": 10.0 } }),
        }],
        extension_data: Default::default(),
    });
    doc.entities.push(Entity {
        id: StableId::new("ent-2"),
        local_id: LocalId::new("ent-2"),
        name: "Child".to_string(),
        parent: Some(StableId::new("ent-1")),
        components: vec![],
        extension_data: Default::default(),
    });
    doc
}

fn cs_with(ops: Vec<Command>) -> ChangeSet<Command> {
    let mut cs = ChangeSet::new(
        "cs-parity".into(),
        ChangeOrigin::Human,
        editor_model::Principal::User,
        "parity corpus".to_string(),
    );
    cs.add_resource(editor_model::ResourceKind::Scene, "scenes/test.json");
    for op in ops {
        cs.push_op(op);
    }
    cs
}

/// Kernel route: exactly what `dispatch_command_via_kernel` does per op —
/// `scene_transaction_kernel().apply_atomic(..)`, inverses reversed by kernel.
fn kernel_apply(
    doc: &mut SceneDocument,
    ops: Vec<Command>,
) -> Result<Vec<Command>, KernelError<CommandError>> {
    let cs = cs_with(ops);
    let kernel = scene_transaction_kernel();
    let mut history = HistoryScope::new();
    kernel
        .apply_atomic(&cs, doc, &mut history)
        .map(|r| r.inverses)
}

fn json<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).expect("serialize")
}

/// Run one command through both routes on identical docs; assert EQUIVALENT
/// snapshot + inverse. Returns (legacy_inverse, kernel_inverses).
fn assert_equivalent_single(cmd: Command) -> (Command, Vec<Command>) {
    let mut legacy_doc = doc_with_entities();
    let legacy_inverse = processor::apply(&mut legacy_doc, &cmd).expect("legacy apply");

    let mut kernel_doc = doc_with_entities();
    let kernel_inverses = kernel_apply(&mut kernel_doc, vec![cmd]).expect("kernel apply");

    assert_eq!(
        kernel_inverses.len(),
        1,
        "single op must yield exactly one inverse"
    );
    assert_eq!(
        json(&kernel_doc),
        json(&legacy_doc),
        "snapshots must be byte-equal: EQUIVALENT"
    );
    assert_eq!(
        json(&kernel_inverses[0]),
        json(&legacy_inverse),
        "inverses must be byte-equal: EQUIVALENT"
    );
    (legacy_inverse, kernel_inverses)
}

fn rename(id: &str, new_name: &str) -> Command {
    Command::RenameEntity {
        entity_id: StableId::new(id),
        old_name: None,
        new_name: new_name.to_string(),
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// AC1 corpus — EQUIVALENT single commands (snapshot + inverse byte-equal)
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn equivalent_create_entity() {
    assert_equivalent_single(Command::CreateEntity {
        id: StableId::new("ent-3"),
        name: "New".to_string(),
        components: vec![],
    });
}

#[test]
fn equivalent_rename_entity() {
    assert_equivalent_single(rename("ent-1", "Renamed"));
}

#[test]
fn equivalent_reparent_entity() {
    assert_equivalent_single(Command::ReparentEntity {
        entity_id: StableId::new("ent-2"),
        old_parent: None,
        new_parent: None,
    });
}

#[test]
fn equivalent_batch_success() {
    let batch = Command::Batch {
        label: "move+rename".to_string(),
        commands: vec![
            rename("ent-1", "Batched"),
            Command::SetComponentField {
                entity_id: StableId::new("ent-1"),
                type_id: editor_bevy::schema::ComponentTypeId::new("editor.Transform2D"),
                field_path: "translation.x".to_string(),
                value: serde_json::json!(99.0),
            },
        ],
    };
    assert_equivalent_single(batch);
}

// ─────────────────────────────────────────────────────────────────────────────
// AC1 invalid command — EQUIVALENT state, DIVERGENT-DECLARED error surface
// ─────────────────────────────────────────────────────────────────────────────

/// Invalid command (missing entity): BOTH routes fail without ANY mutation
/// (snapshot byte-equal to pre-state). Error KIND differs by design:
/// legacy surfaces `CommandError::EntityNotFound`; the kernel wraps it as
/// `KernelError::Preflight("op 0: …")`, which the wasm seam re-wraps as
/// `DispatchError::KernelError(String)` (v0.91 PR5, ADR-0059 single path).
/// Classification: state EQUIVALENT, error presentation DIVERGENT-DECLARED.
#[test]
fn equivalent_state_but_divergent_declared_error_kind_on_invalid_command() {
    let cmd = Command::SetComponentField {
        entity_id: StableId::new("missing"),
        type_id: editor_bevy::schema::ComponentTypeId::new("editor.Transform2D"),
        field_path: "translation.x".to_string(),
        value: serde_json::json!(1.0),
    };
    let before = json(&doc_with_entities());

    let mut legacy_doc = doc_with_entities();
    let legacy_err = processor::apply(&mut legacy_doc, &cmd).expect_err("legacy must reject");
    assert!(matches!(legacy_err, CommandError::EntityNotFound(ref id) if id.as_str() == "missing"));
    assert_eq!(json(&legacy_doc), before, "legacy invalid must not mutate");

    let mut kernel_doc = doc_with_entities();
    let kernel_err = kernel_apply(&mut kernel_doc, vec![cmd]).expect_err("kernel must reject");
    match &kernel_err {
        KernelError::Preflight(msg) => {
            assert!(
                msg.contains("op 0"),
                "preflight must name the op index: {msg}"
            );
            assert!(
                msg.contains("missing"),
                "cause must be preserved textually: {msg}"
            );
        }
        other => panic!("expected KernelError::Preflight, got {other:?}"),
    }
    assert_eq!(
        json(&kernel_doc),
        before,
        "kernel invalid must not mutate (no partial apply)"
    );
}

/// Batch whose 2nd op is invalid: legacy restores the pre-batch snapshot
/// (`BatchFailed{index:1}`); kernel preflight rejects before mutating
/// (`Preflight("op 0: batch failed at command 1: …")`). State EQUIVALENT
/// (fully unchanged on both routes); error surface DIVERGENT-DECLARED.
#[test]
fn equivalent_batch_failure_rolls_back_but_divergent_declared_error_kind() {
    let batch = Command::Batch {
        label: "doomed".to_string(),
        commands: vec![rename("ent-1", "Batched"), rename("missing", "Nope")],
    };
    let before = json(&doc_with_entities());

    let mut legacy_doc = doc_with_entities();
    let legacy_err = processor::apply(&mut legacy_doc, &batch).expect_err("legacy batch must fail");
    assert!(
        matches!(legacy_err, CommandError::BatchFailed { index: 1, .. }),
        "got {legacy_err:?}"
    );
    assert_eq!(
        json(&legacy_doc),
        before,
        "legacy batch failure must roll back op 1"
    );

    let mut kernel_doc = doc_with_entities();
    let kernel_err =
        kernel_apply(&mut kernel_doc, vec![batch]).expect_err("kernel batch must fail");
    match &kernel_err {
        KernelError::Preflight(msg) => {
            assert!(
                msg.contains("Batch failed at command 1"),
                "kernel must preserve batch cause text: {msg}"
            );
            assert!(
                msg.contains("missing"),
                "kernel must preserve cause text: {msg}"
            );
        }
        other => panic!("expected KernelError::Preflight, got {other:?}"),
    }
    assert_eq!(
        json(&kernel_doc),
        before,
        "kernel batch failure must leave doc untouched"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// AC1 undo/redo after batch — EQUIVALENT log behavior on both routes
// ─────────────────────────────────────────────────────────────────────────────

/// Batch applied via kernel (recorded with provenance, mirroring
/// `dispatch_command_via_kernel`) and via legacy (plain `record`): undo must
/// restore the exact pre-batch snapshot and redo the exact post-batch
/// snapshot on BOTH routes; log size/cursor/can_undo/can_redo must match.
#[test]
fn equivalent_undo_redo_after_batch() {
    let batch = Command::Batch {
        label: "undoable".to_string(),
        commands: vec![
            rename("ent-1", "Once"),
            Command::CreateEntity {
                id: StableId::new("ent-3"),
                name: "Third".to_string(),
                components: vec![],
            },
        ],
    };
    let envelope = CommandEnvelope {
        command: batch.clone(),
        metadata: CommandMetadata::now(editor_model::Principal::User),
    };
    let pre = json(&doc_with_entities());

    // Kernel route.
    let mut kdoc = doc_with_entities();
    let kinv = kernel_apply(&mut kdoc, vec![batch.clone()]).expect("kernel batch")[0].clone();
    let post_kernel = json(&kdoc);
    let mut klog = OperationLog::new();
    klog.record_with_provenance(
        &envelope,
        kinv,
        editor_model::transaction::ChangeOrigin::Human,
        editor_model::Principal::User,
        Some("cs-parity".to_string()),
    );
    assert_eq!(klog.get_log_size(), 1);
    assert!(klog.can_undo() && !klog.can_redo());
    let undone = klog.undo(&mut kdoc, &ProcessorApply).expect("kernel undo");
    assert_eq!(
        json(&undone),
        pre,
        "kernel undo-after-batch must restore pre-batch snapshot"
    );
    assert!(!klog.can_undo() && klog.can_redo());
    let redone = klog.redo(&mut kdoc, &ProcessorApply).expect("kernel redo");
    assert_eq!(
        json(&redone),
        post_kernel,
        "kernel redo-after-batch must restore post-batch snapshot"
    );

    // Legacy route.
    let mut ldoc = doc_with_entities();
    let linv = processor::apply(&mut ldoc, &batch).expect("legacy batch");
    let post_legacy = json(&ldoc);
    let mut llog = OperationLog::new();
    llog.record(&envelope, linv);
    assert_eq!(llog.get_log_size(), klog.get_log_size());
    assert_eq!(llog.get_cursor(), klog.get_cursor());
    let lundone = llog.undo(&mut ldoc, &ProcessorApply).expect("legacy undo");
    assert_eq!(
        json(&lundone),
        pre,
        "legacy undo-after-batch must restore pre-batch snapshot"
    );
    let lredone = llog.redo(&mut ldoc, &ProcessorApply).expect("legacy redo");
    assert_eq!(json(&lredone), post_legacy);

    assert_eq!(
        post_kernel, post_legacy,
        "post-batch snapshots must be byte-equal: EQUIVALENT"
    );
    assert_eq!(
        json(&lredone),
        json(&redone),
        "redo snapshots must be byte-equal: EQUIVALENT"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// AC2 DIVERGENT-DECLARED — kernel partial_apply has no legacy equivalent
// ─────────────────────────────────────────────────────────────────────────────

/// DIVERGENT-DECLARED (TASK-4; ADR-0032 partial-failure declaration):
/// `partial_apply` applies ONLY the selected slice atomically and drops
/// revalidation-failed remainder ops into `excluded`. The legacy route has
/// no such primitive — `Batch` is all-or-nothing — and the WASM approval
/// path deliberately does NOT use `partial_apply` (TASK-4 notes). This test
/// pins both semantics so neither can drift silently:
/// - `apply_atomic` on the same set: total rejection, doc untouched.
/// - `partial_apply([0,1])`: ops 0/1 applied, op 2 excluded (not pending).
#[test]
fn divergent_declared_partial_apply_vs_atomic_and_legacy_batch() {
    let ops = vec![
        rename("ent-1", "X"),
        rename("ent-2", "Y"),
        rename("missing", "Z"),
    ];
    let cs = cs_with(ops.clone());
    let kernel = scene_transaction_kernel();

    // Atomic kernel semantics == legacy Batch semantics: all-or-nothing.
    let mut atomic_doc = doc_with_entities();
    let before = json(&atomic_doc);
    let mut history = HistoryScope::new();
    assert!(
        kernel
            .apply_atomic(&cs, &mut atomic_doc, &mut history)
            .is_err(),
        "atomic must reject"
    );
    assert_eq!(
        json(&atomic_doc),
        before,
        "atomic rejection must not mutate"
    );

    // Partial kernel semantics (declared divergence): selected slice applies.
    let mut partial_doc = doc_with_entities();
    let mut history = HistoryScope::new();
    let receipt = kernel
        .partial_apply(&cs, &[0, 1], &mut partial_doc, &mut history)
        .expect("partial_apply of valid slice must succeed");
    assert_eq!(receipt.applied_receipt.inverses.len(), 2);
    assert_eq!(
        receipt.excluded.len(),
        1,
        "invalid remainder op must be excluded, not pending"
    );
    assert_eq!(receipt.excluded[0].original_index, 2);
    assert!(
        receipt.remaining_change_set.ops.is_empty(),
        "excluded op must not stay pending"
    );
    let names: Vec<&str> = partial_doc
        .entities
        .iter()
        .map(|e| e.name.as_str())
        .collect();
    assert_eq!(names, vec!["X", "Y"], "partial slice must be applied");

    // Legacy primitive has no partial mode: same ops as Batch reject wholly.
    let mut legacy_doc = doc_with_entities();
    let batch = Command::Batch {
        label: "legacy".to_string(),
        commands: ops,
    };
    assert!(
        processor::apply(&mut legacy_doc, &batch).is_err(),
        "legacy Batch must reject wholly"
    );
    assert_eq!(
        json(&legacy_doc),
        before,
        "legacy Batch rejection must not mutate"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// Session-level: legacy apply_command vs kernel log provenance (AC2)
// ─────────────────────────────────────────────────────────────────────────────

fn fresh_session() {
    let session: Arc<Mutex<dyn EditorSessionPort>> =
        Arc::new(Mutex::new(support::FakeSessionWithDefaults::default()));
    editor_model::ports::install_composition_root(editor_model::ports::CompositionRoot::new().with_editor_session(session));
}

/// Legacy session route (`scene_session::apply_command`, still used by
/// `apply_envelope_internal`) vs kernel route recorded the way
/// `dispatch_command_via_kernel` records it: forward/inverse/metadata are
/// EQUIVALENT; the kernel entry additionally carries provenance
/// (`origin`/`actor` explicit + `change_id`) — DIVERGENT-DECLARED
/// enrichment per ADR-0040, pinned here so it cannot drift silently.
#[test]
fn equivalent_log_entry_but_divergent_declared_provenance_change_id() {
    fresh_session();
    let envelope = CommandEnvelope {
        command: rename("ent-1", "SessionRenamed"),
        metadata: CommandMetadata::now(editor_model::Principal::User),
    };

    // Legacy route through the real session seam.
    replace_active_doc(doc_with_entities()).expect("session installed");
    let legacy_result = apply_command(&envelope).expect("legacy session apply");
    let legacy_entry = with_log(|log| log.get_log().iter().cloned().collect::<Vec<_>>())
        .expect("log present")[0]
        .clone();
    assert_eq!(
        legacy_entry.change_id, None,
        "legacy record must not carry a change_id"
    );
    assert_eq!(legacy_entry.origin, Some(editor_model::transaction::ChangeOrigin::Human));

    // Kernel route mirrored on a side doc/log (dispatch_command_via_kernel body).
    let mut kdoc = doc_with_entities();
    let kinv =
        kernel_apply(&mut kdoc, vec![envelope.command.clone()]).expect("kernel apply")[0].clone();
    let mut klog = OperationLog::new();
    klog.record_with_provenance(
        &envelope,
        kinv,
        editor_model::transaction::ChangeOrigin::Human,
        editor_model::Principal::User,
        Some("cmd-parity".to_string()),
    );
    let kernel_entry = klog.get_log()[0].clone();

    assert_eq!(
        json(&kernel_entry.forward),
        json(&legacy_entry.forward),
        "forward EQUIVALENT"
    );
    assert_eq!(
        json(&kernel_entry.inverse),
        json(&legacy_entry.inverse),
        "inverse EQUIVALENT"
    );
    assert_eq!(
        json(&kernel_entry.metadata),
        json(&legacy_entry.metadata),
        "metadata EQUIVALENT"
    );
    assert_eq!(
        kernel_entry.origin, legacy_entry.origin,
        "origin EQUIVALENT for user authorship"
    );
    assert_eq!(
        kernel_entry.change_id.as_deref(),
        Some("cmd-parity"),
        "kernel adds change_id: DIVERGENT-DECLARED (ADR-0040)"
    );
    assert_eq!(
        json(&kdoc),
        json(&legacy_result.snapshot),
        "snapshots EQUIVALENT"
    );

    // Session snapshot after legacy route reflects the rename (no orphan doc).
    let snap = snapshot_active_doc().expect("doc loaded");
    assert_eq!(snap.entities[0].name, "SessionRenamed");
}

// ─────────────────────────────────────────────────────────────────────────────
// Asset seam: valid equivalence + invalid focus/dirty preservation (TASK-3/13)
// ─────────────────────────────────────────────────────────────────────────────

fn asset_doc_with_entity() -> SceneAssetDocument {
    let mut doc = SceneAssetDocument {
        layers: vec![],
        asset_id: "asset-a".to_string(),
        logical_path: "a.asset.json".to_string(),
        role: SceneAssetRole::Actor,
        version: 1,
        entities: vec![],
        relationships: vec![],
        exposed_properties: vec![],
        metadata: Default::default(),
        extension_data: Default::default(),
    };
    doc.entities.push(SceneAssetEntity {
        local_id: AssetLocalId::new("e1"),
        local_path: "./e1".to_string(),
        name: "Hero".to_string(),
        components: vec![],
        extension_data: Default::default(),
    });
    doc
}

fn focus_asset(doc: SceneAssetDocument) {
    let _ = editor_bevy::ports_bridge::with_asset_mut(|s| {
        s.focus_asset(editor_model::AssetFocus::Focused {
            doc,
            log: AssetOperationLog::new(),
        });
    });
}

/// Valid asset rename: kernel seam inverse JSON == legacy `asset_apply`
/// inverse, and resulting docs byte-equal. EQUIVALENT.
#[test]
fn equivalent_asset_rename_kernel_seam_vs_legacy() {
    fresh_session();
    focus_asset(asset_doc_with_entity());
    let cmd = AssetCommand::RenameEntity {
        local_id: "e1".to_string(),
        old_name: None,
        new_name: "Hero2".to_string(),
    };

    let kernel_inverse_json =
        editor_bevy::dispatch_asset_command_via_kernel(cmd.clone()).expect("kernel seam rename");

    let mut legacy_doc = asset_doc_with_entity();
    let legacy_inverse = asset_apply(&mut legacy_doc, &cmd).expect("legacy rename");
    assert_eq!(
        kernel_inverse_json,
        json(&legacy_inverse),
        "asset inverses EQUIVALENT"
    );

    let seam_doc = with_asset_doc(|d| d.map(|doc| json(doc))).expect("asset focused");
    assert_eq!(seam_doc, json(&legacy_doc), "asset snapshots EQUIVALENT");
}

/// Invalid asset command through the kernel seam (TASK-3/13 guard): the
/// error must NOT drop the session focus, mutate the doc, or grow/dirty the
/// log. Legacy direct apply rejects with `EntityNotFound`; the seam wraps
/// it as "kernel apply failed: …" — DIVERGENT-DECLARED error presentation,
/// EQUIVALENT state/focus preservation. This fails if the seam ever
/// returns early from inside the take/write-back (the pre-TASK-13 bug).
#[test]
fn equivalent_invalid_asset_seam_preserves_focus_state_and_log_divergent_declared_error_prefix() {
    use editor_bevy::asset_command::AssetCommandError;
    use editor_bevy::asset_state::with_asset_log;

    fresh_session();
    focus_asset(asset_doc_with_entity());
    let bad = AssetCommand::RenameEntity {
        local_id: "missing".to_string(),
        old_name: None,
        new_name: "X".to_string(),
    };

    let err =
        editor_bevy::dispatch_asset_command_via_kernel(bad.clone()).expect_err("seam must reject");
    assert!(
        err.contains("kernel apply failed"),
        "seam error prefix pinned: {err}"
    );
    assert!(err.contains("missing"), "cause preserved textually: {err}");

    // Focus + doc + log fully preserved (dirty/log unchanged).
    let names = with_asset_doc(|d| {
        d.map(|doc| {
            doc.entities
                .iter()
                .map(|e| e.name.clone())
                .collect::<Vec<_>>()
        })
    })
    .expect("focus must survive a rejected command");
    assert_eq!(names, vec!["Hero".to_string()]);
    let log_ok = with_asset_log(|log| (log.get_log_size(), log.can_undo(), log.is_dirty()));
    assert_eq!(
        log_ok,
        (0, false, false),
        "rejected command must not record or dirty the log"
    );

    // Legacy primitive rejects the same command with its typed error.
    let mut legacy_doc = asset_doc_with_entity();
    let legacy_err = asset_apply(&mut legacy_doc, &bad).expect_err("legacy must reject");
    assert!(matches!(legacy_err, AssetCommandError::EntityNotFound(ref id) if id == "missing"));
    assert_eq!(
        json(&legacy_doc),
        json(&asset_doc_with_entity()),
        "legacy invalid must not mutate"
    );
}
