//! Differential contract (TASK-200): ONE substantive behaviour
//! scenario executed against every applicable adapter on this
//! machine, compared adapter-to-adapter — not N copies of absolute
//! assertions.
//!
//! ## Scenario (TASK-175, unchanged)
//!
//! Fixed tick inputs `[NONE, RIGHT, RIGHT, RIGHT+JUMP, NONE]` at
//! dt = 0.1 s over the platformer actors (`Player`, `Enemy`,
//! `Ground`, `Pickup`): horizontal movement at the schema speed
//! (200 px/s), one jump impulse tick (`jump_force` 400 → y = 40,
//! airborne), enemy patrol (60 px/s → x = 30 after 5 ticks), pickup
//! collected on tick 0 (overlap despawn), ground untouched.
//! Analytic final state: Player (60, 40), Enemy x = 30 heading
//! right, Pickup absent — the TASK-175/190 hand-computed values.
//!
//! ## Applicable adapters (all executed here)
//!
//! 1. **headless-loader** — `HeadlessRunner` over the committed
//!    `examples/platformer-minimal` `SceneAssetDocument`s (the
//!    TASK-175 path). This adapter is the comparison reference.
//! 2. **export** — the committed generated BSN spawn code compiled
//!    into an `App` under the shared `gameplay-runtime` bundle,
//!    controlled clock and tick inputs (the TASK-190 profile).
//! 3. **persistent-authored** — an agent authors the same four
//!    actors from empty through the SDK server's CLI-parity args
//!    (`create` + `entity-create`, TASK-192 surface), launches a
//!    persistent runtime session over that authored scene
//!    (`runtime.launch/step`, TASK-194 surface), and steps the
//!    identical per-tick inputs. Authoring and execution are both
//!    exercised; no committed JSON is read by this adapter.
//!
//! ## Declared non-applicable adapters (not forced)
//!
//! - **Editor preview in the browser** — `editor-bevy`'s
//!   `start_engine` is wasm32-only; its native system registration
//!   against the same analytic expectations is already covered by
//!   `editor-bevy/tests/shared_gameplay_preview.rs` (TASK-190). The
//!   live wasm run is NOT_RUN (no browser in this environment).
//! - **Logic-graph execution (B07)** — frontend sensor→actuator
//!   graphs dispatch in the preview, not in `gameplay-runtime`;
//!   the shared denominator with that stack is the per-tick input
//!   edge (Space rising edge → impulse), which is what this
//!   contract drives. Graph-level equivalence has its own tests.
//! - **Animation (B12)** — `SceneSnapshot` carries translation and
//!   patrol direction only; animation state is not comparable
//!   state and extending the snapshot for it would inflate the
//!   scenario beyond its behaviour claim.
//! - **GUI Playwright journeys re-run** — TASK-41/46 specs are not
//!   re-executed here (no browser); they are untouched and still
//!   executed by the full pipeline gate (see below).
//!
//! ## GUI coverage mapping (TASK-41/46, nothing deleted)
//!
//! `frontend/tests/task41-canonical-game.spec.ts` (UAT-SHARED-001,
//! create-from-empty) and `task46-shared-uat-scenarios.spec.ts`
//! (UAT-SHARED-002, load-sample) validate, through the real UI:
//! actor creation/ids/names, `Sprite2D` presence, the jump recipe
//! graph containing `sensor.key_pressed` + `actuator.apply_impulse`,
//! Play mode entered/stopped (mode text only), and save/reopen
//! persistence. Neither asserts numeric movement/jump results.
//! The behaviour half behind their Play step — inputs produce the
//! declared movement, jump impulse, airborne state and pickup
//! despawn over the same named actors/component types
//! (`game.PlayerController`, `game.EnemyPatrol`) — is what this
//! contract and TASK-175 verify headlessly. The chrome half
//! (hierarchy rename, menubar, OPFS load, save-via-UI) remains
//! exclusively covered by those specs, which stay wired in
//! `pipelines/ci/full.pipeline.kts` and are not modified here.
//!
//! ## Tolerances (TASK-173/175/190, unchanged)
//!
//! Cross-adapter comparison at `POSITION_TOLERANCE` (1e-4) after
//! every tick; the single analytic final-state check runs against
//! the reference adapter only, at `ANALYTIC_TOLERANCE` (0.5);
//! entity presence and patrol direction are exact (inside
//! `SceneSnapshot::compare`).
//!
//! ## Deliberate failure
//!
//! `deliberate_divergence_is_detected_in_each_applicable_adapter`
//! disables the jump gate in each adapter (input still applied),
//! and asserts the comparison against the reference detects the
//! missing impulse naming `Player`, plus that a false "landed"
//! expectation errors in each adapter — naming the adapter.
//!
//! ## Wiring and savings measurement
//!
//! Runs in the existing `editor-application` gate (workspace
//! all-targets step of the full pipeline, same as
//! `sdk_persistent_server.rs`). Run explicitly:
//!
//! ```text
//! bld rust cargo test -p editor-application --test differential_contract
//! ```
//!
//! Savings method (TASK-200 evidence): with a warm build cache,
//! wall-time of this focal command (2 tests, 3 adapters) versus
//! the naive focal coverage of the same behaviours —
//! `platformer_scenario` + `shared_runtime_equivalence` (harness,
//! `--ignored`) plus `sdk_persistent_server` (this crate) —
//! measured and reported by the executing supervisor session.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bevy::asset::AssetPlugin;
use bevy::prelude::*;
use bevy::scene::ScenePlugin as BevyScenePlugin;
use editor_model::scene_asset::SceneAssetDocument;
use examples_bevy_harness::{
    ANALYTIC_TOLERANCE, DEFAULT_TICK_DT_SECS, EntitySnapshot, HeadlessOptions, HeadlessRunner,
    POSITION_TOLERANCE, SceneSnapshot, TickInput, add_gameplay_plugins, apply_tick_input,
    assert_grounded, assert_position_near, insert_missing_gameplay_markers, set_manual_clock,
    snapshot_scene, spawn_platformer_minimal_enemy, spawn_platformer_minimal_ground,
    spawn_platformer_minimal_pickup, spawn_platformer_minimal_player,
};
use serde_json::{Value, json};

/// The single scenario: identical inputs per tick for every adapter.
const INPUTS: [TickInput; 5] = [
    TickInput::NONE,
    TickInput::RIGHT,
    TickInput::RIGHT,
    TickInput {
        left: false,
        right: true,
        jump: true,
    },
    TickInput::NONE,
];
const GROUND_Y: f32 = 0.0;

fn sample_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("examples")
        .join("platformer-minimal")
}

fn load_sample_assets() -> BTreeMap<String, SceneAssetDocument> {
    let dir = sample_dir();
    let mut assets_by_path: BTreeMap<String, SceneAssetDocument> = BTreeMap::new();
    for (logical_path, rel) in [
        (
            "characters/player",
            "scene-assets/characters/player.actor.json",
        ),
        (
            "characters/enemy",
            "scene-assets/characters/enemy.actor.json",
        ),
        (
            "environment/ground",
            "scene-assets/environment/ground.fragment.json",
        ),
        ("effects/pickup", "scene-assets/effects/pickup.actor.json"),
    ] {
        let abs = dir.join(rel);
        let raw =
            std::fs::read_to_string(&abs).unwrap_or_else(|e| panic!("read {}: {}", abs.display(), e));
        let doc: SceneAssetDocument =
            serde_json::from_str(&raw).unwrap_or_else(|e| panic!("parse {}: {}", abs.display(), e));
        assets_by_path.insert(logical_path.to_string(), doc);
    }
    assets_by_path
}

/// Adapter 1 (reference): headless loader profile. Returns the
/// initial snapshot plus one after each scenario tick.
fn run_headless(jump_enabled: bool) -> Vec<SceneSnapshot> {
    let assets = load_sample_assets();
    let mut runner = HeadlessRunner::with_options(
        &assets,
        HeadlessOptions {
            jump_enabled,
            ..HeadlessOptions::default()
        },
    );
    let mut snaps = vec![runner.snapshot()];
    for input in &INPUTS {
        runner.tick(*input);
        snaps.push(runner.snapshot());
    }
    snaps
}

fn spawn_all_generated(mut commands: Commands) {
    spawn_platformer_minimal_player(commands.reborrow());
    spawn_platformer_minimal_enemy(commands.reborrow());
    spawn_platformer_minimal_ground(commands.reborrow());
    spawn_platformer_minimal_pickup(commands);
}

/// Adapter 2: compiled-export profile (TASK-190 construction).
fn run_export(jump_enabled: bool) -> Vec<SceneSnapshot> {
    let tick_dt = Duration::from_secs_f32(DEFAULT_TICK_DT_SECS);
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(bevy::input::InputPlugin);
    app.add_plugins((AssetPlugin::default(), BevyScenePlugin));
    add_gameplay_plugins(&mut app, jump_enabled);
    app.add_systems(Startup, spawn_all_generated);
    set_manual_clock(app.world_mut(), Duration::ZERO);
    app.update();
    insert_missing_gameplay_markers(app.world_mut());
    let mut snaps = vec![snapshot_scene(app.world())];
    for input in &INPUTS {
        apply_tick_input(app.world_mut(), input);
        set_manual_clock(app.world_mut(), tick_dt);
        app.update();
        snaps.push(snapshot_scene(app.world()));
    }
    snaps
}

/// Unique temp project directory, removed on drop (sdk test pattern).
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-diff200-{tag}-{}-{nanos}",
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

struct ServerChild(Child);

impl Drop for ServerChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Minimal newline-JSON client for `editor-sdk-server` (same wire
/// protocol as `sdk_persistent_server.rs`; the child is always
/// reaped on drop and every read times out instead of hanging).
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
                    let value: Value =
                        serde_json::from_str(&line).expect("server line is JSON");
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

    fn args_ok(&mut self, args: Vec<String>) {
        let response = self.call(json!({ "args": args }));
        assert_eq!(response["ok"], json!(true), "args ok: {response}");
        assert_eq!(
            response["exit_code"],
            json!(0),
            "args exit 0: {response}"
        );
    }
}

fn transform_json() -> Value {
    json!({
        "type_id": "editor.Transform2D",
        "values": {
            "translation": {"x": 0.0, "y": 0.0},
            "rotation": 0.0,
            "scale": {"x": 1.0, "y": 1.0}
        }
    })
}

/// Agent authoring from empty (B06 surface): create the scene and
/// the four scenario actors with the same schema values the
/// committed sample declares. No committed JSON is read.
fn author_scene(client: &mut SdkClient, dir: &str) {
    let scene = "scenes/main.scene.json";
    client.args_ok(vec![
        "create".into(),
        "--project-dir".into(),
        dir.into(),
        "--path".into(),
        scene.into(),
        "--scene-id".into(),
        "main".into(),
    ]);
    let actors: [(&str, &str, Value); 4] = [
        (
            "player",
            "Player",
            json!([
                {"type_id": "editor.Name", "values": {"name": "Player"}},
                transform_json(),
                {"type_id": "game.PlayerController", "values": {"speed": 200.0, "jump_force": 400.0}}
            ]),
        ),
        (
            "enemy",
            "Enemy",
            json!([
                {"type_id": "editor.Name", "values": {"name": "Enemy"}},
                transform_json(),
                {"type_id": "game.EnemyPatrol", "values": {"speed": 60.0, "patrol_range": 150.0}}
            ]),
        ),
        (
            "ground",
            "Ground",
            json!([
                {"type_id": "editor.Name", "values": {"name": "Ground"}},
                transform_json()
            ]),
        ),
        (
            "pickup",
            "Pickup",
            json!([
                {"type_id": "editor.Name", "values": {"name": "Pickup"}},
                transform_json()
            ]),
        ),
    ];
    for (id, name, components) in actors {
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
            components.to_string(),
        ]);
    }
}

fn snapshot_from_json(snapshot: &Value) -> SceneSnapshot {
    let entities: BTreeMap<String, EntitySnapshot> = snapshot["entities"]
        .as_array()
        .expect("snapshot entities array")
        .iter()
        .map(|e| {
            let translation = e["translation"]
                .as_array()
                .expect("entity translation array");
            (
                e["name"].as_str().expect("entity name").to_string(),
                EntitySnapshot {
                    translation: [
                        translation[0].as_f64().expect("translation x") as f32,
                        translation[1].as_f64().expect("translation y") as f32,
                        translation[2].as_f64().expect("translation z") as f32,
                    ],
                    enemy_direction: e["enemy_direction"].as_f64().map(|d| d as f32),
                },
            )
        })
        .collect();
    SceneSnapshot { entities }
}

fn input_json(input: &TickInput) -> Value {
    json!({"left": input.left, "right": input.right, "jump": input.jump})
}

/// Adapter 3: persistent runtime session over the SDK-authored
/// scene. Returns the launch snapshot plus one after each tick.
fn run_persistent(jump_enabled: bool) -> Vec<SceneSnapshot> {
    let project = TempDir::new("proj");
    let dir = project.0.clone();
    let dir_str = dir.to_string_lossy().to_string();
    let mut client = SdkClient::spawn(&dir);
    author_scene(&mut client, &dir_str);
    let launched = client.method_ok(
        "runtime.launch",
        json!({"path": "scenes/main.scene.json", "jump_enabled": jump_enabled}),
    );
    let session_id = launched["session_id"]
        .as_str()
        .expect("session id")
        .to_string();
    let mut snaps = vec![snapshot_from_json(&launched["snapshot"])];
    for input in &INPUTS {
        let stepped = client.method_ok(
            "runtime.step",
            json!({
                "session_id": session_id,
                "ticks": 1,
                "input": input_json(input),
            }),
        );
        snaps.push(snapshot_from_json(&stepped["snapshot"]));
    }
    client.method_ok(
        "runtime.close",
        json!({"session_id": session_id}),
    );
    let _ = client.call(json!({ "method": "session.close", "params": {} }));
    snaps
}

fn compare_to_reference(adapter: &str, stage: usize, reference: &SceneSnapshot, candidate: &SceneSnapshot) {
    if let Err(err) = reference.compare(candidate, POSITION_TOLERANCE) {
        panic!("{adapter} stage {stage}: diverges from reference: {err}");
    }
}

fn assert_analytic_final(snap: &SceneSnapshot) {
    assert_position_near(snap, "Player", [60.0, 40.0], ANALYTIC_TOLERANCE)
        .unwrap_or_else(|e| panic!("headless-loader (reference analytic): {e}"));
    assert_position_near(snap, "Enemy", [30.0, GROUND_Y], ANALYTIC_TOLERANCE)
        .unwrap_or_else(|e| panic!("headless-loader (reference analytic): {e}"));
    assert_eq!(
        snap.entities["Enemy"].enemy_direction,
        Some(1.0),
        "reference analytic: enemy still patrolling right"
    );
    assert!(
        snap.translation("Pickup").is_none(),
        "reference analytic: pickup collected on tick 0"
    );
    assert!(
        snap.translation("Ground").is_some(),
        "reference analytic: ground untouched by gameplay"
    );
}

#[test]
fn differential_scenario_matches_across_applicable_adapters() {
    let reference = run_headless(true);
    let export = run_export(true);
    let persistent = run_persistent(true);

    let names: BTreeSet<&str> = persistent[0].entities.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        ["Enemy", "Ground", "Pickup", "Player"].into_iter().collect(),
        "authored scene carries exactly the four scenario actors"
    );

    // The contract: adapter equality after every tick (stage 0 =
    // construction), within the cross-profile tolerance.
    for stage in 0..reference.len() {
        compare_to_reference("export", stage, &reference[stage], &export[stage]);
        compare_to_reference(
            "persistent-authored",
            stage,
            &reference[stage],
            &persistent[stage],
        );
    }

    // Absolute anchor once, on the reference adapter only.
    assert_analytic_final(reference.last().expect("final snapshot"));
}

#[test]
fn deliberate_divergence_is_detected_in_each_applicable_adapter() {
    let reference = run_headless(true);
    let expected_final = reference.last().expect("final snapshot");

    // Headless-loader: jump gate off (input applied, no impulse).
    let headless_off = run_headless(false);
    expect_detected(
        "headless-loader",
        expected_final.compare(headless_off.last().expect("final"), POSITION_TOLERANCE),
    );
    assert!(
        assert_grounded(expected_final, "Player", GROUND_Y, ANALYTIC_TOLERANCE).is_err(),
        "headless-loader: false 'landed' expectation must be detected"
    );

    // Export: same deliberate divergence, named against this adapter.
    let export_off = run_export(false);
    expect_detected(
        "export",
        expected_final.compare(export_off.last().expect("final"), POSITION_TOLERANCE),
    );
    let export_on = run_export(true);
    assert!(
        assert_grounded(
            export_on.last().expect("final"),
            "Player",
            GROUND_Y,
            ANALYTIC_TOLERANCE
        )
        .is_err(),
        "export: false 'landed' expectation must be detected"
    );

    // Persistent-authored: launch without the jump system.
    let persistent_off = run_persistent(false);
    expect_detected(
        "persistent-authored",
        expected_final.compare(persistent_off.last().expect("final"), POSITION_TOLERANCE),
    );
    let persistent_on = run_persistent(true);
    assert!(
        assert_grounded(
            persistent_on.last().expect("final"),
            "Player",
            GROUND_Y,
            ANALYTIC_TOLERANCE
        )
        .is_err(),
        "persistent-authored: false 'landed' expectation must be detected"
    );
}

fn expect_detected(adapter: &str, comparison: Result<(), String>) {
    let err = comparison
        .expect_err(&format!("{adapter}: missing jump impulse must be detected"));
    assert!(
        err.contains("Player"),
        "{adapter}: divergence must name the entity: {err}"
    );
}
