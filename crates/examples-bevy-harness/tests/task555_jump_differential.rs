//! TASK-555 [LUMI-01] — differential characterization of one jump on
//! one minimal scene across the native routes.
//!
//! The same flat scene document (embedded below, byte-identical to the
//! `/tmp/task555/minimal.scene.json` probe the `play-scene` binary was
//! traced with) is converted by `scene_asset_from_editor_scene_json`
//! — the converter the `play-scene` binary itself uses — and driven
//! through `HeadlessRunner` (the TASK-175 testing SDK surface) one
//! `TickInput` per tick at the fixed 0.1 s manual clock:
//!
//! - Player at (0,0) with `game.PlayerController { speed: 200,
//!   jump_force: 400 }` (the schema defaults, stated explicitly).
//! - Ground at (0,-60), scale (800,40): authored scenery. The shared
//!   gameplay bundle has no floor/ground system, so in this route the
//!   ground is inert — that absence is part of what is pinned here.
//! - Pickup at (0,40): exactly one jump impulse (`400 * 0.1`) above
//!   rest, so contact despawns it on the jump tick itself.
//!
//! What this test PINS (characterization of current behavior, not an
//! aspiration — a future gravity contract must change these asserts
//! deliberately, with its own evidence):
//!
//! 1. Rest: idle ticks leave the player at rest.
//! 2. Ascent: one JUMP tick moves +40.0 instantly (impulse step, no
//!    arc). Held JUMP on the next tick adds nothing (rising-edge
//!    detection in `JumpState`).
//! 3. Apex/floor: with no gravity system the player never descends —
//!    "apex" is the step plateau and the floor is never re-reached.
//! 4. Second jump: a fresh JUMP press after release adds another
//!    +40.0 mid-air (no grounded gate exists in this route).
//! 5. Contact: the pickup overlapping the post-jump position
//!    despawns on the jump tick (score 1/1 in the `play-scene`
//!    trace of the same inputs).
//! 6. The demo-plataformas scene (Player with `editor.LogicBinding`
//!    `lga_recipe_jump`, no `game.PlayerController`) is inert in
//!    this route: JUMP/RIGHT ticks move nothing. The logic-graph
//!    runtime is a preview (Play/WASM) capability; its absence here
//!    is pinned, not papered over.
//!
//! Marked `#[ignore]` like its siblings so the default `cargo test`
//! run does not pay the Bevy compile cost:
//!
//! ```text
//! bld rust cargo test -p examples-bevy-harness --test task555_jump_differential -- --ignored --nocapture
//! ```

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use editor_model::scene_asset::SceneAssetDocument;
use examples_bevy_harness::{
    HeadlessRunner, TickInput, scene_asset_from_editor_scene_json,
};

/// The minimal scene, identical to the probe file traced through the
/// `play-scene` binary for TASK-555 (sha256 of that file recorded in
/// the task evidence). Units: world units (px), y up; one tick =
/// 0.1 s in this route.
const MINIMAL_SCENE_JSON: &str = r#"{
 "version": "0.1",
 "scene_id": "task555-minimal",
 "name": "Task555Minimal",
 "entities": [
  {
   "id": "ent_player",
   "name": "Player",
   "components": [
    {"type_id": "editor.Name", "values": {"name": "Player"}},
    {"type_id": "editor.Transform2D", "values": {"translation": {"x": 0.0, "y": 0.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}},
    {"type_id": "editor.Sprite2D", "values": {"asset": "", "color": {"r": 0.2, "g": 0.4, "b": 0.9, "a": 1.0}, "anchor": "Center"}},
    {"type_id": "editor.Visible", "values": {"visible": true}},
    {"type_id": "game.PlayerController", "values": {"speed": 200.0, "jump_force": 400.0}}
   ]
  },
  {
   "id": "ent_ground",
   "name": "Ground",
   "components": [
    {"type_id": "editor.Name", "values": {"name": "Ground"}},
    {"type_id": "editor.Transform2D", "values": {"translation": {"x": 0.0, "y": -60.0}, "rotation": 0.0, "scale": {"x": 800.0, "y": 40.0}}},
    {"type_id": "editor.Sprite2D", "values": {"asset": "", "color": {"r": 0.3, "g": 0.6, "b": 0.3, "a": 1.0}, "anchor": "BottomCenter"}},
    {"type_id": "editor.Visible", "values": {"visible": true}}
   ]
  },
  {
   "id": "ent_pickup",
   "name": "Pickup",
   "components": [
    {"type_id": "editor.Name", "values": {"name": "Pickup"}},
    {"type_id": "editor.Transform2D", "values": {"translation": {"x": 0.0, "y": 40.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}},
    {"type_id": "editor.Sprite2D", "values": {"asset": "", "color": {"r": 0.95, "g": 0.8, "b": 0.2, "a": 1.0}, "anchor": "Center"}},
    {"type_id": "editor.Visible", "values": {"visible": true}}
   ]
  }
 ]
}
"#;

fn runner_for(doc: SceneAssetDocument) -> HeadlessRunner {
    let logical_path = doc.logical_path.clone();
    HeadlessRunner::new(&BTreeMap::from([(logical_path, doc)]))
}

fn player_xy(runner: &HeadlessRunner) -> (f32, f32) {
    let snap = runner.snapshot();
    let t = snap
        .translation("Player")
        .expect("Player present in snapshot");
    (t[0], t[1])
}

#[test]
#[ignore = "Run explicitly with: bld rust cargo test -p examples-bevy-harness --test task555_jump_differential -- --ignored --nocapture"]
fn task555_minimal_scene_jump_characterization_headless() {
    let value: serde_json::Value = serde_json::from_str(MINIMAL_SCENE_JSON).unwrap();
    let doc = scene_asset_from_editor_scene_json(&value, "/tmp/task555/minimal.scene.json");
    let mut runner = runner_for(doc);

    // tick 0-equivalent: construction spawns at authored transforms.
    let (x0, y0) = player_xy(&runner);
    eprintln!("rest player=({x0},{y0}) score={}/{}", runner.match_state().score, runner.match_state().total_pickups);
    assert_eq!((x0, y0), (0.0, 0.0), "rest at authored position");

    // Idle tick: rest holds.
    runner.tick(TickInput::NONE);
    assert_eq!(player_xy(&runner), (0.0, 0.0), "idle tick: still at rest");

    // Jump tick: instant +40.0 step; pickup at (0,40) contacted now.
    runner.tick(TickInput::JUMP);
    let (x1, y1) = player_xy(&runner);
    eprintln!("jump-tick player=({x1},{y1}) score={}/{}", runner.match_state().score, runner.match_state().total_pickups);
    assert_eq!((x1, y1), (0.0, 40.0), "ascent is one +jump_force*0.1 step");
    assert!(
        runner.snapshot().translation("Pickup").is_none(),
        "contact: pickup at jump height despawned on the jump tick"
    );
    assert_eq!(runner.match_state().score, 1, "contact scored");

    // Held jump: rising-edge detection — no second impulse.
    runner.tick(TickInput::JUMP);
    assert_eq!(player_xy(&runner), (0.0, 40.0), "held Space does not re-trigger");

    // Idle ticks: no gravity — the player hovers; floor never re-met.
    runner.tick(TickInput::NONE);
    runner.tick(TickInput::NONE);
    assert_eq!(
        player_xy(&runner),
        (0.0, 40.0),
        "no descent in this route: apex plateau, floor never reached"
    );

    // Second jump after release: another +40 mid-air (no ground gate).
    runner.tick(TickInput::JUMP);
    assert_eq!(player_xy(&runner), (0.0, 80.0), "second jump adds +40 mid-air");

    // Horizontal movement shares the same tick clock: 200 * 0.1 = 20.
    runner.tick(TickInput::RIGHT);
    runner.tick(TickInput::RIGHT);
    let (x2, y2) = player_xy(&runner);
    eprintln!("after RIGHT x2 player=({x2},{y2})");
    assert_eq!((x2, y2), (40.0, 80.0), "RIGHT moves 20 u/tick at speed 200");
}

#[test]
#[ignore = "Run explicitly with: bld rust cargo test -p examples-bevy-harness --test task555_jump_differential -- --ignored --nocapture"]
fn task555_demo_scene_jump_is_absent_headless() {
    // The demo's Player jump is a logic graph (`lga_recipe_jump`:
    // sensor.key_pressed Space/ArrowUp -> actuator.apply_impulse up
    // force 1.0) consumed only by the preview Play runtime. This
    // route spawns the entity but has no PlayerController and no
    // logic evaluator: jump input is a no-op here. Pinned as an
    // absent capability, distinct from a wrong-impulse product bug.
    let demo_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("examples/demo-plataformas/scenes/DemoPlataformas.scene.json");
    let raw = fs::read_to_string(&demo_path)
        .unwrap_or_else(|e| panic!("read {}: {e}", demo_path.display()));
    let value: serde_json::Value = serde_json::from_str(&raw).unwrap();
    let doc = scene_asset_from_editor_scene_json(&value, "DemoPlataformas.scene.json");
    let mut runner = runner_for(doc);

    let before = player_xy(&runner);
    eprintln!("demo rest player={before:?}");
    assert_eq!(before, (-260.0, -199.0), "demo Player authored at (-260,-199)");

    runner.tick(TickInput::JUMP);
    runner.tick(TickInput::NONE);
    runner.tick(TickInput::RIGHT);
    let after = player_xy(&runner);
    eprintln!("demo after JUMP/NONE/RIGHT player={after:?}");
    assert_eq!(
        after, before,
        "no PlayerController + no logic runtime in this route: input moves nothing"
    );
    assert_eq!(
        runner.match_state().total_pickups, 0,
        "demo Coin carries no Pickup marker in this route"
    );
}
