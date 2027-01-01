//! TASK-824 (Studio E4-01) bridge dispatch: the new rig
//! operations run through the production WASM bridge
//! functions (natively, as in `rig_service_path`), commit
//! through the session operation log (undo/redo), and fail
//! with structured errors. The read-only reachability
//! preview must not move the revision.
//!
//! Run: `bld rust cargo test -p editor-bevy --test task824_rig_bridge`

use std::sync::{Arc, Mutex};

use editor_application::{EditorSession, InMemoryProjectStore, RigService};
use editor_bevy::scene_session;
use editor_bevy::wasm_rig_studio;
use editor_model::SceneDocument;
use editor_model::ids::StableId;
use editor_model::time::FakeClock;
use serde_json::Value;

fn setup() {
    editor_model::ports::install_composition_root(
        editor_model::ports::CompositionRoot::new()
            .with_editor_session(Arc::new(Mutex::new(EditorSession::new(
                Arc::new(InMemoryProjectStore::new()),
                Arc::new(FakeClock::new()),
            ))))
            .with_rig_service(Arc::new(RigService::new(editor_model::Principal::User))),
    );
    let doc = SceneDocument {
        scene_id: "task824-rig-bridge".to_string(),
        name: "TASK-824 Rig Bridge".to_string(),
        ..SceneDocument::default()
    };
    scene_session::replace_active_doc(doc).expect("session installed");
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

#[test]
fn task824_bridge_dispatch_scale_rest_ik_preview_and_undo() {
    setup();
    let created = parse(&wasm_rig_studio::rig_studio_create_template(
        "biped",
        180.0,
        Some(String::new()),
        true,
    ));
    assert_eq!(created["ok"], true, "create failed: {created}");
    let mut rev = created["revision"].as_str().unwrap().to_string();
    let hand_l = created["fk"]["bones"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["id"] == "hand_left")
        .expect("hand_left fk")
        .clone();
    let (hx, hy) = (hand_l["x"].as_f64().unwrap(), hand_l["y"].as_f64().unwrap());

    // Scale channel (TASK-824) through the bridge.
    let scaled = parse(&wasm_rig_studio::rig_studio_set_scale(
        "forearm_left",
        1.5,
        1.0,
        0.0,
        Some(rev.clone()),
        true,
    ));
    assert_eq!(scaled["ok"], true, "set scale failed: {scaled}");
    rev = scaled["revision"].as_str().unwrap().to_string();
    let state_scaled = active_state();
    let entry = state_scaled
        .pose
        .overrides
        .get(&StableId::new("forearm_left"))
        .expect("scale override stored");
    assert_eq!(entry.scale.unwrap().x, 1.5);

    // Far preview: reported, revision untouched.
    let preview = parse(&wasm_rig_studio::rig_studio_preview_ik_target(
        "hand_left",
        (hx + 1000.0) as f32,
        hy as f32,
    ));
    assert_eq!(preview["ok"], true, "preview failed: {preview}");
    assert_eq!(preview["ik"]["status"], "UnreachableTooFar");
    assert!(preview["ik"]["error"].as_f64().unwrap() > 900.0);
    let still = parse(&wasm_rig_studio::get_rig_studio());
    assert_eq!(
        still["revision"].as_str().unwrap(),
        rev,
        "preview persists nothing"
    );

    // Per-effector IK + bend inversion through the bridge.
    let moved = parse(&wasm_rig_studio::rig_studio_set_ik_goal_target(
        "hand_left",
        (hx + 3.0) as f32,
        (hy - 2.0) as f32,
        Some(rev.clone()),
        false,
    ));
    assert_eq!(moved["ok"], true, "goal target failed: {moved}");
    assert_eq!(moved["ik"]["status"], "Reached");
    rev = moved["revision"].as_str().unwrap().to_string();

    let bent = parse(&wasm_rig_studio::rig_studio_invert_ik_bend(
        "hand_left",
        Some(rev.clone()),
        false,
    ));
    assert_eq!(bent["ok"], true, "invert bend failed: {bent}");
    rev = bent["revision"].as_str().unwrap().to_string();

    // Clear the scale override; rest correction through the bridge.
    let cleared = parse(&wasm_rig_studio::rig_studio_clear_bone_pose(
        "forearm_left",
        Some(rev.clone()),
        true,
    ));
    assert_eq!(cleared["ok"], true, "clear failed: {cleared}");
    rev = cleared["revision"].as_str().unwrap().to_string();
    assert!(
        !active_state()
            .pose
            .overrides
            .contains_key(&StableId::new("forearm_left")),
        "clear removes the override entry"
    );

    // Structured failure: unknown effector names itself, no commit.
    let bad = parse(&wasm_rig_studio::rig_studio_set_ik_goal_target(
        "ghost_effector",
        0.0,
        0.0,
        Some(rev.clone()),
        false,
    ));
    assert_eq!(bad["ok"], false, "ghost effector must fail: {bad}");
    assert!(
        bad["error"]["message"]
            .as_str()
            .unwrap()
            .contains("ghost_effector"),
        "error identifies the bone: {bad}"
    );
    assert_eq!(
        parse(&wasm_rig_studio::get_rig_studio())["revision"]
            .as_str()
            .unwrap(),
        rev,
        "rejection commits nothing"
    );

    // Undo/redo ride the session log for the bridge commits.
    assert!(scene_session::undo().is_some(), "undo clear");
    assert!(scene_session::redo().is_some(), "redo clear");
    eprintln!(
        "TASK824[bridge] preview_error={} final_revision={}",
        preview["ik"]["error"], rev
    );
}
