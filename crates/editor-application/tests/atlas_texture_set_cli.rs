//! TASK-221 (C15) — texture-set batch CLI focal suite.
//!
//! Asserts at the pixel level: (1) color/normal/emissive sheets are
//! composed from ONE shared plan — rects identical per frame id in
//! every map even with alpha trim AND forced Cw90 rotation, and the
//! de-rotated crop of every map equals that map's source crop;
//! (2) bitmap mode interlocks complementary L-frames with zero
//! opaque overlap and transparent regions untouched, per map;
//! (3) misaligned map directories fail loudly; (4) the splitter
//! roundtrip recomposes the original image pixel-exactly; (5) the
//! `atlas-pack-set` / `atlas-split` scene-CLI dispatch envelopes;
//! (6) declared memory limits reject the set before composition.

use std::path::{Path, PathBuf};

use editor_application::atlas_cli::{
    AtlasCliError, TextureSetPackPlanKind, pack_texture_set_directory, rotate_crop,
    split_image_file,
};
use editor_bevy::operation_log::ProcessorApply;
use editor_model::atlas::{PackAlgorithm, PackOptions};
use editor_model::composition::QuarterTurn;
use editor_model::ids::StableId;
use editor_model::texture_set::{
    BitmapSetPlan, MapKind, SplitSpec, TextureSetError, TextureSetLimits, TextureSetPlan,
};
use image::{GenericImageView, Rgba, RgbaImage};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "atlas-set-cli-test-{}-{tag}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).expect("temp dir creates");
    dir
}

fn pattern(seed: u32, x: u32, y: u32) -> Rgba<u8> {
    Rgba([
        ((x * 7 + seed * 31) % 256) as u8,
        ((y * 11 + seed * 17) % 256) as u8,
        (((x + y) * 3 + seed * 13) % 256) as u8,
        255,
    ])
}

/// Image with opaque patterned content in `(ox, oy, cw, ch)` and a
/// fully transparent margin elsewhere (alpha-trim fixture).
fn write_content_png(path: &Path, w: u32, h: u32, ox: u32, oy: u32, cw: u32, ch: u32, seed: u32) {
    let mut img = RgbaImage::new(w, h);
    for y in oy..oy + ch {
        for x in ox..ox + cw {
            img.put_pixel(x, y, pattern(seed, x, y));
        }
    }
    img.save(path).expect("png writes");
}

fn write_shape_png(path: &Path, w: u32, h: u32, seed: u32, opaque: impl Fn(u32, u32) -> bool) {
    let mut img = RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            if opaque(x, y) {
                img.put_pixel(x, y, pattern(seed, x, y));
            }
        }
    }
    img.save(path).expect("png writes");
}

fn map_dirs(root: &Path) -> Vec<(MapKind, PathBuf)> {
    vec![
        (MapKind::Color, root.join("color")),
        (MapKind::Normal, root.join("normal")),
        (MapKind::Emissive, root.join("emissive")),
    ]
}

/// Write one fixture frame into every map dir with a per-map seed.
/// Returns nothing; geometry identical per map by construction.
fn write_frame_all_maps(
    root: &Path,
    stem: &str,
    w: u32,
    h: u32,
    ox: u32,
    oy: u32,
    cw: u32,
    ch: u32,
) {
    for (idx, (kind, dir)) in map_dirs(root).iter().enumerate() {
        std::fs::create_dir_all(dir).unwrap();
        write_content_png(
            &dir.join(format!("{stem}.png")),
            w,
            h,
            ox,
            oy,
            cw,
            ch,
            10 + idx as u32 * 7,
        );
        let _ = kind;
    }
}

#[test]
fn set_pack_aligns_three_maps_with_trim_and_forced_rotation() {
    let root = temp_dir("align");
    let set_root = root.join("set");
    // Wide frame: 48x24 image, content 40x16 after a 4px margin.
    write_frame_all_maps(&set_root, "hero_wide", 48, 24, 4, 4, 40, 16);
    write_frame_all_maps(&set_root, "tile", 20, 20, 2, 2, 16, 16);

    let options = PackOptions {
        algorithm: PackAlgorithm::MaxRects,
        max_width: 24,
        max_height: 96,
        padding: 2,
        ..PackOptions::default()
    };
    let out = root.join("out");
    let outcome = pack_texture_set_directory(
        &map_dirs(&set_root),
        &out,
        "hero-set",
        &options,
        &TextureSetLimits::default(),
        &[],
        true,
    )
    .expect("set packs");
    let packed = match &outcome.plan {
        TextureSetPackPlanKind::Rect(p) => p.clone(),
        other => panic!("expected rect plan, got {}", other.slug()),
    };
    assert_eq!(
        packed.maps,
        vec![MapKind::Color, MapKind::Normal, MapKind::Emissive]
    );
    packed.validate().expect("set plan validates");
    let on_disk: TextureSetPlan =
        serde_json::from_slice(&std::fs::read(&outcome.plan_path).unwrap()).expect("plan parses");
    assert_eq!(on_disk, packed);

    // Trim + rotation really active: hero_wide inflated 44x20 cannot
    // fit a 24px-wide bin unrotated, so it must be stored Cw90.
    let hero = packed.frame_for(&StableId::new("hero_wide")).unwrap();
    assert_eq!(hero.rotation, QuarterTurn::Cw90, "rotation forced active");
    assert_eq!((hero.atlas_rect.w, hero.atlas_rect.h), (16, 40));
    assert_eq!(
        (hero.trim_size.w, hero.trim_size.h),
        (40.0, 16.0),
        "trim applied"
    );

    // One sheet-keyed plan drives every map: for EVERY canonical
    // frame and EVERY map, the sheet crop at the shared rect,
    // de-rotated, equals that map's source trim crop exactly.
    let maps = map_dirs(&set_root);
    let mut sheet_dims: Vec<(u32, u32)> = Vec::new();
    for (kind, dir) in &maps {
        for frame in packed.plan.frames.iter().filter(|f| f.is_canonical()) {
            let sheet_path = &outcome.sheet_paths[kind][frame.atlas_index as usize];
            let sheet_img = image::open(sheet_path).expect("sheet opens").to_rgba8();
            let sheet = packed.plan.sheet_for(frame).unwrap();
            assert_eq!(sheet_img.dimensions(), (sheet.width, sheet.height));
            if kind == &MapKind::Color {
                // recorded once per frame below by first map only
            }
            let r = frame.atlas_rect;
            let cropped = image::imageops::crop_imm(&sheet_img, r.x, r.y, r.w, r.h).to_image();
            let unrotated = rotate_crop(&cropped, frame.rotation.inverse());
            let src = image::open(dir.join(format!("{}.png", frame.id)))
                .expect("source opens")
                .to_rgba8();
            let expected = image::imageops::crop_imm(
                &src,
                frame.trim_offset.x as u32,
                frame.trim_offset.y as u32,
                frame.trim_size.w as u32,
                frame.trim_size.h as u32,
            )
            .to_image();
            assert_eq!(
                unrotated.as_raw(),
                expected.as_raw(),
                "map {} frame {} must reconstruct exactly at the shared rect",
                kind.slug(),
                frame.id
            );
        }
        let first_sheet = &outcome.sheet_paths[kind][0];
        sheet_dims.push(image::open(first_sheet).unwrap().dimensions());
    }
    assert!(
        sheet_dims.windows(2).all(|w| w[0] == w[1]),
        "sheet geometry identical across maps: {sheet_dims:?}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn set_pack_bitmap_interlocks_and_preserves_opaque_pixels_per_map() {
    let root = temp_dir("bitmap");
    let set_root = root.join("set");
    // Complementary L shapes (16x16, touching every edge so alpha
    // trim is the full frame in every map).
    for (idx, (_, dir)) in map_dirs(&set_root).iter().enumerate() {
        std::fs::create_dir_all(dir).unwrap();
        let seed = 20 + idx as u32 * 7;
        write_shape_png(&dir.join("a_left.png"), 16, 16, seed, |x, y| {
            x == 0 || y == 15
        });
        write_shape_png(&dir.join("b_right.png"), 16, 16, seed, |x, y| {
            x == 15 || y == 0
        });
    }
    let options = PackOptions {
        algorithm: PackAlgorithm::BitmapOccupancy,
        max_width: 32,
        max_height: 32,
        padding: 0,
        ..PackOptions::default()
    };
    let out = root.join("out");
    let outcome = pack_texture_set_directory(
        &map_dirs(&set_root),
        &out,
        "bitmap-set",
        &options,
        &TextureSetLimits::default(),
        &[],
        true,
    )
    .expect("bitmap set packs");
    let plan = match &outcome.plan {
        TextureSetPackPlanKind::Bitmap(p) => p.clone(),
        other => panic!("expected bitmap plan, got {}", other.slug()),
    };
    let on_disk: BitmapSetPlan =
        serde_json::from_slice(&std::fs::read(&outcome.plan_path).unwrap()).expect("plan parses");
    assert_eq!(on_disk, plan);
    let pa = plan.placement_for(&StableId::new("a_left")).unwrap();
    let pb = plan.placement_for(&StableId::new("b_right")).unwrap();
    assert_eq!(pa.sheet_index, pb.sheet_index);
    assert_eq!(
        (pa.x, pa.y, pb.x, pb.y),
        (0, 0, 1, 0),
        "interlocked origins"
    );
    let overlap =
        pa.x < pb.x + pb.w && pb.x < pa.x + pa.w && pa.y < pb.y + pb.h && pb.y < pa.y + pa.h;
    assert!(overlap, "bounding rects overlap (interlock)");

    // Per map: opaque pixels land exactly; transparent pixels of the
    // authority mask stay untouched (alpha 0) even inside the other
    // frame's rect.
    for (kind, dir) in map_dirs(&set_root) {
        let sheet_img = image::open(&outcome.sheet_paths[&kind][0])
            .expect("sheet opens")
            .to_rgba8();
        for p in plan.placements.iter().filter(|p| p.is_canonical()) {
            let src = image::open(dir.join(format!("{}.png", p.id)))
                .expect("source opens")
                .to_rgba8();
            // No rotation in this fixture (placements are None), so
            // sheet(x) must equal source(x) on opaque pixels.
            assert_eq!(p.rotation, QuarterTurn::None);
            for y in 0..p.h {
                for x in 0..p.w {
                    let sx = p.x + x;
                    let sy = p.y + y;
                    let src_px = src.get_pixel(x, y);
                    let sheet_px = sheet_img.get_pixel(sx, sy);
                    if src_px[3] > 0 {
                        assert_eq!(
                            sheet_px,
                            src_px,
                            "map {} frame {} opaque px at {x},{y}",
                            kind.slug(),
                            p.id
                        );
                    }
                }
            }
        }
        // The corner neither L claims stays transparent in every map.
        assert_eq!(
            sheet_img.get_pixel(8, 8)[3],
            0,
            "map {} untouched corner",
            kind.slug()
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn set_pack_misaligned_maps_and_limits_fail_loudly() {
    let root = temp_dir("mismatch");
    let set_root = root.join("set");
    write_frame_all_maps(&set_root, "hero", 16, 16, 2, 2, 12, 12);
    write_frame_all_maps(&set_root, "tile", 8, 8, 1, 1, 6, 6);
    // Emissive loses one frame: stem sets differ (dir non-empty).
    std::fs::remove_file(set_root.join("emissive").join("tile.png")).unwrap();
    let err = pack_texture_set_directory(
        &map_dirs(&set_root),
        &root.join("out"),
        "s",
        &PackOptions::default(),
        &TextureSetLimits::default(),
        &[],
        true,
    )
    .expect_err("misaligned maps must fail");
    assert!(matches!(err, AtlasCliError::SetMismatch(_)), "got {err:?}");

    // Restore alignment, then exceed the declared byte cap.
    write_frame_all_maps(&set_root, "hero", 16, 16, 2, 2, 12, 12);
    write_frame_all_maps(&set_root, "tile", 8, 8, 1, 1, 6, 6);
    let err = pack_texture_set_directory(
        &map_dirs(&set_root),
        &root.join("out2"),
        "s",
        &PackOptions::default(),
        &TextureSetLimits {
            max_px_per_sheet: None,
            max_bytes_per_set: Some(1),
        },
        &[],
        true,
    )
    .expect_err("over-cap set must fail");
    assert!(
        matches!(
            err,
            AtlasCliError::TextureSet(TextureSetError::SetTooLarge { .. })
        ),
        "got {err:?}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn splitter_roundtrip_recomposes_the_original_image() {
    let root = temp_dir("split");
    let big = root.join("big_sheet.png");
    write_content_png(&big, 25, 17, 0, 0, 25, 17, 99);
    let cells_dir = root.join("cells");
    let outcomes = split_image_file(
        &big,
        &cells_dir,
        &SplitSpec::Grid { cols: 3, rows: 2 },
        None,
    )
    .expect("split succeeds");
    assert_eq!(outcomes.len(), 6);
    let ids: Vec<String> = outcomes.iter().map(|o| o.cell.id.to_string()).collect();
    assert_eq!(
        ids,
        [
            "big_sheet_0_0",
            "big_sheet_0_1",
            "big_sheet_0_2",
            "big_sheet_1_0",
            "big_sheet_1_1",
            "big_sheet_1_2"
        ],
        "row-major stable ids"
    );
    // Recompose from the returned geometry only (independent path).
    let original = image::open(&big).unwrap().to_rgba8();
    let mut canvas = RgbaImage::new(25, 17);
    for outcome in &outcomes {
        assert!(outcome.path.is_file());
        let cell_img = image::open(&outcome.path).unwrap().to_rgba8();
        assert_eq!(
            cell_img.dimensions(),
            (outcome.cell.rect.w, outcome.cell.rect.h)
        );
        image::imageops::overlay(
            &mut canvas,
            &cell_img,
            outcome.cell.rect.x as i64,
            outcome.cell.rect.y as i64,
        );
    }
    assert_eq!(
        canvas.as_raw(),
        original.as_raw(),
        "recomposition is pixel-exact"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn scene_cli_dispatches_atlas_pack_set_and_atlas_split() {
    let root = temp_dir("dispatch");
    let set_root = root.join("set");
    write_frame_all_maps(&set_root, "hero", 32, 16, 4, 4, 24, 8);
    let out = root.join("out");
    let ok = editor_application::scene_cli::execute(
        vec![
            "atlas-pack-set".to_string(),
            "--set-dir".to_string(),
            set_root.display().to_string(),
            "--output-dir".to_string(),
            out.display().to_string(),
            "--padding".to_string(),
            "2".to_string(),
            "--variant".to_string(),
            "1x:1".to_string(),
            "--variant".to_string(),
            "0.5x:0.5".to_string(),
        ],
        ProcessorApply,
    );
    assert_eq!(ok.exit_code, 0, "stderr: {}", ok.stderr);
    let envelope: serde_json::Value = serde_json::from_str(&ok.stdout).expect("envelope parses");
    assert_eq!(envelope["ok"], true);
    assert_eq!(envelope["command"], "atlas-pack-set");
    assert_eq!(envelope["kind"], "rect");
    assert_eq!(envelope["frames"], 2, "1 logical frame × 2 variants");
    assert!(out.join("plan.json").is_file());
    assert!(out.join("color").join("atlas_0.png").is_file());
    assert!(out.join("normal").join("atlas_0.png").is_file());
    assert!(out.join("emissive").join("atlas_0.png").is_file());

    // Splitter dispatch on the hero source itself.
    let split_out = root.join("cells");
    let ok = editor_application::scene_cli::execute(
        vec![
            "atlas-split".to_string(),
            "--input-file".to_string(),
            set_root
                .join("color")
                .join("hero.png")
                .display()
                .to_string(),
            "--output-dir".to_string(),
            split_out.display().to_string(),
            "--tile-width".to_string(),
            "16".to_string(),
            "--tile-height".to_string(),
            "16".to_string(),
        ],
        ProcessorApply,
    );
    assert_eq!(ok.exit_code, 0, "stderr: {}", ok.stderr);
    let envelope: serde_json::Value = serde_json::from_str(&ok.stdout).expect("envelope parses");
    assert_eq!(envelope["command"], "atlas-split");
    assert_eq!(envelope["count"], 2, "32x16 at 16px tiles = 2 cells");
    assert!(split_out.join("hero_0_0.png").is_file());
    assert!(split_out.join("hero_0_1.png").is_file());

    // Missing map source is a loud exit-5, never a partial pack.
    let bad = editor_application::scene_cli::execute(
        vec![
            "atlas-pack-set".to_string(),
            "--output-dir".to_string(),
            root.join("nowhere").display().to_string(),
        ],
        ProcessorApply,
    );
    assert_eq!(bad.exit_code, 5, "stderr: {}", bad.stderr);
    let _ = std::fs::remove_dir_all(&root);
}

/// TASK-394 characterization: exact rejection messages/exits for
/// the `atlas-pack-set`/`atlas-split` argument decoding, pinned
/// before that decoding moves from `scene_cli` to `atlas_cli`.
#[test]
fn scene_cli_atlas_arg_decoding_rejections_are_exact() {
    let root = temp_dir("arg-decode");
    let set_root = root.join("set");
    write_frame_all_maps(&set_root, "hero", 32, 16, 4, 4, 24, 8);
    let out = root.join("out");
    let empty_set = root.join("empty-set");
    std::fs::create_dir_all(&empty_set).unwrap();

    let run = |args: Vec<String>| editor_application::scene_cli::execute(args, ProcessorApply);
    let pack_set = |extra: &[&str]| {
        let mut args = vec![
            "atlas-pack-set".to_string(),
            "--output-dir".to_string(),
            out.display().to_string(),
        ];
        args.extend(extra.iter().map(|s| s.to_string()));
        run(args)
    };
    let split = |extra: &[&str]| {
        let mut args = vec![
            "atlas-split".to_string(),
            "--input-file".to_string(),
            set_root
                .join("color")
                .join("hero.png")
                .display()
                .to_string(),
            "--output-dir".to_string(),
            root.join("cells").display().to_string(),
        ];
        args.extend(extra.iter().map(|s| s.to_string()));
        run(args)
    };
    let assert_rejected =
        |result: editor_application::scene_cli::ExecResult, command: &str, message: &str| {
            assert_eq!(result.exit_code, 5, "stderr: {}", result.stderr);
            let err_env: serde_json::Value =
                serde_json::from_str(&result.stderr).expect("error parses");
            assert_eq!(err_env["ok"], false);
            assert_eq!(err_env["command"], command);
            assert_eq!(err_env["error"]["code"], "invalid_input");
            assert_eq!(err_env["error"]["message"], message);
        };

    assert_rejected(
        pack_set(&[
            "--set-dir",
            &set_root.display().to_string(),
            "--algorithm",
            "bogus",
        ]),
        "atlas-pack-set",
        "--algorithm must be maxrects, grid or bitmap, got \"bogus\"",
    );
    assert_rejected(
        pack_set(&["--map", "color"]),
        "atlas-pack-set",
        "--map must be <slug>=<path>, got \"color\"",
    );
    assert_rejected(
        pack_set(&["--map", "bogus=/tmp/x"]),
        "atlas-pack-set",
        "unknown map slug \"bogus\"",
    );
    assert_rejected(
        pack_set(&["--set-dir", &empty_set.display().to_string()]),
        "atlas-pack-set",
        &format!(
            "no map directories (color/normal/emissive/custom_<name>) under {}",
            empty_set.display()
        ),
    );
    assert_rejected(
        pack_set(&[
            "--set-dir",
            &set_root.display().to_string(),
            "--variant",
            "1x",
        ]),
        "atlas-pack-set",
        "--variant must be <name>:<scale>, got \"1x\"",
    );
    assert_rejected(
        pack_set(&[
            "--set-dir",
            &set_root.display().to_string(),
            "--variant",
            "1x:abc",
        ]),
        "atlas-pack-set",
        "--variant scale must be a number, got \"1x:abc\"",
    );
    assert_rejected(
        split(&["--cols", "2"]),
        "atlas-split",
        "--cols and --rows must be given together",
    );
    assert_rejected(
        split(&["--tile-width", "16"]),
        "atlas-split",
        "--tile-width and --tile-height must be given together",
    );
    assert_rejected(
        split(&[]),
        "atlas-split",
        "either --cols/--rows or --tile-width/--tile-height is required",
    );
    let _ = std::fs::remove_dir_all(&root);
}
