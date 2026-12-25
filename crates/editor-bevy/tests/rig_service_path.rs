//! TASK-236 (R03) AC2: the WASM bridge path uses the shared
//! rigging service — same implementation native callers drive —
//! with undo/redo riding the session operation log and
//! structured errors.
//!
//! This test registers the production pieces exactly as the
//! WASM composition root does (`EditorSession` + `RigService`
//! composition root), focuses an empty document, then drives the real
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
    editor_model::ports::install_composition_root(
        editor_model::ports::CompositionRoot::new()
            .with_editor_session(Arc::new(Mutex::new(EditorSession::new(
                Arc::new(InMemoryProjectStore::new()),
                Arc::new(FakeClock::new()),
            ))))
            .with_rig_service(Arc::new(RigService::new(editor_model::Principal::User))),
    );
    let mut doc = SceneDocument::default();
    doc.scene_id = "rig-service-path".to_string();
    doc.name = "Rig Service Path".to_string();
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

    // Create via the bridge (service slug op, seed 42). TASK-260:
    // the consumer threads its observed revision (expect-absent
    // here) and opts into the snapshot reply explicitly.
    let created = parse(&wasm_rig_studio::rig_studio_create_template(
        "biped",
        180.0,
        Some(String::new()),
        true,
    ));
    assert_eq!(created["ok"], true, "create failed: {created}");
    assert_eq!(created["response_mode"], "snapshot");
    let mut rev = created["revision"].as_str().expect("create revision").to_string();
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

    // Bone edit via the bridge, guarded by the observed revision.
    let rotated = parse(&wasm_rig_studio::rig_studio_set_rotation(
        "forearm_left",
        0.5,
        0.0,
        Some(rev.clone()),
        true,
    ));
    assert_eq!(rotated["ok"], true, "rotation failed: {rotated}");
    rev = rotated["revision"].as_str().expect("rotation revision").to_string();
    let changed = rotated["delta"]["changed"].as_array().expect("changed list");
    assert!(
        changed.iter().any(|c| c == "pose"),
        "delta names the pose section (mirror sync also folds instances): {changed:?}"
    );
    assert!((forearm_rotation().unwrap() - 0.5).abs() < 1e-6);

    // Structured errors: typed code + message, document untouched.
    let bad_bone = parse(&wasm_rig_studio::rig_studio_set_rotation(
        "no_such_bone",
        1.0,
        0.0,
        Some(rev.clone()),
        false,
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
    let bad_skin = parse(&wasm_rig_studio::rig_studio_set_active_skin(
        "no_such_skin",
        Some(rev.clone()),
        false,
    ));
    assert_eq!(bad_skin["ok"], false);
    assert_eq!(bad_skin["error"]["code"], "invalid_input");
    let bad_slug = parse(&wasm_rig_studio::rig_studio_create_template(
        "no_such_template",
        100.0,
        Some(rev.clone()),
        false,
    ));
    assert_eq!(bad_slug["ok"], false);
    assert_eq!(bad_slug["error"]["code"], "invalid_input");
    assert!((forearm_rotation().unwrap() - 0.5).abs() < 1e-6, "errors mutated nothing");

    // IK via the bridge: report rides the success response.
    let ik = parse(&wasm_rig_studio::rig_studio_set_ik_target(
        (hx + 20.0) as f32,
        (hy - 15.0) as f32,
        Some(rev.clone()),
        false,
    ));
    assert_eq!(ik["ok"], true, "ik failed: {ik}");
    assert!(ik.get("state").is_none(), "delta reply carries no state: {ik}");
    rev = ik["revision"].as_str().expect("ik revision").to_string();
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
        Some(rev.clone()),
        false,
    ));
    assert_eq!(weighted["ok"], true, "weight failed: {weighted}");
    rev = weighted["revision"].as_str().expect("weight revision").to_string();
    let walked = parse(&wasm_rig_studio::rig_studio_generate_walk(
        "walk",
        Some(rev.clone()),
        false,
    ));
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

/// TASK-260 AC at the bridge: two consumers observe the same
/// revision; the first commit wins, the second's incompatible
/// change is rejected with the typed conflict and no loss —
/// then succeeds after re-observing. Also pins the incremental
/// default (no `state`) vs the explicit snapshot opt-in, and
/// prints byte/latency measurements for the report.
#[test]
fn task260_two_consumers_same_revision_second_conflicts_delta_default() {
    use std::time::Instant;

    setup();
    let created = parse(&wasm_rig_studio::rig_studio_create_template(
        "biped",
        180.0,
        Some(String::new()),
        false,
    ));
    assert_eq!(created["ok"], true, "create failed: {created}");
    assert_eq!(created["response_mode"], "delta");
    assert!(created.get("state").is_none(), "delta create: {created}");
    let rev0 = created["revision"].as_str().expect("rev0").to_string();

    // Both consumers observe the same revision.
    let obs_a = parse(&wasm_rig_studio::get_rig_studio());
    let obs_b = parse(&wasm_rig_studio::get_rig_studio());
    assert_eq!(obs_a["revision"], rev0);
    assert_eq!(obs_b["revision"], rev0);

    // Consumer A commits first (delta reply by default).
    let raw_a = wasm_rig_studio::rig_studio_set_rotation(
        "forearm_left",
        0.5,
        0.0,
        Some(rev0.clone()),
        false,
    );
    let a = parse(&raw_a);
    assert_eq!(a["ok"], true, "consumer A failed: {a}");
    assert!(a.get("state").is_none(), "default reply is delta-only: {a}");
    assert_eq!(a["response_mode"], "delta");
    assert!(a["fk"]["bones"].is_array(), "fk confirmation rides delta: {a}");
    let rev_a = a["revision"].as_str().expect("revA").to_string();
    assert_ne!(rev_a, rev0);
    assert!((forearm_rotation().unwrap() - 0.5).abs() < 1e-6);

    // Consumer B's incompatible change on the stale revision is
    // rejected, typed, without loss or silent application.
    let b = parse(&wasm_rig_studio::rig_studio_set_rotation(
        "forearm_left",
        0.9,
        0.0,
        Some(rev0.clone()),
        false,
    ));
    assert_eq!(b["ok"], false, "stale consumer B must conflict: {b}");
    assert_eq!(b["error"]["code"], "revision_conflict");
    assert_eq!(b["error"]["expected_revision"], rev0);
    assert_eq!(b["error"]["actual_revision"], rev_a);
    assert!(
        (forearm_rotation().unwrap() - 0.5).abs() < 1e-6,
        "conflict must not overwrite the winner"
    );

    // B re-observes and retries with the snapshot opt-in.
    let obs_b2 = parse(&wasm_rig_studio::get_rig_studio());
    assert_eq!(obs_b2["revision"], rev_a);
    let raw_b = wasm_rig_studio::rig_studio_set_rotation(
        "forearm_left",
        0.9,
        0.0,
        Some(rev_a.clone()),
        true,
    );
    let b2 = parse(&raw_b);
    assert_eq!(b2["ok"], true, "re-observed B failed: {b2}");
    assert_eq!(b2["response_mode"], "snapshot");
    assert!(b2["state"]["skeleton"]["bones"].is_array());
    assert!((forearm_rotation().unwrap() - 0.9).abs() < 1e-6);

    // Measurements (method: UTF-8 JSON string lengths of identical
    // biped rotations, this process; latency: mean wall time of
    // alternating guarded rotations incl. commit + serialize).
    println!(
        "RIG260 bridge_bytes delta_reply={} snapshot_reply={}",
        raw_a.len(),
        raw_b.len()
    );
    assert!(
        raw_a.len() * 4 < raw_b.len(),
        "delta reply must be a fraction of the snapshot reply ({} vs {})",
        raw_a.len(),
        raw_b.len()
    );
    let mut rev = b2["revision"].as_str().expect("revB").to_string();
    let n = 30;
    let start = Instant::now();
    for i in 0..n {
        let v = if i % 2 == 0 { 0.4 } else { 0.6 };
        let out = parse(&wasm_rig_studio::rig_studio_set_rotation(
            "forearm_left",
            v,
            0.0,
            Some(rev.clone()),
            false,
        ));
        assert_eq!(out["ok"], true, "latency loop failed: {out}");
        rev = out["revision"].as_str().expect("loop revision").to_string();
    }
    let per_op_ms = start.elapsed().as_secs_f64() / n as f64 * 1000.0;
    println!("RIG260 bridge_latency_ms_per_op={per_op_ms:.3} (n={n}, delta mode)");
}

/// TASK-351: the instance ops reach the GUI bridge — add/select/
/// per-instance bone rotation through the same shared service,
/// with sibling isolation and structured FK errors.
#[test]
fn task351_instance_ops_via_bridge() {
    setup();
    let created = parse(&wasm_rig_studio::rig_studio_create_template(
        "biped",
        180.0,
        Some(String::new()),
        true,
    ));
    assert_eq!(created["ok"], true, "create failed: {created}");
    let mut rev = created["revision"].as_str().expect("create revision").to_string();
    let state = active_state();
    let definition_id = state.definitions[0].id.as_str().to_string();
    let default_instance = state.instances[0].id.as_str().to_string();
    assert_eq!(
        state.selected_instance.as_ref().map(|i| i.as_str()),
        Some(default_instance.as_str())
    );

    // Add an instance of the registered definition (auto-selected).
    let added = parse(&wasm_rig_studio::rig_studio_add_instance(
        &definition_id,
        "hero_b",
        Some(rev.clone()),
        true,
    ));
    assert_eq!(added["ok"], true, "add_instance failed: {added}");
    rev = added["revision"].as_str().expect("add revision").to_string();
    let state = active_state();
    assert_eq!(state.instances.len(), 2);
    assert_eq!(
        state.selected_instance.as_ref().map(|i| i.as_str()),
        Some("hero_b")
    );

    // Rotate a bone on the non-default instance only.
    let rotated = parse(&wasm_rig_studio::rig_studio_set_instance_bone_rotation(
        "hero_b",
        "forearm_left",
        0.9,
        0.0,
        Some(rev.clone()),
        true,
    ));
    assert_eq!(rotated["ok"], true, "instance rotation failed: {rotated}");
    rev = rotated["revision"].as_str().expect("rotate revision").to_string();
    let state = active_state();
    let hero_b = state
        .instances
        .iter()
        .find(|i| i.id.as_str() == "hero_b")
        .expect("hero_b instance");
    let hero_b_rot = hero_b
        .pose
        .overrides
        .get(&StableId::new("forearm_left"))
        .and_then(|o| o.rotation_rad)
        .expect("hero_b forearm override");
    assert!((hero_b_rot - 0.9).abs() < 1e-6);
    let default_inst = state
        .instances
        .iter()
        .find(|i| i.id.as_str() == default_instance)
        .expect("default instance");
    assert!(
        default_inst
            .pose
            .overrides
            .get(&StableId::new("forearm_left"))
            .and_then(|o| o.rotation_rad)
            .is_none(),
        "sibling instance pose untouched"
    );

    // Select back the default instance; hero_b keeps its pose.
    let selected = parse(&wasm_rig_studio::rig_studio_select_instance(
        &default_instance,
        Some(rev.clone()),
        true,
    ));
    assert_eq!(selected["ok"], true, "select failed: {selected}");
    rev = selected["revision"].as_str().expect("select revision").to_string();
    let state = active_state();
    assert_eq!(
        state.selected_instance.as_ref().map(|i| i.as_str()),
        Some(default_instance.as_str())
    );
    assert!(
        state
            .pose
            .overrides
            .get(&StableId::new("forearm_left"))
            .and_then(|o| o.rotation_rad)
            .is_none(),
        "flat view follows the selected (default) instance"
    );

    // Structured FK errors leave the document untouched.
    let bad_def = parse(&wasm_rig_studio::rig_studio_add_instance(
        "no_such_definition",
        "hero_c",
        Some(rev.clone()),
        false,
    ));
    assert_eq!(bad_def["ok"], false);
    assert_eq!(bad_def["error"]["code"], "unknown_definition");
    let bad_inst = parse(&wasm_rig_studio::rig_studio_select_instance(
        "no_such_instance",
        Some(rev.clone()),
        false,
    ));
    assert_eq!(bad_inst["ok"], false);
    assert_eq!(bad_inst["error"]["code"], "unknown_instance");
    let bad_rot = parse(&wasm_rig_studio::rig_studio_set_instance_bone_rotation(
        "no_such_instance",
        "forearm_left",
        0.1,
        0.0,
        Some(rev.clone()),
        false,
    ));
    assert_eq!(bad_rot["ok"], false);
    assert_eq!(bad_rot["error"]["code"], "unknown_instance");
    let dup = parse(&wasm_rig_studio::rig_studio_add_instance(
        &definition_id,
        "hero_b",
        Some(rev.clone()),
        false,
    ));
    assert_eq!(dup["ok"], false);
    assert_eq!(dup["error"]["code"], "invalid_input");
    let after = parse(&wasm_rig_studio::get_rig_studio());
    assert_eq!(
        after["revision"].as_str(),
        Some(rev.as_str()),
        "rejected instance ops mutated nothing"
    );
}
