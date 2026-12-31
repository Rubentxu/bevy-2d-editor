//! TASK-194: integration test against the real `editor-sdk-server`
//! binary over stdio (newline-delimited JSON). Covers CLI-parity
//! args requests (same exit codes/envelopes as the short transport),
//! the programmable runtime session (launch/step/run/input/inspect/
//! cancel/export) over the shared `gameplay-runtime` stack, clean
//! shutdown, and structured errors. The child is always reaped
//! (kill on drop) so no orphan server survives the test; every read
//! has a timeout so a wedged server fails instead of hanging.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use editor_bevy::adapter_impls::playtest_app::BevyDocumentPlayback;
use serde_json::{Value, json};

#[path = "support/mod.rs"]
mod support;

use support::SdkClient;

/// Unique temp directory, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-sdk194-{tag}-{}-{nanos}",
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

fn player_x(snapshot: &Value) -> f64 {
    let entities = snapshot["entities"].as_array().expect("entities array");
    let player = entities
        .iter()
        .find(|e| e["name"] == json!("Player"))
        .expect("Player entity in snapshot");
    player["translation"][0].as_f64().expect("translation x")
}

#[test]
fn persistent_server_args_runtime_cancel_and_export() {
    let project = TempDir::new("proj");
    let dir = project.path().to_path_buf();
    let dir_str = dir.to_string_lossy().to_string();
    let mut client = SdkClient::spawn(&dir);

    // ping
    let pong = client.method_ok("ping", json!({}));
    assert_eq!(pong["pong"], json!(true));

    // CLI parity: create + author a player entity + read back.
    let (code, stdout, stderr) = client.args(vec![
        "create".into(),
        "--project-dir".into(),
        dir_str.clone(),
        "--path".into(),
        "scenes/main.scene.json".into(),
        "--scene-id".into(),
        "main".into(),
    ]);
    assert_eq!(code, 0, "create exit: {stderr}");
    let created: Value = serde_json::from_str(&stdout).expect("create envelope");
    assert_eq!(created["entity_count"], json!(0));

    let components = json!([
        {"type_id": "editor.Name", "values": {"name": "Player"}},
        {"type_id": "editor.Transform2D", "values": {
            "translation": {"x": 0.0, "y": 0.0},
            "rotation": 0.0,
            "scale": {"x": 1.0, "y": 1.0}
        }},
        {"type_id": "game.PlayerController", "values": {"speed": 200.0}}
    ])
    .to_string();
    let (code, _stdout, stderr) = client.args(vec![
        "entity-create".into(),
        "--project-dir".into(),
        dir_str.clone(),
        "--path".into(),
        "scenes/main.scene.json".into(),
        "--id".into(),
        "player".into(),
        "--name".into(),
        "Player".into(),
        "--components".into(),
        components,
    ]);
    assert_eq!(code, 0, "entity-create exit: {stderr}");

    // Error parity: missing scene -> exit 3 + not_found envelope.
    let (code, stdout, stderr) = client.args(vec![
        "get".into(),
        "--project-dir".into(),
        dir_str.clone(),
        "--path".into(),
        "scenes/missing.scene.json".into(),
    ]);
    assert_eq!(code, 3, "not_found exit code");
    assert!(stdout.is_empty(), "nothing on stdout on failure");
    let envelope: Value = serde_json::from_str(&stderr).expect("error envelope");
    assert_eq!(envelope["error"]["code"], json!("not_found"));

    // Runtime session: launch, step right 3 ticks (200 * 0.1 * 3 = 60).
    let launched = client.method_ok(
        "runtime.launch",
        json!({ "path": "scenes/main.scene.json" }),
    );
    let session_id = launched["session_id"].as_str().expect("session id").to_string();
    assert_eq!(launched["entity_count"], json!(1));

    let stepped = client.method_ok(
        "runtime.step",
        json!({ "session_id": session_id, "ticks": 3, "input": {"right": true} }),
    );
    let snapshot = &stepped["snapshot"];
    assert_eq!(snapshot["tick_count"], json!(3));
    let x = player_x(snapshot);
    assert!((x - 60.0).abs() < 0.5, "player x after 3 right ticks ≈ 60, got {x}");

    // input sets the held keys without ticking.
    let held = client.method_ok(
        "runtime.input",
        json!({ "session_id": session_id, "input": {"left": true} }),
    );
    assert_eq!(held["left"], json!(true));
    let inspected = client.method_ok(
        "runtime.inspect",
        json!({ "session_id": session_id }),
    );
    assert_eq!(inspected["tick_count"], json!(3), "input alone does not tick");

    // Cancellable long run: start it, cancel from the same wire, and
    // prove it stopped early while the session stays responsive.
    let run_id = client.send(json!({
        "method": "runtime.run",
        "params": {
            "session_id": session_id,
            "ticks": 10_000_000,
            "input": {"right": true}
        }
    }));
    std::thread::sleep(Duration::from_millis(200));
    let cancel_id = client.send(json!({
        "method": "runtime.cancel",
        "params": { "session_id": session_id }
    }));
    let run_response = client.read_response(run_id);
    assert_eq!(run_response["ok"], json!(true), "run ok: {run_response}");
    let result = &run_response["result"];
    assert_eq!(result["cancelled"], json!(true), "run cancelled: {result}");
    let executed = result["ticks_executed"].as_u64().expect("ticks_executed");
    assert!(
        executed < 10_000_000,
        "cancel stopped the run early, executed {executed}"
    );
    let after_cancel = result["snapshot"]["tick_count"].as_u64().expect("tick_count");
    assert_eq!(after_cancel, 3 + executed, "snapshot matches executed ticks");

    let cancel_response = client.read_response(cancel_id);
    assert_eq!(cancel_response["ok"], json!(true), "cancel ok: {cancel_response}");

    // Session still responsive after cancellation.
    let inspected = client.method_ok(
        "runtime.inspect",
        json!({ "session_id": session_id }),
    );
    assert_eq!(inspected["tick_count"], json!(3 + executed));

    // Unknown session -> structured not_found.
    let response = client.call(json!({
        "method": "runtime.inspect",
        "params": { "session_id": "runtime-9999" }
    }));
    assert_eq!(response["ok"], json!(false));
    assert_eq!(response["error"]["code"], json!("not_found"));

    // Export: generated Rust source written and hash-verified.
    let export_path = dir.join("export/scene.rs");
    let exported = client.method_ok(
        "runtime.export",
        json!({
            "path": "scenes/main.scene.json",
            "output_path": export_path.to_string_lossy()
        }),
    );
    assert_eq!(exported["entity_count"], json!(1));
    let metadata = std::fs::metadata(&export_path).expect("export file exists");
    assert_eq!(
        exported["size_bytes"].as_u64().expect("size_bytes"),
        metadata.len(),
        "reported size matches the artifact on disk"
    );
    let source = std::fs::read_to_string(&export_path).expect("export readable");
    assert!(source.contains("Player"), "exported source includes the entity");

    // Close the runtime session, then the server process cleanly.
    let closed = client.method_ok(
        "runtime.close",
        json!({ "session_id": session_id }),
    );
    assert_eq!(closed["closed"], json!(true));

    let response = client.call(json!({ "method": "session.close", "params": {} }));
    assert_eq!(response["ok"], json!(true));
    let status = client.try_wait()
        .expect("poll child");
    // The executor breaks after answering close; give it a moment.
    let status = match status {
        Some(s) => s,
        None => {
            std::thread::sleep(Duration::from_millis(500));
            client.try_wait()
                .expect("poll child after close")
                .expect("child exits after session.close")
        }
    };
    assert!(status.success(), "clean shutdown, got {status}");
}

/// TASK-197: causal evidence over the persistent runtime session.
/// A failed jump is provoked by launching without the jump system
/// (`jump_enabled:false`, shared stack untouched) and diagnosed
/// through the new surface: the applied input is an observed fact,
/// the missing impulse/airborne stages are inferred facts — the
/// diagnosis must never report them observed. The receipt binds
/// scene revision + executable artefact + runtime environment +
/// hashed inputs; receipts tampered on artefact or environment
/// are stale, never valid.
#[test]
fn persistent_server_runtime_causal_evidence() {
    let project = TempDir::new("causal197");
    let dir = project.path().to_path_buf();
    let dir_str = dir.to_string_lossy().to_string();
    let mut client = SdkClient::spawn(&dir);

    let pong = client.method_ok("ping", json!({}));
    assert_eq!(pong["protocol"], json!(1));

    let (code, _stdout, stderr) = client.args(vec![
        "create".into(),
        "--project-dir".into(),
        dir_str.clone(),
        "--path".into(),
        "scenes/main.scene.json".into(),
        "--scene-id".into(),
        "main".into(),
    ]);
    assert_eq!(code, 0, "create exit: {stderr}");
    let components = json!([
        {"type_id": "editor.Name", "values": {"name": "Player"}},
        {"type_id": "editor.Transform2D", "values": {
            "translation": {"x": 0.0, "y": 0.0},
            "rotation": 0.0,
            "scale": {"x": 1.0, "y": 1.0}
        }},
        {"type_id": "game.PlayerController", "values": {"speed": 200.0, "jump_force": 400.0}}
    ])
    .to_string();
    let (code, _stdout, stderr) = client.args(vec![
        "entity-create".into(),
        "--project-dir".into(),
        dir_str.clone(),
        "--path".into(),
        "scenes/main.scene.json".into(),
        "--id".into(),
        "player".into(),
        "--name".into(),
        "Player".into(),
        "--components".into(),
        components,
    ]);
    assert_eq!(code, 0, "entity-create exit: {stderr}");

    // Launch without the jump system: a jump input will be applied
    // (observed) but no impulse can follow.
    let launched = client.method_ok(
        "runtime.launch",
        json!({ "path": "scenes/main.scene.json", "jump_enabled": false }),
    );
    let session_id = launched["session_id"]
        .as_str()
        .expect("session id")
        .to_string();
    let snapshot = &launched["snapshot"];
    assert_eq!(snapshot["snapshot_provenance"], json!("observed"));
    assert_eq!(snapshot["protocol_version"], json!(1));
    let artefact_id = snapshot["artefact_id"]
        .as_str()
        .expect("artefact id")
        .to_string();
    assert!(
        artefact_id.len() == 64 || artefact_id.starts_with("unavailable:"),
        "artefact id is a real executable hash or a declared unavailable marker: {artefact_id}"
    );
    let scene_revision = snapshot["scene_revision"]
        .as_str()
        .expect("scene revision")
        .to_string();
    assert_eq!(scene_revision.len(), 64);

    client.method_ok(
        "runtime.step",
        json!({ "session_id": session_id, "ticks": 1, "input": {"jump": true} }),
    );

    // Bounded query for the failing tick only.
    let page = client.method_ok(
        "runtime.events",
        json!({ "session_id": session_id, "entity": "Player", "tick_from": 0, "tick_to": 0 }),
    );
    assert_eq!(
        page["total_matching"],
        json!(1),
        "only the input event: {page}"
    );
    assert_eq!(page["next_offset"], Value::Null);
    let event = &page["events"][0];
    assert_eq!(event["kind"], json!("input_applied"));
    assert_eq!(event["provenance"], json!("observed"));
    assert_eq!(event["detail"]["jump"], json!(true));
    assert_eq!(event["scene_revision"], json!(scene_revision));

    // No inferred impulse exists on this run.
    let impulses = client.method_ok(
        "runtime.events",
        json!({ "session_id": session_id, "entity": "Player", "kind": "jump_impulse" }),
    );
    assert_eq!(impulses["total_matching"], json!(0));
    assert!(impulses["events"].as_array().unwrap().is_empty());

    // Diagnosis: input observed (observed fact), impulse missing
    // (inferred stage, reported missing — not observed).
    let diagnosis = client.method_ok(
        "runtime.diagnose_jump",
        json!({ "session_id": session_id, "entity": "Player", "tick": 0 }),
    );
    assert_eq!(diagnosis["input_observed"], json!(true));
    assert_eq!(diagnosis["input_provenance"], json!("observed"));
    assert_eq!(diagnosis["impulse_observed"], json!(false));
    assert_eq!(diagnosis["impulse_provenance"], json!("inferred"));
    assert_eq!(diagnosis["airborne_observed"], json!(false));
    assert_eq!(diagnosis["first_missing_stage"], json!("impulse"));
    assert_eq!(
        diagnosis["observed_facts"],
        json!(["input_applied(jump=true)@0"])
    );
    assert_eq!(diagnosis["inferred_facts"], json!([]));
    let summary = diagnosis["summary"].as_str().expect("summary");
    assert!(summary.contains("impulse=MISSING(inferred)"), "{summary}");

    // Unknown kind name -> structured invalid_input.
    let response = client.call(json!({
        "method": "runtime.events",
        "params": { "session_id": session_id, "kind": "bogus" }
    }));
    assert_eq!(response["ok"], json!(false));
    assert_eq!(response["error"]["code"], json!("invalid_input"));

    // Receipt for the failed run, bound to revision/artefact/env.
    let receipt = client.method_ok(
        "runtime.receipt",
        json!({
            "session_id": session_id,
            "outcome": "failed",
            "failure_detail": summary,
        }),
    );
    assert_eq!(receipt["scene_revision"], json!(scene_revision));
    assert_eq!(receipt["artefact_id"], json!(artefact_id));
    assert_eq!(receipt["protocol_version"], json!(1));
    let tick_dt = receipt["tick_dt_secs"].as_f64().expect("tick_dt_secs");
    assert!((tick_dt - 0.1).abs() < 1e-6, "tick dt ≈ 0.1, got {tick_dt}");
    assert_eq!(
        receipt["outcome"]["failed"].as_str().expect("failed detail"),
        summary
    );
    assert_eq!(receipt["metrics"]["ticks_executed"], json!(1));

    // The presented receipt verifies against this session.
    let verdict = client.method_ok(
        "runtime.verify_receipt",
        json!({ "session_id": session_id, "receipt": receipt }),
    );
    assert_eq!(verdict["valid"], json!(true), "{verdict}");
    assert_eq!(verdict["stale"], json!(false));

    // Same receipt, other artefact -> stale, never valid.
    let mut tampered = receipt.clone();
    tampered["artefact_id"] = json!("deadbeef-other-artefact");
    let verdict = client.method_ok(
        "runtime.verify_receipt",
        json!({ "session_id": session_id, "receipt": tampered }),
    );
    assert_eq!(verdict["valid"], json!(false), "{verdict}");
    assert_eq!(verdict["stale"], json!(true));
    assert!(
        verdict["reason"]
            .as_str()
            .expect("reason")
            .contains("artefact"),
        "{verdict}"
    );

    // Same receipt, other environment (protocol) -> stale.
    let mut tampered = receipt.clone();
    tampered["protocol_version"] = json!(99);
    let verdict = client.method_ok(
        "runtime.verify_receipt",
        json!({ "session_id": session_id, "receipt": tampered }),
    );
    assert_eq!(verdict["valid"], json!(false), "{verdict}");
    assert_eq!(verdict["stale"], json!(true));
    assert!(
        verdict["reason"]
            .as_str()
            .expect("reason")
            .contains("protocol version"),
        "{verdict}"
    );

    client.method_ok("runtime.close", json!({ "session_id": session_id }));
    let response = client.call(json!({ "method": "session.close", "params": {} }));
    assert_eq!(response["ok"], json!(true));
    std::thread::sleep(Duration::from_millis(300));
    let status = client.try_wait()
        .expect("poll child after close")
        .expect("child exits after session.close");
    assert!(status.success(), "clean shutdown, got {status}");
}

/// TASK-254: `playtest.*` SDK methods over the same
/// `editor_application::playtest` core the CLI/MCP surfaces use.
#[test]
fn playtest_methods_verify_inspect_and_staged_correction() {
    use gameplay_runtime::{
        REFERENCE_LAB_FINGERPRINT, Replay, ReplayRecorder, TickInput, build_reference_lab_app,
        reference_tick_dt,
    };
    let mut app = build_reference_lab_app();
    let mut recorder = ReplayRecorder::new(REFERENCE_LAB_FINGERPRINT, reference_tick_dt());
    for input in [TickInput::NONE, TickInput::RIGHT, TickInput::NONE] {
        recorder.record_tick(&mut app, input);
    }
    let replay = recorder.finish_with_app(&app).expect("recording finishes");
    let intact_text = replay.to_json();

    let mut tampered = replay.clone();
    tampered.ticks[1].input = TickInput::LEFT;
    let tampered_text = tampered.to_json();
    assert_ne!(tampered_text, intact_text);
    let reparsed: Replay = Replay::from_json(&tampered_text).expect("tampered replay parses");

    let project = TempDir::new("playtest");
    let mut client = SdkClient::spawn(project.path());

    // Intact recording verifies over Bevy headless.
    let verified = client.method_ok("playtest.verify", json!({ "replay": intact_text }));
    assert_eq!(verified["outcome"], json!("verified"), "{verified}");
    assert_eq!(verified["final_digest"], json!(replay.ticks.last().unwrap().digest));
    assert!(
        verified["determinism_limits"]
            .as_array()
            .is_some_and(|limits| limits
                .iter()
                .any(|l| l.as_str().unwrap().contains("NOT promised bit-identical"))),
        "determinism limits ride along: {verified}"
    );

    // Seeded tamper: diverged result localized at tick 1.
    let diverged = client.method_ok("playtest.verify", json!({ "replay": tampered_text }));
    assert_eq!(diverged["outcome"], json!("diverged"), "{diverged}");
    assert_eq!(diverged["first_divergent_tick"], json!(1));

    // Recorded-side inspection needs no playback.
    let inspected = client.method_ok(
        "playtest.inspect",
        json!({ "replay": reparsed.to_json(), "tick": 1 }),
    );
    assert_eq!(inspected["recorded_tick"]["tick"], json!(1), "{inspected}");

    // Correction (TASK-268): the seeded tamper diverges after a
    // verified prefix, so the proposal is refused typed — never
    // staged, never applied by this surface.
    let document = json!({
        "version": "0.1",
        "scene_id": "scene-playtest",
        "name": "Playtest",
        "entities": [{
            "id": "ent-player",
            "name": "Player",
            "components": [{
                "type_id": "editor.Transform2D",
                "values": { "translation": { "x": 0.0, "y": 26.0 } }
            }]
        }]
    });
    let proposed = client.method_ok(
        "playtest.propose_correction",
        json!({ "replay": tampered_text, "document": document, "submitted_at_ms": 1700000000000u64 }),
    );
    assert_eq!(proposed["applied"], json!(false), "{proposed}");
    assert_eq!(proposed["correction"]["status"], json!("refused"), "{proposed}");
    assert_eq!(
        proposed["correction"]["code"],
        json!("insufficient_evidence"),
        "{proposed}"
    );
    assert_eq!(
        proposed["diagnosis"]["observation"]["entity_id"],
        json!("ent-player"),
        "{proposed}"
    );
    assert_eq!(proposed["first_divergent_tick"], json!(1));

    // Malformed replay text is a structured error, not a crash.
    let bad = client.call(json!({
        "method": "playtest.verify",
        "params": { "replay": "{not json" }
    }));
    assert_eq!(bad["ok"], json!(false), "{bad}");
    assert_eq!(bad["error"]["code"], json!("invalid_format"), "{bad}");

    close_and_expect_clean(&mut client);
}

fn close_and_expect_clean(client: &mut SdkClient) {
    let response = client.call(json!({ "method": "session.close", "params": {} }));
    assert_eq!(response["ok"], json!(true));
    std::thread::sleep(Duration::from_millis(300));
    let status = client.try_wait()
        .expect("poll child after close")
        .expect("child exits after session.close");
    assert!(status.success(), "clean shutdown, got {status}");
}

/// TASK-267: `playtest.verify`/`inspect` over a real user
/// project (the committed Composition Lab scene + WIN script):
/// with the `document` argument the recording verifies with
/// its document-derived fingerprint; without it, the same
/// recording is foreign to the reference Lab world and returns
/// the typed `world_mismatch` error — never an empty PASS.
#[test]
fn playtest_methods_verify_document_project() {
    use gameplay_runtime::TickInput;
    let root =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/composition-lab");
    let scene_text = std::fs::read_to_string(root.join("scenes/composition-lab.scene.json"))
        .expect("committed scene readable");
    let document: Value = serde_json::from_str(&scene_text).expect("scene JSON parses");
    let doc: editor_model::SceneDocument =
        serde_json::from_value(document.clone()).expect("scene parses as a document");
    let script_text =
        std::fs::read_to_string(root.join("scripts/win.txt")).expect("win script readable");
    let inputs: Vec<TickInput> = script_text
        .split_whitespace()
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
        .collect();
    let replay = editor_application::playtest::record_document_replay(&doc, &inputs, &BevyDocumentPlayback)
        .expect("document recording finishes");
    let replay_text = replay.to_json();

    let project = TempDir::new("playtest-doc");
    let mut client = SdkClient::spawn(project.path());

    let verified = client.method_ok(
        "playtest.verify",
        json!({ "replay": replay_text, "document": document }),
    );
    assert_eq!(verified["outcome"], json!("verified"), "{verified}");
    assert_eq!(verified["world"]["kind"], json!("document"), "{verified}");
    assert_eq!(
        verified["world"]["fingerprint"],
        json!(replay.header.world_fingerprint),
        "{verified}"
    );
    assert_eq!(verified["ticks_verified"], json!(19), "{verified}");

    let inspected = client.method_ok(
        "playtest.inspect",
        json!({ "replay": replay_text, "document": document, "tick": 3 }),
    );
    assert_eq!(
        inspected["playback"]["status"],
        json!("verified"),
        "{inspected}"
    );
    assert_eq!(inspected["world"]["kind"], json!("document"), "{inspected}");

    // Without the document the recording is foreign to the
    // default reference Lab world: typed refusal, not a PASS.
    let foreign = client.call(json!({
        "method": "playtest.verify",
        "params": { "replay": replay_text }
    }));
    assert_eq!(foreign["ok"], json!(false), "{foreign}");
    assert_eq!(
        foreign["error"]["code"],
        json!("world_mismatch"),
        "typed world_mismatch: {foreign}"
    );

    close_and_expect_clean(&mut client);
}

/// TASK-330: canonical payload caps (`editor_model::limits`)
/// with byte-identical errors to the MCP server. Same
/// generated fixtures as `mcp_stdio_playtest_payload_caps`:
/// a replay one byte over 8 MiB, a document whose encoded
/// form exceeds 1 MiB, and a raw request line over the
/// reader ceiling — the server must stay in sync afterwards.
#[test]
fn playtest_payload_caps_match_mcp() {
    let oversized_replay = "a".repeat(editor_model::MAX_REPLAY_BYTES + 1);
    let oversized_document = json!({
        "version": "0.1",
        "scene_id": "scene-oversized",
        "name": "x".repeat(editor_model::MAX_DOCUMENT_BYTES),
        "entities": [],
    });
    let document_bytes = serde_json::to_vec(&oversized_document).unwrap().len();
    assert!(document_bytes > editor_model::MAX_DOCUMENT_BYTES);

    let project = TempDir::new("payload-caps");
    let mut client = SdkClient::spawn(project.path());

    let replay = client.call(json!({
        "method": "playtest.verify",
        "params": { "replay": oversized_replay },
    }));
    assert_eq!(replay["ok"], json!(false), "{replay}");
    assert_eq!(replay["error"]["code"], json!("invalid_input"), "{replay}");
    assert_eq!(
        replay["error"]["message"],
        json!(format!(
            "replay is {} bytes, over the {} byte limit",
            editor_model::MAX_REPLAY_BYTES + 1,
            editor_model::MAX_REPLAY_BYTES
        )),
        "{replay}"
    );

    let document = client.call(json!({
        "method": "playtest.verify",
        "params": { "replay": "{}", "document": oversized_document },
    }));
    assert_eq!(document["ok"], json!(false), "{document}");
    assert_eq!(document["error"]["code"], json!("invalid_input"), "{document}");
    assert_eq!(
        document["error"]["message"],
        json!(format!(
            "scene document is {document_bytes} bytes, over the {} byte limit",
            editor_model::MAX_DOCUMENT_BYTES
        )),
        "{document}"
    );

    // Raw line over the reader ceiling (8 MiB replay + 1 MiB
    // document + slack): rejected `invalid_input`, remainder
    // discarded, and the next request still parses cleanly.
    client.write_raw_line(&"x".repeat(10 * 1024 * 1024));
    let line = client.next_response();
    assert_eq!(line["ok"], json!(false), "{line}");
    assert_eq!(line["error"]["code"], json!("invalid_input"), "{line}");
    assert!(
        line["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("request line exceeds")),
        "line-cap message: {line}"
    );

    let pong = client.method_ok("ping", json!({}));
    assert_eq!(pong["pong"], json!(true), "{pong}");

    close_and_expect_clean(&mut client);
}

/// TASK-798 (SDK channel): the composed sprite case over the
/// persistent SDK transport runs the same in-process scene-CLI
/// dispatch as the CLI binary — same envelope, exit codes and
/// read-back effect; stale revision rejects with exit 4 and no
/// writes.
#[test]
fn sdk_sprite_compose_export_matches_cli_and_rejects_stale() {
    use editor_application::sprite_cli::{
        apply_batch_op, load_sprite_sidecar, save_sprite_sidecar,
    };
    use editor_model::sprite::{
        BatchTransform, SpriteDocument, SpriteFrame, SpriteLayer, batch_transform_op,
        sprite_revision,
    };

    let project = TempDir::new("sprite798");
    let dir = project.path().to_path_buf();
    let sprites = dir.join("sprites");
    std::fs::create_dir_all(&sprites).unwrap();

    let mut doc = SpriteDocument::new(4, 2, 10);
    doc.frames[0].duration_ms = 100;
    doc.frames[0].layers[0].pixels[0] = [255, 0, 0, 255];
    doc.frames[0].layers[0].pixels[7] = [0, 0, 255, 255];
    let mut frame1 = SpriteFrame::new(250, 4, 2);
    frame1.layers[0].pixels[0] = [0, 255, 0, 255];
    frame1.layers[0].pixels[1] = [0, 0, 255, 255];
    let mut fx = SpriteLayer::new("fx", 4, 2);
    fx.pixels[1] = [255, 0, 0, 128];
    fx.pixels[6] = [255, 255, 255, 255];
    frame1.layers.push(fx);
    doc.frames.push(frame1);
    let sidecar = sprites.join("hero.sprite.json");
    save_sprite_sidecar(&doc, &sidecar).expect("seed sidecar");
    let revision = sprite_revision(&doc);

    let mut expected_doc = doc.clone();
    apply_batch_op(
        &mut expected_doc,
        &batch_transform_op(&[0, 1], BatchTransform::FlipH),
    )
    .expect("oracle batch");
    let flat = expected_doc.flatten_frame(1).unwrap();
    let mut expected_bytes = Vec::new();
    for px in &flat {
        expected_bytes.extend_from_slice(px);
    }
    let expected_hash = editor_model::revision::revision_of_bytes(&expected_bytes);

    let dir_str = dir.to_string_lossy().to_string();
    let argv = |expected_revision: &str| {
        vec![
            "sprite-compose-export".to_string(),
            "--project-dir".to_string(),
            dir_str.clone(),
            "--sprite".to_string(),
            "sprites/hero.sprite.json".to_string(),
            "--op".to_string(),
            "flip-h".to_string(),
            "--all".to_string(),
            "--export-frame".to_string(),
            "1".to_string(),
            "--expected-revision".to_string(),
            expected_revision.to_string(),
            "--png-out".to_string(),
            "sprites/hero-frame1.png".to_string(),
        ]
    };

    let mut client = SdkClient::spawn(&dir);
    let env = client.args_ok(argv(&revision));
    assert_eq!(env["command"], "sprite-compose-export");
    assert_eq!(env["revision_before"], revision);
    assert_eq!(env["revision_after"], sprite_revision(&expected_doc));
    assert_eq!(env["frames_transformed"], 2);
    assert_eq!(env["durations_ms"], json!([100, 250]));
    assert_eq!(env["pixels_hash"], expected_hash);
    let png_path = sprites.join("hero-frame1.png");
    let decoded = image::open(&png_path).expect("png opens").to_rgba8();
    assert_eq!(decoded.as_raw().as_slice(), expected_bytes.as_slice());
    assert_eq!(load_sprite_sidecar(&sidecar).unwrap(), expected_doc);
    let good_sidecar = std::fs::read(&sidecar).unwrap();
    let good_png = std::fs::read(&png_path).unwrap();

    // Stale revision over the same transport: exit 4, no writes.
    let (code, stdout, stderr) = client.args(argv(&revision));
    assert_eq!(code, 4, "stale exit: {stderr}");
    assert!(stdout.is_empty(), "nothing on stdout on failure");
    let err_env: Value = serde_json::from_str(&stderr).expect("error envelope");
    assert_eq!(err_env["error"]["code"], json!("revision_conflict"));
    assert_eq!(std::fs::read(&sidecar).unwrap(), good_sidecar);
    assert_eq!(std::fs::read(&png_path).unwrap(), good_png);

    close_and_expect_clean(&mut client);
}

/// TASK-800 (SDK channel): the collision-contour case over the
/// persistent SDK transport runs the same in-process scene-CLI
/// dispatch as the CLI binary — same footprint, exit codes and
/// read-back effect; a stale revision rejects with exit 4 and
/// no writes.
#[test]
fn sdk_physics_simplify_rebake_matches_cli_and_rejects_stale() {
    use editor_model::geometry::{FillRule, Silhouette};
    use editor_model::physics::{
        AuthoredCollider, BakeOptions, ColliderRole, ColliderSource, CollisionFilter, LAYER_PLAYER,
        PhysicsMaterial, PhysicsStudioState,
    };

    let project = TempDir::new("physics800");
    let dir = project.path().to_path_buf();
    let dir_str = dir.to_string_lossy().to_string();
    let scene_path = "scenes/main.scene.json";

    let v = editor_model::document::Vec2::new;
    let pts = vec![
        v(0.0, 0.0),
        v(1.0, 0.0),
        v(2.0, 0.0),
        v(3.0, 0.0),
        v(4.0, 0.0),
        v(4.0, 1.0),
        v(4.0, 2.0),
        v(3.0, 2.0),
        v(2.0, 2.0),
        v(2.0, 3.0),
        v(2.0, 4.0),
        v(1.0, 4.0),
        v(0.0, 4.0),
        v(0.0, 2.0),
    ];
    let sil = Silhouette {
        contours: vec![pts],
        fill_rule: FillRule::NonZero,
    };
    let collider = AuthoredCollider::bake(
        editor_model::ids::StableId::new("hero-collider"),
        None,
        ColliderRole::Solid,
        PhysicsMaterial::default(),
        CollisionFilter::permissive(LAYER_PLAYER).unwrap(),
        ColliderSource::Silhouette(sil),
        BakeOptions {
            simplify_tolerance: None,
            decompose_convex: true,
        },
    )
    .unwrap();
    let mut state = PhysicsStudioState::default();
    state.add_collider(collider).unwrap();

    // Independent Rust-service oracle.
    let mut oracle_state = state.clone();
    let oracle_fp = oracle_state
        .simplify_and_rebake(&editor_model::ids::StableId::new("hero-collider"), 0.1)
        .unwrap();

    let mut client = SdkClient::spawn(&dir);
    client.args_ok(vec![
        "create".into(),
        "--project-dir".into(),
        dir_str.clone(),
        "--path".into(),
        scene_path.into(),
        "--scene-id".into(),
        "main".into(),
        "--name".into(),
        "Main".into(),
    ]);
    let set = client.args_ok(vec![
        "physics-set".into(),
        "--project-dir".into(),
        dir_str.clone(),
        "--path".into(),
        scene_path.into(),
        "--state".into(),
        serde_json::to_string(&state).unwrap(),
    ]);
    let revision = set["revision"].as_str().unwrap().to_string();

    let argv = |expected_revision: &str, tolerance: &str| {
        vec![
            "physics-simplify-rebake".to_string(),
            "--project-dir".to_string(),
            dir_str.clone(),
            "--path".to_string(),
            scene_path.to_string(),
            "--collider".to_string(),
            "hero-collider".to_string(),
            "--tolerance".to_string(),
            tolerance.to_string(),
            "--expected-revision".to_string(),
            expected_revision.to_string(),
        ]
    };

    let env = client.args_ok(argv(&revision, "0.1"));
    assert_eq!(env["command"], "physics-simplify-rebake");
    assert_eq!(env["footprint"]["bake_hash"], oracle_fp.bake_hash, "{env}");
    assert_eq!(
        env["footprint"]["total_area"].as_f64().unwrap(),
        f64::from(oracle_fp.total_area)
    );
    assert_eq!(
        env["footprint"]["vertex_count"].as_u64().unwrap(),
        oracle_fp.vertex_count as u64
    );
    let scene_file = dir.join(scene_path);
    let good_bytes = std::fs::read(&scene_file).unwrap();

    // Read-back over the same transport equals the oracle state.
    let got = client.args_ok(vec![
        "physics-get".into(),
        "--project-dir".into(),
        dir_str.clone(),
        "--path".into(),
        scene_path.into(),
    ]);
    let stored: PhysicsStudioState = serde_json::from_value(got["state"].clone()).unwrap();
    assert_eq!(stored, oracle_state, "SDK read-back == oracle state");

    // Stale revision + invalid tolerance: equivalent denials, no writes.
    let (code, _, stderr) = client.args(argv(&"0".repeat(64), "0.1"));
    assert_eq!(code, 4, "stale revision exit: {stderr}");
    let (code, _, stderr) = client.args(argv(&revision, "-1"));
    assert_eq!(code, 5, "invalid tolerance exit: {stderr}");
    assert_eq!(std::fs::read(&scene_file).unwrap(), good_bytes);
}
