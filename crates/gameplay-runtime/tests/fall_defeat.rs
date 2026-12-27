//! TASK-616 (L17-15 R22): falling out of the world must defeat.
//!
//! In the eight gravity campaign levels
//! (`examples/lumi/campana/gravedad/`, TASK-590) the player can
//! walk off either end of the ground and falls forever: the match
//! stays `playing` with y far below the world (observed past
//! y < -6900) and the screen shows only the falling player.
//!
//! These tests build each level's authored Player + Ground (the
//! entities that decide a fall) straight from its shipped scene
//! JSON through the runtime's own document parsers, drop the
//! pickups/enemy/goal (orthogonal to falling off an edge) and
//! hold one direction until the outcome latches. Expectations are
//! stated against the outcome wire name and the authored ground
//! bottom (centre -280, half height 20 → bottom -300 in all
//! eight levels), never against scene re-implementations.

use std::path::PathBuf;
use std::time::Duration;

use bevy::prelude::*;
use gameplay_runtime::components::{
    PlatformBody, PlatformCollider, PlatformProfile, parse_platform_collider,
    parse_platform_profile, parse_player_controller,
};
use gameplay_runtime::runtime::DEFAULT_TICK_DT_SECS;
use gameplay_runtime::{
    CampaignCatalog, CampaignProgress, CampaignRunner, FALL_MARGIN_BELOW_SURFACE, HudSnapshot,
    MatchOutcome, MatchState, OutcomeAction, Pickup, PlayerController, TickInput,
    add_manual_update_stack, apply_tick_input, reset_match_state, restore_match_state,
    set_manual_clock, snapshot_scene,
};

const LEVELS: [&str; 8] = [
    "nivel-1", "nivel-2", "nivel-3", "nivel-4", "nivel-5", "nivel-6", "nivel-7", "nivel-8",
];

/// Authored ground bottom shared by the eight gravity levels:
/// centre y -280 with half height 20.
const GROUND_BOTTOM_Y: f32 = -300.0;

fn workspace_path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn scene_json(level: &str) -> serde_json::Value {
    let rel = format!("examples/lumi/campana/gravedad/project/scenes/{level}.scene.json");
    let text =
        std::fs::read_to_string(workspace_path(&rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("parse {rel}: {e}"))
}

fn translation_of(doc: &serde_json::Value, name: &str) -> Vec3 {
    let entity = doc["entities"]
        .as_array()
        .expect("scene entities array")
        .iter()
        .find(|e| e["name"].as_str() == Some(name))
        .unwrap_or_else(|| panic!("entity {name} in scene"));
    let tr = entity["components"]
        .as_array()
        .expect("components array")
        .iter()
        .find(|c| c["type_id"].as_str() == Some("editor.Transform2D"))
        .expect("Transform2D component")["values"]["translation"]
        .clone();
    Vec3::new(
        tr["x"].as_f64().expect("x") as f32,
        tr["y"].as_f64().expect("y") as f32,
        0.0,
    )
}

fn component_values<'a>(
    doc: &'a serde_json::Value,
    name: &str,
    type_id: &str,
) -> &'a serde_json::Value {
    let entity = doc["entities"]
        .as_array()
        .expect("scene entities array")
        .iter()
        .find(|e| e["name"].as_str() == Some(name))
        .unwrap_or_else(|| panic!("entity {name} in scene"));
    entity["components"]
        .as_array()
        .expect("components array")
        .iter()
        .find(|c| c["type_id"].as_str() == Some(type_id))
        .unwrap_or_else(|| panic!("{type_id} on {name}"))
        .get("values")
        .expect("component values")
}

/// Manual-update app holding one authored level's Player + Ground.
fn level_app(level: &str) -> App {
    let doc = scene_json(level);
    let mut app = App::new();
    add_manual_update_stack(
        &mut app,
        Duration::from_secs_f32(DEFAULT_TICK_DT_SECS),
        true,
    );
    app.update(); // warm-up on the empty world
    let world = app.world_mut();
    let player_values = component_values(&doc, "Player", "game.PlayerController");
    let profile = parse_platform_profile(component_values(&doc, "Player", "game.PlatformProfile"));
    let player_collider =
        parse_platform_collider(component_values(&doc, "Player", "game.PlatformCollider"));
    world.spawn((
        Name::new("Player"),
        Transform::from_translation(translation_of(&doc, "Player")),
        parse_player_controller(player_values),
        profile,
        PlatformBody::default(),
        player_collider,
    ));
    let ground_collider =
        parse_platform_collider(component_values(&doc, "Ground", "game.PlatformCollider"));
    world.spawn((
        Name::new("Ground"),
        Transform::from_translation(translation_of(&doc, "Ground")),
        ground_collider,
    ));
    reset_match_state(world);
    app
}

fn player_y(app: &App) -> f32 {
    snapshot_scene(app.world())
        .translation("Player")
        .expect("player in snapshot")[1]
}

fn tick(app: &mut App, input: TickInput) {
    apply_tick_input(app.world_mut(), &input);
    set_manual_clock(
        app.world_mut(),
        Duration::from_secs_f32(DEFAULT_TICK_DT_SECS),
    );
    app.update();
}

/// Hold `input` until the outcome latches terminal (bounded);
/// returns every sampled (player y, outcome wire name) per tick.
fn run_until_terminal(app: &mut App, input: TickInput) -> Vec<(f32, String)> {
    let mut samples = Vec::new();
    for _ in 0..600 {
        tick(app, input);
        let state = app.world().resource::<MatchState>();
        samples.push((player_y(app), state.outcome.as_str().to_string()));
        if state.outcome.is_terminal() {
            break;
        }
    }
    samples
}

#[test]
fn fall_off_both_ends_defeats_in_all_eight_gravity_levels() {
    for level in LEVELS {
        for (label, input) in [("left", TickInput::LEFT), ("right", TickInput::RIGHT)] {
            let mut app = level_app(level);
            let samples = run_until_terminal(&mut app, input);
            let (last_y, last_outcome) = samples.last().expect("at least one tick");
            assert_eq!(
                last_outcome, "lose_fall",
                "{level} falling off the {label} end must defeat, last sample y={last_y}"
            );
            // Merely being below the authored ground bottom (airborne
            // past the edge, still recoverable-looking) is not yet the
            // defeat: some tick below the bottom must still read
            // playing, so a valid arc/low landing is not confused
            // with the fall out of the world.
            assert!(
                samples
                    .iter()
                    .any(|(y, outcome)| *y < GROUND_BOTTOM_Y && outcome == "playing"),
                "{level}/{label}: a tick below the ground bottom still reads playing \
                 before the fall limit latches"
            );
            assert!(
                *last_y < GROUND_BOTTOM_Y - 200.0,
                "{level}/{label}: defeat latches well below the ground (y={last_y})"
            );
            let state = app.world().resource::<MatchState>();
            assert!(state.outcome.is_terminal());
            assert_eq!(state.outcome, MatchOutcome::LoseFall);
            assert_eq!(state.outcome.as_str(), "lose_fall");
            assert_eq!(
                state.fall_limit_y,
                Some(GROUND_BOTTOM_Y - FALL_MARGIN_BELOW_SURFACE),
                "{level}: explicit scene limit below the authored ground bottom"
            );
            assert_eq!(
                state.outcome_tick,
                Some(samples.len() as u64),
                "{level}/{label}: outcome_tick is the latching tick"
            );
        }
    }
}

#[test]
fn valid_jump_and_low_platform_do_not_defeat() {
    // Custom gravity fixture: solid ground (top -260, bottom -300)
    // plus a low one-way platform (top -210). A full jump arc from
    // the ground and a landing on the low platform must both stay
    // `playing` (AC2: never confuse a jump or a low platform with
    // falling out of the world).
    let mut app = App::new();
    add_manual_update_stack(
        &mut app,
        Duration::from_secs_f32(DEFAULT_TICK_DT_SECS),
        true,
    );
    app.update();
    let world = app.world_mut();
    world.spawn((
        Name::new("Player"),
        Transform::from_translation(Vec3::new(-360.0, -240.0, 0.0)),
        PlayerController::default(),
        PlatformProfile::default(),
        PlatformBody::default(),
        PlatformCollider::default(),
    ));
    world.spawn((
        Name::new("Ground"),
        Transform::from_translation(Vec3::new(0.0, -280.0, 0.0)),
        PlatformCollider {
            half_size: [400.0, 20.0],
            anchor_offset: [0.0, 0.0],
            one_way: false,
        },
    ));
    world.spawn((
        Name::new("LowPlatform"),
        Transform::from_translation(Vec3::new(100.0, -222.0, 0.0)),
        PlatformCollider {
            half_size: [80.0, 12.0],
            anchor_offset: [0.0, 0.0],
            one_way: true,
        },
    ));
    reset_match_state(world);

    // Settle on the ground, then one full jump arc: rise well above
    // the lane, land again, still playing throughout.
    tick(&mut app, TickInput::NONE);
    tick(&mut app, TickInput::NONE);
    let lane_y = player_y(&app);
    tick(&mut app, TickInput::JUMP);
    let mut apex_y = f32::MIN;
    for _ in 0..20 {
        tick(&mut app, TickInput::NONE);
        apex_y = apex_y.max(player_y(&app));
        assert_eq!(
            app.world().resource::<MatchState>().outcome.as_str(),
            "playing",
            "valid jump arc must not defeat"
        );
    }
    assert!(
        apex_y > lane_y + 100.0,
        "jump rises well above the lane (lane {lane_y}, apex {apex_y})"
    );

    // Drop onto the low one-way platform from just above it: the
    // landing (standing origin -194, below the ground lane) is a
    // legitimate low surface, not a fall out of the world.
    {
        let world = app.world_mut();
        let player = world
            .iter_entities()
            .map(|e| e.id())
            .find(|e| {
                world
                    .get::<Name>(*e)
                    .is_some_and(|n| n.as_str() == "Player")
            })
            .expect("player entity");
        world.get_mut::<Transform>(player).unwrap().translation = Vec3::new(100.0, -160.0, 0.0);
    }
    for _ in 0..10 {
        tick(&mut app, TickInput::NONE);
    }
    let state = app.world().resource::<MatchState>();
    assert_eq!(
        state.outcome.as_str(),
        "playing",
        "landing on a low platform must not defeat"
    );
    assert!(
        (player_y(&app) - -194.0).abs() < 1.0,
        "standing on the low platform (origin -194), not the ground lane ({lane_y}): y={}",
        player_y(&app)
    );
}

#[test]
fn world_without_surfaces_keeps_falling_without_defeat() {
    // AC1 control: a world with no authored static surface has no
    // fall limit and keeps its previous behaviour — the player can
    // sit far below the campaign levels' ground line and the match
    // stays `playing`.
    let mut app = App::new();
    add_manual_update_stack(
        &mut app,
        Duration::from_secs_f32(DEFAULT_TICK_DT_SECS),
        true,
    );
    app.update();
    let world = app.world_mut();
    world.spawn((
        Name::new("Player"),
        Transform::from_translation(Vec3::new(0.0, -6900.0, 0.0)),
        PlayerController::default(),
    ));
    reset_match_state(world);
    for _ in 0..5 {
        tick(&mut app, TickInput::NONE);
    }
    let state = app.world().resource::<MatchState>();
    assert_eq!(
        state.outcome.as_str(),
        "playing",
        "a world with no explicit limit never defeats by falling"
    );
    assert!(player_y(&app) < -6000.0, "player still out below the world");
}

#[test]
fn restore_after_fall_defeat_resets_score_position_and_physics() {
    // The shared restart behind `R` (play-window/preview call
    // `restore_match_state`): after a fall defeat it must zero the
    // score, return the player to its spawn and reset velocity /
    // grounded so no stale fall speed survives (AC2).
    let mut app = App::new();
    add_manual_update_stack(
        &mut app,
        Duration::from_secs_f32(DEFAULT_TICK_DT_SECS),
        true,
    );
    app.update();
    let spawn = Vec3::new(-360.0, -240.0, 0.0);
    let world = app.world_mut();
    world.spawn((
        Name::new("Player"),
        Transform::from_translation(spawn),
        PlayerController::default(),
        PlatformProfile::default(),
        PlatformBody::default(),
        PlatformCollider::default(),
    ));
    world.spawn((
        Name::new("Ground"),
        Transform::from_translation(Vec3::new(0.0, -280.0, 0.0)),
        PlatformCollider {
            half_size: [400.0, 20.0],
            anchor_offset: [0.0, 0.0],
            one_way: false,
        },
    ));
    world.spawn((
        Name::new("Pickup"),
        Transform::from_translation(Vec3::new(-300.0, -244.0, 0.0)),
        Pickup,
    ));
    reset_match_state(world);

    // Collect the pickup on the lane (score 1), then fall out of
    // the world past the left end.
    for _ in 0..4 {
        tick(&mut app, TickInput::RIGHT);
    }
    assert_eq!(
        app.world().resource::<MatchState>().score,
        1,
        "pickup collected before the fall"
    );
    let samples = run_until_terminal(&mut app, TickInput::LEFT);
    assert_eq!(
        samples.last().map(|s| s.1.as_str()),
        Some("lose_fall"),
        "falling off the left end defeats"
    );

    restore_match_state(app.world_mut());
    let world = app.world();
    let state = world.resource::<MatchState>();
    assert_eq!(
        state.outcome.as_str(),
        "playing",
        "restart clears the defeat"
    );
    assert_eq!(state.score, 0, "restart zeroes the score");
    assert_eq!(state.tick, 0, "restart zeroes the match tick");
    assert_eq!(state.outcome_tick, None);
    let player = world
        .iter_entities()
        .map(|e| e.id())
        .find(|e| {
            world
                .get::<Name>(*e)
                .is_some_and(|n| n.as_str() == "Player")
        })
        .expect("player after restore");
    assert_eq!(
        world.get::<Transform>(player).unwrap().translation,
        spawn,
        "restart returns the player to its spawn"
    );
    let body = *world
        .get::<PlatformBody>(player)
        .expect("profile body after restore");
    assert_eq!(body.velocity, [0.0, 0.0], "restart zeroes fall velocity");
    assert!(!body.grounded, "restart must re-prove floor contact");
    let pickups = world
        .iter_entities()
        .filter(|e| world.get::<Pickup>(e.id()).is_some())
        .count();
    assert_eq!(pickups, 1, "restart respawns the collected pickup");

    // The restored run settles grounded again and stays playing
    // (no phantom fall defeat from the restored spawn).
    for _ in 0..3 {
        tick(&mut app, TickInput::NONE);
    }
    assert_eq!(
        app.world().resource::<MatchState>().outcome.as_str(),
        "playing",
        "restored run plays on from the spawn"
    );
}

#[test]
fn fall_defeat_preserves_campaign_progress_and_hud_shows_the_motive() {
    // AC3 at the shared-runtime level: the campaign runner treats
    // `lose_fall` as a defeat that retries the same level with all
    // prior progress intact, and the HUD snapshot line carries the
    // motive (`outcome=lose_fall`) — the same fields the preview
    // metrics and the play-scene RESULT line publish.
    let catalog_text = std::fs::read_to_string(workspace_path(
        "examples/lumi/campana/gravedad/project/campana.json",
    ))
    .expect("gravity campaign catalog");
    let catalog = CampaignCatalog::parse(&catalog_text, None).expect("catalog parses");
    assert_eq!(catalog.levels.len(), 8, "the eight gravity levels");
    let progress = CampaignProgress::new(&catalog.game_id, &catalog.game_id);
    let mut runner = CampaignRunner::new(catalog.clone(), progress);

    assert_eq!(
        runner.on_outcome("nivel-1", "win", 3, 3, 100),
        OutcomeAction::Advance {
            to: "nivel-2".to_string()
        }
    );
    assert_eq!(
        runner.on_outcome("nivel-2", MatchOutcome::LoseFall.as_str(), 1, 3, 50),
        OutcomeAction::RetrySameLevel,
        "a fall defeat retries the same level"
    );
    assert!(
        runner.progress.is_completed("nivel-1"),
        "earlier level progress survives the fall defeat"
    );
    assert_eq!(runner.progress.completed_count(&catalog), 1);
    assert_eq!(
        runner.resume_level(),
        Some("nivel-2".to_string()),
        "resume still points at the level that fell"
    );

    let hud = HudSnapshot::from_match(
        &catalog,
        &runner.progress,
        "nivel-2",
        1,
        3,
        MatchOutcome::LoseFall.as_str(),
    );
    assert!(
        hud.line().contains("outcome=lose_fall"),
        "HUD line shows the fall motive: {}",
        hud.line()
    );
}
