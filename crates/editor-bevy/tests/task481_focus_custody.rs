//! TASK-481: focus custody on the REAL dispatch/history paths.
//!
//! Characterization of the pre-fix real paths (by inspection at
//! 2eef307d anchors + RED probes run against the unfixed kernel):
//! - `dispatch_command_via_kernel` (old lib.rs:564-645) took the focus
//!   with `with_scene_mut` (collapsing Contended/Poisoned/Absent to one
//!   string), ran the kernel detached, then DISCARDED the write-back
//!   result (`with_scene_mut(...)` at old line 635): a refused
//!   write-back dropped the detached focus with the never-run closure,
//!   marked dirty, and emitted the success JSON — or the bare kernel
//!   error on the rejection path. RED probe: poison mid-window =>
//!   `Ok("{...snapshot...}")` emitted; contended-after-rejection =>
//!   bare `kernel error: preflight failed: op 0: Entity not found:
//!   ghost` with the session left `Empty`.
//! - WASM `undo`/`redo` (old lib.rs:1107-1120) consumed the legacy
//!   `Option` form: empty history (`NothingToUndo`), unavailable
//!   session and `FocusNotRestored` all surfaced as "No scene loaded —
//!   call load_scene_json first" (TASK-484 residue), and
//!   `undo_typed().ok()` DROPPED the focus carried by
//!   `FocusNotRestored` — scene + history lost.
//! - Identity: `set_focused_scene` (editor-model session_port.rs)
//!   writes to whichever scene is focused AT LANDING TIME; the taken
//!   value carried no origin, so a mid-operation focus/session change
//!   could land scene A's mutated focus over scene B.
//!
//! Post-fix contract pinned here: one shared frontier
//! (`take_focused_detached`/`write_back_detached`) with origin
//! identity; string seams stash pending custody instead of dropping;
//! legacy `Option` history keeps the focus pending; failure messages
//! distinguish empty history / no scene / unavailable / not-restored.

#[path = "support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use editor_bevy::document::{Entity, LocalId, SceneDocument};
use editor_bevy::operation_log::ProcessorApply;
use editor_bevy::scene_session::{
    apply_command, clear_dirty, discard_active_scene, has_pending_detached_focus, is_dirty,
    log_state_snapshot, pending_custody_status, redo_typed, replace_active_doc,
    restore_focused_scene, restore_focused_scene_replacing, restore_pending_detached_focus,
    snapshot_active_doc, stash_detached_focus, swap_scene, take_focused_detached,
    redo_attributed, scene_revision_token, take_pending_detached_focus, undo,
    undo_attributed, undo_redo_failure_code, undo_redo_failure_message, undo_typed,
    write_back_detached, ApplyError, CustodyStatus, DetachedFocus, FocusWriteBackFailure,
    PendingRestoreError, SceneSessionError, SessionAccessKind, TakeFocusError, UndoRedoError,
    UndoRedoOp,
};
use editor_bevy::StableId;
use editor_model::command::{Command, CommandEnvelope, CommandMetadata};
use editor_model::ids::DocumentPath;
use editor_model::operation_log::OperationLogError;
use editor_model::scene_focus::SceneFocusError;
use editor_model::EditorSessionPort;
use editor_model::SceneFocus;

type SessionArc = Arc<Mutex<dyn EditorSessionPort>>;

fn fresh_session_arc() -> SessionArc {
    let session = support::FakeSessionWithDefaults(support::FakeSession::new());
    Arc::new(Mutex::new(session))
}

fn install(arc: &SessionArc) {
    editor_model::ports::install_composition_root(
        editor_model::ports::CompositionRoot::new().with_editor_session(Arc::clone(arc)),
    );
}

fn doc(scene_id: &str, prefix: &str, n: usize) -> SceneDocument {
    let mut entities = Vec::with_capacity(n);
    for i in 0..n {
        entities.push(Entity {
            id: StableId::new(format!("{prefix}-{i}")),
            local_id: LocalId::new(format!("{prefix}-{i}")),
            name: format!("E{i}"),
            parent: None,
            components: vec![],
            extension_data: BTreeMap::new(),
        });
    }
    SceneDocument {
        version: "0.1".to_string(),
        scene_id: scene_id.to_string(),
        name: scene_id.to_string(),
        entities,
        instances: BTreeMap::new(),
        extension_data: BTreeMap::new(),
    }
}

fn envelope(command: Command) -> CommandEnvelope {
    CommandEnvelope {
        command,
        metadata: CommandMetadata::now(editor_model::Principal::User),
    }
}

fn create(id: &str) -> CommandEnvelope {
    envelope(Command::CreateEntity {
        id: StableId::new(id),
        name: id.to_string(),
        components: vec![],
    })
}

fn focused_slot_is_taken(guard: &MutexGuard<'_, dyn EditorSessionPort + 'static>) -> bool {
    guard.focused_scene_path().is_some()
        && guard.focused_scene().map(|f| f.is_empty()).unwrap_or(false)
}

fn spawn_poison_holder_after_take(
    arc: SessionArc,
    held: Arc<AtomicBool>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Ok(guard) = arc.try_lock() {
                if focused_slot_is_taken(&guard) {
                    held.store(true, Ordering::SeqCst);
                    panic!("TASK-481 intentional poison: holder panics after the take");
                }
            }
        }
    })
}

/// Build a focused slot with one recorded history entry, WITHOUT the
/// session (pure detached construction for multi-scene setups).
fn focus_with_history(scene_id: &str, prefix: &str, n: usize, added_id: &str) -> SceneFocus {
    let mut focus = SceneFocus::default();
    focus.focus(doc(scene_id, prefix, n));
    focus
        .apply(&create(added_id), &ProcessorApply)
        .expect("seed apply on detached focus");
    focus
}

fn slot_doc(guard: &MutexGuard<'_, dyn EditorSessionPort + 'static>, path: &str) -> SceneDocument {
    guard
        .scene_state(&DocumentPath::new(path))
        .and_then(|st| st.focus.doc().cloned())
        .unwrap_or_else(|| panic!("slot {path} must hold a focused doc"))
}

fn slot_log_size(guard: &MutexGuard<'_, dyn EditorSessionPort + 'static>, path: &str) -> usize {
    guard
        .scene_state(&DocumentPath::new(path))
        .and_then(|st| st.focus.log().map(|l| l.get_log_size()))
        .unwrap_or_else(|| panic!("slot {path} must hold a log"))
}

/// TASK-481 AC#2: focus change BETWEEN take and write-back. Scene A
/// is taken detached and mutated; scene B becomes focused meanwhile.
/// The write-back must land in A's ORIGIN slot — B keeps the focus
/// with its document and history untouched, A keeps its mutated
/// document and history — and neither operation is repeated.
#[test]
fn writeback_after_focus_change_preserves_both_scenes_and_histories() {
    let arc = fresh_session_arc();
    install(&arc);
    replace_active_doc(doc("scene-a", "a", 2)).expect("install A");
    apply_command(&create("a-new")).expect("seed A history"); // A: 3 ents, log 1

    // Take A detached and mutate it while unlocked.
    let mut detached = take_focused_detached().expect("take A");
    assert_eq!(
        detached.origin_path.as_ref().map(|p| p.as_str()),
        Some("scene-a"),
        "origin identity captured at take"
    );
    detached
        .focus
        .apply(&create("a-detached"), &ProcessorApply)
        .expect("detached mutate A"); // A-detached: 4 ents, log 2

    // Meanwhile B becomes the focused scene (navigation).
    {
        let mut guard = arc.lock().unwrap();
        guard.focus_scene_at(
            &DocumentPath::new("scene-b"),
            focus_with_history("scene-b", "b", 1, "b-new"), // B: 2 ents, log 1
        );
    }

    write_back_detached(detached).expect("write-back lands in origin slot");

    let guard = arc.lock().unwrap();
    assert_eq!(
        guard.focused_scene_path().map(|p| p.as_str().to_string()),
        Some("scene-b".to_string()),
        "B keeps the focus — write-back must not steal it"
    );
    let b_doc = slot_doc(&guard, "scene-b");
    assert_eq!(b_doc.scene_id, "scene-b");
    assert_eq!(b_doc.entities.len(), 2, "B document untouched");
    assert_eq!(slot_log_size(&guard, "scene-b"), 1, "B history untouched");
    let a_doc = slot_doc(&guard, "scene-a");
    assert_eq!(
        a_doc.entities.len(),
        4,
        "A mutated document landed in A slot"
    );
    assert_eq!(
        a_doc
            .entities
            .iter()
            .filter(|e| e.id.as_str() == "a-detached")
            .count(),
        1
    );
    assert_eq!(slot_log_size(&guard, "scene-a"), 2, "A history preserved");
    drop(guard);

    // A's history is fully usable: focus A again and undo the detached
    // mutation exactly once (nothing is repeated).
    {
        let mut guard = arc.lock().unwrap();
        let a_focus =
            std::mem::take(&mut guard.scene_state_mut(&DocumentPath::new("scene-a")).focus);
        guard.focus_scene_at(&DocumentPath::new("scene-a"), a_focus);
    }
    let undone = undo_typed().expect("undo A detached mutation");
    assert_eq!(undone.entities.len(), 3);
    assert_eq!(
        undone
            .entities
            .iter()
            .filter(|e| e.id.as_str() == "a-detached")
            .count(),
        0
    );
}

/// TASK-481 AC#2 (same-scene conflict): the origin scene is
/// RE-ESTABLISHED (reloaded) while an operation is detached. The
/// write-back must refuse explicitly with the focus carried — never
/// clobber the occupant silently — and recovery is the caller's
/// explicit `restore_focused_scene_replacing`, which lands the
/// carried document/history without repeating the mutation.
#[test]
fn writeback_conflict_is_explicit_and_recoverable_without_repeating() {
    let arc = fresh_session_arc();
    install(&arc);
    replace_active_doc(doc("scene-a", "a", 2)).expect("install A");
    apply_command(&create("a-new")).expect("seed A history");

    let mut detached = take_focused_detached().expect("take A");
    detached
        .focus
        .apply(&create("a-detached"), &ProcessorApply)
        .expect("detached mutate A");

    // Reload A meanwhile: a NEWER establishment occupies the slot.
    {
        let mut guard = arc.lock().unwrap();
        let mut reloaded = SceneFocus::default();
        reloaded.focus(doc("scene-a", "reloaded", 5));
        guard.focus_scene_at(&DocumentPath::new("scene-a"), reloaded);
    }

    let failure: FocusWriteBackFailure =
        write_back_detached(detached).expect_err("occupant must conflict, never be clobbered");
    assert_eq!(failure.access, SessionAccessKind::FocusConflict);
    let conflict = failure.conflict.expect("conflict detail");
    assert_eq!(conflict.origin_path.as_str(), "scene-a");
    assert_eq!(
        conflict
            .current_focused_path
            .map(|p| p.as_str().to_string()),
        Some("scene-a".to_string())
    );

    // Occupant untouched; carried focus holds the detached outcome.
    let snap = snapshot_active_doc().expect("occupant focused");
    assert_eq!(snap.entities.len(), 5);
    assert_eq!(snap.entities[0].id.as_str(), "reloaded-0");
    assert_eq!(log_state_snapshot().size, 0);
    assert_eq!(failure.focus.doc().expect("carried").entities.len(), 4);
    assert_eq!(failure.focus.log().map(|l| l.get_log_size()), Some(2));

    // Plain restore refuses again (explicit, focus carried back).
    let failure2 = restore_focused_scene(failure.focus)
        .expect_err("occupant still conflicts on plain restore");
    assert_eq!(failure2.access, SessionAccessKind::FocusConflict);

    // Explicit replacement lands it; undo then works exactly once.
    restore_focused_scene_replacing(failure2.focus).expect("explicit replacing restore");
    let snap = snapshot_active_doc().expect("carried focus now focused");
    assert_eq!(snap.entities.len(), 4);
    assert_eq!(
        snap.entities
            .iter()
            .filter(|e| e.id.as_str() == "a-detached")
            .count(),
        1,
        "mutation present exactly once — never repeated"
    );
    let undone = undo_typed().expect("undo detached mutation after recovery");
    assert_eq!(undone.entities.len(), 3);
}

/// TASK-481 AC#3 (transient contention): a holder keeps the session
/// lock for ~60 ms of the write-back. The bounded retry (250 ms
/// budget) absorbs it — the write-back LANDS, no error, no race loop,
/// no lock held during the detached work (the holder could acquire
/// the lock at all only because the take released it).
#[test]
fn writeback_absorbs_transient_contention_within_budget() {
    let arc = fresh_session_arc();
    install(&arc);
    replace_active_doc(doc("scene-a", "a", 2)).expect("install A");

    let mut detached = take_focused_detached().expect("take A");
    detached
        .focus
        .apply(&create("a-new"), &ProcessorApply)
        .expect("detached mutate A");

    let acquired = Arc::new(AtomicBool::new(false));
    let holder = {
        let arc_c = Arc::clone(&arc);
        let acquired_c = Arc::clone(&acquired);
        std::thread::spawn(move || {
            let _guard = arc_c.lock().unwrap();
            acquired_c.store(true, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(60));
        })
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    while !acquired.load(Ordering::SeqCst) {
        assert!(Instant::now() < deadline, "holder never acquired the lock");
        std::thread::sleep(Duration::from_millis(1));
    }
    let started = Instant::now();
    write_back_detached(detached).expect("transient contention must be absorbed");
    let elapsed = started.elapsed();
    holder.join().expect("holder thread");
    assert!(
        elapsed < Duration::from_secs(2),
        "bounded budget, no spin-forever: {elapsed:?}"
    );

    let snap = snapshot_active_doc().expect("landed");
    assert_eq!(snap.entities.len(), 3);
    assert_eq!(log_state_snapshot().size, 1);
}

/// TASK-481 AC#1 (legacy `Option` undo, real path): poison mid-undo
/// used to return `None` AND drop the `FocusNotRestored` focus with
/// `.ok()`. Now the carried focus is stashed pending; restoring it
/// into a fresh root recovers the post-undo document + cursor, and
/// redo reapplies — the undo is never repeated.
#[test]
fn legacy_undo_poisoned_stashes_pending_and_recovers_via_redo() {
    const N: usize = 300;
    for _attempt in 0..25 {
        let _ = take_pending_detached_focus();
        let arc = fresh_session_arc();
        install(&arc);
        replace_active_doc(doc("scene-1", "ent", N)).expect("install");
        apply_command(&create("ent-new")).expect("seed apply");
        let held = Arc::new(AtomicBool::new(false));
        let holder = spawn_poison_holder_after_take(Arc::clone(&arc), Arc::clone(&held));
        let result = undo();
        let _ = holder.join();
        if !held.load(Ordering::SeqCst) {
            continue;
        }
        assert!(result.is_none(), "legacy undo collapses failure to None");
        assert!(
            has_pending_detached_focus(),
            "carried focus must survive the Option collapse as pending custody"
        );

        let fresh = fresh_session_arc();
        install(&fresh);
        restore_pending_detached_focus().expect("restore pending into fresh root");
        let snap = snapshot_active_doc().expect("restored");
        assert_eq!(
            snap.entities.len(),
            N,
            "undo WAS applied detached (ent-new gone)"
        );
        assert_eq!(
            snap.entities
                .iter()
                .filter(|e| e.id.as_str() == "ent-new")
                .count(),
            0
        );
        let state = log_state_snapshot();
        assert!(
            state.can_redo && !state.can_undo,
            "cursor moved in carried history"
        );
        let redone = redo_typed().expect("redo after recovery (undo NOT repeated)");
        assert_eq!(redone.entities.len(), N + 1);
        return;
    }
    panic!("holder never poisoned mid-window in 25 attempts");
}

/// TASK-481 AC#1 (typed undo + consumer message, real path): poison
/// mid-undo surfaces `FocusNotRestored`; the shared failure message
/// says the undo WAS applied, stashes custody, and forbids repeating
/// it. Recovery via pending restore lands exactly that state.
#[test]
fn undo_typed_poisoned_message_stashes_and_recovers() {
    const N: usize = 300;
    for _attempt in 0..25 {
        let _ = take_pending_detached_focus();
        let arc = fresh_session_arc();
        install(&arc);
        replace_active_doc(doc("scene-1", "ent", N)).expect("install");
        apply_command(&create("ent-new")).expect("seed apply");
        let held = Arc::new(AtomicBool::new(false));
        let holder = spawn_poison_holder_after_take(Arc::clone(&arc), Arc::clone(&held));
        let result = undo_typed();
        let _ = holder.join();
        if !held.load(Ordering::SeqCst) {
            continue;
        }
        let err = result.expect_err("poisoned write-back must not report undo success");
        assert!(matches!(
            err,
            UndoRedoError::FocusNotRestored {
                access: SessionAccessKind::Poisoned,
                ..
            }
        ));
        let msg = undo_redo_failure_message(err, UndoRedoOp::Undo);
        assert!(
            msg.contains("WAS applied"),
            "message must say undo ran: {msg}"
        );
        assert!(
            msg.contains("do not repeat"),
            "message must forbid repeating: {msg}"
        );
        assert!(
            has_pending_detached_focus(),
            "message seam must stash custody"
        );

        let fresh = fresh_session_arc();
        install(&fresh);
        restore_pending_detached_focus().expect("restore pending into fresh root");
        assert_eq!(snapshot_active_doc().expect("restored").entities.len(), N);
        let redone = redo_typed().expect("redo after recovery");
        assert_eq!(redone.entities.len(), N + 1);
        return;
    }
    panic!("holder never poisoned mid-window in 25 attempts");
}

/// TASK-481 + TASK-484 residue: empty history is NOT "no scene
/// loaded". The typed error names `NothingToUndo`/`NothingToRedo`,
/// the consumer message keeps all four causes distinct, and the
/// session-availability cause says nothing ran (retryable).
#[test]
fn failure_messages_distinguish_empty_history_no_scene_and_unavailable() {
    let arc = fresh_session_arc();
    install(&arc);

    // No scene focused at all.
    let err = undo_typed().expect_err("no scene");
    assert!(matches!(err, UndoRedoError::NoActiveDocument));
    let no_scene_msg = undo_redo_failure_message(err, UndoRedoOp::Undo);
    assert!(
        no_scene_msg.contains("No scene loaded"),
        "no-scene cause keeps its text: {no_scene_msg}"
    );

    // Scene focused, history empty (undo) / at latest entry (redo).
    replace_active_doc(doc("scene-1", "ent", 2)).expect("install");
    let err = undo_typed().expect_err("empty history undo");
    assert!(
        matches!(
            err,
            UndoRedoError::Applier(SceneFocusError::Log(OperationLogError::NothingToUndo))
        ),
        "empty-history undo must name NothingToUndo, got {err:?}"
    );
    let empty_undo_msg = undo_redo_failure_message(err, UndoRedoOp::Undo);
    assert!(
        empty_undo_msg.contains("Nothing to undo"),
        "{empty_undo_msg}"
    );
    assert!(
        !empty_undo_msg.contains("No scene loaded"),
        "TASK-484 residue: empty history must not claim no scene: {empty_undo_msg}"
    );
    assert_ne!(empty_undo_msg, no_scene_msg);

    let err = redo_typed().expect_err("nothing to redo");
    assert!(matches!(
        err,
        UndoRedoError::Applier(SceneFocusError::Log(OperationLogError::NothingToRedo))
    ));
    let empty_redo_msg = undo_redo_failure_message(err, UndoRedoOp::Redo);
    assert!(
        empty_redo_msg.contains("Nothing to redo"),
        "{empty_redo_msg}"
    );
    assert!(
        !empty_redo_msg.contains("No scene loaded"),
        "{empty_redo_msg}"
    );

    // Session unavailable (lock held by this thread): nothing ran.
    let guard = arc.lock().unwrap();
    let err = undo_typed().expect_err("held lock must refuse the take");
    assert!(matches!(
        err,
        UndoRedoError::SessionUnavailable {
            access: SessionAccessKind::Contended
        }
    ));
    drop(guard);
    let unavail_msg = undo_redo_failure_message(err, UndoRedoOp::Undo);
    assert!(unavail_msg.contains("unavailable"), "{unavail_msg}");
    assert!(unavail_msg.contains("did not run"), "{unavail_msg}");
    assert!(!unavail_msg.contains("No scene loaded"), "{unavail_msg}");

    // The scene + empty history survived all of the above untouched.
    assert_eq!(
        snapshot_active_doc().expect("still focused").entities.len(),
        2
    );
    assert_eq!(log_state_snapshot().size, 0);
}

/// TASK-481 frontier phase-1 contract: a failed take runs nothing and
/// leaves the slot intact (contended), and absent-session restore
/// still preserves the focus (fresh thread, no root).
#[test]
fn take_phase1_failures_leave_session_intact() {
    let arc = fresh_session_arc();
    install(&arc);
    replace_active_doc(doc("scene-1", "ent", 2)).expect("install");
    let before = snapshot_active_doc().expect("loaded");

    let guard = arc.lock().unwrap();
    let err = take_focused_detached().expect_err("held lock must refuse the take");
    assert_eq!(
        err,
        TakeFocusError::SessionUnavailable {
            access: SessionAccessKind::Contended
        }
    );
    drop(guard);
    assert_eq!(snapshot_active_doc(), Some(before));
    assert_eq!(log_state_snapshot().size, 0);
}

/// TASK-490 AC#1 (double failure, deterministic): two consecutive
/// custody failures with NO restore in between must both survive.
/// The first pending focus (document + history + origin) is never
/// evicted into oblivion by the second stash; the second focus is
/// handed back explicitly instead of silently replacing the first.
/// Pre-fix: the second `stash_detached_focus` replaced the slot and
/// the seam's `preserve_evicted` dropped the first focus when its
/// landing was refused (conflict) — document/history lost.
#[test]
fn task490_second_stash_preserves_first_pending_custody() {
    let _ = take_pending_detached_focus();
    let arc = fresh_session_arc();
    install(&arc);
    // Occupant for scene-a: BOTH detached focuses conflict with it,
    // so neither can land — the exact double-failure shape.
    replace_active_doc(doc("scene-a", "occupant", 5)).expect("install occupant");

    let first = DetachedFocus {
        focus: focus_with_history("scene-a", "first", 2, "first-new"),
        origin_path: Some(DocumentPath::new("scene-a")),
    };
    let second = DetachedFocus {
        focus: focus_with_history("scene-a", "second", 3, "second-new"),
        origin_path: Some(DocumentPath::new("scene-a")),
    };

    let evicted = stash_detached_focus(first);
    assert!(evicted.is_none(), "first failure takes the empty custody slot");
    let handed_back = stash_detached_focus(second);

    // The FIRST pending custody survives the second failure intact.
    let pending = take_pending_detached_focus()
        .expect("a pending custody must survive the second consecutive failure");
    let pending_doc = pending.focus.doc().expect("pending doc");
    assert_eq!(
        pending_doc.entities[0].id.as_str(),
        "first-0",
        "second failure must not evict the first pending custody"
    );
    assert_eq!(
        pending.focus.log().map(|l| l.get_log_size()),
        Some(1),
        "first pending history preserved"
    );
    assert_eq!(
        pending.origin_path.as_ref().map(|p| p.as_str()),
        Some("scene-a"),
        "first pending origin preserved"
    );

    // The second focus is returned explicitly — never silently swapped in.
    let back = handed_back.expect("second focus handed back explicitly, first stays pending");
    assert_eq!(
        back.focus.doc().expect("second doc").entities[0].id.as_str(),
        "second-0"
    );

    // Occupant untouched by either failure.
    assert_eq!(snapshot_active_doc().expect("occupant").entities.len(), 5);
}

/// TASK-490 AC#1: while a detached focus is pending custody, NO new
/// extraction runs — take/apply/undo are rejected BEFORE applying,
/// so no second failure can evict the pending custody. The focused
/// scene document + history stay byte-identical.
#[test]
fn task490_new_operation_rejected_before_applying_while_pending() {
    let _ = take_pending_detached_focus();
    let arc = fresh_session_arc();
    install(&arc);
    replace_active_doc(doc("scene-b", "b", 2)).expect("install B");
    apply_command(&create("b-new")).expect("seed B history"); // B: 3 ents, log 1

    let _ = stash_detached_focus(DetachedFocus {
        focus: focus_with_history("scene-a", "a", 2, "a-new"),
        origin_path: Some(DocumentPath::new("scene-a")),
    });
    assert!(has_pending_detached_focus(), "custody pending");

    // Consumer-visible custody state names the pending origin.
    match pending_custody_status() {
        CustodyStatus::Pending(info) => {
            assert_eq!(info.origin_path.as_ref().map(|p| p.as_str()), Some("scene-a"));
            assert_eq!(info.scene_id.as_deref(), Some("scene-a"));
        }
        CustodyStatus::Clear => panic!("custody must report Pending"),
    }

    let take_result = take_focused_detached();
    assert!(
        matches!(
            take_result,
            Err(TakeFocusError::PendingCustody {
                origin_path: Some(ref p)
            }) if p.as_str() == "scene-a"
        ),
        "extraction must be refused as PendingCustody naming the origin, got {take_result:?}"
    );

    let before = snapshot_active_doc().expect("B still focused");
    let applied = apply_command(&create("b-blocked"));
    assert!(
        matches!(applied, Err(ApplyError::PendingCustody { .. })),
        "apply must be rejected before applying as PendingCustody, got {applied:?}"
    );
    assert_eq!(snapshot_active_doc(), Some(before.clone()), "B doc unchanged");
    assert_eq!(log_state_snapshot().size, 1, "B history unchanged");

    let undone = undo_typed();
    assert!(
        matches!(undone, Err(UndoRedoError::PendingCustody { .. })),
        "undo must be rejected before running as PendingCustody, got {undone:?}"
    );
    assert_eq!(snapshot_active_doc(), Some(before), "undo ran nothing");
    let state = log_state_snapshot();
    assert!(state.can_undo && !state.can_redo, "cursor unmoved: {state:?}");

    // Pending custody intact after every rejection.
    let pending = take_pending_detached_focus().expect("pending survives rejections");
    assert_eq!(pending.focus.doc().expect("pending doc").scene_id, "scene-a");
    assert_eq!(pending.focus.log().map(|l| l.get_log_size()), Some(1));
}

/// TASK-490 AC#2: a restore attempt that fails again RETAINS custody
/// (the value is not handed to a caller that may drop it); a later
/// successful restore lands the ORIGINAL focus — document, history
/// and origin — without repeating the operation and without
/// overwriting another focused scene.
#[test]
fn task490_failed_restore_retains_custody_then_lands_without_repeating() {
    let _ = take_pending_detached_focus();
    let arc = fresh_session_arc();
    install(&arc);
    replace_active_doc(doc("scene-a", "occupant", 5)).expect("occupant A");

    let _ = stash_detached_focus(DetachedFocus {
        focus: focus_with_history("scene-a", "pend", 2, "pend-new"),
        origin_path: Some(DocumentPath::new("scene-a")),
    });

    let res = restore_pending_detached_focus();
    assert!(
        matches!(
            res,
            Err(PendingRestoreError::StillPending {
                access: SessionAccessKind::FocusConflict,
                ..
            })
        ),
        "conflicting occupant must refuse the restore as StillPending, got {res:?}"
    );
    assert!(
        has_pending_detached_focus(),
        "failed restore must retain custody — the only copy stays custodied"
    );

    // Make room: B becomes focused, A slot emptied (occupant discarded
    // by this explicit test setup, as a reload/reset would do).
    {
        let mut guard = arc.lock().unwrap();
        guard.focus_scene_at(
            &DocumentPath::new("scene-b"),
            focus_with_history("scene-b", "b", 1, "b-new"),
        );
        let _ = std::mem::take(&mut guard.scene_state_mut(&DocumentPath::new("scene-a")).focus);
    }

    restore_pending_detached_focus().expect("restore lands once A slot is free");
    assert!(!has_pending_detached_focus(), "custody restored and cleared");

    let guard = arc.lock().unwrap();
    assert_eq!(
        guard.focused_scene_path().map(|p| p.as_str().to_string()),
        Some("scene-b".to_string()),
        "restore must not steal the focus from scene-b"
    );
    let a_doc = slot_doc(&guard, "scene-a");
    assert_eq!(a_doc.entities.len(), 3);
    assert_eq!(
        a_doc
            .entities
            .iter()
            .filter(|e| e.id.as_str() == "pend-new")
            .count(),
        1,
        "restored exactly once — the operation is never repeated"
    );
    assert_eq!(slot_log_size(&guard, "scene-a"), 1, "pending history landed");
    assert_eq!(slot_doc(&guard, "scene-b").entities.len(), 2, "B untouched");
    assert_eq!(slot_log_size(&guard, "scene-b"), 1, "B history untouched");
}

/// TASK-490 AC#1 (real Undo path): poison the undo write-back so the
/// first failure lands in pending custody; a NEW undo on a fresh
/// root/scene must then be rejected BEFORE running — its document
/// and cursor unchanged, first custody intact.
#[test]
fn task490_poisoned_undo_then_new_undo_rejected_preserving_pending() {
    const N: usize = 300;
    for _attempt in 0..25 {
        let _ = take_pending_detached_focus();
        let arc = fresh_session_arc();
        install(&arc);
        replace_active_doc(doc("scene-1", "ent", N)).expect("install");
        apply_command(&create("ent-new")).expect("seed apply");
        let held = Arc::new(AtomicBool::new(false));
        let holder = spawn_poison_holder_after_take(Arc::clone(&arc), Arc::clone(&held));
        let result = undo();
        let _ = holder.join();
        if !held.load(Ordering::SeqCst) {
            continue;
        }
        assert!(result.is_none(), "legacy undo collapses failure to None");
        assert!(
            has_pending_detached_focus(),
            "first (poisoned) undo failure is in pending custody"
        );

        // Fresh root + a different scene WITH history as the would-be
        // second operation. Seeded directly: apply is itself guarded.
        let fresh = fresh_session_arc();
        install(&fresh);
        {
            let mut guard = fresh.lock().unwrap();
            guard.focus_scene_at(
                &DocumentPath::new("scene-2"),
                focus_with_history("scene-2", "x", 2, "x-new"), // 3 ents, log 1
            );
        }
        let before = snapshot_active_doc().expect("scene-2 focused");
        assert_eq!(before.entities.len(), 3);

        let second = undo_typed();
        assert!(
            matches!(second, Err(UndoRedoError::PendingCustody { .. })),
            "new undo must be rejected as PendingCustody while custody is pending, got {second:?}"
        );
        assert_eq!(
            snapshot_active_doc(),
            Some(before),
            "rejected undo ran nothing on scene-2"
        );
        assert!(log_state_snapshot().can_undo, "scene-2 cursor unmoved");

        // First custody still holds the post-undo scene-1 (ent-new gone).
        let pending = take_pending_detached_focus().expect("first custody preserved");
        let pending_doc = pending.focus.doc().expect("pending doc");
        assert_eq!(pending_doc.entities.len(), N);
        assert_eq!(
            pending_doc
                .entities
                .iter()
                .filter(|e| e.id.as_str() == "ent-new")
                .count(),
            0
        );
        return;
    }
    panic!("holder never poisoned mid-window in 25 attempts");
}

/// TASK-505 AC#2 (preview): only an EFFECTIVE recovery programs the
/// preview rebuild. With the preview flag clean, a landed restore
/// marks it dirty (document + history + origin land exactly once,
/// the producing operation is never repeated); a second restore
/// attempt finds custody clear and leaves the flag clean.
#[test]
fn task505_effective_restore_marks_preview_dirty_clear_restore_does_not() {
    let _ = take_pending_detached_focus();
    let arc = fresh_session_arc();
    install(&arc);
    replace_active_doc(doc("scene-a", "a", 2)).expect("install A");

    let _ = stash_detached_focus(DetachedFocus {
        focus: focus_with_history("scene-a", "pend", 2, "pend-new"),
        origin_path: Some(DocumentPath::new("scene-a")),
    });
    assert!(has_pending_detached_focus(), "custody pending");

    // Make the A slot landable (occupant vacated) and the flag clean.
    {
        let mut guard = arc.lock().unwrap();
        let _ = std::mem::take(&mut guard.scene_state_mut(&DocumentPath::new("scene-a")).focus);
    }
    clear_dirty();
    assert!(!is_dirty(), "preview flag clean before recovery");

    restore_pending_detached_focus().expect("effective restore lands");
    assert!(is_dirty(), "effective recovery must program the preview rebuild");
    assert!(!has_pending_detached_focus(), "custody cleared by the landing");

    let snap = snapshot_active_doc().expect("restored doc focused");
    assert_eq!(snap.scene_id, "scene-a");
    assert_eq!(
        snap.entities
            .iter()
            .filter(|e| e.id.as_str() == "pend-new")
            .count(),
        1,
        "restored exactly once — the operation is never repeated"
    );
    assert_eq!(log_state_snapshot().size, 1, "pending history landed");

    clear_dirty();
    let again = restore_pending_detached_focus();
    assert!(
        matches!(again, Err(PendingRestoreError::NoPending)),
        "second restore must report NoPending (custody clear), got {again:?}"
    );
    assert!(!is_dirty(), "a clear restore lands nothing and must not rebuild");
}

/// TASK-505 AC#1/#2 (failed restore): a refused restore RETAINS the
/// custody (origin + history) and does not program a preview rebuild.
#[test]
fn task505_failed_restore_retains_custody_and_preview_clean() {
    let _ = take_pending_detached_focus();
    let arc = fresh_session_arc();
    install(&arc);
    replace_active_doc(doc("scene-a", "occupant", 5)).expect("occupant A");

    let _ = stash_detached_focus(DetachedFocus {
        focus: focus_with_history("scene-a", "pend", 2, "pend-new"),
        origin_path: Some(DocumentPath::new("scene-a")),
    });

    clear_dirty();
    let res = restore_pending_detached_focus();
    assert!(
        matches!(
            res,
            Err(PendingRestoreError::StillPending {
                access: SessionAccessKind::FocusConflict,
                ..
            })
        ),
        "conflicting occupant must refuse as StillPending, got {res:?}"
    );
    assert!(!is_dirty(), "a refused restore lands nothing — no rebuild");
    match pending_custody_status() {
        CustodyStatus::Pending(info) => {
            assert_eq!(info.origin_path.as_ref().map(|p| p.as_str()), Some("scene-a"));
            assert_eq!(info.scene_id.as_deref(), Some("scene-a"));
        }
        CustodyStatus::Clear => panic!("failed restore must retain custody"),
    }

    let pending = take_pending_detached_focus().expect("custody retained");
    assert_eq!(pending.focus.doc().expect("pending doc").entities.len(), 3);
    assert_eq!(
        pending.focus.log().map(|l| l.get_log_size()),
        Some(1),
        "pending history preserved"
    );
}

/// TASK-505 AC#1 (load/change/discard): while custody is pending,
/// `replace_active_doc` (load), `swap_scene` (scene change) and
/// `discard_active_scene` are refused BEFORE touching session or
/// registry — origin and history preserved, no substitute/scratch
/// scene fabricated, focused scene untouched.
#[test]
fn task505_load_swap_discard_refused_while_pending_preserving_origin() {
    let _ = take_pending_detached_focus();
    let arc = fresh_session_arc();
    install(&arc);
    replace_active_doc(doc("scene-b", "b", 2)).expect("install B");
    apply_command(&create("b-new")).expect("seed B history"); // B: 3 ents, log 1
    let b_before = snapshot_active_doc().expect("B focused");

    let _ = stash_detached_focus(DetachedFocus {
        focus: focus_with_history("scene-a", "a", 2, "a-new"),
        origin_path: Some(DocumentPath::new("scene-a")),
    });
    assert!(has_pending_detached_focus(), "custody pending");

    let loaded = replace_active_doc(doc("scene-c", "c", 1));
    assert!(
        matches!(
            loaded,
            Err(SceneSessionError::PendingCustody {
                origin_path: Some(ref p)
            }) if p.as_str() == "scene-a"
        ),
        "load while pending must refuse naming the origin, got {loaded:?}"
    );

    let swapped = swap_scene("scene-a", "scene-b");
    assert!(
        matches!(swapped, Err(SceneSessionError::PendingCustody { .. })),
        "scene change while pending must refuse, got {swapped:?}"
    );

    let discarded = discard_active_scene();
    assert!(
        matches!(discarded, Err(SceneSessionError::PendingCustody { .. })),
        "discard while pending must refuse, got {discarded:?}"
    );

    // Focused scene (B) untouched: doc + history identical.
    assert_eq!(snapshot_active_doc(), Some(b_before), "B doc unchanged");
    assert_eq!(log_state_snapshot().size, 1, "B history unchanged");

    // No scratch/substitute scene was fabricated into the origin slot:
    // restoring lands the ORIGINAL custodied origin (scene-a + a-new),
    // never a scratch doc. B stays focused, so read the A slot.
    restore_pending_detached_focus().expect("origin still restorable after refusals");
    assert!(!has_pending_detached_focus(), "custody cleared by the landing");
    {
        let guard = arc.lock().unwrap();
        let restored = slot_doc(&guard, "scene-a");
        assert_eq!(restored.scene_id, "scene-a", "original origin, never a scratch substitute");
        assert_eq!(
            restored
                .entities
                .iter()
                .filter(|e| e.id.as_str() == "a-new")
                .count(),
            1,
            "pending history landed exactly once"
        );
        assert_eq!(slot_log_size(&guard, "scene-a"), 1, "pending history landed");
        assert_eq!(
            guard.focused_scene_path().map(|p| p.as_str().to_string()),
            Some("scene-b".to_string()),
            "restore must not steal the focus from scene-b"
        );
    }
}

/// TASK-509: one undo/redo and its diagnosis are the SAME
/// operation. The attributed result carries the snapshot, the
/// revision token and the log state captured from the operated
/// focus in the same gesture — the revision equals the landed
/// scene token afterwards (the write-back preserves the focus
/// counter), the log is the operation's resulting state, and the
/// failure codes stay distinct (no scene / empty history) with no
/// detached attribution on never-ran failures.
#[test]
fn task509_attributed_undo_redo_carry_own_revision_log_and_codes() {
    let arc = fresh_session_arc();
    install(&arc);

    // No scene: typed code, nothing ran.
    let err = undo_attributed().expect_err("no scene");
    assert_eq!(
        undo_redo_failure_code(&err, UndoRedoOp::Undo),
        "no_active_document"
    );

    replace_active_doc(doc("scene-1", "ent", 2)).expect("install");
    apply_command(&create("ent-new")).expect("seed history");

    // Undo attributed: own snapshot (created entity gone), own
    // revision (the token the landed document now carries), own
    // resulting log (one entry, cursor before it, redo available).
    let attributed = undo_attributed().expect("attributed undo");
    assert_eq!(attributed.snapshot.entities.len(), 2, "undo removed ent-new");
    assert_eq!(
        attributed.revision,
        scene_revision_token(),
        "attributed revision IS the landed document's token — captured in the gesture, not re-read"
    );
    assert!(attributed.revision.ends_with(":scene-1"));
    assert_eq!(attributed.log.size, 1);
    assert_eq!(attributed.log.cursor, -1);
    assert!(!attributed.log.can_undo);
    assert!(attributed.log.can_redo);

    // Redo attributed: the inverse direction, same discipline.
    let redone = redo_attributed().expect("attributed redo");
    assert_eq!(redone.snapshot.entities.len(), 3, "redo restored ent-new");
    assert_eq!(
        redone
            .snapshot
            .entities
            .iter()
            .filter(|e| e.id.as_str() == "ent-new")
            .count(),
        1
    );
    assert_eq!(redone.revision, scene_revision_token());
    assert_eq!(redone.log.size, 1);
    assert_eq!(redone.log.cursor, 0);
    assert!(redone.log.can_undo);
    assert!(!redone.log.can_redo);

    // Empty-history diagnosis: typed code, applied=false lane (no
    // detached attribution), and the document is untouched.
    let undone = undo_attributed().expect("undo again");
    assert_eq!(undone.snapshot.entities.len(), 2);
    let err = undo_attributed().expect_err("history now empty");
    assert_eq!(
        undo_redo_failure_code(&err, UndoRedoOp::Undo),
        "nothing_to_undo"
    );
    assert!(
        editor_bevy::scene_session::detached_attribution(&err).is_none(),
        "never-ran failure carries no detached attribution"
    );
    assert_eq!(
        snapshot_active_doc().expect("still focused").entities.len(),
        2,
        "failed undo changed nothing"
    );
}
