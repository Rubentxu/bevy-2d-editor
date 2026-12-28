//! `play-scene` — play a match over an editor scene with scripted
//! inputs, on the shared production runtime (TASK-203).
//!
//! Loads either an editor scene JSON (the committed
//! `examples/forest-adventure/scenes/level*.scene.json` shape, or
//! any scene authored through the public SDK/CLI surface) or a
//! BSN export (TASK-342: the committed
//! `examples/forest-adventure/export/level1.bsn` shape — one Rust
//! `spawn_*` function per entity, each spawning a `bsn_list!{...}`
//! block), spawns it through the harness loader under the shared
//! `gameplay-runtime` bundle — the same systems the editor preview
//! and compiled exports run — then feeds one `TickInput` per script
//! token until the match outcome is terminal or the script ends.
//! Prints the final `RESULT …` line and exits:
//!
//! - `0` — WIN (goal reached with every pickup collected)
//! - `1` — LOSE (hazard or enemy contact)
//! - `2` — script exhausted with the match still `playing`
//! - `3` — usage / IO / script-parse error
//!
//! This binary lives in `editor-bevy` (TASK-342) because the BSN
//! parser (`parse_bsn_text` / `scene_asset_from_bsn_ir`,
//! `bsn_import`) lives there too, and `editor-bevy` already depends
//! on the harness natively — the reverse dependency would be a
//! Cargo cycle.
//!
//! Script tokens (whitespace- or comma-separated): `L` left,
//! `R` right, `J` jump, `RJ` right+jump, `LJ` left+jump,
//! `.`/`-`/`NONE` no input, `RESTART` restore the initial match
//! state (product restart, `HeadlessRunner::restart`). A
//! `RESTART` token is honoured even after a terminal outcome
//! (tick tokens after a terminal outcome are skipped), so a
//! lose-then-restart-then-play script runs to its second match.
//!
//! TASK-633: a scene may declare its simulation rules version
//! (`simulation_rules_version` at the scene JSON top level).
//! Tokens are 100 ms currency: under the historical 10 Hz
//! version one token is one tick; under the 60 Hz version one
//! token expands to six steps with a single jump edge
//! ([`SimulationRulesVersion::expand_token`]). RESULT `ticks`
//! and trace lines count tokens (identical to ticks at
//! 10 Hz), while `tick=` trace numbers are token indices —
//! the physical step count lives in the match state. A scene
//! without the declaration runs the historical version; an
//! unknown declared id stops the load with a diagnostic.
//!
//! ```text
//! play-scene --scene examples/forest-adventure/scenes/level1.scene.json \
//!            --script examples/forest-adventure/scripts/win.txt
//! play-scene --bsn examples/forest-adventure/export/level1.bsn \
//!            --script examples/forest-adventure/scripts/win.txt
//! play-scene --scene <scene.json> --inputs "L,L,L,R,R,R,RJ,R,R"
//! play-scene --bsn <file.bsn> --script <file> --trace
//! ```

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

use bevy::prelude::*;
use editor_bevy::scene_asset::SceneAssetDocument;
use examples_bevy_harness::{
    HeadlessRunner, MatchOutcome, PlayerController, TickInput, scene_asset_from_editor_scene_json,
};
use gameplay_runtime::SimulationRulesVersion;

const HELP: &str = "\
play-scene — play an editor scene match with scripted inputs (TASK-203)

Usage:
  play-scene --scene <scene.json> (--script <file> | --inputs <tokens>) [--trace]
  play-scene --bsn <file.bsn>     (--script <file> | --inputs <tokens>) [--trace]

Options:
  --scene <path>     Editor scene JSON to load (mutually exclusive with --bsn)
  --bsn <path>       BSN export to load and play (mutually exclusive with --scene)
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

/// The simulation rules version a scene document declares
/// (TASK-633): absent reads as the historical version (the
/// declared absence rule), an unknown id is a load diagnostic.
fn declared_rules_version(
    doc: &serde_json::Value,
    path: &std::path::Path,
) -> Result<SimulationRulesVersion, String> {
    match doc.get("simulation_rules_version") {
        None => Ok(SimulationRulesVersion::Historical10Hz),
        Some(serde_json::Value::String(id)) => SimulationRulesVersion::parse(id)
            .map_err(|diagnostic| format!("scene {}: {diagnostic}", path.display())),
        Some(other) => Err(format!(
            "scene {}: simulation_rules_version must be a string id, found {other}",
            path.display()
        )),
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

/// Extract every `bsn_list!{ ... }` block from Rust spawn source
/// (the shape `bsn_codegen::emit_bsn_source_from_document` emits:
/// one `pub fn spawn_*` per entity). Brace matching respects
/// string literals and `//` line comments. Each block is returned
/// rewritten as a `bsn!{ ... }` block — the dialect
/// `editor_bevy::parse_bsn_text` parses.
fn extract_bsn_list_blocks(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut blocks = Vec::new();
    let mut i = 0usize;
    let mut in_string = false;
    let mut in_line_comment = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_line_comment {
            if b == b'\n' {
                in_line_comment = false;
            }
            i += 1;
            continue;
        }
        if in_string {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            in_line_comment = true;
            i += 2;
            continue;
        }
        if b == b'"' {
            in_string = true;
            i += 1;
            continue;
        }
        if text[i..].starts_with("bsn_list!") {
            let brace = i + "bsn_list!".len();
            if bytes.get(brace) == Some(&b'{') {
                let end = match find_block_end(bytes, brace) {
                    Some(end) => end,
                    None => break,
                };
                let mut rewritten = String::from("bsn!");
                rewritten.push_str(&text[brace..=end]);
                blocks.push(rewritten);
                i = end + 1;
                continue;
            }
        }
        i += 1;
    }
    blocks
}

/// Index of the `}` matching the `{` at `open`, respecting string
/// literals and `//` line comments.
fn find_block_end(bytes: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut in_string = false;
    let mut in_line_comment = false;
    let mut i = open;
    while i < bytes.len() {
        let b = bytes[i];
        if in_line_comment {
            if b == b'\n' {
                in_line_comment = false;
            }
        } else if in_string {
            if b == b'\\' {
                i += 1;
            } else if b == b'"' {
                in_string = false;
            }
        } else if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            in_line_comment = true;
            i += 1;
        } else if b == b'"' {
            in_string = true;
        } else if b == b'{' {
            depth += 1;
        } else if b == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

/// Load a `.bsn` export into the [`SceneAssetDocument`] the
/// harness loader spawns, reusing the product parser
/// (`parse_bsn_text` → `scene_asset_from_bsn_ir`, `bsn_import`).
///
/// The committed Forest Adventure export is Rust spawn source
/// with one `bsn_list!{...}` block per entity (DEFECTS.md D8 in
/// `examples/forest-adventure/`), so each block is parsed on its
/// own and the documents merged. A file with no `bsn_list!`
/// block parses as a single `bsn!{...}` document. The exporter
/// emits `game.*` gameplay components under their bare Rust
/// names (`PlayerController`, `EnemyPatrol`) and the importer
/// passes type ids through verbatim, so the `game.` prefix the
/// loader keys on is restored here.
fn load_bsn_document(text: &str, logical_path: &str) -> Result<SceneAssetDocument, String> {
    let blocks = extract_bsn_list_blocks(text);
    let mut merged: Option<SceneAssetDocument> = None;
    if blocks.is_empty() {
        let ir = editor_bevy::parse_bsn_text(text)
            .map_err(|e| format!("cannot parse BSN {logical_path}: {e:?}"))?;
        merged = Some(editor_bevy::scene_asset_from_bsn_ir(ir));
    } else {
        for block in &blocks {
            let ir = editor_bevy::parse_bsn_text(block)
                .map_err(|e| format!("cannot parse BSN {logical_path}: {e:?}"))?;
            let doc = editor_bevy::scene_asset_from_bsn_ir(ir);
            match &mut merged {
                None => merged = Some(doc),
                Some(acc) => {
                    acc.entities.extend(doc.entities);
                    acc.relationships.extend(doc.relationships);
                }
            }
        }
    }
    let mut doc = merged.ok_or_else(|| format!("no BSN scene found in {logical_path}"))?;
    for entity in &mut doc.entities {
        for component in &mut entity.components {
            let restored = match component.type_id.as_str() {
                "PlayerController" => Some("game.PlayerController"),
                "EnemyPatrol" => Some("game.EnemyPatrol"),
                _ => None,
            };
            if let Some(type_id) = restored {
                component.type_id = editor_model::schema::ComponentTypeId::new(type_id);
            }
        }
    }
    doc.logical_path = logical_path.to_string();
    Ok(doc)
}

#[derive(Debug, Clone)]
enum Source {
    Scene(PathBuf),
    Bsn(PathBuf),
}

impl Source {
    fn path(&self) -> &PathBuf {
        match self {
            Source::Scene(p) | Source::Bsn(p) => p,
        }
    }
}

struct Cli {
    source: Source,
    script_text: String,
    trace: bool,
}

fn parse_cli() -> Result<Option<Cli>, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut scene: Option<PathBuf> = None;
    let mut bsn: Option<PathBuf> = None;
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
            "--scene" | "--bsn" | "--script" | "--inputs" => {
                let value = args
                    .get(i)
                    .ok_or_else(|| format!("missing value for `{arg}`"))?;
                i += 1;
                match arg.as_str() {
                    "--scene" => scene = Some(PathBuf::from(value)),
                    "--bsn" => bsn = Some(PathBuf::from(value)),
                    "--script" => script = Some(PathBuf::from(value)),
                    _ => inputs = Some(value.clone()),
                }
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
    }
    let source = match (scene, bsn) {
        (Some(_), Some(_)) => {
            return Err("pass only one of --scene / --bsn".to_string());
        }
        (Some(path), None) => Source::Scene(path),
        (None, Some(path)) => Source::Bsn(path),
        (None, None) => {
            return Err("missing required --scene <scene.json> or --bsn <file.bsn>".to_string());
        }
    };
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
        source,
        script_text,
        trace,
    }))
}

fn run(cli: &Cli) -> Result<i32, String> {
    let path = cli.source.path();
    let actions = parse_script(&cli.script_text)?;
    if actions.is_empty() {
        return Err("script contains no actions".to_string());
    }
    let logical_path = path.display().to_string();
    let (asset, rules_version) = match &cli.source {
        Source::Scene(_) => {
            let raw = std::fs::read_to_string(path)
                .map_err(|e| format!("cannot read scene {}: {e}", path.display()))?;
            let doc: serde_json::Value = serde_json::from_str(&raw)
                .map_err(|e| format!("scene {} is not JSON: {e}", path.display()))?;
            let version = declared_rules_version(&doc, path)?;
            (
                scene_asset_from_editor_scene_json(&doc, &logical_path),
                version,
            )
        }
        Source::Bsn(_) => {
            let raw = std::fs::read_to_string(path)
                .map_err(|e| format!("cannot read BSN {}: {e}", path.display()))?;
            (
                load_bsn_document(&raw, &logical_path)?,
                SimulationRulesVersion::Historical10Hz,
            )
        }
    };
    let mut runner = HeadlessRunner::with_tick_dt(
        &BTreeMap::from([(logical_path, asset)]),
        rules_version.tick_dt_secs(),
    );

    // TASK-633: tokens are 100 ms currency. RESULT `ticks` and
    // trace lines count tokens (at 10 Hz one token is one tick,
    // so historical output is unchanged); a 60 Hz token feeds
    // six steps with a single jump edge and feeding stops at
    // the first terminal step inside the token.
    let mut tokens_run: u64 = 0;
    for action in &actions {
        match action {
            Action::Restart => {
                runner.restart();
                tokens_run = 0;
                if cli.trace {
                    println!("restart score=0 outcome=playing");
                }
            }
            Action::Tick(input) => {
                // Once the match is terminal, tick tokens are
                // skipped (the outcome no longer changes) but
                // the scan continues so a later RESTART is
                // honoured and the second match plays out.
                if runner.match_state().outcome.is_terminal() {
                    continue;
                }
                tokens_run += 1;
                for step in rules_version.expand_token(*input) {
                    runner.tick(step);
                    if runner.match_state().outcome.is_terminal() {
                        break;
                    }
                }
                let state = runner.match_state();
                if cli.trace {
                    println!(
                        "tick={} player={} score={}/{} outcome={}",
                        tokens_run,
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
    let ticks = tokens_run;
    println!(
        "RESULT outcome={} score={}/{} ticks={} player={} scene={}",
        state.outcome.as_str(),
        state.score,
        state.total_pickups,
        ticks,
        fmt_player(&runner),
        path.display()
    );
    Ok(match state.outcome {
        MatchOutcome::Win => 0,
        MatchOutcome::LoseHazard
        | MatchOutcome::LoseEnemy
        | MatchOutcome::LoseFall
        | MatchOutcome::LoseHealth => 1,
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
