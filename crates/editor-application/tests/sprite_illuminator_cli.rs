//! TASK-224 (C18) — Sprite Illuminator batch CLI focal suite.
//!
//! Asserts at the pixel level: (1) generated normal sheets pack
//! under the ONE shared C15 plan — identical rects per frame id in
//! color/normal/emissive even with alpha trim AND forced Cw90
//! rotation, and the de-rotated normal crop equals an independently
//! recomputed expected normal image (model conversion over the
//! colour source crop); (2) generated emissive is black where no
//! layer was supplied, and a supplied emissive directory must
//! align (stem + dimensions) or fail loudly; (3) the
//! `illuminator-pack-set` scene-CLI dispatch envelope.

use std::path::{Path, PathBuf};

use editor_application::atlas_cli::{
    AtlasCliError, IlluminatorBatchOptions, pack_illuminated_set_directory, rotate_crop,
};
use editor_bevy::operation_log::ProcessorApply;
use editor_model::atlas::PackOptions;
use editor_model::composition::QuarterTurn;
use editor_model::ids::StableId;
use editor_model::sprite_illuminator::{
    HeightSource, NormalParams, height_from_rgba8, height_to_normal_map,
};
use editor_model::texture_set::{MapKind, TextureSetLimits};
use image::{GenericImageView, Rgba, RgbaImage};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "illuminator-cli-test-{}-{tag}-{}",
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

/// Independently recompute the expected generated normal image for
/// a colour source (same declared defaults the CLI batch uses:
/// luminance×alpha seeding, Sobel, OpenGL, strength 2, no tile).
fn expected_normal_image(color: &RgbaImage) -> RgbaImage {
    let (w, h) = color.dimensions();
    let px: Vec<[u8; 4]> = color.pixels().map(|p| p.0).collect();
    let field = height_from_rgba8(&px, w, h, HeightSource::LuminanceTimesAlpha, false).unwrap();
    let map = height_to_normal_map(&field, &NormalParams::default()).unwrap();
    RgbaImage::from_raw(w, h, map.pixels.iter().flatten().copied().collect()).unwrap()
}

#[test]
fn illuminator_batch_aligns_generated_maps_with_trim_and_rotation() {
    let root = temp_dir("align");
    let color_dir = root.join("color");
    std::fs::create_dir_all(&color_dir).unwrap();
    // Wide frame: 48x24 image, content 40x16 after a 4px margin.
    write_content_png(&color_dir.join("hero_wide.png"), 48, 24, 4, 4, 40, 16, 10);
    write_content_png(&color_dir.join("tile.png"), 20, 20, 2, 2, 16, 16, 17);

    let options = PackOptions {
        max_width: 24,
        max_height: 96,
        padding: 2,
        ..PackOptions::default()
    };
    let out = root.join("out");
    let outcome = pack_illuminated_set_directory(
        &color_dir,
        None,
        &out,
        "hero-set",
        &options,
        &TextureSetLimits::default(),
        &[],
        true,
        &IlluminatorBatchOptions::default(),
    )
    .expect("illuminated set packs");
    assert_eq!(
        outcome.plan.maps,
        vec![MapKind::Color, MapKind::Normal, MapKind::Emissive]
    );
    outcome.plan.validate().expect("set plan validates");
    let hero = outcome.plan.frame_for(&StableId::new("hero_wide")).unwrap();
    assert_eq!(hero.rotation, QuarterTurn::Cw90, "rotation forced active");
    assert_eq!(
        (hero.trim_size.w, hero.trim_size.h),
        (40.0, 16.0),
        "trim applied"
    );

    // ONE plan drives every map: for every canonical frame, the
    // sheet crop at the shared rect, de-rotated, equals that map's
    // independently computed source crop.
    let mut sheet_dims: Vec<(u32, u32)> = Vec::new();
    for kind in [MapKind::Color, MapKind::Normal, MapKind::Emissive] {
        for frame in outcome.plan.plan.frames.iter().filter(|f| f.is_canonical()) {
            let sheet_path = &outcome.sheet_paths[&kind][frame.atlas_index as usize];
            let sheet_img = image::open(sheet_path).expect("sheet opens").to_rgba8();
            let r = frame.atlas_rect;
            let cropped = image::imageops::crop_imm(&sheet_img, r.x, r.y, r.w, r.h).to_image();
            let unrotated = rotate_crop(&cropped, frame.rotation.inverse());
            let src_color = image::open(color_dir.join(format!("{}.png", frame.id)))
                .expect("colour source opens")
                .to_rgba8();
            let expected_full = match kind {
                MapKind::Color => src_color.clone(),
                MapKind::Normal => expected_normal_image(&src_color),
                MapKind::Emissive => RgbaImage::new(src_color.width(), src_color.height()),
                MapKind::Custom(_) => unreachable!(),
            };
            let expected = image::imageops::crop_imm(
                &expected_full,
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
        sheet_dims.push(
            image::open(&outcome.sheet_paths[&kind][0])
                .unwrap()
                .dimensions(),
        );
    }
    assert!(
        sheet_dims.windows(2).all(|w| w[0] == w[1]),
        "sheet geometry identical across maps: {sheet_dims:?}"
    );
    // Staging directory must not leak into the output.
    assert!(
        !out.join(".illuminator-staging").exists(),
        "staging cleaned up"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn illuminator_batch_supplied_emissive_must_align() {
    let root = temp_dir("emissive");
    let color_dir = root.join("color");
    let emissive_dir = root.join("emissive");
    std::fs::create_dir_all(&color_dir).unwrap();
    std::fs::create_dir_all(&emissive_dir).unwrap();
    write_content_png(&color_dir.join("hero.png"), 16, 16, 0, 0, 16, 16, 3);
    write_content_png(&emissive_dir.join("hero.png"), 16, 16, 0, 0, 16, 16, 4);
    let out = root.join("out");
    let outcome = pack_illuminated_set_directory(
        &color_dir,
        Some(&emissive_dir),
        &out,
        "s",
        &PackOptions::default(),
        &TextureSetLimits::default(),
        &[],
        true,
        &IlluminatorBatchOptions::default(),
    )
    .expect("aligned supplied emissive packs");
    assert_eq!(outcome.plan.plan.frames.len(), 1);

    // Wrong emissive dimensions fail loudly (no partial pack).
    write_content_png(&emissive_dir.join("hero.png"), 8, 8, 0, 0, 8, 8, 4);
    let err = pack_illuminated_set_directory(
        &color_dir,
        Some(&emissive_dir),
        &root.join("out2"),
        "s",
        &PackOptions::default(),
        &TextureSetLimits::default(),
        &[],
        true,
        &IlluminatorBatchOptions::default(),
    )
    .expect_err("misaligned emissive must fail");
    assert!(matches!(err, AtlasCliError::SetMismatch(_)), "got {err:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn scene_cli_dispatches_illuminator_pack_set() {
    let root = temp_dir("dispatch");
    let color_dir = root.join("color");
    std::fs::create_dir_all(&color_dir).unwrap();
    write_content_png(&color_dir.join("hero.png"), 32, 16, 4, 4, 24, 8, 5);
    let out = root.join("out");
    let ok = editor_application::scene_cli::execute(
        vec![
            "illuminator-pack-set".to_string(),
            "--color-dir".to_string(),
            color_dir.display().to_string(),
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
    assert_eq!(envelope["command"], "illuminator-pack-set");
    assert_eq!(envelope["frames"], 2, "1 logical frame × 2 variants");
    assert_eq!(envelope["map_spaces"]["normal"], "linear-data");
    assert_eq!(envelope["map_spaces"]["color"], "srgb");
    assert!(out.join("plan.json").is_file());
    assert!(out.join("color").join("atlas_0.png").is_file());
    assert!(out.join("normal").join("atlas_0.png").is_file());
    assert!(out.join("emissive").join("atlas_0.png").is_file());
    assert!(!out.join(".illuminator-staging").exists());

    // Invalid strength is a loud non-zero exit, never a pack.
    let bad = editor_application::scene_cli::execute(
        vec![
            "illuminator-pack-set".to_string(),
            "--color-dir".to_string(),
            color_dir.display().to_string(),
            "--output-dir".to_string(),
            root.join("nowhere2").display().to_string(),
            "--normal-strength".to_string(),
            "-1".to_string(),
        ],
        ProcessorApply,
    );
    assert_ne!(
        bad.exit_code, 0,
        "negative strength must fail: {}",
        bad.stdout
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// TASK-394 characterization: exact illuminator decoding
/// rejections (including `bitmap` being refused here, unlike
/// `atlas-pack-set`), pinned before the decoding moves to
/// `atlas_cli`.
#[test]
fn scene_cli_illuminator_arg_decoding_rejections_are_exact() {
    let root = temp_dir("arg-decode");
    let color_dir = root.join("color");
    let out = root.join("out");

    let run = |extra: &[&str]| {
        let mut args = vec![
            "illuminator-pack-set".to_string(),
            "--color-dir".to_string(),
            color_dir.display().to_string(),
            "--output-dir".to_string(),
            out.display().to_string(),
        ];
        args.extend(extra.iter().map(|s| s.to_string()));
        editor_application::scene_cli::execute(args, ProcessorApply)
    };
    let assert_rejected = |result: editor_application::scene_cli::ExecResult, message: &str| {
        assert_eq!(result.exit_code, 5, "stderr: {}", result.stderr);
        let err_env: serde_json::Value =
            serde_json::from_str(&result.stderr).expect("error parses");
        assert_eq!(err_env["ok"], false);
        assert_eq!(err_env["command"], "illuminator-pack-set");
        assert_eq!(err_env["error"]["code"], "invalid_input");
        assert_eq!(err_env["error"]["message"], message);
    };

    assert_rejected(
        run(&["--algorithm", "bitmap"]),
        "--algorithm must be maxrects or grid, got \"bitmap\"",
    );
    assert_rejected(
        run(&["--gradient", "bogus"]),
        "--gradient must be sobel or central, got \"bogus\"",
    );
    assert_rejected(
        run(&["--convention", "bogus"]),
        "--convention must be opengl or directx, got \"bogus\"",
    );
    assert_rejected(
        run(&["--height-source", "bogus"]),
        "--height-source must be luminance, alpha or luminance_times_alpha, got \"bogus\"",
    );
    let _ = std::fs::remove_dir_all(&root);
}
