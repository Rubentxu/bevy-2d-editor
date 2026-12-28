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
//!
//! TASK-647 (R24-03): atomic input+revision confirmation for
//! `runtime.step`/`runtime.run` advances — one revision per
//! action with an input change or executed ticks, grouped by
//! the `task647` name filter.
//!
//! TASK-645 (R24-01): `valid` attests only receipt vigencia
//! (binding); the declared outcome is preserved verbatim and a
//! demonstrated victory is accredited only by the separately
//! derived validation from observed assertions — grouped by
//! the `task645` name filter.
//!
//! TASK-648 (R24-04): an idempotency key replays only the same
//! intention (action + normalized arguments, revision
//! precondition excluded, per-session cache); reusing the key
//! for another command is an `idempotency_conflict` that
//! mutates nothing — grouped by the `task648` name filter.
//!
//! TASK-652 (R24-16): `runtime.step`/`runtime.run` decode one
//! shared typed request at the edge — omitted input keeps the
//! held control, an empty object releases it, in both methods;
//! an invalid boolean or over-cap ticks is `invalid_input`
//! that conserves tick, revision and held input (and the
//! TASK-647/648 guard precedence over a malformed input) —
//! grouped by the `task652` name filter.
//!
//! TASK-653 (R24-12): `runtime.inspect` is a read-only query
//! (no mutable session access); the `call_cost` transport
//! metrics stay in the dispatcher. Two inspections observe the
//! same inputs, tick and revision with the expected call
//! accounting, and an unknown id keeps the `not_found`
//! diagnosis without creating a session — grouped by the
//! `task653` name filter.
//!
//! TASK-654 (R24-05): `runtime.step`/`runtime.run` and
//! `runtime.inspect` accept opt-in `summary: true`, which omits
//! the full-tape `inputs_hash` recomputation (default response
//! unchanged): 3600 summarized unitary advances visit zero
//! fingerprint entries and the final full receipt still matches
//! the complete route for the same tape (TASK-651 constant
//! case), and a summary never returns a stale or verified
//! fingerprint after the last input changes — grouped by the
//! `task654` name filter.
//!
//! TASK-677 (R25-07): declaration and materialization of\n//! placed instances are distinguished in `initial_tick` —\n//! `declared_instances` lists what the document declares,\n//! `materialized_instances`/`materialized_entities` only\n//! what the shared playable projection resolved and the\n//! runner world observed at launch (a nested instance case\n//! materializes into the headless world, a flat control\n//! scene declares/materializes nothing, and a construction\n//! that cannot be admitted — missing source asset, missing\n//! stable identity — surfaces an explicit\n//! `instance_diagnostics` entry instead of vanishing;\n//! `layers` never announces kinds resolved from the\n//! document without observing the world) — grouped by the\n//! `task677` name filter.\n//!
//! TASK-670 (R24-15b successor): `runtime.launch` honours the
//! `simulation_rules_version` declared by the scene (the
//! play-scene/play-window route): a `sim-rules-v2-60hz` scene
//! launches its runner at the declared 1/60 s tick (visible in
//! the snapshot and the receipt), a scene with no declaration
//! keeps the historical 0.1 s default, and an unknown or
//! non-string declaration is rejected without a session.
//! Token expansion stays with the caller exactly as in
//! play-scene (`SimulationRulesVersion::expand_token`): the
//! nivel-3 case feeds the committed win script expanded
//! 6 steps/token through this service and reaches the
//! TASK-667 pattern outcome — grouped by the `task670` name
//! filter.
//!
//! TASK-686 (R25-16): in `runtime.batch`, budget consumed and
//! stop reason are reported separately — `budget_exceeded`
//! follows `budget_consumed` > `budget_limit` even when the
//! crossing operation is the last one, while `stop_reason` /
//! `stopped_due_to_budget` name the actual early stop (the
//! documented soft per-operation limit is conserved) —
//! grouped by the `task686` name filter.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bevy::input::InputPlugin;
use bevy::prelude::*;
use editor_bevy::preview_runtime::{request_play_step, set_play_paused};
use editor_bevy::runtime_inspect::play_session_snapshot;
use editor_bevy::runtime_service::RuntimeService;
use editor_bevy::{add_preview_gameplay_systems, PlayMode, PlayPhase, PlaySession};
use gameplay_runtime::{
    parse_player_controller, set_manual_clock, snapshot_scene, MatchState,
    SimulationRulesVersion, DEFAULT_TICK_DT_SECS,
};
use examples_bevy_harness::{TickInput, inputs_hash};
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

/// TASK-648: params object built by inserting keys in the given
/// order, to present the same intention with reordered fields.
fn params_in_order(entries: Vec<(&str, Value)>) -> Map<String, Value> {
    let mut map = Map::new();
    for (key, value) in entries {
        map.insert(key.to_string(), value);
    }
    map
}

/// TASK-654: one tick input as its wire object (all flags).
fn tick_json(input: &TickInput) -> Value {
    json!({ "left": input.left, "right": input.right, "jump": input.jump })
}

/// TASK-654: xorshift64* — the TASK-651 script generator,
/// copied so the 3600 case below is the same constant tape
/// (seed `0x651017B500000001`) the release baseline measured.
fn next_u64_651(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    *state = x;
    x.wrapping_mul(0x2545_F491_4F6C_DD1D)
}

fn script_651(n: usize) -> Vec<TickInput> {
    let mut state: u64 = 0x6510_17B5_0000_0001;
    (0..n)
        .map(|_| {
            let bits = next_u64_651(&mut state);
            TickInput {
                left: bits & 1 == 1,
                right: bits & 2 == 2,
                jump: bits & 4 == 4,
            }
        })
        .collect()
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

/// TASK-647 (R24-03): `runtime.step`/`runtime.run` confirm the
/// held input and the revision atomically — exactly one revision
/// per action that changes the input or executes ticks, even
/// with zero ticks executed (or cancelled before the first
/// tick, the same zero-execution branch); no change and no
/// advance keeps the revision; a stale `expected_revision`
/// never touches `held`. `runtime.input` keeps its semantics:
/// it always confirms (+1), even for an unchanged value.
#[test]
fn task647_zero_tick_advance_versions_input_change_atomically() {
    let project = TempDir::new("647a");
    let dir = project.0.clone();
    write_scene(&dir);
    let mut service = RuntimeService::new(Some(dir));
    let session_id = launch(&mut service);
    let initial = inspect(&mut service, &session_id);
    assert_eq!(initial["revision"], json!(0), "{initial}");
    assert_eq!(initial["tick_count"], json!(0), "{initial}");
    assert_eq!(
        initial["held_input"],
        json!({"left": false, "right": false, "jump": false}),
        "{initial}"
    );

    // AC1: step with zero ticks and a new direction leaves the
    // tick intact and bumps exactly one revision (receipt and
    // snapshot agree on it); an idempotent repeat replays that
    // confirmed version without bumping again.
    let zero_step = json!({
        "session_id": session_id, "ticks": 0, "input": {"right": true},
        "idempotency_key": "t647-step0", "expected_revision": 0
    });
    let stepped = service
        .dispatch_method("runtime.step", &params(zero_step.clone()))
        .expect("zero-tick step");
    assert_eq!(stepped["revision"], json!(1), "{stepped}");
    assert_eq!(stepped["receipt"]["revision"], json!(1), "{stepped}");
    assert_eq!(stepped["receipt"]["tick_count"], json!(0), "{stepped}");
    assert_eq!(stepped["snapshot"]["revision"], json!(1), "{stepped}");
    assert_eq!(stepped["snapshot"]["tick_count"], json!(0), "{stepped}");
    assert_eq!(
        stepped["snapshot"]["held_input"],
        json!({"left": false, "right": true, "jump": false}),
        "{stepped}"
    );
    let replay = service
        .dispatch_method("runtime.step", &params(zero_step))
        .expect("zero-tick step replay");
    assert_eq!(replay["receipt"]["idempotent_replay"], json!(true), "{replay}");
    assert_eq!(replay["receipt"]["revision"], json!(1), "{replay}");
    let after = inspect(&mut service, &session_id);
    assert_eq!(after["revision"], json!(1), "{after}");
    assert_eq!(after["tick_count"], json!(0), "{after}");

    // AC2: no input change and no advance conserves the
    // revision — same input again, and no input at all.
    for body in [
        json!({"session_id": session_id, "ticks": 0, "input": {"right": true}}),
        json!({"session_id": session_id, "ticks": 0}),
    ] {
        let result = service
            .dispatch_method("runtime.step", &params(body))
            .expect("zero-tick no-change step");
        assert_eq!(result["revision"], json!(1), "{result}");
        assert_eq!(result["snapshot"]["tick_count"], json!(0), "{result}");
        assert_eq!(
            result["snapshot"]["held_input"],
            json!({"left": false, "right": true, "jump": false}),
            "{result}"
        );
    }

    // AC1: a step with a new input AND a tick bumps only one
    // revision (input change + executed tick confirm together).
    let stepped = service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": 1, "input": {"left": true}
            })),
        )
        .expect("one-tick step with new input");
    assert_eq!(stepped["revision"], json!(2), "{stepped}");
    assert_eq!(stepped["receipt"]["revision"], json!(2), "{stepped}");
    assert_eq!(stepped["snapshot"]["tick_count"], json!(1), "{stepped}");
    assert_eq!(
        stepped["snapshot"]["held_input"],
        json!({"left": true, "right": false, "jump": false}),
        "{stepped}"
    );

    // AC1: run with zero ticks and a new input also leaves the
    // tick intact and bumps exactly one revision.
    let ran = service
        .dispatch_method(
            "runtime.run",
            &params(json!({
                "session_id": session_id, "ticks": 0, "input": {"jump": true}
            })),
        )
        .expect("zero-tick run");
    assert_eq!(ran["ticks_executed"], json!(0), "{ran}");
    assert_eq!(ran["cancelled"], json!(false), "{ran}");
    assert_eq!(ran["revision"], json!(3), "{ran}");
    assert_eq!(ran["receipt"]["revision"], json!(3), "{ran}");
    assert_eq!(ran["snapshot"]["tick_count"], json!(1), "{ran}");
    assert_eq!(
        ran["snapshot"]["held_input"],
        json!({"left": false, "right": false, "jump": true}),
        "{ran}"
    );

    // AC2: run with zero ticks and the same input conserves it.
    let ran = service
        .dispatch_method(
            "runtime.run",
            &params(json!({
                "session_id": session_id, "ticks": 0, "input": {"jump": true}
            })),
        )
        .expect("zero-tick run same input");
    assert_eq!(ran["revision"], json!(3), "{ran}");
    assert_eq!(ran["snapshot"]["tick_count"], json!(1), "{ran}");

    // AC1: run with ticks and a new input bumps only one.
    let ran = service
        .dispatch_method(
            "runtime.run",
            &params(json!({
                "session_id": session_id, "ticks": 2, "input": {"right": true}
            })),
        )
        .expect("run with new input");
    assert_eq!(ran["ticks_executed"], json!(2), "{ran}");
    assert_eq!(ran["revision"], json!(4), "{ran}");
    assert_eq!(ran["snapshot"]["tick_count"], json!(3), "{ran}");
    assert_eq!(
        ran["snapshot"]["held_input"],
        json!({"left": false, "right": true, "jump": false}),
        "{ran}"
    );

    // AC2: a stale revision never touches held — for step and
    // run alike, with or without ticks — and mutates nothing.
    for (method, body) in [
        (
            "runtime.step",
            json!({"session_id": session_id, "ticks": 1, "input": {"left": true},
                   "expected_revision": 999}),
        ),
        (
            "runtime.run",
            json!({"session_id": session_id, "ticks": 0, "input": {"left": true},
                   "expected_revision": 0}),
        ),
    ] {
        let err = expect_err(service.dispatch_method(method, &params(body)), method);
        assert_eq!(err["code"], json!("revision_conflict"), "{method}: {err}");
        assert_eq!(err["actual_revision"], json!(4), "{method}: {err}");
    }
    let after = inspect(&mut service, &session_id);
    assert_eq!(after["revision"], json!(4), "{after}");
    assert_eq!(after["tick_count"], json!(3), "{after}");
    assert_eq!(
        after["held_input"],
        json!({"left": false, "right": true, "jump": false}),
        "stale advances must not replace held input: {after}"
    );

    // AC2: cancellation raised before the first tick does not
    // let a stale run touch held either; the next confirmed
    // zero-execution advance versions its input change (+1) on
    // current revision, tick intact.
    service
        .dispatch_method(
            "runtime.cancel",
            &params(json!({ "session_id": session_id })),
        )
        .expect("cancel");
    let err = expect_err(
        service.dispatch_method(
            "runtime.run",
            &params(json!({
                "session_id": session_id, "ticks": 5, "input": {"left": true},
                "expected_revision": 0
            })),
        ),
        "stale run after cancel",
    );
    assert_eq!(err["code"], json!("revision_conflict"), "{err}");
    let after = inspect(&mut service, &session_id);
    assert_eq!(after["revision"], json!(4), "{after}");
    assert_eq!(after["tick_count"], json!(3), "{after}");
    assert_eq!(
        after["held_input"],
        json!({"left": false, "right": true, "jump": false}),
        "{after}"
    );
    let ran = service
        .dispatch_method(
            "runtime.run",
            &params(json!({
                "session_id": session_id, "ticks": 0, "input": {"left": true},
                "expected_revision": 4
            })),
        )
        .expect("zero-execution run after cancel");
    assert_eq!(ran["ticks_executed"], json!(0), "{ran}");
    assert_eq!(ran["revision"], json!(5), "{ran}");
    assert_eq!(ran["snapshot"]["tick_count"], json!(3), "{ran}");
    assert_eq!(
        ran["snapshot"]["held_input"],
        json!({"left": true, "right": false, "jump": false}),
        "{ran}"
    );

    // Conserved `runtime.input` semantics: always confirms
    // (+1), even when setting the value already held.
    let input = service
        .dispatch_method(
            "runtime.input",
            &params(json!({ "session_id": session_id, "input": {"left": true} })),
        )
        .expect("runtime.input same value");
    assert_eq!(input["revision"], json!(6), "{input}");
    let after = inspect(&mut service, &session_id);
    assert_eq!(after["revision"], json!(6), "{after}");
    assert_eq!(after["tick_count"], json!(3), "{after}");
    assert_eq!(
        after["held_input"],
        json!({"left": true, "right": false, "jump": false}),
        "{after}"
    );
}

/// TASK-645: winning scene for the headless service — Player,
/// Pickup and Goal spawned together at the origin (name-implied
/// runtime markers, TASK-203), so one idle tick collects the
/// pickup and reaches the goal: an observed victory.
fn write_win_scene(dir: &Path) {
    let scenes = dir.join("scenes");
    std::fs::create_dir_all(&scenes).unwrap();
    let entity = |id: &str, name: &str, extra: Value| {
        json!({
            "id": id, "name": name, "components": [
                {"type_id": "editor.Name", "values": {"name": name}},
                {"type_id": "editor.Transform2D", "values": {
                    "translation": {"x": 0.0, "y": 0.0},
                    "rotation": 0.0,
                    "scale": {"x": 1.0, "y": 1.0}
                }},
                extra,
            ]
        })
    };
    let doc = json!({
        "version": "0.1",
        "scene_id": "a645win",
        "name": "A645Win",
        "entities": [
            entity("player", "Player", json!({
                "type_id": "game.PlayerController",
                "values": {"speed": 200.0, "jump_force": 400.0}
            })),
            entity("pickup", "Pickup", json!({
                "type_id": "editor.Name", "values": {"name": "Pickup"}
            })),
            entity("goal", "Goal", json!({
                "type_id": "editor.Name", "values": {"name": "Goal"}
            })),
        ]
    });
    std::fs::write(scenes.join("a.scene.json"), format!("{doc}\n")).unwrap();
}

fn issue_receipt(service: &mut RuntimeService, session_id: &str, extra: Value) -> Value {
    let mut body = json!({ "session_id": session_id });
    body.as_object_mut()
        .expect("receipt params")
        .extend(extra.as_object().expect("extra object").clone());
    service
        .dispatch_method("runtime.receipt", &params(body))
        .expect("receipt")
}

fn verify_receipt(service: &mut RuntimeService, session_id: &str, receipt: &Value) -> Value {
    service
        .dispatch_method(
            "runtime.verify_receipt",
            &params(json!({ "session_id": session_id, "receipt": receipt })),
        )
        .expect("verify receipt")
}

/// TASK-645, AC1: an observed victory with the victory assertion
/// satisfied and a current receipt is accredited by the derived
/// validation (separate from the declared outcome); a current
/// failure keeps its detail and `valid=true` without ever being
/// accredited as a victory.
#[test]
fn task645_accredited_victory_and_current_failure_preserve_declaration() {
    // Observed victory: one idle tick on the win scene.
    let win_project = TempDir::new("645win");
    let win_dir = win_project.0.clone();
    write_win_scene(&win_dir);
    let mut win_service = RuntimeService::new(Some(win_dir));
    let win_session = launch(&mut win_service);
    win_service
        .dispatch_method(
            "runtime.step",
            &params(json!({ "session_id": win_session, "ticks": 1 })),
        )
        .expect("winning step");
    let win_inspect = inspect(&mut win_service, &win_session);
    assert_eq!(win_inspect["match_outcome"], json!("win"), "{win_inspect}");

    let receipt = issue_receipt(
        &mut win_service,
        &win_session,
        json!({ "outcome": "passed" }),
    );
    assert_eq!(receipt["outcome"], json!("passed"), "{receipt}");
    assert_eq!(receipt["declared_outcome"], json!("passed"), "{receipt}");
    assert_eq!(
        receipt["derived_validation"]["status"],
        json!("accredited"),
        "{receipt}"
    );
    assert_eq!(
        receipt["derived_validation"]["observed_outcome"],
        json!("win"),
        "{receipt}"
    );
    assert_eq!(
        receipt["derived_validation"]["ticks_executed"],
        json!(1),
        "{receipt}"
    );

    let verdict = verify_receipt(&mut win_service, &win_session, &receipt);
    assert_eq!(verdict["valid"], json!(true), "{verdict}");
    assert_eq!(verdict["stale"], json!(false), "{verdict}");
    assert_eq!(verdict["declared_outcome"], json!("passed"), "{verdict}");
    assert_eq!(
        verdict["derived_validation"]["status"],
        json!("accredited"),
        "{verdict}"
    );

    // Current failure: declared detail preserved, binding valid,
    // victory never accredited.
    let plain_project = TempDir::new("645fail");
    let plain_dir = plain_project.0.clone();
    write_scene(&plain_dir);
    let mut plain_service = RuntimeService::new(Some(plain_dir));
    let plain_session = launch(&mut plain_service);
    plain_service
        .dispatch_method(
            "runtime.step",
            &params(json!({ "session_id": plain_session, "ticks": 1, "input": {"right": true} })),
        )
        .expect("plain step");
    let failed = issue_receipt(
        &mut plain_service,
        &plain_session,
        json!({ "outcome": "failed", "failure_detail": "stage impulse missing" }),
    );
    assert_eq!(
        failed["declared_outcome"],
        json!({ "failed": "stage impulse missing" }),
        "{failed}"
    );
    assert_ne!(
        failed["derived_validation"]["status"],
        json!("accredited"),
        "{failed}"
    );
    let verdict = verify_receipt(&mut plain_service, &plain_session, &failed);
    assert_eq!(verdict["valid"], json!(true), "{verdict}");
    assert_eq!(verdict["stale"], json!(false), "{verdict}");
    assert_eq!(
        verdict["declared_outcome"],
        json!({ "failed": "stage impulse missing" }),
        "{verdict}"
    );
    assert_ne!(
        verdict["derived_validation"]["status"],
        json!("accredited"),
        "{verdict}"
    );
}

/// TASK-645, AC2: a declared "passed" with zero ticks or without
/// a satisfied victory assertion stays unverified in the derived
/// validation (even while the binding is current); historical
/// receipts without the new fields keep reading; changing the
/// scene revision — presented or live — invalidates the binding
/// and nothing is accredited.
#[test]
fn task645_declared_passed_without_observation_unverified_and_stale() {
    let project = TempDir::new("645pass");
    let dir = project.0.clone();
    write_scene(&dir);
    let mut service = RuntimeService::new(Some(dir));
    let session_id = launch(&mut service);

    // Zero ticks, outcome omitted (historical default = passed):
    // declared passed, derived unverified.
    let zero = issue_receipt(&mut service, &session_id, json!({}));
    assert_eq!(zero["declared_outcome"], json!("passed"), "{zero}");
    assert_eq!(
        zero["derived_validation"]["status"],
        json!("unverified"),
        "{zero}"
    );
    assert_eq!(
        zero["derived_validation"]["ticks_executed"],
        json!(0),
        "{zero}"
    );
    let verdict = verify_receipt(&mut service, &session_id, &zero);
    assert_eq!(verdict["valid"], json!(true), "{verdict}");
    assert_eq!(verdict["declared_outcome"], json!("passed"), "{verdict}");
    assert_eq!(
        verdict["derived_validation"]["status"],
        json!("unverified"),
        "{verdict}"
    );

    // Ticks executed but still playing: no victory assertion is
    // satisfied, so the declared passed stays unverified.
    service
        .dispatch_method(
            "runtime.step",
            &params(json!({ "session_id": session_id, "ticks": 1, "input": {"right": true} })),
        )
        .expect("step");
    let receipt = issue_receipt(&mut service, &session_id, json!({ "outcome": "passed" }));
    assert_eq!(
        receipt["derived_validation"]["status"],
        json!("unverified"),
        "{receipt}"
    );
    let victory = receipt["derived_validation"]["assertions"]
        .as_array()
        .expect("assertions")
        .iter()
        .find(|a| a["name"] == json!("observed_victory"))
        .expect("victory assertion");
    assert_eq!(victory["satisfied"], json!(false), "{receipt}");
    let verdict = verify_receipt(&mut service, &session_id, &receipt);
    assert_eq!(verdict["valid"], json!(true), "{verdict}");
    assert_eq!(
        verdict["derived_validation"]["status"],
        json!("unverified"),
        "{verdict}"
    );

    // Historical reading: a receipt without the TASK-645 fields
    // (and even without `outcome`) still verifies its binding;
    // the declaration is null only when absent.
    let mut historical = receipt.clone();
    historical
        .as_object_mut()
        .expect("historical receipt")
        .remove("derived_validation");
    historical
        .as_object_mut()
        .expect("historical receipt")
        .remove("declared_outcome");
    let verdict = verify_receipt(&mut service, &session_id, &historical);
    assert_eq!(verdict["valid"], json!(true), "{verdict}");
    assert_eq!(verdict["declared_outcome"], json!("passed"), "{verdict}");
    assert_eq!(
        verdict["derived_validation"]["status"],
        json!("unverified"),
        "{verdict}"
    );
    historical
        .as_object_mut()
        .expect("historical receipt")
        .remove("outcome");
    let verdict = verify_receipt(&mut service, &session_id, &historical);
    assert_eq!(verdict["valid"], json!(true), "{verdict}");
    assert_eq!(verdict["declared_outcome"], Value::Null, "{verdict}");
    assert_eq!(
        verdict["derived_validation"]["status"],
        json!("unverified"),
        "{verdict}"
    );

    // Changing the scene revision invalidates the binding: the
    // declaration is still echoed, but nothing is accredited.
    let mut tampered = receipt.clone();
    tampered["scene_revision"] = json!("rev-other-scene");
    let verdict = verify_receipt(&mut service, &session_id, &tampered);
    assert_eq!(verdict["valid"], json!(false), "{verdict}");
    assert_eq!(verdict["stale"], json!(true), "{verdict}");
    assert!(
        verdict["reason"]
            .as_str()
            .expect("stale reason")
            .contains("scene revision"),
        "{verdict}"
    );
    assert_eq!(verdict["declared_outcome"], json!("passed"), "{verdict}");
    assert_eq!(
        verdict["derived_validation"]["status"],
        json!("unverified"),
        "{verdict}"
    );

    // Moving the live session past the receipt (new inputs)
    // likewise invalidates the binding.
    service
        .dispatch_method(
            "runtime.step",
            &params(json!({ "session_id": session_id, "ticks": 1, "input": {"left": true} })),
        )
        .expect("moving step");
    let verdict = verify_receipt(&mut service, &session_id, &receipt);
    assert_eq!(verdict["valid"], json!(false), "{verdict}");
    assert_eq!(verdict["stale"], json!(true), "{verdict}");
    assert_eq!(
        verdict["derived_validation"]["status"],
        json!("unverified"),
        "{verdict}"
    );
}

/// TASK-648, AC1: repeating the same intention — fields
/// reordered, tick inputs spelled with every flag explicit,
/// defaults made explicit — under the original
/// `expected_revision` replays the stored receipt without
/// advancing anything. The revision precondition is not part
/// of the intention identity.
#[test]
fn task648_same_intention_reordered_replays_without_advancing() {
    let project = TempDir::new("648a");
    let dir = project.0.clone();
    write_scene(&dir);
    let mut service = RuntimeService::new(Some(dir));
    let session_id = launch(&mut service);

    let first = service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": 2, "input": {"right": true},
                "idempotency_key": "t648-ac1", "expected_revision": 0
            })),
        )
        .expect("first step");
    assert_eq!(first["receipt"]["action"], json!("runtime.step"), "{first}");
    assert_eq!(first["receipt"]["revision"], json!(1), "{first}");
    assert_eq!(first["snapshot"]["tick_count"], json!(2), "{first}");
    assert_ne!(
        first["receipt"]["idempotent_replay"],
        json!(true),
        "{first}"
    );

    // Same intention, scrambled field order (nested input
    // included), every flag explicit, original revision.
    let repeat = service
        .dispatch_method(
            "runtime.step",
            &params_in_order(vec![
                ("expected_revision", json!(0)),
                (
                    "input",
                    Value::Object(params_in_order(vec![
                        ("jump", json!(false)),
                        ("right", json!(true)),
                        ("left", json!(false)),
                    ])),
                ),
                ("idempotency_key", json!("t648-ac1")),
                ("session_id", json!(session_id)),
                ("ticks", json!(2)),
            ]),
        )
        .expect("reordered repeat replays");
    assert_eq!(
        repeat["receipt"]["idempotent_replay"],
        json!(true),
        "{repeat}"
    );
    assert_eq!(repeat["receipt"]["revision"], json!(1), "{repeat}");
    assert_eq!(repeat["snapshot"]["tick_count"], json!(2), "{repeat}");
    let after = inspect(&mut service, &session_id);
    assert_eq!(after["revision"], json!(1), "{after}");
    assert_eq!(after["tick_count"], json!(2), "{after}");
    assert_eq!(
        after["held_input"],
        json!({"left": false, "right": true, "jump": false}),
        "{after}"
    );

    // `runtime.input`: partial flags vs explicit flags, under
    // the original revision.
    let input_first = service
        .dispatch_method(
            "runtime.input",
            &params(json!({
                "session_id": session_id, "input": {"left": true},
                "idempotency_key": "t648-ac1-input", "expected_revision": 1
            })),
        )
        .expect("first input");
    assert_eq!(input_first["revision"], json!(2), "{input_first}");
    let input_repeat = service
        .dispatch_method(
            "runtime.input",
            &params_in_order(vec![
                (
                    "input",
                    Value::Object(params_in_order(vec![
                        ("right", json!(false)),
                        ("jump", json!(false)),
                        ("left", json!(true)),
                    ])),
                ),
                ("session_id", json!(session_id)),
                ("expected_revision", json!(1)),
                ("idempotency_key", json!("t648-ac1-input")),
            ]),
        )
        .expect("input repeat replays");
    assert_eq!(
        input_repeat["receipt"]["idempotent_replay"],
        json!(true),
        "{input_repeat}"
    );
    assert_eq!(
        input_repeat["receipt"]["revision"],
        json!(2),
        "{input_repeat}"
    );
    assert_eq!(input_repeat["left"], json!(true), "{input_repeat}");

    // Step defaults are normalized: omitted `ticks` is the same
    // intention as explicit `ticks: 1`.
    let default_first = service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "input": {"jump": true},
                "idempotency_key": "t648-ac1-default", "expected_revision": 2
            })),
        )
        .expect("default-ticks step");
    assert_eq!(default_first["revision"], json!(3), "{default_first}");
    assert_eq!(
        default_first["snapshot"]["tick_count"],
        json!(3),
        "{default_first}"
    );
    let default_repeat = service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "ticks": 1, "input": {"left": false, "right": false, "jump": true},
                "session_id": session_id, "expected_revision": 2,
                "idempotency_key": "t648-ac1-default"
            })),
        )
        .expect("explicit-default repeat replays");
    assert_eq!(
        default_repeat["receipt"]["idempotent_replay"],
        json!(true),
        "{default_repeat}"
    );
    assert_eq!(
        default_repeat["receipt"]["revision"],
        json!(3),
        "{default_repeat}"
    );
    let after = inspect(&mut service, &session_id);
    assert_eq!(after["revision"], json!(3), "{after}");
    assert_eq!(after["tick_count"], json!(3), "{after}");
    assert_eq!(
        after["held_input"],
        json!({"left": false, "right": false, "jump": true}),
        "{after}"
    );
}

/// TASK-648, AC2: reusing a confirmed key for another action
/// or another direction/argument set is an
/// `idempotency_conflict` that changes nothing — tick,
/// revision, held input and pause state all stay — and does
/// not poison the key: the original intention still replays
/// and a fresh key still executes.
#[test]
fn task648_key_reuse_other_action_or_direction_conflicts() {
    let project = TempDir::new("648b");
    let dir = project.0.clone();
    write_scene(&dir);
    let mut service = RuntimeService::new(Some(dir));
    let session_id = launch(&mut service);

    let first = service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": 1, "input": {"right": true},
                "idempotency_key": "t648-ac2", "expected_revision": 0
            })),
        )
        .expect("first step");
    assert_eq!(first["receipt"]["revision"], json!(1), "{first}");
    assert_eq!(first["snapshot"]["tick_count"], json!(1), "{first}");

    // Another direction, another tick count, and three other
    // actions (run with the very same ticks+input included):
    // every reuse of the key must conflict without mutating.
    for (method, body) in [
        (
            "runtime.step",
            json!({"session_id": session_id, "ticks": 1, "input": {"left": true},
                   "idempotency_key": "t648-ac2"}),
        ),
        (
            "runtime.step",
            json!({"session_id": session_id, "ticks": 2, "input": {"right": true},
                   "idempotency_key": "t648-ac2"}),
        ),
        (
            "runtime.run",
            json!({"session_id": session_id, "ticks": 1, "input": {"right": true},
                   "idempotency_key": "t648-ac2"}),
        ),
        (
            "runtime.input",
            json!({"session_id": session_id, "input": {"right": true},
                   "idempotency_key": "t648-ac2"}),
        ),
        (
            "runtime.pause",
            json!({"session_id": session_id, "paused": true,
                   "idempotency_key": "t648-ac2"}),
        ),
    ] {
        let err = expect_err(service.dispatch_method(method, &params(body)), method);
        assert_eq!(
            err["code"],
            json!("idempotency_conflict"),
            "{method}: {err}"
        );
        assert_eq!(err["idempotency_key"], json!("t648-ac2"), "{method}: {err}");
        assert_eq!(
            err["stored_action"],
            json!("runtime.step"),
            "{method}: {err}"
        );
        assert_eq!(err["requested_action"], json!(method), "{method}: {err}");
        let now = inspect(&mut service, &session_id);
        assert_eq!(now["tick_count"], json!(1), "{method}: {now}");
        assert_eq!(now["revision"], json!(1), "{method}: {now}");
        assert_eq!(
            now["held_input"],
            json!({"left": false, "right": true, "jump": false}),
            "{method}: {now}"
        );
        assert_eq!(now["paused"], json!(false), "{method}: {now}");
    }

    // The key is not poisoned: the original intention still
    // replays, and a fresh key still executes normally.
    let replay = service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": 1, "input": {"right": true},
                "idempotency_key": "t648-ac2", "expected_revision": 0
            })),
        )
        .expect("original intention still replays");
    assert_eq!(
        replay["receipt"]["idempotent_replay"],
        json!(true),
        "{replay}"
    );
    assert_eq!(replay["receipt"]["revision"], json!(1), "{replay}");
    assert_eq!(replay["snapshot"]["tick_count"], json!(1), "{replay}");

    let fresh = service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": 1, "input": {"right": true},
                "idempotency_key": "t648-ac2-fresh", "expected_revision": 1
            })),
        )
        .expect("fresh key executes");
    assert_eq!(fresh["revision"], json!(2), "{fresh}");
    assert_eq!(fresh["snapshot"]["tick_count"], json!(2), "{fresh}");
}

/// TASK-648, AC2: the key cache is per-session — a second
/// session may use the same key for a different intention and
/// executes it; conflicts stay inside the session that owns
/// the key and change neither session.
#[test]
fn task648_same_key_independent_per_session() {
    let project = TempDir::new("648c");
    let dir = project.0.clone();
    write_scene(&dir);
    let mut service = RuntimeService::new(Some(dir));
    let first_id = launch(&mut service);
    let second_id = launch(&mut service);
    assert_ne!(first_id, second_id);

    let first = service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": first_id, "ticks": 1, "input": {"right": true},
                "idempotency_key": "t648-shared", "expected_revision": 0
            })),
        )
        .expect("first session step");
    assert_eq!(first["receipt"]["revision"], json!(1), "{first}");

    // Same key, different intention, OTHER session: executes.
    let second = service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": second_id, "ticks": 1, "input": {"left": true},
                "idempotency_key": "t648-shared", "expected_revision": 0
            })),
        )
        .expect("second session may reuse the key");
    assert_eq!(second["receipt"]["revision"], json!(1), "{second}");
    assert_ne!(
        second["receipt"]["idempotent_replay"],
        json!(true),
        "second session executes under the shared key: {second}"
    );
    assert_eq!(second["snapshot"]["tick_count"], json!(1), "{second}");
    assert_eq!(
        second["snapshot"]["held_input"],
        json!({"left": true, "right": false, "jump": false}),
        "{second}"
    );

    // The second session replays its OWN intention under the key.
    let second_replay = service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": second_id, "ticks": 1,
                "input": {"jump": false, "left": true, "right": false},
                "idempotency_key": "t648-shared", "expected_revision": 0
            })),
        )
        .expect("second session replays its intention");
    assert_eq!(
        second_replay["receipt"]["idempotent_replay"],
        json!(true),
        "{second_replay}"
    );
    assert_eq!(
        second_replay["snapshot"]["tick_count"],
        json!(1),
        "{second_replay}"
    );

    // The first session still conflicts on the other direction,
    // and the second still conflicts on another action; neither
    // session changes.
    let err = expect_err(
        service.dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": first_id, "ticks": 1, "input": {"left": true},
                "idempotency_key": "t648-shared"
            })),
        ),
        "first session reused key with other direction",
    );
    assert_eq!(err["code"], json!("idempotency_conflict"), "{err}");
    let err = expect_err(
        service.dispatch_method(
            "runtime.input",
            &params(json!({
                "session_id": second_id, "input": {"right": true},
                "idempotency_key": "t648-shared"
            })),
        ),
        "second session reused key for other action",
    );
    assert_eq!(err["code"], json!("idempotency_conflict"), "{err}");
    assert_eq!(err["stored_action"], json!("runtime.step"), "{err}");
    assert_eq!(err["requested_action"], json!("runtime.input"), "{err}");

    let first_now = inspect(&mut service, &first_id);
    assert_eq!(first_now["tick_count"], json!(1), "{first_now}");
    assert_eq!(first_now["revision"], json!(1), "{first_now}");
    assert_eq!(
        first_now["held_input"],
        json!({"left": false, "right": true, "jump": false}),
        "{first_now}"
    );
    let second_now = inspect(&mut service, &second_id);
    assert_eq!(second_now["tick_count"], json!(1), "{second_now}");
    assert_eq!(second_now["revision"], json!(1), "{second_now}");
    assert_eq!(
        second_now["held_input"],
        json!({"left": true, "right": false, "jump": false}),
        "{second_now}"
    );
    assert_eq!(second_now["paused"], json!(false), "{second_now}");
}

/// TASK-648 (batch surface): a batch key replays the same ops
/// (reordered, explicit flags) without re-executing, and the
/// same key with other ops — or for a single step — conflicts
/// without changing the session.
#[test]
fn task648_batch_key_reuse_conflicts_and_replay() {
    let project = TempDir::new("648d");
    let dir = project.0.clone();
    write_scene(&dir);
    let mut service = RuntimeService::new(Some(dir));
    let session_id = launch(&mut service);

    let batch = service
        .dispatch_method(
            "runtime.batch",
            &params(json!({
                "session_id": session_id,
                "idempotency_key": "t648-batch",
                "expected_revision": 0,
                "ops": [
                    { "method": "runtime.step",
                      "params": { "ticks": 1, "input": {"right": true} } },
                    { "method": "runtime.pause", "params": { "paused": true } }
                ]
            })),
        )
        .expect("batch");
    assert_eq!(
        batch["receipt"]["action"],
        json!("runtime.batch"),
        "{batch}"
    );
    assert_eq!(batch["receipt"]["revision"], json!(2), "{batch}");
    assert_eq!(batch["ops_executed"], json!(2), "{batch}");

    // Same ops, scrambled field order and explicit input flags,
    // original revision: replay, nothing re-executes (the step
    // sub-op would now be paused-rejected if it ran again).
    let replay = service
        .dispatch_method(
            "runtime.batch",
            &params(json!({
                "ops": [
                    { "params": { "input": {"jump": false, "right": true, "left": false},
                                  "ticks": 1 },
                      "method": "runtime.step" },
                    { "params": { "paused": true }, "method": "runtime.pause" }
                ],
                "expected_revision": 0,
                "session_id": session_id,
                "idempotency_key": "t648-batch"
            })),
        )
        .expect("batch replay");
    assert_eq!(
        replay["receipt"]["idempotent_replay"],
        json!(true),
        "{replay}"
    );
    assert_eq!(replay["receipt"]["revision"], json!(2), "{replay}");
    assert_eq!(replay["ops_executed"], json!(2), "{replay}");
    assert_eq!(
        replay["results"].as_array().expect("results").len(),
        2,
        "{replay}"
    );
    let now = inspect(&mut service, &session_id);
    assert_eq!(now["revision"], json!(2), "{now}");
    assert_eq!(now["tick_count"], json!(1), "{now}");
    assert_eq!(now["paused"], json!(true), "{now}");

    // Other ops under the batch key: conflict, nothing changes.
    let err = expect_err(
        service.dispatch_method(
            "runtime.batch",
            &params(json!({
                "session_id": session_id,
                "idempotency_key": "t648-batch",
                "ops": [
                    { "method": "runtime.step",
                      "params": { "ticks": 1, "input": {"left": true} } }
                ]
            })),
        ),
        "batch key reused with other ops",
    );
    assert_eq!(err["code"], json!("idempotency_conflict"), "{err}");
    assert_eq!(err["stored_action"], json!("runtime.batch"), "{err}");
    assert_eq!(err["requested_action"], json!("runtime.batch"), "{err}");

    // And the batch key for a single step: also a conflict
    // (the guard wins over the paused rejection).
    let err = expect_err(
        service.dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": 1, "input": {"right": true},
                "idempotency_key": "t648-batch"
            })),
        ),
        "batch key reused for a step",
    );
    assert_eq!(err["code"], json!("idempotency_conflict"), "{err}");
    assert_eq!(err["requested_action"], json!("runtime.step"), "{err}");

    let now = inspect(&mut service, &session_id);
    assert_eq!(now["revision"], json!(2), "{now}");
    assert_eq!(now["tick_count"], json!(1), "{now}");
    assert_eq!(now["paused"], json!(true), "{now}");
    assert_eq!(
        now["held_input"],
        json!({"left": false, "right": true, "jump": false}),
        "{now}"
    );
}

/// TASK-652, AC1: omitting `input` keeps the held control and
/// sending an empty object releases it, in both `runtime.step`
/// and `runtime.run` (a ticked body and the zero-tick bodies);
/// `null` reads as omitted. Absent and empty stay distinct
/// intentions under an idempotency key (TASK-648 fingerprint
/// over the same decoded request).
#[test]
fn task652_absent_input_keeps_held_empty_object_releases_in_step_and_run() {
    let project = TempDir::new("652a");
    let dir = project.0.clone();
    write_scene(&dir);
    let mut service = RuntimeService::new(Some(dir));
    let session_id = launch(&mut service);

    // Hold `right` with one ticked step.
    let stepped = service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": 1, "input": {"right": true}
            })),
        )
        .expect("step holds right");
    assert_eq!(stepped["revision"], json!(1), "{stepped}");
    assert_eq!(
        stepped["snapshot"]["held_input"],
        json!({"left": false, "right": true, "jump": false}),
        "{stepped}"
    );

    // AC1 (step): omitted input keeps the held control.
    let stepped = service
        .dispatch_method(
            "runtime.step",
            &params(json!({ "session_id": session_id, "ticks": 1 })),
        )
        .expect("step without input keeps held");
    assert_eq!(stepped["revision"], json!(2), "{stepped}");
    assert_eq!(stepped["snapshot"]["tick_count"], json!(2), "{stepped}");
    assert_eq!(
        stepped["snapshot"]["held_input"],
        json!({"left": false, "right": true, "jump": false}),
        "omitted input must keep held: {stepped}"
    );

    // AC1 (step): an empty object releases every key.
    let stepped = service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": 1, "input": {}
            })),
        )
        .expect("step with empty input releases held");
    assert_eq!(stepped["revision"], json!(3), "{stepped}");
    assert_eq!(stepped["snapshot"]["tick_count"], json!(3), "{stepped}");
    assert_eq!(
        stepped["snapshot"]["held_input"],
        json!({"left": false, "right": false, "jump": false}),
        "empty object must release held: {stepped}"
    );

    // Hold `jump` with one ticked run.
    let ran = service
        .dispatch_method(
            "runtime.run",
            &params(json!({
                "session_id": session_id, "ticks": 1, "input": {"jump": true}
            })),
        )
        .expect("run holds jump");
    assert_eq!(ran["revision"], json!(4), "{ran}");
    assert_eq!(
        ran["snapshot"]["held_input"],
        json!({"left": false, "right": false, "jump": true}),
        "{ran}"
    );

    // AC1 (run): omitted input keeps the held control.
    let ran = service
        .dispatch_method(
            "runtime.run",
            &params(json!({ "session_id": session_id, "ticks": 1 })),
        )
        .expect("run without input keeps held");
    assert_eq!(ran["revision"], json!(5), "{ran}");
    assert_eq!(ran["snapshot"]["tick_count"], json!(5), "{ran}");
    assert_eq!(
        ran["snapshot"]["held_input"],
        json!({"left": false, "right": false, "jump": true}),
        "omitted input must keep held: {ran}"
    );

    // AC1 (run): an empty object releases every key.
    let ran = service
        .dispatch_method(
            "runtime.run",
            &params(json!({
                "session_id": session_id, "ticks": 1, "input": {}
            })),
        )
        .expect("run with empty input releases held");
    assert_eq!(ran["revision"], json!(6), "{ran}");
    assert_eq!(ran["snapshot"]["tick_count"], json!(6), "{ran}");
    assert_eq!(
        ran["snapshot"]["held_input"],
        json!({"left": false, "right": false, "jump": false}),
        "empty object must release held: {ran}"
    );

    // Zero-tick bodies: a null input is the omitted input (keeps
    // held, no change, no bump); an empty object still releases
    // and versions that change exactly once (TASK-647 policy).
    let stepped = service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": 0, "input": {"left": true}
            })),
        )
        .expect("zero-tick step holds left");
    assert_eq!(stepped["revision"], json!(7), "{stepped}");
    let stepped = service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": 0, "input": null
            })),
        )
        .expect("zero-tick step with null input");
    assert_eq!(stepped["revision"], json!(7), "{stepped}");
    assert_eq!(
        stepped["snapshot"]["held_input"],
        json!({"left": true, "right": false, "jump": false}),
        "null input must keep held: {stepped}"
    );
    let stepped = service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": 0, "input": {}
            })),
        )
        .expect("zero-tick step with empty input");
    assert_eq!(stepped["revision"], json!(8), "{stepped}");
    assert_eq!(
        stepped["snapshot"]["held_input"],
        json!({"left": false, "right": false, "jump": false}),
        "{stepped}"
    );
    let ran = service
        .dispatch_method(
            "runtime.run",
            &params(json!({
                "session_id": session_id, "ticks": 0, "input": {"right": true}
            })),
        )
        .expect("zero-tick run holds right");
    assert_eq!(ran["revision"], json!(9), "{ran}");
    let ran = service
        .dispatch_method(
            "runtime.run",
            &params(json!({ "session_id": session_id, "ticks": 0 })),
        )
        .expect("zero-tick run without input");
    assert_eq!(ran["revision"], json!(9), "{ran}");
    assert_eq!(
        ran["snapshot"]["held_input"],
        json!({"left": false, "right": true, "jump": false}),
        "omitted input must keep held: {ran}"
    );
    let ran = service
        .dispatch_method(
            "runtime.run",
            &params(json!({
                "session_id": session_id, "ticks": 0, "input": {}
            })),
        )
        .expect("zero-tick run with empty input");
    assert_eq!(ran["revision"], json!(10), "{ran}");
    assert_eq!(
        ran["snapshot"]["held_input"],
        json!({"left": false, "right": false, "jump": false}),
        "{ran}"
    );

    // Absent vs empty stay distinct intentions: a keyed omitted
    // input replays only itself; the same key with `{}` is
    // another intention and conflicts without mutating.
    let keyed = json!({
        "session_id": session_id, "ticks": 1, "idempotency_key": "t652-absent"
    });
    let first = service
        .dispatch_method("runtime.step", &params(keyed.clone()))
        .expect("keyed step without input");
    assert_eq!(first["revision"], json!(11), "{first}");
    assert_eq!(first["snapshot"]["tick_count"], json!(7), "{first}");
    let replay = service
        .dispatch_method("runtime.step", &params(keyed))
        .expect("keyed omitted input replays");
    assert_eq!(
        replay["receipt"]["idempotent_replay"],
        json!(true),
        "{replay}"
    );
    assert_eq!(replay["receipt"]["revision"], json!(11), "{replay}");
    let err = expect_err(
        service.dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": 1, "input": {},
                "idempotency_key": "t652-absent"
            })),
        ),
        "same key with empty input",
    );
    assert_eq!(err["code"], json!("idempotency_conflict"), "{err}");
    let after = inspect(&mut service, &session_id);
    assert_eq!(after["revision"], json!(11), "{after}");
    assert_eq!(after["tick_count"], json!(7), "{after}");
    assert_eq!(
        after["held_input"],
        json!({"left": false, "right": false, "jump": false}),
        "{after}"
    );
}

/// TASK-652, AC2: an invalid boolean or an excess of ticks in
/// either method is `invalid_input` and conserves tick count,
/// revision and held input. The TASK-647/648 precedence over a
/// malformed input is preserved: a stale revision or a stored
/// idempotency key still wins and mutates nothing.
#[test]
fn task652_invalid_bool_or_excess_ticks_conserve_state_and_revision() {
    let project = TempDir::new("652b");
    let dir = project.0.clone();
    write_scene(&dir);
    let mut service = RuntimeService::new(Some(dir));
    let session_id = launch(&mut service);

    service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": 1, "input": {"right": true}
            })),
        )
        .expect("step holds right");
    let held_right = json!({"left": false, "right": true, "jump": false});

    // AC2: invalid booleans (step and run alike) reject with
    // `invalid_input` before any tick or confirmation.
    for (method, body) in [
        (
            "runtime.step",
            json!({"session_id": session_id, "ticks": 1, "input": {"right": "yes"}}),
        ),
        (
            "runtime.run",
            json!({"session_id": session_id, "ticks": 2, "input": {"jump": 1}}),
        ),
        (
            "runtime.step",
            json!({"session_id": session_id, "ticks": 1, "input": true}),
        ),
    ] {
        let err = expect_err(service.dispatch_method(method, &params(body)), method);
        assert_eq!(err["code"], json!("invalid_input"), "{method}: {err}");
        let now = inspect(&mut service, &session_id);
        assert_eq!(now["tick_count"], json!(1), "{method}: {now}");
        assert_eq!(now["revision"], json!(1), "{method}: {now}");
        assert_eq!(now["held_input"], held_right, "{method}: {now}");
    }

    // AC2: excess ticks per operation reject with
    // `invalid_input`, as do a negative count and (for run) a
    // missing one; nothing changes.
    for (method, body, fragment) in [
        (
            "runtime.step",
            json!({"session_id": session_id, "ticks": 100_001}),
            "step cap",
        ),
        (
            "runtime.run",
            json!({"session_id": session_id, "ticks": 100_000_001}),
            "run cap",
        ),
        (
            "runtime.step",
            json!({"session_id": session_id, "ticks": -1}),
            "non-negative integer",
        ),
        (
            "runtime.run",
            json!({"session_id": session_id, "input": {"left": true}}),
            "ticks` is required",
        ),
    ] {
        let err = expect_err(service.dispatch_method(method, &params(body)), method);
        assert_eq!(err["code"], json!("invalid_input"), "{method}: {err}");
        assert!(
            err["message"]
                .as_str()
                .expect("error message")
                .contains(fragment),
            "{method}: {err}"
        );
        let now = inspect(&mut service, &session_id);
        assert_eq!(now["tick_count"], json!(1), "{method}: {now}");
        assert_eq!(now["revision"], json!(1), "{method}: {now}");
        assert_eq!(now["held_input"], held_right, "{method}: {now}");
    }

    // Precedence preserved (TASK-647): a stale revision still
    // wins over a malformed input and touches nothing.
    let err = expect_err(
        service.dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": 1, "input": {"left": "no"},
                "expected_revision": 999
            })),
        ),
        "stale step with invalid boolean",
    );
    assert_eq!(err["code"], json!("revision_conflict"), "{err}");
    assert_eq!(err["actual_revision"], json!(1), "{err}");
    let now = inspect(&mut service, &session_id);
    assert_eq!(now["revision"], json!(1), "{now}");
    assert_eq!(now["held_input"], held_right, "{now}");

    // Precedence preserved (TASK-648): an unparsable reuse of a
    // stored key conflicts instead of executing or degrading to
    // a plain validation error; the original intention still
    // replays afterwards.
    let keyed = json!({
        "session_id": session_id, "ticks": 1, "input": {"left": true},
        "idempotency_key": "t652-prec", "expected_revision": 1
    });
    let first = service
        .dispatch_method("runtime.step", &params(keyed.clone()))
        .expect("keyed step holds left");
    assert_eq!(first["revision"], json!(2), "{first}");
    let err = expect_err(
        service.dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": 1, "input": {"left": "no"},
                "idempotency_key": "t652-prec"
            })),
        ),
        "stored key with invalid boolean",
    );
    assert_eq!(err["code"], json!("idempotency_conflict"), "{err}");
    let now = inspect(&mut service, &session_id);
    assert_eq!(now["tick_count"], json!(2), "{now}");
    assert_eq!(now["revision"], json!(2), "{now}");
    assert_eq!(
        now["held_input"],
        json!({"left": true, "right": false, "jump": false}),
        "{now}"
    );
    let replay = service
        .dispatch_method("runtime.step", &params(keyed))
        .expect("original intention still replays");
    assert_eq!(
        replay["receipt"]["idempotent_replay"],
        json!(true),
        "{replay}"
    );
    assert_eq!(replay["receipt"]["revision"], json!(2), "{replay}");
}

/// TASK-653, AC1: reading is separated from execution. Two
/// back-to-back inspections observe the same inputs (hash and
/// held control), tick count and revision, while the
/// dispatcher-owned `call_cost` advances by exactly the one
/// successful dispatch each inspection represents (reported
/// before its own increment, TASK-628 semantics).
#[test]
fn task653_two_inspections_observe_same_state_with_expected_call_accounting() {
    let project = TempDir::new("653a");
    let dir = project.0.clone();
    write_scene(&dir);
    let mut service = RuntimeService::new(Some(dir));
    let session_id = launch(&mut service);

    // One confirmed advance: 2 ticks holding `right` (revision 1;
    // launch itself is not counted — it names no session).
    service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": 2, "input": {"right": true}
            })),
        )
        .expect("step");

    let first = inspect(&mut service, &session_id);
    let second = inspect(&mut service, &session_id);
    for field in [
        "inputs_hash",
        "tick_count",
        "revision",
        "held_input",
        "entities",
    ] {
        assert_eq!(
            first[field], second[field],
            "inspections must agree on `{field}`: {first} vs {second}"
        );
    }
    assert_eq!(first["tick_count"], json!(2), "{first}");
    assert_eq!(first["revision"], json!(1), "{first}");
    assert_eq!(
        first["held_input"],
        json!({"left": false, "right": true, "jump": false}),
        "{first}"
    );
    // Transport accounting lives in the dispatcher: the step
    // counted once (2 ticks); each inspection is counted after
    // its snapshot, so successive snapshots see calls 1, 2, ...
    // with ticks_executed unchanged (reading executes no tick).
    assert_eq!(first["call_cost"]["calls"], json!(1), "{first}");
    assert_eq!(first["call_cost"]["ticks_executed"], json!(2), "{first}");
    assert_eq!(second["call_cost"]["calls"], json!(2), "{second}");
    assert_eq!(second["call_cost"]["ticks_executed"], json!(2), "{second}");
    let third = inspect(&mut service, &session_id);
    assert_eq!(third["call_cost"]["calls"], json!(3), "{third}");
    assert_eq!(third["inputs_hash"], first["inputs_hash"], "{third}");
    assert_eq!(third["tick_count"], json!(2), "{third}");
    assert_eq!(third["revision"], json!(1), "{third}");
}

/// TASK-653, AC2: an unknown session id on the read-only path
/// keeps the existing `not_found` diagnosis and creates no
/// session — a repeat misses identically, the next launch
/// still gets the first id, and a failed inspection counts
/// nothing against a live session.
#[test]
fn task653_unknown_id_keeps_diagnosis_and_creates_no_session() {
    let project = TempDir::new("653b");
    let dir = project.0.clone();
    write_scene(&dir);
    let mut service = RuntimeService::new(Some(dir));

    for _ in 0..2 {
        let err = expect_err(
            service.dispatch_method(
                "runtime.inspect",
                &params(json!({ "session_id": "runtime-999" })),
            ),
            "inspect unknown session",
        );
        assert_eq!(err["code"], json!("not_found"), "{err}");
        assert_eq!(
            err["message"],
            json!("runtime session not found: runtime-999"),
            "{err}"
        );
    }
    // No session was created and no id was consumed: the first
    // launch is still `runtime-1`, at tick/revision zero.
    let session_id = launch(&mut service);
    assert_eq!(session_id, "runtime-1");
    let fresh = inspect(&mut service, &session_id);
    assert_eq!(fresh["tick_count"], json!(0), "{fresh}");
    assert_eq!(fresh["revision"], json!(0), "{fresh}");
    assert_eq!(fresh["call_cost"]["calls"], json!(0), "{fresh}");

    // A failed inspection of an unknown id neither creates that
    // session nor counts against the live one.
    let err = expect_err(
        service.dispatch_method(
            "runtime.inspect",
            &params(json!({ "session_id": "runtime-999" })),
        ),
        "inspect unknown session beside a live one",
    );
    assert_eq!(err["code"], json!("not_found"), "{err}");
    let after = inspect(&mut service, &session_id);
    assert_eq!(after["tick_count"], json!(0), "{after}");
    assert_eq!(after["revision"], json!(0), "{after}");
    // Only the two successful inspections of runtime-1 counted.
    assert_eq!(after["call_cost"]["calls"], json!(1), "{after}");
    assert_eq!(launch(&mut service), "runtime-2");
}

/// TASK-654, AC1: 3600 summarized unitary advances visit zero
/// fingerprint entries in total (the full route walks
/// 1 + 2 + … + 3600 = 6481800, TASK-651 baseline), and the final
/// full receipt over the same tape coincides with the complete
/// route — `inputs_hash` of the constant TASK-651 script.
#[test]
fn task654_summarized_unitary_advances_visit_zero_entries_and_final_receipt_matches_full() {
    let project = TempDir::new("654a");
    let dir = project.0.clone();
    write_scene(&dir);
    let mut service = RuntimeService::new(Some(dir));
    let session_id = launch(&mut service);

    let tape = script_651(3600);
    let mut visited_total: u64 = 0;
    for (index, input) in tape.iter().enumerate() {
        let stepped = service
            .dispatch_method(
                "runtime.step",
                &params(json!({
                    "session_id": session_id, "ticks": 1,
                    "input": tick_json(input), "summary": true
                })),
            )
            .expect("summarized unitary step");
        let snapshot = &stepped["snapshot"];
        assert_eq!(snapshot["inputs_hash"], Value::Null, "step {index}: {snapshot}");
        assert_eq!(
            snapshot["inputs_hash_verified"],
            json!(false),
            "step {index}: {snapshot}"
        );
        let visited = snapshot["inputs_hash_entries_visited"]
            .as_u64()
            .expect("entries visited counter");
        assert_eq!(visited, 0, "step {index}: {snapshot}");
        visited_total += visited;
        assert_eq!(
            snapshot["tick_count"].as_u64(),
            Some(index as u64 + 1),
            "step {index}: {snapshot}"
        );
    }
    assert_eq!(visited_total, 0, "summarized advances visit no entries");

    // The complete route over the same tape: fresh full
    // fingerprint, visited count and receipt all agree with the
    // TASK-651 closure tuple for this exact script.
    let full = inspect(&mut service, &session_id);
    let expected = inputs_hash(&tape);
    assert_eq!(
        expected, "f360395028c6a1e9b05dd3309af9c021f08826771b77732892cc73aad876cfc8",
        "constant script drifted from the TASK-651 case"
    );
    assert_eq!(full["inputs_hash"].as_str(), Some(expected.as_str()), "{full}");
    assert_eq!(full["inputs_hash_verified"], json!(true), "{full}");
    assert_eq!(full["inputs_hash_entries_visited"], json!(3600), "{full}");
    assert_eq!(full["tick_count"], json!(3600), "{full}");
    assert_eq!(full["revision"], json!(3600), "{full}");
    let receipt = service
        .dispatch_method(
            "runtime.receipt",
            &params(json!({ "session_id": session_id, "outcome": "passed" })),
        )
        .expect("receipt");
    assert_eq!(receipt["inputs_hash"].as_str(), Some(expected.as_str()), "{receipt}");
    assert_eq!(receipt["ticks_executed"], json!(3600), "{receipt}");
}

/// TASK-654, AC2: after the last input changes, the full
/// evidence changes with it — and no summary along the way
/// (before or after a full computation) ever returns the old
/// fingerprint or presents one as verified.
#[test]
fn task654_summary_never_returns_stale_or_verified_fingerprint_after_last_input_change() {
    let project = TempDir::new("654b");
    let dir = project.0.clone();
    write_scene(&dir);
    let mut service = RuntimeService::new(Some(dir));

    let none = TickInput { left: false, right: false, jump: false };
    let right = TickInput { left: false, right: true, jump: false };
    let jump = TickInput { left: false, right: false, jump: true };
    let left = TickInput { left: true, right: false, jump: false };
    let base = vec![right, none, jump, right];
    let mut mutated = base.clone();
    *mutated.last_mut().expect("non-empty tape") = left;
    let hash_base = inputs_hash(&base);
    let hash_mutated = inputs_hash(&mutated);
    assert_ne!(hash_base, hash_mutated);

    let drive_summary = |service: &mut RuntimeService, tape: &[TickInput]| {
        let session_id = launch(service);
        let mut last_summary = Value::Null;
        for input in tape {
            let stepped = service
                .dispatch_method(
                    "runtime.step",
                    &params(json!({
                        "session_id": session_id, "ticks": 1,
                        "input": tick_json(input), "summary": true
                    })),
                )
                .expect("summarized step");
            last_summary = stepped["snapshot"].clone();
            assert_eq!(last_summary["inputs_hash"], Value::Null, "{last_summary}");
            assert_eq!(last_summary["inputs_hash_verified"], json!(false), "{last_summary}");
            assert_eq!(last_summary["inputs_hash_entries_visited"], json!(0), "{last_summary}");
        }
        (session_id, last_summary)
    };

    // Session A over the base tape.
    let (session_a, summary_a) = drive_summary(&mut service, &base);
    let wire_a = serde_json::to_string(&summary_a).expect("summary serializes");
    assert!(!wire_a.contains(&hash_base), "summary leaked a fingerprint: {wire_a}");
    let full_a = inspect(&mut service, &session_a);
    assert_eq!(full_a["inputs_hash"].as_str(), Some(hash_base.as_str()), "{full_a}");

    // A summary taken AFTER the full computation must not echo
    // the hash that was just computed (no cached fingerprint).
    let summary_after_full = service
        .dispatch_method(
            "runtime.inspect",
            &params(json!({ "session_id": session_a, "summary": true })),
        )
        .expect("summary inspect after full");
    assert_eq!(summary_after_full["inputs_hash"], Value::Null, "{summary_after_full}");
    assert_eq!(summary_after_full["inputs_hash_verified"], json!(false), "{summary_after_full}");
    assert_eq!(summary_after_full["inputs_hash_entries_visited"], json!(0), "{summary_after_full}");
    let wire_after = serde_json::to_string(&summary_after_full).expect("summary serializes");
    assert!(!wire_after.contains(&hash_base), "stale fingerprint leaked: {wire_after}");
    // State other than the fingerprint stays current.
    assert_eq!(summary_after_full["tick_count"], full_a["tick_count"], "{summary_after_full}");
    assert_eq!(summary_after_full["revision"], full_a["revision"], "{summary_after_full}");

    // Session B: same tape with the last input changed. Its
    // summaries carry neither hash; its full evidence differs.
    let (session_b, summary_b) = drive_summary(&mut service, &mutated);
    let wire_b = serde_json::to_string(&summary_b).expect("summary serializes");
    assert!(!wire_b.contains(&hash_base), "old fingerprint leaked: {wire_b}");
    assert!(!wire_b.contains(&hash_mutated), "summary presented a fingerprint: {wire_b}");
    let full_b = inspect(&mut service, &session_b);
    assert_eq!(full_b["inputs_hash"].as_str(), Some(hash_mutated.as_str()), "{full_b}");
    assert_ne!(full_b["inputs_hash"], full_a["inputs_hash"], "{full_b} vs {full_a}");
    let receipt_b = service
        .dispatch_method(
            "runtime.receipt",
            &params(json!({ "session_id": session_b, "outcome": "passed" })),
        )
        .expect("receipt B");
    assert_eq!(receipt_b["inputs_hash"].as_str(), Some(hash_mutated.as_str()), "{receipt_b}");

    // Appending the changed input on session A (summary mode)
    // changes its full evidence too — summaries never mask it.
    let flipped = TickInput { left: true, right: false, jump: false };
    let appended = service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_a, "ticks": 1,
                "input": tick_json(&flipped), "summary": true
            })),
        )
        .expect("append summary step");
    assert_eq!(appended["snapshot"]["inputs_hash"], Value::Null, "{appended}");
    let mut extended = base.clone();
    extended.push(flipped);
    let full_a2 = inspect(&mut service, &session_a);
    assert_eq!(full_a2["inputs_hash"].as_str(), Some(inputs_hash(&extended).as_str()), "{full_a2}");
    assert_ne!(full_a2["inputs_hash"], full_a["inputs_hash"], "{full_a2} vs {full_a}");
}

/// TASK-654: the default response keeps the freshly computed
/// full fingerprint (absent flag and explicit `false` alike),
/// only `summary: true` omits it — on step, run, inspect and
/// batch step sub-operations — while `runtime.tape` batches
/// keep the full snapshot. A non-boolean flag is
/// `invalid_input` and mutates nothing.
#[test]
fn task654_default_response_keeps_full_fingerprint_and_summary_flag_is_validated() {
    let project = TempDir::new("654c");
    let dir = project.0.clone();
    write_scene(&dir);
    let mut service = RuntimeService::new(Some(dir));
    let session_id = launch(&mut service);

    let right = TickInput { left: false, right: true, jump: false };
    let jump = TickInput { left: false, right: false, jump: true };
    let mut tape: Vec<TickInput> = Vec::new();

    // Default (flag absent): full fingerprint, visited = ticks.
    tape.push(right);
    let stepped = service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": 1, "input": tick_json(&right)
            })),
        )
        .expect("default step");
    assert_eq!(
        stepped["snapshot"]["inputs_hash"].as_str(),
        Some(inputs_hash(&tape).as_str()),
        "{stepped}"
    );
    assert_eq!(stepped["snapshot"]["inputs_hash_verified"], json!(true), "{stepped}");
    assert_eq!(stepped["snapshot"]["inputs_hash_entries_visited"], json!(1), "{stepped}");

    // Explicit `summary: false` is the same full response.
    tape.push(right);
    let stepped = service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": 1,
                "input": tick_json(&right), "summary": false
            })),
        )
        .expect("explicit-full step");
    assert_eq!(
        stepped["snapshot"]["inputs_hash"].as_str(),
        Some(inputs_hash(&tape).as_str()),
        "{stepped}"
    );
    assert_eq!(stepped["snapshot"]["inputs_hash_entries_visited"], json!(2), "{stepped}");

    // `summary: true` on step: fingerprint omitted, state current.
    tape.push(jump);
    let stepped = service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": 1,
                "input": tick_json(&jump), "summary": true
            })),
        )
        .expect("summary step");
    assert_eq!(stepped["snapshot"]["inputs_hash"], Value::Null, "{stepped}");
    assert_eq!(stepped["snapshot"]["inputs_hash_verified"], json!(false), "{stepped}");
    assert_eq!(stepped["snapshot"]["inputs_hash_entries_visited"], json!(0), "{stepped}");
    assert_eq!(stepped["snapshot"]["tick_count"], json!(3), "{stepped}");
    assert_eq!(stepped["snapshot"]["revision"], json!(3), "{stepped}");

    // `summary: true` on run shares the advance snapshot.
    tape.push(jump);
    let ran = service
        .dispatch_method(
            "runtime.run",
            &params(json!({
                "session_id": session_id, "ticks": 1, "summary": true
            })),
        )
        .expect("summary run");
    assert_eq!(ran["ticks_executed"], json!(1), "{ran}");
    assert_eq!(ran["snapshot"]["inputs_hash"], Value::Null, "{ran}");
    assert_eq!(ran["snapshot"]["inputs_hash_entries_visited"], json!(0), "{ran}");

    // Inspect: summary omits, default computes — same tick/revision.
    let summary_inspect = service
        .dispatch_method(
            "runtime.inspect",
            &params(json!({ "session_id": session_id, "summary": true })),
        )
        .expect("summary inspect");
    assert_eq!(summary_inspect["inputs_hash"], Value::Null, "{summary_inspect}");
    let full_inspect = inspect(&mut service, &session_id);
    assert_eq!(
        full_inspect["inputs_hash"].as_str(),
        Some(inputs_hash(&tape).as_str()),
        "{full_inspect}"
    );
    assert_eq!(full_inspect["inputs_hash_entries_visited"], json!(4), "{full_inspect}");
    assert_eq!(summary_inspect["tick_count"], full_inspect["tick_count"]);
    assert_eq!(summary_inspect["revision"], full_inspect["revision"]);

    // A batch step sub-operation can opt into the summary too.
    tape.push(right);
    let batched = service
        .dispatch_method(
            "runtime.batch",
            &params(json!({
                "session_id": session_id,
                "ops": [{
                    "method": "runtime.step",
                    "params": {"ticks": 1, "input": tick_json(&right), "summary": true}
                }]
            })),
        )
        .expect("batch with summary step");
    let sub = &batched["results"][0]["result"]["snapshot"];
    assert_eq!(sub["inputs_hash"], Value::Null, "{batched}");
    assert_eq!(sub["inputs_hash_entries_visited"], json!(0), "{batched}");

    // `runtime.tape` keeps the full snapshot (batch route).
    tape.push(right);
    let taped = service
        .dispatch_method(
            "runtime.tape",
            &params(json!({
                "session_id": session_id, "tape": [tick_json(&right)]
            })),
        )
        .expect("tape");
    assert_eq!(
        taped["snapshot"]["inputs_hash"].as_str(),
        Some(inputs_hash(&tape).as_str()),
        "{taped}"
    );
    assert_eq!(taped["snapshot"]["inputs_hash_verified"], json!(true), "{taped}");
    assert_eq!(taped["snapshot"]["inputs_hash_entries_visited"], json!(6), "{taped}");

    // A non-boolean flag is rejected before mutating anything.
    let before = inspect(&mut service, &session_id);
    for (method, body) in [
        (
            "runtime.step",
            json!({"session_id": session_id, "ticks": 1, "summary": "yes"}),
        ),
        (
            "runtime.inspect",
            json!({"session_id": session_id, "summary": 1}),
        ),
    ] {
        let err = expect_err(service.dispatch_method(method, &params(body)), method);
        assert_eq!(err["code"], json!("invalid_input"), "{method}: {err}");
    }
    let after = inspect(&mut service, &session_id);
    assert_eq!(after["tick_count"], before["tick_count"], "{after}");
    assert_eq!(after["revision"], before["revision"], "{after}");
    assert_eq!(after["inputs_hash"], before["inputs_hash"], "{after}");
}

/// TASK-654: the summary flag shapes the confirmed result, so
/// it is part of the TASK-648 intention: the same key replays
/// only under the same flag, and reusing it with the other
/// mode is an `idempotency_conflict` that advances nothing —
/// a full response is never silently replaced by a summary
/// (or the reverse) through replay.
#[test]
fn task654_summary_is_part_of_idempotent_intention() {
    let project = TempDir::new("654d");
    let dir = project.0.clone();
    write_scene(&dir);
    let mut service = RuntimeService::new(Some(dir));
    let session_id = launch(&mut service);

    let summary_step = json!({
        "session_id": session_id, "ticks": 1, "input": {"right": true},
        "summary": true, "idempotency_key": "t654-key"
    });
    let first = service
        .dispatch_method("runtime.step", &params(summary_step.clone()))
        .expect("keyed summary step");
    assert_eq!(first["snapshot"]["inputs_hash"], Value::Null, "{first}");
    assert_eq!(first["snapshot"]["tick_count"], json!(1), "{first}");

    // Same intention incl. flag: replay keeps the summary shape.
    let replay = service
        .dispatch_method("runtime.step", &params(summary_step))
        .expect("summary replay");
    assert_eq!(replay["receipt"]["idempotent_replay"], json!(true), "{replay}");
    assert_eq!(replay["snapshot"]["inputs_hash"], Value::Null, "{replay}");
    assert_eq!(replay["snapshot"]["tick_count"], json!(1), "{replay}");

    // Same key, flag dropped: a different confirmed result
    // would be replayed — refused, nothing advances.
    let err = expect_err(
        service.dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": 1, "input": {"right": true},
                "idempotency_key": "t654-key"
            })),
        ),
        "same key without summary",
    );
    assert_eq!(err["code"], json!("idempotency_conflict"), "{err}");
    let after = inspect(&mut service, &session_id);
    assert_eq!(after["tick_count"], json!(1), "{after}");
    assert_eq!(after["revision"], json!(1), "{after}");
}

/// TASK-670: a scene declaring `simulation_rules_version` —
/// the same fixture `write_scene` writes, plus that top-level
/// field (it reaches the service in the document's preserved
/// extension data, as unknown fields do, ADR-0046 rule 2).
fn write_scene_declaring(dir: &Path, declaration: Option<Value>) {
    let scenes = dir.join("scenes");
    std::fs::create_dir_all(&scenes).unwrap();
    let mut doc = json!({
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
    if let Some(declaration) = declaration {
        doc.as_object_mut()
            .unwrap()
            .insert("simulation_rules_version".to_string(), declaration);
    }
    std::fs::write(scenes.join("a.scene.json"), format!("{doc}\n")).unwrap();
}

fn tick_dt_of(snapshot: &Value) -> f64 {
    snapshot["tick_dt_secs"]
        .as_f64()
        .expect("snapshot tick_dt_secs")
}

fn player_x(snapshot: &Value) -> f64 {
    player_translation(snapshot)[0]
        .as_f64()
        .expect("player x")
}

/// TASK-670 (AC1): a scene declaring `sim-rules-v2-60hz`
/// launches at the declared 1/60 s tick — observable in the
/// launch snapshot, after a step, and in the receipt — and
/// one physics tick advances the player by `speed * tick_dt`,
/// not by the historical 0.1 s step.
#[test]
fn task670_declared_60hz_scene_launches_at_declared_tick_dt() {
    let project = TempDir::new("670a");
    let dir = project.0.clone();
    write_scene_declaring(&dir, Some(json!("sim-rules-v2-60hz")));
    let mut service = RuntimeService::new(Some(dir));
    let launched = service
        .dispatch_method(
            "runtime.launch",
            &params(json!({ "path": "scenes/a.scene.json" })),
        )
        .expect("launch declared 60hz scene");
    let snapshot = &launched["snapshot"];
    assert_eq!(
        snapshot["simulation_rules_version"],
        json!("sim-rules-v2-60hz"),
        "{launched}"
    );
    assert_eq!(snapshot["steps_per_token"], json!(6), "{launched}");
    assert!(
        (tick_dt_of(snapshot) - 1.0 / 60.0).abs() < 1e-6,
        "snapshot honours the declared 1/60s tick: {snapshot}"
    );
    let session_id = launched["session_id"].as_str().expect("session id");
    let stepped = service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": 1, "input": {"right": true}
            })),
        )
        .expect("one physics tick");
    let after = &stepped["snapshot"];
    assert!(
        (tick_dt_of(after) - 1.0 / 60.0).abs() < 1e-6,
        "stepped snapshot still at the declared tick: {after}"
    );
    let dx = player_x(after);
    assert!(
        (dx - 200.0 / 60.0).abs() < 0.5,
        "one 60hz tick at speed 200 moves 10/3, got x={dx}: {after}"
    );
    let receipt = service
        .dispatch_method(
            "runtime.receipt",
            &params(json!({ "session_id": session_id })),
        )
        .expect("receipt");
    assert!(
        (receipt["tick_dt_secs"].as_f64().expect("receipt tick dt") - 1.0 / 60.0).abs() < 1e-6,
        "receipt bound to the declared tick: {receipt}"
    );
}

/// TASK-670 (AC1): a scene with no declared rules keeps the
/// historical default exactly — 0.1 s tick, one step per
/// 100 ms token, `speed * 0.1` per tick.
#[test]
fn task670_undeclared_scene_keeps_historical_default() {
    let project = TempDir::new("670b");
    let dir = project.0.clone();
    write_scene(&dir);
    let mut service = RuntimeService::new(Some(dir));
    let launched = service
        .dispatch_method(
            "runtime.launch",
            &params(json!({ "path": "scenes/a.scene.json" })),
        )
        .expect("launch undeclared scene");
    let snapshot = &launched["snapshot"];
    assert_eq!(
        snapshot["simulation_rules_version"],
        json!("sim-rules-v1-10hz"),
        "{launched}"
    );
    assert_eq!(snapshot["steps_per_token"], json!(1), "{launched}");
    assert!(
        (tick_dt_of(snapshot) - 0.1).abs() < 1e-6,
        "undeclared scene keeps the historical 0.1s tick: {snapshot}"
    );
    let session_id = launched["session_id"].as_str().expect("session id");
    let stepped = service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": 1, "input": {"right": true}
            })),
        )
        .expect("one historical tick");
    let dx = player_x(&stepped["snapshot"]);
    assert!(
        (dx - 20.0).abs() < 0.5,
        "one 10hz tick at speed 200 moves 20, got x={dx}"
    );
}

/// TASK-670 (AC1, rejection side): an unknown declared id
/// and a non-string declaration stop the launch with the
/// play-scene diagnostic — no session is created (the next
/// good launch still takes `runtime-1`).
#[test]
fn task670_unknown_or_nonstring_declared_rules_rejected_without_session() {
    let project = TempDir::new("670c");
    let dir = project.0.clone();
    let mut service = RuntimeService::new(Some(dir.clone()));

    write_scene_declaring(&dir, Some(json!("sim-rules-v9-999hz")));
    let err = expect_err(
        service.dispatch_method(
            "runtime.launch",
            &params(json!({ "path": "scenes/a.scene.json" })),
        ),
        "unknown declared rules version",
    );
    assert_eq!(err["code"], json!("invalid_input"), "{err}");
    let message = err["message"].as_str().expect("error message");
    assert!(
        message.contains("unknown simulation rules version 'sim-rules-v9-999hz'"),
        "diagnostic names the found id: {message}"
    );
    assert!(
        message.contains("scenes/a.scene.json"),
        "diagnostic names the scene: {message}"
    );

    write_scene_declaring(&dir, Some(json!(60)));
    let err = expect_err(
        service.dispatch_method(
            "runtime.launch",
            &params(json!({ "path": "scenes/a.scene.json" })),
        ),
        "non-string declared rules version",
    );
    assert_eq!(err["code"], json!("invalid_input"), "{err}");
    assert!(
        err["message"]
            .as_str()
            .expect("error message")
            .contains("must be a string id"),
        "{err}"
    );

    // Neither rejection consumed a session id.
    write_scene_declaring(&dir, Some(json!("sim-rules-v2-60hz")));
    assert_eq!(launch(&mut service), "runtime-1");
}

fn nivel3_token(text: &str) -> TickInput {
    match text {
        "L" | "LEFT" => TickInput::LEFT,
        "R" | "RIGHT" => TickInput::RIGHT,
        "J" | "JUMP" => TickInput::JUMP,
        "RJ" => TickInput {
            left: false,
            right: true,
            jump: true,
        },
        "LJ" => TickInput {
            left: true,
            right: false,
            jump: true,
        },
        "." | "-" | "NONE" => TickInput::NONE,
        other => panic!("unsupported nivel-3 script token {other}"),
    }
}

/// TASK-670 (AC2 enabler): the committed nivel-3 scene
/// declares `sim-rules-v2-60hz`; fed through this service
/// with the play-scene token expansion (one 100 ms token =
/// six 1/60 s steps, a single jump edge, stopping at the
/// terminal step inside the token), it reaches the TASK-667
/// pattern end state: win, 4/4, player at (530.00085,-244)
/// within the comparator's 1.0-unit tolerance, after
/// 451..=456 physics ticks over the 76 tokens. Feeding the
/// tokens unexpanded (one tick per token) is the 668
/// divergence this task removes at the host.
#[test]
fn task670_declared_60hz_nivel3_expanded_tokens_reach_pattern_win() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let project = repo_root.join("examples/lumi/campana/gravedad/project");
    let mut service = RuntimeService::new(Some(project.clone()));
    let launched = service
        .dispatch_method(
            "runtime.launch",
            &params(json!({ "path": "scenes/nivel-3.scene.json" })),
        )
        .expect("launch nivel-3");
    let snapshot = &launched["snapshot"];
    assert_eq!(
        snapshot["simulation_rules_version"],
        json!("sim-rules-v2-60hz"),
        "{launched}"
    );
    assert!(
        (tick_dt_of(snapshot) - 1.0 / 60.0).abs() < 1e-6,
        "nivel-3 launches at its declared tick: {snapshot}"
    );
    let session_id = launched["session_id"]
        .as_str()
        .expect("session id")
        .to_string();

    let script =
        std::fs::read_to_string(project.join("scripts/nivel-3.win.txt")).expect("win script");
    let tokens: Vec<TickInput> = script
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|raw| !raw.is_empty() && !raw.starts_with('#'))
        .map(|raw| nivel3_token(&raw.to_uppercase()))
        .collect();
    assert_eq!(tokens.len(), 76, "committed nivel-3 script token count");

    let rules = SimulationRulesVersion::Current60Hz;
    let mut rows = 0usize;
    let mut final_snapshot = launched["snapshot"].clone();
    for token in &tokens {
        for step in rules.expand_token(*token) {
            let stepped = service
                .dispatch_method(
                    "runtime.step",
                    &params(json!({
                        "session_id": session_id, "ticks": 1,
                        "input": tick_json(&step)
                    })),
                )
                .expect("expanded step");
            final_snapshot = stepped["snapshot"].clone();
            if final_snapshot["match_outcome"] == json!("win")
                || final_snapshot["match_outcome"] == json!("lose_enemy")
                || final_snapshot["match_outcome"] == json!("lose_hazard")
                || final_snapshot["match_outcome"] == json!("lose_fall")
                || final_snapshot["match_outcome"] == json!("lose_health")
            {
                break;
            }
        }
        rows += 1;
        let outcome = final_snapshot["match_outcome"].as_str().expect("outcome");
        if outcome != "playing" {
            break;
        }
    }
    assert_eq!(rows, 76, "all 76 tokens consumed: {final_snapshot}");
    assert_eq!(final_snapshot["match_outcome"], json!("win"), "{final_snapshot}");
    assert_eq!(final_snapshot["score"], json!(4), "{final_snapshot}");
    assert_eq!(final_snapshot["total_pickups"], json!(4), "{final_snapshot}");
    let ticks = final_snapshot["tick_count"]
        .as_u64()
        .expect("final tick count");
    assert!(
        (451..=456).contains(&ticks),
        "win lands inside token 76 at physics tick 451..=456, got {ticks}"
    );
    let translation = player_translation(&final_snapshot);
    let (x, y) = (
        translation[0].as_f64().expect("player x"),
        translation[1].as_f64().expect("player y"),
    );
    assert!(
        (x - 530.00085).abs() <= 1.0 && (y + 244.0).abs() <= 1.0,
        "pattern final player (530.00085,-244) within tolerance, got ({x},{y})"
    );
}

// ── TASK-677 (R25-07): declaration vs materialization ──────

/// Write a Scene Asset body at `assets/<logical>.asset.json`
/// (the store path `SceneService::open_scene_asset` reads).
fn write_scene_asset(dir: &Path, logical: &str, doc: Value) {
    let path = dir.join("assets").join(format!("{logical}.asset.json"));
    std::fs::create_dir_all(path.parent().expect("asset parent")).unwrap();
    std::fs::write(&path, format!("{doc}\n")).unwrap();
}

/// Source asset for the nested-instance case: one `Gem` entity
/// plus one declared (but not spawnable by the flat loader)
/// scene-instance layer.
fn gem_asset() -> Value {
    json!({
        "asset_id": "gem-asset",
        "logical_path": "actors/gem",
        "role": "actor",
        "version": 1,
        "metadata": {},
        "entities": [{
            "local_id": "gem-root",
            "local_path": "gem-root",
            "name": "Gem",
            "components": [
                {"type_id": "editor.Name", "values": {"name": "Gem"}},
                {"type_id": "editor.Transform2D", "values": {
                    "translation": {"x": 5.0, "y": 2.0},
                    "rotation": 0.0,
                    "scale": {"x": 1.0, "y": 1.0}
                }},
                {"type_id": "editor.Sprite2D", "values": {
                    "asset": "",
                    "color": {"r": 0.0, "g": 1.0, "b": 0.0, "a": 1.0}
                }}
            ],
            "extension_data": {}
        }],
        "relationships": [],
        "exposed_properties": [],
        "layers": [{
            "kind": "scene_instance",
            "id": "layer-gem",
            "name": "Gems",
            "layer_kind": "props",
            "order": 0,
            "instances": []
        }],
        "extension_data": {}
    })
}

/// Scene A677: the usual Player plus the given placed
/// instances (wire-shaped `instances` object).
fn write_scene_with_instances(dir: &Path, instances: Value) {
    let scenes = dir.join("scenes");
    std::fs::create_dir_all(&scenes).unwrap();
    let doc = json!({
        "version": "0.1",
        "scene_id": "a677",
        "name": "A677",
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
        ],
        "instances": instances
    });
    std::fs::write(scenes.join("a.scene.json"), format!("{doc}\n")).unwrap();
}

fn entity_named<'a>(snapshot: &'a Value, name: &str) -> Option<&'a Value> {
    snapshot["entities"]
        .as_array()
        .expect("entities")
        .iter()
        .find(|e| e["name"] == json!(name))
}

/// TASK-677, AC1+AC2 (nested instance): a declared instance
/// whose source asset resolves materializes through the
/// shared playable projection into the headless world, while
/// declaration and materialization stay told apart in
/// `initial_tick` and no layer is announced as resolved.
#[test]
fn task677_nested_instance_materializes_through_shared_projection() {
    let project = TempDir::new("677nested");
    let dir = project.0.clone();
    write_scene_with_instances(
        &dir,
        json!({
            "inst-nested": {
                "instance_id": "inst-nested",
                "asset_ref": "actors/gem",
                "asset_version_seen": 1,
                "id_map": {"gem-root": "gem-stable-1"}
            }
        }),
    );
    write_scene_asset(&dir, "actors/gem", gem_asset());
    let mut service = RuntimeService::new(Some(dir));

    let session_id = launch(&mut service);
    let snap = inspect(&mut service, &session_id);
    let initial = &snap["initial_tick"];
    assert_eq!(initial["instances"], json!(["inst-nested"]), "{snap}");
    assert_eq!(
        initial["declared_instances"],
        json!(["inst-nested"]),
        "declaration: {snap}"
    );
    assert_eq!(
        initial["materialized_instances"],
        json!(["inst-nested"]),
        "materialization: {snap}"
    );
    assert_eq!(initial["materialized_entities"], json!(1), "{snap}");
    assert_eq!(initial["instance_diagnostics"], json!([]), "{snap}");
    // The source asset declares a scene-instance layer, but
    // the flat loader spawns no layers: never announced as
    // resolved, only named as unmaterialized.
    assert_eq!(initial["layers"], json!([]), "{snap}");
    assert_eq!(
        initial["unmaterialized_layers"],
        json!(["scene_instance"]),
        "{snap}"
    );
    // Observed in the world at tick 0, at its authored place.
    let gem = entity_named(&snap, "Gem").expect("Gem materialized in world");
    assert_eq!(gem["translation"], json!([5.0, 2.0, 0.0]), "{snap}");
    assert!(entity_named(&snap, "Player").is_some(), "{snap}");

    // And it stays in the world after a tick.
    service
        .dispatch_method(
            "runtime.step",
            &params(json!({ "session_id": session_id, "ticks": 1 })),
        )
        .expect("step");
    let after = inspect(&mut service, &session_id);
    assert!(
        entity_named(&after, "Gem").is_some(),
        "Gem still materialized after one tick: {after}"
    );
}

/// TASK-677, AC2 (flat control): a scene with no instances
/// declares nothing, materializes nothing and diagnoses
/// nothing — the control case beside the nested one.
#[test]
fn task677_flat_scene_declares_and_materializes_nothing() {
    let project = TempDir::new("677flat");
    let dir = project.0.clone();
    write_scene(&dir);
    let mut service = RuntimeService::new(Some(dir));

    let session_id = launch(&mut service);
    let snap = inspect(&mut service, &session_id);
    let initial = &snap["initial_tick"];
    assert_eq!(initial["instances"], json!([]), "{snap}");
    assert_eq!(initial["declared_instances"], json!([]), "{snap}");
    assert_eq!(initial["materialized_instances"], json!([]), "{snap}");
    assert_eq!(initial["materialized_entities"], json!(0), "{snap}");
    assert_eq!(initial["instance_diagnostics"], json!([]), "{snap}");
    assert_eq!(initial["layers"], json!([]), "{snap}");
    assert_eq!(initial["unmaterialized_layers"], json!([]), "{snap}");
    assert!(entity_named(&snap, "Player").is_some(), "{snap}");
}

/// TASK-677, AC2 (not admitted): a declared instance whose
/// source asset is missing, and one whose asset entity has
/// no stable identity in `id_map`, are not admitted to the
/// world — and each refusal is an explicit diagnostic, never
/// a silent skip or a claimed resolution.
#[test]
fn task677_unadmitted_constructions_surface_explicit_diagnostics() {
    let project = TempDir::new("677unadmitted");
    let dir = project.0.clone();
    write_scene_with_instances(
        &dir,
        json!({
            "inst-ghost": {
                "instance_id": "inst-ghost",
                "asset_ref": "actors/ghost",
                "asset_version_seen": 1,
                "id_map": {"ghost-root": "ghost-stable-1"}
            },
            "inst-noident": {
                "instance_id": "inst-noident",
                "asset_ref": "actors/gem",
                "asset_version_seen": 1,
                "id_map": {}
            }
        }),
    );
    // The gem asset exists; only its stable identity is absent.
    write_scene_asset(&dir, "actors/gem", gem_asset());
    let mut service = RuntimeService::new(Some(dir));

    // Launch still succeeds: refusal to materialize is
    // diagnosed, not hidden behind a failed launch.
    let session_id = launch(&mut service);
    let snap = inspect(&mut service, &session_id);
    let initial = &snap["initial_tick"];
    assert_eq!(
        initial["declared_instances"],
        json!(["inst-ghost", "inst-noident"]),
        "both constructions declared: {snap}"
    );
    assert_eq!(
        initial["materialized_instances"],
        json!([]),
        "neither admitted: {snap}"
    );
    assert_eq!(initial["materialized_entities"], json!(0), "{snap}");
    let diagnostics = initial["instance_diagnostics"]
        .as_array()
        .expect("instance_diagnostics");
    assert_eq!(diagnostics.len(), 2, "one diagnosis per refusal: {snap}");
    let ghost = diagnostics
        .iter()
        .find(|d| d["instance_id"] == json!("inst-ghost"))
        .expect("ghost diagnosis");
    assert_eq!(ghost["code"], json!("missing_reference"), "{ghost}");
    assert_eq!(ghost["asset_ref"], json!("actors/ghost"), "{ghost}");
    assert!(
        ghost["message"]
            .as_str()
            .expect("ghost message")
            .contains("missing_reference"),
        "{ghost}"
    );
    let noident = diagnostics
        .iter()
        .find(|d| d["instance_id"] == json!("inst-noident"))
        .expect("no-identity diagnosis");
    assert_eq!(noident["code"], json!("missing_identity"), "{noident}");
    assert_eq!(noident["local_id"], json!("gem-root"), "{noident}");
    assert!(
        noident["message"]
            .as_str()
            .expect("noident message")
            .contains("missing_identity"),
        "{noident}"
    );
    // Layers are never announced as resolved without
    // observation; the resolved gem asset's layer is named
    // unmaterialized instead.
    assert_eq!(initial["layers"], json!([]), "{snap}");
    assert_eq!(
        initial["unmaterialized_layers"],
        json!(["scene_instance"]),
        "{snap}"
    );
    // Nothing of the refused constructions reached the world.
    assert!(entity_named(&snap, "Player").is_some(), "{snap}");
    assert!(entity_named(&snap, "Gem").is_none(), "{snap}");
    assert!(entity_named(&snap, "Ghost").is_none(), "{snap}");
}

/// TASK-674 helper: launch the plain scene under `declaration`
/// (`None` keeps the historical undeclared route), step the
/// given inputs one tick each, and issue a declared-passed
/// receipt. Returns the service so cross-session presentation
/// keeps both hosts alive.
fn task674_session_with_receipt(
    tag: &str,
    declaration: Option<Value>,
    ticks: usize,
) -> (TempDir, RuntimeService, String, Value) {
    let project = TempDir::new(tag);
    let dir = project.0.clone();
    write_scene_declaring(&dir, declaration);
    let mut service = RuntimeService::new(Some(dir));
    let session_id = launch(&mut service);
    service
        .dispatch_method(
            "runtime.step",
            &params(json!({
                "session_id": session_id, "ticks": ticks,
                "input": {"right": true}
            })),
        )
        .expect("task674 stepped ticks");
    let receipt = issue_receipt(&mut service, &session_id, json!({ "outcome": "passed" }));
    (project, service, session_id, receipt)
}

/// TASK-674, AC2: two receipts over identical inputs at
/// different cadences (historical 10 Hz vs declared 60 Hz) are
/// not interchangeable — each verifies only on its own clock,
/// and the cross presentation is stale naming the tick dt,
/// with nothing accredited.
#[test]
fn task674_cross_cadence_receipts_not_interchangeable() {
    let (_dir10, mut service10, session10, receipt10) =
        task674_session_with_receipt("674hz10", Some(json!("sim-rules-v1-10hz")), 3);
    let (_dir60, mut service60, session60, receipt60) =
        task674_session_with_receipt("674hz60", Some(json!("sim-rules-v2-60hz")), 3);

    // Identical inputs, identical scene: only the clock differs.
    assert_eq!(
        receipt10["inputs_hash"], receipt60["inputs_hash"],
        "{receipt10} vs {receipt60}"
    );
    assert_eq!(receipt10["scene_revision"], receipt60["scene_revision"]);
    assert_eq!(receipt10["metrics"]["inputs_applied"], json!(3));
    assert_eq!(receipt60["metrics"]["inputs_applied"], json!(3));
    assert_eq!(
        receipt10["simulation_rules_version"],
        json!("sim-rules-v1-10hz"),
        "{receipt10}"
    );
    assert_eq!(
        receipt60["simulation_rules_version"],
        json!("sim-rules-v2-60hz"),
        "{receipt60}"
    );
    assert!(
        (receipt10["tick_dt_secs"].as_f64().expect("10hz tick") - 0.1).abs() < 1e-6,
        "{receipt10}"
    );
    assert!(
        (receipt60["tick_dt_secs"].as_f64().expect("60hz tick") - 1.0 / 60.0).abs() < 1e-6,
        "{receipt60}"
    );

    // Each receipt verifies on its own session, under a
    // verification context contrasted against that runner.
    let own10 = verify_receipt(&mut service10, &session10, &receipt10);
    assert_eq!(own10["valid"], json!(true), "{own10}");
    assert_eq!(
        own10["verification_context"]["simulation_rules_version"],
        json!("sim-rules-v1-10hz"),
        "{own10}"
    );
    assert_eq!(
        own10["verification_context"]["tick_dt_matches_runner"],
        json!(true),
        "{own10}"
    );
    let own60 = verify_receipt(&mut service60, &session60, &receipt60);
    assert_eq!(own60["valid"], json!(true), "{own60}");
    assert_eq!(
        own60["verification_context"]["simulation_rules_version"],
        json!("sim-rules-v2-60hz"),
        "{own60}"
    );
    assert_eq!(
        own60["verification_context"]["tick_dt_matches_runner"],
        json!(true),
        "{own60}"
    );

    // Cross presentation: stale on the tick dt, never accredited.
    let cross = verify_receipt(&mut service60, &session60, &receipt10);
    assert_eq!(cross["valid"], json!(false), "{cross}");
    assert_eq!(cross["stale"], json!(true), "{cross}");
    let reason = cross["reason"].as_str().expect("stale reason");
    assert!(
        reason.contains("tick dt"),
        "cross-cadence reason names the clock: {reason}"
    );
    assert_eq!(
        cross["derived_validation"]["status"],
        json!("unverified"),
        "{cross}"
    );
    assert_eq!(
        cross["verification_context"]["simulation_rules_version"],
        json!("sim-rules-v2-60hz"),
        "{cross}"
    );

    let cross = verify_receipt(&mut service10, &session10, &receipt60);
    assert_eq!(cross["valid"], json!(false), "{cross}");
    assert_eq!(cross["stale"], json!(true), "{cross}");
    let reason = cross["reason"].as_str().expect("stale reason");
    assert!(
        reason.contains("tick dt"),
        "cross-cadence reason names the clock: {reason}"
    );
    assert_eq!(
        cross["derived_validation"]["status"],
        json!("unverified"),
        "{cross}"
    );

    // Inconsistent presentation: tick dt edited to this
    // cadence but the rules version left behind — still stale.
    let mut inconsistent = receipt10.clone();
    inconsistent["tick_dt_secs"] = json!(1.0 / 60.0);
    let verdict = verify_receipt(&mut service60, &session60, &inconsistent);
    assert_eq!(verdict["valid"], json!(false), "{verdict}");
    assert_eq!(verdict["stale"], json!(true), "{verdict}");
    let reason = verdict["reason"].as_str().expect("stale reason");
    assert!(
        reason.contains("simulation rules version"),
        "inconsistent version named: {reason}"
    );
}

/// TASK-674, AC1+AC2 historical side: a pre-TASK-674 receipt
/// from the historical 10 Hz route (no
/// `simulation_rules_version`, no metrics block) still reads
/// on a historical session — declared outcome preserved — but
/// its 0.1 s cadence does not accredit under a 60 Hz session.
#[test]
fn task674_historical_10hz_receipt_reads_and_binds_cadence() {
    let (_dir10, mut service10, session10, receipt) =
        task674_session_with_receipt("674hist", None, 2);
    assert_eq!(
        receipt["simulation_rules_version"],
        json!("sim-rules-v1-10hz"),
        "{receipt}"
    );

    let mut historical = receipt.clone();
    historical
        .as_object_mut()
        .expect("historical receipt")
        .remove("simulation_rules_version");
    historical
        .as_object_mut()
        .expect("historical receipt")
        .remove("metrics");

    let verdict = verify_receipt(&mut service10, &session10, &historical);
    assert_eq!(verdict["valid"], json!(true), "{verdict}");
    assert_eq!(verdict["declared_outcome"], json!("passed"), "{verdict}");
    assert_eq!(
        verdict["verification_context"]["simulation_rules_version"],
        json!("sim-rules-v1-10hz"),
        "{verdict}"
    );
    assert!(
        (verdict["verification_context"]["tick_dt_secs"]
            .as_f64()
            .expect("context tick")
            - 0.1)
            .abs()
            < 1e-6,
        "{verdict}"
    );

    let (_dir60, mut service60, session60, _) =
        task674_session_with_receipt("674hist60", Some(json!("sim-rules-v2-60hz")), 2);
    let verdict = verify_receipt(&mut service60, &session60, &historical);
    assert_eq!(verdict["valid"], json!(false), "{verdict}");
    assert_eq!(verdict["stale"], json!(true), "{verdict}");
    let reason = verdict["reason"].as_str().expect("stale reason");
    assert!(
        reason.contains("tick dt"),
        "historical cadence bound: {reason}"
    );
}

/// TASK-674, AC1 counter side: the receipt's input/tick
/// counters are contrasted against the runner's input
/// history — tampering any presented counter is stale even
/// though the inputs hash still matches; the untampered
/// receipt verifies and reports the contrasted counter.
#[test]
fn task674_inputs_counter_contrasted_with_history() {
    let (_dir, mut service, session_id, receipt) =
        task674_session_with_receipt("674counter", None, 3);

    let verdict = verify_receipt(&mut service, &session_id, &receipt);
    assert_eq!(verdict["valid"], json!(true), "{verdict}");
    assert_eq!(
        verdict["inputs_counter"]["history_inputs"],
        json!(3),
        "{verdict}"
    );
    assert_eq!(
        verdict["inputs_counter"]["receipt_inputs_applied"],
        json!(3),
        "{verdict}"
    );

    let mut tampered = receipt.clone();
    tampered["metrics"]["inputs_applied"] = json!(99);
    let verdict = verify_receipt(&mut service, &session_id, &tampered);
    assert_eq!(verdict["valid"], json!(false), "{verdict}");
    assert_eq!(verdict["stale"], json!(true), "{verdict}");
    let reason = verdict["reason"].as_str().expect("stale reason");
    assert!(
        reason.contains("counter mismatch"),
        "counter reason: {reason}"
    );
    assert_eq!(
        verdict["derived_validation"]["status"],
        json!("unverified"),
        "{verdict}"
    );

    let mut tampered = receipt.clone();
    tampered["ticks_executed"] = json!(99);
    let verdict = verify_receipt(&mut service, &session_id, &tampered);
    assert_eq!(verdict["valid"], json!(false), "{verdict}");
    let reason = verdict["reason"].as_str().expect("stale reason");
    assert!(
        reason.contains("counter mismatch"),
        "counter reason: {reason}"
    );

    let mut tampered = receipt.clone();
    tampered["metrics"]["ticks_executed"] = json!(0);
    let verdict = verify_receipt(&mut service, &session_id, &tampered);
    assert_eq!(verdict["valid"], json!(false), "{verdict}");
    let reason = verdict["reason"].as_str().expect("stale reason");
    assert!(
        reason.contains("counter mismatch"),
        "counter reason: {reason}"
    );
}

/// TASK-686 (R25-16): one batch on a fresh session — a single
/// `runtime.step` of `ticks` ticks, optionally followed by a
/// zero-tick `runtime.inspect` — returning the batch result.
fn task686_batch(service: &mut RuntimeService, ticks: u64, with_posterior_op: bool) -> Value {
    let session_id = launch(service);
    let mut ops = vec![json!({
        "method": "runtime.step",
        "params": { "ticks": ticks }
    })];
    if with_posterior_op {
        ops.push(json!({ "method": "runtime.inspect" }));
    }
    service
        .dispatch_method(
            "runtime.batch",
            &params(json!({ "session_id": session_id, "ops": ops })),
        )
        .expect("task686 batch")
}

/// TASK-686: without a posterior operation there is nothing to
/// stop, so the stop reason is `completed` at every boundary
/// tick count — while `budget_exceeded` reports consumption
/// alone (10001 > 10000 even when the crossing operation is
/// the last one; 10000 exactly is not over). The crossing
/// operation executes whole (soft per-operation limit).
#[test]
fn task686_boundary_without_posterior_op_reports_consumption() {
    let project = TempDir::new("task686-sin");
    let dir = project.0.clone();
    write_scene(&dir);
    let mut service = RuntimeService::new(Some(dir));

    for (ticks, expected_exceeded) in [(9_999_u64, false), (10_000, false), (10_001, true)] {
        let result = task686_batch(&mut service, ticks, false);
        assert_eq!(result["ops_requested"], json!(1), "ticks={ticks}: {result}");
        assert_eq!(result["ops_executed"], json!(1), "ticks={ticks}: {result}");
        assert_eq!(
            result["budget_consumed"],
            json!(ticks),
            "ticks={ticks}: {result}"
        );
        assert_eq!(
            result["budget_limit"],
            json!(10_000),
            "ticks={ticks}: {result}"
        );
        assert_eq!(
            result["cost"]["ticks_executed"],
            json!(ticks),
            "ticks={ticks}: {result}"
        );
        assert_eq!(
            result["budget_exceeded"],
            json!(expected_exceeded),
            "ticks={ticks}: {result}"
        );
        assert_eq!(
            result["stopped_due_to_budget"],
            json!(false),
            "ticks={ticks}: {result}"
        );
        assert_eq!(
            result["stop_reason"],
            json!("completed"),
            "ticks={ticks}: {result}"
        );
        assert_eq!(result["cancelled"], json!(false), "ticks={ticks}: {result}");
        assert_eq!(result["error"], Value::Null, "ticks={ticks}: {result}");
        // Soft limit per operation: the crossing op runs whole.
        assert_eq!(
            result["results"][0]["ticks_executed"],
            json!(ticks),
            "ticks={ticks}: {result}"
        );
    }
}

/// TASK-686: with a posterior operation, crossing the budget
/// (10001 > 10000) stops the loop before it — `stop_reason` is
/// `budget_exceeded` and the posterior op never runs — while
/// 9999 and exactly 10000 let it run and complete. Consumption
/// (`budget_consumed` / `budget_exceeded`) and stop reason
/// coincide only here; the no-posterior case above separates
/// them (exceeded yet `completed`).
#[test]
fn task686_boundary_with_posterior_op_separates_stop_reason() {
    let project = TempDir::new("task686-con");
    let dir = project.0.clone();
    write_scene(&dir);
    let mut service = RuntimeService::new(Some(dir));

    let cases = [
        (9_999_u64, false, 2_usize, "completed"),
        (10_000, false, 2, "completed"),
        (10_001, true, 1, "budget_exceeded"),
    ];
    for (ticks, expected_exceeded, expected_executed, expected_stop) in cases {
        let result = task686_batch(&mut service, ticks, true);
        assert_eq!(result["ops_requested"], json!(2), "ticks={ticks}: {result}");
        assert_eq!(
            result["ops_executed"],
            json!(expected_executed),
            "ticks={ticks}: {result}"
        );
        assert_eq!(
            result["results"].as_array().expect("results").len(),
            expected_executed,
            "ticks={ticks}: {result}"
        );
        assert_eq!(
            result["budget_consumed"],
            json!(ticks),
            "ticks={ticks}: {result}"
        );
        assert_eq!(
            result["budget_limit"],
            json!(10_000),
            "ticks={ticks}: {result}"
        );
        assert_eq!(
            result["budget_exceeded"],
            json!(expected_exceeded),
            "ticks={ticks}: {result}"
        );
        assert_eq!(
            result["stopped_due_to_budget"],
            json!(expected_stop == "budget_exceeded"),
            "ticks={ticks}: {result}"
        );
        assert_eq!(
            result["stop_reason"],
            json!(expected_stop),
            "ticks={ticks}: {result}"
        );
        assert_eq!(result["cancelled"], json!(false), "ticks={ticks}: {result}");
        assert_eq!(result["error"], Value::Null, "ticks={ticks}: {result}");
        // Soft limit per operation: the crossing op runs whole
        // before the loop stops.
        assert_eq!(
            result["results"][0]["ticks_executed"],
            json!(ticks),
            "ticks={ticks}: {result}"
        );
    }
}
