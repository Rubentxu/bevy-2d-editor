//! TASK-461: the take/write-back commit point of `apply_command`,
//! `undo` and `redo`.
//!
//! Characterization (probe run pre-fix, 2026-12-26): with a holder
//! thread that acquires the raw session lock the moment the take is
//! observed (focused path retained, slot `Empty`) and keeps it, the
//! pre-fix code lost the detached focus in all three paths:
//! - apply success → `Err(SessionUnavailable)`, session `Empty`
//!   (applied command + history vanished with the dropped focus);
//! - apply error → `Err(Processor(EntityNotFound(..)))` (implying
//!   "nothing changed") while the session silently kept `Empty` —
//!   the discarded restore at the old scene_session.rs:230;
//! - undo → `None`, session `Empty`.
//! So the write-back failure is reachable (native contention during
//! the detached window; poison from a panicking concurrent holder),
//! and the fix must preserve ownership until the write-back lands.
//!
//! Deterministic barriers used here:
//! - helper level: the test thread itself holds the raw mutex
//!   (reentrant `try_lock` = `Contended`, the TASK-439 pattern), or a
//!   holder thread panics under the lock (`Poisoned`), or a fresh
//!   thread without an installed root (`Absent`);
//! - end to end: a holder thread spin-acquires the raw lock and holds
//!   it as soon as the take is observed. The detached window has no
//!   injection hook (`ProcessorApply` is pure), so attempts repeat
//!   (bounded) until the holder observably wins the window; once it
//!   holds, the failure is deterministic because it keeps the lock
//!   until the test releases it.

#[path = "support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use editor_bevy::StableId;
use editor_bevy::document::{Entity, LocalId, SceneDocument};
use editor_bevy::scene_session::{
    ApplyError, DetachedApplyOutcome, FocusWriteBackFailure, SessionAccessKind, UndoRedoError,
    apply_command, log_state_snapshot, redo_typed, replace_active_doc, restore_focused_scene,
    scene_revision_token, snapshot_active_doc, undo, undo_typed, with_active_doc_mut,
};
use editor_model::EditorSessionPort;
use editor_model::SceneFocus;
use editor_model::command::{Command, CommandEnvelope, CommandError, CommandMetadata};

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

fn doc_with_entities(n: usize) -> SceneDocument {
    let mut entities = Vec::with_capacity(n);
    for i in 0..n {
        entities.push(Entity {
            id: StableId::new(format!("ent-{i}")),
            local_id: LocalId::new(format!("ent-{i}")),
            name: format!("E{i}"),
            parent: None,
            components: vec![],
            extension_data: BTreeMap::new(),
        });
    }
    SceneDocument {
        version: "0.1".to_string(),
        scene_id: "scene-1".to_string(),
        name: "Default".to_string(),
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

fn create_ent_new() -> CommandEnvelope {
    envelope(Command::CreateEntity {
        id: StableId::new("ent-new"),
        name: "New".to_string(),
        components: vec![],
    })
}

fn focused_slot_is_taken(guard: &MutexGuard<'_, dyn EditorSessionPort + 'static>) -> bool {
    guard.focused_scene_path().is_some()
        && guard.focused_scene().map(|f| f.is_empty()).unwrap_or(false)
}

/// Holder that spin-acquires the raw session lock and, once the take
/// is observed, holds it until `release` is set (10 s hard bound so a
/// broken test cannot hang the suite).
fn spawn_holder_hold_until_release(
    arc: SessionArc,
    release: Arc<AtomicBool>,
    held: Arc<AtomicBool>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if release.load(Ordering::SeqCst) {
                return;
            }
            match arc.try_lock() {
                Ok(guard) => {
                    if focused_slot_is_taken(&guard) {
                        held.store(true, Ordering::SeqCst);
                        while !release.load(Ordering::SeqCst) && Instant::now() < deadline {
                            std::thread::sleep(Duration::from_millis(1));
                        }
                        drop(guard);
                        return;
                    }
                    drop(guard);
                }
                Err(_) => {}
            }
        }
    })
}

/// Holder that panics while holding the lock right after observing
/// the take: poisons the session mutex deterministically mid-window.
fn spawn_holder_poison_after_take(
    arc: SessionArc,
    held: Arc<AtomicBool>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            match arc.try_lock() {
                Ok(guard) => {
                    if focused_slot_is_taken(&guard) {
                        held.store(true, Ordering::SeqCst);
                        panic!("TASK-461 intentional poison: holder panics after the take");
                    }
                    drop(guard);
                }
                Err(_) => {}
            }
        }
    })
}

fn detached_focus() -> SceneFocus {
    let mut focus = SceneFocus::default();
    focus.focus(doc_with_entities(3));
    focus
}

/// TASK-461 helper barrier (deterministic): while this thread holds
/// the raw session mutex, the write-back attempt is `Contended`
/// (reentrant single `try_lock`, TASK-439) and the focus comes back
/// intact; after release the restore lands and the original owner
/// (document + history) is verified in the session.
#[test]
fn restore_contended_preserves_focus_then_recovers() {
    let arc = fresh_session_arc();
    install(&arc);
    let focus = detached_focus();
    let expected_doc = focus.doc().cloned().expect("focused");
    let guard = arc.lock().unwrap();
    let failure: FocusWriteBackFailure =
        restore_focused_scene(focus).expect_err("held lock must refuse the write-back");
    drop(guard);
    assert_eq!(failure.access, SessionAccessKind::Contended);
    assert_eq!(
        failure.focus.doc(),
        Some(&expected_doc),
        "the detached focus must come back intact, never dropped"
    );
    assert_eq!(failure.focus.log().map(|l| l.get_log_size()), Some(0));

    restore_focused_scene(failure.focus).expect("restore must land once the lock is free");
    let snap = snapshot_active_doc().expect("focus restored");
    assert_eq!(snap, expected_doc, "original owner document restored");
    assert_eq!(log_state_snapshot().size, 0);
}

/// TASK-461 helper barrier (deterministic): a holder that panicked
/// under the lock poisons the mutex permanently; the write-back
/// failure names `Poisoned` and preserves the focus, which then
/// restores cleanly into a FRESH session/root (recovery path).
#[test]
fn restore_poisoned_preserves_focus_into_fresh_root() {
    let arc = fresh_session_arc();
    install(&arc);
    let expected_doc = detached_focus().doc().cloned().expect("focused");
    let holder = {
        let arc_c = Arc::clone(&arc);
        std::thread::spawn(move || {
            let _guard = arc_c.lock().unwrap();
            panic!("TASK-461 intentional poison: holder panics while holding the lock");
        })
    };
    assert!(holder.join().is_err(), "holder must have panicked");

    let failure = restore_focused_scene(detached_focus())
        .expect_err("poisoned lock must refuse the write-back");
    assert_eq!(failure.access, SessionAccessKind::Poisoned);
    assert_eq!(failure.focus.doc(), Some(&expected_doc));

    // The poisoned session can never serve again; recover into a new one.
    let fresh = fresh_session_arc();
    install(&fresh);
    restore_focused_scene(failure.focus).expect("restore into fresh session must land");
    assert_eq!(snapshot_active_doc(), Some(expected_doc));
}

/// TASK-461 helper barrier (deterministic): on a thread with no
/// composition root installed the write-back reports `Absent` and
/// preserves the focus instead of dropping it.
#[test]
fn restore_absent_preserves_focus() {
    let failure = std::thread::spawn(|| restore_focused_scene(detached_focus()))
        .join()
        .expect("thread must not panic")
        .expect_err("no root installed on this thread");
    assert_eq!(failure.access, SessionAccessKind::Absent);
    assert_eq!(failure.focus.doc().map(|d| d.entities.len()), Some(3));
}

/// TASK-461 phase-1 barrier (deterministic, reentrant): while the
/// lock is held the take never runs, `apply_command` reports
/// `SessionUnavailable`, and the session slot stays byte-identical —
/// the command has not run, so retrying the whole call is safe.
#[test]
fn apply_phase1_contended_leaves_session_intact() {
    let arc = fresh_session_arc();
    install(&arc);
    replace_active_doc(doc_with_entities(2)).expect("install");
    let before = snapshot_active_doc().expect("loaded");
    let guard = arc.lock().unwrap();
    let err = apply_command(&create_ent_new()).expect_err("held lock must refuse phase 1");
    drop(guard);
    assert!(
        matches!(err, ApplyError::SessionUnavailable),
        "expected SessionUnavailable, got {err:?}"
    );
    assert_eq!(snapshot_active_doc(), Some(before));
    assert_eq!(log_state_snapshot().size, 0);
}

/// TASK-461 AC#1/#2 (forced failure AFTER SUCCESS): the applied
/// command's write-back is refused by a holder that keeps the lock;
/// the result is the typed `FocusNotRestored` carrying the applied
/// focus (document + history coherent, entity exactly once), the
/// session slot observably sits `Empty`, and restoring the carried
/// focus recovers a coherent session where undo works — the command
/// is never re-applied.
#[test]
fn apply_writeback_failure_after_success_preserves_owner_and_recovers() {
    const N: usize = 300;
    for _attempt in 0..25 {
        let arc = fresh_session_arc();
        install(&arc);
        replace_active_doc(doc_with_entities(N)).expect("install");
        let release = Arc::new(AtomicBool::new(false));
        let held = Arc::new(AtomicBool::new(false));
        let holder = spawn_holder_hold_until_release(
            Arc::clone(&arc),
            Arc::clone(&release),
            Arc::clone(&held),
        );
        let result = apply_command(&create_ent_new());
        let won_window = held.load(Ordering::SeqCst);
        release.store(true, Ordering::SeqCst);
        let _ = holder.join();
        if !won_window {
            continue; // holder missed the detached window; retry fresh
        }
        let err = result.expect_err("write-back was refused; success must not be reported");
        let (access, focus, outcome) = match err {
            ApplyError::FocusNotRestored {
                access,
                focus,
                outcome,
                ..
            } => (access, *focus, *outcome),
            other => panic!("expected FocusNotRestored, got {other:?}"),
        };
        assert_eq!(access, SessionAccessKind::Contended);
        // The session slot was left Empty (divergence is reported, not hidden).
        assert!(
            snapshot_active_doc().is_none(),
            "slot must sit Empty pre-restore"
        );
        assert_eq!(scene_revision_token(), "0:");
        // The carried focus holds the applied command exactly once.
        let doc = focus.doc().expect("carried focus is focused");
        assert_eq!(doc.entities.len(), N + 1);
        assert_eq!(
            doc.entities
                .iter()
                .filter(|e| e.id.as_str() == "ent-new")
                .count(),
            1
        );
        assert_eq!(focus.log().map(|l| l.get_log_size()), Some(1));
        match &outcome {
            DetachedApplyOutcome::Applied { snapshot, .. } => {
                assert_eq!(snapshot.entities.len(), N + 1);
            }
            other => panic!("expected Applied outcome, got {other:?}"),
        }
        assert!(format!("{outcome}").contains("WAS applied"));

        // Recovery: restore the carried focus — do NOT re-apply.
        restore_focused_scene(focus).expect("restore after holder released");
        assert_eq!(
            snapshot_active_doc().expect("restored").entities.len(),
            N + 1
        );
        assert_eq!(log_state_snapshot().size, 1);
        let undone = undo_typed().expect("undo after recovery");
        assert_eq!(undone.entities.len(), N);
        return;
    }
    panic!("holder never won the detached window in 25 attempts");
}

/// TASK-461 AC#1/#2 (forced failure AFTER ERROR): the processor
/// rejects the command AND the restore write-back is refused. The
/// result must be `FocusNotRestored` wrapping the mapped processor
/// error — never the bare processor error over a silently emptied
/// session (the pre-fix R8-C loss). The carried focus is the
/// untouched original (document + empty history); restoring it
/// recovers the owner and a later valid command applies cleanly.
#[test]
fn apply_writeback_failure_after_error_preserves_owner_and_recovers() {
    const N: usize = 20_000; // wide detached window: error path has no snapshot clone
    for _attempt in 0..25 {
        let arc = fresh_session_arc();
        install(&arc);
        replace_active_doc(doc_with_entities(N)).expect("install");
        let release = Arc::new(AtomicBool::new(false));
        let held = Arc::new(AtomicBool::new(false));
        let holder = spawn_holder_hold_until_release(
            Arc::clone(&arc),
            Arc::clone(&release),
            Arc::clone(&held),
        );
        let result = apply_command(&envelope(Command::DeleteEntity {
            id: StableId::new("ent-nonexistent"),
        }));
        let won_window = held.load(Ordering::SeqCst);
        release.store(true, Ordering::SeqCst);
        let _ = holder.join();
        if !won_window {
            continue;
        }
        let err =
            result.expect_err("write-back was refused; bare processor error must not mask it");
        let (access, focus, outcome) = match err {
            ApplyError::FocusNotRestored {
                access,
                focus,
                outcome,
                ..
            } => (access, *focus, *outcome),
            other => panic!("expected FocusNotRestored, got {other:?}"),
        };
        assert_eq!(access, SessionAccessKind::Contended);
        assert!(
            snapshot_active_doc().is_none(),
            "slot must sit Empty pre-restore"
        );
        match &outcome {
            DetachedApplyOutcome::Rejected(inner) => {
                assert!(
                    matches!(
                        **inner,
                        ApplyError::Processor(CommandError::EntityNotFound(_))
                    ),
                    "inner error must name the processor rejection, got {inner:?}"
                );
            }
            other => panic!("expected Rejected outcome, got {other:?}"),
        }
        // Carried focus = the untouched original owner state.
        let doc = focus.doc().expect("carried focus is focused");
        assert_eq!(doc.entities.len(), N);
        assert!(
            doc.entities
                .iter()
                .all(|e| e.id.as_str() != "ent-nonexistent")
        );
        assert_eq!(focus.log().map(|l| l.get_log_size()), Some(0));

        restore_focused_scene(focus).expect("restore after holder released");
        assert_eq!(snapshot_active_doc().expect("restored").entities.len(), N);
        assert_eq!(log_state_snapshot().size, 0);
        // Recovery: a valid command now applies exactly once.
        let applied = apply_command(&create_ent_new()).expect("apply after recovery");
        assert_eq!(applied.snapshot.entities.len(), N + 1);
        assert_eq!(
            snapshot_active_doc()
                .expect("restored")
                .entities
                .iter()
                .filter(|e| e.id.as_str() == "ent-new")
                .count(),
            1
        );
        return;
    }
    panic!("holder never won the detached window in 25 attempts");
}

/// TASK-461 AC#1 (forced POISON after success): a concurrent holder
/// panics under the lock during the detached window, poisoning the
/// session mutex. The write-back reports `Poisoned` and carries the
/// applied focus; recovery installs a fresh root/session and
/// restores the carried document + history there (undo works) —
/// ownership survives even the death of the original session lock.
#[test]
fn apply_writeback_poisoned_after_success_preserves_focus_into_fresh_root() {
    const N: usize = 300;
    for _attempt in 0..25 {
        let arc = fresh_session_arc();
        install(&arc);
        replace_active_doc(doc_with_entities(N)).expect("install");
        let held = Arc::new(AtomicBool::new(false));
        let holder = spawn_holder_poison_after_take(Arc::clone(&arc), Arc::clone(&held));
        let result = apply_command(&create_ent_new());
        let _ = holder.join();
        if !held.load(Ordering::SeqCst) {
            continue; // holder never poisoned mid-window; retry fresh
        }
        let err = result.expect_err("poisoned write-back must not report success");
        let (access, focus, outcome) = match err {
            ApplyError::FocusNotRestored {
                access,
                focus,
                outcome,
                ..
            } => (access, *focus, *outcome),
            other => panic!("expected FocusNotRestored, got {other:?}"),
        };
        assert_eq!(access, SessionAccessKind::Poisoned);
        assert!(matches!(&outcome, DetachedApplyOutcome::Applied { .. }));
        assert_eq!(focus.doc().expect("focused").entities.len(), N + 1);
        assert_eq!(focus.log().map(|l| l.get_log_size()), Some(1));

        let fresh = fresh_session_arc();
        install(&fresh);
        restore_focused_scene(focus).expect("restore into fresh session");
        assert_eq!(
            snapshot_active_doc().expect("restored").entities.len(),
            N + 1
        );
        assert_eq!(log_state_snapshot().size, 1);
        let undone = undo_typed().expect("undo in recovered session");
        assert_eq!(undone.entities.len(), N);
        return;
    }
    panic!("holder never poisoned mid-window in 25 attempts");
}

/// TASK-461 AC#3 (undo): a refused write-back after a successful
/// local undo reports `FocusNotRestored` with the post-undo snapshot
/// and the carried focus (cursor already moved there); restoring it
/// makes the session coherent (redo available) without repeating
/// the undo.
#[test]
fn undo_writeback_failure_preserves_and_recovers_via_redo() {
    const N: usize = 300;
    for _attempt in 0..25 {
        let arc = fresh_session_arc();
        install(&arc);
        replace_active_doc(doc_with_entities(N)).expect("install");
        apply_command(&create_ent_new()).expect("seed apply");
        let release = Arc::new(AtomicBool::new(false));
        let held = Arc::new(AtomicBool::new(false));
        let holder = spawn_holder_hold_until_release(
            Arc::clone(&arc),
            Arc::clone(&release),
            Arc::clone(&held),
        );
        let result = undo_typed();
        let won_window = held.load(Ordering::SeqCst);
        release.store(true, Ordering::SeqCst);
        let _ = holder.join();
        if !won_window {
            continue;
        }
        let err = result.expect_err("refused write-back must not report undo success");
        let (access, focus, snapshot, applier_error) = match err {
            UndoRedoError::FocusNotRestored {
                access,
                focus,
                snapshot,
                applier_error,
                ..
            } => (access, focus, snapshot, applier_error),
            other => panic!("expected FocusNotRestored, got {other:?}"),
        };
        assert_eq!(access, SessionAccessKind::Contended);
        assert_eq!(snapshot.expect("local undo succeeded").entities.len(), N);
        assert!(applier_error.is_none());
        assert!(
            snapshot_active_doc().is_none(),
            "slot must sit Empty pre-restore"
        );
        assert_eq!(focus.doc().expect("focused").entities.len(), N);
        let log = focus.log().expect("log carried");
        assert!(
            log.can_redo() && !log.can_undo(),
            "cursor moved in carried focus"
        );

        restore_focused_scene(focus).expect("restore after holder released");
        assert_eq!(snapshot_active_doc().expect("restored").entities.len(), N);
        let state = log_state_snapshot();
        assert!(state.can_redo && !state.can_undo);
        let redone = redo_typed().expect("redo after recovery (undo NOT repeated)");
        assert_eq!(redone.entities.len(), N + 1);
        return;
    }
    panic!("holder never won the detached window in 25 attempts");
}

/// TASK-461 AC#3 (redo): mirror of the undo contract — refused
/// write-back carries the post-redo focus; restoring it recovers a
/// coherent session where undo works again.
#[test]
fn redo_writeback_failure_preserves_and_recovers_via_undo() {
    const N: usize = 300;
    for _attempt in 0..25 {
        let arc = fresh_session_arc();
        install(&arc);
        replace_active_doc(doc_with_entities(N)).expect("install");
        apply_command(&create_ent_new()).expect("seed apply");
        undo_typed().expect("seed undo");
        let release = Arc::new(AtomicBool::new(false));
        let held = Arc::new(AtomicBool::new(false));
        let holder = spawn_holder_hold_until_release(
            Arc::clone(&arc),
            Arc::clone(&release),
            Arc::clone(&held),
        );
        let result = redo_typed();
        let won_window = held.load(Ordering::SeqCst);
        release.store(true, Ordering::SeqCst);
        let _ = holder.join();
        if !won_window {
            continue;
        }
        let err = result.expect_err("refused write-back must not report redo success");
        let (access, focus, snapshot, applier_error) = match err {
            UndoRedoError::FocusNotRestored {
                access,
                focus,
                snapshot,
                applier_error,
                ..
            } => (access, focus, snapshot, applier_error),
            other => panic!("expected FocusNotRestored, got {other:?}"),
        };
        assert_eq!(access, SessionAccessKind::Contended);
        assert_eq!(
            snapshot.expect("local redo succeeded").entities.len(),
            N + 1
        );
        assert!(applier_error.is_none());
        assert!(
            snapshot_active_doc().is_none(),
            "slot must sit Empty pre-restore"
        );
        assert_eq!(focus.doc().expect("focused").entities.len(), N + 1);
        assert!(focus.log().expect("log carried").can_undo());

        restore_focused_scene(focus).expect("restore after holder released");
        assert_eq!(
            snapshot_active_doc().expect("restored").entities.len(),
            N + 1
        );
        let undone = undo_typed().expect("undo after recovery (redo NOT repeated)");
        assert_eq!(undone.entities.len(), N);
        return;
    }
    panic!("holder never won the detached window in 25 attempts");
}

/// TASK-461 typed contract for the applier-failure path (no holder):
/// `undo_typed` names `Applier` and the focus WAS restored, so the
/// session stays recoverable after repairing the document directly
/// (same forcing technique as the TASK-48 legacy contract test).
#[test]
fn undo_typed_applier_failure_restores_focus_and_recovers() {
    let arc = fresh_session_arc();
    install(&arc);
    replace_active_doc(doc_with_entities(0)).expect("install");
    apply_command(&create_ent_new()).expect("seed apply");
    with_active_doc_mut(|doc| doc.entities.clear()).expect("doc mut");

    let err = undo_typed().expect_err("applier must fail on the cleared document");
    assert!(
        matches!(err, UndoRedoError::Applier(_)),
        "expected Applier, got {err:?}"
    );
    let snap = snapshot_active_doc().expect("focus restored after applier failure");
    assert_eq!(snap.scene_id, "scene-1");
    assert_eq!(snap.entities.len(), 0);
    let state = log_state_snapshot();
    assert_eq!(state.size, 1);
    assert!(state.can_undo && !state.can_redo);

    // Repair directly, then undo/redo work again through the typed API.
    with_active_doc_mut(|doc| {
        doc.entities.push(Entity {
            id: StableId::new("ent-new"),
            local_id: LocalId::new("ent-new"),
            name: "New".to_string(),
            parent: None,
            components: vec![],
            extension_data: BTreeMap::new(),
        });
    })
    .expect("doc mut");
    assert_eq!(undo_typed().expect("undo after repair").entities.len(), 0);
    assert_eq!(redo_typed().expect("redo after repair").entities.len(), 1);
}

/// TASK-461 legacy surface: transient contention during the detached
/// window (holder keeps the lock 30 ms, well inside the 250 ms
/// write-back budget) is absorbed by the bounded retry — legacy
/// `undo()` returns the coherent snapshot and the session focus,
/// document and history all agree afterwards.
#[test]
fn legacy_undo_absorbs_transient_contention() {
    const N: usize = 300;
    for _attempt in 0..25 {
        let arc = fresh_session_arc();
        install(&arc);
        replace_active_doc(doc_with_entities(N)).expect("install");
        apply_command(&create_ent_new()).expect("seed apply");
        let held = Arc::new(AtomicBool::new(false));
        let holder = {
            let arc_c = Arc::clone(&arc);
            let held_c = Arc::clone(&held);
            std::thread::spawn(move || {
                let deadline = Instant::now() + Duration::from_secs(5);
                while Instant::now() < deadline {
                    match arc_c.try_lock() {
                        Ok(guard) => {
                            if focused_slot_is_taken(&guard) {
                                held_c.store(true, Ordering::SeqCst);
                                std::thread::sleep(Duration::from_millis(30));
                                drop(guard);
                                return;
                            }
                            drop(guard);
                        }
                        Err(_) => {}
                    }
                }
            })
        };
        let result = undo();
        let _ = holder.join();
        if !held.load(Ordering::SeqCst) {
            continue; // contention never actually happened; retry fresh
        }
        let snap = result.expect("transient contention must be absorbed by the budget");
        assert_eq!(snap.entities.len(), N);
        assert_eq!(
            snapshot_active_doc()
                .expect("session coherent")
                .entities
                .len(),
            N
        );
        let state = log_state_snapshot();
        assert!(state.can_redo && !state.can_undo);
        return;
    }
    panic!("holder never won the detached window in 25 attempts");
}
