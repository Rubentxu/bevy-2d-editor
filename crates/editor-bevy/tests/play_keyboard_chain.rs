//! TASK-147: full Play chain — keyboard sensor producer → dirty
//! dispatch → actuator consumer → preview integrator.
//!
//! One scenario test over the real systems and the real built-in
//! `lga_recipe_jump` bundle: settle on the ground, hold ArrowRight
//! (continuous displacement, one activation-ring entry), release
//! (stops), tap Space grounded (jump, fall, land), press Space again
//! mid-air (no second jump).

use bevy::prelude::*;
use editor_bevy::actuator_bus::apply_actuator_outputs;
use editor_bevy::bevy_logic_binding::LogicBinding;
use editor_bevy::keyboard_state::update_keyboard_state;
use editor_bevy::logic_dispatch::{
    dispatch_dirty_bindings, emit_keyboard_sensor_events, mark_bindings_dirty,
};
use editor_bevy::preview_runtime::{Velocity, integrate_preview_velocity};
use editor_bevy::sensor_state_cache::SensorStateCache;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[path = "support/mod.rs"]
mod support;

fn fresh_session() {
    let session: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
        Arc::new(Mutex::new(support::FakeSessionWithDefaults::default()));
    editor_model::ports::install_composition_root(
        editor_model::ports::CompositionRoot::new().with_editor_session(session),
    );
}

fn ring_len() -> usize {
    editor_bevy::ports_bridge::with_session_mut(|s| s.logic_activation_ring_mut().len())
        .unwrap_or_default()
}

#[derive(Debug, Hash, PartialEq, Eq, Clone)]
struct PlayChain;

impl bevy::ecs::schedule::ScheduleLabel for PlayChain {
    fn dyn_clone(&self) -> Box<(dyn bevy::ecs::schedule::ScheduleLabel + 'static)> {
        Box::new(self.clone())
    }
}

#[test]
fn keyboard_hold_release_jump_and_midair_press() {
    fresh_session();

    let mut app = App::new();
    app.init_resource::<SensorStateCache>();
    app.init_resource::<Assets<Image>>();
    app.world_mut().insert_resource(Time::<Virtual>::default());
    // `Res<Time>` in the systems under test is the unparameterised
    // `Time<()>` clock (bevy_time's default generic), distinct from
    // `Time<Virtual>` — provide it too and advance both below.
    app.world_mut().insert_resource(Time::<()>::default());
    let mut buttons = ButtonInput::<KeyCode>::default();
    buttons.release_all();
    app.world_mut().insert_resource(buttons);

    // The real Play system chain, in order, on a private schedule so
    // the test controls Time exactly (Main's real-clock propagation
    // would overwrite advance_by).
    // The session registry (and the keyboard fallback / graph
    // registry) are thread-local; keep every system on this thread.
    // (WASM is single-threaded, so production is unaffected.)
    app.edit_schedule(PlayChain, |schedule| {
        schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
    });
    app.add_observer(mark_bindings_dirty);
    app.add_systems(
        PlayChain,
        (
            update_keyboard_state,
            emit_keyboard_sensor_events,
            dispatch_dirty_bindings,
            apply_actuator_outputs,
            integrate_preview_velocity,
        )
            .chain(),
    );

    // Player: 48x48 sprite authored at (-260,-199), recipe binding.
    let player = app
        .world_mut()
        .spawn((
            Transform::from_translation(Vec3::new(-260.0, -199.0, 0.0)),
            Sprite {
                custom_size: Some(Vec2::splat(48.0)),
                ..default()
            },
            Velocity {
                grounded: true,
                ..Default::default()
            },
            LogicBinding {
                asset_id: "lga_recipe_jump".to_string(),
                version: 1,
                dirty: true,
                binding_version: 1,
            },
        ))
        .id();
    // Ground: 64x32 tile scaled x14 at y=-240 → top at -224, x ±448.
    app.world_mut().spawn((
        Transform::from_translation(Vec3::new(0.0, -240.0, 0.0))
            .with_scale(Vec3::new(14.0, 1.0, 1.0)),
        Sprite {
            custom_size: Some(Vec2::new(64.0, 32.0)),
            ..default()
        },
    ));

    let frame = |app: &mut App| {
        app.world_mut()
            .get_resource_mut::<Time<Virtual>>()
            .unwrap()
            .advance_by(Duration::from_millis(16));
        app.world_mut()
            .get_resource_mut::<Time<()>>()
            .unwrap()
            .advance_by(Duration::from_millis(16));
        app.world_mut().run_schedule(PlayChain);
    };
    let frames = |app: &mut App, n: usize| {
        for _ in 0..n {
            frame(app);
        }
    };
    let pos = |app: &App| app.world().get::<Transform>(player).unwrap().translation;
    let vel = |app: &App| *app.world().get::<Velocity>(player).unwrap();
    let press = |app: &mut App, key: KeyCode| {
        app.world_mut()
            .get_resource_mut::<ButtonInput<KeyCode>>()
            .unwrap()
            .press(key);
    };
    let release = |app: &mut App, key: KeyCode| {
        app.world_mut()
            .get_resource_mut::<ButtonInput<KeyCode>>()
            .unwrap()
            .release(key);
    };

    // Phase 0: settle. Authored feet rest 1 px above the ground top;
    // gravity lands the player at center y = -224 + 24 = -200.
    frames(&mut app, 30);
    assert_eq!(pos(&app).x, -260.0);
    assert_eq!(pos(&app).y, -200.0, "resting center height");
    assert!(vel(&app).grounded);
    assert_eq!(vel(&app).linvel, Vec2::ZERO);

    // Phase 1: hold ArrowRight — displacement grows frame to frame;
    // the whole hold adds exactly one activation-ring entry (edge).
    let ring_before = ring_len();
    press(&mut app, KeyCode::ArrowRight);
    frames(&mut app, 15);
    let x_mid = pos(&app).x;
    frames(&mut app, 15);
    let x_held = pos(&app).x;
    assert!(x_mid > -260.0 + 20.0, "moving by mid-hold, x={x_mid}");
    assert!(
        x_held > x_mid + 20.0,
        "still displacing frame to frame, mid={x_mid} held={x_held}"
    );
    assert_eq!(pos(&app).y, -200.0, "running stays on the ground");
    assert_eq!(
        ring_len(),
        ring_before + 1,
        "one edge event per press, not one per held frame"
    );

    // Phase 2: release — movement stops.
    release(&mut app, KeyCode::ArrowRight);
    frames(&mut app, 5);
    let x_stopped = pos(&app).x;
    frames(&mut app, 25);
    assert_eq!(
        pos(&app).x,
        x_stopped,
        "released key must stop displacement"
    );
    assert_eq!(vel(&app).linvel.x, 0.0);

    // Phase 3: grounded Space tap jumps, rises, falls and lands.
    press(&mut app, KeyCode::Space);
    frames(&mut app, 2);
    release(&mut app, KeyCode::Space);
    let mut apex = pos(&app).y;
    for _ in 0..120 {
        frame(&mut app);
        apex = apex.max(pos(&app).y);
        if vel(&app).grounded {
            break;
        }
    }
    assert!(apex > -200.0 + 80.0, "jump rose, apex={apex}");
    assert!(vel(&app).grounded, "landed after the jump");
    assert_eq!(pos(&app).y, -200.0);

    // Phase 4: Space pressed again mid-air must not jump again.
    press(&mut app, KeyCode::Space);
    frames(&mut app, 2);
    release(&mut app, KeyCode::Space);
    // Wait for the falling half (vy < 0) while still airborne.
    for _ in 0..120 {
        frame(&mut app);
        if !vel(&app).grounded && vel(&app).linvel.y < 0.0 {
            break;
        }
    }
    assert!(!vel(&app).grounded, "airborne for the mid-air press");
    let vy_before = vel(&app).linvel.y;
    press(&mut app, KeyCode::Space);
    frames(&mut app, 2);
    let vy_after = vel(&app).linvel.y;
    release(&mut app, KeyCode::Space);
    assert!(
        vy_after < 100.0,
        "mid-air Space must not re-jump (vy {vy_before} -> {vy_after})"
    );
    // And it still lands normally afterwards.
    for _ in 0..120 {
        frame(&mut app);
        if vel(&app).grounded {
            break;
        }
    }
    assert!(vel(&app).grounded, "lands after the refused mid-air jump");
    assert_eq!(pos(&app).y, -200.0);

    // Phase 5 (TASK-452): grounded ArrowUp tap jumps too — the recipe
    // wires a second key_pressed sensor (ArrowUp) into the same gate
    // trigger port as Space.
    press(&mut app, KeyCode::ArrowUp);
    frames(&mut app, 2);
    release(&mut app, KeyCode::ArrowUp);
    let mut apex = pos(&app).y;
    for _ in 0..120 {
        frame(&mut app);
        apex = apex.max(pos(&app).y);
        if vel(&app).grounded && apex > -200.0 {
            break;
        }
    }
    assert!(apex > -200.0 + 80.0, "ArrowUp jump rose, apex={apex}");
}
