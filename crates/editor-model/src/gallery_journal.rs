//! The one provisional gallery journal and compensation core
//! (TASK-420).
//!
//! Gallery scene-file commands (`CreateGallerySceneFile` /
//! `RemoveGallerySceneFile`) are the one effect a document clone
//! cannot contain: they create or remove a project-store file. Two
//! consumers therefore split evaluation from materialization — the
//! model's atomic apply ([`crate::pending_change_set::apply_change_set`],
//! TASK-418) and the application service's preview / undo / redo
//! ([`editor_application::ChangeSetService`], TASK-408). Before
//! TASK-420 each carried its own copy of this journal and of the
//! materialize/rollback loop, with the effect rules duplicated.
//!
//! The kernel lives here, in the model, because it speaks only
//! [`Command`]s and the [`ApplyCommandFn`] port: `editor-model` may
//! not depend on `editor-application`, so the application service
//! consumes this core instead of the other way round. There is no
//! second transactional manager and no parallel registry: this
//! module is the single journal + compensation implementation both
//! consumers share.
//!
//! The core is deliberately message-free. It replays the journal in
//! execution order, rolls the materialized prefix back by replaying
//! its real inverses newest-first, and returns a structured failure
//! ([`GalleryMaterializationFailure`] / [`GalleryRollbackFailure`]).
//! Each consumer formats that failure into its own public error —
//! its own index rule, its own wording, including the
//! `RECOVERY REQUIRED` text, which stays verbatim per consumer for
//! human readers. Since TASK-421 that text is no longer the
//! contract consumers branch on: a failed rollback surfaces as the
//! typed `ProposalError::RecoveryRequired` carrying these
//! [`GalleryRollbackFailure`]s, so recovery need, affected
//! ops/resources and cause are distinguishable without parsing
//! text. Public contracts, indices, revisions, ordering and
//! atomicity are therefore unchanged; only the duplicated loop was
//! extracted.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::command::{Command, CommandError};
use crate::document::SceneDocument;
use crate::operation_log::ApplyCommandFn;

/// Whether an op's effect lives outside the document (gallery
/// scene-file ops create/remove a project-store file). Document ops
/// are contained by trial-clone machinery; a store-effect op is
/// not, which is why evaluation journals exactly these two variants.
pub fn is_gallery_scene_file_op(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::CreateGallerySceneFile { .. } | Command::RemoveGallerySceneFile { .. }
    )
}

/// Inverse of a gallery scene-file op: the swapped variant carrying
/// the same payload (the processor's own inverse semantics,
/// TASK-375). Non-gallery commands pass through unchanged.
pub(crate) fn gallery_inverse(cmd: &Command) -> Command {
    match cmd {
        Command::CreateGallerySceneFile {
            entry_id,
            target_path,
            document,
        } => Command::RemoveGallerySceneFile {
            entry_id: entry_id.clone(),
            target_path: target_path.clone(),
            document: document.clone(),
        },
        Command::RemoveGallerySceneFile {
            entry_id,
            target_path,
            document,
        } => Command::CreateGallerySceneFile {
            entry_id: entry_id.clone(),
            target_path: target_path.clone(),
            document: document.clone(),
        },
        other => other.clone(),
    }
}

/// Target path of a gallery scene-file op, for recovery reporting.
pub(crate) fn gallery_target_path(cmd: &Command) -> &str {
    match cmd {
        Command::CreateGallerySceneFile { target_path, .. }
        | Command::RemoveGallerySceneFile { target_path, .. } => target_path.as_str(),
        _ => "",
    }
}

/// Provisional evaluator shared by every trial (TASK-408/TASK-418,
/// unified in TASK-420): gallery scene-file commands are journaled
/// in execution order and answered with their swapped inverse
/// **without** reaching the real applier, so no store write happens
/// while the evaluation is still discardable. Document commands
/// delegate to the inner applier unchanged (they only ever mutate
/// the trial clone). The journal is the materialization backlog:
/// replay it through the real applier only once the trial has
/// verified, or discard it. The gallery ops are idempotent and
/// fingerprint-guarded in the processor, never mutate the document,
/// and their inverses swap create/remove over the same payload —
/// so journaling them with the swapped inverse is exact, and the
/// processor re-validates the fingerprint against the real store
/// at materialization time.
pub struct ProvisionalGalleryJournal<'a> {
    inner: &'a dyn ApplyCommandFn,
    journal: Mutex<Vec<Command>>,
}

impl<'a> ProvisionalGalleryJournal<'a> {
    /// Wrap `inner` as the provisional evaluator for one trial.
    pub fn new(inner: &'a dyn ApplyCommandFn) -> Self {
        Self {
            inner,
            journal: Mutex::new(Vec::new()),
        }
    }

    /// The gallery commands journaled so far, in execution order.
    pub fn journaled(&self) -> Vec<Command> {
        self.journal
            .lock()
            .expect("gallery journal mutex poisoned")
            .clone()
    }
}

impl ApplyCommandFn for ProvisionalGalleryJournal<'_> {
    fn apply(&self, doc: &mut SceneDocument, cmd: &Command) -> Result<Command, CommandError> {
        if is_gallery_scene_file_op(cmd) {
            self.journal
                .lock()
                .expect("gallery journal mutex poisoned")
                .push(cmd.clone());
            return Ok(gallery_inverse(cmd));
        }
        self.inner.apply(doc, cmd)
    }
}

/// One compensation step that itself failed: the inverse at
/// `index` (the caller's own index for that op — a journal position
/// during materialization, a proposal op index during post-apply
/// compensation) could not be replayed against `target_path`.
/// Consumers format this into their own public messages and, since
/// TASK-421, carry it typed in their recovery error
/// (`ProposalError::RecoveryRequired::divergent`) so consumers can
/// name the divergent resources without parsing message text.
/// Serializes field-for-field (`{index, target_path, error}`) —
/// the same object the proposal error's `divergent_resources`
/// wire field publishes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GalleryRollbackFailure {
    /// Caller-supplied index of the op whose inverse failed.
    pub index: usize,
    /// Target path of the inverse that failed (the divergent path).
    pub target_path: String,
    /// Displayed cause of the failed compensation step.
    pub error: String,
}

impl GalleryRollbackFailure {
    /// `'path': cause` — the shared phrasing both materialization
    /// consumers have always used inside their recovery messages.
    pub fn describe(&self) -> String {
        format!("'{}': {}", self.target_path, self.error)
    }
}

/// Compensate already-applied gallery ops by replaying their
/// inverses through `apply`, newest-first (reverse application
/// order). `applied` carries `(caller_index, inverse)` pairs in
/// application order; every inverse is attempted even if an earlier
/// compensation step fails, and the failures come back in replay
/// (reverse) order. An empty result means the store is coherent
/// again; a non-empty result names exactly the paths left divergent.
pub fn rollback_gallery_ops(
    apply: &dyn ApplyCommandFn,
    doc: &mut SceneDocument,
    applied: &[(usize, &Command)],
) -> Vec<GalleryRollbackFailure> {
    let mut failures = Vec::new();
    for (index, inverse) in applied.iter().rev() {
        if let Err(ce) = apply.apply(doc, inverse) {
            failures.push(GalleryRollbackFailure {
                index: *index,
                target_path: gallery_target_path(inverse).to_string(),
                error: ce.to_string(),
            });
        }
    }
    failures
}

/// Structured failure of [`materialize_gallery_journal`]: the
/// journaled command at `journal_position` was refused by the real
/// applier (`cause`), `applied_count` journaled commands had
/// already materialized, and compensating that prefix left
/// `rollback_failures` divergent paths (empty = fully rolled back,
/// store coherent again). Consumers map `journal_position` to their
/// own public index and format their own message from these fields.
#[derive(Debug)]
pub struct GalleryMaterializationFailure {
    /// Position within the journal slice of the refused command.
    pub journal_position: usize,
    /// The real applier's refusal for that command.
    pub cause: CommandError,
    /// How many journaled commands materialized before the refusal
    /// (the prefix compensation was attempted over).
    pub applied_count: usize,
    /// Compensation failures, in reverse replay order; empty when
    /// the prefix rolled back cleanly.
    pub rollback_failures: Vec<GalleryRollbackFailure>,
}

/// Materialize the journal of a verified trial: replay every
/// journaled gallery command through the real applier, in execution
/// order, against `doc` (which the ops ignore). On success returns
/// the real, applier-returned inverse per journaled command, in
/// journal order. On failure the already-materialized prefix is
/// compensated newest-first (see [`rollback_gallery_ops`]) and the
/// structured [`GalleryMaterializationFailure`] is returned; the
/// caller still owns refusing its commit, so document and history
/// stay untouched. An empty journal is a no-op returning an empty
/// vec.
pub fn materialize_gallery_journal(
    apply: &dyn ApplyCommandFn,
    doc: &mut SceneDocument,
    journal: &[Command],
) -> Result<Vec<Command>, GalleryMaterializationFailure> {
    let mut applied_inverses: Vec<Command> = Vec::with_capacity(journal.len());
    for (position, cmd) in journal.iter().enumerate() {
        match apply.apply(doc, cmd) {
            Ok(inverse) => applied_inverses.push(inverse),
            Err(cause) => {
                let indexed: Vec<(usize, &Command)> = applied_inverses
                    .iter()
                    .enumerate()
                    .map(|(index, inverse)| (index, inverse))
                    .collect();
                let rollback_failures = rollback_gallery_ops(apply, doc, &indexed);
                return Err(GalleryMaterializationFailure {
                    journal_position: position,
                    applied_count: applied_inverses.len(),
                    cause,
                    rollback_failures,
                });
            }
        }
    }
    Ok(applied_inverses)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::StableId;

    /// Recording applier: numbers every call it receives (1-based),
    /// fails the armed call numbers, and answers gallery commands
    /// with the swapped inverse like the production processor.
    struct RecordingStub {
        calls: Mutex<Vec<String>>,
        fail_on: Vec<usize>,
    }

    impl RecordingStub {
        fn new(fail_on: &[usize]) -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                fail_on: fail_on.to_vec(),
            }
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl ApplyCommandFn for RecordingStub {
        fn apply(&self, _doc: &mut SceneDocument, cmd: &Command) -> Result<Command, CommandError> {
            let mut calls = self.calls.lock().unwrap();
            calls.push(match cmd {
                Command::CreateGallerySceneFile { target_path, .. } => {
                    format!("create:{target_path}")
                }
                Command::RemoveGallerySceneFile { target_path, .. } => {
                    format!("remove:{target_path}")
                }
                _ => "other".to_string(),
            });
            let n = calls.len();
            drop(calls);
            if self.fail_on.contains(&n) {
                return Err(CommandError::Other(format!("injected failure on call {n}")));
            }
            Ok(gallery_inverse(cmd))
        }
    }

    fn gallery_op(create: bool, path: &str) -> Command {
        let document = SceneDocument {
            scene_id: path.to_string(),
            ..Default::default()
        };
        if create {
            Command::CreateGallerySceneFile {
                entry_id: "gallery.x".to_string(),
                target_path: path.to_string(),
                document,
            }
        } else {
            Command::RemoveGallerySceneFile {
                entry_id: "gallery.x".to_string(),
                target_path: path.to_string(),
                document,
            }
        }
    }

    #[test]
    fn journal_journals_gallery_ops_and_delegates_document_ops() {
        let stub = RecordingStub::new(&[]);
        let journal = ProvisionalGalleryJournal::new(&stub);
        let mut doc = SceneDocument::default();
        let inverse = journal
            .apply(&mut doc, &gallery_op(true, "scenes/a.scene.json"))
            .expect("gallery op answered provisionally");
        assert!(matches!(inverse, Command::RemoveGallerySceneFile { .. }));
        let rename = Command::RenameEntity {
            entity_id: StableId::new("hero"),
            old_name: None,
            new_name: "X".to_string(),
        };
        journal.apply(&mut doc, &rename).expect("delegates");
        assert_eq!(
            journal.journaled(),
            vec![gallery_op(true, "scenes/a.scene.json")]
        );
        assert_eq!(
            stub.calls(),
            vec!["other"],
            "only the document op reached the inner applier"
        );
    }

    #[test]
    fn materialize_replays_in_order_and_returns_real_inverses() {
        let stub = RecordingStub::new(&[]);
        let mut doc = SceneDocument::default();
        let journal = vec![
            gallery_op(true, "scenes/a.scene.json"),
            gallery_op(false, "scenes/b.scene.json"),
        ];
        let inverses = materialize_gallery_journal(&stub, &mut doc, &journal).expect("replays");
        assert_eq!(
            inverses,
            vec![
                gallery_op(false, "scenes/a.scene.json"),
                gallery_op(true, "scenes/b.scene.json"),
            ]
        );
        assert_eq!(
            stub.calls(),
            vec!["create:scenes/a.scene.json", "remove:scenes/b.scene.json"]
        );
        assert!(
            materialize_gallery_journal(&stub, &mut doc, &[])
                .expect("empty")
                .is_empty()
        );
    }

    #[test]
    fn materialize_failure_compensates_prefix_newest_first() {
        // Call 1 creates A, call 2 (create B) is refused, call 3 is
        // the compensation of A — also refused.
        let stub = RecordingStub::new(&[2, 3]);
        let mut doc = SceneDocument::default();
        let journal = vec![
            gallery_op(true, "scenes/a.scene.json"),
            gallery_op(true, "scenes/b.scene.json"),
        ];
        let failure = materialize_gallery_journal(&stub, &mut doc, &journal)
            .expect_err("second create refused");
        assert_eq!(failure.journal_position, 1);
        assert_eq!(failure.cause.to_string(), "injected failure on call 2");
        assert_eq!(failure.applied_count, 1);
        assert_eq!(failure.rollback_failures.len(), 1);
        let divergent = &failure.rollback_failures[0];
        assert_eq!(
            divergent.index, 0,
            "journal position of the uncompensated inverse"
        );
        assert_eq!(divergent.target_path, "scenes/a.scene.json");
        assert_eq!(
            divergent.describe(),
            "'scenes/a.scene.json': injected failure on call 3"
        );
        assert_eq!(
            stub.calls(),
            vec![
                "create:scenes/a.scene.json",
                "create:scenes/b.scene.json",
                "remove:scenes/a.scene.json",
            ],
            "prefix compensated newest-first through the real applier"
        );
    }

    #[test]
    fn rollback_reports_caller_index_path_and_error() {
        let stub = RecordingStub::new(&[1, 2]);
        let mut doc = SceneDocument::default();
        let inverse_a = gallery_op(false, "scenes/a.scene.json");
        let inverse_b = gallery_op(false, "scenes/b.scene.json");
        // Application order A(4), B(7); compensation replays B, then A.
        let failures = rollback_gallery_ops(&stub, &mut doc, &[(4, &inverse_a), (7, &inverse_b)]);
        assert_eq!(
            stub.calls(),
            vec!["remove:scenes/b.scene.json", "remove:scenes/a.scene.json"]
        );
        assert_eq!(failures.len(), 2);
        assert_eq!(failures[0].index, 7);
        assert_eq!(failures[0].target_path, "scenes/b.scene.json");
        assert_eq!(failures[0].error, "injected failure on call 1");
        assert_eq!(failures[1].index, 4);
    }

    #[test]
    fn rollback_failure_serializes_field_for_field() {
        // TASK-421: the divergent-resource diagnostic consumers
        // branch on must cross serde unchanged — this is the exact
        // object `ProposalError::RecoveryRequired`'s
        // `divergent_resources` wire field publishes.
        let failure = GalleryRollbackFailure {
            index: 3,
            target_path: "scenes/a.scene.json".to_string(),
            error: "injected failure".to_string(),
        };
        let json = serde_json::to_value(&failure).expect("serializes");
        assert_eq!(
            json,
            serde_json::json!({
                "index": 3,
                "target_path": "scenes/a.scene.json",
                "error": "injected failure",
            })
        );
        let parsed: GalleryRollbackFailure = serde_json::from_value(json).expect("deserializes");
        assert_eq!(parsed, failure, "serde round-trip is lossless");
    }
}
