//! TASK-627 (AF-02): the real runtime session behind
//! `runtime.inspect`, driven over the `editor-sdk-server` wire.
//!
//! AC1: a confirmed action returns a receipt + session revision; a
//! repeated action (same `idempotency_key`) does not mutate twice; a
//! stale `expected_revision` is rejected without mutating.
//! AC2: one bounded tape (`runtime.tape`) replaces a call per tick;
//! waiting for an event is tick-bounded, and the result never
//! declares a victory/outcome.
//! AC3: pause + advance-once semantics mirror the GUI preview
//! (`paused`/`step_once`); closing a session invalidates its
//! pending/later requests (`not_found`), while a distinct second
//! session (different attempt) stays alive with its own initial-tick
//! metadata (instances, layers, LogicBinding entities).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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
        let path =
            std::env::temp_dir().join(format!("bevy2d-627-{tag}-{}-{nanos}", std::process::id()));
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

fn player_components() -> Value {
    json!([
        {"type_id": "editor.Name", "values": {"name": "Player"}},
        {"type_id": "editor.Transform2D", "values": {
            "translation": {"x": 0.0, "y": 0.0},
            "rotation": 0.0,
            "scale": {"x": 1.0, "y": 1.0}
        }},
        {"type_id": "game.PlayerController", "values": {"speed": 200.0, "jump_force": 400.0}}
    ])
}

/// Scene A: Player + a LogicBinding-carrying Door + one placed
/// instance (listed at the initial tick; the headless launcher does
/// not expand placed instances — the service's declared limit).
fn write_scene_a(dir: &Path) {
    let scenes = dir.join("scenes");
    std::fs::create_dir_all(&scenes).unwrap();
    let doc = json!({
        "version": "0.1",
        "scene_id": "a627",
        "name": "A627",
        "entities": [
            {"id": "player", "name": "Player", "components": player_components()},
            {"id": "door", "name": "Door", "components": [
                {"type_id": "editor.Name", "values": {"name": "Door"}},
                {"type_id": "editor.LogicBinding", "values": {"graph_id": "g1"}}
            ]}
        ],
        "instances": {
            "inst-1": {
                "instance_id": "inst-1",
                "asset_ref": "scenes/b.scene.json",
                "asset_version_seen": 1,
                "id_map": {}
            }
        }
    });
    std::fs::write(scenes.join("a.scene.json"), format!("{doc}\n")).unwrap();
}

/// Scene B: Player only — the distinct second attempt.
fn write_scene_b(dir: &Path) {
    let scenes = dir.join("scenes");
    std::fs::create_dir_all(&scenes).unwrap();
    let doc = json!({
        "version": "0.1",
        "scene_id": "b627",
        "name": "B627",
        "entities": [
            {"id": "player", "name": "Player", "components": player_components()}
        ]
    });
    std::fs::write(scenes.join("b.scene.json"), format!("{doc}\n")).unwrap();
}

fn err_code(response: &Value) -> String {
    response["error"]["code"]
        .as_str()
        .expect("structured error code")
        .to_string()
}

#[test]
fn runtime_inspect_receipt_idempotency_tape_pause_and_close() {
    let project = TempDir::new("proj");
    let dir = project.path().to_path_buf();
    write_scene_a(&dir);
    write_scene_b(&dir);
    let mut client = SdkClient::spawn(&dir);

    // --- Two distinct sessions (attempts), initial-tick metadata ---
    let launched_a = client.method_ok("runtime.launch", json!({ "path": "scenes/a.scene.json" }));
    let session_a = launched_a["session_id"]
        .as_str()
        .expect("session a")
        .to_string();
    let launched_b = client.method_ok("runtime.launch", json!({ "path": "scenes/b.scene.json" }));
    let session_b = launched_b["session_id"]
        .as_str()
        .expect("session b")
        .to_string();
    assert_ne!(session_a, session_b, "distinct attempts, distinct sessions");

    let insp_a = client.method_ok("runtime.inspect", json!({ "session_id": session_a }));
    assert_eq!(insp_a["session_kind"], json!("headless"), "{insp_a}");
    assert_eq!(insp_a["level"], json!("scenes/a.scene.json"));
    assert_eq!(insp_a["revision"], json!(0));
    assert_eq!(insp_a["tick_count"], json!(0));
    assert_eq!(insp_a["paused"], json!(false));
    assert_eq!(insp_a["focus_entity"], json!("Player"));
    let valid: Vec<&str> = insp_a["valid_actions"]
        .as_array()
        .expect("valid_actions")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(valid.contains(&"runtime.tape"), "{valid:?}");
    assert!(valid.contains(&"runtime.step"), "{valid:?}");
    assert!(!valid.contains(&"runtime.step_once"), "{valid:?}");
    // Initial tick: instances, layers, LogicBinding carriers.
    assert_eq!(insp_a["initial_tick"]["tick_count"], json!(0));
    assert_eq!(
        insp_a["initial_tick"]["instances"],
        json!(["inst-1"]),
        "{insp_a}"
    );
    assert_eq!(insp_a["initial_tick"]["layers"], json!([]));
    assert_eq!(
        insp_a["initial_tick"]["logic_bindings"],
        json!(["Door"]),
        "{insp_a}"
    );

    let insp_b = client.method_ok("runtime.inspect", json!({ "session_id": session_b }));
    assert_eq!(insp_b["level"], json!("scenes/b.scene.json"));
    assert_eq!(insp_b["initial_tick"]["instances"], json!([]));
    assert_eq!(insp_b["initial_tick"]["logic_bindings"], json!([]));
    assert_eq!(insp_b["tick_count"], json!(0));

    // --- AC1: receipt + revision; repeat does not mutate twice ---
    let step_params = json!({
        "session_id": session_a, "ticks": 2, "input": {"right": true},
        "idempotency_key": "k1", "expected_revision": 0
    });
    let stepped = client.method_ok("runtime.step", step_params.clone());
    assert_eq!(
        stepped["receipt"]["idempotency_key"],
        json!("k1"),
        "{stepped}"
    );
    assert_eq!(stepped["receipt"]["revision"], json!(1), "{stepped}");
    assert_eq!(stepped["revision"], json!(1));
    assert_eq!(stepped["snapshot"]["tick_count"], json!(2));
    assert_eq!(stepped["snapshot"]["revision"], json!(1));

    // Same key again (retry after a lost response): replayed receipt,
    // no second mutation — even though expected_revision is now stale.
    let replayed = client.method_ok("runtime.step", step_params);
    assert_eq!(
        replayed["receipt"]["idempotent_replay"],
        json!(true),
        "{replayed}"
    );
    assert_eq!(replayed["receipt"]["revision"], json!(1));
    assert_eq!(replayed["snapshot"]["tick_count"], json!(2));
    assert_eq!(replayed["revision"], json!(1));

    // Stale revision under a fresh key: rejected, nothing mutates.
    let stale = client.call(json!({
        "method": "runtime.step",
        "params": {"session_id": session_a, "ticks": 1, "input": {"right": true},
                   "idempotency_key": "k2", "expected_revision": 0}
    }));
    assert_eq!(stale["ok"], json!(false));
    assert_eq!(err_code(&stale), "revision_conflict", "{stale}");
    let insp = client.method_ok("runtime.inspect", json!({ "session_id": session_a }));
    assert_eq!(insp["tick_count"], json!(2), "stale step must not tick");
    assert_eq!(insp["revision"], json!(1));

    // No-key calls keep the pre-627 wire behaviour (and still bump).
    let stepped = client.method_ok(
        "runtime.step",
        json!({ "session_id": session_a, "ticks": 1, "input": {"right": true} }),
    );
    assert_eq!(stepped["revision"], json!(2));
    assert_eq!(stepped["snapshot"]["tick_count"], json!(3));

    // --- AC3 (service half): pause freezes; step_once advances once ---
    let paused = client.method_ok(
        "runtime.pause",
        json!({ "session_id": session_a, "paused": true,
                "idempotency_key": "p1", "expected_revision": 2 }),
    );
    assert_eq!(paused["paused"], json!(true), "{paused}");
    assert_eq!(paused["revision"], json!(3));

    let insp = client.method_ok("runtime.inspect", json!({ "session_id": session_a }));
    assert_eq!(insp["paused"], json!(true));
    let valid: Vec<&str> = insp["valid_actions"]
        .as_array()
        .expect("valid_actions")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(valid.contains(&"runtime.step_once"), "{valid:?}");
    assert!(!valid.contains(&"runtime.step"), "{valid:?}");
    assert!(!valid.contains(&"runtime.tape"), "{valid:?}");

    let blocked = client.call(json!({
        "method": "runtime.step",
        "params": {"session_id": session_a, "ticks": 1}
    }));
    assert_eq!(blocked["ok"], json!(false));
    assert_eq!(err_code(&blocked), "invalid_input", "{blocked}");

    let once_params = json!({
        "session_id": session_a, "idempotency_key": "s1", "expected_revision": 3
    });
    let once = client.method_ok("runtime.step_once", once_params.clone());
    assert_eq!(once["snapshot"]["tick_count"], json!(4), "{once}");
    assert_eq!(once["revision"], json!(4));
    let once_replay = client.method_ok("runtime.step_once", once_params);
    assert_eq!(once_replay["receipt"]["idempotent_replay"], json!(true));
    assert_eq!(once_replay["snapshot"]["tick_count"], json!(4));

    let resumed = client.method_ok(
        "runtime.pause",
        json!({ "session_id": session_a, "paused": false }),
    );
    assert_eq!(resumed["revision"], json!(5));

    // --- AC2: bounded tape + wait-for-event, one call ---
    let tape_step: Vec<Value> = (0..10).map(|_| json!({ "right": true })).collect();
    let taped = client.method_ok(
        "runtime.tape",
        json!({ "session_id": session_a, "tape": tape_step,
                "wait_for_kind": "movement",
                "idempotency_key": "t1", "expected_revision": 5 }),
    );
    assert_eq!(taped["event_found"], json!(true), "{taped}");
    assert_eq!(taped["timed_out"], json!(false));
    assert_eq!(taped["matched_event"]["kind"], json!("movement"));
    assert!(
        taped.get("outcome").is_none(),
        "tape must never declare a victory/outcome: {taped}"
    );
    let executed = taped["ticks_executed"].as_u64().expect("ticks_executed");
    assert!(executed >= 1 && executed <= 10, "executed {executed}");
    assert_eq!(taped["revision"], json!(6));
    assert_eq!(taped["snapshot"]["tick_count"], json!(4 + executed));

    // Tape repeat under the same key: no second mutation.
    let taped_replay = client.method_ok(
        "runtime.tape",
        json!({ "session_id": session_a,
                "tape": (0..10).map(|_| json!({ "right": true })).collect::<Vec<Value>>(),
                "wait_for_kind": "movement", "idempotency_key": "t1" }),
    );
    assert_eq!(taped_replay["receipt"]["idempotent_replay"], json!(true));
    assert_eq!(taped_replay["ticks_executed"], taped["ticks_executed"]);

    // Waiting for an event that never comes: bounded timeout result.
    let idle_tape: Vec<Value> = (0..3).map(|_| json!({})).collect();
    let timed = client.method_ok(
        "runtime.tape",
        json!({ "session_id": session_a, "tape": idle_tape,
                "wait_for_kind": "pickup_collected" }),
    );
    assert_eq!(timed["event_found"], json!(false), "{timed}");
    assert_eq!(timed["timed_out"], json!(true));
    assert_eq!(timed["ticks_executed"], json!(3));

    // Oversized tape and unknown event kind are rejected before ticking.
    let big_tape: Vec<Value> = (0..=100_000).map(|_| json!({})).collect();
    let big = client.call(json!({
        "method": "runtime.tape",
        "params": {"session_id": session_a, "tape": big_tape}
    }));
    assert_eq!(big["ok"], json!(false));
    assert_eq!(err_code(&big), "invalid_input", "{big}");

    let bad_kind = client.call(json!({
        "method": "runtime.tape",
        "params": {"session_id": session_a, "tape": [{}], "wait_for_kind": "bogus"}
    }));
    assert_eq!(bad_kind["ok"], json!(false));
    assert_eq!(err_code(&bad_kind), "invalid_input", "{bad_kind}");

    // --- AC3 (close half): closing invalidates pending/later calls ---
    let closed = client.method_ok("runtime.close", json!({ "session_id": session_a }));
    assert_eq!(closed["closed"], json!(true));
    for method in ["runtime.inspect", "runtime.step", "runtime.tape"] {
        let response = client.call(json!({
            "method": method,
            "params": {"session_id": session_a, "ticks": 1, "tape": [{}]}
        }));
        assert_eq!(response["ok"], json!(false), "{method}: {response}");
        assert_eq!(err_code(&response), "not_found", "{method}: {response}");
    }

    // Pipelined: close then inspect back-to-back on session B's
    // replacement — the queued inspect must not resurrect it.
    let launched_c = client.method_ok("runtime.launch", json!({ "path": "scenes/b.scene.json" }));
    let session_c = launched_c["session_id"]
        .as_str()
        .expect("session c")
        .to_string();
    let close_id = client.send(json!({
        "method": "runtime.close",
        "params": { "session_id": session_c }
    }));
    let inspect_id = client.send(json!({
        "method": "runtime.inspect",
        "params": { "session_id": session_c }
    }));
    let close_resp = client.read_response(close_id);
    assert_eq!(close_resp["ok"], json!(true), "{close_resp}");
    let inspect_resp = client.read_response(inspect_id);
    assert_eq!(inspect_resp["ok"], json!(false), "{inspect_resp}");
    assert_eq!(err_code(&inspect_resp), "not_found");

    // Session B (distinct attempt) is untouched by all of the above.
    let insp_b = client.method_ok("runtime.inspect", json!({ "session_id": session_b }));
    assert_eq!(insp_b["tick_count"], json!(0));
    assert_eq!(insp_b["revision"], json!(0));
    client.method_ok("runtime.close", json!({ "session_id": session_b }));

    let response = client.call(json!({ "method": "session.close", "params": {} }));
    assert_eq!(response["ok"], json!(true));
    std::thread::sleep(Duration::from_millis(300));
    let status = client
        .try_wait()
        .expect("poll child after close")
        .expect("child exits after session.close");
    assert!(status.success(), "clean shutdown, got {status}");
}
