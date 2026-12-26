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
//!
//! ## Shared frontier + identity (TASK-481)
//!
//! TASK-461 fixed custody only inside `apply_command`/`undo_typed`. The
//! real dispatch path (`dispatch_command_via_kernel`) kept its own
//! take/write-back: it IGNORED the write-back result, marked dirty and
//! returned the success JSON anyway (or the bare kernel error), silently
//! dropping the detached focus when the session refused it; and the WASM
//! `undo`/`redo` bindings consumed the legacy `Option` form, collapsing
//! empty-history, unavailable-session and `FocusNotRestored` into the
//! same "No scene loaded" message while dropping the carried focus.
//! All three real paths now share ONE frontier — [`take_focused_detached`]
//! / [`write_back_detached`] — which additionally captures the ORIGIN
//! scene path at take time and lands the focus back in THAT slot:
//!
//! - Origin slot still `Empty` (the taken slot): land there. If another
//!   scene became focused meanwhile, the other scene keeps the focus and
//!   its own document/history untouched; the detached scene lands in its
//!   own slot. Both scenes survive a mid-operation focus change.
//! - Origin slot occupied by a NEWER establishment for the same scene
//!   (reload/replace while detached): explicit conflict
//!   ([`FocusConflict`], carried focus) — never clobbered silently.
//!   Recovery is the caller's explicit choice:
//!   [`restore_focused_scene_replacing`] or discard. The mutation is
//!   never re-run.
//! - Nothing focused at landing: the write-back re-establishes its own
//!   scene as focused (the pre-operation state had it focused).
//!
//! Contention behaviour: the session lock is NEVER held during the
//! detached processor/kernel work (take → release → operate → write-back).
//! Only the write-back retries, and only on `Contended` (another holder
//! doing bounded work), within the same 250 ms lazy budget as TASK-461 —
//! transient contention is absorbed, permanent refusal (`Poisoned`,
//! `Absent`, identity conflict) fails at once with the focus carried.
//! There is no retry loop over the operation itself.
//!
//! String seams (`DispatchError`, `JsValue`, `apply_envelope_internal`)
//! cannot carry a `SceneFocus`. When such a seam must report a failed
//! write-back it custodies the detached focus via
//! [`custody_detached_focus`] (one pending focus per thread — bounded
//! custody, never a second scene registry) and reports an error instead
//! of success. Recovery is explicit: [`restore_pending_detached_focus`]
//! lands it without repeating the command.
//!
//! ## Pending custody blocks new extractions (TASK-490)
//!
//! While a detached focus is pending custody, the shared frontier
//! ([`take_focused_detached`]) refuses EVERY new extraction with
//! [`TakeFocusError::PendingCustody`] before touching the session —
//! apply/undo/redo/dispatch are rejected before running, so a second
//! consecutive failure can never evict the pending document/history.
//! Stashing over an occupied slot first tries to restore the occupant
//! and, if that is refused, preserves it and hands the new focus back
//! explicitly ([`stash_detached_focus`] returns `Some`). A failed
//! restore re-custodies the focus ([`PendingRestoreError::StillPending`])
//! instead of handing the only copy to a caller that may drop it.
//! [`pending_custody_status`] lets consumers distinguish clear vs
//! pending custody; typed errors distinguish the operation outcome
//! (applied/rejected/not-run) from the custody outcome
//! (pending/restored).

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::document::SceneDocument;
use crate::operation_log::{OperationLog, ProcessorApply};
use crate::scene_state::{self, with_registry, with_registry_mut};
use editor_model::command::CommandEnvelope;
use editor_model::ids::DocumentPath;
use editor_model::operation_log::OperationLogError;
use editor_model::ports::SessionAccess;
use editor_model::scene_focus::{SceneFocusError, SceneFocusObservation};
use editor_model::SceneFocus;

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
        /// Scene path the focus was taken from (TASK-481 identity).
        origin_path: Option<DocumentPath>,
        outcome: Box<DetachedApplyOutcome>,
    },
    /// TASK-490: the command was REJECTED BEFORE APPLYING because a
    /// detached focus is pending custody on this thread. Nothing ran
    /// and nothing was applied; restore the pending custody and then
    /// retry the command if still wanted.
    PendingCustody {
        origin_path: Option<DocumentPath>,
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
            Self::PendingCustody { origin_path } => write!(
                f,
                "command rejected before applying: detached custody pending for origin '{}' — operation did not run; restore pending custody first, then retry",
                origin_path.as_ref().map(|p| p.as_str()).unwrap_or("<unknown>")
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
    /// TASK-505: refused BEFORE touching session/registry because a
    /// detached focus is pending custody on this thread. Load /
    /// scene-change / discard while pending could evict or shadow the
    /// custodied origin (e.g. `swap_scene` fabricating a scratch doc
    /// into the origin registry slot when the focused slot was taken).
    /// Nothing ran; restore the pending custody first.
    PendingCustody {
        origin_path: Option<DocumentPath>,
    },
}

impl std::fmt::Display for SceneSessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SessionUnavailable => write!(f, "editor session unavailable"),
            Self::Focus(m) => write!(f, "focus: {m}"),
            Self::PendingCustody { origin_path } => write!(
                f,
                "detached custody pending for origin '{}'; restore pending custody first — operation did not run",
                origin_path.as_ref().map(|p| p.as_str()).unwrap_or("<unknown>")
            ),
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
    // TASK-505: loading while custody is pending is incompatible —
    // it would replace/shadow the focused slot and registry entry the
    // custodied origin must land back into. Refuse before any mutation.
    pending_custody_guard()?;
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
    /// TASK-481: the lock WAS acquired, but the origin scene slot was
    /// re-established by someone else while the operation ran detached.
    /// Never produced by observation; only by the write-back frontier.
    FocusConflict,
}

impl std::fmt::Display for SessionAccessKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Contended => write!(f, "lock contended"),
            Self::Poisoned => write!(f, "session lock poisoned"),
            Self::Absent => write!(f, "no session installed"),
            Self::FocusConflict => write!(f, "focus conflict: origin scene was re-established"),
        }
    }
}

/// Why a write-back collided with a newer establishment (TASK-481):
/// the origin scene slot no longer holds the `Empty` left by the take.
#[derive(Debug, Clone, PartialEq)]
pub struct FocusConflict {
    /// Scene path the detached focus was taken from.
    pub origin_path: DocumentPath,
    /// Scene focused at landing time (`None` = nothing focused).
    pub current_focused_path: Option<DocumentPath>,
}

impl std::fmt::Display for FocusConflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.current_focused_path {
            Some(cur) => write!(
                f,
                "origin scene '{}' was re-established while detached (currently focused: '{}')",
                self.origin_path.as_str(),
                cur.as_str()
            ),
            None => write!(
                f,
                "origin scene '{}' was re-established while detached (nothing focused now)",
                self.origin_path.as_str()
            ),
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
    /// Scene path the focus was taken from, when known (TASK-481).
    pub origin_path: Option<DocumentPath>,
    /// `Some` iff `access == SessionAccessKind::FocusConflict`.
    pub conflict: Option<FocusConflict>,
}

impl std::fmt::Display for FocusWriteBackFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.conflict {
            Some(c) => write!(
                f,
                "focus write-back to session failed ({c}); detached focus preserved in error"
            ),
            None => write!(
                f,
                "focus write-back to session failed ({}); detached focus preserved in error",
                self.access
            ),
        }
    }
}

impl std::error::Error for FocusWriteBackFailure {}

/// Bounded budget for retrying a CONTENDED write-back (TASK-461).
/// Contention means another thread currently holds the session lock
/// doing bounded work; yielding until it releases is the normal case.
/// The budget is hard: past it the failure is handed back with the
/// focus instead of blocking indefinitely.
const WRITE_BACK_BUDGET: Duration = Duration::from_millis(250);

/// Why phase 1 of the shared frontier did not take a focus (TASK-481).
#[derive(Debug, Clone, PartialEq)]
pub enum TakeFocusError {
    /// Session reachable, but no scene is focused (or its slot is
    /// currently taken by another detached operation). The command
    /// has NOT run; retrying later is safe.
    NoActiveDocument,
    /// The take never ran (contended/poisoned/absent); the session
    /// slot is intact and the operation may be retried later.
    SessionUnavailable { access: SessionAccessKind },
    /// TASK-490: a detached focus is pending custody on this thread.
    /// The take refused BEFORE touching the session lock, so the
    /// operation has NOT run and the pending document/history cannot
    /// be evicted by a second consecutive failure. Restore the
    /// pending custody first, then retry the operation if wanted.
    PendingCustody {
        origin_path: Option<DocumentPath>,
    },
}

impl std::fmt::Display for TakeFocusError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoActiveDocument => write!(f, "no scene loaded"),
            Self::SessionUnavailable { access } => {
                write!(f, "editor session unavailable ({access})")
            }
            Self::PendingCustody { origin_path } => write!(
                f,
                "detached custody pending for origin '{}'; restore pending custody first — operation did not run",
                origin_path.as_ref().map(|p| p.as_str()).unwrap_or("<unknown>")
            ),
        }
    }
}

impl std::error::Error for TakeFocusError {}

/// A detached focus plus the identity it was taken from (TASK-481).
/// `origin_path` is the focused scene path captured under the SAME
/// lock acquisition as the take; `None` only for manually constructed
/// restores, where the landing path derives from the document id.
#[derive(Debug)]
pub struct DetachedFocus {
    pub focus: SceneFocus,
    pub origin_path: Option<DocumentPath>,
}

/// Phase 1 of the shared frontier (TASK-481): peek + take under ONE
/// lock acquisition, capturing the origin scene path with the take.
/// The slot is only touched when it actually holds a `Focused` value,
/// so the no-active-document path leaves the slot (and its TASK-437
/// retained revision) untouched.
pub fn take_focused_detached() -> Result<DetachedFocus, TakeFocusError> {
    // TASK-490 guard: pending custody blocks every new extraction
    // BEFORE the session lock is touched (no lock widening — the
    // check is a thread-local peek). Running a new operation here
    // could fail its write-back and evict the pending custody.
    if let CustodyStatus::Pending(info) = pending_custody_status() {
        return Err(TakeFocusError::PendingCustody {
            origin_path: info.origin_path,
        });
    }
    match crate::ports_bridge::try_with_scene_mut(|s| {
        let origin_path = s.focused_scene_path();
        match s.focused_scene() {
            Some(f) if f.is_focused() => (origin_path, s.take_focused_scene()),
            _ => (origin_path, None),
        }
    }) {
        SessionAccess::Present((origin_path, Some(focus))) => {
            Ok(DetachedFocus { focus, origin_path })
        }
        SessionAccess::Present((_, None)) => Err(TakeFocusError::NoActiveDocument),
        SessionAccess::Contended => Err(TakeFocusError::SessionUnavailable {
            access: SessionAccessKind::Contended,
        }),
        SessionAccess::Poisoned => Err(TakeFocusError::SessionUnavailable {
            access: SessionAccessKind::Poisoned,
        }),
        SessionAccess::Absent => Err(TakeFocusError::SessionUnavailable {
            access: SessionAccessKind::Absent,
        }),
    }
}

/// Landing decision, executed under the session lock (TASK-481).
/// On conflict the detached focus comes back inside the `Err` —
/// it is never dropped and never written over the occupant.
fn land_detached(
    s: &mut dyn editor_model::SceneSessionPort,
    detached: DetachedFocus,
    replace_conflict: bool,
) -> Result<(), (DetachedFocus, FocusConflict)> {
    let DetachedFocus { focus, origin_path } = detached;
    // Legacy non-focused values keep the pre-TASK-481 write-back shape.
    if !focus.is_focused() {
        s.set_focused_scene(focus);
        return Ok(());
    }
    // Identity: explicit origin wins; otherwise derive from the doc.
    // A doc whose scene id disagrees with an explicit origin can never
    // land silently — that pairing is a programming error surfaced as
    // a conflict, with the focus carried back.
    let current = s.focused_scene_path();
    let doc_scene_id = focus.doc().map(|d| d.scene_id.clone());
    let target = match &origin_path {
        Some(origin) => {
            if doc_scene_id.as_deref() == Some(origin.as_str()) {
                origin.clone()
            } else {
                return Err((
                    DetachedFocus {
                        focus,
                        origin_path: origin_path.clone(),
                    },
                    FocusConflict {
                        origin_path: origin.clone(),
                        current_focused_path: current,
                    },
                ));
            }
        }
        None => DocumentPath::new(doc_scene_id.expect("focused focus carries a doc")),
    };
    let occupant_focused = s
        .scene_state(&target)
        .map(|st| st.focus.is_focused())
        .unwrap_or(false);
    if occupant_focused && !replace_conflict {
        return Err((
            DetachedFocus { focus, origin_path },
            FocusConflict {
                origin_path: target,
                current_focused_path: current,
            },
        ));
    }
    // Sync the TASK-437 observation floor exactly like
    // `set_focused_scene` does, for the branches that store directly.
    let floor_revision = focus.revision();
    if current.as_ref() == Some(&target) {
        s.set_focused_scene(focus);
    } else if current.is_none() {
        {
            let state = s.scene_state_mut(&target);
            if floor_revision > state.observation_revision {
                state.observation_revision = floor_revision;
            }
        }
        s.focus_scene_at(&target, focus);
    } else {
        // Another scene is focused now: land in the ORIGIN slot only.
        // The focused scene, its document and its history are untouched.
        let state = s.scene_state_mut(&target);
        if floor_revision > state.observation_revision {
            state.observation_revision = floor_revision;
        }
        state.focus = focus;
    }
    Ok(())
}

/// Write a detached focus back into the ORIGIN scene slot it was taken
/// from (TASK-481 identity contract; see the module doc). `Contended`
/// is retried until `WRITE_BACK_BUDGET` expires; `Poisoned`/`Absent`/
/// identity conflict fail at once. On failure the focus comes back
/// inside [`FocusWriteBackFailure`] — this function never drops it
/// and never re-runs the operation that produced it.
pub fn write_back_detached(detached: DetachedFocus) -> Result<(), FocusWriteBackFailure> {
    write_back_detached_inner(detached, false)
}

fn write_back_detached_inner(
    detached: DetachedFocus,
    replace_conflict: bool,
) -> Result<(), FocusWriteBackFailure> {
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
    let mut detached = detached;
    loop {
        // The closure only runs under the lock (`Present`); on
        // `Contended`/`Poisoned`/`Absent` it never runs, so the slot
        // still holds the detached focus for the failure return.
        let mut slot = Some(detached);
        match crate::ports_bridge::try_with_scene_mut(|s| {
            let taken = slot.take().expect("slot filled before access");
            land_detached(s, taken, replace_conflict)
        }) {
            SessionAccess::Present(Ok(())) => return Ok(()),
            SessionAccess::Present(Err((back, conflict))) => {
                return Err(FocusWriteBackFailure {
                    access: SessionAccessKind::FocusConflict,
                    focus: back.focus,
                    origin_path: back.origin_path,
                    conflict: Some(conflict),
                });
            }
            SessionAccess::Contended => {
                detached = slot.take().expect("closure did not run under contention");
                let deadline = *deadline.get_or_insert_with(|| Instant::now() + WRITE_BACK_BUDGET);
                if Instant::now() >= deadline {
                    return Err(FocusWriteBackFailure {
                        access: SessionAccessKind::Contended,
                        focus: detached.focus,
                        origin_path: detached.origin_path,
                        conflict: None,
                    });
                }
                std::thread::yield_now();
            }
            SessionAccess::Poisoned => {
                let back = slot.take().expect("closure did not run on poisoned lock");
                return Err(FocusWriteBackFailure {
                    access: SessionAccessKind::Poisoned,
                    focus: back.focus,
                    origin_path: back.origin_path,
                    conflict: None,
                });
            }
            SessionAccess::Absent => {
                let back = slot.take().expect("closure did not run without session");
                return Err(FocusWriteBackFailure {
                    access: SessionAccessKind::Absent,
                    focus: back.focus,
                    origin_path: back.origin_path,
                    conflict: None,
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
/// value. TASK-481: the landing slot derives from the document's own
/// scene id, so restoring can never overwrite a DIFFERENT scene that
/// is focused now; a same-scene occupant is an explicit
/// [`FocusConflict`] (see [`restore_focused_scene_replacing`]).
pub fn restore_focused_scene(focus: SceneFocus) -> Result<(), FocusWriteBackFailure> {
    write_back_detached(DetachedFocus {
        focus,
        origin_path: None,
    })
}

/// Explicit-conflict recovery (TASK-481): land the carried focus into
/// its origin slot REPLACING any newer same-scene establishment. This
/// is the caller's deliberate decision after a [`FocusConflict`]; the
/// occupant document/history are discarded by this call. It never
/// re-runs the detached operation.
pub fn restore_focused_scene_replacing(focus: SceneFocus) -> Result<(), FocusWriteBackFailure> {
    write_back_detached_inner(
        DetachedFocus {
            focus,
            origin_path: None,
        },
        true,
    )
}

thread_local! {
    /// Bounded custody for string seams (TASK-481): ONE pending
    /// detached focus per thread. Not a scene registry — it holds at
    /// most the single focus a failed write-back could not carry
    /// through a `String`/`JsValue` error, until explicit restore.
    static PENDING_DETACHED_FOCUS: std::cell::RefCell<Option<DetachedFocus>> =
        const { std::cell::RefCell::new(None) };
}

/// Observation of the pending custody slot (TASK-490): identity of
/// the custodied focus WITHOUT taking it, so consumers can tell
/// clear vs pending custody (and which origin/revision is at stake)
/// while the value itself stays custodied.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingCustodyInfo {
    /// Scene path the pending focus was taken from, when known.
    pub origin_path: Option<DocumentPath>,
    /// Scene id of the pending document, when focused.
    pub scene_id: Option<String>,
    /// Revision counter of the pending focus at custody time.
    pub revision: u64,
}

/// Custody state of this thread (TASK-490): `Clear` = no detached
/// focus awaits restore; `Pending` = exactly one does. Distinct
/// from the operation outcome (applied/rejected/not-run) carried by
/// the typed operation errors.
#[derive(Debug, Clone, PartialEq)]
pub enum CustodyStatus {
    Clear,
    Pending(PendingCustodyInfo),
}

impl CustodyStatus {
    /// Whether a detached focus is pending restore.
    pub fn is_pending(&self) -> bool {
        matches!(self, Self::Pending(_))
    }
}

/// TASK-505 guard for load / scene-change / discard seams: while a
/// detached focus is pending custody those operations must not take,
/// replace or store the focused scene (origin + history stay exactly
/// as custodied, no substitute scene is fabricated). The check is a
/// thread-local peek — no session lock is touched on refusal.
fn pending_custody_guard() -> Result<(), SceneSessionError> {
    match pending_custody_status() {
        CustodyStatus::Pending(info) => Err(SceneSessionError::PendingCustody {
            origin_path: info.origin_path,
        }),
        CustodyStatus::Clear => Ok(()),
    }
}

/// Current custody status on this thread (TASK-490).
pub fn pending_custody_status() -> CustodyStatus {
    PENDING_DETACHED_FOCUS.with(|cell| {
        cell.borrow()
            .as_ref()
            .map(|d| {
                CustodyStatus::Pending(PendingCustodyInfo {
                    origin_path: d.origin_path.clone(),
                    scene_id: d.focus.doc().map(|doc| doc.scene_id.clone()),
                    revision: d.focus.revision(),
                })
            })
            .unwrap_or(CustodyStatus::Clear)
    })
}

/// Stash a detached focus whose write-back failed at a seam that
/// cannot carry it (TASK-481; contract hardened in TASK-490).
///
/// - Slot free: the focus becomes the pending custody; returns `None`.
/// - Slot occupied: the occupant is first offered to the session
///   via [`write_back_detached`]. If it lands, the new focus takes
///   the slot; returns `None`. If the occupant is refused again it
///   is RE-CUSTODIED untouched and the NEW focus is returned in
///   `Some` — handed back explicitly, never silently swapped in
///   over (or dropped alongside) the previous pending custody.
///   Custody therefore never holds two values (no queue) and never
///   loses the first one to a second consecutive failure.
pub fn stash_detached_focus(detached: DetachedFocus) -> Option<DetachedFocus> {
    // Take the occupant out first (borrow released) so the restore
    // attempt below never runs under the custody borrow.
    let occupant = PENDING_DETACHED_FOCUS.with(|cell| cell.borrow_mut().take());
    match occupant {
        None => {
            PENDING_DETACHED_FOCUS.with(|cell| cell.borrow_mut().replace(detached));
            None
        }
        Some(prev) => match write_back_detached(prev) {
            Ok(()) => {
                PENDING_DETACHED_FOCUS.with(|cell| cell.borrow_mut().replace(detached));
                None
            }
            Err(failure) => {
                // Previous pending preserved exactly as it was; the
                // new focus goes back to the caller explicitly.
                PENDING_DETACHED_FOCUS.with(|cell| {
                    cell.borrow_mut().replace(DetachedFocus {
                        focus: failure.focus,
                        origin_path: failure.origin_path,
                    })
                });
                Some(detached)
            }
        },
    }
}

/// Take the pending detached focus, if any (TASK-481). Taking it is
/// an explicit ownership transfer: custody becomes `Clear` and the
/// caller now owns document + history (restore or discard them).
pub fn take_pending_detached_focus() -> Option<DetachedFocus> {
    PENDING_DETACHED_FOCUS.with(|cell| cell.borrow_mut().take())
}

/// Whether a detached focus is pending restore on this thread.
pub fn has_pending_detached_focus() -> bool {
    PENDING_DETACHED_FOCUS.with(|cell| cell.borrow().is_some())
}

/// Outcome of [`custody_detached_focus`] (TASK-490): the explicit
/// custody result every string seam reports from. `Pending` is the
/// only outcome reachable from a real operation (the take guard
/// refuses new extractions while custody is pending); the
/// `PreviousPreserved*` outcomes cover a direct second stash and
/// guarantee the FIRST pending custody is never the lost one.
#[derive(Debug, Clone, PartialEq)]
pub enum CustodyReport {
    /// The focus is now the (single) pending custody.
    Pending {
        origin_path: Option<DocumentPath>,
    },
    /// A previous pending custody could not be restored and stays
    /// pending; the new focus landed directly in the session, so
    /// nothing was lost.
    PreviousPreservedLanded {
        pending_origin_path: Option<DocumentPath>,
        landed_origin_path: Option<DocumentPath>,
    },
    /// A previous pending custody could not be restored and stays
    /// pending; the new focus could neither be custodied nor
    /// landed and was NOT preserved. Reported explicitly — never
    /// silent. Unreachable from real operations under the
    /// [`take_focused_detached`] guard.
    PreviousPreservedUnlanded {
        pending_origin_path: Option<DocumentPath>,
        rejected_origin_path: Option<DocumentPath>,
    },
}

impl CustodyReport {
    /// Origin of the custody still pending after the call.
    pub fn pending_origin_path(&self) -> &Option<DocumentPath> {
        match self {
            Self::Pending { origin_path } => origin_path,
            Self::PreviousPreservedLanded {
                pending_origin_path,
                ..
            } => pending_origin_path,
            Self::PreviousPreservedUnlanded {
                pending_origin_path,
                ..
            } => pending_origin_path,
        }
    }
}

/// Centralized seam custody (TASK-490): custody a detached focus
/// whose write-back failed at a seam that cannot carry it, with an
/// explicit [`CustodyReport`]. All string seams (`undo`/`redo`
/// legacy forms, `undo_redo_failure_message`, kernel dispatch,
/// `apply_envelope_internal`) go through here — there is no second
/// eviction policy. A handed-back focus (previous pending refused
/// its restore) gets one direct landing attempt so that, whenever
/// possible, nothing is lost on either side.
pub fn custody_detached_focus(detached: DetachedFocus) -> CustodyReport {
    let origin_path = detached.origin_path.clone();
    match stash_detached_focus(detached) {
        None => CustodyReport::Pending { origin_path },
        Some(back) => {
            let landed_origin_path = back.origin_path.clone();
            let pending_origin_path = match pending_custody_status() {
                CustodyStatus::Pending(info) => info.origin_path,
                CustodyStatus::Clear => None,
            };
            match write_back_detached(back) {
                Ok(()) => CustodyReport::PreviousPreservedLanded {
                    pending_origin_path,
                    landed_origin_path,
                },
                Err(failure) => CustodyReport::PreviousPreservedUnlanded {
                    pending_origin_path,
                    rejected_origin_path: failure.origin_path,
                },
            }
        }
    }
}

/// Why [`restore_pending_detached_focus`] did not land the focus.
#[derive(Debug)]
pub enum PendingRestoreError {
    /// No detached focus is pending on this thread (custody clear).
    NoPending,
    /// The landing was refused again; custody is RETAINED — the
    /// focus is back in the pending slot, not handed to the caller.
    /// `access`/`conflict` name the refusal exactly as the original
    /// write-back failure did; retry the restore later (e.g. into a
    /// fresh root), never repeat the operation that produced it.
    StillPending {
        access: SessionAccessKind,
        origin_path: Option<DocumentPath>,
        conflict: Option<FocusConflict>,
    },
}

impl std::fmt::Display for PendingRestoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoPending => write!(f, "no pending detached focus to restore"),
            Self::StillPending {
                access, conflict, ..
            } => match conflict {
                Some(c) => write!(
                    f,
                    "pending detached focus could not be restored ({c}); custody retained — restore again later, do not repeat the operation"
                ),
                None => write!(
                    f,
                    "pending detached focus could not be restored ({access}); custody retained — restore again later, do not repeat the operation"
                ),
            },
        }
    }
}

impl std::error::Error for PendingRestoreError {}

/// Restore the pending detached focus custodied by a string seam
/// (TASK-481; retention hardened in TASK-490). Lands document +
/// history in their ORIGIN slot WITHOUT repeating the
/// command/undo/redo that produced them, and never overwrites a
/// different focused scene. On refusal the focus is RE-CUSTODIED
/// and [`PendingRestoreError::StillPending`] is returned — the
/// only copy is never handed out for the caller to drop.
/// TASK-505: an effective landing marks the preview dirty (existing
/// rebuild invalidation); a clear/`StillPending` attempt does not.
pub fn restore_pending_detached_focus() -> Result<(), PendingRestoreError> {
    let detached = take_pending_detached_focus().ok_or(PendingRestoreError::NoPending)?;
    match write_back_detached(detached) {
        Ok(()) => {
            // TASK-505: only an EFFECTIVE recovery (a focus actually
            // landed) schedules the preview/observation rebuild, via
            // the existing preview-dirty invalidation. `NoPending`
            // (clear) and `StillPending` land nothing and leave the
            // preview flag untouched.
            scene_state::mark_dirty();
            Ok(())
        }
        Err(failure) => {
            // Retain custody. The slot is empty here: we took the
            // occupant above and `write_back_detached` never touches
            // the custody slot, so nothing can have intervened on
            // this thread. The defensive landed attempt covers the
            // impossible remainder explicitly instead of dropping it.
            let evicted = PENDING_DETACHED_FOCUS.with(|cell| {
                cell.borrow_mut().replace(DetachedFocus {
                    focus: failure.focus,
                    origin_path: failure.origin_path.clone(),
                })
            });
            if let Some(prev) = evicted {
                let _ = write_back_detached(prev);
            }
            Err(PendingRestoreError::StillPending {
                access: failure.access,
                origin_path: failure.origin_path,
                conflict: failure.conflict,
            })
        }
    }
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
    // Phase 1: shared frontier take (TASK-481) — peek+take+origin under
    // ONE lock acquisition. A failed take means the command has NOT
    // run and the session slot is intact; retrying later is safe.
    let DetachedFocus {
        focus: mut detached_focus,
        origin_path,
    } = match take_focused_detached() {
        Ok(d) => d,
        Err(TakeFocusError::NoActiveDocument) => return Err(ApplyError::NoActiveDocument),
        Err(TakeFocusError::SessionUnavailable { .. }) => {
            return Err(ApplyError::SessionUnavailable);
        }
        Err(TakeFocusError::PendingCustody { origin_path }) => {
            return Err(ApplyError::PendingCustody { origin_path });
        }
    };

    // Phase 2: apply the command. The session Mutex is NOT held during
    // this call (we already took the focus out).
    let outcome = match detached_focus.apply(envelope, &ProcessorApply) {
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
            return match write_back_detached(DetachedFocus {
                focus: detached_focus,
                origin_path: origin_path.clone(),
            }) {
                Ok(()) => Err(mapped),
                Err(failure) => Err(ApplyError::FocusNotRestored {
                    access: failure.access,
                    focus: Box::new(failure.focus),
                    origin_path: failure.origin_path,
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
    if let Err(failure) = write_back_detached(DetachedFocus {
        focus: detached_focus,
        origin_path,
    }) {
        return Err(ApplyError::FocusNotRestored {
            access: failure.access,
            focus: Box::new(failure.focus),
            origin_path: failure.origin_path,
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
        /// Scene path the focus was taken from (TASK-481 identity).
        origin_path: Option<DocumentPath>,
        snapshot: Option<SceneDocument>,
        applier_error: Option<Box<SceneFocusError>>,
    },
    /// TASK-490: undo/redo was REJECTED BEFORE RUNNING because a
    /// detached focus is pending custody on this thread. Nothing
    /// ran; restore the pending custody and then retry if wanted.
    PendingCustody {
        origin_path: Option<DocumentPath>,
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
            Self::PendingCustody { origin_path } => write!(
                f,
                "operation rejected before running: detached custody pending for origin '{}' — nothing ran; restore pending custody first, then retry",
                origin_path.as_ref().map(|p| p.as_str()).unwrap_or("<unknown>")
            ),
        }
    }
}

impl std::error::Error for UndoRedoError {}

/// TASK-509: one undo/redo operation attributed to itself — the
/// post-operation snapshot, the revision token of that snapshot and
/// the resulting log state, all captured from the SAME detached
/// focus in the SAME gesture (after the applier ran, before the
/// write-back). The write-back lands that very focus value without
/// moving its revision counter (`land_detached` stores it as-is),
/// so the captured token is exactly the token the landed document
/// carries. Consumers never recompose this triple from later
/// reads, where an interleaved mutation could substitute its own
/// revision/log behind a correct undo result (or vice versa).
#[derive(Debug, Clone, Serialize)]
pub struct UndoRedoAttribution {
    pub snapshot: SceneDocument,
    pub revision: String,
    pub log: LogStateSnapshot,
}

/// Capture the attribution triple from the detached focus itself:
/// snapshot and token and log read from one `&SceneFocus`, so no
/// mutation can land between the halves (TASK-438 structural
/// coherence, applied to the history seam).
pub fn attribution_from_focus(focus: &SceneFocus, snapshot: SceneDocument) -> UndoRedoAttribution {
    UndoRedoAttribution {
        revision: focus.revision_token(),
        log: log_snapshot_of(focus),
        snapshot,
    }
}

/// Log fields of one focus (TASK-509): the same fields
/// [`log_state_snapshot`] publishes, but read from THIS focus
/// instead of re-acquiring the session slot. `dirty` is the
/// focus unsaved flag at capture time.
fn log_snapshot_of(focus: &SceneFocus) -> LogStateSnapshot {
    match focus.log() {
        Some(log) => LogStateSnapshot {
            size: log.get_log_size(),
            cursor: log.get_cursor(),
            can_undo: log.can_undo(),
            can_redo: log.can_redo(),
            dirty: focus.dirty().unwrap_or(false),
        },
        None => LogStateSnapshot {
            size: 0,
            cursor: -1,
            can_undo: false,
            can_redo: false,
            dirty: false,
        },
    }
}

/// The attribution a `FocusNotRestored` failure carries when the
/// operation WAS applied locally in the detached focus (TASK-509):
/// the applied-but-unobserved outcome keeps its own snapshot,
/// revision and log so the consumer can tell it apart from the
/// empty-history and never-ran causes without re-observing (which
/// could credit a foreign operation instead).
pub fn detached_attribution(err: &UndoRedoError) -> Option<UndoRedoAttribution> {
    match err {
        UndoRedoError::FocusNotRestored {
            focus,
            snapshot: Some(snapshot),
            ..
        } => Some(attribution_from_focus(focus, snapshot.clone())),
        _ => None,
    }
}

/// Shared take → operate → write-back core for undo/redo (TASK-461):
/// `Ok` is returned only after the write-back lands, so document,
/// history cursor and session focus are coherent in the session.
fn undo_redo_typed(
    operate: fn(&mut SceneFocus, &ProcessorApply) -> Result<SceneDocument, SceneFocusError>,
) -> Result<SceneDocument, UndoRedoError> {
    undo_redo_attributed(operate).map(|attribution| attribution.snapshot)
}

/// TASK-509 attributed core: like [`undo_redo_typed`], but the
/// success value carries snapshot + revision + log captured from
/// the operated focus before write-back (see
/// [`UndoRedoAttribution`]). The `FocusNotRestored` failure still
/// carries its detached focus/snapshot for
/// [`detached_attribution`].
fn undo_redo_attributed(
    operate: fn(&mut SceneFocus, &ProcessorApply) -> Result<SceneDocument, SceneFocusError>,
) -> Result<UndoRedoAttribution, UndoRedoError> {
    // Phase 1: shared frontier take (TASK-481) — peek+take+origin under
    // one lock acquisition (slot untouched when nothing is focused).
    let DetachedFocus {
        mut focus,
        origin_path,
    } = match take_focused_detached() {
        Ok(d) => d,
        Err(TakeFocusError::NoActiveDocument) => return Err(UndoRedoError::NoActiveDocument),
        Err(TakeFocusError::SessionUnavailable { access }) => {
            return Err(UndoRedoError::SessionUnavailable { access });
        }
        Err(TakeFocusError::PendingCustody { origin_path }) => {
            return Err(UndoRedoError::PendingCustody { origin_path });
        }
    };
    // Restore the taken focus on every exit path (TASK-48): escaping
    // before the write-back would leave `Empty` in the session and
    // drop the active scene when the applier fails.
    let (snapshot, applier_error) = match operate(&mut focus, &ProcessorApply) {
        Ok(snap) => (Some(snap), None),
        Err(e) => (None, Some(e)),
    };
    // TASK-509: capture this operation's own attribution from the
    // operated focus BEFORE the write-back moves it — revision and
    // log of the result the applier just produced, never a later
    // re-read another mutation could have replaced.
    let attribution = match &snapshot {
        Some(snap) => Some(attribution_from_focus(&focus, snap.clone())),
        None => None,
    };
    match write_back_detached(DetachedFocus { focus, origin_path }) {
        Ok(()) => match (snapshot, applier_error) {
            (Some(_snap), None) => {
                scene_state::mark_dirty();
                Ok(attribution.expect("snapshot present implies attribution captured"))
            }
            (None, Some(e)) => Err(UndoRedoError::Applier(e)),
            _ => unreachable!("local outcome is exactly one of snapshot/error"),
        },
        Err(failure) => Err(UndoRedoError::FocusNotRestored {
            access: failure.access,
            focus: failure.focus,
            origin_path: failure.origin_path,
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

/// Undo the most recent command with its own attribution (TASK-509):
/// snapshot + revision token + resulting log state captured from
/// the operated focus in the same gesture — see
/// [`UndoRedoAttribution`]. Failures keep the
/// [`detached_attribution`] lane for the applied-but-unlanded case.
pub fn undo_attributed() -> Result<UndoRedoAttribution, UndoRedoError> {
    undo_redo_attributed(|focus, applier| focus.undo(applier))
}

/// Redo the next command with its own attribution (TASK-509); see
/// [`undo_attributed`].
pub fn redo_attributed() -> Result<UndoRedoAttribution, UndoRedoError> {
    undo_redo_attributed(|focus, applier| focus.redo(applier))
}

/// Undo the most recent command in the focused scene's log.
/// Legacy `Option` form: every failure collapses to `None` (see
/// [`undo_typed`] for the unequivocal contract). Transient contention
/// is absorbed by the bounded write-back retry, so `None` now means
/// no active document, applier failure (focus restored), or a
/// permanently unavailable session lock. TASK-481: a
/// `FocusNotRestored` outcome no longer drops the carried focus into
/// the void — it is custodied as the pending detached focus
/// ([`custody_detached_focus`]; recover with
/// [`restore_pending_detached_focus`]) before `None` is returned,
/// so document + history survive the `Option` collapse. TASK-490:
/// while custody is pending, typed undo/redo reject BEFORE running
/// (`PendingCustody`), so this legacy form returns `None` without
/// running anything and without touching the pending custody.
pub fn undo() -> Option<SceneDocument> {
    match undo_typed() {
        Ok(snap) => Some(snap),
        Err(UndoRedoError::FocusNotRestored {
            focus, origin_path, ..
        }) => {
            let _ = custody_detached_focus(DetachedFocus { focus, origin_path });
            None
        }
        Err(_) => None,
    }
}

/// Redo the next command in the focused scene's log.
/// Legacy `Option` form; see [`redo_typed`] for the typed contract
/// and [`undo`] for the TASK-481 pending-custody behaviour.
pub fn redo() -> Option<SceneDocument> {
    match redo_typed() {
        Ok(snap) => Some(snap),
        Err(UndoRedoError::FocusNotRestored {
            focus, origin_path, ..
        }) => {
            let _ = custody_detached_focus(DetachedFocus { focus, origin_path });
            None
        }
        Err(_) => None,
    }
}

/// Which history operation a failure message describes (TASK-481).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UndoRedoOp {
    Undo,
    Redo,
}

impl std::fmt::Display for UndoRedoOp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Undo => write!(f, "Undo"),
            Self::Redo => write!(f, "Redo"),
        }
    }
}

/// Stable machine-readable cause code for a failed undo/redo
/// (TASK-509), mirroring [`undo_redo_failure_message`]'s taxonomy
/// one-to-one so consumers branch on `code`, never on message
/// text. The strings are the wire contract shared with the
/// frontend (`EditorGateway` `NOTHING_TO_UNDO_CODE` /
/// `NOTHING_TO_REDO_CODE` / `HISTORY_NO_ACTIVE_DOCUMENT_CODE` /
/// `HISTORY_SESSION_UNAVAILABLE_CODE` / `CUSTODY_PENDING_CODE` /
/// `HISTORY_FOCUS_NOT_RESTORED_CODE` / `HISTORY_APPLIER_ERROR_CODE`):
/// empty history, never-ran refusals and the
/// applied-but-unlanded `FocusNotRestored` case stay distinct, and
/// none of them is a retry of the operation (the applied-detached
/// case explicitly forbids repeating it — see the message).
pub fn undo_redo_failure_code(err: &UndoRedoError, _op: UndoRedoOp) -> &'static str {
    match err {
        UndoRedoError::NoActiveDocument => "no_active_document",
        UndoRedoError::PendingCustody { .. } => "custody_pending",
        UndoRedoError::SessionUnavailable { .. } => "session_unavailable",
        UndoRedoError::Applier(SceneFocusError::Log(OperationLogError::NothingToUndo)) => {
            "nothing_to_undo"
        }
        UndoRedoError::Applier(SceneFocusError::Log(OperationLogError::NothingToRedo)) => {
            "nothing_to_redo"
        }
        UndoRedoError::Applier(_) => "applier_error",
        UndoRedoError::FocusNotRestored { .. } => "focus_not_restored",
    }
}

/// Consumer-facing message for a failed undo/redo (TASK-481), shared
/// by the WASM bindings so every cause stays distinct:
///
/// - empty history (`NothingToUndo`/`NothingToRedo`) is NOT "no scene
///   loaded" (the TASK-484 residue: the `Option` form mapped both to
///   the same misleading text);
/// - unavailable session names the access kind and that nothing ran;
/// - `FocusNotRestored` custodies the carried focus as pending
///   custody and says the operation DID run detached — repeat
///   nothing, restore the pending focus instead;
/// - `PendingCustody` (TASK-490) says nothing ran, names the pending
///   origin, and forbids nothing about a retry AFTER restore: the
///   operation was NOT applied, so it is not a repeat to run it then.
pub fn undo_redo_failure_message(err: UndoRedoError, op: UndoRedoOp) -> String {
    match err {
        UndoRedoError::NoActiveDocument => {
            "No scene loaded — call load_scene_json first".to_string()
        }
        UndoRedoError::PendingCustody { origin_path } => {
            format!(
                "{op} did not run — detached custody pending for origin '{}'; \
                 restore pending custody first (restore_pending_detached_focus), \
                 then retry the {op}; nothing was applied or repeated",
                origin_path.as_ref().map(|p| p.as_str()).unwrap_or("<unknown>")
            )
        }
        UndoRedoError::SessionUnavailable { access } => {
            format!("Editor session unavailable ({access}); {op} did not run and may be retried")
        }
        UndoRedoError::Applier(SceneFocusError::Log(OperationLogError::NothingToUndo)) => {
            "Nothing to undo — the scene history is empty".to_string()
        }
        UndoRedoError::Applier(SceneFocusError::Log(OperationLogError::NothingToRedo)) => {
            "Nothing to redo — the scene history is at its latest entry".to_string()
        }
        UndoRedoError::Applier(e) => format!("{op} failed: {e}"),
        UndoRedoError::FocusNotRestored {
            access,
            focus,
            origin_path,
            snapshot,
            applier_error,
        } => {
            let report = custody_detached_focus(DetachedFocus { focus, origin_path });
            let outcome = match (snapshot, applier_error) {
                (Some(_), _) => format!("{op} WAS applied in the detached focus"),
                (None, Some(e)) => format!("{op} was rejected locally ({e})"),
                (None, None) => format!("{op} outcome unrecorded"),
            };
            let custody_clause = match &report {
                CustodyReport::Pending { .. } => String::new(),
                CustodyReport::PreviousPreservedLanded {
                    pending_origin_path,
                    ..
                } => format!(
                    "; previous pending custody preserved for origin '{}' and this focus landed directly — restore the pending custody, do not repeat the {op}",
                    pending_origin_path
                        .as_ref()
                        .map(|p| p.as_str())
                        .unwrap_or("<unknown>")
                ),
                CustodyReport::PreviousPreservedUnlanded {
                    pending_origin_path,
                    ..
                } => format!(
                    "; previous pending custody preserved for origin '{}'; this detached focus could not be custodied or landed and was NOT preserved — do not repeat the {op}",
                    pending_origin_path
                        .as_ref()
                        .map(|p| p.as_str())
                        .unwrap_or("<unknown>")
                ),
            };
            format!(
                "Focus write-back to session failed ({access}); {outcome}; \
                 detached scene and history preserved for restore_pending_detached_focus — \
                 do not repeat the {op}{custody_clause}"
            )
        }
    }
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

/// TASK-504 (R12-A): how the CURRENT focus relates to a persisted
/// snapshot identity (`scene_id` + focus revision captured before the
/// deferred write). The save receipt reports this verbatim; only
/// `Current` may clear the focus dirty flag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FocusSaveConfirmation {
    /// The persisted revision is still focused: name stamped, dirty
    /// cleared — the focused document IS the persisted document.
    Current {
        /// Focus revision after confirmation (== persisted revision).
        revision: u64,
    },
    /// Same scene, edited after the snapshot: name stamped (identity
    /// sync, TASK-138) but dirty preserved — the draft is ahead of
    /// what was persisted.
    Advanced {
        /// Focus revision now (greater than the persisted one).
        current_revision: u64,
    },
    /// Another scene is focused now: left completely untouched (no
    /// rename, no dirty change) — the persisted snapshot belongs to
    /// the registry destination, not to this focus.
    OtherScene {
        /// Scene id of the currently focused document.
        current_scene_id: String,
        /// Focus revision of the currently focused document.
        current_revision: u64,
    },
    /// No scene is focused (empty/unfocused slot): nothing to stamp
    /// or clear.
    NoneFocused,
}

impl FocusSaveConfirmation {
    /// Receipt wire name (`current` / `advanced` / `otherScene` / `none`).
    pub fn state_str(&self) -> &'static str {
        match self {
            Self::Current { .. } => "current",
            Self::Advanced { .. } => "advanced",
            Self::OtherScene { .. } => "otherScene",
            Self::NoneFocused => "none",
        }
    }

    /// Focus revision to report on the receipt (`0` when unfocused).
    pub fn current_revision(&self) -> u64 {
        match self {
            Self::Current { revision } => *revision,
            Self::Advanced { current_revision } => *current_revision,
            Self::OtherScene { current_revision, .. } => *current_revision,
            Self::NoneFocused => 0,
        }
    }

    /// Focused scene id when another scene is focused, else `None`.
    pub fn current_scene_id(&self) -> Option<&str> {
        match self {
            Self::OtherScene { current_scene_id, .. } => Some(current_scene_id),
            _ => None,
        }
    }

    /// True only for `Current` — the one case where the registry
    /// working scene may be synced to the persisted snapshot and the
    /// focus dirty flag may clear.
    pub fn is_current(&self) -> bool {
        matches!(self, Self::Current { .. })
    }
}

/// TASK-504 (R12-A): confirm a completed deferred write against the
/// focus AS IT IS NOW. The persisted identity (`scene_id`, `revision`
/// from the pre-write snapshot) is compared with the currently
/// focused document under one `with_focus_mut` borrow:
///
/// - same scene + same revision → stamp `stamped_name`, clear dirty
///   (`Current`);
/// - same scene + newer revision → stamp the name, keep dirty
///   (`Advanced`): the user edited during the write, and that draft
///   must not be marked saved;
/// - different scene / nothing focused → touch nothing (`OtherScene`
///   / `NoneFocused`): a late save landing must never rename or clean
///   the scene the user moved to.
///
/// The name stamp goes through `doc_mut`, which neither records a log
/// entry nor moves the revision (the TASK-138 save-baseline sync).
pub fn confirm_focus_saved(
    scene_id: &str,
    revision: u64,
    stamped_name: &str,
) -> Result<FocusSaveConfirmation, SceneSessionError> {
    match with_focus_mut(|focus| {
        let Some(doc) = focus.doc() else {
            return FocusSaveConfirmation::NoneFocused;
        };
        if doc.scene_id != scene_id {
            return FocusSaveConfirmation::OtherScene {
                current_scene_id: doc.scene_id.clone(),
                current_revision: focus.revision(),
            };
        }
        if let Some(doc) = focus.doc_mut() {
            doc.name = stamped_name.to_string();
        }
        if focus.revision() == revision {
            // Focused with a matching identity: mark_saved cannot fail.
            let _ = focus.mark_saved();
            FocusSaveConfirmation::Current { revision }
        } else {
            FocusSaveConfirmation::Advanced {
                current_revision: focus.revision(),
            }
        }
    }) {
        Some(confirmation) => Ok(confirmation),
        // `with_focus_mut` also yields `None` when no scene is focused
        // (no focused path): distinguish a genuinely unfocused session
        // from an absent/contended/poisoned one via the named
        // observation outcome (TASK-462).
        None => match observe_active_scene() {
            SceneObservationOutcome::Observed(_) => Ok(FocusSaveConfirmation::NoneFocused),
            _ => Err(SceneSessionError::SessionUnavailable),
        },
    }
}

/// TASK-138 real Discard for the focused scene: revert registry entry
/// and focus to the baseline document with a fresh log. Returns the
/// current registry id when an entry backed the focus, else `None`.
pub fn discard_active_scene() -> Result<Option<String>, SceneSessionError> {
    // TASK-505: discard while custody is pending is incompatible — it
    // would reset the registry/focus the custodied origin must land
    // back into. Refuse before any mutation.
    pending_custody_guard()?;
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
    // TASK-505: scene change while custody is pending is incompatible.
    // Phase 1 below takes the focused scene directly (outside the
    // extraction guard); with the origin detached that take yields the
    // empty slot and the swap would fabricate a scratch scene into the
    // origin registry slot. Refuse before any take/store.
    pending_custody_guard()?;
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
