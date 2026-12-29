//! TASK-254: playtest copilot over the shared replay core.
//!
//! - A real recorded replay verifies over Bevy headless through
//!   the CLI (`verify` exit 0), carrying the declared digest
//!   determinism limits.
//! - A deliberately seeded failure (tampered tick input) is
//!   detected and located at its first divergent tick with the
//!   expected-vs-actual report and render-window plan.
//! - A document-drift divergence becomes a staged TASK-248
//!   ChangeSet proposal: preview/reject leave the stored scene
//!   byte-identical, and only the explicit authorized apply
//!   lane changes it. The CLI propose path never writes.
//! - `inspect`/`render-window` declare playback/capture NOT_RUN
//!   with causes (recorded-side only; no GUI viewer in this
//!   slice — headless playback over the shared systems bundle
//!   is the contrasted path).
//!
//! Declared NOT_RUN: GUI replay playback contrast (no scrub
//! surface exists yet) and GPU pixel capture of the render
//! window (the offscreen harness renders asset-built worlds;
//! the plan lists the exact ticks/digests to capture).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use bevy::prelude::*;
use editor_application::changeset_service::ChangeSetService;
use editor_application::playtest::{
    CorrectionOutcome, CorrectionRefusalKind, HypothesisKind, HypothesisSupport, correction_for,
    diagnose_divergence, diagnose_divergence_for_entity, verify_replay,
};
use editor_application::playtest_cli::execute;
use editor_application::scene_service::SceneService;
use editor_bevy::adapter_impls::playtest_app::BevyDocumentPlayback;
use editor_bevy::operation_log::ProcessorApply;
use editor_model::ComponentInstance;
use editor_model::SceneDocument;
use editor_model::document::Entity;
use editor_model::ids::{LocalId, StableId};
use gameplay_runtime::{
    DivergenceReport, FirstDifference, InspectionOutcome, REFERENCE_LAB_FINGERPRINT, Replay,
    ReplayRecorder, TickInput, build_reference_lab_app, inspect_replay, reference_tick_dt,
};
use serde_json::{Value, json};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-playtest-{tag}-{}-{n}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A real 6-tick recording over the canonical reference world.
fn record_reference_replay() -> Replay {
    let mut app = build_reference_lab_app();
    let mut recorder = ReplayRecorder::new(REFERENCE_LAB_FINGERPRINT, reference_tick_dt());
    for input in [
        TickInput::NONE,
        TickInput::RIGHT,
        TickInput::RIGHT,
        TickInput::NONE,
        TickInput::RIGHT,
        TickInput::NONE,
    ] {
        recorder.record_tick(&mut app, input);
    }
    recorder
        .finish_with_app(&app)
        .expect("no shots pending after the last tick")
}

/// Scene document carrying the reference world's Player entity
/// (Transform2D at `x`, y=26) — the document the copilot may
/// propose corrections against.
fn player_doc(x: f64) -> SceneDocument {
    let mut doc = SceneDocument::default();
    doc.scene_id = "scene-playtest".to_string();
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
            // TASK-268: the fixture mirrors the reference world's
            // Player, controller included, so causal hypotheses
            // can tell input-driven motion from authoring drift.
            ComponentInstance {
                type_id: editor_model::schema::ComponentTypeId::new("game.PlayerController"),
                values: json!({ "speed": 200.0, "jump_force": 400.0 }),
            },
        ],
        extension_data: Default::default(),
    });
    doc
}

/// Playback divergence caused by document drift: the same
/// reference world but the Player spawned 500px east. Tick 0
/// (platform carry only) already diverges on Player.x.
fn drifted_report(replay: &Replay) -> DivergenceReport {
    let mut app = build_reference_lab_app();
    {
        let world = app.world_mut();
        let mut query = world.query::<(&Name, &mut Transform)>();
        for (name, mut transform) in query.iter_mut(world) {
            if name.as_str() == "Player" {
                transform.translation.x = 500.0;
            }
        }
    }
    match inspect_replay(&mut app, replay, REFERENCE_LAB_FINGERPRINT) {
        Ok(InspectionOutcome::Diverged(report)) => report,
        other => panic!("expected drift divergence, got {other:?}"),
    }
}

fn player_translation_x(doc: &SceneDocument) -> f64 {
    let entity = doc.entities.iter().find(|e| e.name == "Player").unwrap();
    entity.components[0].values["translation"]["x"]
        .as_f64()
        .expect("translation.x is a number")
}

fn write_json(path: &Path, value: &Value) -> String {
    let text = serde_json::to_string_pretty(value).unwrap();
    std::fs::write(path, &text).unwrap();
    text
}

fn run_cli(args: Vec<&str>) -> (i32, Value, String) {
    let result = execute(
        args.iter().map(|s| s.to_string()).collect(),
        &BevyDocumentPlayback,
    );
    let value: Value = if result.stdout.trim().is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&result.stdout).expect("CLI stdout is one JSON object")
    };
    (result.exit_code, value, result.stderr)
}

fn find_file_bytes(root: &Path, name: &str) -> Vec<u8> {
    fn walk(dir: &Path, name: &str) -> Option<PathBuf> {
        for entry in std::fs::read_dir(dir).ok()? {
            let entry = entry.ok()?;
            let path = entry.path();
            if path.is_dir() {
                if let Some(found) = walk(&path, name) {
                    return Some(found);
                }
            } else if path.file_name().is_some_and(|f| f == name) {
                return Some(path);
            }
        }
        None
    }
    let found = walk(root, name).unwrap_or_else(|| panic!("{name} stored under {root:?}"));
    std::fs::read(&found).unwrap()
}

#[test]
fn cli_verify_intact_replay_passes_with_determinism_declaration() {
    let tmp = TempDir::new("verify-ok");
    let replay = record_reference_replay();
    let replay_path = tmp.path().join("replay.json");
    write_json(&replay_path, &serde_json::to_value(&replay).unwrap());

    let (code, out, stderr) = run_cli(vec!["verify", "--replay", replay_path.to_str().unwrap()]);
    assert_eq!(code, 0, "intact replay verifies: {out} {stderr}");
    assert_eq!(out["ok"], json!(true));
    assert_eq!(out["outcome"], json!("verified"));
    assert_eq!(out["digest_algo"], json!("sha256-canon-v1"));
    assert_eq!(
        out["final_digest"],
        json!(replay.ticks.last().unwrap().digest)
    );
    assert_eq!(out["ticks_verified"], json!(replay.ticks.len()));
    let limits = out["determinism_limits"]
        .as_array()
        .expect("limits declared");
    assert!(limits.len() >= 4, "limits next to the digest: {limits:?}");
    assert!(
        limits
            .iter()
            .any(|l| l.as_str().unwrap().contains("NOT promised bit-identical")),
        "cross-platform limit declared verbatim: {limits:?}"
    );
}

#[test]
fn cli_verify_seeded_tamper_locates_first_divergent_tick() {
    let tmp = TempDir::new("verify-tampered");
    let mut replay = record_reference_replay();
    // Deliberate seeded failure: tick 1 was recorded RIGHT.
    replay.ticks[1].input = TickInput::LEFT;
    let replay_path = tmp.path().join("replay.json");
    write_json(&replay_path, &serde_json::to_value(&replay).unwrap());

    let (code, out, stderr) = run_cli(vec!["verify", "--replay", replay_path.to_str().unwrap()]);
    assert_eq!(
        code, 1,
        "divergence is exit 1, not an error: {out} {stderr}"
    );
    assert_eq!(out["outcome"], json!("diverged"));
    assert_eq!(
        out["first_divergent_tick"],
        json!(1),
        "localized at the seeded tick"
    );
    let report = &out["report"];
    assert_eq!(report["tick"], json!(1));
    assert_eq!(report["ticks_verified_before"], json!(1));
    assert!(report["detail"].as_str().unwrap().contains("Player"));
    let diff = &report["first_difference"];
    assert_eq!(diff["EntityAxis"]["name"], json!("Player"));
    assert_eq!(diff["EntityAxis"]["axis"], json!(0));
    // Expected vs actual snapshots ride along for inspection.
    let expected_x = report["expected_tick"]["snapshot"]["entities"]["Player"]["translation"][0]
        .as_f64()
        .unwrap();
    let actual_x = report["actual_snapshot"]["entities"]["Player"]["translation"][0]
        .as_f64()
        .unwrap();
    assert_ne!(expected_x, actual_x);
    // Window: tick 1 verified before, divergence at 1, after not reached.
    let window = report["window"].as_array().unwrap();
    let statuses: Vec<(u64, &str)> = window
        .iter()
        .map(|w| (w["tick"].as_u64().unwrap(), w["status"].as_str().unwrap()))
        .collect();
    assert_eq!(
        statuses,
        vec![
            (0, "verified"),
            (1, "divergent"),
            (2, "not_reached"),
            (3, "not_reached")
        ]
    );
    // Render plan labels the divergence tick.
    let plan = out["render_window"]["ticks"].as_array().unwrap();
    assert!(
        plan.iter()
            .any(|t| t["tick"] == json!(1) && t["relation"] == json!("divergence")),
        "render plan includes the divergent tick: {plan:?}"
    );
}

#[test]
fn cli_inspect_and_render_window_declare_not_run_capture() {
    let tmp = TempDir::new("inspect");
    let replay = record_reference_replay();
    let replay_path = tmp.path().join("replay.json");
    write_json(&replay_path, &serde_json::to_value(&replay).unwrap());
    let path = replay_path.to_str().unwrap();

    let (code, out, _) = run_cli(vec!["inspect", "--replay", path, "--tick", "1"]);
    assert_eq!(code, 0, "inspect: {out}");
    assert_eq!(out["recorded_tick"]["tick"], json!(1));
    assert_eq!(out["recorded_tick"]["input"]["right"], json!(true));
    assert_eq!(out["playback"]["status"], json!("not_run"));

    let (code, out, _) = run_cli(vec!["render-window", "--replay", path, "--tick", "1"]);
    assert_eq!(code, 0, "render-window: {out}");
    assert_eq!(out["capture"]["status"], json!("NOT_RUN"));
    assert!(
        out["capture"]["reason"]
            .as_str()
            .unwrap()
            .contains("asset-built"),
        "NOT_RUN cause declared: {out}"
    );
    let plan = out["render_window"]["ticks"].as_array().unwrap();
    assert!(plan.iter().any(|t| t["relation"] == json!("divergence")));
}

#[test]
fn cli_verify_malformed_replay_fails_typed() {
    let tmp = TempDir::new("malformed");
    let replay_path = tmp.path().join("replay.json");
    std::fs::write(&replay_path, "{not json").unwrap();
    let (code, _out, stderr) = run_cli(vec!["verify", "--replay", replay_path.to_str().unwrap()]);
    assert_eq!(code, 2, "malformed input is a usage/format error: {stderr}");
    assert!(stderr.contains("invalid_format"), "typed code: {stderr}");
}

#[test]
fn correction_for_document_drift_is_proposed_never_applied_without_permission() {
    let tmp = TempDir::new("correction-drift");
    let replay = record_reference_replay();
    let report = drifted_report(&replay);
    assert_eq!(report.tick, 0, "drift diverges at the first tick");
    match &report.first_difference {
        FirstDifference::EntityAxis {
            name,
            axis,
            expected,
            actual,
        } => {
            assert_eq!(name, "Player");
            assert_eq!(*axis, 0);
            assert_eq!(*expected, 10.0, "recorded carry-only x after tick 0");
            assert_eq!(
                *actual, 500.0,
                "drifted spawn sits outside the platform support span: no carry"
            );
        }
        other => panic!("expected EntityAxis(Player, x), got {other:?}"),
    }

    // Document carries the drifted spawn; building the proposal
    // must not mutate it.
    let doc = player_doc(500.0);
    let doc_bytes_before = serde_json::to_vec(&doc).unwrap();
    let change_set = correction_for(&doc, &report, 1_700_000_000_000)
        .expect("correction builds")
        .expect("axis drift against a Transform2D entity proposes");
    assert_eq!(
        serde_json::to_vec(&doc).unwrap(),
        doc_bytes_before,
        "correction_for borrows the document immutably"
    );
    assert_eq!(
        change_set.origin,
        editor_model::transaction::ChangeOrigin::Agent
    );
    assert_eq!(
        change_set.actor,
        editor_model::Principal::Agent("playtest-copilot".to_string())
    );
    assert!(change_set.base_revision.is_some(), "CAS-guarded proposal");
    let ops = change_set.typed_ops().expect("ops are typed Commands");
    assert_eq!(ops.len(), 1);
    assert!(
        serde_json::to_string(&ops[0])
            .unwrap()
            .contains("translation.x"),
        "op aligns translation.x: {:?}",
        ops[0]
    );

    // Store-backed lane: preview and reject write nothing; only
    // the explicit apply changes the stored scene.
    let project = tmp.path().join("project");
    let service = SceneService::open_project(&project).expect("project opens");
    service
        .create("scene.json", "scene-playtest", None)
        .expect("scene creates");
    service.save("scene.json", &doc, None).expect("scene saves");
    let stored_before = find_file_bytes(&project, "scene.json");

    let preview = service
        .preview_change_set_at("scene.json", &change_set, &ProcessorApply)
        .expect("preview stages on a clone");
    assert!(
        !preview.diff.is_empty(),
        "preview shows the proposed change"
    );
    assert_eq!(
        find_file_bytes(&project, "scene.json"),
        stored_before,
        "preview is discardable: stored bytes untouched"
    );

    let (_info, rejected_id) = service
        .reject_change_set_at("scene.json", &change_set)
        .expect("reject discards the proposal");
    assert_eq!(rejected_id, change_set.id);
    assert_eq!(
        find_file_bytes(&project, "scene.json"),
        stored_before,
        "reject writes nothing"
    );

    // In-process book: propose/inspect/reject lifecycle agrees.
    let book = ChangeSetService::new();
    let summary = book
        .propose(&doc, None, &change_set)
        .expect("proposal validates against the document");
    assert_eq!(summary.id, change_set.id);
    assert!(book.inspect(&change_set.id).is_some());
    assert!(book.reject(&change_set.id));
    assert!(book.inspect(&change_set.id).is_none());
    assert_eq!(
        player_translation_x(&doc),
        500.0,
        "still unapplied in memory"
    );

    // The authorized apply — explicit permission, explicit call.
    let (_info, applied) = service
        .apply_change_set_at("scene.json", &change_set, &ProcessorApply)
        .expect("authorized apply succeeds atomically");
    assert_eq!(applied.change_id, change_set.id);
    let (_info, stored_doc) = service.open("scene.json").expect("stored scene reopens");
    assert_eq!(
        player_translation_x(&stored_doc),
        10.0,
        "applied proposal aligns translation.x with the recording"
    );
    assert_eq!(
        player_translation_x(&doc),
        500.0,
        "the caller's in-memory document was never mutated behind its back"
    );
}

#[test]
fn cli_propose_correction_on_seeded_tamper_refuses_typed_and_stages_nothing() {
    // TASK-268 supersedes the TASK-254 expectation here: a
    // divergence after a verified prefix (seeded input tamper at
    // tick 1) is a symptom, not proof of authoring drift. The
    // CLI diagnoses it causally and refuses the correction
    // typed instead of staging an alignment to the symptom.
    // (The staged-positive path is covered at service level by
    // correction_for_document_drift_... and the diagnosis tests
    // below, where tick-0 drift evidence supports a proposal.)
    let tmp = TempDir::new("propose-cli");
    let mut replay = record_reference_replay();
    replay.ticks[1].input = TickInput::LEFT; // seeded divergence at tick 1
    let replay_path = tmp.path().join("replay.json");
    write_json(&replay_path, &serde_json::to_value(&replay).unwrap());
    let doc = player_doc(0.0);
    let document_path = tmp.path().join("scene.json");
    write_json(&document_path, &serde_json::to_value(&doc).unwrap());
    let doc_bytes_before = std::fs::read(&document_path).unwrap();

    let (code, out, stderr) = run_cli(vec![
        "propose-correction",
        "--replay",
        replay_path.to_str().unwrap(),
        "--document",
        document_path.to_str().unwrap(),
    ]);
    assert_eq!(
        code, 1,
        "diverged without a supported correction: {out} {stderr}"
    );
    assert_eq!(
        out["applied"],
        json!(false),
        "never applied by the playtest lane"
    );
    assert_eq!(out["first_divergent_tick"], json!(1));
    assert_eq!(out["correction"]["status"], json!("refused"), "{out}");
    assert_eq!(
        out["correction"]["code"],
        json!("insufficient_evidence"),
        "typed refusal: {out}"
    );
    let diagnosis = &out["diagnosis"];
    assert_eq!(diagnosis["observation"]["tick"], json!(1), "{diagnosis}");
    assert_eq!(
        diagnosis["observation"]["entity_id"],
        json!("ent-player"),
        "observation resolved by StableId: {diagnosis}"
    );
    assert_eq!(diagnosis["observation"]["axis"], json!(0), "{diagnosis}");
    let hypotheses = diagnosis["hypotheses"].as_array().expect("hypotheses");
    let find = |kind: &str| {
        hypotheses
            .iter()
            .find(|h| h["kind"] == json!(kind))
            .unwrap_or_else(|| panic!("hypothesis {kind} present: {hypotheses:?}"))
    };
    assert_eq!(
        find("recorded_input_difference")["support"],
        json!("compatible")
    );
    assert_eq!(
        find("document_translation_drift")["support"],
        json!("compatible")
    );
    assert!(
        hypotheses
            .iter()
            .all(|h| h["support"] != json!("supported")),
        "no cause asserted from a symptom: {hypotheses:?}"
    );
    assert_eq!(
        std::fs::read(&document_path).unwrap(),
        doc_bytes_before,
        "CLI propose-correction only reads the document file"
    );
}

#[test]
fn cli_propose_correction_on_intact_replay_proposes_nothing() {
    let tmp = TempDir::new("propose-clean");
    let replay = record_reference_replay();
    let replay_path = tmp.path().join("replay.json");
    write_json(&replay_path, &serde_json::to_value(&replay).unwrap());
    let document_path = tmp.path().join("scene.json");
    write_json(
        &document_path,
        &serde_json::to_value(player_doc(0.0)).unwrap(),
    );

    let (code, out, stderr) = run_cli(vec![
        "propose-correction",
        "--replay",
        replay_path.to_str().unwrap(),
        "--document",
        document_path.to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "clean replay: {out} {stderr}");
    assert_eq!(out["outcome"], json!("verified"));
    assert_eq!(out["correction"], Value::Null);
    assert_eq!(out["applied"], json!(false));
}

#[test]
fn propose_correction_core_outcomes_hint_laziness_and_label_parity() {
    // TASK-280: the single typed core behind the MCP/SDK
    // `playtest.propose_correction` wrappers.
    use editor_application::playtest::{
        EntityIdHint, ProposeCorrectionError, ProposeCorrectionOutcome, propose_correction,
    };
    let now_ms = 1_700_000_000_000;
    let doc = player_doc(0.0);

    // Verified replay: the hint is never looked at — even a
    // malformed (non-string) one cannot fail the call, matching
    // both servers' pre-extraction behaviour.
    let intact = record_reference_replay();
    let verified = propose_correction(
        &intact.to_json(),
        &doc,
        2,
        EntityIdHint::InvalidType,
        now_ms,
    )
    .expect("verified replay ignores the hint entirely");
    match &verified {
        ProposeCorrectionOutcome::Verified {
            ticks_verified,
            final_digest,
        } => {
            assert_eq!(*ticks_verified, intact.ticks.len() as u64);
            assert_eq!(*final_digest, intact.ticks.last().unwrap().digest);
        }
        other => panic!("expected Verified, got {other:?}"),
    }
    let mut tool = verified.to_value("tool");
    let mut method = verified.to_value("method");
    assert_eq!(tool["tool"], json!("playtest.propose_correction"));
    assert_eq!(method["method"], json!("playtest.propose_correction"));
    tool.as_object_mut().unwrap().remove("tool");
    method.as_object_mut().unwrap().remove("method");
    assert_eq!(tool, method, "only the transport label key differs");

    // Diverged after a verified prefix: typed refusal, no staging.
    let mut tampered = record_reference_replay();
    tampered.ticks[1].input = TickInput::LEFT;
    let tampered_text = tampered.to_json();
    let refused = propose_correction(&tampered_text, &doc, 2, EntityIdHint::Absent, now_ms)
        .expect("diverged replay diagnoses");
    match &refused {
        ProposeCorrectionOutcome::Diverged(diverged) => {
            assert_eq!(diverged.first_divergent_tick, 1);
            assert!(!diverged.is_proposed());
            assert!(diverged.summary.is_none());
            assert_eq!(
                diverged.refusal().unwrap().kind,
                CorrectionRefusalKind::InsufficientEvidence
            );
        }
        other => panic!("expected Diverged, got {other:?}"),
    }

    // ...but on a diverged replay the malformed hint surfaces typed.
    let err = propose_correction(&tampered_text, &doc, 2, EntityIdHint::InvalidType, now_ms)
        .expect_err("diverged replay surfaces a malformed hint");
    assert_eq!(err, ProposeCorrectionError::InvalidEntityIdArgument);
    assert_eq!(
        ProposeCorrectionError::INVALID_ENTITY_ID_MESSAGE,
        "argument `entity_id` must be a StableId string"
    );

    // Tick-0 divergence the document explains bit-exactly: proposed
    // and staged (summary rides along), never applied.
    let mut drift = record_reference_replay();
    drift.ticks[0].input = TickInput::RIGHT;
    let drift_text = drift.to_json();
    let probe = propose_correction(&drift_text, &doc, 2, EntityIdHint::Absent, now_ms)
        .expect("tick-0 tamper diverges");
    let ProposeCorrectionOutcome::Diverged(probe) = probe else {
        panic!("expected Diverged probe");
    };
    assert_eq!(probe.first_divergent_tick, 0, "{probe:?}");
    let actual = probe
        .diagnosis
        .observation
        .actual
        .as_f64()
        .expect("axis actual is numeric");
    let drift_doc = player_doc(actual);
    let proposed = propose_correction(
        &drift_text,
        &drift_doc,
        2,
        EntityIdHint::StableId(StableId::new("ent-player")),
        now_ms,
    )
    .expect("supported drift proposes");
    let mut tool = proposed.to_value("tool");
    let mut method = proposed.to_value("method");
    tool.as_object_mut().unwrap().remove("tool");
    method.as_object_mut().unwrap().remove("method");
    assert_eq!(tool, method, "only the transport label key differs");
    assert_eq!(tool["outcome"], json!("diverged"), "{tool}");
    assert_eq!(tool["applied"], json!(false), "{tool}");
    assert_eq!(tool["correction"]["staged"], json!(true), "{tool}");
    assert!(tool["correction"]["summary"].is_object(), "{tool}");
    assert_eq!(
        tool["diagnosis"]["correction"]["status"],
        json!("proposed"),
        "{tool}"
    );
}

#[test]
fn propose_correction_with_service_shares_one_session_book() {
    // TASK-288: long-lived surfaces stage into their one session
    // service; repeated identical calls re-stage (never duplicate)
    // and the proposal stays inspectable in that session's book.
    use editor_application::playtest::{
        EntityIdHint, ProposeCorrectionOutcome, propose_correction_with_service,
    };
    let now_ms = 1_700_000_000_000;
    let mut drift = record_reference_replay();
    drift.ticks[0].input = TickInput::RIGHT;
    let drift_text = drift.to_json();
    let probe = propose_correction_with_service(
        &drift_text,
        &player_doc(0.0),
        2,
        EntityIdHint::Absent,
        now_ms,
        &editor_application::ChangeSetService::new(),
    )
    .expect("tick-0 tamper diverges");
    let ProposeCorrectionOutcome::Diverged(probe) = probe else {
        panic!("expected Diverged probe");
    };
    let actual = probe
        .diagnosis
        .observation
        .actual
        .as_f64()
        .expect("axis actual is numeric");
    let drift_doc = player_doc(actual);

    let service = editor_application::ChangeSetService::new();
    for _ in 0..2 {
        let outcome = propose_correction_with_service(
            &drift_text,
            &drift_doc,
            2,
            EntityIdHint::StableId(StableId::new("ent-player")),
            now_ms,
            &service,
        )
        .expect("repeated staging succeeds against the session book");
        let ProposeCorrectionOutcome::Diverged(diverged) = outcome else {
            panic!("expected Diverged, got {outcome:?}");
        };
        assert!(diverged.is_proposed());
        let change_id = diverged.proposed_change_set().unwrap().id.clone();
        let staged = service
            .inspect(&change_id)
            .expect("staged correction lives in the session book");
        assert_eq!(staged.id, change_id);
    }
    assert_eq!(service.list().len(), 1, "one staging per correction id");
}

#[test]
fn service_verify_seeded_tamper_matches_cli_localization() {
    // Same core, no CLI: the service path localizes identically.
    let mut replay = record_reference_replay();
    replay.ticks[1].input = TickInput::LEFT;
    let text = replay.to_json();
    let outcome = verify_replay(&replay, 2).expect("service verify runs");
    match outcome {
        InspectionOutcome::Diverged(report) => {
            assert_eq!(report.tick, 1);
            assert!(matches!(
                report.first_difference,
                FirstDifference::EntityAxis { .. }
            ));
        }
        other => panic!("expected Diverged, got {other:?}"),
    }
    // And the JSON-text entry point agrees (what SDK/MCP call).
    let envelope =
        editor_application::playtest::verify_replay_text(&text, 2).expect("text verify runs");
    assert_eq!(envelope["outcome"], json!("diverged"));
    assert_eq!(envelope["first_divergent_tick"], json!(1));
}

// ─── TASK-267: replays of real (non-Lab) user projects ─────────────────────

fn composition_lab_doc() -> SceneDocument {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/composition-lab/scenes/composition-lab.scene.json");
    let text = std::fs::read_to_string(&path).expect("committed Composition Lab scene readable");
    serde_json::from_str(&text).expect("committed scene parses as a SceneDocument")
}

/// The versioned WIN script (`scripts/win.txt`, same tokens as
/// `play-scene`): L,L,L,R,R,R,RJ,R×12.
fn lab_win_script() -> Vec<TickInput> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/composition-lab/scripts/win.txt");
    let text = std::fs::read_to_string(&path).expect("win script readable");
    text.split_whitespace()
        .map(|tok| match tok {
            "L" => TickInput::LEFT,
            "R" => TickInput::RIGHT,
            "RJ" => TickInput {
                left: false,
                right: true,
                jump: true,
            },
            other => panic!("unexpected win script token {other}"),
        })
        .collect()
}

/// A recording of the WIN script over the Composition Lab — a
/// real SDK-built user project, not the reference Lab.
fn record_lab_project_replay(doc: &SceneDocument) -> Replay {
    editor_application::playtest::record_document_replay(
        doc,
        &lab_win_script(),
        &BevyDocumentPlayback,
    )
    .expect("document recording finishes")
}

#[test]
fn document_replay_verifies_over_its_own_project_by_service_and_cli() {
    use editor_application::playtest::{document_world_fingerprint, verify_replay_document_text};
    let tmp = TempDir::new("doc-verify-ok");
    let doc = composition_lab_doc();
    let replay = record_lab_project_replay(&doc);

    // The fingerprint is derived from this project — not the Lab's.
    assert_eq!(lab_win_script().len(), 19, "WIN script tick count");
    assert_eq!(replay.ticks.len(), 19);
    assert_ne!(
        replay.header.world_fingerprint, REFERENCE_LAB_FINGERPRINT,
        "a user project must not fingerprint as the reference Lab"
    );
    assert!(replay.header.world_fingerprint.starts_with("doc-world-v1:"));
    assert_eq!(
        replay.header.world_fingerprint,
        document_world_fingerprint(&doc)
    );

    // Service (what SDK/MCP call): same envelope contract as the Lab.
    let envelope = verify_replay_document_text(&replay.to_json(), &doc, 2, &BevyDocumentPlayback)
        .expect("document text verify runs");
    assert_eq!(envelope["ok"], json!(true));
    assert_eq!(envelope["outcome"], json!("verified"), "{envelope}");
    assert_eq!(envelope["world"]["kind"], json!("document"));
    assert_eq!(
        envelope["world"]["fingerprint"],
        json!(replay.header.world_fingerprint)
    );
    assert_eq!(envelope["world"]["scene_id"], json!("composition-lab"));
    assert_eq!(envelope["ticks_verified"], json!(19));
    assert_eq!(
        envelope["final_digest"],
        json!(replay.ticks.last().unwrap().digest)
    );
    assert_eq!(envelope["digest_algo"], json!("sha256-canon-v1"));

    // CLI over the committed scene file: exit 0, identical verdict.
    let replay_path = tmp.path().join("replay.json");
    write_json(&replay_path, &serde_json::to_value(&replay).unwrap());
    let scene_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/composition-lab/scenes/composition-lab.scene.json");
    let (code, out, stderr) = run_cli(vec![
        "verify",
        "--replay",
        replay_path.to_str().unwrap(),
        "--document",
        scene_path.to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "document replay verifies: {out} {stderr}");
    assert_eq!(out["outcome"], json!("verified"));
    assert_eq!(out["ticks_verified"], json!(19));
    assert_eq!(
        out["final_digest"],
        json!(replay.ticks.last().unwrap().digest)
    );
}

#[test]
fn document_replay_foreign_worlds_fail_typed_world_mismatch_never_pass() {
    use editor_application::playtest::verify_replay_document;
    let tmp = TempDir::new("doc-foreign");
    let doc = composition_lab_doc();
    let replay = record_lab_project_replay(&doc);
    let replay_path = tmp.path().join("replay.json");
    write_json(&replay_path, &serde_json::to_value(&replay).unwrap());
    let replay_arg = replay_path.to_str().unwrap();

    // Without --document the default world is the reference Lab:
    // this project's replay is foreign there — typed, never PASS.
    let (code, out, stderr) = run_cli(vec!["verify", "--replay", replay_arg]);
    assert_eq!(code, 2, "foreign replay is a typed error: {out} {stderr}");
    assert!(stderr.contains("world_mismatch"), "typed code: {stderr}");
    assert_ne!(out["outcome"], json!("verified"));

    // A *different* user document (Goal moved 1px) derives a
    // different fingerprint: same typed refusal, service and CLI.
    let mut altered = doc.clone();
    for entity in &mut altered.entities {
        if entity.name == "Goal" {
            for component in &mut entity.components {
                if component.type_id == "editor.Transform2D" {
                    component.values["translation"]["x"] = json!(281.0);
                }
            }
        }
    }
    let err = verify_replay_document(&replay, &altered, 2, &BevyDocumentPlayback)
        .expect_err("foreign document must not verify");
    assert_eq!(err.code.as_str(), "world_mismatch", "{err}");
    assert!(
        err.message.contains(&replay.header.world_fingerprint),
        "message names the recorded fingerprint: {err}"
    );

    let altered_path = tmp.path().join("altered.json");
    write_json(&altered_path, &serde_json::to_value(&altered).unwrap());
    let (code, _out, stderr) = run_cli(vec![
        "verify",
        "--replay",
        replay_arg,
        "--document",
        altered_path.to_str().unwrap(),
    ]);
    assert_eq!(code, 2, "altered document refuses: {stderr}");
    assert!(stderr.contains("world_mismatch"), "typed code: {stderr}");

    // Inspect with the wrong document refuses too — no envelope
    // claiming the recording was checked against that world.
    let (code, _out, stderr) = run_cli(vec![
        "inspect",
        "--replay",
        replay_arg,
        "--document",
        altered_path.to_str().unwrap(),
    ]);
    assert_eq!(code, 2, "foreign inspect refuses: {stderr}");
    assert!(stderr.contains("world_mismatch"), "typed code: {stderr}");
}

#[test]
fn document_replay_tamper_locates_and_inspect_runs_playback() {
    let tmp = TempDir::new("doc-tamper");
    let doc = composition_lab_doc();
    let mut replay = record_lab_project_replay(&doc);
    // Tick 3 was recorded RIGHT; flipping it must localize there,
    // exactly as the reference-Lab seeded tamper does today.
    assert_eq!(replay.ticks[3].input, TickInput::RIGHT);
    replay.ticks[3].input = TickInput::LEFT;

    let intact_path = tmp.path().join("intact.json");
    let intact_doc_replay = record_lab_project_replay(&doc);
    write_json(
        &intact_path,
        &serde_json::to_value(&intact_doc_replay).unwrap(),
    );
    let scene_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/composition-lab/scenes/composition-lab.scene.json");
    let scene_arg = scene_path.to_str().unwrap();

    // Inspect the intact recording with its document: recorded
    // side plus a real playback outcome, same contract fields.
    let (code, out, stderr) = run_cli(vec![
        "inspect",
        "--replay",
        intact_path.to_str().unwrap(),
        "--document",
        scene_arg,
        "--tick",
        "3",
    ]);
    assert_eq!(code, 0, "document inspect: {out} {stderr}");
    assert_eq!(out["recorded_tick"]["tick"], json!(3));
    assert_eq!(out["world"]["kind"], json!("document"));
    assert_eq!(
        out["world"]["fingerprint"],
        json!(intact_doc_replay.header.world_fingerprint)
    );
    assert_eq!(out["playback"]["status"], json!("verified"), "{out}");
    assert_eq!(out["playback"]["ticks_verified"], json!(19));

    // Tampered: verify against the document locates tick 3.
    let tampered_path = tmp.path().join("tampered.json");
    write_json(&tampered_path, &serde_json::to_value(&replay).unwrap());
    let (code, out, stderr) = run_cli(vec![
        "verify",
        "--replay",
        tampered_path.to_str().unwrap(),
        "--document",
        scene_arg,
    ]);
    assert_eq!(code, 1, "divergence is exit 1: {out} {stderr}");
    assert_eq!(out["outcome"], json!("diverged"));
    assert_eq!(out["first_divergent_tick"], json!(3), "localized: {out}");
    assert_eq!(out["report"]["ticks_verified_before"], json!(3));
}

// ─── TASK-268: causal diagnosis (observation → hypotheses → correction) ───

fn hypothesis<'a>(
    diagnosis: &'a editor_application::playtest::CausalDiagnosis,
    kind: HypothesisKind,
) -> &'a editor_application::playtest::CausalHypothesis {
    diagnosis
        .hypotheses
        .iter()
        .find(|h| h.kind == kind)
        .unwrap_or_else(|| panic!("hypothesis {kind:?} present: {:?}", diagnosis.hypotheses))
}

#[test]
fn diagnosis_seeded_tamper_names_observation_and_compatible_hypotheses_without_asserting_cause() {
    let mut replay = record_reference_replay();
    replay.ticks[1].input = TickInput::LEFT; // seeded divergence at tick 1
    let report = match verify_replay(&replay, 2).expect("service verify runs") {
        InspectionOutcome::Diverged(report) => report,
        other => panic!("expected Diverged, got {other:?}"),
    };
    let (expected, actual) = match &report.first_difference {
        FirstDifference::EntityAxis {
            expected, actual, ..
        } => (*expected, *actual),
        other => panic!("expected EntityAxis, got {other:?}"),
    };

    let doc = player_doc(0.0);
    let doc_bytes_before = serde_json::to_vec(&doc).unwrap();
    let diagnosis =
        diagnose_divergence(&doc, &report, 1_700_000_000_000).expect("diagnosis builds");
    assert_eq!(
        serde_json::to_vec(&doc).unwrap(),
        doc_bytes_before,
        "diagnosis borrows the document immutably"
    );

    // Layer 1: observation, entity by StableId, axis, tick, values.
    let obs = &diagnosis.observation;
    assert_eq!(obs.tick, 1);
    assert_eq!(obs.ticks_verified_before, 1);
    assert_eq!(obs.difference_kind, "entity_axis");
    assert_eq!(obs.entity_name.as_deref(), Some("Player"));
    assert_eq!(obs.entity_id, Some(StableId::new("ent-player")));
    assert_eq!(obs.axis, Some(0));
    assert_eq!(obs.expected, json!(expected));
    assert_eq!(obs.actual, json!(actual));

    // Layer 2: compatible hypotheses, none asserted as proven cause.
    assert!(
        diagnosis
            .hypotheses
            .iter()
            .all(|h| h.support != HypothesisSupport::Supported),
        "no unproven cause asserted: {:?}",
        diagnosis.hypotheses
    );
    assert_eq!(
        hypothesis(&diagnosis, HypothesisKind::RecordedInputDifference).support,
        HypothesisSupport::Compatible
    );
    assert_eq!(
        hypothesis(&diagnosis, HypothesisKind::DocumentTranslationDrift).support,
        HypothesisSupport::Compatible
    );
    let input_at = diagnosis
        .hypotheses
        .iter()
        .position(|h| h.kind == HypothesisKind::RecordedInputDifference)
        .unwrap();
    let drift_at = diagnosis
        .hypotheses
        .iter()
        .position(|h| h.kind == HypothesisKind::DocumentTranslationDrift)
        .unwrap();
    assert!(
        input_at < drift_at,
        "after a verified prefix, input/motion hypotheses rank before document drift: {:?}",
        diagnosis.hypotheses
    );

    // Layer 3: refused typed — a symptom is not an authoring edit.
    match &diagnosis.correction {
        CorrectionOutcome::Refused(refusal) => {
            assert_eq!(refusal.kind, CorrectionRefusalKind::InsufficientEvidence);
            assert_eq!(refusal.code(), "insufficient_evidence");
        }
        other => panic!("expected typed refusal, got {other:?}"),
    }
    assert!(
        correction_for(&doc, &report, 1_700_000_000_000)
            .expect("wrapper runs")
            .is_none(),
        "TASK-254 wrapper agrees: no proposal without support"
    );

    // Surface shape: the same three layers as JSON.
    let value = diagnosis.to_value();
    assert_eq!(value["observation"]["entity_id"], json!("ent-player"));
    assert_eq!(value["correction"]["status"], json!("refused"));
    assert_eq!(value["correction"]["code"], json!("insufficient_evidence"));
}

#[test]
fn diagnosis_tick_zero_document_drift_proposes_for_resolved_stable_id() {
    let replay = record_reference_replay();
    let report = drifted_report(&replay); // tick 0, Player x: expected 10, actual 500
    let doc = player_doc(500.0);

    let diagnosis =
        diagnose_divergence(&doc, &report, 1_700_000_000_000).expect("diagnosis builds");
    assert_eq!(diagnosis.observation.tick, 0);
    assert_eq!(
        diagnosis.observation.entity_id,
        Some(StableId::new("ent-player"))
    );
    assert_eq!(
        diagnosis.hypotheses[0].kind,
        HypothesisKind::DocumentTranslationDrift
    );
    assert_eq!(
        diagnosis.hypotheses[0].support,
        HypothesisSupport::Supported,
        "authored 500 explains playback 500 at tick 0: {:?}",
        diagnosis.hypotheses[0].evidence
    );

    let change_set = diagnosis
        .proposed_change_set()
        .expect("supported drift proposes")
        .clone();
    let ops = change_set.typed_ops().expect("ops are typed Commands");
    assert_eq!(ops.len(), 1);
    let op_text = serde_json::to_string(&ops[0]).unwrap();
    assert!(
        op_text.contains("\"ent-player\"") && op_text.contains("translation.x"),
        "proposal targets the StableId and the axis: {op_text}"
    );
    // TASK-254 wrapper still yields the proposal for this shape.
    let wrapped = correction_for(&doc, &report, 1_700_000_000_000)
        .expect("wrapper runs")
        .expect("wrapper proposes on supported drift");
    assert_eq!(wrapped.id, change_set.id);
}

#[test]
fn diagnosis_duplicate_names_resolve_by_authored_value_or_refuse_ambiguous() {
    // Two entities named "Player": the runtime snapshot collapses
    // them by name, so identity must come from the StableId —
    // explicit, or the single authored value matching playback.
    let replay = record_reference_replay();
    let report = drifted_report(&replay); // tick 0, Player x actual 500
    let player = |id: &str, x: f64| Entity {
        id: StableId::new(id),
        local_id: LocalId::new(id),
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
    };
    let dup_doc = |xa: f64, xb: f64| {
        let mut doc = SceneDocument::default();
        doc.scene_id = "scene-playtest".to_string();
        doc.entities = vec![player("ent-a", xa), player("ent-b", xb)];
        doc
    };
    let proposed_target = |diagnosis: &editor_application::playtest::CausalDiagnosis| {
        let cs = diagnosis.proposed_change_set().expect("proposed");
        let ops = cs.typed_ops().expect("typed ops");
        serde_json::to_string(&ops[0]).unwrap()
    };

    // ent-a authored the observed playback value (500): resolves
    // by value and the proposal aims at ent-a, never ent-b.
    let doc = dup_doc(500.0, 700.0);
    let diagnosis =
        diagnose_divergence(&doc, &report, 1_700_000_000_000).expect("diagnosis builds");
    assert_eq!(
        diagnosis.observation.entity_id,
        Some(StableId::new("ent-a")),
        "duplicate resolved by authored-value match"
    );
    let op_text = proposed_target(&diagnosis);
    assert!(op_text.contains("\"ent-a\""), "targets ent-a: {op_text}");
    assert!(
        !op_text.contains("ent-b"),
        "never aims at the other duplicate: {op_text}"
    );

    // Neither authored value matches playback: identity is
    // ambiguous and the refusal names every candidate StableId.
    let doc = dup_doc(111.0, 222.0);
    let diagnosis =
        diagnose_divergence(&doc, &report, 1_700_000_000_000).expect("diagnosis builds");
    assert_eq!(diagnosis.observation.entity_id, None);
    match &diagnosis.correction {
        CorrectionOutcome::Refused(refusal) => {
            assert_eq!(refusal.kind, CorrectionRefusalKind::AmbiguousEntityName);
            assert_eq!(refusal.code(), "ambiguous_entity_name");
            assert_eq!(
                refusal.candidate_ids,
                vec![StableId::new("ent-a"), StableId::new("ent-b")],
                "refusal names the candidates: {}",
                refusal.reason
            );
        }
        other => panic!("expected ambiguous refusal, got {other:?}"),
    }

    // Explicit StableId targeting: ent-b resolves as the observed
    // entity, but its authored 700 does not support drift.
    let doc = dup_doc(500.0, 700.0);
    let diagnosis =
        diagnose_divergence_for_entity(&doc, &report, &StableId::new("ent-b"), 1_700_000_000_000)
            .expect("diagnosis builds");
    assert_eq!(
        diagnosis.observation.entity_id,
        Some(StableId::new("ent-b"))
    );
    match &diagnosis.correction {
        CorrectionOutcome::Refused(refusal) => {
            assert_eq!(refusal.kind, CorrectionRefusalKind::InsufficientEvidence);
        }
        other => panic!("expected insufficient-evidence refusal, got {other:?}"),
    }

    // Explicit id on the supporting duplicate proposes for it.
    let diagnosis =
        diagnose_divergence_for_entity(&doc, &report, &StableId::new("ent-a"), 1_700_000_000_000)
            .expect("diagnosis builds");
    assert!(proposed_target(&diagnosis).contains("\"ent-a\""));

    // Unknown id and wrong-entity id refuse typed, never guess.
    let diagnosis = diagnose_divergence_for_entity(
        &doc,
        &report,
        &StableId::new("ent-ghost"),
        1_700_000_000_000,
    )
    .expect("diagnosis builds");
    match &diagnosis.correction {
        CorrectionOutcome::Refused(refusal) => {
            assert_eq!(refusal.kind, CorrectionRefusalKind::StableIdNotFound);
        }
        other => panic!("expected stable-id-not-found refusal, got {other:?}"),
    }
    let mut doc = dup_doc(500.0, 700.0);
    doc.entities.push(Entity {
        id: StableId::new("ent-crate"),
        local_id: LocalId::new("ent-crate"),
        name: "Crate".to_string(),
        parent: None,
        components: vec![ComponentInstance {
            type_id: editor_model::schema::ComponentTypeId::new("editor.Transform2D"),
            values: json!({ "translation": { "x": 1.0, "y": 2.0 } }),
        }],
        extension_data: Default::default(),
    });
    let diagnosis = diagnose_divergence_for_entity(
        &doc,
        &report,
        &StableId::new("ent-crate"),
        1_700_000_000_000,
    )
    .expect("diagnosis builds");
    match &diagnosis.correction {
        CorrectionOutcome::Refused(refusal) => {
            assert_eq!(refusal.kind, CorrectionRefusalKind::StableIdNameMismatch);
            assert!(
                refusal.reason.contains("ent-crate") && refusal.reason.contains("Crate"),
                "mismatch named: {}",
                refusal.reason
            );
        }
        other => panic!("expected stable-id-mismatch refusal, got {other:?}"),
    }
}

#[test]
fn diagnosis_missing_entity_refuses_typed_without_translation_correction() {
    let replay = record_reference_replay();
    let mut app = build_reference_lab_app();
    let target = {
        let world = app.world();
        let mut found = None;
        for entity in world.iter_entities() {
            let entity = entity.id();
            if world.get::<Name>(entity).map(|n| n.as_str()) == Some("Player") {
                found = Some(entity);
                break;
            }
        }
        found.expect("reference world spawns a Player")
    };
    app.world_mut().despawn(target);
    let report = match inspect_replay(&mut app, &replay, REFERENCE_LAB_FINGERPRINT) {
        Ok(InspectionOutcome::Diverged(report)) => report,
        other => panic!("expected missing-entity divergence, got {other:?}"),
    };
    assert!(matches!(
        report.first_difference,
        FirstDifference::EntityMissingInPlayback { .. }
    ));

    let doc = player_doc(0.0);
    let diagnosis =
        diagnose_divergence(&doc, &report, 1_700_000_000_000).expect("diagnosis builds");
    assert_eq!(
        diagnosis.observation.difference_kind,
        "entity_missing_in_playback"
    );
    assert_eq!(
        diagnosis.observation.entity_id,
        Some(StableId::new("ent-player")),
        "presence observation still resolves by StableId"
    );
    assert_eq!(
        diagnosis.hypotheses[0].kind,
        HypothesisKind::WorldConstructionDifference
    );
    assert_eq!(
        diagnosis.hypotheses[0].support,
        HypothesisSupport::Compatible
    );
    match &diagnosis.correction {
        CorrectionOutcome::Refused(refusal) => {
            assert_eq!(
                refusal.kind,
                CorrectionRefusalKind::NotDocumentTranslationAxis
            );
        }
        other => panic!("expected typed refusal, got {other:?}"),
    }
}
