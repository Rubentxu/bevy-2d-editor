//! TASK-9 AC2 — preview/play-mode via `EditorSessionPort` without Bevy.
//!
//! The real application `EditorSession` (in-memory store + fake clock) is
//! registered as `Arc<Mutex<dyn EditorSessionPort>>` in the model registry,
//! the same seam `editor-bevy` consumes in production. This test drives
//! Enter -> consume -> Exit -> consume through `runtime_play_mode_request_mut`
//! and writes `preview_inspector_mut`, asserting observable state on the
//! concrete application session. No `editor_bevy` import.

use std::sync::{Arc, Mutex};

use editor_application::{EditorSession, InMemoryProjectStore};
use editor_model::EditorSessionPort;
use editor_model::runtime::PlayModeRequest;
use editor_model::time::FakeClock;

#[test]
fn play_mode_enter_exit_and_preview_inspector_via_port() {
    let session = Arc::new(Mutex::new(EditorSession::new(
        Arc::new(InMemoryProjectStore::default()),
        Arc::new(FakeClock::new()),
    )));
    let port_session: Arc<Mutex<dyn EditorSessionPort>> = session.clone();
    editor_model::ports::register_editor_session(port_session);

    // Enter play mode via the port, then read it back.
    editor_model::ports::with_session_mut(|s| {
        *s.runtime_play_mode_request_mut() = Some(PlayModeRequest::Enter);
    })
    .expect("session registered");
    let req = editor_model::ports::with_session_mut(|s| s.runtime_play_mode_request_mut().clone())
        .expect("session registered")
        .expect("pending Enter request");
    assert!(matches!(req, PlayModeRequest::Enter), "got {req:?}");

    // Consumer pattern (preview_runtime): clear after handling.
    editor_model::ports::with_session_mut(|s| {
        *s.runtime_play_mode_request_mut() = None;
    })
    .expect("session registered");
    let req = editor_model::ports::with_session_mut(|s| s.runtime_play_mode_request_mut().clone())
        .expect("session registered");
    assert!(req.is_none(), "got {req:?}");

    // Preview inspector state written via the port is observable on the
    // concrete application session.
    editor_model::ports::with_session_mut(|s| {
        s.preview_inspector_mut().metrics = serde_json::json!({ "fps": 60 });
    })
    .expect("session registered");
    assert_eq!(
        session.lock().unwrap().preview_inspector().metrics["fps"],
        60
    );

    // Exit play mode via the port, read it back, and clear it.
    editor_model::ports::with_session_mut(|s| {
        *s.runtime_play_mode_request_mut() = Some(PlayModeRequest::Exit);
    })
    .expect("session registered");
    let req = editor_model::ports::with_session_mut(|s| s.runtime_play_mode_request_mut().clone())
        .expect("session registered")
        .expect("pending Exit request");
    assert!(matches!(req, PlayModeRequest::Exit), "got {req:?}");

    editor_model::ports::with_session_mut(|s| {
        *s.runtime_play_mode_request_mut() = None;
    })
    .expect("session registered");
    let req = editor_model::ports::with_session_mut(|s| s.runtime_play_mode_request_mut().clone())
        .expect("session registered");
    assert!(req.is_none(), "got {req:?}");
}
