//! TASK-820 (Studio E2-01) — buffered stroke semantics on the
//! pure sprite core: preview/cancel changes nothing, confirming
//! creates ONE history entry, undo/redo restore pixels exactly
//! while preserving layers, transparency and the active
//! selection, and the AC4 retouch sequence (paint outside the
//! drawing, hide, erase, undo) never touches the neighbouring
//! frame or the base layer. Also pins the `derived_only` marker
//! of a bare-sheet import (AC3) and its sidecar compatibility.

use editor_model::sprite::{
    BrushSpec, PixelSelection, RgbaPixel, SpriteDocument, SpriteLayer, SpriteOp, SpriteSession,
};

const RED: RgbaPixel = [255, 0, 0, 255];
const GREEN: RgbaPixel = [0, 255, 0, 255];
const BLUE: RgbaPixel = [0, 0, 255, 255];
const CLEAR: RgbaPixel = [0, 0, 0, 0];

fn paint(frame: usize, layer: usize, x: i32, y: i32, color: RgbaPixel) -> SpriteOp {
    SpriteOp::Paint {
        frame,
        layer,
        x,
        y,
        color,
        brush: BrushSpec::default(),
    }
}

fn px(doc: &SpriteDocument, frame: usize, layer: usize, x: u32, y: u32) -> RgbaPixel {
    doc.layer(frame, layer)
        .unwrap()
        .pixel(doc.width, x, y)
        .unwrap()
}

fn flat_px(doc: &SpriteDocument, frame: usize, x: u32, y: u32) -> RgbaPixel {
    doc.flatten_frame(frame).unwrap()[(y * doc.width + x) as usize]
}

/// Two frames, two layers: frame 0 has a base drawing, frame 1 a
/// distinct drawing that must never be touched by frame-0 edits.
fn two_frame_doc() -> SpriteDocument {
    let mut doc = SpriteDocument::new(8, 8, 12);
    doc.frames[0].duration_ms = 100;
    doc.frames[0].layers[0].pixels[9] = GREEN; // (1,1) base drawing
    doc.frames[0].layers.push(SpriteLayer::new("retouch", 8, 8));
    let mut frame1 = editor_model::sprite::SpriteFrame::new(250, 8, 8);
    frame1.layers[0].pixels[0] = BLUE; // (0,0)
    frame1.layers.push(SpriteLayer::new("retouch", 8, 8));
    frame1.layers[1].pixels[63] = RED; // (7,7)
    doc.frames.push(frame1);
    doc
}

/// AC2: confirming a stroke is one history entry — the whole
/// line (UI-T06: X 5..15) undoes and redoes as a unit.
#[test]
fn stroke_commit_is_one_entry_and_undo_redo_exact() {
    let mut session = SpriteSession::new(two_frame_doc());
    let before = session.doc.clone();
    let dabs: Vec<SpriteOp> = (1..=7).map(|x| paint(1, 1, x, 3, RED)).collect();
    session.apply_stroke(dabs).unwrap();
    assert_eq!(session.history().len(), 1, "one stroke = one entry");
    for x in 1..=7 {
        assert_eq!(px(&session.doc, 1, 1, x as u32, 3), RED);
    }
    session.undo().unwrap();
    assert_eq!(session.doc, before, "one undo reverts the whole stroke");
    session.redo().unwrap();
    for x in 1..=7 {
        assert_eq!(px(&session.doc, 1, 1, x as u32, 3), RED);
    }
    assert_eq!(flat_px(&session.doc, 0, 1, 1), GREEN, "frame 0 untouched");
}

/// AC2: previewing and cancelling creates no changes at all —
/// document, history, revision and selection all identical.
#[test]
fn stroke_preview_and_cancel_change_nothing() {
    let mut session = SpriteSession::new(two_frame_doc());
    session.set_selection_rect(2, 2, 3, 3);
    let before_doc = session.doc.clone();
    let before_selection = session.selection.clone();
    let dabs = vec![paint(0, 1, 4, 4, RED), paint(0, 1, 5, 4, RED)];
    let preview = session.preview_stroke(&dabs, 0).unwrap();
    // Selection restricts the preview: (5,4) is outside 2..5 x 2..5? x=5
    // is the first column past the rect (2..2+3), so only (4,4) lands.
    assert_eq!(preview[(4 * 8 + 4) as usize], RED);
    assert_eq!(preview[(4 * 8 + 5) as usize], CLEAR);
    // Cancel = discard the preview.
    assert_eq!(session.doc, before_doc);
    assert_eq!(session.selection, before_selection);
    assert_eq!(session.revision(), 0);
    assert!(!session.can_undo() && session.history().is_empty());
}

/// AC2: undo/redo preserve layers, transparency and selection.
#[test]
fn undo_redo_preserve_layers_transparency_and_selection() {
    let mut session = SpriteSession::new(two_frame_doc());
    session.doc.frames[1].layers[1].opacity = 128;
    session.set_selection_rect(1, 3, 3, 1);
    let selection_before = session.selection.clone();
    // Dab inside the selection paints; the dab outside is clipped.
    session
        .apply_stroke(vec![paint(1, 1, 2, 3, RED), paint(1, 1, 7, 7, BLUE)])
        .unwrap();
    assert_eq!(px(&session.doc, 1, 1, 2, 3), RED);
    assert_eq!(
        px(&session.doc, 1, 1, 7, 7),
        RED,
        "clipped dab kept old pixel"
    );
    let painted_flat = session.doc.flatten_frame(1).unwrap();
    session.undo().unwrap();
    assert_eq!(session.selection, selection_before);
    assert_eq!(session.doc.frames[1].layers.len(), 2);
    assert_eq!(session.doc.frames[1].layers[1].opacity, 128);
    assert_eq!(px(&session.doc, 1, 1, 2, 3), CLEAR);
    session.redo().unwrap();
    assert_eq!(session.selection, selection_before);
    assert_eq!(session.doc.flatten_frame(1).unwrap(), painted_flat);
}

/// AC4 (session leg): paint a pixel outside the drawing on the
/// retouch layer, hide the retouch, erase it, undo — every step
/// lands on exactly the expected pixels, the neighbouring frame
/// ("cell 25") and the base layer ("original source") intact.
#[test]
fn retouch_hide_erase_undo_restores_exact_pixels() {
    let mut session = SpriteSession::new(two_frame_doc());
    let original = session.doc.clone();
    let original_flat0 = original.flatten_frame(0).unwrap();
    let original_flat1 = original.flatten_frame(1).unwrap();

    session.apply_stroke(vec![paint(0, 1, 6, 6, RED)]).unwrap();
    assert_eq!(flat_px(&session.doc, 0, 6, 6), RED);
    assert_eq!(session.doc.flatten_frame(1).unwrap(), original_flat1);

    session
        .apply(SpriteOp::SetLayerVisible {
            frame: 0,
            layer: 1,
            visible: false,
        })
        .unwrap();
    assert_eq!(flat_px(&session.doc, 0, 6, 6), CLEAR, "hidden retouch");
    assert_eq!(flat_px(&session.doc, 0, 1, 1), GREEN, "base drawing intact");
    assert_eq!(px(&session.doc, 0, 1, 6, 6), RED, "hiding keeps the data");

    session
        .apply(SpriteOp::Erase {
            frame: 0,
            layer: 1,
            x: 6,
            y: 6,
            brush: BrushSpec::default(),
        })
        .unwrap();
    assert_eq!(px(&session.doc, 0, 1, 6, 6), CLEAR);

    session.undo().unwrap(); // undo the erase
    assert_eq!(px(&session.doc, 0, 1, 6, 6), RED);
    session.undo().unwrap(); // undo the hide
    assert_eq!(flat_px(&session.doc, 0, 6, 6), RED);
    session.undo().unwrap(); // undo the paint stroke
    assert_eq!(session.doc.flatten_frame(0).unwrap(), original_flat0);
    assert_eq!(session.doc.flatten_frame(1).unwrap(), original_flat1);
    assert_eq!(
        px(&session.doc, 0, 0, 1, 1),
        GREEN,
        "source layer untouched"
    );
    assert!((0..64).all(|i| px(&session.doc, 0, 1, (i % 8) as u32, (i / 8) as u32) == CLEAR));
}

/// REF-ASE-03: flood fill enclosed in a 3x3 interior changes
/// exactly the nine interior pixels, nothing connected outside.
#[test]
fn fill_enclosed_three_by_three_changes_nine_pixels() {
    let mut doc = SpriteDocument::new(7, 7, 12);
    // A 5x5 ring at 1..=5 encloses exactly a 3x3 interior (2..=4).
    for x in 1..=5u32 {
        for y in 1..=5u32 {
            if x == 1 || x == 5 || y == 1 || y == 5 {
                doc.frames[0].layers[0].pixels[(y * 7 + x) as usize] = BLUE;
            }
        }
    }
    doc.frames[0].layers[0].pixels[0] = GREEN; // exterior marker (0,0)
    let before = doc.clone();
    let mut session = SpriteSession::new(doc);
    session
        .apply(SpriteOp::Fill {
            frame: 0,
            layer: 0,
            x: 3,
            y: 3,
            color: RED,
            tolerance: 0,
        })
        .unwrap();
    let mut changed = 0;
    for y in 0..7u32 {
        for x in 0..7u32 {
            if px(&session.doc, 0, 0, x, y) != px(&before, 0, 0, x, y) {
                changed += 1;
                assert!(
                    (2..=4).contains(&x) && (2..=4).contains(&y),
                    "changed pixel ({x},{y}) must be inside the 3x3 interior"
                );
            }
        }
    }
    assert_eq!(changed, 9);
    assert_eq!(px(&session.doc, 0, 0, 0, 0), GREEN, "exterior untouched");
}

/// AC3 (domain leg): a bare-sheet import is marked derived-only;
/// authored documents are not, and old sidecars without the field
/// still parse byte-compatibly (revision unchanged).
#[test]
fn derived_only_flag_and_sidecar_compat() {
    let sheet_pixels = vec![RED; 8 * 2];
    let derived = SpriteDocument::import_sheet(8, 2, &sheet_pixels, 2, 1, 12).unwrap();
    assert!(derived.derived_only);
    assert_eq!(derived.frames.len(), 2);
    assert!(derived.frames.iter().all(|f| f.layers.len() == 1));
    let json = derived.to_sidecar_json().unwrap();
    assert!(json.contains("\"derived_only\": true"));
    let back = SpriteDocument::from_sidecar_json(&json).unwrap();
    assert_eq!(back, derived);

    let authored = SpriteDocument::new(4, 4, 12);
    assert!(!authored.derived_only);
    let authored_json = authored.to_sidecar_json().unwrap();
    assert!(
        !authored_json.contains("derived_only"),
        "authored sidecars stay byte-identical to the pre-TASK-820 format"
    );
    // A sidecar written before the field existed parses as authored.
    let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
    value.as_object_mut().unwrap().remove("derived_only");
    let legacy = SpriteDocument::from_sidecar_json(&value.to_string()).unwrap();
    assert!(!legacy.derived_only);
    assert_eq!(legacy.frames.len(), 2);
}

/// Selection snapshot type is the domain carrier for REF-ASE-12:
/// a rect selection built by the session restricts stroke dabs
/// through preview and commit alike.
#[test]
fn stroke_respects_rect_selection() {
    let mut session = SpriteSession::new(two_frame_doc());
    session.set_selection_rect(6, 6, 2, 3);
    let sel: &PixelSelection = session.selection.as_ref().unwrap();
    assert!(sel.contains(6, 6) && sel.contains(7, 7));
    assert!(!sel.contains(5, 6));
    session
        .apply_stroke(vec![paint(0, 1, 6, 6, RED), paint(0, 1, 0, 0, BLUE)])
        .unwrap();
    assert_eq!(px(&session.doc, 0, 1, 6, 6), RED);
    assert_eq!(px(&session.doc, 0, 1, 0, 0), CLEAR);
}
