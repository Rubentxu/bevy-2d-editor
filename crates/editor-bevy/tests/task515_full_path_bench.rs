//! TASK-515 (R12-L): measurement of the COMPLETE multi-edit path,
//! including history.
//!
//! TASK-497 measured only the processor lane (`validate` / `apply`)
//! and refactored the Batch apply accordingly. The production path
//! is longer, and this bench times every phase separately on the
//! same fixture shape (10_000 entities; 1 / 100 / 1000 destinations
//! spread over the whole scene, last position of each equal block,
//! so linear scans are representative, not best-case):
//!
//!   dispatch (kernel `apply_atomic`, one-op ChangeSet)
//!     = clone-to-simulated doc
//!     + per op: `preflight` (`validate_public`) + sim `apply`
//!     + real `apply`
//!   dispatch preview separate (`kernel::validate`)
//!     = per op: authority gate + `preflight` only (no clone/apply)
//!   processor `apply(Multi)`  = validate(HashMap) + apply(HashMap)
//!   processor `apply(Batch)`  = snapshot clone + per child
//!                               (validate + apply, sequential)
//!   undo of a multi-edit      = `apply` of the inverse Batch of
//!                               per-destination `SetComponentField`
//!                               (snapshot clone + per child linear scans)
//!   redo of a Multi           = re-`apply` of the forward Multi
//!   redo of a Batch           = re-`apply` of the forward Batch
//!   undo of a remove-batch    = `apply` of the inverse Batch of
//!                               TASK-491 `RestoreComponent` mementos,
//!                               exact values at captured indices
//!
//! Method (release, reproducible):
//!   CARGO_TARGET_DIR=$PWD/target bld rust cargo test --release \
//!     -p editor-bevy --test task515_full_path_bench -- \
//!     --ignored --nocapture bench_full_path
//! Reports median + p95 over rounds (p95 of few rounds is the
//! near-max sample, labelled by the rounds themselves). Setup
//! (fixture doc, already-applied state, ChangeSet) is built
//! outside each timed region; the kernel's internal simulation
//! clone stays inside `dispatch_*`, because that is the cost a
//! user dispatch actually pays. One-off correctness checks (apply
//! writes, undo restores every destination, redo rewrites,
//! restore brings the component back) run before timing.
//! Deliberately `#[ignore]`d like the TASK-497 bench: measurement
//! evidence, not a CI gate.
//!
//! Decision rule (same discipline as TASK-497): refactor only a
//! phase whose median at 10k/1000 is material (dominates the
//! full path or grows super-linearly in destinations). Phases
//! outside `processor.rs` (kernel simulation structure) are
//! reported as residuals, not refactored here.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use editor_bevy::document::{ComponentInstance, Entity, LocalId, SceneDocument, StableId};
use editor_bevy::operation_log::{OperationLog, ProcessorApply};
use editor_bevy::processor::{apply, validate};
use editor_bevy::schema::ComponentTypeId;
use editor_bevy::transaction_bridge::scene_transaction_kernel;
use editor_model::command::{Command, CommandEnvelope, CommandMetadata};
use editor_model::session::HistoryScope;
use editor_model::transaction::{ChangeOrigin, ChangeSet};
use editor_model::Principal;
use serde_json::json;

const TYPE_ID: &str = "editor.Transform2D";
const FIELD: &str = "translation.x";
const NEW_X: f64 = 999.0;

/// Same fixture shape as TASK-497: entity `i` at translation.x = i.
fn doc_with(n: usize) -> SceneDocument {
    let entities = (0..n)
        .map(|i| Entity {
            id: StableId::new(format!("ent-{i}")),
            local_id: LocalId::new(format!("ent-{i}")),
            name: format!("E{i}"),
            parent: None,
            components: vec![ComponentInstance {
                type_id: ComponentTypeId::new(TYPE_ID),
                values: json!({"translation": {"x": i as f64, "y": 0.0}, "rotation": 0.0}),
            }],
            extension_data: BTreeMap::new(),
        })
        .collect();
    SceneDocument {
        version: "0.1".to_string(),
        scene_id: "task515_bench".to_string(),
        name: "TASK-515 bench".to_string(),
        entities,
        instances: BTreeMap::new(),
        extension_data: BTreeMap::new(),
    }
}

/// Indices of K destinations: last position of each equal block.
fn dest_indices(n: usize, k: usize) -> Vec<usize> {
    let step = n / k;
    (0..k).map(|i| (i + 1) * step - 1).collect()
}

fn set_cmd(idx: usize) -> Command {
    Command::SetComponentField {
        entity_id: StableId::new(format!("ent-{idx}")),
        type_id: ComponentTypeId::new(TYPE_ID),
        field_path: FIELD.to_string(),
        value: json!(NEW_X),
    }
}

fn batch_cmd(n: usize, k: usize) -> Command {
    Command::Batch {
        label: "bench".to_string(),
        commands: dest_indices(n, k).into_iter().map(set_cmd).collect(),
    }
}

fn multi_cmd(n: usize, k: usize) -> Command {
    Command::SetComponentFieldOnMultiple {
        entity_ids: dest_indices(n, k)
            .into_iter()
            .map(|idx| StableId::new(format!("ent-{idx}")))
            .collect(),
        type_id: ComponentTypeId::new(TYPE_ID),
        field_path: FIELD.to_string(),
        value: json!(NEW_X),
    }
}

/// TASK-491 restore lane: a batch removing the Transform2D from
/// every destination; its inverse is a Batch of exact
/// `RestoreComponent` mementos.
fn remove_comp_batch_cmd(n: usize, k: usize) -> Command {
    Command::Batch {
        label: "bench-remove".to_string(),
        commands: dest_indices(n, k)
            .into_iter()
            .map(|idx| Command::RemoveComponent {
                entity_id: StableId::new(format!("ent-{idx}")),
                type_id: ComponentTypeId::new(TYPE_ID),
            })
            .collect(),
    }
}

fn x_of(doc: &SceneDocument, idx: usize) -> serde_json::Value {
    doc.entities[idx].components[0].values["translation"]["x"].clone()
}

fn stats(rounds: &mut [Duration]) -> (Duration, Duration) {
    rounds.sort();
    let median = rounds[rounds.len() / 2];
    let p95 = rounds[((rounds.len() as f64 * 0.95).ceil() as usize).max(1) - 1];
    (median, p95)
}

fn report(op: &str, n: usize, k: usize, rounds: &mut [Duration]) {
    let (median, p95) = stats(rounds);
    let all = rounds
        .iter()
        .map(|d| format!("{:.3}", d.as_secs_f64() * 1e3))
        .collect::<Vec<_>>()
        .join(",");
    println!(
        "TASK-515 bench scene={n} dest={k} op={op} median_ms={:.3} p95_ms={:.3} rounds_ms=[{all}]",
        median.as_secs_f64() * 1e3,
        p95.as_secs_f64() * 1e3,
    );
}

/// Timed standalone `validate` over the shared base doc.
fn bench_validate(op: &str, n: usize, k: usize, cmd: &Command, rounds_n: usize) {
    let doc = doc_with(n);
    validate(&doc, cmd).expect("bench command must validate");
    let mut rounds = Vec::with_capacity(rounds_n);
    for _ in 0..rounds_n {
        let t0 = Instant::now();
        std::hint::black_box(validate(&doc, cmd).expect("validate"));
        rounds.push(t0.elapsed());
    }
    report(op, n, k, &mut rounds);
}

fn one_op_changeset(cmd: &Command) -> ChangeSet<Command> {
    let mut cs = ChangeSet::new(
        "task515-bench".to_string(),
        ChangeOrigin::Human,
        Principal::User,
        "task515 bench".to_string(),
    );
    cs.push_op(cmd.clone());
    cs
}

/// Kernel preview separate from apply (`TransactionKernel::validate`:
/// authority gate + preflight per op, no simulation clone, no apply).
fn bench_kernel_validate(op: &str, n: usize, k: usize, cmd: &Command, rounds_n: usize) {
    let doc = doc_with(n);
    let kernel = scene_transaction_kernel();
    let cs = one_op_changeset(cmd);
    let first = kernel.validate(&cs, &doc);
    assert!(
        first.errors.is_empty(),
        "{op}: bench command must validate, got {:?}",
        first.errors
    );
    let mut rounds = Vec::with_capacity(rounds_n);
    for _ in 0..rounds_n {
        let t0 = Instant::now();
        std::hint::black_box(kernel.validate(&cs, &doc));
        rounds.push(t0.elapsed());
    }
    report(op, n, k, &mut rounds);
}

/// Timed full processor `apply` (validate + apply + inverse capture)
/// from a fresh doc per round.
fn bench_apply(op: &str, n: usize, k: usize, cmd: &Command, rounds_n: usize) {
    let base = doc_with(n);
    let mut rounds = Vec::with_capacity(rounds_n);
    for _ in 0..rounds_n {
        let mut doc = base.clone();
        let t0 = Instant::now();
        std::hint::black_box(apply(&mut doc, cmd).expect("apply"));
        rounds.push(t0.elapsed());
    }
    report(op, n, k, &mut rounds);
}

/// Timed kernel dispatch (`apply_atomic`, one-op ChangeSet): the
/// production round-trip minus session/custody/JSON framing —
/// simulation clone + preflight + sim apply + real apply inside.
fn bench_dispatch(op: &str, n: usize, k: usize, cmd: &Command, rounds_n: usize) {
    let base = doc_with(n);
    let kernel = scene_transaction_kernel();
    let cs = one_op_changeset(cmd);
    {
        let mut doc = base.clone();
        let mut history = HistoryScope::new();
        let receipt = kernel
            .apply_atomic(&cs, &mut doc, &mut history)
            .expect("bench dispatch");
        assert_eq!(receipt.inverses.len(), 1, "{op}: one inverse expected");
    }
    let mut rounds = Vec::with_capacity(rounds_n);
    for _ in 0..rounds_n {
        let mut doc = base.clone();
        let mut history = HistoryScope::new();
        let t0 = Instant::now();
        std::hint::black_box(
            kernel
                .apply_atomic(&cs, &mut doc, &mut history)
                .expect("dispatch"),
        );
        rounds.push(t0.elapsed());
    }
    report(op, n, k, &mut rounds);
}

fn bench_clone(n: usize, rounds_n: usize) {
    let doc = doc_with(n);
    let mut rounds = Vec::with_capacity(rounds_n);
    for _ in 0..rounds_n {
        let t0 = Instant::now();
        std::hint::black_box(doc.clone());
        rounds.push(t0.elapsed());
    }
    report("clone_doc", n, 0, &mut rounds);
}

/// Already-applied state plus a one-entry history log, built
/// outside every timed region (the state a real Ctrl+Z press
/// starts from).
fn applied_state(base: &SceneDocument, cmd: &Command) -> (SceneDocument, OperationLog) {
    let mut doc = base.clone();
    let inverse = apply(&mut doc, cmd).expect("setup apply");
    let mut log = OperationLog::new();
    let envelope = CommandEnvelope {
        command: cmd.clone(),
        metadata: CommandMetadata::now(Principal::User),
    };
    log.record(&envelope, inverse);
    (doc, log)
}

/// Timed history undo (`undo_in_place` via `ProcessorApply`, the
/// in-place lane: no post-undo whole-document clone).
fn bench_undo(op: &str, n: usize, k: usize, cmd: &Command, rounds_n: usize) {
    let base = doc_with(n);
    let mut rounds = Vec::with_capacity(rounds_n);
    for _ in 0..rounds_n {
        let (mut doc, mut log) = applied_state(&base, cmd);
        let t0 = Instant::now();
        std::hint::black_box(log.undo_in_place(&mut doc, &ProcessorApply).expect("undo"));
        rounds.push(t0.elapsed());
    }
    report(op, n, k, &mut rounds);
}

/// Timed history redo (forward re-applied through the log after
/// an untimed undo put the cursor before the entry).
fn bench_redo(op: &str, n: usize, k: usize, cmd: &Command, rounds_n: usize) {
    let base = doc_with(n);
    let mut rounds = Vec::with_capacity(rounds_n);
    for _ in 0..rounds_n {
        let (mut doc, mut log) = applied_state(&base, cmd);
        log.undo_in_place(&mut doc, &ProcessorApply)
            .expect("setup undo");
        let t0 = Instant::now();
        std::hint::black_box(log.redo_in_place(&mut doc, &ProcessorApply).expect("redo"));
        rounds.push(t0.elapsed());
    }
    report(op, n, k, &mut rounds);
}

/// One-off exactness checks at full destination count: forward
/// writes every destination, undo restores every divergent
/// pre-value, redo rewrites; the remove-batch round-trip brings
/// each exact component back (TASK-491), redo removes it again.
fn check_correctness(n: usize, k: usize) {
    for (label, cmd) in [("multi", multi_cmd(n, k)), ("batch", batch_cmd(n, k))] {
        let base = doc_with(n);
        let (mut doc, mut log) = applied_state(&base, &cmd);
        for &idx in &dest_indices(n, k) {
            assert_eq!(
                x_of(&doc, idx),
                json!(NEW_X),
                "{label}: applied write at {idx}"
            );
        }
        log.undo_in_place(&mut doc, &ProcessorApply).expect("undo");
        for &idx in &dest_indices(n, k) {
            assert_eq!(
                x_of(&doc, idx),
                json!(idx as f64),
                "{label}: undo must restore pre-value at {idx}"
            );
        }
        assert_eq!(doc, base, "{label}: undo must restore the whole document");
        log.redo_in_place(&mut doc, &ProcessorApply).expect("redo");
        for &idx in &dest_indices(n, k) {
            assert_eq!(
                x_of(&doc, idx),
                json!(NEW_X),
                "{label}: redo must rewrite {idx}"
            );
        }
    }

    let cmd = remove_comp_batch_cmd(n, k);
    let base = doc_with(n);
    let (mut doc, mut log) = applied_state(&base, &cmd);
    for &idx in &dest_indices(n, k) {
        assert!(
            doc.entities[idx].components.is_empty(),
            "restore-batch: forward must remove at {idx}"
        );
    }
    log.undo_in_place(&mut doc, &ProcessorApply).expect("undo");
    assert_eq!(doc, base, "restore-batch: undo must restore exactly");
    log.redo_in_place(&mut doc, &ProcessorApply).expect("redo");
    for &idx in &dest_indices(n, k) {
        assert!(
            doc.entities[idx].components.is_empty(),
            "restore-batch: redo must remove again at {idx}"
        );
    }
}

/// AC#1: full path per phase at 1/100/1000 destinations on a
/// 10_000-entity scene (medians + p95, release), plus the
/// TASK-491 restore lane at the same destinations. Run in
/// release; ignored in the normal suite (TASK-497 pattern).
#[test]
#[ignore = "release bench (TASK-515): run explicitly with --release --ignored --nocapture"]
fn bench_full_path() {
    println!(
        "TASK-515 bench start debug_assertions={} rounds=7 (dispatch_batch@1000 rounds=3)",
        cfg!(debug_assertions)
    );
    let n = 10_000usize;
    check_correctness(n, 1000);

    bench_clone(n, 9);
    for k in [1usize, 100, 1000] {
        let batch = batch_cmd(n, k);
        let multi = multi_cmd(n, k);
        let dispatch_rounds = if k == 1000 { 3 } else { 5 };

        bench_validate("validate_batch", n, k, &batch, 7);
        bench_validate("validate_multi", n, k, &multi, 7);
        bench_kernel_validate("kernel_validate_batch", n, k, &batch, 7);
        bench_kernel_validate("kernel_validate_multi", n, k, &multi, 7);

        bench_apply("apply_batch", n, k, &batch, 7);
        bench_apply("apply_multi", n, k, &multi, 7);

        bench_dispatch("dispatch_batch", n, k, &batch, dispatch_rounds);
        bench_dispatch("dispatch_multi", n, k, &multi, dispatch_rounds);

        bench_undo("undo_batch", n, k, &batch, 7);
        bench_redo("redo_batch", n, k, &batch, 7);
        bench_undo("undo_multi", n, k, &multi, 7);
        bench_redo("redo_multi", n, k, &multi, 7);

        let remove_batch = remove_comp_batch_cmd(n, k);
        bench_apply("apply_removecomp_batch", n, k, &remove_batch, 7);
        bench_undo("undo_restore_batch", n, k, &remove_batch, 7);
        bench_redo("redo_removecomp_batch", n, k, &remove_batch, 7);
    }
    println!("TASK-515 bench done");
}
