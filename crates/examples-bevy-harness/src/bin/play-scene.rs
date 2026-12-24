//! `play-scene` — play a match over an editor scene with scripted
//! inputs, on the shared production runtime (TASK-203).
//!
//! Loads an editor scene JSON (the committed
//! `examples/forest-adventure/scenes/level*.scene.json` shape, or
//! any scene authored through the public SDK/CLI surface), spawns
//! it through the harness loader under the shared `gameplay-runtime`
//! bundle — the same systems the editor preview and compiled
//! exports run — then feeds one `TickInput` per script token until
//! the match outcome is terminal or the script ends. Prints the
//! final `RESULT …` line and exits:
//!
//! - `0` — WIN (goal reached with every pickup collected)
//! - `1` — LOSE (hazard or enemy contact)
//! - `2` — script exhausted with the match still `playing`
//! - `3` — usage / IO / script-parse error
//!
//! Script tokens (whitespace- or comma-separated): `L` left,
//! `R` right, `J` jump, `RJ` right+jump, `LJ` left+jump,
//! `.`/`-`/`NONE` no input, `RESTART` restore the initial match
//! state (product restart, `HeadlessRunner::restart`).
//!
//! ```text
//! play-scene --scene examples/forest-adventure/scenes/level1.scene.json \
//!            --script examples/forest-adventure/scripts/win.txt
//! play-scene --scene <scene.json> --inputs "L,L,L,R,R,R,RJ,R,R"
//! play-scene --scene <scene.json> --script <file> --trace
//! ```

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

use bevy::prelude::*;
use examples_bevy_harness::{
    HeadlessRunner, MatchOutcome, PlayerController, TickInput, scene_asset_from_editor_scene_json,
};

const HELP: &str = "\
play-scene — play an editor scene match with scripted inputs (TASK-203)

Usage:
  play-scene --scene <scene.json> (--script <file> | --inputs <tokens>) [--trace]

Options:
  --scene <path>     Editor scene JSON to load (required)
  --script <path>    Input script file, one token per tick (see below)
  --inputs <tokens>  Inputs inline, comma/space separated
  --trace            Print one line per executed tick
  --help, -h         Show this help

Tokens: L (left), R (right), J (jump), RJ (right+jump), LJ (left+jump),
        . / - / NONE (no input), RESTART (restore initial match state).

Exit codes: 0 = WIN, 1 = LOSE, 2 = still playing at script end,
            3 = usage / IO / parse error.
";

#[derive(Debug, Clone, Copy)]
enum Action {
    Tick(TickInput),
    Restart,
}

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

fn player_position(runner: &HeadlessRunner) -> Option<(f32, f32)> {
    let world = runner.world();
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

fn fmt_player(runner: &HeadlessRunner) -> String {
    match player_position(runner) {
        Some((x, y)) => format!("({x},{y})"),
        None => "none".to_string(),
    }
}

struct Cli {
    scene: PathBuf,
    script_text: String,
    trace: bool,
}

fn parse_cli() -> Result<Option<Cli>, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut scene: Option<PathBuf> = None;
    let mut script: Option<PathBuf> = None;
    let mut inputs: Option<String> = None;
    let mut trace = false;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].clone();
        i += 1;
        match arg.as_str() {
            "--help" | "-h" => return Ok(None),
            "--trace" => trace = true,
            "--scene" | "--script" | "--inputs" => {
                let value = args
                    .get(i)
                    .ok_or_else(|| format!("missing value for `{arg}`"))?;
                i += 1;
                match arg.as_str() {
                    "--scene" => scene = Some(PathBuf::from(value)),
                    "--script" => script = Some(PathBuf::from(value)),
                    _ => inputs = Some(value.clone()),
                }
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    let scene = scene.ok_or("missing required --scene <scene.json>")?;
    let script_text = match (&script, &inputs) {
        (Some(path), None) => std::fs::read_to_string(path)
            .map_err(|e| format!("cannot read script {}: {e}", path.display()))?,
        (None, Some(text)) => text.clone(),
        (Some(_), Some(_)) => {
            return Err("pass only one of --script / --inputs".to_string());
        }
        (None, None) => {
            return Err("missing inputs: pass --script <file> or --inputs <tokens>".to_string());
        }
    };
    Ok(Some(Cli {
        scene,
        script_text,
        trace,
    }))
}

fn run(cli: &Cli) -> Result<i32, String> {
    let raw = std::fs::read_to_string(&cli.scene)
        .map_err(|e| format!("cannot read scene {}: {e}", cli.scene.display()))?;
    let doc: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|e| format!("scene {} is not JSON: {e}", cli.scene.display()))?;
    let actions = parse_script(&cli.script_text)?;
    if actions.is_empty() {
        return Err("script contains no actions".to_string());
    }
    let logical_path = cli.scene.display().to_string();
    let asset = scene_asset_from_editor_scene_json(&doc, &logical_path);
    let mut runner = HeadlessRunner::new(&BTreeMap::from([(logical_path, asset)]));

    for action in &actions {
        match action {
            Action::Restart => {
                runner.restart();
                if cli.trace {
                    println!("restart score=0 outcome=playing");
                }
            }
            Action::Tick(input) => {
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
                if state.outcome.is_terminal() {
                    break;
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
    Ok(match state.outcome {
        MatchOutcome::Win => 0,
        MatchOutcome::LoseHazard | MatchOutcome::LoseEnemy => 1,
        MatchOutcome::Playing => 2,
    })
}

fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if raw.iter().any(|a| a == "--version" || a == "-V") {
        println!("play-scene {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::from(0);
    }
    match parse_cli() {
        Ok(None) => {
            print!("{HELP}");
            ExitCode::from(0)
        }
        Ok(Some(cli)) => match run(&cli) {
            Ok(code) => ExitCode::from(code as u8),
            Err(message) => {
                eprintln!("play-scene: error: {message}");
                ExitCode::from(3)
            }
        },
        Err(message) => {
            eprintln!("play-scene: error: {message}\n\n{HELP}");
            ExitCode::from(3)
        }
    }
}
