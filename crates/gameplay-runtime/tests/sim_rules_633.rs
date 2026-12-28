//! TASK-633 (SIM-06): versioned simulation rules.
//!
//! Covers the three acceptance criteria:
//! - AC1: one 100 ms token equals six 60 Hz steps with a
//!   single jump edge (clock, token expansion, platform jump
//!   transitions, held-input latch); the alternative routes
//!   win and the original nivel-3/5 scripts detect impact at
//!   60 Hz sampling (binary-level evidence lives in the
//!   campaign validator run; here the mechanism is pinned).
//! - AC2: a projectile and the pickup-burst timer conserve
//!   physical duration across versions; replay, campaign and
//!   version parsing stop typed on an unknown version.
//! - AC3: the same result across pause (gated step), restart
//!   (`reset_match_state` rerun) and level change (campaign
//!   runner advance), replayed at the 60 Hz version.
//!
//! Run: `bld rust cargo test -p gameplay-runtime --test sim_rules_633`
//! (with `CARGO_TARGET_DIR=$PWD/target`).

use std::time::Duration;

use bevy::input::InputPlugin;
use bevy::prelude::*;
use gameplay_runtime::components::{PlatformBody, PlatformCollider, PlatformProfile};
use gameplay_runtime::{
    BURST_LIFE_SECS, CampaignCatalog, CampaignProgress, CampaignRunner,
    DEFAULT_SIMULATION_RULES_VERSION, DEFAULT_TICK_DT_SECS, JumpState, LabEventKind, LabState,
    MatchState, NoStepAnchor, OutcomeAction, Pickup, PlayerController, Projectile, ReplayError,
    ReplayRecorder, ShotRequest, SimulationRulesVersion, TickInput, WorldStepClock,
    add_gameplay_systems_in, add_manual_update_stack, apply_tick_input, init_gameplay_resources,
    reset_match_state, restore_match_state, set_manual_clock, set_world_step_tick_dt,
    verify_replay,
};

const HISTORICAL: SimulationRulesVersion = SimulationRulesVersion::Historical10Hz;
const CURRENT: SimulationRulesVersion = SimulationRulesVersion::Current60Hz;

fn app_at(tick_dt: Duration) -> App {
    let mut app = App::new();
    add_manual_update_stack(&mut app, tick_dt, true);
    app.update(); // warm-up on the empty world
    app
}

fn tick(app: &mut App, tick_dt: Duration) {
    apply_tick_input(app.world_mut(), &TickInput::NONE);
    set_manual_clock(app.world_mut(), tick_dt);
    app.update();
}

// ── Version type: declaration, parsing, conversion ─────────────

#[test]
fn version_ids_ticks_and_token_steps_are_declared() {
    assert_eq!(HISTORICAL.id(), "sim-rules-v1-10hz");
    assert_eq!(CURRENT.id(), "sim-rules-v2-60hz");
    assert_eq!(
        DEFAULT_SIMULATION_RULES_VERSION, HISTORICAL,
        "absence reads as the historical version"
    );
    assert_eq!(
        HISTORICAL.tick_dt(),
        Duration::from_secs_f32(DEFAULT_TICK_DT_SECS)
    );
    assert_eq!(CURRENT.tick_dt(), Duration::from_secs_f32(1.0 / 60.0));
    assert_eq!(HISTORICAL.steps_per_100ms(), 1);
    assert_eq!(CURRENT.steps_per_100ms(), 6);
    assert_eq!(
        SimulationRulesVersion::from_tick_dt(HISTORICAL.tick_dt()),
        Some(HISTORICAL)
    );
    assert_eq!(
        SimulationRulesVersion::from_tick_dt(CURRENT.tick_dt()),
        Some(CURRENT)
    );
    assert_eq!(
        SimulationRulesVersion::from_tick_dt(Duration::from_secs_f32(0.05)),
        None,
        "non-canonical ticks declare no version"
    );
}

#[test]
fn version_parse_unknown_id_is_a_diagnostic_naming_supported_ids() {
    for version in SimulationRulesVersion::ALL {
        assert_eq!(SimulationRulesVersion::parse(version.id()), Ok(version));
    }
    let err = SimulationRulesVersion::parse("sim-rules-v9-9hz").unwrap_err();
    assert!(
        err.contains("sim-rules-v9-9hz"),
        "names the found id: {err}"
    );
    assert!(err.contains("sim-rules-v1-10hz"), "lists supported: {err}");
    assert!(err.contains("sim-rules-v2-60hz"), "lists supported: {err}");
}

#[test]
fn version_life_conversion_conserves_physical_duration() {
    assert_eq!(CURRENT.convert_life_ticks(10, HISTORICAL), 60);
    assert_eq!(HISTORICAL.convert_life_ticks(60, CURRENT), 10);
    assert_eq!(HISTORICAL.convert_life_ticks(10, HISTORICAL), 10);
    assert_eq!(CURRENT.convert_life_ticks(1, HISTORICAL), 6);
    assert_eq!(
        HISTORICAL.convert_life_ticks(1, CURRENT),
        1,
        "sub-unit lifetimes round to one tick, never zero"
    );
    assert_eq!(CURRENT.convert_life_ticks(0, HISTORICAL), 0);
    assert!((HISTORICAL.life_duration_secs(10) - 1.0).abs() < 1e-6);
    assert!((CURRENT.life_duration_secs(60) - 1.0).abs() < 1e-3);
    assert_eq!(CURRENT.ticks_for_duration(1.0), 60);
    assert_eq!(HISTORICAL.ticks_for_duration(1.0), 10);
}

#[test]
fn token_expansion_six_steps_single_edge_at_60hz() {
    let token = TickInput {
        left: false,
        right: true,
        jump: true,
    };
    let expanded = CURRENT.expand_token(token);
    assert_eq!(expanded.len(), 6, "100 ms == six steps at 60 Hz");
    assert_eq!(
        expanded[0], token,
        "first step carries the full token (the edge)"
    );
    for step in &expanded[1..] {
        assert!(step.right && !step.left, "direction held: {step:?}");
        assert!(!step.jump, "no second edge: {step:?}");
    }
    assert_eq!(
        expanded.iter().filter(|s| s.jump).count(),
        1,
        "exactly one jump edge per token"
    );
    assert_eq!(
        HISTORICAL.expand_token(token),
        vec![token],
        "historical version: one token, one tick, unchanged"
    );
    // The shared step clock agrees: 0.1 s fed at 1/60 ticks is
    // six consumable ticks, at 0.1 s it is one.
    assert_eq!(WorldStepClock::new(1.0 / 60.0).consume(0.1), 6);
    assert_eq!(WorldStepClock::new(0.1).consume(0.1), 1);
}

// ── AC2: projectile + burst physical duration ──────────────────

/// Queue one shot with `life_ticks` historical (100 ms) units and
/// return the Lab-tick offset at which its typed expiry fired.
fn shot_expiry_offset(tick_dt: Duration, life_ticks: u32) -> u64 {
    let mut app = app_at(tick_dt);
    app.world_mut().spawn((
        Name::new("Player"),
        Transform::default(),
        PlayerController::default(),
    ));
    let start = app.world().resource::<LabState>().tick();
    app.world_mut()
        .resource_mut::<LabState>()
        .queue_shot(ShotRequest {
            behavior: "gun".to_string(),
            from: [0.0, 0.0],
            velocity: [300.0, 0.0],
            life_ticks,
            half: 4.0,
        });
    for _ in 0..400 {
        tick(&mut app, tick_dt);
        let expired = app
            .world()
            .resource::<LabState>()
            .events_for("gun")
            .iter()
            .any(|e| matches!(e.kind, LabEventKind::ProjectileExpired { .. }));
        if expired {
            let event_tick = {
                let lab = app.world().resource::<LabState>();
                lab.events_for("gun")
                    .iter()
                    .find(|e| matches!(e.kind, LabEventKind::ProjectileExpired { .. }))
                    .expect("expiry event present")
                    .tick
            };
            return event_tick - start;
        }
    }
    panic!("shot with life_ticks={life_ticks} never expired at tick_dt={tick_dt:?}");
}

#[test]
fn projectile_life_conserves_physical_duration_across_versions() {
    let historical = HISTORICAL.tick_dt();
    let current = CURRENT.tick_dt();
    // life_ticks=10 historical units == 1.0 s of flight.
    let offset_10hz = shot_expiry_offset(historical, 10);
    let offset_60hz = shot_expiry_offset(current, 10);
    let physical_10hz = offset_10hz as f32 * historical.as_secs_f32();
    let physical_60hz = offset_60hz as f32 * current.as_secs_f32();
    assert!(
        (physical_10hz - physical_60hz).abs() <= historical.as_secs_f32(),
        "physical flight must conserve across versions: 10 Hz {offset_10hz} ticks \
         = {physical_10hz}s vs 60 Hz {offset_60hz} ticks = {physical_60hz}s"
    );
    // The spawned component at 60 Hz carries the converted life.
    let mut app = app_at(current);
    app.world_mut().spawn((
        Name::new("Player"),
        Transform::default(),
        PlayerController::default(),
    ));
    app.world_mut()
        .resource_mut::<LabState>()
        .queue_shot(ShotRequest {
            behavior: "gun".to_string(),
            from: [0.0, 0.0],
            velocity: [300.0, 0.0],
            life_ticks: 10,
            half: 4.0,
        });
    tick(&mut app, current); // spawn tick
    let mut lives = Vec::new();
    for e in app.world().iter_entities() {
        if let Some(p) = app.world().get::<Projectile>(e.id()) {
            lives.push(p.life_ticks);
        }
    }
    assert_eq!(
        lives,
        vec![60],
        "10 historical life units == 60 ticks at 60 Hz, got {lives:?}"
    );
}

#[test]
fn pickup_burst_timer_conserves_physical_duration_across_versions() {
    fn burst_life_ticks(tick_dt: Duration) -> u64 {
        let mut app = app_at(tick_dt);
        app.world_mut().spawn((
            Name::new("Player"),
            Transform::default(),
            PlayerController::default(),
        ));
        app.world_mut().spawn((
            Name::new("Pickup"),
            Transform::default(),
            Sprite::default(),
            Pickup,
        ));
        let mut ticks = 0u64;
        let mut saw_burst = false;
        for _ in 0..400 {
            tick(&mut app, tick_dt);
            ticks += 1;
            let bursts = app
                .world()
                .iter_entities()
                .filter(|e| {
                    app.world()
                        .get::<gameplay_runtime::PickupBurst>(e.id())
                        .is_some()
                })
                .count();
            if bursts > 0 {
                saw_burst = true;
            } else if saw_burst {
                return ticks;
            }
        }
        panic!("burst never expired at tick_dt={tick_dt:?}");
    }
    let historical = HISTORICAL.tick_dt();
    let current = CURRENT.tick_dt();
    let ticks_10hz = burst_life_ticks(historical);
    let ticks_60hz = burst_life_ticks(current);
    let physical_10hz = ticks_10hz as f32 * historical.as_secs_f32();
    let physical_60hz = ticks_60hz as f32 * current.as_secs_f32();
    assert!(
        (physical_10hz - BURST_LIFE_SECS).abs() <= historical.as_secs_f32() + 1e-4,
        "10 Hz burst physical life {physical_10hz}s vs BURST_LIFE_SECS {BURST_LIFE_SECS}"
    );
    assert!(
        (physical_60hz - BURST_LIFE_SECS).abs() <= historical.as_secs_f32() + 1e-4,
        "60 Hz burst physical life {physical_60hz}s vs BURST_LIFE_SECS {BURST_LIFE_SECS}"
    );
}

// ── AC1/AC3: platform jump through expanded tokens ─────────────

fn spawn_platform_player(app: &mut App) -> Entity {
    let world = app.world_mut();
    world.spawn((
        Name::new("Floor"),
        Transform::from_translation(Vec3::new(0.0, -244.0, 0.0)),
        PlatformCollider::new([448.0, 20.0], [0.0, 0.0], false).unwrap(),
    ));
    world
        .spawn((
            Name::new("Player"),
            Transform::from_translation(Vec3::new(0.0, -200.0, 0.0)),
            PlayerController::default(),
            PlatformProfile::default(),
            PlatformBody {
                grounded: true,
                ..PlatformBody::default()
            },
            PlatformCollider::new([24.0, 24.0], [0.0, 0.0], false).unwrap(),
        ))
        .id()
}

fn player_y(app: &App, player: Entity) -> f32 {
    app.world().get::<Transform>(player).unwrap().translation.y
}

/// Feed expanded 100 ms tokens; returns the per-token-end
/// player positions and the grounded→airborne transition count
/// observed step by step.
fn run_tokens(
    app: &mut App,
    player: Entity,
    tokens: &[TickInput],
    version: SimulationRulesVersion,
) -> (Vec<[f32; 3]>, usize) {
    let tick_dt = version.tick_dt();
    let mut ends = Vec::new();
    let mut launches = 0usize;
    let mut was_grounded = true;
    for token in tokens {
        for step in version.expand_token(*token) {
            apply_tick_input(app.world_mut(), &step);
            set_manual_clock(app.world_mut(), tick_dt);
            app.update();
            let grounded = app.world().get::<PlatformBody>(player).unwrap().grounded;
            if was_grounded && !grounded {
                launches += 1;
            }
            was_grounded = grounded;
        }
        ends.push(
            app.world()
                .get::<Transform>(player)
                .unwrap()
                .translation
                .to_array(),
        );
    }
    (ends, launches)
}

const RJ: TickInput = TickInput {
    left: false,
    right: true,
    jump: true,
};

#[test]
fn expanded_token_launches_exactly_one_jump_at_60hz() {
    let mut app = app_at(CURRENT.tick_dt());
    let player = spawn_platform_player(&mut app);
    reset_match_state(app.world_mut());
    // Settle onto the floor first (the spawned grounded flag
    // alone does not prove contact to the integrator).
    run_tokens(&mut app, player, &[TickInput::NONE; 2], CURRENT);
    let rest_y = player_y(&app, player);
    let mut tokens = vec![RJ];
    tokens.extend([TickInput::NONE; 14]);
    let (ends, launches) = run_tokens(&mut app, player, &tokens, CURRENT);
    assert_eq!(launches, 1, "one 100 ms RJ token == one jump");
    let apex = ends.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
    assert!(
        apex > rest_y + 100.0,
        "the single jump really flew: apex {apex} vs rest {rest_y}"
    );
    assert!(
        (ends.last().unwrap()[1] - rest_y).abs() < 0.5,
        "landed back at rest height: {:?} vs {rest_y}",
        ends.last().unwrap()
    );
}

#[test]
fn held_jump_input_still_launches_once_at_60hz() {
    // A driver presenting the held button on every step (no
    // expansion) must still see exactly one launch: the edge
    // latch (TASK-600) never re-fires while held.
    let mut app = app_at(CURRENT.tick_dt());
    let player = spawn_platform_player(&mut app);
    reset_match_state(app.world_mut());
    run_tokens(&mut app, player, &[TickInput::NONE; 2], CURRENT);
    let mut launches = 0usize;
    let mut was_grounded = true;
    for _ in 0..90 {
        apply_tick_input(app.world_mut(), &RJ);
        set_manual_clock(app.world_mut(), CURRENT.tick_dt());
        app.update();
        let grounded = app.world().get::<PlatformBody>(player).unwrap().grounded;
        if was_grounded && !grounded {
            launches += 1;
        }
        was_grounded = grounded;
    }
    assert_eq!(launches, 1, "held jump latches: exactly one launch");
}

#[test]
fn token_end_positions_match_between_versions() {
    // The same 100 ms token script at 10 Hz (one step per
    // token) and at 60 Hz (six expanded steps) lands the
    // platform actor at the same place at every token end.
    let tokens: Vec<TickInput> = [
        vec![TickInput::NONE; 2],
        vec![RJ],
        vec![TickInput::NONE; 12],
        vec![TickInput::RIGHT; 4],
        vec![RJ],
        vec![TickInput::NONE; 12],
    ]
    .concat();
    let mut traces = Vec::new();
    for version in [HISTORICAL, CURRENT] {
        let mut app = app_at(version.tick_dt());
        let player = spawn_platform_player(&mut app);
        reset_match_state(app.world_mut());
        let (ends, launches) = run_tokens(&mut app, player, &tokens, version);
        assert_eq!(launches, 2, "{version:?}: two jump tokens, two launches");
        traces.push(ends);
    }
    for (index, (a, b)) in traces[0].iter().zip(&traces[1]).enumerate() {
        for axis in 0..3 {
            assert!(
                (a[axis] - b[axis]).abs() < 0.5,
                "token {index} axis {axis}: 10 Hz {a:?} vs 60 Hz {b:?}"
            );
        }
    }
}

// ── AC3: pause, restart, level change at 60 Hz ─────────────────

#[derive(Resource)]
struct Gate {
    open: bool,
}

fn gate_open(gate: Res<Gate>) -> bool {
    gate.open
}

fn gated_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(InputPlugin);
    init_gameplay_resources(&mut app);
    app.insert_resource(Gate { open: true });
    add_gameplay_systems_in(
        &mut app,
        Update,
        gate_open,
        None::<NoStepAnchor>,
        None::<NoStepAnchor>,
        None::<NoStepAnchor>,
    );
    set_world_step_tick_dt(app.world_mut(), CURRENT.tick_dt());
    set_manual_clock(app.world_mut(), CURRENT.tick_dt());
    app.update(); // warm-up
    app
}

fn ac3_tokens() -> Vec<TickInput> {
    let mut tokens = vec![TickInput::NONE, RJ, TickInput::RIGHT, TickInput::RIGHT];
    tokens.extend([TickInput::NONE; 12]);
    tokens.push(RJ);
    tokens.extend([TickInput::RIGHT; 6]);
    tokens
}

#[test]
fn pause_with_pressed_jump_keeps_the_same_result_at_60hz() {
    let tokens = ac3_tokens();
    // Uninterrupted control run.
    let mut control = gated_app();
    let control_player = spawn_platform_player(&mut control);
    reset_match_state(control.world_mut());
    let (control_ends, _) = run_tokens(&mut control, control_player, &tokens, CURRENT);
    let control_state = control.world().resource::<MatchState>().clone();

    // Same run with a pause after token 4: RJ pressed
    // repeatedly while gated off, pending input discarded on
    // resume (the TASK-600 window behaviour), then continue.
    let mut paused = gated_app();
    let paused_player = spawn_platform_player(&mut paused);
    reset_match_state(paused.world_mut());
    let (first, _) = run_tokens(&mut paused, paused_player, &tokens[..4], CURRENT);
    paused.world_mut().resource_mut::<Gate>().open = false;
    for _ in 0..10 {
        apply_tick_input(paused.world_mut(), &RJ);
        set_manual_clock(paused.world_mut(), CURRENT.tick_dt());
        paused.update();
    }
    // TASK-600 pause discard (window behaviour): the pending
    // jump edge and the held Space are dropped; bodies and
    // velocities are untouched (that is the restart boundary,
    // not pause).
    if let Some(mut jump) = paused.world_mut().get_resource_mut::<JumpState>() {
        jump.pending_edge = false;
        jump.space_was_pressed = false;
    }
    if let Some(mut keys) = paused
        .world_mut()
        .get_resource_mut::<ButtonInput<KeyCode>>()
    {
        keys.release(KeyCode::Space);
    }
    paused.world_mut().resource_mut::<Gate>().open = true;
    let (rest, _) = run_tokens(&mut paused, paused_player, &tokens[4..], CURRENT);
    let paused_state = paused.world().resource::<MatchState>().clone();

    let mut paused_ends = first;
    paused_ends.extend(rest);
    assert_eq!(paused_ends.len(), control_ends.len());
    for (index, (a, b)) in control_ends.iter().zip(&paused_ends).enumerate() {
        for axis in 0..3 {
            assert!(
                (a[axis] - b[axis]).abs() < 1e-3,
                "token {index} axis {axis}: uninterrupted {a:?} vs paused {b:?}"
            );
        }
    }
    assert_eq!(
        (paused_state.score, paused_state.outcome, paused_state.tick),
        (
            control_state.score,
            control_state.outcome,
            control_state.tick
        ),
        "pause must not change score, outcome or physical tick count"
    );
}

fn find_player(app: &App) -> Entity {
    for e in app.world().iter_entities() {
        if let Some(name) = app.world().get::<Name>(e.id())
            && name.as_str() == "Player"
        {
            return e.id();
        }
    }
    panic!("Player entity exists");
}

#[test]
fn restart_reruns_to_the_identical_result_at_60hz() {
    let tokens = ac3_tokens();
    let mut app = gated_app();
    let player = spawn_platform_player(&mut app);
    // Capture the initial state once (reset_match_state);
    // the product restart is restore_match_state, which
    // respawns the capture (new entity ids) — re-find Player.
    reset_match_state(app.world_mut());
    let (first_ends, _) = run_tokens(&mut app, player, &tokens, CURRENT);
    let first_state = app.world().resource::<MatchState>().clone();
    restore_match_state(app.world_mut());
    let player = find_player(&app);
    let (second_ends, _) = run_tokens(&mut app, player, &tokens, CURRENT);
    let second_state = app.world().resource::<MatchState>().clone();
    assert_eq!(
        first_ends, second_ends,
        "restart reproduces every token end"
    );
    assert_eq!(
        (second_state.score, second_state.outcome, second_state.tick),
        (first_state.score, first_state.outcome, first_state.tick),
        "restart reproduces score/outcome/tick"
    );
}

#[test]
fn campaign_level_change_advances_once_under_declared_60hz() {
    let catalog = CampaignCatalog::parse(
        r#"{"campaign":"mini633","simulation_rules_version":"sim-rules-v2-60hz","levels":[
            {"id":"nivel-1","next":"nivel-2"},{"id":"nivel-2","next":null}]}"#,
        None,
    )
    .unwrap();
    assert_eq!(catalog.simulation_rules_version, CURRENT);
    let mut runner = CampaignRunner::new(catalog, CampaignProgress::new("mini633", "mini633"));
    let first = runner.on_outcome("nivel-1", "win", 1, 1, 37);
    assert_eq!(
        first,
        OutcomeAction::Advance {
            to: "nivel-2".to_string()
        },
        "a win opens the next level exactly once"
    );
    let again = runner.on_outcome("nivel-1", "win", 1, 1, 37);
    assert_eq!(again, OutcomeAction::AlreadyApplied, "no double advance");
}

// ── AC2: replay declaration + unknown version stops the load ───

fn record_player_run(version: SimulationRulesVersion) -> gameplay_runtime::Replay {
    let tick_dt = version.tick_dt();
    let mut app = app_at(tick_dt);
    app.world_mut().spawn((
        Name::new("Player"),
        Transform::default(),
        PlayerController::default(),
    ));
    let mut recorder =
        ReplayRecorder::new("sim633-world-v1", tick_dt).with_simulation_rules_version(version);
    for step in version.expand_token(TickInput::RIGHT) {
        recorder.record_tick(&mut app, step);
    }
    for step in version.expand_token(RJ) {
        recorder.record_tick(&mut app, step);
    }
    recorder.finish_with_app(&app).expect("recording finishes")
}

fn fresh_player_app(version: SimulationRulesVersion) -> App {
    let mut app = app_at(version.tick_dt());
    app.world_mut().spawn((
        Name::new("Player"),
        Transform::default(),
        PlayerController::default(),
    ));
    app
}

#[test]
fn replay_header_declares_the_recorded_rules_version() {
    for version in [HISTORICAL, CURRENT] {
        let replay = record_player_run(version);
        assert_eq!(
            replay.header.simulation_rules_version,
            version.id(),
            "{version:?} stamps its declared id"
        );
        assert_eq!(
            replay.header.tick_dt_nanos,
            version.tick_dt().as_nanos() as u64,
            "{version:?} stamps its canonical tick"
        );
        assert_eq!(
            replay.header.declared_rules_version(),
            Ok(version),
            "{version:?} parses back typed"
        );
        let mut app = fresh_player_app(version);
        let verdict = verify_replay(&mut app, &replay, "sim633-world-v1")
            .unwrap_or_else(|e| panic!("{version:?} replay verifies: {e}"));
        assert_eq!(verdict.ticks_verified, replay.ticks.len() as u64);
    }
}

#[test]
fn replay_unknown_rules_version_stops_before_any_tick() {
    let mut replay = record_player_run(HISTORICAL);
    let text = replay
        .to_json()
        .replace("sim-rules-v1-10hz", "sim-rules-v9-9hz");
    replay = gameplay_runtime::Replay::from_json(&text).expect("unknown id still parses as JSON");
    let err = replay.validate().unwrap_err();
    match &err {
        ReplayError::UnsupportedVersion { kind, found, .. } => {
            assert_eq!(kind, "simulation_rules");
            assert_eq!(found, "sim-rules-v9-9hz");
        }
        other => panic!("expected UnsupportedVersion, got {other:?}"),
    }
    let mut app = fresh_player_app(HISTORICAL);
    let err = verify_replay(&mut app, &replay, "sim633-world-v1").unwrap_err();
    assert!(
        matches!(err, ReplayError::UnsupportedVersion { .. }),
        "verification stops typed before tick 0: {err:?}"
    );
}

#[test]
fn replay_version_contradicting_tick_dt_is_refused() {
    let mut replay = record_player_run(HISTORICAL);
    replay.header.simulation_rules_version = CURRENT.id().to_string();
    let err = replay.validate().unwrap_err();
    let message = err.to_string();
    assert!(
        message.contains("refusing to reinterpret"),
        "diagnostic names the refusal: {message}"
    );
    assert!(
        message.contains(CURRENT.id()),
        "diagnostic names the declared version: {message}"
    );
}

#[test]
fn replay_without_version_field_reads_as_historical() {
    let replay = record_player_run(HISTORICAL);
    let mut doc: serde_json::Value =
        serde_json::from_str(&replay.to_json()).expect("recorded JSON parses");
    doc.get_mut("header")
        .unwrap()
        .as_object_mut()
        .unwrap()
        .remove("simulation_rules_version");
    let legacy = gameplay_runtime::Replay::from_json(&doc.to_string())
        .expect("pre-versioning file still parses");
    assert_eq!(
        legacy.header.simulation_rules_version,
        HISTORICAL.id(),
        "absence rule: historical"
    );
    legacy.validate().expect("historical absence validates");
}

// ── Campaign catalog declaration ───────────────────────────────

#[test]
fn campaign_catalog_declares_version_and_rejects_unknown() {
    let declared = CampaignCatalog::parse(
        r#"{"campaign":"x","simulation_rules_version":"sim-rules-v2-60hz","levels":[{"id":"n1"}]}"#,
        None,
    )
    .unwrap();
    assert_eq!(declared.simulation_rules_version, CURRENT);

    let absent =
        CampaignCatalog::parse(r#"{"campaign":"x","levels":[{"id":"n1"}]}"#, None).unwrap();
    assert_eq!(
        absent.simulation_rules_version, HISTORICAL,
        "absent field reads as historical (declared absence rule)"
    );

    let unknown = CampaignCatalog::parse(
        r#"{"campaign":"x","simulation_rules_version":"sim-rules-v9-9hz","levels":[{"id":"n1"}]}"#,
        None,
    )
    .unwrap_err();
    assert!(
        unknown.contains("sim-rules-v9-9hz")
            && unknown.contains("unknown simulation rules version"),
        "unknown version stops the load with a diagnostic: {unknown}"
    );

    let non_string = CampaignCatalog::parse(
        r#"{"campaign":"x","simulation_rules_version":60,"levels":[{"id":"n1"}]}"#,
        None,
    )
    .unwrap_err();
    assert!(
        non_string.contains("must be a string id"),
        "non-string declaration is diagnosed: {non_string}"
    );
}
