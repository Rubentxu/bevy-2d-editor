//! TASK-789 — first-divergence localisation across Play,
//! headless and the exported player binary.
//!
//! AC1: the stepped Play tape and the headless tape capture
//! the same typed frames (`capture_tick_frame`) in lockstep
//! with the TASK-788 debug inspection (tick advances exactly
//! once per tape step; gravity rides the inspection snapshot
//! synced with the frame). A gravity fork injected mid-tape
//! in one leg is named at its exact tick, actor and field,
//! with expected vs observed values.
//! AC2/AC3: Play (preview, paused + one step per tick — the
//! banner route) and headless (manual stack) run the same
//! jump tape under the same declared fixed step and compare
//! equal over position, velocity, grounded/collision,
//! gravity, camera, events, score/outcome/inventory, with
//! animation honestly NOT_RUN (no leg publishes playback for
//! this fixture). The exported leg runs the real distributed
//! player template (`play-window --headless --trace`, built
//! by cargo as `CARGO_BIN_EXE_play-window` — never a test
//! profile standing in for it) against the `play-scene`
//! headless binary on the same platformer scene and script;
//! only trace-observable fields compare there, the rest are
//! declared NOT_RUN in the verdict. A missing exported
//! binary is NOT_RUN, never a pass.
//!
//! Run: `bld rust cargo test -p editor-bevy --test first_divergence_profiles`

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use bevy::input::InputPlugin;
use bevy::prelude::*;
use editor_bevy::preview_runtime::{capture_tick_frame, play_tick_inspection, request_play_step};
use editor_bevy::{PlayMode, PlayPhase, PlaySession, add_preview_gameplay_systems};
use gameplay_runtime::components::{PlatformBody, PlatformCollider, PlatformProfile};
use gameplay_runtime::first_divergence::{DivergenceVerdict, RunDeclaration, compare_runs};
use gameplay_runtime::{
    DEFAULT_TICK_DT_SECS, PlayerController, SimulationRulesVersion, TickInput,
    add_manual_update_stack, apply_tick_input, reset_match_state, set_manual_clock,
};

const FINGERPRINT: &str = "task789-jump-world-v1";
const SEED: u64 = 42;
const REST_Y: f32 = -200.0;

fn tick_dt() -> Duration {
    Duration::from_secs_f32(DEFAULT_TICK_DT_SECS)
}

fn declaration(tape_ticks: u64) -> RunDeclaration {
    RunDeclaration {
        world_fingerprint: FINGERPRINT.to_string(),
        seed: SEED,
        tick_dt_nanos: tick_dt().as_nanos() as u64,
        simulation_rules_version: SimulationRulesVersion::Historical10Hz.id().to_string(),
        tape_ticks,
    }
}

/// The TASK-788 jump fixture shape (same world in both
/// profiles — the differential premise) plus the identical
/// camera both legs observe.
fn spawn_jump_world(app: &mut App) {
    let collider = |half: [f32; 2]| PlatformCollider::new(half, [0.0, 0.0], false).unwrap();
    let world = app.world_mut();
    world.spawn((
        Name::new("Floor"),
        Transform::from_translation(Vec3::new(0.0, -244.0, 0.0)),
        collider([448.0, 20.0]),
    ));
    world.spawn((
        Name::new("Player"),
        Transform::from_translation(Vec3::new(0.0, REST_Y, 0.0)),
        PlayerController::default(),
        PlatformProfile::default(),
        PlatformBody {
            grounded: true,
            ..PlatformBody::default()
        },
        collider([24.0, 24.0]),
        gameplay_runtime::Inventory::default(),
    ));
    world.spawn((
        Camera2d,
        Transform::from_translation(Vec3::new(40.0, 9.0, 999.0)),
    ));
    reset_match_state(world);
}

fn build_headless_jump() -> App {
    let mut app = App::new();
    add_manual_update_stack(&mut app, tick_dt(), true);
    app.update();
    spawn_jump_world(&mut app);
    app
}

fn build_preview_jump() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(InputPlugin);
    app.world_mut().insert_resource(PlayMode::Playing);
    add_preview_gameplay_systems(&mut app);
    set_manual_clock(app.world_mut(), tick_dt());
    app.update();
    spawn_jump_world(&mut app);
    app
}

/// Settle, run right, one-tick jump tap at index 3, then ride
/// the arc down (the TASK-788 tape shape).
fn tape() -> Vec<TickInput> {
    let mut tape = vec![
        TickInput::NONE,
        TickInput::NONE,
        TickInput::RIGHT,
        TickInput {
            left: false,
            right: true,
            jump: true,
        },
        TickInput::RIGHT,
        TickInput::RIGHT,
    ];
    tape.extend(std::iter::repeat_n(TickInput::NONE, 14));
    tape
}

fn player_entity(app: &App) -> Entity {
    app.world()
        .iter_entities()
        .map(|e| e.id())
        .find(|e| app.world().get::<Name>(*e).map(|n| n.as_str()) == Some("Player"))
        .expect("player spawned")
}

/// Headless leg. `inject` forks the player's gravity before
/// that tick's update (the AC1 injected divergence).
fn run_headless(
    tape: &[TickInput],
    inject: Option<(u64, f32)>,
) -> Vec<gameplay_runtime::first_divergence::TickFrame> {
    let mut app = build_headless_jump();
    let player = player_entity(&app);
    let mut frames = Vec::with_capacity(tape.len());
    for (index, input) in tape.iter().enumerate() {
        if let Some((at, gravity)) = inject {
            if at == index as u64 {
                app.world_mut()
                    .get_mut::<PlatformProfile>(player)
                    .expect("player profile")
                    .gravity = gravity;
            }
        }
        apply_tick_input(app.world_mut(), input);
        set_manual_clock(app.world_mut(), tick_dt());
        app.update();
        frames.push(capture_tick_frame(app.world(), index as u64));
    }
    frames
}

/// Play leg through the paused banner route (TASK-788): one
/// step request per tape tick. Returns the frames plus the
/// debug inspection snapshot taken after each step, so the
/// test can pin cinta/tick/estado sync.
fn run_play(
    tape: &[TickInput],
) -> (
    Vec<gameplay_runtime::first_divergence::TickFrame>,
    Vec<serde_json::Value>,
) {
    let mut app = build_preview_jump();
    app.world_mut().insert_resource(PlaySession {
        attempt: 1,
        phase: PlayPhase::Ready,
        paused: true,
        ..PlaySession::default()
    });
    let mut frames = Vec::with_capacity(tape.len());
    let mut inspections = Vec::with_capacity(tape.len());
    for (index, input) in tape.iter().enumerate() {
        request_play_step(app.world_mut());
        apply_tick_input(app.world_mut(), input);
        set_manual_clock(app.world_mut(), tick_dt());
        app.update();
        frames.push(capture_tick_frame(app.world(), index as u64));
        inspections.push(play_tick_inspection(app.world()));
    }
    (frames, inspections)
}

fn equal_verdict(
    verdict: &DivergenceVerdict,
) -> (
    &[String],
    &[gameplay_runtime::first_divergence::NotRunField],
) {
    match verdict {
        DivergenceVerdict::Equal {
            compared_fields,
            not_run_fields,
            ..
        } => (compared_fields, not_run_fields),
        DivergenceVerdict::Diverged(d) => panic!("expected equal runs, diverged: {}", d.summary()),
    }
}

#[test]
fn play_and_headless_tapes_compare_equal_and_debug_view_stays_in_sync() {
    let inputs = tape();
    let headless = run_headless(&inputs, None);
    let (play, inspections) = run_play(&inputs);

    // AC1 sync: the debug inspection tick advances exactly
    // once per tape step (no skipped/doubled tick on the
    // stepped route), and the gravity the debug view shows is
    // the gravity the tape frame captured that same tick.
    let mut previous_tick: Option<u64> = None;
    for (index, snap) in inspections.iter().enumerate() {
        let snap_tick = snap["tick"].as_u64().expect("inspection tick");
        if let Some(prev) = previous_tick {
            assert_eq!(
                snap_tick,
                prev + 1,
                "inspection tick advances once per tape step at index {index}: {snap}"
            );
        }
        previous_tick = Some(snap_tick);
        let frame_gravity = play[index].actors["Player"].gravity;
        let snap_gravity = snap["actor"]["gravity"].as_f64().map(|g| g as f32);
        assert_eq!(
            snap_gravity, frame_gravity,
            "debug gravity syncs with tape frame at index {index}: {snap}"
        );
        assert_eq!(
            play[index].tick, index as u64,
            "tape frame carries its 0-based index at {index}"
        );
    }

    // AC2 (in-process legs): same declaration, equal frames
    // over every jointly observed field.
    let verdict = compare_runs(
        &declaration(inputs.len() as u64),
        &headless,
        &declaration(inputs.len() as u64),
        &play,
    );
    let (compared, not_run) = equal_verdict(&verdict);
    for field in [
        "presence",
        "gravity",
        "translation.x",
        "translation.y",
        "velocity.x",
        "velocity.y",
        "grounded",
        "camera.x",
        "camera.y",
        "events",
        "score",
        "total_pickups",
        "outcome",
        "inventory",
    ] {
        assert!(compared.contains(&field.to_string()), "compared: {field}");
    }
    // No leg publishes animation playback for this fixture:
    // declared NOT_RUN, never counted as compared.
    assert!(
        not_run.iter().any(|f| f.field == "animation.playing"),
        "animation is honest NOT_RUN here: {not_run:?}"
    );
    assert!(
        !compared.contains(&"animation.playing".to_string()),
        "NOT_RUN fields are never claimed as compared"
    );
}

#[test]
fn injected_gravity_divergence_is_localised_to_exact_tick_actor_and_field() {
    let inputs = tape();
    let expected = run_headless(&inputs, None);
    // Fork gravity mid-arc (index 4: the tick after the
    // index-3 jump tap, airborne under gravity).
    let actual = run_headless(&inputs, Some((4, 1540.0)));

    let verdict = compare_runs(
        &declaration(inputs.len() as u64),
        &expected,
        &declaration(inputs.len() as u64),
        &actual,
    );
    let DivergenceVerdict::Diverged(d) = &verdict else {
        panic!("expected divergence, got {verdict:?}");
    };
    assert_eq!(d.tick, 4, "first divergent tick: {}", d.summary());
    assert_eq!(d.actor.as_deref(), Some("Player"));
    assert_eq!(d.field, "gravity");
    assert_eq!(d.expected, "1400");
    assert_eq!(d.observed, "1540");

    // The injection physically landed that same tick: the
    // integrated velocity already parts beyond the declared
    // 1e-3 wu/s tolerance (140 extra * 0.1 s = 14 wu/s).
    let e_vy = expected[4].actors["Player"].velocity.expect("vy")[1];
    let a_vy = actual[4].actors["Player"].velocity.expect("vy")[1];
    assert!(
        (e_vy - a_vy).abs() > 1e-3,
        "velocity.y parts at the injected tick: expected {e_vy}, actual {a_vy}"
    );
    // And the prefix before tick 4 is untouched.
    assert_eq!(
        expected[..4],
        actual[..4],
        "prefix before injection is identical"
    );
}

// ─── Exported leg: the distributed player template ───────────────────

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Run a play binary headless with `--trace` over tokens.
/// A missing binary is an honest NOT_RUN (typed here, never a
/// silent pass and never a test profile standing in for the
/// distributed executable).
fn run_binary_trace(
    binary: Option<&Path>,
    args: &[String],
) -> Result<Vec<gameplay_runtime::first_divergence::TickFrame>, String> {
    let Some(binary) = binary else {
        return Err(
            "NOT_RUN: exported player binary not found (build play-window or pass its path)"
                .to_string(),
        );
    };
    let output = Command::new(binary).args(args).output().map_err(|e| {
        format!(
            "NOT_RUN: exported binary {} failed to launch: {e}",
            binary.display()
        )
    })?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    editor_bevy::play_script::parse_trace_frames(&text)
}

fn binary_declaration(scene: &Path, frames: usize) -> RunDeclaration {
    // Both binary legs declare the same contract before the
    // comparison: same scene fingerprint, same script tokens
    // (100 ms trace currency), same produced tape length.
    RunDeclaration {
        world_fingerprint: format!("scene:{}", scene.display()),
        seed: SEED,
        tick_dt_nanos: 100_000_000,
        simulation_rules_version: "trace-token-100ms".to_string(),
        tape_ticks: frames as u64,
    }
}

#[test]
fn exported_player_trace_matches_headless_binary_on_observable_fields() {
    let scene = repo_root().join("examples/lumi-derivado/scenes/nivel-1.scene.json");
    let scene_arg = scene.to_string_lossy().into_owned();
    // Short non-terminal prefix of the committed win script
    // shape (run right, two jump taps): stays `playing`, so
    // every token produces exactly one trace frame per leg.
    let inputs = "R,R,R,R,RJ,R,R,RJ,R,R";

    let headless = run_binary_trace(
        Some(Path::new(env!("CARGO_BIN_EXE_play-scene"))),
        &[
            "--scene".to_string(),
            scene_arg.clone(),
            "--inputs".to_string(),
            inputs.to_string(),
            "--trace".to_string(),
        ],
    )
    .expect("play-scene headless trace parses");
    let exported = run_binary_trace(
        Some(Path::new(env!("CARGO_BIN_EXE_play-window"))),
        &[
            "--scene".to_string(),
            scene_arg,
            "--headless".to_string(),
            "--inputs".to_string(),
            inputs.to_string(),
            "--trace".to_string(),
        ],
    )
    .expect("exported player trace parses");

    assert!(
        !headless.is_empty() && headless.iter().all(|f| f.outcome == "playing"),
        "fixture script stays playing on every tick"
    );
    assert_eq!(
        exported.len(),
        headless.len(),
        "both binaries produce one trace frame per token"
    );

    let verdict = compare_runs(
        &binary_declaration(&scene, headless.len()),
        &headless,
        &binary_declaration(&scene, exported.len()),
        &exported,
    );
    let (compared, not_run) = equal_verdict(&verdict);
    for field in [
        "translation.x",
        "translation.y",
        "score",
        "total_pickups",
        "outcome",
    ] {
        assert!(compared.contains(&field.to_string()), "compared: {field}");
    }
    // The trace emits no velocity/gravity/camera/animation/
    // events/inventory: NOT_RUN for the exported comparison,
    // declared in the verdict — not counted as equal.
    for field in [
        "velocity.x",
        "gravity",
        "camera.x",
        "animation.playing",
        "events",
        "inventory",
    ] {
        assert!(
            not_run.iter().any(|f| f.field == field),
            "{field} is NOT_RUN on the trace surface: {not_run:?}"
        );
        assert!(
            !compared.contains(&field.to_string()),
            "{field} must not be claimed compared from trace output"
        );
    }
}

#[test]
fn missing_exported_binary_is_not_run_never_a_pass() {
    let err = run_binary_trace(None, &[])
        .expect_err("a missing exported executable must not produce frames");
    assert!(
        err.contains("NOT_RUN"),
        "missing executable is declared NOT_RUN: {err}"
    );
}
