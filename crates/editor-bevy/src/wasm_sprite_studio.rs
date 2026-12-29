//! WASM bridge for the Sprite Studio (TASK-222, C16).
//!
//! Thin adapters over the pure `editor-model::sprite` session
//! (mirroring the Rig/Atlas Studio bridges): each mutation loads
//! the persisted [`SpriteStudioState`], applies ONE typed
//! [`SpriteOp`] through a [`SpriteSession`] built on a clone (so
//! symmetry expansion and selection-free application match the SDK
//! semantics exactly — never pixel logic in React), and commits
//! the resulting document through `Command::SetSpriteStudioState`
//! via `scene_session::apply_command`, so undo/redo ride the
//! document operation log. A model error leaves the document
//! untouched and returns `{ok:false,error}` JSON — never a panic
//! across the bridge.

use wasm_bindgen::prelude::*;

use editor_model::command::{Command, CommandEnvelope, CommandMetadata};
use editor_model::sprite::{
    BrushShape, BrushSpec, SpriteDocument, SpriteOp, SpriteSession, SpriteStudioState, Symmetry,
};

fn current_state() -> Option<SpriteStudioState> {
    crate::scene_session::snapshot_active_doc().and_then(|doc| doc.sprite_studio())
}

fn ok_response(state: &SpriteStudioState) -> String {
    serde_json::json!({
        "ok": true,
        "state": state,
    })
    .to_string()
}

fn err_response(error: impl std::fmt::Display) -> String {
    serde_json::json!({ "ok": false, "error": error.to_string() }).to_string()
}

/// Commit `next` through the typed command path (undoable).
fn commit(next: SpriteStudioState) -> String {
    let envelope = CommandEnvelope {
        command: Command::SetSpriteStudioState {
            state: Some(next.clone()),
        },
        metadata: CommandMetadata::now(editor_model::Principal::User),
    };
    match crate::scene_session::apply_command(&envelope) {
        Ok(_) => ok_response(&next),
        Err(e) => err_response(e),
    }
}

/// Load the document (or a fresh default when the scene has none),
/// apply `op` through a session configured with `symmetry`, and
/// commit the result.
fn apply_op_to_state(op: SpriteOp, symmetry: Symmetry) -> String {
    let doc = current_state()
        .map(|s| s.document)
        .unwrap_or_else(|| SpriteDocument::new(16, 16, 12));
    let mut session = SpriteSession::new(doc);
    session.symmetry = symmetry;
    match session.apply(op) {
        Ok(()) => commit(SpriteStudioState::new(session.doc)),
        Err(e) => err_response(e),
    }
}

fn brush(size: u32, shape_slug: &str) -> BrushSpec {
    BrushSpec {
        size: size.max(1),
        shape: if shape_slug == "circle" {
            BrushShape::Circle
        } else {
            BrushShape::Square
        },
    }
}

fn symmetry(mirror_h: bool, mirror_v: bool) -> Symmetry {
    Symmetry { mirror_h, mirror_v }
}

/// The active scene's persisted sprite studio state, if any.
#[wasm_bindgen]
pub fn get_sprite_studio() -> String {
    match current_state() {
        Some(state) => serde_json::json!({ "ok": true, "state": state }).to_string(),
        None => serde_json::json!({ "ok": true, "state": null }).to_string(),
    }
}

/// Create (or replace) the sprite document: canvas size + fps.
/// Committed as one undoable studio-state replacement.
#[wasm_bindgen]
pub fn sprite_studio_create(width: u32, height: u32, fps: u32) -> String {
    if width == 0 || height == 0 {
        return err_response("sprite canvas size must be positive");
    }
    let doc = SpriteDocument::new(width, height, fps);
    commit(SpriteStudioState::new(doc))
}

/// Paint one dab (brush size/shape + mirror symmetry resolved in
/// Rust via the session).
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn sprite_studio_paint(
    frame: usize,
    layer: usize,
    x: i32,
    y: i32,
    r: u8,
    g: u8,
    b: u8,
    a: u8,
    brush_size: u32,
    brush_shape: &str,
    mirror_h: bool,
    mirror_v: bool,
) -> String {
    apply_op_to_state(
        SpriteOp::Paint {
            frame,
            layer,
            x,
            y,
            color: [r, g, b, a],
            brush: brush(brush_size, brush_shape),
        },
        symmetry(mirror_h, mirror_v),
    )
}

/// Erase one dab (with symmetry, like paint).
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn sprite_studio_erase(
    frame: usize,
    layer: usize,
    x: i32,
    y: i32,
    brush_size: u32,
    brush_shape: &str,
    mirror_h: bool,
    mirror_v: bool,
) -> String {
    apply_op_to_state(
        SpriteOp::Erase {
            frame,
            layer,
            x,
            y,
            brush: brush(brush_size, brush_shape),
        },
        symmetry(mirror_h, mirror_v),
    )
}

/// Flood-fill from `(x, y)` with per-channel tolerance.
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn sprite_studio_fill(
    frame: usize,
    layer: usize,
    x: u32,
    y: u32,
    r: u8,
    g: u8,
    b: u8,
    a: u8,
    tolerance: u8,
) -> String {
    apply_op_to_state(
        SpriteOp::Fill {
            frame,
            layer,
            x,
            y,
            color: [r, g, b, a],
            tolerance,
        },
        Symmetry::default(),
    )
}

/// Append a blank frame with the given duration (ms).
#[wasm_bindgen]
pub fn sprite_studio_add_frame(duration_ms: u32) -> String {
    apply_op_to_state(
        SpriteOp::AddFrame {
            index: None,
            duration_ms,
        },
        Symmetry::default(),
    )
}

/// Add a transparent layer on top of a frame.
#[wasm_bindgen]
pub fn sprite_studio_add_layer(frame: usize, name: &str) -> String {
    apply_op_to_state(
        SpriteOp::AddLayer {
            frame,
            index: None,
            name: name.to_string(),
        },
        Symmetry::default(),
    )
}

/// Show or hide a layer (hidden layers skip composition).
#[wasm_bindgen]
pub fn sprite_studio_set_layer_visible(frame: usize, layer: usize, visible: bool) -> String {
    apply_op_to_state(
        SpriteOp::SetLayerVisible {
            frame,
            layer,
            visible,
        },
        Symmetry::default(),
    )
}

/// Set a layer's opacity multiplier (0..=255).
#[wasm_bindgen]
pub fn sprite_studio_set_layer_opacity(frame: usize, layer: usize, opacity: u8) -> String {
    apply_op_to_state(
        SpriteOp::SetLayerOpacity {
            frame,
            layer,
            opacity,
        },
        Symmetry::default(),
    )
}

/// Flip a whole frame (`vertical=false` → horizontal mirror).
#[wasm_bindgen]
pub fn sprite_studio_flip_frame(frame: usize, vertical: bool) -> String {
    let op = if vertical {
        SpriteOp::FlipFrameV { frame }
    } else {
        SpriteOp::FlipFrameH { frame }
    };
    apply_op_to_state(op, Symmetry::default())
}

/// Flattened RGBA pixels of one frame (the composition contract,
/// computed in Rust; React only displays the result).
/// Returns `{ok, width, height, pixels}` or `{ok:false,error}`.
#[wasm_bindgen]
pub fn sprite_studio_flatten(frame: usize) -> String {
    let Some(state) = current_state() else {
        return serde_json::json!({ "ok": false, "error": "no sprite document in scene" })
            .to_string();
    };
    match state.document.flatten_frame(frame) {
        Ok(pixels) => serde_json::json!({
            "ok": true,
            "width": state.document.width,
            "height": state.document.height,
            "pixels": pixels,
        })
        .to_string(),
        Err(e) => err_response(e),
    }
}

/// Clear the whole sprite studio state from the document.
#[wasm_bindgen]
pub fn sprite_studio_clear() -> String {
    let envelope = CommandEnvelope {
        command: Command::SetSpriteStudioState { state: None },
        metadata: CommandMetadata::now(editor_model::Principal::User),
    };
    match crate::scene_session::apply_command(&envelope) {
        Ok(_) => serde_json::json!({ "ok": true, "state": null }).to_string(),
        Err(e) => err_response(e),
    }
}
