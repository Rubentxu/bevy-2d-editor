//! TASK-628 (AF-03), service surface: `runtime.batch` validated
//! data batch + per-session call cost over the shared
//! `RuntimeService` contract (TASK-627).
//!
//! - Happy recorrido: launch → batch[inspect, step, tape(wait)]
//!   in ONE host call from validated data (no caller code), with
//!   per-op records, batch receipt/revision and cost; the batch
//!   counts once in `call_cost`, sub-operations are priced in the
//!   batch result itself.
//! - Validation happens BEFORE execution: a non-batchable op, a
//!   nested guard key, or an oversized batch mutates nothing.
//! - Stop conditions: first op error (prior ops stay confirmed),
//!   an in-batch `runtime.cancel`, and the cumulative tick
//!   budget. Batch-level idempotency/revision guards behave
//!   exactly like every other mutating method.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_bevy::runtime_service::RuntimeService;
use serde_json::{Map, Value, json};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-628batch-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn write_scene(dir: &Path) {
    let scenes = dir.join("scenes");
    std::fs::create_dir_all(&scenes).unwrap();
    let doc = json!({
        "version": "0.1",
        "scene_id": "a628",
        "name": "A628",
        "entities": [
            {"id": "player", "name": "Player", "components": [
                {"type_id": "editor.Name", "values": {"name": "Player"}},
                {"type_id": "editor.Transform2D", "values": {
                    "translation": {"x": 0.0, "y": 0.0},
                    "rotation": 0.0,
                    "scale": {"x": 1.0, "y": 1.0}
                }},
                {"type_id": "game.PlayerController", "values": {"speed": 200.0, "jump_force": 400.0}}
            ]}
        ]
    });
    std::fs::write(scenes.join("a.scene.json"), format!("{doc}\n")).unwrap();
}

fn params(value: Value) -> Map<String, Value> {
    value.as_object().expect("params object").clone()
}

fn launch(service: &mut RuntimeService) -> String {
    let launched = service
        .dispatch_method(
            "runtime.launch",
            &params(json!({ "path": "scenes/a.scene.json" })),
        )
        .expect("launch");
    launched["session_id"]
        .as_str()
        .expect("session id")
        .to_string()
}

fn inspect(service: &mut RuntimeService, session_id: &str) -> Value {
    service
        .dispatch_method(
            "runtime.inspect",
            &params(json!({ "session_id": session_id })),
        )
        .expect("inspect")
}

#[test]
fn batch_recorrido_receipt_cost_and_guards() {
    let project = TempDir::new("happy");
    let dir = project.0.clone();
    write_scene(&dir);
    let mut service = RuntimeService::new(Some(dir));
    let session_id = launch(&mut service);

    // One validated data batch: lectura (inspect) + acción (step)
    // + espera (tape waiting for the first input_applied event).
    let batch = json!({
        "session_id": session_id,
        "idempotency_key": "batch-k1",
        "expected_revision": 0,
        "ops": [
            { "method": "runtime.inspect" },
            { "method": "runtime.step", "params": { "ticks": 2, "input": { "right": true } } },
            { "method": "runtime.tape", "params": {
                "tape": [{ "right": true }, { "right": true }, { "right": true }],
                "wait_for_kind": "input_applied"
            } }
        ]
    });
    let result = service
        .dispatch_method("runtime.batch", &params(batch.clone()))
        .expect("batch");
    assert_eq!(result["ops_requested"], json!(3), "{result}");
    assert_eq!(result["ops_executed"], json!(3), "{result}");
    assert_eq!(result["cancelled"], json!(false), "{result}");
    assert_eq!(result["budget_exceeded"], json!(false), "{result}");
    assert_eq!(result["error"], Value::Null, "{result}");
    // step(2) + tape(wait stops at first tick: 1) = 3 ticks.
    assert_eq!(result["cost"]["calls"], json!(3), "{result}");
    assert_eq!(result["cost"]["ticks_executed"], json!(3), "{result}");
    assert_eq!(
        result["receipt"]["action"],
        json!("runtime.batch"),
        "{result}"
    );
    assert_eq!(result["receipt"]["revision"], json!(2), "{result}");
    assert_eq!(result["revision"], json!(2), "{result}");
    let tape_record = &result["results"][2];
    assert_eq!(
        tape_record["result"]["event_found"],
        json!(true),
        "{tape_record}"
    );
    assert_eq!(
        tape_record["result"]["timed_out"],
        json!(false),
        "{tape_record}"
    );
    assert_eq!(tape_record["ticks_executed"], json!(1), "{tape_record}");

    // Idempotent replay: same key returns the stored batch
    // result and executes nothing again.
    let replay = service
        .dispatch_method("runtime.batch", &params(batch))
        .expect("batch replay");
    assert_eq!(
        replay["receipt"]["idempotent_replay"],
        json!(true),
        "{replay}"
    );
    assert_eq!(replay["receipt"]["revision"], json!(2), "{replay}");

    // Snapshot: revision 2, ticks 2+1=3. Call cost counts host
    // dispatches: the batch once (sub-ops are priced in its own
    // result) plus the idempotent replay (a call, zero ticks) =
    // 2 calls when this inspect reads the counters (before its
    // own increment).
    let snapshot = inspect(&mut service, &session_id);
    assert_eq!(snapshot["revision"], json!(2), "{snapshot}");
    assert_eq!(snapshot["tick_count"], json!(3), "{snapshot}");
    assert_eq!(snapshot["call_cost"]["calls"], json!(2), "{snapshot}");
    assert_eq!(
        snapshot["call_cost"]["ticks_executed"],
        json!(3),
        "{snapshot}"
    );
    assert_eq!(snapshot["focus_entity"], json!("Player"), "{snapshot}");
    assert!(
        snapshot["valid_actions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a == &json!("runtime.batch")),
        "batch is a valid action: {snapshot}"
    );
    // Second inspect: the first inspect also counted (3 calls).
    let snapshot2 = inspect(&mut service, &session_id);
    assert_eq!(snapshot2["call_cost"]["calls"], json!(3), "{snapshot2}");

    // Stale batch revision: rejected whole, nothing executes.
    let stale = service.dispatch_method(
        "runtime.batch",
        &params(json!({
            "session_id": session_id,
            "expected_revision": 0,
            "ops": [{ "method": "runtime.step", "params": { "ticks": 5 } }]
        })),
    );
    let error = stale.expect_err("stale batch must fail");
    assert_eq!(error["code"], json!("revision_conflict"), "{error}");
    assert_eq!(error["actual_revision"], json!(2), "{error}");
    let after = inspect(&mut service, &session_id);
    assert_eq!(
        after["tick_count"],
        json!(3),
        "stale batch mutated nothing: {after}"
    );
}

#[test]
fn batch_validates_before_executing_anything() {
    let project = TempDir::new("validate");
    let dir = project.0.clone();
    write_scene(&dir);
    let mut service = RuntimeService::new(Some(dir));
    let session_id = launch(&mut service);

    // Second op is not batchable: the whole batch is rejected
    // before the (valid) first op executes.
    let error = service
        .dispatch_method(
            "runtime.batch",
            &params(json!({
                "session_id": session_id,
                "ops": [
                    { "method": "runtime.step", "params": { "ticks": 3 } },
                    { "method": "runtime.launch", "params": { "path": "scenes/a.scene.json" } }
                ]
            })),
        )
        .expect_err("non-batchable op must reject the batch");
    assert_eq!(error["code"], json!("invalid_input"), "{error}");
    let snapshot = inspect(&mut service, &session_id);
    assert_eq!(
        snapshot["tick_count"],
        json!(0),
        "nothing executed: {snapshot}"
    );
    assert_eq!(snapshot["revision"], json!(0), "{snapshot}");

    // Nested guard keys belong to the batch call, not sub-ops.
    let error = service
        .dispatch_method(
            "runtime.batch",
            &params(json!({
                "session_id": session_id,
                "ops": [
                    { "method": "runtime.step", "params": { "ticks": 1, "expected_revision": 0 } }
                ]
            })),
        )
        .expect_err("nested guard must reject");
    assert_eq!(error["code"], json!("invalid_input"), "{error}");

    // Oversized batch (101 ops) rejected by the op cap.
    let many: Vec<Value> = (0..101)
        .map(|_| json!({ "method": "runtime.inspect" }))
        .collect();
    let error = service
        .dispatch_method(
            "runtime.batch",
            &params(json!({ "session_id": session_id, "ops": many })),
        )
        .expect_err("oversized batch must reject");
    assert_eq!(error["code"], json!("invalid_input"), "{error}");
    let snapshot = inspect(&mut service, &session_id);
    assert_eq!(
        snapshot["tick_count"],
        json!(0),
        "still nothing executed: {snapshot}"
    );
}

#[test]
fn batch_stops_on_error_cancel_and_budget() {
    let project = TempDir::new("stop");
    let dir = project.0.clone();
    write_scene(&dir);
    let mut service = RuntimeService::new(Some(dir));
    let session_id = launch(&mut service);

    // Stop on error: first op stays confirmed, error recorded.
    let result = service
        .dispatch_method(
            "runtime.batch",
            &params(json!({
                "session_id": session_id,
                "ops": [
                    { "method": "runtime.step", "params": { "ticks": 1 } },
                    { "method": "runtime.step", "params": { "ticks": 100001 } },
                    { "method": "runtime.step", "params": { "ticks": 1 } }
                ]
            })),
        )
        .expect("partial batch still returns a result");
    assert_eq!(result["ops_executed"], json!(1), "{result}");
    assert_eq!(result["results"][1]["ok"], json!(false), "{result}");
    assert_eq!(
        result["results"][1]["error"]["code"],
        json!("invalid_input"),
        "{result}"
    );
    assert_eq!(result["error"]["code"], json!("invalid_input"), "{result}");
    let snapshot = inspect(&mut service, &session_id);
    assert_eq!(snapshot["tick_count"], json!(1), "{snapshot}");

    // In-batch cancel: ops after the cancel never execute, and
    // the session stays inspectable (user recovers focus).
    let result = service
        .dispatch_method(
            "runtime.batch",
            &params(json!({
                "session_id": session_id,
                "ops": [
                    { "method": "runtime.step", "params": { "ticks": 1 } },
                    { "method": "runtime.cancel" },
                    { "method": "runtime.step", "params": { "ticks": 1 } }
                ]
            })),
        )
        .expect("cancel batch");
    assert_eq!(result["ops_executed"], json!(2), "{result}");
    assert_eq!(result["cancelled"], json!(true), "{result}");
    let snapshot = inspect(&mut service, &session_id);
    assert_eq!(
        snapshot["tick_count"],
        json!(2),
        "third op never ran: {snapshot}"
    );
    assert_eq!(snapshot["focus_entity"], json!("Player"), "{snapshot}");

    // Cumulative tick budget (10k): two 6k steps cross it; the
    // third op is never attempted.
    let result = service
        .dispatch_method(
            "runtime.batch",
            &params(json!({
                "session_id": session_id,
                "ops": [
                    { "method": "runtime.step", "params": { "ticks": 6000 } },
                    { "method": "runtime.step", "params": { "ticks": 6000 } },
                    { "method": "runtime.inspect" }
                ]
            })),
        )
        .expect("budget batch");
    assert_eq!(result["ops_executed"], json!(2), "{result}");
    assert_eq!(result["budget_exceeded"], json!(true), "{result}");
    assert_eq!(result["cost"]["ticks_executed"], json!(12000), "{result}");
}
