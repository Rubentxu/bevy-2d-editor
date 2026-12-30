//! TASK-797 — guarded graphic-session logic lane (`logic.open` /
//! `logic.validate` / `logic.apply_command` / `logic.bind` cores
//! in `logic_lane`): session identity + revision CAS guards,
//! typed errors shared with the native `SceneService`
//! projection, and the movement-rule flow from TASK-780
//! (sensor.key_pressed ArrowRight -> actuator.set_velocity
//! right 220) authored through the lane, bound to one actor,
//! and evaluated for exactly one fixed tick — only the bound
//! actor ever receives the velocity action.
//!
//! These tests pin that a `session_changed` /
//! `revision_conflict` / typed domain rejection mutates
//! nothing, and that the happy path moves exactly the focused
//! graph (apply) and scene (bind) revisions.

#[path = "support/mod.rs"]
mod support;

use editor_bevy::logic_lane::{
    get_logic_studio_inner, logic_studio_apply_command_inner, logic_studio_bind_inner,
    logic_studio_open_target_inner, logic_studio_tick_inner, logic_studio_validate_inner,
};
use editor_model::document::SceneDocument;
use std::sync::{Arc, Mutex};

const SCENE_ID: &str = "t797-scene";
const GRAPH_PATH: &str = "logic/move797";
const GRAPH_ASSET: &str = "lga_t797_move";
const OTHER_PATH: &str = "logic/other797";
const ACTOR: &str = "t797-actor";
const BYSTANDER: &str = "t797-bystander";

fn fresh_session() {
    let session: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
        Arc::new(Mutex::new(support::FakeSessionWithDefaults::default()));
    editor_model::ports::install_composition_root(
        editor_model::ports::CompositionRoot::new().with_editor_session(session),
    );
}

fn actor_scene() -> SceneDocument {
    serde_json::from_str(
        r#"{
          "version": "0.1",
          "scene_id": "t797-scene",
          "name": "t797-scene",
          "entities": [
            {
              "id": "t797-actor",
              "name": "MoveActor",
              "components": [
                { "type_id": "editor.Name", "values": { "name": "MoveActor" } },
                {
                  "type_id": "editor.Transform2D",
                  "values": {
                    "translation": { "x": 0, "y": 0 },
                    "rotation": 0,
                    "scale": { "x": 1, "y": 1 }
                  }
                }
              ]
            },
            {
              "id": "t797-bystander",
              "name": "Bystander",
              "components": [
                { "type_id": "editor.Name", "values": { "name": "Bystander" } },
                {
                  "type_id": "editor.Transform2D",
                  "values": {
                    "translation": { "x": 50, "y": 0 },
                    "rotation": 0,
                    "scale": { "x": 1, "y": 1 }
                  }
                }
              ]
            }
          ]
        }"#,
    )
    .expect("actor scene fixture parses")
}

fn focus_scene(doc: SceneDocument) {
    editor_bevy::scene_session::replace_active_doc(doc).expect("session installed");
}

fn empty_graph(asset_id: &str, logical_path: &str) -> editor_bevy::logic_graph::LogicGraphAsset {
    editor_bevy::logic_graph::LogicGraphAsset {
        asset_id: asset_id.to_string(),
        logical_path: logical_path.to_string(),
        version: 1,
        ..Default::default()
    }
}

/// Mirror of the GUI create/open session transition: register
/// the graph in the session catalog, focus it as the active
/// document and publish it to the evaluator registry.
fn focus_graph(doc: editor_bevy::logic_graph::LogicGraphAsset) {
    editor_bevy::logic_state::seed_builtin_recipes_to_catalog();
    let entry = editor_bevy::logic_graph::LogicGraphCatalogEntry {
        asset_id: doc.asset_id.clone(),
        logical_path: doc.logical_path.clone(),
        builtin: doc.builtin,
        created_at: 0,
        updated_at: 0,
    };
    editor_bevy::logic_state::with_logic_graph_catalog_mut(|catalog| {
        let _ = catalog.register(entry);
    });
    editor_bevy::logic_state::with_logic_graph_mut(|active| {
        *active = Some(doc.clone());
    });
    editor_bevy::logic_evaluator::register_logic_graph(doc);
}

fn envelope(raw: &str) -> serde_json::Value {
    serde_json::from_str(raw).expect("logic lane returns a JSON envelope")
}

fn studio() -> serde_json::Value {
    let env = envelope(&get_logic_studio_inner());
    assert_eq!(env["ok"], true, "get_logic_studio ok: {env}");
    env
}

fn graph_revision() -> String {
    studio()["graph_revision"]
        .as_str()
        .expect("focused graph revision present")
        .to_string()
}

fn scene_revision() -> String {
    studio()["scene_revision"]
        .as_str()
        .expect("focused scene revision present")
        .to_string()
}

fn focused_graph_doc() -> editor_bevy::logic_graph::LogicGraphAsset {
    editor_bevy::logic_state::with_logic_graph(|doc| doc.clone().expect("graph must stay focused"))
}

fn binding_of(entity_id: &str) -> Option<serde_json::Value> {
    let doc = editor_bevy::scene_session::snapshot_active_doc().expect("scene must stay focused");
    let entity = doc.entities.iter().find(|e| e.id.as_str() == entity_id)?;
    let component = entity
        .components
        .iter()
        .find(|c| c.type_id.as_str() == "editor.LogicBinding")?;
    Some(serde_json::to_value(component).expect("component serializes"))
}

const ADD_SENSOR: &str = r#"{"type":"AddNode","node_id":"sensor_move_right","role":"sensor","node_type_id":"sensor.key_pressed","field_values":{"key":"ArrowRight"},"controller_id":null}"#;
const ADD_ACTUATOR: &str = r#"{"type":"AddNode","node_id":"actuator_move_right","role":"actuator","node_type_id":"actuator.set_velocity","field_values":{"direction":"right","speed":220.0},"controller_id":null}"#;
const CONNECT: &str = r#"{"type":"ConnectPorts","from_node":"sensor_move_right","from_port":"pressed","to_node":"actuator_move_right","to_port":"trigger"}"#;

fn apply_ok(logical_path: &str, command: &str, expected_revision: &str) -> serde_json::Value {
    let env = envelope(&logic_studio_apply_command_inner(
        logical_path,
        command,
        Some(expected_revision),
        true,
    ));
    assert_eq!(env["ok"], true, "apply ok: {env}");
    env
}

/// Author the TASK-780 movement rule through the lane and bind
/// it to the actor; returns the bound graph revision.
fn author_and_bind() -> String {
    let mut revision = graph_revision();
    for command in [ADD_SENSOR, ADD_ACTUATOR, CONNECT] {
        let applied = apply_ok(GRAPH_PATH, command, &revision);
        assert_eq!(applied["logical_path"], GRAPH_PATH);
        revision = applied["revision"].as_str().expect("revision").to_string();
        assert_ne!(revision, "", "revision present");
    }
    let bound = envelope(&logic_studio_bind_inner(
        ACTOR,
        GRAPH_PATH,
        Some(SCENE_ID),
        Some(&scene_revision()),
        true,
    ));
    assert_eq!(bound["ok"], true, "bind ok: {bound}");
    assert_eq!(bound["component"]["type_id"], "editor.LogicBinding");
    assert_eq!(bound["component"]["values"]["asset_id"], GRAPH_ASSET);
    assert_eq!(bound["component"]["values"]["version"], 1);
    assert_eq!(bound["previous_component"], serde_json::Value::Null);
    revision
}

#[test]
fn open_apply_validate_bind_and_one_fixed_tick_moves_only_the_actor() {
    fresh_session();
    focus_scene(actor_scene());

    // No graph focused yet: explicit nulls, open target resolves
    // only catalogued paths.
    let before = studio();
    assert_eq!(before["graph"], serde_json::Value::Null);
    assert_eq!(before["graph_revision"], serde_json::Value::Null);
    assert_eq!(before["scene_id"], SCENE_ID);

    focus_graph(empty_graph(GRAPH_ASSET, GRAPH_PATH));
    let target = envelope(&logic_studio_open_target_inner(GRAPH_PATH));
    assert_eq!(target["ok"], true, "open target hit: {target}");
    assert_eq!(target["asset_id"], GRAPH_ASSET);
    assert_eq!(target["builtin"], false);
    let missing_target = envelope(&logic_studio_open_target_inner("logic/nope797"));
    assert_eq!(
        missing_target["ok"], false,
        "open target miss: {missing_target}"
    );
    assert_eq!(missing_target["error"]["code"], "not_found");
    assert_eq!(
        missing_target["error"]["message"],
        "scene not found: logic_graphs/logic/nope797.logic.json"
    );

    let scene_rev_before = scene_revision();
    let revision = author_and_bind();

    // logic.validate route outcome: the reproduced graph is
    // structurally valid, and validation is read-only.
    let validated = envelope(&logic_studio_validate_inner(GRAPH_PATH));
    assert_eq!(validated["ok"], true, "validate ok: {validated}");
    assert_eq!(
        validated["valid"], true,
        "movement rule validates: {validated}"
    );
    assert_eq!(validated["issues"], serde_json::json!([]));
    assert_eq!(graph_revision(), revision, "validate mutates nothing");

    // The binding landed on the actor only.
    let actor_binding = binding_of(ACTOR).expect("actor bound");
    assert_eq!(actor_binding["values"]["asset_id"], GRAPH_ASSET);
    assert_eq!(actor_binding["values"]["version"], 1);
    assert_eq!(binding_of(BYSTANDER), None, "bystander gained no binding");
    assert_ne!(
        scene_revision(),
        scene_rev_before,
        "bind moved the scene revision"
    );

    // One fixed tick, held ArrowRight: the bound actor receives
    // the rightward velocity action (220, the TASK-780 rule).
    let tick = envelope(&logic_studio_tick_inner(ACTOR, r#"["ArrowRight"]"#));
    assert_eq!(tick["ok"], true, "tick ok: {tick}");
    assert_eq!(tick["bound"], true);
    let outputs = tick["outputs"].as_array().expect("outputs array");
    assert!(
        outputs
            .iter()
            .any(|o| o["field"] == "velocity_x" && o["value"] == 220.0),
        "held ArrowRight decides velocity_x=220 for the actor: {tick}"
    );

    // Same tick without the held key: no motion action.
    let idle = envelope(&logic_studio_tick_inner(ACTOR, "[]"));
    assert_eq!(idle["ok"], true, "idle tick ok: {idle}");
    assert!(
        idle["outputs"]
            .as_array()
            .expect("outputs array")
            .iter()
            .all(|o| !(o["field"] == "velocity_x" && o["value"] == 220.0)),
        "idle tick decides no rightward motion: {idle}"
    );

    // The bystander has no binding: its tick evaluates nothing,
    // even with the same held key.
    let bystander_tick = envelope(&logic_studio_tick_inner(BYSTANDER, r#"["ArrowRight"]"#));
    assert_eq!(
        bystander_tick["ok"], true,
        "bystander tick ok: {bystander_tick}"
    );
    assert_eq!(bystander_tick["bound"], false);
    assert_eq!(bystander_tick["outputs"], serde_json::json!([]));
}

#[test]
fn session_changed_and_stale_revisions_mutate_nothing() {
    fresh_session();
    focus_scene(actor_scene());
    focus_graph(empty_graph(GRAPH_ASSET, GRAPH_PATH));
    let graph_rev = graph_revision();
    let scene_rev = scene_revision();

    // Another graph is focused than the caller names.
    let wrong_graph = envelope(&logic_studio_apply_command_inner(
        OTHER_PATH, ADD_SENSOR, None, false,
    ));
    assert_eq!(
        wrong_graph["ok"], false,
        "wrong graph refused: {wrong_graph}"
    );
    assert_eq!(wrong_graph["error"]["code"], "session_changed");
    assert_eq!(wrong_graph["error"]["actual_logical_path"], GRAPH_PATH);
    assert_eq!(focused_graph_doc().nodes.len(), 0, "nothing applied");
    assert_eq!(graph_revision(), graph_rev, "graph revision unchanged");

    // Stale graph revision (CAS) refuses to overwrite.
    let stale = envelope(&logic_studio_apply_command_inner(
        GRAPH_PATH,
        ADD_SENSOR,
        Some("graph-rev-stale"),
        false,
    ));
    assert_eq!(stale["ok"], false, "stale graph revision refused: {stale}");
    assert_eq!(stale["error"]["code"], "revision_conflict");
    assert_eq!(stale["error"]["expected_revision"], "graph-rev-stale");
    assert_eq!(stale["error"]["actual_revision"], graph_rev);
    assert_eq!(focused_graph_doc().nodes.len(), 0, "nothing applied");

    // Validate names the focused graph only.
    let wrong_validate = envelope(&logic_studio_validate_inner(OTHER_PATH));
    assert_eq!(wrong_validate["ok"], false, "wrong-graph validate refused");
    assert_eq!(wrong_validate["error"]["code"], "session_changed");

    // Bind under a changed scene session: typed refusal, the
    // scene and both actors stay untouched.
    let wrong_scene = envelope(&logic_studio_bind_inner(
        ACTOR,
        GRAPH_PATH,
        Some("other-scene"),
        None,
        false,
    ));
    assert_eq!(
        wrong_scene["ok"], false,
        "wrong scene refused: {wrong_scene}"
    );
    assert_eq!(wrong_scene["error"]["code"], "session_changed");
    assert_eq!(wrong_scene["error"]["actual_scene_id"], SCENE_ID);
    assert_eq!(binding_of(ACTOR), None, "nothing bound");

    // Bind with a stale scene revision: CAS refusal.
    let stale_bind = envelope(&logic_studio_bind_inner(
        ACTOR,
        GRAPH_PATH,
        Some(SCENE_ID),
        Some("scene-rev-stale"),
        false,
    ));
    assert_eq!(
        stale_bind["ok"], false,
        "stale scene revision refused: {stale_bind}"
    );
    assert_eq!(stale_bind["error"]["code"], "revision_conflict");
    assert_eq!(stale_bind["error"]["expected_revision"], "scene-rev-stale");
    assert_eq!(stale_bind["error"]["actual_revision"], scene_rev);
    assert_eq!(binding_of(ACTOR), None, "nothing bound");
    assert_eq!(scene_revision(), scene_rev, "scene revision unchanged");

    // Session switch: focus another graph, then speak of the
    // first one — typed session_changed, second graph untouched.
    focus_graph(empty_graph("lga_other797", OTHER_PATH));
    let other_rev = graph_revision();
    let after_switch = envelope(&logic_studio_apply_command_inner(
        GRAPH_PATH, ADD_SENSOR, None, false,
    ));
    assert_eq!(after_switch["ok"], false, "post-switch apply refused");
    assert_eq!(after_switch["error"]["code"], "session_changed");
    assert_eq!(after_switch["error"]["actual_logical_path"], OTHER_PATH);
    assert_eq!(focused_graph_doc().nodes.len(), 0, "second graph untouched");
    assert_eq!(
        graph_revision(),
        other_rev,
        "second graph revision unchanged"
    );
}

#[test]
fn typed_domain_rejections_share_native_messages() {
    fresh_session();
    focus_scene(actor_scene());
    focus_graph(empty_graph(GRAPH_ASSET, GRAPH_PATH));

    // Duplicate node id: the shared already_exists projection.
    let first = apply_ok(GRAPH_PATH, ADD_SENSOR, &graph_revision());
    let rev_after_first = first["revision"].as_str().expect("revision").to_string();
    let duplicate = envelope(&logic_studio_apply_command_inner(
        GRAPH_PATH,
        ADD_SENSOR,
        Some(&rev_after_first),
        false,
    ));
    assert_eq!(duplicate["ok"], false, "duplicate refused: {duplicate}");
    assert_eq!(duplicate["error"]["code"], "already_exists");
    assert_eq!(
        duplicate["error"]["message"],
        "scene already exists: sensor_move_right"
    );
    assert_eq!(
        focused_graph_doc().nodes.len(),
        1,
        "duplicate applied nothing"
    );

    // Missing node: the shared not_found projection.
    let missing = envelope(&logic_studio_apply_command_inner(
        GRAPH_PATH,
        r#"{"type":"RemoveNode","node_id":"ghost_node"}"#,
        Some(&rev_after_first),
        false,
    ));
    assert_eq!(missing["ok"], false, "missing node refused: {missing}");
    assert_eq!(missing["error"]["code"], "not_found");
    assert_eq!(missing["error"]["message"], "scene not found: ghost_node");

    // Malformed command JSON: invalid_input with the CLI wording.
    let malformed = envelope(&logic_studio_apply_command_inner(
        GRAPH_PATH,
        "not json",
        Some(&rev_after_first),
        false,
    ));
    assert_eq!(malformed["ok"], false, "malformed refused: {malformed}");
    assert_eq!(malformed["error"]["code"], "invalid_input");
    assert!(
        malformed["error"]["message"]
            .as_str()
            .expect("message")
            .starts_with("--command-json is not a LogicCommand:"),
        "CLI wording preserved: {malformed}"
    );
    assert_eq!(
        graph_revision(),
        rev_after_first,
        "rejections mutate nothing"
    );

    // Bind unknown entity: not_found naming the entity.
    let unknown_entity = envelope(&logic_studio_bind_inner(
        "no_such_actor",
        GRAPH_PATH,
        Some(SCENE_ID),
        None,
        false,
    ));
    assert_eq!(unknown_entity["ok"], false, "unknown entity refused");
    assert_eq!(unknown_entity["error"]["code"], "not_found");
    assert_eq!(
        unknown_entity["error"]["message"],
        "scene not found: no_such_actor"
    );

    // Binding the same graph+version twice: the second bind is
    // an honest effect_no_op, never a confirmed change.
    let bound = envelope(&logic_studio_bind_inner(
        ACTOR,
        GRAPH_PATH,
        Some(SCENE_ID),
        None,
        false,
    ));
    assert_eq!(bound["ok"], true, "first bind ok: {bound}");
    let scene_rev_bound = scene_revision();
    let rebind = envelope(&logic_studio_bind_inner(
        ACTOR,
        GRAPH_PATH,
        Some(SCENE_ID),
        Some(&scene_rev_bound),
        false,
    ));
    assert_eq!(rebind["ok"], false, "rebind refused: {rebind}");
    assert_eq!(rebind["error"]["code"], "effect_no_op");
    assert_eq!(
        scene_revision(),
        scene_rev_bound,
        "no-op bind mutates nothing"
    );
}

#[test]
fn no_focus_is_typed_session_changed() {
    fresh_session();
    let env = studio();
    assert_eq!(env["scene_id"], serde_json::Value::Null);
    assert_eq!(env["scene_revision"], serde_json::Value::Null);
    assert_eq!(env["graph"], serde_json::Value::Null);
    assert_eq!(env["graph_revision"], serde_json::Value::Null);

    let refused_apply = envelope(&logic_studio_apply_command_inner(
        GRAPH_PATH, ADD_SENSOR, None, false,
    ));
    assert_eq!(refused_apply["ok"], false, "no-focus apply refused");
    assert_eq!(refused_apply["error"]["code"], "session_changed");
    assert_eq!(
        refused_apply["error"]["actual_logical_path"],
        serde_json::Value::Null
    );

    let refused_bind = envelope(&logic_studio_bind_inner(
        ACTOR, GRAPH_PATH, None, None, false,
    ));
    assert_eq!(refused_bind["ok"], false, "no-focus bind refused");
    assert_eq!(refused_bind["error"]["code"], "session_changed");

    let refused_tick = envelope(&logic_studio_tick_inner(ACTOR, "[]"));
    assert_eq!(refused_tick["ok"], false, "no-scene tick refused");
    assert_eq!(refused_tick["error"]["code"], "session_changed");
}
