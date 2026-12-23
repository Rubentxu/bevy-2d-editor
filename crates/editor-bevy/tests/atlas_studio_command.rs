//! TASK-220 (C14): `SetAtlasStudioState` processor contract.
//!
//! The command commits a validated atlas studio state into the
//! scene document and returns the previous state as its inverse,
//! so the document operation log undoes/redoes a repack exactly
//! like entity commands (undo restores the previous plan under
//! the same key). An invalid state is rejected before any mutation.

use std::collections::BTreeMap;

use editor_bevy::document::SceneDocument;
use editor_bevy::processor;
use editor_model::atlas::{AtlasSource, AtlasStudioState};
use editor_model::command::Command;
use editor_model::ids::StableId;

fn empty_doc() -> SceneDocument {
    SceneDocument {
        version: "0.1".to_string(),
        scene_id: "atlas-command".to_string(),
        name: "Atlas Command".to_string(),
        entities: Vec::new(),
        instances: BTreeMap::new(),
        extension_data: BTreeMap::new(),
    }
}

fn packed_state() -> AtlasStudioState {
    let mut state = AtlasStudioState::new();
    state
        .add_source(AtlasSource::new(StableId::new("hero"), 32, 24))
        .expect("adds hero");
    state
        .add_source(AtlasSource::new(StableId::new("tile"), 16, 16))
        .expect("adds tile");
    state.repack().expect("repacks");
    state
}

#[test]
fn set_atlas_studio_state_commits_inverts_and_undoes_repack() {
    let mut doc = empty_doc();
    let first = packed_state();
    let inverse = processor::apply(
        &mut doc,
        &Command::SetAtlasStudioState {
            state: Some(first.clone()),
        },
    )
    .expect("first commit");
    assert_eq!(doc.atlas_studio(), Some(first.clone()));
    assert_eq!(
        inverse,
        Command::SetAtlasStudioState { state: None },
        "inverse of the first commit clears the key"
    );

    // A repack with an added frame commits a new state; applying the
    // inverse (undo) restores the previous plan byte-for-byte.
    let mut second = first.clone();
    second
        .add_source(AtlasSource::new(StableId::new("extra"), 8, 8))
        .expect("adds extra");
    second.repack().expect("repacks second");
    let inverse2 = processor::apply(
        &mut doc,
        &Command::SetAtlasStudioState {
            state: Some(second.clone()),
        },
    )
    .expect("second commit");
    assert_eq!(doc.atlas_studio(), Some(second));
    processor::apply(&mut doc, &inverse2).expect("undo applies");
    assert_eq!(
        doc.atlas_studio(),
        Some(first),
        "undo restores the previous atlas plan"
    );
}

#[test]
fn invalid_atlas_studio_state_is_rejected_without_mutation() {
    let mut doc = empty_doc();
    let mut broken = packed_state();
    // Options extrusión > padding: invalid before any mutation.
    broken.options.extrude = 99;
    broken.options.padding = 1;
    let result = processor::apply(
        &mut doc,
        &Command::SetAtlasStudioState {
            state: Some(broken),
        },
    );
    assert!(result.is_err(), "invalid state must fail loud");
    assert!(doc.atlas_studio().is_none(), "document left untouched");
}
