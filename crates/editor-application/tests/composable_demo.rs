//! Composable technical demo (TASK-205 / B15 successor): three
//! small technical scenes built from empty through public
//! interfaces only (`examples/composable-demo/build_demo.py` via
//! `editor-sdk-server`), each isolating one composition of
//! platformer-kit primitives on the shared product runtime
//! (`gameplay-runtime`, TASK-190/203). This test is the executable
//! acceptance for the demo folder; no rule lives here — scripts
//! inject inputs and read the public `MatchState` only.
//!
//! Adapters (mirroring `forest_adventure.rs`):
//!
//! 1. **headless-loader** — `HeadlessRunner` over each committed
//!    `examples/composable-demo/scenes/*.scene.json`, driven by the
//!    versioned input scripts in `scripts/` (the same files the
//!    product binary `play-scene` consumes):
//!    - `hop-pickups`: WIN tick 11 score 2/2; grounded run LOSE
//!      hazard tick 6 score 1/2.
//!    - `patrol-dodge`: WIN tick 15 score 2/2; grounded run LOSE
//!      enemy tick 11 score 1/2.
//!    - `score-gate`: WIN tick 15 score 1/1; straight run to the
//!      goal stays `playing` (pickup gate); idling LOSE enemy
//!      tick 15 score 0/1.
//! 2. **persistent-authored** — `hop-pickups` authored from empty in
//!    a temp project through SDK CLI-parity args, played via
//!    `runtime.launch`/`runtime.step`; after a server restart the
//!    native session `open` + relaunch reproduces the initial
//!    snapshot (the GUI-session load path; browser preview is
//!    NOT_RUN — see `examples/composable-demo/DEFECTS.md`).
//! 3. **export (BSN)** — each scenario's committed per-entity BSN
//!    (`examples/composable-demo/export/*.bsn`, pinned against the
//!    public emitter) compiled under the shared bundle reproduces
//!    its WIN.
//!
//! Run explicitly:
//!
//! ```text
//! bld rust cargo test -p editor-application --test composable_demo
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
    DEFAULT_TICK_DT_SECS, HeadlessRunner, MatchOutcome, MatchState, Pickup, SceneSnapshot,
    TickInput, add_gameplay_plugins, apply_tick_input, insert_missing_gameplay_markers,
    reset_match_state, set_manual_clock,
};
use serde_json::{Value, json};

mod bsn_hop {
    use examples_bevy_harness::{EnemyPatrol, PlayerController};

    include!("../../../examples/composable-demo/export/hop-pickups.bsn");
}

mod bsn_patrol {
    use examples_bevy_harness::{EnemyPatrol, PlayerController};

    include!("../../../examples/composable-demo/export/patrol-dodge.bsn");
}

mod bsn_gate {
    use examples_bevy_harness::{EnemyPatrol, PlayerController};

    include!("../../../examples/composable-demo/export/score-gate.bsn");
}

const DEMO_DIR: &str = "../../examples/composable-demo";

fn demo_path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(DEMO_DIR).join(rel)
}

/// Parse a versioned input script (same tokens as `play-scene`).
fn parse_script(rel: &str) -> Vec<TickInput> {
    let text = std::fs::read_to_string(demo_path(rel)).expect("script readable");
    let mut out = Vec::new();
    for tok in text.split(|c: char| c.is_whitespace() || c == ',') {
        if tok.is_empty() || tok.starts_with('#') {
            continue;
        }
        out.push(match tok.to_ascii_uppercase().as_str() {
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
            other => panic!("unknown script token {other} in {rel}"),
        });
    }
    assert!(!out.is_empty(), "script {rel} has tokens");
    out
}

/// Convert a committed editor scene JSON into the SceneAssetDocument
/// the headless loader spawns (same flat conversion as forest).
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

fn committed_asset(scenario: &str) -> editor_bevy::scene_asset::SceneAssetDocument {
    let rel = format!("scenes/{scenario}.scene.json");
    let raw = std::fs::read_to_string(demo_path(&rel)).expect("committed scene readable");
    let doc: Value = serde_json::from_str(&raw).expect("scene JSON parses");
    editor_scene_to_asset(&doc, &format!("scenes/{scenario}"))
}

fn headless_runner(scenario: &str) -> HeadlessRunner {
    let logical = format!("scenes/{scenario}");
    let asset = committed_asset(scenario);
    HeadlessRunner::new(&BTreeMap::from([(logical, asset)]))
}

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

/// Feed a script until terminal or exhaustion; return final state.
fn run_headless(scenario: &str, script: &[TickInput]) -> (HeadlessRunner, MatchState) {
    let mut runner = headless_runner(scenario);
    for input in script {
        runner.tick(*input);
        if runner.match_state().outcome.is_terminal() {
            break;
        }
    }
    let state = runner.match_state().clone();
    (runner, state)
}

// --- Adapter 1 tests: headless over committed scenes + scripts -----------

#[test]
fn hop_pickups_wins_and_grounded_run_loses_on_hazard() {
    let win = parse_script("scripts/hop-pickups-win.txt");
    let (runner, state) = run_headless("hop-pickups", &win);
    assert_eq!(state.outcome, MatchOutcome::Win, "hop WIN: {state:?}");
    assert_eq!(state.outcome_tick, Some(11), "hop WIN tick");
    assert_eq!(state.score, 2);
    assert_eq!(state.total_pickups, 2);
    assert_eq!(remaining_pickups(&runner), 0);

    let lose = parse_script("scripts/hop-pickups-lose-hazard.txt");
    let (_, state) = run_headless("hop-pickups", &lose);
    assert_eq!(state.outcome, MatchOutcome::LoseHazard, "hop LOSE: {state:?}");
    assert_eq!(state.outcome_tick, Some(6), "hop hazard LOSE tick");
    assert_eq!(state.score, 1, "grounded pickup already collected");
}

#[test]
fn patrol_dodge_wins_with_timed_jump_and_grounded_run_loses() {
    let win = parse_script("scripts/patrol-dodge-win.txt");
    let (runner, state) = run_headless("patrol-dodge", &win);
    assert_eq!(state.outcome, MatchOutcome::Win, "patrol WIN: {state:?}");
    assert_eq!(state.outcome_tick, Some(15), "patrol WIN tick");
    assert_eq!(state.score, 2);
    assert_eq!(state.total_pickups, 2);
    assert_eq!(remaining_pickups(&runner), 0);

    let lose = parse_script("scripts/patrol-dodge-lose-enemy.txt");
    let (_, state) = run_headless("patrol-dodge", &lose);
    assert_eq!(state.outcome, MatchOutcome::LoseEnemy, "patrol LOSE: {state:?}");
    assert_eq!(state.outcome_tick, Some(11), "patrol enemy LOSE tick");
    assert_eq!(state.score, 1);
}

#[test]
fn score_gate_requires_every_pickup_and_idle_loses() {
    let win = parse_script("scripts/score-gate-win.txt");
    let (runner, state) = run_headless("score-gate", &win);
    assert_eq!(state.outcome, MatchOutcome::Win, "gate WIN: {state:?}");
    assert_eq!(state.outcome_tick, Some(15), "gate WIN tick");
    assert_eq!(state.score, 1);
    assert_eq!(state.total_pickups, 1);
    assert_eq!(remaining_pickups(&runner), 0);

    // Reaching the goal without the pickup must NOT win.
    let gate = parse_script("scripts/score-gate-gate.txt");
    let (_, state) = run_headless("score-gate", &gate);
    assert_eq!(state.outcome, MatchOutcome::Playing, "gate holds: {state:?}");
    assert_eq!(state.score, 0);

    let lose = parse_script("scripts/score-gate-lose-enemy.txt");
    let (_, state) = run_headless("score-gate", &lose);
    assert_eq!(state.outcome, MatchOutcome::LoseEnemy, "gate LOSE: {state:?}");
    assert_eq!(state.outcome_tick, Some(15), "idle enemy LOSE tick");
    assert_eq!(state.score, 0);
}

// --- Adapter 3: BSN export profile ---------------------------------------
// Per-entity spawn fns only (emitter walks first entity tree — forest
// DEFECTS.md D8). Sprites carry empty asset handles here.

fn spawn_hop_all(mut commands: Commands) {
    bsn_hop::spawn_composable_demo_hop_pickups_player(commands.reborrow());
    bsn_hop::spawn_composable_demo_hop_pickups_ground(commands.reborrow());
    bsn_hop::spawn_composable_demo_hop_pickups_platform_a(commands.reborrow());
    bsn_hop::spawn_composable_demo_hop_pickups_enemy(commands.reborrow());
    bsn_hop::spawn_composable_demo_hop_pickups_pickup_1(commands.reborrow());
    bsn_hop::spawn_composable_demo_hop_pickups_pickup_2(commands.reborrow());
    bsn_hop::spawn_composable_demo_hop_pickups_hazard(commands.reborrow());
    bsn_hop::spawn_composable_demo_hop_pickups_goal(commands);
}

fn spawn_patrol_all(mut commands: Commands) {
    bsn_patrol::spawn_composable_demo_patrol_dodge_player(commands.reborrow());
    bsn_patrol::spawn_composable_demo_patrol_dodge_ground(commands.reborrow());
    bsn_patrol::spawn_composable_demo_patrol_dodge_platform_b(commands.reborrow());
    bsn_patrol::spawn_composable_demo_patrol_dodge_enemy(commands.reborrow());
    bsn_patrol::spawn_composable_demo_patrol_dodge_pickup_1(commands.reborrow());
    bsn_patrol::spawn_composable_demo_patrol_dodge_pickup_2(commands.reborrow());
    bsn_patrol::spawn_composable_demo_patrol_dodge_goal(commands);
}

fn spawn_gate_all(mut commands: Commands) {
    bsn_gate::spawn_composable_demo_score_gate_player(commands.reborrow());
    bsn_gate::spawn_composable_demo_score_gate_ground(commands.reborrow());
    bsn_gate::spawn_composable_demo_score_gate_platform_a(commands.reborrow());
    bsn_gate::spawn_composable_demo_score_gate_enemy(commands.reborrow());
    bsn_gate::spawn_composable_demo_score_gate_pickup_1(commands.reborrow());
    bsn_gate::spawn_composable_demo_score_gate_goal(commands);
}

/// Run the WIN script over a BSN-compiled spawn under the shared
/// bundle; return the final match state.
fn run_bsn_win(spawn: fn(Commands), script: &[TickInput]) -> MatchState {
    let tick_dt = Duration::from_secs_f32(DEFAULT_TICK_DT_SECS);
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(bevy::input::InputPlugin);
    app.add_plugins((AssetPlugin::default(), BevyScenePlugin));
    app.add_plugins(bevy::image::ImagePlugin::default());
    add_gameplay_plugins(&mut app, true);
    app.add_systems(Startup, spawn);
    set_manual_clock(app.world_mut(), Duration::ZERO);
    app.update();
    insert_missing_gameplay_markers(app.world_mut());
    reset_match_state(app.world_mut());
    for input in script {
        apply_tick_input(app.world_mut(), input);
        set_manual_clock(app.world_mut(), tick_dt);
        app.update();
        if app.world().resource::<MatchState>().outcome.is_terminal() {
            break;
        }
    }
    app.world().resource::<MatchState>().clone()
}

#[test]
fn bsn_exports_reproduce_each_win() {
    let hop = run_bsn_win(
        spawn_hop_all,
        &parse_script("scripts/hop-pickups-win.txt"),
    );
    assert_eq!(hop.outcome, MatchOutcome::Win, "BSN hop WIN: {hop:?}");
    assert_eq!(hop.outcome_tick, Some(11));
    assert_eq!(hop.score, 2);

    let patrol = run_bsn_win(
        spawn_patrol_all,
        &parse_script("scripts/patrol-dodge-win.txt"),
    );
    assert_eq!(patrol.outcome, MatchOutcome::Win, "BSN patrol WIN: {patrol:?}");
    assert_eq!(patrol.outcome_tick, Some(15));
    assert_eq!(patrol.score, 2);

    let gate = run_bsn_win(
        spawn_gate_all,
        &parse_script("scripts/score-gate-win.txt"),
    );
    assert_eq!(gate.outcome, MatchOutcome::Win, "BSN gate WIN: {gate:?}");
    assert_eq!(gate.outcome_tick, Some(15));
    assert_eq!(gate.score, 1);
}

// --- BSN emitter drift pin + regenerator ---------------------------------

/// Per-entity BSN export (forest emit pattern): run the public
/// emitter once per entity document, concatenated under one header.
fn emit_scenario_bsn(
    scenario: &str,
    doc: &editor_bevy::scene_asset::SceneAssetDocument,
) -> String {
    let prefix = format!(
        "composable_demo_{}",
        scenario.replace('-', "_")
    );
    let mut bodies: Vec<String> = Vec::new();
    let mut needs_anchor = false;
    for entity in &doc.entities {
        let mut one = doc.clone();
        one.entities = vec![entity.clone()];
        let scene_name = format!("{prefix}_{}", entity.local_id.0);
        let result = editor_bevy::bsn_codegen::emit_bsn_source_from_document(&one, &scene_name);
        assert!(
            result.warnings.is_empty(),
            "{scenario} entity {} emits without warnings, got: {:?}",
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
         // Per-entity export (one spawn fn per entity; forest DEFECTS.md D8).\n\
         // Regenerate: bld rust cargo test -p editor-application \\\n\
         //   --test composable_demo -- --ignored regenerate_composable_demo_bsn\n\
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

const SCENARIOS: [&str; 3] = ["hop-pickups", "patrol-dodge", "score-gate"];

#[test]
fn bsn_exports_match_emitter_output() {
    for scenario in SCENARIOS {
        let emitted = emit_scenario_bsn(scenario, &committed_asset(scenario));
        let committed = std::fs::read_to_string(demo_path(&format!("export/{scenario}.bsn")))
            .expect("committed BSN readable");
        assert_eq!(
            emitted.trim_end(),
            committed.trim_end(),
            "BSN drift for {scenario}: regenerate with \
             `bld rust cargo test -p editor-application --test composable_demo \
             -- --ignored regenerate_composable_demo_bsn`"
        );
    }
}

#[test]
#[ignore = "regenerator — run with --ignored to rewrite export/*.bsn"]
fn regenerate_composable_demo_bsn() {
    for scenario in SCENARIOS {
        let emitted = emit_scenario_bsn(scenario, &committed_asset(scenario));
        std::fs::write(demo_path(&format!("export/{scenario}.bsn")), &emitted)
            .expect("write regenerated BSN");
    }
}

// --- Adapter 2: persistent SDK server (author from empty + play + reopen) --

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-composable205-{tag}-{}-{nanos}",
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
        "editor-sdk-server binary at {}",
        candidate.display()
    );
    candidate
}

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

fn sprite_json(r: f64, g: f64, b: f64, anchor: &str) -> Value {
    json!({
        "type_id": "editor.Sprite2D",
        "values": {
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

/// Author `hop-pickups` from empty — same layout `build_demo.py`
/// writes, re-entered here through the public ops only.
fn author_hop_pickups(client: &mut SdkClient, dir: &str) {
    let scene = "scenes/hop-pickups.scene.json";
    client.args_ok(vec![
        "create".into(),
        "--project-dir".into(),
        dir.into(),
        "--path".into(),
        scene.into(),
        "--scene-id".into(),
        "hop-pickups".into(),
        "--name".into(),
        "Hop Pickups: jump the hazard".into(),
    ]);
    let mut entities: Vec<(&str, &str, Vec<Value>)> = Vec::new();
    let mut player = base_components(
        "Player",
        0.0,
        0.0,
        1.0,
        1.0,
        sprite_json(0.25, 0.85, 0.35, "Center"),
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
            sprite_json(0.3, 0.6, 0.3, "BottomCenter"),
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
            sprite_json(0.55, 0.38, 0.2, "Center"),
        ),
    ));
    let mut enemy = base_components(
        "Enemy",
        -200.0,
        0.0,
        1.0,
        1.0,
        sprite_json(0.85, 0.3, 0.2, "Center"),
    );
    enemy.push(json!({"type_id": "game.EnemyPatrol",
                      "values": {"speed": 60.0, "patrol_range": 60.0}}));
    entities.push(("enemy", "Enemy", enemy));
    for (id, x, y) in [("pickup_1", 60.0, 0.0), ("pickup_2", 200.0, 40.0)] {
        entities.push((
            id,
            "Pickup",
            base_components("Pickup", x, y, 1.0, 1.0, sprite_json(0.95, 0.8, 0.2, "Center")),
        ));
    }
    entities.push((
        "hazard",
        "Hazard",
        base_components("Hazard", 140.0, 0.0, 1.0, 1.0, sprite_json(0.9, 0.15, 0.5, "Center")),
    ));
    entities.push((
        "goal",
        "Goal",
        base_components("Goal", 240.0, 40.0, 1.0, 1.0, sprite_json(0.4, 0.95, 0.95, "Center")),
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
    for (field, value) in [("jump_force", "400.0"), ("speed", "200.0")] {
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
            field.into(),
            "--value".into(),
            value.into(),
        ]);
    }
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
        json!({"path": "scenes/hop-pickups.scene.json"}),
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

#[test]
fn hop_pickups_authored_from_empty_wins_and_reopens() {
    use examples_bevy_harness::{ANALYTIC_TOLERANCE, POSITION_TOLERANCE, assert_position_near};

    let script = parse_script("scripts/hop-pickups-win.txt");
    let project = TempDir::new("hop");
    let dir = project.0.clone();
    let dir_str = dir.to_string_lossy().to_string();

    let first_initial;
    {
        let mut client = SdkClient::spawn(&dir);
        author_hop_pickups(&mut client, &dir_str);
        let (session_id, initial, launched) = runtime_launch(&mut client);
        first_initial = initial;
        assert_eq!(launched["match_outcome"], json!("playing"));
        assert_eq!(launched["score"], json!(0));
        assert_eq!(launched["total_pickups"], json!(2));
        let mut final_snapshot = launched;
        for input in &script {
            let stepped = client.method_ok(
                "runtime.step",
                json!({
                    "session_id": session_id,
                    "ticks": 1,
                    "input": {"left": input.left, "right": input.right, "jump": input.jump},
                }),
            );
            final_snapshot = stepped["snapshot"].clone();
        }
        assert_eq!(final_snapshot["match_outcome"], json!("win"));
        assert_eq!(final_snapshot["outcome_tick"], json!(11));
        assert_eq!(final_snapshot["score"], json!(2));
        let final_snap = snapshot_from_json(&final_snapshot);
        assert_position_near(
            &final_snap,
            "Player",
            [220.0, 40.0],
            ANALYTIC_TOLERANCE,
        )
        .expect("persistent final player position");
        client.method_ok("runtime.close", json!({"session_id": session_id}));
        let _ = client.call(json!({"method": "session.close", "params": {}}));
    }

    // Native GUI-session load path: save -> restart -> open -> relaunch
    // reproduces the authored state and the initial snapshot.
    let mut client = SdkClient::spawn(&dir);
    let opened = client.args_ok(vec![
        "open".into(),
        "--project-dir".into(),
        dir_str.clone(),
        "--path".into(),
        "scenes/hop-pickups.scene.json".into(),
    ]);
    let entities = opened["scene"]["entities"]
        .as_array()
        .expect("reopened scene entities");
    let names: Vec<&str> = entities
        .iter()
        .map(|e| e["name"].as_str().expect("entity name"))
        .collect();
    assert_eq!(names.iter().filter(|n| **n == "Pickup").count(), 2);
    assert!(names.contains(&"Player") && names.contains(&"Enemy"));
    assert!(names.contains(&"Goal") && names.contains(&"Hazard"));
    let (session_id, relaunched, relaunched_raw) = runtime_launch(&mut client);
    assert_eq!(relaunched_raw["total_pickups"], json!(2));
    first_initial
        .compare(&relaunched, POSITION_TOLERANCE)
        .expect("relaunch after restart reproduces the initial state");
    client.method_ok("runtime.close", json!({"session_id": session_id}));
    let _ = client.call(json!({"method": "session.close", "params": {}}));
}
