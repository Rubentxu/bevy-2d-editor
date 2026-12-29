//! TASK-220 (C14) — batch atlas CLI focal test.
//!
//! Generates a temp directory of PNGs with known pixel patterns,
//! runs the native batch packer (library + `execute` dispatch), and
//! asserts: plan JSON on disk validates, sheet PNGs match plan
//! sizes, per-frame pixel reconstruction is exact (including
//! de-rotation), extrusion replicates frame edges into the padding
//! ring, byte-identical inputs dedup onto one rect, and failures
//! (empty dir, corrupt PNG, bad flags) are loud errors.

use std::path::{Path, PathBuf};

use editor_application::atlas_cli::{pack_directory, rotate_crop};
use editor_bevy::operation_log::ProcessorApply;
use editor_model::atlas::{AtlasPlan, PackOptions};
use editor_model::composition::QuarterTurn;
use editor_model::ids::StableId;
use image::{Rgba, RgbaImage};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "atlas-cli-test-{}-{tag}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).expect("temp dir creates");
    dir
}

/// Solid RGBA PNG with a transparent margin (for alpha trim) and a
/// deterministic per-pixel pattern inside the content rect.
fn patterned_png(path: &Path, size: u32, margin: u32, seed: u32) {
    patterned_png_rect(
        path,
        size,
        size,
        margin,
        margin,
        size - 2 * margin,
        size - 2 * margin,
        seed,
    );
}

fn patterned_png_rect(path: &Path, w: u32, h: u32, ox: u32, oy: u32, cw: u32, ch: u32, seed: u32) {
    let mut img = RgbaImage::new(w, h);
    for y in oy..oy + ch {
        for x in ox..ox + cw {
            let r = ((x * 7 + seed * 31) % 256) as u8;
            let g = ((y * 11 + seed * 17) % 256) as u8;
            let b = (((x + y) * 3 + seed) % 256) as u8;
            img.put_pixel(x, y, Rgba([r, g, b, 255]));
        }
    }
    img.save(path).expect("png writes");
}

#[test]
fn batch_pack_reconstructs_pixels_exactly_with_extrusion() {
    let root = temp_dir("reconstruct");
    let input = root.join("in");
    let output = root.join("out");
    std::fs::create_dir_all(&input).unwrap();
    patterned_png(&input.join("hero.png"), 40, 6, 1);
    patterned_png(&input.join("wide.png"), 48, 4, 2);
    patterned_png(&input.join("small.png"), 20, 2, 3);
    // Byte-identical copy under another name: must dedup.
    std::fs::copy(input.join("small.png"), input.join("small_copy.png")).unwrap();

    let options = PackOptions {
        max_width: 128,
        max_height: 128,
        padding: 2,
        extrude: 2,
        ..PackOptions::default()
    };
    let outcome = pack_directory(&input, &output, &options, true).expect("batch pack succeeds");
    let plan = &outcome.plan;
    plan.validate().expect("plan validates");
    assert_eq!(plan.frames.len(), 4, "every input file is a frame");
    assert!(output.join("plan.json").is_file());
    let on_disk: AtlasPlan =
        serde_json::from_slice(&std::fs::read(&outcome.plan_path).unwrap()).expect("plan parses");
    assert_eq!(on_disk, *plan);

    // Dedup: small_copy shares small's rect via canonical alias.
    let small = plan.frame_for(&StableId::new("small")).unwrap();
    let copy = plan.frame_for(&StableId::new("small_copy")).unwrap();
    assert_eq!(small.atlas_rect, copy.atlas_rect);
    assert_eq!(copy.canonical_id, StableId::new("small"));

    // Trim actually happened (margins removed).
    let hero = plan.frame_for(&StableId::new("hero")).unwrap();
    assert_eq!((hero.trim_size.w, hero.trim_size.h), (28.0, 28.0));

    // Pixel reconstruction per canonical frame + extrusion borders.
    for frame in plan.frames.iter().filter(|f| f.is_canonical()) {
        let sheet_img = image::open(&outcome.sheet_paths[frame.atlas_index as usize])
            .expect("sheet opens")
            .to_rgba8();
        let sheet = plan.sheet_for(frame).unwrap();
        assert_eq!(sheet_img.dimensions(), (sheet.width, sheet.height));
        let r = frame.atlas_rect;
        let cropped = image::imageops::crop_imm(&sheet_img, r.x, r.y, r.w, r.h).to_image();
        let unrotated = rotate_crop(&cropped, frame.rotation.inverse());
        let src = image::open(input.join(format!("{}.png", frame.id)))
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
            "pixel reconstruction for {} must be exact",
            frame.id
        );
        // Extrusion: one px left of the frame (inside the ring)
        // replicates the frame's left edge pixel.
        if r.x >= 2 {
            let border = sheet_img.get_pixel(r.x - 1, r.y + 1);
            let edge = cropped.get_pixel(0, 1);
            assert_eq!(*border, *edge, "extruded border for {}", frame.id);
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn batch_pack_rotates_wide_frame_when_bin_is_narrow() {
    let root = temp_dir("rotate");
    let input = root.join("in");
    let output = root.join("out");
    std::fs::create_dir_all(&input).unwrap();
    // 40x10 content, no margin; bin 20 wide forces Cw90 (padding 0).
    patterned_png_rect(&input.join("wide.png"), 40, 10, 0, 0, 40, 10, 9);
    let options = PackOptions {
        max_width: 20,
        max_height: 64,
        padding: 0,
        ..PackOptions::default()
    };
    let outcome = pack_directory(&input, &output, &options, false).expect("packs rotated");
    let frame = outcome.plan.frame_for(&StableId::new("wide")).unwrap();
    assert_eq!(frame.rotation, QuarterTurn::Cw90);
    let sheet_img = image::open(&outcome.sheet_paths[0]).unwrap().to_rgba8();
    let r = frame.atlas_rect;
    let cropped = image::imageops::crop_imm(&sheet_img, r.x, r.y, r.w, r.h).to_image();
    let back = rotate_crop(&cropped, frame.rotation.inverse());
    let src = image::open(input.join("wide.png")).unwrap().to_rgba8();
    assert_eq!(back.as_raw(), src.as_raw());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn batch_pack_failures_are_loud() {
    let root = temp_dir("failures");
    let empty = root.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let err = pack_directory(&empty, &root.join("out"), &PackOptions::default(), true)
        .expect_err("empty dir must fail");
    assert!(matches!(
        err,
        editor_application::atlas_cli::AtlasCliError::NoImages(_)
    ));

    let bad = root.join("bad");
    std::fs::create_dir_all(&bad).unwrap();
    std::fs::write(bad.join("broken.png"), b"not a png").unwrap();
    let err = pack_directory(&bad, &root.join("out2"), &PackOptions::default(), true)
        .expect_err("corrupt png must fail");
    assert!(matches!(
        err,
        editor_application::atlas_cli::AtlasCliError::InvalidImage { .. }
    ));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn scene_cli_execute_dispatches_atlas_pack() {
    let root = temp_dir("dispatch");
    let input = root.join("in");
    let output = root.join("out");
    std::fs::create_dir_all(&input).unwrap();
    patterned_png(&input.join("a.png"), 24, 3, 5);

    let ok = editor_application::scene_cli::execute(
        vec![
            "atlas-pack".to_string(),
            "--input-dir".to_string(),
            input.display().to_string(),
            "--output-dir".to_string(),
            output.display().to_string(),
            "--padding".to_string(),
            "2".to_string(),
            "--extrude".to_string(),
            "1".to_string(),
        ],
        ProcessorApply,
    );
    assert_eq!(ok.exit_code, 0, "stderr: {}", ok.stderr);
    let envelope: serde_json::Value = serde_json::from_str(&ok.stdout).expect("envelope parses");
    assert_eq!(envelope["ok"], true);
    assert_eq!(envelope["command"], "atlas-pack");
    assert_eq!(envelope["frames"], 1);
    assert!(output.join("plan.json").is_file());
    assert!(output.join("atlas_0.png").is_file());

    let bad = editor_application::scene_cli::execute(
        vec![
            "atlas-pack".to_string(),
            "--input-dir".to_string(),
            input.display().to_string(),
            "--output-dir".to_string(),
            output.display().to_string(),
            "--algorithm".to_string(),
            "bogus".to_string(),
        ],
        ProcessorApply,
    );
    assert_eq!(bad.exit_code, 5, "invalid flag value maps to exit 5");
    let err_env: serde_json::Value = serde_json::from_str(&bad.stderr).expect("error parses");
    assert_eq!(err_env["ok"], false);
    assert_eq!(err_env["command"], "atlas-pack");
    let _ = std::fs::remove_dir_all(&root);
}

/// TASK-394 characterization: the exact `--rotation` rejection
/// envelope/exit pinned before the decoding moves to `atlas_cli`.
#[test]
fn scene_cli_atlas_pack_rejects_bad_rotation_with_exact_message() {
    let root = temp_dir("bad-rotation");
    let input = root.join("in");
    let output = root.join("out");
    std::fs::create_dir_all(&input).unwrap();
    patterned_png(&input.join("a.png"), 24, 3, 5);

    let bad = editor_application::scene_cli::execute(
        vec![
            "atlas-pack".to_string(),
            "--input-dir".to_string(),
            input.display().to_string(),
            "--output-dir".to_string(),
            output.display().to_string(),
            "--rotation".to_string(),
            "bogus".to_string(),
        ],
        ProcessorApply,
    );
    assert_eq!(bad.exit_code, 5, "stderr: {}", bad.stderr);
    let err_env: serde_json::Value = serde_json::from_str(&bad.stderr).expect("error parses");
    assert_eq!(err_env["ok"], false);
    assert_eq!(err_env["command"], "atlas-pack");
    assert_eq!(err_env["error"]["code"], "invalid_input");
    assert_eq!(
        err_env["error"]["message"],
        "--rotation must be only_if_needed, try_both or never, got \"bogus\""
    );
    let _ = std::fs::remove_dir_all(&root);
}
