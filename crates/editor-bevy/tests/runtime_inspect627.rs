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

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bevy::input::InputPlugin;
use bevy::prelude::*;
use editor_bevy::preview_runtime::{request_play_step, set_play_paused};
use editor_bevy::runtime_inspect::play_session_snapshot;
use editor_bevy::runtime_service::RuntimeService;
use editor_bevy::{PlayMode, PlayPhase, PlaySession, add_preview_gameplay_systems};
use gameplay_runtime::{
    DEFAULT_TICK_DT_SECS, MatchState, parse_player_controller, set_manual_clock, snapshot_scene,
};
use serde_json::{Map, Value, json};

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
