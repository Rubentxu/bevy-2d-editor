//! Forest Adventure (TASK-201 / B15): the full 3-level game built
//! from empty through public interfaces only, proven playable on the
//! real Bevy runtime.
//!
//! Adapters exercised here (mirroring `differential_contract.rs`):
//!
//! 1. **headless-loader** — `HeadlessRunner` over the committed
//!    `examples/forest-adventure/scenes/level1.scene.json` (authored
//!    by `examples/forest-adventure/build_game.py` through the SDK
//!    server; this test only reads the committed result).
//! 2. **persistent-authored** — an agent authors Level 1 from empty
//!    in a temp project through `editor-sdk-server` CLI-parity args
//!    (`create` + `entity-create` + `component-set-field`), then
//!    launches/steps the shared runtime over it
//!    (`runtime.launch`/`runtime.step`). No committed JSON is read.
//! 3. **export (BSN)** — the committed generated BSN spawn code for
//!    Level 1 (`examples/forest-adventure/export/level1.bsn`, pinned
//!    against `emit_bsn_source_from_document` by
//!    `bsn_export_level1_matches_emitter_output`) compiled into an
//!    `App` under the shared `gameplay-runtime` bundle — the B12
//!    pattern from `shared_runtime_equivalence`.
//!
//! ## Game rules live in the product runtime (TASK-203)
//!
//! Score, win/lose and restart are production systems in
//! `gameplay-runtime` (`match_state`: pickup counting by component
//! query, hazard/enemy contact, goal with all pickups collected,
//! `restore_match_state` restart). This test only injects scripted
//! inputs and reads the public `MatchState` each tick — the same
//! state the `play-scene` product binary prints — on all three
//! adapters. The TASK-201 observable ticks are preserved exactly
//! (score at 4/11/19, WIN at 21, hazard LOSE at 7, enemy LOSE at
//! 35; DEFECTS.md D2/D3 in the game folder).
//!
//! ## Playthrough (Level 1, analytic)
//!
//! Player speed 200 → 20 u/tick; jump impulse +40 y (one rising
//! edge; there is no gravity, DEFECT D1). Script: LEFT×3 (collect
//! grounded pickup at (−60,0)), RIGHT×3, RIGHT+JUMP (y=40),
//! RIGHT×15 collecting airborne pickups at (80,40) and (240,40),
//! entering Goal (320,40) overlap range on tick 21 → WIN with
//! score 3 (tick 22 ends at x=320). The enemy patrols in from
//! (−240,0) at 6 u/tick (x=−108 after tick 22) and never touches
//! the player; the ground Hazard at (160,0) is passed airborne.
//! Negative paths: grounded RIGHT hits the hazard on tick 7
//! idling lets the enemy reach the player (LOSE by enemy).
//!
//! Run explicitly:
//!
//! ```text
//! bld rust cargo test -p editor-application --test forest_adventure
//! ```

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bevy::asset::AssetPlugin;
use bevy::prelude::*;
use bevy::scene::ScenePlugin as BevyScenePlugin;
use examples_bevy_harness::{
    ANALYTIC_TOLERANCE, DEFAULT_TICK_DT_SECS, HeadlessRunner, MatchOutcome, MatchState,
    POSITION_TOLERANCE, Pickup, SceneSnapshot, TickInput, add_gameplay_plugins, apply_tick_input,
    assert_position_near, insert_missing_gameplay_markers, reset_match_state, set_manual_clock,
    snapshot_scene,
};
use serde_json::{Value, json};

/// BSN export profile: the committed generated spawn code, included
/// so this test binary compiles exactly what the exporter emitted
/// (game.* component bodies resolve via the imports below).
mod bsn_level1 {
    use examples_bevy_harness::{EnemyPatrol, PlayerController};

    include!("../../../examples/forest-adventure/export/level1.bsn");
}

const GAME_DIR: &str = "../../examples/forest-adventure";

// --- Game rules live in `gameplay-runtime` (TASK-203; module docs) ------
// This test injects inputs and reads the public `MatchState` only.

/// Scripted Level-1 playthrough (22 ticks; see module docs).
fn win_script() -> Vec<TickInput> {
    let mut v = Vec::new();
    v.extend([TickInput::LEFT; 3]);
    v.extend([TickInput::RIGHT; 3]);
    v.push(TickInput {
        left: false,
        right: true,
        jump: true,
    });
    v.extend([TickInput::RIGHT; 15]);
    debug_assert_eq!(v.len(), 22);
    v
}

// --- Committed project loading (adapter 1 + structural checks) -----------

fn game_path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(GAME_DIR)
        .join(rel)
}

/// Exact remaining Pickup count from the live world (the snapshot
/// collapses same-name pickups — DEFECT D6).
fn remaining_pickups(runner: &HeadlessRunner) -> u32 {
    let world = runner.world();
    let mut n = 0;
    for e in world.iter_entities() {
        if world.get::<Pickup>(e.id()).is_some() {
            n += 1;
        }
    }
    n
}

/// Convert a committed editor scene JSON into the SceneAssetDocument
/// the headless loader spawns — the same flat conversion
/// `editor-sdk-server`'s `runtime.launch` performs (layers are
/// dropped there too: DEFECT D4).
fn editor_scene_to_asset(
    doc: &Value,
    logical_path: &str,
) -> editor_bevy::scene_asset::SceneAssetDocument {
    use editor_bevy::scene_asset::{SceneAssetDocument, SceneAssetEntity, SceneAssetRole};
    let entities = doc["entities"]
        .as_array()
        .expect("scene entities array")
        .iter()
        .map(|e| {
            let components = e["components"]
                .as_array()
                .expect("entity components array")
                .iter()
                .map(|c| {
                    serde_json::from_value::<editor_model::component::ComponentInstance>(c.clone())
                        .expect("component instance parses")
                })
                .collect();
            SceneAssetEntity {
                local_id: editor_model::ids::SceneAssetLocalId::new(
                    e["id"].as_str().expect("entity id").to_string(),
                ),
                local_path: e["id"].as_str().expect("entity id").to_string(),
                name: e["name"].as_str().expect("entity name").to_string(),
                components,
                extension_data: Default::default(),
            }
        })
        .collect();
    SceneAssetDocument {
        asset_id: doc["scene_id"].as_str().expect("scene id").to_string(),
        logical_path: logical_path.to_string(),
        role: SceneAssetRole::Level,
        version: 1,
        entities,
        relationships: Vec::new(),
        exposed_properties: Vec::new(),
        metadata: Default::default(),
        layers: Vec::new(),
        extension_data: Default::default(),
    }
}

fn committed_level_asset(level: u32) -> editor_bevy::scene_asset::SceneAssetDocument {
    let raw = std::fs::read_to_string(game_path(&format!("scenes/level{level}.scene.json")))
        .expect("committed scene readable");
    let doc: Value = serde_json::from_str(&raw).expect("committed scene parses");
    editor_scene_to_asset(&doc, &format!("scenes/level{level}.scene.json"))
}

fn headless_runner(level: u32) -> HeadlessRunner {
    let asset = committed_level_asset(level);
    let logical = asset.logical_path.clone();
    HeadlessRunner::new(&BTreeMap::from([(logical, asset)]))
}

// --- Adapter 3: BSN export profile ---------------------------------------

/// Spawn every per-entity BSN function (the Rust BSN emitter walks
/// only the first entity's tree — DEFECT D8 — so Level 1 exports one
/// spawn function per entity, like each sample asset does).
fn spawn_all_bsn(mut commands: Commands) {
    bsn_level1::spawn_forest_adventure_level1_player(commands.reborrow());
    bsn_level1::spawn_forest_adventure_level1_ground(commands.reborrow());
    bsn_level1::spawn_forest_adventure_level1_platform_a(commands.reborrow());
    bsn_level1::spawn_forest_adventure_level1_platform_b(commands.reborrow());
    bsn_level1::spawn_forest_adventure_level1_enemy(commands.reborrow());
    bsn_level1::spawn_forest_adventure_level1_pickup_1(commands.reborrow());
    bsn_level1::spawn_forest_adventure_level1_pickup_2(commands.reborrow());
    bsn_level1::spawn_forest_adventure_level1_pickup_3(commands.reborrow());
    bsn_level1::spawn_forest_adventure_level1_hazard(commands.reborrow());
    bsn_level1::spawn_forest_adventure_level1_goal(commands);
}

/// Match history per tick: `(tick, score, outcome, outcome_tick)`.
type MatchHistory = Vec<(u64, u32, MatchOutcome, Option<u64>)>;

fn run_bsn_profile(inputs: &[TickInput]) -> (SceneSnapshot, SceneSnapshot, MatchHistory) {
    let tick_dt = Duration::from_secs_f32(DEFAULT_TICK_DT_SECS);
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(bevy::input::InputPlugin);
    app.add_plugins((AssetPlugin::default(), BevyScenePlugin));
    // Generated sprites carry image handles ("player.png", …): the
    // Image asset type must exist before spawn (export_minimal).
    app.add_plugins(bevy::image::ImagePlugin::default());
    add_gameplay_plugins(&mut app, true);
    app.add_systems(Startup, spawn_all_bsn);
    set_manual_clock(app.world_mut(), Duration::ZERO);
    app.update();
    insert_missing_gameplay_markers(app.world_mut());
    // TASK-203: begin the match over the exported spawn (the same
    // construction step the headless runner performs after load).
    reset_match_state(app.world_mut());
    let initial = snapshot_scene(app.world());
    let mut history = Vec::new();
    for input in inputs {
        apply_tick_input(app.world_mut(), input);
        set_manual_clock(app.world_mut(), tick_dt);
        app.update();
        let state = app.world().resource::<MatchState>();
        history.push((state.tick, state.score, state.outcome, state.outcome_tick));
    }
    (initial, snapshot_scene(app.world()), history)
}

// --- Adapter 2: persistent SDK server (author from empty + play) --------

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-forest201-{tag}-{}-{nanos}",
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

struct ServerChild(Child);

impl Drop for ServerChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn server_binary() -> PathBuf {
    if let Some(p) = option_env!("CARGO_BIN_EXE_editor-sdk-server") {
        return PathBuf::from(p);
    }
    let exe = std::env::current_exe().expect("test exe path");
    let candidate = exe
        .parent()
        .and_then(|deps| deps.parent())
        .map(|profile| profile.join("editor-sdk-server"))
        .expect("binary sibling of the test target dir");
    assert!(
        candidate.exists(),
        "SDK server binary at {}",
        candidate.display()
    );
    candidate
}

/// Newline-JSON client for `editor-sdk-server` (differential pattern).
struct SdkClient {
    _child: ServerChild,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next_id: u64,
}

impl SdkClient {
    fn spawn(project_dir: &Path) -> Self {
        let mut child = Command::new(server_binary())
            .arg("--project-dir")
            .arg(project_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("spawn editor-sdk-server");
        let stdin = child.stdin.take().expect("child stdin");
        let stdout = child.stdout.take().expect("child stdout");
        let (tx, rx) = channel::<String>();
        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            _child: ServerChild(child),
            stdin: Some(stdin),
            lines: rx,
            next_id: 1,
        }
    }

    fn call(&mut self, payload: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let mut payload = payload;
        payload["id"] = json!(id);
        let stdin = self.stdin.as_mut().expect("stdin open");
        writeln!(stdin, "{payload}").expect("write request");
        stdin.flush().expect("flush request");
        loop {
            match self.lines.recv_timeout(Duration::from_secs(30)) {
                Ok(line) => {
                    let value: Value = serde_json::from_str(&line).expect("server line is JSON");
                    if value.get("id").and_then(Value::as_u64) == Some(id) {
                        return value;
                    }
                }
                Err(RecvTimeoutError::Timeout) => panic!("timed out waiting for response {id}"),
                Err(RecvTimeoutError::Disconnected) => {
                    panic!("server closed stdout waiting for response {id}")
                }
            }
        }
    }

    fn method_ok(&mut self, method: &str, params: Value) -> Value {
        let response = self.call(json!({ "method": method, "params": params }));
        assert_eq!(response["ok"], json!(true), "{method} ok: {response}");
        response["result"].clone()
    }

    /// CLI-parity args call; returns the parsed stdout envelope.
    fn args_ok(&mut self, args: Vec<String>) -> Value {
        let response = self.call(json!({ "args": args }));
        assert_eq!(response["ok"], json!(true), "args ok: {response}");
        assert_eq!(response["exit_code"], json!(0), "args exit 0: {response}");
        let stdout = response["stdout"].as_str().unwrap_or("");
        serde_json::from_str(stdout).unwrap_or(Value::Null)
    }
}

fn transform_json(x: f64, y: f64, sx: f64, sy: f64) -> Value {
    json!({
        "type_id": "editor.Transform2D",
        "values": {
            "translation": {"x": x, "y": y},
            "rotation": 0.0,
            "scale": {"x": sx, "y": sy}
        }
    })
}

fn sprite_json(asset: &str, r: f64, g: f64, b: f64, anchor: &str) -> Value {
    json!({
        "type_id": "editor.Sprite2D",
        "values": {
            "asset": asset,
            "color": {"r": r, "g": g, "b": b, "a": 1.0},
            "anchor": anchor
        }
    })
}

fn base_components(name: &str, x: f64, y: f64, sx: f64, sy: f64, sprite: Value) -> Vec<Value> {
    vec![
        json!({"type_id": "editor.Name", "values": {"name": name}}),
        transform_json(x, y, sx, sy),
        sprite,
        json!({"type_id": "editor.Visible", "values": {"visible": true}}),
    ]
}

/// Author Level 1 from empty — the same layout `build_game.py`
/// writes, re-entered here through the public ops only.
fn author_level1(client: &mut SdkClient, dir: &str) {
    let scene = "scenes/level1.scene.json";
    client.args_ok(vec![
        "create".into(),
        "--project-dir".into(),
        dir.into(),
        "--path".into(),
        scene.into(),
        "--scene-id".into(),
        "level1".into(),
        "--name".into(),
        "Level 1: Forest Clearing".into(),
    ]);
    let mut entities: Vec<(&str, &str, Vec<Value>)> = Vec::new();
    let mut player = base_components(
        "Player",
        0.0,
        0.0,
        1.0,
        1.0,
        sprite_json("player.png", 0.25, 0.85, 0.35, "Center"),
    );
    player.push(json!({"type_id": "game.PlayerController",
                       "values": {"speed": 200.0, "jump_force": 400.0}}));
    entities.push(("player", "Player", player));
    entities.push((
        "ground",
        "Ground",
        base_components(
            "Ground",
            0.0,
            -40.0,
            800.0,
            40.0,
            sprite_json("ground.png", 0.3, 0.6, 0.3, "BottomCenter"),
        ),
    ));
    entities.push((
        "platform_a",
        "PlatformA",
        base_components(
            "PlatformA",
            -180.0,
            80.0,
            160.0,
            24.0,
            sprite_json("platform.png", 0.55, 0.38, 0.2, "Center"),
        ),
    ));
    entities.push((
        "platform_b",
        "PlatformB",
        base_components(
            "PlatformB",
            180.0,
            120.0,
            160.0,
            24.0,
            sprite_json("platform.png", 0.55, 0.38, 0.2, "Center"),
        ),
    ));
    let mut enemy = base_components(
        "Enemy",
        -240.0,
        0.0,
        1.0,
        1.0,
        sprite_json("enemy.png", 0.85, 0.3, 0.2, "Center"),
    );
    enemy.push(json!({"type_id": "game.EnemyPatrol",
                      "values": {"speed": 60.0, "patrol_range": 240.0}}));
    entities.push(("enemy", "Enemy", enemy));
    for (id, x, y) in [
        ("pickup_1", -60.0, 0.0),
        ("pickup_2", 80.0, 40.0),
        ("pickup_3", 240.0, 40.0),
    ] {
        entities.push((
            id,
            "Pickup",
            base_components(
                "Pickup",
                x,
                y,
                1.0,
                1.0,
                sprite_json("pickup.png", 0.95, 0.8, 0.2, "Center"),
            ),
        ));
    }
    entities.push((
        "hazard",
        "Hazard",
        base_components(
            "Hazard",
            160.0,
            0.0,
            1.0,
            1.0,
            sprite_json("hazard.png", 0.9, 0.15, 0.5, "Center"),
        ),
    ));
    entities.push((
        "goal",
        "Goal",
        base_components(
            "Goal",
            320.0,
            40.0,
            1.0,
            1.0,
            sprite_json("goal.png", 0.4, 0.95, 0.95, "Center"),
        ),
    ));
    for (id, name, comps) in entities {
        client.args_ok(vec![
            "entity-create".into(),
            "--project-dir".into(),
            dir.into(),
            "--path".into(),
            scene.into(),
            "--id".into(),
            id.into(),
            "--name".into(),
            name.into(),
            "--components".into(),
            Value::Array(comps).to_string(),
        ]);
    }
    client.args_ok(vec![
        "component-set-field".into(),
        "--project-dir".into(),
        dir.into(),
        "--path".into(),
        scene.into(),
        "--entity-id".into(),
        "player".into(),
        "--type-id".into(),
        "game.PlayerController".into(),
        "--field-path".into(),
        "jump_force".into(),
        "--value".into(),
        "400.0".into(),
    ]);
}

fn snapshot_from_json(snapshot: &Value) -> SceneSnapshot {
    use examples_bevy_harness::EntitySnapshot;
    let entities: BTreeMap<String, EntitySnapshot> = snapshot["entities"]
        .as_array()
        .expect("snapshot entities array")
        .iter()
        .map(|e| {
            let translation = e["translation"].as_array().expect("translation array");
            (
                e["name"].as_str().expect("entity name").to_string(),
                EntitySnapshot {
                    translation: [
                        translation[0].as_f64().expect("x") as f32,
                        translation[1].as_f64().expect("y") as f32,
                        translation[2].as_f64().expect("z") as f32,
                    ],
                    enemy_direction: e["enemy_direction"].as_f64().map(|d| d as f32),
                },
            )
        })
        .collect();
    SceneSnapshot { entities }
}

fn runtime_launch(client: &mut SdkClient) -> (String, SceneSnapshot, Value) {
    let launched = client.method_ok(
        "runtime.launch",
        json!({"path": "scenes/level1.scene.json"}),
    );
    let session_id = launched["session_id"]
        .as_str()
        .expect("session id")
        .to_string();
    let snapshot = launched["snapshot"].clone();
    (
        session_id,
        snapshot_from_json(&snapshot),
        snapshot,
    )
}

fn runtime_step(
    client: &mut SdkClient,
    session_id: &str,
    input: &TickInput,
) -> (SceneSnapshot, Value) {
    let stepped = client.method_ok(
        "runtime.step",
        json!({
            "session_id": session_id,
            "ticks": 1,
            "input": {"left": input.left, "right": input.right, "jump": input.jump},
        }),
    );
    let snapshot = stepped["snapshot"].clone();
    (snapshot_from_json(&snapshot), snapshot)
}

// --- Tests -----------------------------------------------------------------

#[test]
fn level1_playthrough_wins_on_headless_persistent_and_bsn_adapters() {
    let script = win_script();

    // Adapter 1: headless over the committed scene. The test only
    // injects inputs and reads the public runtime match state.
    let mut runner = headless_runner(1);
    let initial = runner.snapshot();
    assert_eq!(remaining_pickups(&runner), 3, "level 1 authors 3 pickups");
    {
        let state = runner.match_state();
        assert_eq!(state.outcome, MatchOutcome::Playing);
        assert_eq!(state.score, 0);
        assert_eq!(state.total_pickups, 3);
    }
    let mut headless_snaps = vec![initial];
    let mut score_at_tick: BTreeMap<u64, u32> = BTreeMap::new();
    for (i, input) in script.iter().enumerate() {
        runner.tick(*input);
        let (outcome, score) = {
            let state = runner.match_state();
            (state.outcome, state.score)
        };
        score_at_tick.insert(i as u64 + 1, score);
        if i + 1 < 21 {
            assert_eq!(
                outcome,
                MatchOutcome::Playing,
                "still playing at tick {}",
                i + 1
            );
        }
        headless_snaps.push(runner.snapshot());
    }
    {
        let state = runner.match_state();
        assert_eq!(
            state.outcome,
            MatchOutcome::Win,
            "headless playthrough wins at the Goal"
        );
        assert_eq!(state.outcome_tick, Some(21), "win latched on tick 21");
        assert_eq!(state.score, 3);
    }
    // The core pickup system reads the pre-move Transform within a
    // tick, so each despawn is observed one tick after arrival.
    assert_eq!(score_at_tick[&4], 1, "grounded pickup collected on tick 4");
    assert_eq!(score_at_tick[&11], 2, "first airborne pickup on tick 11");
    assert_eq!(score_at_tick[&19], 3, "last pickup on tick 19");
    let headless_final = headless_snaps.last().expect("final snapshot");
    assert_position_near(headless_final, "Player", [320.0, 40.0], ANALYTIC_TOLERANCE)
        .expect("analytic final player position");
    assert_position_near(headless_final, "Enemy", [-108.0, 0.0], ANALYTIC_TOLERANCE)
        .expect("analytic final enemy position after 22 patrol ticks");
    assert_eq!(
        remaining_pickups(&runner),
        0,
        "all pickups despawned by the production pickup system"
    );

    // Adapter 2: persistent runtime over the from-empty authoring.
    // Score/outcome come from the public snapshot fields (TASK-203);
    // positions still compare adapter-to-adapter every tick.
    let project = TempDir::new("playthrough");
    let dir = project.0.clone();
    let dir_str = dir.to_string_lossy().to_string();
    let mut client = SdkClient::spawn(&dir);
    author_level1(&mut client, &dir_str);
    let (session_id, persistent_initial, launched_snapshot) = runtime_launch(&mut client);
    headless_snaps[0]
        .compare(&persistent_initial, POSITION_TOLERANCE)
        .expect("persistent construction matches headless");
    assert_eq!(launched_snapshot["match_outcome"], json!("playing"));
    assert_eq!(launched_snapshot["score"], json!(0));
    assert_eq!(launched_snapshot["total_pickups"], json!(3));
    let mut persistent_score_at: BTreeMap<u64, u64> = BTreeMap::new();
    let mut persistent_final = launched_snapshot;
    for (i, input) in script.iter().enumerate() {
        let (snap, stepped_snapshot) = runtime_step(&mut client, &session_id, input);
        snap.compare(&headless_snaps[i + 1], POSITION_TOLERANCE)
            .unwrap_or_else(|e| panic!("persistent tick {} diverges: {e}", i + 1));
        persistent_score_at.insert(
            i as u64 + 1,
            stepped_snapshot["score"].as_u64().expect("persistent score"),
        );
        if i + 1 < 21 {
            assert_eq!(
                stepped_snapshot["match_outcome"],
                json!("playing"),
                "persistent still playing at tick {}",
                i + 1
            );
        }
        persistent_final = stepped_snapshot;
    }
    assert_eq!(persistent_final["match_outcome"], json!("win"));
    assert_eq!(persistent_final["outcome_tick"], json!(21));
    assert_eq!(persistent_score_at[&4], 1, "persistent score tick 4");
    assert_eq!(persistent_score_at[&11], 2, "persistent score tick 11");
    assert_eq!(persistent_score_at[&19], 3, "persistent score tick 19");
    client.method_ok("runtime.close", json!({"session_id": session_id}));
    let _ = client.call(json!({"method": "session.close", "params": {}}));
    drop(client);

    // Adapter 3: committed BSN export under the shared bundle. The
    // export now plays a full match by itself: same product systems
    // decide score/win over the generated spawns.
    let (bsn_initial, bsn_final, bsn_history) = run_bsn_profile(&script);
    headless_snaps[0]
        .compare(&bsn_initial, POSITION_TOLERANCE)
        .expect("BSN construction matches headless");
    headless_final
        .compare(&bsn_final, POSITION_TOLERANCE)
        .expect("BSN execution reproduces the headless result");
    let bsn_score_at = |tick: u64| bsn_history[(tick - 1) as usize].1;
    assert_eq!(bsn_score_at(4), 1, "BSN score tick 4");
    assert_eq!(bsn_score_at(11), 2, "BSN score tick 11");
    assert_eq!(bsn_score_at(19), 3, "BSN score tick 19");
    let (_, _, bsn_outcome, bsn_outcome_tick) = bsn_history[20];
    assert_eq!(bsn_outcome, MatchOutcome::Win, "BSN playthrough wins at the Goal");
    assert_eq!(bsn_outcome_tick, Some(21), "BSN win latched on tick 21");
}

#[test]
fn hazard_and_enemy_lose_paths_and_restart() {
    // Hazard: grounded run right enters Hazard (160,0) overlap
    // (|dx| < 32) at x=140 on tick 7 — decided by the runtime.
    let mut runner = headless_runner(1);
    let initial = runner.snapshot();
    {
        let state = runner.match_state();
        assert_eq!(state.outcome, MatchOutcome::Playing);
        assert_eq!(state.score, 0);
        assert_eq!(state.total_pickups, 3);
    }
    for _ in 1..=12u64 {
        runner.tick(TickInput::RIGHT);
        if runner.match_state().outcome.is_terminal() {
            break;
        }
    }
    {
        let state = runner.match_state();
        assert_eq!(state.outcome, MatchOutcome::LoseHazard);
        assert_eq!(state.outcome_tick, Some(7), "hazard overlap at x=140 on tick 7");
        assert!(state.score < 3, "hazard loss happens before collecting all pickups");
    }

    // Restart is a product operation (TASK-203): restore the
    // captured initial match state in the same runner; the state
    // must equal the original initial snapshot.
    runner.restart();
    initial
        .compare(&runner.snapshot(), POSITION_TOLERANCE)
        .expect("restart reproduces the initial state");
    assert_eq!(runner.tick_count(), 0, "restart resets the tick counter");
    assert_eq!(remaining_pickups(&runner), 3, "restart restores all pickups");
    {
        let state = runner.match_state();
        assert_eq!(state.outcome, MatchOutcome::Playing);
        assert_eq!(state.score, 0);
        assert_eq!(state.tick, 0);
        assert_eq!(state.outcome_tick, None);
    }

    // Enemy: idling lets the patrol reach the player (analytic
    // first overlap: enemy x=-30 at tick 35, |dx|=30 < 32).
    let mut runner = headless_runner(1);
    for _ in 1..=60u64 {
        runner.tick(TickInput::NONE);
        if runner.match_state().outcome.is_terminal() {
            break;
        }
    }
    {
        let state = runner.match_state();
        assert_eq!(state.outcome, MatchOutcome::LoseEnemy);
        assert_eq!(
            state.outcome_tick,
            Some(35),
            "enemy first overlaps the idle player on tick 35"
        );
    }
}

#[test]
fn authored_project_persists_across_server_restart_and_relaunch() {
    let project = TempDir::new("persist");
    let dir = project.0.clone();
    let dir_str = dir.to_string_lossy().to_string();

    let first_initial;
    {
        let mut client = SdkClient::spawn(&dir);
        author_level1(&mut client, &dir_str);
        let (session_id, initial, _) = runtime_launch(&mut client);
        first_initial = initial;
        client.method_ok("runtime.close", json!({"session_id": session_id}));
        let _ = client.call(json!({"method": "session.close", "params": {}}));
    }

    // Save -> server restart -> reopen: the authored state survives.
    let mut client = SdkClient::spawn(&dir);
    let opened = client.args_ok(vec![
        "open".into(),
        "--project-dir".into(),
        dir_str.clone(),
        "--path".into(),
        "scenes/level1.scene.json".into(),
    ]);
    let entities = opened["scene"]["entities"]
        .as_array()
        .expect("reopened scene entities");
    let names: Vec<&str> = entities
        .iter()
        .map(|e| e["name"].as_str().expect("entity name"))
        .collect();
    assert_eq!(names.iter().filter(|n| **n == "Pickup").count(), 3);
    assert!(names.contains(&"Player") && names.contains(&"Enemy"));
    assert!(names.contains(&"Goal") && names.contains(&"Hazard"));
    let player = entities
        .iter()
        .find(|e| e["name"] == "Player")
        .expect("player persisted");
    let controller = player["components"]
        .as_array()
        .expect("player components")
        .iter()
        .find(|c| c["type_id"] == "game.PlayerController")
        .expect("PlayerController persisted");
    assert_eq!(controller["values"]["speed"], json!(200.0));
    assert_eq!(controller["values"]["jump_force"], json!(400.0));

    // Restart via relaunch: same initial simulated state.
    let (session_id, relaunched, _) = runtime_launch(&mut client);
    first_initial
        .compare(&relaunched, POSITION_TOLERANCE)
        .expect("relaunch after restart reproduces the initial state");
    client.method_ok("runtime.close", json!({"session_id": session_id}));
    let _ = client.call(json!({"method": "session.close", "params": {}}));
}

#[test]
fn committed_levels_are_structurally_complete() {
    let expected_pickups = [3usize, 4, 5];
    for (i, level) in [1u32, 2, 3].iter().enumerate() {
        let raw = std::fs::read_to_string(game_path(&format!("scenes/level{level}.scene.json")))
            .expect("committed scene readable");
        let doc: Value = serde_json::from_str(&raw).expect("committed scene parses");
        let entities = doc["entities"].as_array().expect("entities");
        let count = |name: &str| entities.iter().filter(|e| e["name"] == name).count();
        assert_eq!(count("Player"), 1, "level {level}: one Player");
        assert_eq!(count("Enemy"), 1, "level {level}: one patrolling Enemy");
        assert_eq!(
            count("Pickup"),
            expected_pickups[i],
            "level {level}: pickups"
        );
        assert_eq!(count("Goal"), 1, "level {level}: one Goal");
        assert!(
            count("Hazard") + count("HazardB") >= 1,
            "level {level}: hazard"
        );
        assert_eq!(count("Ground"), 1, "level {level}: Ground platform");
        assert!(count("PlatformA") >= 1, "level {level}: floating platforms");

        let player = entities
            .iter()
            .find(|e| e["name"] == "Player")
            .expect("player");
        let comps = player["components"].as_array().expect("player components");
        let sprite = comps
            .iter()
            .find(|c| c["type_id"] == "editor.Sprite2D")
            .expect("player Sprite2D");
        let asset = sprite["values"]["asset"].as_str().expect("sprite asset");
        assert!(
            !asset.is_empty(),
            "level {level}: player carries a texture asset"
        );
        assert!(
            game_path(&format!("resources/{asset}")).exists(),
            "level {level}: texture {asset} was imported into the project"
        );
        let controller = comps
            .iter()
            .find(|c| c["type_id"] == "game.PlayerController")
            .expect("PlayerController");
        assert_eq!(controller["values"]["speed"], json!(200.0));
        assert_eq!(controller["values"]["jump_force"], json!(400.0));

        // Editor tile layer painted through asset-paint-tile.
        let tiles_raw = std::fs::read_to_string(game_path(&format!(
            "assets/levels/level{level}-tiles.asset.json"
        )))
        .expect("tile asset readable");
        let tiles: Value = serde_json::from_str(&tiles_raw).expect("tile asset parses");
        let grid = tiles["layers"][0]["grid"].as_object().expect("tile grid");
        assert!(
            grid.len() >= 37,
            "level {level}: painted tiles, got {}",
            grid.len()
        );
    }
}

/// Per-entity BSN export for Level 1 (see `spawn_all_bsn`): run the
/// public emitter once per entity document and concatenate the spawn
/// bodies under one header.
fn emit_level1_bsn(doc: &editor_bevy::scene_asset::SceneAssetDocument) -> String {
    let mut bodies: Vec<String> = Vec::new();
    let mut needs_anchor = false;
    for entity in &doc.entities {
        let mut one = doc.clone();
        one.entities = vec![entity.clone()];
        let scene_name = format!("forest_adventure_level1_{}", entity.local_id.0);
        let result = editor_bevy::bsn_codegen::emit_bsn_source_from_document(&one, &scene_name);
        assert!(
            result.warnings.is_empty(),
            "entity {} emits without warnings, got: {:?}",
            entity.local_id.0,
            result.warnings
        );
        let start = result
            .source
            .find("pub fn spawn_")
            .expect("emitter produces a spawn function");
        let body = result.source[start..].trim_end().to_string();
        if body.contains("Anchor(") {
            needs_anchor = true;
        }
        bodies.push(body);
    }
    let mut out = String::from(
        "// ═══════════════════════════════════════════════════════════════════════════\n\
         // ⚠️  AUTO-GENERATED — edits will be lost on next export\n\
         // Bevy 0.20.1 | Generated by Bevy 2D Editor | BSN output\n\
         // Per-entity export of Level 1 (one spawn fn per entity; DEFECT D8).\n\
         // Regenerate: bld rust cargo test -p editor-application \\\n\
         //   --test forest_adventure -- --ignored regenerate_level1_bsn\n\
         // ═══════════════════════════════════════════════════════════════════════════\n\n\
         use bevy::prelude::*;\n",
    );
    if needs_anchor {
        out.push_str("use bevy::sprite::Anchor;\n");
    }
    out.push('\n');
    out.push_str(&bodies.join("\n\n"));
    out.push('\n');
    out
}

/// Drift pin (B12 pattern): the committed BSN export is exactly what
/// the emitter produces from the committed Level-1 scene today.
#[test]
fn bsn_export_level1_matches_emitter_output() {
    let doc = committed_level_asset(1);
    let emitted = emit_level1_bsn(&doc);
    let committed =
        std::fs::read_to_string(game_path("export/level1.bsn")).expect("committed BSN readable");
    assert_eq!(
        emitted.trim_end(),
        committed.trim_end(),
        "BSN drift: regenerate with \
         `bld rust cargo test -p editor-application --test forest_adventure \
         -- --ignored regenerate_level1_bsn`"
    );
}

#[test]
#[ignore = "regenerator — run with --ignored to rewrite export/level1.bsn"]
fn regenerate_level1_bsn() {
    let doc = committed_level_asset(1);
    let emitted = emit_level1_bsn(&doc);
    std::fs::write(game_path("export/level1.bsn"), &emitted).expect("write regenerated BSN");
}
