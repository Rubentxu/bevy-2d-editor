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
    sprite_revision,
};

fn current_state() -> Option<SpriteStudioState> {
    crate::scene_session::snapshot_active_doc().and_then(|doc| doc.sprite_studio())
}

fn ok_response(state: &SpriteStudioState) -> String {
    serde_json::json!({
        "ok": true,
        "state": state,
        "revision": sprite_revision(&state.document),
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

/// Studio canvas side limit enforced at the GUI bridge (TASK-763).
///
/// The studio viewport draws one cell per canvas pixel and every layer
/// keeps one RGBA buffer, so an unbounded `u32` request (including the
/// negative/NaN values JS coerces into huge numbers) would freeze the
/// DOM renderer or exhaust wasm memory. The limit rejects those loud
/// before any allocation; `SpriteDocument` keeps its general contract
/// for documents authored through the native sidecar/CLI path.
pub const STUDIO_CANVAS_MAX_SIDE: u32 = 256;
/// Maximum total pixels (`width * height`) a studio-created canvas may
/// hold (16 384 pixels: 128×128 square, 256×64 strip, ...).
pub const STUDIO_CANVAS_MAX_PIXELS: u32 = 16_384;

fn validate_studio_canvas(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 {
        return Err("sprite canvas size must be positive".to_string());
    }
    if width > STUDIO_CANVAS_MAX_SIDE
        || height > STUDIO_CANVAS_MAX_SIDE
        || width.saturating_mul(height) > STUDIO_CANVAS_MAX_PIXELS
    {
        return Err(format!(
            "sprite canvas {width}x{height} exceeds the studio limit (max {STUDIO_CANVAS_MAX_SIDE} px per side, {STUDIO_CANVAS_MAX_PIXELS} pixels total)"
        ));
    }
    Ok(())
}

/// The active scene's persisted sprite studio state, if any.
#[wasm_bindgen]
pub fn get_sprite_studio() -> String {
    match current_state() {
        Some(state) => serde_json::json!({
            "ok": true,
            "state": state,
            "revision": sprite_revision(&state.document),
        })
        .to_string(),
        None => serde_json::json!({ "ok": true, "state": null, "revision": null }).to_string(),
    }
}

/// Create (or replace) the sprite document: canvas size + fps.
/// Committed as one undoable studio-state replacement. Canvas limits
/// are enforced here (see [`STUDIO_CANVAS_MAX_SIDE`]); an out-of-range
/// request is a loud error and leaves the document untouched.
#[wasm_bindgen]
pub fn sprite_studio_create(width: u32, height: u32, fps: u32) -> String {
    if let Err(error) = validate_studio_canvas(width, height) {
        return err_response(error);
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

/// Parse a stroke cell list (`"x,y;x,y;…"`, TASK-820) into dab
/// centers. Empty entries are skipped; malformed coordinates and
/// absurd counts are loud errors (the canvas is capped at
/// [`STUDIO_CANVAS_MAX_PIXELS`], so a stroke can never need more
/// dabs than that times a generous factor).
fn parse_stroke_cells(cells: &str) -> Result<Vec<(i32, i32)>, String> {
    let mut out = Vec::new();
    for entry in cells.split(';').map(str::trim).filter(|e| !e.is_empty()) {
        let (x, y) = entry
            .split_once(',')
            .ok_or_else(|| format!("invalid stroke cell {entry:?} (expected x,y)"))?;
        let x: i32 = x
            .trim()
            .parse()
            .map_err(|_| format!("invalid stroke cell {entry:?} (x must be an integer)"))?;
        let y: i32 = y
            .trim()
            .parse()
            .map_err(|_| format!("invalid stroke cell {entry:?} (y must be an integer)"))?;
        out.push((x, y));
        if out.len() > (STUDIO_CANVAS_MAX_PIXELS as usize) * 4 {
            return Err("stroke exceeds the studio dab limit".to_string());
        }
    }
    Ok(out)
}

fn stroke_dabs(
    frame: usize,
    layer: usize,
    erase: bool,
    color: [u8; 4],
    brush_spec: BrushSpec,
    cells: &[(i32, i32)],
) -> Vec<SpriteOp> {
    cells
        .iter()
        .map(|&(x, y)| {
            if erase {
                SpriteOp::Erase {
                    frame,
                    layer,
                    x,
                    y,
                    brush: brush_spec,
                }
            } else {
                SpriteOp::Paint {
                    frame,
                    layer,
                    x,
                    y,
                    color,
                    brush: brush_spec,
                }
            }
        })
        .collect()
}

/// Preview a buffered stroke WITHOUT confirming it (TASK-820):
/// applies the dabs to a clone in Rust (selection-free, symmetry
/// expanded by the session) and returns the flattened frame.
/// The persisted document is untouched — discarding the result
/// is cancelling the stroke. `cells`: `"x,y;x,y;…"`.
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn sprite_studio_stroke_preview(
    frame: usize,
    layer: usize,
    erase: bool,
    r: u8,
    g: u8,
    b: u8,
    a: u8,
    brush_size: u32,
    brush_shape: &str,
    mirror_h: bool,
    mirror_v: bool,
    cells: &str,
) -> String {
    let cells = match parse_stroke_cells(cells) {
        Ok(cells) => cells,
        Err(e) => return err_response(e),
    };
    let doc = current_state()
        .map(|s| s.document)
        .unwrap_or_else(|| SpriteDocument::new(16, 16, 12));
    let mut session = SpriteSession::new(doc);
    session.symmetry = symmetry(mirror_h, mirror_v);
    let dabs = stroke_dabs(
        frame,
        layer,
        erase,
        [r, g, b, a],
        brush(brush_size, brush_shape),
        &cells,
    );
    match session.preview_stroke(&dabs, frame) {
        Ok(pixels) => serde_json::json!({
            "ok": true,
            "width": session.doc.width,
            "height": session.doc.height,
            "pixels": pixels,
        })
        .to_string(),
        Err(e) => err_response(e),
    }
}

/// Confirm a buffered stroke as ONE undoable command (TASK-820):
/// every dab lands inside a single atomic stroke batch, so
/// confirming creates exactly one operation and cancelling (the
/// caller simply never calls this) creates none. `cells`:
/// `"x,y;x,y;…"`.
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn sprite_studio_stroke_commit(
    frame: usize,
    layer: usize,
    erase: bool,
    r: u8,
    g: u8,
    b: u8,
    a: u8,
    brush_size: u32,
    brush_shape: &str,
    mirror_h: bool,
    mirror_v: bool,
    cells: &str,
) -> String {
    let cells = match parse_stroke_cells(cells) {
        Ok(cells) => cells,
        Err(e) => return err_response(e),
    };
    let doc = current_state()
        .map(|s| s.document)
        .unwrap_or_else(|| SpriteDocument::new(16, 16, 12));
    let mut session = SpriteSession::new(doc);
    session.symmetry = symmetry(mirror_h, mirror_v);
    let dabs = stroke_dabs(
        frame,
        layer,
        erase,
        [r, g, b, a],
        brush(brush_size, brush_shape),
        &cells,
    );
    match session.apply_stroke(dabs) {
        Ok(()) => commit(SpriteStudioState::new(session.doc)),
        Err(e) => err_response(e),
    }
}

/// Duplicate a layer directly above the original (TASK-820,
/// REF-ASE-06): the copy is an independent buffer.
#[wasm_bindgen]
pub fn sprite_studio_duplicate_layer(frame: usize, layer: usize) -> String {
    apply_op_to_state(
        SpriteOp::DuplicateLayer { frame, layer },
        Symmetry::default(),
    )
}

/// Move a layer within its frame (`from` → `to`, TASK-820).
#[wasm_bindgen]
pub fn sprite_studio_move_layer(frame: usize, from: usize, to: usize) -> String {
    apply_op_to_state(SpriteOp::MoveLayer { frame, from, to }, Symmetry::default())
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

/// Set one frame's duration in ms (≥ 1; undoable through the log).
#[wasm_bindgen]
pub fn sprite_studio_set_frame_duration(frame: usize, duration_ms: u32) -> String {
    apply_op_to_state(
        SpriteOp::SetFrameDuration { frame, duration_ms },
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
        Ok(_) => serde_json::json!({ "ok": true, "state": null, "revision": null }).to_string(),
        Err(e) => err_response(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studio_canvas_limits_reject_zero_and_oversized_requests() {
        assert!(validate_studio_canvas(8, 8).is_ok());
        assert!(validate_studio_canvas(STUDIO_CANVAS_MAX_SIDE, 1).is_ok());
        assert!(validate_studio_canvas(0, 8).is_err());
        assert!(validate_studio_canvas(8, 0).is_err());
        // Negative JS values coerce to huge u32s; they must be rejected
        // before any buffer allocation.
        assert!(validate_studio_canvas(u32::MAX, u32::MAX).is_err());
        assert!(validate_studio_canvas(STUDIO_CANVAS_MAX_SIDE + 1, 1).is_err());
        // Side fits, area does not (128×129 > 16 384) — caught by area.
        assert!(validate_studio_canvas(128, 129).is_err());
        let err = validate_studio_canvas(200, 200).unwrap_err();
        assert!(
            err.contains("exceeds the studio limit"),
            "error names the limit: {err}"
        );
    }

    #[test]
    fn stroke_cells_parse_and_reject_malformed_input() {
        assert_eq!(
            parse_stroke_cells("1,2; 3,4 ;").unwrap(),
            vec![(1, 2), (3, 4)]
        );
        assert!(parse_stroke_cells("").unwrap().is_empty());
        assert_eq!(parse_stroke_cells("-2,5").unwrap(), vec![(-2, 5)]);
        assert!(parse_stroke_cells("1").is_err());
        assert!(parse_stroke_cells("a,b").is_err());
        assert!(parse_stroke_cells("1,b").is_err());
        let huge = "0,0;".repeat((STUDIO_CANVAS_MAX_PIXELS as usize) * 4 + 1);
        assert!(parse_stroke_cells(&huge).is_err());
    }
}
