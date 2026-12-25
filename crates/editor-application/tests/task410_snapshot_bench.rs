//! TASK-410 — reproducible cost characterization for full-document
//! snapshots/clones on frequent mutation paths (undo/redo/apply).
//!
//! Consumers found when characterizing (2026-12-25):
//!
//! | Path | Full clone per call | Needed by caller? |
//! |---|---|---|
//! | `SceneFocus::apply` / `apply_recorded` snapshot | 1× `doc.clone()` | Yes — external contract: `ApplyOutcome.snapshot` is serialized to the WASM/frontend surface (`CommandResult`) and asserted by contract tests. Kept. |
//! | `SceneFocus::undo/redo` → `OperationLog::undo/redo` | 1× `doc.clone()` | Yes — returned to the WASM `undo()`/`redo()` JSON surface. Kept. |
//! | `ChangeSetService` group undo/redo (`traverse_history_group` via `HistoryDirection::step`) | 1 discarded `doc.clone()` **per op step** (trial + round-trip) | No — the snapshot was thrown away (`log.undo(doc, apply)?; Ok(())`). This is the waste TASK-410 removes by stepping with `undo_in_place`/`redo_in_place` (TASK-309). |
//! | `traverse_history_group` trial + round-trip clones, receipt `document` | 2 doc clones + 2 log clones + receipt clone | Yes — all-or-nothing trial/divergence guard (TASK-264/408) and the receipt contract. Kept. |
//! | Kernel apply (`pending_change_set::apply_change_set`) | 1 trial clone | Yes — atomicity: failure discards the clone. Kept. |
//! | Preview | 1 clone | Yes — discardable preview by design. Kept. |
//!
//! `RuntimeDelta` is the play-mode (preview runtime) delta channel, not
//! an edit-mutation snapshot substitute; frontend edit invalidation
//! already has the cheap scalar `SceneFocus::revision_token` (TASK-53).
//! No external contract changes: undo/redo results, dirty flag and
//! revisions are identical before/after (guarded by the quick test
//! below and the existing changeset_service/scene_focus suites).
//!
//! Run the measurement (release profile recommended):
//!
//! ```sh
//! bld rust cargo test -p editor-application --release --test task410_snapshot_bench -- --ignored --nocapture
//! ```
//!
//! Measured on this machine (release profile, median of 5, doc of
//! 2,000 entities × 1 component, group of 48 renames):
//!
//! - pre-fix:  `doc.clone`=2.26 ms, apply=76.9 ms, group_undo=277.1 ms, group_redo=268.1 ms
//! - post-fix: `doc.clone`=2.28 ms, apply=77.5 ms, group_undo=46.3 ms, group_redo=44.8 ms
//!
//! i.e. group undo/redo ≈ 6× faster; the remaining ~45 ms is the
//! trial/round-trip clones plus the three whole-document revision
//! hashes (serialization + SHA-256) the divergence guard requires.
//! Apply is unchanged: its single trial clone (2.3 ms) is not its
//! cost driver — revision validation/preview hashing is.

use std::collections::BTreeMap;
use std::time::Instant;

use editor_application::ChangeSetService;
use editor_model::command::{Command, CommandError};
use editor_model::component::ComponentInstance;
use editor_model::document::{Entity, SceneDocument};
use editor_model::ids::{LocalId, StableId};
use editor_model::operation_log::ApplyCommandFn;
use editor_model::ports::ChangeSetServicePort;
use editor_model::schema::ComponentTypeId;
use editor_model::semantic_selection::{document_revision, ObservedRevision};
use editor_model::transaction::ChangeOrigin;
use editor_model::{PendingChangeSet, Principal};

/// Rename applier mirroring the changeset_service test stub.
struct RenameApply;

impl ApplyCommandFn for RenameApply {
    fn apply(&self, doc: &mut SceneDocument, cmd: &Command) -> Result<Command, CommandError> {
        match cmd {
            Command::RenameEntity {
                entity_id,
                new_name,
                ..
            } => {
                let entity = doc
                    .entities
                    .iter_mut()
                    .find(|e| &e.id == entity_id)
                    .ok_or_else(|| CommandError::EntityNotFound(entity_id.clone()))?;
                let old = std::mem::replace(&mut entity.name, new_name.clone());
                Ok(Command::RenameEntity {
                    entity_id: entity_id.clone(),
                    old_name: None,
                    new_name: old,
                })
            }
            _ => Ok(Command::Noop {}),
        }
    }
}

fn big_doc(entities: usize) -> SceneDocument {
    let mut doc = SceneDocument {
        scene_id: "bench".to_string(),
        name: "Bench".to_string(),
        ..Default::default()
    };
    for i in 0..entities {
        doc.entities.push(Entity {
            id: StableId::new(format!("ent-{i}")),
            local_id: LocalId::new(format!("ent-{i}")),
            name: format!("Entity number {i} with a reasonably long display name"),
            parent: None,
            components: vec![ComponentInstance {
                type_id: ComponentTypeId::new("editor.Transform2D"),
                values: serde_json::json!({
                    "translation": {"x": i as f64, "y": (i * 2) as f64},
                    "label": format!("component payload for entity {i}"),
                }),
            }],
            extension_data: BTreeMap::new(),
        });
    }
    doc
}

fn rename_proposal(doc: &SceneDocument, ops: usize) -> PendingChangeSet {
    PendingChangeSet {
        id: "cs-bench".to_string(),
        origin: ChangeOrigin::Human,
        actor: Principal::User,
        rationale: "TASK-410 bench".to_string(),
        ops: (0..ops)
            .map(|i| {
                serde_json::to_value(Command::RenameEntity {
                    entity_id: StableId::new(format!("ent-{i}")),
                    old_name: None,
                    new_name: format!("Renamed {i}"),
                })
                .unwrap()
            })
            .collect(),
        submitted_at_ms: 1,
        base_revision: Some(ObservedRevision::new(document_revision(doc))),
        selection: None,
    }
}

/// Fresh (service, doc-after-apply) pair so each timed undo starts
/// from the same recorded state.
fn applied_setup(entities: usize, ops: usize) -> (ChangeSetService, SceneDocument) {
    let service = ChangeSetService::new();
    let mut doc = big_doc(entities);
    let cs = rename_proposal(&doc, ops);
    ChangeSetServicePort::apply_change_set(&service, &mut doc, None, &cs, &RenameApply)
        .expect("bench proposal applies");
    (service, doc)
}

/// Contract guard (runs in the normal suite): group undo/redo of a
/// rename proposal restores/reapplies names exactly, revision moves,
/// and the receipt names the unit — the behavior TASK-410 must not
/// change while dropping the discarded per-step clones.
#[test]
fn group_undo_redo_roundtrip_preserves_contract() {
    let (service, mut doc) = applied_setup(200, 8);
    assert_eq!(doc.entities[0].name, "Renamed 0");

    let receipt = service
        .undo_change_set(&mut doc, &RenameApply)
        .expect("group undo succeeds");
    assert_eq!(receipt.change_id.as_deref(), Some("cs-bench"));
    assert_eq!(receipt.op_count, 8);
    assert_ne!(receipt.base_revision, receipt.new_revision);
    assert_eq!(
        doc.entities[0].name,
        "Entity number 0 with a reasonably long display name"
    );
    assert_eq!(receipt.document.entities[0].name, doc.entities[0].name);

    let receipt = service
        .redo_change_set(&mut doc, &RenameApply)
        .expect("group redo succeeds");
    assert_eq!(receipt.op_count, 8);
    assert_eq!(doc.entities[0].name, "Renamed 0");
    assert_eq!(receipt.document.entities[0].name, "Renamed 0");
}

fn median(mut samples: Vec<std::time::Duration>) -> std::time::Duration {
    samples.sort();
    samples[samples.len() / 2]
}

/// Measurement (ignored by default; run with `--ignored --nocapture`):
/// times one raw `doc.clone()` (the unit every snapshot path pays),
/// one kernel apply, and one group undo/redo traversal each, at a
/// representative document size.
#[test]
#[ignore = "bench: run with --ignored --nocapture (see file header)"]
fn bench_snapshot_costs() {
    const ENTITIES: usize = 2_000;
    const OPS: usize = 48;
    const ITERS: usize = 5;

    let doc = big_doc(ENTITIES);
    let mut clone_times = Vec::new();
    for _ in 0..ITERS {
        let start = Instant::now();
        let cloned = doc.clone();
        clone_times.push(start.elapsed());
        std::hint::black_box(cloned.entities.len());
    }

    let mut apply_times = Vec::new();
    for _ in 0..ITERS {
        let service = ChangeSetService::new();
        let mut d = big_doc(ENTITIES);
        let cs = rename_proposal(&d, OPS);
        let start = Instant::now();
        ChangeSetServicePort::apply_change_set(&service, &mut d, None, &cs, &RenameApply)
            .expect("bench proposal applies");
        apply_times.push(start.elapsed());
    }

    let mut undo_times = Vec::new();
    let mut redo_times = Vec::new();
    for _ in 0..ITERS {
        let (service, mut d) = applied_setup(ENTITIES, OPS);
        let start = Instant::now();
        service
            .undo_change_set(&mut d, &RenameApply)
            .expect("bench undo succeeds");
        undo_times.push(start.elapsed());
        let start = Instant::now();
        service
            .redo_change_set(&mut d, &RenameApply)
            .expect("bench redo succeeds");
        redo_times.push(start.elapsed());
    }

    eprintln!(
        "TASK-410 bench (entities={ENTITIES}, ops={OPS}, iters={ITERS}): \
         doc.clone={:?} apply={:?} group_undo={:?} group_redo={:?}",
        median(clone_times),
        median(apply_times),
        median(undo_times),
        median(redo_times),
    );
}
