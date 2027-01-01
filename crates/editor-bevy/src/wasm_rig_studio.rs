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
//! TASK-260: every mutation takes the consumer's observed rig
//! revision (`expectedRevision`; `""` expects no rig yet, omitting
//! it is the legacy unguarded form) and threads it to the service
//! guard unchanged — the bridge no longer re-derives it from the
//! current document, so a change by another consumer between
//! observation and commit is rejected with the typed
//! `revision_conflict` instead of silently applying on top.
//!
//! Success responses are incremental by default:
//! `{ok:true, fk, revision, delta, response_mode:"delta"}` (plus
//! `ik` for IK moves) — `revision`/`delta` are TASK-236
//! additions. The full next state rides along only on explicit
//! opt-in (`includeSnapshot`), as `state` with
//! `response_mode:"snapshot"` — the exact legacy shape, for
//! consumers (the Rigging Studio panel) that render from the
//! response. Failures are structured:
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

use editor_model::Principal;
use editor_model::error_code::ErrorCode;
use editor_model::ids::StableId;
use editor_model::ports::RigServicePort;
use editor_model::rig_contract::{RigContractError, RigOp, RigOutcome, RigResponseMode};
use editor_model::rig_studio::RigStudioState;
use editor_model::rig_templates::RigTemplateKind;

fn current_state() -> Option<RigStudioState> {
    crate::scene_session::snapshot_active_doc().and_then(|doc| doc.rig_studio())
}

fn fk_json(state: &RigStudioState, pose: Option<&editor_model::rig::Pose>) -> serde_json::Value {
    // TASK-758: world frames carry both position and world rotation
    // from the single Rust FK evaluation, so the viewport can draw bone
    // orientation (a leaf bone's rotation has no descendant position to
    // move but is still an observable pose edit).
    let frames = state.world_frames(pose);
    // TASK-258: bone identity comes from the canonical
    // selected definition; the flat skeleton is only the
    // fallback for an unmigrated legacy state. (The `state`
    // JSON in responses still carries the derived flat view
    // for the frontend — see editor-model rig_studio docs.)
    let skeleton: &editor_model::rig::Skeleton = match state.selected_pair() {
        Some((def, _)) => &def.skeleton,
        None => &state.skeleton,
    };
    let bones: Vec<serde_json::Value> = match &frames {
        Ok(frames) => skeleton
            .bones
            .iter()
            .map(|bone| {
                let (pos, rotation) = frames
                    .get(&bone.id)
                    .copied()
                    .unwrap_or((editor_model::Vec2::new(0.0, 0.0), 0.0));
                serde_json::json!({
                    "id": bone.id.as_str(),
                    "name": bone.name,
                    "parent": bone.parent.as_ref().map(|p| p.as_str()),
                    "role": format!("{:?}", bone.role),
                    "side": format!("{:?}", bone.side),
                    "x": pos.x,
                    "y": pos.y,
                    "rotation": rotation,
                })
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    serde_json::json!({ "bones": bones })
}

fn ok_response(outcome: &RigOutcome, mode: RigResponseMode) -> String {
    let mut obj = serde_json::json!({
        "ok": true,
        "fk": fk_json(&outcome.state, None),
        "revision": outcome.delta.after_revision,
        "delta": outcome.delta.to_json(),
        "response_mode": mode.as_str(),
    });
    if mode.includes_snapshot() {
        obj["state"] = serde_json::json!(outcome.state);
    }
    if let Some(report) = &outcome.ik_report {
        obj["ik"] = serde_json::json!({
            "status": format!("{:?}", report.status),
            "error": report.error,
            "achieved_x": report.achieved.x,
            "achieved_y": report.achieved.y,
            "target_x": report.target.x,
            "target_y": report.target.y,
            "clamped_x": report.clamped_target.x,
            "clamped_y": report.clamped_target.y,
        });
    }
    obj.to_string()
}

fn service_err_response(error: &RigContractError) -> String {
    serde_json::json!({ "ok": false, "error": error.error_object() }).to_string()
}

/// Run one semantic op through the shared rig service and commit
/// its envelope through the session operation log (undoable).
/// `expected_revision` is the consumer-observed CAS token
/// (TASK-260): `Some("")` expects no rig yet, `None` is the
/// legacy unguarded form. It is never re-derived from `doc` —
/// that would silently rebase the consumer's intention.
fn run_op(op: RigOp, expected_revision: Option<&str>, include_snapshot: bool) -> String {
    let Some(doc) = crate::scene_session::snapshot_active_doc() else {
        return service_err_response(&RigContractError::NoRigState);
    };
    let Some(service) = crate::ports_bridge::with_rig_service() else {
        return service_err_response(&RigContractError::ServiceUnavailable);
    };
    match service.apply_rig_op(&doc, &Principal::User, expected_revision, &op) {
        Ok(outcome) => match crate::scene_session::apply_command(&outcome.envelope) {
            Ok(_) => ok_response(
                &outcome,
                RigResponseMode::from_include_snapshot(include_snapshot),
            ),
            Err(e) => serde_json::json!({
                "ok": false,
                "error": { "code": ErrorCode::ApplyFailed, "message": e.to_string() },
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
            let revision = editor_model::rig_contract::rig_revision(&state);
            serde_json::json!({ "ok": true, "state": state, "revision": revision }).to_string()
        }
        // `revision: null` makes observed-absent explicit for
        // CAS callers (TASK-260): `""` guards expect this state.
        None => serde_json::json!({ "ok": true, "state": null, "revision": null }).to_string(),
    }
}

/// FK world positions under the current pose (Rust-evaluated).
#[wasm_bindgen]
pub fn rig_studio_fk() -> String {
    match current_state() {
        Some(state) => serde_json::json!({ "ok": true, "fk": fk_json(&state, None) }).to_string(),
        None => service_err_response(&RigContractError::NoRigState),
    }
}

/// FK world positions sampled from the active clip at `t_ms`.
#[wasm_bindgen]
pub fn rig_studio_sample_clip(t_ms: f32) -> String {
    let Some(state) = current_state() else {
        return service_err_response(&RigContractError::NoRigState);
    };
    match state.sample_active_clip(t_ms) {
        Ok(Some(pose)) => {
            serde_json::json!({ "ok": true, "fk": fk_json(&state, Some(&pose)) }).to_string()
        }
        Ok(None) => service_err_response(&RigContractError::InvalidInput(
            "no active clip loaded in the timeline".to_string(),
        )),
        Err(e) => service_err_response(&RigContractError::Model(e)),
    }
}

/// Typed animation-tracks projection of the active clip
/// (TASK-761): `{ok:true, clip_name, duration_ms, loop_mode,
/// tracks:[{bone, bone_name, channel, query_only, keys}]}`.
/// Read-only and fetched once per clip/state change by the
/// tracks window — playback sampling never goes through here,
/// so no scene state is re-read per frame through this path.
/// Track identity is the bone StableId; `bone_name` is display
/// data only.
#[wasm_bindgen]
pub fn rig_studio_animation_tracks() -> String {
    let Some(state) = current_state() else {
        return service_err_response(&RigContractError::NoRigState);
    };
    match state.animation_tracks() {
        Ok(Some(view)) => serde_json::json!({
            "ok": true,
            "clip_name": view.clip_name,
            "duration_ms": view.duration_ms,
            "loop_mode": serde_json::to_value(view.loop_mode)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_else(|| format!("{:?}", view.loop_mode)),
            "tracks": serde_json::to_value(&view.tracks).unwrap_or(serde_json::Value::Null),
        })
        .to_string(),
        Ok(None) => service_err_response(&RigContractError::InvalidInput(
            "no active clip loaded in the timeline".to_string(),
        )),
        Err(e) => service_err_response(&RigContractError::Model(e)),
    }
}

/// Create a rig from a C10 template slug at the given size.
/// `expected_revision`: consumer-observed CAS token (`""` =
/// expect no rig yet; omit = legacy unguarded). `include_snapshot`:
/// TASK-260 opt-in for the full state in the reply (default delta).
#[wasm_bindgen]
pub fn rig_studio_create_template(
    kind_slug: &str,
    size: f32,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    run_op(
        RigOp::CreateFromTemplateSlug {
            slug: kind_slug.to_string(),
            size,
            seed: 42,
        },
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// Set a bone's pose rotation (radians), snapped in Rust.
/// CAS + snapshot params per `rig_studio_create_template`.
#[wasm_bindgen]
pub fn rig_studio_set_rotation(
    bone: &str,
    rotation_rad: f32,
    snap_rad: f32,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    run_op(
        RigOp::SetBoneRotation {
            bone: StableId::new(bone),
            rotation_rad,
            snap_rad,
        },
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// Set a bone's pose translation (parent space), snapped in Rust.
/// CAS + snapshot params per `rig_studio_create_template`.
#[wasm_bindgen]
pub fn rig_studio_set_translation(
    bone: &str,
    x: f32,
    y: f32,
    snap_units: f32,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    run_op(
        RigOp::SetBoneTranslation {
            bone: StableId::new(bone),
            x,
            y,
            snap_units,
        },
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// Set a bone's pose scale (parent space), snapped in Rust.
/// TASK-824: the scale peer of `rig_studio_set_translation`.
/// CAS + snapshot params per `rig_studio_create_template`.
#[wasm_bindgen]
pub fn rig_studio_set_scale(
    bone: &str,
    x: f32,
    y: f32,
    snap_units: f32,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    run_op(
        RigOp::SetBoneScale {
            bone: StableId::new(bone),
            x,
            y,
            snap_units,
        },
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// Replace a bone's rest transform in the selected definition
/// (TASK-824): the shared base correction; pose overrides and
/// clip keys keep precedence over it.
/// CAS + snapshot params per `rig_studio_create_template`.
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn rig_studio_set_rest(
    bone: &str,
    tx: f32,
    ty: f32,
    rotation_rad: f32,
    sx: f32,
    sy: f32,
    pivot_x: f32,
    pivot_y: f32,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    run_op(
        RigOp::SetBoneRest {
            bone: StableId::new(bone),
            rest: editor_model::rig::BoneLocalTransform {
                translation: editor_model::composition::RigPoint::new(tx, ty),
                rotation_rad,
                scale: editor_model::Vec2::new(sx, sy),
                pivot: editor_model::composition::RigPoint::new(pivot_x, pivot_y),
            },
        },
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// Remove one bone's pose override (TASK-824): restores that
/// bone to its rest base; absent entries are a no-op.
/// CAS + snapshot params per `rig_studio_create_template`.
#[wasm_bindgen]
pub fn rig_studio_clear_bone_pose(
    bone: &str,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    run_op(
        RigOp::ClearBonePoseOverride {
            bone: StableId::new(bone),
        },
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// Move one chain's IK goal target, addressed by its
/// effector bone (TASK-824); the re-solved pose is committed.
/// CAS + snapshot params per `rig_studio_create_template`.
#[wasm_bindgen]
pub fn rig_studio_set_ik_goal_target(
    effector: &str,
    x: f32,
    y: f32,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    run_op(
        RigOp::SetIkTargetForGoal {
            effector: StableId::new(effector),
            x,
            y,
        },
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// Flip one chain's bend side and re-solve at its current
/// target (TASK-824); root and effector stay put.
/// CAS + snapshot params per `rig_studio_create_template`.
#[wasm_bindgen]
pub fn rig_studio_invert_ik_bend(
    effector: &str,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    run_op(
        RigOp::InvertIkBend {
            effector: StableId::new(effector),
        },
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// Report a prospective IK target without persisting
/// anything (TASK-824): read-only evaluation over the active
/// state, mirroring the FK read paths above. The reply
/// carries the same `ik` report shape as a committed solve,
/// so an unreachable request shows its clamped target and
/// error distance before any approximation is accepted.
#[wasm_bindgen]
pub fn rig_studio_preview_ik_target(effector: &str, x: f32, y: f32) -> String {
    let Some(state) = current_state() else {
        return service_err_response(&RigContractError::NoRigState);
    };
    match state.preview_ik_target(&StableId::new(effector), (x, y)) {
        Ok(report) => serde_json::json!({
            "ok": true,
            "ik": {
                "status": format!("{:?}", report.status),
                "error": report.error,
                "achieved_x": report.achieved.x,
                "achieved_y": report.achieved.y,
                "target_x": report.target.x,
                "target_y": report.target.y,
                "clamped_x": report.clamped_target.x,
                "clamped_y": report.clamped_target.y,
            },
        })
        .to_string(),
        Err(e) => service_err_response(&RigContractError::Model(e)),
    }
}

/// Move the IK goal target; the re-solved pose is committed.
/// CAS + snapshot params per `rig_studio_create_template`.
#[wasm_bindgen]
pub fn rig_studio_set_ik_target(
    x: f32,
    y: f32,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    run_op(
        RigOp::SetIkTarget { x, y },
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// Set one bone's raw influence weight on one vertex (renormalised).
/// CAS + snapshot params per `rig_studio_create_template`.
#[wasm_bindgen]
pub fn rig_studio_set_vertex_weight(
    vertex: u32,
    bone: &str,
    weight: f32,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    run_op(
        RigOp::SetVertexWeight {
            vertex,
            bone: StableId::new(bone),
            weight,
        },
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// Select the active skin.
/// CAS + snapshot params per `rig_studio_create_template`.
#[wasm_bindgen]
pub fn rig_studio_set_active_skin(
    skin: &str,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    run_op(
        RigOp::SetActiveSkin {
            skin: StableId::new(skin),
        },
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// Generate a walk cycle (C11) baked to an editable clip.
/// CAS + snapshot params per `rig_studio_create_template`.
#[wasm_bindgen]
pub fn rig_studio_generate_walk(
    clip_name: &str,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    run_op(
        RigOp::GenerateWalkClip {
            clip_name: clip_name.to_string(),
        },
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// Load a clip in the timeline (empty name clears it).
/// CAS + snapshot params per `rig_studio_create_template`.
#[wasm_bindgen]
pub fn rig_studio_set_active_clip(
    clip_name: &str,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    run_op(
        RigOp::SetActiveClip {
            clip_name: if clip_name.is_empty() {
                None
            } else {
                Some(clip_name.to_string())
            },
        },
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// Edit one rotation key's value in a clip ("editar curva").
/// CAS + snapshot params per `rig_studio_create_template`.
#[wasm_bindgen]
pub fn rig_studio_edit_key(
    clip_name: &str,
    bone: &str,
    key_index: u32,
    rotation_rad: f32,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    run_op(
        RigOp::EditClipRotationKey {
            clip_name: clip_name.to_string(),
            bone: StableId::new(bone),
            key_index,
            rotation_rad,
        },
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// Edit one translation key's value in a clip (TASK-824).
/// CAS + snapshot params per `rig_studio_create_template`.
#[wasm_bindgen]
pub fn rig_studio_edit_translation_key(
    clip_name: &str,
    bone: &str,
    key_index: u32,
    x: f32,
    y: f32,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    run_op(
        RigOp::EditClipTranslationKey {
            clip_name: clip_name.to_string(),
            bone: StableId::new(bone),
            key_index,
            x,
            y,
        },
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// Edit one scale key's value in a clip (TASK-824).
/// CAS + snapshot params per `rig_studio_create_template`.
#[wasm_bindgen]
pub fn rig_studio_edit_scale_key(
    clip_name: &str,
    bone: &str,
    key_index: u32,
    x: f32,
    y: f32,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    run_op(
        RigOp::EditClipScaleKey {
            clip_name: clip_name.to_string(),
            bone: StableId::new(bone),
            key_index,
            x,
            y,
        },
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// Add an instance of a registered definition and select it
/// (TASK-351: GUI surface for `RigOp::AddInstance`, closing the
/// declared inventory gap — the service side already existed).
/// CAS + snapshot params per `rig_studio_create_template`.
#[wasm_bindgen]
pub fn rig_studio_add_instance(
    definition_id: &str,
    instance_id: &str,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    run_op(
        RigOp::AddInstance {
            definition_id: StableId::new(definition_id),
            instance_id: StableId::new(instance_id),
        },
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// Instantiate one high-level character recipe (TASK-785):
/// `recipe_json` is the exact [`CharacterRecipe`] the gallery
/// preview executed and returned (installed kit + version,
/// template, effective parameters, seed, gallery entry). The
/// shared rig service generates the blueprint and merges an
/// origin-stamped editable instance into the active document
/// (starting the rig when none exists), committed through the
/// usual undoable envelope. One call per character — never per
/// bone. A recipe/generation rejection leaves the document
/// untouched. CAS + snapshot params per
/// `rig_studio_create_template`.
#[wasm_bindgen]
pub fn rig_studio_instantiate_character(
    recipe_json: &str,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    let recipe: editor_model::CharacterRecipe = match serde_json::from_str(recipe_json) {
        Ok(recipe) => recipe,
        Err(e) => {
            return service_err_response(&RigContractError::InvalidInput(format!(
                "invalid character recipe JSON: {e}"
            )));
        }
    };
    run_op(
        RigOp::InstantiateCharacterRecipe { recipe },
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// Select an instance (the derived compatibility view follows
/// the canonical selection). TASK-351 instance surface.
/// CAS + snapshot params per `rig_studio_create_template`.
#[wasm_bindgen]
pub fn rig_studio_select_instance(
    instance_id: &str,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    run_op(
        RigOp::SelectInstance {
            instance_id: StableId::new(instance_id),
        },
        expected_revision.as_deref(),
        include_snapshot,
    )
}

/// Set a bone rotation on any instance (selected or not);
/// siblings keep their own poses. TASK-351 instance surface.
/// CAS + snapshot params per `rig_studio_create_template`.
#[wasm_bindgen]
pub fn rig_studio_set_instance_bone_rotation(
    instance_id: &str,
    bone: &str,
    rotation_rad: f32,
    snap_rad: f32,
    expected_revision: Option<String>,
    include_snapshot: bool,
) -> String {
    run_op(
        RigOp::SetInstanceBoneRotation {
            instance_id: StableId::new(instance_id),
            bone: StableId::new(bone),
            rotation_rad,
            snap_rad,
        },
        expected_revision.as_deref(),
        include_snapshot,
    )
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
        return service_err_response(&RigContractError::InvalidInput(format!(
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
