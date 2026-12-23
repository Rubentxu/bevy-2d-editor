//! TASK-222 (C16) — Sprite Studio pure-model focal tests.
//!
//! Pixel-exact contracts: paint/erase/fill known values, selection
//! restriction + algebra, mirror symmetry, lossless flip/rotate
//! roundtrips, layer composition (opacity/order/hidden/mask), onion
//! ghosts, batch over frame ranges/tags, exact undo/redo over an op
//! sequence, sidecar+sheet roundtrip with metadata, sheet import via
//! the C15 splitter geometry, AnimationClip playback parity (C08),
//! and typed errors.

use editor_model::animation_clip::AnimationClip;
use editor_model::composition::QuarterTurn;
use editor_model::sprite::{
    BatchTransform, BrushShape, BrushSpec, PixelSelection, RgbaPixel, SelectionCombine,
    SpriteDocument, SpriteError, SpriteLayer, SpriteOp, SpriteSession, SpriteSlice, SpriteTag,
    Symmetry, apply_op, batch_transform_op, onion_composite, trim_rgba,
};
use editor_model::texture_set::NineSlice;

const RED: RgbaPixel = [255, 0, 0, 255];
const GREEN: RgbaPixel = [0, 255, 0, 255];
const BLUE: RgbaPixel = [0, 0, 255, 255];
const WHITE: RgbaPixel = [255, 255, 255, 255];
const BLACK: RgbaPixel = [0, 0, 0, 255];
const CLEAR: RgbaPixel = [0, 0, 0, 0];

fn px(doc: &SpriteDocument, frame: usize, layer: usize, x: u32, y: u32) -> RgbaPixel {
    doc.layer(frame, layer)
        .unwrap()
        .pixel(doc.width, x, y)
        .unwrap()
}

fn set_px(doc: &mut SpriteDocument, frame: usize, layer: usize, x: u32, y: u32, c: RgbaPixel) {
    let w = doc.width;
    doc.frames[frame].layers[layer].pixels[(y * w + x) as usize] = c;
}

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

fn session(w: u32, h: u32) -> SpriteSession {
    SpriteSession::new(SpriteDocument::new(w, h, 12))
}

// ── Paint / erase / brush ───────────────────────────────────────────────

#[test]
fn paint_and_erase_known_pixels() {
    let mut s = session(4, 3);
    s.apply(paint(0, 0, 1, 2, RED)).unwrap();
    assert_eq!(px(&s.doc, 0, 0, 1, 2), RED);
    assert_eq!(px(&s.doc, 0, 0, 0, 2), CLEAR);
    s.apply(SpriteOp::Erase {
        frame: 0,
        layer: 0,
        x: 1,
        y: 2,
        brush: BrushSpec::default(),
    })
    .unwrap();
    assert_eq!(px(&s.doc, 0, 0, 1, 2), CLEAR);
}

#[test]
fn brush_square_size_two_and_circle_footprint() {
    let mut s = session(6, 6);
    s.apply(SpriteOp::Paint {
        frame: 0,
        layer: 0,
        x: 2,
        y: 2,
        color: RED,
        brush: BrushSpec {
            size: 2,
            shape: BrushShape::Square,
        },
    })
    .unwrap();
    // size-2 offsets span -1..=0 → paints (1..=2, 1..=2).
    for y in 1..=2 {
        for x in 1..=2 {
            assert_eq!(px(&s.doc, 0, 0, x, y), RED, "({x},{y})");
        }
    }
    assert_eq!(px(&s.doc, 0, 0, 3, 2), CLEAR);
    assert_eq!(px(&s.doc, 0, 0, 2, 3), CLEAR);

    let mut s2 = session(7, 7);
    s2.apply(SpriteOp::Paint {
        frame: 0,
        layer: 0,
        x: 3,
        y: 3,
        color: BLUE,
        brush: BrushSpec {
            size: 3,
            shape: BrushShape::Circle,
        },
    })
    .unwrap();
    // radius 1.5: corners (dist²=2 > 2.25? no: 1+1=2 ≤ 2.25 → inside);
    // offsets ±1 all inside → full 3x3. Size 5 circle drops far corners.
    assert_eq!(px(&s2.doc, 0, 0, 3, 3), BLUE);
    assert_eq!(px(&s2.doc, 0, 0, 2, 2), BLUE);
    let fp = BrushSpec {
        size: 5,
        shape: BrushShape::Circle,
    }
    .footprint();
    assert!(
        !fp.contains(&(-2, -2)),
        "corner offset must be excluded: {fp:?}"
    );
    assert!(fp.contains(&(0, 0)) && fp.contains(&(2, 0)) && fp.contains(&(0, 2)));
}

#[test]
fn paint_clips_at_canvas_edge() {
    let mut s = session(3, 3);
    s.apply(paint(0, 0, -1, 0, RED)).unwrap(); // fully outside: no-op dab
    assert_eq!(px(&s.doc, 0, 0, 0, 0), CLEAR);
    s.apply(SpriteOp::Paint {
        frame: 0,
        layer: 0,
        x: 0,
        y: 0,
        color: RED,
        brush: BrushSpec {
            size: 3,
            shape: BrushShape::Square,
        },
    })
    .unwrap();
    // offsets -1..=1 around (0,0): only (0..=1, 0..=1) land.
    assert_eq!(px(&s.doc, 0, 0, 0, 0), RED);
    assert_eq!(px(&s.doc, 0, 0, 1, 1), RED);
    assert_eq!(px(&s.doc, 0, 0, 2, 2), CLEAR);
}

// ── Fill ────────────────────────────────────────────────────────────────

#[test]
fn fill_known_region_and_tolerance() {
    let mut doc = SpriteDocument::new(4, 2, 12);
    // Row: RED, near-red [250,4,4,255], GREEN, RED (blocked by GREEN).
    set_px(&mut doc, 0, 0, 0, 0, RED);
    set_px(&mut doc, 0, 0, 1, 0, [250, 4, 4, 255]);
    set_px(&mut doc, 0, 0, 2, 0, GREEN);
    set_px(&mut doc, 0, 0, 3, 0, RED);
    set_px(&mut doc, 0, 0, 3, 1, RED);
    let mut s = SpriteSession::new(doc);
    s.apply(SpriteOp::Fill {
        frame: 0,
        layer: 0,
        x: 0,
        y: 0,
        color: BLUE,
        tolerance: 10,
    })
    .unwrap();
    assert_eq!(px(&s.doc, 0, 0, 0, 0), BLUE);
    assert_eq!(px(&s.doc, 0, 0, 1, 0), BLUE, "within tolerance of seed RED");
    assert_eq!(px(&s.doc, 0, 0, 2, 0), GREEN, "barrier holds");
    assert_eq!(px(&s.doc, 0, 0, 3, 0), RED, "unreachable region untouched");
    assert_eq!(px(&s.doc, 0, 0, 3, 1), RED);
}

#[test]
fn fill_zero_tolerance_is_exact_color_match() {
    let mut s = session(3, 1);
    set_px(&mut s.doc, 0, 0, 0, 0, RED);
    set_px(&mut s.doc, 0, 0, 1, 0, [254, 0, 0, 255]);
    set_px(&mut s.doc, 0, 0, 2, 0, RED);
    s.apply(SpriteOp::Fill {
        frame: 0,
        layer: 0,
        x: 0,
        y: 0,
        color: BLUE,
        tolerance: 0,
    })
    .unwrap();
    assert_eq!(px(&s.doc, 0, 0, 0, 0), BLUE);
    assert_eq!(
        px(&s.doc, 0, 0, 1, 0),
        [254, 0, 0, 255],
        "off-by-one blocks spread"
    );
    assert_eq!(px(&s.doc, 0, 0, 2, 0), RED);
}

// ── Selection ───────────────────────────────────────────────────────────

#[test]
fn selection_restricts_paint_and_fill() {
    let mut s = session(4, 4);
    s.set_selection_rect(1, 1, 2, 2);
    s.apply(paint(0, 0, 0, 0, RED)).unwrap(); // outside selection
    assert_eq!(px(&s.doc, 0, 0, 0, 0), CLEAR);
    s.apply(paint(0, 0, 1, 1, RED)).unwrap();
    assert_eq!(px(&s.doc, 0, 0, 1, 1), RED);
    // Brush partially overlapping the selection paints only inside.
    s.apply(SpriteOp::Paint {
        frame: 0,
        layer: 0,
        x: 2,
        y: 2,
        color: GREEN,
        brush: BrushSpec {
            size: 3,
            shape: BrushShape::Square,
        },
    })
    .unwrap();
    assert_eq!(px(&s.doc, 0, 0, 2, 2), GREEN);
    assert_eq!(
        px(&s.doc, 0, 0, 3, 3),
        CLEAR,
        "outside selection stays clear"
    );
    // Fill seeded inside floods within the selection only.
    s.apply(SpriteOp::Fill {
        frame: 0,
        layer: 0,
        x: 2,
        y: 1,
        color: BLUE,
        tolerance: 0,
    })
    .unwrap();
    assert_eq!(px(&s.doc, 0, 0, 2, 1), BLUE);
    assert_eq!(px(&s.doc, 0, 0, 0, 1), CLEAR);
    // Fill seeded outside the selection is a typed error.
    let err = s
        .apply(SpriteOp::Fill {
            frame: 0,
            layer: 0,
            x: 0,
            y: 0,
            color: WHITE,
            tolerance: 0,
        })
        .unwrap_err();
    assert_eq!(err, SpriteError::OutsideSelection { x: 0, y: 0 });
}

#[test]
fn selection_algebra_union_subtract_intersect() {
    let mut sel = PixelSelection::from_rect(4, 1, 0, 0, 2, 1);
    assert!(sel.contains(0, 0) && sel.contains(1, 0) && !sel.contains(2, 0));
    sel.combine_rect(2, 0, 2, 1, SelectionCombine::Union)
        .unwrap();
    assert!(sel.is_full());
    sel.combine_rect(1, 0, 1, 1, SelectionCombine::Subtract)
        .unwrap();
    assert!(sel.contains(0, 0) && !sel.contains(1, 0) && sel.contains(3, 0));
    sel.combine_rect(2, 0, 2, 1, SelectionCombine::Intersect)
        .unwrap();
    assert!(!sel.contains(0, 0) && sel.contains(2, 0) && sel.contains(3, 0));
    sel.combine_rect(0, 0, 1, 1, SelectionCombine::Replace)
        .unwrap();
    assert!(sel.contains(0, 0) && !sel.contains(2, 0));
    // Mismatched canvas is a typed error.
    let other = PixelSelection::empty(2, 1);
    assert!(matches!(
        sel.combine_mask(&other, SelectionCombine::Union),
        Err(SpriteError::InvalidSelection(_))
    ));
}

// ── Symmetry ────────────────────────────────────────────────────────────

#[test]
fn symmetry_mirrors_paint_h_v_and_both() {
    let mut s = session(6, 4);
    s.symmetry = Symmetry {
        mirror_h: true,
        mirror_v: false,
    };
    s.apply(paint(0, 0, 1, 1, RED)).unwrap();
    assert_eq!(px(&s.doc, 0, 0, 1, 1), RED);
    assert_eq!(px(&s.doc, 0, 0, 4, 1), RED, "mirror of x=1 in w=6 is x=4");
    assert_eq!(px(&s.doc, 0, 0, 1, 2), CLEAR, "no vertical mirror");

    s.symmetry = Symmetry {
        mirror_h: true,
        mirror_v: true,
    };
    s.apply(paint(0, 0, 0, 0, GREEN)).unwrap();
    for (x, y) in [(0, 0), (5, 0), (0, 3), (5, 3)] {
        assert_eq!(px(&s.doc, 0, 0, x, y), GREEN, "corner ({x},{y})");
    }
    // One history entry for the mirrored dab batch.
    let entry = s.history().last().unwrap();
    assert!(matches!(entry.forward, SpriteOp::Batch { ref ops, .. } if ops.len() == 4));
    // Undo removes all four at once.
    s.undo().unwrap();
    for (x, y) in [(0, 0), (5, 0), (0, 3), (5, 3)] {
        assert_eq!(px(&s.doc, 0, 0, x, y), CLEAR, "corner ({x},{y}) undone");
    }
}

// ── Transforms (lossless roundtrips) ────────────────────────────────────

#[test]
fn flip_layer_and_frame_roundtrip_lossless() {
    let mut s = session(3, 2);
    set_px(&mut s.doc, 0, 0, 0, 0, RED);
    set_px(&mut s.doc, 0, 0, 2, 1, BLUE);
    let before = s.doc.frames[0].layers[0].pixels.clone();
    s.apply(SpriteOp::FlipLayerH { frame: 0, layer: 0 })
        .unwrap();
    assert_eq!(px(&s.doc, 0, 0, 2, 0), RED);
    assert_eq!(px(&s.doc, 0, 0, 0, 1), BLUE);
    s.apply(SpriteOp::FlipLayerH { frame: 0, layer: 0 })
        .unwrap();
    assert_eq!(
        s.doc.frames[0].layers[0].pixels, before,
        "double flip = identity"
    );
    s.apply(SpriteOp::FlipFrameV { frame: 0 }).unwrap();
    assert_eq!(px(&s.doc, 0, 0, 0, 1), RED);
    s.apply(SpriteOp::FlipFrameV { frame: 0 }).unwrap();
    assert_eq!(s.doc.frames[0].layers[0].pixels, before);
}

#[test]
fn rotate_frame_quarter_turns_roundtrip_on_square() {
    let mut s = session(3, 3);
    set_px(&mut s.doc, 0, 0, 0, 0, RED);
    set_px(&mut s.doc, 0, 0, 1, 0, GREEN);
    let before = s.doc.clone();
    for _ in 0..4 {
        s.apply(SpriteOp::RotateFrame {
            frame: 0,
            turn: QuarterTurn::Cw90,
        })
        .unwrap();
    }
    assert_eq!(s.doc, before, "4× Cw90 = identity");
    // One Cw90: src(0,0)→(2,0), src(1,0)→(2,1).
    s.apply(SpriteOp::RotateFrame {
        frame: 0,
        turn: QuarterTurn::Cw90,
    })
    .unwrap();
    assert_eq!(px(&s.doc, 0, 0, 2, 0), RED);
    assert_eq!(px(&s.doc, 0, 0, 2, 1), GREEN);
    // Undo restores exactly.
    s.undo().unwrap();
    assert_eq!(s.doc, before);
}

#[test]
fn rotate_canvas_swaps_dims_and_transforms_slices() {
    let mut s = session(3, 2);
    set_px(&mut s.doc, 0, 0, 0, 0, RED);
    s.doc.slices.push(SpriteSlice {
        name: "panel".to_string(),
        x: 0,
        y: 0,
        w: 1,
        h: 1,
        nine_slice: Some(NineSlice {
            left: 0,
            right: 0,
            top: 0,
            bottom: 0,
        }),
    });
    let before = s.doc.clone();
    s.apply(SpriteOp::RotateCanvas {
        turn: QuarterTurn::Cw90,
    })
    .unwrap();
    assert_eq!((s.doc.width, s.doc.height), (2, 3));
    assert_eq!(
        px(&s.doc, 0, 0, 1, 0),
        RED,
        "src(0,0) → dst(h-1,0)=(1,0) in 2x3"
    );
    // Slice (0,0,1,1) Cw90 in 3x2 → x'=old_h-y-h=1, y'=0.
    assert_eq!(s.doc.slices[0].x, 1);
    assert_eq!(s.doc.slices[0].y, 0);
    s.apply(SpriteOp::RotateCanvas {
        turn: QuarterTurn::Ccw90,
    })
    .unwrap();
    assert_eq!(s.doc, before, "Cw90 then Ccw90 = identity (incl. slices)");
}

#[test]
fn flip_canvas_transforms_slice_rect_and_nine_slice() {
    let mut s = session(6, 4);
    s.doc.slices.push(SpriteSlice {
        name: "btn".to_string(),
        x: 1,
        y: 1,
        w: 2,
        h: 2,
        nine_slice: Some(NineSlice {
            left: 1,
            right: 0,
            top: 0,
            bottom: 1,
        }),
    });
    s.apply(SpriteOp::FlipCanvasH).unwrap();
    let sl = &s.doc.slices[0];
    assert_eq!(sl.x, 3, "6-1-2=3");
    assert_eq!(sl.nine_slice.unwrap().left, 0, "left/right swap");
    assert_eq!(sl.nine_slice.unwrap().right, 1);
    s.apply(SpriteOp::FlipCanvasV).unwrap();
    let sl = &s.doc.slices[0];
    assert_eq!(sl.y, 1, "4-1-2=1");
    assert_eq!(sl.nine_slice.unwrap().top, 1, "top/bottom swap");
    assert_eq!(sl.nine_slice.unwrap().bottom, 0);
}

#[test]
fn rotate_layer_90_non_square_is_typed_error() {
    let mut s = session(3, 2);
    let err = s
        .apply(SpriteOp::RotateLayer {
            frame: 0,
            layer: 0,
            turn: QuarterTurn::Cw90,
        })
        .unwrap_err();
    assert!(
        matches!(err, SpriteError::InvalidDocument(_)),
        "got {err:?}"
    );
    // 180° is fine at any aspect.
    set_px(&mut s.doc, 0, 0, 0, 0, RED);
    s.apply(SpriteOp::RotateLayer {
        frame: 0,
        layer: 0,
        turn: QuarterTurn::Cw180,
    })
    .unwrap();
    assert_eq!(px(&s.doc, 0, 0, 2, 1), RED);
}

// ── Layers: composition, order, hidden, mask ────────────────────────────

#[test]
fn composition_opacity_order_hidden_and_mask() {
    let mut doc = SpriteDocument::new(2, 1, 12);
    // Bottom: opaque black. Top: opaque white at opacity 128.
    set_px(&mut doc, 0, 0, 0, 0, BLACK);
    set_px(&mut doc, 0, 0, 1, 0, BLACK);
    doc.frames[0].layers.push(SpriteLayer::new("top", 2, 1));
    set_px(&mut doc, 0, 1, 0, 0, WHITE);
    set_px(&mut doc, 0, 1, 1, 0, WHITE);
    doc.frames[0].layers[1].opacity = 128;
    let flat = doc.flatten_frame(0).unwrap();
    // white 255 @128/255 over opaque black → rgb 128, alpha 255.
    assert_eq!(flat[0], [128, 128, 128, 255]);
    assert_eq!(flat[1], [128, 128, 128, 255]);

    // Hidden top layer contributes nothing.
    doc.frames[0].layers[1].visible = false;
    let flat = doc.flatten_frame(0).unwrap();
    assert_eq!(flat[0], BLACK);

    // Reordering (hidden=false, move top to bottom) flips the winner:
    // opaque black now paints over the 50% white → pure black.
    let mut s = SpriteSession::new(doc);
    s.apply(SpriteOp::SetLayerVisible {
        frame: 0,
        layer: 1,
        visible: true,
    })
    .unwrap();
    s.apply(SpriteOp::MoveLayer {
        frame: 0,
        from: 1,
        to: 0,
    })
    .unwrap();
    let flat = s.doc.flatten_frame(0).unwrap();
    assert_eq!(flat[0], BLACK, "order matters: black is on top now");

    // Mask 0 hides a pixel of the top layer.
    let mut s2 = session(2, 1);
    set_px(&mut s2.doc, 0, 0, 0, 0, RED);
    set_px(&mut s2.doc, 0, 0, 1, 0, RED);
    s2.apply(SpriteOp::SetLayerMask {
        frame: 0,
        layer: 0,
        mask: Some(vec![0, 255]),
    })
    .unwrap();
    let flat = s2.doc.flatten_frame(0).unwrap();
    assert_eq!(flat[0], CLEAR);
    assert_eq!(flat[1], RED);
}

#[test]
fn layer_crud_duplicate_add_remove_rename() {
    let mut s = session(2, 2);
    set_px(&mut s.doc, 0, 0, 0, 0, RED);
    s.apply(SpriteOp::DuplicateLayer { frame: 0, layer: 0 })
        .unwrap();
    assert_eq!(s.doc.frames[0].layers.len(), 2);
    assert_eq!(s.doc.frames[0].layers[1].name, "Layer 1 copy");
    assert_eq!(px(&s.doc, 0, 1, 0, 0), RED, "duplicate carries pixels");
    s.apply(SpriteOp::RenameLayer {
        frame: 0,
        layer: 1,
        name: "fx".to_string(),
    })
    .unwrap();
    assert_eq!(s.doc.frames[0].layers[1].name, "fx");
    s.apply(SpriteOp::AddLayer {
        frame: 0,
        index: Some(0),
        name: "bg".to_string(),
    })
    .unwrap();
    assert_eq!(s.doc.frames[0].layers[0].name, "bg");
    s.apply(SpriteOp::RemoveLayer { frame: 0, layer: 0 })
        .unwrap();
    assert_eq!(s.doc.frames[0].layers.len(), 2);
    assert_eq!(s.doc.frames[0].layers[0].name, "Layer 1");
}

// ── Onion skin ──────────────────────────────────────────────────────────

#[test]
fn onion_ghosts_prev_and_next_with_declared_falloff() {
    let mut doc = SpriteDocument::new(3, 1, 12);
    doc.frames
        .push(editor_model::sprite::SpriteFrame::new(83, 3, 1));
    doc.frames
        .push(editor_model::sprite::SpriteFrame::new(83, 3, 1));
    // Frame0: white at x=1. Frame1 (current): red at x=0. Frame2: green at x=2.
    set_px(&mut doc, 0, 0, 1, 0, WHITE);
    set_px(&mut doc, 1, 0, 0, 0, RED);
    set_px(&mut doc, 2, 0, 2, 0, GREEN);

    let out = onion_composite(&doc, 1, 1, 0.5).unwrap();
    // Current frame opaque on top.
    assert_eq!(out[0], RED);
    // Prev ghost at strength^1 = 0.5: white 255 @0.5 over transparent.
    assert_eq!(out[1], [255, 255, 255, 128]);
    // Next ghost likewise.
    assert_eq!(out[2], [0, 255, 0, 128]);

    // Depth 2 from frame 2: frame1 (distance 1, red at x=0) ghosts at
    // 0.5; frame0 (distance 2, white at x=1) ghosts at 0.5² = 0.25 →
    // alpha round(255*0.25) = 64.
    let out2 = onion_composite(&doc, 2, 2, 0.5).unwrap();
    assert_eq!(out2[2], GREEN);
    assert_eq!(out2[0], [255, 0, 0, 128]);
    assert_eq!(out2[1], [255, 255, 255, 64]);
}

#[test]
fn onion_invalid_strength_and_depth_zero() {
    let doc = SpriteDocument::new(2, 1, 12);
    assert!(matches!(
        onion_composite(&doc, 0, 1, 0.0),
        Err(SpriteError::InvalidOnion(_))
    ));
    assert!(matches!(
        onion_composite(&doc, 0, 1, 1.5),
        Err(SpriteError::InvalidOnion(_))
    ));
    assert!(matches!(
        onion_composite(&doc, 9, 1, 0.5),
        Err(SpriteError::FrameOutOfRange { .. })
    ));
    // depth 0 = plain flatten.
    let mut doc2 = SpriteDocument::new(1, 1, 12);
    set_px(&mut doc2, 0, 0, 0, 0, RED);
    assert_eq!(onion_composite(&doc2, 0, 0, 0.5).unwrap()[0], RED);
}

// ── Batch over ranges / tags ────────────────────────────────────────────

#[test]
fn batch_flip_applies_to_frame_range_only() {
    let mut s = session(3, 1);
    s.apply(SpriteOp::AddFrame {
        index: None,
        duration_ms: 83,
    })
    .unwrap();
    s.apply(SpriteOp::AddFrame {
        index: None,
        duration_ms: 83,
    })
    .unwrap();
    for f in 0..3 {
        set_px(&mut s.doc, f, 0, 0, 0, RED);
    }
    s.apply(batch_transform_op(&[0, 2], BatchTransform::FlipH))
        .unwrap();
    assert_eq!(px(&s.doc, 0, 0, 2, 0), RED);
    assert_eq!(px(&s.doc, 0, 0, 0, 0), CLEAR);
    assert_eq!(px(&s.doc, 1, 0, 0, 0), RED, "frame 1 untouched");
    assert_eq!(px(&s.doc, 2, 0, 2, 0), RED);
    // One undo reverts the whole batch atomically.
    s.undo().unwrap();
    assert_eq!(px(&s.doc, 0, 0, 0, 0), RED);
    assert_eq!(px(&s.doc, 2, 0, 0, 0), RED);
}

#[test]
fn batch_over_tag_frames_and_tag_playback() {
    let mut doc = SpriteDocument::new(2, 1, 10); // 100 ms frames
    for _ in 0..3 {
        doc.frames
            .push(editor_model::sprite::SpriteFrame::new(100, 2, 1));
    }
    doc.tags.push(SpriteTag {
        name: "walk".to_string(),
        from: 1,
        to: 2,
    });
    set_px(&mut doc, 2, 0, 0, 0, RED);
    let mut s = SpriteSession::new(doc);
    let frames = s.doc.tag_frames("walk").unwrap();
    assert_eq!(frames, vec![1, 2]);
    s.apply(batch_transform_op(&frames, BatchTransform::FlipH))
        .unwrap();
    assert_eq!(px(&s.doc, 2, 0, 1, 0), RED);
    // Tag playback confined to [1,2], looping inside the tag.
    assert_eq!(
        s.doc.frame_index_at(0, Some("walk"), true).unwrap(),
        Some(1)
    );
    assert_eq!(
        s.doc.frame_index_at(150, Some("walk"), true).unwrap(),
        Some(2)
    );
    assert_eq!(
        s.doc.frame_index_at(250, Some("walk"), true).unwrap(),
        Some(1),
        "tag loop wraps"
    );
    assert_eq!(
        s.doc.frame_index_at(9999, Some("walk"), false).unwrap(),
        Some(2),
        "tag clamps"
    );
    assert_eq!(
        s.doc.frame_index_at(0, Some("missing"), true),
        Err(SpriteError::TagNotFound {
            name: "missing".to_string()
        })
    );
}

#[test]
fn batch_is_atomic_on_failure() {
    let mut doc = SpriteDocument::new(2, 1, 12);
    let before = doc.clone();
    let op = batch_transform_op(&[0, 7], BatchTransform::FlipH);
    let err = apply_op(&mut doc, &op, None).unwrap_err();
    assert!(matches!(err, SpriteError::FrameOutOfRange { index: 7, .. }));
    assert_eq!(doc, before, "failed batch rolls back the applied prefix");
}

// ── Undo / redo exactness + revision ────────────────────────────────────

#[test]
fn undo_redo_exact_after_op_sequence() {
    let mut s = session(3, 3);
    let initial = s.doc.clone();
    let mut snapshots = vec![initial.clone()];
    let ops = vec![
        paint(0, 0, 0, 0, RED),
        SpriteOp::AddLayer {
            frame: 0,
            index: None,
            name: "fx".to_string(),
        },
        paint(0, 1, 2, 2, BLUE),
        SpriteOp::Fill {
            frame: 0,
            layer: 0,
            x: 2,
            y: 0,
            color: GREEN,
            tolerance: 255,
        },
        SpriteOp::FlipFrameH { frame: 0 },
        SpriteOp::AddFrame {
            index: None,
            duration_ms: 50,
        },
        paint(1, 0, 1, 1, WHITE),
        SpriteOp::SetLayerOpacity {
            frame: 0,
            layer: 1,
            opacity: 99,
        },
        SpriteOp::RotateFrame {
            frame: 0,
            turn: QuarterTurn::Cw180,
        },
    ];
    for op in ops {
        s.apply(op).unwrap();
        snapshots.push(s.doc.clone());
    }
    // Undo all: each step must reproduce the previous snapshot exactly.
    for expected in snapshots.iter().rev().skip(1) {
        s.undo().unwrap();
        assert_eq!(&s.doc, expected);
    }
    assert_eq!(s.doc, initial);
    assert!(!s.can_undo());
    assert_eq!(s.undo(), Err(SpriteError::NothingToUndo));
    // Redo all: each step reproduces the next snapshot exactly.
    for expected in snapshots.iter().skip(1) {
        s.redo().unwrap();
        assert_eq!(&s.doc, expected);
    }
    assert!(!s.can_redo());
    assert_eq!(s.redo(), Err(SpriteError::NothingToRedo));
}

#[test]
fn expected_revision_conflict_rejects_untouched() {
    let mut s = session(2, 2);
    assert_eq!(s.revision(), 0);
    s.apply_with_expected(paint(0, 0, 0, 0, RED), 0).unwrap();
    assert_eq!(s.revision(), 1);
    let before = s.doc.clone();
    let err = s
        .apply_with_expected(paint(0, 0, 1, 1, BLUE), 0)
        .unwrap_err();
    assert_eq!(
        err,
        SpriteError::RevisionConflict {
            expected: 0,
            actual: 1
        }
    );
    assert_eq!(s.doc, before);
    assert_eq!(s.revision(), 1, "rejected op does not bump revision");
}

// ── Export / import roundtrips ──────────────────────────────────────────

fn rich_document() -> SpriteDocument {
    let mut doc = SpriteDocument::new(3, 2, 10);
    doc.palette = vec![[255, 0, 0], [0, 255, 0]];
    doc.frames
        .push(editor_model::sprite::SpriteFrame::new(25, 3, 2));
    // Frame 0: two layers. Frame 1: duplicate-ish second layer.
    set_px(&mut doc, 0, 0, 0, 0, RED);
    set_px(&mut doc, 0, 0, 2, 1, BLUE);
    doc.frames[0].layers.push(SpriteLayer::new("top", 3, 2));
    set_px(&mut doc, 0, 1, 1, 0, WHITE);
    doc.frames[0].layers[1].opacity = 200;
    doc.frames[0].layers[1].mask = Some(vec![255, 128, 255, 255, 255, 0]);
    set_px(&mut doc, 1, 0, 1, 1, GREEN);
    doc.tags.push(SpriteTag {
        name: "idle".to_string(),
        from: 0,
        to: 1,
    });
    doc.slices.push(SpriteSlice {
        name: "panel".to_string(),
        x: 0,
        y: 0,
        w: 3,
        h: 2,
        nine_slice: Some(NineSlice {
            left: 1,
            right: 1,
            top: 1,
            bottom: 0,
        }),
    });
    doc
}

#[test]
fn sidecar_roundtrip_recovers_document_exactly() {
    let doc = rich_document();
    doc.validate().unwrap();
    let json = doc.to_sidecar_json().unwrap();
    let back = SpriteDocument::from_sidecar_json(&json).unwrap();
    assert_eq!(back, doc, "sidecar roundtrip is pixel- and metadata-exact");
    // Per-layer pixels explicitly.
    for (fi, frame) in doc.frames.iter().enumerate() {
        for (li, layer) in frame.layers.iter().enumerate() {
            assert_eq!(back.frames[fi].layers[li].pixels, layer.pixels);
            assert_eq!(back.frames[fi].layers[li].mask, layer.mask);
        }
    }
    assert_eq!(back.palette, doc.palette);
    assert_eq!(back.tags, doc.tags);
    assert_eq!(back.slices, doc.slices);
}

#[test]
fn sheet_export_import_flattened_matches() {
    let doc = rich_document();
    let sheet = doc.export_sheet().unwrap();
    // 2 frames → grid 2x1; sheet 6x2.
    assert_eq!((sheet.cols, sheet.rows), (2, 1));
    assert_eq!((sheet.width, sheet.height), (6, 2));
    let imported = SpriteDocument::import_exported_sheet(&sheet, 10).unwrap();
    assert_eq!(imported.frames.len(), 2);
    for fi in 0..2 {
        assert_eq!(
            imported.frames[fi].layers[0].pixels,
            doc.flatten_frame(fi).unwrap(),
            "frame {fi} flattened pixels survive the sheet"
        );
        assert_eq!(imported.frames[fi].layers[0].name, "Sheet");
    }
    // Declared defaults: fps honored, duration from fps (10 → 100 ms).
    assert_eq!(imported.fps, 10);
    assert_eq!(imported.frames[0].duration_ms, 100);
}

#[test]
fn import_sheet_existing_layout_via_splitter_geometry() {
    // 8x4 sheet, 2x2 cells of distinct solid colors (row-major).
    let colors = [RED, GREEN, BLUE, WHITE];
    let mut pixels = vec![CLEAR; 8 * 4];
    for (i, c) in colors.iter().enumerate() {
        let ox = (i as u32 % 2) * 4;
        let oy = (i as u32 / 2) * 2;
        for y in 0..2 {
            for x in 0..4 {
                pixels[((oy + y) * 8 + (ox + x)) as usize] = *c;
            }
        }
    }
    let doc = SpriteDocument::import_sheet(8, 4, &pixels, 2, 2, 12).unwrap();
    assert_eq!((doc.width, doc.height), (4, 2));
    assert_eq!(doc.frames.len(), 4);
    for (i, c) in colors.iter().enumerate() {
        assert_eq!(doc.frames[i].layers[0].pixels, vec![*c; 8], "cell {i}");
    }
    // Uneven division is a loud error.
    assert!(matches!(
        SpriteDocument::import_sheet(7, 4, &vec![CLEAR; 28], 2, 2, 12),
        Err(SpriteError::InvalidSheet(_))
    ));
    // Wrong pixel count is a loud error.
    assert!(matches!(
        SpriteDocument::import_sheet(8, 4, &vec![CLEAR; 10], 2, 2, 12),
        Err(SpriteError::InvalidSheet(_))
    ));
}

// ── AnimationClip parity (C08) ──────────────────────────────────────────

#[test]
fn from_animation_clip_playback_parity() {
    let clip = AnimationClip::regular_grid("walk", "hero.png", 8, 8, 2, 0, 4, 200, true);
    let crops: Vec<(u32, u32, Vec<RgbaPixel>)> = [RED, GREEN, BLUE, WHITE]
        .iter()
        .map(|c| (8, 8, vec![*c; 64]))
        .collect();
    let doc = SpriteDocument::from_animation_clip(&clip, crops).unwrap();
    assert_eq!(doc.frames.len(), 4);
    assert_eq!(doc.frames[0].duration_ms, 200);
    for t in [0u64, 199, 200, 399, 600, 799, 800, 1000, 12345] {
        assert_eq!(
            doc.frame_index_at(t, None, clip.loop_).unwrap(),
            clip.frame_index_at(t),
            "looping parity at t={t}"
        );
    }
    let mut clip2 = clip.clone();
    clip2.loop_ = false;
    for t in [0u64, 600, 799, 800, 99_999] {
        assert_eq!(
            doc.frame_index_at(t, None, clip2.loop_).unwrap(),
            clip2.frame_index_at(t),
            "non-looping parity at t={t}"
        );
    }
    // Frame content landed per crop.
    assert_eq!(px(&doc, 3, 0, 0, 0), WHITE);
}

#[test]
fn from_animation_clip_rejects_mismatched_crops() {
    let clip = AnimationClip::regular_grid("walk", "", 8, 8, 1, 0, 2, 100, true);
    // Wrong count.
    let one = vec![(8, 8, vec![RED; 64])];
    assert!(matches!(
        SpriteDocument::from_animation_clip(&clip, one),
        Err(SpriteError::InvalidSheet(_))
    ));
    // Wrong size vs rect.
    let bad = vec![(4, 8, vec![RED; 32]), (8, 8, vec![RED; 64])];
    assert!(matches!(
        SpriteDocument::from_animation_clip(&clip, bad),
        Err(SpriteError::InvalidSheet(_))
    ));
}

// ── Trim ────────────────────────────────────────────────────────────────

#[test]
fn trim_rgba_bbox_and_transparent() {
    let mut pixels = vec![CLEAR; 16];
    pixels[1 * 4 + 1] = RED;
    pixels[2 * 4 + 3] = BLUE;
    let (x, y, w, h, trimmed) = trim_rgba(&pixels, 4, 4).unwrap().unwrap();
    assert_eq!((x, y, w, h), (1, 1, 3, 2));
    assert_eq!(trimmed[0], RED);
    assert_eq!(trimmed[5], BLUE);
    assert_eq!(trim_rgba(&vec![CLEAR; 16], 4, 4).unwrap(), None);
    assert!(matches!(
        trim_rgba(&vec![CLEAR; 3], 4, 4),
        Err(SpriteError::InvalidDocument(_))
    ));
}

// ── Typed errors ────────────────────────────────────────────────────────

#[test]
fn typed_errors_out_of_range_and_invalid() {
    let mut s = session(3, 3);
    assert_eq!(
        s.apply(paint(9, 0, 0, 0, RED)),
        Err(SpriteError::FrameOutOfRange { index: 9, len: 1 })
    );
    assert_eq!(
        s.apply(paint(0, 5, 0, 0, RED)),
        Err(SpriteError::LayerOutOfRange {
            frame: 0,
            layer: 5,
            len: 1
        })
    );
    assert_eq!(
        s.apply(SpriteOp::Fill {
            frame: 0,
            layer: 0,
            x: 3,
            y: 0,
            color: RED,
            tolerance: 0,
        }),
        Err(SpriteError::PixelOutOfRange {
            x: 3,
            y: 0,
            width: 3,
            height: 3
        })
    );
    assert_eq!(
        s.apply(SpriteOp::Paint {
            frame: 0,
            layer: 0,
            x: 0,
            y: 0,
            color: RED,
            brush: BrushSpec {
                size: 0,
                shape: BrushShape::Square,
            },
        }),
        Err(SpriteError::InvalidBrush(
            "brush size must be at least 1".to_string()
        ))
    );
    // Last frame / last layer removal refused.
    assert!(matches!(
        s.apply(SpriteOp::RemoveFrame { frame: 0 }),
        Err(SpriteError::InvalidDocument(_))
    ));
    assert!(matches!(
        s.apply(SpriteOp::RemoveLayer { frame: 0, layer: 0 }),
        Err(SpriteError::InvalidDocument(_))
    ));
    // Zero duration refused.
    assert_eq!(
        s.apply(SpriteOp::SetFrameDuration {
            frame: 0,
            duration_ms: 0
        }),
        Err(SpriteError::InvalidDuration(0))
    );
}

#[test]
fn corrupt_sidecar_and_version_errors() {
    assert!(matches!(
        SpriteDocument::from_sidecar_json("{not json"),
        Err(SpriteError::InvalidSidecar(_))
    ));
    let mut doc = SpriteDocument::new(2, 2, 12);
    doc.format_version = 99;
    assert_eq!(doc.validate(), Err(SpriteError::UnsupportedVersion(99)));
    // Broken invariant: truncated pixel buffer.
    let mut doc2 = SpriteDocument::new(2, 2, 12);
    doc2.frames[0].layers[0].pixels.pop();
    assert!(matches!(
        doc2.validate(),
        Err(SpriteError::InvalidDocument(_))
    ));
    // Out-of-range slice.
    let mut doc3 = SpriteDocument::new(2, 2, 12);
    doc3.slices.push(SpriteSlice {
        name: "bad".to_string(),
        x: 1,
        y: 0,
        w: 5,
        h: 1,
        nine_slice: None,
    });
    assert!(matches!(
        doc3.validate(),
        Err(SpriteError::InvalidDocument(_))
    ));
}
