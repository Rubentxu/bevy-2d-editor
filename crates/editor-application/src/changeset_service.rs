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
//! entire group (redo reapplies it). Group undo/redo trial on clones
//! first and verify the document has not diverged from the group's
//! recorded state (TASK-264): a refused undo/redo fails typed and
//! leaves both the document and the history untouched.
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

/// The one apply core behind every surface: guard, model validation
/// (stored base CAS + selection), permissions, then the model's atomic
/// trial-clone apply. On error the document is untouched.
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

/// Map one failed trial step of a group undo/redo to its typed error:
/// nothing-to-undo/redo stays `invalid_input`; a failing inverse or
/// forward is `apply_failed` at the step's index (execution order),
/// naming the semantic unit it belonged to.
fn history_error(
    action: &str,
    index: usize,
    change_id: &Option<String>,
    error: OperationLogError,
) -> ProposalError {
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

/// Whether an op's effect lives outside the document (TASK-375
/// gallery scene-file ops create/remove a project-store file).
/// Document ops are pure under the trial-clone machinery below; a
/// store-effect op is not — the round-trip verification redo/undo
/// would resurrect/remove its file after the winning trial undo/redo
/// already settled it. [`resync_gallery_ops`] re-applies exactly the
/// gallery commands of the winning trial, pre-commit, so the file
/// state and the committed log agree. The ops themselves are
/// idempotent and fingerprint-guarded in the processor, so the
/// re-application is safe (and a no-op when trials left the file
/// already in the committed state).
fn is_gallery_scene_file_op(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::CreateGallerySceneFile { .. } | Command::RemoveGallerySceneFile { .. }
    )
}

/// Re-apply the gallery scene-file commands of a verified history
/// trial against the trial document (which the ops ignore), so the
/// store ends in the state the committed log will claim. Runs before
/// the trial doc/log are assigned over the caller's: a failure here
/// refuses typed with doc and log untouched, and the store left by
/// the verification round-trip is the pre-undo/pre-redo state.
fn resync_gallery_ops(
    apply: &dyn ApplyCommandFn,
    trial_doc: &mut editor_model::SceneDocument,
    action: &str,
    index: usize,
    change_id: &Option<String>,
    commands: &[Command],
) -> Result<(), ProposalError> {
    for cmd in commands.iter().filter(|c| is_gallery_scene_file_op(c)) {
        apply.apply(trial_doc, cmd).map_err(|e| {
            history_error(
                action,
                index,
                change_id,
                OperationLogError::CommandFailed(e),
            )
        })?;
    }
    Ok(())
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
/// fully verified trial commits.
fn undo_group(
    log: &mut OperationLog,
    doc: &mut editor_model::SceneDocument,
    apply: &dyn ApplyCommandFn,
) -> Result<ChangeSetHistoryReceipt, ProposalError> {
    if !log.can_undo() {
        return Err(ProposalError::InvalidInput("nothing to undo".to_string()));
    }
    let target = log.get_log()[log.get_cursor() as usize].change_id.clone();
    // TASK-375: snapshot the group's inverses (execution order,
    // newest first) before trialling, for the pre-commit gallery
    // resync below.
    let gallery_inverses: Vec<Command> = {
        let entries = log.get_log();
        let cursor = log.get_cursor() as usize;
        let mut segment: Vec<Command> = Vec::new();
        let mut idx = cursor + 1;
        while idx > 0 {
            let entry = &entries[idx - 1];
            if target.is_some() && entry.change_id != target {
                break;
            }
            segment.push(entry.inverse.clone());
            idx -= 1;
            if target.is_none() {
                break;
            }
        }
        segment
    };
    let base_revision = document_revision(doc);
    let mut trial_log = log.clone();
    let mut trial_doc = doc.clone();
    let mut op_count = 0usize;
    loop {
        trial_log
            .undo(&mut trial_doc, apply)
            .map_err(|e| history_error("undo", op_count, &target, e))?;
        op_count += 1;
        let group_done = match &target {
            None => true,
            Some(id) => {
                !trial_log.can_undo()
                    || trial_log.get_log()[trial_log.get_cursor() as usize]
                        .change_id
                        .as_ref()
                        != Some(id)
            }
        };
        if group_done {
            break;
        }
    }
    // Divergence guard: redoing the trialled group must reproduce the
    // document exactly as it was before the undo attempt. Any later
    // foreign edit the inverses blindly overwrote (e.g. a rename)
    // breaks the round-trip and refuses typed instead of silently
    // erasing that edit.
    let mut roundtrip_log = trial_log.clone();
    let mut roundtrip_doc = trial_doc.clone();
    for step in 0..op_count {
        roundtrip_log
            .redo(&mut roundtrip_doc, apply)
            .map_err(|e| history_error("undo", step, &target, e))?;
    }
    let expected_revision = document_revision(&roundtrip_doc);
    if expected_revision != base_revision {
        return Err(ProposalError::RevisionConflict {
            expected: expected_revision,
            actual: base_revision,
        });
    }
    // TASK-375: the round-trip redo above recreated any gallery file
    // the trial undo removed; re-apply the winning inverses so the
    // committed state (undone) matches the store. Pre-commit: a
    // failure refuses with doc/log untouched.
    resync_gallery_ops(
        apply,
        &mut trial_doc,
        "undo",
        op_count,
        &target,
        &gallery_inverses,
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
    if !log.can_redo() {
        return Err(ProposalError::InvalidInput("nothing to redo".to_string()));
    }
    let target = log.get_log()[(log.get_cursor() + 1) as usize].change_id.clone();
    // TASK-375: snapshot the group's forwards (execution order) for
    // the pre-commit gallery resync below.
    let gallery_forwards: Vec<Command> = {
        let entries = log.get_log();
        let mut segment: Vec<Command> = Vec::new();
        let mut idx = (log.get_cursor() + 1) as usize;
        while idx < entries.len() {
            let entry = &entries[idx];
            if target.is_some() && entry.change_id != target {
                break;
            }
            segment.push(entry.forward.clone());
            idx += 1;
            if target.is_none() {
                break;
            }
        }
        segment
    };
    let base_revision = document_revision(doc);
    let mut trial_log = log.clone();
    let mut trial_doc = doc.clone();
    let mut op_count = 0usize;
    loop {
        trial_log
            .redo(&mut trial_doc, apply)
            .map_err(|e| history_error("redo", op_count, &target, e))?;
        op_count += 1;
        let group_done = match &target {
            None => true,
            Some(id) => {
                !trial_log.can_redo()
                    || trial_log.get_log()[(trial_log.get_cursor() + 1) as usize]
                        .change_id
                        .as_ref()
                        != Some(id)
            }
        };
        if group_done {
            break;
        }
    }
    let mut roundtrip_log = trial_log.clone();
    let mut roundtrip_doc = trial_doc.clone();
    for step in 0..op_count {
        roundtrip_log
            .undo(&mut roundtrip_doc, apply)
            .map_err(|e| history_error("redo", step, &target, e))?;
    }
    let expected_revision = document_revision(&roundtrip_doc);
    if expected_revision != base_revision {
        return Err(ProposalError::RevisionConflict {
            expected: expected_revision,
            actual: base_revision,
        });
    }
    // TASK-375: mirror of the undo resync — the round-trip undo
    // above removed any gallery file the trial redo created;
    // re-apply the winning forwards pre-commit so the committed
    // state (redone) matches the store.
    resync_gallery_ops(
        apply,
        &mut trial_doc,
        "redo",
        op_count,
        &target,
        &gallery_forwards,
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
            // `OperationLog::new()` (not `default()`, whose max_size is 0
            // and would evict every recorded entry).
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
        self.undo_change_set(doc, apply).map(|receipt| receipt.document)
    }

    /// Redo the last undone *proposal* (all of its ops, in order);
    /// receipt-less form of [`Self::redo_change_set`].
    pub fn redo(
        &self,
        doc: &mut editor_model::SceneDocument,
        apply: &dyn ApplyCommandFn,
    ) -> Result<editor_model::SceneDocument, ProposalError> {
        self.redo_change_set(doc, apply).map(|receipt| receipt.document)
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
    /// Any proposal failure writes nothing.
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
        let info = self.save(path, &doc, Some(&crate::adapters::filesystem::content_revision(&bytes)))?;
        // Only a proposal whose guarded save succeeded enters the
        // history (TASK-263): a byte-CAS loser records nothing, so
        // the log never claims an apply that did not persist.
        self.change_set_service.record_applied(cs, &applied);
        Ok((info, applied))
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
                    .write(target_path, &expected, false)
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
}
