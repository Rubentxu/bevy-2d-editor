//! WASM bridge for the Rigging & Animation Studio (TASK-218, C12).
//!
//! Thin adapters over the pure `editor-model::rig_studio` ops:
//! each mutation loads the persisted state, computes the next one
//! with model logic (template creation, snapping, IK re-solve,
//! weight renormalisation, walk baking, key editing — never in
//! React), and commits it through `Command::SetRigStudioState`
//! via `scene_session::apply_command`, so undo/redo ride the
//! document operation log exactly like entity commands. A model
//! error leaves the document untouched and is returned as
//! `{ok:false,error}` JSON — never a panic across the bridge.
//!
//! Read paths (`get_rig_studio`, `rig_studio_fk`,
//! `rig_studio_sample_clip`) evaluate FK/sampling in Rust; the
//! frontend only scales the returned world positions for display.

use wasm_bindgen::prelude::*;

use editor_model::command::{Command, CommandEnvelope, CommandMetadata};
use editor_model::ids::StableId;
use editor_model::rig_studio::{RigStudioError, RigStudioState};
use editor_model::rig_templates::{RigTemplateKind, RigTemplateParams};

fn current_state() -> Option<RigStudioState> {
    crate::scene_session::snapshot_active_doc().and_then(|doc| doc.rig_studio())
}

fn fk_json(state: &RigStudioState, pose: Option<&editor_model::rig::Pose>) -> serde_json::Value {
    let positions = state.world_positions(pose);
    let bones: Vec<serde_json::Value> = match &positions {
        Ok(positions) => state
            .skeleton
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

fn ok_response(state: &RigStudioState) -> String {
    serde_json::json!({
        "ok": true,
        "state": state,
        "fk": fk_json(state, None),
    })
    .to_string()
}

fn err_response(error: impl std::fmt::Display) -> String {
    serde_json::json!({ "ok": false, "error": error.to_string() }).to_string()
}

/// Commit `next` through the typed command path (undoable).
fn commit(next: RigStudioState) -> String {
    let envelope = CommandEnvelope {
        command: Command::SetRigStudioState {
            state: Some(next.clone()),
        },
        metadata: CommandMetadata::now("user"),
    };
    match crate::scene_session::apply_command(&envelope) {
        Ok(_) => ok_response(&next),
        Err(e) => err_response(e),
    }
}

/// Load state, apply a pure model edit to a clone, commit it.
fn mutate<F>(edit: F) -> String
where
    F: FnOnce(&mut RigStudioState) -> Result<(), RigStudioError>,
{
    let Some(mut state) = current_state() else {
        return err_response("no rig studio state in the active scene");
    };
    match edit(&mut state) {
        Ok(()) => commit(state),
        Err(e) => err_response(e),
    }
}

/// The active scene's persisted rig studio state, if any.
#[wasm_bindgen]
pub fn get_rig_studio() -> String {
    match current_state() {
        Some(state) => serde_json::json!({ "ok": true, "state": state }).to_string(),
        None => serde_json::json!({ "ok": true, "state": null }).to_string(),
    }
}

/// FK world positions under the current pose (Rust-evaluated).
#[wasm_bindgen]
pub fn rig_studio_fk() -> String {
    match current_state() {
        Some(state) => serde_json::json!({ "ok": true, "fk": fk_json(&state, None) }).to_string(),
        None => err_response("no rig studio state in the active scene"),
    }
}

/// FK world positions sampled from the active clip at `t_ms`.
#[wasm_bindgen]
pub fn rig_studio_sample_clip(t_ms: f32) -> String {
    let Some(state) = current_state() else {
        return err_response("no rig studio state in the active scene");
    };
    match state.sample_active_clip(t_ms) {
        Ok(Some(pose)) => {
            serde_json::json!({ "ok": true, "fk": fk_json(&state, Some(&pose)) }).to_string()
        }
        Ok(None) => err_response("no active clip loaded in the timeline"),
        Err(e) => err_response(e),
    }
}

/// Create a rig from a C10 template slug at the given size.
#[wasm_bindgen]
pub fn rig_studio_create_template(kind_slug: &str, size: f32) -> String {
    let Some(kind) = RigTemplateKind::all()
        .iter()
        .copied()
        .find(|k| k.slug() == kind_slug)
    else {
        return err_response(format!("unknown rig template '{kind_slug}'"));
    };
    let mut params = kind.default_params();
    params.size = size;
    match RigStudioState::from_template(kind, &params, 42) {
        Ok(state) => commit(state),
        Err(e) => err_response(e),
    }
}

/// Set a bone's pose rotation (radians), snapped in Rust.
#[wasm_bindgen]
pub fn rig_studio_set_rotation(bone: &str, rotation_rad: f32, snap_rad: f32) -> String {
    let bone = StableId::new(bone);
    mutate(|state| state.set_bone_rotation(&bone, rotation_rad, snap_rad))
}

/// Set a bone's pose translation (parent space), snapped in Rust.
#[wasm_bindgen]
pub fn rig_studio_set_translation(bone: &str, x: f32, y: f32, snap_units: f32) -> String {
    let bone = StableId::new(bone);
    mutate(|state| state.set_bone_translation(&bone, x, y, snap_units))
}

/// Move the IK goal target; the re-solved pose is committed.
#[wasm_bindgen]
pub fn rig_studio_set_ik_target(x: f32, y: f32) -> String {
    let Some(mut state) = current_state() else {
        return err_response("no rig studio state in the active scene");
    };
    match state.set_ik_target((x, y)) {
        Ok(report) => {
            let ik = serde_json::json!({
                "status": format!("{:?}", report.status),
                "error": report.error,
                "achieved_x": report.achieved.x,
                "achieved_y": report.achieved.y,
                "target_x": report.target.x,
                "target_y": report.target.y,
            });
            let committed: serde_json::Value =
                serde_json::from_str(&commit(state)).unwrap_or(serde_json::Value::Null);
            let mut obj = committed.as_object().cloned().unwrap_or_default();
            obj.insert("ik".to_string(), ik);
            serde_json::Value::Object(obj).to_string()
        }
        Err(e) => err_response(e),
    }
}

/// Set one bone's raw influence weight on one vertex (renormalised).
#[wasm_bindgen]
pub fn rig_studio_set_vertex_weight(vertex: u32, bone: &str, weight: f32) -> String {
    let bone = StableId::new(bone);
    mutate(|state| state.set_vertex_weight(vertex as usize, &bone, weight))
}

/// Select the active skin.
#[wasm_bindgen]
pub fn rig_studio_set_active_skin(skin: &str) -> String {
    let skin = StableId::new(skin);
    mutate(|state| state.set_active_skin(&skin))
}

/// Generate a walk cycle (C11) baked to an editable clip.
#[wasm_bindgen]
pub fn rig_studio_generate_walk(clip_name: &str) -> String {
    let name = clip_name.to_string();
    mutate(|state| state.generate_walk_clip(&name))
}

/// Load a clip in the timeline (empty name clears it).
#[wasm_bindgen]
pub fn rig_studio_set_active_clip(clip_name: &str) -> String {
    let name = clip_name.to_string();
    mutate(|state| {
        if name.is_empty() {
            state.set_active_clip(None)
        } else {
            state.set_active_clip(Some(&name))
        }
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
    let bone = StableId::new(bone);
    let name = clip_name.to_string();
    mutate(|state| state.edit_clip_rotation_key(&name, &bone, key_index as usize, rotation_rad))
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
        return err_response(format!("unknown rig template '{kind_slug}'"));
    };
    let params: RigTemplateParams = kind.default_params();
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
