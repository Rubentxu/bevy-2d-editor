//! Composition Lab (TASK-245 / R12; successor of the TASK-205
//! composable demo): one playable technical scene built from
//! empty through public interfaces only
//! (`examples/composition-lab/build_lab.py` via
//! `editor-sdk-server`), composing explorer + creatures +
//! mechanism on the shared product runtime, plus the TASK-241
//! blueprint/derivative composition witnessed end to end. No
//! rule lives here — scripts inject inputs and read the public
//! `MatchState` only; no core crate was edited for this Lab
//! (frictions are registered in `examples/composition-lab/DEFECTS.md`).
//!
//! Adapters (mirroring `composable_demo.rs` / `forest_adventure.rs`):
//!
//! 1. **headless-loader** — `HeadlessRunner` over the committed
//!    `examples/composition-lab/scenes/composition-lab.scene.json`,
//!    driven by the versioned scripts in `scripts/` (the same
//!    files `play-scene` consumes): WIN tick 19 score 2/2;
//!    grounded run LOSE hazard tick 6; idle LOSE enemy tick 15
//!    (creature instance A); goal without every pickup stays
//!    `playing` (mechanism gate, score 1/2 at tick 14); restart
//!    restores the initial snapshot exactly; BOTH creature
//!    instances patrol (two `EnemyPatrol` entities travelling).
//! 2. **persistent-authored** — the Lab authored from empty in a
//!    temp project through SDK CLI-parity args (entities,
//!    `component-set-field`, and the rig ops `rig-create` biped /
//!    walk clip / `rig-add-instance` / pose variant / select
//!    source — one definition, two instances), played via
//!    `runtime.launch`/`runtime.step` to WIN; after a server
//!    restart the native session `open` returns the same scene
//!    with the rig definition/instances intact and the variant
//!    pose diverging from the source, and relaunch reproduces
//!    the initial snapshot (the GUI-session load path; browser
//!    preview is NOT_RUN — see the Lab DEFECTS.md). The reopened
//!    document is also fed to the TASK-242 Asset/Motion Doctor
//!    (`check --document`) and its measured findings are asserted
//!    exactly as observed (see the doctor test's registry note).
//! 3. **export (BSN)** — the committed per-entity BSN
//!    (`examples/composition-lab/export/composition-lab.bsn`,
//!    pinned against the public emitter) compiled under the
//!    shared bundle reproduces the WIN.
//! 4. **blueprints + derivatives** — C09 registry execution of
//!    `gen.character.biped` / `gen.character.creature` /
//!    `gen.rig.mechanical` (the TASK-241 candidates), publication
//!    as C02 derivatives, the model blueprint composition
//!    (TASK-235 one-definition variants + baked colliders), and
//!    Bevy reproduction of explorer/creature/mechanism rigs via
//!    the TASK-237 runtime (`spawn_rig_studio`): walk FK and
//!    skinned deformation coincide with the pure model, and
//!    re-posing the explorer variant leaves the source instance
//!    untouched. GPU pixel rendering and the browser GUI are
//!    NOT_RUN (declared; no pixel claim is made here).
//!
//! Two declared levels (TASK-293, audit 2026-12 H4 — this suite
//! measured ~48,54 s in debug, TASK-274):
//!
//! - **Fast level (default run)** — adapters 1+3 (headless over the
//!   committed scene, BSN export pin/reproduction) plus the pure
//!   factors of adapter 4 (blueprint generation/composition and
//!   generator/derivative execution, no Bevy `App`, no server).
//!   A plain focal run executes only this level:
//!
//!   ```text
//!   PKG_CONFIG_PATH=/tmp/alsa-shim.TD0FKx CARGO_TARGET_DIR=$PWD/target \
//!     bld rust cargo test -p editor-application --test composition_lab
//!   ```
//!
//! - **Slow level (`#[ignore]`d)** — adapter 2 (authored-from-empty:
//!   spawns the real `editor-sdk-server` twice with a restart) and
//!   the Bevy-reproduction factors of adapter 4 (full rig `App` per
//!   test). These run only by explicit name filter, in `--release`,
//!   from the `composition-lab-slow` stage of
//!   `pipelines/ci/full.pipeline.kts` (the stage that already ran
//!   this suite inside the workspace `--release` step):
//!
//!   ```text
//!   bld rust cargo test -p editor-application --test composition_lab \
//!     --release --locked -- --ignored \
//!     lab_authored_from_empty_wins_and_reopens_with_rig \
//!     explorer_blueprint_variants_reproduce_in_bevy \
//!     creature_blueprint_variants_reproduce_in_bevy \
//!     mechanism_rig_reproduces_in_bevy
//!   ```
//!
//! The regenerator test stays `#[ignore]`d under its own separate
//! contract and is never matched by the slow-level filters above.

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
    DEFAULT_TICK_DT_SECS, EnemyPatrol, HeadlessRunner, MatchOutcome, MatchState, POSITION_TOLERANCE,
    Pickup, SceneSnapshot, TickInput, add_gameplay_plugins, apply_tick_input,
    insert_missing_gameplay_markers, reset_match_state, set_manual_clock, snapshot_scene,
};
use serde_json::{Value, json};

mod bsn_lab {
    use examples_bevy_harness::{EnemyPatrol, PlayerController};

    include!("../../../examples/composition-lab/export/composition-lab.bsn");
}

const LAB_DIR: &str = "../../examples/composition-lab";
const SCENE: &str = "composition-lab";
const SCENE_PATH: &str = "scenes/composition-lab.scene.json";

fn lab_path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(LAB_DIR).join(rel)
}

/// Parse a versioned input script (same tokens as `play-scene`).
fn parse_script(rel: &str) -> Vec<TickInput> {
    let text = std::fs::read_to_string(lab_path(rel)).expect("script readable");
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
            other => panic!("unknown script token {other} in {rel} (RESTART is play-scene/runner level)"),
        });
    }
    assert!(!out.is_empty(), "script {rel} has tokens");
    out
}

/// Convert a committed editor scene JSON into the SceneAssetDocument
/// the headless loader spawns (same flat conversion as forest/demo;
/// the rig_studio extension is dropped here — the loader spawns
/// entities, the rig witness runs through the rig runtime).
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

fn committed_asset() -> editor_bevy::scene_asset::SceneAssetDocument {
    let raw = std::fs::read_to_string(lab_path(&format!("scenes/{SCENE}.scene.json")))
        .expect("committed scene readable");
    let doc: Value = serde_json::from_str(&raw).expect("scene JSON parses");
    editor_scene_to_asset(&doc, &format!("scenes/{SCENE}"))
}

fn headless_runner() -> HeadlessRunner {
    let logical = format!("scenes/{SCENE}");
    let asset = committed_asset();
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

/// Sorted x positions of every patrolling creature instance.
fn patrol_xs(runner: &HeadlessRunner) -> Vec<f32> {
    let world = runner.world();
    let mut xs = Vec::new();
    for e in world.iter_entities() {
        let id = e.id();
        if world.get::<EnemyPatrol>(id).is_some() {
            if let Some(t) = world.get::<Transform>(id) {
                xs.push(t.translation.x);
            }
        }
    }
    xs.sort_by(|a, b| a.total_cmp(b));
    xs
}

/// Feed a script until terminal or exhaustion; return final state.
fn run_headless(script: &[TickInput]) -> (HeadlessRunner, MatchState) {
    let mut runner = headless_runner();
    for input in script {
        runner.tick(*input);
        if runner.match_state().outcome.is_terminal() {
            break;
        }
    }
    let state = runner.match_state().clone();
    (runner, state)
}

// --- Adapter 1 tests: headless over the committed scene + scripts --------

#[test]
fn lab_win_collects_both_pickups_and_reaches_gate() {
    let win = parse_script("scripts/win.txt");
    let (runner, state) = run_headless(&win);
    assert_eq!(state.outcome, MatchOutcome::Win, "lab WIN: {state:?}");
    assert_eq!(state.outcome_tick, Some(19), "lab WIN tick");
    assert_eq!(state.score, 2);
    assert_eq!(state.total_pickups, 2);
    assert_eq!(remaining_pickups(&runner), 0);
}

#[test]
fn lab_grounded_run_loses_on_hazard() {
    let lose = parse_script("scripts/lose-hazard.txt");
    let (_, state) = run_headless(&lose);
    assert_eq!(state.outcome, MatchOutcome::LoseHazard, "hazard LOSE: {state:?}");
    assert_eq!(state.outcome_tick, Some(6), "hazard LOSE tick");
    assert_eq!(state.score, 0);
}

#[test]
fn lab_idle_loses_to_creature_a() {
    let lose = parse_script("scripts/lose-enemy.txt");
    let (_, state) = run_headless(&lose);
    assert_eq!(state.outcome, MatchOutcome::LoseEnemy, "enemy LOSE: {state:?}");
    assert_eq!(state.outcome_tick, Some(15), "idle enemy LOSE tick");
    assert_eq!(state.score, 0);
}

#[test]
fn lab_goal_without_every_pickup_stays_playing() {
    let gate = parse_script("scripts/gate.txt");
    let (_, state) = run_headless(&gate);
    assert_eq!(state.outcome, MatchOutcome::Playing, "gate holds: {state:?}");
    assert_eq!(state.tick, 14);
    assert_eq!(state.score, 1, "only the airborne pickup was collected");
    assert_eq!(state.total_pickups, 2);
}

#[test]
fn lab_restart_restores_initial_state_exactly() {
    let mut runner = headless_runner();
    let initial = snapshot_scene(runner.world());
    // Wander (collecting nothing yet terminal): L,L then R.
    for input in [TickInput::LEFT, TickInput::LEFT, TickInput::RIGHT] {
        runner.tick(input);
    }
    runner.restart();
    assert_eq!(runner.tick_count(), 0, "restart resets the tick counter");
    let state = runner.match_state();
    assert_eq!(state.outcome, MatchOutcome::Playing);
    assert_eq!(state.score, 0);
    assert_eq!(state.total_pickups, 2);
    assert_eq!(remaining_pickups(&runner), 2);
    snapshot_scene(runner.world())
        .compare(&initial, POSITION_TOLERANCE)
        .expect("restart restores the initial snapshot exactly");
    // And the match is winnable again from the restored state.
    let win = parse_script("scripts/win.txt");
    let (_, state) = {
        let mut r = runner;
        for input in &win {
            r.tick(*input);
            if r.match_state().outcome.is_terminal() {
                break;
            }
        }
        let s = r.match_state().clone();
        (r, s)
    };
    assert_eq!(state.outcome, MatchOutcome::Win);
    assert_eq!(state.outcome_tick, Some(19));
}

#[test]
fn lab_both_creature_instances_patrol() {
    let mut runner = headless_runner();
    let before = patrol_xs(&runner);
    assert_eq!(before.len(), 2, "two creature instances: {before:?}");
    assert_eq!(before, vec![-300.0, -120.0]);
    for _ in 0..10 {
        runner.tick(TickInput::NONE);
    }
    let after = patrol_xs(&runner);
    assert_eq!(after.len(), 2);
    // Instance B: -300 + 4*10 = -260 (inside its [-360,-240] lane).
    // Instance A: -120 + 6*10 = -60 (chasing, no reflection yet).
    assert_eq!(after, vec![-260.0, -60.0], "both instances travelled: {after:?}");
    assert_eq!(runner.match_state().outcome, MatchOutcome::Playing);
}

// --- Adapter 3: BSN export profile ---------------------------------------
// Per-entity spawn fns only (emitter walks first entity tree — forest
// DEFECTS.md D8 / Lab DEFECTS.md CL5).

fn spawn_lab_all(mut commands: Commands) {
    bsn_lab::spawn_composition_lab_player(commands.reborrow());
    bsn_lab::spawn_composition_lab_ground(commands.reborrow());
    bsn_lab::spawn_composition_lab_platform_a(commands.reborrow());
    bsn_lab::spawn_composition_lab_creature_a(commands.reborrow());
    bsn_lab::spawn_composition_lab_creature_b(commands.reborrow());
    bsn_lab::spawn_composition_lab_pickup_1(commands.reborrow());
    bsn_lab::spawn_composition_lab_pickup_2(commands.reborrow());
    bsn_lab::spawn_composition_lab_hazard(commands.reborrow());
    bsn_lab::spawn_composition_lab_goal(commands);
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
fn bsn_export_reproduces_the_win() {
    let win = run_bsn_win(spawn_lab_all, &parse_script("scripts/win.txt"));
    assert_eq!(win.outcome, MatchOutcome::Win, "BSN WIN: {win:?}");
    assert_eq!(win.outcome_tick, Some(19));
    assert_eq!(win.score, 2);
}

// --- BSN emitter drift pin + regenerator ---------------------------------

/// Per-entity BSN export (forest/composable emit pattern): run the
/// public emitter once per entity document, concatenated under one
/// header.
fn emit_lab_bsn(doc: &editor_bevy::scene_asset::SceneAssetDocument) -> String {
    let prefix = "composition_lab";
    let mut bodies: Vec<String> = Vec::new();
    let mut needs_anchor = false;
    for entity in &doc.entities {
        let mut one = doc.clone();
        one.entities = vec![entity.clone()];
        let scene_name = format!("{prefix}_{}", entity.local_id.0);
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
         // Per-entity export (one spawn fn per entity; forest DEFECTS.md D8).\n\
         // Regenerate: bld rust cargo test -p editor-application \\\n\
         //   --test composition_lab -- --ignored regenerate_composition_lab_bsn\n\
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

#[test]
fn bsn_export_matches_emitter_output() {
    let emitted = emit_lab_bsn(&committed_asset());
    let committed = std::fs::read_to_string(lab_path(&format!("export/{SCENE}.bsn")))
        .expect("committed BSN readable");
    assert_eq!(
        emitted.trim_end(),
        committed.trim_end(),
        "BSN drift for {SCENE}: regenerate with \
         `bld rust cargo test -p editor-application --test composition_lab \
         -- --ignored regenerate_composition_lab_bsn`"
    );
}

#[test]
#[ignore = "regenerator — run with --ignored to rewrite export/composition-lab.bsn"]
fn regenerate_composition_lab_bsn() {
    let emitted = emit_lab_bsn(&committed_asset());
    std::fs::write(lab_path(&format!("export/{SCENE}.bsn")), &emitted)
        .expect("write regenerated BSN");
}

// --- Adapter 2: persistent SDK server (author from empty + play + reopen) --
// Slow level (TASK-293): the single test below spawns the real
// `editor-sdk-server` twice (author+play, restart+reopen) and is
// `#[ignore]`d; it runs only via the explicit `--release` filters
// declared in the module header / full pipeline stage.

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-lab245-{tag}-{}-{nanos}",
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
    assert!(candidate.exists(), "SDK server binary at {}", candidate.display());
    candidate
}

/// Diagnostic hang-guard per RPC call (TASK-293): a response
/// slower than this means a hung server, not a spent budget —
/// the suite's cost lives in the slow level, not in call latency.
const RPC_DIAGNOSTIC_TIMEOUT: Duration = Duration::from_secs(10);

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
            match self.lines.recv_timeout(RPC_DIAGNOSTIC_TIMEOUT) {
                Ok(line) => {
                    let value: Value = serde_json::from_str(&line).expect("server line is JSON");
                    if value.get("id").and_then(Value::as_u64) == Some(id) {
                        return value;
                    }
                }
                Err(RecvTimeoutError::Timeout) => panic!(
                    "diagnostic RPC timeout after {RPC_DIAGNOSTIC_TIMEOUT:?} waiting for response {id} (hung server guard, TASK-293)"
                ),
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

fn rig_rev_of(envelope: &Value) -> String {
    envelope["rig_revision"]
        .as_str()
        .expect("mutation envelope carries rig_revision")
        .to_string()
}

/// Author the Lab from empty — the same ops `build_lab.py` runs,
/// re-entered here through the public SDK surface only (gameplay
/// entities + component edits + biped rig definition/instances).
fn author_lab(client: &mut SdkClient, dir: &str) {
    client.args_ok(vec![
        "create".into(),
        "--project-dir".into(),
        dir.into(),
        "--path".into(),
        SCENE_PATH.into(),
        "--scene-id".into(),
        SCENE.into(),
        "--name".into(),
        "Composition Lab: explorer, creatures, mechanism".into(),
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
            900.0,
            40.0,
            sprite_json(0.3, 0.6, 0.3, "BottomCenter"),
        ),
    ));
    entities.push((
        "platform_a",
        "PlatformA",
        base_components(
            "PlatformA",
            -160.0,
            100.0,
            160.0,
            24.0,
            sprite_json(0.55, 0.38, 0.2, "Center"),
        ),
    ));
    for (id, x, speed, range, color) in [
        ("creature_a", -120.0, 60.0, 120.0, (0.85, 0.3, 0.2)),
        ("creature_b", -300.0, 40.0, 60.0, (0.6, 0.3, 0.55)),
    ] {
        let mut creature = base_components(
            "Enemy",
            x,
            0.0,
            1.0,
            1.0,
            sprite_json(color.0, color.1, color.2, "Center"),
        );
        creature.push(json!({"type_id": "game.EnemyPatrol",
                             "values": {"speed": speed, "patrol_range": range}}));
        entities.push((id, "Enemy", creature));
    }
    for (id, x, y) in [("pickup_1", -60.0, 0.0), ("pickup_2", 200.0, 40.0)] {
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
        base_components("Goal", 280.0, 40.0, 1.0, 1.0, sprite_json(0.4, 0.95, 0.95, "Center")),
    ));
    for (id, name, comps) in entities {
        client.args_ok(vec![
            "entity-create".into(),
            "--project-dir".into(),
            dir.into(),
            "--path".into(),
            SCENE_PATH.into(),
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
            SCENE_PATH.into(),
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
    // Explorer rig through the public rig ops: one biped
    // definition, walk clip, second instance posed apart.
    let created = client.args_ok(vec![
        "rig-create".into(),
        "--project-dir".into(),
        dir.into(),
        "--path".into(),
        SCENE_PATH.into(),
        "--slug".into(),
        "biped".into(),
        "--size".into(),
        "180".into(),
        "--seed".into(),
        "42".into(),
        "--expected-revision".into(),
        "".into(),
    ]);
    let rev = rig_rev_of(&created);
    let walked = client.args_ok(vec![
        "rig-generate-walk-clip".into(),
        "--project-dir".into(),
        dir.into(),
        "--path".into(),
        SCENE_PATH.into(),
        "--clip-name".into(),
        "walk".into(),
        "--expected-revision".into(),
        rev,
    ]);
    let rev = rig_rev_of(&walked);
    let summary = client.args_ok(vec![
        "rig-get".into(),
        "--project-dir".into(),
        dir.into(),
        "--path".into(),
        SCENE_PATH.into(),
    ]);
    let rig = &summary["rig"];
    assert_eq!(rig["definition_ids"].as_array().unwrap().len(), 1);
    assert_eq!(rig["instance_ids"].as_array().unwrap().len(), 1);
    let definition_id = rig["definition_ids"][0].as_str().unwrap().to_string();
    let source_instance = rig["instance_ids"][0].as_str().unwrap().to_string();
    let added = client.args_ok(vec![
        "rig-add-instance".into(),
        "--project-dir".into(),
        dir.into(),
        "--path".into(),
        SCENE_PATH.into(),
        "--definition-id".into(),
        definition_id,
        "--instance-id".into(),
        "explorer_b".into(),
        "--expected-revision".into(),
        rev,
    ]);
    let rev = rig_rev_of(&added);
    let posed = client.args_ok(vec![
        "rig-set-instance-bone-rotation".into(),
        "--project-dir".into(),
        dir.into(),
        "--path".into(),
        SCENE_PATH.into(),
        "--instance-id".into(),
        "explorer_b".into(),
        "--bone".into(),
        "forearm_left".into(),
        "--rotation-rad".into(),
        "0.6".into(),
        "--expected-revision".into(),
        rev,
    ]);
    let rev = rig_rev_of(&posed);
    client.args_ok(vec![
        "rig-select-instance".into(),
        "--project-dir".into(),
        dir.into(),
        "--path".into(),
        SCENE_PATH.into(),
        "--instance-id".into(),
        source_instance,
        "--expected-revision".into(),
        rev,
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
    let launched = client.method_ok("runtime.launch", json!({"path": SCENE_PATH}));
    let session_id = launched["session_id"].as_str().expect("session id").to_string();
    let snapshot = launched["snapshot"].clone();
    (session_id, snapshot_from_json(&snapshot), snapshot)
}

#[test]
#[ignore = "slow level (TASK-293): spawns editor-sdk-server twice with restart; full pipeline composition-lab-slow stage (--release --ignored, by name)"]
fn lab_authored_from_empty_wins_and_reopens_with_rig() {
    use editor_model::document::{SceneDocument, Vec2};
    use editor_model::ids::StableId;
    use editor_model::rig::evaluate_fk;

    let script = parse_script("scripts/win.txt");
    let project = TempDir::new("author");
    let dir = project.0.clone();
    let dir_str = dir.to_string_lossy().to_string();

    let first_initial;
    {
        let mut client = SdkClient::spawn(&dir);
        author_lab(&mut client, &dir_str);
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
        assert_eq!(final_snapshot["outcome_tick"], json!(19));
        assert_eq!(final_snapshot["score"], json!(2));
        client.method_ok("runtime.close", json!({"session_id": session_id}));
        let _ = client.call(json!({"method": "session.close", "params": {}}));
    }

    // Native GUI-session load path: save -> restart -> open ->
    // relaunch reproduces the authored state and initial snapshot;
    // the rig definition/instances survive with the variant pose
    // diverging from the source instance (editability evidence).
    let mut client = SdkClient::spawn(&dir);
    let opened = client.args_ok(vec![
        "open".into(),
        "--project-dir".into(),
        dir_str.clone(),
        "--path".into(),
        SCENE_PATH.into(),
    ]);
    let entities = opened["scene"]["entities"]
        .as_array()
        .expect("reopened scene entities");
    let names: Vec<&str> = entities
        .iter()
        .map(|e| e["name"].as_str().expect("entity name"))
        .collect();
    assert_eq!(names.iter().filter(|n| **n == "Enemy").count(), 2);
    assert_eq!(names.iter().filter(|n| **n == "Pickup").count(), 2);
    assert!(names.contains(&"Player") && names.contains(&"Goal") && names.contains(&"Hazard"));

    let doc: SceneDocument =
        serde_json::from_value(opened["scene"].clone()).expect("stored scene parses");
    let state = doc.rig_studio().expect("rig state persisted in scene");
    assert_eq!(state.definitions.len(), 1, "one shared definition");
    assert_eq!(state.instances.len(), 2, "source + explorer_b variant");
    let variant_id = StableId::new("explorer_b");
    let source_id = state.instances.iter().find(|i| i.id != variant_id).unwrap().id.clone();
    assert_eq!(
        state.resolve_instance(&variant_id).unwrap().0.id,
        state.resolve_instance(&source_id).unwrap().0.id,
        "both instances share the one definition"
    );
    let (def, source) = state.resolve_instance(&source_id).unwrap();
    let (_, variant) = state.resolve_instance(&variant_id).unwrap();
    let hand = StableId::new("hand_left");
    let src_fk = evaluate_fk(&def.skeleton, Some(&source.pose)).unwrap();
    let var_fk = evaluate_fk(&def.skeleton, Some(&variant.pose)).unwrap();
    let src_hand = src_fk[&hand].apply(Vec2::new(0.0, 0.0));
    let var_hand = var_fk[&hand].apply(Vec2::new(0.0, 0.0));
    let moved = ((var_hand.x - src_hand.x).powi(2) + (var_hand.y - src_hand.y).powi(2)).sqrt();
    assert!(moved > 1.0, "variant forearm pose moves its hand (moved {moved})");

    // TASK-242 Doctor over the reopened Lab document (method +
    // measured evidence, asserted exactly as observed on this
    // revision): exit 0, zero measured (blocking) findings, and
    // one advisory naming_style judgment per biped template bone
    // (17) — the template's display names vs the doctor's
    // declared snake_case style. Registered as Lab DEFECTS.md CL7;
    // tightening this pin is deliberate when the product fixes it.
    let doc_file = project.0.join("doctor-doc.json");
    std::fs::write(&doc_file, serde_json::to_string(&opened["scene"]).unwrap()).unwrap();
    let report = editor_application::doctor_cli::execute(vec![
        "check".to_string(),
        "--document".to_string(),
        doc_file.to_string_lossy().into_owned(),
    ]);
    assert_eq!(report.exit_code, 0, "doctor stderr: {}", report.stderr);
    let payload: Value = serde_json::from_str(&report.stdout)
        .expect("doctor stdout is JSON");
    assert_eq!(payload["measured_count"], json!(0), "no blocking findings: {payload}");
    assert_eq!(payload["judgment_count"], json!(17), "one per template bone: {payload}");
    let judgments = payload["report"]["judgment"].as_array().expect("judgment array");
    assert_eq!(judgments.len(), 17);
    for j in judgments {
        assert_eq!(j["category"], json!("naming_style"), "judgment: {j}");
        assert_eq!(j["severity"], json!("advisory"), "judgment: {j}");
        assert_eq!(j["method"], json!("field_scan"), "judgment: {j}");
    }

    let (session_id, relaunched, relaunched_raw) = runtime_launch(&mut client);
    assert_eq!(relaunched_raw["total_pickups"], json!(2));
    first_initial
        .compare(&relaunched, POSITION_TOLERANCE)
        .expect("relaunch after restart reproduces the initial state");
    client.method_ok("runtime.close", json!({"session_id": session_id}));
    let _ = client.call(json!({"method": "session.close", "params": {}}));
}

// --- Adapter 4: blueprint/derivative composition (TASK-241 surfaces) ------
// TASK-293 level split by factor: the pure factors (blueprint
// generation/variant/document composition below, and generator +
// derivative execution in `blueprints_execute_and_publish_as_derivatives`)
// need no Bevy `App` and no server, so they run in the fast level —
// via the shared `*_pure*` helpers, whose assertions the slow Bevy
// reproduction tests re-run as their precondition. The reproduction
// tests themselves build a full rig `App` each and are slow-level
// (`#[ignore]`, explicit `--release` name filters; see header).

use bevy::mesh::{Mesh, VertexAttributeValues};
use bevy::sprite_render::ColorMaterial;
use bevy::transform::TransformPlugin;
use editor_bevy::rig_runtime::{
    RIG_INSTANCE_STAGGER_X, RIG_RUNTIME_TOLERANCE, RigInstanceRuntime, apply_instance_clip,
    apply_instance_pose, default_instance_transform, spawn_rig_studio,
};
use editor_model::character_blueprint::{
    BLUEPRINT_SKIN_B_ID, CharacterBlueprintParams, add_blueprint_variant,
    generate_character_blueprint,
};
use editor_model::command::Command as EditorCommand;
use editor_model::document::Vec2;
use editor_model::geometry::Affine2D;
use editor_model::ids::StableId;
use editor_model::physics::{
    AuthoredCollider, BakeOptions, ColliderRole, CollisionFilter, PhysicsMaterial,
    PhysicsStudioState, find_contacts,
};
use editor_model::rig::{Pose, Skeleton, evaluate_fk_with_root};
use editor_model::rig_studio::RigStudioState;
use editor_model::skinning::deform_mesh;

fn sid(s: &str) -> StableId {
    StableId::new(s)
}

fn build_rig_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(TransformPlugin);
    app.insert_resource(Assets::<Mesh>::default());
    app.insert_resource(Assets::<ColorMaterial>::default());
    app
}

fn world_affine(world: &World, entity: Entity) -> Affine2D {
    let global = world.get::<GlobalTransform>(entity).expect("GlobalTransform");
    let m = global.to_matrix();
    Affine2D {
        a: m.x_axis.x,
        b: m.x_axis.y,
        c: m.y_axis.x,
        d: m.y_axis.y,
        e: m.w_axis.x,
        f: m.w_axis.y,
    }
}

fn assert_instance_matches_pure(
    world: &World,
    live: &RigInstanceRuntime,
    skeleton: &Skeleton,
    pose: &Pose,
    root_index: usize,
    context: &str,
) {
    let root = Affine2D::translation(Vec2::new(root_index as f32 * RIG_INSTANCE_STAGGER_X, 0.0));
    let pure = evaluate_fk_with_root(skeleton, Some(pose), &root).unwrap();
    assert_eq!(live.rig.bones.len(), pure.len(), "{context}: bone count");
    for (id, expected) in &pure {
        let got = world_affine(world, live.rig.bones[id]);
        for (g, e, name) in [
            (got.a, expected.a, "a"),
            (got.b, expected.b, "b"),
            (got.c, expected.c, "c"),
            (got.d, expected.d, "d"),
            (got.e, expected.e, "e"),
            (got.f, expected.f, "f"),
        ] {
            assert!(
                (g - e).abs() <= RIG_RUNTIME_TOLERANCE,
                "{context}: bone {id} field {name}: bevy {g} vs pure {e}"
            );
        }
    }
}

fn bone_origins(world: &World, live: &RigInstanceRuntime) -> BTreeMap<StableId, Vec2> {
    live.rig
        .bones
        .iter()
        .map(|(id, entity)| {
            let a = world_affine(world, *entity);
            (id.clone(), a.apply(Vec2::new(0.0, 0.0)))
        })
        .collect()
}

fn stored_positions(world: &World, entity: Entity) -> Vec<[f32; 3]> {
    let mesh2d = world.get::<Mesh2d>(entity).expect("Mesh2d component");
    let mesh = world.resource::<Assets<Mesh>>().get(&mesh2d.0).expect("mesh asset loaded");
    match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(VertexAttributeValues::Float32x3(v)) => v.clone(),
        other => panic!("expected Float32x3 positions, got {other:?}"),
    }
}

fn assert_deformation_matches_pure(
    world: &World,
    live: &RigInstanceRuntime,
    state: &RigStudioState,
    instance_id: &StableId,
    pose: &Pose,
    context: &str,
) {
    let (def, _) = state.resolve_instance(instance_id).unwrap();
    let skinned = def.skinned_mesh.as_ref().expect("blueprint mesh");
    let entity = live.skinned_mesh.expect("skinned mesh spawned");
    let pure = deform_mesh(&def.skeleton, Some(pose), skinned).unwrap();
    let stored = stored_positions(world, entity);
    assert_eq!(stored.len(), pure.vertices.len(), "{context}: vertex count");
    for (i, (got, want)) in stored.iter().zip(&pure.vertices).enumerate() {
        assert!(
            (got[0] - want.x).abs() <= RIG_RUNTIME_TOLERANCE
                && (got[1] - want.y).abs() <= RIG_RUNTIME_TOLERANCE
                && got[2].abs() <= RIG_RUNTIME_TOLERANCE,
            "{context}: vertex {i}: bevy {got:?} vs pure ({:.4},{:.4})",
            want.x,
            want.y
        );
    }
}

/// Pure factor of the explorer blueprint composition (TASK-293
/// fast level): generation, variant, document commit through the
/// processor commands, and the baked-collider contact — every
/// assertion of the original test that needs no Bevy `App`. The
/// slow reproduction test below calls this helper as its
/// precondition, so no assertion is lost in the split.
fn explorer_blueprint_pure_state() -> (RigStudioState, StableId) {
    let outcome = generate_character_blueprint(&CharacterBlueprintParams::biped(42)).unwrap();
    let mut state = outcome.state.clone();
    let source_id = state.instances[0].id.clone();
    add_blueprint_variant(&mut state, sid("hero_b"), &sid(BLUEPRINT_SKIN_B_ID)).unwrap();
    assert_eq!(state.definitions.len(), 1, "variants share one definition");
    assert_eq!(state.instances.len(), 2);
    assert_eq!(outcome.colliders.len(), state.skeleton.bones.len());

    // Compose into a Bevy document through the existing commands
    // (rig studio + physics studio), exactly as TASK-241 proved.
    let physics = PhysicsStudioState {
        version: editor_model::physics::PHYSICS_STUDIO_FORMAT_VERSION,
        colliders: outcome.colliders.clone(),
    };
    let mut doc = editor_bevy::document::SceneDocument {
        version: "0.1".to_string(),
        scene_id: "lab-blueprint".to_string(),
        name: "Lab Blueprint".to_string(),
        entities: Vec::new(),
        instances: BTreeMap::new(),
        extension_data: BTreeMap::new(),
    };
    editor_bevy::processor::apply(
        &mut doc,
        &EditorCommand::SetRigStudioState { state: Some(state.clone()) },
    )
    .expect("rig blueprint commit");
    editor_bevy::processor::apply(
        &mut doc,
        &EditorCommand::SetPhysicsStudioState { state: Some(physics.clone()) },
    )
    .expect("physics blueprint commit");
    assert_eq!(doc.rig_studio().as_ref(), Some(&state));
    let chest = doc
        .physics_studio()
        .unwrap()
        .get_collider(&sid("collider_blueprint_chest"))
        .expect("chest collider in document")
        .clone();
    let twin = AuthoredCollider::bake(
        sid("collider_blueprint_chest_twin"),
        None,
        ColliderRole::Solid,
        PhysicsMaterial::default(),
        CollisionFilter::permissive(editor_model::physics::LAYER_PLAYER).unwrap(),
        chest.source.clone(),
        BakeOptions::default(),
    )
    .unwrap();
    let contacts = find_contacts(&[chest, twin]);
    assert_eq!(contacts.len(), 1);
    assert!(contacts[0].is_blocking(), "overlapping solids block");
    (state, source_id)
}

#[test]
fn explorer_blueprint_pure_composition() {
    let (_state, _source_id) = explorer_blueprint_pure_state();
}

#[test]
#[ignore = "slow level (TASK-293): builds a full Bevy rig App per test; full pipeline composition-lab-slow stage (--release --ignored, by name)"]
fn explorer_blueprint_variants_reproduce_in_bevy() {
    let (mut state, source_id) = explorer_blueprint_pure_state();

    // Materialize both instances of the one definition; walk at a
    // quarter cycle coincides with pure FK + pure deformation.
    let mut app = build_rig_app();
    let mut runtime = spawn_rig_studio(app.world_mut(), &state, &|_, index| {
        default_instance_transform(index)
    })
    .unwrap();
    assert_eq!(runtime.len(), 2);
    let def_skeleton = state.definitions[0].skeleton.clone();
    let walk = state
        .resolve_instance(&source_id)
        .unwrap()
        .1
        .clips
        .iter()
        .find(|c| c.name == "walk")
        .expect("baked walk")
        .clone();
    let t = walk.duration_ms * 0.25;
    let mut source_origins = BTreeMap::new();
    for (index, inst) in state.instances.iter().enumerate() {
        let (pose, _fired) =
            apply_instance_clip(app.world_mut(), &mut runtime, &state, &inst.id, t).unwrap();
        app.update();
        let live = runtime.get(&inst.id).unwrap();
        assert_instance_matches_pure(
            app.world(),
            live,
            &def_skeleton,
            &pose,
            index,
            &format!("explorer instance {} walk FK", inst.id),
        );
        assert_deformation_matches_pure(
            app.world(),
            live,
            &state,
            &inst.id,
            &pose,
            "explorer walk deformation",
        );
        if inst.id == source_id {
            source_origins = bone_origins(app.world(), live);
        }
    }

    // Independence: re-posing the variant moves only the variant.
    state
        .set_instance_bone_rotation(&sid("hero_b"), &sid("forearm_left"), 0.6, 0.0)
        .unwrap();
    apply_instance_pose(app.world_mut(), &runtime, &state, &sid("hero_b")).unwrap();
    app.update();
    let live_source = runtime.get(&source_id).unwrap();
    for (bone, before) in &source_origins {
        let after_affine = world_affine(app.world(), live_source.rig.bones[bone]);
        let after = after_affine.apply(Vec2::new(0.0, 0.0));
        assert!(
            (after.x - before.x).abs() <= RIG_RUNTIME_TOLERANCE
                && (after.y - before.y).abs() <= RIG_RUNTIME_TOLERANCE,
            "re-posing variant moved source bone {bone}"
        );
    }
}

/// Pure factor of the creature blueprint (TASK-293 fast level):
/// generation, variant, collider count and the baked walk —
/// every assertion of the original test that needs no Bevy
/// `App`. Re-run as precondition by the slow reproduction test.
fn creature_blueprint_pure_state() -> (RigStudioState, StableId, Skeleton) {
    let outcome = generate_character_blueprint(&CharacterBlueprintParams::creature(42)).unwrap();
    let mut state = outcome.state.clone();
    let source_id = state.instances[0].id.clone();
    add_blueprint_variant(&mut state, sid("beast_b"), &sid(BLUEPRINT_SKIN_B_ID)).unwrap();
    assert_eq!(state.definitions.len(), 1);
    assert_eq!(state.instances.len(), 2);
    assert_eq!(outcome.colliders.len(), state.skeleton.bones.len());
    let walk = state
        .instance(&sid("beast_b"))
        .unwrap()
        .clips
        .iter()
        .find(|c| c.name == "walk")
        .expect("creature walk baked");
    assert!(walk.duration_ms > 0.0);
    let skeleton = state
        .resolve_instance(&source_id)
        .unwrap()
        .0
        .clone()
        .skeleton;
    (state, source_id, skeleton)
}

#[test]
fn creature_blueprint_pure_generation() {
    let (_state, _source_id, _skeleton) = creature_blueprint_pure_state();
}

#[test]
#[ignore = "slow level (TASK-293): builds a full Bevy rig App per test; full pipeline composition-lab-slow stage (--release --ignored, by name)"]
fn creature_blueprint_variants_reproduce_in_bevy() {
    let (state, _source_id, def_skeleton) = creature_blueprint_pure_state();

    let mut app = build_rig_app();
    let mut runtime = spawn_rig_studio(app.world_mut(), &state, &|_, index| {
        default_instance_transform(index)
    })
    .unwrap();
    assert_eq!(runtime.len(), 2);
    let walk = state
        .instance(&sid("beast_b"))
        .unwrap()
        .clips
        .iter()
        .find(|c| c.name == "walk")
        .expect("creature walk baked")
        .clone();
    assert!(walk.duration_ms > 0.0);
    let t = walk.duration_ms * 0.25;
    for (index, inst) in state.instances.iter().enumerate() {
        let (pose, _fired) =
            apply_instance_clip(app.world_mut(), &mut runtime, &state, &inst.id, t).unwrap();
        app.update();
        let live = runtime.get(&inst.id).unwrap();
        assert_instance_matches_pure(
            app.world(),
            live,
            &def_skeleton,
            &pose,
            index,
            &format!("creature instance {} walk FK", inst.id),
        );
        assert_deformation_matches_pure(
            app.world(),
            live,
            &state,
            &inst.id,
            &pose,
            "creature walk deformation",
        );
    }
}

/// Pure factor of the mechanism rig (TASK-293 fast level): the
/// mechanical template as a plain C12 studio state via the model
/// API — the same `from_template` the SDK rig-create slug form
/// wraps — validated, with its bone count pinned. Re-run as
/// precondition by the slow reproduction test.
fn mechanism_rig_pure_state() -> RigStudioState {
    use editor_model::rig_templates::RigTemplateKind;

    let state = RigStudioState::from_template(
        RigTemplateKind::Mechanical,
        &RigTemplateKind::Mechanical.default_params(),
        42,
    )
    .unwrap();
    state.validate().unwrap();
    assert_eq!(state.skeleton.bones.len(), 8, "mechanical default bone count");
    state
}

#[test]
fn mechanism_rig_pure_template() {
    let _state = mechanism_rig_pure_state();
}

#[test]
#[ignore = "slow level (TASK-293): builds a full Bevy rig App per test; full pipeline composition-lab-slow stage (--release --ignored, by name)"]
fn mechanism_rig_reproduces_in_bevy() {
    // The mechanism piece: a mechanical rig template (the third
    // Lab facet) as a plain C12 studio state via the model API.
    let state = mechanism_rig_pure_state();
    let inst = &state.instances[0];
    let pose = inst.pose.clone();

    let mut app = build_rig_app();
    let runtime = spawn_rig_studio(app.world_mut(), &state, &|_, index| {
        default_instance_transform(index)
    })
    .unwrap();
    assert_eq!(runtime.len(), 1);
    apply_instance_pose(app.world_mut(), &runtime, &state, &inst.id).unwrap();
    app.update();
    let live = runtime.get(&inst.id).unwrap();
    assert_instance_matches_pure(
        app.world(),
        live,
        &state.skeleton,
        &pose,
        0,
        "mechanism rest FK",
    );
}

// Fast level by factor (TASK-293): registry execution and
// derivative publication over an in-memory store — no Bevy `App`,
// no SDK server — unlike the reproduction tests above.
#[test]
fn blueprints_execute_and_publish_as_derivatives() {
    use editor_application::InMemoryProjectStore;
    use editor_application::extension::ExtensionRegistry;
    use editor_application::extension::generator::{
        GenerateAndPublishRequest, GeneratorRegistry, PermissionGrants, execute_and_publish,
        execute_candidate, install_generator_from_dir,
    };
    use editor_model::recipes::{DerivativeId, Provenance, RecipeRegistry};
    use editor_model::rig::BoneRoleKind;
    use editor_model::rig_templates::{RigTemplateBundle, RigTemplateKind};
    use editor_model::time::Timestamp;

    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    let mut registry = GeneratorRegistry::with_builtins();
    let kit_dir = |name: &str| {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("kits/generators")
            .join(name)
    };
    for (kit, expect_id) in [
        ("character-biped", "gen.character.biped"),
        ("character-creature", "gen.character.creature"),
        ("rig-mechanical", "gen.rig.mechanical"),
    ] {
        let summary = install_generator_from_dir(
            &store,
            &mut extensions,
            &mut registry,
            &kit_dir(kit),
            PermissionGrants::default(),
        )
        .unwrap_or_else(|e| panic!("install {kit}: {e:?}"));
        assert_eq!(summary.id, expect_id);
    }

    let mut recipes = RecipeRegistry::new();
    for (generator_id, derivative_id) in [
        ("gen.character.biped", "lab-explorer-42"),
        ("gen.character.creature", "lab-creature-42"),
        ("gen.rig.mechanical", "lab-mechanism-42"),
    ] {
        let candidate = execute_candidate(&registry, generator_id, Some(42), &json!({}))
            .unwrap_or_else(|e| panic!("execute {generator_id}: {e:?}"));
        // Determinism: same seed, same bytes (hash twice).
        let again = execute_candidate(&registry, generator_id, Some(42), &json!({})).unwrap();
        assert_eq!(again.sha256_hex, candidate.sha256_hex, "{generator_id} hash twice");
        assert_eq!(again.bytes, candidate.bytes, "{generator_id} bytes twice");

        let outcome = execute_and_publish(
            &registry,
            &mut recipes,
            &GenerateAndPublishRequest {
                generator_id: generator_id.to_string(),
                derivative_id: derivative_id.to_string(),
                seed: Some(42),
                parameters: json!({}),
                expected_revision: None,
                published_at: Timestamp(100),
            },
        )
        .unwrap_or_else(|e| panic!("publish {generator_id}: {e:?}"));
        assert_eq!(outcome.sha256_hex, candidate.sha256_hex);
        let effective = recipes
            .effective(&DerivativeId::new(derivative_id))
            .unwrap_or_else(|| panic!("derivative {derivative_id} effective"));
        assert_eq!(effective.content, candidate.bytes.as_slice(), "{derivative_id} bytes");
        match recipes.provenance(&DerivativeId::new(derivative_id)) {
            Some(Provenance::Generated { fingerprint, .. }) => {
                assert_eq!(fingerprint, outcome.publish.fingerprint)
            }
            other => panic!("{derivative_id}: expected Generated provenance, got {other:?}"),
        }
    }

    // Candidate shapes: dressed biped state, quadruped creature
    // state, mechanical template bundle.
    let biped = execute_candidate(&registry, "gen.character.biped", Some(42), &json!({})).unwrap();
    let biped_state: RigStudioState = serde_json::from_slice(&biped.bytes).unwrap();
    biped_state.validate().unwrap();
    assert!(biped_state.skinned_mesh.is_some());

    let creature =
        execute_candidate(&registry, "gen.character.creature", Some(42), &json!({})).unwrap();
    let creature_state: RigStudioState = serde_json::from_slice(&creature.bytes).unwrap();
    creature_state.validate().unwrap();
    for role in [BoneRoleKind::UpperLeg, BoneRoleKind::LowerLeg, BoneRoleKind::Paw, BoneRoleKind::Tail] {
        assert!(!creature_state.skeleton.bones_by_role(role).is_empty(), "creature {role:?}");
    }

    let mech = execute_candidate(&registry, "gen.rig.mechanical", Some(42), &json!({})).unwrap();
    let bundle: RigTemplateBundle = serde_json::from_slice(&mech.bytes).unwrap();
    assert_eq!(bundle.template, RigTemplateKind::Mechanical);
    assert_eq!(bundle.skeleton.bones.len(), 8);
    bundle.validate_internal().unwrap();
}
