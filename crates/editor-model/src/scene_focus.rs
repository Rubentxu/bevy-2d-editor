//! `SceneFocus` — the ADT for the editor's currently-focused scene.
//!
//! Replaces the three coupled thread-locals that used to live in `editor-bevy`
//! (`SCENE_DOC`, `OPERATION_LOG`, `DIRTY_FLAG`) and were responsible for
//! keeping the active document, its undo log, and the dirty flag in sync
//! (H2.3, ADR-0031 invariant).
//!
//! ## Shape (H2.3, hexagonal + ADT + FP)
//!
//! ```text
//! pub enum SceneFocus {
//!     Empty,
//!     Focused { doc, log, dirty },
//! }
//! ```
//!
//! - **Hexagonal**: `SceneFocus` is a value type with no Bevy or application
//!   dependencies. Its mutation API takes the apply callback as a parameter
//!   (`&dyn ApplyCommandFn`) so the type never imports the Bevy processor.
//! - **ADT**: `Empty | Focused` makes "no scene loaded" an explicit, named
//!   state. The previous `Option<SceneDocument>` + separate `Option<OperationLog>`
//!   + separate `bool` allowed invalid combinations; the ADT does not.
//! - **FP**: `SceneFocus` is a value that callers transform via pure
//!   functions. `apply`, `undo`, `redo`, `mark_saved` are pure functions of
//!   `(self, env, callback) -> Result<Self, Error>`. `dirty` is updated
//!   automatically by these operations (no manual flag-flipping scattered
//!   across the codebase).
//!
//! ## Observation identity (TASK-437)
//!
//! The revision counter behind [`SceneFocus::revision_token`] is a
//! property of the *session slot*, not of one focus lifetime: `unfocus`
//! and `take` retain the last issued counter in the
//! [`SceneFocus::Unfocused`] state, so refocusing or reloading the same
//! scene in the same session never reissues a token a stale frontend
//! observation could still carry. A brand-new slot (`SceneFocus::default()`,
//! i.e. a new session) legitimately restarts at 1. The session port
//! additionally stamps every established focus against the per-scene
//! `SceneSessionState::observation_revision` floor (see
//! `SceneSessionPort::focus_scene`), which covers paths that drop the
//! slot value itself (scene swaps, `Empty` resets). This token is an
//! observation identity only — the CAS content hash (`document_revision`)
//! is a different mechanism and is untouched.
//!
//! ## Why a singleton (not a `BTreeMap`-keyed slot)
//!
//! The companion `EditorSession.scene_states: BTreeMap<Path, SceneSessionState>`
//! (added by H2.1) holds *cached* per-path state for fast switching. `active_scene`
//! is a separate, orthogonal concept: "the scene that is currently focused in
//! the editor UI". Modeling it as a separate ADT field avoids the dual-source-
//! of-truth problem of "what is the active scene path?" being independent of
//! "what document is currently focused?".

#![allow(missing_docs)]

use crate::command::{Command, CommandEnvelope, CommandError};
use crate::document::SceneDocument;
use crate::operation_log::{ApplyCommandFn, OperationLog, OperationLogError};
use crate::principal::Principal;
use crate::transaction::ChangeOrigin;
use serde::{Deserialize, Serialize};

/// Outcome of an [`SceneFocus::apply`] call.
///
/// Mirrors the legacy `ApplyResult` from `editor-bevy::scene_session` so the
/// WASM bindings can stay unchanged.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplyOutcome {
    /// The inverse of the applied command (if any), wrapped in a fresh envelope.
    /// `None` if the command had no inverse.
    pub inverse: Option<CommandEnvelope>,
    /// A snapshot of the document state after the command was applied.
    pub snapshot: SceneDocument,
}

/// One coherent observation of the focused scene (TASK-438): the
/// document snapshot and the revision token of the SAME read of the
/// focus slot, captured together by [`SceneFocus::observe`].
///
/// `doc` is `None` exactly when no scene is focused (`Empty` /
/// `Unfocused`), in which case `revision_token` is the `"0:"` token
/// [`SceneFocus::revision_token`] reports for that state. When a
/// scene is focused, `revision_token` is the `"{revision}:{scene_id}"`
/// token of `doc` — the pair cannot straddle a mutation, because
/// every content mutation moves the revision counter through `&mut`
/// methods while a read holds `&self`.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneFocusObservation {
    /// Snapshot of the focused document, or `None` when unfocused.
    pub doc: Option<SceneDocument>,
    /// Revision token of `doc` from the same read (`"0:"` unfocused).
    pub revision_token: String,
}

impl SceneFocusObservation {
    /// The no-scene observation: no document, `"0:"` token. This is
    /// the explicit pair for "nothing is focused" (the same value
    /// the legacy snapshot/revision reads report separately).
    pub fn empty() -> Self {
        Self {
            doc: None,
            revision_token: "0:".to_string(),
        }
    }
}

/// Error type for [`SceneFocus`] operations.
#[derive(Debug)]
pub enum SceneFocusError {
    /// Operation requested on an empty focus (no scene loaded).
    NoActiveScene,
    /// The apply callback returned an error.
    Apply(CommandError),
    /// The external applier of [`SceneFocus::apply_recorded`] returned an
    /// error. Nothing was recorded: log, dirty flag and revision are
    /// unchanged (the applier owns document atomicity on its `Err` path).
    RecordedApply(String),
    /// The operation log returned an error during undo/redo.
    Log(OperationLogError),
}

impl std::fmt::Display for SceneFocusError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoActiveScene => write!(f, "no scene is currently focused"),
            Self::Apply(e) => write!(f, "apply callback failed: {e}"),
            Self::RecordedApply(e) => write!(f, "recorded apply failed: {e}"),
            Self::Log(e) => write!(f, "operation log failed: {e}"),
        }
    }
}

impl std::error::Error for SceneFocusError {}

impl From<OperationLogError> for SceneFocusError {
    fn from(e: OperationLogError) -> Self {
        Self::Log(e)
    }
}

/// ADT for the editor's currently-focused scene.
///
/// Invariants (enforced by the ADT shape itself):
/// - `Empty` means "no document is loaded; no undo history exists; nothing is
///   dirty" in a slot that has never held a focus (fresh session slot).
/// - `Unfocused { last_revision }` means the same "nothing loaded", but the
///   slot previously held a focus: the last revision issued there is
///   retained (TASK-437) so the next `focus` continues the counter instead
///   of reissuing token `1:{scene_id}` for a reloaded scene.
/// - `Focused { doc, log, dirty, revision }` means "a scene is loaded with
///   this document, this undo history, this dirty flag, and this revision".
///   The fields are always co-present.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum SceneFocus {
    /// No scene is focused, and this slot never held one.
    #[default]
    Empty,
    /// No scene is focused, but this slot previously held one. Carries the
    /// last revision issued in this slot (TASK-437 observation identity);
    /// no document, log, or dirty flag exists in this state.
    Unfocused {
        /// Last revision counter issued by this slot (`>= 1`).
        last_revision: u64,
    },
    /// A scene is focused. Carries the document, its undo log, and the dirty flag.
    Focused {
        /// The active scene document (the source of truth for the scene's contents).
        doc: SceneDocument,
        /// The undo/redo history for `doc`.
        log: OperationLog,
        /// `true` if `doc` has unsaved changes since the last `mark_saved`.
        dirty: bool,
        /// Monotonic content revision: moves once per applied content
        /// mutation (`focus`, `apply`, `undo`, `redo`, `replace_doc`).
        /// TASK-53: lets the frontend detect document changes with a
        /// cheap scalar read instead of re-fetching the full snapshot.
        /// `mark_saved` does NOT move it (content unchanged).
        /// TASK-437: never resets within this session slot — `unfocus` /
        /// `take` retain it in `Unfocused`, and the next `focus` continues
        /// it, so `revision_token()` is never reused for a reloaded scene.
        revision: u64,
    },
}

/// Recording flavor for the shared confirmation core (TASK-441): the
/// only difference between the `apply` and `apply_recorded` confirmation
/// paths. `Plain` derives origin/actor from the envelope authorship
/// inside `OperationLog::record`; `Provenanced` carries the explicit
/// provenance `apply_recorded` callers supply.
enum RecordedProvenance {
    Plain,
    Provenanced {
        origin: ChangeOrigin,
        actor: Principal,
        change_id: Option<String>,
    },
}

impl SceneFocus {
    /// Last revision counter issued by this slot: `0` in a fresh `Empty`
    /// slot, the retained counter in `Unfocused`, the live counter in
    /// `Focused`. The next `focus` always continues from here (TASK-437).
    fn last_issued_revision(&self) -> u64 {
        match self {
            Self::Empty => 0,
            Self::Unfocused { last_revision } => *last_revision,
            Self::Focused { revision, .. } => *revision,
        }
    }

    /// Raise the live revision above `floor` if it does not already exceed
    /// it (TASK-437 session stamping): the session port calls this when
    /// establishing a focus so a slot that lost its retained counter (scene
    /// swap, `Empty` reset) still cannot reissue a token at or below the
    /// last one issued for that scene path in this session. No-op when not
    /// `Focused`.
    pub(crate) fn ensure_revision_above(&mut self, floor: u64) {
        if let Self::Focused { revision, .. } = self {
            if *revision <= floor {
                *revision = floor.saturating_add(1);
            }
        }
    }

    /// Shared confirmation core for `apply` and `apply_recorded`
    /// (TASK-441): record the inverse in the log (plain or with explicit
    /// provenance), mark dirty, move the revision exactly once, and
    /// build the outcome (inverse envelope from the caller's metadata +
    /// post-apply snapshot). Both public paths differ only in phase 1
    /// (who mutates the document, and which error type a failure maps
    /// to); everything from recording onwards is this one function, so
    /// log, dirty flag, revision and returned outcome cannot diverge
    /// between the paths.
    ///
    /// Precondition: the caller has already mutated `doc` successfully
    /// and holds the `Focused` fields. This core performs no rollback:
    /// a phase-1 failure never reaches it, which is exactly the
    /// partial-mutation contract documented on `apply` /
    /// `apply_recorded`.
    fn confirm_applied(
        doc: &SceneDocument,
        log: &mut OperationLog,
        dirty: &mut bool,
        revision: &mut u64,
        envelope: &CommandEnvelope,
        inverse: Command,
        provenance: RecordedProvenance,
    ) -> ApplyOutcome {
        match provenance {
            RecordedProvenance::Plain => log.record(envelope, inverse.clone()),
            RecordedProvenance::Provenanced {
                origin,
                actor,
                change_id,
            } => log.record_with_provenance(envelope, inverse.clone(), origin, actor, change_id),
        }
        *dirty = true;
        *revision += 1;
        ApplyOutcome {
            inverse: Some(CommandEnvelope {
                command: inverse,
                metadata: envelope.metadata.clone(),
            }),
            snapshot: doc.clone(),
        }
    }

    /// Returns `true` if no scene is currently focused (`Empty` or
    /// `Unfocused`).
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::Empty | Self::Unfocused { .. })
    }

    /// Returns `true` if a scene is focused.
    pub fn is_focused(&self) -> bool {
        matches!(self, Self::Focused { .. })
    }

    /// Returns `Some(&doc)` if a scene is focused, otherwise `None`.
    pub fn doc(&self) -> Option<&SceneDocument> {
        match self {
            Self::Empty | Self::Unfocused { .. } => None,
            Self::Focused { doc, .. } => Some(doc),
        }
    }

    /// Returns `Some(&mut doc)` if a scene is focused, otherwise `None`.
    ///
    /// Raw mutation bypasses dirty/revision/log coherence — prefer
    /// [`Self::apply`] / [`Self::apply_recorded`]. Retained for the
    /// preview/playground/save consumers that mutate the document
    /// outside the command pipeline (TASK-405). Census (TASK-441): the
    /// legitimate raw consumers are
    ///
    /// - `editor-bevy`'s `scene_session::with_active_doc_mut` wrapper,
    ///   used by the preview-runtime animation-clip operations
    ///   (upsert/delete/rename/assign): model cascades with no
    ///   `Command` representation and no honest single-command inverse,
    ///   which the native scene service also applies without a log
    ///   entry (`mutate_scene` persists directly) — recording them here
    ///   would invent phantom undo steps and diverge GUI/native undo
    ///   semantics. Callers pair the borrow with their own `mark_dirty`.
    /// - `editor-bevy`'s save flow: stamps `doc.name` into the focused
    ///   document as part of the save baseline, immediately followed by
    ///   `mark_saved`; recording would add a phantom log entry and move
    ///   the revision for a non-edit sync.
    /// - `editor-wasm`'s playground bridge: `run_flow` executes a
    ///   multi-step experimental flow against the borrowed document;
    ///   there is no single envelope/inverse to record.
    ///
    /// Because these consumers are live, the accessor stays (TASK-441
    /// AC#3: retire only with zero legitimate consumers). New mutation
    /// consumers should use `apply` / `apply_recorded` instead.
    pub fn doc_mut(&mut self) -> Option<&mut SceneDocument> {
        match self {
            Self::Empty | Self::Unfocused { .. } => None,
            Self::Focused { doc, .. } => Some(doc),
        }
    }

    /// Returns `Some(&log)` if a scene is focused, otherwise `None`.
    pub fn log(&self) -> Option<&OperationLog> {
        match self {
            Self::Empty | Self::Unfocused { .. } => None,
            Self::Focused { log, .. } => Some(log),
        }
    }

    /// Returns `Some(dirty)` if a scene is focused, otherwise `None`.
    pub fn dirty(&self) -> Option<bool> {
        match self {
            Self::Empty | Self::Unfocused { .. } => None,
            Self::Focused { dirty, .. } => Some(*dirty),
        }
    }

    /// Current content revision: the live counter when `Focused`, the
    /// retained last-issued counter when `Unfocused` (TASK-437), and `0`
    /// in a fresh `Empty` slot that never held a focus.
    pub fn revision(&self) -> u64 {
        self.last_issued_revision()
    }

    /// Opaque change token for cheap frontend invalidation checks
    /// (TASK-53): `"{revision}:{scene_id}"`, or `"0:"` when nothing is
    /// focused. The format is unchanged for the frontend token parser
    /// (`parseRevisionToken` splits at the first `:`); TASK-437 makes the
    /// numeric counter monotonic per scene within the session — it is
    /// retained across `unfocus`/`take` (see `Unfocused`) and stamped by
    /// the session port — so a reload of the same scene can never present
    /// an already-observed token as current again. This is observation
    /// identity only; the CAS content hash is a separate mechanism.
    pub fn revision_token(&self) -> String {
        match self {
            Self::Empty | Self::Unfocused { .. } => "0:".to_string(),
            Self::Focused { doc, revision, .. } => format!("{}:{}", revision, doc.scene_id),
        }
    }

    /// Capture one coherent observation (TASK-438): the document
    /// snapshot and its revision token from this single read of the
    /// slot. The frontend's TASK-428 bracket (rev → snapshot → rev
    /// across three bridge calls) existed to prove the snapshot
    /// belonged to the token; here the proof is structural — the
    /// clone and the token are read from the same `&self`, and every
    /// content mutation (`apply`, `undo`, `redo`, `replace_doc`,
    /// `focus*`) moves the counter only through `&mut self`, so no
    /// mutation can land between the two halves of the pair.
    ///
    /// `Empty` / `Unfocused` observe as `(None, "0:")` — the same
    /// values the separate snapshot/revision reads report.
    pub fn observe(&self) -> SceneFocusObservation {
        SceneFocusObservation {
            doc: self.doc().cloned(),
            revision_token: self.revision_token(),
        }
    }

    /// Focus on a fresh scene document with an empty undo log.
    ///
    /// Replaces whatever was previously focused. The new focus starts clean
    /// (`dirty = false`) because the document has just been loaded.
    pub fn focus(&mut self, doc: SceneDocument) {
        let revision = self.last_issued_revision().saturating_add(1);
        *self = Self::Focused {
            doc,
            log: OperationLog::new(),
            dirty: false,
            revision,
        };
    }

    /// Focus on a scene document with a pre-existing undo log (e.g. when
    /// switching to a scene that was previously loaded and edited).
    pub fn focus_with_log(&mut self, doc: SceneDocument, log: OperationLog) {
        self.focus_with_log_and_dirty(doc, log, false);
    }

    /// Focus with a pre-existing log and an explicit unsaved flag
    /// (TASK-138: swapping back to a scene with unsaved edits must
    /// restore its dirty state, not report clean).
    pub fn focus_with_log_and_dirty(&mut self, doc: SceneDocument, log: OperationLog, dirty: bool) {
        let revision = self.last_issued_revision().saturating_add(1);
        *self = Self::Focused {
            doc,
            log,
            dirty,
            revision,
        };
    }

    /// Drop the current focus. The slot becomes `Unfocused` retaining the
    /// last issued revision (TASK-437), so a later `focus` in this session
    /// slot continues the counter instead of reissuing an old token.
    /// On an already-empty slot this is a no-op (a fresh `Empty` stays
    /// `Empty`; its counter is legitimately `0`).
    pub fn unfocus(&mut self) {
        if let Self::Focused { revision, .. } = self {
            *self = Self::Unfocused {
                last_revision: *revision,
            };
        }
    }

    /// Apply a command to the focused scene document, record its inverse in
    /// the operation log, and mark the scene dirty.
    ///
    /// Returns `Err(NoActiveScene)` if no scene is focused.
    ///
    /// Confirmation (record + dirty + revision + outcome) is the shared
    /// core ([`Self::confirm_applied`], TASK-441) also used by
    /// [`Self::apply_recorded`]; this path differs only in phase 1,
    /// where the callback performs the mutation.
    ///
    /// **Partial mutation on failure (characterized, TASK-441):** if the
    /// callback mutates the document and then returns `Err`, this method
    /// returns [`SceneFocusError::Apply`] and does *not* roll the
    /// document back — document atomicity on the error path is the
    /// callback's contract, not this type's. The partial mutation stays
    /// in `doc`; log, dirty flag and revision are untouched and no
    /// inverse is recorded, so a later undo cannot revert the partial
    /// change (it reverts the last *recorded* entry, if any).
    pub fn apply(
        &mut self,
        envelope: &CommandEnvelope,
        apply_fn: &dyn ApplyCommandFn,
    ) -> Result<ApplyOutcome, SceneFocusError> {
        match self {
            Self::Empty | Self::Unfocused { .. } => Err(SceneFocusError::NoActiveScene),
            Self::Focused {
                doc,
                log,
                dirty,
                revision,
            } => {
                // Phase 1 (path-specific): apply via callback. The callback
                // may re-enter the session through the port; the
                // take/write-back dance inside editor-bevy ensures the
                // RefCell borrows are released for the duration of this call.
                let inverse = apply_fn
                    .apply(doc, &envelope.command)
                    .map_err(SceneFocusError::Apply)?;
                // Phase 2 (shared confirmation core, TASK-441).
                Ok(Self::confirm_applied(
                    doc,
                    log,
                    dirty,
                    revision,
                    envelope,
                    inverse,
                    RecordedProvenance::Plain,
                ))
            }
        }
    }

    /// Apply a mutation owned by an external atomic applier (e.g. the
    /// transaction kernel) and record it in the log with explicit
    /// provenance, as one invariant-carrying operation (TASK-405).
    ///
    /// Ownership split: `apply_doc` owns document mutation and atomicity
    /// — on its `Err` path it must leave the document unchanged (the
    /// kernel's preflight-then-apply-with-rollback satisfies this; its
    /// documented catastrophic rollback failure is the kernel's own
    /// exception). This method owns everything else:
    ///
    /// - **Success**: the returned inverse is recorded with provenance,
    ///   `dirty` is set, the revision moves once, and the post-apply
    ///   snapshot is returned inside [`ApplyOutcome`].
    /// - **Failure** (`apply_doc` returns `Err`): returns
    ///   [`SceneFocusError::RecordedApply`]; log, dirty flag and revision
    ///   are left exactly as they were.
    /// - **`Empty`**: returns [`SceneFocusError::NoActiveScene`] without
    ///   running `apply_doc`.
    ///
    /// Confirmation (record + dirty + revision + outcome) is the shared
    /// core ([`Self::confirm_applied`], TASK-441) also used by
    /// [`Self::apply`]; this path differs only in phase 1 and in the
    /// explicit provenance it records.
    ///
    /// **Partial mutation on failure (characterized, TASK-441):** if
    /// `apply_doc` mutates the document and then returns `Err`, this
    /// method does not roll the document back itself — rolling back (or
    /// preflighting so no mutation happens) is the applier's contract
    /// above. A non-atomic applier therefore leaves its partial
    /// mutation in `doc` with nothing recorded; a later undo reverts
    /// the last *recorded* entry, not the partial change.
    ///
    /// Holds no lock and performs no I/O: callers behind a session mutex
    /// take the focus out first (`SceneSessionPort::take_focused_scene`),
    /// so `apply_doc` may re-enter the session during the call.
    pub fn apply_recorded<F>(
        &mut self,
        envelope: &CommandEnvelope,
        origin: ChangeOrigin,
        actor: Principal,
        change_id: Option<String>,
        apply_doc: F,
    ) -> Result<ApplyOutcome, SceneFocusError>
    where
        F: FnOnce(&mut SceneDocument) -> Result<Command, String>,
    {
        match self {
            Self::Empty | Self::Unfocused { .. } => Err(SceneFocusError::NoActiveScene),
            Self::Focused {
                doc,
                log,
                dirty,
                revision,
            } => {
                // Phase 1 (path-specific): external applier mutates the document.
                let inverse = apply_doc(doc).map_err(SceneFocusError::RecordedApply)?;
                // Phase 2 (shared confirmation core, TASK-441): record
                // with provenance, dirty, revision, snapshot, outcome.
                Ok(Self::confirm_applied(
                    doc,
                    log,
                    dirty,
                    revision,
                    envelope,
                    inverse,
                    RecordedProvenance::Provenanced {
                        origin,
                        actor,
                        change_id,
                    },
                ))
            }
        }
    }

    /// Undo the most recent command in the focused scene's log.
    ///
    /// Returns the post-undo document snapshot. Marks the scene dirty
    /// (undoing an operation also counts as an unsaved change).
    /// Returns `Err(NoActiveScene)` if no scene is focused.
    pub fn undo(
        &mut self,
        apply_fn: &dyn ApplyCommandFn,
    ) -> Result<SceneDocument, SceneFocusError> {
        match self {
            Self::Empty | Self::Unfocused { .. } => Err(SceneFocusError::NoActiveScene),
            Self::Focused {
                doc,
                log,
                dirty,
                revision,
            } => {
                let snapshot = log.undo(doc, apply_fn)?;
                *dirty = true;
                *revision += 1;
                Ok(snapshot)
            }
        }
    }

    /// Redo the next command in the focused scene's log.
    ///
    /// Returns the post-redo document snapshot. Marks the scene dirty.
    /// Returns `Err(NoActiveScene)` if no scene is focused.
    pub fn redo(
        &mut self,
        apply_fn: &dyn ApplyCommandFn,
    ) -> Result<SceneDocument, SceneFocusError> {
        match self {
            Self::Empty | Self::Unfocused { .. } => Err(SceneFocusError::NoActiveScene),
            Self::Focused {
                doc,
                log,
                dirty,
                revision,
            } => {
                let snapshot = log.redo(doc, apply_fn)?;
                *dirty = true;
                *revision += 1;
                Ok(snapshot)
            }
        }
    }

    /// Mark the focused scene as saved (clean). Idempotent.
    ///
    /// Returns `Err(NoActiveScene)` if no scene is focused.
    pub fn mark_saved(&mut self) -> Result<(), SceneFocusError> {
        match self {
            Self::Empty | Self::Unfocused { .. } => Err(SceneFocusError::NoActiveScene),
            Self::Focused { dirty, .. } => {
                *dirty = false;
                Ok(())
            }
        }
    }

    /// Replace the focused scene's document wholesale. Preserves the undo log
    /// (the caller is responsible for resetting it via `focus_with_log` if
    /// they want a fresh history). Marks the scene dirty because the document
    /// has changed without being recorded as an undo-able command.
    ///
    /// Returns `Err(NoActiveScene)` if no scene is focused.
    pub fn replace_doc(&mut self, new_doc: SceneDocument) -> Result<(), SceneFocusError> {
        match self {
            Self::Empty | Self::Unfocused { .. } => Err(SceneFocusError::NoActiveScene),
            Self::Focused {
                doc,
                dirty,
                revision,
                ..
            } => {
                *doc = new_doc;
                *dirty = true;
                *revision += 1;
                Ok(())
            }
        }
    }

    /// Take the focused scene's document and log out of the focus, leaving
    /// `Unfocused` (retaining the last issued revision, TASK-437) in its
    /// place. Used by scene-swap paths that need to move the current focus
    /// into the per-path cache.
    ///
    /// Returns `None` if the focus is `Empty` or `Unfocused` (the retained
    /// counter is preserved in the latter case).
    pub fn take(&mut self) -> Option<(SceneDocument, OperationLog)> {
        match std::mem::take(self) {
            Self::Empty => None,
            Self::Unfocused { last_revision } => {
                *self = Self::Unfocused { last_revision };
                None
            }
            Self::Focused {
                doc,
                log,
                dirty: _,
                revision,
            } => {
                *self = Self::Unfocused {
                    last_revision: revision,
                };
                Some((doc, log))
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::{CommandMetadata, CommandResult};
    use crate::ids::{LocalId, StableId};
    use serde_json::json;
    use std::collections::BTreeMap;

    /// Minimal apply callback that handles CreateEntity / DeleteEntity /
    /// SetComponentField. Mirrors the test stub in `operation_log::tests` but
    /// kept independent so SceneFocus tests don't depend on that module.
    struct TestApply;

    impl ApplyCommandFn for TestApply {
        fn apply(&self, doc: &mut SceneDocument, cmd: &Command) -> Result<Command, CommandError> {
            match cmd {
                Command::CreateEntity {
                    id,
                    name,
                    components,
                } => {
                    doc.entities.push(crate::document::Entity {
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
                    doc.entities.retain(|e| e.id != *id);
                    Ok(Command::Noop {})
                }
                Command::SetComponentField {
                    entity_id,
                    type_id,
                    field_path,
                    value,
                } => {
                    if let Some(e) = doc.entities.iter_mut().find(|e| e.id == *entity_id) {
                        if let Some(c) = e.components.iter_mut().find(|c| c.type_id == *type_id) {
                            set_dotted(&mut c.values, field_path, value.clone());
                        }
                    }
                    Ok(Command::Noop {})
                }
                _ => Ok(Command::Noop {}),
            }
        }
    }

    fn set_dotted(root: &mut serde_json::Value, path: &str, value: serde_json::Value) {
        let mut cur = root;
        for seg in path.split('.') {
            match cur {
                serde_json::Value::Object(map) => {
                    cur = map
                        .entry(seg.to_string())
                        .or_insert(serde_json::Value::Null);
                }
                _ => return,
            }
        }
        *cur = value;
    }

    fn empty_doc() -> SceneDocument {
        SceneDocument {
            version: "0.1".to_string(),
            scene_id: "test".to_string(),
            name: "Test".to_string(),
            entities: vec![],
            instances: BTreeMap::new(),
            extension_data: BTreeMap::new(),
        }
    }

    fn envelope(cmd: Command) -> CommandEnvelope {
        CommandEnvelope {
            command: cmd,
            metadata: CommandMetadata::now(crate::principal::Principal::User),
        }
    }

    #[test]
    fn default_is_empty() {
        let f = SceneFocus::default();
        assert!(f.is_empty());
        assert!(!f.is_focused());
        assert!(f.doc().is_none());
        assert!(f.log().is_none());
        assert!(f.dirty().is_none());
    }

    #[test]
    fn focus_unfocus_roundtrip() {
        let mut f = SceneFocus::default();
        assert!(f.is_empty());

        f.focus(empty_doc());
        assert!(f.is_focused());
        assert!(!f.is_empty());
        assert_eq!(f.dirty(), Some(false));
        assert_eq!(f.doc().map(|d| d.scene_id.as_str()), Some("test"));
        assert_eq!(f.log().map(|l| l.get_log_size()), Some(0));

        f.unfocus();
        assert!(f.is_empty());
    }

    #[test]
    fn focus_with_log_preserves_history() {
        let mut f = SceneFocus::default();
        let mut log = OperationLog::new();
        let cmd = Command::CreateEntity {
            id: StableId::new("e1"),
            name: "E1".to_string(),
            components: vec![],
        };
        log.record(
            &envelope(cmd.clone()),
            Command::DeleteEntity {
                id: StableId::new("e1"),
            },
        );

        f.focus_with_log(empty_doc(), log);
        assert_eq!(f.log().unwrap().get_log_size(), 1);
        assert!(f.log().unwrap().can_undo());
    }

    #[test]
    fn apply_marks_dirty() {
        let mut f = SceneFocus::default();
        f.focus(empty_doc());
        assert_eq!(f.dirty(), Some(false));

        let cmd = Command::CreateEntity {
            id: StableId::new("e1"),
            name: "E1".to_string(),
            components: vec![],
        };
        f.apply(&envelope(cmd), &TestApply).unwrap();
        assert_eq!(f.dirty(), Some(true));
        assert_eq!(f.doc().unwrap().entities.len(), 1);
    }

    #[test]
    fn apply_on_empty_returns_error() {
        let mut f = SceneFocus::default();
        let cmd = Command::Noop {};
        let err = f.apply(&envelope(cmd), &TestApply).unwrap_err();
        assert!(matches!(err, SceneFocusError::NoActiveScene));
    }

    #[test]
    fn mark_saved_clears_dirty() {
        let mut f = SceneFocus::default();
        f.focus(empty_doc());

        let cmd = Command::CreateEntity {
            id: StableId::new("e1"),
            name: "E1".to_string(),
            components: vec![],
        };
        f.apply(&envelope(cmd), &TestApply).unwrap();
        assert_eq!(f.dirty(), Some(true));

        f.mark_saved().unwrap();
        assert_eq!(f.dirty(), Some(false));
    }

    #[test]
    fn mark_saved_on_empty_returns_error() {
        let mut f = SceneFocus::default();
        assert!(matches!(
            f.mark_saved().unwrap_err(),
            SceneFocusError::NoActiveScene
        ));
    }

    #[test]
    fn undo_redo_via_focus() {
        let mut f = SceneFocus::default();
        f.focus(empty_doc());

        let cmd = Command::CreateEntity {
            id: StableId::new("e1"),
            name: "E1".to_string(),
            components: vec![],
        };
        f.apply(&envelope(cmd), &TestApply).unwrap();
        assert_eq!(f.doc().unwrap().entities.len(), 1);

        let snap = f.undo(&TestApply).unwrap();
        assert_eq!(snap.entities.len(), 0);
        assert_eq!(f.doc().unwrap().entities.len(), 0);
        assert_eq!(f.dirty(), Some(true));

        let snap = f.redo(&TestApply).unwrap();
        assert_eq!(snap.entities.len(), 1);
        assert_eq!(f.doc().unwrap().entities.len(), 1);
        assert_eq!(f.dirty(), Some(true));
    }

    #[test]
    fn replace_doc_marks_dirty_and_preserves_log() {
        let mut f = SceneFocus::default();
        f.focus(empty_doc());
        let initial_log_size = f.log().unwrap().get_log_size();

        let mut new_doc = empty_doc();
        new_doc.name = "Replaced".to_string();
        f.replace_doc(new_doc).unwrap();

        assert_eq!(f.doc().unwrap().name, "Replaced");
        assert_eq!(f.dirty(), Some(true));
        assert_eq!(f.log().unwrap().get_log_size(), initial_log_size);
    }

    #[test]
    fn take_drains_focus_to_empty() {
        let mut f = SceneFocus::default();
        f.focus(empty_doc());

        let (doc, log) = f.take().unwrap();
        assert_eq!(doc.scene_id, "test");
        assert_eq!(log.get_log_size(), 0);
        assert!(f.is_empty());

        assert!(f.take().is_none());
    }

    #[test]
    fn revision_moves_once_per_content_mutation() {
        let mut f = SceneFocus::default();
        assert_eq!(f.revision(), 0);
        assert_eq!(f.revision_token(), "0:");

        f.focus(empty_doc());
        assert_eq!(f.revision(), 1);
        assert_eq!(f.revision_token(), "1:test");

        let cmd = Command::CreateEntity {
            id: StableId::new("e1"),
            name: "E1".to_string(),
            components: vec![],
        };
        f.apply(&envelope(cmd), &TestApply).unwrap();
        assert_eq!(f.revision(), 2);

        // Two rapid applies must not coalesce into one revision step:
        // the frontend compares tokens, so each mutation needs its own.
        let cmd2 = Command::CreateEntity {
            id: StableId::new("e2"),
            name: "E2".to_string(),
            components: vec![],
        };
        f.apply(&envelope(cmd2), &TestApply).unwrap();
        assert_eq!(f.revision(), 3);

        f.undo(&TestApply).unwrap();
        assert_eq!(f.revision(), 4);
        f.redo(&TestApply).unwrap();
        assert_eq!(f.revision(), 5);
        f.replace_doc(empty_doc()).unwrap();
        assert_eq!(f.revision(), 6);

        // mark_saved changes no content: revision must not move.
        f.mark_saved().unwrap();
        assert_eq!(f.revision(), 6);
    }

    #[test]
    fn revision_token_distinguishes_reload_after_unfocus() {
        let mut f = SceneFocus::default();
        f.focus(empty_doc());
        let first = f.revision_token();

        f.unfocus();
        assert_eq!(f.revision_token(), "0:");

        let mut other = empty_doc();
        other.scene_id = "other".to_string();
        f.focus(other);
        // TASK-437: the slot counter is retained across `unfocus`, so the
        // second focus continues at 2 instead of resetting to 1.
        assert_eq!(f.revision(), 2);
        assert_eq!(f.revision_token(), "2:other");
        assert_ne!(f.revision_token(), first);
    }

    // TASK-437: refocusing the SAME scene after unfocus must never
    // reissue a token already observed in this session slot — neither the
    // initial focus token nor any post-mutation token.
    #[test]
    fn revision_token_never_reused_on_refocus_same_scene() {
        let mut f = SceneFocus::default();
        f.focus(empty_doc());
        let first = f.revision_token();
        assert_eq!(first, "1:test");

        let cmd = Command::CreateEntity {
            id: StableId::new("e1"),
            name: "E1".to_string(),
            components: vec![],
        };
        f.apply(&envelope(cmd), &TestApply).unwrap();
        let mutated = f.revision_token();
        assert_eq!(mutated, "2:test");

        f.unfocus();
        assert_eq!(f.revision_token(), "0:");
        assert!(f.is_empty());

        f.focus(empty_doc());
        let refocused = f.revision_token();
        assert_eq!(refocused, "3:test");
        assert_ne!(refocused, first);
        assert_ne!(refocused, mutated);

        // A second unfocus/refocus cycle keeps moving forward.
        f.unfocus();
        f.focus(empty_doc());
        assert_eq!(f.revision_token(), "4:test");
    }

    // TASK-437: reload via `take` (the scene-swap drain shape) also
    // retains the counter in the drained slot.
    #[test]
    fn revision_token_never_reused_on_reload_via_take() {
        let mut f = SceneFocus::default();
        f.focus(empty_doc());
        let first = f.revision_token();

        let (doc, _log) = f.take().unwrap();
        assert!(f.is_empty());
        assert_eq!(f.revision_token(), "0:");
        assert_eq!(f.revision(), 1, "drained slot retains its counter");

        f.focus(doc);
        assert_eq!(f.revision_token(), "2:test");
        assert_ne!(f.revision_token(), first);
    }

    // TASK-437: switching scenes and coming back must not reuse the first
    // scene's tokens (direct focus swap and via unfocus).
    #[test]
    fn revision_token_never_reused_after_scene_change_and_return() {
        fn doc_with_id(id: &str) -> SceneDocument {
            let mut d = empty_doc();
            d.scene_id = id.to_string();
            d
        }

        let mut f = SceneFocus::default();
        f.focus(doc_with_id("alpha"));
        assert_eq!(f.revision_token(), "1:alpha");

        // Direct swap to another scene: counter continues in this slot.
        f.focus(doc_with_id("beta"));
        assert_eq!(f.revision_token(), "2:beta");

        f.unfocus();
        f.focus(doc_with_id("alpha"));
        assert_eq!(f.revision_token(), "3:alpha");
        assert_ne!(f.revision_token(), "1:alpha");
    }

    // TASK-437: a brand-new slot is a new session — restarting at
    // `1:{scene_id}` there is the legitimate reset, and it does not
    // disturb the old slot's counter (instance isolation).
    #[test]
    fn new_slot_legitimately_resets_generation() {
        let mut old = SceneFocus::default();
        old.focus(empty_doc());
        old.unfocus();
        old.focus(empty_doc());
        assert_eq!(old.revision_token(), "2:test");

        let mut fresh = SceneFocus::default();
        assert_eq!(fresh.revision(), 0);
        fresh.focus(empty_doc());
        assert_eq!(fresh.revision_token(), "1:test");

        // The old slot is untouched by the fresh slot's lifecycle.
        assert_eq!(old.revision_token(), "2:test");
        old.unfocus();
        old.focus(empty_doc());
        assert_eq!(old.revision_token(), "3:test");
    }

    // TASK-437: an `Unfocused` slot rejects mutations exactly like
    // `Empty`, and failed operations do not move the retained counter.
    #[test]
    fn unfocused_rejects_mutations_and_preserves_counter() {
        let mut f = SceneFocus::default();
        f.focus(empty_doc());
        f.unfocus();
        assert_eq!(f.revision(), 1);

        let cmd = Command::CreateEntity {
            id: StableId::new("e1"),
            name: "E1".to_string(),
            components: vec![],
        };
        assert!(matches!(
            f.apply(&envelope(cmd), &TestApply).unwrap_err(),
            SceneFocusError::NoActiveScene
        ));
        assert!(matches!(
            f.undo(&TestApply).unwrap_err(),
            SceneFocusError::NoActiveScene
        ));
        assert!(matches!(
            f.redo(&TestApply).unwrap_err(),
            SceneFocusError::NoActiveScene
        ));
        assert!(matches!(
            f.mark_saved().unwrap_err(),
            SceneFocusError::NoActiveScene
        ));
        assert!(matches!(
            f.replace_doc(empty_doc()).unwrap_err(),
            SceneFocusError::NoActiveScene
        ));
        assert_eq!(f.revision(), 1);
        assert_eq!(f.revision_token(), "0:");
    }

    // TASK-437: the session-port stamp primitive raises a stale counter
    // above the per-scene floor and leaves a fresher one alone.
    #[test]
    fn ensure_revision_above_stamps_only_stale_counters() {
        let mut f = SceneFocus::default();
        f.focus(empty_doc());
        assert_eq!(f.revision(), 1);

        f.ensure_revision_above(5);
        assert_eq!(f.revision_token(), "6:test");

        // A counter already above the floor is untouched (write-back of a
        // taken, mutated focus must not move spuriously).
        f.ensure_revision_above(3);
        assert_eq!(f.revision_token(), "6:test");

        // Non-focused slots are a no-op.
        let mut empty = SceneFocus::default();
        empty.ensure_revision_above(9);
        assert_eq!(empty.revision(), 0);
        let mut unfocused = SceneFocus::default();
        unfocused.focus(empty_doc());
        unfocused.unfocus();
        unfocused.ensure_revision_above(9);
        assert_eq!(unfocused.revision(), 1);
    }

    // TASK-437 + TASK-428: tokens keep the exact `"{counter}:{scene_id}"`
    // shape the frontend parser (`parseRevisionToken`, split at the first
    // `:`) expects, and per-scene counters strictly increase across a
    // whole lifecycle (focus / mutate / unfocus / refocus / take / scene
    // change / return), so the frontend monotonic guard still classifies
    // every pre-reload token as stale for the same scene.
    #[test]
    fn revision_token_stays_monotonic_for_frontend_guard() {
        // Mirror of frontend `compareRevisionTokens`: same-scene counters
        // are ordered numerically; cross-scene tokens are incomparable.
        fn frontend_compare(a: &str, b: &str) -> Option<i64> {
            fn parse(t: &str) -> Option<(i64, &str)> {
                let (counter, scene) = t.split_once(':')?;
                Some((counter.parse::<i64>().ok()?, scene))
            }
            let (ca, sa) = parse(a)?;
            let (cb, sb) = parse(b)?;
            if sa != sb {
                return None;
            }
            Some(ca - cb)
        }

        fn doc_with_id(id: &str) -> SceneDocument {
            let mut d = empty_doc();
            d.scene_id = id.to_string();
            d
        }

        let mut f = SceneFocus::default();
        let mut last_per_scene: BTreeMap<String, i64> = BTreeMap::new();
        let mut observe = |f: &SceneFocus, seen: &mut Vec<String>| {
            let token = f.revision_token();
            let (counter, scene) = token.split_once(':').expect("token shape");
            let counter: i64 = counter.parse().expect("numeric counter");
            if let Some(prev) = seen
                .iter()
                .rev()
                .find(|t| t.ends_with(&format!(":{scene}")))
            {
                // Every previously issued token for this scene is older.
                assert_eq!(
                    frontend_compare(prev, &token),
                    Some(prev.split_once(':').unwrap().0.parse::<i64>().unwrap() - counter),
                );
                assert!(frontend_compare(prev, &token).unwrap() < 0);
            }
            match last_per_scene.get(scene) {
                Some(prev) => assert!(counter > *prev, "token reuse: {token}"),
                None => {}
            }
            last_per_scene.insert(scene.to_string(), counter);
            seen.push(token.clone());
            token
        };

        let mut seen: Vec<String> = Vec::new();
        f.focus(doc_with_id("alpha"));
        let t1 = observe(&f, &mut seen);
        let cmd = Command::CreateEntity {
            id: StableId::new("e1"),
            name: "E1".to_string(),
            components: vec![],
        };
        f.apply(&envelope(cmd), &TestApply).unwrap();
        observe(&f, &mut seen);
        f.undo(&TestApply).unwrap();
        observe(&f, &mut seen);

        f.unfocus();
        f.focus(doc_with_id("alpha"));
        let after_reload = observe(&f, &mut seen);
        // The pre-reload token a stale frontend observation may still
        // carry is now strictly older than the reloaded scene's token.
        assert_eq!(frontend_compare(&t1, &after_reload), Some(1 - 4));

        let _ = f.take();
        f.focus(doc_with_id("beta"));
        observe(&f, &mut seen);
        f.unfocus();
        f.focus(doc_with_id("alpha"));
        let back = observe(&f, &mut seen);
        assert!(frontend_compare(&after_reload, &back).unwrap() < 0);
        // Cross-scene comparison stays incomparable (no false staleness).
        assert_eq!(frontend_compare("5:beta", &back), None);
    }

    #[test]
    fn apply_outcome_serializes() {
        // Sanity check that the WASM-facing surface round-trips through JSON.
        let mut f = SceneFocus::default();
        f.focus(empty_doc());

        let cmd = Command::CreateEntity {
            id: StableId::new("e1"),
            name: "E1".to_string(),
            components: vec![],
        };
        let outcome = f.apply(&envelope(cmd), &TestApply).unwrap();
        let json = serde_json::to_string(&outcome).unwrap();
        let back: ApplyOutcome = serde_json::from_str(&json).unwrap();
        assert_eq!(back.snapshot.entities.len(), 1);
    }

    // TASK-405: apply_recorded success records inverse, marks dirty and
    // moves revision exactly once.
    #[test]
    fn apply_recorded_success_records_and_bumps() {
        let mut f = SceneFocus::default();
        f.focus(empty_doc());
        let rev_before = f.revision();

        let env = envelope(Command::CreateEntity {
            id: StableId::new("e1"),
            name: "E1".to_string(),
            components: vec![],
        });
        let outcome = f
            .apply_recorded(
                &env,
                crate::transaction::ChangeOrigin::Human,
                crate::principal::Principal::User,
                Some("cs-1".to_string()),
                |doc| {
                    doc.entities.push(crate::document::Entity {
                        id: StableId::new("e1"),
                        local_id: LocalId::new("e1"),
                        name: "E1".to_string(),
                        parent: None,
                        components: vec![],
                        extension_data: BTreeMap::new(),
                    });
                    Ok(Command::DeleteEntity {
                        id: StableId::new("e1"),
                    })
                },
            )
            .unwrap();

        assert_eq!(f.dirty(), Some(true));
        assert_eq!(f.revision(), rev_before + 1);
        assert_eq!(f.log().unwrap().get_log_size(), 1);
        assert_eq!(outcome.snapshot.entities.len(), 1);
        assert_eq!(
            outcome.inverse.expect("inverse present").command,
            Command::DeleteEntity {
                id: StableId::new("e1")
            }
        );
    }

    // TASK-405: a failing external applier leaves log, dirty and revision
    // untouched (document atomicity is the applier's contract).
    #[test]
    fn apply_recorded_failure_leaves_state_coherent() {
        let mut f = SceneFocus::default();
        f.focus(empty_doc());

        // One success first, so dirty=true / log=1 are the state to preserve.
        let env = envelope(Command::Noop {});
        f.apply_recorded(
            &env,
            crate::transaction::ChangeOrigin::Human,
            crate::principal::Principal::User,
            None,
            |_doc| Ok(Command::Noop {}),
        )
        .unwrap();
        let (rev, log_size, doc_before) = (
            f.revision(),
            f.log().unwrap().get_log_size(),
            f.doc().unwrap().clone(),
        );
        assert_eq!(f.dirty(), Some(true));

        let err = f
            .apply_recorded(
                &env,
                crate::transaction::ChangeOrigin::Human,
                crate::principal::Principal::User,
                None,
                |_doc| Err("boom".to_string()),
            )
            .unwrap_err();
        assert!(
            matches!(&err, SceneFocusError::RecordedApply(m) if m == "boom"),
            "unexpected error: {err:?}"
        );
        assert_eq!(f.revision(), rev);
        assert_eq!(f.log().unwrap().get_log_size(), log_size);
        assert_eq!(f.dirty(), Some(true));
        assert_eq!(f.doc().unwrap(), &doc_before);
    }

    #[test]
    fn apply_recorded_on_empty_does_not_run_applier() {
        let mut f = SceneFocus::default();
        let env = envelope(Command::Noop {});
        let ran = std::cell::Cell::new(false);
        let err = f
            .apply_recorded(
                &env,
                crate::transaction::ChangeOrigin::Human,
                crate::principal::Principal::User,
                None,
                |_doc| {
                    ran.set(true);
                    Ok(Command::Noop {})
                },
            )
            .unwrap_err();
        assert!(matches!(err, SceneFocusError::NoActiveScene));
        assert!(!ran.get(), "applier must not run without a focused scene");
    }

    // TASK-405: two focused slots (two sessions) never share mutations.
    #[test]
    fn apply_recorded_isolates_focus_instances() {
        let mut a = SceneFocus::default();
        a.focus(empty_doc());
        let mut b = SceneFocus::default();
        b.focus(empty_doc());

        let env = envelope(Command::Noop {});
        a.apply_recorded(
            &env,
            crate::transaction::ChangeOrigin::Human,
            crate::principal::Principal::User,
            None,
            |doc| {
                doc.name = "mutated-a".to_string();
                Ok(Command::Noop {})
            },
        )
        .unwrap();
        let _ = a
            .apply_recorded(
                &env,
                crate::transaction::ChangeOrigin::Human,
                crate::principal::Principal::User,
                None,
                |_doc| Err("nope".to_string()),
            )
            .unwrap_err();

        assert_eq!(a.doc().unwrap().name, "mutated-a");
        assert_eq!(b.doc().unwrap().name, "Test");
        assert_eq!(b.dirty(), Some(false));
        assert_eq!(b.revision(), 1);
        assert_eq!(b.log().unwrap().get_log_size(), 0);
    }

    // ── TASK-438: coherent single-read observation ──────────────────────

    #[test]
    fn observe_focused_pair_is_coherent() {
        let mut f = SceneFocus::default();
        f.focus(empty_doc());

        let obs = f.observe();
        assert_eq!(obs.doc.as_ref().unwrap().name, "Test");
        assert_eq!(obs.revision_token, "1:test");
        assert_eq!(obs.revision_token, f.revision_token());
    }

    #[test]
    fn observe_unfocused_states_report_empty_pair() {
        let fresh = SceneFocus::default();
        assert_eq!(fresh.observe(), SceneFocusObservation::empty());

        let mut f = SceneFocus::default();
        f.focus(empty_doc());
        f.unfocus();
        let obs = f.observe();
        assert!(obs.doc.is_none());
        assert_eq!(obs.revision_token, "0:");
        // The retained counter (TASK-437) still advances the next focus.
        assert_eq!(f.revision(), 1);
    }

    #[test]
    fn observe_tracks_apply_and_never_reissues_token_on_reload() {
        let mut f = SceneFocus::default();
        f.focus(empty_doc());
        let first = f.observe();

        // A content mutation moves document and token together.
        let env = envelope(Command::Noop {});
        f.apply_recorded(
            &env,
            crate::transaction::ChangeOrigin::Human,
            crate::principal::Principal::User,
            None,
            |doc| {
                doc.name = "Edited".to_string();
                Ok(Command::Noop {})
            },
        )
        .unwrap();
        let after_apply = f.observe();
        assert_eq!(after_apply.doc.as_ref().unwrap().name, "Edited");
        assert_eq!(after_apply.revision_token, "2:test");
        assert_ne!(after_apply.revision_token, first.revision_token);
        // The earlier observation is an independent clone, not a view.
        assert_eq!(first.doc.as_ref().unwrap().name, "Test");

        // Reload in the same slot: unfocus + focus a fresh document.
        // The new pair carries a token never issued before, so a
        // stale frontend pair can never match the reloaded scene.
        f.unfocus();
        let mut reloaded = empty_doc();
        reloaded.name = "Reloaded".to_string();
        f.focus(reloaded);
        let after_reload = f.observe();
        assert_eq!(after_reload.doc.as_ref().unwrap().name, "Reloaded");
        assert_ne!(after_reload.revision_token, first.revision_token);
        assert_ne!(after_reload.revision_token, after_apply.revision_token);
        assert_eq!(after_reload.revision_token, f.revision_token());
    }

    // ── TASK-441: shared confirmation core + partial mutation ───────────

    fn bare_entity(id: &str) -> crate::document::Entity {
        crate::document::Entity {
            id: StableId::new(id),
            local_id: LocalId::new(id),
            name: id.to_string(),
            parent: None,
            components: vec![],
            extension_data: BTreeMap::new(),
        }
    }

    fn entity_ids(f: &SceneFocus) -> Vec<String> {
        f.doc()
            .unwrap()
            .entities
            .iter()
            .map(|e| e.id.as_str().to_string())
            .collect()
    }

    /// Deliberately non-atomic applier (TASK-441): mutates the document
    /// and THEN fails, to characterize what a phase-1 failure leaves
    /// behind in `apply`.
    struct MutateThenFailApply;

    impl ApplyCommandFn for MutateThenFailApply {
        fn apply(&self, doc: &mut SceneDocument, _cmd: &Command) -> Result<Command, CommandError> {
            doc.entities.push(bare_entity("partial"));
            Err(CommandError::Unsupported("partial failure".to_string()))
        }
    }

    // TASK-441: both confirmation paths coordinate record/dirty/revision/
    // outcome identically. With the same envelope authorship
    // (`Principal::User`), the plain record derives `(Human, User)` and
    // the recorded path passes them explicitly — the stored entries,
    // the outcome and the slot counters must all match.
    #[test]
    fn apply_and_apply_recorded_confirm_identically() {
        let mk_env = || {
            envelope(Command::CreateEntity {
                id: StableId::new("e1"),
                name: "E1".to_string(),
                components: vec![],
            })
        };

        let mut a = SceneFocus::default();
        a.focus(empty_doc());
        let out_a = a.apply(&mk_env(), &TestApply).unwrap();

        let mut b = SceneFocus::default();
        b.focus(empty_doc());
        let out_b = b
            .apply_recorded(
                &mk_env(),
                crate::transaction::ChangeOrigin::Human,
                crate::principal::Principal::User,
                None,
                |doc| {
                    let mut e = bare_entity("e1");
                    e.name = "E1".to_string();
                    doc.entities.push(e);
                    Ok(Command::DeleteEntity {
                        id: StableId::new("e1"),
                    })
                },
            )
            .unwrap();

        assert_eq!(a.dirty(), b.dirty());
        assert_eq!(a.revision(), b.revision());
        assert_eq!(out_a.snapshot, out_b.snapshot);
        assert_eq!(
            out_a.inverse.clone().map(|e| e.command),
            out_b.inverse.clone().map(|e| e.command)
        );
        let (ea, eb) = (
            &a.log().unwrap().get_log()[0],
            &b.log().unwrap().get_log()[0],
        );
        assert_eq!(ea.forward, eb.forward);
        assert_eq!(ea.inverse, eb.inverse);
        assert_eq!(ea.origin, eb.origin);
        assert_eq!(ea.actor, eb.actor);
        assert_eq!(ea.change_id, eb.change_id);
    }

    // TASK-441: a callback that mutates and then fails leaves the partial
    // mutation in the document (no rollback — atomicity is the
    // callback's contract), records nothing, and moves neither dirty
    // nor revision. Undo has no inverse for the partial change, so it
    // cannot revert it.
    #[test]
    fn apply_partial_mutation_on_error_stays_unrecorded() {
        let mut f = SceneFocus::default();
        f.focus(empty_doc());
        let rev = f.revision();

        let env = envelope(Command::CreateEntity {
            id: StableId::new("partial"),
            name: "Partial".to_string(),
            components: vec![],
        });
        let err = f.apply(&env, &MutateThenFailApply).unwrap_err();
        assert!(
            matches!(&err, SceneFocusError::Apply(CommandError::Unsupported(m)) if m == "partial failure"),
            "unexpected error: {err:?}"
        );

        assert_eq!(entity_ids(&f), ["partial"]);
        assert_eq!(f.dirty(), Some(false));
        assert_eq!(f.revision(), rev);
        assert_eq!(f.log().unwrap().get_log_size(), 0);

        assert!(matches!(
            f.undo(&TestApply).unwrap_err(),
            SceneFocusError::Log(OperationLogError::NothingToUndo)
        ));
        assert_eq!(entity_ids(&f), ["partial"]);
    }

    // TASK-441: same partial-mutation contract on the recorded path,
    // sharpened: undo after a partial failure reverts the last
    // RECORDED entry (e1), not the unrecorded partial mutation (e2).
    #[test]
    fn apply_recorded_partial_mutation_stays_and_undo_reverts_last_recorded() {
        let mut f = SceneFocus::default();
        f.focus(empty_doc());

        let env = envelope(Command::CreateEntity {
            id: StableId::new("e1"),
            name: "E1".to_string(),
            components: vec![],
        });
        f.apply_recorded(
            &env,
            crate::transaction::ChangeOrigin::Human,
            crate::principal::Principal::User,
            None,
            |doc| {
                doc.entities.push(bare_entity("e1"));
                Ok(Command::DeleteEntity {
                    id: StableId::new("e1"),
                })
            },
        )
        .unwrap();
        let (rev, log_size) = (f.revision(), f.log().unwrap().get_log_size());

        let err = f
            .apply_recorded(
                &env,
                crate::transaction::ChangeOrigin::Human,
                crate::principal::Principal::User,
                None,
                |doc| {
                    doc.entities.push(bare_entity("e2"));
                    Err("boom".to_string())
                },
            )
            .unwrap_err();
        assert!(
            matches!(&err, SceneFocusError::RecordedApply(m) if m == "boom"),
            "unexpected error: {err:?}"
        );

        // Partial mutation kept, nothing recorded, counters frozen.
        assert_eq!(entity_ids(&f), ["e1", "e2"]);
        assert_eq!(f.revision(), rev);
        assert_eq!(f.log().unwrap().get_log_size(), log_size);
        assert_eq!(f.dirty(), Some(true));

        // Undo reverts the recorded e1 creation; the partial e2 remains.
        f.undo(&TestApply).unwrap();
        assert_eq!(entity_ids(&f), ["e2"]);
    }

    // TASK-441: `Unfocused` rejects `apply_recorded` exactly like
    // `Empty` — the applier never runs and the retained counter holds.
    #[test]
    fn apply_recorded_on_unfocused_does_not_run_applier() {
        let mut f = SceneFocus::default();
        f.focus(empty_doc());
        f.unfocus();

        let env = envelope(Command::Noop {});
        let ran = std::cell::Cell::new(false);
        let err = f
            .apply_recorded(
                &env,
                crate::transaction::ChangeOrigin::Human,
                crate::principal::Principal::User,
                None,
                |_doc| {
                    ran.set(true);
                    Ok(Command::Noop {})
                },
            )
            .unwrap_err();
        assert!(matches!(err, SceneFocusError::NoActiveScene));
        assert!(!ran.get(), "applier must not run without a focused scene");
        assert_eq!(f.revision(), 1);
    }

    // Suppress dead-code warning for the unused CommandResult import in some
    // test configs.
    #[allow(dead_code)]
    fn _force_use(_: &CommandResult) {}
}
