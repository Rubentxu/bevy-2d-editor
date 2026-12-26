//! TASK-463: the scalar revision read (`scene_revision_token`) must
//! return only the token WITHOUT cloning the document, while the
//! full TASK-438 observation remains available for consumers that
//! need the document.
//!
//! Pre-fix, `scene_revision_token` routed through
//! `active_scene_observation`, whose `SceneFocus::observe` clones
//! the whole `SceneDocument` — so asking for the token copied the
//! entire scene and discarded it (R8-E).
//!
//! Contracts pinned here:
//! 1. Token parity with the full observation at every step: load,
//!    edit (`apply_command`), undo, scene change (`swap_scene`).
//! 2. Zero document clones on the scalar path — proven by
//!    construction (source assertion on the function body) and
//!    corroborated by the release bench below (scalar cost flat
//!    between 10 and 10000 entities while observation cost grows).
//! 3. Legacy collapse parity (TASK-462): under contention /
//!    absence the scalar reports `"0:"`, exactly like
//!    `active_scene_observation().revision_token`.
//!
//! Bench (release, reproducible):
//!   CARGO_TARGET_DIR=$PWD/target bld rust cargo test --release \
//!     -p editor-bevy --test task463_revision_scalar -- \
//!     --ignored --nocapture bench_1000_reads

#[path = "support/mod.rs"]
mod support;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use editor_bevy::StableId;
use editor_bevy::document::{Entity, LocalId, SceneDocument};
use editor_bevy::scene_session::{
    SceneObservationOutcome, active_scene_observation, apply_command, observe_active_scene,
    replace_active_doc, scene_revision_token, snapshot_active_doc, swap_scene, undo,
};
use editor_bevy::scene_state::with_registry_mut;
use editor_model::EditorSessionPort;
use editor_model::command::{Command, CommandEnvelope, CommandMetadata};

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

fn doc_with_entities(scene_id: &str, n: usize) -> SceneDocument {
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
        scene_id: scene_id.to_string(),
        name: "Default".to_string(),
        entities,
        instances: BTreeMap::new(),
        extension_data: BTreeMap::new(),
    }
}

/// AC#1 parity: scalar token == full-observation token (and ==
/// typed-observation token when `Observed`) in the same state.
fn assert_parity(step: &str) -> String {
    let scalar = scene_revision_token();
    let legacy = active_scene_observation().revision_token;
    assert_eq!(scalar, legacy, "{step}: scalar must equal legacy observation token");
    if let SceneObservationOutcome::Observed(obs) = observe_active_scene() {
        assert_eq!(scalar, obs.revision_token, "{step}: scalar must equal typed observation token");
    }
    scalar
}

#[test]
fn scalar_token_parity_load_edit_undo_and_scene_change() {
    let arc = fresh_session_arc();
    install(&arc);

    // Cargar: no focus yet -> "0:" on both paths.
    assert_eq!(assert_parity("before load"), "0:");

    replace_active_doc(doc_with_entities("scene-1", 2)).expect("install scene-1");
    let after_load = assert_parity("after load");
    assert_ne!(after_load, "0:");
    assert!(after_load.ends_with(":scene-1"), "load token: {after_load}");

    // Full observation is conserved: doc still returned whole.
    let obs = active_scene_observation();
    assert_eq!(obs.doc.as_ref().expect("doc present").entities.len(), 2);
    assert_eq!(snapshot_active_doc(), obs.doc);

    // Editar: apply moves the revision exactly once on both paths.
    let envelope = CommandEnvelope {
        command: Command::CreateEntity {
            id: StableId::new("ent-new"),
            name: "New".to_string(),
            components: vec![],
        },
        metadata: CommandMetadata::now(editor_model::Principal::User),
    };
    apply_command(&envelope).expect("apply");
    let after_edit = assert_parity("after edit");
    assert_ne!(after_edit, after_load, "edit must move the token");

    // Deshacer: undo moves the revision again, identically on both paths.
    undo().expect("undo");
    let after_undo = assert_parity("after undo");
    assert_ne!(after_undo, after_edit, "undo must move the token");

    // Cambiar escena: pre-populate registry with scene-2, then swap.
    with_registry_mut(|r| {
        r.store_to(
            "scene-2",
            doc_with_entities("scene-2", 1),
            editor_model::operation_log::OperationLog::new_const(),
        );
    });
    swap_scene("scene-1", "scene-2").expect("session installed");
    let after_swap = assert_parity("after scene change");
    assert!(after_swap.ends_with(":scene-2"), "swap token: {after_swap}");
    assert_ne!(after_swap, after_undo);
}

/// AC#2 (construction): the scalar body must not reach the document
/// clone. Source assertion over the real function body in
/// `src/scene_session.rs` — the path asks the slot for its token
/// and never touches `doc`, `observe`, or any clone.
#[test]
fn scalar_path_has_no_document_clone_by_construction() {
    let src = include_str!("../src/scene_session.rs");
    let start = src
        .find("pub fn scene_revision_token")
        .expect("scene_revision_token must exist in scene_session.rs");
    let rest = &src[start..];
    let end = rest.find("\n}\n").expect("function body must close");
    let body = &rest[..end];

    assert!(
        body.contains("try_with_scene"),
        "scalar path must read the slot directly:\n{body}"
    );
    assert!(
        body.contains(".revision_token()"),
        "scalar path must ask the focus for its token:\n{body}"
    );
    for forbidden in [
        "active_scene_observation",
        "focused_scene_observation",
        "observe_active_scene",
        "cloned(",
        ".doc(",
        "snapshot_active_doc",
    ] {
        assert!(
            !body.contains(forbidden),
            "scalar path must not contain `{forbidden}` (TASK-463 zero-clone):\n{body}"
        );
    }

    // And the full observation path still exists for doc consumers.
    assert!(src.contains("pub fn active_scene_observation()"));
    assert!(src.contains("pub fn snapshot_active_doc()"));
}

/// AC#2 parity under contention (TASK-462 legacy collapse): while
/// the session lock is held elsewhere the scalar reports `"0:"`,
/// exactly like the legacy full observation — never a stale token.
#[test]
fn scalar_token_collapses_like_legacy_observation_under_contention() {
    let arc = fresh_session_arc();
    install(&arc);
    replace_active_doc(doc_with_entities("scene-1", 2)).expect("install scene");
    assert_ne!(scene_revision_token(), "0:");

    let guard = arc.lock().unwrap();
    assert_eq!(observe_active_scene(), SceneObservationOutcome::Contended);
    assert_eq!(scene_revision_token(), "0:");
    assert_eq!(
        scene_revision_token(),
        active_scene_observation().revision_token,
        "scalar and legacy observation must collapse identically"
    );
    drop(guard);

    // Recovery: same token as before the contention gap.
    assert_ne!(scene_revision_token(), "0:");
    assert_parity("after contention recovery");
}

/// AC#2 parity when absent: a thread with no composition root
/// installed reports `"0:"` on the scalar path too.
#[test]
fn scalar_token_is_zero_when_session_absent() {
    let token = std::thread::spawn(scene_revision_token)
        .join()
        .expect("thread must not panic");
    assert_eq!(token, "0:");
}

fn bench_reads(label: &str, n_entities: usize) {
    // Scalar: 1000 reads, 5 rounds, report every round + median.
    for _ in 0..20 {
        std::hint::black_box(scene_revision_token());
    }
    let mut scalar_rounds = Vec::new();
    for _ in 0..5 {
        let t0 = Instant::now();
        let mut acc = 0usize;
        for _ in 0..1000 {
            acc += scene_revision_token().len();
        }
        let elapsed = t0.elapsed();
        std::hint::black_box(acc);
        scalar_rounds.push(elapsed);
    }
    scalar_rounds.sort();
    let scalar_median = scalar_rounds[scalar_rounds.len() / 2];

    // Full observation (clones the document) for contrast.
    for _ in 0..5 {
        std::hint::black_box(active_scene_observation());
    }
    let mut obs_rounds = Vec::new();
    for _ in 0..5 {
        let t0 = Instant::now();
        let mut acc = 0usize;
        for _ in 0..1000 {
            let obs = active_scene_observation();
            acc += obs.revision_token.len() + obs.doc.as_ref().map_or(0, |d| d.entities.len());
        }
        let elapsed = t0.elapsed();
        std::hint::black_box(acc);
        obs_rounds.push(elapsed);
    }
    obs_rounds.sort();
    let obs_median = obs_rounds[obs_rounds.len() / 2];

    let fmt_rounds = |rounds: &[std::time::Duration]| {
        rounds
            .iter()
            .map(|d| format!("{:.3}ms", d.as_secs_f64() * 1e3))
            .collect::<Vec<_>>()
            .join(", ")
    };
    println!(
        "TASK-463 bench [{label}] entities={n_entities} reads=1000 \
         scalar_median={:.3}ms ({:.3}us/read) rounds=[{}] | \
         observation_median={:.3}ms ({:.3}us/read) rounds=[{}]",
        scalar_median.as_secs_f64() * 1e3,
        scalar_median.as_secs_f64() * 1e6 / 1000.0,
        fmt_rounds(&scalar_rounds),
        obs_median.as_secs_f64() * 1e3,
        obs_median.as_secs_f64() * 1e6 / 1000.0,
        fmt_rounds(&obs_rounds),
    );
}

/// AC#3 bench: 1000 scalar reads (and, for contrast, 1000 full
/// observations) over documents with 10 and 10000 entities.
/// Run in release (see file header); ignored in the normal suite.
#[test]
#[ignore = "release bench (TASK-463): run explicitly with --release --ignored --nocapture"]
fn bench_1000_reads_10_vs_10000_entities() {
    let arc = fresh_session_arc();
    install(&arc);

    replace_active_doc(doc_with_entities("scene-1", 10)).expect("install 10-entity doc");
    assert_parity("bench 10 entities");
    bench_reads("small", 10);

    replace_active_doc(doc_with_entities("scene-1", 10000)).expect("install 10000-entity doc");
    assert_parity("bench 10000 entities");
    bench_reads("large", 10000);
}
