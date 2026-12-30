//! TASK-224 (C18) — Sprite Illuminator property suite.
//!
//! Independent oracles throughout: brush results are hand-computed
//! from the declared cone falloff, the bevel profile is asserted
//! pixel-by-pixel against the declared ramp formula, tile
//! continuity compares against a 2×2 tiled field cropped at its
//! centre (an independent construction), and sRGB expectations use
//! the published piecewise constants.

use editor_model::sprite_illuminator::{
    BevelMode, BevelSelection, BrushKind, BrushStroke, EmissiveLayer, GradientMethod, HeightField,
    HeightSource, ILLUMINATION_Y_AXIS_NOTE, IlluminatorCommand, IlluminatorDocument,
    IlluminatorError, IlluminatorLog, IlluminatorProcessorApply, MapSpace, NormalConvention,
    NormalParams, PixelMask, RectSelection, RgbaMap, TestLight, apply_bevel, apply_brush,
    apply_illuminator_command, emissive_layer_to_map, generate_illuminated_maps,
    height_from_rgba8, height_to_normal_map, height_to_normals, linear_to_srgb, paint_emissive,
    require_destination_material, shade_maps, srgb_to_linear, srgb_u8_to_linear,
};
use editor_model::texture_set::MapKind;

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-6
}

/// Deterministic seeded pseudo-random field (LCG; no rand dependency
/// in the oracle path).
fn seeded_field(w: u32, h: u32, seed: u32, tile: bool) -> HeightField {
    let mut state = seed.wrapping_mul(1664525).wrapping_add(1013904223);
    let mut data = Vec::with_capacity((w * h) as usize);
    for _ in 0..(w * h) {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        data.push((state >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0);
    }
    HeightField::from_data(w, h, data, tile).unwrap()
}

#[test]
fn raise_brush_matches_hand_computed_cone() {
    let mut field = HeightField::new(9, 9, 0.0, false).unwrap();
    // radius 2, strength 0.5: centre +0.5, dist-1 +0.25, dist>=2 +0.
    apply_brush(
        &mut field,
        &BrushStroke {
            kind: BrushKind::Raise,
            center_x: 4,
            center_y: 4,
            radius: 2,
            strength: 0.5,
            target_height: 0.0,
        },
        None,
    )
    .unwrap();
    assert!(near(field.get(4, 4).unwrap(), 0.5), "centre");
    assert!(near(field.get(5, 4).unwrap(), 0.25), "east dist1");
    assert!(near(field.get(4, 3).unwrap(), 0.25), "north dist1");
    assert!(near(field.get(6, 4).unwrap(), 0.0), "dist2 edge inert");
    assert!(near(field.get(4, 4).unwrap(), 0.5));
    // Diagonal dist sqrt(2): 0.5 * (1 - sqrt(2)/2).
    let diag = 0.5 * (1.0 - std::f32::consts::SQRT_2 / 2.0);
    assert!(
        near(field.get(5, 5).unwrap(), diag),
        "diagonal {}",
        field.get(5, 5).unwrap()
    );
    // Lower on the raised centre pulls it back down by the same cone.
    apply_brush(
        &mut field,
        &BrushStroke {
            kind: BrushKind::Lower,
            center_x: 4,
            center_y: 4,
            radius: 2,
            strength: 0.5,
            target_height: 0.0,
        },
        None,
    )
    .unwrap();
    assert!(near(field.get(4, 4).unwrap(), 0.0), "lower restores centre");
}

#[test]
fn smooth_brush_flattens_single_peak_toward_neighbourhood_mean() {
    let mut field = HeightField::new(5, 5, 0.0, false).unwrap();
    field.data[(2 * 5 + 2) as usize] = 9.0;
    // Smooth centre with strength 1, radius 1: falloff 1 at centre,
    // 0 at dist 1 — only the peak moves, to the 3x3 mean (9/9 = 1).
    apply_brush(
        &mut field,
        &BrushStroke {
            kind: BrushKind::Smooth,
            center_x: 2,
            center_y: 2,
            radius: 1,
            strength: 1.0,
            target_height: 0.0,
        },
        None,
    )
    .unwrap();
    assert!(
        near(field.get(2, 2).unwrap(), 1.0),
        "peak {} != mean 1",
        field.get(2, 2).unwrap()
    );
    // Neighbours (dist 1, falloff 0) unchanged.
    assert!(near(field.get(3, 2).unwrap(), 0.0));
    // Half strength lands halfway between peak and mean.
    let mut f2 = field.clone();
    f2.data[(2 * 5 + 2) as usize] = 9.0;
    apply_brush(
        &mut f2,
        &BrushStroke {
            kind: BrushKind::Smooth,
            center_x: 2,
            center_y: 2,
            radius: 1,
            strength: 0.5,
            target_height: 0.0,
        },
        None,
    )
    .unwrap();
    assert!(
        near(f2.get(2, 2).unwrap(), 5.0),
        "half blend {} != 5",
        f2.get(2, 2).unwrap()
    );
}

#[test]
fn flatten_brush_blends_toward_target_height() {
    let mut field = HeightField::new(7, 7, 0.8, false).unwrap();
    // strength 0.5 radius 3 target 0.2 at centre: centre -> 0.5
    // (0.8 + (0.2-0.8)*0.5); dist 2 -> 0.8 + (0.2-0.8)*0.5*(1-2/3) = 0.7.
    apply_brush(
        &mut field,
        &BrushStroke {
            kind: BrushKind::Flatten,
            center_x: 3,
            center_y: 3,
            radius: 3,
            strength: 0.5,
            target_height: 0.2,
        },
        None,
    )
    .unwrap();
    assert!(
        near(field.get(3, 3).unwrap(), 0.5),
        "centre {}",
        field.get(3, 3).unwrap()
    );
    assert!(
        near(field.get(5, 3).unwrap(), 0.7),
        "dist2 {}",
        field.get(5, 3).unwrap()
    );
    assert!(near(field.get(6, 3).unwrap(), 0.8), "dist3 inert");
    assert!(near(field.get(0, 0).unwrap(), 0.8), "far field untouched");
}

#[test]
fn bevel_profile_rises_from_border_to_plateau() {
    let mut field = HeightField::new(20, 20, 0.0, false).unwrap();
    let rect = RectSelection {
        x: 5,
        y: 5,
        w: 10,
        h: 10,
    };
    apply_bevel(
        &mut field,
        &BevelSelection::Rect { rect },
        BevelMode::Bevel,
        3,
        0.9,
        None,
    )
    .unwrap();
    // Row through the centre (y=9): outside 0, border (x=5, dist1)
    // 0.9/3=0.3, x=6 (dist2) 0.6, x>=7 plateau 0.9, symmetric exit.
    let row: Vec<f32> = (0..20).map(|x| field.get(x, 9).unwrap()).collect();
    let expected: [f32; 20] = [
        0.0, 0.0, 0.0, 0.0, 0.0, 0.3, 0.6, 0.9, 0.9, 0.9, 0.9, 0.9, 0.9, 0.6, 0.3, 0.0, 0.0, 0.0,
        0.0, 0.0,
    ];
    for (x, (got, want)) in row.iter().zip(expected.iter()).enumerate() {
        assert!(near(*got, *want), "x={x}: got {got} want {want}");
    }
    // Corner pixel (5,5): Chebyshev dist 1 -> 0.3.
    assert!(near(field.get(5, 5).unwrap(), 0.3));
    // Centre plateau.
    assert!(near(field.get(9, 9).unwrap(), 0.9));
}

#[test]
fn emboss_grooves_the_exterior_ring() {
    let mut field = HeightField::new(20, 20, 0.0, false).unwrap();
    let rect = RectSelection {
        x: 5,
        y: 5,
        w: 10,
        h: 10,
    };
    apply_bevel(
        &mut field,
        &BevelSelection::Rect { rect },
        BevelMode::Emboss,
        2,
        1.0,
        None,
    )
    .unwrap();
    // Interior plateau 1.0 at centre; adjacent exterior (x=4,y=9)
    // groove -0.5 * (2/2) = -0.5; x=3 groove -0.5*(1/2) = -0.25;
    // x=2 untouched.
    assert!(near(field.get(9, 9).unwrap(), 1.0));
    assert!(
        near(field.get(4, 9).unwrap(), -0.5),
        "ring1 {}",
        field.get(4, 9).unwrap()
    );
    assert!(
        near(field.get(3, 9).unwrap(), -0.25),
        "ring2 {}",
        field.get(3, 9).unwrap()
    );
    assert!(near(field.get(2, 9).unwrap(), 0.0));
}

#[test]
fn working_mask_restricts_painting() {
    let mut field = HeightField::new(9, 9, 0.0, false).unwrap();
    // Mask allows only the left half (x < 4).
    let mut allowed = vec![false; 81];
    for y in 0..9 {
        for x in 0..4 {
            allowed[(y * 9 + x) as usize] = true;
        }
    }
    let mask = PixelMask::new(9, 9, allowed).unwrap();
    apply_brush(
        &mut field,
        &BrushStroke {
            kind: BrushKind::Raise,
            center_x: 4,
            center_y: 4,
            radius: 3,
            strength: 1.0,
            target_height: 0.0,
        },
        Some(&mask),
    )
    .unwrap();
    // Centre x=4 is masked out: unchanged. x=3 painted with cone
    // falloff (1 - 1/3).
    assert!(
        near(field.get(4, 4).unwrap(), 0.0),
        "masked centre must not move"
    );
    assert!(near(field.get(3, 4).unwrap(), 1.0 - 1.0 / 3.0));
    assert!(near(field.get(5, 4).unwrap(), 0.0), "masked east untouched");
    assert!(near(field.get(2, 4).unwrap(), 1.0 - 2.0 / 3.0));
    // Emissive dab under the same mask.
    let mut layer = EmissiveLayer::new(9, 9).unwrap();
    paint_emissive(&mut layer, 4, 4, 2, [1.0, 0.0, 0.0], 1.0, 1.0, Some(&mask)).unwrap();
    assert_eq!(
        layer.pixels[(4 * 9 + 5) as usize],
        [0.0; 4],
        "masked emissive stays black"
    );
    assert!(
        layer.pixels[(4 * 9 + 3) as usize][0] > 0.0,
        "allowed emissive paints"
    );
}

#[test]
fn undo_redo_restores_exact_state_after_sequence() {
    let apply = IlluminatorProcessorApply;
    let mut doc = IlluminatorDocument::new(12, 12, false).unwrap();
    let mut log = IlluminatorLog::new();
    let initial = doc.clone();
    let cmds = vec![
        IlluminatorCommand::Brush {
            stroke: BrushStroke {
                kind: BrushKind::Raise,
                center_x: 4,
                center_y: 4,
                radius: 3,
                strength: 0.7,
                target_height: 0.0,
            },
            expected_revision: Some(0),
        },
        IlluminatorCommand::Bevel {
            selection: BevelSelection::Rect {
                rect: RectSelection {
                    x: 2,
                    y: 2,
                    w: 6,
                    h: 6,
                },
            },
            mode: BevelMode::Bevel,
            bevel_width: 2,
            delta: 0.4,
            expected_revision: Some(1),
        },
        IlluminatorCommand::PaintEmissive {
            center_x: 6,
            center_y: 6,
            radius: 2,
            color_srgb: [1.0, 0.5, 0.0],
            intensity: 2.0,
            strength: 0.8,
            expected_revision: Some(2),
        },
        IlluminatorCommand::SetTileMode {
            tile: true,
            expected_revision: Some(3),
        },
    ];
    for cmd in &cmds {
        let inverse = apply_illuminator_command(&mut doc, cmd).expect("applies");
        log.record(cmd, inverse);
    }
    assert_eq!(doc.revision, 4);
    let after = doc.clone();
    // Undo all the way: heights/emissive/mask/selection return
    // exactly (revision counter keeps counting per the log pattern:
    // undo applies are top-level applies, +1 each — paint state is
    // what must be exact, which is the documented contract).
    while log.can_undo() {
        log.undo(&mut doc, &apply).unwrap();
    }
    assert_eq!(doc.height, initial.height, "heights exact after undo-all");
    assert_eq!(
        doc.emissive, initial.emissive,
        "emissive exact after undo-all"
    );
    assert_eq!(doc.mask, initial.mask);
    assert_eq!(doc.selection, initial.selection);
    // Redo all the way reproduces the post-sequence paint state.
    while log.can_redo() {
        log.redo(&mut doc, &apply).unwrap();
    }
    assert_eq!(doc.height, after.height, "heights exact after redo-all");
    assert_eq!(
        doc.emissive, after.emissive,
        "emissive exact after redo-all"
    );
    assert!(doc.height.tile, "tile mode redone");
    // New command after undo truncates the redo branch.
    log.undo(&mut doc, &apply).unwrap();
    assert!(log.can_redo());
    let inv = apply_illuminator_command(
        &mut doc,
        &IlluminatorCommand::SetSelection {
            selection: Some(RectSelection {
                x: 0,
                y: 0,
                w: 2,
                h: 2,
            }),
            expected_revision: None,
        },
    )
    .unwrap();
    log.record(
        &IlluminatorCommand::SetSelection {
            selection: Some(RectSelection {
                x: 0,
                y: 0,
                w: 2,
                h: 2,
            }),
            expected_revision: None,
        },
        inv,
    );
    assert!(!log.can_redo(), "redo branch truncated");
}

#[test]
fn revision_conflict_mutates_nothing() {
    let mut doc = IlluminatorDocument::new(6, 6, false).unwrap();
    let before = doc.clone();
    let err = apply_illuminator_command(
        &mut doc,
        &IlluminatorCommand::Brush {
            stroke: BrushStroke {
                kind: BrushKind::Raise,
                center_x: 3,
                center_y: 3,
                radius: 2,
                strength: 1.0,
                target_height: 0.0,
            },
            expected_revision: Some(99),
        },
    )
    .unwrap_err();
    assert!(matches!(
        err,
        IlluminatorError::RevisionConflict {
            expected: 99,
            actual: 0
        }
    ));
    assert_eq!(doc.height, before.height);
    assert_eq!(doc.revision, 0);
    // Batch sub-commands carrying their own expectation are rejected.
    let err = apply_illuminator_command(
        &mut doc,
        &IlluminatorCommand::Batch {
            label: "bad".to_string(),
            commands: vec![IlluminatorCommand::SetTileMode {
                tile: true,
                expected_revision: Some(0),
            }],
        },
    )
    .unwrap_err();
    assert!(matches!(err, IlluminatorError::InvalidArgument(_)));
    assert!(!doc.height.tile);
    assert_eq!(doc.revision, 0);
}

#[test]
fn normals_are_unit_length_everywhere_on_seeded_field() {
    for method in [GradientMethod::Sobel, GradientMethod::Central] {
        for tile in [false, true] {
            let field = seeded_field(37, 23, 12345, tile);
            let normals = height_to_normals(
                &field,
                &NormalParams {
                    strength: 3.0,
                    method,
                    convention: NormalConvention::OpenGl,
                },
            )
            .unwrap();
            assert_eq!(normals.len(), 37 * 23);
            for (i, n) in normals.iter().enumerate() {
                let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                assert!(
                    (len - 1.0).abs() < 1e-5,
                    "{method:?} tile={tile} pixel {i}: |n|={len}"
                );
                assert!(n[2] > 0.0, "viewer-facing hemisphere at {i}");
            }
        }
    }
}

#[test]
fn axis_convention_fixture_known_slopes() {
    // Height rising toward +x (gx = +0.1/px): OpenGL nx < 0 (R < 128).
    let w = 16u32;
    let mut rising_x = HeightField::new(w, 8, 0.0, false).unwrap();
    for y in 0..8 {
        for x in 0..w {
            rising_x.data[(y * w + x) as usize] = x as f32 * 0.1;
        }
    }
    let params = NormalParams {
        strength: 1.0,
        method: GradientMethod::Central,
        convention: NormalConvention::OpenGl,
    };
    let normals = height_to_normals(&rising_x, &params).unwrap();
    let mid = normals[(4 * w + 8) as usize];
    assert!(mid[0] < 0.0, "OpenGL: rising +x => nx<0, got {}", mid[0]);
    assert!(near(mid[1], 0.0) && mid[2] > 0.0);
    // Encoded byte at the same pixel: R < 128 (nx<0 => value<0.5).
    let map = editor_model::sprite_illuminator::height_to_normal_map(&rising_x, &params).unwrap();
    assert!(map.pixels[(4 * w + 8) as usize][0] < 128, "R must be < 128");
    // Height rising toward +y (down): OpenGL ny > 0 (G > 128);
    // DirectX flips green only.
    let mut rising_y = HeightField::new(8, 16, 0.0, false).unwrap();
    for y in 0..16 {
        for x in 0..8 {
            rising_y.data[(y * 8 + x) as usize] = y as f32 * 0.1;
        }
    }
    let gl = height_to_normals(&rising_y, &params).unwrap();
    assert!(
        gl[(8 * 8 + 4) as usize][1] > 0.0,
        "OpenGL: rising +y(down) => ny>0"
    );
    let dx_params = NormalParams {
        convention: NormalConvention::DirectX,
        ..params
    };
    let dx = height_to_normals(&rising_y, &dx_params).unwrap();
    assert!(dx[(8 * 8 + 4) as usize][1] < 0.0, "DirectX flips green");
    assert!(
        near(dx[(8 * 8 + 4) as usize][0], gl[(8 * 8 + 4) as usize][0]),
        "x component convention-shared"
    );
    // Flat field: exact (0,0,1).
    let flat = HeightField::new(4, 4, 0.7, false).unwrap();
    for n in height_to_normals(&flat, &params).unwrap() {
        assert!(near(n[0], 0.0) && near(n[1], 0.0) && near(n[2], 1.0));
    }
}

#[test]
fn tile_mode_gives_seamless_normals_across_the_wrap() {
    // Independent oracle: tile the field 3x3, derive normals with
    // clamping on the big field, and compare the centre tile —
    // its border pixels then saw true wrapped neighbours.
    let (w, h) = (13u32, 11u32);
    let base = seeded_field(w, h, 777, true);
    let params = NormalParams {
        strength: 2.0,
        method: GradientMethod::Sobel,
        convention: NormalConvention::OpenGl,
    };
    let tiled_normals = height_to_normals(&base, &params).unwrap();
    // 3x3 tiling so the centre tile's border pixels see true
    // wrapped neighbours on every side (a 2x2 tiling would run
    // off the big field at the centre tile's right/bottom edges).
    let mut big_data = Vec::with_capacity((3 * w * 3 * h) as usize);
    for y in 0..3 * h {
        for x in 0..3 * w {
            big_data.push(base.data[((y % h) * w + (x % w)) as usize]);
        }
    }
    let big = HeightField::from_data(3 * w, 3 * h, big_data, false).unwrap();
    let big_normals = height_to_normals(&big, &params).unwrap();
    for y in 0..h {
        for x in 0..w {
            let a = tiled_normals[(y * w + x) as usize];
            let b = big_normals[((y + h) * (3 * w) + (x + w)) as usize];
            assert_eq!(a, b, "tile wrap mismatch at {x},{y}: {a:?} vs {b:?}");
        }
    }
    // Without tile mode the seam differs: clamp at x=0 uses column
    // 0 as its own left neighbour. Hand-check the Central gx at
    // column 0 of a known 1-row field vs the wrapped value.
    let row_data: Vec<f32> = (0..6).map(|x| (x * x) as f32).collect(); // 0,1,4,9,16,25
    let clamped = HeightField::from_data(6, 1, row_data.clone(), false).unwrap();
    let wrapped = HeightField::from_data(6, 1, row_data, true).unwrap();
    let p = NormalParams {
        strength: 1.0,
        method: GradientMethod::Central,
        convention: NormalConvention::OpenGl,
    };
    let cn = height_to_normals(&clamped, &p).unwrap();
    let wn = height_to_normals(&wrapped, &p).unwrap();
    // Clamp: gx(0) = (h1 - h0)/2 = 0.5; wrap: gx(0) = (h1 - h5)/2 = -12.
    let gx_clamped = -cn[0][0] / cn[0][2]; // recover -gx*s from n=(-gx,..,1)/len
    let gx_wrapped = -wn[0][0] / wn[0][2];
    assert!(near(gx_clamped, 0.5), "clamp gx {} != 0.5", gx_clamped);
    assert!(near(gx_wrapped, -12.0), "wrap gx {} != -12", gx_wrapped);
    assert!(
        !near(cn[0][0], wn[0][0]),
        "tile on/off must differ at the seam for this field"
    );
}

#[test]
fn srgb_linear_conversion_matches_published_constants() {
    // Known anchors: 0.5 sRGB -> 0.21404114 linear; 128/255 sRGB ->
    // 0.2158605 linear; linear 0.5 -> 0.73535698 sRGB.
    assert!(
        near(srgb_to_linear(0.5), 0.21404114),
        "{}",
        srgb_to_linear(0.5)
    );
    assert!(
        (srgb_u8_to_linear(128) - 0.2158605).abs() < 1e-6,
        "{}",
        srgb_u8_to_linear(128)
    );
    assert!(
        (linear_to_srgb(0.5) - 0.73535698).abs() < 1e-6,
        "{}",
        linear_to_srgb(0.5)
    );
    // Linear segment: 0.04045 sRGB -> /12.92.
    assert!(near(srgb_to_linear(0.04045), 0.04045 / 12.92));
    assert!(near(srgb_to_linear(1.0), 1.0) && near(srgb_to_linear(0.0), 0.0));
    // Roundtrip across the range within byte tolerance.
    for v in [0.0f32, 0.1, 0.25, 0.5, 0.75, 1.0] {
        assert!(
            (linear_to_srgb(srgb_to_linear(v)) - v).abs() < 1e-6,
            "roundtrip {v}"
        );
    }
    // Height seeding is linear: an sRGB mid-grey sprite seeds
    // ~0.214 luminance, NOT 0.5.
    let px = vec![[128u8, 128, 128, 255]; 4];
    let f = height_from_rgba8(&px, 2, 2, HeightSource::Luminance, false).unwrap();
    assert!(
        (f.data[0] - 0.2158605).abs() < 1e-6,
        "seeded height {} must be linear",
        f.data[0]
    );
    let fa = height_from_rgba8(&px, 2, 2, HeightSource::Alpha, false).unwrap();
    assert!(near(fa.data[0], 1.0));
    let ft = height_from_rgba8(
        &vec![[128u8, 128, 128, 128]; 4],
        2,
        2,
        HeightSource::LuminanceTimesAlpha,
        false,
    )
    .unwrap();
    assert!((ft.data[0] - 0.2158605 * (128.0 / 255.0)).abs() < 1e-6);
}

#[test]
fn map_space_metadata_and_typed_export_never_mix_kinds() {
    assert_eq!(MapSpace::for_kind(&MapKind::Color), MapSpace::Srgb);
    assert_eq!(MapSpace::for_kind(&MapKind::Normal), MapSpace::LinearData);
    assert_eq!(MapSpace::for_kind(&MapKind::Emissive), MapSpace::LinearData);
    assert_eq!(MapSpace::Srgb.slug(), "srgb");
    assert_eq!(MapSpace::LinearData.slug(), "linear-data");
    let normal =
        RgbaMap::with_required_space(MapKind::Normal, 2, 1, vec![[128, 128, 255, 255]; 2]).unwrap();
    assert_eq!(normal.space, MapSpace::LinearData);
    // Normal exported as color: refused, typed.
    match normal.export_as(MapKind::Color) {
        Err(IlluminatorError::MapKindMismatch { expected, actual }) => {
            assert_eq!(expected, MapKind::Color);
            assert_eq!(actual, MapKind::Normal);
        }
        other => panic!("expected MapKindMismatch, got {other:?}"),
    }
    // Identity export succeeds and keeps the space label.
    let exported = normal.export_as(MapKind::Normal).unwrap();
    assert_eq!(exported.space, MapSpace::LinearData);
    assert_eq!(exported.pixels, normal.pixels);
    // Color declared as linear data: refused at construction.
    match RgbaMap::new(
        MapKind::Color,
        MapSpace::LinearData,
        1,
        1,
        vec![[0, 0, 0, 255]],
    ) {
        Err(IlluminatorError::SpaceMismatch {
            kind,
            expected,
            actual,
        }) => {
            assert_eq!(kind, MapKind::Color);
            assert_eq!(expected, MapSpace::Srgb);
            assert_eq!(actual, MapSpace::LinearData);
        }
        other => panic!("expected SpaceMismatch, got {other:?}"),
    }
    // Normal declared sRGB: refused too.
    assert!(matches!(
        RgbaMap::new(MapKind::Normal, MapSpace::Srgb, 1, 1, vec![[0, 0, 0, 255]]),
        Err(IlluminatorError::SpaceMismatch { .. })
    ));
    // Emissive export stores LINEAR values: painting sRGB 0.5 grey
    // at intensity 1 lands byte round(0.21404114*255) = 55, not 128.
    let mut layer = EmissiveLayer::new(3, 3).unwrap();
    paint_emissive(&mut layer, 1, 1, 1, [0.5, 0.5, 0.5], 1.0, 1.0, None).unwrap();
    let map = emissive_layer_to_map(&layer).unwrap();
    assert_eq!(map.kind, MapKind::Emissive);
    assert_eq!(map.space, MapSpace::LinearData);
    assert_eq!(
        map.pixels[(1 * 3 + 1) as usize],
        [55, 55, 55, 255],
        "linear byte for sRGB 0.5 paint"
    );
}

#[test]
fn typed_errors_for_bad_sizes_strengths_and_selections() {
    // Zero size.
    assert!(matches!(
        HeightField::new(0, 4, 0.0, false),
        Err(IlluminatorError::ZeroDimension {
            width: 0,
            height: 4
        })
    ));
    assert!(matches!(
        EmissiveLayer::new(3, 0),
        Err(IlluminatorError::ZeroDimension { .. })
    ));
    assert!(matches!(
        PixelMask::all(0, 0),
        Err(IlluminatorError::ZeroDimension { .. })
    ));
    // Data length mismatch.
    assert!(matches!(
        HeightField::from_data(2, 2, vec![0.0; 3], false),
        Err(IlluminatorError::SizeMismatch(_))
    ));
    assert!(matches!(
        height_from_rgba8(&vec![[0; 4]; 3], 2, 2, HeightSource::Luminance, false),
        Err(IlluminatorError::SizeMismatch(_))
    ));
    // Invalid strengths per kind.
    let mut field = HeightField::new(5, 5, 0.0, false).unwrap();
    for (kind, strength) in [
        (BrushKind::Raise, 0.0),
        (BrushKind::Raise, -1.0),
        (BrushKind::Raise, 9.0),
        (BrushKind::Raise, f32::NAN),
        (BrushKind::Smooth, 1.5),
        (BrushKind::Flatten, -0.1),
    ] {
        let err = apply_brush(
            &mut field,
            &BrushStroke {
                kind,
                center_x: 2,
                center_y: 2,
                radius: 2,
                strength,
                target_height: 0.0,
            },
            None,
        )
        .unwrap_err();
        assert!(
            matches!(err, IlluminatorError::InvalidStrength(s) if s == strength || (strength.is_nan() && s.is_nan())),
            "{kind:?} {strength}: {err:?}"
        );
    }
    // Invalid radius.
    assert!(matches!(
        apply_brush(
            &mut field,
            &BrushStroke {
                kind: BrushKind::Raise,
                center_x: 2,
                center_y: 2,
                radius: 0,
                strength: 1.0,
                target_height: 0.0
            },
            None
        ),
        Err(IlluminatorError::InvalidRadius(0))
    ));
    // Selection out of range (partially outside and fully outside).
    let bad = RectSelection {
        x: 4,
        y: 0,
        w: 2,
        h: 2,
    };
    assert!(matches!(
        bad.validate_in(5, 5),
        Err(IlluminatorError::SelectionOutOfRange { .. })
    ));
    assert!(matches!(
        apply_bevel(
            &mut field,
            &BevelSelection::Rect { rect: bad },
            BevelMode::Bevel,
            1,
            1.0,
            None
        ),
        Err(IlluminatorError::SelectionOutOfRange { .. })
    ));
    let empty = RectSelection {
        x: 0,
        y: 0,
        w: 0,
        h: 2,
    };
    assert!(matches!(
        empty.validate_in(5, 5),
        Err(IlluminatorError::SelectionOutOfRange { .. })
    ));
    // Mask size mismatch gates painting loudly.
    let small_mask = PixelMask::all(3, 3).unwrap();
    assert!(matches!(
        apply_brush(
            &mut field,
            &BrushStroke {
                kind: BrushKind::Raise,
                center_x: 2,
                center_y: 2,
                radius: 1,
                strength: 1.0,
                target_height: 0.0
            },
            Some(&small_mask)
        ),
        Err(IlluminatorError::SizeMismatch(_))
    ));
    // Non-finite normal strength.
    let p = NormalParams {
        strength: f32::INFINITY,
        ..Default::default()
    };
    assert!(matches!(
        height_to_normals(&field, &p),
        Err(IlluminatorError::InvalidStrength(_))
    ));
    // Emissive invalid intensity.
    let mut layer = EmissiveLayer::new(3, 3).unwrap();
    assert!(matches!(
        paint_emissive(&mut layer, 1, 1, 1, [1.0, 1.0, 1.0], 0.0, 1.0, None),
        Err(IlluminatorError::InvalidStrength(_))
    ));
    assert!(matches!(
        paint_emissive(&mut layer, 1, 1, 1, [1.0, 1.0, 1.0], 99.0, 1.0, None),
        Err(IlluminatorError::InvalidStrength(_))
    ));
}

#[test]
fn document_serde_roundtrip_and_mask_selection_commands() {
    let mut doc = IlluminatorDocument::new(8, 8, true).unwrap();
    let _ = apply_illuminator_command(
        &mut doc,
        &IlluminatorCommand::SetMask {
            mask: Some(
                PixelMask::from_rect(
                    8,
                    8,
                    &RectSelection {
                        x: 1,
                        y: 1,
                        w: 3,
                        h: 3,
                    },
                )
                .unwrap(),
            ),
            expected_revision: None,
        },
    )
    .unwrap();
    let _ = apply_illuminator_command(
        &mut doc,
        &IlluminatorCommand::SetSelection {
            selection: Some(RectSelection {
                x: 2,
                y: 2,
                w: 4,
                h: 4,
            }),
            expected_revision: None,
        },
    )
    .unwrap();
    let json = serde_json::to_string(&doc).unwrap();
    let back: IlluminatorDocument = serde_json::from_str(&json).unwrap();
    assert_eq!(back, doc);
    // Out-of-range selection command is typed and moves no revision.
    let rev = doc.revision;
    assert!(matches!(
        apply_illuminator_command(
            &mut doc,
            &IlluminatorCommand::SetSelection {
                selection: Some(RectSelection {
                    x: 6,
                    y: 6,
                    w: 4,
                    h: 4
                }),
                expected_revision: None
            }
        ),
        Err(IlluminatorError::SelectionOutOfRange { .. })
    ));
    assert_eq!(doc.revision, rev);
}

// ─────────────────────────────────────────────────────────────────────────
// TASK-774 — illuminated view: test light, Y axis, destination limit
// ─────────────────────────────────────────────────────────────────────────

/// Ridge fixture: greyscale columns rise to a crest then fall, so
/// the left slope faces left (normal x < 0) and the right slope
/// faces right (normal x > 0) at the same row.
fn ridge_color(w: u32, h: u32) -> Vec<[u8; 4]> {
    let mut px = Vec::with_capacity((w * h) as usize);
    for _y in 0..h {
        for x in 0..w {
            let v = if x <= w / 2 {
                (x * 255 / (w / 2).max(1)) as u8
            } else {
                ((w - 1 - x) * 255 / (w / 2).max(1)) as u8
            };
            px.push([v, v, v, 255]);
        }
    }
    px
}

#[test]
fn task774_moving_test_light_inverts_lit_side_and_mutates_nothing() {
    let (w, h) = (9u32, 3u32);
    let color = ridge_color(w, h);
    let generated =
        generate_illuminated_maps(&color, w, h, &NormalParams::default(), HeightSource::Luminance, false)
            .unwrap();
    // Uniform albedo: brightness differences come only from normals.
    let albedo = RgbaMap::new(
        MapKind::Color,
        MapSpace::Srgb,
        w,
        h,
        vec![[200, 200, 200, 255]; (w * h) as usize],
    )
    .unwrap();
    let before = generated.clone();
    // Document snapshot for the AC3 "hash" claim at model level:
    // serialized bytes + revision must be identical after shading.
    let mut doc = IlluminatorDocument::new(w, h, false).unwrap();
    doc.height = generated.height.clone();
    doc.emissive = EmissiveLayer::new(w, h).unwrap();
    let doc_bytes_before = serde_json::to_vec(&doc).unwrap();
    let revision_before = doc.revision;

    let at = |map: &RgbaMap, x: u32, y: u32| map.pixels[(y * w + x) as usize][0];
    // Slope normals face opposite ways (fixture sanity, OpenGL).
    assert!(generated.normal.pixels[1 * 9 + 2][0] < 128, "left slope faces left");
    assert!(generated.normal.pixels[1 * 9 + 6][0] > 128, "right slope faces right");

    let from_left =
        TestLight::new([-0.8, 0.0, 0.6], [1.0, 1.0, 1.0], 0.05, 1.0).unwrap();
    let lit_left = shade_maps(&albedo, &generated.normal, &generated.emissive, &from_left).unwrap();
    assert!(
        at(&lit_left, 2, 1) > at(&lit_left, 6, 1),
        "light from the left lights the left slope: {} vs {}",
        at(&lit_left, 2, 1),
        at(&lit_left, 6, 1)
    );

    let from_right =
        TestLight::new([0.8, 0.0, 0.6], [1.0, 1.0, 1.0], 0.05, 1.0).unwrap();
    let lit_right =
        shade_maps(&albedo, &generated.normal, &generated.emissive, &from_right).unwrap();
    assert!(
        at(&lit_right, 6, 1) > at(&lit_right, 2, 1),
        "light from the right inverts the lit side: {} vs {}",
        at(&lit_right, 6, 1),
        at(&lit_right, 2, 1)
    );

    // The test light is not document state: nothing moved.
    assert_eq!(generated, before);
    assert_eq!(doc.revision, revision_before);
    assert_eq!(serde_json::to_vec(&doc).unwrap(), doc_bytes_before);
}

#[test]
fn task774_vertical_axis_growth_downward_encodes_green_above_128() {
    // Heights grow toward +y (downward, PNG row order).
    let field_rows: Vec<f32> = (0..5).flat_map(|y| vec![y as f32 * 0.25; 3]).collect();
    let field = HeightField::from_data(3, 5, field_rows, false).unwrap();
    let normal = height_to_normal_map(&field, &NormalParams::default()).unwrap();
    let mid = normal.pixels[2 * 3 + 1];
    assert!(mid[1] > 128, "OpenGL +gy: G must exceed 128 downward-growing slope, got {mid:?}");

    // Same claim through the shared generation service.
    let mut px = Vec::new();
    for y in 0..5u32 {
        for _x in 0..3u32 {
            let v = (y * 64) as u8;
            px.push([v, v, v, 255]);
        }
    }
    let generated = generate_illuminated_maps(
        &px,
        3,
        5,
        &NormalParams::default(),
        HeightSource::Luminance,
        false,
    )
    .unwrap();
    assert!(generated.normal.pixels[2 * 3 + 1][1] > 128);
    assert!(
        ILLUMINATION_Y_AXIS_NOTE.contains("y crece hacia abajo")
            && ILLUMINATION_Y_AXIS_NOTE.contains("G>128"),
        "declared axis note: {ILLUMINATION_Y_AXIS_NOTE}"
    );
}

#[test]
fn task774_destination_without_material_is_typed_limit() {
    let err = require_destination_material("hero-entity", false).unwrap_err();
    assert!(
        matches!(
            err,
            IlluminatorError::DestinationWithoutMaterial { ref destination } if destination == "hero-entity"
        ),
        "got {err:?}"
    );
    assert!(err.to_string().contains("has no material"), "{err}");
    assert!(require_destination_material("hero-entity", true).is_ok());
}

#[test]
fn task774_test_light_validation_and_shade_kind_discipline() {
    assert!(matches!(
        TestLight::new([0.0, 0.0, 0.0], [1.0; 3], 0.1, 1.0),
        Err(IlluminatorError::InvalidArgument(_))
    ));
    assert!(matches!(
        TestLight::new([f32::NAN, 0.0, 1.0], [1.0; 3], 0.1, 1.0),
        Err(IlluminatorError::InvalidArgument(_))
    ));
    // Outside the unit disc: scaled back onto it, still unit length.
    let dir = TestLight::direction_from_xy(3.0, 4.0).unwrap();
    let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    assert!(near(len, 1.0), "unit: {dir:?}");
    assert!(near(dir[0], 0.6) && near(dir[1], 0.8) && near(dir[2], 0.0), "{dir:?}");
    assert!(TestLight::direction_from_xy(f32::INFINITY, 0.0).is_err());

    // Cross-kind shading is refused typed, never silently shaded.
    let color = ridge_color(3, 3);
    let generated = generate_illuminated_maps(
        &color,
        3,
        3,
        &NormalParams::default(),
        HeightSource::Luminance,
        false,
    )
    .unwrap();
    let err = shade_maps(
        &generated.normal,
        &generated.normal,
        &generated.emissive,
        &TestLight::straight_on(),
    )
    .unwrap_err();
    assert!(matches!(err, IlluminatorError::MapKindMismatch { .. }), "got {err:?}");
}
