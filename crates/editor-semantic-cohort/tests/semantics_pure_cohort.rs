//! TASK-392 pure semantic cohort: application-layer playtest
//! *interpretation* with no Bevy execution in the build.
//!
//! This crate is the designated TASK-392 cohort (it consumes
//! `editor-application`/`gameplay-runtime` with
//! `default-features = false`; package-local tests cannot compile
//! Bevy-free because Cargo still builds their dev-cycle):
//! it parses/validates recorded replays, plans render windows,
//! fingerprints scene documents, causally diagnoses a fabricated
//! divergence report and renders port-backed envelopes through a
//! stub [`DocumentPlayback`] — never building a Bevy `App`, never
//! recording, never running the simulation. Engine parity (the
//! same verify/diagnose algorithm over the real runtime, browser
//! and native) is proven by the default-profile `playtest` and
//! `differential_contract` targets; this file proves the
//! interpretation half stands alone on the same shared types.

use std::collections::BTreeMap;

use editor_application::playtest::{
    DocumentPlayback, PlaytestError, determinism_declaration, diagnose_divergence,
    document_world_fingerprint, inspect_replay_document_text, inspect_replay_text,
    parse_replay_text, render_window_text, verify_replay_document_text,
};
use editor_model::ComponentInstance;
use editor_model::SceneDocument;
use editor_model::document::Entity;
use editor_model::error_code::ErrorCode;
use editor_model::ids::{LocalId, StableId};
use gameplay_runtime::{
    DivergenceReport, EntitySnapshot, FirstDifference, InspectionOutcome, REPLAY_DIGEST_ALGO,
    Replay, ReplayHeader, ReplayTick, ReplayVerdict, SceneSnapshot, TickInput, WindowStatus,
    WindowTick,
};
use serde_json::{Value, json};

fn snapshot_at(x: f32) -> SceneSnapshot {
    let mut entities = BTreeMap::new();
    entities.insert(
        "Player".to_string(),
        EntitySnapshot {
            translation: [x, 26.0, 0.0],
            enemy_direction: None,
        },
    );
    SceneSnapshot { entities }
}

/// A fabricated *recorded* replay (no recorder, no App): three
/// ticks of the Player walking east at 20px/tick.
fn recorded_replay() -> Replay {
    let ticks = (0..3u64)
        .map(|tick| ReplayTick {
            tick,
            input: if tick == 0 {
                TickInput::NONE
            } else {
                TickInput::RIGHT
            },
            shots: Vec::new(),
            snapshot: snapshot_at(tick as f32 * 20.0),
            lab_events: Vec::new(),
            state_summary: String::new(),
            digest: format!("digest-{tick}"),
        })
        .collect();
    Replay {
        header: ReplayHeader {
            format_version: gameplay_runtime::REPLAY_FORMAT_VERSION,
            runtime_version: gameplay_runtime::REPLAY_RUNTIME_VERSION,
            world_fingerprint: "doc-world-v1:probe".to_string(),
            simulation_rules_version: gameplay_runtime::SimulationRulesVersion::Historical10Hz
                .id()
                .to_string(),
            tick_dt_nanos: 100_000_000,
            tick_count: 3,
            digest_algo: REPLAY_DIGEST_ALGO.to_string(),
        },
        ticks,
    }
}

/// Scene document carrying one Player entity (Transform2D at `x`).
fn player_doc(x: f64) -> SceneDocument {
    let mut doc = SceneDocument::default();
    doc.scene_id = "scene-pure-cohort".to_string();
    doc.entities.push(Entity {
        id: StableId::new("ent-player"),
        local_id: LocalId::new("ent-player"),
        name: "Player".to_string(),
        parent: None,
        components: vec![
            ComponentInstance {
                type_id: editor_model::schema::ComponentTypeId::new("editor.Transform2D"),
                values: json!({ "translation": { "x": x, "y": 26.0 } }),
            },
            ComponentInstance {
                type_id: editor_model::schema::ComponentTypeId::new("game.PlayerController"),
                values: json!({ "speed": 200.0, "jump_force": 400.0 }),
            },
        ],
        extension_data: Default::default(),
    });
    doc
}

/// Port stub: returns a canned inspection outcome. This stands in
/// for the adapter-side execution behind the port (envelope
/// rendering is what is under test here, not the engine).
struct StubPlayback(Result<InspectionOutcome, PlaytestError>);

impl DocumentPlayback for StubPlayback {
    fn record_document(
        &self,
        _doc: &SceneDocument,
        _inputs: &[TickInput],
    ) -> Result<Replay, PlaytestError> {
        Err(PlaytestError::invalid_input(
            "stub port: recording is not under test in the pure cohort",
        ))
    }

    fn inspect_document(
        &self,
        _replay: &Replay,
        _doc: &SceneDocument,
        _window_radius: u64,
    ) -> Result<InspectionOutcome, PlaytestError> {
        self.0.clone()
    }
}

#[test]
fn recorded_side_inspection_needs_no_playback() {
    let text = recorded_replay().to_json();
    let envelope = inspect_replay_text(&text, None, 1).expect("recorded replay inspects");
    assert_eq!(envelope["ok"], json!(true));
    assert_eq!(envelope["tick_count"], json!(3));
    assert_eq!(envelope["recorded_tick"]["tick"], json!(2));
    assert_eq!(envelope["recorded_tick"]["digest"], json!("digest-2"));
    // Declared honestly: interpretation ran, playback did not.
    assert_eq!(envelope["playback"]["status"], json!("not_run"));
    assert_eq!(envelope["digest_algo"], json!(REPLAY_DIGEST_ALGO));
}

#[test]
fn render_window_plan_marks_relations_without_capture() {
    let text = recorded_replay().to_json();
    let envelope = render_window_text(&text, Some(1), 1).expect("window plans");
    let ticks = envelope["render_window"]["ticks"]
        .as_array()
        .expect("window ticks");
    let relations: Vec<&str> = ticks
        .iter()
        .map(|t| t["relation"].as_str().expect("relation"))
        .collect();
    assert_eq!(relations, ["before", "divergence", "after"]);
    assert_eq!(envelope["capture"]["status"], json!("NOT_RUN"));
}

#[test]
fn malformed_and_invalid_replays_fail_typed() {
    let err = parse_replay_text("{").expect_err("malformed JSON refuses");
    assert_eq!(err.code, ErrorCode::InvalidFormat);

    let mut replay = recorded_replay();
    replay.header.world_fingerprint = String::new();
    let err = inspect_replay_text(&replay.to_json(), None, 1)
        .expect_err("empty world fingerprint refuses");
    assert_eq!(err.code, ErrorCode::InvalidFormat);

    let mut replay = recorded_replay();
    replay.header.tick_count = 99;
    let err =
        inspect_replay_text(&replay.to_json(), None, 1).expect_err("truncated recording refuses");
    assert_eq!(err.code, ErrorCode::Truncated);
}

#[test]
fn document_fingerprint_is_stable_and_edit_sensitive() {
    let a = player_doc(0.0);
    let b = player_doc(0.0);
    let drifted = player_doc(500.0);
    let fp = document_world_fingerprint(&a);
    assert!(fp.starts_with("doc-world-v1:"), "fingerprint: {fp}");
    assert_eq!(fp, document_world_fingerprint(&b));
    assert_ne!(fp, document_world_fingerprint(&drifted));
}

#[test]
fn diagnosis_resolves_entity_and_gates_correction_without_playback() {
    use editor_application::playtest::{CorrectionOutcome, HypothesisKind, HypothesisSupport};

    let replay = recorded_replay();
    let report = DivergenceReport {
        tick: 0,
        expected_digest: "digest-0".to_string(),
        actual_digest: "playback-0".to_string(),
        detail: "entity 'Player' axis 0: expected 0 (bits 00000000), actual 500 (bits 43fa0000)"
            .to_string(),
        first_difference: FirstDifference::EntityAxis {
            name: "Player".to_string(),
            axis: 0,
            expected: 0.0,
            actual: 500.0,
        },
        ticks_verified_before: 0,
        expected_tick: replay.ticks[0].clone(),
        actual_snapshot: snapshot_at(500.0),
        actual_lab_events: Vec::new(),
        actual_summary: String::new(),
        window: vec![WindowTick {
            tick: 0,
            expected_digest: "digest-0".to_string(),
            snapshot: replay.ticks[0].snapshot.clone(),
            status: WindowStatus::Divergent,
        }],
    };

    // Document authored where playback diverged (tick 0, exact
    // bit-match): drift is supported and a correction is proposed.
    let diagnosis = diagnose_divergence(&player_doc(500.0), &report, 1_000)
        .expect("diagnosis over recorded report + document");
    assert_eq!(diagnosis.observation.entity_name.as_deref(), Some("Player"));
    assert_eq!(
        diagnosis.observation.entity_id,
        Some(StableId::new("ent-player"))
    );
    assert!(diagnosis.hypotheses.iter().any(|h| {
        h.kind == HypothesisKind::DocumentTranslationDrift
            && h.support == HypothesisSupport::Supported
    }));
    assert!(
        matches!(diagnosis.correction, CorrectionOutcome::Proposed(_)),
        "drift-supported diagnosis proposes: {:?}",
        diagnosis.correction
    );

    // Document authored where the recording says the world was:
    // drift is contradicted, so no correction is proposed.
    let diagnosis = diagnose_divergence(&player_doc(0.0), &report, 1_000)
        .expect("diagnosis over recorded report + document");
    assert!(
        matches!(diagnosis.correction, CorrectionOutcome::Refused(_)),
        "drift-contradicted diagnosis refuses: {:?}",
        diagnosis.correction
    );
}

#[test]
fn port_backed_envelopes_render_without_engine() {
    let text = recorded_replay().to_json();
    let doc = player_doc(0.0);
    let stub = StubPlayback(Ok(InspectionOutcome::Verified(ReplayVerdict {
        ticks_verified: 3,
        final_digest: "digest-2".to_string(),
        digests: vec![
            "digest-0".to_string(),
            "digest-1".to_string(),
            "digest-2".to_string(),
        ],
    })));

    let envelope =
        verify_replay_document_text(&text, &doc, 2, &stub).expect("port-backed verify envelope");
    assert_eq!(envelope["outcome"], json!("verified"));
    assert_eq!(envelope["world"]["kind"], json!("document"));
    assert_eq!(
        envelope["world"]["fingerprint"],
        json!(document_world_fingerprint(&doc))
    );

    let inspected = inspect_replay_document_text(&text, &doc, None, 2, &stub)
        .expect("port-backed inspect envelope");
    assert_eq!(inspected["playback"]["status"], json!("verified"));
    assert_eq!(inspected["playback"]["ticks_verified"], json!(3));

    let refusing = StubPlayback(Err(PlaytestError::new(
        ErrorCode::WorldMismatch,
        "world fingerprint mismatch at tick 0 (stub)",
    )));
    let err = verify_replay_document_text(&text, &doc, 2, &refusing)
        .expect_err("foreign world refuses typed");
    assert_eq!(err.code, ErrorCode::WorldMismatch);
}

#[test]
fn determinism_declaration_is_declared_not_implied() {
    let declaration: Value = determinism_declaration();
    assert_eq!(declaration["digest_algo"], json!(REPLAY_DIGEST_ALGO));
    let limits = declaration["determinism_limits"]
        .as_array()
        .expect("declared limits");
    assert!(!limits.is_empty(), "limits declared verbatim: {limits:?}");
}
