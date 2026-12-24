//! WASM bridge for the Rigging & Animation Studio (TASK-218, C12;
//! TASK-236, R03).
//!
//! Thin adapters over the shared semantic rigging service
//! (`editor_application::RigService`, reached through the
//! `editor_model::ports::RigServicePort` cell — the same
//! implementation native callers use, per the H1.4 dependency
//! direction): each mutation describes a [`RigOp`], the service
//! guards on the current content revision, runs the pure model
//! edit, and returns an undoable `SetRigStudioState` envelope,
//! which this bridge commits through `scene_session::apply_command`
//! so undo/redo ride the document operation log exactly like
//! entity commands. React never computes FK/IK/weights: it
//! captures intent (numbers) and renders FK positions the bridge
//! evaluates with `world_positions`.
//!
//! Success responses carry `{ok:true, state, fk, revision, delta}`
//! (plus `ik` for IK moves) — `revision`/`delta` are TASK-236
//! additions. Failures are structured:
//! `{ok:false, error:{code, message, …}}` with the service's
//! stable codes (`revision_conflict`, `no_rig_state`,
//! `unknown_definition`, `unknown_instance`, `orphan_instance`,
//! `invalid_input`, …) instead of a bare string; a rejected op
//! leaves the document untouched.
//!
//! Read paths (`get_rig_studio`, `rig_studio_fk`,
//! `rig_studio_sample_clip`) evaluate FK/sampling in Rust; the
//! frontend only scales the returned world positions for display.

use wasm_bindgen::prelude::*;

use editor_model::ids::StableId;
use editor_model::ports::{RigServicePort, with_rig_service};
use editor_model::rig_service::{RigOp, RigOutcome, RigServiceError, current_rig_revision};
use editor_model::rig_studio::RigStudioState;
use editor_model::rig_templates::RigTemplateKind;

fn current_state() -> Option<RigStudioState> {
    crate::scene_session::snapshot_active_doc().and_then(|doc| doc.rig_studio())
}

fn fk_json(state: &RigStudioState, pose: Option<&editor_model::rig::Pose>) -> serde_json::Value {
    let positions = state.world_positions(pose);
    // TASK-258: bone identity comes from the canonical
    // selected definition; the flat skeleton is only the
    // fallback for an unmigrated legacy state. (The `state`
    // JSON in responses still carries the derived flat view
    // for the frontend — see editor-model rig_studio docs.)
    let skeleton: &editor_model::rig::Skeleton = match state.selected_pair() {
        Some((def, _)) => &def.skeleton,
        None => &state.skeleton,
    };
    let bones: Vec<serde_json::Value> = match &positions {
        Ok(positions) => skeleton
            .bones
            .iter()
            .map(|bone| {
                let pos = positions
                    .get(&bone.id)
                    .copied()
                    .unwrap_or(editor_model::Vec2::new(0.0, 0.0));
                serde_json::json!({
                    "id": bone.id.as_str(),
                    "name": bone.name,
                    "parent": bone.parent.as_ref().map(|p| p.as_str()),
                    "role": format!("{:?}", bone.role),
                    "side": format!("{:?}", bone.side),
                    "x": pos.x,
                    "y": pos.y,
                })
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    serde_json::json!({ "bones": bones })
}

fn ok_response(outcome: &RigOutcome) -> String {
    let mut obj = serde_json::json!({
        "ok": true,
        "state": outcome.state,
        "fk": fk_json(&outcome.state, None),
        "revision": outcome.delta.after_revision,
        "delta": outcome.delta.to_json(),
    });
    if let Some(report) = &outcome.ik_report {
        obj["ik"] = serde_json::json!({
            "status": format!("{:?}", report.status),
            "error": report.error,
            "achieved_x": report.achieved.x,
            "achieved_y": report.achieved.y,
            "target_x": report.target.x,
            "target_y": report.target.y,
        });
    }
    obj.to_string()
}

fn service_err_response(error: &RigServiceError) -> String {
    serde_json::json!({ "ok": false, "error": error.error_object() }).to_string()
}

/// Run one semantic op through the shared rig service and commit
/// its envelope through the session operation log (undoable).
fn run_op(op: RigOp) -> String {
    let Some(doc) = crate::scene_session::snapshot_active_doc() else {
        return service_err_response(&RigServiceError::NoRigState);
    };
    let Some(service) = with_rig_service() else {
        return service_err_response(&RigServiceError::ServiceUnavailable);
    };
    // Single-threaded bridge: always start from the current
    // revision, so the guard passes unless the document moved
    // between snapshot and apply (it cannot interleave here).
    let expected = current_rig_revision(&doc).unwrap_or_default();
    match service.apply_rig_op(&doc, "user", Some(&expected), &op) {
        Ok(outcome) => match crate::scene_session::apply_command(&outcome.envelope) {
            Ok(_) => ok_response(&outcome),
            Err(e) => serde_json::json!({
                "ok": false,
                "error": { "code": "apply_failed", "message": e.to_string() },
            })
            .to_string(),
        },
        Err(e) => service_err_response(&e),
    }
}

/// The active scene's persisted rig studio state, if any.
#[wasm_bindgen]
pub fn get_rig_studio() -> String {
    match current_state() {
        Some(state) => {
            let revision = editor_model::rig_service::rig_revision(&state);
            serde_json::json!({ "ok": true, "state": state, "revision": revision }).to_string()
        }
        None => serde_json::json!({ "ok": true, "state": null }).to_string(),
    }
}

/// FK world positions under the current pose (Rust-evaluated).
#[wasm_bindgen]
pub fn rig_studio_fk() -> String {
    match current_state() {
        Some(state) => serde_json::json!({ "ok": true, "fk": fk_json(&state, None) }).to_string(),
        None => service_err_response(&RigServiceError::NoRigState),
    }
}

/// FK world positions sampled from the active clip at `t_ms`.
#[wasm_bindgen]
pub fn rig_studio_sample_clip(t_ms: f32) -> String {
    let Some(state) = current_state() else {
        return service_err_response(&RigServiceError::NoRigState);
    };
    match state.sample_active_clip(t_ms) {
        Ok(Some(pose)) => {
            serde_json::json!({ "ok": true, "fk": fk_json(&state, Some(&pose)) }).to_string()
        }
        Ok(None) => service_err_response(&RigServiceError::InvalidInput(
            "no active clip loaded in the timeline".to_string(),
        )),
        Err(e) => service_err_response(&RigServiceError::Model(e)),
    }
}

/// Create a rig from a C10 template slug at the given size.
#[wasm_bindgen]
pub fn rig_studio_create_template(kind_slug: &str, size: f32) -> String {
    run_op(RigOp::CreateFromTemplateSlug {
        slug: kind_slug.to_string(),
        size,
        seed: 42,
    })
}

/// Set a bone's pose rotation (radians), snapped in Rust.
#[wasm_bindgen]
pub fn rig_studio_set_rotation(bone: &str, rotation_rad: f32, snap_rad: f32) -> String {
    run_op(RigOp::SetBoneRotation {
        bone: StableId::new(bone),
        rotation_rad,
        snap_rad,
    })
}

/// Set a bone's pose translation (parent space), snapped in Rust.
#[wasm_bindgen]
pub fn rig_studio_set_translation(bone: &str, x: f32, y: f32, snap_units: f32) -> String {
    run_op(RigOp::SetBoneTranslation {
        bone: StableId::new(bone),
        x,
        y,
        snap_units,
    })
}

/// Move the IK goal target; the re-solved pose is committed.
#[wasm_bindgen]
pub fn rig_studio_set_ik_target(x: f32, y: f32) -> String {
    run_op(RigOp::SetIkTarget { x, y })
}

/// Set one bone's raw influence weight on one vertex (renormalised).
#[wasm_bindgen]
pub fn rig_studio_set_vertex_weight(vertex: u32, bone: &str, weight: f32) -> String {
    run_op(RigOp::SetVertexWeight {
        vertex,
        bone: StableId::new(bone),
        weight,
    })
}

/// Select the active skin.
#[wasm_bindgen]
pub fn rig_studio_set_active_skin(skin: &str) -> String {
    run_op(RigOp::SetActiveSkin {
        skin: StableId::new(skin),
    })
}

/// Generate a walk cycle (C11) baked to an editable clip.
#[wasm_bindgen]
pub fn rig_studio_generate_walk(clip_name: &str) -> String {
    run_op(RigOp::GenerateWalkClip {
        clip_name: clip_name.to_string(),
    })
}

/// Load a clip in the timeline (empty name clears it).
#[wasm_bindgen]
pub fn rig_studio_set_active_clip(clip_name: &str) -> String {
    run_op(RigOp::SetActiveClip {
        clip_name: if clip_name.is_empty() {
            None
        } else {
            Some(clip_name.to_string())
        },
    })
}

/// Edit one rotation key's value in a clip ("editar curva").
#[wasm_bindgen]
pub fn rig_studio_edit_key(
    clip_name: &str,
    bone: &str,
    key_index: u32,
    rotation_rad: f32,
) -> String {
    run_op(RigOp::EditClipRotationKey {
        clip_name: clip_name.to_string(),
        bone: StableId::new(bone),
        key_index,
        rotation_rad,
    })
}

/// Template parameters for a slug (defaults), for the panel's
/// initial size field. Presentation data only.
#[wasm_bindgen]
pub fn rig_studio_template_defaults(kind_slug: &str) -> String {
    let Some(kind) = RigTemplateKind::all()
        .iter()
        .copied()
        .find(|k| k.slug() == kind_slug)
    else {
        return service_err_response(&RigServiceError::InvalidInput(format!(
            "unknown rig template '{kind_slug}'"
        )));
    };
    let params = kind.default_params();
    serde_json::json!({
        "ok": true,
        "slug": kind.slug(),
        "size": params.size,
        "segments": params.segments,
        "limb_pairs": params.limb_pairs,
        "limb_segments": params.limb_segments,
    })
    .to_string()
}
