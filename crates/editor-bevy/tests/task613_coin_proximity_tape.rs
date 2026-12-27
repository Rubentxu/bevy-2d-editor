//! TASK-613 (BR-03) — las recetas `coin` (`sensor.collision` →
//! `coin_collected`) y `proximity` (`sensor.proximity` →
//! `player_nearby`) se prueban con la misma cinta por paso en
//! Play/preview (productor posicional real + dispatch) y en el
//! harness de pruebas (`build_document_app`); el recorrido
//! Player/play-window lleva la suya en los tests del binario.
//!
//! Cada cinta recorre: fuera → borde (gap == umbral 2: proximity
//! NO dispara; toque exacto: coin SÍ, inclusivo) → dentro (una
//! sola activación pese a permanecer) → salida → cruce rápido
//! (salta de un lado al otro en un tick: el barrido del paso lo
//! registra) → salida → dentro. El registro observable
//! (`SensorActivationLog`) guarda actor (dueño del sensor),
//! emisor (objetivo emparejado), tick, nodo y señal.
//!
//! Rojo previo al arreglo: en el harness la instantánea posicional
 //! nunca se producía (evaluador headless sin snapshot: sensores
 //! inertes) y no existía registro actor/emisor/tick.

use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use editor_bevy::actuator_bus::apply_actuator_outputs;
use editor_bevy::adapter_impls::playtest_app::build_document_app;
use editor_bevy::bevy_logic_binding::LogicBinding;
use editor_bevy::logic_dispatch::{dispatch_dirty_bindings, mark_bindings_dirty};
use editor_bevy::logic_evaluator::reset_headless_logic_state;
use editor_bevy::positional_sensors::{
    PositionalSensorSnapshot, SensorActivationLog, update_positional_sensors,
};
use editor_bevy::sensor_state_cache::SensorStateCache;
use editor_model::document::Entity as DocEntity;
use editor_model::ids::{LocalId, StableId};
use editor_model::{ComponentInstance, SceneDocument};
use gameplay_runtime::{MatchState, TickInput, apply_tick_input};
use serde_json::json;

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
    fn dyn_clone(&self) -> Box<dyn bevy::ecs::schedule::ScheduleLabel + 'static> {
        Box::new(self.clone())
    }
}

fn binding(asset_id: &str) -> LogicBinding {
    LogicBinding {
        asset_id: asset_id.to_string(),
        version: 1,
        dirty: false,
        binding_version: 1,
    }
}

/// One tape step expectation: (coin value, proximity gap, coin edge, proximity edge).
type StepExpect = (f32, f32, bool, bool);

const TAPE: [(f32, StepExpect); 10] = [
    // dx, (coin, prox gap, coin edge, prox edge)
    (200.0, (0.0, 160.0, false, false)), // fuera
    (42.0, (0.0, 2.0, false, false)),    // borde: gap == umbral (estricto)
    (40.0, (1.0, 0.0, true, true)),      // borde: toque exacto (inclusivo)
    (0.0, (1.0, 0.0, false, false)),     // dentro
    (0.0, (1.0, 0.0, false, false)),     // dentro (permanece: sin nuevo borde)
    (200.0, (0.0, 160.0, false, false)), // salida
    (300.0, (0.0, 260.0, false, false)), // fuera, mismo lado más lejos
    (-200.0, (1.0, 0.0, true, true)),    // cruce rápido en un tick (barrido)
    (-200.0, (0.0, 160.0, false, false)), // salida tras el cruce
    (0.0, (1.0, 0.0, true, true)),       // dentro de nuevo
];

fn sprite40() -> Sprite {
    Sprite {
        custom_size: Some(Vec2::splat(40.0)),
        ..default()
    }
}

/// Play/preview tape over the REAL positional producer + dirty
/// dispatch + actuator consumer chain. Owners are 40×40 boxes at
/// the origin (half 20); the target is a 40×40 `Player` whose x is
/// set per step (the tape offsets above are centre distances).
/// No `MatchState` resource: the producer tick falls back to its
/// per-step counter — step index, same numbering as the harness
/// tape (whose `MatchState.tick` counts completed steps).
#[test]
fn preview_tape_coin_and_proximity_outside_edge_inside_exit_fast_crossing() {
    fresh_session();
    reset_headless_logic_state();

    let mut app = App::new();
    app.init_resource::<SensorStateCache>();
    app.init_resource::<PositionalSensorSnapshot>();
    app.init_resource::<SensorActivationLog>();
    app.init_resource::<Assets<Image>>();
    app.world_mut().insert_resource(Time::<Virtual>::default());
    app.world_mut().insert_resource(Time::<()>::default());
    app.edit_schedule(TapeChain, |schedule| {
        schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
    });
    app.add_observer(mark_bindings_dirty);
    app.add_systems(
        TapeChain,
        (
            update_positional_sensors,
            dispatch_dirty_bindings,
            apply_actuator_outputs,
        )
            .chain(),
    );

    let coin = app
        .world_mut()
        .spawn((
            Name::new("Coin"),
            Transform::from_translation(Vec3::ZERO),
            sprite40(),
            binding("lga_recipe_coin"),
        ))
        .id();
    let zone = app
        .world_mut()
        .spawn((
            Name::new("Zone"),
            Transform::from_translation(Vec3::ZERO),
            sprite40(),
            binding("lga_recipe_proximity"),
        ))
        .id();
    let player = app
        .world_mut()
        .spawn((
            Name::new("Player"),
            Transform::from_translation(Vec3::new(200.0, 0.0, 0.0)),
            sprite40(),
        ))
        .id();

    let sensor_coin = editor_model::logic_graph::NodeId::new("sensor_coin");
    let sensor_prox = editor_model::logic_graph::NodeId::new("sensor_prox");
    let mut coin_edges = 0usize;
    let mut prox_edges = 0usize;

    for (step, (dx, (want_coin, want_gap, want_coin_edge, want_prox_edge))) in
        TAPE.iter().enumerate()
    {
        app.world_mut()
            .get_mut::<Transform>(player)
            .unwrap()
            .translation
            .x = *dx;
        app.world_mut().run_schedule(TapeChain);

        let snap = app.world().resource::<PositionalSensorSnapshot>();
        let got_coin = snap.get(coin.to_bits(), &sensor_coin);
        let got_gap = snap.get(zone.to_bits(), &sensor_prox);
        assert_eq!(got_coin, Some(*want_coin), "step {step} dx={dx} coin");
        assert_eq!(got_gap, Some(*want_gap), "step {step} dx={dx} proximity gap");
        assert_eq!(
            snap.fired_edge(coin.to_bits(), &sensor_coin),
            *want_coin_edge,
            "step {step} coin edge"
        );
        assert_eq!(
            snap.fired_edge(zone.to_bits(), &sensor_prox),
            *want_prox_edge,
            "step {step} proximity edge"
        );
        if *want_coin_edge {
            coin_edges += 1;
        }
        if *want_prox_edge {
            prox_edges += 1;
        }
    }

    let log = app.world().resource::<SensorActivationLog>();
    let coins: Vec<_> = log.for_actor(coin.to_bits());
    let prox: Vec<_> = log.for_actor(zone.to_bits());
    assert_eq!(coins.len(), coin_edges, "coin register entries: {coins:?}");
    assert_eq!(prox.len(), prox_edges, "proximity register entries: {prox:?}");
    for (entry, want_tick) in coins.iter().zip([2u64, 7, 9]) {
        assert_eq!(entry.tick, want_tick, "coin entry tick: {entry:?}");
        assert_eq!(entry.actor_bits, coin.to_bits());
        assert_eq!(entry.actor_name, "Coin");
        assert_eq!(entry.emitter_bits, player.to_bits());
        assert_eq!(entry.emitter_name, "Player");
        assert_eq!(entry.signal_id.as_deref(), Some("coin_collected"));
        assert_eq!(entry.sensor_node_id, sensor_coin);
    }
    for (entry, want_tick) in prox.iter().zip([2u64, 7, 9]) {
        assert_eq!(entry.tick, want_tick, "proximity entry tick: {entry:?}");
        assert_eq!(entry.emitter_bits, player.to_bits());
        assert_eq!(entry.signal_id.as_deref(), Some("player_nearby"));
    }
}

// ── Harness (build_document_app) ────────────────────────────────────────────

fn doc_entity(id: &str, name: &str, x: f32, y: f32, extra: Vec<ComponentInstance>) -> DocEntity {
    let mut components = vec![
        ComponentInstance {
            type_id: editor_model::schema::ComponentTypeId::new("editor.Name"),
            values: json!({ "name": name }),
        },
        ComponentInstance {
            type_id: editor_model::schema::ComponentTypeId::new("editor.Transform2D"),
            values: json!({
                "translation": { "x": x, "y": y },
                "rotation": 0.0,
                "scale": { "x": 1.0, "y": 1.0 }
            }),
        },
        ComponentInstance {
            type_id: editor_model::schema::ComponentTypeId::new("editor.Sprite2D"),
            values: json!({
                "asset": "",
                "color": { "r": 0.9, "g": 0.8, "b": 0.2, "a": 1.0 },
                "anchor": "Center"
            }),
        },
    ];
    components.extend(extra);
    DocEntity {
        id: StableId::new(id),
        local_id: LocalId::new(id),
        name: name.to_string(),
        parent: None,
        components,
        extension_data: Default::default(),
    }
}

fn logic_comp(asset_id: &str) -> ComponentInstance {
    ComponentInstance {
        type_id: editor_model::schema::ComponentTypeId::new("editor.LogicBinding"),
        values: json!({ "asset_id": asset_id, "version": 1 }),
    }
}

fn ground_entity() -> DocEntity {
    doc_entity(
        "ent-ground",
        "Ground",
        0.0,
        -244.0,
        vec![ComponentInstance {
            type_id: editor_model::schema::ComponentTypeId::new("game.PlatformCollider"),
            values: json!({
                "half_width": 448.0, "half_height": 20.0,
                "anchor_x": 0.0, "anchor_y": 0.0, "one_way": false
            }),
        }],
    )
}

/// Harness tape: loader sprites are 100×100 at scale 1 (half 50),
/// owners rest at centre y=-174 on the ground top (-224). Tape dx
/// values are scaled ×2.5 from the preview tape (half-sum 100):
/// fuera 500 (gap 400), borde 102 (gap 2), toque 100 (gap 0),
/// dentro 0, salida 500, otro lado -500, cruce a 500, salida, dentro.
#[test]
fn harness_tape_coin_and_proximity_match_preview_sequence() {
    fresh_session();
    reset_headless_logic_state();

    let rest_y = -174.0f32;
    let mut doc = SceneDocument::default();
    doc.scene_id = "scene-tape613".to_string();
    doc.entities.push(doc_entity(
        "ent-player",
        "Player",
        500.0,
        rest_y,
        vec![ComponentInstance {
            type_id: editor_model::schema::ComponentTypeId::new("game.PlayerController"),
            values: json!({ "speed": 200.0, "jump_force": 400.0 }),
        }],
    ));
    doc.entities.push(doc_entity(
        "ent-coin",
        "Coin",
        0.0,
        rest_y,
        vec![logic_comp("lga_recipe_coin")],
    ));
    doc.entities.push(doc_entity(
        "ent-zone",
        "Zone",
        0.0,
        rest_y,
        vec![logic_comp("lga_recipe_proximity")],
    ));
    doc.entities.push(ground_entity());

    let mut app = build_document_app(&doc).expect("harness app builds");
    let find = |app: &App, name: &str| -> Entity {
        app.world()
            .iter_entities()
            .find_map(|e| {
                let e = e.id();
                (app.world().get::<Name>(e).map(|n| n.as_str()) == Some(name)).then_some(e)
            })
            .expect(name)
    };
    let coin = find(&app, "Coin");
    let zone = find(&app, "Zone");
    let player = find(&app, "Player");

    let steps: [(f32, f32, f32); 10] = [
        (500.0, 0.0, 400.0),
        (102.0, 0.0, 2.0),
        (100.0, 1.0, 0.0),
        (0.0, 1.0, 0.0),
        (0.0, 1.0, 0.0),
        (500.0, 0.0, 400.0),
        (600.0, 0.0, 500.0),
        (-500.0, 1.0, 0.0), // cruce rápido
        (-500.0, 0.0, 400.0),
        (0.0, 1.0, 0.0),
    ];
    let sensor_coin = editor_model::logic_graph::NodeId::new("sensor_coin");
    let sensor_prox = editor_model::logic_graph::NodeId::new("sensor_prox");
    for (step, (dx, want_coin, want_gap)) in steps.iter().enumerate() {
        app.world_mut()
            .get_mut::<Transform>(player)
            .unwrap()
            .translation
            .x = *dx;
        apply_tick_input(app.world_mut(), &TickInput::NONE);
        app.update();
        let snap = app
            .world()
            .get_resource::<PositionalSensorSnapshot>()
            .expect("harness installs the positional snapshot (TASK-613)");
        assert_eq!(
            snap.get(coin.to_bits(), &sensor_coin),
            Some(*want_coin),
            "harness step {step} dx={dx} coin"
        );
        assert_eq!(
            snap.get(zone.to_bits(), &sensor_prox),
            Some(*want_gap),
            "harness step {step} dx={dx} proximity gap"
        );
    }

    let log = app
        .world()
        .get_resource::<SensorActivationLog>()
        .expect("harness installs the activation log (TASK-613)");
    let coins: Vec<_> = log.for_actor(coin.to_bits());
    let prox: Vec<_> = log.for_actor(zone.to_bits());
    assert_eq!(coins.len(), 3, "coin entries: {coins:?}");
    assert_eq!(prox.len(), 3, "proximity entries: {prox:?}");
    for (entry, want_tick) in coins.iter().zip([2u64, 7, 9]) {
        assert_eq!(entry.tick, want_tick, "harness coin tick: {entry:?}");
        assert_eq!(entry.emitter_bits, player.to_bits());
        assert_eq!(entry.emitter_name, "Player");
        assert_eq!(entry.signal_id.as_deref(), Some("coin_collected"));
    }
    for (entry, want_tick) in prox.iter().zip([2u64, 7, 9]) {
        assert_eq!(entry.tick, want_tick, "harness proximity tick: {entry:?}");
        assert_eq!(entry.signal_id.as_deref(), Some("player_nearby"));
    }
}

/// AC2 double-count: an entity named `Pickup` (name-implied Pickup
/// marker → score by despawn in `MatchState`) that also carries the
/// coin recipe must register exactly ONE `coin_collected`
/// activation and score exactly once, however many ticks the
/// player stays inside.
#[test]
fn harness_pickup_coin_coexistence_scores_once_and_registers_once() {
    fresh_session();
    reset_headless_logic_state();

    let rest_y = -174.0f32;
    let mut doc = SceneDocument::default();
    doc.scene_id = "scene-pickup613".to_string();
    doc.entities.push(doc_entity(
        "ent-player",
        "Player",
        0.0,
        rest_y,
        vec![ComponentInstance {
            type_id: editor_model::schema::ComponentTypeId::new("game.PlayerController"),
            values: json!({ "speed": 200.0, "jump_force": 400.0 }),
        }],
    ));
    doc.entities.push(doc_entity(
        "ent-pickup",
        "Pickup",
        0.0,
        rest_y,
        vec![logic_comp("lga_recipe_coin")],
    ));
    doc.entities.push(ground_entity());

    let mut app = build_document_app(&doc).expect("harness app builds");
    let pickup = app
        .world()
        .iter_entities()
        .find_map(|e| {
            let e = e.id();
            (app.world().get::<Name>(e).map(|n| n.as_str()) == Some("Pickup")).then_some(e)
        })
        .expect("pickup spawned");
    assert_eq!(
        app.world().resource::<MatchState>().total_pickups,
        1,
        "name-implied Pickup counted once at reset"
    );

    for _ in 0..3 {
        apply_tick_input(app.world_mut(), &TickInput::NONE);
        app.update();
    }

    assert!(
        app.world().get::<Transform>(pickup).is_none(),
        "pickup despawned by the Pickup collision route"
    );
    let state = app.world().resource::<MatchState>().clone();
    assert_eq!(state.score, 1, "score sums the pickup exactly once");
    let log = app.world().get_resource::<SensorActivationLog>().expect("log installed");
    let coins: Vec<_> = log.for_actor(pickup.to_bits());
    assert_eq!(
        coins.len(),
        1,
        "one coin activation despite 3 ticks inside + Pickup route: {coins:?}"
    );
    assert_eq!(coins[0].signal_id.as_deref(), Some("coin_collected"));
    assert_eq!(coins[0].actor_name, "Pickup");
    assert_eq!(coins[0].emitter_name, "Player");
}

/// AC3 ambiguity: two entities sharing the legacy label `Player`
/// make a `target_tag: "player"` sensor ambiguous. The snapshot
/// must signal it reproducibly (sorted matched bits, same on
/// repeat runs) while the legacy any/min resolution still applies:
/// proximity picks the nearest emitter deterministically.
#[test]
fn preview_ambiguous_targets_are_signalled_reproducibly() {
    fresh_session();
    reset_headless_logic_state();

    let mut app = App::new();
    app.init_resource::<SensorStateCache>();
    app.init_resource::<PositionalSensorSnapshot>();
    app.init_resource::<SensorActivationLog>();
    app.init_resource::<Assets<Image>>();
    app.world_mut().insert_resource(Time::<Virtual>::default());
    app.world_mut().insert_resource(Time::<()>::default());
    app.edit_schedule(TapeChain, |schedule| {
        schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
    });
    app.add_systems(TapeChain, update_positional_sensors);

    let zone = app
        .world_mut()
        .spawn((
            Name::new("Zone"),
            Transform::from_translation(Vec3::ZERO),
            sprite40(),
            binding("lga_recipe_proximity"),
        ))
        .id();
    // Near player at dx=30 (gap 0, touching overlap), far at dx=90 (gap 50).
    let near = app
        .world_mut()
        .spawn((
            Name::new("Player"),
            Transform::from_translation(Vec3::new(30.0, 0.0, 0.0)),
            sprite40(),
        ))
        .id();
    let far = app
        .world_mut()
        .spawn((
            Name::new("player"),
            Transform::from_translation(Vec3::new(90.0, 0.0, 0.0)),
            sprite40(),
        ))
        .id();

    let sensor_prox = editor_model::logic_graph::NodeId::new("sensor_prox");
    let mut first_matched: Vec<(u64, String)> = Vec::new();
    for run in 0..2 {
        app.world_mut().run_schedule(TapeChain);
        let snap = app.world().resource::<PositionalSensorSnapshot>();
        assert_eq!(
            snap.get(zone.to_bits(), &sensor_prox),
            Some(0.0),
            "run {run}: legacy min-gap resolution preserved"
        );
        let ambiguous = snap.ambiguous_targets();
        assert_eq!(ambiguous.len(), 1, "run {run}: one ambiguous sensor: {ambiguous:?}");
        let entry = &ambiguous[0];
        assert_eq!(entry.owner_bits, zone.to_bits());
        assert_eq!(entry.target_tag, "player");
        let mut want = vec![
            (near.to_bits(), "Player".to_string()),
            (far.to_bits(), "player".to_string()),
        ];
        want.sort();
        assert_eq!(entry.matched, want, "run {run}: matched set sorted by bits");
        if run == 0 {
            first_matched = entry.matched.clone();
        } else {
            assert_eq!(
                entry.matched, first_matched,
                "ambiguous signalling is reproducible across runs"
            );
        }
    }

    // Deterministic emitter: the nearest matched target.
    let log = app.world().resource::<SensorActivationLog>();
    let entries = log.for_actor(zone.to_bits());
    assert_eq!(entries.len(), 1, "one rising edge: {entries:?}");
    assert_eq!(
        entries[0].emitter_bits,
        near.to_bits(),
        "nearest target is the registered emitter"
    );
}

