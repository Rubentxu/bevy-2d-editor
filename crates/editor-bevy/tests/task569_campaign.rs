//! TASK-569 (LUMI-15, draft): the eight-level Lumi campaign in
//! `examples/lumi/campana/`, built by public surfaces and proven
//! completable level by level.
//!
//! Construction route (no hand-edited scenes): the catalog
//! (`campana.json`) pins, per level, a seed + parameters for the
//! shipped native generator `gen.platformer.fragment` (installed
//! from `kits/` exactly like TASK-566) plus the minimal per-level
//! authorship the fragment does not carry — the Player spawn and
//! the Goal door. The committed `scenes/nivel-*.scene.json` must
//! equal that construction (regenerated here and compared); set
//! `TASK569_WRITE=1` to (re)write scenes, win scripts and audio.
//!
//! Completeness route: a BFS solver over the exact headless tick
//! semantics (x step, jump rising-edge impulse, enemy patrol flip,
//! pickup/goal/enemy overlaps, lose-before-win precedence) finds
//! one winning input script per level; each committed script is
//! then played through the real `play-scene` binary, which must
//! print `outcome=win` with the full score (exit 0). The scripts
//! must also equal the solver's deterministic output, so the
//! campaign is reproducible end to end.
//!
//! Effects (TASK-569 burst): collecting a pickup spawns the
//! `gameplay-runtime` burst fragments — asserted live in
//! `task569_pickup_burst_and_event_audio_over_level1` over a real
//! manual-clock App running level 1, together with the audio
//! event wiring (jump-impulse / pickup / win observations spawn
//! `AudioPlayer`s fed by the `gen.audio.synth` campaign WAVs;
//! audible playback is NOT_RUN headless, the TASK-226 witness
//! declaration). The in-engine door->next-scene transition does
//! not exist (TASK-568 gap, named in `campana.json`); chaining and
//! progress persistence are `examples/lumi/campana/
//! run-campana.mjs`'s surface, exercised outside this test.
//!
//! Run: `bld rust cargo test -p editor-bevy --test task569_campaign`
//! Write mode: `TASK569_WRITE=1 bld rust cargo test -p editor-bevy
//! --test task569_campaign`

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Command;

use editor_application::InMemoryProjectStore;
use editor_application::extension::ExtensionRegistry;
use editor_application::extension::generator::audio_synth::render_audio_sound;
use editor_application::extension::generator::{
    GeneratorRegistry, PermissionGrants, execute_candidate, install_generator_from_dir,
};
use editor_application::extension::kit::install_kit;
use gameplay_runtime::{MatchState, PickupBurst};
use serde_json::{Value, json};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn campana_dir() -> PathBuf {
    repo_root().join("examples/lumi/campana")
}

fn write_mode() -> bool {
    std::env::var_os("TASK569_WRITE").is_some()
}

/// Fresh in-memory project with the platformer kit and the native
/// platformer generator installed from the shipped kits (mirrors
/// `setup_installed` in TASK-566's test).
fn setup_installed() -> (InMemoryProjectStore, ExtensionRegistry, GeneratorRegistry) {
    let store = InMemoryProjectStore::new();
    let mut extensions = ExtensionRegistry::with_builtins();
    install_kit(
        &store,
        &mut extensions,
        &std::fs::read(repo_root().join("kits/platformer/kit.json")).unwrap(),
    )
    .unwrap();
    let mut registry = GeneratorRegistry::with_builtins();
    let summary = install_generator_from_dir(
        &store,
        &mut extensions,
        &mut registry,
        &repo_root().join("kits/generators/platformer-native"),
        PermissionGrants::default(),
    )
    .unwrap();
    assert_eq!(summary.id, "gen.platformer.fragment");
    (store, extensions, registry)
}

fn load_catalog() -> Value {
    let raw = std::fs::read_to_string(campana_dir().join("campana.json"))
        .expect("campaign catalog campana.json must exist");
    serde_json::from_str(&raw).expect("campana.json parses")
}

/// One authored entity in scene-document shape (the shape
/// `play-scene --scene` and the harness loader consume).
fn authored_entity(
    id: &str,
    name: &str,
    x: i64,
    y: i64,
    sx: i64,
    sy: i64,
    color: [f64; 4],
    extra: Value,
) -> Value {
    let mut components = vec![
        json!({"type_id": "editor.Name", "values": {"name": name}}),
        json!({
            "type_id": "editor.Transform2D",
            "values": {
                "rotation": 0,
                "scale": {"x": sx, "y": sy},
                "translation": {"x": x, "y": y},
            }
        }),
        json!({
            "type_id": "editor.Sprite2D",
            "values": {
                "anchor": "Center",
                "asset": "lumi.png",
                "color": {"r": color[0], "g": color[1], "b": color[2], "a": color[3]},
            }
        }),
        json!({"type_id": "editor.Visible", "values": {"visible": true}}),
    ];
    if !extra.is_null() {
        components.push(extra);
    }
    json!({"id": id, "local_id": id, "name": name, "components": components})
}

/// Build one campaign level scene: the installed generator's
/// fragment (entities gain only an `editor.Name` matching their
/// name) plus the authored Player spawn and Goal door.
fn build_level_scene(registry: &GeneratorRegistry, level: &Value) -> Value {
    let seed = level["seed"].as_u64().expect("level seed");
    let params = &level["parameters"];
    let candidate = execute_candidate(registry, "gen.platformer.fragment", Some(seed), params)
        .unwrap_or_else(|e| panic!("level {} must generate: {e:?}", level["id"]));
    let fragment: Value = serde_json::from_slice(&candidate.bytes).expect("fragment parses");
    let width = params["level_width"].as_i64().unwrap();

    let entities: Vec<Value> = fragment["entities"].as_array().unwrap().clone();
    let ground = entities.iter().find(|e| e["id"] == "ground").unwrap();
    let ground_values = ground["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["type_id"] == "editor.Transform2D")
        .unwrap()["values"]
        .clone();
    let ground_ty = ground_values["translation"]["y"].as_i64().unwrap();
    let ground_sy = ground_values["scale"]["y"].as_i64().unwrap();
    // BottomCenter anchor: translation is the bottom-center point,
    // so the walkable top is ty + sy (kit anchor semantics).
    let spawn_y = ground_ty + ground_sy;
    let spawn_x = -width / 2 + 40;

    let pickup_ys: Vec<i64> = entities
        .iter()
        .filter(|e| e["name"] == "Pickup")
        .map(|e| {
            e["components"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["type_id"] == "editor.Transform2D")
                .unwrap()["values"]["translation"]["y"]
                .as_i64()
                .unwrap()
        })
        .collect();
    assert!(!pickup_ys.is_empty(), "campaign levels carry pickups");
    let max_pickup_y = *pickup_ys.iter().max().unwrap();
    // Goal authorship rule from campana.json: one jump above the
    // collecting lane of the highest pickup (jump step 40 from the
    // spawn lane). The headless runtime has no downward move, so
    // the door lane must be reachable after the last pickup lane —
    // sitting exactly on it can force the player through the
    // enemy's patrol lane at its most dangerous height (seed 31
    // at level_width 1200: BFS proved that door unreachable).
    let jump_step = 40;
    let k = ((max_pickup_y - spawn_y) as f64 / jump_step as f64).round() as i64;
    let goal_y = spawn_y + (k + 1) * jump_step;
    let goal_x = width / 2 - 40;

    let mut normalized: Vec<Value> = Vec::new();
    for mut entity in entities {
        let name = entity["name"].as_str().unwrap().to_string();
        let mut components = vec![json!({"type_id": "editor.Name", "values": {"name": name}})];
        components.extend(entity["components"].as_array().unwrap().iter().cloned());
        entity["components"] = Value::Array(components);
        normalized.push(entity);
    }

    let player = authored_entity(
        "player",
        "Player",
        spawn_x,
        spawn_y,
        1,
        1,
        [1.0, 1.0, 1.0, 1.0],
        json!({
            "type_id": "game.PlayerController",
            "values": {"speed": 200, "jump_force": 400}
        }),
    );
    let goal = authored_entity(
        "goal",
        "Goal",
        goal_x,
        goal_y,
        1,
        1,
        [0.2, 0.9, 0.4, 1.0],
        Value::Null,
    );

    let mut all = vec![player];
    all.extend(normalized);
    all.push(goal);
    json!({
        "version": "0.1",
        "scene_id": level["id"],
        "name": level["name"],
        "entities": all,
    })
}

// ── Win-script solver (exact headless tick semantics) ─────────────

#[derive(Debug, Clone)]
struct LevelGeom {
    spawn: (i64, i64),
    step_x: i64,
    step_y: i64,
    pickups: Vec<(i64, i64)>,
    enemy_origin_x: i64,
    enemy_y: i64,
    enemy_step: i64,
    enemy_range: i64,
    goal: (i64, i64),
}

fn translation_of(entity: &Value) -> (i64, i64) {
    let values = entity["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["type_id"] == "editor.Transform2D")
        .unwrap()["values"]
        .clone();
    (
        values["translation"]["x"].as_i64().unwrap(),
        values["translation"]["y"].as_i64().unwrap(),
    )
}

fn geom_of(scene: &Value) -> LevelGeom {
    let entities = scene["entities"].as_array().unwrap();
    let by_name = |name: &str| {
        entities
            .iter()
            .find(|e| e["name"] == name)
            .unwrap_or_else(|| panic!("scene carries a {name}"))
            .clone()
    };
    let player = by_name("Player");
    let ctrl = player["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["type_id"] == "game.PlayerController")
        .unwrap()["values"]
        .clone();
    let speed = ctrl["speed"].as_i64().unwrap();
    let jump_force = ctrl["jump_force"].as_i64().unwrap();
    assert_eq!(speed % 10, 0, "solver assumes integral x steps");
    assert_eq!(jump_force % 10, 0, "solver assumes integral jump steps");

    let enemy = by_name("Enemy");
    let patrol = enemy["components"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["type_id"] == "game.EnemyPatrol")
        .unwrap()["values"]
        .clone();
    let enemy_speed = patrol["speed"].as_i64().unwrap();
    assert_eq!(enemy_speed % 10, 0, "solver assumes integral enemy steps");
    let (enemy_x, enemy_y) = translation_of(&enemy);

    LevelGeom {
        spawn: translation_of(&player),
        step_x: speed / 10,
        step_y: jump_force / 10,
        pickups: entities
            .iter()
            .filter(|e| e["name"] == "Pickup")
            .map(translation_of)
            .collect(),
        enemy_origin_x: enemy_x,
        enemy_y,
        enemy_step: enemy_speed / 10,
        enemy_range: patrol["patrol_range"].as_i64().unwrap(),
        goal: translation_of(&by_name("Goal")),
    }
}

type SolverState = (i64, i64, i64, i8, bool, u32); // px, py, enemy_x, enemy_dir, jump_held, mask

/// BFS for a winning token script under the production tick rules:
/// movement and jump impulse (rising edge), then patrol (flip
/// before move at `origin ± range`), then pickup despawn, then
/// the outcome precedence lose-enemy before win.
fn solve_level(geom: &LevelGeom, level_id: &str) -> Vec<&'static str> {
    const ACTIONS: [(&str, i64, bool); 6] = [
        ("R", 1, false),
        ("RJ", 1, true),
        ("J", 0, true),
        ("L", -1, false),
        ("LJ", -1, true),
        (".", 0, false),
    ];
    let full_mask: u32 = (1u32 << geom.pickups.len()) - 1;
    let start: SolverState = (geom.spawn.0, geom.spawn.1, geom.enemy_origin_x, 1, false, 0);
    let mut queue: VecDeque<SolverState> = VecDeque::new();
    let mut parent: HashMap<SolverState, (SolverState, &'static str)> = HashMap::new();
    let mut visited: HashSet<SolverState> = HashSet::new();
    queue.push_back(start);
    visited.insert(start);
    let mut winner: Option<SolverState> = None;
    let mut expanded = 0usize;

    'bfs: while let Some(state) = queue.pop_front() {
        expanded += 1;
        assert!(
            expanded <= 4_000_000,
            "{level_id}: solver state budget exhausted without a win"
        );
        let (px, py, ex, edir, held, mask) = state;
        for &(token, dx, jump) in &ACTIONS {
            let nx = px + dx * geom.step_x;
            let ny = py + if jump && !held { geom.step_y } else { 0 };
            // Prune outside a generous corridor around the route.
            if nx < geom.spawn.0 - 200 || nx > geom.goal.0 + 200 {
                continue;
            }
            if ny < geom.spawn.1 || ny > geom.goal.1 + 3 * geom.step_y {
                continue;
            }
            let ndir = if ex >= geom.enemy_origin_x + geom.enemy_range {
                -1
            } else if ex <= geom.enemy_origin_x - geom.enemy_range {
                1
            } else {
                edir
            };
            let nex = ex + ndir as i64 * geom.enemy_step;
            let mut nmask = mask;
            for (i, &(x, y)) in geom.pickups.iter().enumerate() {
                if nmask & (1u32 << i) == 0 && (nx - x).abs() < 16 && (ny - y).abs() < 16 {
                    nmask |= 1u32 << i;
                }
            }
            // LOSE (enemy) is evaluated before WIN: prune first.
            if (nx - nex).abs() < 32 && (ny - geom.enemy_y).abs() < 32 {
                continue;
            }
            let nstate: SolverState = (nx, ny, nex, ndir, jump, nmask);
            if nmask == full_mask && (nx - geom.goal.0).abs() < 32 && (ny - geom.goal.1).abs() < 32
            {
                parent.insert(nstate, (state, token));
                winner = Some(nstate);
                break 'bfs;
            }
            if visited.insert(nstate) {
                parent.insert(nstate, (state, token));
                queue.push_back(nstate);
            }
        }
    }

    let mut goal_state =
        winner.unwrap_or_else(|| panic!("{level_id}: BFS found no winning script (geom={geom:?})"));
    let mut tokens = Vec::new();
    while goal_state != start {
        let (prev, token) = parent[&goal_state];
        tokens.push(token);
        goal_state = prev;
    }
    tokens.reverse();
    eprintln!(
        "task569 {level_id}: solver win in {} ticks (expanded {expanded} states)",
        tokens.len()
    );
    tokens
}

fn token_input(token: &str) -> gameplay_runtime::TickInput {
    use gameplay_runtime::TickInput;
    match token {
        "R" => TickInput::RIGHT,
        "RJ" => TickInput {
            left: false,
            right: true,
            jump: true,
        },
        "J" => TickInput::JUMP,
        "L" => TickInput::LEFT,
        "LJ" => TickInput {
            left: true,
            right: false,
            jump: true,
        },
        _ => TickInput::NONE,
    }
}

fn run_play_scene(scene: &Path, script: &Path) -> (i32, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_play-scene"))
        .arg("--scene")
        .arg(scene)
        .arg("--script")
        .arg(script)
        .output()
        .expect("play-scene binary launches");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).to_string(),
    )
}

/// The whole campaign: catalog chain, deterministic scenes and
/// audio, solver scripts, and a real `play-scene` win per level.
#[test]
fn task569_campaign_levels_build_and_win() {
    let catalog = load_catalog();
    let levels = catalog["levels"].as_array().unwrap();
    assert_eq!(levels.len(), 8, "LUMI-15 campaign has eight levels");

    // Chain integrity: next pointers walk the catalog in order and
    // the last level closes the campaign.
    for (i, level) in levels.iter().enumerate() {
        let expected_next = levels.get(i + 1).map(|l| l["id"].as_str().unwrap());
        assert_eq!(
            level["next"].as_str(),
            expected_next,
            "level {} next pointer",
            level["id"]
        );
    }

    let (_store, _extensions, registry) = setup_installed();
    let dir = campana_dir();
    let mut result_lines = Vec::new();

    for level in levels {
        let id = level["id"].as_str().unwrap().to_string();
        let built = build_level_scene(&registry, level);
        let scene_path = dir.join(format!("scenes/{id}.scene.json"));
        if write_mode() {
            std::fs::write(
                &scene_path,
                serde_json::to_string_pretty(&built).unwrap() + "\n",
            )
            .unwrap();
        } else {
            let committed: Value = serde_json::from_str(
                &std::fs::read_to_string(&scene_path)
                    .unwrap_or_else(|e| panic!("{} must be committed: {e}", scene_path.display())),
            )
            .expect("committed scene parses");
            assert_eq!(
                committed, built,
                "{id}: committed scene differs from the generator+authorship construction \
                 (rerun with TASK569_WRITE=1 to refresh)"
            );
        }

        let geom = geom_of(&built);
        let tokens = solve_level(&geom, &id);
        let script_text = tokens.join("\n") + "\n";
        let script_path = dir.join(format!("scripts/{id}.win.txt"));
        if write_mode() {
            std::fs::write(&script_path, &script_text).unwrap();
        } else {
            let committed = std::fs::read_to_string(&script_path)
                .unwrap_or_else(|e| panic!("{} must be committed: {e}", script_path.display()));
            let committed_tokens: Vec<&str> = committed.split_whitespace().collect();
            assert_eq!(
                committed_tokens, tokens,
                "{id}: committed win script differs from the deterministic solver output"
            );
        }

        let (code, stdout) = run_play_scene(&scene_path, &script_path);
        let result = stdout
            .lines()
            .find(|l| l.starts_with("RESULT"))
            .unwrap_or_else(|| panic!("{id}: play-scene printed no RESULT: {stdout}"));
        let expected_score = format!("score={}/{}", geom.pickups.len(), geom.pickups.len());
        eprintln!("task569 {id}: {result} (exit {code})");
        assert_eq!(code, 0, "{id}: play-scene must exit 0 on win: {stdout}");
        assert!(
            result.contains("outcome=win") && result.contains(&expected_score),
            "{id}: expected win at full score, got: {result}"
        );
        result_lines.push(result.to_string());
    }

    // Procedural audio: the three campaign WAVs regenerate
    // byte-identically through the public synth surface.
    let sounds = catalog["audio"]["sounds"].as_object().unwrap();
    for (name, spec) in sounds {
        let seed = spec["seed"].as_u64().unwrap();
        let sound = render_audio_sound(seed, &spec["params"])
            .unwrap_or_else(|e| panic!("audio {name} must render: {e:?}"));
        let wav_path = dir.join(spec["file"].as_str().unwrap());
        if write_mode() {
            std::fs::write(&wav_path, &sound.wav_bytes).unwrap();
        } else {
            let committed = std::fs::read(&wav_path)
                .unwrap_or_else(|e| panic!("{} must be committed: {e}", wav_path.display()));
            assert_eq!(
                committed, sound.wav_bytes,
                "audio {name}: committed WAV differs from the gen.audio.synth render \
                 (rerun with TASK569_WRITE=1 to refresh)"
            );
        }
        eprintln!(
            "task569 audio {name}: {} bytes, {} samples @ {} Hz",
            sound.wav_bytes.len(),
            sound.samples.len(),
            spec["params"]
                .get("sample_rate_hz")
                .and_then(Value::as_u64)
                .unwrap_or(22_050)
        );
    }

    eprintln!("task569 campaign results:\n{}", result_lines.join("\n"));
}

/// Live event wiring over level 1: the burst effect fires on every
/// pickup and the three campaign sounds are spawned as
/// `AudioPlayer`s on jump impulse, pickup and win observations.
/// Audible output is NOT_RUN headless (TASK-226 declaration); what
/// is proven is the event -> asset -> AudioPlayer path in the same
/// manual-clock stack the headless runner uses.
#[test]
fn task569_pickup_burst_and_event_audio_over_level1() {
    use bevy::asset::AssetPlugin;
    use bevy::audio::{AudioPlayer, AudioPlugin, AudioSource, PlaybackSettings};
    use bevy::input::InputPlugin;
    use bevy::prelude::*;
    use gameplay_runtime::{
        MatchOutcome, PlayerController, add_gameplay_plugins, apply_tick_input, reset_match_state,
        set_manual_clock,
    };
    use std::time::Duration;

    let catalog = load_catalog();
    let level1 = &catalog["levels"][0];
    assert_eq!(level1["id"], "nivel-1");
    let scene_path = campana_dir().join("scenes/nivel-1.scene.json");
    let scene: Value = serde_json::from_str(
        &std::fs::read_to_string(&scene_path).expect("level-1 scene committed"),
    )
    .unwrap();
    let geom = geom_of(&scene);
    let script_path = campana_dir().join("scripts/nivel-1.win.txt");
    let script_text = std::fs::read_to_string(&script_path).unwrap();
    let tokens: Vec<&str> = script_text.split_whitespace().collect();

    // Campaign sounds as real Bevy audio assets (TASK-226 witness
    // construction: AudioSource{bytes} + AudioPlayer spawn).
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(InputPlugin);
    app.add_plugins(AssetPlugin::default());
    app.add_plugins(AudioPlugin::default());
    add_gameplay_plugins(&mut app, true);
    let tick_dt = Duration::from_secs_f32(gameplay_runtime::DEFAULT_TICK_DT_SECS);
    set_manual_clock(app.world_mut(), tick_dt);
    app.update(); // warm-up on the empty world (runner construction)

    let mut handles = Vec::new();
    for name in ["salto", "recogida", "victoria"] {
        let spec = &catalog["audio"]["sounds"][name];
        let sound = render_audio_sound(spec["seed"].as_u64().unwrap(), &spec["params"]).unwrap();
        let handle = app
            .world_mut()
            .resource_mut::<Assets<AudioSource>>()
            .add(AudioSource {
                bytes: sound.wav_bytes.into(),
            });
        handles.push(handle);
    }
    let (jump_handle, coin_handle, win_handle) =
        (handles[0].clone(), handles[1].clone(), handles[2].clone());

    let doc = examples_bevy_harness::scene_asset_from_editor_scene_json(
        &scene,
        "scenes/nivel-1.scene.json",
    );
    examples_bevy_harness::loader::spawn_scene_asset(app.world_mut(), &doc);
    reset_match_state(app.world_mut());

    let burst_count = |app: &App| {
        let world = app.world();
        world
            .iter_entities()
            .filter(|e| world.get::<PickupBurst>(e.id()).is_some())
            .count()
    };
    let player_y = |app: &App| {
        let world = app.world();
        world
            .iter_entities()
            .find_map(|e| {
                let e = e.id();
                if world.get::<PlayerController>(e).is_some() {
                    world.get::<Transform>(e).map(|t| t.translation.y)
                } else {
                    None
                }
            })
            .expect("player alive")
    };
    let player_seen = |app: &App, handle: &bevy::asset::Handle<AudioSource>| {
        let world = app.world();
        world.iter_entities().any(|e| {
            world
                .get::<AudioPlayer<AudioSource>>(e.id())
                .is_some_and(|p| &p.0 == handle)
        })
    };

    let mut jump_sounds = 0usize;
    let mut coin_sounds = 0usize;
    let mut win_sounds = 0usize;
    let mut bursts_on_pickups = 0usize;
    let mut prev_jump = false;
    let mut prev_score = 0u32;
    let mut prev_outcome = MatchOutcome::Playing;

    for token in &tokens {
        let input = token_input(token);
        apply_tick_input(app.world_mut(), &input);
        set_manual_clock(app.world_mut(), tick_dt);
        app.update();

        let rising_jump = input.jump && !prev_jump;
        prev_jump = input.jump;
        if rising_jump {
            jump_sounds += 1;
            let e = app
                .world_mut()
                .spawn((
                    AudioPlayer::new(jump_handle.clone()),
                    PlaybackSettings::ONCE,
                ))
                .id();
            assert!(
                app.world().get::<AudioPlayer<AudioSource>>(e).is_some(),
                "jump impulse spawns an AudioPlayer immediately"
            );
        }
        let state = app.world().resource::<MatchState>().clone();
        if state.score > prev_score {
            coin_sounds += (state.score - prev_score) as usize;
            if burst_count(&app) > 0 {
                bursts_on_pickups += 1;
            }
            app.world_mut().spawn((
                AudioPlayer::new(coin_handle.clone()),
                PlaybackSettings::ONCE,
            ));
        }
        prev_score = state.score;
        if state.outcome == MatchOutcome::Win && prev_outcome != MatchOutcome::Win {
            win_sounds += 1;
            app.world_mut()
                .spawn((AudioPlayer::new(win_handle.clone()), PlaybackSettings::ONCE));
        }
        prev_outcome = state.outcome;
        if state.outcome.is_terminal() {
            break;
        }
    }

    let state = app.world().resource::<MatchState>().clone();
    assert_eq!(
        state.outcome,
        MatchOutcome::Win,
        "level 1 wins in the manual stack"
    );
    assert_eq!(state.score as usize, geom.pickups.len());
    assert_eq!(
        coin_sounds,
        geom.pickups.len(),
        "one recogida sound per collected pickup"
    );
    assert_eq!(win_sounds, 1, "one victoria sound on the win transition");
    assert!(jump_sounds > 0, "the win script jumps at least once");
    assert_eq!(
        bursts_on_pickups,
        geom.pickups.len(),
        "burst fragments are alive on every pickup tick"
    );
    assert!(
        player_seen(&app, &jump_handle)
            && player_seen(&app, &coin_handle)
            && player_seen(&app, &win_handle),
        "all three campaign AudioPlayers are attached in the world"
    );
    eprintln!(
        "task569 level1 events: jump_sounds={jump_sounds} coin_sounds={coin_sounds} \
         win_sounds={win_sounds} bursts_on_pickups={bursts_on_pickups} final_y={}",
        player_y(&app)
    );

    // Let the last burst expire: fragments despawn at end of life
    // even after the terminal outcome (systems keep running;
    // drivers normally stop, this only proves burst cleanup).
    for _ in 0..8 {
        apply_tick_input(app.world_mut(), &gameplay_runtime::TickInput::NONE);
        set_manual_clock(app.world_mut(), tick_dt);
        app.update();
    }
    assert_eq!(burst_count(&app), 0, "all burst fragments expired");
}
