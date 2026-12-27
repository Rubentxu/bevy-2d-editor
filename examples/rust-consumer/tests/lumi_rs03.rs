//! TASK-624 (RS-03 R22) tests: LUMI and the examples generated
//! from Rust, compared against the frozen references.
//!
//! Oracles: the versioned fixtures under
//! `examples/lumi/sdk/project/` (TS build.mjs output, also
//! reproduced fresh in TASK-624), `examples/lumi/arte/`
//! (`receta.json` canonical RGBA hashes) and
//! `examples/lumi/campana/gravedad/project/scenes/` (Python
//! generar.py output, `--check` clean). Fixtures are read-only
//! here; the TS producers remain as reference, unexecuted.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::scene_service::SceneService;
use editor_model::revision::{revision_of_bytes, revision_of_json_value};
use rust_consumer::arte::{atlas_png, atlas_rgba};
use rust_consumer::campana::{GRAVITY_LEVELS, canonical_json, gravity_scene_json};
use rust_consumer::lumi::{LumiRequest, run_lumi};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Unique temp project directory, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "rust-consumer-lumi624-{tag}-{}-{n}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("temp project dir");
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

fn repo_examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

/// Frozen scene hash: `examples/lumi/sdk/project/` scene and a
/// fresh TS `build.mjs` run agree on this value (TASK-558/624).
const FROZEN_SCENE_SHA256: &str =
    "f6fb7f7788791d367b5bd46c52717bfb42d60d87b066d9518452b273737cd9a9";
/// Frozen atlas PNG hash (fixture bytes, receta `sha256_png`).
const FROZEN_PNG_SHA256: &str = "3918f59eccd0ba5efac78b13f072d9fd49b954939a10f245209d2895c53ff336";
/// Canonical atlas identity (receta `sha256_rgba`, seed 4201).
const RECETA_RGBA_4201: &str = "0a7c9bc50e80232f19f3b2535feba5dac799990ac006cdc51e7e2f0112670306";

#[test]
fn atlas_seed4201_matches_receta_rgba_and_png_shape() {
    let rgba = atlas_rgba(4201);
    assert_eq!(rgba.len(), 256 * 32 * 4);
    assert_eq!(revision_of_bytes(&rgba), RECETA_RGBA_4201);

    let png = atlas_png(4201).expect("png encode");
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "PNG signature");
    // IHDR is the first chunk: width/height at fixed offsets.
    assert_eq!(&png[12..16], b"IHDR");
    let width = u32::from_be_bytes(png[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(png[20..24].try_into().unwrap());
    assert_eq!((width, height), (256, 32));
}

#[test]
fn atlas_seed4202_differs_only_inside_tierra_cell() {
    let a = atlas_rgba(4201);
    let b = atlas_rgba(4202);
    assert_ne!(revision_of_bytes(&b), RECETA_RGBA_4201);
    let mut differing = 0usize;
    for y in 0..32 {
        for x in 0..256 {
            let i = (y * 256 + x) * 4;
            if a[i..i + 4] != b[i..i + 4] {
                differing += 1;
                assert!(
                    (160..192).contains(&x),
                    "seed must only change the tierra cell, pixel ({x},{y}) differs"
                );
            }
        }
    }
    assert!(differing > 0, "4202 must differ somewhere in tierra");
}

#[test]
fn lumi_build_with_fixture_atlas_is_byte_identical_to_frozen_project() {
    let fixtures = repo_examples().join("lumi/sdk/project");
    let atlas = std::fs::read(repo_examples().join("lumi/arte/lumi.png")).expect("fixture atlas");
    assert_eq!(revision_of_bytes(&atlas), FROZEN_PNG_SHA256);

    let dir = TempDir::new("fixture");
    let report = run_lumi(&LumiRequest::new(dir.path().to_path_buf(), atlas))
        .expect("lumi build must succeed in-process");
    assert_eq!(report.scene_sha256, FROZEN_SCENE_SHA256);
    assert_eq!(report.atlas_sha256, FROZEN_PNG_SHA256);
    assert_eq!(report.entity_count, 10);
    assert_eq!(report.clip_count, 6);
    assert!(report.reopen_identical);
    assert!(report.sidecar_consistent);
    assert!(report.wrong_type_rejected, "speed='abc' must be refused");
    assert!(report.stale_rejected, "stale save must be refused");
    assert!(report.duplicate_rejected, "duplicate id must be refused");
    assert!(report.undo_restored_bytes);
    assert_eq!(report.lumi_jump_force, 400.0);
    assert_eq!(report.lumi_speed, 200.0);

    // Byte-for-byte against the frozen fixture (scene + sidecar).
    let built = std::fs::read(dir.path().join("scenes/el-despertar.scene.json")).unwrap();
    let frozen = std::fs::read(fixtures.join("scenes/el-despertar.scene.json")).unwrap();
    assert_eq!(
        built, frozen,
        "scene bytes must equal the frozen TS-built fixture"
    );
    let built_meta = std::fs::read(dir.path().join("resources/lumi.png.meta.json")).unwrap();
    let frozen_meta = std::fs::read(fixtures.join("resources/lumi.png.meta.json")).unwrap();
    assert_eq!(
        built_meta, frozen_meta,
        "sidecar bytes must equal the frozen fixture"
    );
}

#[test]
fn lumi_build_with_generated_atlas_same_scene_canonical_pixels() {
    let dir = TempDir::new("generated");
    let png = atlas_png(4201).expect("generated atlas png");
    let report = run_lumi(&LumiRequest::new(dir.path().to_path_buf(), png.clone()))
        .expect("lumi build with generated atlas");
    // The scene document only references the atlas by id, so the
    // generated-atlas build lands on the same frozen scene hash.
    assert_eq!(report.scene_sha256, FROZEN_SCENE_SHA256);
    let stored = std::fs::read(dir.path().join("resources/lumi.png")).unwrap();
    assert_eq!(stored, png, "import must store the supplied bytes verbatim");
    assert_eq!(revision_of_bytes(&atlas_rgba(4201)), RECETA_RGBA_4201);
}

#[test]
fn atlas_replacement_under_same_name_preserves_id() {
    // Port of arte/check-sdk-import.mjs (TASK-556 AC3): import
    // seed 4201, re-import seed 4202 under the same name; the id
    // is conserved and only the stored pixels change.
    let dir = TempDir::new("replace");
    let service = SceneService::open_project(dir.path()).expect("service");
    let first = atlas_png(4201).unwrap();
    let info1 = service
        .import_asset_file("lumi.png", "image/png", &first)
        .expect("import 4201");
    assert_eq!(info1.id, "lumi.png");
    assert_eq!(info1.kind, "Texture");
    assert_eq!(
        std::fs::read(dir.path().join("resources/lumi.png")).unwrap(),
        first
    );

    let second = atlas_png(4202).unwrap();
    assert_ne!(first, second);
    let info2 = service
        .import_asset_file("lumi.png", "image/png", &second)
        .expect("import 4202 replacement");
    assert_eq!(
        info2.id, "lumi.png",
        "replacement must conserve the asset id"
    );
    assert_eq!(
        std::fs::read(dir.path().join("resources/lumi.png")).unwrap(),
        second
    );
}

#[test]
fn gravity_levels_match_committed_python_fixtures_canonically() {
    let scenes_dir = repo_examples().join("lumi/campana/gravedad/project/scenes");
    for level in &GRAVITY_LEVELS {
        let text = std::fs::read_to_string(scenes_dir.join(format!("{}.scene.json", level.id)))
            .unwrap_or_else(|e| panic!("read fixture {}: {e}", level.id));
        let committed: serde_json::Value = serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("parse fixture {}: {e}", level.id));
        let generated = gravity_scene_json(level);
        assert_eq!(
            canonical_json(&generated),
            canonical_json(&committed),
            "{}: generated scene must equal the committed fixture canonically",
            level.id
        );
        assert_eq!(
            revision_of_json_value(&generated),
            revision_of_json_value(&committed),
            "{}: canonical revision must match the committed fixture",
            level.id
        );
    }
}

#[test]
fn binary_runs_from_foreign_cwd_without_fixture_atlas() {
    let dir = TempDir::new("binary");
    let out = Command::new(env!("CARGO_BIN_EXE_lumi-despertar"))
        .args(["--project-dir", dir.path().to_str().expect("utf8 dir")])
        .current_dir(std::env::temp_dir())
        .output()
        .expect("run lumi-despertar binary");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "lumi binary failed: status={} stdout={stdout} stderr={stderr}",
        out.status
    );
    assert!(
        stdout.contains(&format!("scene_sha256={FROZEN_SCENE_SHA256}")),
        "stdout: {stdout}"
    );
    assert!(stdout.contains("entity_count=10"), "stdout: {stdout}");
    assert!(stdout.contains("OK LUMI"), "stdout: {stdout}");
    assert!(
        dir.path().join("scenes/el-despertar.scene.json").is_file(),
        "binary must create the scene under the argument project dir"
    );
}
