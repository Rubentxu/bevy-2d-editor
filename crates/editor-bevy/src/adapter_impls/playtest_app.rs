//! Document-backed playtest playback (TASK-283).
//!
//! The Bevy adapter implementation of the
//! [`editor_application::playtest::DocumentPlayback`] port:
//! builds the playback `App` for a user scene document — the
//! manual update stack under the shared systems bundle,
//! warm-up on the empty world, then the harness loader spawn
//! (`spawn_scene_asset` over the flat editor-scene conversion —
//! the exact construction `HeadlessRunner` and `play-scene` run
//! a user project with), then the match-state reset — and runs
//! the one `gameplay-runtime` replay core over it. No second
//! simulator: recording and playback share this construction
//! exactly as they did when it lived in `editor-application`
//! (TASK-267).

use std::path::{Path, PathBuf};

use crate::actor_reading::{authored_name_and_pos, find_spawned_entity, seed_sprite_half};
use crate::bevy_logic_binding::LogicBinding;
use crate::logic_evaluator::{
    HeadlessLogicDiagnostics, evaluate_logic_bindings_system, get_logic_graph_asset,
    register_logic_graph,
};
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::prelude::{App, Entity, Update, World};
use editor_application::playtest::{DocumentPlayback, PlaytestError, document_world_fingerprint};
use editor_model::SceneDocument;
use editor_model::scene_asset::SceneAssetDocument;
use gameplay_runtime::components::{
    LogicBindingData, MovementOwner, PlatformBody, PlatformCollider, PlatformProfile,
    PlayerController,
};
use gameplay_runtime::jump::platform_profile_system;
use gameplay_runtime::{
    InspectionOutcome, Replay, ReplayRecorder, TickInput, add_manual_update_stack,
    inspect_replay_with_window, reference_tick_dt, reset_match_state,
};

// TASK-741: the actor reads this adapter used to copy from the
// Player route (`asset_name_and_pos`, `seeded_sprite_half`, the
// inline spawned-entity match) are the shared
// `crate::actor_reading` projections; only the seeding writes
// below stay adapter-local.

/// TASK-612 harness seeding (mirrors the Player route's
/// `seed_platform_bodies_from_doc`): the shared loader spawns no
/// behaviour for `editor.LogicBinding`, so a bound actor gains its
/// Bevy binding + plain-data link, a grounded platform body (the
/// single integrator the shared evaluation system feeds) and —
/// for logic-only actors — the explicit logic movement owner.
/// Ambiguous actors (PlayerController + binding, no owner) are
/// seeded with a body but no owner: the evaluation system then
/// diagnoses the ambiguity and suppresses logic intents (AC2).
/// Legacy scenes without bindings/profiles are untouched.
fn seed_logic_actors_from_asset(world: &mut World, doc: &SceneAssetDocument) {
    // Gated on bindings only (unlike the Player route, which also
    // seeds authored profiles): profile-only documents keep the
    // harness behaviour they always had — the loader already
    // spawns their profile/body.
    let relevant = doc.entities.iter().any(|e| {
        e.components
            .iter()
            .any(|c| c.type_id.as_str() == "editor.LogicBinding")
    });
    if !relevant {
        return;
    }
    let mut used: std::collections::HashSet<Entity> = std::collections::HashSet::new();
    for doc_entity in &doc.entities {
        let (name, pos) = authored_name_and_pos(doc_entity);
        let entity = find_spawned_entity(world, &name, pos, &used);
        let Some(entity) = entity else {
            continue;
        };
        used.insert(entity);
        let binding_component = doc_entity
            .components
            .iter()
            .find(|c| c.type_id.as_str() == "editor.LogicBinding");
        let binding = binding_component.and_then(|c| {
            c.values
                .get("asset_id")
                .and_then(|v| v.as_str())
                .map(|asset_id| {
                    (
                        asset_id.to_string(),
                        c.values
                            .get("version")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(1) as u32,
                    )
                })
        });
        let Some((asset_id, version)) = binding else {
            // Scenery fallback (same rule as the Player route).
            if binding_component.is_none()
                && (doc_entity.name == "Ground" || doc_entity.name.starts_with("Platform"))
                && world.get::<PlatformCollider>(entity).is_none()
                && world.get::<PlatformBody>(entity).is_none()
            {
                let half = seed_sprite_half(world, entity);
                world
                    .entity_mut(entity)
                    .insert(PlatformCollider::new(half, [0.0, 0.0], false).unwrap_or_default());
            }
            continue;
        };
        if world.get::<LogicBinding>(entity).is_none() {
            world.entity_mut(entity).insert(LogicBinding {
                asset_id: asset_id.clone(),
                version,
                dirty: false,
                binding_version: 1,
            });
        }
        if world.get::<LogicBindingData>(entity).is_none() {
            world.entity_mut(entity).insert(LogicBindingData {
                asset_id: asset_id.clone(),
                version,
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
    }
}

/// Build the playback `App` for a user scene document (MOVED
/// from `editor-application::playtest` in TASK-283; construction
/// verbatim).
///
/// Supported document subset (declared, loader-defined):
/// `editor.Name`, `editor.Transform2D`, `editor.Sprite2D`,
/// `editor.Visible`, `game.PlayerController`, `game.EnemyPatrol`
/// plus the name-implied markers (`Pickup`, `Hazard*`, `Goal`,
/// `Enemy`). Other components spawn no simulation behaviour —
/// they still enter `document_world_fingerprint`, so an
/// unexpected component can never share a fingerprint silently.
///
/// TASK-612: `editor.LogicBinding` actors are seeded (see
/// [`seed_logic_actors_from_asset`]) and evaluated once per tick
/// by the shared headless evaluation system immediately before
/// the platform integrator, so a bound actor jumps in this
/// harness exactly as in Play and in the Player window.
pub fn build_document_app(doc: &SceneDocument) -> Result<App, PlaytestError> {
    let value = serde_json::to_value(doc).map_err(|e| {
        PlaytestError::invalid_input(format!("scene document does not serialize: {e}"))
    })?;
    let asset = examples_bevy_harness::scene_asset_from_editor_scene_json(
        &value,
        &format!("scenes/{}", doc.scene_id),
    );
    let mut app = App::new();
    add_manual_update_stack(&mut app, reference_tick_dt(), true);
    // TASK-612 (same seam as the Player window, TASK-578): the
    // logic evaluator's session bus and graph registry are
    // thread-local; a pooled executor could run the evaluation
    // system on a worker thread that never saw the installed
    // session and silently drain zero outputs. Single-threaded
    // Update keeps evaluation on the caller's thread; fixed-step
    // counts stay identical.
    app.edit_schedule(bevy::prelude::Update, |schedule| {
        schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
    });
    app.init_resource::<HeadlessLogicDiagnostics>();
    // TASK-613: positional producer before the shared evaluation,
    // exactly as in the preview — coin/proximity recipes read the
    // same per-step snapshot and register activations in this
    // harness. Producer-only bindings (no Bevy LogicBinding after a
    // restore) are covered via their LogicBindingData link.
    app.init_resource::<crate::positional_sensors::PositionalSensorSnapshot>();
    app.init_resource::<crate::positional_sensors::SensorActivationLog>();
    app.init_resource::<crate::sensor_state_cache::SensorStateCache>();
    app.add_systems(
        Update,
        crate::positional_sensors::update_positional_sensors
            .before(evaluate_logic_bindings_system),
    );
    app.add_systems(
        Update,
        evaluate_logic_bindings_system.before(platform_profile_system),
    );
    app.update(); // warm-up on the empty world (HeadlessRunner order)
    examples_bevy_harness::loader::spawn_scene_asset(app.world_mut(), &asset);
    seed_logic_actors_from_asset(app.world_mut(), &asset);
    reset_match_state(app.world_mut());
    Ok(app)
}

/// Collect the project user-graph bodies under `dir` (recursive,
/// sorted): the GUI persistence layout `logic_graphs/**.logic.json`
/// (store path `logic_graphs/<logical>.logic.json`, so a graph
/// authored at logical `logic/movimiento807` lives nested) and the
/// packaged layout `logic-graphs/**.json`. Recursive on purpose:
/// the canonical store layout nests by logical path, so a flat
/// top-level read would silently miss existing graphs.
fn collect_project_graph_files(dir: &Path, suffix: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_project_graph_files(&path, suffix, out);
        } else if path.extension().is_some_and(|ext| ext == "json")
            && path
                .file_name()
                .map(|n| n.to_string_lossy().ends_with(suffix))
                .unwrap_or(false)
        {
            out.push(path);
        }
    }
}

/// Register the project-owned user graphs into the evaluator
/// registry (TASK-816, Studio B06): every graph body under
/// `project_dir` in the layouts [`collect_project_graph_files`]
/// knows, whose body parses as a `LogicGraphAsset`. This is the
/// registration the windowed Play route performs at launch
/// (`prepare_logic_graphs` in the `play-window` binary, TASK-596)
/// brought to the shared document-playback load, so a bound actor
/// evaluates its stored rule headlessly instead of staying inert
/// while the graph sits on disk (the TASK-807 declared limit).
/// Unparseable bodies are explicit problems, never silently
/// skipped. Missing directories are not errors.
pub fn register_project_logic_graphs(project_dir: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    let mut paths: Vec<PathBuf> = Vec::new();
    for (subdir, suffix) in [("logic_graphs", ".logic.json"), ("logic-graphs", ".json")] {
        collect_project_graph_files(&project_dir.join(subdir), suffix, &mut paths);
    }
    paths.sort();
    for path in paths {
        let parsed = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|raw| {
                serde_json::from_str::<crate::logic_graph::LogicGraphAsset>(&raw)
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
    problems
}

/// Build the playback `App` for `doc` after registering the user
/// graphs stored under `project_dir` (TASK-816): the shared-load
/// counterpart of the windowed launch validation. A graph body
/// that does not parse, or a scene binding whose graph is absent
/// from the registry at the bound revision, fails the build
/// explicitly — playing with silently inert bound actors is never
/// presented as success.
pub fn build_document_app_with_project_graphs(
    doc: &SceneDocument,
    project_dir: &Path,
) -> Result<App, PlaytestError> {
    let mut problems = register_project_logic_graphs(project_dir);
    for entity in &doc.entities {
        let Some(binding) = entity
            .components
            .iter()
            .find(|c| c.type_id.as_str() == "editor.LogicBinding")
        else {
            continue;
        };
        let asset_id = binding.values.get("asset_id").and_then(|v| v.as_str());
        let version = binding
            .values
            .get("version")
            .and_then(|v| v.as_u64())
            .unwrap_or(1);
        match asset_id.and_then(get_logic_graph_asset) {
            Some(graph) if graph.version as u64 == version => {}
            Some(graph) => problems.push(format!(
                "LOGIC_BINDING actor={} name={} binds graph {} version {version}, registry has version {}",
                entity.local_id.as_str(),
                entity.name,
                asset_id.unwrap_or_default(),
                graph.version
            )),
            None => problems.push(format!(
                "LOGIC_BINDING actor={} name={} binds graph {} version {version}, which is not registered from {project_dir:?}",
                entity.local_id.as_str(),
                entity.name,
                asset_id.unwrap_or("<missing asset_id>")
            )),
        }
    }
    if !problems.is_empty() {
        return Err(PlaytestError::invalid_input(format!(
            "project logic graphs do not resolve: {}",
            problems.join("; ")
        )));
    }
    build_document_app(doc)
}

/// Production [`DocumentPlayback`] implementation: every
/// document-backed playtest surface (CLI/SDK/MCP) reaches the
/// shared replay core through this one construction.
#[derive(Debug, Default)]
pub struct BevyDocumentPlayback;

impl DocumentPlayback for BevyDocumentPlayback {
    fn record_document(
        &self,
        doc: &SceneDocument,
        inputs: &[TickInput],
    ) -> Result<Replay, PlaytestError> {
        let mut app = build_document_app(doc)?;
        let mut recorder =
            ReplayRecorder::new(document_world_fingerprint(doc), reference_tick_dt());
        for input in inputs {
            recorder.record_tick(&mut app, *input);
        }
        recorder.finish_with_app(&app).map_err(PlaytestError::from)
    }

    fn inspect_document(
        &self,
        replay: &Replay,
        doc: &SceneDocument,
        window_radius: u64,
    ) -> Result<InspectionOutcome, PlaytestError> {
        let mut app = build_document_app(doc)?;
        let fingerprint = document_world_fingerprint(doc);
        inspect_replay_with_window(&mut app, replay, &fingerprint, window_radius)
            .map_err(PlaytestError::from)
    }
}
