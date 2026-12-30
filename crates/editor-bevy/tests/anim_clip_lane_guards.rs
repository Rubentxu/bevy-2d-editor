//! TASK-795 — guarded graphic-session animation lane (`anim.clip_list`
//! / `anim.clip_upsert` / `anim.marker_add` / `anim.assign` cores in
//! `preview_animation`): session identity + revision CAS guards,
//! typed errors shared with the native `SceneService` projection,
//! and the shared-clip rename flow (upsert the renamed definition,
//! add its marker, re-assign both entities) over the real native
//! cores (`anim_studio_*_inner`, the same bodies the WASM wrappers
//! delegate to).
//!
//! These tests pin that a `session_changed` / `revision_conflict` /
//! typed domain rejection mutates nothing, and that the happy path
//! moves exactly the focused document's revision.

#[path = "support/mod.rs"]
mod support;

use editor_bevy::preview_runtime::{
    anim_studio_assign_inner, anim_studio_marker_add_inner, anim_studio_upsert_clip_inner,
    get_anim_studio_inner,
};
use editor_bevy::scene_session;
use editor_model::document::SceneDocument;
use editor_model::revision::try_revision_of_json;
use std::sync::{Arc, Mutex};

const SCENE_ID: &str = "t795-scene";

fn fresh_session() {
    let session: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
        Arc::new(Mutex::new(support::FakeSessionWithDefaults::default()));
    editor_model::ports::install_composition_root(
        editor_model::ports::CompositionRoot::new().with_editor_session(session),
    );
}

/// Two sprite entities sharing clip `walk` (one marker), mirroring
/// the GUI rename spec's shared-clip initial entry.
fn shared_clip_doc() -> SceneDocument {
    serde_json::from_str(
        r#"{
          "version": "0.1",
          "scene_id": "t795-scene",
          "name": "t795-scene",
          "entities": [
            {
              "id": "t795-a",
              "name": "ClipA",
              "components": [
                { "type_id": "editor.Name", "values": { "name": "ClipA" } },
                {
                  "type_id": "editor.Sprite2D",
                  "values": {
                    "asset": "t795-atlas.png",
                    "color": { "r": 1, "g": 1, "b": 1, "a": 1 },
                    "anchor": "Center",
                    "clip": "walk",
                    "clip_auto_play": true
                  }
                }
              ]
            },
            {
              "id": "t795-b",
              "name": "ClipB",
              "components": [
                { "type_id": "editor.Name", "values": { "name": "ClipB" } },
                {
                  "type_id": "editor.Sprite2D",
                  "values": {
                    "asset": "t795-atlas.png",
                    "color": { "r": 1, "g": 1, "b": 1, "a": 1 },
                    "anchor": "Center",
                    "clip": "walk",
                    "clip_auto_play": false
                  }
                }
              ]
            }
          ],
          "animation_clips": [
            {
              "name": "walk",
              "atlas": "t795-atlas.png",
              "frames": [
                { "x": 0, "y": 0, "w": 64, "h": 64 },
                { "x": 64, "y": 0, "w": 64, "h": 64 },
                { "x": 128, "y": 0, "w": 64, "h": 64 },
                { "x": 192, "y": 0, "w": 64, "h": 64 }
              ],
              "frame_duration_ms": 400,
              "loop": true,
              "markers": [{ "name": "step", "elapsed_ms": 400 }]
            }
          ]
        }"#,
    )
    .expect("shared-clip fixture parses")
}

fn focus(doc: SceneDocument) {
    scene_session::replace_active_doc(doc).expect("session installed");
}

fn envelope(raw: &str) -> serde_json::Value {
    serde_json::from_str(raw).expect("animation lane returns a JSON envelope")
}

fn focused_revision() -> String {
    let env = envelope(&get_anim_studio_inner());
    assert_eq!(env["ok"], true, "get_anim_studio ok: {env}");
    assert_eq!(env["scene_id"], SCENE_ID);
    env["revision"]
        .as_str()
        .expect("focused revision present")
        .to_string()
}

fn focused_doc() -> SceneDocument {
    scene_session::snapshot_active_doc().expect("scene must stay focused")
}

fn binding(entity_id: &str) -> Option<(String, Option<bool>)> {
    let doc = focused_doc();
    let entity = doc.entities.iter().find(|e| e.id.as_str() == entity_id)?;
    let sprite = entity
        .components
        .iter()
        .find(|c| c.type_id.as_str() == "editor.Sprite2D")?;
    let clip = sprite.values.get("clip")?.as_str()?.to_string();
    let auto_play = sprite
        .values
        .get("clip_auto_play")
        .and_then(|v| v.as_bool());
    Some((clip, auto_play))
}

fn renamed_clip_json() -> String {
    let walk = shared_clip_doc()
        .animation_clip("walk")
        .expect("fixture clip");
    let mut run = walk.clone();
    run.name = "run".to_string();
    serde_json::to_string(&run).expect("clip serializes")
}

#[test]
fn shared_clip_rename_flow_upserts_marks_and_reassigns_both_entities() {
    fresh_session();
    focus(shared_clip_doc());
    let rev_walk = focused_revision();
    assert_eq!(
        rev_walk,
        try_revision_of_json(&focused_doc()).expect("focused revision"),
        "lane revision is the single TASK-285 document digest"
    );

    // Rename the shared clip the bounded way: upsert the renamed
    // definition (same frames/markers), add the second marker, and
    // re-assign both entities — each step chained on the revision
    // the previous envelope returned.
    let upserted = envelope(&anim_studio_upsert_clip_inner(
        &renamed_clip_json(),
        Some(SCENE_ID),
        Some(&rev_walk),
        true,
    ));
    assert_eq!(upserted["ok"], true, "upsert run ok: {upserted}");
    assert_eq!(upserted["scene_id"], SCENE_ID);
    assert_eq!(upserted["clip"]["name"], "run");
    assert_eq!(upserted["clip"]["markers"][0]["name"], "step");
    assert_eq!(
        upserted["delta"]["changed"],
        serde_json::json!(["animation_clips"])
    );
    assert_eq!(upserted["response_mode"], "snapshot");
    let state_clips = upserted["state"]["animation_clips"]
        .as_array()
        .expect("snapshot carries extension animation_clips");
    assert!(
        state_clips.iter().any(|c| c["name"] == "run"),
        "snapshot shows the renamed clip: {state_clips:?}"
    );
    let rev_run = upserted["revision"].as_str().expect("revision").to_string();
    assert_ne!(rev_run, rev_walk);

    let marked = envelope(&anim_studio_marker_add_inner(
        "run",
        "beat",
        1200,
        Some(SCENE_ID),
        Some(&rev_run),
        false,
    ));
    assert_eq!(marked["ok"], true, "marker_add beat ok: {marked}");
    assert_eq!(marked["marker"]["name"], "beat");
    assert_eq!(marked["marker"]["elapsed_ms"], 1200);
    let rev_marked = marked["revision"].as_str().expect("revision").to_string();
    assert_ne!(rev_marked, rev_run);

    let assigned_a = envelope(&anim_studio_assign_inner(
        "t795-a",
        "run",
        true,
        Some(SCENE_ID),
        Some(&rev_marked),
        false,
    ));
    assert_eq!(assigned_a["ok"], true, "assign a ok: {assigned_a}");
    assert_eq!(assigned_a["clip"], "run");
    assert_eq!(assigned_a["previous_clip"], "walk");
    assert_eq!(
        assigned_a["delta"]["changed"],
        serde_json::json!(["entities"])
    );
    let rev_a = assigned_a["revision"]
        .as_str()
        .expect("revision")
        .to_string();

    let assigned_b = envelope(&anim_studio_assign_inner(
        "t795-b",
        "run",
        false,
        Some(SCENE_ID),
        Some(&rev_a),
        true,
    ));
    assert_eq!(assigned_b["ok"], true, "assign b ok: {assigned_b}");
    assert_eq!(binding("t795-a"), Some(("run".to_string(), Some(true))));
    assert_eq!(binding("t795-b"), Some(("run".to_string(), Some(false))));

    // Read-back through the lane read: both definitions, run with
    // both markers in authored order.
    let read = envelope(&get_anim_studio_inner());
    let names: Vec<&str> = read["clips"]
        .as_array()
        .expect("clips array")
        .iter()
        .filter_map(|c| c["name"].as_str())
        .collect();
    assert_eq!(names, ["walk", "run"]);
    let run = read["clips"]
        .as_array()
        .expect("clips array")
        .iter()
        .find(|c| c["name"] == "run")
        .expect("run clip present");
    assert_eq!(
        run["markers"],
        serde_json::json!([
            { "name": "step", "elapsed_ms": 400 },
            { "name": "beat", "elapsed_ms": 1200 },
        ])
    );
    scene_session::clear_active_doc();
}

#[test]
fn session_change_and_stale_revision_refuse_without_mutating() {
    fresh_session();
    focus(shared_clip_doc());
    let rev_walk = focused_revision();
    let before = focused_doc();

    let wrong_session = envelope(&anim_studio_assign_inner(
        "t795-a",
        "walk",
        true,
        Some("other-scene"),
        None,
        false,
    ));
    assert_eq!(
        wrong_session["ok"], false,
        "wrong session refused: {wrong_session}"
    );
    assert_eq!(wrong_session["error"]["code"], "session_changed");
    assert_eq!(wrong_session["error"]["expected_scene_id"], "other-scene");
    assert_eq!(wrong_session["error"]["actual_scene_id"], SCENE_ID);

    let stale = envelope(&anim_studio_marker_add_inner(
        "walk",
        "beat",
        1200,
        Some(SCENE_ID),
        Some("stale-revision"),
        false,
    ));
    assert_eq!(stale["ok"], false, "stale revision refused: {stale}");
    assert_eq!(stale["error"]["code"], "revision_conflict");
    assert_eq!(stale["error"]["expected_revision"], "stale-revision");
    assert_eq!(stale["error"]["actual_revision"], rev_walk);

    assert_eq!(
        focused_doc(),
        before,
        "refusals leave the document untouched"
    );
    assert_eq!(focused_revision(), rev_walk);
    scene_session::clear_active_doc();
}

#[test]
fn domain_rejections_carry_the_native_service_messages() {
    fresh_session();
    focus(shared_clip_doc());
    let rev_walk = focused_revision();
    let before = focused_doc();

    // Unknown clip on marker_add: native `not_found` projection.
    let unknown_clip = envelope(&anim_studio_marker_add_inner(
        "ghost",
        "beat",
        100,
        Some(SCENE_ID),
        Some(&rev_walk),
        false,
    ));
    assert_eq!(unknown_clip["error"]["code"], "not_found");
    assert_eq!(unknown_clip["error"]["message"], "scene not found: ghost");

    // Marker outside the 1600 ms cycle: `invalid_input` with the
    // model's validate message verbatim.
    let outside = envelope(&anim_studio_marker_add_inner(
        "walk",
        "late",
        1600,
        Some(SCENE_ID),
        Some(&rev_walk),
        false,
    ));
    assert_eq!(outside["error"]["code"], "invalid_input");
    assert_eq!(
        outside["error"]["message"],
        "animation clip 'walk' marker 'late' at 1600 ms is outside the clip cycle (1600 ms)"
    );

    // Assign: undefined clip first, then missing entity — both
    // `not_found` with the native message shape.
    let unknown_assign_clip = envelope(&anim_studio_assign_inner(
        "t795-a",
        "ghost",
        true,
        Some(SCENE_ID),
        Some(&rev_walk),
        false,
    ));
    assert_eq!(unknown_assign_clip["error"]["code"], "not_found");
    assert_eq!(
        unknown_assign_clip["error"]["message"],
        "scene not found: ghost"
    );
    let unknown_entity = envelope(&anim_studio_assign_inner(
        "nope",
        "walk",
        true,
        Some(SCENE_ID),
        Some(&rev_walk),
        false,
    ));
    assert_eq!(unknown_entity["error"]["code"], "not_found");
    assert_eq!(unknown_entity["error"]["message"], "scene not found: nope");

    // Upsert validation: a clip with no frames writes nothing.
    let invalid_clip = envelope(&anim_studio_upsert_clip_inner(
        r#"{"name":"empty","frames":[],"frame_duration_ms":400,"loop":true}"#,
        Some(SCENE_ID),
        Some(&rev_walk),
        false,
    ));
    assert_eq!(invalid_clip["error"]["code"], "invalid_input");
    assert_eq!(
        invalid_clip["error"]["message"],
        "animation clip 'empty' must define at least one frame"
    );

    assert_eq!(focused_doc(), before, "domain rejections mutate nothing");
    assert_eq!(focused_revision(), rev_walk);
    scene_session::clear_active_doc();
}

#[test]
fn identical_upsert_is_effect_no_op() {
    fresh_session();
    focus(shared_clip_doc());
    let rev_walk = focused_revision();
    let walk_json = serde_json::to_string(&shared_clip_doc().animation_clip("walk").expect("walk"))
        .expect("clip serializes");

    let noop = envelope(&anim_studio_upsert_clip_inner(
        &walk_json,
        Some(SCENE_ID),
        Some(&rev_walk),
        false,
    ));
    assert_eq!(noop["ok"], false, "identical upsert refused: {noop}");
    assert_eq!(noop["error"]["code"], "effect_no_op");
    assert_eq!(focused_revision(), rev_walk, "no-op commits nothing");
    scene_session::clear_active_doc();
}
