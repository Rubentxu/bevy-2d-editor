//! TASK-820 (Studio E2-01) — paint + regenerate one sprite frame
//! from explicit ops as ONE verifiable Rust operation over
//! project files, reusing the TASK-798 compose-export machinery
//! (guarded load, atomic pair write, independent read-back).
//!
//! - AC1: two frames / two layers — paint on the second frame
//!   plus a visibility toggle regenerates the flattened PNG with
//!   no manual download; the first frame stays pixel-identical.
//! - AC3: a broken, missing or stale source is rejected naming
//!   its path and leaves the last valid PNG (and the sidecar)
//!   untouched; a bare-sheet derivative is reported
//!   `derived_only`, never as an authored multilayer source.
//! - AC4 (file leg): the retouch paint lands only in its own
//!   sheet cell; the neighbouring cell stays exact.
//!
//! The AC2 cancel/undo/redo stroke semantics live in the
//! editor-model twin (`sprite_studio_stroke`); the GUI leg runs
//! in Playwright (`task820-sprite-stroke.spec.ts`).

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::scene_cli::execute;
use editor_application::sprite_cli::{
    SpriteComposeExportError, SpriteRegenerateRequest, import_sprite_sheet_file,
    load_sprite_sidecar, regenerate_sprite_frame, save_sprite_sidecar,
};
use editor_bevy::operation_log::ProcessorApply;
use editor_model::revision::revision_of_bytes;
use editor_model::sprite::{
    BrushSpec, SpriteDocument, SpriteFrame, SpriteLayer, SpriteOp, apply_op, sprite_revision,
};

/// Unique temp directory, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "sprite-regen820-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const SPRITE_REL: &str = "sprites/hero.sprite.json";
const PNG_REL: &str = "sprites/hero-frame1.png";
const CLEAR: [u8; 4] = [0, 0, 0, 0];

/// 4x3, two frames with distinct durations; both frames stack a
/// top ("fx"/"retouch") layer over a base layer.
fn fixture_doc() -> SpriteDocument {
    let mut doc = SpriteDocument::new(4, 3, 10);
    doc.frames[0].duration_ms = 100;
    doc.frames[0].layers[0].pixels[0] = [255, 0, 0, 255]; // (0,0)
    doc.frames[0].layers.push(SpriteLayer::new("retouch", 4, 3));
    let mut frame1 = SpriteFrame::new(250, 4, 3);
    frame1.layers[0].pixels[0] = [0, 255, 0, 255]; // (0,0)
    frame1.layers[0].pixels[1] = [0, 0, 255, 255]; // (1,0) bottom blue
    let mut fx = SpriteLayer::new("fx", 4, 3);
    fx.pixels[1] = [255, 0, 0, 128]; // (1,0) translucent red top
    fx.pixels[6] = [255, 255, 255, 255]; // (2,1)
    frame1.layers.push(fx);
    doc.frames.push(frame1);
    doc
}

/// AC1 ops: paint a magenta pixel on frame 1's fx layer, then
/// hide frame 1's base layer (visibility toggle).
fn ac1_ops() -> Vec<SpriteOp> {
    vec![
        SpriteOp::Paint {
            frame: 1,
            layer: 1,
            x: 3,
            y: 2,
            color: [255, 0, 255, 255],
            brush: BrushSpec::default(),
        },
        SpriteOp::SetLayerVisible {
            frame: 1,
            layer: 0,
            visible: false,
        },
    ]
}

/// Independent oracle: apply the ops by hand through the pure
/// core. Returns the expected document and flattened frame bytes.
fn oracle(
    doc: &SpriteDocument,
    ops: &[SpriteOp],
    export_frame: usize,
) -> (SpriteDocument, Vec<u8>) {
    let mut expected = doc.clone();
    for op in ops {
        apply_op(&mut expected, op, None).expect("oracle op applies");
    }
    let flat = expected
        .flatten_frame(export_frame)
        .expect("oracle flatten");
    let mut bytes = Vec::new();
    for px in &flat {
        bytes.extend_from_slice(px);
    }
    (expected, bytes)
}

struct Seeded {
    _root: TempDir,
    project: PathBuf,
    sidecar: PathBuf,
    sidecar_bytes: Vec<u8>,
    revision: String,
}

fn seed(tag: &str) -> Seeded {
    let root = TempDir::new(tag);
    let project = root.path().join("project");
    let sidecar = project.join(SPRITE_REL);
    std::fs::create_dir_all(sidecar.parent().unwrap()).unwrap();
    let doc = fixture_doc();
    save_sprite_sidecar(&doc, &sidecar).expect("seed sidecar");
    let sidecar_bytes = std::fs::read(&sidecar).unwrap();
    let revision = sprite_revision(&doc);
    Seeded {
        _root: root,
        project,
        sidecar,
        sidecar_bytes,
        revision,
    }
}

fn request<'a>(seeded: &'a Seeded, ops: &'a [SpriteOp]) -> SpriteRegenerateRequest<'a> {
    SpriteRegenerateRequest {
        project_dir: &seeded.project,
        sprite: Path::new(SPRITE_REL),
        ops,
        export_frame: 1,
        expected_revision: Some(&seeded.revision),
        png_out: Path::new(PNG_REL),
    }
}

fn rgba_bytes(doc: &SpriteDocument, frame: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    for px in doc.flatten_frame(frame).unwrap() {
        bytes.extend_from_slice(&px);
    }
    bytes
}

/// AC1 (Rust service): paint on the second frame + visibility
/// toggle regenerates the composed PNG; frame 0 is unchanged.
#[test]
fn service_regenerates_second_frame_without_touching_first() {
    let seeded = seed("svc-ac1");
    let doc = fixture_doc();
    let ops = ac1_ops();
    let (expected_doc, expected_bytes) = oracle(&doc, &ops, 1);
    let frame0_before = rgba_bytes(&doc, 0);

    let outcome = regenerate_sprite_frame(&request(&seeded, &ops)).expect("regenerate succeeds");
    assert_eq!(outcome.reference, SPRITE_REL);
    assert_eq!(outcome.revision_before, seeded.revision);
    assert_eq!(outcome.ops_applied, 2);
    assert_eq!(outcome.export_frame, 1);
    assert_eq!((outcome.width, outcome.height), (4, 3));
    assert_eq!(outcome.durations_ms, vec![100, 250]);
    assert_eq!(outcome.layers_per_frame, vec![2, 2]);
    assert!(!outcome.derived_only);
    assert_eq!(outcome.pixels_hash, revision_of_bytes(&expected_bytes));
    assert_eq!(outcome.revision_after, sprite_revision(&expected_doc));

    // The regenerated PNG decodes to the oracle flatten exactly:
    // hidden base contributes nothing, fx paint is present.
    let png = seeded.project.join(PNG_REL);
    let decoded = image::open(&png).expect("png opens").to_rgba8();
    assert_eq!(decoded.dimensions(), (4, 3));
    assert_eq!(decoded.as_raw().as_slice(), expected_bytes.as_slice());
    assert_eq!(decoded.get_pixel(0, 0).0, CLEAR, "hidden base layer");
    assert_eq!(
        decoded.get_pixel(3, 2).0,
        [255, 0, 255, 255],
        "painted pixel"
    );

    // Independent read: sidecar is the oracle document; frame 0
    // pixels are exactly the seeded ones ("El primero sigue igual").
    let stored = load_sprite_sidecar(&seeded.sidecar).expect("sidecar re-reads");
    assert_eq!(stored, expected_doc);
    assert_eq!(rgba_bytes(&stored, 0), frame0_before);
}

/// AC1 (CLI axis): same case through scene-CLI dispatch.
#[test]
fn cli_regenerates_second_frame_like_service() {
    let seeded = seed("cli-ac1");
    let doc = fixture_doc();
    let ops = ac1_ops();
    let (expected_doc, expected_bytes) = oracle(&doc, &ops, 1);
    let ops_path = seeded.project.join("sprites/ops.json");
    std::fs::write(&ops_path, serde_json::to_string(&ops).unwrap()).unwrap();

    let result = execute(
        vec![
            "sprite-regenerate".to_string(),
            "--project-dir".to_string(),
            seeded.project.display().to_string(),
            "--sprite".to_string(),
            SPRITE_REL.to_string(),
            "--ops-file".to_string(),
            ops_path.display().to_string(),
            "--export-frame".to_string(),
            "1".to_string(),
            "--expected-revision".to_string(),
            seeded.revision.clone(),
            "--png-out".to_string(),
            PNG_REL.to_string(),
        ],
        ProcessorApply,
    );
    assert_eq!(result.exit_code, 0, "stderr: {}", result.stderr);
    let env: serde_json::Value = serde_json::from_str(&result.stdout).expect("envelope");
    assert_eq!(env["ok"], true);
    assert_eq!(env["command"], "sprite-regenerate");
    assert_eq!(env["reference"], SPRITE_REL);
    assert_eq!(env["revision_before"], seeded.revision);
    assert_eq!(env["ops_applied"], 2);
    assert_eq!(env["layers_per_frame"], serde_json::json!([2, 2]));
    assert_eq!(env["derived_only"], false);
    assert_eq!(env["pixels_hash"], revision_of_bytes(&expected_bytes));
    assert_eq!(env["revision_after"], sprite_revision(&expected_doc));

    let decoded = image::open(seeded.project.join(PNG_REL))
        .expect("png opens")
        .to_rgba8();
    assert_eq!(decoded.as_raw().as_slice(), expected_bytes.as_slice());
    assert_eq!(load_sprite_sidecar(&seeded.sidecar).unwrap(), expected_doc);
}

/// AC4 (file leg): a retouch paint on frame 0 lands only in its
/// own sheet cell; the neighbouring cell (frame 1) is exact.
#[test]
fn regenerate_isolates_sheet_cells() {
    let seeded = seed("svc-ac4");
    let doc = fixture_doc();
    let ops = vec![SpriteOp::Paint {
        frame: 0,
        layer: 1,
        x: 3,
        y: 2,
        color: [255, 0, 255, 255],
        brush: BrushSpec::default(),
    }];
    let mut req = request(&seeded, &ops);
    req.export_frame = 0;
    regenerate_sprite_frame(&req).expect("regenerate frame 0");

    let stored = load_sprite_sidecar(&seeded.sidecar).unwrap();
    let sheet = stored.export_sheet().unwrap();
    assert_eq!((sheet.cols, sheet.rows), (2, 1));
    let cell_px =
        |cell: u32, x: u32, y: u32| sheet.pixels[(y * sheet.width + cell * 4 + x) as usize];
    assert_eq!(
        cell_px(0, 3, 2),
        [255, 0, 255, 255],
        "retouch pixel in cell 0"
    );
    assert_eq!(cell_px(0, 0, 0), [255, 0, 0, 255], "base drawing intact");
    // Cell 1 (the neighbouring "celda 25") equals the seeded flatten.
    let seeded_flat1 = rgba_bytes(&doc, 1);
    for y in 0..3u32 {
        for x in 0..4u32 {
            let expected: [u8; 4] = seeded_flat1[((y * 4 + x) * 4) as usize..][..4]
                .try_into()
                .unwrap();
            assert_eq!(cell_px(1, x, y), expected, "cell 1 pixel ({x},{y})");
        }
    }
}

/// AC3: broken / missing / stale sources and invalid ops reject
/// naming the path where applicable, writing nothing: the last
/// valid PNG and the sidecar bytes survive untouched.
#[test]
fn rejections_name_path_and_preserve_last_valid_png() {
    // Broken sidecar (garbage JSON): error names the sidecar path.
    let seeded = seed("rej-broken");
    let png = seeded.project.join(PNG_REL);
    std::fs::write(&png, b"LAST-VALID-PNG").unwrap();
    std::fs::write(&seeded.sidecar, b"{not json").unwrap();
    let err = regenerate_sprite_frame(&request(&seeded, &ac1_ops())).unwrap_err();
    match &err {
        SpriteComposeExportError::InvalidInput(message) => {
            assert!(
                message.contains(seeded.sidecar.to_string_lossy().as_ref())
                    || message.contains(SPRITE_REL),
                "error must signal the source route: {message}"
            );
        }
        other => panic!("broken source must be InvalidInput, got {other:?}"),
    }
    assert_eq!(std::fs::read(&png).unwrap(), b"LAST-VALID-PNG");
    assert_eq!(std::fs::read(&seeded.sidecar).unwrap(), b"{not json");

    // Missing sidecar: OriginMissing carries the requested path.
    let seeded = seed("rej-missing");
    let png = seeded.project.join(PNG_REL);
    std::fs::write(&png, b"LAST-VALID-PNG").unwrap();
    let ops = ac1_ops();
    let mut req = request(&seeded, &ops);
    req.sprite = Path::new("sprites/nope.sprite.json");
    req.expected_revision = None;
    let err = regenerate_sprite_frame(&req).unwrap_err();
    match &err {
        SpriteComposeExportError::OriginMissing { path, .. } => {
            assert!(
                path.ends_with("sprites/nope.sprite.json"),
                "names path: {path:?}"
            );
        }
        other => panic!("missing source must be OriginMissing, got {other:?}"),
    }
    assert_eq!(std::fs::read(&png).unwrap(), b"LAST-VALID-PNG");

    // Stale revision + invalid op: nothing written either way.
    let seeded = seed("rej-stale-op");
    let png = seeded.project.join(PNG_REL);
    std::fs::write(&png, b"LAST-VALID-PNG").unwrap();
    let ops = ac1_ops();
    let mut req = request(&seeded, &ops);
    req.expected_revision =
        Some("0000000000000000000000000000000000000000000000000000000000000000");
    let err = regenerate_sprite_frame(&req).unwrap_err();
    assert!(
        matches!(err, SpriteComposeExportError::RevisionConflict { .. }),
        "stale revision digest: {err:?}"
    );
    let bad_ops = vec![SpriteOp::Paint {
        frame: 9,
        layer: 0,
        x: 0,
        y: 0,
        color: [0, 0, 0, 255],
        brush: BrushSpec::default(),
    }];
    let err = regenerate_sprite_frame(&request(&seeded, &bad_ops)).unwrap_err();
    assert!(
        matches!(err, SpriteComposeExportError::InvalidInput(_)),
        "invalid op digest: {err:?}"
    );
    assert_eq!(std::fs::read(&png).unwrap(), b"LAST-VALID-PNG");
    assert_eq!(
        std::fs::read(&seeded.sidecar).unwrap(),
        seeded.sidecar_bytes
    );
}

/// AC3 (derived leg): a bare-sheet import regenerates with
/// `derived_only: true` and one layer per frame — it is never
/// reported as an authored multilayer source. A legacy sidecar
/// without the field reports `derived_only: false`.
#[test]
fn derived_sheet_is_reported_derived_not_multilayer() {
    let seeded = seed("derived");
    // Sheet PNG: 8x2 holding two 4x2 cells.
    let sheet_path = seeded.project.join("sprites/sheet.png");
    let mut img = image::RgbaImage::new(8, 2);
    for x in 0..8 {
        img.put_pixel(x, 0, image::Rgba([10, 20, 30, 255]));
    }
    img.save(&sheet_path).unwrap();
    let derived = import_sprite_sheet_file(&sheet_path, 2, 1, 12).expect("sheet import");
    assert!(derived.derived_only);
    save_sprite_sidecar(&derived, &seeded.sidecar).expect("save derived sidecar");

    let ops = vec![SpriteOp::Paint {
        frame: 0,
        layer: 0,
        x: 1,
        y: 1,
        color: [255, 0, 255, 255],
        brush: BrushSpec::default(),
    }];
    let derived_revision = sprite_revision(&derived);
    let mut req = request(&seeded, &ops);
    req.expected_revision = Some(&derived_revision);
    req.export_frame = 0;
    let outcome = regenerate_sprite_frame(&req).expect("derived regenerate");
    assert!(
        outcome.derived_only,
        "derived source must stay labelled derived"
    );
    assert_eq!(outcome.layers_per_frame, vec![1, 1]);

    // Legacy sidecar (field stripped) loads as authored.
    let seeded2 = seed("derived-legacy");
    let mut value: serde_json::Value =
        serde_json::from_str(std::str::from_utf8(&seeded2.sidecar_bytes).unwrap()).unwrap();
    value.as_object_mut().unwrap().remove("derived_only");
    std::fs::write(&seeded2.sidecar, value.to_string()).unwrap();
    let legacy = load_sprite_sidecar(&seeded2.sidecar).unwrap();
    assert!(!legacy.derived_only);
    let outcome = regenerate_sprite_frame(&request(&seeded2, &[])).expect("legacy regenerate");
    assert!(!outcome.derived_only);
    assert_eq!(outcome.ops_applied, 0);
}
