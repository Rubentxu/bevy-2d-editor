//! `SceneSession` — facade over the focused scene (H2.3; derived from
//! the per-scene session map since TASK-282).
//!
//! Replaces the four coupled invariants that previously lived as thread_locals
//! in `editor-bevy` (`SCENE_DOC`, `OPERATION_LOG`, `DIRTY_FLAG`, plus the
//! `SceneRegistry` slot swap). The four invariants are collapsed into
//! the `SceneFocus` ADT (H2.3) stored in the focused scene's
//! `SceneSessionState::focus` map entry on `EditorSession`, reached
//! through `SceneSessionPort` (`focused_scene_mut` / `focus_scene` /
//! `take_focused_scene`) via `crate::ports_bridge::with_scene_mut`.
//!
//! ## Mapping
//!
//! | This module                | Replaces (H2.3)                                  |
//! | -------------------------- | ------------------------------------------------ |
//! | `with_active_doc`          | `session.focused_scene_mut().doc()`              |
//! | `with_active_doc_mut`      | `session.focused_scene_mut().doc_mut()`          |
//! | `replace_active_doc`       | `focus.focus(new_doc)`                           |
//! | `clear_active_doc`         | `focus.unfocus()`                                |
//! | `with_log`               | `focus.log()`                                    |
//! | `apply_command`            | `focus.apply(env, &ProcessorApply)`              |
//! | `undo`                     | `focus.undo(&ProcessorApply)`                    |
//! | `redo`                     | `focus.redo(&ProcessorApply)`                    |
//! | `mark_dirty` / `clear_dirty` / `is_dirty` | re-exports of `scene_state`     |
//! | `swap_scene`               | `perform_scene_swap` body (still uses registry)  |
//!
//! ## Re-entrancy safe apply_command
//!
//! `apply_command` uses a take/write-back pattern: the focus is extracted
//! from the session sub-state, the session lock is released, `ProcessorApply`
//! runs (which may trigger rebuilds that re-acquire the session lock), then
//! the mutated focus is written back. This prevents deadlock when the
//! processor triggers a preview rebuild that itself calls back into the
//! session.
//!
//! ## Write-back contract (TASK-461)
//!
//! The write-back is the commit point of `apply_command`/`undo`/`redo`:
//! until it lands, the session slot holds `Empty` (focused path retained)
//! and the detached focus — document + history + dirty flag — lives only
//! in the caller's local. A success result is therefore returned ONLY
//! after the write-back lands. Contention (TASK-439 `Contended`) is
//! retried within a bounded budget because the holder is another thread
//! that will release; `Poisoned`/`Absent` are permanent for this session
//! and are NOT retried. If the write-back still cannot land, the focus is
//! handed back inside the typed error ([`ApplyError::FocusNotRestored`] /
//! [`UndoRedoError::FocusNotRestored`]) so ownership and history are never
//! silently dropped, the command is never re-applied blindly, and the
//! caller can recover with [`restore_focused_scene`] once a session lock
//! serves again (or into a fresh root if this one is poisoned).

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::document::SceneDocument;
use crate::operation_log::{OperationLog, ProcessorApply};
use crate::scene_state::{self, with_registry, with_registry_mut};
use editor_model::SceneFocus;
use editor_model::command::CommandEnvelope;
use editor_model::ports::SessionAccess;
use editor_model::scene_focus::{SceneFocusError, SceneFocusObservation};

/// Key used to store/retrieve the "active" scene path in EditorSession.
/// The active scene path is set by `activate_document` in EditorSession
/// and read here to look up the correct per-path sub-state.
pub const ACTIVE_SCENE_PATH: &str = "_active";

/// Run a closure with mutable access to the focused `SceneFocus` (the
/// `SceneSessionState::focus` slot of the focused scene's map entry,
/// derived via its focused path — TASK-282).
///
/// Returns `None` if the session is not yet registered, has been
/// poisoned, or no scene is focused. The closure's return value is
/// passed through. Callers that must *establish* a focus on an unfocused
/// session use the take/write-back pattern (`take_focused_scene` +
/// `focus_scene`) instead of this helper.
fn with_focus_mut<R, F: FnOnce(&mut SceneFocus) -> R>(f: F) -> Option<R> {
    crate::ports_bridge::with_scene_mut(|session| {
        session.focused_scene_mut().map(|focus| f(focus))
    })
    .flatten()
}

/// Result of an `apply_command` call. Mirrors the `CommandResult` shape
/// returned by `dispatch_command` so callers can stay unchanged.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplyResult {
    pub inverse: Option<CommandEnvelope>,
    pub snapshot: SceneDocument,
}

/// What the detached command did before its write-back was attempted
/// (TASK-461): carried inside [`ApplyError::FocusNotRestored`] so the
/// caller always knows whether the mutation lives only in the carried
/// focus (`Applied`) or never happened (`Rejected`, with the mapped
/// error that would have been returned had the restore landed).
#[derive(Debug)]
pub enum DetachedApplyOutcome {
    Applied {
        inverse: Option<CommandEnvelope>,
        snapshot: SceneDocument,
    },
    Rejected(Box<ApplyError>),
}

/// Error type for `apply_command` so the function does not have to
/// return a JSON string at the seam.
#[derive(Debug)]
pub enum ApplyError {
    NoActiveDocument,
    SessionUnavailable,
    Processor(editor_model::command::CommandError),
    Log(editor_model::operation_log::OperationLogError),
    Focus(SceneFocusError),
    /// TASK-461: the command ran detached, but its focus could not be
    /// written back into the session (the session slot was left
    /// `Empty`, focused path retained). This is NEVER a success and
    /// NEVER the plain processor error: the detached `focus` (document
    /// + history + dirty flag, exactly as the command left it) is
    /// carried here so ownership is preserved — recover with
    /// [`restore_focused_scene`] instead of re-applying the command.
    FocusNotRestored {
        access: SessionAccessKind,
        focus: Box<SceneFocus>,
        outcome: Box<DetachedApplyOutcome>,
    },
}

impl std::fmt::Display for DetachedApplyOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Applied { .. } => write!(
                f,
                "command WAS applied and recorded in the carried detached focus"
            ),
            Self::Rejected(e) => write!(f, "command was rejected: {e}"),
        }
    }
}

impl std::fmt::Display for ApplyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoActiveDocument => write!(f, "no scene loaded"),
            Self::SessionUnavailable => write!(f, "editor session unavailable"),
            Self::Processor(m) => write!(f, "processor: {m}"),
            Self::Log(m) => write!(f, "operation log: {m}"),
            Self::Focus(m) => write!(f, "focus: {m}"),
            Self::FocusNotRestored {
                access, outcome, ..
            } => write!(
                f,
                "focus write-back to session failed ({access}); session slot left empty; {outcome} — detached focus carried in error, restore it instead of re-applying"
            ),
        }
    }
}

impl std::error::Error for ApplyError {}

/// Writing through the session ports can fail before the closure
/// ever runs: no composition root is installed, or the session
/// lock stayed contended until the try-lock budget ran out
/// (TASK-337). Write paths return this error instead of silently
/// dropping the mutation behind an `Ok` result.
#[derive(Debug)]
pub enum SceneSessionError {
    SessionUnavailable,
    Focus(SceneFocusError),
}

impl std::fmt::Display for SceneSessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SessionUnavailable => write!(f, "editor session unavailable"),
            Self::Focus(m) => write!(f, "focus: {m}"),
        }
    }
}

impl std::error::Error for SceneSessionError {}

/// Borrow the active `SceneDocument` immutably.
pub fn with_active_doc<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&SceneDocument) -> R,
{
    with_focus_mut(|focus| focus.doc().map(f)).flatten()
}

/// Borrow the active `SceneDocument` mutably.
///
/// Used sparingly; most mutations should go through `apply_command`,
/// `replace_active_doc`, or `swap_scene` so that the other invariants
/// stay consistent.
pub fn with_active_doc_mut<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&mut SceneDocument) -> R,
{
    with_focus_mut(|focus| focus.doc_mut().map(f)).flatten()
}

/// Borrow the active `OperationLog` immutably.
pub fn with_log<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&OperationLog) -> R,
{
    with_focus_mut(|focus| focus.log().map(f)).flatten()
}

/// Replace the active document wholesale. Marks the scene dirty via
/// `SceneFocus::replace_doc`. Does NOT touch the operation log (the caller
/// is responsible for either keeping it or resetting it; this is the contract
/// used by `load_scene_json`).
pub fn replace_active_doc(mut doc: SceneDocument) -> Result<(), SceneSessionError> {
    // TASK-58: materialize Sprite2D material-preset defaults on load so
    // legacy scenes (without the optional keys) stay Inspector-editable
    // through SetComponentField. Authored values are never overwritten.
    for entity in &mut doc.entities {
        for component in &mut entity.components {
            if component.type_id == editor_model::sprite_material::SPRITE2D_TYPE_ID {
                editor_model::sprite_material::ensure_sprite_material_fields(&mut component.values);
            }
        }
    }
    let id = doc.scene_id.clone();
    with_registry_mut(|r| {
        r.store_to(&id, doc.clone(), OperationLog::new_const());
        r.set_current(Some(id));
    });
    // Take/write-back (TASK-282): establishes the focus even when no
    // scene was focused before, preserving the old singleton semantics
    // (`focus` on Empty, `replace_doc` on a live focus).
    // TASK-337: propagate `None` (no root installed / lock budget
    // exhausted) as an error — `load_scene_json` must not report
    // success for a document that never reached the session.
    crate::ports_bridge::with_scene_mut(|s| {
        let mut focus = s.take_focused_scene().unwrap_or_default();
        if focus.is_empty() {
            focus.focus(doc.clone());
        } else {
            let _ = focus.replace_doc(doc.clone());
        }
        s.focus_scene(focus);
    })
    .ok_or(SceneSessionError::SessionUnavailable)?;
    scene_state::mark_dirty();
    Ok(())
}

/// Read the current scene ID as seen by the registry, after the focus settles.
/// Useful in tests for asserting that `swap_scene` advanced the active-id pointer.
pub fn current_scene_id() -> Option<String> {
    with_registry(|r| r.current_id())
}

/// Clear the active focus. The registry is left untouched because the caller
/// usually switches into a different scene immediately after.
pub fn clear_active_doc() {
    with_focus_mut(|f| f.unfocus());
}

/// Why a session access did not run (TASK-461): the payload-free kind
/// of [`SessionAccess`], so errors can name the real state without
/// carrying a closure result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionAccessKind {
    /// Another holder has the session lock (bounded retry may succeed).
    Contended,
    /// A previous holder panicked under the lock; permanent for this
    /// session instance — retrying the same lock never serves again.
    Poisoned,
    /// No session is wired in the installed root (or no root installed).
    Absent,
}

impl std::fmt::Display for SessionAccessKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Contended => write!(f, "lock contended"),
            Self::Poisoned => write!(f, "session lock poisoned"),
            Self::Absent => write!(f, "no session installed"),
        }
    }
}

/// A focus write-back that did not land (TASK-461). The detached
/// `focus` is returned here — never dropped — so the caller retains
/// ownership of document + history and can retry the RESTORE (never
/// the command) via [`restore_focused_scene`].
#[derive(Debug)]
pub struct FocusWriteBackFailure {
    pub access: SessionAccessKind,
    pub focus: SceneFocus,
}

impl std::fmt::Display for FocusWriteBackFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "focus write-back to session failed ({}); detached focus preserved in error",
            self.access
        )
    }
}

impl std::error::Error for FocusWriteBackFailure {}

/// Bounded budget for retrying a CONTENDED write-back (TASK-461).
/// Contention means another thread currently holds the session lock
/// doing bounded work; yielding until it releases is the normal case.
/// The budget is hard: past it the failure is handed back with the
/// focus instead of blocking indefinitely.
const WRITE_BACK_BUDGET: Duration = Duration::from_millis(250);

/// Write `focus` back into the session slot it was taken from
/// (TASK-461). `Contended` is retried until `WRITE_BACK_BUDGET`
/// expires; `Poisoned`/`Absent` fail at once (permanent for this lock
/// instance). On failure the focus comes back inside
/// [`FocusWriteBackFailure`] — this function never drops it.
fn write_back_focus(focus: SceneFocus) -> Result<(), FocusWriteBackFailure> {
    // TASK-456: the deadline is computed lazily on the first
    // Contended outcome. `Instant::now()` panics on
    // wasm32-unknown-unknown with rustc >= 1.96 ("time not
    // implemented on this platform", std sys/time unsupported),
    // and every apply_command on the web path funnels through this
    // write-back — computing the deadline up front made every
    // scene dispatch (PlaceInstance included) trap in the browser.
    // Single-threaded WASM never contends, so the lazy deadline is
    // never evaluated there; native contention semantics are
    // unchanged (budget starts at first contention).
    let mut deadline: Option<Instant> = None;
    let mut focus = focus;
    loop {
        // The closure only runs under the lock (`Present`); on
        // `Contended`/`Poisoned`/`Absent` it never runs, so the
        // Option slot still holds the focus for the failure return.
        let mut slot = Some(focus);
        match crate::ports_bridge::try_with_scene_mut(|s| {
            let taken = slot.take().expect("slot filled before access");
            s.set_focused_scene(taken);
        }) {
            SessionAccess::Present(()) => return Ok(()),
            SessionAccess::Contended => {
                focus = slot.take().expect("closure did not run under contention");
                let deadline = *deadline.get_or_insert_with(|| Instant::now() + WRITE_BACK_BUDGET);
                if Instant::now() >= deadline {
                    return Err(FocusWriteBackFailure {
                        access: SessionAccessKind::Contended,
                        focus,
                    });
                }
                std::thread::yield_now();
            }
            SessionAccess::Poisoned => {
                return Err(FocusWriteBackFailure {
                    access: SessionAccessKind::Poisoned,
                    focus: slot.take().expect("closure did not run on poisoned lock"),
                });
            }
            SessionAccess::Absent => {
                return Err(FocusWriteBackFailure {
                    access: SessionAccessKind::Absent,
                    focus: slot.take().expect("closure did not run without session"),
                });
            }
        }
    }
}

/// Restore a detached focus carried by [`ApplyError::FocusNotRestored`]
/// or [`UndoRedoError::FocusNotRestored`] into the session (TASK-461
/// recovery path). Same bounded contention retry as the original
/// write-back; on failure the focus comes back again in the error.
/// For a poisoned session, install a fresh root/session first, then
/// restore into it — the carried document + history move with the
/// value.
pub fn restore_focused_scene(focus: SceneFocus) -> Result<(), FocusWriteBackFailure> {
    write_back_focus(focus)
}

/// Apply a command to the focused scene, record the inverse in the
/// operation log, and mark the scene dirty.
///
/// ## Re-entrancy safe (H2.3)
///
/// Uses a take/write-back pattern: the `SceneFocus` is extracted from the
/// session sub-state via `SceneSessionPort::take_focused_scene` BEFORE the
/// processor runs, releasing the session lock for the duration of the call.
/// This prevents deadlock if `ProcessorApply` (or any code it calls) needs
/// to re-acquire the session lock for nested operations.
pub fn apply_command(envelope: &CommandEnvelope) -> Result<ApplyResult, ApplyError> {
    // Phase 1: extract focus from the session (drops the Mutex guard).
    // Peek+take under ONE lock acquisition (TASK-461): the slot is only
    // touched when it actually holds a `Focused` value, so the
    // no-active-document path leaves the slot (and its TASK-437
    // retained revision) untouched. A non-`Present` outcome here means
    // the take never ran — the command has NOT run either, the session
    // slot is intact, and retrying the whole call later is safe.
    let mut focus = match crate::ports_bridge::try_with_scene_mut(|s| match s.focused_scene() {
        Some(f) if f.is_focused() => s.take_focused_scene(),
        _ => None,
    }) {
        SessionAccess::Present(Some(f)) => f,
        SessionAccess::Present(None) => return Err(ApplyError::NoActiveDocument),
        _ => return Err(ApplyError::SessionUnavailable),
    };

    // Phase 2: apply the command. The session Mutex is NOT held during
    // this call (we already took the focus out).
    let outcome = match focus.apply(envelope, &ProcessorApply) {
        Ok(o) => o,
        Err(e) => {
            let mapped = match e {
                SceneFocusError::Apply(p) => ApplyError::Processor(p),
                SceneFocusError::Log(l) => ApplyError::Log(l),
                SceneFocusError::NoActiveScene => ApplyError::NoActiveDocument,
                // Never produced by `apply` (only by `apply_recorded`, TASK-405).
                SceneFocusError::RecordedApply(m) => {
                    ApplyError::Focus(SceneFocusError::RecordedApply(m))
                }
            };
            // TASK-461: restore is the commit point of the error path
            // too. The pre-fix code discarded this result: under
            // contention the caller saw the processor error (implying
            // "nothing changed") while the session silently kept
            // `Empty` — the original scene and history were lost.
            // Now a failed restore surfaces as `FocusNotRestored`
            // carrying the untouched focus plus the mapped error.
            return match write_back_focus(focus) {
                Ok(()) => Err(mapped),
                Err(failure) => Err(ApplyError::FocusNotRestored {
                    access: failure.access,
                    focus: Box::new(failure.focus),
                    outcome: Box::new(DetachedApplyOutcome::Rejected(Box::new(mapped))),
                }),
            };
        }
    };

    // Phase 3: write the mutated focus back (TASK-461 commit point).
    // `Ok` is returned ONLY once document + history + focus are
    // coherent in the session. A permanent write-back failure hands
    // the applied focus back in the error — the caller must restore
    // it, never re-apply the command blindly.
    if let Err(failure) = write_back_focus(focus) {
        return Err(ApplyError::FocusNotRestored {
            access: failure.access,
            focus: Box::new(failure.focus),
            outcome: Box::new(DetachedApplyOutcome::Applied {
                inverse: outcome.inverse.clone(),
                snapshot: outcome.snapshot.clone(),
            }),
        });
    }

    scene_state::mark_dirty();
    Ok(ApplyResult {
        inverse: outcome.inverse,
        snapshot: outcome.snapshot,
    })
}

/// Why an undo/redo did not commit (TASK-461): every variant names the
/// real state. `FocusNotRestored` carries the detached focus (with the
/// local applier outcome) so the caller can restore it via
/// [`restore_focused_scene`] instead of losing the scene/history —
/// the failure mode the legacy `Option` form cannot express.
#[derive(Debug)]
pub enum UndoRedoError {
    /// Phase 1 could not take the focus (the take never ran; the
    /// session slot is intact and the operation may be retried later).
    SessionUnavailable { access: SessionAccessKind },
    /// Session reachable, but no scene is focused.
    NoActiveDocument,
    /// The applier failed; the (unchanged) focus WAS restored into
    /// the session, so the operation may be retried after repair.
    Applier(SceneFocusError),
    /// Undo/redo ran detached but the write-back did not land: the
    /// session slot was left `Empty` and the post-operation focus is
    /// carried here. `snapshot` is `Some` iff the applier succeeded
    /// locally; `applier_error` is `Some` iff it failed locally.
    FocusNotRestored {
        access: SessionAccessKind,
        focus: SceneFocus,
        snapshot: Option<SceneDocument>,
        applier_error: Option<Box<SceneFocusError>>,
    },
}

impl std::fmt::Display for UndoRedoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SessionUnavailable { access } => {
                write!(f, "editor session unavailable ({access})")
            }
            Self::NoActiveDocument => write!(f, "no scene loaded"),
            Self::Applier(m) => write!(f, "applier: {m}"),
            Self::FocusNotRestored {
                access,
                snapshot,
                applier_error,
                ..
            } => {
                let outcome = match (snapshot, applier_error) {
                    (Some(_), _) => "operation WAS applied in the carried detached focus",
                    (None, Some(e)) => {
                        return write!(
                            f,
                            "focus write-back to session failed ({access}); session slot left empty; applier had failed: {e} — detached focus carried in error"
                        );
                    }
                    (None, None) => "no local outcome recorded",
                };
                write!(
                    f,
                    "focus write-back to session failed ({access}); session slot left empty; {outcome} — detached focus carried in error, restore it instead of repeating"
                )
            }
        }
    }
}

impl std::error::Error for UndoRedoError {}

/// Shared take → operate → write-back core for undo/redo (TASK-461):
/// `Ok` is returned only after the write-back lands, so document,
/// history cursor and session focus are coherent in the session.
fn undo_redo_typed(
    operate: fn(&mut SceneFocus, &ProcessorApply) -> Result<SceneDocument, SceneFocusError>,
) -> Result<SceneDocument, UndoRedoError> {
    // Phase 1: peek+take under one lock acquisition (slot untouched
    // when nothing is focused).
    let mut focus = match crate::ports_bridge::try_with_scene_mut(|s| match s.focused_scene() {
        Some(f) if f.is_focused() => s.take_focused_scene(),
        _ => None,
    }) {
        SessionAccess::Present(Some(f)) => f,
        SessionAccess::Present(None) => return Err(UndoRedoError::NoActiveDocument),
        SessionAccess::Contended => {
            return Err(UndoRedoError::SessionUnavailable {
                access: SessionAccessKind::Contended,
            });
        }
        SessionAccess::Poisoned => {
            return Err(UndoRedoError::SessionUnavailable {
                access: SessionAccessKind::Poisoned,
            });
        }
        SessionAccess::Absent => {
            return Err(UndoRedoError::SessionUnavailable {
                access: SessionAccessKind::Absent,
            });
        }
    };
    // Restore the taken focus on every exit path (TASK-48): escaping
    // before the write-back would leave `Empty` in the session and
    // drop the active scene when the applier fails.
    let (snapshot, applier_error) = match operate(&mut focus, &ProcessorApply) {
        Ok(snap) => (Some(snap), None),
        Err(e) => (None, Some(e)),
    };
    match write_back_focus(focus) {
        Ok(()) => match (snapshot, applier_error) {
            (Some(snap), None) => {
                scene_state::mark_dirty();
                Ok(snap)
            }
            (None, Some(e)) => Err(UndoRedoError::Applier(e)),
            _ => unreachable!("local outcome is exactly one of snapshot/error"),
        },
        Err(failure) => Err(UndoRedoError::FocusNotRestored {
            access: failure.access,
            focus: failure.focus,
            snapshot,
            applier_error: applier_error.map(Box::new),
        }),
    }
}

/// Undo the most recent command, naming the outcome (TASK-461).
pub fn undo_typed() -> Result<SceneDocument, UndoRedoError> {
    undo_redo_typed(|focus, applier| focus.undo(applier))
}

/// Redo the next command, naming the outcome (TASK-461).
pub fn redo_typed() -> Result<SceneDocument, UndoRedoError> {
    undo_redo_typed(|focus, applier| focus.redo(applier))
}

/// Undo the most recent command in the focused scene's log.
/// Legacy `Option` form: every failure collapses to `None` (see
/// [`undo_typed`] for the unequivocal contract). Transient contention
/// is absorbed by the bounded write-back retry, so `None` now means
/// no active document, applier failure (focus restored), or a
/// permanently unavailable session lock.
pub fn undo() -> Option<SceneDocument> {
    undo_typed().ok()
}

/// Redo the next command in the focused scene's log.
/// Legacy `Option` form; see [`redo_typed`] for the typed contract.
pub fn redo() -> Option<SceneDocument> {
    redo_typed().ok()
}

/// Outcome of one attempt to observe the active scene (TASK-462):
/// the TASK-439 typed session access applied to the TASK-438
/// coherent observation, so the view never has to guess whether
/// "no document" means *no scene is focused* (a valid, publishable
/// state) or *the session could not be read right now* (not a
/// state at all — the last known pair must be kept).
///
/// Distinguishes the four cases the legacy `Option`/empty-pair
/// surface collapses into `(None, "0:")`:
///
/// | Variant     | Meaning                                             | View contract |
/// | ----------- | --------------------------------------------------- | ------------- |
/// | `Observed`  | Lock acquired; the pair is current truth. The empty pair `(None, "0:")` here means genuinely no scene is focused — valid and publishable. A focused-but-empty scene is `Observed(Some(doc))` with a real token. | Publish the pair |
/// | `Contended` | Another holder has the session lock right now (single `try_lock`, TASK-439). Transient. | Keep the last known pair; surface a warning; NEVER publish empty as if it were the state |
/// | `Poisoned`  | A previous holder panicked under the lock; permanent for this session instance. | Keep the last known pair; surface a persistent failure (not an empty scene); recover into a fresh session |
/// | `Absent`    | No session/root is installed on this thread. | Same retention as `Contended` (nothing was read, so nothing may be published as state) |
#[derive(Debug, Clone, PartialEq)]
pub enum SceneObservationOutcome {
    /// One coherent pair from a single read of the focused slot (TASK-438).
    Observed(SceneFocusObservation),
    /// Another holder has the session lock right now; retry later.
    Contended,
    /// The session lock was poisoned by a panicking holder; it will
    /// never serve again in this session instance.
    Poisoned,
    /// No session is wired in the installed root (or no root installed).
    Absent,
}

impl SceneObservationOutcome {
    /// The payload-free access kind for the non-`Observed` variants
    /// (`None` when a coherent pair was read).
    pub fn access_kind(&self) -> Option<SessionAccessKind> {
        match self {
            Self::Observed(_) => None,
            Self::Contended => Some(SessionAccessKind::Contended),
            Self::Poisoned => Some(SessionAccessKind::Poisoned),
            Self::Absent => Some(SessionAccessKind::Absent),
        }
    }

    /// Stable wire name of the access state (TASK-462), carried as
    /// the additive `access` field of the `get_scene_observation`
    /// envelope so the gateway can tell a valid empty pair
    /// (`"present"`) from an unread session.
    pub fn access_str(&self) -> &'static str {
        match self {
            Self::Observed(_) => "present",
            Self::Contended => "contended",
            Self::Poisoned => "poisoned",
            Self::Absent => "absent",
        }
    }
}

impl std::fmt::Display for SceneObservationOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Observed(obs) => write!(
                f,
                "observed (revision {}, document {})",
                obs.revision_token,
                if obs.doc.is_some() {
                    "present"
                } else {
                    "none focused"
                }
            ),
            Self::Contended => write!(f, "session lock contended; last known scene retained"),
            Self::Poisoned => write!(f, "session lock poisoned; scene observation unavailable"),
            Self::Absent => write!(
                f,
                "no editor session installed; scene observation unavailable"
            ),
        }
    }
}

/// Observe the active scene, naming the access outcome (TASK-462):
/// one `try_lock` attempt (TASK-439) whose closure reads the
/// focused slot's coherent pair (TASK-438). Never blocks and never
/// spins — contention is reported, not waited out, because the
/// caller is the view/observation path: it must keep its last
/// known pair during contention instead of publishing an empty
/// scene. Recovery is symmetric: the first attempt that serves
/// again yields a fresh coherent pair, attributed to its own
/// revision token, with no mixing across the gap.
pub fn observe_active_scene() -> SceneObservationOutcome {
    match crate::ports_bridge::try_with_scene(|s| s.focused_scene_observation()) {
        SessionAccess::Present(observation) => SceneObservationOutcome::Observed(observation),
        SessionAccess::Contended => SceneObservationOutcome::Contended,
        SessionAccess::Poisoned => SceneObservationOutcome::Poisoned,
        SessionAccess::Absent => SceneObservationOutcome::Absent,
    }
}

/// One coherent observation of the active scene (TASK-438): the
/// document snapshot and its revision token from a SINGLE read of
/// the focused slot (`SceneFocus::observe` under one session-lock
/// acquisition), so the pair can never straddle a mutation.
/// No session / nothing focused observes as the empty pair
/// `(None, "0:")` — the same values the legacy separate reads
/// report, now sourced from the one observation.
///
/// TASK-462: this legacy form still collapses `Contended` /
/// `Poisoned` / `Absent` into the empty pair (parity with the
/// pre-existing consumers that cannot tell the difference).
/// Observation consumers that must distinguish a genuinely
/// unfocused scene from an unreadable session use
/// [`observe_active_scene`] instead.
pub fn active_scene_observation() -> SceneFocusObservation {
    match observe_active_scene() {
        SceneObservationOutcome::Observed(observation) => observation,
        _ => SceneFocusObservation::empty(),
    }
}

/// Snapshot of the active document, or `None` if no scene is loaded.
/// Legacy separate read (TASK-53 surface), preserved for existing
/// consumers; sourced from the same single-read observation as
/// [`active_scene_observation`] (TASK-438). TASK-462: under session
/// contention/poison this legacy form also reports `None` (the
/// pre-existing collapse, kept for parity) — consumers that must
/// tell "no scene" from "session unreadable" use
/// [`observe_active_scene`].
pub fn snapshot_active_doc() -> Option<SceneDocument> {
    active_scene_observation().doc
}

/// Cheap scalar change token for the active document (TASK-53).
/// `"0:"` when no scene is focused (or no session is registered);
/// otherwise `"{revision}:{scene_id}"` from `SceneFocus`.
/// Legacy separate read, preserved.
///
/// TASK-463: this scalar read does NOT go through
/// [`active_scene_observation`] (TASK-438). The observation clones
/// the whole document (`SceneFocus::observe` clones `doc`), so
/// routing the token through it copied the entire scene just to
/// discard it. This path reads the focused slot directly under the
/// same single `try_lock` and asks it for its token
/// (`SceneFocus::revision_token` formats only the revision counter
/// and the scene-id string — `O(len(scene_id))`, independent of the
/// entity count), so it performs zero document clones. Parity: the
/// token returned is the exact value `active_scene_observation`
/// would report from the same slot state, including the legacy
/// collapse of `Contended` / `Poisoned` / `Absent` to `"0:"`
/// (TASK-462). Consumers that need the document itself keep using
/// [`active_scene_observation`] / [`snapshot_active_doc`].
///
/// Measured (TASK-463, release, 1000 reads, median of 5 rounds;
/// bench `tests/task463_revision_scalar.rs`): scalar read is flat
/// in the entity count — 0.116 ms at 10 entities vs 0.114 ms at
/// 10000 entities — while one full observation per read costs
/// 1.770 ms at 10 entities and 2128.571 ms at 10000 entities on
/// the same machine. The flat scalar cost is the expected
/// signature of performing zero document clones.
pub fn scene_revision_token() -> String {
    match crate::ports_bridge::try_with_scene(|s| {
        s.focused_scene()
            .map(|focus| focus.revision_token())
            .unwrap_or_else(|| "0:".to_string())
    }) {
        SessionAccess::Present(token) => token,
        _ => "0:".to_string(),
    }
}

/// The number of operations in the log, the current cursor, and whether
/// undo/redo are available. Mirrors the JSON returned by `get_log_state`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogStateSnapshot {
    pub size: usize,
    pub cursor: isize,
    pub can_undo: bool,
    pub can_redo: bool,
    /// TASK-138: single unsaved-changes truth for the focused scene
    /// (see [`active_scene_dirty`]). Frontend indicators must use
    /// this, NOT `size > 0` (the log survives a save).
    pub dirty: bool,
}

pub fn log_state_snapshot() -> LogStateSnapshot {
    let dirty = active_scene_dirty();
    with_focus_mut(|f| {
        f.log().map(|log| LogStateSnapshot {
            size: log.get_log_size(),
            cursor: log.get_cursor(),
            can_undo: log.can_undo(),
            can_redo: log.can_redo(),
            dirty,
        })
    })
    .flatten()
    .unwrap_or(LogStateSnapshot {
        size: 0,
        cursor: -1,
        can_undo: false,
        can_redo: false,
        dirty,
    })
}

/// TASK-138 single source of truth for "the focused scene has unsaved
/// changes": never saved, or the focused document differs from the
/// registry baseline (last-saved / loaded / created document). When
/// no registry entry backs the focus (initial default scene), fall
/// back to the focus unsaved flag.
pub fn active_scene_dirty() -> bool {
    let focus_dirty = with_focus_mut(|f| f.dirty()).flatten().unwrap_or(false);
    let doc = snapshot_active_doc();
    let current = with_registry(|r| r.current_id());
    let info = current
        .as_deref()
        .and_then(|id| with_registry(|r| r.baseline_info(id)));
    match (doc, info) {
        (Some(doc), Some((baseline, ever_saved))) => !ever_saved || doc != baseline,
        _ => focus_dirty,
    }
}

/// Mark the focused scene saved (clears the focus unsaved flag).
/// The registry baseline update lives in `SceneRegistry::mark_saved_for`.
/// Returns [`SceneSessionError::SessionUnavailable`] when no
/// session is reachable (TASK-337) instead of silently leaving
/// the scene dirty after a reported save.
pub fn mark_active_saved() -> Result<(), SceneSessionError> {
    with_focus_mut(|f| f.mark_saved())
        .ok_or(SceneSessionError::SessionUnavailable)?
        .map_err(SceneSessionError::Focus)
}

/// TASK-138 real Discard for the focused scene: revert registry entry
/// and focus to the baseline document with a fresh log. Returns the
/// current registry id when an entry backed the focus, else `None`.
pub fn discard_active_scene() -> Result<Option<String>, SceneSessionError> {
    let Some(current) = with_registry(|r| r.current_id()) else {
        return Ok(None);
    };
    let Some(baseline) = with_registry_mut(|r| r.discard_to_baseline(&current)) else {
        return Ok(None);
    };
    let ever_saved = with_registry(|r| r.ever_saved(&current)).unwrap_or(false);
    let log = OperationLog::new_const();
    // Take/write-back so the focus is (re)established even when the
    // session currently has no focused scene (TASK-282). TASK-337:
    // a lost write-back is an error, not a reported discard.
    crate::ports_bridge::with_scene_mut(|s| {
        let mut focus = s.take_focused_scene().unwrap_or_default();
        focus.focus_with_log_and_dirty(baseline, log, !ever_saved);
        s.focus_scene(focus);
    })
    .ok_or(SceneSessionError::SessionUnavailable)?;
    scene_state::mark_dirty();
    Ok(Some(current))
}

/// Persist the active document and log into the registry's slot for
/// `old_id` and load whatever is in `new_id` (or an empty scratch doc if
/// the slot is empty) into the active focus.
pub fn swap_scene(old_id: &str, new_id: &str) -> Result<(), SceneSessionError> {
    // Phase 1: take the current focus and stash into the registry's old_id slot.
    // TASK-337: distinguish "session unreachable" (error) from
    // "session reachable, nothing focused" (scratch doc below).
    let taken = crate::ports_bridge::with_scene_mut(|s| {
        s.take_focused_scene().and_then(|mut f| f.take())
    })
    .ok_or(SceneSessionError::SessionUnavailable)?;
    let (doc, log) = match taken {
        Some((d, l)) => (d, l),
        None => (
            SceneDocument {
                version: "0.1".to_string(),
                scene_id: format!("scratch-{}", crate::time::now_nanos()),
                name: old_id.to_string(),
                entities: Vec::new(),
                instances: std::collections::BTreeMap::new(),
                extension_data: Default::default(),
            },
            OperationLog::new_const(),
        ),
    };

    with_registry_mut(|r| {
        r.store_to(old_id, doc, log);
        r.set_current(Some(new_id.to_string()));
    });

    // Phase 2: load whatever is in the new_id slot (or an empty doc).
    // TASK-138: restore the target entry's unsaved flag instead of
    // forcing clean via focus_with_log.
    let new_pair = with_registry(|r| r.swap_in(new_id));
    if let Some((new_doc, new_log)) = new_pair {
        let was_dirty = with_registry(|r| {
            r.get(new_id)
                .map(|e| !e.ever_saved || e.scene != e.baseline_scene)
        })
        .unwrap_or(false);
        crate::ports_bridge::with_scene_mut(|s| {
            let mut focus = s.take_focused_scene().unwrap_or_default();
            focus.focus_with_log_and_dirty(new_doc, new_log, was_dirty);
            s.focus_scene(focus);
        })
        .ok_or(SceneSessionError::SessionUnavailable)?;
    } else {
        let empty = SceneDocument {
            version: "0.1".to_string(),
            scene_id: new_id.to_string(),
            name: new_id.to_string(),
            entities: Vec::new(),
            instances: std::collections::BTreeMap::new(),
            extension_data: Default::default(),
        };
        with_registry_mut(|r| {
            r.store_to(new_id, empty.clone(), OperationLog::new_const());
        });
        crate::ports_bridge::with_scene_mut(|s| {
            let mut focus = s.take_focused_scene().unwrap_or_default();
            focus.focus(empty);
            s.focus_scene(focus);
        })
        .ok_or(SceneSessionError::SessionUnavailable)?;
    }

    scene_state::mark_dirty();
    Ok(())
}

/// Replace the active document with a freshly built empty doc keyed to `id`.
/// Used after the active scene is deleted so the editor does not leave a
/// stale focused scene.
pub fn replace_with_empty(id: &str) -> Result<(), SceneSessionError> {
    let current_id = with_registry(|r| r.current_id());
    let log = OperationLog::new_const();
    let doc = SceneDocument {
        version: "0.1".to_string(),
        scene_id: id.to_string(),
        name: id.to_string(),
        entities: Vec::new(),
        instances: std::collections::BTreeMap::new(),
        extension_data: Default::default(),
    };

    with_registry_mut(|r| r.store_to(id, doc.clone(), log.clone()));

    if current_id.as_deref() == Some(id) {
        crate::ports_bridge::with_scene_mut(|s| {
            let mut focus = s.take_focused_scene().unwrap_or_default();
            focus.focus_with_log(doc, log);
            s.focus_scene(focus);
        })
        .ok_or(SceneSessionError::SessionUnavailable)?;
    }

    with_registry_mut(|r| r.clear_current_dirty());
    scene_state::mark_dirty();
    Ok(())
}

/// Re-export the dirty-flag accessors so the four coupled invariants
/// can be touched through one namespace.
pub use scene_state::{clear_dirty, is_dirty, mark_dirty};
