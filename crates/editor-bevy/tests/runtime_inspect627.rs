//! TASK-627 (AF-02), Rust + GUI surfaces.
//!
//! - Rust: the extracted `RuntimeService` called in-process
//!   (same `dispatch_method` JSON contract as the stdio wire):
//!   a keyed `runtime.step` confirms once with receipt+revision
//!   and its repeat does not mutate again.
//! - GUI (native preview path — the same `preview_runtime`
//!   systems the windowed player and the WASM preview register):
//!   after pausing and advancing exactly once via the preview's
//!   own host controls, the shared inspection projection
//!   (`runtime_inspect::play_session_snapshot`) coincides with
//!   the headless `runtime.inspect` on level, tick count, pause
//!   state, focus and valid actions, while honestly reporting a
//!   different `session_kind` (`"window"` here — the native
//!   preview app — vs `"headless"`).
//!
//! Browser/WASM execution of the projection is NOT_RUN: no seam
//! publishes a `PlaySession` to `wasm_preview` today, and wiring
//! one is outside this task's reserve. The projection itself is
//! wasm-safe code exercised here through the native preview app.
//!
//! TASK-644 (R24-13): pause gate and per-attempt isolation on the
//! headless Rust surface only (no browser, no window). The cases
//! are grouped by name filter so each correction can re-run its
//! own slice without the full campaign:
//!   CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-bevy --test runtime_inspect627 -- task644
//! The whole file (the TASK-627 case included) runs with the same
//! command and no trailing `task644` filter.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bevy::input::InputPlugin;
use bevy::prelude::*;
use editor_bevy::preview_runtime::{request_play_step, set_play_paused};
use editor_bevy::runtime_inspect::play_session_snapshot;
use editor_bevy::runtime_service::RuntimeService;
use editor_bevy::{add_preview_gameplay_systems, PlayMode, PlayPhase, PlaySession};
use gameplay_runtime::{
    parse_player_controller, set_manual_clock, snapshot_scene, MatchState, DEFAULT_TICK_DT_SECS,
};
use serde_json::{json, Map, Value};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-627rust-{tag}-{}-{nanos}",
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
        "scene_id": "a627",
        "name": "A627",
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

fn expect_err(result: Result<Value, Value>, context: &str) -> Value {
    match result {
        Ok(value) => panic!("{context}: expected rejection, got success {value}"),
        Err(error) => error,
    }
}

fn player_translation(snapshot: &Value) -> Value {
    snapshot["entities"]
        .as_array()
        .expect("entities")
        .iter()
        .find(|e| e["name"] == json!("Player"))
        .expect("Player entity")["translation"]
        .clone()
}

#[test]
fn rust_service_receipt_and_preview_projection_coincide_after_pause_step() {
    let project = TempDir::new("proj");
    let dir = project.0.clone();
    write_scene(&dir);

    // --- Rust surface: in-process service dispatch ---
    let mut service = RuntimeService::new(Some(dir.clone()));
    let launched = service
        .dispatch_method(
            "runtime.launch",
            &params(json!({ "path": "scenes/a.scene.json" })),
        )
        .expect("launch");
    let session_id = launched["session_id"]
        .as_str()
        .expect("session id")
        .to_string();

    let step = json!({
        "session_id": session_id, "ticks": 1, "input": {"right": true},
        "idempotency_key": "rust-k1", "expected_revision": 0
    });
    let first = service
        .dispatch_method("runtime.step", &params(step.clone()))
        .expect("first step");
    assert_eq!(first["receipt"]["revision"], json!(1), "{first}");
    assert_eq!(first["snapshot"]["tick_count"], json!(1));
    let repeat = service
        .dispatch_method("runtime.step", &params(step))
        .expect("repeat replays");
    assert_eq!(
        repeat["receipt"]["idempotent_replay"],
        json!(true),
        "{repeat}"
    );
    assert_eq!(
        repeat["snapshot"]["tick_count"],
        json!(1),
        "no double mutation"
    );

    // Park the headless session paused after exactly one more tick
    // via pause+step_once, the AC3 sequence (held input is right).
    service
        .dispatch_method(
            "runtime.pause",
            &params(json!({ "session_id": session_id, "paused": true })),
        )
        .expect("pause");
    service
        .dispatch_method(
            "runtime.step_once",
            &params(json!({ "session_id": session_id })),
        )
        .expect("step_once");
    let headless = service
        .dispatch_method(
            "runtime.inspect",
            &params(json!({ "session_id": session_id })),
        )
        .expect("inspect");
    assert_eq!(headless["session_kind"], json!("headless"));
    assert_eq!(headless["tick_count"], json!(2), "{headless}");
    assert_eq!(headless["paused"], json!(true));
    assert_eq!(headless["focus_entity"], json!("Player"));

    // --- GUI surface: native preview app, same registration the
    // window/WASM players use, driven through its host controls ---
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(InputPlugin);
    app.world_mut().insert_resource(PlayMode::Playing);
    app.world_mut().insert_resource(PlaySession {
        attempt: 1,
        phase: PlayPhase::Edit,
        ..PlaySession::default()
    });
    add_preview_gameplay_systems(&mut app);
    let tick_dt = Duration::from_secs_f32(DEFAULT_TICK_DT_SECS);
    set_manual_clock(app.world_mut(), tick_dt);
    app.update(); // warm-up in Edit: no simulation tick
    app.world_mut().spawn((
        Name::new("Player"),
        Transform::default(),
        parse_player_controller(&json!({ "speed": 200.0, "jump_force": 400.0 })),
    ));

    // Attempt becomes Ready, then pause + advance exactly once.
    app.world_mut()
        .get_resource_mut::<PlaySession>()
        .expect("session")
        .phase = PlayPhase::Ready;
    set_play_paused(app.world_mut(), true);
    let tick_before = app.world().resource::<MatchState>().tick;
    request_play_step(app.world_mut());
    set_manual_clock(app.world_mut(), tick_dt);
    app.update();
    let tick_after = app.world().resource::<MatchState>().tick;
    assert_eq!(tick_after, tick_before + 1, "one step request = one tick");

    // A further frame without a new request stays frozen.
    set_manual_clock(app.world_mut(), tick_dt);
    app.update();
    assert_eq!(
        app.world().resource::<MatchState>().tick,
        tick_after,
        "paused preview does not tick again"
    );

    let session = app
        .world()
        .get_resource::<PlaySession>()
        .expect("play session")
        .clone();
    assert!(
        !session.step_requested,
        "step request consumed at frame end"
    );
    let snapshot = snapshot_scene(app.world());
    let entities: Vec<Value> = snapshot
        .entities
        .iter()
        .map(|(name, e)| {
            json!({
                "name": name,
                "translation": e.translation,
                "enemy_direction": e.enemy_direction,
            })
        })
        .collect();
    let focus = if snapshot.entities.contains_key("Player") {
        Some("Player")
    } else {
        snapshot.entities.keys().next().map(String::as_str)
    };
    let preview = play_session_snapshot(
        &session,
        editor_bevy::runtime_inspect::SESSION_KIND_WINDOW,
        "scenes/a.scene.json",
        tick_after,
        focus,
        entities,
    );

    // Coincidence on the shared vocabulary (AC3): same level, both
    // paused after one advance, same focus, same valid actions.
    assert_eq!(preview["session_kind"], json!("window"));
    assert_eq!(preview["level"], headless["level"]);
    assert_eq!(preview["paused"], headless["paused"]);
    assert_eq!(preview["focus_entity"], headless["focus_entity"]);
    assert_eq!(preview["valid_actions"], headless["valid_actions"]);
    assert_eq!(
        preview["tick_count"].as_u64().expect("preview tick") + 1,
        headless["tick_count"].as_u64().expect("headless tick"),
        "preview ticked once from its ready baseline; headless ticked \
         once in step + once in step_once from launch"
    );
    let preview_player = preview["entities"]
        .as_array()
        .expect("entities")
        .iter()
        .find(|e| e["name"] == json!("Player"))
        .expect("Player in preview projection");
    assert_eq!(preview_player["translation"], json!([0.0, 0.0, 0.0]));
}

/// TASK-644, AC1+AC2 (one session): the explicit paused step
/// (`runtime.step_once`) advances exactly once with the held
/// input and keeps the pause gate; ordinary advances while
/// paused are rejected without mutating tick, revision or held
/// input; after `runtime.close` every order is `not_found`; a
/// relaunch is a new attempt from the initial scene.
#[test]
fn task644_paused_step_once_advances_once_and_relaunch_starts_from_initial_scene() {
    let project = TempDir::new("644a");
    let dir = project.0.clone();
    write_scene(&dir);
    let mut service = RuntimeService::new(Some(dir));

    let session_id = launch(&mut service);
    let initial = inspect(&mut service, &session_id);
    assert_eq!(initial["tick_count"], json!(0), "{initial}");
    assert_eq!(initial["revision"], json!(0), "{initial}");
    assert_eq!(initial["paused"], json!(false), "{initial}");
    let initial_player = player_translation(&initial);
    assert_eq!(initial_player, json!([0.0, 0.0, 0.0]), "{initial}");

    // `step_once` is the paused-only advance: rejected while
    // running, and the rejection mutates nothing.
    let err = expect_err(
        service.dispatch_method(
            "runtime.step_once",
            &params(json!({ "session_id": session_id })),
        ),
        "step_once while running",
    );
    assert_eq!(err["code"], json!("invalid_input"), "{err}");
    let after = inspect(&mut service, &session_id);
    assert_eq!(after["tick_count"], json!(0), "{after}");
    assert_eq!(after["revision"], json!(0), "{after}");

    // Normal advance: one tick with `right` held.
    service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": 1, "input": {"right": true}
            })),
        )
        .expect("step");
    let running = inspect(&mut service, &session_id);
    assert_eq!(running["tick_count"], json!(1), "{running}");
    assert_eq!(running["revision"], json!(1), "{running}");
    assert_eq!(
        running["held_input"],
        json!({"left": false, "right": true, "jump": false}),
        "{running}"
    );

    service
        .dispatch_method(
            "runtime.pause",
            &params(json!({ "session_id": session_id, "paused": true })),
        )
        .expect("pause");
    let paused = inspect(&mut service, &session_id);
    assert_eq!(paused["paused"], json!(true), "{paused}");
    assert_eq!(paused["tick_count"], json!(1), "{paused}");
    assert_eq!(paused["revision"], json!(2), "{paused}");

    // AC2: normal advances while paused are rejected — including
    // not replacing the held input — and mutate nothing.
    for (method, body) in [
        (
            "runtime.step",
            json!({"session_id": session_id, "ticks": 1, "input": {"left": true}}),
        ),
        (
            "runtime.run",
            json!({"session_id": session_id, "ticks": 1, "input": {"left": true}}),
        ),
        (
            "runtime.tape",
            json!({"session_id": session_id, "tape": [{"left": true}]}),
        ),
    ] {
        let err = expect_err(service.dispatch_method(method, &params(body)), method);
        assert_eq!(err["code"], json!("invalid_input"), "{method}: {err}");
        assert!(
            err["message"]
                .as_str()
                .expect("error message")
                .contains("paused"),
            "{method}: {err}"
        );
    }
    let still = inspect(&mut service, &session_id);
    assert_eq!(
        still["tick_count"],
        json!(1),
        "rejections do not tick: {still}"
    );
    assert_eq!(
        still["revision"],
        json!(2),
        "rejections do not bump revision: {still}"
    );
    assert_eq!(
        still["held_input"],
        json!({"left": false, "right": true, "jump": false}),
        "a rejected advance must not replace held input: {still}"
    );

    // AC1: one explicit paused step advances exactly once, with
    // the held input, and the session stays paused.
    let stepped = service
        .dispatch_method(
            "runtime.step_once",
            &params(json!({ "session_id": session_id })),
        )
        .expect("step_once");
    assert_eq!(
        stepped["receipt"]["action"],
        json!("runtime.step_once"),
        "{stepped}"
    );
    assert_eq!(stepped["receipt"]["tick_count"], json!(2), "{stepped}");
    assert_eq!(stepped["revision"], json!(3), "{stepped}");
    let paused_after = inspect(&mut service, &session_id);
    assert_eq!(paused_after["tick_count"], json!(2), "{paused_after}");
    assert_eq!(paused_after["paused"], json!(true), "{paused_after}");
    assert_eq!(
        paused_after["held_input"]["right"],
        json!(true),
        "{paused_after}"
    );

    // AC2: after close, every order to the closed session is
    // rejected as `not_found` (close itself included).
    let closed = service
        .dispatch_method(
            "runtime.close",
            &params(json!({ "session_id": session_id })),
        )
        .expect("close");
    assert_eq!(closed["closed"], json!(true), "{closed}");
    for (method, body) in [
        ("runtime.inspect", json!({"session_id": session_id})),
        (
            "runtime.step",
            json!({"session_id": session_id, "ticks": 1}),
        ),
        (
            "runtime.pause",
            json!({"session_id": session_id, "paused": false}),
        ),
        ("runtime.step_once", json!({"session_id": session_id})),
        ("runtime.close", json!({"session_id": session_id})),
    ] {
        let err = expect_err(service.dispatch_method(method, &params(body)), method);
        assert_eq!(
            err["code"],
            json!("not_found"),
            "{method} on closed session: {err}"
        );
    }

    // AC1: the relaunch is a new attempt from the initial scene:
    // fresh id, tick/revision zero, running, no held input, and
    // the same entities as at the first launch.
    let new_id = launch(&mut service);
    assert_ne!(new_id, session_id);
    let fresh = inspect(&mut service, &new_id);
    assert_eq!(fresh["tick_count"], json!(0), "{fresh}");
    assert_eq!(fresh["revision"], json!(0), "{fresh}");
    assert_eq!(fresh["paused"], json!(false), "{fresh}");
    assert_eq!(
        fresh["held_input"],
        json!({"left": false, "right": false, "jump": false}),
        "{fresh}"
    );
    assert_eq!(fresh["initial_tick"]["tick_count"], json!(0), "{fresh}");
    assert_eq!(fresh["inputs_hash"], initial["inputs_hash"], "{fresh}");
    assert_eq!(player_translation(&fresh), initial_player, "{fresh}");
    assert_eq!(
        fresh["entities"], initial["entities"],
        "{fresh} vs {initial}"
    );
}

/// TASK-644, AC2 (two sessions): closing the first session
/// rejects its orders and leaves the second session's revision,
/// inputs and tick intact; the second keeps running on its own
/// preserved state.
#[test]
fn task644_second_session_keeps_revision_inputs_and_tick_when_first_closes() {
    let project = TempDir::new("644b");
    let dir = project.0.clone();
    write_scene(&dir);
    let mut service = RuntimeService::new(Some(dir));

    let first = launch(&mut service);
    let second = launch(&mut service);
    assert_ne!(first, second);

    // Mutate the first session only: step right, pause, one
    // explicit paused step (revision 3, tick 3).
    service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": first, "ticks": 2, "input": {"right": true}
            })),
        )
        .expect("first step");
    service
        .dispatch_method(
            "runtime.pause",
            &params(json!({ "session_id": first, "paused": true })),
        )
        .expect("first pause");
    service
        .dispatch_method("runtime.step_once", &params(json!({ "session_id": first })))
        .expect("first step_once");
    let first_snap = inspect(&mut service, &first);
    assert_eq!(first_snap["tick_count"], json!(3), "{first_snap}");
    assert_eq!(first_snap["revision"], json!(3), "{first_snap}");

    // Mutate the second differently: one tick with `left` held,
    // still running (revision 1, tick 1).
    service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": second, "ticks": 1, "input": {"left": true}
            })),
        )
        .expect("second step");
    let second_before = inspect(&mut service, &second);
    assert_eq!(second_before["tick_count"], json!(1), "{second_before}");
    assert_eq!(second_before["revision"], json!(1), "{second_before}");
    assert_eq!(
        second_before["held_input"],
        json!({"left": true, "right": false, "jump": false}),
        "{second_before}"
    );
    assert_eq!(second_before["paused"], json!(false), "{second_before}");

    service
        .dispatch_method("runtime.close", &params(json!({ "session_id": first })))
        .expect("close first");
    let err = expect_err(
        service.dispatch_method("runtime.inspect", &params(json!({ "session_id": first }))),
        "inspect closed first session",
    );
    assert_eq!(err["code"], json!("not_found"), "{err}");

    // AC2: the second session preserves revision, inputs (held
    // input and its hash) and tick across the other's close.
    let second_after = inspect(&mut service, &second);
    assert_eq!(
        second_after["revision"], second_before["revision"],
        "{second_after}"
    );
    assert_eq!(
        second_after["held_input"], second_before["held_input"],
        "{second_after}"
    );
    assert_eq!(
        second_after["inputs_hash"], second_before["inputs_hash"],
        "{second_after}"
    );
    assert_eq!(
        second_after["tick_count"], second_before["tick_count"],
        "{second_after}"
    );
    assert_eq!(
        second_after["entities"], second_before["entities"],
        "{second_after}"
    );
    assert_eq!(
        second_after["paused"], second_before["paused"],
        "{second_after}"
    );

    // The second session remains usable on its preserved state:
    // one more tick with its held `left` advances only itself,
    // and the first session stays closed.
    service
        .dispatch_method(
            "runtime.step",
            &params(json!({ "session_id": second, "ticks": 1 })),
        )
        .expect("second still steps");
    let second_final = inspect(&mut service, &second);
    assert_eq!(second_final["tick_count"], json!(2), "{second_final}");
    assert_eq!(second_final["revision"], json!(2), "{second_final}");
    assert_eq!(
        second_final["held_input"]["left"],
        json!(true),
        "{second_final}"
    );
    let err = expect_err(
        service.dispatch_method(
            "runtime.step",
            &params(json!({ "session_id": first, "ticks": 1 })),
        ),
        "step closed first session",
    );
    assert_eq!(err["code"], json!("not_found"), "{err}");
}
