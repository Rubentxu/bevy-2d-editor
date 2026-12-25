//! Pending ChangeSet types for the ChangeWorkbench UI (ADR-0039), evolved
//! into the transactional proposal contract (TASK-248).
//!
//! These are pure data types — no domain logic beyond validation, preview
//! and atomic application over a cloned document, no WASM, no thread-local
//! state. Stored in `EditorSession` in `editor-application`.
//!
//! ## Transactional contract (TASK-248)
//!
//! A [`PendingChangeSet`] is a *proposal*: typed operations
//! ([`crate::command::Command`], carried as JSON at the WASM/TS boundary
//! and parsed fail-closed by [`PendingChangeSet::typed_ops`]) plus the
//! revision the proposer actually observed
//! ([`PendingChangeSet::base_revision`], stamped from the selection/read
//! the proposer made — TASK-247 [`Selection`](crate::semantic_selection::Selection)
//! refs carry the same token) and, optionally, that selection itself.
//!
//! - **Propose/inspect/reject** never mutate a document: validation is a
//!   pure check ([`PendingChangeSet::validate_against`]), rejection is
//!   dropping the proposal (services own that removal; there is no apply
//!   path on the reject side and nothing is published by it).
//! - **Preview** ([`preview_change_set`]) applies the typed ops to a
//!   *clone* of the document and returns the clone, the inverses and a
//!   [`ChangeSetDiff`] computed from base vs preview. The original
//!   document is borrowed immutably, so a discarded preview cannot touch
//!   the project by construction.
//! - **Apply** ([`apply_change_set`]) is atomic: the same trial run on a
//!   clone must succeed completely before the cloned result is assigned
//!   over the caller's document. A revision conflict, an invalid op or a
//!   mid-sequence apply failure leaves the document byte-identical.
//! - The base revision is the one stored in the proposal (the observed
//!   one). Validation compares it against the document's *current*
//!   revision and fails typed on mismatch — it never re-stamps it at
//!   apply time, so a stale proposal conflicts instead of silently
//!   rebasing onto whatever the document became.
//!
//! Legacy proposals (pre-TASK-248 JSON without `base_revision` /
//! `selection`) still deserialize (`#[serde(default)]`): their apply path
//! is the existing ChangeWorkbench approval flow, which does not call
//! this module's transactional functions. The transactional service
//! (`editor_application::ChangeSetService`) requires the guarded shape
//! for the proposals it accepts through the transactional path.
//!
//! ## Single proposal kernel (TASK-288)
//!
//! This module is the *only* proposal contract: every surface proposes,
//! previews, authorizes and applies [`PendingChangeSet`] values through
//! the one service book (`editor_application::ChangeSetService`, one
//! instance per session). [`crate::transaction::ChangeSet`] /
//! [`crate::transaction::TransactionKernel`] are demoted to internal
//! apply mechanics (preflight/apply/rollback over an
//! [`Applier`](crate::transaction::Applier)) with no proposal surface of
//! their own; [`PendingChangeSet::to_kernel_change_set`] is the one
//! adapter from a proposal onto that applicator. The single legacy
//! exception to principal shape validation — the Rust-internal
//! apply-back pair — survives only inside that adapter function
//! (`is_runtime_apply_back_adapter` below), isolated and documented
//! there instead of leaking into the general contract.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;

use crate::command::Command;
use crate::document::SceneDocument;
use crate::error_code::ErrorCode;
use crate::ids::StableId;
use crate::operation_log::ApplyCommandFn;
use crate::principal::Principal;
use crate::semantic_selection::{
    ObservedRevision, ResolutionContext, Selection, SelectionError, document_revision,
    resolve_selection,
};
use crate::transaction::{ChangeOrigin, ChangeSet};

/// A pending ChangeSet stored while awaiting user approval in the ChangeWorkbench.
///
/// The ops are stored as `serde_json::Value` to decouple the WASM boundary from
/// the concrete `SceneCommand` type; [`Self::typed_ops`] is the fail-closed
/// parse into the typed [`Command`] operation list every transactional
/// consumer uses.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingChangeSet {
    /// Unique change-set identifier.
    pub id: String,
    /// Where the change originated (typed, TASK-338; serializes as its
    /// canonical name, e.g. `"Human"`).
    pub origin: ChangeOrigin,
    /// Who authored this change (typed authorship, TASK-338; serializes
    /// as the historical principal wire, e.g. `"user"`, `"agent:foo"`).
    /// Unrecognized legacy wires load as [`Principal::Unknown`] with the
    /// raw preserved and are rejected by [`Self::validate_shape`].
    pub actor: Principal,
    /// Human-readable rationale.
    pub rationale: String,
    /// Operations in this ChangeSet, stored as JSON to decouple WASM boundary.
    pub ops: Vec<serde_json::Value>,
    /// When this ChangeSet was submitted (Unix ms).
    pub submitted_at_ms: u64,
    /// Document revision the proposer observed when building this proposal
    /// (stamped from the read/selection it was built against). `None` is a
    /// legacy unguarded proposal; the transactional functions validate it
    /// when present and the transactional service requires it. Serialized
    /// as the bare revision string (transparent [`ObservedRevision`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_revision: Option<ObservedRevision>,
    /// Selection snapshot this proposal was built against, when any. Its
    /// refs carry their own observed revisions (TASK-247) and are
    /// re-resolved at validation time; a stale ref fails typed before any
    /// operation is considered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<Selection>,
}

/// Summary of a pending ChangeSet returned to the frontend.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingChangeSetSummary {
    /// Change-set ID.
    pub id: String,
    /// Where the change originated (typed, TASK-338).
    pub origin: ChangeOrigin,
    /// Who authored this change (typed authorship, TASK-338).
    pub actor: Principal,
    /// Rationale description.
    pub rationale: String,
    /// Number of operations in this ChangeSet.
    pub op_count: usize,
    /// When submitted (Unix ms).
    pub submitted_at_ms: u64,
    /// Observed base revision (`""` expect-absent never occurs for a
    /// document revision; absent only on legacy proposals).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_revision: Option<String>,
}

impl From<&PendingChangeSet> for PendingChangeSetSummary {
    fn from(cs: &PendingChangeSet) -> Self {
        Self {
            id: cs.id.clone(),
            origin: cs.origin.clone(),
            actor: cs.actor.clone(),
            rationale: cs.rationale.clone(),
            op_count: cs.ops.len(),
            submitted_at_ms: cs.submitted_at_ms,
            base_revision: cs.base_revision.as_ref().map(|r| r.as_str().to_string()),
        }
    }
}


/// Internal adapter for the single legacy exception to principal shape
/// validation (TASK-288): the Rust-internal apply-back producer stores
/// `("RuntimeApplyBack", "runtime:apply-back")` directly (its actor is not
/// a [`Principal`] and carries no extension/importer standing). This pair
/// is the *only* shape exception in the proposal contract; it is isolated
/// here so no general path special-cases it. Mirrors the WASM submit
/// seam's `validate_pending_principal`.
fn is_runtime_apply_back_adapter(origin: &ChangeOrigin, actor: &Principal) -> bool {
    *origin == ChangeOrigin::RuntimeApplyBack
        && matches!(actor, Principal::Unknown(raw) if raw == "runtime:apply-back")
}

impl PendingChangeSet {
    /// Parse every op as a typed scene [`Command`], fail-closed at the
    /// first malformed index. Importer asset ops (`AssetCommand` JSON)
    /// deliberately do not parse here: they travel the existing importer
    /// approval lane, not the scene-document transactional path.
    pub fn typed_ops(&self) -> Result<Vec<Command>, ProposalError> {
        let mut out = Vec::with_capacity(self.ops.len());
        for (index, op) in self.ops.iter().enumerate() {
            let command: Command = serde_json::from_value(op.clone()).map_err(|e| {
                ProposalError::InvalidOperation {
                    index,
                    message: format!("op {index} is not a typed scene Command: {e}"),
                }
            })?;
            out.push(command);
        }
        Ok(out)
    }

    /// Adapt this proposal onto the internal transaction applicator
    /// (TASK-288): the one conversion from the proposal contract onto
    /// [`ChangeSet`] for `TransactionKernel` apply mechanics. Identity,
    /// typed origin, actor and rationale carry over and the typed ops
    /// keep proposal order (no dependency edges are declared, so the
    /// kernel applies in insertion order). Shape is validated first —
    /// an unknown origin or a malformed op fails typed
    /// ([`ProposalError`]) instead of producing a kernel set. The
    /// kernel set starts `ApprovalPolicy::Auto`: authorization
    /// (guard, CAS, permissions) is the proposal service's decision,
    /// already made before a caller reaches for the applicator.
    pub fn to_kernel_change_set(&self) -> Result<ChangeSet<Command>, ProposalError> {
        self.validate_shape()?;
        let mut kernel = ChangeSet::new(
            self.id.clone(),
            self.origin.clone(),
            self.actor.clone(),
            self.rationale.clone(),
        );
        for op in self.typed_ops()? {
            kernel.push_op(op);
        }
        Ok(kernel)
    }

    /// Structural validation that needs no document: non-empty id, at
    /// least one op, every op a typed [`Command`], and the `(origin,
    /// actor)` pair agreeing through the one strict parser
    /// (typed kind agreement via [`Principal::matches_origin`], TASK-338;
    /// TASK-22's table) — a declared `Human`
    /// change-set carrying `extension:<id>` (or a `Plugin` one carrying
    /// `"user"`) is rejected here before it can be proposed, previewed
    /// or applied. Shape only: parsing does not authenticate the caller
    /// (see `editor_model::principal` module docs); registry standing
    /// (plugin/importer permissions) is the application service's check
    /// at apply time.
    pub fn validate_shape(&self) -> Result<(), ProposalError> {
        if self.id.is_empty() {
            return Err(ProposalError::InvalidInput(
                "ChangeSet id must be non-empty".to_string(),
            ));
        }
        if self.ops.is_empty() {
            return Err(ProposalError::InvalidInput(
                "ChangeSet must have at least one operation".to_string(),
            ));
        }
        // Typed agreement (TASK-338): the origin derives from the
        // principal's kind — a declared `Human` carrying
        // `extension:<id>`, an `Unknown` origin, or an `Unknown` actor
        // (any unrecognized legacy wire) never agree, except the single
        // isolated apply-back adapter pair documented above.
        if !is_runtime_apply_back_adapter(&self.origin, &self.actor)
            && !self.actor.matches_origin(&self.origin)
        {
            let reason = if self.actor.is_unknown() {
                format!("unknown principal wire {:?}", self.actor.to_wire())
            } else {
                format!(
                    "principal {} does not match origin {}",
                    self.actor.kind(),
                    self.origin.name()
                )
            };
            return Err(ProposalError::InvalidActor {
                origin: self.origin.name().to_string(),
                actor: self.actor.to_wire(),
                reason,
            });
        }
        self.typed_ops()?;
        Ok(())
    }

    /// Validate this proposal against `doc` (plus `ctx` for asset-typed
    /// selection refs): shape first, then the stored base revision CAS
    /// (`expected` is the proposer's observed revision, `actual` the
    /// document's current one — never re-stamped), then the selection
    /// snapshot must still resolve. Pure: `doc` is borrowed, nothing is
    /// mutated, and a failure resolves/applies nothing.
    pub fn validate_against(
        &self,
        doc: &SceneDocument,
        ctx: &ResolutionContext,
    ) -> Result<(), ProposalError> {
        self.validate_shape()?;
        if let Some(base) = &self.base_revision {
            let actual = document_revision(doc);
            if base.as_option().as_deref() != Some(actual.as_str()) {
                return Err(ProposalError::RevisionConflict {
                    expected: base.as_str().to_string(),
                    actual,
                });
            }
        }
        if let Some(selection) = &self.selection {
            resolve_selection(doc, ctx, selection).map_err(ProposalError::Selection)?;
        }
        Ok(())
    }
}

/// Structured proposal errors. The headline variant is
/// [`Self::RevisionConflict`]: the proposal's stored base revision no
/// longer matches the document, so nothing is previewed or applied and
/// the caller must re-observe and re-propose (never silently rebase).
/// [`Self::code`] / [`Self::error_object`] are the stable machine-readable
/// contract every surface exposes (same shape as `SelectionError`).
#[derive(Debug, Error, Clone, PartialEq)]
pub enum ProposalError {
    /// Stored base revision ≠ current document revision. Nothing was
    /// previewed, applied or mutated.
    #[error("proposal revision conflict: expected base {expected}, actual {actual}; refusing to apply stale proposal")]
    RevisionConflict {
        /// Revision the proposer observed (`""` = expect absent).
        expected: String,
        /// Document revision currently stored.
        actual: String,
    },
    /// The `(origin, actor)` pair fails the strict principal parse or the
    /// kind-agreement check (TASK-22). Rejected before any document work.
    #[error("invalid actor {actor:?} for origin {origin:?}: {reason}")]
    InvalidActor {
        /// Declared wire origin.
        origin: String,
        /// Declared wire actor.
        actor: String,
        /// Why the pair was rejected.
        reason: String,
    },
    /// Registry permission denied at apply time (plugin/importer gate),
    /// mirroring `KernelError::PermissionDenied`'s fields.
    #[error("permission denied for '{extension}': {area} requires {scope_needed}, granted {scope_granted}")]
    PermissionDenied {
        /// Principal wire string that was denied.
        extension: String,
        /// Permission area that was denied.
        area: String,
        /// Scope that was required.
        scope_needed: String,
        /// Scope that was granted (or "none").
        scope_granted: String,
    },
    /// The proposal's selection snapshot no longer resolves (stale ref,
    /// unknown target, …), forwarded verbatim from the selection contract.
    #[error(transparent)]
    Selection(#[from] SelectionError),
    /// An op is not a typed scene [`Command`] (index + serde cause).
    #[error("{message}")]
    InvalidOperation {
        /// Zero-based op index that failed to parse.
        index: usize,
        /// Human-readable cause.
        message: String,
    },
    /// A typed op failed to apply against the (cloned) document at
    /// `index`. The original document is untouched.
    #[error("apply failed at op {index}: {message}")]
    ApplyFailed {
        /// Zero-based op index that failed.
        index: usize,
        /// Applier's cause.
        message: String,
    },
    /// No proposal with that id exists in the service's book.
    #[error("unknown ChangeSet '{0}'")]
    UnknownChangeSet(String),
    /// A proposal with that id is already pending.
    #[error("duplicate ChangeSet '{0}'")]
    DuplicateChangeSet(String),
    /// Structurally malformed input (empty id, no ops, unknown origin).
    #[error("invalid proposal input: {0}")]
    InvalidInput(String),
}

impl ProposalError {
    /// Stable machine-readable code shared by every surface. Selection
    /// failures keep the selection contract's own code.
    pub fn code(&self) -> ErrorCode {
        match self {
            ProposalError::RevisionConflict { .. } => ErrorCode::RevisionConflict,
            ProposalError::InvalidActor { .. } => ErrorCode::InvalidActor,
            ProposalError::PermissionDenied { .. } => ErrorCode::PermissionDenied,
            ProposalError::Selection(e) => e.code(),
            ProposalError::InvalidOperation { .. } => ErrorCode::InvalidOperation,
            ProposalError::ApplyFailed { .. } => ErrorCode::ApplyFailed,
            ProposalError::UnknownChangeSet(_) => ErrorCode::UnknownChangeSet,
            ProposalError::DuplicateChangeSet(_) => ErrorCode::DuplicateChangeSet,
            ProposalError::InvalidInput(_) => ErrorCode::InvalidInput,
        }
    }

    /// Human-readable message, identical on every surface.
    pub fn message(&self) -> String {
        match self {
            ProposalError::RevisionConflict { expected, actual } => format!(
                "proposal revision conflict: expected base {}, actual {}; refusing to apply stale proposal",
                if expected.is_empty() { "<absent>" } else { expected },
                actual
            ),
            ProposalError::Selection(e) => e.message(),
            other => other.to_string(),
        }
    }

    /// The shared `error` object: `{code, message}` plus typed detail
    /// fields. Selection failures forward the selection contract's object
    /// verbatim. Surfaces wrap it unchanged.
    pub fn error_object(&self) -> Value {
        match self {
            ProposalError::Selection(e) => return e.error_object(),
            _ => {}
        }
        let mut error = json!({ "code": self.code().as_str(), "message": self.message() });
        match self {
            ProposalError::RevisionConflict { expected, actual } => {
                error["expected_revision"] = json!(expected);
                error["actual_revision"] = json!(actual);
            }
            ProposalError::InvalidActor { origin, actor, reason } => {
                error["origin"] = json!(origin);
                error["actor"] = json!(actor);
                error["reason"] = json!(reason);
            }
            ProposalError::PermissionDenied {
                extension,
                area,
                scope_needed,
                scope_granted,
            } => {
                error["extension"] = json!(extension);
                error["area"] = json!(area);
                error["scope_needed"] = json!(scope_needed);
                error["scope_granted"] = json!(scope_granted);
            }
            ProposalError::InvalidOperation { index, message } => {
                error["index"] = json!(index);
                error["reason"] = json!(message);
            }
            ProposalError::ApplyFailed { index, message } => {
                error["index"] = json!(index);
                error["reason"] = json!(message);
            }
            ProposalError::UnknownChangeSet(id) | ProposalError::DuplicateChangeSet(id) => {
                error["change_set"] = json!(id);
            }
            _ => {}
        }
        error
    }
}

/// Inspectable diff between a base document and its preview/applied
/// result, by stable identity: entities and scene instances present only
/// in the preview are `added`, only in the base are `removed`, and
/// present in both with different serialized content are `modified`.
/// Order follows document order (base order for removed/modified,
/// preview order for added) so responses are deterministic.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ChangeSetDiff {
    /// Entities created by the proposal.
    pub added_entities: Vec<StableId>,
    /// Entities deleted by the proposal.
    pub removed_entities: Vec<StableId>,
    /// Entities whose content changed.
    pub modified_entities: Vec<StableId>,
    /// Scene instances created by the proposal.
    pub added_instances: Vec<StableId>,
    /// Scene instances deleted by the proposal.
    pub removed_instances: Vec<StableId>,
    /// Scene instances whose content changed.
    pub modified_instances: Vec<StableId>,
}

impl ChangeSetDiff {
    /// Whether the diff describes any change at all.
    pub fn is_empty(&self) -> bool {
        self.added_entities.is_empty()
            && self.removed_entities.is_empty()
            && self.modified_entities.is_empty()
            && self.added_instances.is_empty()
            && self.removed_instances.is_empty()
            && self.modified_instances.is_empty()
    }
}

/// Compute the [`ChangeSetDiff`] between `base` and `preview`.
pub fn diff_documents(base: &SceneDocument, preview: &SceneDocument) -> ChangeSetDiff {
    fn entity_value(doc: &SceneDocument, id: &StableId) -> Option<Value> {
        doc.entities
            .iter()
            .find(|e| &e.id == id)
            .map(|e| serde_json::to_value(e).unwrap_or(Value::Null))
    }
    let mut diff = ChangeSetDiff::default();
    for entity in &preview.entities {
        match entity_value(base, &entity.id) {
            None => diff.added_entities.push(entity.id.clone()),
            Some(before) => {
                let after = serde_json::to_value(entity).unwrap_or(Value::Null);
                if before != after {
                    diff.modified_entities.push(entity.id.clone());
                }
            }
        }
    }
    for entity in &base.entities {
        if entity_value(preview, &entity.id).is_none() {
            diff.removed_entities.push(entity.id.clone());
        }
    }
    for (id, instance) in &preview.instances {
        match base.instances.get(id) {
            None => diff.added_instances.push(id.clone()),
            Some(before) => {
                let before_v = serde_json::to_value(before).unwrap_or(Value::Null);
                let after_v = serde_json::to_value(instance).unwrap_or(Value::Null);
                if before_v != after_v {
                    diff.modified_instances.push(id.clone());
                }
            }
        }
    }
    for id in base.instances.keys() {
        if !preview.instances.contains_key(id) {
            diff.removed_instances.push(id.clone());
        }
    }
    diff
}

/// A discarded-by-default preview: the cloned document after applying
/// every typed op, the per-op inverses (application order, aligned with
/// [`PendingChangeSet::typed_ops`]), the inspectable [`ChangeSetDiff`]
/// and both revisions. Building one never mutates the source document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangeSetPreview {
    /// Proposal this preview belongs to.
    pub change_id: String,
    /// Document revision the proposal was validated against (its stored
    /// base revision when it carries one).
    pub base_revision: String,
    /// Revision of `preview` (SHA-256 of its canonical JSON).
    pub preview_revision: String,
    /// Base-vs-preview diff.
    pub diff: ChangeSetDiff,
    /// The preview document (a clone — discarding it changes nothing).
    pub preview: SceneDocument,
    /// Inverse of each op, in application order.
    pub inverses: Vec<Command>,
}

/// Result of an atomic [`apply_change_set`]: the typed forwards that were
/// applied, their inverses (application order), the diff and both
/// revisions — everything an `OperationLog` needs to record undo/redo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppliedChangeSet {
    /// Proposal that was applied.
    pub change_id: String,
    /// Document revision before the apply.
    pub base_revision: String,
    /// Document revision after the apply.
    pub new_revision: String,
    /// Base-vs-applied diff.
    pub diff: ChangeSetDiff,
    /// Typed ops that were applied, in order.
    pub ops: Vec<Command>,
    /// Inverse of each op, in application order (aligned with `ops`).
    pub inverses: Vec<Command>,
}

/// Result of undoing or redoing one applied proposal as a semantic
/// unit (TASK-264): the whole consecutive group recorded under one
/// `change_id` reverts/reapplies in a single user operation. The
/// receipt exposes that unit — `change_id` (`None` for a single
/// ungrouped log entry) and `op_count`, the number of ops reverted
/// or reapplied — alongside both revisions and the resulting
/// document, mirroring [`AppliedChangeSet`] on the apply path.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangeSetHistoryReceipt {
    /// Proposal whose ops were undone/redone (`None` = single entry
    /// recorded without a proposal id).
    pub change_id: Option<String>,
    /// Number of ops reverted (undo) or reapplied (redo).
    pub op_count: usize,
    /// Document revision before the undo/redo.
    pub base_revision: String,
    /// Document revision after the undo/redo.
    pub new_revision: String,
    /// The document after the undo/redo.
    pub document: SceneDocument,
}

/// Preview a proposal against `doc`: validate (shape, stored base
/// revision CAS, selection resolution), then apply every typed op to a
/// **clone** through `apply`. `doc` is borrowed immutably — the preview
/// is discardable and cannot touch the project. Any failure (conflict,
/// malformed op, mid-sequence apply error) returns the typed
/// [`ProposalError`] and produces no preview.
pub fn preview_change_set(
    doc: &SceneDocument,
    cs: &PendingChangeSet,
    ctx: &ResolutionContext,
    apply: &dyn ApplyCommandFn,
) -> Result<ChangeSetPreview, ProposalError> {
    cs.validate_against(doc, ctx)?;
    let ops = cs.typed_ops()?;
    let mut preview = doc.clone();
    let mut inverses = Vec::with_capacity(ops.len());
    for (index, op) in ops.iter().enumerate() {
        let inverse = apply.apply(&mut preview, op).map_err(|e| {
            ProposalError::ApplyFailed {
                index,
                message: e.to_string(),
            }
        })?;
        inverses.push(inverse);
    }
    Ok(ChangeSetPreview {
        change_id: cs.id.clone(),
        base_revision: document_revision(doc),
        preview_revision: document_revision(&preview),
        diff: diff_documents(doc, &preview),
        preview,
        inverses,
    })
}

/// Apply a proposal atomically: run [`preview_change_set`] on a clone
/// and only assign the result over `doc` when the whole sequence
/// succeeds. On any failure `doc` is left untouched (the trial clone is
/// discarded). The stored base revision is validated, never re-stamped:
/// a document that moved since the proposal was built conflicts typed.
pub fn apply_change_set(
    doc: &mut SceneDocument,
    cs: &PendingChangeSet,
    ctx: &ResolutionContext,
    apply: &dyn ApplyCommandFn,
) -> Result<AppliedChangeSet, ProposalError> {
    let preview = preview_change_set(doc, cs, ctx, apply)?;
    let ops = cs.typed_ops()?;
    let applied = AppliedChangeSet {
        change_id: preview.change_id.clone(),
        base_revision: preview.base_revision.clone(),
        new_revision: preview.preview_revision.clone(),
        diff: preview.diff.clone(),
        ops,
        inverses: preview.inverses.clone(),
    };
    *doc = preview.preview;
    Ok(applied)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::CommandError;
    use crate::document::Entity;
    use crate::ids::LocalId;
    use crate::semantic_selection::SemanticRef;
    use std::collections::BTreeMap;

    /// Test-only applier for the create/delete/rename subset (mirrors the
    /// `operation_log` test stub pattern; production application is the
    /// Bevy processor behind `ProcessorApply`).
    struct StubApply;

    impl ApplyCommandFn for StubApply {
        fn apply(&self, doc: &mut SceneDocument, cmd: &Command) -> Result<Command, CommandError> {
            match cmd {
                Command::CreateEntity { id, name, components } => {
                    if doc.entities.iter().any(|e| &e.id == id) {
                        return Err(CommandError::DuplicateId(id.clone()));
                    }
                    doc.entities.push(Entity {
                        id: id.clone(),
                        local_id: LocalId::new(id.as_str()),
                        name: name.clone(),
                        parent: None,
                        components: components.clone(),
                        extension_data: BTreeMap::new(),
                    });
                    Ok(Command::DeleteEntity { id: id.clone() })
                }
                Command::DeleteEntity { id } => {
                    let pos = doc
                        .entities
                        .iter()
                        .position(|e| &e.id == id)
                        .ok_or_else(|| CommandError::EntityNotFound(id.clone()))?;
                    let removed = doc.entities.remove(pos);
                    Ok(Command::CreateEntity {
                        id: id.clone(),
                        name: removed.name,
                        components: removed.components,
                    })
                }
                Command::RenameEntity { entity_id, new_name, .. } => {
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

    fn doc_with_hero() -> SceneDocument {
        let mut doc = SceneDocument::default();
        doc.entities.push(Entity {
            id: StableId::new("hero"),
            local_id: LocalId::new("hero"),
            name: "Hero".to_string(),
            parent: None,
            components: vec![],
            extension_data: BTreeMap::new(),
        });
        doc
    }

    fn proposal(doc: &SceneDocument, ops: Vec<Command>) -> PendingChangeSet {
        PendingChangeSet {
            id: "cs1".to_string(),
            origin: ChangeOrigin::Agent,
            actor: Principal::Agent("code-writer".to_string()),
            rationale: "rename + add".to_string(),
            ops: ops.iter().map(|c| serde_json::to_value(c).unwrap()).collect(),
            submitted_at_ms: 1,
            base_revision: Some(ObservedRevision::new(document_revision(doc))),
            selection: None,
        }
    }

    fn rename_op(id: &str, new_name: &str) -> Command {
        Command::RenameEntity {
            entity_id: StableId::new(id),
            old_name: None,
            new_name: new_name.to_string(),
        }
    }

    fn bytes(doc: &SceneDocument) -> Vec<u8> {
        serde_json::to_vec(doc).unwrap()
    }

    #[test]
    fn legacy_json_without_transactional_fields_still_parses() {
        let json = r#"{"id":"old","origin":"Agent","actor":"agent:a","rationale":"r","ops":[{"type":"RenameEntity","entity_id":"hero","new_name":"X"}],"submitted_at_ms":7}"#;
        let cs: PendingChangeSet = serde_json::from_str(json).expect("legacy parses");
        assert!(cs.base_revision.is_none() && cs.selection.is_none());
        let summary = PendingChangeSetSummary::from(&cs);
        assert!(summary.base_revision.is_none());
        assert_eq!(summary.op_count, 1);
    }

    #[test]
    fn shape_rejects_origin_actor_mismatch_and_malformed_op() {
        let doc = doc_with_hero();
        let mut cs = proposal(&doc, vec![rename_op("hero", "X")]);
        cs.origin = ChangeOrigin::Human; // actor is agent:* -> mismatch
        let err = cs.validate_shape().expect_err("mismatch");
        assert_eq!(err.code().as_str(), "invalid_actor");
        assert_eq!(err.error_object()["actor"], "agent:code-writer");

        let mut cs = proposal(&doc, vec![rename_op("hero", "X")]);
        cs.ops = vec![json!({"type": "NoSuchCommand"})];
        match cs.validate_shape().expect_err("malformed op") {
            ProposalError::InvalidOperation { index, .. } => assert_eq!(index, 0),
            other => panic!("expected InvalidOperation, got {other:?}"),
        }

        let mut cs = proposal(&doc, vec![]);
        assert_eq!(cs.validate_shape().expect_err("empty").code().as_str(), "invalid_input");
    }

    #[test]
    fn stale_base_revision_conflicts_typed_and_applies_nothing() {
        let mut doc = doc_with_hero();
        let cs = proposal(&doc, vec![rename_op("hero", "Moved")]);
        doc.entities[0].name = "SomeoneElse".to_string();
        let before = bytes(&doc);
        let mut doc = doc;
        let err = apply_change_set(&mut doc, &cs, &ResolutionContext::default(), &StubApply)
            .expect_err("stale base must conflict");
        assert_eq!(err.code().as_str(), "revision_conflict");
        let obj = err.error_object();
        assert_eq!(obj["expected_revision"], document_revision(&doc_with_hero()));
        assert_eq!(obj["actual_revision"], document_revision(&doc));
        assert_eq!(bytes(&doc), before, "conflict leaves doc untouched");
    }

    #[test]
    fn stale_selection_surfaces_selection_conflict() {
        let mut doc = doc_with_hero();
        let mut cs = proposal(&doc, vec![rename_op("hero", "X")]);
        cs.base_revision = None; // isolate the selection guard
        cs.selection = Some(crate::semantic_selection::Selection::single(
            SemanticRef::for_entity(&doc, StableId::new("hero")),
        ));
        doc.entities[0].name = "Moved".to_string();
        let err = cs
            .validate_against(&doc, &ResolutionContext::default())
            .expect_err("stale selection");
        assert_eq!(err.code().as_str(), "revision_conflict");
        assert_eq!(err.error_object()["target_kind"], "entity");
    }

    #[test]
    fn preview_is_discardable_and_diff_is_inspectable() {
        let doc = doc_with_hero();
        let cs = proposal(
            &doc,
            vec![
                Command::CreateEntity {
                    id: StableId::new("npc"),
                    name: "Npc".to_string(),
                    components: vec![],
                },
                rename_op("hero", "HeroRenamed"),
            ],
        );
        let before = bytes(&doc);
        let preview = preview_change_set(&doc, &cs, &ResolutionContext::default(), &StubApply)
            .expect("preview");
        assert_eq!(bytes(&doc), before, "preview never touches the original");
        assert_eq!(preview.base_revision, document_revision(&doc));
        assert_ne!(preview.preview_revision, preview.base_revision);
        assert_eq!(preview.diff.added_entities, vec![StableId::new("npc")]);
        assert_eq!(preview.diff.modified_entities, vec![StableId::new("hero")]);
        assert!(preview.diff.removed_entities.is_empty());
        assert_eq!(preview.inverses.len(), 2);
        assert_eq!(preview.preview.entities.len(), 2);
    }

    #[test]
    fn atomic_apply_success_assigns_and_returns_aligned_inverses() {
        let mut doc = doc_with_hero();
        let cs = proposal(&doc, vec![rename_op("hero", "Hero2")]);
        let applied = apply_change_set(&mut doc, &cs, &ResolutionContext::default(), &StubApply)
            .expect("applies");
        assert_eq!(doc.entities[0].name, "Hero2");
        assert_eq!(applied.new_revision, document_revision(&doc));
        assert_eq!(applied.ops.len(), 1);
        assert_eq!(applied.inverses.len(), 1);
        assert_eq!(applied.diff.modified_entities, vec![StableId::new("hero")]);
    }

    #[test]
    fn atomic_apply_failure_mid_sequence_leaves_doc_byte_identical() {
        let mut doc = doc_with_hero();
        let cs = proposal(
            &doc,
            vec![
                Command::CreateEntity {
                    id: StableId::new("npc"),
                    name: "Npc".to_string(),
                    components: vec![],
                },
                rename_op("ghost", "Nope"), // unknown entity: fails at index 1
            ],
        );
        let before = bytes(&doc);
        match apply_change_set(&mut doc, &cs, &ResolutionContext::default(), &StubApply) {
            Err(ProposalError::ApplyFailed { index, .. }) => assert_eq!(index, 1),
            other => panic!("expected ApplyFailed at 1, got {other:?}"),
        }
        assert_eq!(bytes(&doc), before, "no partial application survives");
        assert_eq!(doc.entities.len(), 1, "the created entity was rolled back with the clone");
    }

    #[test]
    fn kernel_adapter_carries_identity_origin_and_ordered_ops() {
        // TASK-288: PendingChangeSet is the proposal contract; the kernel
        // ChangeSet is only the internal applicator's input shape.
        let doc = doc_with_hero();
        let ops = vec![
            rename_op("hero", "Hero2"),
            Command::CreateEntity {
                id: StableId::new("npc"),
                name: "Npc".to_string(),
                components: vec![],
            },
        ];
        let cs = proposal(&doc, ops.clone());
        let kernel = cs.to_kernel_change_set().expect("proposal adapts");
        assert_eq!(kernel.id, cs.id);
        assert_eq!(kernel.origin, ChangeOrigin::Agent);
        assert_eq!(kernel.actor, cs.actor);
        assert_eq!(kernel.rationale, cs.rationale);
        assert_eq!(kernel.ops, ops, "ops keep proposal order");
        assert_eq!(kernel.apply_order().expect("acyclic"), vec![0, 1]);

        let mut bad = proposal(&doc, vec![rename_op("hero", "X")]);
        bad.origin = ChangeOrigin::Unknown; // legacy lookalike wire loads as Unknown
        assert_eq!(
            bad.to_kernel_change_set().expect_err("unknown origin").code().as_str(),
            "invalid_actor"
        );
    }

    #[test]
    fn gallery_scene_file_op_parses_typed_from_frontend_shape() {
        // TASK-375: the exact JSON the GalleryPanel proposes must
        // parse fail-closed into the typed op (Human/user shape).
        let cs: PendingChangeSet = serde_json::from_value(json!({
            "id": "gallery-instantiate-gallery.composition-lab-1",
            "origin": "Human",
            "actor": "user",
            "rationale": "Instantiate gallery entry gallery.composition-lab to scenes/composition-lab.scene.json",
            "submitted_at_ms": 1,
            "ops": [{
                "type": "CreateGallerySceneFile",
                "entry_id": "gallery.composition-lab",
                "target_path": "scenes/composition-lab.scene.json",
                "document": {
                    "version": "0.1",
                    "scene_id": "composition-lab",
                    "name": "Composition Lab",
                    "entities": []
                }
            }]
        }))
        .expect("frontend shape parses as a proposal");
        cs.validate_shape().expect("Human/user gallery op passes shape");
        let ops = cs.typed_ops().expect("typed parse");
        assert_eq!(ops.len(), 1);
        match &ops[0] {
            Command::CreateGallerySceneFile {
                entry_id,
                target_path,
                document,
            } => {
                assert_eq!(entry_id, "gallery.composition-lab");
                assert_eq!(target_path, "scenes/composition-lab.scene.json");
                assert_eq!(document.scene_id, "composition-lab");
            }
            other => panic!("expected CreateGallerySceneFile, got {other:?}"),
        }
        // Kernel adaptation carries the op unchanged (TASK-288 path).
        let kernel = cs.to_kernel_change_set().expect("kernel adaptation");
        assert_eq!(kernel.ops.len(), 1);
    }

    #[test]
    fn legacy_apply_back_pair_passes_shape() {
        let doc = doc_with_hero();
        let mut cs = proposal(&doc, vec![rename_op("hero", "X")]);
        cs.origin = ChangeOrigin::RuntimeApplyBack;
        cs.actor = Principal::Unknown("runtime:apply-back".to_string());
        cs.validate_shape().expect("legacy apply-back pair accepted");
    }

    #[test]
    fn legacy_string_authorship_serializes_identically_to_typed() {
        // TASK-338 AC3: a changeset persisted with the historical string
        // authorship loads to the typed equivalent and re-serializes to
        // the same bytes a freshly constructed typed proposal produces —
        // so any history sum over the serialized form is unchanged.
        use std::hash::{Hash, Hasher};
        let hash_of = |bytes: &[u8]| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            bytes.hash(&mut h);
            h.finish()
        };
        for (origin_wire, actor_wire, origin, actor) in [
            (
                "Human",
                "user",
                ChangeOrigin::Human,
                Principal::User,
            ),
            (
                "Agent",
                "agent:x",
                ChangeOrigin::Agent,
                Principal::Agent("x".to_string()),
            ),
            (
                "Migration",
                "system",
                ChangeOrigin::Migration,
                Principal::System,
            ),
        ] {
            let old_json = format!(
                "{{\"id\":\"old\",\"origin\":\"{origin_wire}\",\"actor\":\"{actor_wire}\",\"rationale\":\"r\",\"ops\":[{{\"type\":\"RenameEntity\",\"entity_id\":\"hero\",\"new_name\":\"X\"}}],\"submitted_at_ms\":7}}"
            );
            let loaded: PendingChangeSet = serde_json::from_str(&old_json).expect("legacy loads");
            assert_eq!(loaded.origin, origin, "origin wire {origin_wire}");
            assert_eq!(loaded.actor, actor, "actor wire {actor_wire}");
            let typed = PendingChangeSet {
                id: "old".to_string(),
                origin: origin.clone(),
                actor: actor.clone(),
                rationale: "r".to_string(),
                ops: loaded.ops.clone(),
                submitted_at_ms: 7,
                base_revision: None,
                selection: None,
            };
            let loaded_bytes = serde_json::to_vec(&loaded).unwrap();
            let typed_bytes = serde_json::to_vec(&typed).unwrap();
            assert_eq!(loaded_bytes, typed_bytes, "bytes stable for {actor_wire}");
            assert_eq!(hash_of(&loaded_bytes), hash_of(&typed_bytes));
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&loaded_bytes)
                    .unwrap()["actor"],
                serde_json::json!(actor_wire),
                "actor wire preserved for {actor_wire}"
            );
        }
    }
}
