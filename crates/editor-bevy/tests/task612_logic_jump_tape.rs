//! TASK-612 (BR-02) — una cinta idéntica (`reposo, Space, ArrowUp,
//! dirección`) hace saltar y aterrizar al actor con `LogicBinding`
//! (`lga_recipe_jump`, sin `PlayerController`) en los recorridos
//! Play/preview y harness de pruebas (`build_document_app`, stack
//! manual compartido); el recorrido Player/play-window lleva su
//! misma cinta en los tests del binario `play-window`.
//!
//! El controlador (evaluador de lógica) solo produce intenciones
//! (impulse / velocity_x); un único integrador por actor actualiza
//! la posición: el preview `Velocity` cuando no hay perfil de
//! plataforma, y `platform_profile_system` cuando el actor lleva
//! `PlatformProfile` (nunca ambos). Caso rojo reproducido antes del
//! arreglo: en preview el actor con perfil+ lógicaintegraba dos
//! veces (arco roto) y en el harness el actor quedaba inerte (el
//! loader ignora `editor.LogicBinding` y nadie evaluaba).

use std::time::Duration;

use bevy::prelude::*;
use editor_bevy::actuator_bus::apply_actuator_outputs;
use editor_bevy::adapter_impls::playtest_app::build_document_app;
use editor_bevy::bevy_logic_binding::LogicBinding;
use editor_bevy::keyboard_state::update_keyboard_state;
use editor_bevy::logic_dispatch::{
    dispatch_dirty_bindings, emit_keyboard_sensor_events, mark_bindings_dirty,
};
use editor_bevy::logic_evaluator::reset_headless_logic_state;
use editor_bevy::preview_runtime::{Velocity, integrate_preview_velocity};
use editor_bevy::sensor_state_cache::SensorStateCache;
use editor_model::ComponentInstance;
use editor_model::SceneDocument;
use editor_model::document::Entity;
use editor_model::ids::{LocalId, StableId};
use gameplay_runtime::components::{PlatformBody, PlatformCollider, PlatformProfile};
use gameplay_runtime::jump::{PlatformClock, platform_profile_system};
use gameplay_runtime::{JumpState, TickInput, apply_tick_input, restore_match_state};
use serde_json::json;
use std::sync::{Arc, Mutex};

#[path = "support/mod.rs"]
mod support;

fn fresh_session() {
    let session: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
        Arc::new(Mutex::new(support::FakeSessionWithDefaults::default()));
    editor_model::ports::install_composition_root(
        editor_model::ports::CompositionRoot::new().with_editor_session(session),
    );
}

#[derive(Debug, Hash, PartialEq, Eq, Clone)]
struct TapeChain;

impl bevy::ecs::schedule::ScheduleLabel for TapeChain {
    fn dyn_clone(&self) -> Box<(dyn bevy::ecs::schedule::ScheduleLabel + 'static)> {
        Box::new(self.clone())
    }
}

fn logic_binding() -> LogicBinding {
    LogicBinding {
        asset_id: "lga_recipe_jump".to_string(),
        version: 1,
        dirty: true,
        binding_version: 1,
    }
}

/// Play/preview tape over the REAL preview chain (keyboard sensor
/// producer → dirty dispatch → actuator consumer → preview
/// integrator) plus the shared platform integrator at the tail —
/// the registration `add_preview_gameplay_systems` composes in
/// Play (integrate_preview_velocity anchor before the shared step).
/// `with_profile` spawns the authored-profile variant
/// (`game.PlatformProfile` components) that used to integrate
/// twice.
fn preview_tape(with_profile: bool) -> Vec<(f32, f32)> {
    fresh_session();
    reset_headless_logic_state();

    let mut app = App::new();
    app.init_resource::<SensorStateCache>();
    app.init_resource::<Assets<Image>>();
    app.init_resource::<JumpState>();
    app.init_resource::<PlatformClock>();
    app.world_mut().insert_resource(Time::<Virtual>::default());
    app.world_mut().insert_resource(Time::<()>::default());
    let mut buttons = ButtonInput::<KeyCode>::default();
    buttons.release_all();
    app.world_mut().insert_resource(buttons);
    app.edit_schedule(TapeChain, |schedule| {
        schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
    });
    app.add_observer(mark_bindings_dirty);
    app.add_systems(
        TapeChain,
        (
            update_keyboard_state,
            emit_keyboard_sensor_events,
            dispatch_dirty_bindings,
            apply_actuator_outputs,
            integrate_preview_velocity,
            platform_profile_system,
        )
            .chain(),
    );

    // Player 48x48 at (0,-200): feet exactly on the ground top (-224).
    let mut player_cmd = app.world_mut().spawn_empty();
    player_cmd.insert((
        Transform::from_translation(Vec3::new(0.0, -200.0, 0.0)),
        Sprite {
            custom_size: Some(Vec2::splat(48.0)),
            ..default()
        },
        Velocity {
            grounded: true,
            ..Default::default()
        },
        logic_binding(),
    ));
    if with_profile {
        player_cmd.insert((
            PlatformProfile::default(),
            PlatformBody {
                grounded: true,
                ..PlatformBody::default()
            },
            PlatformCollider::new([24.0, 24.0], [0.0, 0.0], false).expect("valid collider"),
        ));
    }
    let player = player_cmd.id();
    // Ground: sprite floor for the preview integrator (top -224) and
    // an explicit solid collider for the platform integrator.
    app.world_mut().spawn((
        Transform::from_translation(Vec3::new(0.0, -240.0, 0.0))
            .with_scale(Vec3::new(14.0, 1.0, 1.0)),
        Sprite {
            custom_size: Some(Vec2::new(64.0, 32.0)),
            ..default()
        },
        PlatformCollider::new([448.0, 16.0], [0.0, 0.0], false).expect("valid collider"),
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
        app.world_mut().run_schedule(TapeChain);
    };
    let frames = |app: &mut App, n: usize| {
        for _ in 0..n {
            frame(app);
        }
    };
    let pos = |app: &App| {
        let t = app.world().get::<Transform>(player).unwrap().translation;
        (t.x, t.y)
    };
    let grounded = |app: &App| -> bool {
        if with_profile {
            app.world().get::<PlatformBody>(player).unwrap().grounded
        } else {
            app.world().get::<Velocity>(player).unwrap().grounded
        }
    };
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

    let mut trace: Vec<(f32, f32)> = Vec::new();
    let mut run = |app: &mut App, n: usize, trace: &mut Vec<(f32, f32)>| {
        for _ in 0..n {
            frame(app);
            trace.push(pos(app));
        }
    };

    // Reposo: authored placement already rests on the floor.
    frames(&mut app, 10);
    let rest = pos(&app);
    assert_eq!(
        rest,
        (0.0, -200.0),
        "rest position (profile={with_profile})"
    );
    assert!(grounded(&app), "resting grounded");

    for key in [KeyCode::Space, KeyCode::ArrowUp] {
        press(&mut app, key);
        run(&mut app, 2, &mut trace);
        release(&mut app, key);
        let mut apex = rest.1;
        let mut landed = false;
        for _ in 0..160 {
            frame(&mut app);
            let p = pos(&app);
            trace.push(p);
            apex = apex.max(p.1);
            if grounded(&app) {
                landed = true;
                break;
            }
        }
        let rise = apex - rest.1;
        assert!(
            (120.0..=175.0).contains(&rise),
            "{key:?} jump rise {rise} must match the shared 650/1400 arc \
             (profile={with_profile}, apex={apex})"
        );
        assert!(landed, "{key:?} must land again (profile={with_profile})");
        assert_eq!(
            pos(&app).1,
            rest.1,
            "{key:?} landing returns to rest height (profile={with_profile})"
        );
    }

    // Dirección: ArrowRight held moves, release stops.
    press(&mut app, KeyCode::ArrowRight);
    run(&mut app, 30, &mut trace);
    let x_held = pos(&app).0;
    assert!(
        x_held > rest.0 + 20.0,
        "ArrowRight displaces, x={x_held} (profile={with_profile})"
    );
    release(&mut app, KeyCode::ArrowRight);
    run(&mut app, 5, &mut trace);
    let x_stopped = pos(&app).0;
    run(&mut app, 25, &mut trace);
    assert_eq!(
        pos(&app).0,
        x_stopped,
        "release stops displacement (profile={with_profile})"
    );
    trace
}

#[test]
fn preview_tape_logic_only_actor_jumps_and_lands() {
    let _trace = preview_tape(false);
}

#[test]
fn preview_tape_profile_actor_integrates_once() {
    // AC1+single-integrator: authored PlatformProfile + LogicBinding
    // (no PlayerController) must jump/land with the same arc — the
    // platform integrator is the only one moving the actor.
    let _trace = preview_tape(true);
}

/// Harness/playtest document: LogicBinding-only Player (seeded quad
/// half 50 → rest centre y=-174 over the -224 ground top), ground
/// with an explicit solid collider. No `game.PlayerController`.
fn harness_doc() -> SceneDocument {
    let mut doc = SceneDocument::default();
    doc.scene_id = "scene-tape612".to_string();
    doc.entities.push(Entity {
        id: StableId::new("ent-player"),
        local_id: LocalId::new("ent-player"),
        name: "Player".to_string(),
        parent: None,
        components: vec![
            ComponentInstance {
                type_id: editor_model::schema::ComponentTypeId::new("editor.Name"),
                values: json!({ "name": "Player" }),
            },
            ComponentInstance {
                type_id: editor_model::schema::ComponentTypeId::new("editor.Transform2D"),
                values: json!({
                    "translation": { "x": 0.0, "y": -174.0 },
                    "rotation": 0.0,
                    "scale": { "x": 1.0, "y": 1.0 }
                }),
            },
            ComponentInstance {
                type_id: editor_model::schema::ComponentTypeId::new("editor.Sprite2D"),
                values: json!({
                    "asset": "",
                    "color": { "r": 0.2, "g": 0.4, "b": 0.9, "a": 1.0 },
                    "anchor": "Center"
                }),
            },
            ComponentInstance {
                type_id: editor_model::schema::ComponentTypeId::new("editor.LogicBinding"),
                values: json!({ "asset_id": "lga_recipe_jump", "version": 1 }),
            },
        ],
        extension_data: Default::default(),
    });
    doc.entities.push(Entity {
        id: StableId::new("ent-ground"),
        local_id: LocalId::new("ent-ground"),
        name: "Ground".to_string(),
        parent: None,
        components: vec![
            ComponentInstance {
                type_id: editor_model::schema::ComponentTypeId::new("editor.Name"),
                values: json!({ "name": "Ground" }),
            },
            ComponentInstance {
                type_id: editor_model::schema::ComponentTypeId::new("editor.Transform2D"),
                values: json!({
                    "translation": { "x": 0.0, "y": -244.0 },
                    "rotation": 0.0,
                    "scale": { "x": 896.0, "y": 40.0 }
                }),
            },
            ComponentInstance {
                type_id: editor_model::schema::ComponentTypeId::new("editor.Sprite2D"),
                values: json!({
                    "asset": "",
                    "color": { "r": 0.3, "g": 0.6, "b": 0.3, "a": 1.0 },
                    "anchor": "Center"
                }),
            },
            ComponentInstance {
                type_id: editor_model::schema::ComponentTypeId::new("game.PlatformCollider"),
                values: json!({
                    "half_width": 448.0, "half_height": 20.0,
                    "anchor_x": 0.0, "anchor_y": 0.0, "one_way": false
                }),
            },
        ],
        extension_data: Default::default(),
    });
    doc
}

/// Drive the identical tape on a fresh harness app; returns the
/// per-tick position trace for reload comparisons (AC3).
fn harness_tape(app: &mut App) -> Vec<(f32, f32)> {
    let player = app
        .world()
        .iter_entities()
        .find_map(|e| {
            let e = e.id();
            (app.world().get::<Name>(e).map(|n| n.as_str()) == Some("Player")).then_some(e)
        })
        .expect("player spawned by harness loader");
    let pos = |app: &App| {
        let t = app.world().get::<Transform>(player).unwrap().translation;
        (t.x, t.y)
    };
    let grounded = |app: &App| {
        app.world()
            .get::<PlatformBody>(player)
            .map(|b| b.grounded)
            .unwrap_or(false)
    };
    let tick = |app: &mut App, input: TickInput, trace: &mut Vec<(f32, f32)>| {
        apply_tick_input(app.world_mut(), &input);
        app.update();
        trace.push(pos(app));
    };

    let mut trace = Vec::new();
    tick(app, TickInput::NONE, &mut trace);
    tick(app, TickInput::NONE, &mut trace);
    let rest = pos(app);
    assert_eq!(rest, (0.0, -174.0), "harness rest on seeded collider");
    assert!(grounded(app), "harness rest grounded");

    for segment in ["Space", "ArrowUp"] {
        if segment == "Space" {
            tick(app, TickInput::JUMP, &mut trace);
        } else {
            // TickInput has no ArrowUp carrier: drive the same
            // ButtonInput the windowed routes read, one tick held.
            apply_tick_input(app.world_mut(), &TickInput::NONE);
            app.world_mut()
                .get_resource_mut::<ButtonInput<KeyCode>>()
                .unwrap()
                .press(KeyCode::ArrowUp);
            app.update();
            trace.push(pos(app));
            app.world_mut()
                .get_resource_mut::<ButtonInput<KeyCode>>()
                .unwrap()
                .release(KeyCode::ArrowUp);
        }
        let mut apex = rest.1;
        let mut landed = false;
        for _ in 0..40 {
            tick(app, TickInput::NONE, &mut trace);
            apex = apex.max(pos(app).1);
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
        assert_eq!(pos(app).1, rest.1, "{segment} landing returns to rest");
    }

    for _ in 0..5 {
        tick(app, TickInput::RIGHT, &mut trace);
    }
    let x_held = pos(app).0;
    assert!(x_held > rest.0 + 50.0, "ArrowRight displaces, x={x_held}");
    for _ in 0..3 {
        tick(app, TickInput::NONE, &mut trace);
    }
    let x_stopped = pos(app).0;
    for _ in 0..3 {
        tick(app, TickInput::NONE, &mut trace);
    }
    assert_eq!(pos(app).0, x_stopped, "release stops displacement");
    trace
}

#[test]
fn harness_tape_logic_binding_jumps_lands_and_reloads_clean() {
    fresh_session();
    reset_headless_logic_state();

    let doc = harness_doc();
    let mut app = build_document_app(&doc).expect("harness app builds");
    let trace1 = harness_tape(&mut app);

    // AC3: restart inside the same app (match reset restores the
    // seeded binding/body) reproduces the identical trace.
    restore_match_state(app.world_mut());
    let trace2 = harness_tape(&mut app);
    assert_eq!(trace2, trace1, "same-app restart leaves no residual state");

    // AC3: reload from scratch (fresh app, logic state reset)
    // reproduces the identical trace.
    reset_headless_logic_state();
    let mut app2 = build_document_app(&doc).expect("harness app rebuilds");
    let trace3 = harness_tape(&mut app2);
    assert_eq!(trace3, trace1, "fresh reload reproduces the tape exactly");
}
