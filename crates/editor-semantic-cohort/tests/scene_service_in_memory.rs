//! TASK-416 pure-cohort proof: one semantic `SceneService` use
//! case — guarded save (with its create/open setup) — driven over
//! the [`ProjectStore`] port with the in-memory store: no
//! filesystem, no concrete store dependency, no Bevy in this
//! crate's build graph (TASK-392 cohort rules).
//!
//! The same `SceneService` facade the CLI/MCP binaries consume
//! through `open_project` (filesystem-backed) here runs over
//! `Arc<dyn ProjectStore>`: CAS and persistence errors keep their
//! shared vocabulary (`already_exists`, `revision_conflict`,
//! `not_found`), the conflict names the winner's revision, and
//! the stored document stays byte-for-byte the winner's.

use std::sync::Arc;

use editor_application::InMemoryProjectStore;
use editor_application::ports::project_store::ProjectStore;
use editor_application::scene_service::{SceneService, SemanticError};
use editor_model::error_code::ErrorCode;
use serde_json::json;

const PATH: &str = "scenes/main.scene.json";

#[test]
fn guarded_save_semantics_over_in_memory_store_without_bevy() {
    let store: Arc<dyn ProjectStore> = Arc::new(InMemoryProjectStore::new());
    let service = SceneService::new(store).expect("service over in-memory store");

    // Create: exactly one creator; a duplicate is `already_exists`.
    let created = service
        .create(PATH, "scene-main", Some("Main".to_string()))
        .expect("create over in-memory store");
    assert_eq!(created.path, PATH);
    assert_eq!(created.scene_id, "scene-main");
    assert_eq!(created.entity_count, 0);

    let duplicate = service
        .create(PATH, "scene-main", None)
        .expect_err("duplicate create must lose");
    assert!(
        matches!(duplicate, SemanticError::AlreadyExists(_)),
        "expected AlreadyExists, got {duplicate:?}"
    );
    assert_eq!(duplicate.code(), ErrorCode::AlreadyExists);
    assert_eq!(duplicate.error_object()["code"], json!("already_exists"));

    // Guarded save from the observed revision wins and moves it.
    let (info, mut doc) = service.open(PATH).expect("reopen created scene");
    assert_eq!(info.revision, created.revision);
    doc.name = "Renamed".to_string();
    let saved = service
        .save(PATH, &doc, Some(&info.revision))
        .expect("guarded save with current revision");
    assert_ne!(saved.revision, info.revision);
    assert_eq!(saved.name, "Renamed");

    // Stale guarded save: typed conflict naming the winner's
    // revision; the stored document is untouched by the loser.
    let mut stale_doc = doc.clone();
    stale_doc.name = "StaleWriter".to_string();
    let conflict = service
        .save(PATH, &stale_doc, Some(&info.revision))
        .expect_err("stale guarded save must conflict");
    match &conflict {
        SemanticError::RevisionConflict {
            path,
            expected,
            actual,
        } => {
            assert_eq!(path, PATH);
            assert_eq!(expected, &info.revision);
            assert_eq!(actual.as_deref(), Some(saved.revision.as_str()));
        }
        other => panic!("expected RevisionConflict, got {other:?}"),
    }
    assert_eq!(conflict.code(), ErrorCode::RevisionConflict);
    let error = conflict.error_object();
    assert_eq!(error["code"], json!("revision_conflict"));
    assert_eq!(error["expected_revision"], json!(info.revision));
    assert_eq!(error["actual_revision"], json!(saved.revision));

    let (after, stored) = service.open(PATH).expect("winner bytes intact");
    assert_eq!(after.revision, saved.revision);
    assert_eq!(stored.name, "Renamed");

    // Persistence errors keep the shared vocabulary: a missing
    // scene surfaces as `not_found`, never a bare store error.
    let missing = service
        .get("scenes/nope.json")
        .expect_err("missing scene must be not_found");
    assert!(matches!(missing, SemanticError::NotFound(_)));
    assert_eq!(missing.code(), ErrorCode::NotFound);
    assert_eq!(missing.error_object()["code"], json!("not_found"));

    // Listing goes through the same port.
    let entries = service.list("scenes/").expect("list over in-memory store");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].path, PATH);
}
