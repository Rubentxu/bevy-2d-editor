//! WASM bridge for the Colisiones studio (TASK-772).
//!
//! Thin adapter over the pure `editor_model::physics` geometry model
//! (TASK-223): alpha tracing, bake options, the atomic vertex move
//! (`PhysicsStudioState::move_collider_vertex`) and the three-layer
//! overlay all live in the model. This bridge only translates
//! intent (owner entity, alpha bytes, a dragged vertex in model
//! y-up source units) into model calls and commits the result
//! through `scene_session::apply_command` as ONE
//! `SetPhysicsStudioState` operation, so a vertex drag is a single
//! undoable document operation (TASK-772 AC1). The display-space
//! conversion (screen y-down <-> model y-up, sprite anchor/scale
//! placement) belongs to the panel boundary and happens exactly
//! once there; every coordinate crossing this bridge is already
//! model y-up (TASK-772 AC2). Body simulation is out of scope and
//! never claimed here (TASK-772 AC3).
//!
//! Errors are structured `{code, message, ...}`; an invalid vertex
//! move additionally carries `collider`/`contour`/`vertex` so the
//! panel can name the offending vertex while the document keeps
//! the last valid baked result.

use editor_model::Principal;
use editor_model::command::{Command, CommandEnvelope, CommandMetadata};
use editor_model::document::Vec2;
use editor_model::ids::StableId;
use editor_model::physics::{
    AlphaImage, AuthoredCollider, BakeOptions, ColliderRole, ColliderSource, CollisionFilter,
    LAYER_PLAYER, PhysicsError, PhysicsMaterial, PhysicsStudioState, TraceOptions, trace_alpha,
};
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

fn err(code: &str, message: impl std::fmt::Display) -> String {
    json!({ "ok": false, "error": { "code": code, "message": message.to_string() } }).to_string()
}

fn physics_err(error: &PhysicsError) -> String {
    match error {
        PhysicsError::InvalidVertex {
            collider,
            contour,
            vertex,
            reason,
        } => json!({
            "ok": false,
            "error": {
                "code": "invalid_vertex",
                "message": error.to_string(),
                "collider": collider.as_str(),
                "contour": contour,
                "vertex": vertex,
                "reason": reason,
            },
        })
        .to_string(),
        PhysicsError::UnknownCollider(id) => json!({
            "ok": false,
            "error": {
                "code": "unknown_collider",
                "message": error.to_string(),
                "collider": id.as_str(),
            },
        })
        .to_string(),
        other => err("invalid_input", other),
    }
}

fn no_scene() -> String {
    err("no_active_scene", "no active scene document")
}

/// Per-collider summary shared by every physics response: the same
/// fields the `physics-*` CLI lane reports (TASK-772 AC2 parity).
fn collider_summary(c: &AuthoredCollider) -> Value {
    let source_kind = match &c.source {
        ColliderSource::Silhouette(_) => "silhouette",
        ColliderSource::Polygon(_) => "polygon",
        ColliderSource::Capsule { .. } => "capsule",
        ColliderSource::Circle { .. } => "circle",
    };
    json!({
        "id": c.id.as_str(),
        "owner_entity": c.owner_entity.as_ref().map(|o| o.as_str()),
        "role": c.role,
        "source_kind": source_kind,
        "bake_hash": c.bake_hash,
        "is_stale": c.is_stale(),
        "area": c.area(),
        "bake_options": c.bake_options,
    })
}

fn state_summaries(state: &PhysicsStudioState) -> Vec<Value> {
    state.colliders.iter().map(collider_summary).collect()
}

/// Commit a validated next state as one undoable document
/// operation. Returns the post-commit scene revision token.
fn commit_state(state: PhysicsStudioState) -> Result<String, String> {
    let envelope = CommandEnvelope {
        command: Command::SetPhysicsStudioState {
            state: Some(state),
        },
        metadata: CommandMetadata::now(Principal::User),
    };
    crate::scene_session::apply_command(&envelope)
        .map_err(|e| format!("apply failed: {e}"))?;
    Ok(crate::scene_session::scene_revision_token())
}

fn current_state() -> Option<PhysicsStudioState> {
    crate::scene_session::snapshot_active_doc().and_then(|doc| doc.physics_studio())
}

/// The active scene's persisted physics studio state, if any, with
/// per-collider bake hash / staleness summaries.
#[wasm_bindgen]
pub fn get_physics_studio() -> String {
    match current_state() {
        Some(state) => {
            let colliders = state_summaries(&state);
            json!({
                "ok": true,
                "state": state,
                "colliders": colliders,
                "revision": crate::scene_session::scene_revision_token(),
            })
            .to_string()
        }
        None => json!({
            "ok": true,
            "state": null,
            "colliders": [],
            "revision": crate::scene_session::scene_revision_token(),
        })
        .to_string(),
    }
}

/// Sprite entities of the active scene the studio can trace from:
/// id, name, texture asset, anchor (pivot) with its normalized
/// offset, and Transform2D scale — the placement inputs the panel
/// applies identically on every reopen (TASK-772 AC3).
#[wasm_bindgen]
pub fn physics_studio_entities() -> String {
    let Some(doc) = crate::scene_session::snapshot_active_doc() else {
        return no_scene();
    };
    let entities: Vec<Value> = doc
        .entities
        .iter()
        .filter_map(|entity| {
            let sprite = entity
                .components
                .iter()
                .find(|c| c.type_id.as_str() == "editor.Sprite2D")?;
            let asset = sprite.values.get("asset").and_then(Value::as_str).unwrap_or("");
            let anchor = sprite
                .values
                .get("anchor")
                .and_then(Value::as_str)
                .unwrap_or("Center");
            let (ax, ay) = crate::dynamic_scene::anchor_str_to_normalized_offset(anchor);
            let scale = entity
                .components
                .iter()
                .find(|c| c.type_id.as_str() == "editor.Transform2D")
                .and_then(|t| t.values.get("scale"));
            let (sx, sy) = match scale {
                Some(s) => (
                    s.get("x").and_then(Value::as_f64).unwrap_or(1.0),
                    s.get("y").and_then(Value::as_f64).unwrap_or(1.0),
                ),
                None => (1.0, 1.0),
            };
            Some(json!({
                "id": entity.id.as_str(),
                "name": entity.name,
                "asset": asset,
                "anchor": anchor,
                "anchor_offset": [ax, ay],
                "scale": [sx, sy],
            }))
        })
        .collect();
    json!({ "ok": true, "entities": entities }).to_string()
}

/// Trace a sprite's alpha into a collider owned by `owner_entity`
/// and commit it (upserting the `physics-<owner>` collider) as one
/// operation. `alpha_json` is the `AlphaImage` JSON
/// (`{width, height, alpha}` bytes, top row first — the model's
/// trace performs the single y-down -> y-up flip). A trace/bake
/// failure leaves the document untouched.
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn physics_studio_trace(
    owner_entity: &str,
    alpha_json: &str,
    simplify_tolerance: Option<f64>,
    decompose_convex: bool,
) -> String {
    let Some(doc) = crate::scene_session::snapshot_active_doc() else {
        return no_scene();
    };
    let owner = StableId::new(owner_entity);
    if !doc.entities.iter().any(|e| e.id == owner) {
        return err(
            "unknown_entity",
            format!("unknown sprite entity '{owner_entity}'"),
        );
    }
    let image: AlphaImage = match serde_json::from_str(alpha_json) {
        Ok(image) => image,
        Err(e) => return err("invalid_input", format!("alpha image JSON: {e}")),
    };
    let silhouette = match trace_alpha(&image, &TraceOptions::default()) {
        Ok(sil) => sil,
        Err(e) => return physics_err(&e),
    };
    let tolerance = simplify_tolerance.map(|t| t as f32);
    let options = BakeOptions {
        simplify_tolerance: tolerance,
        decompose_convex,
    };
    let collider_id = StableId::new(&format!("physics-{owner_entity}"));
    let collider = match AuthoredCollider::bake(
        collider_id.clone(),
        Some(owner),
        ColliderRole::Solid,
        PhysicsMaterial::default(),
        CollisionFilter::permissive(LAYER_PLAYER).expect("LAYER_PLAYER is a valid membership"),
        ColliderSource::Silhouette(silhouette),
        options,
    ) {
        Ok(c) => c,
        Err(e) => return physics_err(&e),
    };
    let mut state = current_state().unwrap_or_default();
    if let Err(e) = state.upsert_collider(collider) {
        return physics_err(&e);
    }
    let summary = collider_summary(
        state
            .get_collider(&collider_id)
            .expect("just upserted collider"),
    );
    let overlay = state
        .get_collider(&collider_id)
        .expect("just upserted collider")
        .overlay(tolerance);
    match (commit_state(state), overlay) {
        (Ok(revision), Ok(overlay)) => json!({
            "ok": true,
            "revision": revision,
            "collider": summary,
            "overlay": overlay,
        })
        .to_string(),
        (Ok(_), Err(e)) => physics_err(&e),
        (Err(message), _) => err("apply_failed", message),
    }
}

/// Move one source vertex of a stored collider and rebake it as ONE
/// undoable operation (the studio drag gesture). Coordinates are
/// model y-up source units. A shape that no longer bakes is
/// refused with the vertex named; the document keeps the last
/// valid baked result.
#[wasm_bindgen]
pub fn physics_studio_move_vertex(
    collider: &str,
    contour: u32,
    vertex: u32,
    x: f64,
    y: f64,
) -> String {
    let Some(mut state) = current_state() else {
        return err(
            "no_physics_studio",
            "scene has no physics studio state yet; trace a sprite first",
        );
    };
    let id = StableId::new(collider);
    if let Err(e) =
        state.move_collider_vertex(&id, contour as usize, vertex as usize, Vec2::new(x as f32, y as f32))
    {
        return physics_err(&e);
    }
    let stored = state.get_collider(&id).expect("moved collider stored");
    let summary = collider_summary(stored);
    let overlay = stored.overlay(stored.bake_options.simplify_tolerance);
    match (commit_state(state), overlay) {
        (Ok(revision), Ok(overlay)) => json!({
            "ok": true,
            "revision": revision,
            "collider": summary,
            "overlay": overlay,
        })
        .to_string(),
        (Ok(_), Err(e)) => physics_err(&e),
        (Err(message), _) => err("apply_failed", message),
    }
}

/// Read-only three-layer overlay (contour / simplified / convex
/// pieces) of one stored collider at a display tolerance. Never
/// mutates the document.
#[wasm_bindgen]
pub fn physics_studio_overlay(collider: &str, simplify_tolerance: Option<f64>) -> String {
    let Some(state) = current_state() else {
        return err(
            "no_physics_studio",
            "scene has no physics studio state yet; trace a sprite first",
        );
    };
    let id = StableId::new(collider);
    let Some(stored) = state.get_collider(&id) else {
        return physics_err(&PhysicsError::UnknownCollider(id));
    };
    let tolerance = simplify_tolerance.map(|t| t as f32);
    match stored.overlay(tolerance) {
        Ok(overlay) => json!({ "ok": true, "overlay": overlay }).to_string(),
        Err(e) => physics_err(&e),
    }
}
