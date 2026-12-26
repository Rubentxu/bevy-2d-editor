//! TASK-462: distinguish "session busy" from "scene empty" on the
//! scene-observation path.
//!
//! Characterization (pre-fix): `active_scene_observation` read
//! through the legacy `Option` form (`with_focus_mut` →
//! `with_scene_mut`), so SessionAccess::Contended / Poisoned /
//! Absent (TASK-439) and a genuinely unfocused slot all collapsed
//! into the same empty pair `(None, "0:")` — the view published
//! "no scene" whenever the session lock was merely busy.
//!
//! The typed `observe_active_scene` names the four cases:
//! - `Observed(pair)` — lock acquired; the empty pair here is a
//!   VALID publishable state (no scene focused), and a focused but
//!   empty scene is `Observed(Some(doc))` with a real token;
//! - `Contended` — transient; the view keeps its last known pair;
//! - `Poisoned` — persistent failure, reported on every attempt;
//! - `Absent` — no session installed on this thread.
//! The legacy surface (`active_scene_observation`,
//! `snapshot_active_doc`, `scene_revision_token`) keeps reporting
//! the empty pair for every non-`Observed` case (parity).
//!
//! Barriers mirror the TASK-461 harness: the test thread itself
//! holds the raw session mutex (reentrant `try_lock` = Contended),
//! a holder thread panics under the lock (Poisoned), and a fresh
//! thread has no composition root installed (Absent). The root is
//! thread-local, so tests stay parallel-safe.

#[path = "support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use editor_bevy::StableId;
use editor_bevy::document::{Entity, LocalId, SceneDocument};
use editor_bevy::scene_session::{
    SceneObservationOutcome, SessionAccessKind, active_scene_observation, observe_active_scene,
    replace_active_doc, scene_revision_token, snapshot_active_doc,
};
use editor_model::EditorSessionPort;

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

fn observed() -> editor_model::scene_focus::SceneFocusObservation {
    match observe_active_scene() {
        SceneObservationOutcome::Observed(observation) => observation,
        other => panic!("expected Observed, got {other:?}"),
    }
}

/// Case 1 (valid read): a loaded scene observes as its coherent
/// pair, and the legacy reads agree with the typed outcome.
#[test]
fn valid_read_publishes_coherent_pair_with_legacy_parity() {
    let arc = fresh_session_arc();
    install(&arc);
    let doc = doc_with_entities(2);
    replace_active_doc(doc.clone()).expect("install scene");

    let outcome = observe_active_scene();
    assert_eq!(outcome.access_str(), "present");
    assert_eq!(outcome.access_kind(), None);
    let observation = observed();
    assert_eq!(observation.doc, Some(doc));
    assert_ne!(observation.revision_token, "0:");
    assert!(observation.revision_token.ends_with(":scene-1"));

    // Legacy parity: same pair through the pre-existing surface.
    assert_eq!(active_scene_observation(), observation);
    assert_eq!(snapshot_active_doc(), observation.doc);
    assert_eq!(scene_revision_token(), observation.revision_token);
}

/// Case 1b (genuinely empty scene): a focused document with zero
/// entities is a valid read — `Some(doc)` with a real token, never
/// confused with the no-scene empty pair.
#[test]
fn focused_empty_scene_is_observed_not_absent() {
    let arc = fresh_session_arc();
    install(&arc);
    replace_active_doc(doc_with_entities(0)).expect("install empty scene");

    let observation = observed();
    let doc = observation
        .doc
        .expect("focused empty scene must be present");
    assert_eq!(doc.entities.len(), 0);
    assert_ne!(observation.revision_token, "0:");
    assert_eq!(snapshot_active_doc(), Some(doc));
}

/// Case 2 (absence): session installed, nothing focused — the
/// empty pair is a VALID observation (`access = present`), the
/// state the view may legitimately publish as "no scene".
#[test]
fn no_focused_scene_observes_as_valid_empty_pair() {
    let arc = fresh_session_arc();
    install(&arc);

    let outcome = observe_active_scene();
    assert_eq!(outcome.access_str(), "present");
    assert_eq!(outcome.access_kind(), None);
    let observation = observed();
    assert_eq!(observation.doc, None);
    assert_eq!(observation.revision_token, "0:");

    // Legacy parity for the genuinely-unfocused state.
    assert_eq!(active_scene_observation(), observation);
    assert_eq!(snapshot_active_doc(), None);
    assert_eq!(scene_revision_token(), "0:");
}

/// Case 3 (contention): while another holder has the session lock
/// the typed outcome is `Contended` — NOT the empty pair — so the
/// view keeps its last known document instead of publishing "no
/// scene". The legacy surface still collapses to empty (parity,
/// asserted to pin the old behavior). After release, the SAME
/// coherent pair is observed again: recovery publishes one pair
/// attributed to its own token, nothing mixed across the gap.
#[test]
fn contention_is_named_and_recovers_to_the_same_coherent_pair() {
    let arc = fresh_session_arc();
    install(&arc);
    let doc = doc_with_entities(2);
    replace_active_doc(doc.clone()).expect("install scene");
    let before = observed();

    let guard = arc.lock().unwrap();
    let outcome = observe_active_scene();
    assert_eq!(outcome, SceneObservationOutcome::Contended);
    assert_eq!(outcome.access_str(), "contended");
    assert_eq!(outcome.access_kind(), Some(SessionAccessKind::Contended));
    // Legacy collapse, pinned: the old surface cannot tell this
    // from a genuinely unfocused scene.
    assert_eq!(snapshot_active_doc(), None);
    assert_eq!(scene_revision_token(), "0:");
    assert_eq!(
        active_scene_observation(),
        editor_model::scene_focus::SceneFocusObservation::empty()
    );
    drop(guard);

    let after = observed();
    assert_eq!(after, before, "recovery re-observes the same coherent pair");
    assert_eq!(after.doc, Some(doc));
}

/// Case 4 (poison): a holder that panicked under the lock poisons
/// the session permanently (for this instance). Every attempt
/// names `Poisoned` — a persistent, reportable failure, never an
/// empty scene — and the legacy surface keeps collapsing to empty
/// (parity). Installing a fresh session/root recovers observation.
#[test]
fn poison_is_a_persistent_named_failure_until_a_fresh_session() {
    let arc = fresh_session_arc();
    install(&arc);
    replace_active_doc(doc_with_entities(1)).expect("install scene");

    let holder = {
        let arc_c = Arc::clone(&arc);
        std::thread::spawn(move || {
            let _guard = arc_c.lock().unwrap();
            panic!("TASK-462 intentional poison: holder panics while holding the lock");
        })
    };
    assert!(holder.join().is_err(), "holder must have panicked");

    for attempt in 0..2 {
        let outcome = observe_active_scene();
        assert_eq!(
            outcome,
            SceneObservationOutcome::Poisoned,
            "attempt {attempt}: poison must stay named, not degrade to empty"
        );
        assert_eq!(outcome.access_str(), "poisoned");
        assert_eq!(outcome.access_kind(), Some(SessionAccessKind::Poisoned));
    }
    // Legacy parity: still the empty pair through the old surface.
    assert_eq!(snapshot_active_doc(), None);
    assert_eq!(scene_revision_token(), "0:");

    // Recovery path: a fresh session serves again.
    let fresh = fresh_session_arc();
    install(&fresh);
    replace_active_doc(doc_with_entities(1)).expect("install scene into fresh session");
    assert_eq!(observed().doc, Some(doc_with_entities(1)));
}

/// Case 5 (absent): a thread with no composition root installed
/// names `Absent` instead of the valid-empty pair, with legacy
/// parity (empty pair) on the old surface.
#[test]
fn absent_session_is_named_not_a_valid_empty_scene() {
    let outcome = std::thread::spawn(observe_active_scene)
        .join()
        .expect("thread must not panic");
    assert_eq!(outcome, SceneObservationOutcome::Absent);
    assert_eq!(outcome.access_str(), "absent");
    assert_eq!(outcome.access_kind(), Some(SessionAccessKind::Absent));

    let legacy = std::thread::spawn(|| {
        (
            snapshot_active_doc(),
            scene_revision_token(),
            active_scene_observation(),
        )
    })
    .join()
    .expect("thread must not panic");
    assert_eq!(legacy.0, None);
    assert_eq!(legacy.1, "0:");
    assert_eq!(
        legacy.2,
        editor_model::scene_focus::SceneFocusObservation::empty()
    );
}
