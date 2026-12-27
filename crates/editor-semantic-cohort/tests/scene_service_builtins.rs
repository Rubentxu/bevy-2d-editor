//! TASK-415 pure-cohort proof: built-in schema initialization is
//! explicit and mandatory for `SceneService`, with zero Bevy in
//! the build graph of this crate (TASK-392 cohort rules).
//!
//! - Negative: an empty built-in set refuses construction with
//!   the canonical `service_unavailable` code — no healthy-looking
//!   service silently missing its `editor.*` schemas.
//! - Normal startup: `open_project` seeds the six built-ins plus
//!   the two TASK-570 gameplay-kit schemas and authoring schema
//!   listing publishes them.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use editor_application::adapters::filesystem::FilesystemProjectStore;
use editor_application::scene_service::{SceneService, SemanticError};
use editor_model::error_code::ErrorCode;
use serde_json::json;

fn temp_dir(tag: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    std::env::temp_dir().join(format!(
        "bevy2d-task415-cohort-{tag}-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ))
}

#[test]
fn empty_builtins_refuse_construction_without_bevy() {
    let dir = temp_dir("empty");
    let store = Arc::new(FilesystemProjectStore::new(&dir).expect("temp store"));
    let error = SceneService::with_builtin_schemas(store, Vec::new())
        .expect_err("empty built-ins must not present as a healthy service");
    assert!(matches!(error, SemanticError::InitializationFailed(_)));
    assert_eq!(error.code(), ErrorCode::ServiceUnavailable);
    assert_eq!(error.error_object()["code"], json!("service_unavailable"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn open_project_normal_startup_lists_six_builtins_without_bevy() {
    let dir = temp_dir("normal");
    let service = SceneService::open_project(&dir).expect("normal startup");
    let schemas = service
        .list_component_schemas()
        .expect("schema list over fresh project");
    assert_eq!(
        schemas.len(),
        8,
        "six mandatory built-ins + two TASK-570 kit schemas: {schemas:?}"
    );
    for kit_id in ["game.PlayerController", "game.EnemyPatrol"] {
        assert!(
            schemas.iter().any(|s| s.type_id.as_str() == kit_id),
            "{kit_id} published at startup (TASK-570)"
        );
    }
    assert!(
        schemas
            .iter()
            .any(|s| s.type_id.as_str() == "editor.Transform2D"),
        "editor.Transform2D published at startup"
    );
    let _ = std::fs::remove_dir_all(dir);
}
