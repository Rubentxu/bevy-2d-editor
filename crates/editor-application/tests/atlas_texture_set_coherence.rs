//! TASK-766 — coherent color/normal/emissive delivery focal suite.
//!
//! AC2: with `atlas-pack-set` semantics (`pack_texture_set_directory`),
//! the written manifest (`plan.json`) and the sheet pixels agree:
//! coordinates, pivots and rotation are read back from the manifest
//! and every map's sheet crop, de-rotated, equals that map's scaled
//! source crop — with asymmetric per-map pixel patterns (x/y seeds
//! differ), so a transposed/rotated/flipped blit cannot pass.
//! Variants expand the same logical frames; the manifest pivot of
//! every expanded frame is the logical pivot verbatim.
//!
//! AC3: an incompatible dimension (or a missing stem) in one map
//! fails with a per-source diagnostic naming the frame, both maps
//! and both sizes, and the previous delivery in the output
//! directory survives byte-identical (no partial clobber).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use editor_application::atlas_cli::{
    AtlasCliError, TextureSetPackPlanKind, pack_texture_set_directory, rotate_crop,
};
use editor_model::atlas::{PackAlgorithm, PackOptions};
use editor_model::composition::QuarterTurn;
use editor_model::texture_set::{MapKind, TextureSetLimits, TextureSetPlan, VariantSpec};
use image::{GenericImageView, Rgba, RgbaImage};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "atlas-set-coherence-{}-{tag}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).expect("temp dir creates");
    dir
}

/// Asymmetric pattern: R depends mostly on x, G mostly on y, B on
/// x+y — any axis swap changes the bytes.
fn pattern(seed: u32, x: u32, y: u32) -> Rgba<u8> {
    Rgba([
        ((x * 7 + seed * 31) % 256) as u8,
        ((y * 11 + seed * 17) % 256) as u8,
        (((x + y) * 3 + seed * 13) % 256) as u8,
        255,
    ])
}

#[allow(clippy::too_many_arguments)]
fn write_content_png(path: &Path, w: u32, h: u32, ox: u32, oy: u32, cw: u32, ch: u32, seed: u32) {
    let mut img = RgbaImage::new(w, h);
    for y in oy..oy + ch {
        for x in ox..ox + cw {
            img.put_pixel(x, y, pattern(seed, x, y));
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

#[allow(clippy::too_many_arguments)]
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
    for (idx, (_, dir)) in map_dirs(root).iter().enumerate() {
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
    }
}

fn write_good_set(set_root: &Path) {
    write_frame_all_maps(set_root, "hero_wide", 48, 24, 4, 4, 40, 16);
    write_frame_all_maps(set_root, "tile", 20, 20, 2, 2, 16, 16);
}

/// Relative-path → bytes snapshot of every file under `dir`.
fn snapshot_tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
            .expect("dir reads")
            .map(|e| e.expect("entry").path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                walk(base, &path, out);
            } else {
                let rel = path.strip_prefix(base).expect("under base").to_path_buf();
                out.insert(rel, std::fs::read(&path).expect("file reads"));
            }
        }
    }
    let mut out = BTreeMap::new();
    if dir.exists() {
        walk(dir, dir, &mut out);
    }
    out
}

fn pack_options() -> PackOptions {
    PackOptions {
        algorithm: PackAlgorithm::MaxRects,
        max_width: 24,
        max_height: 128,
        padding: 2,
        ..PackOptions::default()
    }
}

fn variants() -> Vec<VariantSpec> {
    vec![VariantSpec::new("1x", 1.0), VariantSpec::new("0.5x", 0.5)]
}

#[test]
fn manifest_coordinates_pivots_rotation_and_pixels_agree_across_maps_and_variants() {
    let root = temp_dir("manifest");
    let set_root = root.join("set");
    write_good_set(&set_root);
    let out = root.join("out");
    let outcome = pack_texture_set_directory(
        &map_dirs(&set_root),
        &out,
        "coherent-set",
        &pack_options(),
        &TextureSetLimits::default(),
        &variants(),
        true,
    )
    .expect("set packs");
    assert!(matches!(outcome.plan, TextureSetPackPlanKind::Rect(_)));

    // Read the manifest back from disk (the delivered contract).
    let manifest: TextureSetPlan =
        serde_json::from_slice(&std::fs::read(&outcome.plan_path).unwrap())
            .expect("manifest parses");
    manifest.validate().expect("manifest validates");
    assert_eq!(manifest.name, "coherent-set");
    assert_eq!(
        manifest.maps,
        vec![MapKind::Color, MapKind::Normal, MapKind::Emissive]
    );
    assert_eq!(manifest.variants, variants());

    let canonical: Vec<_> = manifest
        .plan
        .frames
        .iter()
        .filter(|f| f.is_canonical())
        .collect();
    // 2 logical frames × 2 variants.
    assert_eq!(canonical.len(), 4, "expanded frames: {canonical:?}");

    // Rotation really exercised: the wide base frame cannot fit a
    // 24px bin unrotated (trim 40x16 + padding ring).
    let hero = manifest
        .plan
        .frame_for(&editor_model::ids::StableId::new("hero_wide"))
        .expect("base hero in manifest");
    assert_eq!(hero.rotation, QuarterTurn::Cw90, "forced Cw90 in manifest");
    assert_eq!((hero.atlas_rect.w, hero.atlas_rect.h), (16, 40));

    // Every expanded frame carries the logical pivot verbatim.
    for frame in &canonical {
        assert_eq!(
            (frame.pivot.x, frame.pivot.y),
            (0.5, 0.5),
            "pivot of {} must survive variant expansion",
            frame.id
        );
    }

    // Pixel correspondence driven ONLY by manifest geometry: for
    // each map, de-rotate the sheet crop at the manifest rect and
    // compare against that map's source crop scaled to the
    // manifest source_size (nearest, the documented variant rule).
    let maps = map_dirs(&set_root);
    let mut sheet_dims: Vec<(u32, u32)> = Vec::new();
    for (kind, dir) in &maps {
        let sheets = &outcome.sheet_paths[kind];
        assert_eq!(
            sheets.len(),
            manifest.plan.sheets.len(),
            "map {kind:?} sheet count"
        );
        for (path, sheet) in sheets.iter().zip(manifest.plan.sheets.iter()) {
            assert!(path.is_file(), "sheet {} written", path.display());
            let img = image::open(path).expect("sheet opens").to_rgba8();
            assert_eq!(img.dimensions(), (sheet.width, sheet.height));
        }
        sheet_dims.push(image::open(&sheets[0]).unwrap().dimensions());
        for frame in &canonical {
            let id = frame.id.to_string();
            let (stem, scale_w, scale_h) = match id.split_once('@') {
                Some((stem, "0.5x")) => (
                    stem.to_string(),
                    frame.source_size.w as u32,
                    frame.source_size.h as u32,
                ),
                Some((_stem, other)) => panic!("unexpected variant suffix {other} in {id}"),
                None => (
                    id.clone(),
                    frame.source_size.w as u32,
                    frame.source_size.h as u32,
                ),
            };
            let src = image::open(dir.join(format!("{stem}.png")))
                .expect("source opens")
                .to_rgba8();
            let scaled = if src.dimensions() == (scale_w, scale_h) {
                src.clone()
            } else {
                image::imageops::resize(
                    &src,
                    scale_w,
                    scale_h,
                    image::imageops::FilterType::Nearest,
                )
            };
            let expected = image::imageops::crop_imm(
                &scaled,
                frame.trim_offset.x as u32,
                frame.trim_offset.y as u32,
                frame.trim_size.w as u32,
                frame.trim_size.h as u32,
            )
            .to_image();
            let sheet_img = image::open(&sheets[frame.atlas_index as usize])
                .expect("sheet opens")
                .to_rgba8();
            let r = frame.atlas_rect;
            let cropped = image::imageops::crop_imm(&sheet_img, r.x, r.y, r.w, r.h).to_image();
            let unrotated = rotate_crop(&cropped, frame.rotation.inverse());
            assert_eq!(
                unrotated.as_raw(),
                expected.as_raw(),
                "map {} frame {} must reconstruct at the manifest rect",
                kind.slug(),
                frame.id
            );
        }
    }
    assert!(
        sheet_dims.windows(2).all(|w| w[0] == w[1]),
        "sheet geometry identical across maps: {sheet_dims:?}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn incompatible_dimension_diagnoses_source_and_preserves_previous_delivery() {
    let root = temp_dir("dim-clobber");
    let set_root = root.join("set");
    write_good_set(&set_root);
    let out = root.join("out");
    pack_texture_set_directory(
        &map_dirs(&set_root),
        &out,
        "coherent-set",
        &pack_options(),
        &TextureSetLimits::default(),
        &variants(),
        true,
    )
    .expect("good set packs");
    let before = snapshot_tree(&out);
    assert!(!before.is_empty(), "delivery written");
    assert!(before.contains_key(&PathBuf::from("plan.json")));

    // Break ONE source: emissive hero_wide at 47x24 (color: 48x24).
    write_content_png(
        &set_root.join("emissive").join("hero_wide.png"),
        47,
        24,
        4,
        4,
        39,
        16,
        24,
    );
    let err = pack_texture_set_directory(
        &map_dirs(&set_root),
        &out,
        "coherent-set",
        &pack_options(),
        &TextureSetLimits::default(),
        &variants(),
        true,
    )
    .expect_err("incompatible dimension must fail");
    let AtlasCliError::SetMismatch(message) = &err else {
        panic!("expected SetMismatch, got {err:?}");
    };
    for needle in ["hero_wide", "color", "emissive", "48x24", "47x24"] {
        assert!(
            message.contains(needle),
            "diagnostic must name {needle:?}: {message}"
        );
    }
    assert_eq!(
        snapshot_tree(&out),
        before,
        "previous delivery must survive byte-identical"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn missing_stem_diagnoses_source_and_preserves_previous_delivery() {
    let root = temp_dir("stem-clobber");
    let set_root = root.join("set");
    write_good_set(&set_root);
    let out = root.join("out");
    pack_texture_set_directory(
        &map_dirs(&set_root),
        &out,
        "coherent-set",
        &pack_options(),
        &TextureSetLimits::default(),
        &variants(),
        true,
    )
    .expect("good set packs");
    let before = snapshot_tree(&out);

    std::fs::remove_file(set_root.join("normal").join("tile.png")).unwrap();
    let err = pack_texture_set_directory(
        &map_dirs(&set_root),
        &out,
        "coherent-set",
        &pack_options(),
        &TextureSetLimits::default(),
        &variants(),
        true,
    )
    .expect_err("missing stem must fail");
    let AtlasCliError::SetMismatch(message) = &err else {
        panic!("expected SetMismatch, got {err:?}");
    };
    for needle in ["normal", "color", "tile"] {
        assert!(
            message.contains(needle),
            "diagnostic must name {needle:?}: {message}"
        );
    }
    assert_eq!(
        snapshot_tree(&out),
        before,
        "previous delivery must survive byte-identical"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn scene_cli_envelope_reports_variants_and_dim_failure_preserves_delivery() {
    use editor_bevy::operation_log::ProcessorApply;

    let root = temp_dir("cli-envelope");
    let set_root = root.join("set");
    write_good_set(&set_root);
    let out = root.join("out");
    let run = |output: &Path| {
        editor_application::scene_cli::execute(
            vec![
                "atlas-pack-set".to_string(),
                "--set-dir".to_string(),
                set_root.display().to_string(),
                "--output-dir".to_string(),
                output.display().to_string(),
                "--variant".to_string(),
                "1x:1".to_string(),
                "--variant".to_string(),
                "0.5x:0.5".to_string(),
            ],
            ProcessorApply,
        )
    };
    let ok = run(&out);
    assert_eq!(ok.exit_code, 0, "stderr: {}", ok.stderr);
    let envelope: serde_json::Value = serde_json::from_str(&ok.stdout).expect("envelope parses");
    assert_eq!(envelope["command"], "atlas-pack-set");
    assert_eq!(
        envelope["maps"],
        serde_json::json!(["color", "normal", "emissive"])
    );
    assert_eq!(
        envelope["variants"],
        serde_json::json!([
            {"name": "1x", "scale": 1.0},
            {"name": "0.5x", "scale": 0.5}
        ])
    );
    let sheet_files = envelope["sheet_files"]
        .as_object()
        .expect("sheet_files map");
    for slug in ["color", "normal", "emissive"] {
        assert!(
            sheet_files.contains_key(slug),
            "sheet_files[{slug}] present"
        );
    }
    let before = snapshot_tree(&out);

    // Incompatible dimension at the CLI surface: loud exit 5 with
    // the per-source diagnostic, previous delivery untouched.
    write_content_png(
        &set_root.join("emissive").join("hero_wide.png"),
        47,
        24,
        4,
        4,
        39,
        16,
        24,
    );
    let bad = run(&out);
    assert_eq!(bad.exit_code, 5, "stderr: {}", bad.stderr);
    for needle in ["hero_wide", "color", "emissive", "48x24", "47x24"] {
        assert!(
            bad.stderr.contains(needle),
            "CLI diagnostic must name {needle:?}: {}",
            bad.stderr
        );
    }
    assert_eq!(
        snapshot_tree(&out),
        before,
        "previous delivery must survive byte-identical"
    );
    let _ = std::fs::remove_dir_all(&root);
}
