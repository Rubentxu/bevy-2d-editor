//! Document-backed playtest playback (TASK-283).
//!
//! The Bevy adapter implementation of the
//! [`editor_application::playtest::DocumentPlayback`] port:
//! builds the playback `App` for a user scene document — the
//! manual update stack under the shared systems bundle,
//! warm-up on the empty world, then the harness loader spawn
//! (`spawn_scene_asset` over the flat editor-scene conversion —
//! the exact construction `HeadlessRunner` and `play-scene` run
//! a user project with), then the match-state reset — and runs
//! the one `gameplay-runtime` replay core over it. No second
//! simulator: recording and playback share this construction
//! exactly as they did when it lived in `editor-application`
//! (TASK-267).

use bevy::prelude::App;
use editor_application::playtest::{
    DocumentPlayback, PlaytestError, document_world_fingerprint,
};
use editor_model::SceneDocument;
use gameplay_runtime::{
    InspectionOutcome, Replay, ReplayRecorder, TickInput, add_manual_update_stack,
    inspect_replay_with_window, reference_tick_dt, reset_match_state,
};

/// Build the playback `App` for a user scene document (MOVED
/// from `editor-application::playtest` in TASK-283; construction
/// verbatim).
///
/// Supported document subset (declared, loader-defined):
/// `editor.Name`, `editor.Transform2D`, `editor.Sprite2D`,
/// `editor.Visible`, `game.PlayerController`, `game.EnemyPatrol`
/// plus the name-implied markers (`Pickup`, `Hazard*`, `Goal`,
/// `Enemy`). Other components spawn no simulation behaviour —
/// they still enter `document_world_fingerprint`, so an
/// unexpected component can never share a fingerprint silently.
pub fn build_document_app(doc: &SceneDocument) -> Result<App, PlaytestError> {
    let value = serde_json::to_value(doc).map_err(|e| {
        PlaytestError::invalid_input(format!("scene document does not serialize: {e}"))
    })?;
    let asset = examples_bevy_harness::scene_asset_from_editor_scene_json(
        &value,
        &format!("scenes/{}", doc.scene_id),
    );
    let mut app = App::new();
    add_manual_update_stack(&mut app, reference_tick_dt(), true);
    app.update(); // warm-up on the empty world (HeadlessRunner order)
    examples_bevy_harness::loader::spawn_scene_asset(app.world_mut(), &asset);
    reset_match_state(app.world_mut());
    Ok(app)
}

/// Production [`DocumentPlayback`] implementation: every
/// document-backed playtest surface (CLI/SDK/MCP) reaches the
/// shared replay core through this one construction.
#[derive(Debug, Default)]
pub struct BevyDocumentPlayback;

impl DocumentPlayback for BevyDocumentPlayback {
    fn record_document(
        &self,
        doc: &SceneDocument,
        inputs: &[TickInput],
    ) -> Result<Replay, PlaytestError> {
        let mut app = build_document_app(doc)?;
        let mut recorder =
            ReplayRecorder::new(document_world_fingerprint(doc), reference_tick_dt());
        for input in inputs {
            recorder.record_tick(&mut app, *input);
        }
        recorder.finish_with_app(&app).map_err(PlaytestError::from)
    }

    fn inspect_document(
        &self,
        replay: &Replay,
        doc: &SceneDocument,
        window_radius: u64,
    ) -> Result<InspectionOutcome, PlaytestError> {
        let mut app = build_document_app(doc)?;
        let fingerprint = document_world_fingerprint(doc);
        inspect_replay_with_window(&mut app, replay, &fingerprint, window_radius)
            .map_err(PlaytestError::from)
    }
}
