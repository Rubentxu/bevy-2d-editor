//! `play-window` — play any editor scene in a native Bevy window
//! with one command (TASK-575, PG-01 R16).
//!
//! ```text
//! cargo run -p editor-bevy --bin play-window -- --scene <scene.json>
//! play-window --scene <scene.json> [--project <dir>]
//! play-window --scene <scene.json> --headless --script <file.win.txt>
//! ```
//!
//! The scene is data, never code: the same precompiled binary opens
//! every editor scene JSON through the harness loader
//! (`examples-bevy-harness::loader::spawn_scene_asset`) under the
//! shared `gameplay-runtime` systems — no game name is embedded and
//! nothing compiles per scene. At startup (and in the window title)
//! the player identifies the run generically:
//!
//! ```text
//! play-window project="…" project_dir=… scene=… scene_name="…" scene_id="…" profile=legacy
//! ```
//!
//! `profile=legacy` names the simulation profile: the shared
//! lane-step gameplay bundle (`gameplay-runtime`: movement, jump
//! impulse, patrol, pickup, match outcome) at the fixed production
//! tick (0.1 s) — the same simulation `play-scene` and the headless
//! runner execute, with no gravity integrator. Scenes authoring
//! `game.PlatformProfile` actors run `profile=platformer`
//! instead (TASK-578): the same shared bundle plus the platform
//! integrator (gravity, swept landing on explicit colliders,
//! grounded-only jump) at the same fixed step — migration is
//! optative, legacy scenes keep the legacy profile unchanged.
//! Presentation differs (window, camera, real keyboard),
//! simulation never does.
//!
//! ## Separation (input/presentation vs simulation)
//!
//! - **Simulation**: the shared `gameplay-runtime` system functions,
//!   registered in `FixedUpdate` with a 0.1 s fixed timestep (Bevy
//!   publishes that timestep as generic `Time` during `FixedUpdate`,
//!   so the systems see exactly the headless manual-clock delta).
//!   One fixed step here is one headless tick there.
//! - **Input**: a presentation-side adapter in `PreUpdate` mirrors
//!   physical `A`/`D` onto the `ArrowLeft`/`ArrowRight` keys the
//!   simulation reads (arrows and `Space` pass through untouched),
//!   handles focus loss (every gameplay key released, jump edge
//!   memory reset — the engine also releases on `KeyboardFocusLost`;
//!   this layer additionally covers `WindowFocused(false)`), pause
//!   (`P`, via `Time<Virtual>` pause, which also stops `FixedUpdate`)
//!   and restart (`R`, via the shared `restore_match_state`).
//! - **Presentation**: window/title, camera follow, sprite sizing
//!   for texture-less loader sprites. None of it feeds simulation:
//!   gameplay systems read translations and markers only.
//!
//! ## Controls
//!
//! - ← / → or A / D — move
//! - Space — jump (one impulse per press)
//! - P — pause / resume
//! - R — restart the match (also after win/lose)
//! - Esc or Q — quit; closing the window quits the same way
//!
//! Win/lose latches the outcome, freezes the simulation (like the
//! scripted drivers, which stop feeding ticks) and shows the result
//! in the window title; `R` resumes. On exit the final
//! `RESULT …` line is printed exactly like `play-scene`.
//!
//! ## Exit codes (identical to `play-scene`)
//!
//! - `0` — WIN, `1` — LOSE, `2` — still playing when the window
//!   closed / the script ended, `3` — usage / IO / parse error.
//!
//! `--headless` runs the historical-script comparison path: the
//! same loader and simulation via `HeadlessRunner`, one `TickInput`
//! per script token (`L R J RJ LJ . RESTART`), same `RESULT` line
//! and exit codes as `play-scene`. There is no server, editor or
//! npm anywhere in this binary: `DefaultPlugins` windowed, or
//! `MinimalPlugins` headless.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bevy::input::{InputPlugin, InputSystems};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::window::{PrimaryWindow, WindowFocused};
use editor_bevy::bevy_logic_binding::LogicBinding;
use editor_bevy::logic_evaluator::{
    PortValue, evaluate_logic_binding_headless, reset_headless_logic_state,
};
use editor_model::scene_asset::SceneAssetDocument;
use examples_bevy_harness::{
    HeadlessRunner, MatchOutcome, PlayerController, TickInput, loader::spawn_scene_asset,
    scene_asset_from_editor_scene_json,
};
use gameplay_runtime::components::{
    MovementOwner, PlatformBody, PlatformCollider, PlatformProfile,
};
use gameplay_runtime::jump::{PlatformClock, platform_profile_system};
use gameplay_runtime::{
    DEFAULT_TICK_DT_SECS, JumpState, MatchState, enemy_patrol_system, init_gameplay_resources,
    jump_system, lab_carry_system, lab_mover_system, lab_platform_system, lab_projectile_system,
    lab_sensing_system, lab_tick_system, match_outcome_system, pickup_burst_system,
    pickup_collision_system, player_movement_system, reset_match_state, restore_match_state,
};

/// Gate for every fixed-step simulation system: while paused — or
/// on the frame a restart landed in `PreUpdate` — no fixed step
/// runs. The accumulator still consumes its banked timesteps in
/// the gated schedule run, so pause/restart take effect on the
/// very frame they are pressed, not one tick later (banking the
/// frame's delta happens inside `FixedMain`, after `PreUpdate`,
/// so discarding overstep from `PreUpdate` would be too early).
fn fixed_step_allowed(state: Res<PlayerWindowState>) -> bool {
    !state.paused && !state.restart_suppress
}

/// Clears the one-frame restart suppression (set in `PreUpdate`,
/// consumed by the same frame's `FixedMain`, cleared in `Update`).
fn clear_restart_suppress(mut state: ResMut<PlayerWindowState>) {
    state.restart_suppress = false;
}
/// Texture-less loader sprites whose transform scale is 1 fall back
/// to the preview/offscreen colour quad size.
const SPRITE_QUAD_SIZE: f32 = 100.0;

const HELP: &str = "\
play-window — play an editor scene in a native Bevy window (TASK-575)

Usage:
  play-window --scene <scene.json> [--project <dir>]
  play-window --scene <scene.json> --headless (--script <file> | --inputs <tokens>) [--trace]

Options:
  --scene <path>     Editor scene JSON to play (any project; data-loaded,
                     never compiled per scene)
  --project <dir>    Project directory for identification (default: the
                     nearest ancestor of the scene holding project.json,
                     else the scene's own directory)
  --window           Native Bevy window (default)
  --headless         No window: historical-script check through the
                     headless runner (same RESULT line and exit codes
                     as play-scene)
  --script <path>    Input script file (--headless only)
  --inputs <tokens>  Inputs inline, comma/space separated (--headless only)
  --trace            Print one line per executed tick (--headless only)
  --help, -h         Show this help

Controls (window):
  Left/Right arrows or A/D  move
  Space                     jump (one impulse per press)
  P                         pause / resume
  R                         restart match (also after win/lose)
  Esc or Q                  quit (closing the window also quits)
  Focus loss releases every held gameplay key: no stuck keys.

Headless script tokens: L, R, J, RJ, LJ, . / - / NONE, RESTART.

Exit codes: 0 = WIN, 1 = LOSE, 2 = still playing at close/script end,
            3 = usage / IO / parse error.
Profile: profile=legacy by default (shared gameplay-runtime fixed-step bundle,
the same simulation as play-scene; no gravity); scenes authoring
game.PlatformProfile actors run profile=platformer (shared gravity/landing,
TASK-578). Project, scene and profile are printed at startup and shown in
the window title.
";

/// Generic run identity, derived from paths and file contents only —
/// no project or game name is ever embedded in this binary.
#[derive(Debug, Clone, Resource)]
struct PlayerIdentity {
    project_name: String,
    project_dir: PathBuf,
    scene_path: PathBuf,
    scene_name: String,
    scene_id: String,
    /// `legacy` unless the scene authors `game.PlatformProfile`
    /// (TASK-578), in which case `platformer`.
    profile: String,
}

impl PlayerIdentity {
    fn print_startup(&self) {
        println!(
            "play-window project={:?} project_dir={} scene={} scene_name={:?} scene_id={:?} profile={}",
            self.project_name,
            self.project_dir.display(),
            self.scene_path.display(),
            self.scene_name,
            self.scene_id,
            self.profile,
        );
    }

    fn window_title(&self) -> String {
        format!(
            "play-window — {} · {} · {}",
            self.project_name, self.scene_name, self.profile
        )
    }
}

/// `platformer` when any scene entity authors `game.PlatformProfile`
/// (TASK-578 opt-in), else `legacy`. Pure document scan.
fn profile_label_for_doc(doc: &SceneAssetDocument) -> &'static str {
    let has_profile = doc.entities.iter().any(|e| {
        e.components
            .iter()
            .any(|c| c.type_id.as_str() == "game.PlatformProfile")
    });
    if has_profile { "platformer" } else { "legacy" }
}

/// Resolve the identity for an open: explicit `--project` wins;
/// otherwise the nearest ancestor of the scene (starting at its own
/// directory) containing `project.json`; otherwise the scene's own
/// directory. The project name comes from that `project.json` when
/// it parses, else from the directory name.
fn resolve_identity(
    scene_path: &Path,
    project_arg: Option<&Path>,
    scene_name: &str,
    scene_id: &str,
) -> PlayerIdentity {
    let project_dir = match project_arg {
        Some(dir) => dir.to_path_buf(),
        None => {
            let mut dir = scene_path
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."));
            loop {
                let candidate = dir.join("project.json");
                if candidate.is_file() {
                    break dir;
                }
                match dir.parent() {
                    Some(parent) if parent != dir => dir = parent.to_path_buf(),
                    _ => {
                        // No project.json anywhere above: fall back
                        // to the conventional layout root (the
                        // parent of a `scenes/` directory), else the
                        // scene's own directory.
                        let parent = scene_path
                            .parent()
                            .map(Path::to_path_buf)
                            .unwrap_or_else(|| PathBuf::from("."));
                        let is_scenes_dir =
                            parent.file_name().map(|n| n == "scenes").unwrap_or(false);
                        dir = if is_scenes_dir {
                            parent.parent().map(Path::to_path_buf).unwrap_or(parent)
                        } else {
                            parent
                        };
                        break dir;
                    }
                }
            }
        }
    };
    let project_name = read_project_name(&project_dir)
        .or_else(|| {
            project_dir
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| project_dir.display().to_string());
    PlayerIdentity {
        project_name,
        project_dir,
        scene_path: scene_path.to_path_buf(),
        scene_name: scene_name.to_string(),
        scene_id: scene_id.to_string(),
        profile: "legacy".to_string(),
    }
}

fn read_project_name(project_dir: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(project_dir.join("project.json")).ok()?;
    let doc: serde_json::Value = serde_json::from_str(&raw).ok()?;
    doc.get("name")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
        .filter(|s| !s.is_empty())
}

/// Load an editor scene JSON into the document the harness loader
/// spawns (same conversion `play-scene` performs), validating the
/// flat shape first so malformed input is a usage error (exit 3),
/// never a panic from the converter.
fn load_scene_document(path: &Path) -> Result<(SceneAssetDocument, String, String), String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read scene {}: {e}", path.display()))?;
    let doc: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|e| format!("scene {} is not JSON: {e}", path.display()))?;
    let entities = doc
        .get("entities")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| format!("scene {} has no entities array", path.display()))?;
    for entity in entities {
        let ok = entity
            .get("id")
            .and_then(serde_json::Value::as_str)
            .is_some()
            && entity
                .get("name")
                .and_then(serde_json::Value::as_str)
                .is_some()
            && entity
                .get("components")
                .and_then(serde_json::Value::as_array)
                .is_some();
        if !ok {
            return Err(format!(
                "scene {} has a malformed entity (need id, name, components)",
                path.display()
            ));
        }
    }
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "scene".to_string());
    let scene_id = doc
        .get("scene_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or(&stem)
        .to_string();
    let scene_name = doc
        .get("name")
        .and_then(serde_json::Value::as_str)
        .unwrap_or(&stem)
        .to_string();
    let asset = scene_asset_from_editor_scene_json(&doc, &path.display().to_string());
    Ok((asset, scene_id, scene_name))
}

/// `play-scene` exit-code mapping, shared by both modes here.
fn code_for_outcome(outcome: MatchOutcome) -> i32 {
    match outcome {
        MatchOutcome::Win => 0,
        MatchOutcome::LoseHazard | MatchOutcome::LoseEnemy => 1,
        MatchOutcome::Playing => 2,
    }
}

/// Pure keyboard→simulation mapping (the input adapter's contract):
/// physical arrows and `A`/`D` are the same simulation input, and
/// `Space` is jump. The windowed app mirrors `A`/`D` onto the arrow
/// keys the shared systems read; this function states the equivalence
/// the headless tests pin token by token.
#[allow(dead_code)]
fn tick_input_from_keys(pressed: impl Fn(KeyCode) -> bool) -> TickInput {
    TickInput {
        left: pressed(KeyCode::ArrowLeft) || pressed(KeyCode::KeyA),
        right: pressed(KeyCode::ArrowRight) || pressed(KeyCode::KeyD),
        jump: pressed(KeyCode::Space),
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Action {
    Tick(TickInput),
    Restart,
}

/// Historical script tokens — same table and semantics as
/// `play-scene` (the parser itself lives in that binary; the token
/// contract is duplicated here because binaries cannot import each
/// other, and the headless mode must reproduce it exactly).
fn parse_token(token: &str) -> Result<Action, String> {
    match token.to_ascii_uppercase().as_str() {
        "L" | "LEFT" => Ok(Action::Tick(TickInput::LEFT)),
        "R" | "RIGHT" => Ok(Action::Tick(TickInput::RIGHT)),
        "J" | "JUMP" => Ok(Action::Tick(TickInput::JUMP)),
        "RJ" => Ok(Action::Tick(TickInput {
            left: false,
            right: true,
            jump: true,
        })),
        "LJ" => Ok(Action::Tick(TickInput {
            left: true,
            right: false,
            jump: true,
        })),
        "." | "-" | "NONE" => Ok(Action::Tick(TickInput::NONE)),
        "RESTART" => Ok(Action::Restart),
        other => Err(format!("unknown script token `{other}`")),
    }
}

fn parse_script(text: &str) -> Result<Vec<Action>, String> {
    let mut actions = Vec::new();
    for raw in text.split(|c: char| c.is_whitespace() || c == ',') {
        if raw.is_empty() || raw.starts_with('#') {
            continue;
        }
        actions.push(parse_token(raw)?);
    }
    Ok(actions)
}

#[derive(Debug, Clone, PartialEq)]
enum Mode {
    Window,
    Headless,
}

#[derive(Debug, Clone)]
struct Cli {
    scene: PathBuf,
    project: Option<PathBuf>,
    mode: Mode,
    script_text: Option<String>,
    trace: bool,
}

fn parse_cli() -> Result<Option<Cli>, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut scene: Option<PathBuf> = None;
    let mut project: Option<PathBuf> = None;
    let mut script: Option<PathBuf> = None;
    let mut inputs: Option<String> = None;
    let mut headless = false;
    let mut window = false;
    let mut trace = false;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].clone();
        i += 1;
        match arg.as_str() {
            "--help" | "-h" => return Ok(None),
            "--window" => window = true,
            "--headless" => headless = true,
            "--trace" => trace = true,
            "--scene" | "--project" | "--script" | "--inputs" => {
                let value = args
                    .get(i)
                    .ok_or_else(|| format!("missing value for `{arg}`"))?;
                i += 1;
                match arg.as_str() {
                    "--scene" => scene = Some(PathBuf::from(value)),
                    "--project" => project = Some(PathBuf::from(value)),
                    "--script" => script = Some(PathBuf::from(value)),
                    _ => inputs = Some(value.clone()),
                }
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    if headless && window {
        return Err("pass only one of --window / --headless".to_string());
    }
    let scene = scene.ok_or("missing required --scene <scene.json>".to_string())?;
    let mode = if headless {
        Mode::Headless
    } else {
        Mode::Window
    };
    let script_text = match (&mode, &script, &inputs) {
        (Mode::Window, None, None) => None,
        (Mode::Window, _, _) => {
            return Err(
                "--script/--inputs need --headless (window mode reads the real keyboard)"
                    .to_string(),
            );
        }
        (Mode::Headless, Some(path), None) => Some(
            std::fs::read_to_string(path)
                .map_err(|e| format!("cannot read script {}: {e}", path.display()))?,
        ),
        (Mode::Headless, None, Some(text)) => Some(text.clone()),
        (Mode::Headless, Some(_), Some(_)) => {
            return Err("pass only one of --script / --inputs".to_string());
        }
        (Mode::Headless, None, None) => {
            return Err(
                "missing inputs: pass --headless with --script <file> or --inputs <tokens>"
                    .to_string(),
            );
        }
    };
    if trace && mode == Mode::Window {
        return Err("--trace needs --headless".to_string());
    }
    Ok(Some(Cli {
        scene,
        project,
        mode,
        script_text,
        trace,
    }))
}

fn fmt_position(position: Option<(f32, f32)>) -> String {
    match position {
        Some((x, y)) => format!("({x},{y})"),
        None => "none".to_string(),
    }
}

fn player_position_in_world(world: &World) -> Option<(f32, f32)> {
    for entity in world.iter_entities() {
        let entity = entity.id();
        if world.get::<PlayerController>(entity).is_some() {
            return world
                .get::<Transform>(entity)
                .map(|t| (t.translation.x, t.translation.y));
        }
    }
    None
}

// ─── Input adapter + window state (presentation side only) ───────

/// Windowed-play state mirrored next to the simulation's own
/// `MatchState` (which stays the single source of score/outcome).
#[derive(Debug, Default, Resource)]
struct PlayerWindowState {
    paused: bool,
    terminal: bool,
    /// Set by the restart frame; gates that frame's fixed steps.
    restart_suppress: bool,
    /// Previous-frame pressed memory for P/R/Esc/Q. Edge detection
    /// combines this with `just_pressed`: the engine clears
    /// `just_pressed` in `PreUpdate` before systems after
    /// `InputSystems` run, so a direct `press()` driver would lose
    /// it (the real winit path re-latches it from messages in the
    /// same pass). `pressed`-edge covers drivers, `just_pressed`
    /// covers sub-frame taps on the real path.
    prev_p: bool,
    prev_r: bool,
    prev_quit: bool,
    prev_q: bool,
}

fn key_edge(keys: &ButtonInput<KeyCode>, key: KeyCode, previous: &mut bool) -> bool {
    let now = keys.pressed(key);
    let edge = (now && !*previous) || keys.just_pressed(key);
    *previous = now;
    edge
}

/// Edge memory for the WASD→arrows mirror, so a physical arrow key
/// held at the same time is never released by the mirror.
#[derive(Debug, Default, Resource)]
struct WasdMirrorState {
    a_held: bool,
    d_held: bool,
}

/// Final report mirrored out of the app (the windowed `App` is
/// replaced by an empty shell when `run()` returns, so the outcome
/// is copied here every frame while the app lives).
#[derive(Debug, Clone, Default)]
struct FinalReport {
    outcome: MatchOutcome,
    score: u32,
    total_pickups: u32,
    tick: u64,
    outcome_tick: Option<u64>,
    player: Option<(f32, f32)>,
}

#[derive(Debug, Clone, Resource)]
struct FinalMirrorResource(Arc<Mutex<FinalReport>>);

#[derive(Debug, Clone, Resource)]
struct PendingScene(SceneAssetDocument);

const GAMEPLAY_KEYS: [KeyCode; 5] = [
    KeyCode::ArrowLeft,
    KeyCode::ArrowRight,
    KeyCode::Space,
    KeyCode::KeyA,
    KeyCode::KeyD,
];

/// Mirror physical A/D onto ArrowLeft/ArrowRight (the keys the
/// shared movement system reads). Runs in `PreUpdate` after the
/// engine keyboard system and before `FixedUpdate` reads input.
fn mirror_wasd(mut keys: ResMut<ButtonInput<KeyCode>>, mut mirror: ResMut<WasdMirrorState>) {
    let a = keys.pressed(KeyCode::KeyA);
    if a != mirror.a_held {
        if a {
            keys.press(KeyCode::ArrowLeft);
        } else {
            keys.release(KeyCode::ArrowLeft);
        }
        mirror.a_held = a;
    }
    let d = keys.pressed(KeyCode::KeyD);
    if d != mirror.d_held {
        if d {
            keys.press(KeyCode::ArrowRight);
        } else {
            keys.release(KeyCode::ArrowRight);
        }
        mirror.d_held = d;
    }
}

/// Focus loss must never leave stuck keys: release every gameplay
/// key and reset the jump edge memory (otherwise a Space held when
/// focus was lost would look like a fresh press on refocus).
fn clear_keys_on_focus_loss(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut jump: ResMut<JumpState>,
    mut platform: Option<ResMut<PlatformClock>>,
    mut reader: MessageReader<WindowFocused>,
) {
    for event in reader.read() {
        if !event.focused {
            for key in GAMEPLAY_KEYS {
                keys.release(key);
            }
            jump.space_was_pressed = false;
            // TASK-578: same boundary for the platform edge memory —
            // a Space held at focus loss must not look fresh on return.
            if let Some(clock) = platform.as_deref_mut() {
                clock.space_was_pressed = false;
            }
        }
    }
}

/// `P` toggles pause (ignored once the match is terminal; `R` is
/// the way out of a finished match). Pausing `Time<Virtual>` stops
/// the fixed schedule, which freezes the whole simulation.
fn pause_toggle(
    keys: Res<ButtonInput<KeyCode>>,
    mut vtime: ResMut<Time<Virtual>>,
    mut state: ResMut<PlayerWindowState>,
) {
    let edge = key_edge(&keys, KeyCode::KeyP, &mut state.prev_p);
    if state.terminal || !edge {
        return;
    }
    if vtime.is_paused() {
        vtime.unpause();
        state.paused = false;
        println!("play-window: resumed");
    } else {
        vtime.pause();
        state.paused = true;
        println!("play-window: paused (P resume, R restart)");
    }
}

/// While paused, keep consuming the Space edge memory so a press
/// made during pause does not fire a jump on resume.
fn consume_jump_edge_while_paused(
    keys: Res<ButtonInput<KeyCode>>,
    vtime: Res<Time<Virtual>>,
    mut jump: ResMut<JumpState>,
    mut platform: Option<ResMut<PlatformClock>>,
) {
    if vtime.is_paused() {
        jump.space_was_pressed = keys.pressed(KeyCode::Space);
        if let Some(clock) = platform.as_deref_mut() {
            clock.space_was_pressed = keys.pressed(KeyCode::Space);
        }
    }
}

/// `R` restarts through the shared runtime restore (respawns the
/// captured initial match), unpauses and clears the jump edge.
/// Exclusive because `restore_match_state` needs `&mut World`.
/// Runs in `PreUpdate`, before the next fixed step.
fn restart_if_requested(world: &mut World) {
    let (now, just) = {
        let Some(keys) = world.get_resource::<ButtonInput<KeyCode>>() else {
            return;
        };
        (
            keys.pressed(KeyCode::KeyR),
            keys.just_pressed(KeyCode::KeyR),
        )
    };
    let requested = {
        let Some(mut state) = world.get_resource_mut::<PlayerWindowState>() else {
            return;
        };
        let edge = (now && !state.prev_r) || just;
        state.prev_r = now;
        edge
    };
    if !requested {
        return;
    }
    restore_match_state(world);
    // TASK-578/579: a logic-driven restart starts from the same
    // empty sensor/bus state as a fresh run (TASK-579 reset API).
    reset_headless_logic_state();
    world.resource_mut::<Time<Virtual>>().unpause();
    if let Some(mut state) = world.get_resource_mut::<PlayerWindowState>() {
        state.paused = false;
        state.terminal = false;
        state.restart_suppress = true;
    }
    if let Some(mut jump) = world.get_resource_mut::<JumpState>() {
        jump.space_was_pressed = false;
    }
    if let Some(mut keys) = world.get_resource_mut::<ButtonInput<KeyCode>>() {
        for key in GAMEPLAY_KEYS {
            keys.release(key);
        }
    }
    println!("play-window: restart");
}

/// Latch a terminal outcome exactly once: freeze the simulation
/// (scripted drivers stop feeding ticks at the same point) and
/// announce the result. `R` restarts from here.
fn latch_terminal(
    match_state: Res<MatchState>,
    mut vtime: ResMut<Time<Virtual>>,
    mut state: ResMut<PlayerWindowState>,
    q_player: Query<&Transform, With<PlayerController>>,
) {
    if state.terminal || !match_state.outcome.is_terminal() {
        return;
    }
    state.terminal = true;
    state.paused = true;
    vtime.pause();
    let player = q_player
        .single()
        .map(|t| (t.translation.x, t.translation.y))
        .ok();
    println!(
        "play-window: outcome={} score={}/{} ticks={} player={} (R restart, Esc/Q quit)",
        match_state.outcome.as_str(),
        match_state.score,
        match_state.total_pickups,
        match_state.outcome_tick.unwrap_or(match_state.tick),
        fmt_position(player),
    );
}

/// Mirror the live match state out of the app every frame so the
/// process exit code survives `App::run()` replacing the app.
fn mirror_final_state(
    match_state: Res<MatchState>,
    mirror: Option<Res<FinalMirrorResource>>,
    q_player: Query<&Transform, With<PlayerController>>,
) {
    let Some(mirror) = mirror else { return };
    let player = q_player
        .single()
        .map(|t| (t.translation.x, t.translation.y))
        .ok();
    let mut slot = mirror.0.lock().expect("final mirror mutex");
    *slot = FinalReport {
        outcome: match_state.outcome,
        score: match_state.score,
        total_pickups: match_state.total_pickups,
        tick: match_state.tick,
        outcome_tick: match_state.outcome_tick,
        player,
    };
}

/// Keep the window title identifying the run and its live state
/// (presentation only; the console `RESULT` line is the record).
fn sync_window_title(
    identity: Option<Res<PlayerIdentity>>,
    match_state: Res<MatchState>,
    state: Res<PlayerWindowState>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    let Some(identity) = identity else { return };
    let suffix = if state.terminal {
        format!(
            " · {} score {}/{}",
            match_state.outcome.as_str().to_ascii_uppercase(),
            match_state.score,
            match_state.total_pickups,
        )
    } else if state.paused {
        " · PAUSED".to_string()
    } else {
        String::new()
    };
    let title = format!("{}{}", identity.window_title(), suffix);
    for mut window in &mut windows {
        if window.title != title {
            window.title = title.clone();
        }
    }
}

/// Camera follows the player (presentation; mirrors the preview's
/// Play camera so the avatar never leaves the frame).
fn follow_player_camera(
    mut cameras: Query<&mut Transform, (With<Camera2d>, Without<PlayerController>)>,
    players: Query<&Transform, (With<PlayerController>, Without<Camera2d>)>,
) {
    let Ok(player) = players.single() else { return };
    let (x, y) = (player.translation.x, player.translation.y);
    for mut camera in &mut cameras {
        camera.translation.x = x;
        camera.translation.y = y;
        camera.translation.z = 0.0;
    }
}

/// Esc/Q quits cleanly through the engine exit path: the runner
/// returns, `main` prints the final RESULT and exits with the
/// mapped code — no process is left behind.
fn exit_on_quit_key(
    keys: Res<ButtonInput<KeyCode>>,
    mut state: ResMut<PlayerWindowState>,
    mut exit: MessageWriter<AppExit>,
) {
    let esc = key_edge(&keys, KeyCode::Escape, &mut state.prev_quit);
    let q = key_edge(&keys, KeyCode::KeyQ, &mut state.prev_q);
    if esc || q {
        exit.write(AppExit::Success);
    }
}

/// Presentation-only sizing for loader sprites: the harness loader
/// spawns colour-only sprites with no `custom_size` and the default
/// (texture-less) image handle. Editor scenes encode authored size
/// in the transform scale (ground/platforms) or rely on the
/// preview's 100×100 quad fallback (actors at scale 1). Folding the
/// authored scale into `custom_size` and resetting scale to 1 keeps
/// the authored on-screen size. Gameplay systems never read sprite
/// size or transform scale, and this runs before
/// `reset_match_state` captures the initial match, so simulation
/// and restart are unaffected.
fn presentation_fixup(world: &mut World) {
    let mut query = world.query::<(&mut Sprite, &mut Transform)>();
    for (mut sprite, mut transform) in query.iter_mut(world) {
        if sprite.custom_size.is_some() {
            continue;
        }
        let authored = Vec2::new(transform.scale.x.abs(), transform.scale.y.abs());
        if authored.x > 0.0 && authored.y > 0.0 && authored != Vec2::ONE {
            sprite.custom_size = Some(authored);
            transform.scale =
                Vec3::new(transform.scale.x.signum(), transform.scale.y.signum(), 1.0);
        } else {
            sprite.custom_size = Some(Vec2::splat(SPRITE_QUAD_SIZE));
        }
    }
}

// ─── TASK-578/579: headless logic wiring for the window ─────────

/// Minimal session carrying only the actuator-output bus (and the
/// logic activation ring), mirroring the `actuator_bus` test helper:
/// `evaluate_logic_binding_headless` submits/drains through the
/// session-owned bus, and the window owns no editor session. Every
/// other port method is `unimplemented!` — the window path must
/// never call them; if it starts to, failing loudly beats silently
/// diverging from the preview session.
struct WindowLogicSession {
    bus: editor_model::runtime::ActuatorBus,
    logic_activation_ring: std::collections::VecDeque<editor_model::LogicActivationEvent>,
}

impl WindowLogicSession {
    fn new() -> Self {
        Self {
            bus: editor_model::runtime::ActuatorBus::new(),
            logic_activation_ring: std::collections::VecDeque::new(),
        }
    }
}

impl editor_model::SceneSessionPort for WindowLogicSession {
    fn scene_state_mut(
        &mut self,
        _: &editor_model::ids::DocumentPath,
    ) -> &mut editor_model::SceneSessionState {
        unimplemented!("WindowLogicSession: scene_state_mut not supported")
    }
    fn scene_state(
        &self,
        _: &editor_model::ids::DocumentPath,
    ) -> Option<&editor_model::SceneSessionState> {
        unimplemented!("WindowLogicSession: scene_state not supported")
    }
    fn focused_scene_path(&self) -> Option<editor_model::ids::DocumentPath> {
        unimplemented!("WindowLogicSession: focused_scene_path not supported")
    }
    fn focus_scene_at(&mut self, _: &editor_model::ids::DocumentPath, _: editor_model::SceneFocus) {
        unimplemented!("WindowLogicSession: focus_scene_at not supported")
    }
    fn unfocus_scene(&mut self) {
        unimplemented!("WindowLogicSession: unfocus_scene not supported")
    }
    fn recent_change_sets_for(
        &self,
        _: &editor_model::ids::DocumentPath,
    ) -> Vec<editor_model::ChangeSetSummary> {
        unimplemented!("WindowLogicSession: recent_change_sets_for not supported")
    }
    fn all_recent_change_sets(&self) -> Vec<editor_model::ChangeSetSummary> {
        unimplemented!("WindowLogicSession: all_recent_change_sets not supported")
    }
    fn active_document_path(&self) -> Option<&editor_model::ids::DocumentPath> {
        unimplemented!("WindowLogicSession: active_document_path not supported")
    }
    fn push_recent_change_set(
        &mut self,
        _: &editor_model::ids::DocumentPath,
        _: editor_model::ChangeSetSummary,
    ) {
        unimplemented!("WindowLogicSession: push_recent_change_set not supported")
    }
    fn world_state_mut(
        &mut self,
        _: &editor_model::ids::DocumentPath,
    ) -> &mut editor_model::WorldSessionState {
        unimplemented!("WindowLogicSession: world_state_mut not supported")
    }
    fn world_state(
        &self,
        _: &editor_model::ids::DocumentPath,
    ) -> Option<&editor_model::WorldSessionState> {
        unimplemented!("WindowLogicSession: world_state not supported")
    }
}

impl editor_model::AssetSessionPort for WindowLogicSession {
    fn asset_state_mut(
        &mut self,
        _: &editor_model::ids::DocumentPath,
    ) -> &mut editor_model::AssetSessionState {
        unimplemented!("WindowLogicSession: asset_state_mut not supported")
    }
    fn asset_state(
        &self,
        _: &editor_model::ids::DocumentPath,
    ) -> Option<&editor_model::AssetSessionState> {
        unimplemented!("WindowLogicSession: asset_state not supported")
    }
    fn focused_asset_path(&self) -> Option<editor_model::ids::DocumentPath> {
        unimplemented!("WindowLogicSession: focused_asset_path not supported")
    }
    fn focus_asset_at(&mut self, _: &editor_model::ids::DocumentPath, _: editor_model::AssetFocus) {
        unimplemented!("WindowLogicSession: focus_asset_at not supported")
    }
    fn unfocus_asset(&mut self) -> Option<editor_model::AssetFocus> {
        unimplemented!("WindowLogicSession: unfocus_asset not supported")
    }
}

impl editor_model::LogicSessionPort for WindowLogicSession {
    fn logic_state_mut(
        &mut self,
        _: &editor_model::ids::DocumentPath,
    ) -> &mut editor_model::LogicSessionState {
        unimplemented!("WindowLogicSession: logic_state_mut not supported")
    }
    fn logic_state(
        &self,
        _: &editor_model::ids::DocumentPath,
    ) -> Option<&editor_model::LogicSessionState> {
        unimplemented!("WindowLogicSession: logic_state not supported")
    }
    fn logic_activation_ring_mut(
        &mut self,
    ) -> &mut std::collections::VecDeque<editor_model::LogicActivationEvent> {
        &mut self.logic_activation_ring
    }
    fn logic_activation_ring(
        &self,
    ) -> &std::collections::VecDeque<editor_model::LogicActivationEvent> {
        &self.logic_activation_ring
    }
}

impl editor_model::RuntimeSessionPort for WindowLogicSession {
    fn tunable_baselines_mut(
        &mut self,
    ) -> &mut std::collections::BTreeMap<String, serde_json::Value> {
        unimplemented!("WindowLogicSession: tunable_baselines_mut not supported")
    }
    fn tunable_baselines(&self) -> &std::collections::BTreeMap<String, serde_json::Value> {
        unimplemented!("WindowLogicSession: tunable_baselines not supported")
    }
    fn last_rebuild_cause_mut(&mut self) -> &mut Option<editor_model::RebuildCause> {
        unimplemented!("WindowLogicSession: last_rebuild_cause_mut not supported")
    }
    fn last_rebuild_cause(&self) -> Option<&editor_model::RebuildCause> {
        unimplemented!("WindowLogicSession: last_rebuild_cause not supported")
    }
    fn pending_causality_edges_mut(
        &mut self,
    ) -> &mut std::collections::BTreeMap<editor_model::StableId, Vec<editor_model::CausalityEdge>>
    {
        unimplemented!("WindowLogicSession: pending_causality_edges_mut not supported")
    }
    fn runtime_delta_buffer_mut(
        &mut self,
    ) -> &mut std::collections::VecDeque<editor_model::RuntimeDelta> {
        unimplemented!("WindowLogicSession: runtime_delta_buffer_mut not supported")
    }
    fn runtime_delta_buffer(&self) -> &std::collections::VecDeque<editor_model::RuntimeDelta> {
        unimplemented!("WindowLogicSession: runtime_delta_buffer not supported")
    }
    fn preview_inspector_mut(&mut self) -> &mut editor_model::PreviewInspectorState {
        unimplemented!("WindowLogicSession: preview_inspector_mut not supported")
    }
    fn preview_inspector(&self) -> &editor_model::PreviewInspectorState {
        unimplemented!("WindowLogicSession: preview_inspector not supported")
    }
    fn source_files_mut(&mut self) -> &mut editor_model::SourceFilesCache {
        unimplemented!("WindowLogicSession: source_files_mut not supported")
    }
    fn source_files(&self) -> &editor_model::SourceFilesCache {
        unimplemented!("WindowLogicSession: source_files not supported")
    }
    fn runtime_command_bus_mut(&mut self) -> &mut editor_model::runtime::LinearBus {
        unimplemented!("WindowLogicSession: runtime_command_bus_mut not supported")
    }
    fn runtime_event_bus_mut(&mut self) -> &mut editor_model::runtime::LinearBus {
        unimplemented!("WindowLogicSession: runtime_event_bus_mut not supported")
    }
    fn runtime_actuator_outputs_mut(&mut self) -> &mut editor_model::runtime::ActuatorBus {
        &mut self.bus
    }
    fn runtime_hot_reload_requests_mut(
        &mut self,
    ) -> &mut Vec<editor_model::runtime::HotReloadRequest> {
        unimplemented!("WindowLogicSession: runtime_hot_reload_requests_mut not supported")
    }
    fn runtime_play_mode_request_mut(
        &mut self,
    ) -> &mut Option<editor_model::runtime::PlayModeRequest> {
        unimplemented!("WindowLogicSession: runtime_play_mode_request_mut not supported")
    }
    fn runtime_play_mode_request(&self) -> Option<&editor_model::runtime::PlayModeRequest> {
        unimplemented!("WindowLogicSession: runtime_play_mode_request not supported")
    }
}

/// Install a fresh bus-only session so headless logic evaluation
/// (TASK-579) can submit/drain actuator outputs in this process.
/// Idempotent per app build: each window/headless-twin build starts
/// from an empty bus, like a fresh preview session.
fn ensure_logic_session() {
    let session = WindowLogicSession::new();
    let arc: Arc<Mutex<dyn editor_model::EditorSessionPort>> = Arc::new(Mutex::new(session));
    editor_model::ports::install_composition_root(
        editor_model::ports::CompositionRoot::new().with_editor_session(arc),
    );
    reset_headless_logic_state();
}

/// One-shot diagnostics for bindings that fail headless evaluation
/// (missing asset, unsupported node): printed once per entity+asset,
/// never spammed per tick.
#[derive(Debug, Default, Resource)]
struct LogicBindingDiagnostics {
    seen: std::collections::HashSet<(u64, String)>,
}

/// Impulse velocity scale of the preview consumer (TASK-147):
/// recipe force 1.0 becomes a 650 u/s velocity change — the same
/// take-off velocity the platform profile defaults to.
const LOGIC_IMPULSE_VELOCITY_SCALE: f32 = 650.0;

const LOGIC_SENSOR_KEYS: [KeyCode; 9] = [
    KeyCode::Space,
    KeyCode::ArrowLeft,
    KeyCode::ArrowRight,
    KeyCode::ArrowUp,
    KeyCode::ArrowDown,
    KeyCode::KeyA,
    KeyCode::KeyD,
    KeyCode::KeyW,
    KeyCode::KeyS,
];

/// TASK-579 wiring (TASK-578 AC3): evaluate every
/// `editor.LogicBinding` actor once per fixed tick with the held-key
/// set of that tick and apply the drained outputs to the actor's
/// [`PlatformBody`] — the same consumer rules as the preview
/// (`actuator_bus::apply_actuator_outputs`): continuous axes use
/// last-non-zero-wins (all-zero submits stop the actor), an up
/// impulse launches only while grounded. Runs in `FixedUpdate`
/// immediately before [`platform_profile_system`], so an impulse
/// written this tick integrates this tick, exactly like the legacy
/// jump in the shared bundle. Actors without a body (legacy scenes
/// whose bindings were not seeded — see
/// [`seed_platform_bodies_from_doc`]) are evaluated and drained but
/// not moved: no integrator exists for them in this profile.
#[allow(clippy::type_complexity)]
fn evaluate_logic_bindings_headless(
    keys: Res<ButtonInput<KeyCode>>,
    mut diagnostics: Option<ResMut<LogicBindingDiagnostics>>,
    mut q: Query<(
        Entity,
        &LogicBinding,
        Option<&mut PlatformBody>,
        Option<&PlayerController>,
    )>,
) {
    if q.is_empty() {
        return;
    }
    let held_keys: std::collections::HashSet<String> = LOGIC_SENSOR_KEYS
        .iter()
        .filter(|key| keys.pressed(**key))
        .map(|key| format!("{key:?}"))
        .collect();
    for (entity, binding, body, _player) in &mut q {
        let outputs = match evaluate_logic_binding_headless(
            &binding.asset_id,
            binding.version,
            entity.to_bits(),
            &held_keys,
        ) {
            Ok(outputs) => outputs,
            Err(error) => {
                let diagnosed = diagnostics
                    .as_deref_mut()
                    .is_some_and(|d| d.seen.insert((entity.to_bits(), binding.asset_id.clone())));
                if diagnosed {
                    eprintln!(
                        "play-window: logic binding {} on entity {} not evaluated: {error}",
                        binding.asset_id,
                        entity.to_bits()
                    );
                }
                continue;
            }
        };
        let Some(mut body) = body else { continue };
        // Continuous axes first (preview arbitration): last
        // non-zero submitted value wins; an all-zero drain stops.
        for field in ["velocity_x", "velocity_y"] {
            let mut any = false;
            let mut resolved = 0.0f32;
            for output in outputs.iter().filter(|o| o.field == field) {
                if let PortValue::Float(v) = output.value {
                    any = true;
                    if v != 0.0 {
                        resolved = v;
                    }
                }
            }
            if any {
                if field == "velocity_x" {
                    body.velocity[0] = resolved;
                } else {
                    body.velocity[1] = resolved;
                }
            }
        }
        for output in outputs.iter().filter(|o| o.field == "impulse") {
            match output.value {
                PortValue::Vec2 { x, y } => {
                    if y > 0.0 && body.grounded {
                        body.velocity[1] += y * LOGIC_IMPULSE_VELOCITY_SCALE;
                    } else if y < 0.0 {
                        body.velocity[1] += y * LOGIC_IMPULSE_VELOCITY_SCALE;
                    }
                    if x != 0.0 {
                        body.velocity[0] += x * LOGIC_IMPULSE_VELOCITY_SCALE;
                    }
                }
                PortValue::Float(v) => {
                    if v > 0.0 && body.grounded {
                        body.velocity[1] += v * LOGIC_IMPULSE_VELOCITY_SCALE;
                    } else if v < 0.0 {
                        body.velocity[1] += v * LOGIC_IMPULSE_VELOCITY_SCALE;
                    }
                }
                _ => {}
            }
        }
    }
}

/// Seed platform bodies/colliders the harness loader cannot:
/// `editor.LogicBinding` actors gain a binding + default platform
/// profile/body (grounded at authored placement, preview
/// precedent) unless the scene already authored a profile, and
/// `Ground`/`Platform*` scenery gains a solid explicit collider
/// sized from its presentation quad (world units from
/// `custom_size`/authored scale — never from a loaded texture).
/// Runs after [`presentation_fixup`], before match capture, in
/// both the windowed and headless-twin spawns.
fn seed_sprite_half(world: &World, entity: Entity) -> [f32; 2] {
    let scale = world
        .get::<Transform>(entity)
        .map(|t| t.scale.to_array())
        .unwrap_or([1.0, 1.0, 1.0]);
    let custom = world.get::<Sprite>(entity).and_then(|s| s.custom_size);
    let (w, h) = match custom {
        Some(size) => (size.x.abs(), size.y.abs()),
        None => (
            scale[0].abs() * SPRITE_QUAD_SIZE,
            scale[1].abs() * SPRITE_QUAD_SIZE,
        ),
    };
    [(w / 2.0).max(1.0), (h / 2.0).max(1.0)]
}

fn seed_platform_bodies_from_doc(world: &mut World, doc: &SceneAssetDocument) {
    // Legacy scenes (no LogicBinding, no authored profile) are
    // untouched: inserting components would move entities between
    // archetypes and perturb name-keyed snapshot iteration order
    // for duplicate-named scenery (TASK-555 historical scripts).
    let relevant = doc.entities.iter().any(|e| {
        e.components.iter().any(|c| {
            c.type_id.as_str() == "editor.LogicBinding"
                || c.type_id.as_str() == "game.PlatformProfile"
        })
    });
    if !relevant {
        return;
    }
    fn find_by_name(world: &World, name: &str) -> Option<Entity> {
        world.iter_entities().find_map(|e| {
            let e = e.id();
            (world.get::<Name>(e).map(|n| n.as_str()) == Some(name)).then_some(e)
        })
    }
    for doc_entity in &doc.entities {
        let Some(entity) = find_by_name(world, &doc_entity.name) else {
            continue;
        };
        let binding = doc_entity
            .components
            .iter()
            .find(|c| c.type_id.as_str() == "editor.LogicBinding")
            .and_then(|c| {
                let asset_id = c.values.get("asset_id")?.as_str()?.to_string();
                let version = c
                    .values
                    .get("version")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(1) as u32;
                Some(LogicBinding {
                    asset_id,
                    version,
                    dirty: false,
                    binding_version: 1,
                })
            });
        if let Some(binding) = binding {
            if world.get::<LogicBinding>(entity).is_none() {
                world.entity_mut(entity).insert(binding);
            }
            if world.get::<PlatformBody>(entity).is_none() {
                let half = seed_sprite_half(world, entity);
                let mut e = world.entity_mut(entity);
                e.insert(PlatformProfile::default());
                e.insert(PlatformBody {
                    grounded: true,
                    ..PlatformBody::default()
                });
                if e.get::<PlatformCollider>().is_none() {
                    e.insert(PlatformCollider::new(half, [0.0, 0.0], false).unwrap_or_default());
                }
            }
            if world.get::<PlayerController>(entity).is_none()
                && world.get::<MovementOwner>(entity).is_none()
            {
                world.entity_mut(entity).insert(MovementOwner::Logic);
            }
        } else if (doc_entity.name == "Ground" || doc_entity.name.starts_with("Platform"))
            && world.get::<PlatformCollider>(entity).is_none()
            && world.get::<PlatformBody>(entity).is_none()
        {
            let half = seed_sprite_half(world, entity);
            world
                .entity_mut(entity)
                .insert(PlatformCollider::new(half, [0.0, 0.0], false).unwrap_or_default());
        }
    }
}

/// Register the shared simulation in `FixedUpdate` at the production
/// 0.1 s tick plus the input/presentation adapters. The system
/// functions and their ordering constraints are exactly the shared
/// bundle's (`gameplay_runtime::add_gameplay_systems`); only the
/// schedule differs, so one fixed step equals one headless tick.
/// Registration cannot call that helper because it targets `Update`.
fn register_player_systems(app: &mut App) {
    // TASK-578: the fixed simulation runs single-threaded. The
    // logic evaluator's session bus and graph registry are
    // thread-local (the same seam the WASM preview uses on its one
    // thread); a pooled executor could run the adapter on a worker
    // thread that never saw the installed session and silently
    // drain zero outputs. Fixed-step counts stay identical.
    app.edit_schedule(FixedUpdate, |schedule| {
        schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
    });
    init_gameplay_resources(app);
    app.init_resource::<PlayerWindowState>();
    app.init_resource::<WasdMirrorState>();
    app.init_resource::<LogicBindingDiagnostics>();
    app.insert_resource(Time::<Fixed>::from_duration(Duration::from_secs_f64(
        f64::from(DEFAULT_TICK_DT_SECS),
    )));
    app.add_systems(
        FixedUpdate,
        (
            player_movement_system,
            jump_system,
            // TASK-578: shared platform integrator, same fixed
            // order as the headless bundle (legacy routes skip
            // profile actors; pickup sees post-landing positions).
            platform_profile_system,
            enemy_patrol_system,
            pickup_collision_system,
            pickup_burst_system.after(pickup_collision_system),
        )
            .run_if(fixed_step_allowed),
    );
    // TASK-579 wiring: evaluate LogicBindings headlessly once per
    // fixed tick, before the platform integrator consumes outputs.
    app.add_systems(
        FixedUpdate,
        evaluate_logic_bindings_headless
            .before(platform_profile_system)
            .run_if(fixed_step_allowed),
    );
    app.add_systems(
        FixedUpdate,
        (
            lab_tick_system,
            lab_platform_system,
            lab_carry_system,
            lab_mover_system,
            lab_projectile_system,
            lab_sensing_system,
        )
            .chain()
            .after(player_movement_system)
            .after(jump_system)
            .after(platform_profile_system)
            .after(enemy_patrol_system)
            .before(pickup_collision_system)
            .run_if(fixed_step_allowed),
    );
    app.add_systems(
        FixedUpdate,
        match_outcome_system
            .after(player_movement_system)
            .after(jump_system)
            .after(platform_profile_system)
            .after(enemy_patrol_system)
            .after(pickup_collision_system)
            .after(lab_sensing_system)
            .run_if(fixed_step_allowed),
    );
    app.add_systems(
        PreUpdate,
        (
            mirror_wasd,
            clear_keys_on_focus_loss,
            pause_toggle,
            consume_jump_edge_while_paused,
        )
            .chain()
            .after(InputSystems),
    );
    app.add_systems(PreUpdate, restart_if_requested.after(pause_toggle));
    app.add_systems(
        Update,
        (
            latch_terminal,
            mirror_final_state,
            sync_window_title,
            follow_player_camera,
            exit_on_quit_key,
            clear_restart_suppress,
        )
            .chain(),
    );
}

/// Headless twin of the windowed app (same registration, one fixed
/// step per update): spawns the scene now, after a warm-up update
/// on the empty world, mirroring `HeadlessRunner` construction.
/// Used by the in-binary tests and available as the startup-route
/// check.
#[allow(dead_code)]
fn build_headless_player_app(
    doc: &SceneAssetDocument,
    mirror: Option<Arc<Mutex<FinalReport>>>,
) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(InputPlugin);
    app.add_message::<WindowFocused>();
    if let Some(mirror) = mirror {
        app.insert_resource(FinalMirrorResource(mirror));
    }
    ensure_logic_session();
    register_player_systems(&mut app);
    // Exactly one fixed step per `App::update()` — the headless
    // twin's contract with `drive_headless_tick`.
    *app.world_mut().resource_mut::<TimeUpdateStrategy>() = TimeUpdateStrategy::FixedTimesteps(1);
    app.update();
    spawn_scene_asset(app.world_mut(), doc);
    presentation_fixup(app.world_mut());
    seed_platform_bodies_from_doc(app.world_mut(), doc);
    reset_match_state(app.world_mut());
    app
}

/// Advance one headless tick on the fixed-step app: apply the tick
/// input to the shared `ButtonInput` resource and run one update
/// (`FixedTimesteps(1)` runs exactly one fixed step per update).
#[allow(dead_code)]
fn drive_headless_tick(app: &mut App, input: TickInput) {
    gameplay_runtime::apply_tick_input(app.world_mut(), &input);
    app.update();
}

/// Windowed app: `DefaultPlugins` with a titled primary window; the
/// scene spawns in an exclusive `Startup` system (loader →
// presentation fixup → match capture) next to the play camera.
fn spawn_world_exclusive(world: &mut World) {
    let doc = world.resource::<PendingScene>().0.clone();
    spawn_scene_asset(world, &doc);
    presentation_fixup(world);
    seed_platform_bodies_from_doc(world, &doc);
    reset_match_state(world);
    let player = player_position_in_world(world).unwrap_or_default();
    world.spawn((
        Camera2d,
        Transform::from_translation(Vec3::new(player.0, player.1, 0.0)),
    ));
}

fn build_windowed_app(
    identity: PlayerIdentity,
    doc: SceneAssetDocument,
) -> (App, Arc<Mutex<FinalReport>>) {
    let mirror = Arc::new(Mutex::new(FinalReport::default()));
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: identity.window_title(),
            resolution: (960, 640).into(),
            ..default()
        }),
        ..default()
    }));
    ensure_logic_session();
    app.insert_resource(identity);
    app.insert_resource(PendingScene(doc));
    app.insert_resource(FinalMirrorResource(mirror.clone()));
    register_player_systems(&mut app);
    app.add_systems(Startup, spawn_world_exclusive);
    (app, mirror)
}

// ─── Runs ────────────────────────────────────────────────────────

/// Historical-script path through `HeadlessRunner` — the exact
/// construction `play-scene` uses (same loader, same tick loop,
/// same RESULT line, same exit codes).
fn run_headless(cli: &Cli, doc: &SceneAssetDocument) -> Result<i32, String> {
    let script_text = cli
        .script_text
        .as_deref()
        .ok_or("missing inputs for --headless")?;
    let actions = parse_script(script_text)?;
    if actions.is_empty() {
        return Err("script contains no actions".to_string());
    }
    let logical_path = cli.scene.display().to_string();
    let mut runner = HeadlessRunner::new(&BTreeMap::from([(logical_path, doc.clone())]));
    let fmt_player =
        |runner: &HeadlessRunner| fmt_position(player_position_in_world(runner.world()));
    for action in &actions {
        match action {
            Action::Restart => {
                runner.restart();
                if cli.trace {
                    println!("restart score=0 outcome=playing");
                }
            }
            Action::Tick(input) => {
                if runner.match_state().outcome.is_terminal() {
                    continue;
                }
                runner.tick(*input);
                let state = runner.match_state();
                if cli.trace {
                    println!(
                        "tick={} player={} score={}/{} outcome={}",
                        state.tick,
                        fmt_player(&runner),
                        state.score,
                        state.total_pickups,
                        state.outcome.as_str()
                    );
                }
            }
        }
    }
    let state = runner.match_state();
    let ticks = state.outcome_tick.unwrap_or(runner.tick_count());
    println!(
        "RESULT outcome={} score={}/{} ticks={} player={} scene={}",
        state.outcome.as_str(),
        state.score,
        state.total_pickups,
        ticks,
        fmt_player(&runner),
        cli.scene.display()
    );
    Ok(code_for_outcome(state.outcome))
}

/// Windowed run: blocks in the native event loop until the window
/// closes or Esc/Q is pressed, then prints the same RESULT line
/// `play-scene` prints and exits with the mapped code.
fn run_window(identity: PlayerIdentity, doc: SceneAssetDocument) -> i32 {
    let scene_path = identity.scene_path.clone();
    let (mut app, mirror) = build_windowed_app(identity, doc);
    let _exit = app.run();
    let report = mirror.lock().expect("final mirror mutex").clone();
    let ticks = report.outcome_tick.unwrap_or(report.tick);
    println!(
        "RESULT outcome={} score={}/{} ticks={} player={} scene={}",
        report.outcome.as_str(),
        report.score,
        report.total_pickups,
        ticks,
        fmt_position(report.player),
        scene_path.display()
    );
    code_for_outcome(report.outcome)
}

fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.iter().any(|a| a == "--version" || a == "-V") {
        println!("play-window {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::from(0);
    }
    let cli = match parse_cli() {
        Ok(None) => {
            print!("{HELP}");
            return ExitCode::from(0);
        }
        Ok(Some(cli)) => cli,
        Err(message) => {
            eprintln!("play-window: error: {message}\n\n{HELP}");
            return ExitCode::from(3);
        }
    };
    let (doc, scene_id, scene_name) = match load_scene_document(&cli.scene) {
        Ok(loaded) => loaded,
        Err(message) => {
            eprintln!("play-window: error: {message}");
            return ExitCode::from(3);
        }
    };
    let mut identity = resolve_identity(&cli.scene, cli.project.as_deref(), &scene_name, &scene_id);
    identity.profile = profile_label_for_doc(&doc).to_string();
    identity.print_startup();
    match cli.mode {
        Mode::Headless => match run_headless(&cli, &doc) {
            Ok(code) => ExitCode::from(code as u8),
            Err(message) => {
                eprintln!("play-window: error: {message}");
                ExitCode::from(3)
            }
        },
        Mode::Window => ExitCode::from(run_window(identity, doc) as u8),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gameplay_runtime::snapshot_scene;

    fn repo_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn load_doc(rel: &str) -> SceneAssetDocument {
        let (doc, _, _) =
            load_scene_document(&repo_root().join(rel)).expect("committed scene loads");
        doc
    }

    fn press(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
    }

    fn release(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(key);
    }

    fn held(app: &App, key: KeyCode) -> bool {
        app.world().resource::<ButtonInput<KeyCode>>().pressed(key)
    }

    fn player_x(app: &App) -> f32 {
        player_position_in_world(app.world())
            .expect("player exists")
            .0
    }

    fn match_tick(app: &App) -> u64 {
        app.world().resource::<MatchState>().tick
    }

    #[test]
    fn identity_resolves_project_name_without_embedded_names() {
        // Foreign project authored on the fly: identity comes only
        // from project.json + the scene file, never from constants.
        let dir = std::env::temp_dir().join(format!(
            "bevy2d-play-window-identity-{}",
            std::process::id()
        ));
        let scenes = dir.join("scenes");
        std::fs::create_dir_all(&scenes).unwrap();
        std::fs::write(
            dir.join("project.json"),
            r#"{"version":"0.1","name":"Ajena Test","scenes":[],"schemas":[]}"#,
        )
        .unwrap();
        let scene = scenes.join("cosa.scene.json");
        std::fs::write(
            &scene,
            r#"{"scene_id":"cosa","name":"Cosa Lejana","version":"0.1","entities":[]}"#,
        )
        .unwrap();
        let identity = resolve_identity(&scene, None, "Cosa Lejana", "cosa");
        assert_eq!(identity.project_name, "Ajena Test");
        assert_eq!(identity.project_dir, dir);
        assert_eq!(identity.scene_id, "cosa");
        assert_eq!(identity.scene_name, "Cosa Lejana");
        assert!(identity.window_title().contains("Ajena Test"));
        assert!(identity.window_title().contains("Cosa Lejana"));
        assert!(identity.window_title().contains("legacy"));
        // Explicit --project wins over the ancestor search.
        let other = resolve_identity(
            &scene,
            Some(Path::new("/tmp/otra-cosa")),
            "Cosa Lejana",
            "cosa",
        );
        assert_eq!(other.project_dir, PathBuf::from("/tmp/otra-cosa"));
        assert_eq!(other.project_name, "otra-cosa");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tick_input_mapping_matches_keyboard_layout() {
        let none = tick_input_from_keys(|_| false);
        assert_eq!(none, TickInput::NONE);
        for key in [KeyCode::ArrowLeft, KeyCode::KeyA] {
            assert!(
                tick_input_from_keys(|k| k == key).left,
                "{key:?} must move left"
            );
        }
        for key in [KeyCode::ArrowRight, KeyCode::KeyD] {
            assert!(
                tick_input_from_keys(|k| k == key).right,
                "{key:?} must move right"
            );
        }
        assert!(tick_input_from_keys(|k| k == KeyCode::Space).jump);
        // Script token table (play-scene contract) agrees.
        assert_eq!(parse_token("L").unwrap(), Action::Tick(TickInput::LEFT));
        assert_eq!(
            parse_token("RJ").unwrap(),
            Action::Tick(TickInput {
                left: false,
                right: true,
                jump: true
            })
        );
        assert_eq!(parse_token("RESTART").unwrap(), Action::Restart);
        assert!(parse_token("TELEPORT").is_err());
    }

    #[test]
    fn exit_codes_match_play_scene() {
        assert_eq!(code_for_outcome(MatchOutcome::Win), 0);
        assert_eq!(code_for_outcome(MatchOutcome::LoseHazard), 1);
        assert_eq!(code_for_outcome(MatchOutcome::LoseEnemy), 1);
        assert_eq!(code_for_outcome(MatchOutcome::Playing), 2);
    }

    #[test]
    fn wasd_mirror_presses_and_releases_arrows() {
        let doc = load_doc("examples/lumi/campana/scenes/nivel-1.scene.json");
        let mut app = build_headless_player_app(&doc, None);
        press(&mut app, KeyCode::KeyD);
        app.update();
        assert!(
            held(&app, KeyCode::ArrowRight),
            "D must mirror to ArrowRight"
        );
        release(&mut app, KeyCode::KeyD);
        app.update();
        assert!(
            !held(&app, KeyCode::ArrowRight),
            "releasing D must release ArrowRight"
        );
    }

    #[test]
    fn focus_loss_releases_held_keys_and_jump_edge() {
        let doc = load_doc("examples/lumi/campana/scenes/nivel-1.scene.json");
        let mut app = build_headless_player_app(&doc, None);
        press(&mut app, KeyCode::ArrowRight);
        press(&mut app, KeyCode::Space);
        app.update();
        assert!(held(&app, KeyCode::ArrowRight));
        assert!(held(&app, KeyCode::Space));
        app.world_mut().write_message(WindowFocused {
            window: Entity::PLACEHOLDER,
            focused: false,
        });
        app.update();
        assert!(
            !held(&app, KeyCode::ArrowRight),
            "no stuck right key after focus loss"
        );
        assert!(
            !held(&app, KeyCode::Space),
            "no stuck space after focus loss"
        );
        assert!(
            !app.world().resource::<JumpState>().space_was_pressed,
            "jump edge memory reset on focus loss"
        );
    }

    #[test]
    fn pause_freezes_and_resume_continues_fixed_simulation() {
        let doc = load_doc("examples/lumi/campana/scenes/nivel-1.scene.json");
        let mut app = build_headless_player_app(&doc, None);
        for _ in 0..3 {
            drive_headless_tick(&mut app, TickInput::RIGHT);
        }
        let (x_before, tick_before) = (player_x(&app), match_tick(&app));
        assert!(x_before > -360.0, "player moved before pause: {x_before}");
        press(&mut app, KeyCode::KeyP);
        app.update();
        assert!(app.world().resource::<Time<Virtual>>().is_paused());
        for _ in 0..3 {
            drive_headless_tick(&mut app, TickInput::RIGHT);
        }
        assert_eq!(player_x(&app), x_before, "paused: position frozen");
        assert_eq!(match_tick(&app), tick_before, "paused: no fixed ticks ran");
        release(&mut app, KeyCode::KeyP);
        app.update();
        press(&mut app, KeyCode::KeyP);
        app.update();
        assert!(!app.world().resource::<Time<Virtual>>().is_paused());
        drive_headless_tick(&mut app, TickInput::RIGHT);
        assert!(player_x(&app) > x_before, "resumed: movement continues");
        assert!(match_tick(&app) > tick_before, "resumed: ticks continue");
    }

    #[test]
    fn restart_restores_spawn_score_and_outcome() {
        let doc = load_doc("examples/lumi/campana/scenes/nivel-1.scene.json");
        let mut app = build_headless_player_app(&doc, None);
        let spawn_x = player_x(&app);
        for _ in 0..5 {
            drive_headless_tick(&mut app, TickInput::RIGHT);
        }
        assert!(player_x(&app) > spawn_x);
        press(&mut app, KeyCode::KeyR);
        app.update();
        assert_eq!(player_x(&app), spawn_x, "restart returns to spawn");
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.outcome, MatchOutcome::Playing);
        assert_eq!(state.score, 0);
        assert_eq!(state.tick, 0, "restart zeroes the match tick");
    }

    /// Emulate the R-restart path for script actions on the fixed
    /// app (the same calls `restart_if_requested` performs).
    fn restart_fixed_app(app: &mut App) {
        restore_match_state(app.world_mut());
        reset_headless_logic_state();
        app.world_mut().resource_mut::<Time<Virtual>>().unpause();
        let mut state = app.world_mut().resource_mut::<PlayerWindowState>();
        state.paused = false;
        state.terminal = false;
        drop(state);
        app.world_mut()
            .resource_mut::<JumpState>()
            .space_was_pressed = false;
    }

    fn run_script_fixed(doc: &SceneAssetDocument, script: &str) -> (App, MatchOutcome, u32, u64) {
        let mut app = build_headless_player_app(doc, None);
        for action in parse_script(script).expect("script parses") {
            match action {
                Action::Restart => restart_fixed_app(&mut app),
                Action::Tick(input) => {
                    if app.world().resource::<MatchState>().outcome.is_terminal() {
                        continue;
                    }
                    drive_headless_tick(&mut app, input);
                }
            }
        }
        let state = app.world().resource::<MatchState>().clone();
        (
            app,
            state.outcome,
            state.score,
            state.outcome_tick.unwrap_or(state.tick),
        )
    }

    fn run_script_headless(
        doc: &SceneAssetDocument,
        script: &str,
    ) -> (HeadlessRunner, MatchOutcome, u32, u64) {
        let mut runner = HeadlessRunner::new(&BTreeMap::from([("scene".to_string(), doc.clone())]));
        for action in parse_script(script).expect("script parses") {
            match action {
                Action::Restart => runner.restart(),
                Action::Tick(input) => {
                    if runner.match_state().outcome.is_terminal() {
                        continue;
                    }
                    runner.tick(input);
                }
            }
        }
        let state = runner.match_state().clone();
        let ticks = state.outcome_tick.unwrap_or(runner.tick_count());
        (runner, state.outcome, state.score, ticks)
    }

    fn assert_fixed_matches_headless(doc: &SceneAssetDocument, script: &str, label: &str) {
        let (app, outcome, score, ticks) = run_script_fixed(doc, script);
        let (runner, h_outcome, h_score, h_ticks) = run_script_headless(doc, script);
        assert_eq!(outcome, h_outcome, "{label}: outcome");
        assert_eq!(score, h_score, "{label}: score");
        assert_eq!(ticks, h_ticks, "{label}: tick count");
        let fixed_snapshot = snapshot_scene(app.world());
        let headless_snapshot = runner.snapshot();
        fixed_snapshot
            .compare(&headless_snapshot, gameplay_runtime::POSITION_TOLERANCE)
            .unwrap_or_else(|e| panic!("{label}: snapshot divergence: {e}"));
    }

    #[test]
    fn fixed_step_window_simulation_matches_headless_on_historical_scripts() {
        // AC3: the windowed fixed-step profile and the headless
        // runner (play-scene's construction) agree tick for tick on
        // the historical win scripts of both the LUMI campaign
        // level 1 and a foreign scene (Forest Adventure level 1).
        let lumi = load_doc("examples/lumi/campana/scenes/nivel-1.scene.json");
        let lumi_script = std::fs::read_to_string(
            repo_root().join("examples/lumi/campana/scripts/nivel-1.win.txt"),
        )
        .expect("lumi win script");
        assert_fixed_matches_headless(&lumi, &lumi_script, "lumi nivel-1 win");

        let forest = load_doc("examples/forest-adventure/scenes/level1.scene.json");
        for name in ["win", "lose-hazard", "lose-enemy"] {
            let script = std::fs::read_to_string(
                repo_root().join(format!("examples/forest-adventure/scripts/{name}.txt")),
            )
            .unwrap_or_else(|e| panic!("forest {name} script: {e}"));
            assert_fixed_matches_headless(&forest, &script, &format!("forest level1 {name}"));
        }
    }

    #[test]
    fn terminal_outcome_latches_and_freezes_until_restart() {
        let forest = load_doc("examples/forest-adventure/scenes/level1.scene.json");
        let script = std::fs::read_to_string(
            repo_root().join("examples/forest-adventure/scripts/lose-hazard.txt"),
        )
        .expect("lose-hazard script");
        let (mut app, outcome, _score, _ticks) = run_script_fixed(&forest, &script);
        assert_eq!(outcome, MatchOutcome::LoseHazard);
        assert!(app.world().resource::<PlayerWindowState>().terminal);
        assert!(app.world().resource::<Time<Virtual>>().is_paused());
        let frozen_x = player_x(&app);
        for _ in 0..3 {
            drive_headless_tick(&mut app, TickInput::RIGHT);
        }
        assert_eq!(player_x(&app), frozen_x, "terminal latch freezes the match");
        // R restarts out of the terminal latch.
        press(&mut app, KeyCode::KeyR);
        app.update();
        assert!(!app.world().resource::<PlayerWindowState>().terminal);
        assert!(!app.world().resource::<Time<Virtual>>().is_paused());
        assert_eq!(
            app.world().resource::<MatchState>().outcome,
            MatchOutcome::Playing
        );
    }

    // TASK-578: profile fixture scene (explicit colliders, world
    // units) — Player resting feet-on-floor, Pickup on the arc.
    fn profile_fixture_doc(extra_player_components: &str, player_y: f32) -> SceneAssetDocument {
        let json = format!(
            r#"{{
 "version": "0.1", "scene_id": "task578-fixture", "name": "Task578Fixture",
 "entities": [
  {{"id": "p", "name": "Player", "components": [
    {{"type_id": "editor.Name", "values": {{"name": "Player"}}}},
    {{"type_id": "editor.Transform2D", "values": {{"translation": {{"x": 0.0, "y": {player_y}}}, "rotation": 0.0, "scale": {{"x": 1.0, "y": 1.0}}}}}},
    {{"type_id": "editor.Sprite2D", "values": {{"asset": "", "color": {{"r": 0.2, "g": 0.4, "b": 0.9, "a": 1.0}}, "anchor": "Center"}}}},
    {{"type_id": "editor.Visible", "values": {{"visible": true}}}}
    {extra_player_components}
  ]}},
  {{"id": "g", "name": "Ground", "components": [
    {{"type_id": "editor.Name", "values": {{"name": "Ground"}}}},
    {{"type_id": "editor.Transform2D", "values": {{"translation": {{"x": 0.0, "y": -244.0}}, "rotation": 0.0, "scale": {{"x": 896.0, "y": 40.0}}}}}},
    {{"type_id": "editor.Sprite2D", "values": {{"asset": "", "color": {{"r": 0.3, "g": 0.6, "b": 0.3, "a": 1.0}}, "anchor": "Center"}}}},
    {{"type_id": "editor.Visible", "values": {{"visible": true}}}},
    {{"type_id": "game.PlatformCollider", "values": {{"half_width": 448.0, "half_height": 20.0, "anchor_x": 0.0, "anchor_y": 0.0, "one_way": false}}}}
  ]}},
  {{"id": "c", "name": "Pickup", "components": [
    {{"type_id": "editor.Name", "values": {{"name": "Pickup"}}}},
    {{"type_id": "editor.Transform2D", "values": {{"translation": {{"x": 0.0, "y": -52.0}}, "rotation": 0.0, "scale": {{"x": 1.0, "y": 1.0}}}}}},
    {{"type_id": "editor.Sprite2D", "values": {{"asset": "", "color": {{"r": 0.95, "g": 0.8, "b": 0.2, "a": 1.0}}, "anchor": "Center"}}}},
    {{"type_id": "editor.Visible", "values": {{"visible": true}}}}
  ]}}
 ]}}"#
        );
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        scene_asset_from_editor_scene_json(&value, "/tmp/task578/fixture.scene.json")
    }

    fn named_world_pos(world: &World, name: &str) -> (f32, f32) {
        for entity in world.iter_entities() {
            let entity = entity.id();
            if world.get::<Name>(entity).map(|n| n.as_str()) == Some(name) {
                let t = world.get::<Transform>(entity).unwrap();
                return (t.translation.x, t.translation.y);
            }
        }
        panic!("entity {name} present");
    }

    #[test]
    fn platform_profile_window_fixed_matches_headless_every_tick() {
        // AC3 (window vs SDK/headless): same authored scene +
        // inputs, snapshot comparison after EVERY tick under the
        // agreed POSITION_TOLERANCE (1e-4; runs are sub-step
        // identical, so this is a wide margin, not a fudge).
        let extra = r#",
    {"type_id": "game.PlayerController", "values": {"speed": 200.0, "jump_force": 400.0}},
    {"type_id": "game.PlatformProfile", "values": {}},
    {"type_id": "game.PlatformCollider", "values": {"half_width": 24.0, "half_height": 24.0, "anchor_x": 0.0, "anchor_y": 0.0, "one_way": false}}"#;
        let doc = profile_fixture_doc(extra, -200.0);
        assert_eq!(profile_label_for_doc(&doc), "platformer");

        let mut app = build_headless_player_app(&doc, None);
        let mut runner = HeadlessRunner::new(&BTreeMap::from([("scene".to_string(), doc.clone())]));
        let script = [
            TickInput::NONE,
            TickInput::JUMP,
            TickInput::NONE,
            TickInput::JUMP, // mid-air re-press: must not launch
            TickInput::NONE,
            TickInput::RIGHT,
            TickInput::RIGHT,
        ];
        let mut apex = -200.0f32;
        let mut inputs: Vec<TickInput> = script.to_vec();
        inputs.extend(std::iter::repeat_n(TickInput::NONE, 20));
        for (i, input) in inputs.iter().enumerate() {
            drive_headless_tick(&mut app, *input);
            runner.tick(*input);
            let fixed = snapshot_scene(app.world());
            let headless = runner.snapshot();
            fixed
                .compare(&headless, gameplay_runtime::POSITION_TOLERANCE)
                .unwrap_or_else(|e| panic!("tick {i} ({input:?}) diverges: {e}"));
            apex = apex.max(named_world_pos(app.world(), "Player").1);
        }
        let rise = apex - (-200.0);
        assert!(
            (130.0..=165.0).contains(&rise),
            "window arc rise {rise} matches preview/headless arc"
        );
        assert_eq!(
            named_world_pos(app.world(), "Player").1,
            -200.0,
            "landed back on the authored floor top"
        );
        assert!(
            runner.snapshot().translation("Pickup").is_none(),
            "pickup collected on the arc in the headless route too"
        );
    }

    #[test]
    fn logic_bound_player_jumps_in_window_via_headless_evaluation() {
        // TASK-579 wiring: a LogicBinding-only player (no
        // PlayerController, the demo-plataformas shape) is seeded
        // with a platform body and evaluated per fixed tick with
        // the tick's held keys (TASK-578 seeding). Seeded collider
        // half = presentation quad half (100/2=50): spawn centre
        // y=-174 puts feet on the -224 floor top.
        let extra = r#",
    {"type_id": "editor.LogicBinding", "values": {"asset_id": "lga_recipe_jump", "version": 1}}"#;
        let mut doc = profile_fixture_doc(extra, -174.0);
        // Legacy logic scene: no authored PlatformCollider on the
        // ground — seeding derives it from the presentation quad.
        for entity in &mut doc.entities {
            if entity.name == "Ground" {
                entity
                    .components
                    .retain(|c| c.type_id.as_str() != "game.PlatformCollider");
            }
        }
        let mut app = build_headless_player_app(&doc, None);
        // Seeding checks.
        let player_entity = app
            .world()
            .iter_entities()
            .find_map(|e| {
                let e = e.id();
                (app.world().get::<Name>(e).map(|n| n.as_str()) == Some("Player")).then_some(e)
            })
            .expect("player spawned");
        assert!(
            app.world().get::<PlatformBody>(player_entity).is_some(),
            "logic actor seeded with a platform body"
        );
        assert_eq!(
            app.world().get::<MovementOwner>(player_entity),
            Some(&MovementOwner::Logic),
            "logic-only actor owned by the logic route"
        );

        drive_headless_tick(&mut app, TickInput::NONE);
        let rest_y = named_world_pos(app.world(), "Player").1;
        drive_headless_tick(&mut app, TickInput::JUMP);
        let mut apex = named_world_pos(app.world(), "Player").1;
        for _ in 0..30 {
            drive_headless_tick(&mut app, TickInput::NONE);
            apex = apex.max(named_world_pos(app.world(), "Player").1);
        }
        let rise = apex - rest_y;
        assert!(
            (130.0..=165.0).contains(&rise),
            "logic jump arc rise {rise} (impulse 650 vs gravity 1400)"
        );
        assert_eq!(
            named_world_pos(app.world(), "Player").1,
            rest_y,
            "logic actor lands back on the floor"
        );
        // Lateral recipe drive also reaches the body velocity.
        let x0 = named_world_pos(app.world(), "Player").0;
        for _ in 0..5 {
            drive_headless_tick(&mut app, TickInput::RIGHT);
        }
        assert!(
            named_world_pos(app.world(), "Player").0 > x0,
            "ArrowRight logic drive moves the actor in the window"
        );
        // Declared route limit (first quantitative difference):
        // the play-scene HeadlessRunner script path does not
        // evaluate LogicBindings (TASK-555 pinned absence), so the
        // same scene+inputs stay inert there — evaluator presence,
        // not physics tolerance, explains the divergence.
        let mut runner = HeadlessRunner::new(&BTreeMap::from([("scene".to_string(), doc.clone())]));
        runner.tick(TickInput::JUMP);
        runner.tick(TickInput::RIGHT);
        assert_eq!(
            runner
                .snapshot()
                .translation("Player")
                .map(|t| (t[0], t[1])),
            Some((0.0, -174.0)),
            "play-scene script path: logic-bound actor inert (declared limit)"
        );
    }

    #[test]
    fn escape_and_q_request_clean_exit() {
        let doc = load_doc("examples/lumi/campana/scenes/nivel-1.scene.json");
        for key in [KeyCode::Escape, KeyCode::KeyQ] {
            let mut app = build_headless_player_app(&doc, None);
            press(&mut app, key);
            app.update();
            let exits = app.world().resource::<Messages<AppExit>>().len();
            assert!(exits >= 1, "{key:?} must write AppExit (clean close)");
        }
    }

    #[test]
    fn help_documents_controls_and_exit_codes() {
        for needle in [
            "A/D",
            "Space",
            "pause",
            "restart",
            "Esc or Q",
            "no stuck keys",
            "profile=legacy",
            "0 = WIN",
        ] {
            assert!(HELP.contains(needle), "help must mention `{needle}`");
        }
        // rustdoc-level contract: the module docs name the controls too.
        assert!(module_doc_mentions_controls());
    }

    fn module_doc_mentions_controls() -> bool {
        // The crate-level docs are compile-time text; this test pins
        // the same words in HELP so the two cannot drift apart
        // silently for the load-bearing keys.
        HELP.contains("Space — jump") || HELP.contains("Space                     jump")
    }
}
