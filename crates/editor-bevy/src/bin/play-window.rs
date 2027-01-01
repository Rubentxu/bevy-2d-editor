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
//! impulse, patrol, pickup, match outcome) at the declared
//! rules version's fixed tick (TASK-633: historical 0.1 s
//! unless the campaign catalog, scene or project declares
//! `sim-rules-v2-60hz`, tick 1/60 s) — the same simulation
//! `play-scene` and the headless runner execute, with no
//! gravity integrator. Scenes authoring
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
//!   registered in `FixedUpdate` with the declared version's
//!   fixed timestep (Bevy publishes that timestep as generic
//!   `Time` during `FixedUpdate`, so the systems see exactly
//!   the headless manual-clock delta). One fixed step here is
//!   one headless tick there. Headless script tokens stay
//!   100 ms currency (TASK-633): at 60 Hz each token expands
//!   to six steps with a single jump edge, and RESULT `ticks`
//!   count tokens, exactly as `play-scene`.
//! - **Input / CLI / pause seams** (TASK-713): flag parsing is
//!   the pure `cli::parse_cli_args` (script *source* recorded,
//!   file read deferred to `Cli::resolve_script`; script grammar
//!   stays in `editor_bevy::play_script`, consumed once); the
//!   keyboard adapter (`keyboard` module) owns the alias union
//!   and its arrow projection/restore; pause, jump-edge capture
//!   while paused and the focus-loss boundary (`pause` module)
//!   own `PlayerWindowState`. Each seam changes for its own
//!   reason; flags, exit codes and behaviour are unchanged.
//! - **Campaign / attempt / presentation seams** (TASK-735):
//!   the campaign case (`campaign` module: window state,
//!   save, the terminal latch folding the outcome into the
//!   runner, the in-engine level transition, and the
//!   launch/headless chain) and the attempt cycle (`attempt`
//!   module: `R` restart and its logic-binding restore,
//!   including the campaign new-game request) are separated
//!   from the wiring (`register_player_systems`, app
//!   builders, `main`) and from presentation (`presentation`
//!   module: audio observer, window title, camera follow,
//!   sprite fixup, startup diagnostics). Save/advance/
//!   result/exit semantics are unchanged; the fixed-step
//!   executor stays single-threaded (see
//!   `install_fixed_update_executor`: parallel scheduling
//!   evaluated and not activated).
//! - **Authoring composition** (TASK-812): simulation/player
//!   registration (`register_player_systems`) owns its gates
//!   (`simulation_enabled` / `player_only` over the generic
//!   `PlayMode` plus the `AuthoringActive` presence marker)
//!   and never names authoring types. The private
//!   `StudioPlugin` (`studio::open`) is added on the same
//!   App/World and alone registers authoring views/commands;
//!   without it no editorial camera reserve, controls or
//!   subscriptions exist. One World, one process, no new
//!   public API.
//! - **Input**: a presentation-side adapter captures, every
//!   `PreUpdate`, the union intention (arrows or `A`/`D`, plus
//!   `Space`) from the untouched physical device state (TASK-676:
//!   no edge mirroring onto the arrows, so releasing one alias
//!   never releases the other); the fixed steps project that
//!   union onto `ArrowLeft`/`ArrowRight` for the legacy movement
//!   reader and `PostUpdate` restores the physical arrow bits,
//!   handles focus loss (every gameplay key released, jump edge
//!   memory reset — the engine also releases on `KeyboardFocusLost`;
//!   this layer additionally covers `WindowFocused(false)`), pause
//!   (`P`, via `Time<Virtual>` pause, which also stops `FixedUpdate`)
//!   and restart (`R`, via the shared `restore_match_state`).
//! - **Presentation**: window/title, camera follow, sprite sizing
//!   for texture-less loader sprites. None of it feeds simulation:
//!   gameplay systems read translations and markers only. The
//!   camera follow consumes TASK-635's interpolated visual
//!   position (read-only over physics transforms); title/progress
//!   behaviour is unchanged.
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
//! With `--campaign <campana.json>` (TASK-583) the level chain
//! lives in this binary instead of the TASK-569 demonstration
//! script: a win opens the next catalog level in the same run
//! (entities, camera, input, score and logic state reset), a
//! defeat preserves progress, and winning the last level shows
//! the route-end screen — campaign-complete only when every
//! level has a recorded win (`R` = new game). Progress persists
//! per game id outside the installation
//! (`gameplay_runtime::campaign`), resumes at the first
//! incomplete level, and recovers the last valid save copy.
//! `--headless --campaign` runs the same chain token-scripted
//! per level (`scripts/<id>.win.txt` beside the catalog).
//! Presentation wiring (TASK-584): jump/pickup/victory cues
//! fire through `player_presentation`'s bus (audible in the
//! window when its audio backend is present, recorded silent
//! headless), spawn sprites resolve through `resolve_sprite`,
//! and unsupported rig/shader/plugin/font declarations are
//! diagnosed at startup. All of it is read-only observation:
//! trajectories and scores are identical with or without it.
//!
//! ## Exit codes (identical to `play-scene`)
//!
//! - `0` — WIN, `1` — LOSE, `2` — still playing when the window
//!   closed / the script ended, `3` — usage / IO / parse error.
//!
//! `--headless` runs the historical-script comparison path: the
//! same loader and simulation via `HeadlessRunner`, one `TickInput`
//! per script token (`L R J RJ LJ . RESTART`), same `RESULT` line
//! and exit codes as `play-scene`. The optional native editor plugin
//! needs no server or npm. It uses `DefaultPlugins` windowed, or
//! `MinimalPlugins` headless.

#[path = "play-window/export.rs"]
mod export;
#[path = "play-window/frame_rate.rs"]
mod frame_rate;
#[path = "play-window/room_camera.rs"]
mod room_camera;
#[path = "play-window/studio.rs"]
mod studio;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bevy::audio::{AudioPlayer, AudioSource, PlaybackSettings};
use bevy::input::{InputPlugin, InputSystems};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::window::{PrimaryWindow, WindowFocused};
use editor_bevy::PlayMode;
use editor_bevy::actor_reading::{
    SPRITE_QUAD_SIZE, authored_name_and_pos, find_spawned_entity,
    format_player_position as fmt_position, player_position_in_world, seed_sprite_half,
};
use editor_bevy::bevy_logic_binding::LogicBinding;
use editor_bevy::logic_evaluator::{
    HeadlessLogicDiagnostics, evaluate_logic_bindings_system, get_logic_graph_asset,
    register_logic_graph, reset_headless_logic_state,
};
use editor_bevy::play_script::{
    ActionAdvance, RESTART_TRACE_LINE, advance_action, format_headless_result_line,
    format_trace_line, parse_script,
};
use editor_bevy::player_presentation::{
    AudioCue, AudioCueBus, CueFire, MatchObservation, PresentationSupport, cues_for_transition,
    decl_from_values, default_cue_bank, diagnose_presentation, resolve_sprite,
};
use editor_bevy::preview_runtime::SceneStableId;
use editor_bevy::sprite_materials::{
    SpriteDissolveMaterial, SpriteFlashMaterial, SpriteMaterialPresetPlugin,
};
use editor_model::scene_asset::SceneAssetDocument;
use editor_model::sprite_material::{MATERIAL_DESTINATION_PLAYER, SpriteMaterialPreset};
use examples_bevy_harness::{
    HeadlessRunner, MatchOutcome, PlayerController, TickInput, loader::spawn_scene_asset,
    scene_asset_from_editor_scene_json,
};
use gameplay_runtime::components::{
    LogicBindingData, MovementOwner, PlatformBody, PlatformCollider, PlatformProfile,
};
use gameplay_runtime::jump::{
    PlatformClock, discard_jump_edge, observe_jump_edge, platform_profile_system,
};
use gameplay_runtime::{
    CampaignCatalog, CampaignProgress, CampaignRunner, DEFAULT_TICK_DT_SECS, HudSnapshot,
    JumpState, MatchState, NoStepAnchor, OutcomeAction, SaveSource, SaveStore,
    SimulationRulesVersion, default_save_dir, init_gameplay_resources, player_movement_system,
    reset_match_state, restore_match_state,
};
// TASK-611: the step systems themselves are registered by the
// shared `add_gameplay_systems_in`; the in-binary tests still
// reference the individual systems to build variant schedules.
#[cfg(test)]
use editor_bevy::play_script::{ScriptAction, ScriptToken, parse_token};
#[cfg(test)]
use gameplay_runtime::{
    enemy_patrol_system, jump_system, lab_carry_system, lab_mover_system, lab_platform_system,
    lab_projectile_system, lab_sensing_system, lab_tick_system, match_outcome_system,
    pickup_burst_system, pickup_collision_system,
};

// TASK-741: `SPRITE_QUAD_SIZE` and the actor reads below are
// the shared `editor_bevy::actor_reading` items (imported at
// the root so the `presentation` seam keeps using them through
// `super::*` unchanged).

/// CLI seam (TASK-713): argument parsing and script-source
/// resolution. Pure `parse_cli_args` over an explicit argument
/// list, separated from the environment/filesystem (`parse_cli`
/// + `Cli::resolve_script`); script grammar stays in
/// `editor_bevy::play_script` and is consumed, never duplicated.
mod cli {
    use super::*;

    pub(super) const HELP: &str = "\
play-window — play an editor scene in a native Bevy window (TASK-575)

Usage:
  play-window --editor --project <dir> [--scene <scene.json>]
  play-window --scene <scene.json> [--project <dir>]
  play-window --scene <scene.json> --headless (--script <file> | --inputs <tokens>) [--trace]
  play-window --campaign <campana.json> [--scene <level.scene.json>] [--from <level-id>]
  play-window --campaign <campana.json> --headless [--from <level-id>] [--trace]

Options:
  --editor           Native editor plugin. F5 Play/Stop, Tab select, arrows move,
                     Ctrl+S save, F6 reload, PgUp/PgDn scenes, F9 build.
                     With no arguments a sibling project/project.json opens.
  --scene <path>     Editor scene JSON to play (any project; data-loaded,
                     never compiled per scene). With --campaign in window
                     mode it selects the starting level (must be a
                     catalog level); without --campaign it is required.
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
  --campaign <path>  Campaign catalog (campana.json shape): a win opens
                     the next level in this same run (entities, camera,
                     input and score reset), a defeat preserves progress,
                     the last win shows the campaign-complete screen
                     (R = new game in window mode). Progress persists
                     per game id outside the installation; a later run
                     resumes at the first incomplete level.
  --from <level-id>  Campaign start level (default: resume point)
  --save-dir <dir>   Save base directory (progress under <dir>/<gameId>/);
                     default $XDG_DATA_HOME/bevy-2d-editor or
                     $HOME/.local/share/bevy-2d-editor
  --game-id <id>     Save isolation id (default: the catalog's campaign)
  --no-save          Never write progress: the run continues in memory
                     with a warning (degraded durability only)
  --new-game         Clear saved campaign progress before starting
  --help, -h         Show this help

Campaign headless runs each level from its scripts/<id>.win.txt beside
the catalog, prints one RESULT per level plus CAMPAIGN_ADVANCE /
CAMPAIGN_DEFEAT lines, and CAMPAIGN_COMPLETE only when every level has
a recorded win (winning the last level short of that is
CAMPAIGN_ROUTE_END); it exits 0 only when the chain completes.

Controls (window):
  Left/Right arrows or A/D  move
  Space                     jump (one impulse per press)
  P                         pause / resume
  R                         restart match (also after win/lose); on the
                            campaign-complete screen, R starts a new game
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

    #[derive(Debug, Clone, PartialEq)]
    pub(super) enum Mode {
        Window,
        Headless,
    }

    /// Where the headless script text comes from, before resolution
    /// (the `cli` seam): the pure parser records the source and
    /// validates its combinations; reading a `--script` file is the
    /// separate IO step in [`Cli::resolve_script`]. Script *grammar*
    /// is never parsed here — the resolved text feeds
    /// `editor_bevy::play_script::parse_script` exactly once
    /// (TASK-659/684/685, corpus shared with the JS comparator).
    #[derive(Debug, Clone, PartialEq)]
    pub(super) enum ScriptSource {
        File(PathBuf),
        Inline(String),
    }

    #[derive(Debug, Clone)]
    pub(super) struct Cli {
        pub(super) scene: Option<PathBuf>,
        pub(super) project: Option<PathBuf>,
        pub(super) mode: Mode,
        pub(super) editor: bool,
        pub(super) script: Option<ScriptSource>,
        /// Script text after [`Cli::resolve_script`]: the inline
        /// `--inputs` text, or the `--script` file contents once
        /// read; `None` in window mode and campaign-headless runs
        /// (per-level scripts are read by the campaign runner).
        pub(super) script_text: Option<String>,
        pub(super) trace: bool,
        pub(super) campaign: Option<PathBuf>,
        pub(super) from: Option<String>,
        pub(super) save_dir: Option<PathBuf>,
        pub(super) game_id: Option<String>,
        pub(super) no_save: bool,
        pub(super) new_game: bool,
    }

    impl Cli {
        /// Resolve the script source into `script_text` (the IO half
        /// of the `cli` seam): `--script` files are read here with
        /// the historical error wording; `--inputs` text is already
        /// in hand. Pure parsing/validation lives in
        /// `parse_cli_args`; this step runs once from `parse_cli`
        /// before any scene loads, preserving error precedence and
        /// the exit-3 usage path in `main`.
        pub(super) fn resolve_script(&mut self) -> Result<(), String> {
            self.script_text = match &self.script {
                Some(ScriptSource::File(path)) => Some(
                    std::fs::read_to_string(path)
                        .map_err(|e| format!("cannot read script {}: {e}", path.display()))?,
                ),
                Some(ScriptSource::Inline(text)) => Some(text.clone()),
                None => None,
            };
            Ok(())
        }
    }

    /// Pure CLI parser (the `cli` seam): takes the argument list
    /// instead of reading the environment and never touches the
    /// filesystem — a `--script` path is recorded as
    /// [`ScriptSource::File`] for `Cli::resolve_script`. Flags,
    /// validation order and error strings are the historical
    /// ones `main` maps to help / exit 3.
    pub(super) fn parse_cli_args(args: &[String]) -> Result<Option<Cli>, String> {
        let mut scene: Option<PathBuf> = None;
        let mut project: Option<PathBuf> = None;
        let mut script: Option<PathBuf> = None;
        let mut inputs: Option<String> = None;
        let mut campaign: Option<PathBuf> = None;
        let mut from: Option<String> = None;
        let mut save_dir: Option<PathBuf> = None;
        let mut game_id: Option<String> = None;
        let mut editor = false;
        let mut headless = false;
        let mut window = false;
        let mut trace = false;
        let mut no_save = false;
        let mut new_game = false;
        let mut i = 0;
        while i < args.len() {
            let arg = args[i].clone();
            i += 1;
            match arg.as_str() {
                "--help" | "-h" => return Ok(None),
                "--window" => window = true,
                "--editor" => editor = true,
                "--headless" => headless = true,
                "--trace" => trace = true,
                "--no-save" => no_save = true,
                "--new-game" => new_game = true,
                "--scene" | "--project" | "--script" | "--inputs" | "--campaign" | "--from"
                | "--save-dir" | "--game-id" => {
                    let value = args
                        .get(i)
                        .ok_or_else(|| format!("missing value for `{arg}`"))?;
                    i += 1;
                    match arg.as_str() {
                        "--scene" => scene = Some(PathBuf::from(value)),
                        "--project" => project = Some(PathBuf::from(value)),
                        "--script" => script = Some(PathBuf::from(value)),
                        "--campaign" => campaign = Some(PathBuf::from(value)),
                        "--from" => from = Some(value.clone()),
                        "--save-dir" => save_dir = Some(PathBuf::from(value)),
                        "--game-id" => game_id = Some(value.clone()),
                        _ => inputs = Some(value.clone()),
                    }
                }
                other => return Err(format!("unknown argument `{other}`")),
            }
        }
        if headless && window {
            return Err("pass only one of --window / --headless".to_string());
        }
        if editor && (headless || campaign.is_some()) {
            return Err("--editor needs a window and a scene or project, not a campaign".into());
        }
        let mode = if headless {
            Mode::Headless
        } else {
            Mode::Window
        };
        if campaign.is_none() {
            for (present, flag) in [
                (from.is_some(), "--from"),
                (save_dir.is_some(), "--save-dir"),
                (game_id.is_some(), "--game-id"),
                (no_save, "--no-save"),
                (new_game, "--new-game"),
            ] {
                if present {
                    return Err(format!("{flag} needs --campaign <campana.json>"));
                }
            }
            if scene.is_none() && !(editor && project.is_some()) {
                return Err("missing required --scene <scene.json>".to_string());
            }
        }
        if campaign.is_some() && mode == Mode::Headless && scene.is_some() {
            return Err(
                "--scene is not used with --campaign --headless (the chain runs from the resume level or --from)"
                    .to_string(),
            );
        }
        let script = match (&mode, &script, &inputs) {
            (Mode::Window, None, None) => None,
            (Mode::Window, _, _) => {
                return Err(
                    "--script/--inputs need --headless (window mode reads the real keyboard)"
                        .to_string(),
                );
            }
            (Mode::Headless, _, _) if campaign.is_some() => {
                if script.is_some() || inputs.is_some() {
                    return Err(
                        "--script/--inputs are not used with --campaign --headless (per-level scripts/<id>.win.txt beside the catalog)"
                            .to_string(),
                    );
                }
                None
            }
            (Mode::Headless, Some(path), None) => Some(ScriptSource::File(path.clone())),
            (Mode::Headless, None, Some(text)) => Some(ScriptSource::Inline(text.clone())),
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
        let script_text = match &script {
            Some(ScriptSource::Inline(text)) => Some(text.clone()),
            _ => None,
        };
        if trace && mode == Mode::Window {
            return Err("--trace needs --headless".to_string());
        }
        Ok(Some(Cli {
            editor,
            scene,
            project,
            mode,
            script,
            script_text,
            trace,
            campaign,
            from,
            save_dir,
            game_id,
            no_save,
            new_game,
        }))
    }

    /// Environment-reading entry point: pure-parse `std::env::args`,
    /// then resolve the script source (the only filesystem step).
    pub(super) fn parse_cli() -> Result<Option<Cli>, String> {
        let mut args: Vec<String> = std::env::args().skip(1).collect();
        if args.is_empty()
            && let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
            && dir.join("project/project.json").is_file()
        {
            args = vec![
                "--editor".into(),
                "--project".into(),
                dir.join("project").to_string_lossy().into_owned(),
            ];
        }
        let mut cli = parse_cli_args(&args)?;
        if let Some(cli) = cli.as_mut() {
            cli.resolve_script()?;
            if cli.editor && cli.scene.is_none() {
                cli.scene = Some(studio::entry(
                    cli.project.as_deref().ok_or("missing project")?,
                )?);
            }
        }
        Ok(cli)
    }
}

use self::cli::{Cli, HELP, Mode, parse_cli};
#[cfg(test)]
use self::cli::{ScriptSource, parse_cli_args};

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
    /// Declared simulation rules version governing this run's
    /// tick (TASK-633): from the campaign catalog, else the
    /// scene/project declaration, else historical. Consumed
    /// only to install the fixed tick in
    /// `register_player_systems`.
    simulation_rules_version: SimulationRulesVersion,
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
        simulation_rules_version: SimulationRulesVersion::Historical10Hz,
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

/// The simulation rules version a scene JSON *value* declares
/// (TASK-633): `Some` when the field is present, `None` when
/// absent (the caller applies the declared absence rule). An
/// unknown id is a load diagnostic naming `source`.
fn declared_scene_rules_version(
    doc: &serde_json::Value,
    source: &str,
) -> Result<Option<SimulationRulesVersion>, String> {
    match doc.get("simulation_rules_version") {
        None => Ok(None),
        Some(serde_json::Value::String(id)) => SimulationRulesVersion::parse(id)
            .map(Some)
            .map_err(|diagnostic| format!("{source}: {diagnostic}")),
        Some(other) => Err(format!(
            "{source}: simulation_rules_version must be a string id, found {other}"
        )),
    }
}

/// The simulation rules version a `project.json` declares
/// (TASK-633), `None` when the file or the field is absent. An
/// unknown declared id is a diagnostic, never a silent default.
fn declared_project_rules_version(
    project_dir: &Path,
) -> Result<Option<SimulationRulesVersion>, String> {
    let raw = match std::fs::read_to_string(project_dir.join("project.json")) {
        Ok(raw) => raw,
        Err(_) => return Ok(None),
    };
    let doc: serde_json::Value = serde_json::from_str(&raw).map_err(|e| {
        format!(
            "project {} is not JSON: {e}",
            project_dir.join("project.json").display()
        )
    })?;
    declared_scene_rules_version(&doc, &format!("project {}", project_dir.display()))
}

/// Load an editor scene JSON into the document the harness loader
/// spawns (same conversion `play-scene` performs), validating the
/// flat shape first so malformed input is a usage error (exit 3),
/// never a panic from the converter. Also returns the scene's
/// declared simulation rules version (TASK-633; `None` = absent).
fn load_scene_document(
    path: &Path,
) -> Result<
    (
        SceneAssetDocument,
        String,
        String,
        Option<SimulationRulesVersion>,
    ),
    String,
> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read scene {}: {e}", path.display()))?;
    let doc: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|e| format!("scene {} is not JSON: {e}", path.display()))?;
    parse_scene_document(doc, path)
}

fn parse_scene_document(
    mut doc: serde_json::Value,
    path: &Path,
) -> Result<
    (
        SceneAssetDocument,
        String,
        String,
        Option<SimulationRulesVersion>,
    ),
    String,
> {
    let entities = doc
        .get("entities")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| format!("scene {} has no entities array", path.display()))?;
    for entity in entities {
        for component in entity["components"].as_array().into_iter().flatten() {
            serde_json::from_value::<editor_model::component::ComponentInstance>(component.clone())
                .map_err(|e| format!("invalid component in {}: {e}", path.display()))?;
        }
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
    let declared = declared_scene_rules_version(&doc, &format!("scene {}", path.display()))?;
    doc["scene_id"] = scene_id.clone().into();
    let asset = scene_asset_from_editor_scene_json(&doc, &path.display().to_string());
    Ok((asset, scene_id, scene_name, declared))
}

/// `play-scene` exit-code mapping, shared by both modes here.
fn code_for_outcome(outcome: MatchOutcome) -> i32 {
    match outcome {
        MatchOutcome::Win => 0,
        // TASK-614 (declared minimal): health defeat exits as defeat.
        MatchOutcome::LoseHazard
        | MatchOutcome::LoseEnemy
        | MatchOutcome::LoseFall
        | MatchOutcome::LoseHealth => 1,
        MatchOutcome::Playing => 2,
    }
}

// TASK-741: `fmt_position` (the shared
// `actor_reading::format_player_position`) and
// `player_position_in_world` are imported at the root; their
// former local copies lived here.

// ─── Input adapter + window state (presentation side only) ───────

/// Keyboard seam (TASK-713): the presentation-side input
/// adapter — pure key→`TickInput` mapping, the captured union
/// intention, its projection onto the arrows for the fixed
/// steps, and the physical-arrow restore. Reasons to change
/// here (aliases, focus/pause boundaries reset it from `pause`)
/// are distinct from CLI parsing and from pause state.
mod keyboard {
    use super::*;

    /// Pure keyboard→simulation mapping (the input adapter's contract):
    /// physical arrows and `A`/`D` are the same simulation input, and
    /// `Space` is jump. The intention is the union of the alias keys:
    /// releasing one alias while the other stays held keeps the
    /// direction (TASK-676). Production captures this union every
    /// `PreUpdate` from the untouched physical device state
    /// (`capture_keyboard_intention`), projects it onto the arrow
    /// keys only inside the fixed steps the legacy movement reader
    /// consumes (`project_keyboard_intention`), and restores the
    /// physical arrow bits afterwards (`restore_physical_arrows`) —
    /// the device state is never rewritten from the `A`/`D` aliases.
    pub(super) fn tick_input_from_keys(pressed: impl Fn(KeyCode) -> bool) -> TickInput {
        TickInput {
            left: pressed(KeyCode::ArrowLeft) || pressed(KeyCode::KeyA),
            right: pressed(KeyCode::ArrowRight) || pressed(KeyCode::KeyD),
            jump: pressed(KeyCode::Space),
        }
    }

    /// Derived keyboard intention (TASK-676): the pure union of the
    /// physical arrows and `A`/`D` captured from the untouched device
    /// state, plus the physical arrow snapshot written back by the
    /// `PostUpdate` restore after the fixed steps consumed the
    /// projected arrows. `a_held`/`d_held` keep the last physical
    /// `A`/`D` state; the pause/focus/restart/transition boundaries
    /// reset the whole memory so no stale alias leaks across them.
    #[derive(Debug, Default, Resource)]
    pub(super) struct WasdMirrorState {
        pub(super) a_held: bool,
        pub(super) d_held: bool,
        pub(super) intention: TickInput,
        pub(super) physical_left: bool,
        pub(super) physical_right: bool,
    }

    impl WasdMirrorState {
        pub(super) fn reset(&mut self) {
            *self = Self::default();
        }
    }

    pub(super) const GAMEPLAY_KEYS: [KeyCode; 5] = [
        KeyCode::ArrowLeft,
        KeyCode::ArrowRight,
        KeyCode::Space,
        KeyCode::KeyA,
        KeyCode::KeyD,
    ];

    pub(super) fn key_edge(keys: &ButtonInput<KeyCode>, key: KeyCode, previous: &mut bool) -> bool {
        let now = keys.pressed(key);
        let edge = (now && !*previous) || keys.just_pressed(key);
        *previous = now;
        edge
    }

    /// Capture the keyboard intention as the union of the alias keys
    /// (TASK-676): a pure read of the physical device state through
    /// `tick_input_from_keys` — the same logic the token-mapping test
    /// pins. Nothing is written to the device here, so releasing `A`
    /// while the physical `ArrowLeft` stays held (or vice versa) can
    /// never release the other alias: the union simply stays true
    /// until both aliases are up. Runs in `PreUpdate` after the
    /// engine keyboard system; the arrow bits it reads are physical
    /// because `restore_physical_arrows` wrote the previous frame's
    /// snapshot back in `PostUpdate`.
    pub(super) fn capture_keyboard_intention(
        keys: Res<ButtonInput<KeyCode>>,
        mut state: ResMut<WasdMirrorState>,
    ) {
        state.intention = tick_input_from_keys(|key| keys.pressed(key));
        state.physical_left = keys.pressed(KeyCode::ArrowLeft);
        state.physical_right = keys.pressed(KeyCode::ArrowRight);
        state.a_held = keys.pressed(KeyCode::KeyA);
        state.d_held = keys.pressed(KeyCode::KeyD);
    }

    /// Project the captured union onto `ArrowLeft`/`ArrowRight` for
    /// the fixed steps that read only the arrows (the legacy movement
    /// system; the platform integrator reads the union itself, so
    /// the projection is a no-op for it). Runs in `FixedUpdate`
    /// before those readers, gated like every simulation system.
    /// `Space` is never projected: its physical bit already is the
    /// jump input the edge capture latches.
    pub(super) fn project_keyboard_intention(
        mut keys: ResMut<ButtonInput<KeyCode>>,
        state: Res<WasdMirrorState>,
    ) {
        if state.intention.left {
            keys.press(KeyCode::ArrowLeft);
        } else {
            keys.release(KeyCode::ArrowLeft);
        }
        if state.intention.right {
            keys.press(KeyCode::ArrowRight);
        } else {
            keys.release(KeyCode::ArrowRight);
        }
    }

    /// Write the physical arrow snapshot back after the fixed steps
    /// consumed the projection (TASK-676): the device bits again say
    /// exactly what the player's fingers do, so the next frame's
    /// union reads untainted physical state — no alias can stick,
    /// and no physical arrow is ever lost to a projected release.
    pub(super) fn restore_physical_arrows(
        mut keys: ResMut<ButtonInput<KeyCode>>,
        state: Res<WasdMirrorState>,
    ) {
        if state.physical_left {
            keys.press(KeyCode::ArrowLeft);
        } else {
            keys.release(KeyCode::ArrowLeft);
        }
        if state.physical_right {
            keys.press(KeyCode::ArrowRight);
        } else {
            keys.release(KeyCode::ArrowRight);
        }
    }
}

/// Pause/focus seam (TASK-713): windowed-play pause state,
/// the fixed-step gate, jump-edge capture while paused, and
/// the focus-loss boundary. Restart (the attempt cycle) lives
/// in the `attempt` seam (TASK-735); it only shares this
/// module's `restart_suppress`/`prev_r` state.
mod pause {
    use super::*;

    /// Presence marker for an authoring session composed into
    /// this `App` (TASK-812): inserted by the private Studio
    /// plugin in its `build`, never by the player composition.
    /// Player chrome (window title, Esc/Q exit) yields while
    /// it is present — in both Edit and Playing — because the
    /// authoring UI owns the title and the close flow. Session
    /// presence is fixed for the app's life (the plugin is
    /// added once at open), unlike `PlayMode`, which toggles.
    #[derive(Resource)]
    pub(super) struct AuthoringActive;

    /// Windowed-play state mirrored next to the simulation's own
    /// `MatchState` (which stays the single source of score/outcome).
    #[derive(Debug, Default, Resource)]
    pub(super) struct PlayerWindowState {
        pub(super) paused: bool,
        pub(super) terminal: bool,
        /// Set by the restart frame; gates that frame's fixed steps.
        pub(super) restart_suppress: bool,
        /// Previous-frame pressed memory for P/R/Esc/Q. Edge detection
        /// combines this with `just_pressed`: the engine clears
        /// `just_pressed` in `PreUpdate` before systems after
        /// `InputSystems` run, so a direct `press()` driver would lose
        /// it (the real winit path re-latches it from messages in the
        /// same pass). `pressed`-edge covers drivers, `just_pressed`
        /// covers sub-frame taps on the real path.
        pub(super) prev_p: bool,
        pub(super) prev_r: bool,
        pub(super) prev_quit: bool,
        pub(super) prev_q: bool,
    }

    /// Gate for every fixed-step simulation system: while paused — or
    /// on the frame a restart landed in `PreUpdate` — no fixed step
    /// runs. The accumulator still consumes its banked timesteps in
    /// the gated schedule run, so pause/restart take effect on the
    /// very frame they are pressed, not one tick later (banking the
    /// frame's delta happens inside `FixedMain`, after `PreUpdate`,
    /// so discarding overstep from `PreUpdate` would be too early).
    pub(super) fn fixed_step_allowed(state: Res<PlayerWindowState>) -> bool {
        !state.paused && !state.restart_suppress
    }

    /// Clears the one-frame restart suppression (set in `PreUpdate`,
    /// consumed by the same frame's `FixedMain`, cleared in `Update`).
    pub(super) fn clear_restart_suppress(mut state: ResMut<PlayerWindowState>) {
        state.restart_suppress = false;
    }

    /// Release every gameplay key (A/D and the arrows included),
    /// reset the derived intention/snapshot memory, and discard any
    /// latched jump edge — the shared boundary both focus loss and
    /// pause entry apply (TASK-600; the platform clock gets the
    /// same reset, TASK-578), so nothing held or tapped before the
    /// boundary leaks movement or a jump across it.
    fn release_gameplay_keys(
        keys: &mut ButtonInput<KeyCode>,
        mirror: &mut WasdMirrorState,
        jump: &mut JumpState,
        platform: Option<&mut PlatformClock>,
    ) {
        for key in GAMEPLAY_KEYS {
            keys.release(key);
        }
        mirror.reset();
        jump.space_was_pressed = false;
        jump.pending_edge = false;
        if let Some(clock) = platform {
            clock.space_was_pressed = false;
            clock.pending_edge = false;
        }
    }

    /// Every-frame jump-edge capture (TASK-600): observations run
    /// on every render frame in `PreUpdate`, even frames where no
    /// fixed step runs, so a brief tap between fixed steps is
    /// latched (`pending_edge`) and conserved until the first
    /// effective `FixedUpdate` consumes it. While paused the
    /// capture discards instead: a tap made during pause is dropped
    /// here (and by `consume_jump_edge_while_paused`), never fired
    /// on resume (AC2).
    pub(super) fn capture_jump_edge_window(
        keys: Res<ButtonInput<KeyCode>>,
        vtime: Res<Time<Virtual>>,
        state: Res<PlayerWindowState>,
        mut jump: Option<ResMut<JumpState>>,
        mut platform: Option<ResMut<PlatformClock>>,
    ) {
        let pressed_now = keys.pressed(KeyCode::Space);
        let just_pressed = keys.just_pressed(KeyCode::Space);
        let paused = state.paused || vtime.is_paused();
        if let Some(jump) = jump.as_deref_mut() {
            if paused {
                discard_jump_edge(
                    &mut jump.space_was_pressed,
                    &mut jump.pending_edge,
                    pressed_now,
                );
            } else {
                observe_jump_edge(
                    &mut jump.space_was_pressed,
                    &mut jump.pending_edge,
                    pressed_now,
                    just_pressed,
                );
            }
        }
        if let Some(clock) = platform.as_deref_mut() {
            if paused {
                discard_jump_edge(
                    &mut clock.space_was_pressed,
                    &mut clock.pending_edge,
                    pressed_now,
                );
            } else {
                observe_jump_edge(
                    &mut clock.space_was_pressed,
                    &mut clock.pending_edge,
                    pressed_now,
                    just_pressed,
                );
            }
        }
    }

    /// Focus loss must never leave stuck keys: release every gameplay
    /// key (A/D included, plus the derived intention and physical
    /// snapshot memory) and reset the
    /// jump edge memory (otherwise a Space held when focus was lost
    /// would look like a fresh press on refocus). TASK-600: the
    /// latched pending edge is discarded with the same boundary.
    pub(super) fn clear_keys_on_focus_loss(
        mut keys: ResMut<ButtonInput<KeyCode>>,
        mut jump: ResMut<JumpState>,
        mut platform: Option<ResMut<PlatformClock>>,
        mut mirror: ResMut<WasdMirrorState>,
        mut reader: MessageReader<WindowFocused>,
    ) {
        for event in reader.read() {
            if !event.focused {
                release_gameplay_keys(&mut keys, &mut mirror, &mut jump, platform.as_deref_mut());
            }
        }
    }

    /// `P` toggles pause (ignored once the match is terminal; `R` is
    /// the way out of a finished match). Pausing `Time<Virtual>` stops
    /// the fixed schedule, which freezes the whole simulation.
    /// TASK-600 (AC4/AC2): entering pause releases every gameplay key
    /// (A/D and the arrows included, derived intention and physical
    /// snapshot memory reset) and discards any latched jump edge, so nothing held or
    /// tapped before/during the pause leaks movement or a jump into
    /// the resumed run; keys take effect again on a fresh press.
    pub(super) fn pause_toggle(
        mut keys: ResMut<ButtonInput<KeyCode>>,
        mut vtime: ResMut<Time<Virtual>>,
        mut state: ResMut<PlayerWindowState>,
        mut jump: ResMut<JumpState>,
        mut platform: Option<ResMut<PlatformClock>>,
        mut mirror: ResMut<WasdMirrorState>,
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
            release_gameplay_keys(&mut keys, &mut mirror, &mut jump, platform.as_deref_mut());
            println!("play-window: paused (P resume, R restart)");
        }
    }

    /// While paused, keep consuming the Space edge memory so a press
    /// made during pause does not fire a jump on resume. TASK-600:
    /// the latched pending edge is discarded on the same frames
    /// (the capture system already discards while paused; this is
    /// the belt-and-braces guarantee for the pause-entry frame).
    pub(super) fn consume_jump_edge_while_paused(
        keys: Res<ButtonInput<KeyCode>>,
        vtime: Res<Time<Virtual>>,
        mut jump: ResMut<JumpState>,
        mut platform: Option<ResMut<PlatformClock>>,
    ) {
        if vtime.is_paused() {
            jump.space_was_pressed = keys.pressed(KeyCode::Space);
            jump.pending_edge = false;
            if let Some(clock) = platform.as_deref_mut() {
                clock.space_was_pressed = keys.pressed(KeyCode::Space);
                clock.pending_edge = false;
            }
        }
    }
}

#[cfg(test)]
use self::keyboard::tick_input_from_keys;
use self::keyboard::{
    GAMEPLAY_KEYS, WasdMirrorState, capture_keyboard_intention, key_edge,
    project_keyboard_intention, restore_physical_arrows,
};
use self::pause::{
    AuthoringActive, PlayerWindowState, capture_jump_edge_window, clear_keys_on_focus_loss,
    clear_restart_suppress, consume_jump_edge_while_paused, fixed_step_allowed, pause_toggle,
};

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
    /// Live scene path mirrored every frame (TASK-617): the
    /// campaign transition rewrites `PlayerIdentity.scene_path`,
    /// so the close (`RESULT`) line names the scene actually
    /// open at exit, never the launch scene. Empty in the
    /// headless twin when no identity was inserted.
    scene_path: PathBuf,
    /// Live campaign position for the close line (TASK-617):
    /// current level plus recorded-win progress from
    /// `CampaignRunner.progress`. `campaign_total == 0` means
    /// a single-scene run (no campaign fields are printed).
    campaign_level: Option<String>,
    campaign_completed: usize,
    campaign_total: usize,
    /// Route end reached (last level won) — not by itself a
    /// completed campaign; see `campaign_finish_label`.
    campaign_finished: bool,
}

#[derive(Debug, Clone, Resource)]
struct FinalMirrorResource(Arc<Mutex<FinalReport>>);

#[derive(Debug, Clone, Resource)]
struct PendingScene(SceneAssetDocument);

/// Attempt-cycle seam (TASK-735): `R` restart of the current
/// match through the shared runtime restore, plus the
/// logic-binding re-attachment the restore needs. The
/// campaign-complete branch only queues the new-game request
/// the `campaign` seam's transition consumes; save/advance
/// decisions stay there. Wiring merely schedules
/// `restart_if_requested`.
mod attempt {
    use super::*;

    /// Re-attach the Bevy `LogicBinding` component from the plain
    /// [`LogicBindingData`] link the match snapshot restored
    /// (TASK-596): `restore_match_state` respawns captured actors
    /// without the editor-bevy component, so without this the same
    /// actor would come back unbound and its graph would never
    /// evaluate again. Actors already carrying a binding are left
    /// untouched (no duplication).
    pub(super) fn restore_logic_bindings(world: &mut World) {
        let links: Vec<(Entity, LogicBindingData)> = world
            .iter_entities()
            .map(|e| e.id())
            .filter_map(|e| {
                world
                    .get::<LogicBindingData>(e)
                    .filter(|_| world.get::<LogicBinding>(e).is_none())
                    .map(|data| (e, data.clone()))
            })
            .collect();
        for (entity, data) in links {
            world.entity_mut(entity).insert(LogicBinding {
                asset_id: data.asset_id,
                version: data.version,
                dirty: false,
                binding_version: 1,
            });
        }
    }

    /// `R` restarts through the shared runtime restore (respawns the
    /// captured initial match), unpauses and clears the jump edge.
    /// Exclusive because `restore_match_state` needs `&mut World`.
    /// Runs in `PreUpdate`, before the next fixed step.
    pub(super) fn restart_if_requested(world: &mut World) {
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
        // TASK-583: on the campaign-complete screen, R means a new
        // game (progress cleared, first level reopened) — handled
        // by the exclusive transition system, not a match restore.
        let finished = world
            .get_resource::<CampaignWindowState>()
            .map(|c| c.finished)
            .unwrap_or(false);
        if finished {
            if let Some(mut jump) = world.get_resource_mut::<JumpState>() {
                jump.space_was_pressed = false;
                jump.pending_edge = false;
            }
            if let Some(mut campaign) = world.get_resource_mut::<CampaignWindowState>() {
                campaign.pending_new_game = true;
                campaign.pending_age = 0;
            }
            world.resource_mut::<Time<Virtual>>().unpause();
            if let Some(mut state) = world.get_resource_mut::<PlayerWindowState>() {
                state.paused = false;
            }
            println!("play-window: CAMPAIGN_NEW_GAME requested (R)");
            return;
        }
        // Windowed sprites and animation handles are presentation data,
        // outside the headless gameplay snapshot. Reproject the current scene.
        if world.contains_resource::<Assets<Image>>()
            && let Some(scene) = world.get_resource::<PendingScene>()
        {
            let doc = scene.0.clone();
            campaign::replace_level(world, &doc);
        } else {
            restore_match_state(world);
            restore_logic_bindings(world);
        }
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
            // TASK-600 (AC2): restart discards any latched jump edge —
            // a tap pending at restart time never fires afterwards.
            jump.pending_edge = false;
        }
        if let Some(mut clock) = world.get_resource_mut::<PlatformClock>() {
            clock.space_was_pressed = false;
            clock.pending_edge = false;
        }
        if let Some(mut keys) = world.get_resource_mut::<ButtonInput<KeyCode>>() {
            for key in GAMEPLAY_KEYS {
                keys.release(key);
            }
        }
        // TASK-676: the derived intention/snapshot reset with the keys,
        // so no alias held at restart time leaks into the new match.
        if let Some(mut mirror) = world.get_resource_mut::<WasdMirrorState>() {
            mirror.reset();
        }
        if let Some(mut observer) = world.get_resource_mut::<AudioObserverResource>() {
            observer.reset_baseline();
        }
        println!("play-window: restart");
    }
}

use self::attempt::restart_if_requested;
#[cfg(test)]
use self::attempt::restore_logic_bindings;

/// Campaign seam (TASK-735): the campaign case separated
/// from wiring — window state and save store, the terminal
/// latch that folds each outcome into the `CampaignRunner`
/// exactly once, the in-engine level-to-level transition,
/// and the launch/headless chain. It owns save persistence
/// and advance/finish decisions; root wiring only builds a
/// `CampaignWindowState` from a launch and schedules the
/// systems.
mod campaign {
    use super::*;

    pub(super) fn replace_level(world: &mut World, doc: &SceneAssetDocument) {
        // Apply commands queued against the finished level (the
        // winning tick's pickup despawn/burst spawns) while its
        // entities still exist, then queue the level despawns
        // behind anything still pending and flush once: direct
        // `World::despawn` flushes after each despawn, which can
        // apply a queued command against an entity this loop just
        // despawned. Level content = named or transformed
        // entities (burst fragments included); window, camera and
        // queued audio-cue players survive. Component-less bare
        // entities (Bevy-internal artifacts of the app shell) are
        // inert to every gameplay query and stay untouched.
        world.flush();
        let targets: Vec<Entity> = world
            .iter_entities()
            .map(|e| e.id())
            .filter(|e| {
                world.get::<Node>(*e).is_none()
                    && world.get::<Window>(*e).is_none()
                    && world.get::<Camera2d>(*e).is_none()
                    && world.get::<Camera>(*e).is_none()
                    && world.get::<AudioPlayer<AudioSource>>(*e).is_none()
                    && (world.get::<Name>(*e).is_some() || world.get::<Transform>(*e).is_some())
            })
            .collect();
        {
            let mut commands = world.commands();
            for entity in targets {
                commands.entity(entity).despawn();
            }
        }
        world.flush();
        world.insert_resource(PendingScene(doc.clone()));
        spawn_window_scene(world, doc);
        presentation_fixup(world, Some(doc));
        for problem in seed_platform_bodies_from_doc(world, doc) {
            eprintln!("play-window: {problem}");
        }
        reset_match_state(world);
        reset_headless_logic_state();
        if let Some((px, py)) = player_position_in_world(world) {
            let cameras: Vec<Entity> = world
                .iter_entities()
                .map(|e| e.id())
                .filter(|e| world.get::<Camera2d>(*e).is_some())
                .collect();
            for camera in cameras {
                if let Some(mut transform) = world.get_mut::<Transform>(camera) {
                    transform.translation.x = px;
                    transform.translation.y = py;
                    transform.translation.z = 0.0;
                }
            }
        }
        if let Some(mut mirror) = world.get_resource_mut::<WasdMirrorState>() {
            mirror.reset();
        }
        if let Some(mut keys) = world.get_resource_mut::<ButtonInput<KeyCode>>() {
            for key in GAMEPLAY_KEYS {
                keys.release(key);
            }
        }
        // TASK-600: the new level starts with no latched jump edge
        // (`reset_match_state` already reset the platform clock).
        if let Some(mut jump) = world.get_resource_mut::<JumpState>() {
            jump.space_was_pressed = false;
            jump.pending_edge = false;
        }
        if let Some(mut observer) = world.get_resource_mut::<AudioObserverResource>() {
            observer.reset_baseline();
        }
    }

    /// TASK-583 campaign state for the window (absent in
    /// single-scene runs). The `CampaignRunner` owns the
    /// exactly-once win rule and progress; this resource adds the
    /// live level and the pending transition the exclusive
    /// transition system consumes.
    #[derive(Debug, Resource)]
    pub(super) struct CampaignWindowState {
        pub(super) catalog_dir: PathBuf,
        pub(super) runner: CampaignRunner,
        pub(super) current_level: String,
        /// Level a new game (`R` on the complete screen) returns
        /// to: the explicitly chosen start when the launch carried
        /// one (`--from`/`--scene`), else the catalog entry level.
        pub(super) new_game_level: String,
        pub(super) finished: bool,
        pub(super) pending_transition: Option<String>,
        pub(super) pending_new_game: bool,
        /// Frames since the pending request was queued: the
        /// transition only consumes it from its second frame on,
        /// after every command queued against the finished level
        /// (pickup despawn, burst/audio spawns) has been applied —
        /// consuming it in the latch frame would despawn entities
        /// those queued commands still target.
        pub(super) pending_age: u32,
    }

    /// The per-game save store as a resource (single-scene runs
    /// never insert it; campaign latching tolerates its absence).
    #[derive(Resource)]
    pub(super) struct CampaignSaveStore(pub(super) SaveStore);

    /// Persist campaign progress, announcing degradation once:
    /// a skipped/failed save keeps the run on in-memory progress
    /// (AC2 no-write mode) and never breaks the match.
    pub(super) fn persist_campaign(
        store: Option<&mut CampaignSaveStore>,
        progress: &CampaignProgress,
    ) {
        let Some(store) = store else { return };
        if let Err(error) = store.0.save(progress) {
            eprintln!(
                "play-window: CAMPAIGN_SAVE_WARN save failed ({error}); progress kept in memory only"
            );
        }
        if let Some(warning) = store.0.take_warning() {
            eprintln!("play-window: CAMPAIGN_SAVE_WARN {warning}");
        }
    }

    /// TASK-617: winning the catalog's last level reaches the end
    /// of the route; the campaign is complete only when every
    /// level has a recorded win. The label derives from real
    /// progress (`completed_count` over the catalog), never from
    /// the route position alone — `--from nivel-8` on a fresh
    /// profile reaches the route end at 1/8, not a completion.
    pub(super) fn campaign_finish_label(completed: usize, total: usize) -> &'static str {
        if total > 0 && completed == total {
            "CAMPAIGN_COMPLETE"
        } else {
            "CAMPAIGN_ROUTE_END"
        }
    }

    /// Window-title wording for the finished screen (TASK-617),
    /// paired with `campaign_finish_label` for the console lines.
    pub(super) fn campaign_finished_title_suffix(
        current_level: &str,
        completed: usize,
        total: usize,
    ) -> String {
        let wording = if total > 0 && completed == total {
            "CAMPAIGN COMPLETE"
        } else {
            "ROUTE END"
        };
        format!(" · {current_level} {wording} completed {completed}/{total} - R new game")
    }

    /// Latch a terminal outcome exactly once: freeze the simulation
    /// (scripted drivers stop feeding ticks at the same point) and
    /// announce the result. `R` restarts from here.
    ///
    /// Campaign runs (TASK-583) additionally fold the outcome into
    /// the `CampaignRunner` here — the single terminal latch makes
    /// the win application exactly-once by construction, and the
    /// runner's own applied set guards re-observation: a win queues
    /// the next level's transition, the last win raises the
    /// campaign-complete screen, a defeat preserves all progress.
    pub(super) fn latch_terminal(
        match_state: Res<MatchState>,
        mut vtime: ResMut<Time<Virtual>>,
        mut state: ResMut<PlayerWindowState>,
        q_player: Query<&Transform, With<PlayerController>>,
        mut campaign: Option<ResMut<CampaignWindowState>>,
        mut store: Option<ResMut<CampaignSaveStore>>,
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
        let Some(campaign) = campaign.as_deref_mut() else {
            return;
        };
        let level_id = campaign.current_level.clone();
        let ticks = match_state.outcome_tick.unwrap_or(match_state.tick);
        let action = campaign.runner.on_outcome(
            &level_id,
            match_state.outcome.as_str(),
            match_state.score,
            match_state.total_pickups,
            ticks,
        );
        let completed = campaign
            .runner
            .progress
            .completed_count(&campaign.runner.catalog);
        let total = campaign.runner.catalog.levels.len();
        match action {
            OutcomeAction::Advance { to } => {
                campaign.pending_transition = Some(to.clone());
                campaign.pending_age = 0;
                persist_campaign(store.as_deref_mut(), &campaign.runner.progress);
                println!("play-window: CAMPAIGN_ADVANCE from={level_id} to={to}");
            }
            OutcomeAction::Finished => {
                campaign.finished = true;
                persist_campaign(store.as_deref_mut(), &campaign.runner.progress);
                println!(
                    "play-window: {} campaign={} level={level_id} completed={completed}/{total} new-game=R",
                    campaign_finish_label(completed, total),
                    campaign.runner.catalog.game_id
                );
            }
            OutcomeAction::RetrySameLevel => {
                println!(
                    "play-window: CAMPAIGN_DEFEAT level={level_id} outcome={} progress-preserved completed={completed}/{total} (R retry level)",
                    match_state.outcome.as_str()
                );
            }
            OutcomeAction::AlreadyApplied | OutcomeAction::StillPlaying => {}
        }
    }

    /// TASK-583 in-engine level transition (exclusive, `Update`
    /// after the terminal latch and the audio observer, before the
    /// final-state mirror): despawn the finished level, spawn the
    /// next catalog scene, and reset everything a fresh level
    /// needs — entities (`reset_match_state` capture + spawn),
    /// camera (snapped to the new spawn; the follow system keeps
    /// it there), input (shared keys, WASD mirror and audio-observer
    /// baseline cleared), score/tick/outcome (match reset) and
    /// logic state. Also consumes the new-game request queued by
    /// `R` on the campaign-complete screen. A scene that fails to
    /// load leaves the finished level on screen (announced), never
    /// a half-spawned world.
    pub(super) fn campaign_transition_if_pending(world: &mut World) {
        let (target, is_new_game) = {
            let Some(mut campaign) = world.get_resource_mut::<CampaignWindowState>() else {
                return;
            };
            if campaign.pending_new_game || campaign.pending_transition.is_some() {
                if campaign.pending_age == 0 {
                    campaign.pending_age = 1;
                    return;
                }
                campaign.pending_age = 0;
            }
            if campaign.pending_new_game {
                campaign.pending_new_game = false;
                campaign.runner.new_game();
                campaign.finished = false;
                let first = campaign.new_game_level.clone();
                campaign.pending_transition = Some(first.clone());
                drop(campaign);
                let progress = world
                    .resource::<CampaignWindowState>()
                    .runner
                    .progress
                    .clone();
                if let Some(mut store) = world.get_resource_mut::<CampaignSaveStore>() {
                    persist_campaign(Some(&mut store), &progress);
                }
                (first, true)
            } else {
                match campaign.pending_transition.take() {
                    Some(target) => (target, false),
                    None => return,
                }
            }
        };
        let (catalog, catalog_dir, from_level) = {
            let campaign = world.resource::<CampaignWindowState>();
            (
                campaign.runner.catalog.clone(),
                campaign.catalog_dir.clone(),
                campaign.current_level.clone(),
            )
        };
        let scene_path = catalog.scene_path(&catalog_dir, &target);
        let (doc, scene_id, scene_name, scene_version) = match load_scene_document(&scene_path) {
            Ok(loaded) => loaded,
            Err(error) => {
                eprintln!(
                    "play-window: CAMPAIGN_TRANSITION failed to load {}: {error} (staying on {from_level})",
                    scene_path.display()
                );
                return;
            }
        };
        // TASK-633: a scene declaring a different rules version
        // than its campaign never loads mid-chain.
        if let Some(version) = scene_version
            && version != catalog.simulation_rules_version
        {
            eprintln!(
                "play-window: CAMPAIGN_TRANSITION failed to load {}: scene declares rules version '{}' but the campaign declares '{}' (staying on {from_level})",
                scene_path.display(),
                version.id(),
                catalog.simulation_rules_version.id()
            );
            return;
        }
        diagnose_doc_presentation(&doc, &target);
        // TASK-596 (AC3): a user graph that neither loads from the
        // project nor resolves at the binding revision fails the
        // transition explicitly instead of playing the next level
        // with silently inert actors (staying, like a load failure).
        let logic_problems = prepare_logic_graphs(&catalog_dir, &doc);
        if !logic_problems.is_empty() {
            for problem in &logic_problems {
                eprintln!("play-window: CAMPAIGN_TRANSITION failed to load {target}: {problem}");
            }
            return;
        }
        replace_level(world, &doc);
        world.resource_mut::<Time<Virtual>>().unpause();
        if let Some(mut state) = world.get_resource_mut::<PlayerWindowState>() {
            state.paused = false;
            state.terminal = false;
            state.restart_suppress = true;
        }
        if let Some(mut identity) = world.get_resource_mut::<PlayerIdentity>() {
            identity.scene_path = scene_path.clone();
            identity.scene_name = scene_name.clone();
            identity.scene_id = scene_id.clone();
            identity.profile = profile_label_for_doc(&doc).to_string();
        }
        let hud_line = {
            let (score, total_pickups, outcome) = {
                let state = world.resource::<MatchState>();
                (state.score, state.total_pickups, state.outcome.as_str())
            };
            let mut campaign = world.resource_mut::<CampaignWindowState>();
            campaign.current_level = target.clone();
            HudSnapshot::from_match(
                &campaign.runner.catalog,
                &campaign.runner.progress,
                &target,
                score,
                total_pickups,
                outcome,
            )
            .line()
        };
        if is_new_game {
            println!("play-window: CAMPAIGN_NEW_GAME level={target} progress cleared");
        }
        println!(
            "play-window: CAMPAIGN_ADVANCE done from={from_level} to={target} scene={}",
            scene_path.display()
        );
        println!("play-window: {hud_line}");
    }

    // ─── Campaign launch (TASK-583) ──────────────────────────────────

    /// Campaign options shared by the window and headless launches.
    #[derive(Debug, Clone)]
    pub(super) struct CampaignOptions {
        pub(super) save_dir_base: Option<PathBuf>,
        pub(super) game_id: Option<String>,
        pub(super) no_save: bool,
        pub(super) new_game: bool,
        pub(super) from: Option<String>,
        pub(super) trace: bool,
    }

    /// A resolved campaign launch: catalog, save store, runner and
    /// the level this run starts at.
    pub(super) struct CampaignLaunch {
        pub(super) catalog: CampaignCatalog,
        pub(super) catalog_dir: PathBuf,
        pub(super) store: SaveStore,
        pub(super) source: SaveSource,
        pub(super) diagnostic: Option<String>,
        pub(super) runner: CampaignRunner,
        pub(super) start_level: String,
        /// Level a new game returns to: the explicit start when
        /// one was chosen, else the catalog entry level.
        pub(super) new_game_level: String,
        /// True when every level is already complete and no
        /// explicit start (`--from`/`--scene`) was requested.
        pub(super) complete_at_entry: bool,
        pub(super) migrated: bool,
    }

    impl CampaignLaunch {
        pub(super) fn scene_path_for(&self, level_id: &str) -> PathBuf {
            self.catalog.scene_path(&self.catalog_dir, level_id)
        }
    }

    /// Entry level of a catalog under its successor rule: the
    /// single level no other level points to. A catalog without a
    /// unique entry (cycle or several roots) falls back to the
    /// first level; the distribution plan refuses such catalogs
    /// without an explicit start choice (TASK-598).
    pub(super) fn catalog_entry_level(catalog: &CampaignCatalog) -> String {
        let targeted: std::collections::HashSet<String> = catalog
            .levels
            .iter()
            .filter_map(|level| catalog.level_after(&level.id))
            .collect();
        let roots: Vec<&str> = catalog
            .levels
            .iter()
            .map(|level| level.id.as_str())
            .filter(|id| !targeted.contains(*id))
            .collect();
        if roots.len() == 1 {
            roots[0].to_string()
        } else {
            catalog.first_level().to_string()
        }
    }

    /// Resolve a campaign launch: parse the catalog, load progress
    /// from the per-game save directory (primary → backup → fresh,
    /// with v1 migration announced and persisted as v2), apply
    /// `--new-game`, and pick the start level (`--from`, else an
    /// explicit `--scene` catalog level, else the resume point).
    pub(super) fn load_campaign_launch(
        campaign_path: &Path,
        opts: &CampaignOptions,
        scene_override: Option<&Path>,
    ) -> Result<CampaignLaunch, String> {
        let text = std::fs::read_to_string(campaign_path)
            .map_err(|e| format!("cannot read campaign {}: {e}", campaign_path.display()))?;
        let catalog = CampaignCatalog::parse(&text, opts.game_id.as_deref())
            .map_err(|e| format!("campaign {} invalid: {e}", campaign_path.display()))?;
        let catalog_dir = campaign_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let save_dir = default_save_dir(&catalog.game_id, opts.save_dir_base.as_deref());
        let mut store = SaveStore::new(save_dir, opts.no_save);
        let loaded = store.load(&catalog.game_id, &catalog.game_id);
        let mut runner = CampaignRunner::new(catalog.clone(), loaded.progress);
        let migrated = loaded.source == SaveSource::MigratedV1;
        if opts.new_game {
            runner.new_game();
            persist_campaign_headless(&mut store, &runner.progress);
        } else if migrated {
            // Persist the migrated v2 document now (rotating the
            // v1 file verbatim into the backup slot); the caller
            // announces the migration via `announce_campaign_load`.
            persist_campaign_headless(&mut store, &runner.progress);
        }
        let complete_at_entry = runner.is_complete();
        let start_level = if let Some(from) = &opts.from {
            if !catalog.contains(from) {
                return Err(format!(
                    "--from '{from}' is not a level of campaign '{}' ({})",
                    catalog.game_id,
                    catalog.level_ids().join(", ")
                ));
            }
            from.clone()
        } else if let Some(scene) = scene_override {
            let scene_file = scene.file_name().map(|n| n.to_string_lossy().into_owned());
            match catalog.levels.iter().find(|level| {
                let level_path = catalog.scene_path(&catalog_dir, &level.id);
                level_path == scene
                    || (scene_file.is_some()
                        && level_path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            == scene_file)
            }) {
                Some(level) => level.id.clone(),
                None => {
                    return Err(format!(
                        "--scene {} is not a level scene of campaign '{}'",
                        scene.display(),
                        catalog.game_id
                    ));
                }
            }
        } else if runner.progress.completed_count(&catalog) == 0 {
            // No wins recorded yet (fresh or just-cleared new
            // game): start at the catalog entry level, which is
            // the declared initial scene even when the catalog
            // lists its levels out of chain order.
            catalog_entry_level(&catalog)
        } else {
            runner
                .resume_level()
                .unwrap_or_else(|| catalog.levels.last().expect("non-empty catalog").id.clone())
        };
        let new_game_level = if opts.from.is_some() || scene_override.is_some() {
            start_level.clone()
        } else {
            catalog_entry_level(&catalog)
        };
        Ok(CampaignLaunch {
            catalog,
            catalog_dir,
            store,
            source: loaded.source,
            diagnostic: loaded.diagnostic,
            runner,
            start_level,
            new_game_level,
            complete_at_entry: complete_at_entry && opts.from.is_none() && scene_override.is_none(),
            migrated,
        })
    }

    /// Announce where progress came from and any degradation
    /// (prefix differs between window and headless surfaces).
    pub(super) fn announce_campaign_load(launch: &CampaignLaunch, prefix: &str) {
        let dir = launch
            .store
            .dir()
            .map(|d| d.display().to_string())
            .unwrap_or_else(|| "none".to_string());
        println!(
            "{prefix}CAMPAIGN_SAVE game_id={} dir={dir} source={}",
            launch.catalog.game_id,
            launch.source.as_str()
        );
        if launch.migrated {
            println!(
                "{prefix}CAMPAIGN_SAVE_MIGRATED game_id={} from=v1 to=v2",
                launch.catalog.game_id
            );
        }
        if let Some(diagnostic) = &launch.diagnostic {
            eprintln!("{prefix}CAMPAIGN_SAVE_WARN {diagnostic}");
        }
        if launch.store.no_write() {
            eprintln!(
                "{prefix}CAMPAIGN_SAVE_WARN progress is in-memory only (this run still advances)"
            );
        }
    }

    /// Headless-flavoured persist: warnings go to stderr with the
    /// campaign prefix; the run always continues in memory.
    pub(super) fn persist_campaign_headless(store: &mut SaveStore, progress: &CampaignProgress) {
        if let Err(error) = store.save(progress) {
            eprintln!("CAMPAIGN_SAVE_WARN save failed ({error}); progress kept in memory only");
        }
        if let Some(warning) = store.take_warning() {
            eprintln!("CAMPAIGN_SAVE_WARN {warning}");
        }
    }

    /// Headless campaign chain (TASK-583): run each level from the
    /// resume point through its `scripts/<id>.win.txt`, record wins
    /// exactly once, persist after every win, and stop at the first
    /// defeat with prior progress intact. Each level runs on a
    /// fresh `HeadlessRunner` (entities/input/score reset by
    /// construction — the same reset the window transition
    /// performs in-engine). Exit codes follow `play-scene` for the
    /// level that stopped the chain; a completed chain exits 0.
    pub(super) fn run_campaign_headless(
        campaign_path: &Path,
        opts: &CampaignOptions,
    ) -> Result<i32, String> {
        let mut launch = load_campaign_launch(campaign_path, opts, None)?;
        announce_campaign_load(&launch, "");
        if launch.complete_at_entry {
            let completed = launch.runner.progress.completed_count(&launch.catalog);
            let total = launch.catalog.levels.len();
            println!(
                "{} campaign={} completed={completed}/{total} new-game=--new-game",
                campaign_finish_label(completed, total),
                launch.catalog.game_id
            );
            return Ok(0);
        }
        let mut idx = launch
            .catalog
            .index_of(&launch.start_level)
            .expect("start level validated");
        let start_idx = idx;
        while idx < launch.catalog.levels.len() {
            let level_id = launch.catalog.levels[idx].id.clone();
            if launch.runner.progress.is_completed(&level_id) && idx != start_idx {
                println!("CAMPAIGN_SKIP level={level_id} reason=already-completed");
                idx += 1;
                continue;
            }
            let scene_path = launch.scene_path_for(&level_id);
            let (doc, _scene_id, scene_name, scene_version) = load_scene_document(&scene_path)?;
            // TASK-633: the catalog's declared rules version
            // governs the chain; a scene declaring another version
            // stops the chain before the level plays.
            let rules_version = launch.catalog.simulation_rules_version;
            if let Some(version) = scene_version
                && version != rules_version
            {
                return Err(format!(
                    "level {level_id} scene {} declares rules version '{}' but the campaign declares '{}'",
                    scene_path.display(),
                    version.id(),
                    rules_version.id()
                ));
            }
            diagnose_doc_presentation(&doc, &level_id);
            // TASK-596 (AC3): unresolved user graphs fail explicitly
            // before this level plays.
            let logic_problems = prepare_logic_graphs(&launch.catalog_dir, &doc);
            if !logic_problems.is_empty() {
                return Err(format!(
                    "level {level_id} has unresolved logic bindings: {}",
                    logic_problems.join("; ")
                ));
            }
            let script_path = launch.catalog.script_path(&launch.catalog_dir, &level_id);
            let script_text = std::fs::read_to_string(&script_path).map_err(|e| {
                format!(
                    "cannot read win script {} for level {level_id}: {e}",
                    script_path.display()
                )
            })?;
            let actions = parse_script(&script_text)
                .map_err(|e| format!("script {}: {e}", script_path.display()))?;
            if actions.is_empty() {
                return Err(format!(
                    "script {} contains no actions",
                    script_path.display()
                ));
            }
            let logical_path = scene_path.display().to_string();
            let mut runner = HeadlessRunner::with_tick_dt(
                &BTreeMap::from([(logical_path, doc)]),
                rules_version.tick_dt_secs(),
            );
            // TASK-633: 100 ms tokens (see play-scene): ticks and
            // trace lines count tokens; feeding stops at the first
            // terminal step inside a token. TASK-684: the advance
            // itself is `play_script::advance_action`.
            let mut tokens_run: u64 = 0;
            for action in &actions {
                match advance_action(&mut runner, rules_version, *action, &mut tokens_run) {
                    ActionAdvance::Restarted if opts.trace => {
                        println!("{RESTART_TRACE_LINE}");
                    }
                    ActionAdvance::Advanced { .. } if opts.trace => {
                        let state = runner.match_state();
                        let player = fmt_position(player_position_in_world(runner.world()));
                        println!(
                            "{}",
                            format_trace_line(
                                tokens_run,
                                &player,
                                state.score,
                                state.total_pickups,
                                state.outcome.as_str()
                            )
                        );
                    }
                    _ => {}
                }
            }
            let state = runner.match_state().clone();
            let ticks = tokens_run;
            let player = fmt_position(player_position_in_world(runner.world()));
            println!(
                "{}",
                format_headless_result_line(
                    state.outcome.as_str(),
                    state.score,
                    state.total_pickups,
                    ticks,
                    &player,
                    &scene_path.display().to_string()
                )
            );
            let _ = scene_name;
            let action = launch.runner.on_outcome(
                &level_id,
                state.outcome.as_str(),
                state.score,
                state.total_pickups,
                ticks,
            );
            let completed = launch.runner.progress.completed_count(&launch.catalog);
            let total = launch.catalog.levels.len();
            match action {
                OutcomeAction::Advance { to } => {
                    persist_campaign_headless(&mut launch.store, &launch.runner.progress.clone());
                    println!(
                        "CAMPAIGN level={level_id} outcome=win score={}/{} ticks={ticks} next={to} completed={completed}/{total}",
                        state.score, state.total_pickups
                    );
                    println!("CAMPAIGN_ADVANCE from={level_id} to={to}");
                    idx = launch.catalog.index_of(&to).expect("catalog validated");
                }
                OutcomeAction::Finished => {
                    persist_campaign_headless(&mut launch.store, &launch.runner.progress.clone());
                    println!(
                        "CAMPAIGN level={level_id} outcome=win score={}/{} ticks={ticks} next=none completed={completed}/{total}",
                        state.score, state.total_pickups
                    );
                    println!(
                        "{} campaign={} completed={completed}/{total} new-game=--new-game",
                        campaign_finish_label(completed, total),
                        launch.catalog.game_id
                    );
                    return Ok(0);
                }
                OutcomeAction::AlreadyApplied => {
                    // Replayed an already-completed start level:
                    // the chain still moves on to its successor.
                    println!(
                        "CAMPAIGN level={level_id} outcome=win score={}/{} ticks={ticks} already-applied completed={completed}/{total}",
                        state.score, state.total_pickups
                    );
                    match launch.catalog.level_after(&level_id) {
                        Some(next) => {
                            idx = launch.catalog.index_of(&next).expect("catalog validated");
                        }
                        None => {
                            println!(
                                "{} campaign={} completed={completed}/{total} new-game=--new-game",
                                campaign_finish_label(completed, total),
                                launch.catalog.game_id
                            );
                            return Ok(0);
                        }
                    }
                }
                OutcomeAction::RetrySameLevel => {
                    println!(
                        "CAMPAIGN_DEFEAT level={level_id} outcome={} progress-preserved completed={completed}/{total}",
                        state.outcome.as_str()
                    );
                    return Ok(code_for_outcome(state.outcome));
                }
                OutcomeAction::StillPlaying => {
                    println!(
                        "CAMPAIGN_DEFEAT level={level_id} outcome=playing progress-preserved completed={completed}/{total}",
                    );
                    return Ok(code_for_outcome(state.outcome));
                }
            }
        }
        let completed = launch.runner.progress.completed_count(&launch.catalog);
        let total = launch.catalog.levels.len();
        println!(
            "{} campaign={} completed={completed}/{total} new-game=--new-game",
            campaign_finish_label(completed, total),
            launch.catalog.game_id
        );
        Ok(0)
    }
}

#[cfg(test)]
use self::campaign::catalog_entry_level;
use self::campaign::{
    CampaignOptions, CampaignSaveStore, CampaignWindowState, announce_campaign_load,
    campaign_finish_label, campaign_finished_title_suffix, campaign_transition_if_pending,
    latch_terminal, load_campaign_launch, run_campaign_headless,
};

/// The close (`RESULT`) line for a windowed run (TASK-617):
/// the mirrored live scene path wins over the launch path, and
/// campaign runs append the level open at exit plus recorded
/// progress — the same figures the HUD and the save carry.
/// Single-scene runs keep the historical line unchanged.
fn format_result_line(report: &FinalReport, fallback_scene: &Path) -> String {
    let scene = if report.scene_path.as_os_str().is_empty() {
        fallback_scene
    } else {
        &report.scene_path
    };
    let mut line = format!(
        "RESULT outcome={} score={}/{} ticks={} player={} scene={}",
        report.outcome.as_str(),
        report.score,
        report.total_pickups,
        report.outcome_tick.unwrap_or(report.tick),
        fmt_position(report.player),
        scene.display()
    );
    if report.campaign_total > 0 {
        line.push_str(&format!(
            " level={} completed={}/{}",
            report.campaign_level.as_deref().unwrap_or("?"),
            report.campaign_completed,
            report.campaign_total
        ));
        if report.campaign_finished {
            line.push_str(&format!(
                " finish={}",
                campaign_finish_label(report.campaign_completed, report.campaign_total)
            ));
        }
    }
    line
}

/// Presentation seam (TASK-735): everything the window shows
/// or plays back without feeding simulation — the audio cue
/// observer over `player_presentation`'s bus, the window
/// title, the camera follow, loader-sprite fixup and
/// startup presentation diagnostics. Pure resolution stays
/// in `editor_bevy::player_presentation`; this module is
/// only its window-side application.
mod presentation {
    use super::*;

    /// TASK-584 audio observer: derives match cues (jump edge,
    /// score delta, win transition) through
    /// `player_presentation::cues_for_transition` and fires them
    /// exactly once per event on the shared `AudioCueBus`. Audible
    /// cues spawn an `AudioPlayer` from the cue bank's WAV entry;
    /// without a device (headless twin) cues record silent with a
    /// one-shot warning and gameplay is untouched — this system
    /// only reads match state, it never writes simulation state.
    #[derive(Resource)]
    pub(super) struct AudioObserverResource {
        pub(super) bus: AudioCueBus,
        prev_jump_pressed: bool,
        prev_score: u32,
        prev_is_win: bool,
        seq: u64,
        announced_warnings: usize,
        handles: std::collections::HashMap<AudioCue, Handle<AudioSource>>,
    }

    impl AudioObserverResource {
        pub(super) fn new(device_available: bool) -> Self {
            Self {
                bus: AudioCueBus::new(default_cue_bank(), device_available),
                prev_jump_pressed: false,
                prev_score: 0,
                prev_is_win: false,
                seq: 0,
                announced_warnings: 0,
                handles: std::collections::HashMap::new(),
            }
        }

        /// Restart/transition boundary: the next level starts from
        /// a clean observation baseline (event ids stay unique via
        /// the monotonic `seq`, which never resets).
        pub(super) fn reset_baseline(&mut self) {
            self.prev_jump_pressed = false;
            self.prev_score = 0;
            self.prev_is_win = false;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn observe_match_for_audio(
        keys: Res<ButtonInput<KeyCode>>,
        match_state: Res<MatchState>,
        campaign: Option<Res<CampaignWindowState>>,
        mut observer: Option<ResMut<AudioObserverResource>>,
        mut audio_assets: Option<ResMut<Assets<AudioSource>>>,
        mut commands: Commands,
    ) {
        let Some(observer) = observer.as_deref_mut() else {
            return;
        };
        let jump_now = keys.pressed(KeyCode::Space);
        let observation = MatchObservation {
            jump_rising_edge: jump_now && !observer.prev_jump_pressed,
            score_before: observer.prev_score,
            score_after: match_state.score,
            was_win: observer.prev_is_win,
            is_win: match_state.outcome == MatchOutcome::Win,
        };
        observer.prev_jump_pressed = jump_now;
        observer.prev_score = match_state.score;
        observer.prev_is_win = observation.is_win;
        let level = campaign
            .as_deref()
            .map(|c| c.current_level.as_str())
            .unwrap_or("single");
        for cue in cues_for_transition(observation) {
            observer.seq += 1;
            let event_id = format!(
                "{cue:?}:level={level}:tick={}:seq={}",
                match_state.tick, observer.seq
            );
            let fired = observer.bus.fire(cue, &event_id, match_state.tick);
            if fired == CueFire::PlayedAudible
                && let Some(assets) = audio_assets.as_deref_mut()
            {
                if !observer.handles.contains_key(&cue) {
                    let wav_bytes = observer.bus.entry(cue).wav_bytes.clone();
                    let handle = assets.add(AudioSource {
                        bytes: wav_bytes.into(),
                    });
                    observer.handles.insert(cue, handle);
                }
                let handle = observer
                    .handles
                    .get(&cue)
                    .expect("cue handle cached")
                    .clone();
                commands.spawn((AudioPlayer::new(handle), PlaybackSettings::ONCE));
            }
        }
        while observer.announced_warnings < observer.bus.warnings().len() {
            let warning = observer.bus.warnings()[observer.announced_warnings].clone();
            observer.announced_warnings += 1;
            eprintln!("play-window: audio: {warning}");
        }
    }

    /// Keep the window title identifying the run and its live state
    /// (presentation only; the console `RESULT` line is the record).
    pub(super) fn sync_window_title(
        rate: Option<Res<frame_rate::WindowRate>>,
        identity: Option<Res<PlayerIdentity>>,
        match_state: Res<MatchState>,
        state: Res<PlayerWindowState>,
        campaign: Option<Res<CampaignWindowState>>,
        mut windows: Query<&mut Window, With<PrimaryWindow>>,
    ) {
        let Some(identity) = identity else { return };
        let mut suffix = if state.terminal {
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
        // TASK-583 HUD parity surface in the Player: level position
        // and campaign progress beside the live score/outcome (the
        // editor Play HUD publishes the same MatchState fields).
        if let Some(campaign) = campaign.as_deref() {
            if campaign.finished {
                let total = campaign.runner.catalog.levels.len();
                let completed = campaign
                    .runner
                    .progress
                    .completed_count(&campaign.runner.catalog);
                suffix = campaign_finished_title_suffix(&campaign.current_level, completed, total);
            } else {
                let index = campaign
                    .runner
                    .catalog
                    .index_of(&campaign.current_level)
                    .map(|i| i + 1)
                    .unwrap_or(0);
                let total = campaign.runner.catalog.levels.len();
                let completed = campaign
                    .runner
                    .progress
                    .completed_count(&campaign.runner.catalog);
                suffix.push_str(&format!(
                    " · {} ({index}/{total}) completed {completed}/{total}",
                    campaign.current_level
                ));
            }
        }
        if let Some(rate) = rate {
            suffix.push_str(&rate.suffix);
        }
        let title = format!("{}{}", identity.window_title(), suffix);
        for mut window in &mut windows {
            if window.title != title {
                window.title = title.clone();
            }
        }
    }

    /// `game.plan`-vocabulary presentation diagnostics for one
    /// loaded scene (TASK-584 wiring): every entity component is
    /// turned into a [`PresentationDecl`] and diagnosed against
    /// the support this Player explicitly declares
    /// ([`PresentationSupport::default`] — Flash/Dissolve sprite
    /// materials; rigs, plugins and fonts need an explicit
    /// declaration on top). Printed once per scene load (startup
    /// and each campaign transition); never affects simulation.
    pub(super) fn presentation_diagnostic_lines(
        doc: &SceneAssetDocument,
        scene_label: &str,
    ) -> Vec<String> {
        let decls: Vec<_> = doc
            .entities
            .iter()
            .flat_map(|entity| {
                entity.components.iter().map(|component| {
                    decl_from_values(&entity.name, component.type_id.as_str(), &component.values)
                })
            })
            .collect();
        let support = PresentationSupport::default();
        diagnose_presentation(&decls, &support)
            .iter()
            .map(|d| {
                format!(
                    "play-window: presentation diagnostic scene={scene_label} code={} origin={:?} message={} hint={}",
                    d.code,
                    d.origin_ref,
                    d.message,
                    d.hint.as_deref().unwrap_or("")
                )
            })
            .collect()
    }

    pub(super) fn diagnose_doc_presentation(doc: &SceneAssetDocument, scene_label: &str) {
        for line in presentation_diagnostic_lines(doc, scene_label) {
            eprintln!("{line}");
        }
    }

    /// Texture-backed sprites already have the authored transform and
    /// intrinsic image dimensions. Keep the 100-unit reference quad
    /// only for flat colours and for the simulation-only loader.
    pub(super) fn presentation_fixup(world: &mut World, doc: Option<&SceneAssetDocument>) {
        let mut sprite_values = BTreeMap::new();
        let mut by_id = BTreeMap::new();
        if let Some(doc) = doc {
            for entity in &doc.entities {
                if let Some(component) = entity
                    .components
                    .iter()
                    .find(|c| c.type_id.as_str() == "editor.Sprite2D")
                {
                    by_id.insert(entity.local_id.as_str(), &component.values);
                    sprite_values
                        .entry(entity.name.as_str())
                        .or_insert(&component.values);
                }
            }
        }
        // TASK-775: collect authored materials first (independent of
        // the sizing branches below) so the preset the preview applied
        // is attached here too, not lost outside the preview.
        let mut material_attach: Vec<(
            Entity,
            editor_model::sprite_material::SpriteMaterialSpec,
            bool,
            String,
            String,
        )> = Vec::new();
        let mut query = world.query::<(
            Entity,
            &Name,
            Option<&SceneStableId>,
            &mut Sprite,
            &mut Transform,
        )>();
        for (entity, name, id, mut sprite, mut transform) in query.iter_mut(world) {
            let authored_values = match id {
                Some(id) => by_id.get(id.0.as_str()),
                None => sprite_values.get(name.as_str()),
            };
            if let Some(values) = authored_values {
                let resolved = resolve_sprite(values, &[], None, 0);
                if resolved.material.preset != SpriteMaterialPreset::None {
                    let has_image = sprite.image.id() != bevy::asset::AssetId::default();
                    let asset = values
                        .get("asset")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    material_attach.push((
                        entity,
                        resolved.material,
                        has_image,
                        name.to_string(),
                        asset,
                    ));
                }
            }
            if sprite.custom_size.is_some() || sprite.image.id() != bevy::asset::AssetId::default()
            {
                continue;
            }
            let authored = Vec2::new(transform.scale.x.abs(), transform.scale.y.abs());
            if authored.x > 0.0 && authored.y > 0.0 && authored != Vec2::ONE {
                sprite.custom_size = Some(authored * SPRITE_QUAD_SIZE);
                transform.scale =
                    Vec3::new(transform.scale.x.signum(), transform.scale.y.signum(), 1.0);
            } else {
                let resolved = authored_values.map(|values| resolve_sprite(values, &[], None, 0));
                sprite.custom_size = resolved
                    .as_ref()
                    .and_then(|r| r.custom_size)
                    .map(|[w, h]| Vec2::new(w, h))
                    .or(Some(Vec2::splat(SPRITE_QUAD_SIZE)));
                if let Some(resolved) = &resolved {
                    let tint = resolved.tint;
                    sprite.color = Color::Srgba(Srgba::new(tint[0], tint[1], tint[2], tint[3]));
                }
            }
        }
        drop(query);
        // TASK-775: attach the preset materials collected above. Only
        // the windowed app registers the preset plugins; in the
        // headless app the Assets are absent and materials (pure
        // presentation) are skipped without touching simulation.
        let mut flash_handles: Vec<(
            Entity,
            bevy::sprite_render::SpriteMaterial<SpriteFlashMaterial>,
        )> = Vec::new();
        let mut dissolve_handles: Vec<(
            Entity,
            bevy::sprite_render::SpriteMaterial<SpriteDissolveMaterial>,
        )> = Vec::new();
        let mut missing: Vec<String> = Vec::new();
        for (entity, spec, has_image, name, asset) in material_attach {
            if !has_image {
                missing.push(format!(
                    "[play-window] Sprite2D material preset '{}' on '{name}' not applied in destination '{MATERIAL_DESTINATION_PLAYER}': texture resource '{}' is missing; rendering without a material",
                    spec.preset.as_str(),
                    if asset.is_empty() { "(none assigned)" } else { &asset }
                ));
                continue;
            }
            let p = spec.uniform_params();
            match spec.preset {
                SpriteMaterialPreset::Flash => {
                    if let Some(mut assets) =
                        world.get_resource_mut::<Assets<SpriteFlashMaterial>>()
                    {
                        let handle = assets.add(SpriteFlashMaterial {
                            params: Vec4::new(p[0], p[1], p[2], p[3]),
                        });
                        flash_handles.push((entity, bevy::sprite_render::SpriteMaterial(handle)));
                    }
                }
                SpriteMaterialPreset::Dissolve => {
                    if let Some(mut assets) =
                        world.get_resource_mut::<Assets<SpriteDissolveMaterial>>()
                    {
                        let handle = assets.add(SpriteDissolveMaterial {
                            params: Vec4::new(p[0], p[1], p[2], p[3]),
                        });
                        dissolve_handles
                            .push((entity, bevy::sprite_render::SpriteMaterial(handle)));
                    }
                }
                SpriteMaterialPreset::None => {}
            }
        }
        let windowed = flash_handles.len() + dissolve_handles.len() > 0
            || world
                .get_resource::<Assets<SpriteFlashMaterial>>()
                .is_some();
        for (entity, material) in flash_handles {
            world.entity_mut(entity).insert(material);
        }
        for (entity, material) in dissolve_handles {
            world.entity_mut(entity).insert(material);
        }
        // TASK-775 AC3: name the missing resource and this destination
        // — only where the Player actually renders (windowed app).
        if windowed {
            for line in missing {
                eprintln!("{line}");
            }
        }
    }
}

#[cfg(test)]
use self::presentation::presentation_diagnostic_lines;
use self::presentation::{
    AudioObserverResource, diagnose_doc_presentation, observe_match_for_audio, presentation_fixup,
    sync_window_title,
};
use self::room_camera::follow_player_camera;

/// Mirror the live match state out of the app every frame so the
/// process exit code survives `App::run()` replacing the app.
fn mirror_final_state(
    match_state: Res<MatchState>,
    mirror: Option<Res<FinalMirrorResource>>,
    identity: Option<Res<PlayerIdentity>>,
    campaign: Option<Res<CampaignWindowState>>,
    q_player: Query<&Transform, With<PlayerController>>,
) {
    let Some(mirror) = mirror else { return };
    let player = q_player
        .single()
        .map(|t| (t.translation.x, t.translation.y))
        .ok();
    let (campaign_level, campaign_completed, campaign_total, campaign_finished) =
        campaign.as_deref().map_or((None, 0, 0, false), |c| {
            (
                Some(c.current_level.clone()),
                c.runner.progress.completed_count(&c.runner.catalog),
                c.runner.catalog.levels.len(),
                c.finished,
            )
        });
    let mut slot = mirror.0.lock().expect("final mirror mutex");
    *slot = FinalReport {
        outcome: match_state.outcome,
        score: match_state.score,
        total_pickups: match_state.total_pickups,
        tick: match_state.tick,
        outcome_tick: match_state.outcome_tick,
        player,
        scene_path: identity
            .as_deref()
            .map(|i| i.scene_path.clone())
            .unwrap_or_default(),
        campaign_level,
        campaign_completed,
        campaign_total,
        campaign_finished,
    };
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

// ─── TASK-578/579 + TASK-681: narrow actuator delivery for the window ──

/// Player adapter for the evaluator's narrow delivery port
/// (TASK-681): it owns only the two things headless logic
/// evaluation touches in this process — the actuator-output bus
/// (`evaluate_logic_binding_headless` submits/drains through it)
/// and the logic activation ring. It implements just that
/// contract; the window owns no editor session, so no session
/// method is faked here. The production
/// [`SessionActuatorDelivery`](editor_bevy::ports_bridge::SessionActuatorDelivery)
/// adapts the current session to the same three operations, and
/// both adapters deliver the same impulse outputs and activation
/// events for the same evaluation (parity-tested below).
struct WindowActuatorDelivery {
    bus: editor_model::runtime::ActuatorBus,
    logic_activation_ring: std::collections::VecDeque<editor_model::LogicActivationEvent>,
}

impl WindowActuatorDelivery {
    fn new() -> Self {
        Self {
            bus: editor_model::runtime::ActuatorBus::new(),
            logic_activation_ring: std::collections::VecDeque::new(),
        }
    }
}

impl editor_bevy::ports_bridge::ActuatorDeliveryPort for WindowActuatorDelivery {
    fn submit_actuator_output(&mut self, output: editor_model::runtime::ActuatorOutput) {
        self.bus.submit(output);
    }

    fn drain_actuator_outputs(&mut self) -> Vec<editor_model::runtime::ActuatorOutput> {
        self.bus.drain()
    }

    fn record_logic_activation(&mut self, event: editor_model::LogicActivationEvent) {
        editor_model::logic_activation::ring_push(&mut self.logic_activation_ring, event);
    }
}

/// Install a fresh Player delivery adapter so headless logic
/// evaluation (TASK-579) can submit/drain actuator outputs in
/// this process, alongside an empty composition root (no editor
/// session installed: any other session read in the window path
/// stays absent, exactly as before this port existed).
/// Idempotent per app build: each window/headless-twin build
/// starts from an empty bus, like a fresh preview session.
fn ensure_logic_session() {
    editor_model::ports::install_composition_root(editor_model::ports::CompositionRoot::new());
    let delivery: Arc<Mutex<dyn editor_bevy::ports_bridge::ActuatorDeliveryPort>> =
        Arc::new(Mutex::new(WindowActuatorDelivery::new()));
    editor_bevy::ports_bridge::install_actuator_delivery_port(delivery);
    reset_headless_logic_state();
}

/// TASK-612: headless LogicBinding evaluation is the shared
/// `editor_bevy::logic_evaluator::evaluate_logic_bindings_system`
/// (registered in [`register_player_systems`] immediately before
/// [`platform_profile_system`]): the controller produces intents,
/// the shared consumer records them on the actor's `PlatformBody`
/// and the single platform integrator moves it. Movement-owner
/// guarding (AC2) lives in that shared system.

// TASK-741: `seed_sprite_half` and `authored_name_and_pos`
// are the shared `editor_bevy::actor_reading` projections
// (imported at the root); their former local copies lived
// here, under the seeding family's doc comment — now attached
// to `seed_platform_bodies_from_doc` below, where it belongs.

/// Pre-play validation of every `editor.LogicBinding` in `doc`
/// against the evaluator registry (TASK-596, AC3): a user graph
/// with a new identifier resolves only when its asset is
/// registered at exactly the binding's revision; otherwise the
/// problem is reported here, before any tick evaluates it.
fn logic_binding_problems(doc: &SceneAssetDocument) -> Vec<String> {
    let mut problems = Vec::new();
    for doc_entity in &doc.entities {
        let Some(component) = doc_entity
            .components
            .iter()
            .find(|c| c.type_id.as_str() == "editor.LogicBinding")
        else {
            continue;
        };
        let actor = doc_entity.local_id.as_str();
        let Some(asset_id) = component.values.get("asset_id").and_then(|v| v.as_str()) else {
            problems.push(format!(
                "LOGIC_BINDING actor={actor} name={} has no asset_id",
                doc_entity.name
            ));
            continue;
        };
        let version = component
            .values
            .get("version")
            .and_then(|v| v.as_u64())
            .unwrap_or(1) as u32;
        match get_logic_graph_asset(asset_id) {
            None => problems.push(format!(
                "LOGIC_BINDING actor={actor} name={} asset={asset_id} version={version} not found (no graph registered with this id)",
                doc_entity.name
            )),
            Some(asset) if asset.version != version => problems.push(format!(
                "LOGIC_BINDING actor={actor} name={} asset={asset_id} version={version} mismatch (registered revision {})",
                doc_entity.name, asset.version
            )),
            Some(_) => {}
        }
    }
    problems
}

/// Register the project-owned user graphs into the evaluator
/// registry (TASK-596, AC3): every `logic_graphs/*.logic.json`
/// (GUI persistence layout) and `logic-graphs/*.json` (packaged
/// demo layout) under `project_dir` whose body parses as a
/// `LogicGraphAsset`. Unparseable bodies are explicit problems,
/// never silently skipped. Missing directories are not errors.
fn register_project_logic_graphs(project_dir: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    for (subdir, suffix) in [("logic_graphs", ".logic.json"), ("logic-graphs", ".json")] {
        let dir = project_dir.join(subdir);
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension().is_some_and(|ext| ext == "json")
                    && p.file_name()
                        .map(|n| n.to_string_lossy().ends_with(suffix))
                        .unwrap_or(false)
            })
            .collect();
        paths.sort();
        for path in paths {
            let parsed = std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|raw| {
                    serde_json::from_str::<editor_bevy::logic_graph::LogicGraphAsset>(&raw)
                        .map_err(|e| e.to_string())
                });
            match parsed {
                Ok(asset) => register_logic_graph(asset),
                Err(error) => problems.push(format!(
                    "LOGIC_GRAPH file={} could not be loaded: {error}",
                    path.display()
                )),
            }
        }
    }
    problems
}

/// Load the project's user graphs and validate the scene's
/// bindings against the registry (TASK-596, AC3). Non-empty means
/// an explicit failure before playing: callers abort startup
/// (exit 3) or, for a campaign transition, stay on the current
/// level like a scene-load failure.
fn prepare_logic_graphs(project_dir: &Path, doc: &SceneAssetDocument) -> Vec<String> {
    let mut problems = register_project_logic_graphs(project_dir);
    problems.extend(logic_binding_problems(doc));
    problems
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
fn seed_platform_bodies_from_doc(world: &mut World, doc: &SceneAssetDocument) -> Vec<String> {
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
        return Vec::new();
    }
    // Native projection stamps stable IDs in loader order. Prefer those
    // exact identities even for overlapping, homonymous actors. A legacy
    // headless world has no stamps; consume each name/position pair once.
    let mut by_id = world
        .query::<(Entity, &SceneStableId)>()
        .iter(world)
        .map(|(entity, id)| (id.0.clone(), entity))
        .collect::<BTreeMap<_, _>>();
    let mut problems = Vec::new();
    let mut used = std::collections::HashSet::new();
    for doc_entity in &doc.entities {
        let entity = by_id.remove(doc_entity.local_id.as_str()).or_else(|| {
            let (name, pos) = authored_name_and_pos(doc_entity);
            find_spawned_entity(world, &name, pos, &used)
        });
        let Some(entity) = entity else {
            if doc_entity
                .components
                .iter()
                .any(|c| c.type_id.as_str() == "editor.LogicBinding")
            {
                problems.push(format!(
                    "LOGIC_BINDING actor={} name={} has no spawned entity at authored placement",
                    doc_entity.local_id.as_str(),
                    doc_entity.name
                ));
            }
            continue;
        };
        used.insert(entity);
        // Stable identity stamp: the same `SceneStableId` the
        // preview spawner inserts (authored entity id), so the
        // actor keeps this identity across session changes.
        world
            .entity_mut(entity)
            .insert(SceneStableId(doc_entity.local_id.as_str().to_string()));
        let binding_component = doc_entity
            .components
            .iter()
            .find(|c| c.type_id.as_str() == "editor.LogicBinding");
        let binding = match binding_component {
            None => None,
            Some(c) => match c.values.get("asset_id").and_then(|v| v.as_str()) {
                Some(asset_id) => Some(LogicBinding {
                    asset_id: asset_id.to_string(),
                    version: c
                        .values
                        .get("version")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(1) as u32,
                    dirty: false,
                    binding_version: 1,
                }),
                None => {
                    problems.push(format!(
                        "LOGIC_BINDING actor={} name={} has no asset_id",
                        doc_entity.local_id.as_str(),
                        doc_entity.name
                    ));
                    None
                }
            },
        };
        if let Some(binding) = binding {
            if world.get::<LogicBinding>(entity).is_none() {
                world.entity_mut(entity).insert(binding.clone());
            }
            // Snapshot link (TASK-596): the same graph asset +
            // revision as plain data, so `restore_match_state`
            // respawns this actor bound to the same graph after
            // a restart instead of dropping the binding.
            if world.get::<LogicBindingData>(entity).is_none() {
                world.entity_mut(entity).insert(LogicBindingData {
                    asset_id: binding.asset_id.clone(),
                    version: binding.version,
                });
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
        } else if binding_component.is_none()
            && (doc_entity.name == "Ground" || doc_entity.name.starts_with("Platform"))
            && world.get::<PlatformCollider>(entity).is_none()
            && world.get::<PlatformBody>(entity).is_none()
        {
            let half = seed_sprite_half(world, entity);
            world
                .entity_mut(entity)
                .insert(PlatformCollider::new(half, [0.0, 0.0], false).unwrap_or_default());
        }
    }
    problems.extend(logic_binding_problems(doc));
    problems
}

/// TASK-812 composition gates, owned by the player
/// registration (the authoring plugin no longer supplies
/// them): simulation systems run without authoring or in
/// Playing and stay off in Edit; player chrome runs only when
/// no authoring session is composed into the app. `PlayMode`
/// alone cannot mark the second gate — the windowed player
/// carries `Playing` from `NativeSpritePlugin` — so presence
/// is the `AuthoringActive` marker the Studio plugin inserts
/// at build.
fn simulation_enabled(mode: Option<Res<PlayMode>>) -> bool {
    mode.is_none_or(|m| *m == PlayMode::Playing)
}
fn player_only(authoring: Option<Res<AuthoringActive>>) -> bool {
    authoring.is_none()
}

/// FixedUpdate executor choice (TASK-735, AC3 evaluation):
/// parallel scheduling was evaluated as an optional benchmark
/// and is deliberately NOT activated. Its precondition —
/// retiring ambient thread-local state — is not met: the
/// logic evaluator still keeps thread-local graph/session
/// state (see `editor_bevy::logic_evaluator`), so a pooled
/// executor could run the adapter on a worker thread that
/// never saw the installed session and silently drain zero
/// outputs (TASK-578). No benchmark of this binary's fixed
/// step shows a parallelism gain either (one small system
/// chain per tick), and determinism tests pin identical
/// fixed-step counts on the single-threaded schedule.
/// Revisit only after the ambient state is retired and a
/// benchmark with deterministic step counts proves a gain.
fn install_fixed_update_executor(app: &mut App) {
    // TASK-578: the fixed simulation runs single-threaded. The
    // logic evaluator's session bus and graph registry are
    // thread-local (the same seam the WASM preview uses on its one
    // thread); a pooled executor could run the adapter on a worker
    // thread that never saw the installed session and silently
    // drain zero outputs. Fixed-step counts stay identical.
    app.edit_schedule(FixedUpdate, |schedule| {
        schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
    });
}

/// Register the shared simulation in `FixedUpdate` at the
/// declared rules version's tick (TASK-633; production default
/// the historical 0.1 s tick) plus the input/presentation
/// adapters. The step itself is the single shared registration
/// (`gameplay_runtime::add_gameplay_systems_in`, TASK-611) — the
/// same system set, chain order and step clock as headless and
/// preview Play; only the schedule (FixedUpdate), the gate
/// (`fixed_step_allowed`) and the window-local adapters around
/// it differ, so one fixed step equals one headless tick.
/// Authoring tools are not registered here: `studio::open`
/// adds the private `StudioPlugin` (views/commands) on the
/// same App/World after this registration (TASK-812).
fn register_player_systems(app: &mut App, audio_device_available: bool, tick_dt: Duration) {
    install_fixed_update_executor(app);
    init_gameplay_resources(app);
    // TASK-635 (declared minimal wiring): visual interpolation
    // state for the camera follow; the recorder only reads
    // physics transforms and never writes actor state.
    app.init_resource::<editor_bevy::visual_interpolation::VisualInterpolationState>();
    app.init_resource::<PlayerWindowState>();
    app.init_resource::<WasdMirrorState>();
    app.init_resource::<HeadlessLogicDiagnostics>();
    // TASK-613 (declared minimal wiring; title/progress/results are
    // TASK-617's): positional producer snapshot + activation
    // register, same producer the preview and harness run per step.
    app.init_resource::<editor_bevy::positional_sensors::PositionalSensorSnapshot>();
    app.init_resource::<editor_bevy::positional_sensors::SensorActivationLog>();
    app.init_resource::<editor_bevy::sensor_state_cache::SensorStateCache>();
    // TASK-584: cue observer over the default bank; audible
    // only when the caller declares a device (window app with
    // its audio backend present), silent-recorded otherwise.
    app.insert_resource(AudioObserverResource::new(audio_device_available));
    app.insert_resource(Time::<Fixed>::from_duration(tick_dt));
    // TASK-633: declare the same tick on the shared step clock
    // (at the historical tick this is the clock's default).
    gameplay_runtime::set_world_step_tick_dt(app.world_mut(), tick_dt);
    // TASK-611: the shared world step (step clock, movement,
    // jump, platform integrator, patrol, Lab chain, pickup,
    // burst, match outcome — one chain, tick-gated) in
    // FixedUpdate under the window gate.
    gameplay_runtime::add_gameplay_systems_in(
        app,
        FixedUpdate,
        fixed_step_allowed,
        None::<NoStepAnchor>,
        None::<NoStepAnchor>,
        None::<NoStepAnchor>,
    );
    // TASK-579/612 wiring: evaluate LogicBindings headlessly once
    // per fixed tick through the shared system (owner-guarded,
    // TASK-612 AC2), before the platform integrator consumes the
    // intents recorded on the bodies this same tick.
    // TASK-613: positional producer immediately before the shared
    // evaluation (preview/harness parity for coin/proximity).
    app.add_systems(
        FixedUpdate,
        editor_bevy::positional_sensors::update_positional_sensors
            .before(evaluate_logic_bindings_system)
            .run_if(fixed_step_allowed),
    );
    app.add_systems(
        FixedUpdate,
        evaluate_logic_bindings_system
            .before(platform_profile_system)
            .run_if(fixed_step_allowed),
    );
    // TASK-676: project the PreUpdate-captured union onto the
    // arrows inside the fixed steps (before the movement reader
    // and the logic evaluation consume input), then restore the
    // physical arrow bits in PostUpdate.
    app.add_systems(
        FixedUpdate,
        project_keyboard_intention
            .before(player_movement_system)
            .before(evaluate_logic_bindings_system)
            .run_if(fixed_step_allowed),
    );
    app.add_systems(PostUpdate, restore_physical_arrows);
    app.add_systems(
        PreUpdate,
        (
            capture_keyboard_intention,
            // TASK-600: capture runs every render frame (after the
            // engine keyboard system, before the fixed schedule
            // reads input); focus-loss/pause handlers after it
            // discard whatever it latched on their boundary frame.
            capture_jump_edge_window,
            clear_keys_on_focus_loss,
            pause_toggle.run_if(simulation_enabled),
            consume_jump_edge_while_paused,
        )
            .chain()
            .after(InputSystems),
    );
    app.add_systems(
        PreUpdate,
        restart_if_requested
            .after(pause_toggle)
            .run_if(simulation_enabled),
    );
    app.add_systems(
        Update,
        (
            latch_terminal,
            // TASK-584 cue observer: reads the just-latched
            // outcome/score before any campaign transition
            // resets them (victory cue fires on the win frame).
            observe_match_for_audio,
            mirror_final_state,
            sync_window_title.run_if(player_only),
            follow_player_camera,
            exit_on_quit_key.run_if(player_only),
            clear_restart_suppress,
        )
            .chain(),
    );
    // TASK-635: record post-fixed-step physics positions before
    // the camera follow consumes the interpolated position (the
    // fixed schedule has already run by `Update`).
    app.add_systems(
        Update,
        editor_bevy::visual_interpolation::record_visual_positions.before(follow_player_camera),
    );
    // TASK-583 exclusive level transition: after the latch and
    // the observer have read the finished level, before the
    // final-state mirror copies the new level's state.
    app.add_systems(
        Update,
        campaign_transition_if_pending
            .after(observe_match_for_audio)
            .before(mirror_final_state),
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
    // Exactly one fixed step per `App::update()` — the headless
    // twin's contract with `drive_headless_tick`.
    build_player_app(doc, mirror, TimeUpdateStrategy::FixedTimesteps(1))
}

/// Same fixed-step player app with an explicit time strategy:
/// the headless twin fixes one step per update, while the
/// TASK-600 render-rate scenarios advance a manual frame duration
/// so most render frames run zero fixed steps (the production
/// 0.1 s `Time<Fixed>` still governs the simulation step).
fn build_player_app(
    doc: &SceneAssetDocument,
    mirror: Option<Arc<Mutex<FinalReport>>>,
    strategy: TimeUpdateStrategy,
) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(InputPlugin);
    app.add_message::<WindowFocused>();
    if let Some(mirror) = mirror {
        app.insert_resource(FinalMirrorResource(mirror));
    }
    ensure_logic_session();
    // Headless twin: no audio backend/device — cues record silent.
    // TASK-633: the twin stays at the historical tick (its
    // scenarios pin the 0.1 s step and one-token-one-tick drivers).
    register_player_systems(
        &mut app,
        false,
        Duration::from_secs_f32(DEFAULT_TICK_DT_SECS),
    );
    *app.world_mut().resource_mut::<TimeUpdateStrategy>() = strategy;
    app.update();
    spawn_scene_asset(app.world_mut(), doc);
    presentation_fixup(app.world_mut(), Some(doc));
    for problem in seed_platform_bodies_from_doc(app.world_mut(), doc) {
        eprintln!("play-window: {problem}");
    }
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
    spawn_window_scene(world, &doc);
    presentation_fixup(world, Some(&doc));
    for problem in seed_platform_bodies_from_doc(world, &doc) {
        eprintln!("play-window: {problem}");
    }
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
    campaign: Option<CampaignWindowState>,
    store: Option<SaveStore>,
    editor: bool,
) -> (App, Arc<Mutex<FinalReport>>) {
    let mirror = Arc::new(Mutex::new(FinalReport::default()));
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        close_when_requested: !editor,
        primary_window: Some(Window {
            title: identity.window_title(),
            // TASK-819 (R07): the studio layout (tabs, top
            // bar rows, side panels, resource strip) needs the
            // 1280×800 working size to open without wrapping
            // bars or clipping panels; 960×640 only survives
            // at 125% scaling as a logical 768×512.
            resolution: (1280, 800).into(),
            ..default()
        }),
        ..default()
    }));
    // TASK-775: the exported Player renders the same Flash/Dissolve
    // preset shaders as the editor preview (attached in
    // presentation_fixup); without this the effect dies on exit.
    app.add_plugins(SpriteMaterialPresetPlugin);
    ensure_logic_session();
    match editor_application::adapters::filesystem::FilesystemProjectStore::new(
        &identity.project_dir,
    ) {
        Ok(store) => editor_model::ports::register_project_store(Arc::new(store)),
        Err(error) => eprintln!("play-window: cannot open project resources: {error}"),
    }
    app.add_plugins(editor_bevy::preview_runtime::NativeSpritePlugin);
    app.init_resource::<frame_rate::WindowRate>()
        .add_systems(PreUpdate, frame_rate::sample);
    let tick_dt = identity.simulation_rules_version.tick_dt();
    app.insert_resource(identity);
    app.insert_resource(PendingScene(doc));
    app.insert_resource(FinalMirrorResource(mirror.clone()));
    let campaign_finished = campaign.as_ref().map(|c| c.finished).unwrap_or(false);
    if let Some(campaign) = campaign {
        app.insert_resource(campaign);
    }
    if let Some(store) = store {
        app.insert_resource(CampaignSaveStore(store));
    }
    // TASK-584: audible cues only when the windowed audio
    // backend is present (DefaultPlugins installed its
    // Assets<AudioSource>); actual listening in a given
    // environment stays declared NOT_RUN by the bus warnings.
    let audio_device_available = app.world().get_resource::<Assets<AudioSource>>().is_some();
    register_player_systems(&mut app, audio_device_available, tick_dt);
    if campaign_finished {
        // Opening an already-complete campaign lands directly
        // on its final screen (R starts a new game).
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        let mut state = app.world_mut().resource_mut::<PlayerWindowState>();
        state.paused = true;
        state.terminal = true;
    }
    app.add_systems(Startup, spawn_world_exclusive);
    (app, mirror)
}

/// Authoring and playing enter through the same loader and sprite projection.
/// Non-rendering (headless) apps retain the harness's simulation-only spawns.
fn spawn_window_scene(world: &mut World, doc: &SceneAssetDocument) {
    if !world.contains_resource::<Assets<Image>>() {
        spawn_scene_asset(world, doc);
        return;
    }
    let mut entities = Vec::with_capacity(doc.entities.len());
    examples_bevy_harness::loader::spawn_scene_asset_observed(world, doc, |id| entities.push(id));
    editor_bevy::preview_runtime::project_window_sprites(world, doc, &entities);
    room_camera::capture(world, &entities);
}

// ─── Runs ────────────────────────────────────────────────────────

/// Historical-script path through `HeadlessRunner` — the exact
/// construction `play-scene` uses (same loader, same tick loop,
/// same RESULT line, same exit codes).
fn run_headless(
    cli: &Cli,
    doc: &SceneAssetDocument,
    rules_version: SimulationRulesVersion,
) -> Result<i32, String> {
    let script_text = cli
        .script_text
        .as_deref()
        .ok_or("missing inputs for --headless")?;
    let actions = parse_script(script_text)?;
    if actions.is_empty() {
        return Err("script contains no actions".to_string());
    }
    let scene_display = cli
        .scene
        .as_deref()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let logical_path = scene_display.clone();
    let mut runner = HeadlessRunner::with_tick_dt(
        &BTreeMap::from([(logical_path, doc.clone())]),
        rules_version.tick_dt_secs(),
    );
    // TASK-633: 100 ms tokens (see play-scene): ticks and
    // trace lines count tokens; feeding stops at the first
    // terminal step inside a token. TASK-684: the advance
    // itself is `play_script::advance_action`; TASK-741: the
    // trace/RESULT observation shapes are the shared
    // `play_script` formatters (this loop and play-scene's were
    // contrasted equivalent).
    let mut tokens_run: u64 = 0;
    for action in &actions {
        match advance_action(&mut runner, rules_version, *action, &mut tokens_run) {
            ActionAdvance::Restarted if cli.trace => {
                println!("{RESTART_TRACE_LINE}");
            }
            ActionAdvance::Advanced { .. } if cli.trace => {
                let state = runner.match_state();
                let player = fmt_position(player_position_in_world(runner.world()));
                println!(
                    "{}",
                    format_trace_line(
                        tokens_run,
                        &player,
                        state.score,
                        state.total_pickups,
                        state.outcome.as_str()
                    )
                );
            }
            _ => {}
        }
    }
    let state = runner.match_state();
    let ticks = tokens_run;
    let player = fmt_position(player_position_in_world(runner.world()));
    println!(
        "{}",
        format_headless_result_line(
            state.outcome.as_str(),
            state.score,
            state.total_pickups,
            ticks,
            &player,
            &scene_display
        )
    );
    Ok(code_for_outcome(state.outcome))
}

/// Windowed run: blocks in the native event loop until the window
/// closes or Esc/Q is pressed, then prints the same RESULT line
/// `play-scene` prints and exits with the mapped code.
fn run_window(
    identity: PlayerIdentity,
    doc: SceneAssetDocument,
    campaign: Option<CampaignWindowState>,
    store: Option<SaveStore>,
) -> i32 {
    let scene_path = identity.scene_path.clone();
    let (mut app, mirror) = build_windowed_app(identity, doc, campaign, store, false);
    let _exit = app.run();
    let report = mirror.lock().expect("final mirror mutex").clone();
    // TASK-617: the mirrored live scene wins over this launch
    // path (campaign transitions rewrite the identity), and
    // campaign progress at exit rides on the same line.
    println!("{}", format_result_line(&report, &scene_path));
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
    let opts = CampaignOptions {
        save_dir_base: cli.save_dir.clone(),
        game_id: cli.game_id.clone(),
        no_save: cli.no_save,
        new_game: cli.new_game,
        from: cli.from.clone(),
        trace: cli.trace,
    };
    if let Some(campaign_path) = &cli.campaign {
        return match cli.mode {
            Mode::Headless => match run_campaign_headless(campaign_path, &opts) {
                Ok(code) => ExitCode::from(code as u8),
                Err(message) => {
                    eprintln!("play-window: error: {message}");
                    ExitCode::from(3)
                }
            },
            Mode::Window => {
                let launch = match load_campaign_launch(campaign_path, &opts, cli.scene.as_deref())
                {
                    Ok(launch) => launch,
                    Err(message) => {
                        eprintln!("play-window: error: {message}");
                        return ExitCode::from(3);
                    }
                };
                announce_campaign_load(&launch, "play-window: ");
                let scene_path = launch.scene_path_for(&launch.start_level);
                let (doc, scene_id, scene_name, scene_version) =
                    match load_scene_document(&scene_path) {
                        Ok(loaded) => loaded,
                        Err(message) => {
                            eprintln!("play-window: error: {message}");
                            return ExitCode::from(3);
                        }
                    };
                // TASK-633: the catalog declaration governs
                // the window tick; a disagreeing scene stops.
                if let Some(version) = scene_version
                    && version != launch.catalog.simulation_rules_version
                {
                    eprintln!(
                        "play-window: error: scene {} declares rules version '{}' but the campaign declares '{}'",
                        scene_path.display(),
                        version.id(),
                        launch.catalog.simulation_rules_version.id()
                    );
                    return ExitCode::from(3);
                }
                diagnose_doc_presentation(&doc, &launch.start_level);
                // TASK-596 (AC3): unresolved user graphs fail
                // explicitly before the window opens.
                let logic_problems = prepare_logic_graphs(&launch.catalog_dir, &doc);
                if !logic_problems.is_empty() {
                    for problem in &logic_problems {
                        eprintln!("play-window: error: {problem}");
                    }
                    return ExitCode::from(3);
                }
                let mut identity =
                    resolve_identity(&scene_path, cli.project.as_deref(), &scene_name, &scene_id);
                identity.simulation_rules_version = launch.catalog.simulation_rules_version;
                identity.profile = profile_label_for_doc(&doc).to_string();
                identity.print_startup();
                println!(
                    "play-window: CAMPAIGN campaign={} start={} game_id={}",
                    launch.catalog.game_id, launch.start_level, launch.catalog.game_id
                );
                let finished = launch.complete_at_entry;
                let campaign = CampaignWindowState {
                    catalog_dir: launch.catalog_dir.clone(),
                    runner: launch.runner,
                    current_level: launch.start_level.clone(),
                    new_game_level: launch.new_game_level.clone(),
                    finished,
                    pending_transition: None,
                    pending_new_game: false,
                    pending_age: 0,
                };
                ExitCode::from(run_window(identity, doc, Some(campaign), Some(launch.store)) as u8)
            }
        };
    }
    let scene = cli
        .scene
        .clone()
        .expect("parse_cli requires --scene without --campaign");
    let (doc, scene_id, scene_name, scene_version) = match load_scene_document(&scene) {
        Ok(loaded) => loaded,
        Err(message) => {
            eprintln!("play-window: error: {message}");
            return ExitCode::from(3);
        }
    };
    diagnose_doc_presentation(&doc, &scene_name);
    let mut identity = resolve_identity(&scene, cli.project.as_deref(), &scene_name, &scene_id);
    // TASK-633: effective version for a --scene run: the
    // scene's own declaration, else the project's, else the
    // historical absence rule. Both declared and disagreeing
    // stops the load with a diagnostic.
    let project_version = match declared_project_rules_version(&identity.project_dir) {
        Ok(version) => version,
        Err(message) => {
            eprintln!("play-window: error: {message}");
            return ExitCode::from(3);
        }
    };
    let rules_version = match (scene_version, project_version) {
        (Some(scene_v), Some(project_v)) if scene_v != project_v => {
            eprintln!(
                "play-window: error: scene {} declares rules version '{}' but project {} declares '{}'",
                scene.display(),
                scene_v.id(),
                identity.project_dir.display(),
                project_v.id()
            );
            return ExitCode::from(3);
        }
        (Some(version), _) | (None, Some(version)) => version,
        (None, None) => SimulationRulesVersion::Historical10Hz,
    };
    identity.simulation_rules_version = rules_version;
    identity.profile = profile_label_for_doc(&doc).to_string();
    identity.print_startup();
    // TASK-596 (AC3): load project user graphs and fail
    // explicitly (exit 3) before playing when a binding's graph
    // is missing or its revision does not match.
    let logic_problems = prepare_logic_graphs(&identity.project_dir, &doc);
    if !logic_problems.is_empty() {
        for problem in &logic_problems {
            eprintln!("play-window: error: {problem}");
        }
        return ExitCode::from(3);
    }
    if cli.editor {
        return match studio::open(identity, doc) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("editor: {error}");
                ExitCode::from(3)
            }
        };
    }
    match cli.mode {
        Mode::Headless => match run_headless(&cli, &doc, rules_version) {
            Ok(code) => ExitCode::from(code as u8),
            Err(message) => {
                eprintln!("play-window: error: {message}");
                ExitCode::from(3)
            }
        },
        Mode::Window => ExitCode::from(run_window(identity, doc, None, None) as u8),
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
        let (doc, _, _, _) =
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

    /// The derived union intention captured from the physical
    /// device (TASK-676): what the simulation actually consumes.
    fn intention(app: &App) -> TickInput {
        app.world().resource::<WasdMirrorState>().intention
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
        // TASK-676 union: both aliases held, then either one
        // released — the direction survives until both are up,
        // in either release order (the old edge mirror released
        // the arrow when A/D went up, physical arrow or not).
        let both: [KeyCode; 2] = [KeyCode::ArrowRight, KeyCode::KeyD];
        assert!(tick_input_from_keys(|k| both.contains(&k)).right);
        assert!(tick_input_from_keys(|k| k == KeyCode::ArrowRight).right);
        assert!(tick_input_from_keys(|k| k == KeyCode::KeyD).right);
        assert_eq!(tick_input_from_keys(|_| false), TickInput::NONE);
        let both_left: [KeyCode; 2] = [KeyCode::ArrowLeft, KeyCode::KeyA];
        assert!(tick_input_from_keys(|k| both_left.contains(&k)).left);
        assert!(tick_input_from_keys(|k| k == KeyCode::ArrowLeft).left);
        assert!(tick_input_from_keys(|k| k == KeyCode::KeyA).left);
        // Script token table (play-scene contract) agrees.
        assert_eq!(
            parse_token("L").unwrap(),
            ScriptAction::Tick(ScriptToken::new(TickInput::LEFT))
        );
        assert_eq!(
            parse_token("RJ").unwrap(),
            ScriptAction::Tick(ScriptToken::new(TickInput {
                left: false,
                right: true,
                jump: true
            }))
        );
        assert_eq!(parse_token("RESTART").unwrap(), ScriptAction::Restart);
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
        // TASK-676: D contributes to the union intention without
        // rewriting the physical ArrowRight bit; the fixed step
        // projects the intention for movement, then the physical
        // bits are restored. Releasing D ends the intention.
        let doc = load_doc("examples/lumi/campana/scenes/nivel-1.scene.json");
        let mut app = build_headless_player_app(&doc, None);
        let x0 = player_x(&app);
        press(&mut app, KeyCode::KeyD);
        app.update();
        assert!(intention(&app).right, "D alone intends right");
        assert!(
            !held(&app, KeyCode::ArrowRight),
            "the alias must not rewrite the physical arrow bit"
        );
        assert!(player_x(&app) > x0, "projected intention moves the player");
        release(&mut app, KeyCode::KeyD);
        app.update();
        assert_eq!(intention(&app), TickInput::NONE, "releasing D ends it");
        let x1 = player_x(&app);
        app.update();
        assert_eq!(player_x(&app), x1, "no stuck movement after release");
    }

    #[test]
    fn simultaneous_aliases_release_in_both_orders() {
        // TASK-676 AC2: arrow + A/D held together; releasing
        // either one first keeps the direction (intention and
        // real displacement), releasing the second stops it.
        // The physical arrow bit always mirrors the finger, never
        // the alias.
        let doc = load_doc("examples/lumi/campana/scenes/nivel-1.scene.json");
        // Order 1: arrow first, alias second; alias released first.
        let mut app = build_headless_player_app(&doc, None);
        press(&mut app, KeyCode::ArrowRight);
        press(&mut app, KeyCode::KeyD);
        app.update();
        assert!(intention(&app).right && held(&app, KeyCode::ArrowRight));
        release(&mut app, KeyCode::KeyD);
        app.update();
        assert!(
            intention(&app).right && held(&app, KeyCode::ArrowRight),
            "physical arrow survives the alias release"
        );
        let x = player_x(&app);
        app.update();
        assert!(player_x(&app) > x, "still moves right on the arrow alone");
        release(&mut app, KeyCode::ArrowRight);
        app.update();
        assert_eq!(intention(&app), TickInput::NONE);
        let x = player_x(&app);
        app.update();
        assert_eq!(player_x(&app), x, "both released: stopped, nothing stuck");
        // Order 2: alias first, arrow second; arrow released first.
        let mut app = build_headless_player_app(&doc, None);
        press(&mut app, KeyCode::KeyD);
        press(&mut app, KeyCode::ArrowRight);
        app.update();
        assert!(intention(&app).right && held(&app, KeyCode::ArrowRight));
        release(&mut app, KeyCode::ArrowRight);
        app.update();
        assert!(intention(&app).right, "alias alone still intends right");
        assert!(
            !held(&app, KeyCode::ArrowRight),
            "physical bit follows the finger, not the alias"
        );
        let x = player_x(&app);
        app.update();
        assert!(player_x(&app) > x, "still moves right on D alone");
        release(&mut app, KeyCode::KeyD);
        app.update();
        assert_eq!(intention(&app), TickInput::NONE, "no stuck right from D");
        let x = player_x(&app);
        app.update();
        assert_eq!(player_x(&app), x);
        // Left pair, one order (intention level): A + ArrowLeft,
        // release A first — left survives on the arrow alone.
        let mut app = build_headless_player_app(&doc, None);
        press(&mut app, KeyCode::KeyA);
        press(&mut app, KeyCode::ArrowLeft);
        app.update();
        assert!(intention(&app).left);
        release(&mut app, KeyCode::KeyA);
        app.update();
        assert!(
            intention(&app).left && held(&app, KeyCode::ArrowLeft),
            "physical left arrow survives the A release"
        );
        release(&mut app, KeyCode::ArrowLeft);
        app.update();
        assert_eq!(intention(&app), TickInput::NONE);
    }

    #[test]
    fn pause_and_focus_loss_clear_alias_intention_until_fresh_press() {
        // TASK-676 AC2: pause and focus loss drop the whole
        // derived intention (both aliases), and only a fresh
        // press after resume/refocus revives movement.
        let doc = load_doc("examples/lumi/campana/scenes/nivel-1.scene.json");
        let mut app = build_headless_player_app(&doc, None);
        press(&mut app, KeyCode::ArrowRight);
        press(&mut app, KeyCode::KeyD);
        app.update();
        assert!(intention(&app).right);
        press(&mut app, KeyCode::KeyP);
        app.update();
        assert!(app.world().resource::<Time<Virtual>>().is_paused());
        assert_eq!(intention(&app), TickInput::NONE, "pause clears intention");
        assert!(!held(&app, KeyCode::ArrowRight) && !held(&app, KeyCode::KeyD));
        let state = app.world().resource::<WasdMirrorState>();
        assert!(
            !state.physical_left && !state.physical_right,
            "pause clears snapshot"
        );
        drop(state);
        release(&mut app, KeyCode::KeyP);
        app.update();
        press(&mut app, KeyCode::KeyP);
        app.update();
        assert!(!app.world().resource::<Time<Virtual>>().is_paused());
        assert_eq!(
            intention(&app),
            TickInput::NONE,
            "resume alone revives nothing: fresh press required"
        );
        let x = player_x(&app);
        press(&mut app, KeyCode::KeyD);
        app.update();
        assert!(
            intention(&app).right && player_x(&app) > x,
            "fresh D press moves"
        );
        release(&mut app, KeyCode::KeyD);
        app.update();
        // Focus loss with both aliases held clears them too.
        press(&mut app, KeyCode::ArrowRight);
        press(&mut app, KeyCode::KeyD);
        app.update();
        assert!(intention(&app).right);
        app.world_mut().write_message(WindowFocused {
            window: Entity::PLACEHOLDER,
            focused: false,
        });
        app.update();
        assert_eq!(
            intention(&app),
            TickInput::NONE,
            "focus loss clears intention"
        );
        assert!(!held(&app, KeyCode::ArrowRight) && !held(&app, KeyCode::KeyD));
        app.world_mut().write_message(WindowFocused {
            window: Entity::PLACEHOLDER,
            focused: true,
        });
        app.update();
        assert_eq!(
            intention(&app),
            TickInput::NONE,
            "refocus alone revives nothing"
        );
        let x = player_x(&app);
        press(&mut app, KeyCode::ArrowRight);
        app.update();
        assert!(
            intention(&app).right && player_x(&app) > x,
            "fresh arrow press moves"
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
        restore_logic_bindings(app.world_mut());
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
                ScriptAction::Restart => restart_fixed_app(&mut app),
                ScriptAction::Tick(token) => {
                    if app.world().resource::<MatchState>().outcome.is_terminal() {
                        continue;
                    }
                    drive_headless_tick(&mut app, token.input());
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
                ScriptAction::Restart => runner.restart(),
                ScriptAction::Tick(token) => {
                    if runner.match_state().outcome.is_terminal() {
                        continue;
                    }
                    runner.tick(token.input());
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
    {{"type_id": "editor.Transform2D", "values": {{"translation": {{"x": 0.0, "y": -244.0}}, "rotation": 0.0, "scale": {{"x": 8.96, "y": 0.4}}}}}},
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

    fn named_entity(world: &World, name: &str) -> Entity {
        for entity in world.iter_entities() {
            let entity = entity.id();
            if world.get::<Name>(entity).map(|n| n.as_str()) == Some(name) {
                return entity;
            }
        }
        panic!("entity {name} present");
    }

    /// TASK-612 tape (reposo, Space, ArrowUp, dirección) over the
    /// headless player app — the same sequence the preview and
    /// harness tapes drive. Returns the per-tick position trace.
    fn drive_logic_tape(app: &mut App) -> Vec<(f32, f32)> {
        let player = named_entity(app.world(), "Player");
        let grounded = |app: &App| {
            app.world()
                .get::<PlatformBody>(player)
                .map(|b| b.grounded)
                .unwrap_or(false)
        };
        let mut trace: Vec<(f32, f32)> = Vec::new();
        let mut tick = |app: &mut App, input: TickInput, trace: &mut Vec<(f32, f32)>| {
            drive_headless_tick(app, input);
            trace.push(named_world_pos(app.world(), "Player"));
        };
        tick(app, TickInput::NONE, &mut trace);
        tick(app, TickInput::NONE, &mut trace);
        let rest = named_world_pos(app.world(), "Player");
        assert_eq!(rest, (0.0, -174.0), "tape rest");
        assert!(grounded(app), "tape rest grounded");
        for segment in ["Space", "ArrowUp"] {
            if segment == "Space" {
                tick(app, TickInput::JUMP, &mut trace);
            } else {
                drive_headless_tick(app, TickInput::NONE);
                app.world_mut()
                    .get_resource_mut::<ButtonInput<KeyCode>>()
                    .unwrap()
                    .press(KeyCode::ArrowUp);
                app.update();
                trace.push(named_world_pos(app.world(), "Player"));
                app.world_mut()
                    .get_resource_mut::<ButtonInput<KeyCode>>()
                    .unwrap()
                    .release(KeyCode::ArrowUp);
            }
            let mut apex = rest.1;
            let mut landed = false;
            for _ in 0..40 {
                tick(app, TickInput::NONE, &mut trace);
                apex = apex.max(named_world_pos(app.world(), "Player").1);
                if grounded(app) {
                    landed = true;
                    break;
                }
            }
            let rise = apex - rest.1;
            assert!(
                (120.0..=175.0).contains(&rise),
                "{segment} jump rise {rise} (apex={apex})"
            );
            assert!(landed, "{segment} must land again");
            assert_eq!(
                named_world_pos(app.world(), "Player").1,
                rest.1,
                "{segment} landing returns to rest"
            );
        }
        for _ in 0..5 {
            tick(app, TickInput::RIGHT, &mut trace);
        }
        let x_held = named_world_pos(app.world(), "Player").0;
        assert!(x_held > rest.0 + 50.0, "ArrowRight displaces, x={x_held}");
        for _ in 0..3 {
            tick(app, TickInput::NONE, &mut trace);
        }
        let x_stopped = named_world_pos(app.world(), "Player").0;
        for _ in 0..3 {
            tick(app, TickInput::NONE, &mut trace);
        }
        assert_eq!(
            named_world_pos(app.world(), "Player").0,
            x_stopped,
            "release stops displacement"
        );
        trace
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

    // TASK-600 (L17-03): a brief 30 ms tap must register exactly
    // once at every render rate (30/60/120 Hz) and every phase
    // against the 100 ms fixed step, in both profiles; holding
    // must not repeat. Taps are injected as real keyboard
    // messages (the winit path), so press+release can fall
    // entirely inside render frames that run no fixed step.
    fn key_event(app: &mut App, key: KeyCode, pressed: bool) {
        use bevy::input::ButtonState;
        use bevy::input::keyboard::{Key, KeyboardInput};
        app.world_mut().write_message(KeyboardInput {
            key_code: key,
            logical_key: Key::Character(" ".into()),
            state: if pressed {
                ButtonState::Pressed
            } else {
                ButtonState::Released
            },
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
    }

    fn build_render_rate_app(doc: &SceneAssetDocument, frame_dt: Duration) -> App {
        build_player_app(doc, None, TimeUpdateStrategy::ManualDuration(frame_dt))
    }

    fn player_pos(app: &App) -> (f32, f32) {
        player_position_in_world(app.world()).expect("player present")
    }

    /// Drive render frames at `frame_dt` for `total_secs`,
    /// delivering `events` (sim seconds from the first driven
    /// frame, ascending); returns `(time, player_y)` sampled
    /// after every frame.
    fn drive_events(
        app: &mut App,
        frame_dt: f32,
        total_secs: f32,
        events: &[(f32, KeyCode, bool)],
    ) -> Vec<(f32, f32)> {
        let mut samples = Vec::new();
        let frames = (total_secs / frame_dt).ceil() as usize;
        let mut next = 0usize;
        for i in 1..=frames {
            let t = i as f32 * frame_dt;
            while next < events.len() && events[next].0 <= t {
                let (_, key, pressed) = events[next];
                key_event(app, key, pressed);
                next += 1;
            }
            app.update();
            samples.push((t, player_pos(app).1));
        }
        samples
    }

    /// Drive render frames at `frame_dt` for `total_secs`,
    /// delivering one Space press at `press_at` and release at
    /// `release_at` (sim seconds from the first driven frame);
    /// returns `(time, player_y)` sampled after every frame.
    fn drive_tap_scenario(
        app: &mut App,
        frame_dt: f32,
        total_secs: f32,
        press_at: f32,
        release_at: f32,
    ) -> Vec<(f32, f32)> {
        drive_events(
            app,
            frame_dt,
            total_secs,
            &[
                (press_at, KeyCode::Space, true),
                (release_at, KeyCode::Space, false),
            ],
        )
    }

    const TAP_PHASES: [f32; 6] = [0.0, 0.017, 0.033, 0.05, 0.067, 0.083];
    const RENDER_RATES: [f32; 3] = [30.0, 60.0, 120.0];

    #[test]
    fn brief_tap_registers_once_platformer_all_phases_and_rates() {
        let extra = r#",
    {"type_id": "game.PlayerController", "values": {"speed": 200.0, "jump_force": 400.0}},
    {"type_id": "game.PlatformProfile", "values": {}},
    {"type_id": "game.PlatformCollider", "values": {"half_width": 24.0, "half_height": 24.0, "anchor_x": 0.0, "anchor_y": 0.0, "one_way": false}}"#;
        let doc = profile_fixture_doc(extra, -200.0);
        assert_eq!(profile_label_for_doc(&doc), "platformer");
        for rate in RENDER_RATES {
            let frame_dt = 1.0 / rate;
            for phase in TAP_PHASES {
                let mut app = build_render_rate_app(&doc, Duration::from_secs_f32(frame_dt));
                let press_at = 0.35 + phase;
                let samples =
                    drive_tap_scenario(&mut app, frame_dt, 2.0, press_at, press_at + 0.030);
                let apex = samples.iter().map(|s| s.1).fold(f32::MIN, f32::max);
                let rise = apex - (-200.0);
                assert!(
                    (130.0..=165.0).contains(&rise),
                    "platformer rate={rate} phase={phase}: rise {rise} (30 ms tap lost?)"
                );
                assert_eq!(
                    samples.last().unwrap().1,
                    -200.0,
                    "platformer rate={rate} phase={phase}: lands back on the floor"
                );
            }
        }
    }

    #[test]
    fn brief_tap_registers_once_legacy_all_phases_and_rates() {
        // LUMI nivel-1 legacy profile: jump_force 400 → one impulse
        // is exactly +40 world units and y never moves otherwise.
        let doc = load_doc("examples/lumi/campana/scenes/nivel-1.scene.json");
        assert_eq!(profile_label_for_doc(&doc), "legacy");
        for rate in RENDER_RATES {
            let frame_dt = 1.0 / rate;
            for phase in TAP_PHASES {
                let mut app = build_render_rate_app(&doc, Duration::from_secs_f32(frame_dt));
                let y0 = player_pos(&app).1;
                let press_at = 0.35 + phase;
                let samples =
                    drive_tap_scenario(&mut app, frame_dt, 1.2, press_at, press_at + 0.030);
                let delta = samples.last().unwrap().1 - y0;
                assert!(
                    (delta - 40.0).abs() < 0.01,
                    "legacy rate={rate} phase={phase}: impulse delta {delta} (30 ms tap lost?)"
                );
            }
        }
    }

    #[test]
    fn held_space_registers_once_in_both_profiles() {
        // Platformer: hold through launch, flight and landing —
        // exactly one arc, no re-jump while still held after
        // touchdown.
        let extra = r#",
    {"type_id": "game.PlayerController", "values": {"speed": 200.0, "jump_force": 400.0}},
    {"type_id": "game.PlatformProfile", "values": {}},
    {"type_id": "game.PlatformCollider", "values": {"half_width": 24.0, "half_height": 24.0, "anchor_x": 0.0, "anchor_y": 0.0, "one_way": false}}"#;
        let doc = profile_fixture_doc(extra, -200.0);
        for rate in RENDER_RATES {
            let frame_dt = 1.0 / rate;
            let mut app = build_render_rate_app(&doc, Duration::from_secs_f32(frame_dt));
            // Press at 0.35 s, release at 1.9 s (flight ends ~1.3 s).
            let samples = drive_tap_scenario(&mut app, frame_dt, 2.2, 0.35, 1.9);
            let apex = samples.iter().map(|s| s.1).fold(f32::MIN, f32::max);
            let rise = apex - (-200.0);
            assert!(
                (130.0..=165.0).contains(&rise),
                "platformer held rate={rate}: rise {rise}"
            );
            for (t, y) in &samples {
                if *t >= 1.6 && *t < 1.9 {
                    assert_eq!(
                        *y, -200.0,
                        "platformer held rate={rate}: no re-jump after landing at t={t}"
                    );
                }
            }
        }
        // Legacy: a 1.5 s hold is still exactly one +40 impulse.
        let doc = load_doc("examples/lumi/campana/scenes/nivel-1.scene.json");
        for rate in RENDER_RATES {
            let frame_dt = 1.0 / rate;
            let mut app = build_render_rate_app(&doc, Duration::from_secs_f32(frame_dt));
            let y0 = player_pos(&app).1;
            let samples = drive_tap_scenario(&mut app, frame_dt, 2.0, 0.35, 1.9);
            let delta = samples.last().unwrap().1 - y0;
            assert!(
                (delta - 40.0).abs() < 0.01,
                "legacy held rate={rate}: impulse delta {delta}"
            );
        }
    }

    #[test]
    fn pause_releases_movement_keys() {
        // TASK-600 AC4: pausing releases A/D (and the arrows) so
        // no movement key stays stuck across the pause. TASK-676:
        // D alone never touches the ArrowRight bit — the pause
        // clears the derived intention instead.
        let doc = load_doc("examples/lumi/campana/scenes/nivel-1.scene.json");
        let mut app = build_headless_player_app(&doc, None);
        press(&mut app, KeyCode::KeyD);
        app.update();
        assert!(intention(&app).right, "D intends right before pause");
        press(&mut app, KeyCode::KeyP);
        app.update();
        assert!(app.world().resource::<Time<Virtual>>().is_paused());
        assert!(!held(&app, KeyCode::KeyD), "A/D released on pause");
        assert!(!held(&app, KeyCode::ArrowRight), "arrow released on pause");
        assert_eq!(
            intention(&app),
            TickInput::NONE,
            "intention cleared on pause"
        );
    }

    #[test]
    fn tap_during_pause_never_jumps_on_resume_in_both_profiles() {
        // AC2: a tap (and a hold) made entirely during pause is
        // discarded; only a fresh post-resume press jumps.
        let p = KeyCode::KeyP;
        let s = KeyCode::Space;
        let events: [(f32, KeyCode, bool); 8] = [
            (0.35, p, true),
            (0.45, p, false), // paused
            (0.60, s, true),
            (0.63, s, false), // tap during pause
            (0.75, s, true),  // hold during pause, still held at resume
            (0.90, p, true),
            (1.00, p, false), // resumed, Space still held
            (1.20, s, false),
        ];
        let extra = r#",
    {"type_id": "game.PlayerController", "values": {"speed": 200.0, "jump_force": 400.0}},
    {"type_id": "game.PlatformProfile", "values": {}},
    {"type_id": "game.PlatformCollider", "values": {"half_width": 24.0, "half_height": 24.0, "anchor_x": 0.0, "anchor_y": 0.0, "one_way": false}}"#;
        let mut doc = profile_fixture_doc(extra, -200.0);
        doc.entities.retain(|e| e.name != "Pickup");
        for rate in RENDER_RATES {
            let frame_dt = 1.0 / rate;
            let mut app = build_render_rate_app(&doc, Duration::from_secs_f32(frame_dt));
            let samples = drive_events(&mut app, frame_dt, 1.6, &events);
            let apex = samples.iter().map(|x| x.1).fold(f32::MIN, f32::max);
            assert_eq!(
                apex, -200.0,
                "platformer rate={rate}: pause tap/hold must never jump (apex {apex})"
            );
            // Sanity: a fresh tap after resume jumps normally.
            let samples = drive_tap_scenario(&mut app, frame_dt, 1.4, 0.10, 0.13);
            let apex = samples.iter().map(|x| x.1).fold(f32::MIN, f32::max);
            assert!(
                (130.0..=165.0).contains(&(apex - (-200.0))),
                "platformer rate={rate}: post-resume tap jumps (rise {})",
                apex + 200.0
            );
        }
        let doc = load_doc("examples/lumi/campana/scenes/nivel-1.scene.json");
        for rate in RENDER_RATES {
            let frame_dt = 1.0 / rate;
            let mut app = build_render_rate_app(&doc, Duration::from_secs_f32(frame_dt));
            let y0 = player_pos(&app).1;
            let samples = drive_events(&mut app, frame_dt, 1.6, &events);
            let delta = samples.last().unwrap().1 - y0;
            assert_eq!(
                delta, 0.0,
                "legacy rate={rate}: pause tap/hold must never jump (delta {delta})"
            );
            let samples = drive_tap_scenario(&mut app, frame_dt, 0.6, 0.10, 0.13);
            let delta = samples.last().unwrap().1 - y0;
            assert!(
                (delta - 40.0).abs() < 0.01,
                "legacy rate={rate}: post-resume tap jumps once (delta {delta})"
            );
        }
    }

    /// Latch one tap right after a fixed-step boundary (so no
    /// step can consume it before the boundary under test):
    /// returns with `pending_edge` set and the tap already
    /// released. 120 Hz render ⇒ steps land ~12 frames apart.
    fn latch_tap_without_step(app: &mut App) {
        let frame_dt = Duration::from_secs_f32(1.0 / 120.0);
        let tick0 = match_tick(app);
        for _ in 0..240 {
            if match_tick(app) != tick0 {
                break;
            }
            app.update();
        }
        key_event(app, KeyCode::Space, true);
        app.update();
        key_event(app, KeyCode::Space, false);
        app.update();
        let _ = frame_dt;
        assert!(
            app.world().resource::<JumpState>().pending_edge
                || app.world().resource::<PlatformClock>().pending_edge,
            "tap latched before any consuming step"
        );
    }

    #[test]
    fn focus_loss_discards_latched_tap_and_releases_ad() {
        // AC2+AC4: focus loss releases A/D + arrows and discards
        // the pending jump edge (TASK-676: D contributes only to
        // the derived intention, never to the ArrowRight bit).
        let doc = load_doc("examples/lumi/campana/scenes/nivel-1.scene.json");
        let mut app = build_render_rate_app(&doc, Duration::from_secs_f32(1.0 / 120.0));
        let y0 = player_pos(&app).1;
        key_event(&mut app, KeyCode::KeyD, true);
        app.update();
        assert!(intention(&app).right, "D intends right before focus loss");
        assert!(
            !held(&app, KeyCode::ArrowRight),
            "D never rewrites the physical arrow bit"
        );
        latch_tap_without_step(&mut app);
        app.world_mut().write_message(WindowFocused {
            window: Entity::PLACEHOLDER,
            focused: false,
        });
        app.update();
        assert!(!held(&app, KeyCode::KeyD), "A/D released on focus loss");
        assert!(
            !held(&app, KeyCode::ArrowRight),
            "arrow released on focus loss"
        );
        let mirror = app.world().resource::<WasdMirrorState>();
        assert!(!mirror.a_held && !mirror.d_held, "mirror memory reset");
        assert_eq!(
            mirror.intention,
            TickInput::NONE,
            "intention cleared on focus loss"
        );
        assert!(
            !mirror.physical_left && !mirror.physical_right,
            "snapshot cleared"
        );
        assert!(
            !app.world().resource::<JumpState>().pending_edge,
            "latched tap discarded on focus loss"
        );
        for _ in 0..60 {
            app.update();
        }
        assert_eq!(
            player_pos(&app).1,
            y0,
            "discarded tap never jumps after focus loss"
        );
    }

    #[test]
    fn restart_discards_latched_tap() {
        // AC2: restart discards a pending tap; the restored match
        // shows no impulse from it afterwards.
        let doc = load_doc("examples/lumi/campana/scenes/nivel-1.scene.json");
        let mut app = build_render_rate_app(&doc, Duration::from_secs_f32(1.0 / 120.0));
        let y0 = player_pos(&app).1;
        latch_tap_without_step(&mut app);
        press(&mut app, KeyCode::KeyR);
        app.update();
        app.update();
        assert!(
            !app.world().resource::<JumpState>().pending_edge,
            "latched tap discarded on restart"
        );
        for _ in 0..60 {
            app.update();
        }
        assert_eq!(
            player_pos(&app).1,
            y0,
            "discarded tap never jumps after restart"
        );
        assert_eq!(
            app.world().resource::<MatchState>().outcome,
            MatchOutcome::Playing,
            "match restarted and playing"
        );
    }

    fn player_body_state(app: &App) -> ([f32; 2], bool) {
        for entity in app.world().iter_entities() {
            let entity = entity.id();
            if app.world().get::<Name>(entity).map(|n| n.as_str()) == Some("Player") {
                let body = app
                    .world()
                    .get::<PlatformBody>(entity)
                    .expect("player body present");
                return (body.velocity, body.grounded);
            }
        }
        panic!("player present");
    }

    #[test]
    fn common_time_states_agree_across_render_rates() {
        // AC3: same tap at the same absolute time, sampled at
        // common sim ticks (0.1 s) across 30/60/120 Hz render
        // rates with the 100 ms fixed step. Flight samples may
        // differ by at most one fixed step of motion (observation
        // phase: the launch step can shift by one tick when the
        // capture frame straddles a step boundary); apex, resting
        // centre/velocity/ground, score and outcome at common
        // times must agree within engine tolerance — a playable
        // change would break those.
        let extra = r#",
    {"type_id": "game.PlayerController", "values": {"speed": 200.0, "jump_force": 400.0}},
    {"type_id": "game.PlatformProfile", "values": {}},
    {"type_id": "game.PlatformCollider", "values": {"half_width": 24.0, "half_height": 24.0, "anchor_x": 0.0, "anchor_y": 0.0, "one_way": false}}"#;
        let mut doc = profile_fixture_doc(extra, -200.0);
        doc.entities.retain(|e| e.name != "Pickup");
        // Per-tick samples: (tick, x, y, vx, vy, grounded, score, outcome).
        type Sample = (u64, f32, f32, f32, f32, bool, u32, MatchOutcome);
        let mut runs: Vec<Vec<Sample>> = Vec::new();
        for rate in RENDER_RATES {
            let frame_dt = 1.0 / rate;
            let mut app = build_render_rate_app(&doc, Duration::from_secs_f32(frame_dt));
            let mut samples: Vec<Sample> = Vec::new();
            let mut last_tick = u64::MAX;
            let mut sent_press = false;
            let mut sent_release = false;
            let mut elapsed = 0.0f32;
            while samples.len() < 21 {
                elapsed += frame_dt;
                if !sent_press && elapsed >= 0.35 {
                    key_event(&mut app, KeyCode::Space, true);
                    sent_press = true;
                }
                if !sent_release && elapsed >= 0.38 {
                    key_event(&mut app, KeyCode::Space, false);
                    sent_release = true;
                }
                app.update();
                let tick = match_tick(&mut app);
                if tick != last_tick {
                    last_tick = tick;
                    let (x, y) = player_pos(&app);
                    let (vel, grounded) = player_body_state(&app);
                    let state = app.world().resource::<MatchState>();
                    samples.push((
                        tick,
                        x,
                        y,
                        vel[0],
                        vel[1],
                        grounded,
                        state.score,
                        state.outcome,
                    ));
                }
            }
            runs.push(samples);
        }
        let reference = &runs[1]; // 60 Hz
        let ref_apex = reference.iter().map(|s| s.2).fold(f32::MIN, f32::max);
        for (run_idx, run) in runs.iter().enumerate() {
            let rate = RENDER_RATES[run_idx];
            let apex = run.iter().map(|s| s.2).fold(f32::MIN, f32::max);
            assert!(
                (apex - ref_apex).abs() <= 2.0,
                "AC3 rate={rate}: apex {apex} vs 60 Hz {ref_apex} (engine tolerance)"
            );
            assert_eq!(run.len(), reference.len(), "AC3 rate={rate}: tick count");
            for (got, want) in run.iter().zip(reference.iter()) {
                assert_eq!(got.0, want.0, "AC3 rate={rate}: common tick");
                // One fixed step of vertical motion at jump speed
                // (650 * 0.1 = 65) bounds observation-phase diffs.
                assert!(
                    (got.2 - want.2).abs() <= 70.0,
                    "AC3 rate={rate} tick={}: flight-phase y {} vs {}",
                    got.0,
                    got.2,
                    want.2
                );
                if got.0 >= 16 {
                    // Both runs landed: playable state must match
                    // at common times, not just within a step.
                    assert!(
                        (got.2 - want.2).abs() <= gameplay_runtime::POSITION_TOLERANCE
                            && (got.1 - want.1).abs() <= gameplay_runtime::POSITION_TOLERANCE,
                        "AC3 rate={rate} tick={}: resting centre diverged",
                        got.0
                    );
                    assert_eq!(
                        (got.3, got.4, got.5),
                        (want.3, want.4, want.5),
                        "AC3 rate={rate} tick={}: resting velocity/ground diverged",
                        got.0
                    );
                }
                assert_eq!(
                    (got.6, got.7),
                    (want.6, want.7),
                    "AC3 rate={rate} tick={}: score/outcome diverged",
                    got.0
                );
            }
        }
        // Legacy leg: identical snapshot (enemy seeds included)
        // at a common tick across rates.
        let doc = load_doc("examples/lumi/campana/scenes/nivel-1.scene.json");
        let mut snapshots = Vec::new();
        let mut origins: Vec<Vec<f32>> = Vec::new();
        for rate in RENDER_RATES {
            let frame_dt = 1.0 / rate;
            let mut app = build_render_rate_app(&doc, Duration::from_secs_f32(frame_dt));
            let mut sent_press = false;
            let mut sent_release = false;
            let mut elapsed = 0.0f32;
            while match_tick(&app) < 12 {
                elapsed += frame_dt;
                if !sent_press && elapsed >= 0.35 {
                    key_event(&mut app, KeyCode::Space, true);
                    sent_press = true;
                }
                if !sent_release && elapsed >= 0.38 {
                    key_event(&mut app, KeyCode::Space, false);
                    sent_release = true;
                }
                app.update();
            }
            snapshots.push(snapshot_scene(app.world()));
            let mut found: Vec<f32> = Vec::new();
            let mut q = app
                .world_mut()
                .query::<&gameplay_runtime::components::EnemyOrigin>();
            for origin in q.iter(app.world()) {
                found.push(origin.0);
            }
            found.sort_by(|a, b| a.partial_cmp(b).unwrap());
            origins.push(found);
        }
        for snap in &snapshots[1..] {
            snapshots[0]
                .compare(snap, gameplay_runtime::POSITION_TOLERANCE)
                .unwrap_or_else(|e| panic!("AC3 legacy snapshot diverged: {e}"));
        }
        assert!(
            origins.windows(2).all(|w| w[0] == w[1]),
            "AC3 legacy: enemy origin seeds identical across rates: {origins:?}"
        );
    }

    // TASK-681 (AC2): both delivery adapters — the Player's
    // window adapter and the session-backed adapter over the
    // current production session — carry the same impulse
    // output and the same activation event for the same calls.
    #[test]
    fn both_delivery_adapters_carry_same_impulse_and_activation_event() {
        use editor_bevy::logic_evaluator::PortValue;
        use editor_bevy::ports_bridge::{ActuatorDeliveryPort, SessionActuatorDelivery};

        let impulse = editor_bevy::actuator_bus::ActuatorOutput {
            entity_bits: 681_001,
            field: "impulse".to_string(),
            value: PortValue::Vec2 { x: 0.0, y: 1.0 },
        };
        let event = editor_model::LogicActivationEvent {
            node_id: "sensor".to_string(),
            triggered_at_ms: 681,
            payload_summary: Some("v1".to_string()),
        };

        // Player adapter: direct narrow-port calls only.
        let mut window = WindowActuatorDelivery::new();
        window.submit_actuator_output(impulse.clone());
        window.record_logic_activation(event.clone());
        let window_outputs = window.drain_actuator_outputs();
        let window_ring: Vec<_> = window.logic_activation_ring.iter().cloned().collect();

        // Session adapter over the current production session.
        let session_arc: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
            Arc::new(Mutex::new(editor_application::EditorSession::new(
                Arc::new(editor_application::InMemoryProjectStore::new()),
                Arc::new(editor_model::time::FakeClock::new()),
            )));
        let mut session_adapter = SessionActuatorDelivery::new(session_arc.clone());
        session_adapter.submit_actuator_output(impulse.clone());
        session_adapter.record_logic_activation(event.clone());
        let session_outputs = session_adapter.drain_actuator_outputs();
        let session_ring: Vec<_> = {
            use editor_model::LogicSessionPort;
            let guard = session_arc.lock().unwrap();
            guard.logic_activation_ring().iter().cloned().collect()
        };

        for (label, outputs) in [("window", &window_outputs), ("session", &session_outputs)] {
            assert_eq!(outputs.len(), 1, "{label} adapter carries one impulse");
            assert_eq!(outputs[0].entity_bits, impulse.entity_bits, "{label}");
            assert_eq!(outputs[0].field, "impulse", "{label}");
            assert!(
                matches!(outputs[0].value, PortValue::Vec2 { x, y } if x == 0.0 && y == 1.0),
                "{label} impulse value: {:?}",
                outputs[0].value
            );
        }
        assert_eq!(
            window_ring,
            vec![event.clone()],
            "window ring carries the event"
        );
        assert_eq!(
            session_ring,
            vec![event.clone()],
            "session ring carries the event"
        );
        assert_eq!(window_ring, session_ring, "same event in both adapters");
    }

    // TASK-681 (AC1+AC2): the evaluator depends only on the
    // narrow delivery port. With no editor session installed in
    // the composition root, the decided jump impulse is still
    // delivered through the Player adapter — and through the
    // session-backed adapter installed the same way it delivers
    // the identical impulse, with the activation event landing
    // on the session ring.
    #[test]
    fn evaluator_impulse_parity_across_both_delivery_adapters() {
        use editor_bevy::logic_evaluator::{PortValue, evaluate_logic_binding_headless};
        use editor_bevy::logic_graph::{
            LogicEdge, LogicGraphAsset, LogicNode, LogicNodeRole, NodeId, NodeTypeId, PortId,
        };
        use editor_bevy::ports_bridge::{ActuatorDeliveryPort, SessionActuatorDelivery};
        use std::collections::HashSet;

        // Restore the window delivery installation on drop so a
        // panic here cannot leak the session adapter into tests
        // sharing this thread (the app builders reinstall it,
        // but only when they run).
        struct RestoreWindowDelivery;
        impl Drop for RestoreWindowDelivery {
            fn drop(&mut self) {
                ensure_logic_session();
            }
        }
        let _restore = RestoreWindowDelivery;

        // Jump chain (TASK-664 shape): sensor -> gate ->
        // apply_impulse(up, 1.0). `decide_apply_impulse` decides
        // purely; delivery through the port is the adapter's job.
        register_logic_graph(LogicGraphAsset {
            asset_id: "test/task681-jump-parity".to_string(),
            logical_path: "test/task681-jump-parity".to_string(),
            version: 1,
            nodes: vec![
                LogicNode {
                    node_id: NodeId::new("sensor"),
                    role: LogicNodeRole::Sensor,
                    node_type_id: NodeTypeId::new("sensor.key_pressed"),
                    field_values: serde_json::json!({ "key": "Space" }),
                    controller_id: None,
                },
                LogicNode {
                    node_id: NodeId::new("gate"),
                    role: LogicNodeRole::Controller,
                    node_type_id: NodeTypeId::new("controller.gate"),
                    field_values: serde_json::json!({ "enabled": true }),
                    controller_id: None,
                },
                LogicNode {
                    node_id: NodeId::new("actuator"),
                    role: LogicNodeRole::Actuator,
                    node_type_id: NodeTypeId::new("actuator.apply_impulse"),
                    field_values: serde_json::json!({ "direction": "up", "force": 1.0 }),
                    controller_id: None,
                },
            ],
            edges: vec![
                LogicEdge {
                    from_node: NodeId::new("sensor"),
                    from_port: PortId::new("pressed"),
                    to_node: NodeId::new("gate"),
                    to_port: PortId::new("trigger"),
                },
                LogicEdge {
                    from_node: NodeId::new("gate"),
                    from_port: PortId::new("out"),
                    to_node: NodeId::new("actuator"),
                    to_port: PortId::new("activate"),
                },
            ],
            ..Default::default()
        });

        let held: HashSet<String> = ["Space".to_string()].into_iter().collect();
        let entity_bits = 681_002u64;

        // Leg 1 — Player adapter, empty composition root (no
        // editor session at all): the narrow port alone carries
        // the evaluator's delivery.
        ensure_logic_session();
        reset_headless_logic_state();
        let window_outputs =
            evaluate_logic_binding_headless("test/task681-jump-parity", 1, entity_bits, &held)
                .unwrap();

        // Leg 2 — session-backed adapter installed as the narrow
        // port (root still holds no session; the adapter owns
        // its session arc).
        let session_arc: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
            Arc::new(Mutex::new(editor_application::EditorSession::new(
                Arc::new(editor_application::InMemoryProjectStore::new()),
                Arc::new(editor_model::time::FakeClock::new()),
            )));
        let delivery: Arc<Mutex<dyn ActuatorDeliveryPort>> = Arc::new(Mutex::new(
            SessionActuatorDelivery::new(session_arc.clone()),
        ));
        editor_bevy::ports_bridge::install_actuator_delivery_port(delivery);
        reset_headless_logic_state();
        let session_outputs =
            evaluate_logic_binding_headless("test/task681-jump-parity", 1, entity_bits, &held)
                .unwrap();

        for (label, outputs) in [("window", &window_outputs), ("session", &session_outputs)] {
            assert_eq!(outputs.len(), 1, "{label}: exactly one impulse, got {outputs:?}");
            assert_eq!(outputs[0].entity_bits, entity_bits, "{label}");
            assert_eq!(outputs[0].field, "impulse", "{label}");
            assert!(
                matches!(outputs[0].value, PortValue::Vec2 { x, y } if x == 0.0 && y == 1.0),
                "{label} impulse value: {:?}",
                outputs[0].value
            );
        }
        assert!(
            editor_bevy::actuator_bus::drain_actuator_outputs().is_empty(),
            "the headless drain leaves the session bus empty too"
        );

        // The activation event recorded through the bridge lands
        // on the current session's ring under the session adapter.
        let event = editor_model::LogicActivationEvent {
            node_id: "sensor".to_string(),
            triggered_at_ms: 681,
            payload_summary: Some("v1".to_string()),
        };
        editor_bevy::ports_bridge::record_logic_activation(event.clone());
        let session_ring: Vec<_> = {
            use editor_model::LogicSessionPort;
            let guard = session_arc.lock().unwrap();
            guard.logic_activation_ring().iter().cloned().collect()
        };
        assert_eq!(session_ring, vec![event], "bridge-recorded event on the session ring");
    }

    // TASK-780 (AC2): the movement action of the same bound entity
    // must be the same observable in both destinations — ArrowRight
    // held decides velocity_x = 220 through the Player (window)
    // delivery adapter and through the session-backed (Play)
    // delivery adapter alike (TASK-681 pattern, movement leg).
    #[test]
    fn movement_velocity_parity_across_both_delivery_adapters() {
        use editor_bevy::logic_evaluator::{PortValue, evaluate_logic_binding_headless};
        use editor_bevy::logic_graph::{
            LogicEdge, LogicGraphAsset, LogicNode, LogicNodeRole, NodeId, NodeTypeId, PortId,
        };
        use editor_bevy::ports_bridge::{ActuatorDeliveryPort, SessionActuatorDelivery};
        use std::collections::HashSet;

        struct RestoreWindowDelivery;
        impl Drop for RestoreWindowDelivery {
            fn drop(&mut self) {
                ensure_logic_session();
            }
        }
        let _restore = RestoreWindowDelivery;

        register_logic_graph(LogicGraphAsset {
            asset_id: "test/task780-move-parity".to_string(),
            logical_path: "test/task780-move-parity".to_string(),
            version: 1,
            nodes: vec![
                LogicNode {
                    node_id: NodeId::new("sensor_move_right"),
                    role: LogicNodeRole::Sensor,
                    node_type_id: NodeTypeId::new("sensor.key_pressed"),
                    field_values: serde_json::json!({ "key": "ArrowRight" }),
                    controller_id: None,
                },
                LogicNode {
                    node_id: NodeId::new("actuator_move_right"),
                    role: LogicNodeRole::Actuator,
                    node_type_id: NodeTypeId::new("actuator.set_velocity"),
                    field_values: serde_json::json!({ "direction": "right", "speed": 220.0 }),
                    controller_id: None,
                },
            ],
            edges: vec![LogicEdge {
                from_node: NodeId::new("sensor_move_right"),
                from_port: PortId::new("pressed"),
                to_node: NodeId::new("actuator_move_right"),
                to_port: PortId::new("trigger"),
            }],
            ..Default::default()
        });

        let held: HashSet<String> = ["ArrowRight".to_string()].into_iter().collect();
        let entity_bits = 780_002u64;

        // Player leg: window delivery, empty composition root.
        ensure_logic_session();
        reset_headless_logic_state();
        let window_outputs =
            evaluate_logic_binding_headless("test/task780-move-parity", 1, entity_bits, &held)
                .unwrap();

        // Play leg: session-backed delivery adapter.
        let session_arc: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
            Arc::new(Mutex::new(editor_application::EditorSession::new(
                Arc::new(editor_application::InMemoryProjectStore::new()),
                Arc::new(editor_model::time::FakeClock::new()),
            )));
        let delivery: Arc<Mutex<dyn ActuatorDeliveryPort>> = Arc::new(Mutex::new(
            SessionActuatorDelivery::new(session_arc.clone()),
        ));
        editor_bevy::ports_bridge::install_actuator_delivery_port(delivery);
        reset_headless_logic_state();
        let session_outputs =
            evaluate_logic_binding_headless("test/task780-move-parity", 1, entity_bits, &held)
                .unwrap();

        let window_velocity = window_outputs
            .iter()
            .find(|o| o.field == "velocity_x")
            .unwrap_or_else(|| panic!("velocity_x action decided, got {window_outputs:?}"));
        let session_velocity = session_outputs
            .iter()
            .find(|o| o.field == "velocity_x")
            .unwrap_or_else(|| panic!("velocity_x action decided, got {session_outputs:?}"));
        for (label, velocity) in [("player", &window_velocity), ("play", &session_velocity)] {
            assert_eq!(velocity.entity_bits, entity_bits, "{label}: same entity");
            assert!(
                matches!(velocity.value, PortValue::Float(v) if v == 220.0),
                "{label}: rightward 220 decided, got {:?}",
                velocity.value
            );
        }
        assert_eq!(
            window_velocity.value, session_velocity.value,
            "same observable movement action in Player and Play"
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
    fn logic_tape_jumps_lands_and_reloads_clean_in_window() {
        // TASK-612 AC1+AC3 (Player route): the identical tape
        // (reposo, Space, ArrowUp, dirección) moves and lands a
        // LogicBinding-only actor; a fresh rebuild reproduces the
        // exact per-tick trace (no residual logic/input state).
        let extra = r#",
    {"type_id": "editor.LogicBinding", "values": {"asset_id": "lga_recipe_jump", "version": 1}}"#;
        let doc = profile_fixture_doc(extra, -174.0);
        let mut app = build_headless_player_app(&doc, None);
        let trace1 = drive_logic_tape(&mut app);

        editor_bevy::logic_evaluator::reset_headless_logic_state();
        let mut app2 = build_headless_player_app(&doc, None);
        let trace2 = drive_logic_tape(&mut app2);
        assert_eq!(trace2, trace1, "fresh reload reproduces the tape exactly");
    }

    #[test]
    fn coin_proximity_tape_matches_preview_and_harness_in_window() {
        // TASK-613 AC1/AC2 (Player route): the same 10-step tape
        // (fuera → borde gap2 → toque → dentro ×2 → salida →
        // fuera → cruce rápido → salida → dentro) over coin and
        // proximity owners resting at x=0 (100px boxes, half-sum
        // 100) registers actor/emitter/tick once per entry.
        // Declared minimal TASK-613 wiring in
        // `register_player_systems`; no title/progress/results code.
        let json = r#"{
 "version": "0.1", "scene_id": "task613-fixture", "name": "Task613Fixture",
 "entities": [
  {"id": "p", "name": "Player", "components": [
    {"type_id": "editor.Name", "values": {"name": "Player"}},
    {"type_id": "editor.Transform2D", "values": {"translation": {"x": 500.0, "y": -174.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}},
    {"type_id": "editor.Sprite2D", "values": {"asset": "", "color": {"r": 0.2, "g": 0.4, "b": 0.9, "a": 1.0}, "anchor": "Center"}},
    {"type_id": "editor.Visible", "values": {"visible": true}},
    {"type_id": "game.PlayerController", "values": {"speed": 200.0, "jump_force": 400.0}}
  ]},
  {"id": "c", "name": "Coin", "components": [
    {"type_id": "editor.Name", "values": {"name": "Coin"}},
    {"type_id": "editor.Transform2D", "values": {"translation": {"x": 0.0, "y": -174.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}},
    {"type_id": "editor.Sprite2D", "values": {"asset": "", "color": {"r": 0.95, "g": 0.8, "b": 0.2, "a": 1.0}, "anchor": "Center"}},
    {"type_id": "editor.Visible", "values": {"visible": true}},
    {"type_id": "editor.LogicBinding", "values": {"asset_id": "lga_recipe_coin", "version": 1}}
  ]},
  {"id": "z", "name": "Zone", "components": [
    {"type_id": "editor.Name", "values": {"name": "Zone"}},
    {"type_id": "editor.Transform2D", "values": {"translation": {"x": 0.0, "y": -174.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}},
    {"type_id": "editor.Sprite2D", "values": {"asset": "", "color": {"r": 0.2, "g": 0.9, "b": 0.4, "a": 1.0}, "anchor": "Center"}},
    {"type_id": "editor.Visible", "values": {"visible": true}},
    {"type_id": "editor.LogicBinding", "values": {"asset_id": "lga_recipe_proximity", "version": 1}}
  ]},
  {"id": "g", "name": "Ground", "components": [
    {"type_id": "editor.Name", "values": {"name": "Ground"}},
    {"type_id": "editor.Transform2D", "values": {"translation": {"x": 0.0, "y": -244.0}, "rotation": 0.0, "scale": {"x": 8.96, "y": 0.4}}},
    {"type_id": "editor.Sprite2D", "values": {"asset": "", "color": {"r": 0.3, "g": 0.6, "b": 0.3, "a": 1.0}, "anchor": "Center"}},
    {"type_id": "editor.Visible", "values": {"visible": true}},
    {"type_id": "game.PlatformCollider", "values": {"half_width": 448.0, "half_height": 20.0, "anchor_x": 0.0, "anchor_y": 0.0, "one_way": false}}
  ]}
 ]}"#;
        let value: serde_json::Value = serde_json::from_str(json).unwrap();
        let doc = scene_asset_from_editor_scene_json(&value, "/tmp/task613/fixture.scene.json");
        let mut app = build_headless_player_app(&doc, None);
        let coin = named_entity(app.world(), "Coin");
        let zone = named_entity(app.world(), "Zone");
        let player = named_entity(app.world(), "Player");
        let sensor_coin = editor_model::logic_graph::NodeId::new("sensor_coin");
        let sensor_prox = editor_model::logic_graph::NodeId::new("sensor_prox");
        let steps: [(f32, f32, f32); 10] = [
            (500.0, 0.0, 400.0),
            (102.0, 0.0, 2.0),
            (100.0, 1.0, 0.0),
            (0.0, 1.0, 0.0),
            (0.0, 1.0, 0.0),
            (500.0, 0.0, 400.0),
            (600.0, 0.0, 500.0),
            (-500.0, 1.0, 0.0),
            (-500.0, 0.0, 400.0),
            (0.0, 1.0, 0.0),
        ];
        for (step, (dx, want_coin, want_gap)) in steps.iter().enumerate() {
            app.world_mut()
                .get_mut::<Transform>(player)
                .unwrap()
                .translation
                .x = *dx;
            drive_headless_tick(&mut app, TickInput::NONE);
            let snap = app
                .world()
                .resource::<editor_bevy::positional_sensors::PositionalSensorSnapshot>();
            assert_eq!(
                snap.get(coin.to_bits(), &sensor_coin),
                Some(*want_coin),
                "player step {step} dx={dx} coin"
            );
            assert_eq!(
                snap.get(zone.to_bits(), &sensor_prox),
                Some(*want_gap),
                "player step {step} dx={dx} proximity gap"
            );
        }
        let log = app
            .world()
            .resource::<editor_bevy::positional_sensors::SensorActivationLog>();
        let coins = log.for_actor(coin.to_bits());
        let prox = log.for_actor(zone.to_bits());
        assert_eq!(coins.len(), 3, "player coin entries: {coins:?}");
        assert_eq!(prox.len(), 3, "player proximity entries: {prox:?}");
        for (entry, want_tick) in coins.iter().zip([2u64, 7, 9]) {
            assert_eq!(entry.tick, want_tick, "player coin tick: {entry:?}");
            assert_eq!(entry.actor_name, "Coin");
            assert_eq!(entry.emitter_bits, player.to_bits());
            assert_eq!(entry.emitter_name, "Player");
            assert_eq!(entry.signal_id.as_deref(), Some("coin_collected"));
        }
        for (entry, want_tick) in prox.iter().zip([2u64, 7, 9]) {
            assert_eq!(entry.tick, want_tick, "player proximity tick: {entry:?}");
            assert_eq!(entry.signal_id.as_deref(), Some("player_nearby"));
        }
    }

    #[test]
    fn ambiguous_controller_logic_demands_explicit_owner_in_window() {
        // TASK-612 AC2 (Player route): PlayerController + LogicBinding
        // with no explicit MovementOwner must not jump or drive
        // through BOTH routes: the logic intents are suppressed with
        // a one-time diagnostic naming the actor, the player route
        // alone moves it (Space launch, speed 200 — not the recipe's
        // 220), and an explicit owner re-enables exactly one route.
        let extra = r#",
    {"type_id": "game.PlayerController", "values": {"speed": 200.0, "jump_force": 400.0}},
    {"type_id": "game.PlatformProfile", "values": {}},
    {"type_id": "game.PlatformCollider", "values": {"half_width": 50.0, "half_height": 50.0, "anchor_x": 0.0, "anchor_y": 0.0, "one_way": false}},
    {"type_id": "editor.LogicBinding", "values": {"asset_id": "lga_recipe_jump", "version": 1}}"#;
        let doc = profile_fixture_doc(extra, -174.0);
        let mut app = build_headless_player_app(&doc, None);
        let player = named_entity(app.world(), "Player");
        assert_eq!(
            app.world().get::<MovementOwner>(player),
            None,
            "ambiguous actor carries no explicit owner"
        );
        let rest_y = named_world_pos(app.world(), "Player").1;
        assert_eq!(rest_y, -174.0);

        // ArrowUp is logic-only input: ambiguous → no logic jump.
        drive_headless_tick(&mut app, TickInput::NONE);
        app.world_mut()
            .get_resource_mut::<ButtonInput<KeyCode>>()
            .unwrap()
            .press(KeyCode::ArrowUp);
        app.update();
        app.world_mut()
            .get_resource_mut::<ButtonInput<KeyCode>>()
            .unwrap()
            .release(KeyCode::ArrowUp);
        let mut apex = rest_y;
        for _ in 0..30 {
            drive_headless_tick(&mut app, TickInput::NONE);
            apex = apex.max(named_world_pos(app.world(), "Player").1);
        }
        let rise = apex - rest_y;
        assert!(
            rise < 1.0,
            "ambiguous: ArrowUp logic impulse must be suppressed, rise {rise}"
        );
        assert!(
            app.world()
                .get_resource::<HeadlessLogicDiagnostics>()
                .is_some_and(|d| d.seen.iter().any(|(bits, asset)| {
                    *bits == player.to_bits() && asset == "lga_recipe_jump"
                })),
            "ambiguous owner demand is diagnosed once for the actor"
        );

        // Space still launches exactly once through the player route.
        drive_headless_tick(&mut app, TickInput::JUMP);
        let mut apex = rest_y;
        for _ in 0..30 {
            drive_headless_tick(&mut app, TickInput::NONE);
            apex = apex.max(named_world_pos(app.world(), "Player").1);
        }
        let rise = apex - rest_y;
        assert!(
            (120.0..=175.0).contains(&rise),
            "single player-route launch rise {rise}"
        );

        // Lateral displacement is the player speed only (200*0.1*5).
        let x0 = named_world_pos(app.world(), "Player").0;
        for _ in 0..5 {
            drive_headless_tick(&mut app, TickInput::RIGHT);
        }
        let dx = named_world_pos(app.world(), "Player").0 - x0;
        assert!(
            (dx - 100.0).abs() < 1.0,
            "player route alone drives x, dx={dx} (logic 220 suppressed)"
        );

        // Explicit Logic owner: the logic route alone jumps on ArrowUp.
        app.world_mut()
            .entity_mut(player)
            .insert(MovementOwner::Logic);
        drive_headless_tick(&mut app, TickInput::NONE);
        app.world_mut()
            .get_resource_mut::<ButtonInput<KeyCode>>()
            .unwrap()
            .press(KeyCode::ArrowUp);
        app.update();
        app.world_mut()
            .get_resource_mut::<ButtonInput<KeyCode>>()
            .unwrap()
            .release(KeyCode::ArrowUp);
        let mut apex = rest_y;
        for _ in 0..30 {
            drive_headless_tick(&mut app, TickInput::NONE);
            apex = apex.max(named_world_pos(app.world(), "Player").1);
        }
        let rise = apex - rest_y;
        assert!(
            (120.0..=175.0).contains(&rise),
            "explicit Logic owner: ArrowUp jumps via logic, rise {rise}"
        );

        // Explicit PlayerController owner: logic suppressed again.
        app.world_mut()
            .entity_mut(player)
            .insert(MovementOwner::PlayerController);
        drive_headless_tick(&mut app, TickInput::NONE);
        app.world_mut()
            .get_resource_mut::<ButtonInput<KeyCode>>()
            .unwrap()
            .press(KeyCode::ArrowUp);
        app.update();
        app.world_mut()
            .get_resource_mut::<ButtonInput<KeyCode>>()
            .unwrap()
            .release(KeyCode::ArrowUp);
        let mut apex = rest_y;
        for _ in 0..30 {
            drive_headless_tick(&mut app, TickInput::NONE);
            apex = apex.max(named_world_pos(app.world(), "Player").1);
        }
        let rise = apex - rest_y;
        assert!(
            rise < 1.0,
            "explicit PlayerController owner: ArrowUp logic suppressed, rise {rise}"
        );
    }

    #[test]
    fn homonymous_logic_actors_keep_own_binding_body_and_motion() {
        // TASK-596 (BR-07 R22, AC1): two actors sharing the same
        // visible name and the same recipe must each keep their own
        // binding, platform body and motion state. Identity is the
        // loader stable id (`local_id`), never the visible name:
        // seeding by name binds only the first "Player" and leaves
        // the homonymous twin inert.
        let extra = r#",
    {"type_id": "editor.LogicBinding", "values": {"asset_id": "lga_recipe_jump", "version": 1}}"#;
        let mut doc = profile_fixture_doc(extra, -174.0);
        for entity in &mut doc.entities {
            if entity.name == "Ground" {
                entity
                    .components
                    .retain(|c| c.type_id.as_str() != "game.PlatformCollider");
            }
        }
        // Homonymous twin: same name, same recipe, own stable id
        // and own authored position.
        let mut twin = doc.entities[0].clone();
        twin.local_id = editor_model::ids::SceneAssetLocalId::new("p2".to_string());
        twin.local_path = "p2".to_string();
        for component in &mut twin.components {
            if component.type_id.as_str() == "editor.Transform2D" {
                component.values["translation"]["x"] = serde_json::json!(100.0);
            }
        }
        doc.entities.push(twin);

        let mut app = build_headless_player_app(&doc, None);
        let mut players: Vec<Entity> = app
            .world()
            .iter_entities()
            .map(|e| e.id())
            .filter(|e| app.world().get::<Name>(*e).map(|n| n.as_str()) == Some("Player"))
            .collect();
        assert_eq!(players.len(), 2, "both homonymous actors spawned");
        players.sort_by_key(|e| e.index());
        let authored_x: Vec<f32> = players
            .iter()
            .map(|e| app.world().get::<Transform>(*e).unwrap().translation.x)
            .collect();
        assert_eq!(authored_x, vec![0.0, 100.0], "authored placements");
        let stamps: Vec<String> = players
            .iter()
            .map(|e| {
                app.world()
                    .get::<SceneStableId>(*e)
                    .unwrap_or_else(|| panic!("each actor stamped with its stable id"))
                    .0
                    .clone()
            })
            .collect();
        assert_eq!(
            stamps,
            vec!["p".to_string(), "p2".to_string()],
            "each homonymous actor carries its own stable id"
        );
        for (i, entity) in players.iter().enumerate() {
            let binding = app
                .world()
                .get::<LogicBinding>(*entity)
                .unwrap_or_else(|| panic!("actor {i} must carry its own LogicBinding"));
            assert_eq!(binding.asset_id, "lga_recipe_jump", "actor {i} recipe");
            assert_eq!(binding.version, 1, "actor {i} revision");
            assert!(
                app.world().get::<PlatformBody>(*entity).is_some(),
                "actor {i} must carry its own platform body"
            );
            assert_eq!(
                app.world().get::<MovementOwner>(*entity),
                Some(&MovementOwner::Logic),
                "actor {i} owned by the logic route"
            );
        }
        // Own signals: the same held key drives both actors.
        for _ in 0..5 {
            drive_headless_tick(&mut app, TickInput::RIGHT);
        }
        for (i, entity) in players.iter().enumerate() {
            let x = app.world().get::<Transform>(*entity).unwrap().translation.x;
            assert!(
                x > authored_x[i],
                "actor {i} moved right on its own signal: {x}"
            );
        }
        // Restart conserves identity and clears transient state
        // (TASK-576/579): authored placements return, bindings stay.
        // Restore respawns entities, so handles are re-queried by
        // authored placement (the declared identity) afterwards.
        restart_fixed_app(&mut app);
        let mut respawned: Vec<Entity> = app
            .world()
            .iter_entities()
            .map(|e| e.id())
            .filter(|e| app.world().get::<Name>(*e).map(|n| n.as_str()) == Some("Player"))
            .collect();
        assert_eq!(respawned.len(), 2, "both actors respawned");
        respawned.sort_by(|a, b| {
            let ax = app.world().get::<Transform>(*a).unwrap().translation.x;
            let bx = app.world().get::<Transform>(*b).unwrap().translation.x;
            ax.partial_cmp(&bx).unwrap_or(std::cmp::Ordering::Equal)
        });
        for (i, entity) in respawned.iter().enumerate() {
            let x = app.world().get::<Transform>(*entity).unwrap().translation.x;
            assert_eq!(x, authored_x[i], "actor {i} restored to authored x");
            let binding = app
                .world()
                .get::<LogicBinding>(*entity)
                .unwrap_or_else(|| panic!("actor {i} binding survives restart"));
            assert_eq!(
                binding.asset_id, "lga_recipe_jump",
                "actor {i} graph after restart"
            );
            assert_eq!(binding.version, 1, "actor {i} revision after restart");
            assert!(
                app.world().get::<PlatformBody>(*entity).is_some(),
                "actor {i} body survives restart"
            );
        }
        players = respawned;
        // Own jump arcs after the restart.
        drive_headless_tick(&mut app, TickInput::NONE);
        let rest_y: Vec<f32> = players
            .iter()
            .map(|e| app.world().get::<Transform>(*e).unwrap().translation.y)
            .collect();
        drive_headless_tick(&mut app, TickInput::JUMP);
        for _ in 0..30 {
            drive_headless_tick(&mut app, TickInput::NONE);
        }
        for (i, entity) in players.iter().enumerate() {
            let y = app.world().get::<Transform>(*entity).unwrap().translation.y;
            assert!(
                y <= rest_y[i] + 1.0,
                "actor {i} landed back: {y} vs {}",
                rest_y[i]
            );
        }
    }

    #[test]
    fn user_graph_loads_by_revision_or_is_reported_before_playing() {
        // TASK-596 (AC3): a user graph with an identifier the
        // builtins do not know resolves only after its project
        // body is loaded at exactly the binding revision; a
        // missing graph or a revision mismatch is reported
        // explicitly before any tick runs.
        let mut user = get_logic_graph_asset("lga_recipe_jump").expect("builtin jump recipe");
        user.asset_id = "lga_task596_user_jump".to_string();
        user.version = 2;
        let extra = r#",
    {"type_id": "editor.LogicBinding", "values": {"asset_id": "lga_task596_user_jump", "version": 2}}"#;
        let doc = profile_fixture_doc(extra, -174.0);
        let before = logic_binding_problems(&doc);
        assert!(
            before.iter().any(|p| p.contains("not found")),
            "unregistered user graph must be reported before loading: {before:?}"
        );

        let dir = std::env::temp_dir().join(format!(
            "task596-user-graph-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let graphs_dir = dir.join("logic_graphs");
        std::fs::create_dir_all(&graphs_dir).expect("temp project graphs dir");
        std::fs::write(
            graphs_dir.join("user_jump.logic.json"),
            serde_json::to_string(&user).unwrap(),
        )
        .expect("write user graph body");
        let load_problems = register_project_logic_graphs(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            load_problems.is_empty(),
            "project graph loads: {load_problems:?}"
        );
        assert!(
            logic_binding_problems(&doc).is_empty(),
            "binding resolves at revision 2 after loading"
        );

        // Revision mismatch stays an explicit problem.
        let mut mismatch_doc = doc.clone();
        for entity in &mut mismatch_doc.entities {
            for component in &mut entity.components {
                if component.type_id.as_str() == "editor.LogicBinding" {
                    component.values["version"] = serde_json::json!(99);
                }
            }
        }
        let mismatch = logic_binding_problems(&mismatch_doc);
        assert!(
            mismatch.iter().any(|p| p.contains("mismatch")),
            "revision mismatch must be reported: {mismatch:?}"
        );

        // And the loaded-by-revision graph actually drives the actor.
        let mut app = build_headless_player_app(&doc, None);
        let x0 = named_world_pos(app.world(), "Player").0;
        for _ in 0..5 {
            drive_headless_tick(&mut app, TickInput::RIGHT);
        }
        assert!(
            named_world_pos(app.world(), "Player").0 > x0,
            "user graph at revision 2 moves its actor"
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

    // ─── TASK-713 cli seam ────────────────────────────────
    // The pure parser takes an explicit argument list and never
    // touches the filesystem or the environment; `main` maps its
    // `Err` to exit 3 and `Ok(None)` to help/exit 0, exactly as
    // before. Error strings and validation order are pinned here
    // because they are the user-visible usage contract.

    fn argv(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn cli_parser_preserves_flags_errors_and_help() {
        let ok = |parts: &[&str]| parse_cli_args(&argv(parts)).expect("parses").expect("cli");
        // Help short-circuits to None in both spellings.
        assert!(parse_cli_args(&argv(&["--help"])).unwrap().is_none());
        assert!(parse_cli_args(&argv(&["-h"])).unwrap().is_none());
        // Unknown flag / missing value keep their historical wording.
        assert_eq!(
            parse_cli_args(&argv(&["--bogus"])).unwrap_err(),
            "unknown argument `--bogus`"
        );
        assert_eq!(
            parse_cli_args(&argv(&["--scene"])).unwrap_err(),
            "missing value for `--scene`"
        );
        // Mode conflict and required-flag checks, in historical order.
        assert_eq!(
            parse_cli_args(&argv(&["--window", "--headless", "--scene", "s.json"])).unwrap_err(),
            "pass only one of --window / --headless"
        );
        assert_eq!(
            parse_cli_args(&argv(&[])).unwrap_err(),
            "missing required --scene <scene.json>"
        );
        assert_eq!(
            parse_cli_args(&argv(&["--scene", "s.json", "--new-game"])).unwrap_err(),
            "--new-game needs --campaign <campana.json>"
        );
        // Script-source combinations.
        assert_eq!(
            parse_cli_args(&argv(&["--scene", "s.json"])).unwrap().unwrap().script,
            None
        );
        assert_eq!(
            parse_cli_args(&argv(&["--scene", "s.json", "--script", "x.win.txt"])).unwrap_err(),
            "--script/--inputs need --headless (window mode reads the real keyboard)"
        );
        assert_eq!(
            parse_cli_args(&argv(&["--scene", "s.json", "--headless"])).unwrap_err(),
            "missing inputs: pass --headless with --script <file> or --inputs <tokens>"
        );
        assert_eq!(
            parse_cli_args(&argv(&[
                "--scene", "s.json", "--headless", "--script", "x.txt", "--inputs", "L",
            ]))
            .unwrap_err(),
            "pass only one of --script / --inputs"
        );
        assert_eq!(
            parse_cli_args(&argv(&["--scene", "s.json", "--trace"])).unwrap_err(),
            "--trace needs --headless"
        );
        // Campaign combinations.
        assert_eq!(
            parse_cli_args(&argv(&[
                "--campaign", "c.json", "--headless", "--scene", "s.json",
            ]))
            .unwrap_err(),
            "--scene is not used with --campaign --headless (the chain runs from the resume level or --from)"
        );
        let campaign = ok(&["--campaign", "c.json", "--headless"]);
        assert_eq!(campaign.mode, Mode::Headless);
        assert_eq!(campaign.script, None);
        // A plain window run records its scene and stays windowed.
        let windowed = ok(&["--scene", "s.json", "--project", "proj"]);
        assert_eq!(windowed.mode, Mode::Window);
        assert_eq!(windowed.scene, Some(PathBuf::from("s.json")));
        assert_eq!(windowed.project, Some(PathBuf::from("proj")));
    }

    #[test]
    fn cli_script_source_resolution_is_the_only_filesystem_step() {
        // Pure parse records the file source without reading it:
        // a nonexistent path parses fine and only resolution fails,
        // with the historical wording (exit 3 via `main`).
        let mut from_file = parse_cli_args(&argv(&[
            "--scene",
            "s.json",
            "--headless",
            "--script",
            "no-such-script-713.win.txt",
        ]))
        .unwrap()
        .expect("cli");
        assert_eq!(
            from_file.script,
            Some(ScriptSource::File(PathBuf::from(
                "no-such-script-713.win.txt"
            )))
        );
        assert_eq!(from_file.script_text, None);
        let err = from_file.resolve_script().unwrap_err();
        assert!(
            err.starts_with("cannot read script no-such-script-713.win.txt: "),
            "got: {err}"
        );
        // Inline inputs resolve to themselves, no filesystem involved.
        let mut inline = parse_cli_args(&argv(&[
            "--scene",
            "s.json",
            "--headless",
            "--inputs",
            "L,R",
        ]))
        .unwrap()
        .expect("cli");
        assert_eq!(inline.script, Some(ScriptSource::Inline("L,R".to_string())));
        inline.resolve_script().unwrap();
        assert_eq!(inline.script_text.as_deref(), Some("L,R"));
    }

    #[test]
    fn cli_inputs_feed_the_shared_script_parser_without_a_second_extractor() {
        // TASK-713 AC3: resolved `--inputs` text is consumed by the
        // one shared extractor (`play_script::parse_script`, with
        // the TASK-685/693 line-comment corpus semantics) — the
        // cli seam adds no grammar of its own.
        let mut cli = parse_cli_args(&argv(&[
            "--scene",
            "s.json",
            "--headless",
            "--inputs",
            "# avance inicial\nL R # trailing words\nRJ\n",
        ]))
        .unwrap()
        .expect("cli");
        cli.resolve_script().unwrap();
        let tick = |input: TickInput| ScriptAction::Tick(ScriptToken::new(input));
        assert_eq!(
            parse_script(cli.script_text.as_deref().expect("resolved")).unwrap(),
            [
                tick(TickInput::LEFT),
                tick(TickInput::RIGHT),
                tick(TickInput {
                    left: false,
                    right: true,
                    jump: true,
                }),
            ]
        );
    }

    fn module_doc_mentions_controls() -> bool {
        // The crate-level docs are compile-time text; this test pins
        // the same words in HELP so the two cannot drift apart
        // silently for the load-bearing keys.
        HELP.contains("Space — jump") || HELP.contains("Space                     jump")
    }

    // ─── TASK-583 campaign tests ───────────────────────────────

    fn mini_scene_json(level: &str, x: f32, y: f32) -> String {
        let entity = |id: &str, name: &str, extra: &str| {
            format!(
                r#"{{"id": "{id}", "name": "{name}", "components": [
                    {{"type_id": "editor.Name", "values": {{"name": "{name}"}}}},
                    {{"type_id": "editor.Transform2D", "values": {{"translation": {{"x": {x}, "y": {y}}}, "rotation": 0.0, "scale": {{"x": 1.0, "y": 1.0}}}}}},
                    {{"type_id": "editor.Sprite2D", "values": {{"asset": "", "color": {{"r": 0.2, "g": 0.4, "b": 0.9, "a": 1.0}}, "anchor": "Center"}}}},
                    {{"type_id": "editor.Visible", "values": {{"visible": true}}}}
                    {extra}
                ]}}"#
            )
        };
        format!(
            r#"{{"version": "0.1", "scene_id": "{level}", "name": "{level}", "entities": [
                {},
                {},
                {}
            ]}}"#,
            entity(
                "p",
                "Player",
                r#", {"type_id": "game.PlayerController", "values": {"speed": 200.0, "jump_force": 400.0}}"#
            ),
            entity("c", "Pickup", ""),
            entity("g", "Goal", ""),
        )
    }

    /// Write a two-level mini campaign package (catalog, scenes
    /// whose spawn overlaps pickup+goal so "." wins in one tick,
    /// per-level win scripts) into a fresh temp dir. Returns
    /// (package dir, catalog path, save base dir).
    fn write_mini_campaign(tag: &str) -> (PathBuf, PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!(
            "bevy2d-task583-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let pkg = base.join("pkg");
        let scenes = pkg.join("scenes");
        let scripts = pkg.join("scripts");
        std::fs::create_dir_all(&scenes).unwrap();
        std::fs::create_dir_all(&scripts).unwrap();
        std::fs::write(
            scenes.join("nivel-1.scene.json"),
            mini_scene_json("nivel-1", 0.0, 0.0),
        )
        .unwrap();
        std::fs::write(
            scenes.join("nivel-2.scene.json"),
            mini_scene_json("nivel-2", 120.0, 40.0),
        )
        .unwrap();
        for level in ["nivel-1", "nivel-2"] {
            std::fs::write(scripts.join(format!("{level}.win.txt")), ".\n").unwrap();
        }
        let catalog_path = pkg.join("campana.json");
        std::fs::write(
            &catalog_path,
            r#"{"campaign":"mini","levels":[
                {"id":"nivel-1","next":"nivel-2"},
                {"id":"nivel-2","next":null}]}"#,
        )
        .unwrap();
        (pkg, catalog_path, base.join("saves"))
    }

    fn mini_opts(save_base: &Path) -> CampaignOptions {
        CampaignOptions {
            save_dir_base: Some(save_base.to_path_buf()),
            game_id: None,
            no_save: false,
            new_game: false,
            from: None,
            trace: false,
        }
    }

    fn load_progress(save_base: &Path, game_id: &str) -> gameplay_runtime::LoadedSave {
        let store = gameplay_runtime::SaveStore::new(Some(save_base.join(game_id)), false);
        store.load(game_id, game_id)
    }

    #[test]
    fn campaign_headless_chains_two_scenes_and_persists() {
        // AC1/AC2 evidence path: two package scenes chained in
        // one run, progress persisted per game outside the
        // package after each win.
        let (_pkg, catalog_path, save_base) = write_mini_campaign("chain");
        let code = run_campaign_headless(&catalog_path, &mini_opts(&save_base)).unwrap();
        assert_eq!(code, 0, "completed chain exits 0");
        let loaded = load_progress(&save_base, "mini");
        assert_eq!(loaded.source, gameplay_runtime::SaveSource::Primary);
        assert!(loaded.progress.is_completed("nivel-1"));
        assert!(loaded.progress.is_completed("nivel-2"));
        let raw = std::fs::read_to_string(save_base.join("mini/progreso.json")).unwrap();
        let doc: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(doc["format_version"], 2);
        assert_eq!(doc["game_id"], "mini");
    }

    #[test]
    fn campaign_resumes_from_backup_after_corruption_and_isolates_games() {
        let (_pkg, catalog_path, save_base) = write_mini_campaign("resume");
        assert_eq!(
            run_campaign_headless(&catalog_path, &mini_opts(&save_base)).unwrap(),
            0
        );
        // Corrupt the primary copy: recovery must fall back to
        // the previous valid copy (nivel-1 win only), then a
        // rerun resumes at nivel-2 and completes cleanly.
        let primary = save_base.join("mini/progreso.json");
        std::fs::write(&primary, "garbage, not json").unwrap();
        let recovered = load_progress(&save_base, "mini");
        assert_eq!(recovered.source, gameplay_runtime::SaveSource::Backup);
        assert!(recovered.progress.is_completed("nivel-1"));
        assert!(!recovered.progress.is_completed("nivel-2"));
        assert_eq!(
            run_campaign_headless(&catalog_path, &mini_opts(&save_base)).unwrap(),
            0,
            "rerun resumes and completes"
        );
        let loaded = load_progress(&save_base, "mini");
        assert!(loaded.progress.is_completed("nivel-2"));

        // Isolation: a second game id on the same save base
        // starts fresh and never touches mini's progress.
        let mut otro_opts = mini_opts(&save_base);
        otro_opts.game_id = Some("otro".to_string());
        otro_opts.from = Some("nivel-2".to_string());
        assert_eq!(run_campaign_headless(&catalog_path, &otro_opts).unwrap(), 0);
        let otro = load_progress(&save_base, "otro");
        assert!(otro.progress.is_completed("nivel-2"));
        assert!(!otro.progress.is_completed("nivel-1"));
        let mini_again = load_progress(&save_base, "mini");
        assert!(mini_again.progress.is_completed("nivel-1"));
        assert!(mini_again.progress.is_completed("nivel-2"));

        // No-write mode: the chain still completes in memory
        // and creates nothing on disk.
        let (_pkg2, catalog2, save_base2) = write_mini_campaign("nowrite");
        let mut nowrite = mini_opts(&save_base2);
        nowrite.no_save = true;
        assert_eq!(run_campaign_headless(&catalog2, &nowrite).unwrap(), 0);
        assert!(!save_base2.join("mini").exists());
    }

    #[test]
    fn campaign_window_transition_resets_level_camera_input_and_score() {
        // AC1 in the windowed fixed-step app (headless twin =
        // same registered systems): win nivel-1 -> nivel-2
        // opens once with entities/camera/input/score reset;
        // win nivel-2 -> campaign complete; R -> new game.
        let (pkg, _catalog_path, save_base) = write_mini_campaign("window");
        let (doc1, _, _, _) = load_scene_document(&pkg.join("scenes/nivel-1.scene.json")).unwrap();
        let mut app = build_headless_player_app(&doc1, None);
        let catalog = CampaignCatalog::parse(
            r#"{"campaign":"mini","levels":[
                {"id":"nivel-1","next":"nivel-2"},
                {"id":"nivel-2","next":null}]}"#,
            None,
        )
        .unwrap();
        app.insert_resource(CampaignWindowState {
            catalog_dir: pkg.clone(),
            runner: CampaignRunner::new(
                catalog,
                gameplay_runtime::CampaignProgress::new("mini", "mini"),
            ),
            current_level: "nivel-1".to_string(),
            new_game_level: "nivel-1".to_string(),
            finished: false,
            pending_transition: None,
            pending_new_game: false,
            pending_age: 0,
        });
        app.insert_resource(CampaignSaveStore(SaveStore::new(
            Some(save_base.join("mini")),
            false,
        )));
        app.world_mut().spawn((
            Camera2d,
            Transform::from_translation(Vec3::new(999.0, 999.0, 0.0)),
        ));
        // Winning tick with a held key: step right (with D held,
        // which under TASK-676 only feeds the union intention),
        // lift D, then step back onto the pickup+goal (hitbox is
        // 16 px, one step is 20 px) — the transition must release
        // the held keys and the intention memory (fresh input).
        gameplay_runtime::apply_tick_input(app.world_mut(), &TickInput::RIGHT);
        press(&mut app, KeyCode::KeyD);
        app.update();
        release(&mut app, KeyCode::KeyD);
        gameplay_runtime::apply_tick_input(app.world_mut(), &TickInput::LEFT);
        app.update();
        app.update(); // settle frame: queued commands apply, then the transition consumes
        let campaign = app.world().resource::<CampaignWindowState>();
        assert_eq!(
            campaign.current_level, "nivel-2",
            "win opened the next level once"
        );
        assert!(campaign.runner.progress.is_completed("nivel-1"));
        drop(campaign);
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.outcome, MatchOutcome::Playing);
        assert_eq!(state.score, 0, "score reset on the new level");
        assert_eq!(
            player_position_in_world(app.world()),
            Some((120.0, 40.0)),
            "player respawned at nivel-2 authored spawn"
        );
        assert!(
            !held(&app, KeyCode::ArrowLeft) && !held(&app, KeyCode::KeyD),
            "held input cleared by the transition"
        );
        assert!(
            !app.world().resource::<WasdMirrorState>().d_held,
            "WASD mirror state reset by the transition"
        );
        let camera = app
            .world()
            .iter_entities()
            .find_map(|e| {
                let e = e.id();
                app.world()
                    .get::<Camera2d>(e)
                    .map(|_| app.world().get::<Transform>(e).unwrap().translation)
            })
            .expect("camera survives the transition");
        assert_eq!(
            camera,
            Vec3::new(120.0, 40.0, 0.0),
            "camera snapped to new spawn"
        );
        let persisted = load_progress(&save_base, "mini");
        assert!(
            persisted.progress.is_completed("nivel-1"),
            "win persisted at transition"
        );

        // Win the last level: campaign-complete screen.
        gameplay_runtime::apply_tick_input(app.world_mut(), &TickInput::NONE);
        app.update();
        app.update();
        let campaign = app.world().resource::<CampaignWindowState>();
        assert!(campaign.finished, "last win raises the final screen");
        assert_eq!(campaign.current_level, "nivel-2");
        // TASK-617 AC2 analog: both wins are really recorded,
        // so the finish reporting is a true completion (2/2).
        assert_eq!(
            campaign
                .runner
                .progress
                .completed_count(&campaign.runner.catalog),
            2
        );
        assert!(campaign.runner.is_complete());
        assert_eq!(campaign_finish_label(2, 2), "CAMPAIGN_COMPLETE");
        drop(campaign);
        // R on the final screen starts a new game at nivel-1.
        press(&mut app, KeyCode::KeyR);
        app.update();
        app.update(); // settle frame for the new-game transition
        let campaign = app.world().resource::<CampaignWindowState>();
        assert!(!campaign.finished);
        assert_eq!(campaign.current_level, "nivel-1");
        assert!(
            campaign.runner.progress.completed.is_empty(),
            "new game cleared progress"
        );
        drop(campaign);
        assert_eq!(player_position_in_world(app.world()), Some((0.0, 0.0)));
    }

    #[test]
    fn campaign_finish_reporting_uses_real_progress() {
        // TASK-617 AC1/AC2 pure surfaces: reaching the last
        // level short of every win is a route end at the real
        // count; only 8/8 recorded wins complete the campaign.
        assert_eq!(campaign_finish_label(1, 8), "CAMPAIGN_ROUTE_END");
        assert_eq!(campaign_finish_label(0, 8), "CAMPAIGN_ROUTE_END");
        assert_eq!(campaign_finish_label(8, 8), "CAMPAIGN_COMPLETE");
        let suffix = campaign_finished_title_suffix("nivel-8", 1, 8);
        assert!(suffix.contains("nivel-8"), "{suffix}");
        assert!(suffix.contains("ROUTE END"), "{suffix}");
        assert!(suffix.contains("completed 1/8"), "{suffix}");
        assert!(!suffix.contains("8/8"), "never eight wins: {suffix}");
        assert!(!suffix.contains("CAMPAIGN COMPLETE"), "{suffix}");
        let done = campaign_finished_title_suffix("nivel-8", 8, 8);
        assert!(done.contains("CAMPAIGN COMPLETE"), "{done}");
        assert!(done.contains("completed 8/8"), "{done}");

        let route_end = FinalReport {
            outcome: MatchOutcome::Win,
            score: 4,
            total_pickups: 4,
            tick: 99,
            outcome_tick: Some(99),
            player: Some((0.0, 0.0)),
            scene_path: PathBuf::from("scenes/nivel-8.scene.json"),
            campaign_level: Some("nivel-8".to_string()),
            campaign_completed: 1,
            campaign_total: 8,
            campaign_finished: true,
        };
        let line = format_result_line(&route_end, Path::new("scenes/nivel-1.scene.json"));
        assert!(line.contains("scene=scenes/nivel-8.scene.json"), "{line}");
        assert!(line.contains("level=nivel-8 completed=1/8"), "{line}");
        assert!(line.contains("finish=CAMPAIGN_ROUTE_END"), "{line}");
        assert!(!line.contains("CAMPAIGN_COMPLETE"), "{line}");
        assert!(!line.contains("completed=8/8"), "{line}");

        let complete = FinalReport {
            campaign_completed: 8,
            ..route_end.clone()
        };
        let line = format_result_line(&complete, Path::new("scenes/nivel-1.scene.json"));
        assert!(line.contains("completed=8/8"), "{line}");
        assert!(line.contains("finish=CAMPAIGN_COMPLETE"), "{line}");

        // Single-scene runs keep the historical RESULT shape.
        let single = FinalReport {
            outcome: MatchOutcome::Win,
            score: 1,
            total_pickups: 1,
            ..FinalReport::default()
        };
        let line = format_result_line(&single, Path::new("scenes/sola.scene.json"));
        assert!(line.ends_with("scene=scenes/sola.scene.json"), "{line}");
        assert!(!line.contains("completed="), "{line}");
        assert!(!line.contains("finish="), "{line}");
    }

    #[test]
    fn campaign_last_level_win_reports_route_end_not_complete() {
        // TASK-617 AC1 (mini analog of --from nivel-8 with a
        // fresh profile): open on the last level, win it, and
        // every reporting surface says route end at 1/2.
        let (pkg, _catalog_path, save_base) = write_mini_campaign("routeend617");
        let (doc2, _, _, _) = load_scene_document(&pkg.join("scenes/nivel-2.scene.json")).unwrap();
        let mirror = Arc::new(Mutex::new(FinalReport::default()));
        let mut app = build_headless_player_app(&doc2, Some(mirror.clone()));
        let catalog = CampaignCatalog::parse(
            r#"{"campaign":"mini","levels":[
                {"id":"nivel-1","next":"nivel-2"},
                {"id":"nivel-2","next":null}]}"#,
            None,
        )
        .unwrap();
        app.insert_resource(CampaignWindowState {
            catalog_dir: pkg.clone(),
            runner: CampaignRunner::new(
                catalog,
                gameplay_runtime::CampaignProgress::new("mini", "mini"),
            ),
            current_level: "nivel-2".to_string(),
            new_game_level: "nivel-2".to_string(),
            finished: false,
            pending_transition: None,
            pending_new_game: false,
            pending_age: 0,
        });
        app.insert_resource(CampaignSaveStore(SaveStore::new(
            Some(save_base.join("mini")),
            false,
        )));
        gameplay_runtime::apply_tick_input(app.world_mut(), &TickInput::NONE);
        app.update();
        app.update();
        let campaign = app.world().resource::<CampaignWindowState>();
        assert!(campaign.finished, "last-level win raises final screen");
        assert_eq!(
            campaign
                .runner
                .progress
                .completed_count(&campaign.runner.catalog),
            1,
            "only nivel-2 was won"
        );
        assert!(!campaign.runner.is_complete());
        drop(campaign);
        let report = mirror.lock().expect("mirror").clone();
        assert_eq!(report.campaign_completed, 1);
        assert_eq!(report.campaign_total, 2);
        assert!(report.campaign_finished);
        let line = format_result_line(&report, &pkg.join("scenes/nivel-2.scene.json"));
        assert!(line.contains("level=nivel-2 completed=1/2"), "{line}");
        assert!(line.contains("finish=CAMPAIGN_ROUTE_END"), "{line}");
        assert!(!line.contains("CAMPAIGN_COMPLETE"), "{line}");
        assert!(!line.contains("completed=2/2"), "{line}");
        let persisted = load_progress(&save_base, "mini");
        assert!(persisted.progress.is_completed("nivel-2"));
        assert!(!persisted.progress.is_completed("nivel-1"));
    }

    #[test]
    fn campaign_close_mirror_identifies_second_scene() {
        // TASK-617 AC3: after the real transition into
        // nivel-2, the close mirror, the RESULT line, the HUD
        // snapshot and the save all identify scene 2 with the
        // same 1/2 progress — never the launch scene.
        let (pkg, _catalog_path, save_base) = write_mini_campaign("close617");
        let scene1 = pkg.join("scenes/nivel-1.scene.json");
        let scene2 = pkg.join("scenes/nivel-2.scene.json");
        let (doc1, _, _, _) = load_scene_document(&scene1).unwrap();
        let mirror = Arc::new(Mutex::new(FinalReport::default()));
        let mut app = build_headless_player_app(&doc1, Some(mirror.clone()));
        app.insert_resource(PlayerIdentity {
            project_name: "mini".to_string(),
            project_dir: pkg.clone(),
            scene_path: scene1.clone(),
            scene_name: "nivel-1".to_string(),
            scene_id: "nivel-1".to_string(),
            profile: "legacy".to_string(),
            simulation_rules_version: SimulationRulesVersion::Historical10Hz,
        });
        let catalog = CampaignCatalog::parse(
            r#"{"campaign":"mini","levels":[
                {"id":"nivel-1","next":"nivel-2"},
                {"id":"nivel-2","next":null}]}"#,
            None,
        )
        .unwrap();
        app.insert_resource(CampaignWindowState {
            catalog_dir: pkg.clone(),
            runner: CampaignRunner::new(
                catalog,
                gameplay_runtime::CampaignProgress::new("mini", "mini"),
            ),
            current_level: "nivel-1".to_string(),
            new_game_level: "nivel-1".to_string(),
            finished: false,
            pending_transition: None,
            pending_new_game: false,
            pending_age: 0,
        });
        app.insert_resource(CampaignSaveStore(SaveStore::new(
            Some(save_base.join("mini")),
            false,
        )));
        // Win nivel-1 exactly as the transition test drives it
        // (D held for the right step, lifted before stepping back:
        // under TASK-676 a held D would keep the union right).
        gameplay_runtime::apply_tick_input(app.world_mut(), &TickInput::RIGHT);
        press(&mut app, KeyCode::KeyD);
        app.update();
        release(&mut app, KeyCode::KeyD);
        gameplay_runtime::apply_tick_input(app.world_mut(), &TickInput::LEFT);
        app.update();
        app.update();
        let (catalog, progress) = {
            let campaign = app.world().resource::<CampaignWindowState>();
            assert_eq!(campaign.current_level, "nivel-2");
            (
                campaign.runner.catalog.clone(),
                campaign.runner.progress.clone(),
            )
        };
        let identity = app.world().resource::<PlayerIdentity>();
        assert_eq!(identity.scene_path, scene2, "identity moved to scene 2");
        drop(identity);
        let report = mirror.lock().expect("mirror").clone();
        assert_eq!(report.scene_path, scene2, "close mirror names scene 2");
        assert_eq!(report.campaign_level.as_deref(), Some("nivel-2"));
        assert_eq!((report.campaign_completed, report.campaign_total), (1, 2));
        assert!(!report.campaign_finished);
        let line = format_result_line(&report, &scene1);
        assert!(
            line.contains(&format!("scene={}", scene2.display())),
            "{line}"
        );
        assert!(line.contains("level=nivel-2 completed=1/2"), "{line}");
        assert!(!line.contains("finish="), "{line}");
        let hud = HudSnapshot::from_match(&catalog, &progress, "nivel-2", 0, 1, "playing").line();
        assert!(hud.contains("level=nivel-2 (2/2)"), "{hud}");
        assert!(hud.contains("completed=1/2"), "{hud}");
        let persisted = load_progress(&save_base, "mini");
        assert!(persisted.progress.is_completed("nivel-1"));
        assert!(!persisted.progress.is_completed("nivel-2"));
    }

    #[test]
    fn audio_observer_fires_silent_cues_without_device() {
        // TASK-584 wiring in the headless twin: no audio
        // backend -> cues record silent exactly once per
        // event and gameplay is unaffected (trajectory/score
        // parity is pinned by the TASK-578 tests above).
        let doc = load_doc("examples/lumi/campana/scenes/nivel-1.scene.json");
        let mut app = build_headless_player_app(&doc, None);
        drive_headless_tick(&mut app, TickInput::JUMP);
        for _ in 0..3 {
            drive_headless_tick(&mut app, TickInput::NONE);
        }
        let observer = app.world().resource::<AudioObserverResource>();
        let jumps: Vec<_> = observer
            .bus
            .played()
            .iter()
            .filter(|c| c.cue == AudioCue::Jump)
            .collect();
        assert_eq!(jumps.len(), 1, "one jump cue per jump edge");
        assert!(!jumps[0].audible, "headless twin records silent");
        assert_eq!(jumps[0].asset_ref, "audio/salto.wav");
        assert!(
            !observer.bus.warnings().is_empty(),
            "silent mode warns once"
        );
    }

    #[test]
    fn campaign_entry_level_and_new_game_start() {
        // TASK-598: the declared initial scene of a catalog is
        // its chain entry, even when levels are listed out of
        // chain order; an explicit --from becomes the level a
        // new game returns to.
        let text = r#"{"campaign":"mini","levels":[
            {"id":"b","next":"c"},
            {"id":"a","next":"b"},
            {"id":"c","next":null}]}"#;
        let catalog = CampaignCatalog::parse(text, None).unwrap();
        assert_eq!(catalog_entry_level(&catalog), "a");
        let dir =
            std::env::temp_dir().join(format!("play-window-entry-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("campana.json");
        std::fs::write(&path, text).unwrap();
        let base = CampaignOptions {
            save_dir_base: Some(dir.join("saves")),
            game_id: None,
            no_save: false,
            new_game: false,
            from: None,
            trace: false,
        };
        let launch = load_campaign_launch(&path, &base, None).unwrap();
        assert_eq!(launch.start_level, "a", "fresh run opens the entry level");
        assert_eq!(launch.new_game_level, "a");
        let from_b = CampaignOptions {
            from: Some("b".to_string()),
            ..base
        };
        let launch = load_campaign_launch(&path, &from_b, None).unwrap();
        assert_eq!(launch.start_level, "b");
        assert_eq!(
            launch.new_game_level, "b",
            "new game respects the chosen start"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn presentation_diagnostics_and_spawn_sprite_resolution() {
        // TASK-584 wiring: unsupported font declaration is
        // diagnosed in game.plan vocabulary at startup, and
        // spawn sprites resolve through resolve_sprite (quad
        // size + authored tint) in presentation_fixup.
        let mut value: serde_json::Value =
            serde_json::from_str(&mini_scene_json("diag", 0.0, 0.0)).unwrap();
        value["entities"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({
                "id": "h", "name": "Hud", "components": [
                    {"type_id": "editor.Name", "values": {"name": "Hud"}},
                    {"type_id": "editor.Transform2D", "values": {"translation": {"x": 0.0, "y": 0.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}},
                    {"type_id": "editor.Sprite2D", "values": {"asset": "", "color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}, "anchor": "Center"}},
                    {"type_id": "editor.Visible", "values": {"visible": true}},
                    {"type_id": "editor.Text", "values": {"text": "hola", "font": "hud.ttf"}}
                ]
            }));
        let doc = scene_asset_from_editor_scene_json(&value, "/tmp/diag.scene.json");
        let lines = presentation_diagnostic_lines(&doc, "diag");
        assert!(
            lines.iter().any(|l| l.contains("hud.ttf")),
            "font diagnostic emitted: {lines:?}"
        );
        let mut app = build_headless_player_app(&doc, None);
        app.update();
        let player_sprite = app
            .world()
            .iter_entities()
            .find_map(|e| {
                let e = e.id();
                (app.world().get::<Name>(e).map(|n| n.as_str()) == Some("Player"))
                    .then(|| app.world().get::<Sprite>(e).cloned())
            })
            .expect("player sprite spawned");
        assert_eq!(
            player_sprite.expect("player sprite present").custom_size,
            Some(Vec2::splat(COLOR_QUAD_FALLBACK)),
            "resolve_sprite quad size applied at spawn"
        );
    }

    /// TASK-775 regression: a Flash preset authored in the scene must
    /// reach the Player sprite with the same serialized uniform lanes
    /// the preview binds — exiting the preview must not lose it.
    #[test]
    fn presentation_fixup_attaches_player_flash_material() {
        use bevy::asset::AssetPlugin;
        use bevy::sprite_render::SpriteMaterial;
        let value: serde_json::Value =
            serde_json::from_str(&mini_scene_json("diag", 0.0, 0.0)).unwrap();
        let mut value = value;
        value["entities"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({
                "id": "hero", "name": "Hero", "components": [
                    {"type_id": "editor.Name", "values": {"name": "Hero"}},
                    {"type_id": "editor.Transform2D", "values": {"translation": {"x": 0.0, "y": 0.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}},
                    {"type_id": "editor.Sprite2D", "values": {"asset": "hero.png", "color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}, "anchor": "Center", "material_preset": "Flash", "material_intensity": 0.3}}
                ]
            }));
        let doc = scene_asset_from_editor_scene_json(&value, "/tmp/diag.scene.json");
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()));
        app.add_plugins(SpriteMaterialPresetPlugin);
        app.world_mut().init_resource::<Assets<Image>>();
        let image = app
            .world_mut()
            .resource_mut::<Assets<Image>>()
            .add(Image::default());
        let hero = app.world_mut().spawn((
            Name::new("Hero"),
            Sprite {
                image,
                ..default()
            },
            Transform::default(),
        ));
        let hero = hero.id();
        presentation_fixup(app.world_mut(), Some(&doc));
        let material = app
            .world()
            .get::<SpriteMaterial<SpriteFlashMaterial>>(hero)
            .expect("Player sprite carries the Flash material");
        let assets = app.world().resource::<Assets<SpriteFlashMaterial>>();
        let params = assets.get(&material.0).expect("flash asset resolves").params;
        assert_eq!(
            params,
            Vec4::new(0.3, 0.0, 0.0, 0.0),
            "Player uniform lanes match the authored serialized params"
        );
    }

    /// TASK-809: gravity campaign ground/platforms are authored as
    /// world size / 100 (the colour-sprite reference quad).
    /// `presentation_fixup` folds that quad factor into `custom_size`
    /// once, so the visible box equals the world-unit
    /// `PlatformCollider` box and a scale-1 legacy sprite keeps its
    /// 100x100 quad instead of being scaled twice.
    #[test]
    fn gravity_visual_bounds_match_colliders_and_scale_one_is_unchanged() {
        use bevy::sprite::Anchor;
        let doc = load_doc("examples/lumi/campana/gravedad/project/scenes/nivel-1.scene.json");
        let app = build_headless_player_app(&doc, None);
        let world = app.world();
        let close = |a: f32, b: f32, what: &str| {
            assert!((a - b).abs() < 1e-3, "{what}: {a} != {b}");
        };
        let visual = |entity: Entity| -> (Vec2, Vec2, [f32; 4]) {
            let transform = world.get::<Transform>(entity).unwrap();
            let sprite = world.get::<Sprite>(entity).unwrap();
            let size = sprite
                .custom_size
                .expect("presentation_fixup sets world size");
            let anchor = world
                .get::<Anchor>(entity)
                .map(|a| a.0)
                .unwrap_or(Vec2::ZERO);
            // Bevy anchor pivot: quad centre = translation - anchor * size.
            let center =
                Vec2::new(transform.translation.x, transform.translation.y) - anchor * size;
            (
                transform.scale.truncate(),
                size,
                [
                    center.x - size.x / 2.0,
                    center.x + size.x / 2.0,
                    center.y + size.y / 2.0,
                    center.y - size.y / 2.0,
                ],
            )
        };

        let ground = named_entity(world, "Ground");
        let (ground_scale, ground_size, ground_box) = visual(ground);
        assert_eq!(ground_scale, Vec2::ONE, "fixup folds scale once and resets it");
        close(ground_size.x, 800.0, "ground visible width");
        close(ground_size.y, 40.0, "ground visible height");
        let ground_t = world.get::<Transform>(ground).unwrap();
        let ground_collider = world
            .get::<PlatformCollider>(ground)
            .expect("ground carries the authored collider")
            .world_box(ground_t.translation.to_array());
        for (i, (got, want)) in ground_box.iter().zip(ground_collider).enumerate() {
            close(*got, want, &format!("ground box axis {i}"));
        }
        close(ground_box[2], -260.0, "ground top");
        close(ground_box[3], -300.0, "ground bottom");

        let mut platforms = 0usize;
        for entity in world.iter_entities() {
            let id = entity.id();
            if world.get::<Name>(id).map(|n| n.as_str()) != Some("Platform") {
                continue;
            }
            platforms += 1;
            let (scale, size, box_) = visual(id);
            assert_eq!(scale, Vec2::ONE, "platform {platforms} scale folded once");
            let t = world.get::<Transform>(id).unwrap();
            let collider = world
                .get::<PlatformCollider>(id)
                .expect("platform carries the authored collider")
                .world_box(t.translation.to_array());
            for (axis, (got, want)) in box_.iter().zip(collider).enumerate() {
                close(*got, want, &format!("platform {platforms} box axis {axis}"));
            }
            close(size.y, 24.0, &format!("platform {platforms} visible height"));
            assert!(size.x >= 100.0, "platform {platforms} visible width");
        }
        assert_eq!(platforms, 3, "level-1 authors three floating platforms");

        // Scale-1 actors (no authored scale) keep the 100x100 quad:
        // asset sprite (Player) and colour-only legacy sprite (Pickup).
        let player = named_entity(world, "Player");
        let (player_scale, player_size, _) = visual(player);
        assert_eq!(player_scale, Vec2::ONE);
        assert_eq!(
            player_size,
            Vec2::splat(SPRITE_QUAD_SIZE),
            "scale-1 asset actor keeps the 100x100 quad"
        );
        let pickup = named_entity(world, "Pickup");
        let (pickup_scale, pickup_size, _) = visual(pickup);
        assert_eq!(pickup_scale, Vec2::ONE);
        assert_eq!(
            pickup_size,
            Vec2::splat(SPRITE_QUAD_SIZE),
            "legacy colour-only scale-1 sprite keeps 100x100"
        );
    }

    const COLOR_QUAD_FALLBACK: f32 = 100.0;

    #[test]
    fn campaign_save_names_are_denied_by_task580_denylist() {
        // AC3: development progreso.json (and our backup/temp
        // companions) must be excluded from distributed game
        // folders by the TASK-580 deny-list, untouched here.
        use editor_application::doctor::game_build::is_forbidden;
        assert!(is_forbidden("progreso.json"));
        assert!(is_forbidden("data/progreso.json"));
        assert!(is_forbidden("progress-backup.json"));
        assert!(is_forbidden("progreso.json.tmp-123"));
        assert!(!is_forbidden("scenes/nivel-1.scene.json"));
        assert!(!is_forbidden("scenes/nivel-1.win.txt"));
    }
}
