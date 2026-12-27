//! TASK-620 tests for the external Rust consumer.
//!
//! The library test drives [`rust_consumer::run_scenario`] fully
//! in-process (no editor binary, no Node, no render); the binary
//! smoke test launches only this consumer's own binary with a
//! project directory by argument, from a foreign working directory.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rust_consumer::{ScenarioRequest, run_scenario};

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
            "rust-consumer-{tag}-{}-{n}-{nanos}",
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

#[test]
fn roundtrip_in_process_stable_identity_and_stale_guards() {
    let dir = TempDir::new("roundtrip");
    let report = run_scenario(&ScenarioRequest::new(dir.path().to_path_buf()))
        .expect("consumer roundtrip must succeed in-process");

    // AC1: created, edited, saved, reopened with stable identity.
    assert_eq!(report.scene_id, "rs01-main");
    assert_eq!(report.scene_path, "scenes/rs01.scene.json");
    assert_eq!(report.entity_count, 1);
    assert_eq!(report.entity_id, "hero");
    assert_eq!(report.hero_translation_x, 0.0);
    assert!(report.stored_bytes > 0);
    assert_ne!(report.created_revision, report.final_revision);

    // AC2 (store side): stale writes rejected, undo restored bytes.
    assert!(
        report.stale_authoring_rejected,
        "stale authoring edit must conflict"
    );
    assert!(report.stale_save_rejected, "stale save must conflict");
    assert!(
        report.undo_restored_bytes,
        "undo must restore pre-edit bytes"
    );

    // The scene file is the canonical project format on disk.
    let stored = std::fs::read(dir.path().join(&report.scene_path)).expect("stored scene file");
    assert_eq!(stored.len(), report.stored_bytes);
    let text = String::from_utf8(stored).expect("scene file is UTF-8 JSON");
    assert!(
        text.contains("\"scene_id\": \"rs01-main\""),
        "stored scene: {text}"
    );
    assert!(
        text.contains("\"hero\""),
        "stored scene holds the hero entity"
    );
}

#[test]
fn binary_runs_from_foreign_cwd_with_path_arguments() {
    let dir = TempDir::new("binary");
    let out = Command::new(env!("CARGO_BIN_EXE_rust-consumer"))
        .arg("--project-dir")
        .arg(dir.path().as_os_str())
        .current_dir(std::env::temp_dir())
        .output()
        .expect("run consumer binary");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "consumer binary failed: status={} stdout={stdout} stderr={stderr}",
        out.status
    );
    assert!(stdout.contains("scene_id=rs01-main"), "stdout: {stdout}");
    assert!(
        stdout.contains("stale_save_rejected=true"),
        "stdout: {stdout}"
    );
    assert!(
        stdout.contains("undo_restored_bytes=true"),
        "stdout: {stdout}"
    );
    assert!(stdout.contains("OK consumidor"), "stdout: {stdout}");
    assert!(
        dir.path().join("scenes/rs01.scene.json").is_file(),
        "binary must create the scene under the argument project dir"
    );
}
