//! Transactional ChangeSet service (TASK-248).
//!
//! One orchestration proposes, inspects, previews, rejects and applies
//! [`PendingChangeSet`] proposals atomically — for native SDK/CLI
//! surfaces directly and, through the
//! [`ChangeSetServicePort`](editor_model::ports::ChangeSetServicePort)
//! cell, for the GUI/WASM bridge alike. The pure contract (typed-op
//! parsing, stored base-revision CAS, selection resolution, cloned
//! preview, atomic apply, diff) is `editor_model::pending_change_set`;
//! this service adds what the model cannot own: the plugin/importer
//! permission gates (registry-backed, TASK-22/ADR-0040), the pending
//! book, the `OperationLog` behind undo/redo, and the store-backed
//! native reads/writes. Command application itself stays the single
//! Bevy processor authority, reached through the caller's
//! [`ApplyCommandFn`] (`editor_bevy::operation_log::ProcessorApply` on
//! native and WASM alike) — there is no second apply path.
//!
//! Lifecycle guarantees, by construction:
//!
//! - *Propose* validates only (shape, guard, CAS, selection, typed ops);
//!   the document is borrowed immutably and never written.
//! - *Preview* runs on a clone; discarding it touches nothing.
//! - *Reject* only removes the proposal from the book. It takes no
//!   document and has no publish path: a rejected proposal cannot alter
//!   the original or publish candidates (TASK-240 discipline: the
//!   published/stored state is only ever replaced by a successful
//!   atomic apply).
//! - *Apply* checks permissions, then runs the model's trial-clone
//!   apply: any failure (conflict, permission, malformed/failing op)
//!   leaves the document, the stored scene, the undo log and any
//!   gallery store files untouched, and the proposal stays pending for
//!   inspection/retry. Success records the proposal in the
//!   `OperationLog` behind undo/redo and removes it from the book.
//!
//! One recording core serves every surface (TASK-263): the session
//! service, the [`ChangeSetServicePort`] (GUI/WASM seam) and the
//! store-backed native apply all funnel through
//! `record_applied_proposal`, so an applied proposal is never lost
//! from history on any path. Preview and reject never record and
//! never write. Undo/redo span the whole proposal: entries recorded
//! for one proposal share its `change_id`, and one undo reverts the
//! entire group (redo reapplies it). Group undo/redo trial on clones
//! first and verify the document has not diverged from the group's
//! recorded state (TASK-264): a refused undo/redo fails typed and
//! leaves both the document and the history untouched. Undo and
//! redo are one typed-direction traversal (TASK-409): same
//! grouping, validation, errors and receipts in both directions.
//! Gallery
//! scene-file effects are external to the document, so undo/redo
//! and preview split evaluation from materialization (TASK-408),
//! and the model's atomic apply does the same in the kernel
//! (TASK-418):
//! the trial, its round-trip verification and the divergence check
//! run through a journaling evaluator that never writes the real
//! store; only a verified trial replays its journal through the
//! real applier, pre-commit, rolling back the materialized prefix
//! on failure — or returning typed
//! `ProposalError::RecoveryRequired` if the rollback itself fails
//! (its message keeps the `RECOVERY REQUIRED` wording verbatim). A failure in any phase therefore leaves document,
//! history and resources coherent, or explicitly recoverable.
//!
//! The stored file write (native `apply_change_set_at`) is additionally
//! CAS-guarded across processes by the stored bytes' revision
//! (`SceneService::save` with the expected revision), the same
//! two-stage guard as the rig service (TASK-260): model revision for
//! the proposal, byte revision for the write.
//!
//! One instance per session (TASK-288): a long-lived session owns its
//! service once — `SceneService` for store-backed surfaces, the MCP/
//! SDK server processes for their playtest staging, `PlaygroundSession`
//! / `GraphicPlaygroundSession` for the lab flows, and the
//! `CompositionRoot` port cell for GUI/WASM — and every surface of that
//! session shares the same book and undo log. The only ephemeral
//! services left are documented one-shot lifecycles whose book would
//! die with the process anyway (the playtest CLI's single propose).

use std::collections::BTreeMap;
use std::sync::Mutex;

use editor_model::error_code::ErrorCode;
use editor_model::gallery_journal::{
    ProvisionalGalleryJournal, is_gallery_scene_file_op, materialize_gallery_journal,
    rollback_gallery_ops,
};
use editor_model::PendingChangeSet;
use editor_model::PendingChangeSetSummary;
use editor_model::command::{Command, CommandEnvelope, CommandMetadata};
use editor_model::operation_log::{ApplyCommandFn, OperationLog, OperationLogError};
use editor_model::ports::ChangeSetServicePort;
use editor_model::scene_asset_catalog::SceneAssetCatalog;
use editor_model::semantic_selection::{ResolutionContext, document_revision};
use editor_model::{AppliedChangeSet, ChangeSetHistoryReceipt, ChangeSetPreview, ProposalError};

#[cfg(not(target_arch = "wasm32"))]
use crate::scene_service::{SceneInfo, SceneService, SemanticError};

/// Failure of one native (store-backed) ChangeSet operation: portable
/// store/scene failures keep the shared [`SemanticError`] vocabulary;
/// proposal rejections keep their exact [`ProposalError`].
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub enum ChangeSetStoreError {
    /// Scene/store failure (`not_found`, `revision_conflict`, …).
    Semantic(SemanticError),
    /// Proposal validation/permission/apply rejection, verbatim.
    Proposal(ProposalError),
}

#[cfg(not(target_arch = "wasm32"))]
impl ChangeSetStoreError {
    /// Stable machine-readable code shared by every surface.
    pub fn code(&self) -> ErrorCode {
        match self {
            ChangeSetStoreError::Semantic(e) => e.code(),
            ChangeSetStoreError::Proposal(e) => e.code(),
        }
    }

    /// The shared `error` object, forwarded verbatim from the inner error.
    pub fn error_object(&self) -> serde_json::Value {
        match self {
            ChangeSetStoreError::Semantic(e) => e.error_object(),
            ChangeSetStoreError::Proposal(e) => e.error_object(),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl From<SemanticError> for ChangeSetStoreError {
    fn from(error: SemanticError) -> Self {
        ChangeSetStoreError::Semantic(error)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl From<ProposalError> for ChangeSetStoreError {
    fn from(error: ProposalError) -> Self {
        ChangeSetStoreError::Proposal(error)
    }
}

/// A transactional proposal must carry an observed-revision guard: the
/// stored [`base_revision`](PendingChangeSet::base_revision) or a
/// [`selection`](PendingChangeSet::selection) whose refs carry their own
/// observed revisions (TASK-247). Unguarded legacy proposals keep their
/// existing ChangeWorkbench lane; the transactional book/apply refuses
/// them instead of applying against whatever the document became.
fn require_guard(cs: &PendingChangeSet) -> Result<(), ProposalError> {
    if cs.base_revision.is_none() && cs.selection.is_none() {
        return Err(ProposalError::InvalidInput(format!(
            "ChangeSet '{}' carries no observed-revision guard (base_revision or selection); refusing transactional propose/apply",
            cs.id
        )));
    }
    Ok(())
}

/// Registry permission gate for one proposal (TASK-22/ADR-0040), run at
/// apply time against the resources derived from the real typed ops —
/// the same checks the WASM approval lane runs, over the same cores.
/// Non-privileged origins (Human/Agent/Recipe/Migration) pass here;
/// their shape agreement was already enforced by `validate_shape`.
fn check_permissions(
    cs: &PendingChangeSet,
    ops: &[Command],
    extension_registry: Option<
        &std::sync::Arc<std::sync::Mutex<dyn editor_model::ports::ExtensionRegistryPort>>,
    >,
    importer_registry: Option<
        &std::sync::Arc<std::sync::Mutex<dyn editor_model::ports::ImporterRegistryPort>>,
    >,
) -> Result<(), ProposalError> {
    use editor_model::transaction::KernelError;
    // Typed authorship (TASK-338): an `Unknown` principal (unrecognized
    // legacy wire) never gains standing — denied here with its raw wire
    // preserved in the error, exactly as the old strict parse denied it.
    if cs.actor.is_unknown() {
        return Err(ProposalError::InvalidActor {
            origin: cs.origin.name().to_string(),
            actor: cs.actor.to_wire(),
            reason: format!("unknown principal wire {:?}", cs.actor.to_wire()),
        });
    }
    let principal = cs.actor.clone();
    let denied = |e: KernelError<std::convert::Infallible>| match e {
        KernelError::PermissionDenied {
            extension,
            area,
            scope_needed,
            scope_granted,
        } => ProposalError::PermissionDenied {
            extension,
            area,
            scope_needed,
            scope_granted,
        },
        other => ProposalError::PermissionDenied {
            extension: cs.actor.to_wire(),
            area: "permission".to_string(),
            scope_needed: "registry grant".to_string(),
            scope_granted: other.to_string(),
        },
    };
    match &cs.origin {
        editor_model::transaction::ChangeOrigin::Plugin => {
            let resources =
                crate::transaction::derive_resources_from_commands(ops).map_err(|e| {
                    ProposalError::PermissionDenied {
                        extension: cs.actor.to_wire(),
                        area: "Commands".to_string(),
                        scope_needed: "sanctioned command mapping".to_string(),
                        scope_granted: e.to_string(),
                    }
                })?;
            // Fail-closed without a wired registry: same denial the
            // ambient cell produced when nothing was registered.
            let Some(registry) = extension_registry else {
                return Err(ProposalError::PermissionDenied {
                    extension: cs.actor.to_wire(),
                    area: "extension registry".to_string(),
                    scope_needed: "registry available".to_string(),
                    scope_granted: "not initialized".to_string(),
                });
            };
            crate::transaction::check_plugin_permission(&principal, &resources, registry)
                .map_err(denied)
        }
        editor_model::transaction::ChangeOrigin::Importer => {
            let Some(registry) = importer_registry else {
                return Err(ProposalError::PermissionDenied {
                    extension: cs.actor.to_wire(),
                    area: "importer registry".to_string(),
                    scope_needed: "registry available".to_string(),
                    scope_granted: "not initialized".to_string(),
                });
            };
            crate::transaction::check_importer_permission(&principal, registry).map_err(denied)
        }
        _ => Ok(()),
    }
}

/// TASK-507 history-authority gate for proposals: a pending change
/// set is a *public* editing order, so history-internal restore
/// mementos (`RestoreEntity`/`RestoreComponent`/`RemoveComponentAt`)
/// are inadmissible as proposal ops at any nesting depth — they are
/// generated and consumed only by undo/redo/rollback. Rejected typed
/// as `InvalidOperation` at the offending op index, before any
/// preview trial, permission derivation side effect, or book store.
fn ensure_public_proposal_ops(ops: &[Command]) -> Result<(), ProposalError> {
    for (index, op) in ops.iter().enumerate() {
        op.ensure_admissible_as_public()
            .map_err(|e| ProposalError::InvalidOperation {
                index,
                message: e.to_string(),
            })?;
    }
    Ok(())
}

/// [`ensure_public_proposal_ops`] over a proposal's typed ops.
fn ensure_public_proposal(cs: &PendingChangeSet) -> Result<(), ProposalError> {
    ensure_public_proposal_ops(&cs.typed_ops()?)
}

/// The one apply core behind every surface: guard, model validation
/// (stored base CAS + selection), permissions, then the model's atomic
/// trial-clone apply. On error the document is untouched — including
/// for gallery ops, whose store effects the kernel now materializes
/// only after the trial verifies (TASK-418).
fn apply_core(
    doc: &mut editor_model::SceneDocument,
    catalog: Option<&SceneAssetCatalog>,
    cs: &PendingChangeSet,
    apply: &dyn ApplyCommandFn,
    extension_registry: Option<
        &std::sync::Arc<std::sync::Mutex<dyn editor_model::ports::ExtensionRegistryPort>>,
    >,
    importer_registry: Option<
        &std::sync::Arc<std::sync::Mutex<dyn editor_model::ports::ImporterRegistryPort>>,
    >,
) -> Result<AppliedChangeSet, ProposalError> {
    require_guard(cs)?;
    let ctx = ResolutionContext { catalog };
    cs.validate_against(doc, &ctx)?;
    let ops = cs.typed_ops()?;
    // TASK-507: history-internal restores are inadmissible proposal
    // ops for every origin (the plugin derivation below fails closed
    // too, but Human/Agent proposals must not slip a memento through
    // the trial apply either).
    ensure_public_proposal_ops(&ops)?;
    check_permissions(cs, &ops, extension_registry, importer_registry)?;
    editor_model::pending_change_set::apply_change_set(doc, cs, &ctx, apply)
}

/// Record one applied proposal in an `OperationLog`: one entry per op
/// (forward + inverse + provenance), tagged with the proposal id so
/// the group can later be undone/redone as a unit. This is the single
/// recording core behind the session service, the port and the
/// store-backed apply (TASK-263) — no surface keeps a second history.
/// Recording cannot fail.
fn record_applied_proposal(
    log: &mut OperationLog,
    cs: &PendingChangeSet,
    applied: &AppliedChangeSet,
) {
    for (op, inverse) in applied.ops.iter().zip(applied.inverses.iter()) {
        let envelope = CommandEnvelope {
            command: op.clone(),
            metadata: CommandMetadata {
                authorship: cs.actor.clone(),
                timestamp: cs.submitted_at_ms,
                rationale: Some(cs.rationale.clone()),
            },
        };
        log.record_with_provenance(
            &envelope,
            inverse.clone(),
            cs.origin.clone(),
            cs.actor.clone(),
            Some(cs.id.clone()),
        );
    }
}

/// Direction of one semantic-unit history traversal (TASK-409):
/// undo walks the log backwards from the cursor, redo forwards
/// from it. Both directions share the one grouping/validation
/// algorithm in `traverse_history_group`; the direction only picks
/// the stepping, peeking and wording — never a second algorithm.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum HistoryDirection {
    Undo,
    Redo,
}

impl HistoryDirection {
    /// Lowercase verb used verbatim in typed error messages.
    fn as_str(self) -> &'static str {
        match self {
            HistoryDirection::Undo => "undo",
            HistoryDirection::Redo => "redo",
        }
    }

    /// The traversal that verifies this one by round-trip.
    fn opposite(self) -> Self {
        match self {
            HistoryDirection::Undo => HistoryDirection::Redo,
            HistoryDirection::Redo => HistoryDirection::Undo,
        }
    }

    /// Whether the log has a step left in this direction.
    fn can_step(self, log: &OperationLog) -> bool {
        match self {
            HistoryDirection::Undo => log.can_undo(),
            HistoryDirection::Redo => log.can_redo(),
        }
    }

    /// `change_id` of the next entry a step in this direction would
    /// consume — `Some(None)` for a proposal-less single entry,
    /// `None` when no step remains.
    fn peek_change_id(self, log: &OperationLog) -> Option<Option<String>> {
        if !self.can_step(log) {
            return None;
        }
        let index = match self {
            HistoryDirection::Undo => log.get_cursor() as usize,
            HistoryDirection::Redo => (log.get_cursor() + 1) as usize,
        };
        Some(log.get_log()[index].change_id.clone())
    }

    /// Consume one entry in this direction over `doc`.
    ///
    /// Stepping uses the in-place variants (TASK-309): the legacy
    /// `undo`/`redo` snapshot-returning forms cloned the whole
    /// document per step and the caller discarded the clone — on a
    /// 48-op group over a 2,000-entity document that was ~96 full
    /// clones (~217 ms release) per undo/redo (TASK-410 bench).
    /// The in-place forms return only a `HistoryReceipt` and mutate
    /// `doc` identically, so results, errors and revisions are
    /// unchanged.
    fn step(
        self,
        log: &mut OperationLog,
        doc: &mut editor_model::SceneDocument,
        apply: &dyn ApplyCommandFn,
    ) -> Result<(), OperationLogError> {
        match self {
            HistoryDirection::Undo => log.undo_in_place(doc, apply)?,
            HistoryDirection::Redo => log.redo_in_place(doc, apply)?,
        };
        Ok(())
    }

    /// Whether the group under `target` is fully consumed: a
    /// proposal-less target is a single entry; otherwise the group
    /// ends when the next entry in this direction belongs to a
    /// different (or no) proposal, or none remains.
    fn group_done(self, log: &OperationLog, target: &Option<String>) -> bool {
        match target {
            None => true,
            Some(id) => self.peek_change_id(log) != Some(Some(id.clone())),
        }
    }
}

/// Map one failed trial step of a group undo/redo to its typed error:
/// nothing-to-undo/redo stays `invalid_input`; a failing inverse or
/// forward is `apply_failed` at the step's index (execution order),
/// naming the semantic unit it belonged to.
fn history_error(
    action: HistoryDirection,
    index: usize,
    change_id: &Option<String>,
    error: OperationLogError,
) -> ProposalError {
    let action = action.as_str();
    let unit = match change_id {
        Some(id) => format!("ChangeSet '{id}'"),
        None => "single history entry".to_string(),
    };
    match error {
        OperationLogError::NothingToUndo => {
            ProposalError::InvalidInput("nothing to undo".to_string())
        }
        OperationLogError::NothingToRedo => {
            ProposalError::InvalidInput("nothing to redo".to_string())
        }
        OperationLogError::InverseFailed(message) => ProposalError::ApplyFailed {
            index,
            message: format!("{action} of {unit} failed: {message}"),
        },
        OperationLogError::CommandFailed(e) => ProposalError::ApplyFailed {
            index,
            message: format!("{action} of {unit} failed: {e}"),
        },
    }
}

/// TASK-408 splits every history evaluation into a *provisional*
/// phase and a *materialization* phase, and TASK-420 runs both
/// through the one shared journal/compensation core in
/// `editor_model::gallery_journal` (the same core the model's
/// atomic apply uses since TASK-418) — this service keeps only its
/// own error adaptation:
///
/// 1. **Provisional** — trial undo/redo plus the round-trip
///    divergence check run through [`ProvisionalGalleryJournal`],
///    which journals gallery commands instead of executing them:
///    the real store is never touched while the outcome is still
///    undecided, so a failure in the trial, the round-trip or the
///    divergence check leaves store, document and log exactly as
///    they were (the journal is simply discarded).
/// 2. **Materialization** — only a fully verified trial replays
///    its journal through the real applier
///    ([`materialize_gallery_journal`]), before the trial doc/log
///    are committed over the caller's. A failure there rolls back
///    the already-materialized prefix with its inverses; if the
///    rollback itself fails, the typed
///    [`ProposalError::RecoveryRequired`] says so explicitly
///    (message: `RECOVERY REQUIRED`, verbatim) instead of
///    pretending coherence.
///
/// The gallery ops themselves are idempotent and fingerprint-guarded
/// in the processor, never mutate the document, and their inverses
/// swap create/remove over the same payload — so journaling them
/// with the swapped inverse is exact, and the processor
/// re-validates the fingerprint against the real store at
/// materialization time.
fn materialize_gallery_ops(
    apply: &dyn ApplyCommandFn,
    trial_doc: &mut editor_model::SceneDocument,
    action: &str,
    index: usize,
    change_id: &Option<String>,
    journal: &[Command],
) -> Result<(), ProposalError> {
    let unit = match change_id {
        Some(id) => format!("ChangeSet '{id}'"),
        None => "single history entry".to_string(),
    };
    match materialize_gallery_journal(apply, trial_doc, journal) {
        Ok(_) => Ok(()),
        Err(failure) => {
            let cause = failure.cause.to_string();
            let described: Vec<String> = failure
                .rollback_failures
                .iter()
                .map(|f| f.describe())
                .collect();
            if described.is_empty() {
                let message = format!(
                    "{action} of {unit} failed during gallery materialization: {}; \
                     rolled back {} gallery op(s); document, history and store coherent \
                     (pre-{action} state)",
                    cause, failure.applied_count
                );
                Err(ProposalError::ApplyFailed { index, message })
            } else {
                let message = format!(
                    "{action} of {unit} failed during gallery materialization: {}; \
                     RECOVERY REQUIRED: rollback failed for {} gallery op(s) [{}]; \
                     document and history untouched but the store may diverge — \
                     restore those paths manually",
                    cause,
                    described.len(),
                    described.join("; ")
                );
                // TASK-421: typed recovery — divergent entries keep
                // the core's journal positions as their index (this
                // route has no proposal op list to remap onto).
                Err(ProposalError::RecoveryRequired {
                    index,
                    message,
                    cause,
                    divergent: failure.rollback_failures,
                })
            }
        }
    }
}

/// Traverse one semantic unit — the consecutive group recorded under
/// one `change_id` (a single entry when it carries none) — in
/// `direction`, with trial-first all-or-nothing guarantees
/// (TASK-264, unified by TASK-409): the whole group is trialled on
/// clones of log and document through the provisional journaling
/// evaluator (TASK-408); if any step fails, or the document has
/// diverged from the group's recorded state (the trial must
/// round-trip through the opposite direction to the exact
/// pre-traversal document), the failure is typed (`apply_failed` /
/// `revision_conflict`) and neither `doc` nor `log` is touched —
/// no partial revert, no foreign history erased. Only a fully
/// verified trial commits — and only then do its journaled gallery
/// effects materialize against the real store, with prefix rollback
/// (or typed `ProposalError::RecoveryRequired`) on failure (TASK-408).
///
/// Undo and redo are this one algorithm read in opposite directions
/// ([`HistoryDirection`]); their typed errors, revisions and
/// receipts are identical to the former mirrored pair.
fn traverse_history_group(
    direction: HistoryDirection,
    log: &mut OperationLog,
    doc: &mut editor_model::SceneDocument,
    apply: &dyn ApplyCommandFn,
) -> Result<ChangeSetHistoryReceipt, ProposalError> {
    if !direction.can_step(log) {
        return Err(ProposalError::InvalidInput(format!(
            "nothing to {}",
            direction.as_str()
        )));
    }
    // The guarded peek is `Some`: the group under traversal is the
    // consecutive run sharing this next entry's `change_id`.
    let target = direction.peek_change_id(log).unwrap_or_default();
    let base_revision = document_revision(doc);
    // TASK-408 provisional phase: the trial runs through the
    // journaling evaluator, so gallery effects never reach the
    // real store while the traversal is still discardable.
    let provisional = ProvisionalGalleryJournal::new(apply);
    let mut trial_log = log.clone();
    let mut trial_doc = doc.clone();
    let mut op_count = 0usize;
    loop {
        direction
            .step(&mut trial_log, &mut trial_doc, &provisional)
            .map_err(|e| history_error(direction, op_count, &target, e))?;
        op_count += 1;
        if direction.group_done(&trial_log, &target) {
            break;
        }
    }
    // Divergence guard: stepping the trialled group back in the
    // opposite direction must reproduce the document exactly as it
    // was before the traversal. Any later foreign edit the steps
    // blindly overwrote (e.g. a rename) breaks the round-trip and
    // refuses typed instead of silently erasing that edit. Steps
    // that fail here still name the original direction.
    let mut roundtrip_log = trial_log.clone();
    let mut roundtrip_doc = trial_doc.clone();
    // The round-trip is verification only: its gallery effects are
    // journaled into a throwaway journal and discarded (TASK-408).
    let roundtrip_provisional = ProvisionalGalleryJournal::new(apply);
    for step in 0..op_count {
        direction
            .opposite()
            .step(
                &mut roundtrip_log,
                &mut roundtrip_doc,
                &roundtrip_provisional,
            )
            .map_err(|e| history_error(direction, step, &target, e))?;
    }
    let expected_revision = document_revision(&roundtrip_doc);
    if expected_revision != base_revision {
        return Err(ProposalError::RevisionConflict {
            expected: expected_revision,
            actual: base_revision,
        });
    }
    // TASK-408 materialization: only the verified trial's journal
    // reaches the real store, pre-commit, with rollback of the
    // materialized prefix on failure (doc/log still untouched).
    materialize_gallery_ops(
        apply,
        &mut trial_doc,
        direction.as_str(),
        op_count,
        &target,
        &provisional.journaled(),
    )?;
    let new_revision = document_revision(&trial_doc);
    *doc = trial_doc;
    *log = trial_log;
    Ok(ChangeSetHistoryReceipt {
        change_id: target,
        op_count,
        base_revision,
        new_revision,
        document: doc.clone(),
    })
}

/// Undo one semantic unit — the consecutive group recorded under the
/// topmost `change_id` (a single entry when it carries none) — over
/// the existing `OperationLog` (TASK-264). The whole group is trialled
/// on clones of log and document first: if any inverse fails, or the
/// document has diverged from the group's recorded post-state (later
/// foreign edits on the same resources make the undo→redo round-trip
/// land on a different revision), the failure is typed
/// (`apply_failed` / `revision_conflict`) and neither `doc` nor `log`
/// is touched — no partial revert, no foreign history erased. Only a
/// fully verified trial commits — and only then do its journaled
/// gallery effects materialize against the real store, with prefix
/// rollback (or typed `ProposalError::RecoveryRequired`) on failure
/// (TASK-408).
fn undo_group(
    log: &mut OperationLog,
    doc: &mut editor_model::SceneDocument,
    apply: &dyn ApplyCommandFn,
) -> Result<ChangeSetHistoryReceipt, ProposalError> {
    traverse_history_group(HistoryDirection::Undo, log, doc, apply)
}

/// Redo one semantic unit — the consecutive group recorded under the
/// next `change_id` above the cursor — with the same trial-first,
/// all-or-nothing guarantees as [`undo_group`] (TASK-264): the trial
/// redo must round-trip (undo again) to the exact pre-redo document,
/// or the redo refuses typed with document and history untouched.
fn redo_group(
    log: &mut OperationLog,
    doc: &mut editor_model::SceneDocument,
    apply: &dyn ApplyCommandFn,
) -> Result<ChangeSetHistoryReceipt, ProposalError> {
    traverse_history_group(HistoryDirection::Redo, log, doc, apply)
}

/// Native transactional ChangeSet service: the pending book plus the
/// undo/redo log, over caller-held documents. Inherent methods and the
/// port trait delegate to the same cores, so the WASM bridge provably
/// runs the same code as the SDK.
pub struct ChangeSetService {
    pending: Mutex<BTreeMap<String, PendingChangeSet>>,
    log: Mutex<OperationLog>,
    /// Explicitly wired permission registries (TASK-278): the
    /// composition root hands the session's registries to the service
    /// by constructor. `None` keeps Plugin/Importer applies
    /// fail-closed, exactly as an unregistered port cell did.
    extension_registry:
        Option<std::sync::Arc<std::sync::Mutex<dyn editor_model::ports::ExtensionRegistryPort>>>,
    importer_registry:
        Option<std::sync::Arc<std::sync::Mutex<dyn editor_model::ports::ImporterRegistryPort>>>,
}

impl std::fmt::Debug for ChangeSetService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChangeSetService")
            .field("pending", &self.pending)
            .field("log", &self.log)
            .field("extension_registry_wired", &self.extension_registry.is_some())
            .field("importer_registry_wired", &self.importer_registry.is_some())
            .finish()
    }
}

impl Default for ChangeSetService {
    fn default() -> Self {
        Self {
            pending: Mutex::new(BTreeMap::new()),
            // `OperationLog::new()` — same budgets as `default()`
            // since TASK-433 aligned them (a derived Default formerly
            // retained nothing); spelled out here for clarity.
            log: Mutex::new(OperationLog::new()),
            extension_registry: None,
            importer_registry: None,
        }
    }
}

impl ChangeSetService {
    /// A service with an empty book and empty history and no wired
    /// permission registries (Plugin/Importer applies fail closed).
    pub fn new() -> Self {
        Self::default()
    }

    /// A service whose permission gates consult the explicitly wired
    /// registries (TASK-278 constructor injection: the composition
    /// root passes the session's extension/importer registry `Arc`s).
    pub fn new_with_registries(
        extension_registry: std::sync::Arc<
            std::sync::Mutex<dyn editor_model::ports::ExtensionRegistryPort>,
        >,
        importer_registry: std::sync::Arc<
            std::sync::Mutex<dyn editor_model::ports::ImporterRegistryPort>,
        >,
    ) -> Self {
        Self {
            extension_registry: Some(extension_registry),
            importer_registry: Some(importer_registry),
            ..Self::default()
        }
    }

    /// Propose a ChangeSet: guard + shape + CAS + selection + typed-op
    /// validation against `doc`, then store it in the pending book.
    /// The document is never mutated; a rejected proposal stores
    /// nothing. Duplicate ids are rejected typed.
    pub fn propose(
        &self,
        doc: &editor_model::SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        cs: &PendingChangeSet,
    ) -> Result<PendingChangeSetSummary, ProposalError> {
        require_guard(cs)?;
        cs.validate_against(doc, &ResolutionContext { catalog })?;
        // TASK-507: a rejected proposal stores nothing — gate before
        // the book insert below.
        ensure_public_proposal(cs)?;
        let mut pending = self.pending.lock().expect("change-set book mutex poisoned");
        if pending.contains_key(&cs.id) {
            return Err(ProposalError::DuplicateChangeSet(cs.id.clone()));
        }
        pending.insert(cs.id.clone(), cs.clone());
        Ok(PendingChangeSetSummary::from(cs))
    }

    /// Inspect one pending proposal by id (full payload, ops included).
    pub fn inspect(&self, change_id: &str) -> Option<PendingChangeSet> {
        self.pending
            .lock()
            .expect("change-set book mutex poisoned")
            .get(change_id)
            .cloned()
    }

    /// All pending proposals as summaries, in id order.
    pub fn list(&self) -> Vec<PendingChangeSetSummary> {
        self.pending
            .lock()
            .expect("change-set book mutex poisoned")
            .values()
            .map(PendingChangeSetSummary::from)
            .collect()
    }

    /// Preview a pending proposal on a clone of `doc` (discardable).
    /// Re-validates the proposal's stored guard against `doc` — a
    /// document that moved since proposing conflicts typed instead of
    /// previewing against the new state.
    pub fn preview(
        &self,
        doc: &editor_model::SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        change_id: &str,
        apply: &dyn ApplyCommandFn,
    ) -> Result<ChangeSetPreview, ProposalError> {
        let cs = self
            .inspect(change_id)
            .ok_or_else(|| ProposalError::UnknownChangeSet(change_id.to_string()))?;
        require_guard(&cs)?;
        // TASK-507: preview must not report a history-internal op as
        // applicable — gate before the trial apply.
        ensure_public_proposal(&cs)?;
        // TASK-408: preview is provisional evaluation — gallery
        // effects are journaled and discarded, never written.
        let provisional = ProvisionalGalleryJournal::new(apply);
        editor_model::pending_change_set::preview_change_set(
            doc,
            &cs,
            &ResolutionContext { catalog },
            &provisional,
        )
    }

    /// Apply a pending proposal atomically to `doc`: permission gate,
    /// then the model's trial-clone apply. On success the proposal
    /// leaves the book and each op is recorded in the undo log with its
    /// inverse and provenance; on any failure the document, the book
    /// and the log are all untouched (the proposal stays inspectable).
    pub fn apply(
        &self,
        doc: &mut editor_model::SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        change_id: &str,
        apply: &dyn ApplyCommandFn,
    ) -> Result<AppliedChangeSet, ProposalError> {
        let cs = self
            .inspect(change_id)
            .ok_or_else(|| ProposalError::UnknownChangeSet(change_id.to_string()))?;
        // The port apply is the one recording apply core: it checks
        // permissions and records the proposal in this service's log
        // (TASK-263), so session, port and store histories agree.
        // Recording cannot fail, so recording before the book removal
        // below keeps the two steps consistent.
        let applied = ChangeSetServicePort::apply_change_set(self, doc, catalog, &cs, apply)?;
        self.pending
            .lock()
            .expect("change-set book mutex poisoned")
            .remove(change_id);
        Ok(applied)
    }

    /// Reject a pending proposal: remove it from the book and nothing
    /// else. This method takes no document by design — rejecting cannot
    /// alter the original, publish candidates, or record history.
    /// Returns whether a proposal was actually pending.
    pub fn reject(&self, change_id: &str) -> bool {
        self.pending
            .lock()
            .expect("change-set book mutex poisoned")
            .remove(change_id)
            .is_some()
    }

    /// Record an already-applied proposal in this service's log
    /// (crate-internal recording core, TASK-263/288): the store-backed
    /// apply records through here only after its guarded save succeeds,
    /// so this log never claims an apply that did not persist.
    pub(crate) fn record_applied(&self, cs: &PendingChangeSet, applied: &AppliedChangeSet) {
        record_applied_proposal(
            &mut self.log.lock().expect("operation log mutex poisoned"),
            cs,
            applied,
        );
    }

    /// Snapshot of the recorded proposal history (per-op entries with
    /// provenance, in application order). Every apply path records
    /// through the same core, so snapshots from the session service,
    /// the port holder and `SceneService::change_set_history` are
    /// directly comparable (TASK-263).
    pub fn history(&self) -> OperationLog {
        self.log
            .lock()
            .expect("operation log mutex poisoned")
            .clone()
    }

    /// Undo the last applied *proposal* as one semantic unit
    /// (TASK-264): all of its ops revert in a single call, trialled
    /// atomically — a diverged document or a failing inverse refuses
    /// typed (`revision_conflict` / `apply_failed`) with `doc` and
    /// the history untouched. The receipt exposes the unit
    /// (`change_id`, `op_count`) and both revisions. Entries recorded
    /// without a proposal id undo singly.
    pub fn undo_change_set(
        &self,
        doc: &mut editor_model::SceneDocument,
        apply: &dyn ApplyCommandFn,
    ) -> Result<ChangeSetHistoryReceipt, ProposalError> {
        let mut log = self.log.lock().expect("operation log mutex poisoned");
        undo_group(&mut log, doc, apply)
    }

    /// Redo the last undone *proposal* as one semantic unit
    /// (TASK-264), with the same all-or-nothing guarantees as
    /// [`Self::undo_change_set`].
    pub fn redo_change_set(
        &self,
        doc: &mut editor_model::SceneDocument,
        apply: &dyn ApplyCommandFn,
    ) -> Result<ChangeSetHistoryReceipt, ProposalError> {
        let mut log = self.log.lock().expect("operation log mutex poisoned");
        redo_group(&mut log, doc, apply)
    }

    /// Undo the last applied *proposal* (all of its ops, newest entry
    /// first) over the existing `OperationLog` machinery (TASK-263);
    /// receipt-less form of [`Self::undo_change_set`] kept for
    /// existing callers.
    pub fn undo(
        &self,
        doc: &mut editor_model::SceneDocument,
        apply: &dyn ApplyCommandFn,
    ) -> Result<editor_model::SceneDocument, ProposalError> {
        self.undo_change_set(doc, apply)
            .map(|receipt| receipt.document)
    }

    /// Redo the last undone *proposal* (all of its ops, in order);
    /// receipt-less form of [`Self::redo_change_set`].
    pub fn redo(
        &self,
        doc: &mut editor_model::SceneDocument,
        apply: &dyn ApplyCommandFn,
    ) -> Result<editor_model::SceneDocument, ProposalError> {
        self.redo_change_set(doc, apply)
            .map(|receipt| receipt.document)
    }
}

impl ChangeSetServicePort for ChangeSetService {
    fn propose(
        &self,
        doc: &editor_model::SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        cs: &PendingChangeSet,
    ) -> Result<PendingChangeSetSummary, ProposalError> {
        // Stateless port form: validate and summarize only. Callers that
        // own a pending book (the GUI session map, or this service's
        // inherent book) store the proposal themselves after this check.
        require_guard(cs)?;
        cs.validate_against(doc, &ResolutionContext { catalog })?;
        // TASK-507: same public-admissibility gate as the book form.
        ensure_public_proposal(cs)?;
        Ok(PendingChangeSetSummary::from(cs))
    }

    fn preview_change_set(
        &self,
        doc: &editor_model::SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        cs: &PendingChangeSet,
        apply: &dyn ApplyCommandFn,
    ) -> Result<ChangeSetPreview, ProposalError> {
        require_guard(cs)?;
        // TASK-507: same public-admissibility gate as apply.
        ensure_public_proposal(cs)?;
        // TASK-408: provisional evaluation — gallery effects are
        // journaled and discarded here, never written to the store.
        let provisional = ProvisionalGalleryJournal::new(apply);
        editor_model::pending_change_set::preview_change_set(
            doc,
            cs,
            &ResolutionContext { catalog },
            &provisional,
        )
    }

    fn apply_change_set(
        &self,
        doc: &mut editor_model::SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        cs: &PendingChangeSet,
        apply: &dyn ApplyCommandFn,
    ) -> Result<AppliedChangeSet, ProposalError> {
        let applied = apply_core(
            doc,
            catalog,
            cs,
            apply,
            self.extension_registry.as_ref(),
            self.importer_registry.as_ref(),
        )?;
        // Record the proposal in this service's log (TASK-263): the
        // port is the GUI/WASM seam, so a consumer applying through
        // the port must not lose the proposal's history. On any
        // apply failure above, nothing is recorded.
        record_applied_proposal(
            &mut self.log.lock().expect("operation log mutex poisoned"),
            cs,
            &applied,
        );
        Ok(applied)
    }

    fn undo_change_set(
        &self,
        doc: &mut editor_model::SceneDocument,
        apply: &dyn ApplyCommandFn,
    ) -> Result<ChangeSetHistoryReceipt, ProposalError> {
        ChangeSetService::undo_change_set(self, doc, apply)
    }

    fn redo_change_set(
        &self,
        doc: &mut editor_model::SceneDocument,
        apply: &dyn ApplyCommandFn,
    ) -> Result<ChangeSetHistoryReceipt, ProposalError> {
        ChangeSetService::redo_change_set(self, doc, apply)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl SceneService {
    /// Preview a proposal against the scene stored at `path` (TASK-248
    /// SDK surface): reads the scene and catalog, validates the stored
    /// guard, previews on a clone. Read-only — the stored scene is
    /// never written, whoever wins or loses.
    pub fn preview_change_set_at(
        &self,
        path: &str,
        cs: &PendingChangeSet,
        apply: &dyn ApplyCommandFn,
    ) -> Result<ChangeSetPreview, ChangeSetStoreError> {
        let (_, doc) = self.read_scene(path)?;
        let catalog = self.load_catalog()?;
        // This instance's one service (TASK-288); preview is stateless
        // and records nothing either way.
        Ok(self
            .change_set_service
            .preview_change_set(&doc, catalog.as_ref(), cs, apply)?)
    }

    /// Apply a proposal atomically to the scene stored at `path`:
    /// propose-validation (guard/CAS/selection/permissions) and the
    /// atomic in-memory apply run against the parsed document, then the
    /// result is written back under the stored bytes' revision CAS —
    /// a writer that moved the scene in between wins, our write
    /// conflicts typed and the stored scene keeps the winner's bytes.
    /// Any proposal failure writes nothing. A gallery op the verified
    /// apply already materialized is rolled back when that guarded
    /// save refuses, so the store never describes a proposal that did
    /// not persist (TASK-418); if the rollback itself fails, the
    /// error is typed `ProposalError::RecoveryRequired` instead
    /// (message keeps `RECOVERY REQUIRED` verbatim).
    pub fn apply_change_set_at(
        &self,
        path: &str,
        cs: &PendingChangeSet,
        apply: &dyn ApplyCommandFn,
    ) -> Result<(SceneInfo, AppliedChangeSet), ChangeSetStoreError> {
        // TASK-375: a gallery scene-file op targeting the very scene
        // this call would save back over would clobber the created
        // file with the current document — refuse typed before any
        // apply or write.
        if let Ok(ops) = cs.typed_ops() {
            for op in &ops {
                let gallery_target = match op {
                    Command::CreateGallerySceneFile { target_path, .. }
                    | Command::RemoveGallerySceneFile { target_path, .. } => {
                        Some(target_path.as_str())
                    }
                    _ => None,
                };
                if gallery_target == Some(path) {
                    return Err(ProposalError::InvalidInput(format!(
                        "gallery scene-file op targets '{path}', the scene being saved; refusing to overwrite it with the current document"
                    ))
                    .into());
                }
            }
        }
        let (bytes, mut doc) = self.read_scene(path)?;
        let catalog = self.load_catalog()?;
        // Apply without recording (TASK-288): the one recording core
        // runs only after the guarded save below succeeds, into this
        // instance's one service log.
        let applied = apply_core(
            &mut doc,
            catalog.as_ref(),
            cs,
            apply,
            self.change_set_service.extension_registry.as_ref(),
            self.change_set_service.importer_registry.as_ref(),
        )?;
        match self.save(path, &doc, Some(&crate::adapters::filesystem::content_revision(&bytes))) {
            Ok(info) => {
                // Only a proposal whose guarded save succeeded enters the
                // history (TASK-263): a byte-CAS loser records nothing, so
                // the log never claims an apply that did not persist.
                self.change_set_service.record_applied(cs, &applied);
                Ok((info, applied))
            }
            Err(save_error) => {
                // TASK-418: the verified kernel apply already
                // materialized any gallery ops against the store.
                // The guarded save refused, so the proposal did not
                // persist — roll those effects back through their
                // recorded inverses before reporting the save error
                // verbatim. A rollback failure is the one case that
                // cannot stay coherent: say so explicitly instead of
                // hiding a divergent store behind the save error.
                // Compensate through the shared core (TASK-420):
                // gallery inverses newest-first, each attempted.
                let gallery_applied: Vec<(usize, &Command)> = applied
                    .ops
                    .iter()
                    .zip(applied.inverses.iter())
                    .enumerate()
                    .filter(|(_, (op, _))| is_gallery_scene_file_op(op))
                    .map(|(index, (_, inverse))| (index, inverse))
                    .collect();
                let failures = rollback_gallery_ops(apply, &mut doc, &gallery_applied);
                // The last failure in reverse replay order is the
                // divergent index this consumer has always named.
                let divergent_index = failures.last().map(|f| f.index).unwrap_or(0);
                let rollback_failures: Vec<String> = failures
                    .iter()
                    .map(|f| format!("'{}' (op {}): {}", f.target_path, f.index, f.error))
                    .collect();
                if rollback_failures.is_empty() {
                    Err(save_error.into())
                } else {
                    // TASK-421: typed recovery — `failures` already
                    // carry proposal op indices (the caller's index
                    // rule on this route); the message keeps the
                    // historical wording verbatim.
                    Err(ProposalError::RecoveryRequired {
                        index: divergent_index,
                        message: format!(
                            "apply of ChangeSet '{}' failed: guarded save refused ({save_error}); \
                             RECOVERY REQUIRED: gallery rollback failed for {} op(s) [{}]; \
                             stored scene and history untouched but the store may diverge — \
                             restore those paths manually",
                            cs.id,
                            rollback_failures.len(),
                            rollback_failures.join("; ")
                        ),
                        cause: save_error.to_string(),
                        divergent: failures,
                    }
                    .into())
                }
            }
        }
    }

    /// Snapshot of proposals applied through `apply_change_set_at`
    /// on this service instance, recorded only after each guarded
    /// save succeeded (TASK-263). Preview and reject never appear
    /// here. Entries are the same `OperationLog` records the session
    /// service and the GUI port produce for the same proposal;
    /// undo/redo themselves remain session-side. The log is the
    /// owned ChangeSet service's own (TASK-288) — one book, one log
    /// per `SceneService` instance.
    pub fn change_set_history(&self) -> OperationLog {
        self.change_set_service.history()
    }

    /// Reject a proposal against the scene at `path` (one-shot surface):
    /// the proposal's shape is validated (typed ops, authorized actor),
    /// then it is discarded without applying. Nothing is ever written —
    /// the receipt carries the stored scene's current revision so the
    /// caller can prove the original is byte-identical afterwards.
    pub fn reject_change_set_at(
        &self,
        path: &str,
        cs: &PendingChangeSet,
    ) -> Result<(SceneInfo, String), ChangeSetStoreError> {
        let (bytes, doc) = self.read_scene(path)?;
        cs.validate_shape()?;
        let info = Self::summary(path, &bytes, &doc);
        Ok((info, cs.id.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::InMemoryProjectStore;
    use editor_model::command::CommandError;
    use editor_model::ports::ProjectStore as _;
    use editor_model::semantic_selection::ObservedRevision;
    use std::sync::Arc;

    /// Test applier mirroring the production processor's gallery
    /// scene-file semantics over an in-memory store (the production
    /// processor lives in editor-bevy and cannot be depended on
    /// here; processor-level evidence is in editor-bevy's tests).
    /// This stub exists to prove the service-level undo/redo resync:
    /// without it, the round-trip verification would resurrect the
    /// file after a committed undo.
    struct GalleryStubApply {
        store: Arc<InMemoryProjectStore>,
    }

    impl ApplyCommandFn for GalleryStubApply {
        fn apply(
            &self,
            _doc: &mut editor_model::SceneDocument,
            cmd: &Command,
        ) -> Result<Command, CommandError> {
            let (entry_id, target_path, document, create) = match cmd {
                Command::CreateGallerySceneFile {
                    entry_id,
                    target_path,
                    document,
                } => (entry_id, target_path, document, true),
                Command::RemoveGallerySceneFile {
                    entry_id,
                    target_path,
                    document,
                } => (entry_id, target_path, document, false),
                _ => return Ok(Command::Noop {}),
            };
            let expected = crate::scene_service::canonical_scene_bytes(document);
            let inverse = if create {
                Command::RemoveGallerySceneFile {
                    entry_id: entry_id.clone(),
                    target_path: target_path.clone(),
                    document: document.clone(),
                }
            } else {
                Command::CreateGallerySceneFile {
                    entry_id: entry_id.clone(),
                    target_path: target_path.clone(),
                    document: document.clone(),
                }
            };
            let store_err = |e: editor_model::ports::StoreError| {
                CommandError::Other(format!("stub store error: {e}"))
            };
            if create {
                if self.store.exists(target_path).map_err(store_err)? {
                    let existing = self
                        .store
                        .read(target_path)
                        .map_err(store_err)?;
                    if existing != expected {
                        return Err(CommandError::InvalidArgument(
                            "collision".to_string(),
                        ));
                    }
                    return Ok(inverse);
                }
                self.store
                    .write(target_path, &expected, true)
                    .map_err(store_err)?;
            } else {
                if self.store.exists(target_path).map_err(store_err)? {
                    let existing = self
                        .store
                        .read(target_path)
                        .map_err(store_err)?;
                    if existing != expected {
                        return Err(CommandError::InvalidArgument(
                            "modified".to_string(),
                        ));
                    }
                    self.store.delete(target_path).map_err(store_err)?;
                }
            }
            Ok(inverse)
        }
    }

    fn gallery_proposal(
        doc: &editor_model::SceneDocument,
        gallery_doc: editor_model::SceneDocument,
    ) -> PendingChangeSet {
        let op = Command::CreateGallerySceneFile {
            entry_id: "gallery.composition-lab".to_string(),
            target_path: "scenes/composition-lab.scene.json".to_string(),
            document: gallery_doc,
        };
        PendingChangeSet {
            id: "cs-gallery-1".to_string(),
            origin: editor_model::transaction::ChangeOrigin::Human,
            actor: editor_model::Principal::User,
            rationale: "Instantiate gallery.composition-lab".to_string(),
            ops: vec![serde_json::to_value(&op).unwrap()],
            submitted_at_ms: 1,
            base_revision: Some(ObservedRevision::new(document_revision(doc))),
            selection: None,
        }
    }

    #[test]
    fn gallery_op_apply_undo_redo_through_service_leaves_no_residue() {
        let store = Arc::new(InMemoryProjectStore::new());
        let stub = GalleryStubApply {
            store: Arc::clone(&store),
        };
        let service = ChangeSetService::new();
        let mut doc = editor_model::SceneDocument {
            scene_id: "current".to_string(),
            name: "Current".to_string(),
            ..Default::default()
        };
        let gallery_doc = editor_model::SceneDocument {
            scene_id: "composition-lab".to_string(),
            name: "Composition Lab".to_string(),
            ..Default::default()
        };
        let cs = gallery_proposal(&doc, gallery_doc.clone());

        let applied = ChangeSetServicePort::apply_change_set(
            &service,
            &mut doc,
            None,
            &cs,
            &stub,
        )
        .expect("gallery op applies through the service CAS path");
        assert_eq!(applied.ops.len(), 1);
        assert!(matches!(
            applied.inverses[0],
            Command::RemoveGallerySceneFile { .. }
        ));
        let created = store
            .read("scenes/composition-lab.scene.json")
            .expect("artifact created");
        assert_eq!(
            created,
            crate::scene_service::canonical_scene_bytes(&gallery_doc)
        );

        // Undo as one semantic unit: the file must be gone even
        // though undo_group's verification round-trip temporarily
        // recreated it (the TASK-375 resync re-applies the inverse).
        let receipt = service
            .undo_change_set(&mut doc, &stub)
            .expect("group undo succeeds");
        assert_eq!(receipt.op_count, 1);
        assert!(
            !store.exists("scenes/composition-lab.scene.json").unwrap(),
            "undo leaves no residue file"
        );

        // Redo recreates byte-identically (same resync discipline).
        let receipt = service
            .redo_change_set(&mut doc, &stub)
            .expect("group redo succeeds");
        assert_eq!(receipt.op_count, 1);
        assert_eq!(
            store
                .read("scenes/composition-lab.scene.json")
                .expect("artifact recreated by redo"),
            created
        );
    }

    // ---- TASK-408: provisional vs materialization failure injection ----

    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    /// Mixed applier: document renames (injectable failure) plus the
    /// gallery stub store semantics.
    struct MixedApply {
        gallery: GalleryStubApply,
        fail_rename: AtomicBool,
    }

    impl ApplyCommandFn for MixedApply {
        fn apply(
            &self,
            doc: &mut editor_model::SceneDocument,
            cmd: &Command,
        ) -> Result<Command, CommandError> {
            match cmd {
                Command::RenameEntity {
                    entity_id,
                    new_name,
                    ..
                } => {
                    if self.fail_rename.load(Ordering::SeqCst) {
                        return Err(CommandError::Other("injected rename failure".to_string()));
                    }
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
                Command::CreateGallerySceneFile { .. } | Command::RemoveGallerySceneFile { .. } => {
                    self.gallery.apply(doc, cmd)
                }
                _ => Ok(Command::Noop {}),
            }
        }
    }

    /// Gallery applier with injectable failures: counts only the
    /// gallery calls that reach the real applier (apply-phase writes
    /// and TASK-408 materialization — never provisional trials) and
    /// fails the armed 1-based call numbers.
    struct FlakyGalleryApply {
        gallery: GalleryStubApply,
        calls: AtomicUsize,
        fail_on: std::sync::Mutex<Vec<usize>>,
    }

    impl FlakyGalleryApply {
        fn arm(&self, fail_on: &[usize]) {
            *self.fail_on.lock().unwrap() = fail_on.to_vec();
            self.calls.store(0, Ordering::SeqCst);
        }
    }

    impl ApplyCommandFn for FlakyGalleryApply {
        fn apply(
            &self,
            doc: &mut editor_model::SceneDocument,
            cmd: &Command,
        ) -> Result<Command, CommandError> {
            if is_gallery_scene_file_op(cmd) {
                let n = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
                if self.fail_on.lock().unwrap().contains(&n) {
                    return Err(CommandError::Other(format!(
                        "injected gallery failure on call {n}"
                    )));
                }
            }
            self.gallery.apply(doc, cmd)
        }
    }

    fn hero_doc() -> editor_model::SceneDocument {
        let mut doc = editor_model::SceneDocument {
            scene_id: "current".to_string(),
            name: "Current".to_string(),
            ..Default::default()
        };
        doc.entities.push(editor_model::document::Entity {
            id: editor_model::ids::StableId::new("hero"),
            local_id: editor_model::ids::LocalId::new("hero"),
            name: "Hero".to_string(),
            parent: None,
            components: vec![],
            extension_data: Default::default(),
        });
        doc
    }

    fn proposal_with(
        doc: &editor_model::SceneDocument,
        id: &str,
        ops: Vec<Command>,
    ) -> PendingChangeSet {
        PendingChangeSet {
            id: id.to_string(),
            origin: editor_model::transaction::ChangeOrigin::Human,
            actor: editor_model::Principal::User,
            rationale: "TASK-408 failure-injection proposal".to_string(),
            ops: ops
                .iter()
                .map(|c| serde_json::to_value(c).unwrap())
                .collect(),
            submitted_at_ms: 1,
            base_revision: Some(ObservedRevision::new(document_revision(doc))),
            selection: None,
        }
    }

    fn create_gallery(
        entry_id: &str,
        target_path: &str,
        document: editor_model::SceneDocument,
    ) -> Command {
        Command::CreateGallerySceneFile {
            entry_id: entry_id.to_string(),
            target_path: target_path.to_string(),
            document,
        }
    }

    fn rename_hero(new_name: &str) -> Command {
        Command::RenameEntity {
            entity_id: editor_model::ids::StableId::new("hero"),
            old_name: None,
            new_name: new_name.to_string(),
        }
    }

    fn doc_bytes(doc: &editor_model::SceneDocument) -> Vec<u8> {
        serde_json::to_vec(doc).unwrap()
    }

    fn assert_history_unchanged(before: &OperationLog, service: &ChangeSetService) {
        let after = service.history();
        assert_eq!(after.get_log().len(), before.get_log().len());
        assert_eq!(after.get_cursor(), before.get_cursor());
    }

    fn gallery_doc(scene_id: &str, name: &str) -> editor_model::SceneDocument {
        editor_model::SceneDocument {
            scene_id: scene_id.to_string(),
            name: name.to_string(),
            ..Default::default()
        }
    }

    /// TASK-507: a proposal carrying a history-internal restore op is
    /// rejected typed at every service entry — propose stores nothing,
    /// preview/apply never trial-apply it, document and history stay
    /// byte-identical — for a Human origin too (not only Plugin).
    #[test]
    fn proposal_with_history_internal_restore_rejected_everywhere() {
        let apply = GalleryStubApply {
            store: Arc::new(InMemoryProjectStore::new()),
        };
        let service = ChangeSetService::new();
        let mut doc = hero_doc();
        let cs = proposal_with(
            &doc,
            "cs-restore",
            vec![Command::RestoreComponent {
                entity_id: editor_model::ids::StableId::new("hero"),
                type_id: "editor.Sprite2D".into(),
                values: serde_json::json!({"asset": "fabricated.png"}),
                index: 0,
            }],
        );
        let before = doc_bytes(&doc);

        let err = service
            .propose(&doc, None, &cs)
            .expect_err("propose must reject a restore op");
        assert!(
            matches!(err, ProposalError::InvalidOperation { index: 0, .. }),
            "expected InvalidOperation at 0, got {err:?}"
        );
        assert!(
            format!("{err}").contains("RestoreComponent"),
            "rejection names the variant: {err}"
        );
        assert!(
            service.inspect("cs-restore").is_none(),
            "rejected proposal stores nothing in the book"
        );

        let err = ChangeSetServicePort::preview_change_set(&service, &doc, None, &cs, &apply)
            .expect_err("preview must reject a restore op");
        assert!(matches!(
            err,
            ProposalError::InvalidOperation { index: 0, .. }
        ));

        let err = ChangeSetServicePort::apply_change_set(&service, &mut doc, None, &cs, &apply)
            .expect_err("apply must reject a restore op");
        assert!(matches!(
            err,
            ProposalError::InvalidOperation { index: 0, .. }
        ));

        assert_eq!(
            doc_bytes(&doc),
            before,
            "document untouched by every rejection"
        );
        assert_history_unchanged(&OperationLog::new(), &service);
    }

    #[test]
    fn undo_trial_failure_after_gallery_journal_leaves_store_doc_and_log_untouched() {
        let store = Arc::new(InMemoryProjectStore::new());
        let mixed = MixedApply {
            gallery: GalleryStubApply {
                store: Arc::clone(&store),
            },
            fail_rename: AtomicBool::new(false),
        };
        let service = ChangeSetService::new();
        let mut doc = hero_doc();
        let cs = proposal_with(
            &doc,
            "cs-trial-fail",
            vec![
                rename_hero("Renamed"),
                create_gallery(
                    "gallery.composition-lab",
                    "scenes/composition-lab.scene.json",
                    gallery_doc("composition-lab", "Composition Lab"),
                ),
            ],
        );
        ChangeSetServicePort::apply_change_set(&service, &mut doc, None, &cs, &mixed)
            .expect("mixed proposal applies");
        let created = store.read("scenes/composition-lab.scene.json").unwrap();
        let before_bytes = doc_bytes(&doc);
        let before = service.history();

        // Undo executes the gallery inverse first (journaled), then
        // the rename inverse — which now fails injected.
        mixed.fail_rename.store(true, Ordering::SeqCst);
        let err = service
            .undo_change_set(&mut doc, &mixed)
            .expect_err("undo must refuse typed");
        assert!(
            matches!(err, ProposalError::ApplyFailed { .. }),
            "expected apply_failed, got {err:?}"
        );
        assert!(
            format!("{err:?}").contains("undo of ChangeSet 'cs-trial-fail' failed"),
            "error names the unit: {err:?}"
        );
        assert_eq!(
            store.read("scenes/composition-lab.scene.json").unwrap(),
            created,
            "provisional trial failure must not remove the gallery file"
        );
        assert_eq!(doc_bytes(&doc), before_bytes, "document untouched");
        assert_history_unchanged(&before, &service);
    }

    #[test]
    fn undo_divergence_after_gallery_journal_leaves_store_doc_and_log_untouched() {
        let store = Arc::new(InMemoryProjectStore::new());
        let mixed = MixedApply {
            gallery: GalleryStubApply {
                store: Arc::clone(&store),
            },
            fail_rename: AtomicBool::new(false),
        };
        let service = ChangeSetService::new();
        let mut doc = hero_doc();
        let cs = proposal_with(
            &doc,
            "cs-diverged",
            vec![
                rename_hero("Renamed"),
                create_gallery(
                    "gallery.composition-lab",
                    "scenes/composition-lab.scene.json",
                    gallery_doc("composition-lab", "Composition Lab"),
                ),
            ],
        );
        ChangeSetServicePort::apply_change_set(&service, &mut doc, None, &cs, &mixed)
            .expect("mixed proposal applies");
        let created = store.read("scenes/composition-lab.scene.json").unwrap();
        // Foreign edit on the same resource, outside the log.
        doc.entities[0].name = "Foreign".to_string();
        let before_bytes = doc_bytes(&doc);
        let before = service.history();

        let err = service
            .undo_change_set(&mut doc, &mixed)
            .expect_err("diverged undo must refuse typed");
        assert!(
            matches!(err, ProposalError::RevisionConflict { .. }),
            "expected revision_conflict, got {err:?}"
        );
        assert_eq!(
            store.read("scenes/composition-lab.scene.json").unwrap(),
            created,
            "divergence refusal must not touch the gallery file"
        );
        assert_eq!(doc_bytes(&doc), before_bytes, "foreign edit preserved");
        assert_history_unchanged(&before, &service);
    }

    /// TASK-409: the shared traversal guards redo exactly as undo —
    /// a foreign edit after the undo makes the redo round-trip land
    /// elsewhere and refuses typed, touching nothing.
    #[test]
    fn redo_divergence_after_undo_leaves_store_doc_and_log_untouched() {
        let store = Arc::new(InMemoryProjectStore::new());
        let mixed = MixedApply {
            gallery: GalleryStubApply {
                store: Arc::clone(&store),
            },
            fail_rename: AtomicBool::new(false),
        };
        let service = ChangeSetService::new();
        let mut doc = hero_doc();
        let cs = proposal_with(
            &doc,
            "cs-redo-diverged",
            vec![
                rename_hero("Renamed"),
                create_gallery(
                    "gallery.composition-lab",
                    "scenes/composition-lab.scene.json",
                    gallery_doc("composition-lab", "Composition Lab"),
                ),
            ],
        );
        ChangeSetServicePort::apply_change_set(&service, &mut doc, None, &cs, &mixed)
            .expect("mixed proposal applies");
        service
            .undo_change_set(&mut doc, &mixed)
            .expect("clean undo succeeds before the foreign edit");
        assert!(!store.exists("scenes/composition-lab.scene.json").unwrap());
        // Foreign edit on the same resource, outside the log.
        doc.entities[0].name = "Foreign".to_string();
        let before_bytes = doc_bytes(&doc);
        let before = service.history();

        let err = service
            .redo_change_set(&mut doc, &mixed)
            .expect_err("diverged redo must refuse typed");
        assert!(
            matches!(err, ProposalError::RevisionConflict { .. }),
            "expected revision_conflict, got {err:?}"
        );
        assert!(
            !store.exists("scenes/composition-lab.scene.json").unwrap(),
            "divergence refusal must not create the gallery file"
        );
        assert_eq!(doc_bytes(&doc), before_bytes, "foreign edit preserved");
        assert_history_unchanged(&before, &service);
    }

    fn two_gallery_setup() -> (
        Arc<InMemoryProjectStore>,
        FlakyGalleryApply,
        ChangeSetService,
        editor_model::SceneDocument,
        Vec<u8>,
        Vec<u8>,
    ) {
        let store = Arc::new(InMemoryProjectStore::new());
        let flaky = FlakyGalleryApply {
            gallery: GalleryStubApply {
                store: Arc::clone(&store),
            },
            calls: AtomicUsize::new(0),
            fail_on: std::sync::Mutex::new(Vec::new()),
        };
        let service = ChangeSetService::new();
        let mut doc = hero_doc();
        let cs = proposal_with(
            &doc,
            "cs-two-gallery",
            vec![
                create_gallery("gallery.a", "scenes/a.scene.json", gallery_doc("a", "A")),
                create_gallery("gallery.b", "scenes/b.scene.json", gallery_doc("b", "B")),
            ],
        );
        ChangeSetServicePort::apply_change_set(&service, &mut doc, None, &cs, &flaky)
            .expect("two-gallery proposal applies");
        let bytes_a = store.read("scenes/a.scene.json").unwrap();
        let bytes_b = store.read("scenes/b.scene.json").unwrap();
        (store, flaky, service, doc, bytes_a, bytes_b)
    }

    #[test]
    fn undo_materialization_failure_rolls_back_prefix_and_stays_coherent() {
        let (store, flaky, service, mut doc, bytes_a, bytes_b) = two_gallery_setup();
        let before_bytes = doc_bytes(&doc);
        let before = service.history();

        // Undo materializes newest-first: remove B (call 1, ok),
        // remove A (call 2, injected failure) -> roll back B.
        flaky.arm(&[2]);
        let err = service
            .undo_change_set(&mut doc, &flaky)
            .expect_err("materialization failure must refuse typed");
        assert!(
            matches!(err, ProposalError::ApplyFailed { .. }),
            "expected apply_failed, got {err:?}"
        );
        let rendered = format!("{err:?}");
        assert!(rendered.contains("materialization"), "{rendered}");
        assert!(
            rendered.contains("rolled back 1 gallery op(s)"),
            "{rendered}"
        );
        assert_eq!(store.read("scenes/a.scene.json").unwrap(), bytes_a);
        assert_eq!(
            store.read("scenes/b.scene.json").unwrap(),
            bytes_b,
            "rolled-back prefix restores B byte-identically"
        );
        assert_eq!(doc_bytes(&doc), before_bytes, "document untouched");
        assert_history_unchanged(&before, &service);
    }

    #[test]
    fn undo_materialization_rollback_failure_reports_recovery_required() {
        let (store, flaky, service, mut doc, bytes_a, _bytes_b) = two_gallery_setup();
        let before_bytes = doc_bytes(&doc);
        let before = service.history();

        // Call 2 = remove A fails; call 3 = rollback create B fails.
        flaky.arm(&[2, 3]);
        let err = service
            .undo_change_set(&mut doc, &flaky)
            .expect_err("materialization failure must refuse typed");
        match &err {
            ProposalError::RecoveryRequired {
                index,
                message,
                cause,
                divergent,
            } => {
                assert_eq!(*index, 2, "trialled op count, as before");
                assert!(message.contains("RECOVERY REQUIRED"), "{message}");
                assert_eq!(cause, "injected gallery failure on call 2");
                assert_eq!(divergent.len(), 1);
                assert_eq!(divergent[0].index, 0, "journal position of B");
                assert_eq!(divergent[0].target_path, "scenes/b.scene.json");
                assert_eq!(divergent[0].error, "injected gallery failure on call 3");
            }
            other => panic!("expected RecoveryRequired, got {other:?}"),
        }
        assert!(err.recovery_required());
        assert_eq!(err.code().as_str(), "apply_failed");
        assert_eq!(
            err.error_object()["divergent_resources"][0]["target_path"],
            "scenes/b.scene.json"
        );
        let rendered = format!("{err:?}");
        assert!(
            rendered.contains("RECOVERY REQUIRED"),
            "rollback failure must be explicit: {rendered}"
        );
        assert!(
            !store.exists("scenes/b.scene.json").unwrap(),
            "B stays removed: the divergent path the error names"
        );
        assert_eq!(store.read("scenes/a.scene.json").unwrap(), bytes_a);
        assert_eq!(doc_bytes(&doc), before_bytes, "document untouched");
        assert_history_unchanged(&before, &service);
    }

    #[test]
    fn redo_materialization_failure_stays_coherent_and_retry_succeeds() {
        let store = Arc::new(InMemoryProjectStore::new());
        let flaky = FlakyGalleryApply {
            gallery: GalleryStubApply {
                store: Arc::clone(&store),
            },
            calls: AtomicUsize::new(0),
            fail_on: std::sync::Mutex::new(Vec::new()),
        };
        let service = ChangeSetService::new();
        let mut doc = hero_doc();
        let cs = proposal_with(
            &doc,
            "cs-redo-gallery",
            vec![create_gallery(
                "gallery.composition-lab",
                "scenes/composition-lab.scene.json",
                gallery_doc("composition-lab", "Composition Lab"),
            )],
        );
        ChangeSetServicePort::apply_change_set(&service, &mut doc, None, &cs, &flaky)
            .expect("gallery proposal applies");
        let created = store.read("scenes/composition-lab.scene.json").unwrap();
        service
            .undo_change_set(&mut doc, &flaky)
            .expect("undo succeeds");
        assert!(!store.exists("scenes/composition-lab.scene.json").unwrap());
        let before_bytes = doc_bytes(&doc);
        let before = service.history();

        flaky.arm(&[1]);
        let err = service
            .redo_change_set(&mut doc, &flaky)
            .expect_err("redo materialization must refuse typed");
        assert!(
            matches!(err, ProposalError::ApplyFailed { .. }),
            "expected apply_failed, got {err:?}"
        );
        let rendered = format!("{err:?}");
        assert!(rendered.contains("materialization"), "{rendered}");
        assert!(
            rendered.contains("rolled back 0 gallery op(s)"),
            "{rendered}"
        );
        assert!(
            !store.exists("scenes/composition-lab.scene.json").unwrap(),
            "failed redo creates nothing"
        );
        assert_eq!(doc_bytes(&doc), before_bytes, "document untouched");
        assert_history_unchanged(&before, &service);

        // The refusal is retryable: disarm and the same redo commits.
        flaky.arm(&[]);
        service
            .redo_change_set(&mut doc, &flaky)
            .expect("redo retry succeeds");
        assert_eq!(
            store.read("scenes/composition-lab.scene.json").unwrap(),
            created
        );
    }

    #[test]
    fn preview_gallery_proposal_writes_nothing_to_the_store() {
        let store = Arc::new(InMemoryProjectStore::new());
        let stub = GalleryStubApply {
            store: Arc::clone(&store),
        };
        let service = ChangeSetService::new();
        let mut doc = hero_doc();
        let cs = gallery_proposal(&doc, gallery_doc("composition-lab", "Composition Lab"));
        service.propose(&doc, None, &cs).expect("proposes");

        let preview = service
            .preview(&doc, None, &cs.id, &stub)
            .expect("service preview succeeds");
        assert!(
            !store.exists("scenes/composition-lab.scene.json").unwrap(),
            "preview must not create the gallery file"
        );
        assert!(matches!(
            preview.inverses[0],
            Command::RemoveGallerySceneFile { .. }
        ));

        let port_preview =
            ChangeSetServicePort::preview_change_set(&service, &doc, None, &cs, &stub)
                .expect("port preview succeeds");
        assert!(
            !store.exists("scenes/composition-lab.scene.json").unwrap(),
            "port preview must not create the gallery file"
        );
        assert!(matches!(
            port_preview.inverses[0],
            Command::RemoveGallerySceneFile { .. }
        ));
        // The applied doc is still the pre-proposal one.
        let _ = &mut doc;
    }

    // ---- TASK-418: apply-route gallery isolation ----

    fn rename_ghost() -> Command {
        Command::RenameEntity {
            entity_id: editor_model::ids::StableId::new("ghost"),
            old_name: None,
            new_name: "Nope".to_string(),
        }
    }

    #[test]
    fn apply_failure_after_gallery_op_leaves_store_doc_history_and_book_untouched() {
        // Before TASK-418 the create ran against the real store
        // during the kernel's clone trial, so the failing rename
        // left an orphan file the document/history never described.
        let store = Arc::new(InMemoryProjectStore::new());
        let mixed = MixedApply {
            gallery: GalleryStubApply {
                store: Arc::clone(&store),
            },
            fail_rename: AtomicBool::new(false),
        };
        let service = ChangeSetService::new();
        let mut doc = hero_doc();
        let cs = proposal_with(
            &doc,
            "cs-apply-trial-fail",
            vec![
                create_gallery(
                    "gallery.composition-lab",
                    "scenes/composition-lab.scene.json",
                    gallery_doc("composition-lab", "Composition Lab"),
                ),
                rename_ghost(),
            ],
        );
        service.propose(&doc, None, &cs).expect("proposes");
        let before_bytes = doc_bytes(&doc);

        let err = service
            .apply(&mut doc, None, "cs-apply-trial-fail", &mixed)
            .expect_err("ghost rename must fail the apply");
        match &err {
            ProposalError::ApplyFailed { index, message } => {
                assert_eq!(*index, 1);
                assert!(
                    !message.contains("materialization"),
                    "provisional failure keeps its exact cause: {message}"
                );
            }
            other => panic!("expected ApplyFailed at 1, got {other:?}"),
        }
        assert_eq!(err.code().as_str(), "apply_failed");
        assert!(
            !store.exists("scenes/composition-lab.scene.json").unwrap(),
            "provisional gallery effect must never reach the store"
        );
        assert_eq!(doc_bytes(&doc), before_bytes, "document untouched");
        assert_eq!(service.history().get_log_size(), 0, "failed apply records nothing");
        assert!(
            service.inspect("cs-apply-trial-fail").is_some(),
            "failed proposal stays pending for inspection/retry"
        );
    }

    #[test]
    fn apply_materialization_failure_rolls_back_prefix_and_retry_succeeds() {
        let store = Arc::new(InMemoryProjectStore::new());
        let flaky = FlakyGalleryApply {
            gallery: GalleryStubApply {
                store: Arc::clone(&store),
            },
            calls: AtomicUsize::new(0),
            fail_on: std::sync::Mutex::new(Vec::new()),
        };
        let service = ChangeSetService::new();
        let mut doc = hero_doc();
        let cs = proposal_with(
            &doc,
            "cs-apply-materialize-fail",
            vec![
                create_gallery("gallery.a", "scenes/a.scene.json", gallery_doc("a", "A")),
                create_gallery("gallery.b", "scenes/b.scene.json", gallery_doc("b", "B")),
            ],
        );
        service.propose(&doc, None, &cs).expect("proposes");
        let before_bytes = doc_bytes(&doc);

        // Materialization: call 1 creates A, call 2 (create B) fails
        // injected; call 3 rolls A back.
        flaky.arm(&[2]);
        let err = service
            .apply(&mut doc, None, "cs-apply-materialize-fail", &flaky)
            .expect_err("materialization failure must refuse typed");
        match &err {
            ProposalError::ApplyFailed { index, message } => {
                assert_eq!(*index, 1, "the failing gallery op names its own index");
                assert!(message.contains("materialization"), "{message}");
                assert!(message.contains("rolled back 1 gallery op(s)"), "{message}");
            }
            other => panic!("expected ApplyFailed at 1, got {other:?}"),
        }
        assert!(!store.exists("scenes/a.scene.json").unwrap(), "prefix rolled back");
        assert!(!store.exists("scenes/b.scene.json").unwrap(), "failed op created nothing");
        assert_eq!(doc_bytes(&doc), before_bytes, "document untouched");
        assert_eq!(service.history().get_log_size(), 0, "failed apply records nothing");
        assert!(service.inspect("cs-apply-materialize-fail").is_some());

        // The refusal is retryable as one group: disarm and the same
        // proposal applies whole, recording both ops under its id.
        flaky.arm(&[]);
        let applied = service
            .apply(&mut doc, None, "cs-apply-materialize-fail", &flaky)
            .expect("retry applies the whole group");
        assert_eq!(applied.ops.len(), 2);
        assert!(store.exists("scenes/a.scene.json").unwrap());
        assert!(store.exists("scenes/b.scene.json").unwrap());
        let history = service.history();
        assert_eq!(history.get_log_size(), 2);
        assert!(history
            .get_log()
            .iter()
            .all(|e| e.change_id.as_deref() == Some("cs-apply-materialize-fail")));
        assert!(service.inspect("cs-apply-materialize-fail").is_none());
    }

    #[test]
    fn apply_materialization_rollback_failure_reports_recovery_required() {
        let store = Arc::new(InMemoryProjectStore::new());
        let flaky = FlakyGalleryApply {
            gallery: GalleryStubApply {
                store: Arc::clone(&store),
            },
            calls: AtomicUsize::new(0),
            fail_on: std::sync::Mutex::new(Vec::new()),
        };
        let service = ChangeSetService::new();
        let mut doc = hero_doc();
        let cs = proposal_with(
            &doc,
            "cs-apply-recovery",
            vec![
                create_gallery("gallery.a", "scenes/a.scene.json", gallery_doc("a", "A")),
                create_gallery("gallery.b", "scenes/b.scene.json", gallery_doc("b", "B")),
            ],
        );
        service.propose(&doc, None, &cs).expect("proposes");
        let before_bytes = doc_bytes(&doc);

        // Call 2 = create B fails; call 3 = rollback remove A fails.
        flaky.arm(&[2, 3]);
        let err = service
            .apply(&mut doc, None, "cs-apply-recovery", &flaky)
            .expect_err("materialization failure must refuse typed");
        match &err {
            ProposalError::RecoveryRequired {
                index,
                message,
                cause,
                divergent,
            } => {
                assert_eq!(*index, 1);
                // Verbatim public text kept; decision is typed.
                assert!(message.contains("RECOVERY REQUIRED"), "{message}");
                assert!(message.contains("'scenes/a.scene.json'"), "{message}");
                assert_eq!(cause, "injected gallery failure on call 2");
                assert_eq!(divergent.len(), 1);
                assert_eq!(divergent[0].index, 0, "proposal index of divergent op A");
                assert_eq!(divergent[0].target_path, "scenes/a.scene.json");
                assert_eq!(divergent[0].error, "injected gallery failure on call 3");
            }
            other => panic!("expected RecoveryRequired at 1, got {other:?}"),
        }
        assert!(err.recovery_required());
        assert_eq!(err.code().as_str(), "apply_failed");
        assert_eq!(err.error_object()["recovery_required"], true);
        assert_eq!(
            err.error_object()["divergent_resources"][0]["target_path"],
            "scenes/a.scene.json"
        );
        assert!(
            store.exists("scenes/a.scene.json").unwrap(),
            "A stays created: the divergent path the error names"
        );
        assert!(!store.exists("scenes/b.scene.json").unwrap());
        assert_eq!(doc_bytes(&doc), before_bytes, "document untouched");
        assert_eq!(service.history().get_log_size(), 0, "history untouched");
        assert!(service.inspect("cs-apply-recovery").is_some());
    }
}
