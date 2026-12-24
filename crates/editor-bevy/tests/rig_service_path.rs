//! TASK-236 (R03) AC2: the WASM bridge path uses the shared
//! rigging service — same implementation native callers drive —
//! with undo/redo riding the session operation log and
//! structured errors.
//!
//! This test registers the production pieces exactly as the
//! WASM composition root does (`EditorSession` + `RigService`
//! port cells), focuses an empty document, then drives the real
//! `#[wasm_bindgen]` bridge functions natively: create, bone
//! edit, IK, weights, walk bake, structured failures, and
//! undo/redo through `scene_session`.

use std::sync::{Arc, Mutex};

use editor_application::{EditorSession, InMemoryProjectStore, RigService};
use editor_bevy::scene_session;
use editor_bevy::wasm_rig_studio;
use editor_model::SceneDocument;
use editor_model::ids::StableId;
use editor_model::time::FakeClock;
use serde_json::Value;

fn setup() {
    editor_model::ports::register_editor_session(Arc::new(Mutex::new(EditorSession::new(
        Arc::new(InMemoryProjectStore::new()),
        Arc::new(FakeClock::new()),
    ))));
    editor_model::ports::register_rig_service(Arc::new(RigService::new("user")));
    let mut doc = SceneDocument::default();
    doc.scene_id = "rig-service-path".to_string();
    doc.name = "Rig Service Path".to_string();
    scene_session::replace_active_doc(doc);
}

fn parse(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|e| panic!("bridge returned non-JSON ({e}): {raw}"))
}

fn active_state() -> editor_model::rig_studio::RigStudioState {
    scene_session::snapshot_active_doc()
        .expect("active doc")
        .rig_studio()
        .expect("rig studio state")
}

fn forearm_rotation() -> Option<f32> {
    let state = active_state();
    state
        .pose
        .overrides
        .get(&StableId::new("forearm_left"))
        .and_then(|o| o.rotation_rad)
}

#[test]
fn ac2_wasm_bridge_uses_shared_service_with_undo_redo_and_structured_errors() {
    setup();

    // Create via the bridge (service slug op, seed 42).
    let created = parse(&wasm_rig_studio::rig_studio_create_template("biped", 180.0));
    assert_eq!(created["ok"], true, "create failed: {created}");
    assert!(created["revision"].is_string(), "revision reported: {created}");
    assert_eq!(created["delta"]["changed"], serde_json::json!(["rig_studio"]));
    assert!(created["delta"]["before_revision"].is_null());
    let bones = created["state"]["skeleton"]["bones"].as_array().expect("bones");
    assert!(bones.len() > 10);
    let hand = created["fk"]["bones"]
        .as_array()
        .expect("fk bones")
        .iter()
        .find(|b| b["id"] == "hand_left")
        .expect("hand_left fk")
        .clone();
    let (hx, hy) = (hand["x"].as_f64().unwrap(), hand["y"].as_f64().unwrap());

    // Bone edit via the bridge.
    let rotated = parse(&wasm_rig_studio::rig_studio_set_rotation(
        "forearm_left", 0.5, 0.0,
    ));
    assert_eq!(rotated["ok"], true, "rotation failed: {rotated}");
    let changed = rotated["delta"]["changed"].as_array().expect("changed list");
    assert!(
        changed.iter().any(|c| c == "pose"),
        "delta names the pose section (mirror sync also folds instances): {changed:?}"
    );
    assert!((forearm_rotation().unwrap() - 0.5).abs() < 1e-6);

    // Structured errors: typed code + message, document untouched.
    let bad_bone = parse(&wasm_rig_studio::rig_studio_set_rotation(
        "no_such_bone", 1.0, 0.0,
    ));
    assert_eq!(bad_bone["ok"], false);
    assert_eq!(bad_bone["error"]["code"], "invalid_input");
    assert!(
        bad_bone["error"]["message"]
            .as_str()
            .unwrap()
            .contains("no_such_bone"),
        "message names the bone: {bad_bone}"
    );
    let bad_skin = parse(&wasm_rig_studio::rig_studio_set_active_skin("no_such_skin"));
    assert_eq!(bad_skin["ok"], false);
    assert_eq!(bad_skin["error"]["code"], "invalid_input");
    let bad_slug = parse(&wasm_rig_studio::rig_studio_create_template(
        "no_such_template", 100.0,
    ));
    assert_eq!(bad_slug["ok"], false);
    assert_eq!(bad_slug["error"]["code"], "invalid_input");
    assert!((forearm_rotation().unwrap() - 0.5).abs() < 1e-6, "errors mutated nothing");

    // IK via the bridge: report rides the success response.
    let ik = parse(&wasm_rig_studio::rig_studio_set_ik_target(
        (hx + 20.0) as f32, (hy - 15.0) as f32,
    ));
    assert_eq!(ik["ok"], true, "ik failed: {ik}");
    assert!(ik["ik"].is_object(), "ik report present: {ik}");
    assert!(
        ik["ik"]["error"].as_f64().expect("ik error") < 30.0,
        "ik error small: {ik}"
    );

    // Weights + walk bake via the bridge.
    let state = active_state();
    let dominant = state.skinned_mesh.as_ref().unwrap().weights[0]
        .influences
        .iter()
        .max_by(|a, b| a.weight.total_cmp(&b.weight))
        .unwrap()
        .bone
        .clone();
    let weighted = parse(&wasm_rig_studio::rig_studio_set_vertex_weight(
        0,
        dominant.as_str(),
        3.0,
    ));
    assert_eq!(weighted["ok"], true, "weight failed: {weighted}");
    let walked = parse(&wasm_rig_studio::rig_studio_generate_walk("walk"));
    assert_eq!(walked["ok"], true, "walk failed: {walked}");
    assert!(active_state().clips.iter().any(|c| c.name == "walk"));

    // Undo/redo ride the session operation log. History so far:
    // create, rotation, ik, weight, walk (errors pushed nothing).
    assert!(scene_session::undo().is_some(), "undo walk");
    assert!(
        active_state().clips.is_empty(),
        "undoing the bake removes the walk clip"
    );
    assert!(scene_session::redo().is_some(), "redo walk");
    assert!(
        active_state().clips.iter().any(|c| c.name == "walk"),
        "redo restores the walk clip"
    );
    // Walk back past walk, weight and IK to the rotation edit.
    assert!(scene_session::undo().is_some());
    assert!(scene_session::undo().is_some());
    assert!(scene_session::undo().is_some());
    assert!(scene_session::undo().is_some());
    assert_eq!(
        forearm_rotation(),
        None,
        "undoing the rotation edit clears the override"
    );
    assert!(scene_session::redo().is_some(), "redo rotation");
    assert!(
        (forearm_rotation().unwrap() - 0.5).abs() < 1e-6,
        "redo reapplies the rotation edit"
    );
}
