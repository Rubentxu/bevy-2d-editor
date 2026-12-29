//! TASK-222 (C16) — sprite native CLI focal test.
//!
//! Builds a sprite with known pixels/metadata, exports the sheet
//! PNG + sidecar pair, asserts PNG pixels match the flattened
//! frames, re-imports the pair (document recovered exactly),
//! imports a bare sheet via cols/rows, runs the scene-cli
//! `sprite-export` / `sprite-import` / `sprite-batch` dispatch
//! (open → batch flip over a range → re-export → reimport), and
//! asserts corrupt PNG / mismatched pair failures are loud errors.

use std::path::{Path, PathBuf};

use editor_application::sprite_cli::{
    SpriteCliError, apply_batch_op, export_sprite, import_sprite_pair, import_sprite_sheet_file,
    load_sprite_sidecar, save_sprite_sidecar,
};
use editor_bevy::operation_log::ProcessorApply;
use editor_model::sprite::{
    BatchTransform, SpriteDocument, SpriteLayer, SpriteOp, SpriteTag, batch_transform_op,
};
use image::{Rgba, RgbaImage};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "sprite-cli-test-{}-{tag}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).expect("temp dir creates");
    dir
}

fn rich_doc() -> SpriteDocument {
    let mut doc = SpriteDocument::new(4, 3, 10);
    doc.palette = vec![[255, 0, 0], [1, 2, 3]];
    doc.frames[0].layers[0].pixels[0] = [255, 0, 0, 255];
    doc.frames
        .push(editor_model::sprite::SpriteFrame::new(25, 4, 3));
    doc.frames[1].layers.push(SpriteLayer::new("fx", 4, 3));
    doc.frames[1].layers[1].pixels[5] = [0, 255, 0, 255];
    doc.frames[1].layers[1].opacity = 128;
    doc.tags.push(SpriteTag {
        name: "idle".to_string(),
        from: 0,
        to: 1,
    });
    doc
}

#[test]
fn export_import_pair_roundtrip_exact() {
    let dir = temp_dir("pair");
    let doc = rich_doc();
    let png = dir.join("sheet.png");
    let sidecar = dir.join("sheet.sprite.json");
    let outcome = export_sprite(&doc, &png, &sidecar).expect("export");
    assert_eq!((outcome.sheet_width, outcome.sheet_height), (8, 3)); // 2 frames → 2x1 grid

    // PNG pixels = flattened frames side by side.
    let img = image::open(&png).expect("png opens").to_rgba8();
    let flat0 = doc.flatten_frame(0).unwrap();
    for x in 0..4u32 {
        assert_eq!(
            img.get_pixel(x, 0),
            &Rgba(flat0[x as usize]),
            "frame0 pixel x={x}"
        );
    }
    let flat1 = doc.flatten_frame(1).unwrap();
    assert_eq!(img.get_pixel(4, 0), &Rgba(flat1[0]));

    // Pair import recovers the document exactly (per-layer pixels).
    let back = import_sprite_pair(&png, &sidecar).expect("pair import");
    assert_eq!(back, doc);

    // Sidecar save/load alone also roundtrips.
    let sidecar2 = dir.join("again.sprite.json");
    save_sprite_sidecar(&doc, &sidecar2).expect("save sidecar");
    assert_eq!(load_sprite_sidecar(&sidecar2).unwrap(), doc);
}

#[test]
fn import_bare_sheet_file_with_defaults() {
    let dir = temp_dir("bare");
    let doc = rich_doc();
    let png = dir.join("sheet.png");
    let sidecar = dir.join("sheet.sprite.json");
    export_sprite(&doc, &png, &sidecar).expect("export");
    let imported = import_sprite_sheet_file(&png, outcome_cols(), 1, 12).expect("bare import");
    assert_eq!(imported.frames.len(), 2);
    assert_eq!(imported.frames[0].layers[0].name, "Sheet");
    assert_eq!(
        imported.frames[0].layers[0].pixels,
        doc.flatten_frame(0).unwrap()
    );
    assert_eq!(
        imported.frames[1].layers[0].pixels,
        doc.flatten_frame(1).unwrap()
    );
    assert_eq!(imported.fps, 12);
}

fn outcome_cols() -> u32 {
    2 // rich_doc has 2 frames → exported grid is 2x1
}

#[test]
fn corrupt_png_and_mismatched_pair_are_loud() {
    let dir = temp_dir("corrupt");
    let bad = dir.join("bad.png");
    std::fs::write(&bad, b"this is not a png").expect("writes garbage");
    let err = import_sprite_sheet_file(&bad, 1, 1, 12).unwrap_err();
    assert!(
        matches!(err, SpriteCliError::InvalidImage { .. }),
        "got {err:?}"
    );

    // Pair mismatch: tamper the sheet PNG after export.
    let doc = rich_doc();
    let png = dir.join("sheet.png");
    let sidecar = dir.join("sheet.sprite.json");
    export_sprite(&doc, &png, &sidecar).expect("export");
    let mut img = image::open(&png).expect("opens").to_rgba8();
    img.put_pixel(0, 0, Rgba([9, 9, 9, 255]));
    let tampered = dir.join("tampered.png");
    img.save(&tampered).expect("saves tampered");
    let err = import_sprite_pair(&tampered, &sidecar).unwrap_err();
    assert!(matches!(err, SpriteCliError::Compose(_)), "got {err:?}");
}

#[test]
fn batch_flip_via_library_applies_and_inverts() {
    let mut doc = rich_doc();
    let before = doc.clone();
    let op = batch_transform_op(&[0, 1], BatchTransform::FlipH);
    let inverse = apply_batch_op(&mut doc, &op).expect("batch applies");
    assert_ne!(doc, before);
    // Frame0 red at (0,0) moved to (3,0).
    assert_eq!(doc.frames[0].layers[0].pixels[3], [255, 0, 0, 255]);
    editor_model::sprite::apply_op(&mut doc, &inverse, None).expect("inverse applies");
    assert_eq!(doc, before, "batch inverse restores exactly");
}

#[test]
fn scene_cli_execute_dispatches_sprite_commands() {
    let dir = temp_dir("dispatch");
    let doc = rich_doc();
    let src = dir.join("hero.sprite.json");
    save_sprite_sidecar(&doc, &src).expect("seed sidecar");

    // sprite-export: sidecar → PNG + sidecar pair.
    let png = dir.join("hero.png");
    let exported_sidecar = dir.join("hero.sprite.json");
    let ok = editor_application::scene_cli::execute(vec![
        "sprite-export".to_string(),
        "--from".to_string(),
        src.display().to_string(),
        "--png-out".to_string(),
        png.display().to_string(),
        "--sidecar-out".to_string(),
        exported_sidecar.display().to_string(),
    ], ProcessorApply);
    assert_eq!(ok.exit_code, 0, "stderr: {}", ok.stderr);
    let env: serde_json::Value = serde_json::from_str(&ok.stdout).expect("envelope json");
    assert_eq!(env["command"], "sprite-export");
    assert_eq!(env["sheet_width"], 8);
    assert!(png.exists() && exported_sidecar.exists());

    // sprite-batch: flip frame 0 only, in place on the exported sidecar.
    let flipped_doc_before = load_sprite_sidecar(&exported_sidecar).unwrap();
    let ok = editor_application::scene_cli::execute(vec![
        "sprite-batch".to_string(),
        "--sprite".to_string(),
        exported_sidecar.display().to_string(),
        "--op".to_string(),
        "flip-h".to_string(),
        "--frames".to_string(),
        "0".to_string(),
    ], ProcessorApply);
    assert_eq!(ok.exit_code, 0, "stderr: {}", ok.stderr);
    let after = load_sprite_sidecar(&exported_sidecar).unwrap();
    assert_eq!(
        after.frames[0].layers[0].pixels[3],
        [255, 0, 0, 255],
        "frame0 flipped in place"
    );
    assert_eq!(
        after.frames[1].layers[1].pixels, flipped_doc_before.frames[1].layers[1].pixels,
        "frame1 untouched by the ranged batch"
    );

    // sprite-batch over a tag.
    let ok = editor_application::scene_cli::execute(vec![
        "sprite-batch".to_string(),
        "--sprite".to_string(),
        exported_sidecar.display().to_string(),
        "--op".to_string(),
        "flip-h".to_string(),
        "--tag".to_string(),
        "idle".to_string(),
    ], ProcessorApply);
    assert_eq!(ok.exit_code, 0, "stderr: {}", ok.stderr);

    // sprite-export again from the batch-mutated sidecar, then
    // sprite-import the pair: document recovered exactly.
    let png2 = dir.join("hero2.png");
    let sidecar2 = dir.join("hero2.sprite.json");
    let ok = editor_application::scene_cli::execute(vec![
        "sprite-export".to_string(),
        "--from".to_string(),
        exported_sidecar.display().to_string(),
        "--png-out".to_string(),
        png2.display().to_string(),
        "--sidecar-out".to_string(),
        sidecar2.display().to_string(),
    ], ProcessorApply);
    assert_eq!(ok.exit_code, 0, "stderr: {}", ok.stderr);
    let reimported_path = dir.join("reimported.sprite.json");
    let ok = editor_application::scene_cli::execute(vec![
        "sprite-import".to_string(),
        "--png".to_string(),
        png2.display().to_string(),
        "--sidecar".to_string(),
        sidecar2.display().to_string(),
        "--out".to_string(),
        reimported_path.display().to_string(),
    ], ProcessorApply);
    assert_eq!(ok.exit_code, 0, "stderr: {}", ok.stderr);
    let expected = load_sprite_sidecar(&exported_sidecar).unwrap();
    let reimported = load_sprite_sidecar(&reimported_path).unwrap();
    assert_eq!(reimported, expected, "CLI pair roundtrip is exact");

    // Bare-sheet import via dispatch.
    let bare_out = dir.join("bare.sprite.json");
    let ok = editor_application::scene_cli::execute(vec![
        "sprite-import".to_string(),
        "--png".to_string(),
        png2.display().to_string(),
        "--cols".to_string(),
        "2".to_string(),
        "--rows".to_string(),
        "1".to_string(),
        "--out".to_string(),
        bare_out.display().to_string(),
    ], ProcessorApply);
    assert_eq!(ok.exit_code, 0, "stderr: {}", ok.stderr);
    let bare = load_sprite_sidecar(&bare_out).unwrap();
    assert_eq!(bare.frames.len(), 2);
    assert_eq!(bare.frames[0].layers[0].name, "Sheet");

    // Error paths: bad op slug, missing selector, unknown tag.
    for args in [
        vec![
            "sprite-batch",
            "--sprite",
            exported_sidecar.to_str().unwrap(),
            "--op",
            "spin",
            "--all",
        ],
        vec![
            "sprite-batch",
            "--sprite",
            exported_sidecar.to_str().unwrap(),
            "--op",
            "flip-h",
        ],
        vec![
            "sprite-batch",
            "--sprite",
            exported_sidecar.to_str().unwrap(),
            "--op",
            "flip-h",
            "--tag",
            "nope",
        ],
    ] {
        let bad =
            editor_application::scene_cli::execute(args.iter().map(|s| s.to_string()).collect(), ProcessorApply);
        assert_ne!(bad.exit_code, 0, "args {args:?} must fail: {}", bad.stdout);
    }

    // Op enum sanity (unused-import guard for SpriteOp in this test).
    let _ = SpriteOp::FlipCanvasH;
    let _: PathBuf = dir;
    let _ = Path::new("");
}

// Keep RgbaImage referenced for the tamper helper above.
#[allow(dead_code)]
fn _img_type(_: &RgbaImage) {}

/// TASK-394 characterization: exact `sprite-batch` selector
/// rejections and the default sidecar derivation, pinned before
/// the selector decoding moves from `scene_cli` to `sprite_cli`.
#[test]
fn scene_cli_sprite_batch_selector_rejections_are_exact() {
    let dir = temp_dir("selector-decode");
    let doc = rich_doc();
    let sprite = dir.join("hero.sprite.json");
    save_sprite_sidecar(&doc, &sprite).expect("seed sidecar");

    let run_batch = |extra: &[&str]| {
        let mut args = vec![
            "sprite-batch".to_string(),
            "--sprite".to_string(),
            sprite.display().to_string(),
            "--op".to_string(),
            "flip-h".to_string(),
        ];
        args.extend(extra.iter().map(|s| s.to_string()));
        editor_application::scene_cli::execute(args, ProcessorApply)
    };
    let assert_rejected = |result: editor_application::scene_cli::ExecResult, message: &str| {
        assert_eq!(result.exit_code, 5, "stderr: {}", result.stderr);
        let err_env: serde_json::Value =
            serde_json::from_str(&result.stderr).expect("error parses");
        assert_eq!(err_env["ok"], false);
        assert_eq!(err_env["command"], "sprite-batch");
        assert_eq!(err_env["error"]["code"], "invalid_input");
        assert_eq!(err_env["error"]["message"], message);
    };

    assert_rejected(
        run_batch(&["--all", "--frames", "0"]),
        "exactly one of --frames, --tag or --all is required",
    );
    assert_rejected(run_batch(&["--frames", ""]), "--frames must not be empty");
    assert_rejected(
        run_batch(&["--frames", "2-1"]),
        "invalid --frames range \"2-1\": start after end",
    );
    assert_rejected(
        run_batch(&["--frames", "0,x"]),
        "invalid --frames entry \"x\"",
    );

    // Default sidecar derivation: `<png stem>.sprite.json` beside
    // the PNG when `--sidecar-out` is omitted.
    let png = dir.join("sheet.png");
    let ok = editor_application::scene_cli::execute(
        vec![
            "sprite-export".to_string(),
            "--from".to_string(),
            sprite.display().to_string(),
            "--png-out".to_string(),
            png.display().to_string(),
        ],
        ProcessorApply,
    );
    assert_eq!(ok.exit_code, 0, "stderr: {}", ok.stderr);
    let env: serde_json::Value = serde_json::from_str(&ok.stdout).expect("envelope json");
    let default_sidecar = dir.join("sheet.sprite.json");
    assert_eq!(env["command"], "sprite-export");
    assert_eq!(env["sidecar_path"], default_sidecar.display().to_string());
    assert!(default_sidecar.is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

/// TASK-765 — native batch pass of a sprite frame to the atlas with
/// provenance: selection by reference + revision, decoded crop bytes
/// equal to the chosen frame, retries do not duplicate sources, and
/// stale/removed origins or output outside the project are rejected
/// without overwriting the last valid result.
#[test]
fn scene_cli_sprite_to_atlas_preserves_provenance_and_rejects_stale_or_outside() {
    let project = temp_dir("s2a-project");
    let sprites = project.join("sprites");
    std::fs::create_dir_all(&sprites).unwrap();
    let doc = rich_doc();
    let sidecar = sprites.join("hero.sprite.json");
    save_sprite_sidecar(&doc, &sidecar).expect("seed sidecar");
    let revision = editor_model::sprite::sprite_revision(&doc);
    let out_dir = project.join("atlas-sources");

    let run = |frame: &str, expected: &str, output: &Path| {
        editor_application::scene_cli::execute(
            vec![
                "sprite-to-atlas".to_string(),
                "--project-dir".to_string(),
                project.display().to_string(),
                "--sprite".to_string(),
                "sprites/hero.sprite.json".to_string(),
                "--frame".to_string(),
                frame.to_string(),
                "--expected-revision".to_string(),
                expected.to_string(),
                "--output-dir".to_string(),
                output.display().to_string(),
            ],
            ProcessorApply,
        )
    };

    let ok = run("1", &revision, &out_dir);
    assert_eq!(ok.exit_code, 0, "stderr: {}", ok.stderr);
    let env: serde_json::Value = serde_json::from_str(&ok.stdout).expect("envelope json");
    assert_eq!(env["command"], "sprite-to-atlas");
    assert_eq!(env["ok"], true);
    assert_eq!(env["frame"], 1);
    assert_eq!(env["reference"], "sprites/hero.sprite.json");
    assert_eq!(env["revision"], revision);
    assert_eq!(env["width"], 4);
    assert_eq!(env["height"], 3);
    assert_eq!(env["status"], "added");
    assert_eq!(env["sources"], 1);
    let crop_path = PathBuf::from(env["crop_path"].as_str().unwrap());
    let manifest_path = PathBuf::from(env["manifest_path"].as_str().unwrap());
    assert!(crop_path.is_file() && manifest_path.is_file());

    // Decoded crop dimensions and RGBA bytes equal the chosen frame.
    let flat = doc.flatten_frame(1).unwrap();
    let mut flat_bytes = Vec::new();
    for px in &flat {
        flat_bytes.extend_from_slice(px);
    }
    assert_eq!(
        env["content_hash"].as_str().unwrap(),
        editor_model::revision::revision_of_bytes(&flat_bytes)
    );
    let decoded = image::open(&crop_path).expect("crop opens").to_rgba8();
    assert_eq!(decoded.dimensions(), (doc.width, doc.height));
    assert_eq!(decoded.as_raw().as_slice(), flat_bytes.as_slice());

    let manifest_text = std::fs::read_to_string(&manifest_path).unwrap();
    let manifest: editor_application::atlas_cli::AtlasSourceManifest =
        serde_json::from_str(&manifest_text).expect("manifest parses");
    assert_eq!(manifest.sources.len(), 1);
    assert_eq!(manifest.sources[0].frame, 1);
    assert_eq!(manifest.sources[0].reference, "sprites/hero.sprite.json");
    assert_eq!(manifest.sources[0].revision, revision);
    assert_eq!(manifest.sources[0].content_hash, env["content_hash"].as_str().unwrap());

    // Retrying the same selection does not duplicate the source.
    let retry = run("1", &revision, &out_dir);
    assert_eq!(retry.exit_code, 0, "stderr: {}", retry.stderr);
    let retry_env: serde_json::Value = serde_json::from_str(&retry.stdout).unwrap();
    assert_eq!(retry_env["status"], "unchanged");
    assert_eq!(retry_env["sources"], 1);
    let manifest_after_retry: editor_application::atlas_cli::AtlasSourceManifest =
        serde_json::from_str(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap();
    assert_eq!(manifest_after_retry.sources.len(), 1);

    // Last valid result captured before the rejection paths.
    let valid_crop = std::fs::read(&crop_path).unwrap();
    let valid_manifest = std::fs::read(&manifest_path).unwrap();

    // A later sprite change moves the revision: stale expected rejected.
    let mut changed = doc.clone();
    changed.frames[1].layers[0].pixels[0] = [9, 8, 7, 255];
    save_sprite_sidecar(&changed, &sidecar).expect("save changed sidecar");
    let new_revision = editor_model::sprite::sprite_revision(&changed);
    let stale = run("1", &revision, &out_dir);
    assert_eq!(stale.exit_code, 4, "stderr: {}", stale.stderr);
    let stale_err: serde_json::Value = serde_json::from_str(&stale.stderr).unwrap();
    assert_eq!(stale_err["error"]["code"], "revision_conflict");
    assert_eq!(std::fs::read(&crop_path).unwrap(), valid_crop);
    assert_eq!(std::fs::read(&manifest_path).unwrap(), valid_manifest);

    // Output outside the project rejected before any write.
    let outside = temp_dir("s2a-outside");
    let escaped = run("1", &new_revision, &outside);
    assert_eq!(escaped.exit_code, 5, "stderr: {}", escaped.stderr);
    let escaped_err: serde_json::Value = serde_json::from_str(&escaped.stderr).unwrap();
    assert_eq!(escaped_err["error"]["code"], "invalid_input");
    assert!(escaped_err["error"]["message"]
        .as_str()
        .unwrap()
        .contains("outside project root"));
    assert!(!outside.join("sources.json").exists());
    assert_eq!(std::fs::read(&crop_path).unwrap(), valid_crop);
    assert_eq!(std::fs::read(&manifest_path).unwrap(), valid_manifest);
    // Relative escape through `..` is rejected too.
    let rel_escape = run("1", &new_revision, Path::new("../s2a-escape"));
    assert_eq!(rel_escape.exit_code, 5, "stderr: {}", rel_escape.stderr);
    assert_eq!(std::fs::read(&manifest_path).unwrap(), valid_manifest);

    // Fresh revision updates the same source in place (still one entry)
    // and the crop now matches the changed frame.
    let updated = run("1", &new_revision, &out_dir);
    assert_eq!(updated.exit_code, 0, "stderr: {}", updated.stderr);
    let updated_env: serde_json::Value = serde_json::from_str(&updated.stdout).unwrap();
    assert_eq!(updated_env["status"], "updated");
    assert_eq!(updated_env["sources"], 1);
    let updated_manifest: editor_application::atlas_cli::AtlasSourceManifest =
        serde_json::from_str(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap();
    assert_eq!(updated_manifest.sources.len(), 1);
    assert_eq!(updated_manifest.sources[0].revision, new_revision);
    let updated_crop = image::open(&crop_path).expect("crop opens").to_rgba8();
    let changed_flat = changed.flatten_frame(1).unwrap();
    let mut changed_bytes = Vec::new();
    for px in &changed_flat {
        changed_bytes.extend_from_slice(px);
    }
    assert_eq!(updated_crop.as_raw().as_slice(), changed_bytes.as_slice());

    // Origin removed (sidecar deleted): rejected, last valid result kept.
    let valid_crop = std::fs::read(&crop_path).unwrap();
    let valid_manifest = std::fs::read(&manifest_path).unwrap();
    std::fs::remove_file(&sidecar).unwrap();
    let removed = run("1", &new_revision, &out_dir);
    assert_eq!(removed.exit_code, 3, "stderr: {}", removed.stderr);
    let removed_err: serde_json::Value = serde_json::from_str(&removed.stderr).unwrap();
    assert_eq!(removed_err["error"]["code"], "not_found");
    assert_eq!(std::fs::read(&crop_path).unwrap(), valid_crop);
    assert_eq!(std::fs::read(&manifest_path).unwrap(), valid_manifest);

    let _ = std::fs::remove_dir_all(&project);
    let _ = std::fs::remove_dir_all(&outside);
}

