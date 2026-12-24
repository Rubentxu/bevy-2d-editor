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
//!   leaves the document, the stored scene and the undo log untouched,
//!   and the proposal stays pending for inspection/retry. Success
//!   records the proposal in the `OperationLog` behind undo/redo and
//!   removes it from the book.
//!
//! One recording core serves every surface (TASK-263): the session
//! service, the [`ChangeSetServicePort`] (GUI/WASM seam) and the
//! store-backed native apply all funnel through
//! `record_applied_proposal`, so an applied proposal is never lost
//! from history on any path. Preview and reject never record and
//! never write. Undo/redo span the whole proposal: entries recorded
//! for one proposal share its `change_id`, and one undo reverts the
//! entire group (redo reapplies it).
//!
//! The stored file write (native `apply_change_set_at`) is additionally
//! CAS-guarded across processes by the stored bytes' revision
//! (`SceneService::save` with the expected revision), the same
//! two-stage guard as the rig service (TASK-260): model revision for
//! the proposal, byte revision for the write.

use std::collections::BTreeMap;
use std::sync::Mutex;

use editor_model::PendingChangeSet;
use editor_model::PendingChangeSetSummary;
use editor_model::command::{Command, CommandEnvelope, CommandMetadata};
use editor_model::operation_log::{ApplyCommandFn, OperationLog};
use editor_model::ports::ChangeSetServicePort;
use editor_model::scene_asset_catalog::SceneAssetCatalog;
use editor_model::semantic_selection::ResolutionContext;
use editor_model::{AppliedChangeSet, ChangeSetPreview, ProposalError};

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
    pub fn code(&self) -> &'static str {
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
fn check_permissions(cs: &PendingChangeSet, ops: &[Command]) -> Result<(), ProposalError> {
    use editor_model::transaction::KernelError;
    let principal = match editor_model::Principal::parse(&cs.actor) {
        Ok(p) => p,
        Err(e) => {
            return Err(ProposalError::InvalidActor {
                origin: cs.origin.clone(),
                actor: cs.actor.clone(),
                reason: e.to_string(),
            });
        }
    };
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
            extension: cs.actor.clone(),
            area: "permission".to_string(),
            scope_needed: "registry grant".to_string(),
            scope_granted: other.to_string(),
        },
    };
    match cs.origin.as_str() {
        "Plugin" => {
            let resources =
                crate::transaction::derive_resources_from_commands(ops).map_err(|e| {
                    ProposalError::PermissionDenied {
                        extension: cs.actor.clone(),
                        area: "Commands".to_string(),
                        scope_needed: "sanctioned command mapping".to_string(),
                        scope_granted: e.to_string(),
                    }
                })?;
            crate::transaction::check_plugin_permission(&principal, &resources).map_err(denied)
        }
        "Importer" => {
            crate::transaction::check_importer_permission(&principal).map_err(denied)
        }
        _ => Ok(()),
    }
}

/// The one apply core behind every surface: guard, model validation
/// (stored base CAS + selection), permissions, then the model's atomic
/// trial-clone apply. On error the document is untouched.
fn apply_core(
    doc: &mut editor_model::SceneDocument,
    catalog: Option<&SceneAssetCatalog>,
    cs: &PendingChangeSet,
    apply: &dyn ApplyCommandFn,
) -> Result<AppliedChangeSet, ProposalError> {
    require_guard(cs)?;
    let ctx = ResolutionContext { catalog };
    cs.validate_against(doc, &ctx)?;
    let ops = cs.typed_ops()?;
    check_permissions(cs, &ops)?;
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

/// Native transactional ChangeSet service: the pending book plus the
/// undo/redo log, over caller-held documents. Inherent methods and the
/// port trait delegate to the same cores, so the WASM bridge provably
/// runs the same code as the SDK.
#[derive(Debug)]
pub struct ChangeSetService {
    pending: Mutex<BTreeMap<String, PendingChangeSet>>,
    log: Mutex<OperationLog>,
}

impl Default for ChangeSetService {
    fn default() -> Self {
        Self {
            pending: Mutex::new(BTreeMap::new()),
            // `OperationLog::new()` (not `default()`, whose max_size is 0
            // and would evict every recorded entry).
            log: Mutex::new(OperationLog::new()),
        }
    }
}

impl ChangeSetService {
    /// A service with an empty book and empty history.
    pub fn new() -> Self {
        Self::default()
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
        let mut pending = self
            .pending
            .lock()
            .expect("change-set book mutex poisoned");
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
        editor_model::pending_change_set::preview_change_set(
            doc,
            &cs,
            &ResolutionContext { catalog },
            apply,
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

    /// Undo the last applied *proposal* (all of its ops, newest entry
    /// first) over the existing `OperationLog` machinery (TASK-263).
    /// Entries recorded without a proposal id undo singly. Errors are
    /// typed and leave `doc` as the log reports.
    pub fn undo(
        &self,
        doc: &mut editor_model::SceneDocument,
        apply: &dyn ApplyCommandFn,
    ) -> Result<editor_model::SceneDocument, ProposalError> {
        let mut log = self.log.lock().expect("operation log mutex poisoned");
        let target = if log.can_undo() {
            log.get_log()[log.get_cursor() as usize].change_id.clone()
        } else {
            None
        };
        loop {
            log.undo(doc, apply)
                .map_err(|e| ProposalError::InvalidInput(format!("undo failed: {e}")))?;
            let group_done = match &target {
                None => true,
                Some(id) => {
                    !log.can_undo()
                        || log.get_log()[log.get_cursor() as usize].change_id.as_ref() != Some(id)
                }
            };
            if group_done {
                break;
            }
        }
        Ok(doc.clone())
    }

    /// Redo the last undone *proposal* (all of its ops, in order).
    pub fn redo(
        &self,
        doc: &mut editor_model::SceneDocument,
        apply: &dyn ApplyCommandFn,
    ) -> Result<editor_model::SceneDocument, ProposalError> {
        let mut log = self.log.lock().expect("operation log mutex poisoned");
        let target = if log.can_redo() {
            log.get_log()[(log.get_cursor() + 1) as usize].change_id.clone()
        } else {
            None
        };
        loop {
            log.redo(doc, apply)
                .map_err(|e| ProposalError::InvalidInput(format!("redo failed: {e}")))?;
            let group_done = match &target {
                None => true,
                Some(id) => {
                    !log.can_redo()
                        || log.get_log()[(log.get_cursor() + 1) as usize]
                            .change_id
                            .as_ref()
                            != Some(id)
                }
            };
            if group_done {
                break;
            }
        }
        Ok(doc.clone())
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
        editor_model::pending_change_set::preview_change_set(
            doc,
            cs,
            &ResolutionContext { catalog },
            apply,
        )
    }

    fn apply_change_set(
        &self,
        doc: &mut editor_model::SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        cs: &PendingChangeSet,
        apply: &dyn ApplyCommandFn,
    ) -> Result<AppliedChangeSet, ProposalError> {
        let applied = apply_core(doc, catalog, cs, apply)?;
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
    ) -> Result<ChangeSetPreview, ChangeSetStoreError> {
        let (_, doc) = self.read_scene(path)?;
        let catalog = self.load_catalog()?;
        let service = ChangeSetService::new();
        let apply = editor_bevy::operation_log::ProcessorApply;
        Ok(service.preview_change_set(&doc, catalog.as_ref(), cs, &apply)?)
    }

    /// Apply a proposal atomically to the scene stored at `path`:
    /// propose-validation (guard/CAS/selection/permissions) and the
    /// atomic in-memory apply run against the parsed document, then the
    /// result is written back under the stored bytes' revision CAS —
    /// a writer that moved the scene in between wins, our write
    /// conflicts typed and the stored scene keeps the winner's bytes.
    /// Any proposal failure writes nothing.
    pub fn apply_change_set_at(
        &self,
        path: &str,
        cs: &PendingChangeSet,
    ) -> Result<(SceneInfo, AppliedChangeSet), ChangeSetStoreError> {
        let (bytes, mut doc) = self.read_scene(path)?;
        let catalog = self.load_catalog()?;
        let service = ChangeSetService::new();
        let apply = editor_bevy::operation_log::ProcessorApply;
        let applied = service.apply_change_set(&mut doc, catalog.as_ref(), cs, &apply)?;
        let info = self.save(path, &doc, Some(&crate::adapters::filesystem::content_revision(&bytes)))?;
        // Only a proposal whose guarded save succeeded enters the
        // history (TASK-263): a byte-CAS loser records nothing, so
        // the log never claims an apply that did not persist.
        record_applied_proposal(
            &mut self
                .change_set_log
                .lock()
                .expect("change-set history mutex poisoned"),
            cs,
            &applied,
        );
        Ok((info, applied))
    }

    /// Snapshot of proposals applied through `apply_change_set_at`
    /// on this service instance, recorded only after each guarded
    /// save succeeded (TASK-263). Preview and reject never appear
    /// here. Entries are the same `OperationLog` records the session
    /// service and the GUI port produce for the same proposal;
    /// undo/redo themselves remain session-side.
    pub fn change_set_history(&self) -> OperationLog {
        self.change_set_log
            .lock()
            .expect("change-set history mutex poisoned")
            .clone()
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
