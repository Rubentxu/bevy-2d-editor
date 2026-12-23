//! TASK-221 (C15) — TextureSet / advanced atlas property suite.
//!
//! Acceptance properties with independent oracles (the bitmap
//! zero-overlap oracle reconstructs occupancy from placements +
//! masks itself; nine-slice UV expectations are hand-computed):
//! one shared plan for color/normal/emissive, variants conserving
//! the pivot, nine-slice rects + crossing error, splitter row-major
//! geometry, typed memory limits, bitmap interlock with zero
//! opaque overlap, determinism (same set + options ⇒ same
//! fingerprint), and the GUI studio-state set mode.

use std::collections::{BTreeMap, BTreeSet};

use editor_model::animation_clip::AtlasRect;
use editor_model::atlas::{
    AtlasSource, AtlasStudioState, PackAlgorithm, PackOptions, PackedFrame, RotationPolicy,
    pack_atlas,
};
use editor_model::composition::{Pivot, QuarterTurn, Size};
use editor_model::document::Vec2;
use editor_model::ids::StableId;
use editor_model::texture_set::{
    BitmapMask, BitmapSetPlan, MapHash, MapKind, NineSlice, SplitSpec, TextureSet,
    TextureSetConfig, TextureSetError, TextureSetLimits, TextureSetSource, VariantSpec,
    nine_slice_uv_rects, pack_texture_set, pack_texture_set_bitmap, scaled_source, split_sources,
    split_variant_id, variant_id,
};

fn maps3() -> Vec<MapKind> {
    vec![MapKind::Color, MapKind::Normal, MapKind::Emissive]
}

fn logical(id: &str, w: u32, h: u32) -> TextureSetSource {
    TextureSetSource {
        id: StableId::new(id),
        source_size: Size::new(w as f32, h as f32),
        trim_offset: Vec2::new(0.0, 0.0),
        trim_size: Size::new(w as f32, h as f32),
        pivot: Pivot::new(0.5, 0.5),
        nine_slice: None,
        map_hashes: Vec::new(),
    }
}

fn set_with(sources: Vec<TextureSetSource>, options: PackOptions) -> TextureSet {
    TextureSet {
        name: "hero-set".to_string(),
        maps: maps3(),
        sources,
        options,
        variants: Vec::new(),
        limits: TextureSetLimits::default(),
    }
}

fn rects_overlap(a: &AtlasRect, b: &AtlasRect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

#[test]
fn one_shared_plan_covers_all_three_maps() {
    let mut hero = logical("hero", 48, 32);
    hero.trim_offset = Vec2::new(4.0, 4.0);
    hero.trim_size = Size::new(40.0, 24.0);
    let tile = logical("tile", 16, 16);
    let set = set_with(
        vec![hero, tile],
        PackOptions {
            max_width: 128,
            max_height: 128,
            padding: 2,
            ..PackOptions::default()
        },
    );
    let packed = pack_texture_set(&set).expect("set packs");
    assert_eq!(packed.maps, maps3(), "plan declares color/normal/emissive");
    packed.validate().expect("plan validates");
    assert_eq!(packed.plan.frames.len(), 2);
    assert_eq!(packed.options, packed.plan.options);
    // Determinism regardless of logical source order.
    let mut shuffled = set.clone();
    shuffled.sources.reverse();
    let repacked = pack_texture_set(&shuffled).expect("repacks shuffled");
    assert_eq!(repacked.fingerprint, packed.fingerprint);
    assert_eq!(
        serde_json::to_string(&repacked.plan).unwrap(),
        serde_json::to_string(&packed.plan).unwrap()
    );
    // Serde roundtrip of the whole set plan (GUI/CLI carriers).
    let json = serde_json::to_string(&packed).expect("serializes");
    let back: editor_model::texture_set::TextureSetPlan =
        serde_json::from_str(&json).expect("deserializes");
    assert_eq!(back, packed);
}

#[test]
fn variants_conserve_pivot_and_expand_ids() {
    let mut src = logical("hero", 64, 32);
    src.trim_offset = Vec2::new(8.0, 4.0);
    src.trim_size = Size::new(48.0, 24.0);
    src.pivot = Pivot::new(0.25, 0.75);
    let base = src.to_atlas_source("hash-hero".to_string());

    let half = VariantSpec::new("0.5x", 0.5);
    let scaled = scaled_source(&base, &half);
    assert_eq!(scaled.id, StableId::new("hero@0.5x"));
    assert_eq!(scaled.source_size, Size::new(32.0, 16.0));
    assert_eq!(scaled.trim_offset, Vec2::new(4.0, 2.0));
    assert_eq!(scaled.trim_size, Size::new(24.0, 12.0));
    // Normalized pivot identity + Image-space pivot == source pivot × scale.
    assert_eq!(scaled.pivot, src.pivot);
    let src_px = (
        src.pivot.x * src.source_size.w,
        src.pivot.y * src.source_size.h,
    );
    let var_px = (
        scaled.pivot.x * scaled.source_size.w,
        scaled.pivot.y * scaled.source_size.h,
    );
    assert_eq!(var_px, (src_px.0 * 0.5, src_px.1 * 0.5));

    let one = VariantSpec::new("1x", 1.0);
    assert_eq!(
        variant_id(&StableId::new("hero"), &one),
        StableId::new("hero")
    );
    assert_eq!(
        split_variant_id(&StableId::new("hero@0.5x")),
        (StableId::new("hero"), Some("0.5x".to_string()))
    );
    assert_eq!(
        split_variant_id(&StableId::new("hero")),
        (StableId::new("hero"), None)
    );

    // Set-level expansion: 2 logical × [1x, 0.5x] = 4 frames.
    let mut set = set_with(vec![src, logical("tile", 16, 16)], PackOptions::default());
    set.variants = vec![VariantSpec::new("1x", 1.0), VariantSpec::new("0.5x", 0.5)];
    let packed = pack_texture_set(&set).expect("variant set packs");
    let ids: BTreeSet<String> = packed
        .plan
        .frames
        .iter()
        .map(|f| f.id.to_string())
        .collect();
    assert_eq!(
        ids,
        BTreeSet::from([
            "hero".to_string(),
            "hero@0.5x".to_string(),
            "tile".to_string(),
            "tile@0.5x".to_string()
        ])
    );
    // Variant pivot survives packing verbatim.
    let frame = packed.frame_for(&StableId::new("hero@0.5x")).unwrap();
    assert_eq!(frame.pivot, Pivot::new(0.25, 0.75));
}

#[test]
fn nine_slice_piece_rects_match_hand_computation() {
    let slice = NineSlice {
        left: 10,
        right: 20,
        top: 5,
        bottom: 15,
    };
    let rects = slice.piece_rects(100, 80);
    let expected: [(u32, u32, u32, u32); 9] = [
        (0, 0, 10, 5),    // TL
        (10, 0, 70, 5),   // TC
        (80, 0, 20, 5),   // TR
        (0, 5, 10, 60),   // CL
        (10, 5, 70, 60),  // C
        (80, 5, 20, 60),  // CR
        (0, 65, 10, 15),  // BL
        (10, 65, 70, 15), // BC
        (80, 65, 20, 15), // BR
    ];
    for (rect, &(x, y, w, h)) in rects.iter().zip(expected.iter()) {
        assert_eq!(
            (rect.x, rect.y, rect.w, rect.h),
            (x, y, w, h),
            "{:?}",
            rect.piece
        );
    }
    // Borders meeting exactly is legal (zero-area center).
    let touching = NineSlice {
        left: 40,
        right: 60,
        top: 30,
        bottom: 50,
    };
    touching
        .validate_for(&StableId::new("f"), 100, 80)
        .expect("touching borders valid");
    assert_eq!(touching.piece_rects(100, 80)[4].w, 0);
    assert_eq!(touching.piece_rects(100, 80)[4].h, 0);
}

#[test]
fn nine_slice_crossing_is_a_typed_error() {
    let slice = NineSlice {
        left: 60,
        right: 50,
        top: 0,
        bottom: 0,
    };
    match slice.validate_for(&StableId::new("hero"), 100, 80) {
        Err(TextureSetError::NineSliceCrossing { id, .. }) => {
            assert_eq!(id, StableId::new("hero"))
        }
        other => panic!("expected NineSliceCrossing, got {other:?}"),
    }
    let mut src = logical("hero", 100, 80);
    src.nine_slice = Some(NineSlice {
        left: 0,
        right: 0,
        top: 70,
        bottom: 20,
    });
    let set = set_with(vec![src], PackOptions::default());
    assert!(matches!(
        pack_texture_set(&set),
        Err(TextureSetError::NineSliceCrossing { .. })
    ));
}

fn packed_frame(
    id: &str,
    trim_w: u32,
    trim_h: u32,
    rect: AtlasRect,
    rotation: QuarterTurn,
) -> PackedFrame {
    PackedFrame {
        id: StableId::new(id),
        atlas_index: 0,
        atlas_rect: rect,
        rotation,
        source_size: Size::new(trim_w as f32, trim_h as f32),
        trim_offset: Vec2::new(0.0, 0.0),
        trim_size: Size::new(trim_w as f32, trim_h as f32),
        pivot: Pivot::new(0.5, 0.5),
        content_hash: String::new(),
        canonical_id: StableId::new(id),
        aliases: Vec::new(),
    }
}

#[test]
fn nine_slice_uv_rects_match_hand_computation_rotated_and_plain() {
    // Plain frame: trim 100x80 at (10,20) in a 200x200 sheet.
    let frame = packed_frame(
        "panel",
        100,
        80,
        AtlasRect {
            x: 10,
            y: 20,
            w: 100,
            h: 80,
        },
        QuarterTurn::None,
    );
    let sheet = editor_model::atlas::AtlasSheet {
        index: 0,
        width: 200,
        height: 200,
        extrude_px: 0,
    };
    let slice = NineSlice {
        left: 10,
        right: 20,
        top: 5,
        bottom: 15,
    };
    let uvs = nine_slice_uv_rects(&frame, &sheet, &slice).expect("uvs derive");
    let near = |a: f32, b: f32| (a - b).abs() < 1e-6;
    // TopLeft piece (0,0,10,5) -> atlas (10,20)-(20,25) over 200.
    assert!(
        near(uvs[0][0], 0.05)
            && near(uvs[0][1], 0.10)
            && near(uvs[0][2], 0.10)
            && near(uvs[0][3], 0.125),
        "{:?}",
        uvs[0]
    );
    // Center piece (10,5,70,60) -> atlas (20,25)-(90,85) over 200.
    assert!(
        near(uvs[4][0], 0.10)
            && near(uvs[4][1], 0.125)
            && near(uvs[4][2], 0.45)
            && near(uvs[4][3], 0.425),
        "{:?}",
        uvs[4]
    );
    // BottomRight piece (80,65,20,15) -> atlas (90,85)-(110,100).
    assert!(
        near(uvs[8][0], 0.45)
            && near(uvs[8][1], 0.425)
            && near(uvs[8][2], 0.55)
            && near(uvs[8][3], 0.50),
        "{:?}",
        uvs[8]
    );

    // Rotated frame: trim 40x10 stored Cw90 as 10x40 at (5,5) in 100x100.
    // TopCenter frame rect (10,0,20,2): corners (10,0)->(10,10) and
    // (30,2)->(8,30) under Cw90 (x,y)->(h-y,x), h=10; atlas x 13..15,
    // y 15..35.
    let rot = packed_frame(
        "bar",
        40,
        10,
        AtlasRect {
            x: 5,
            y: 5,
            w: 10,
            h: 40,
        },
        QuarterTurn::Cw90,
    );
    let sheet100 = editor_model::atlas::AtlasSheet {
        index: 0,
        width: 100,
        height: 100,
        extrude_px: 0,
    };
    let slice2 = NineSlice {
        left: 10,
        right: 10,
        top: 2,
        bottom: 2,
    };
    let uvs2 = nine_slice_uv_rects(&rot, &sheet100, &slice2).expect("rotated uvs derive");
    assert!(
        near(uvs2[1][0], 0.13)
            && near(uvs2[1][1], 0.15)
            && near(uvs2[1][2], 0.15)
            && near(uvs2[1][3], 0.35),
        "{:?}",
        uvs2[1]
    );
    // Crossing slice against the packed frame is typed too.
    let crossing = NineSlice {
        left: 30,
        right: 20,
        top: 0,
        bottom: 0,
    };
    assert!(matches!(
        nine_slice_uv_rects(&rot, &sheet100, &crossing),
        Err(TextureSetError::NineSliceCrossing { .. })
    ));
}

#[test]
fn splitter_grid_is_row_major_with_remainder_in_last_cell() {
    let cells =
        split_sources("sheet", 25, 17, &SplitSpec::Grid { cols: 3, rows: 2 }).expect("splits");
    let ids: Vec<String> = cells.iter().map(|c| c.id.to_string()).collect();
    assert_eq!(
        ids,
        [
            "sheet_0_0",
            "sheet_0_1",
            "sheet_0_2",
            "sheet_1_0",
            "sheet_1_1",
            "sheet_1_2"
        ]
    );
    // Column widths 8,8,9 (remainder last); row heights 8,9.
    assert_eq!((cells[0].rect.x, cells[0].rect.w), (0, 8));
    assert_eq!((cells[2].rect.x, cells[2].rect.w), (16, 9));
    assert_eq!((cells[0].rect.y, cells[0].rect.h), (0, 8));
    assert_eq!((cells[3].rect.y, cells[3].rect.h), (8, 9));
    for cell in &cells {
        assert_eq!(cell.source.id, cell.id);
        assert_eq!(
            (cell.source.source_size.w, cell.source.source_size.h),
            (cell.rect.w as f32, cell.rect.h as f32)
        );
        assert_eq!(cell.source.pivot, Pivot::new(0.5, 0.5));
        assert_eq!(cell.source.trim_size, cell.source.source_size);
    }
    // Cells tile the image exactly (independent coverage oracle).
    let mut covered = vec![false; 25 * 17];
    for cell in &cells {
        for y in cell.rect.y..cell.rect.y + cell.rect.h {
            for x in cell.rect.x..cell.rect.x + cell.rect.w {
                let idx = (y * 25 + x) as usize;
                assert!(!covered[idx], "cell overlap at {x},{y}");
                covered[idx] = true;
            }
        }
    }
    assert!(covered.iter().all(|&c| c), "cells cover the whole image");
}

#[test]
fn splitter_tile_clips_edge_tiles_and_rejects_bad_specs() {
    let cells = split_sources(
        "tiles",
        25,
        17,
        &SplitSpec::Tile {
            width: 10,
            height: 10,
        },
    )
    .expect("splits");
    assert_eq!(cells.len(), 6);
    assert_eq!((cells[2].rect.x, cells[2].rect.w), (20, 5));
    assert_eq!((cells[3].rect.y, cells[3].rect.h), (10, 7));
    for (spec, w, h) in [
        (SplitSpec::Grid { cols: 0, rows: 1 }, 25, 17),
        (SplitSpec::Grid { cols: 26, rows: 1 }, 25, 17),
        (SplitSpec::Grid { cols: 1, rows: 18 }, 25, 17),
        (
            SplitSpec::Tile {
                width: 0,
                height: 4,
            },
            25,
            17,
        ),
        (
            SplitSpec::Tile {
                width: 4,
                height: 0,
            },
            25,
            17,
        ),
    ] {
        assert!(matches!(
            split_sources("x", w, h, &spec),
            Err(TextureSetError::InvalidSplit(_))
        ));
    }
    assert!(matches!(
        split_sources("", 8, 8, &SplitSpec::Grid { cols: 2, rows: 2 }),
        Err(TextureSetError::InvalidSplit(_))
    ));
    assert!(matches!(
        split_sources("x", 0, 8, &SplitSpec::Grid { cols: 1, rows: 1 }),
        Err(TextureSetError::InvalidSplit(_))
    ));
}

#[test]
fn memory_limits_are_typed_and_never_clamped() {
    let mut set = set_with(vec![logical("big", 64, 64)], PackOptions::default());
    set.limits = TextureSetLimits {
        max_px_per_sheet: Some(1024),
        max_bytes_per_set: None,
    };
    match pack_texture_set(&set) {
        Err(TextureSetError::FrameTooLarge { id, px, limit }) => {
            assert_eq!(id, StableId::new("big"));
            assert_eq!((px, limit), (4096, 1024));
        }
        other => panic!("expected FrameTooLarge, got {other:?}"),
    }

    let mut set2 = set_with(
        vec![logical("a", 32, 32), logical("b", 32, 32)],
        PackOptions::default(),
    );
    // 2 frames × 1024 px × 4 B × 3 maps = 24576 bytes.
    set2.limits = TextureSetLimits {
        max_px_per_sheet: None,
        max_bytes_per_set: Some(10_000),
    };
    assert_eq!(set2.estimated_bytes(), 24_576);
    match pack_texture_set(&set2) {
        Err(TextureSetError::SetTooLarge { bytes, limit }) => {
            assert_eq!((bytes, limit), (24_576, 10_000))
        }
        other => panic!("expected SetTooLarge, got {other:?}"),
    }
    set2.limits.max_bytes_per_set = Some(24_576);
    assert!(pack_texture_set(&set2).is_ok(), "exactly at the cap packs");
    set2.limits.max_bytes_per_set = Some(0);
    assert!(matches!(
        pack_texture_set(&set2),
        Err(TextureSetError::InvalidSet(_))
    ));
}

fn mask(w: u32, h: u32, pred: impl Fn(u32, u32) -> bool) -> BitmapMask {
    let mut opaque = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            opaque.push(pred(x, y));
        }
    }
    BitmapMask { w, h, opaque }
}

/// Independent zero-overlap oracle: rebuild the claimed-cell map
/// from placements + masks without using packer internals.
fn assert_zero_opaque_overlap(plan: &BitmapSetPlan, masks: &BTreeMap<StableId, BitmapMask>) {
    plan.validate_with_masks(masks).expect("plan validates");
    let mut claimed: BTreeMap<(u32, u32, u32), String> = BTreeMap::new();
    for p in plan.placements.iter().filter(|p| p.is_canonical()) {
        let rotated = masks[&p.id].rotated(p.rotation);
        assert_eq!((rotated.w, rotated.h), (p.w, p.h));
        for y in 0..rotated.h {
            for x in 0..rotated.w {
                if !rotated.opaque[(y * rotated.w + x) as usize] {
                    continue;
                }
                let key = (p.sheet_index, p.x + x, p.y + y);
                if let Some(other) = claimed.insert(key, p.id.to_string()) {
                    panic!("opaque overlap {} vs {} at {:?}", other, p.id, key);
                }
            }
        }
    }
}

#[test]
fn bitmap_packing_interlocks_with_zero_opaque_overlap() {
    // A: left column + bottom row. B: right column + top row (16x16).
    // B at (1,0) interlocks with A at (0,0): rects overlap, opaque
    // pixels never do (B's right column lands at x=16, A stops at 15).
    let a = logical("a_left", 16, 16);
    let b = logical("b_right", 16, 16);
    let square = logical("sq", 8, 8);
    let set = set_with(
        vec![a, b, square],
        PackOptions {
            algorithm: PackAlgorithm::BitmapOccupancy,
            max_width: 32,
            max_height: 32,
            padding: 0,
            ..PackOptions::default()
        },
    );
    let mut masks: BTreeMap<StableId, BitmapMask> = BTreeMap::new();
    masks.insert(
        StableId::new("a_left"),
        mask(16, 16, |x, y| x == 0 || y == 15),
    );
    masks.insert(
        StableId::new("b_right"),
        mask(16, 16, |x, y| x == 15 || y == 0),
    );
    masks.insert(StableId::new("sq"), mask(8, 8, |_, _| true));
    let plan = pack_texture_set_bitmap(&set, &masks).expect("bitmap packs");
    assert_zero_opaque_overlap(&plan, &masks);
    let pa = plan.placement_for(&StableId::new("a_left")).unwrap();
    let pb = plan.placement_for(&StableId::new("b_right")).unwrap();
    assert_eq!((pa.x, pa.y), (0, 0));
    assert_eq!((pb.x, pb.y), (1, 0), "first-fit interlock origin");
    let ra = AtlasRect {
        x: pa.x,
        y: pa.y,
        w: pa.w,
        h: pa.h,
    };
    let rb = AtlasRect {
        x: pb.x,
        y: pb.y,
        w: pb.w,
        h: pb.h,
    };
    assert!(
        rects_overlap(&ra, &rb),
        "bounding rects really do interlock"
    );
    assert_eq!(pa.sheet_index, pb.sheet_index, "same sheet");
}

#[test]
fn bitmap_packing_rotates_wide_mask_into_narrow_bin() {
    let set = set_with(
        vec![logical("wide", 40, 10)],
        PackOptions {
            algorithm: PackAlgorithm::BitmapOccupancy,
            max_width: 20,
            max_height: 64,
            padding: 0,
            ..PackOptions::default()
        },
    );
    let mut masks = BTreeMap::new();
    masks.insert(StableId::new("wide"), mask(40, 10, |_, _| true));
    let plan = pack_texture_set_bitmap(&set, &masks).expect("rotated bitmap packs");
    let p = plan.placement_for(&StableId::new("wide")).unwrap();
    assert_eq!(p.rotation, QuarterTurn::Cw90);
    assert_eq!((p.w, p.h), (10, 40));
    assert_zero_opaque_overlap(&plan, &masks);
    // Never-rotate refuses the same fixture loudly.
    let mut never = set.clone();
    never.options.rotation = RotationPolicy::Never;
    assert!(matches!(
        pack_texture_set_bitmap(&never, &masks),
        Err(TextureSetError::Pack(
            editor_model::atlas::AtlasError::TooLarge { .. }
        ))
    ));
}

#[test]
fn bitmap_mask_errors_are_typed_and_packing_is_deterministic() {
    let set = set_with(
        vec![logical("a", 16, 16), logical("b", 8, 8)],
        PackOptions {
            algorithm: PackAlgorithm::BitmapOccupancy,
            max_width: 64,
            max_height: 64,
            padding: 1,
            ..PackOptions::default()
        },
    );
    let mut masks: BTreeMap<StableId, BitmapMask> = BTreeMap::new();
    masks.insert(StableId::new("a"), mask(16, 16, |_, _| true));
    match pack_texture_set_bitmap(&set, &masks) {
        Err(TextureSetError::MissingMask(id)) => assert_eq!(id, StableId::new("b")),
        other => panic!("expected MissingMask, got {other:?}"),
    }
    masks.insert(StableId::new("b"), mask(4, 4, |_, _| true));
    match pack_texture_set_bitmap(&set, &masks) {
        Err(TextureSetError::MaskSizeMismatch {
            id,
            expected_w,
            expected_h,
            ..
        }) => {
            assert_eq!(id, StableId::new("b"));
            assert_eq!((expected_w, expected_h), (8, 8));
        }
        other => panic!("expected MaskSizeMismatch, got {other:?}"),
    }
    masks.insert(StableId::new("b"), mask(8, 8, |x, _| x < 4));
    let first = pack_texture_set_bitmap(&set, &masks).expect("packs");
    let second = pack_texture_set_bitmap(&set, &masks).expect("packs again");
    assert_eq!(first.fingerprint, second.fingerprint);
    assert_eq!(first.placements, second.placements);
    let mut shuffled = set.clone();
    shuffled.sources.reverse();
    let third = pack_texture_set_bitmap(&shuffled, &masks).expect("shuffled packs");
    assert_eq!(third.fingerprint, first.fingerprint);
    assert_eq!(third.placements, first.placements);
    assert_zero_opaque_overlap(&first, &masks);
}

#[test]
fn bitmap_occupancy_algorithm_is_registered_in_the_pure_packer() {
    let sources = vec![
        AtlasSource::new(StableId::new("wide"), 40, 10),
        AtlasSource::new(StableId::new("sq"), 12, 12),
        AtlasSource::new(StableId::new("tall"), 10, 30),
    ];
    let options = PackOptions {
        algorithm: PackAlgorithm::BitmapOccupancy,
        max_width: 64,
        max_height: 64,
        padding: 2,
        ..PackOptions::default()
    };
    let plan = pack_atlas(&sources, &options).expect("bitmap rect flavour packs");
    plan.validate()
        .expect("plan validates under C14 invariants");
    let canonical: Vec<&AtlasRect> = plan
        .frames
        .iter()
        .filter(|f| f.is_canonical())
        .map(|f| &f.atlas_rect)
        .collect();
    for i in 0..canonical.len() {
        for j in (i + 1)..canonical.len() {
            assert!(!rects_overlap(canonical[i], canonical[j]));
        }
    }
    // Serde stability of the new variant slug.
    let json = serde_json::to_string(&options.algorithm).unwrap();
    assert_eq!(json, "\"bitmap_occupancy\"");
}

#[test]
fn dedup_requires_every_map_hash_to_match() {
    let hashes = |color: &str, normal: &str, emissive: &str| {
        vec![
            MapHash {
                map: MapKind::Color,
                hash: color.to_string(),
            },
            MapHash {
                map: MapKind::Normal,
                hash: normal.to_string(),
            },
            MapHash {
                map: MapKind::Emissive,
                hash: emissive.to_string(),
            },
        ]
    };
    let mut a = logical("frame_a", 16, 16);
    a.map_hashes = hashes("c1", "n1", "e1");
    let mut b = logical("frame_b", 16, 16);
    b.map_hashes = hashes("c1", "n1", "e1");
    let mut c = logical("frame_c", 16, 16);
    c.map_hashes = hashes("c1", "n2", "e1"); // differs only in normal
    let set = set_with(vec![a, b, c], PackOptions::default());
    let packed = pack_texture_set(&set).expect("packs");
    let fa = packed.frame_for(&StableId::new("frame_a")).unwrap();
    let fb = packed.frame_for(&StableId::new("frame_b")).unwrap();
    let fc = packed.frame_for(&StableId::new("frame_c")).unwrap();
    assert_eq!(fa.atlas_rect, fb.atlas_rect, "identical in all maps dedups");
    assert_eq!(fb.canonical_id, StableId::new("frame_a"));
    assert_eq!(
        fc.canonical_id,
        StableId::new("frame_c"),
        "normal-only diff must not dedup"
    );
    assert_ne!(fc.atlas_rect, fa.atlas_rect);

    // Partial hash coverage is rejected.
    let mut partial = logical("frame_p", 16, 16);
    partial.map_hashes = vec![MapHash {
        map: MapKind::Color,
        hash: "c".to_string(),
    }];
    let set2 = set_with(vec![partial], PackOptions::default());
    assert!(matches!(
        pack_texture_set(&set2),
        Err(TextureSetError::InvalidSet(_))
    ));
}

#[test]
fn studio_state_texture_set_mode_expands_variants_and_rejects_bitmap() {
    let mut state = AtlasStudioState::new();
    let mut hero = AtlasSource::new(StableId::new("hero"), 32, 16);
    hero.pivot = Pivot::new(0.25, 0.5);
    state.add_source(hero).expect("adds");
    state
        .add_source(AtlasSource::new(StableId::new("tile"), 16, 16))
        .expect("adds");
    state
        .set_texture_set(Some(TextureSetConfig {
            maps: maps3(),
            variants: vec![VariantSpec::new("1x", 1.0), VariantSpec::new("0.5x", 0.5)],
            limits: TextureSetLimits::default(),
        }))
        .expect("set mode on");
    assert!(state.plan.is_none(), "enabling set mode clears the plan");
    state.repack().expect("set repack");
    let plan = state.plan.as_ref().unwrap();
    assert_eq!(plan.frames.len(), 4, "2 logical × 2 variants");
    state.validate().expect("set-mode state validates");
    // Bitmap occupancy needs masks the studio state does not hold.
    let mut bitmap = state.clone();
    bitmap
        .set_options(PackOptions {
            algorithm: PackAlgorithm::BitmapOccupancy,
            ..PackOptions::default()
        })
        .expect("options set");
    assert!(matches!(
        bitmap.repack(),
        Err(editor_model::atlas::AtlasError::InvalidPlan(_))
    ));
    // Clearing set mode restores bare-source coverage semantics.
    state.set_texture_set(None).expect("set mode off");
    state.repack().expect("plain repack");
    assert_eq!(state.plan.as_ref().unwrap().frames.len(), 2);
    state.validate().expect("plain state validates");
}
