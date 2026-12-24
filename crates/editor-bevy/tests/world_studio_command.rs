//! TASK-225 (C19): `SetWorldStudioState` processor contract.
//!
//! The command commits a validated world studio state (generation
//! parameters, cell overrides, portals) into the scene document and
//! returns the previous state as its inverse, so generation settings
//! and hand edits undo/redo ride the document operation log exactly
//! like the C12/C14/C17 studio states. An invalid state (missing seed,
//! out-of-grid override) is rejected before any mutation.

use std::collections::BTreeMap;

use editor_bevy::document::SceneDocument;
use editor_bevy::processor;
use editor_model::command::Command;
use editor_model::principal::Principal;
use editor_model::time::Timestamp;
use editor_model::world_studio::{WorldGenParams, WorldStudioState};

fn empty_doc() -> SceneDocument {
    SceneDocument {
        version: "0.1".to_string(),
        scene_id: "world-command".to_string(),
        name: "World Command".to_string(),
        entities: Vec::new(),
        instances: BTreeMap::new(),
        extension_data: BTreeMap::new(),
    }
}

fn state_with_override() -> WorldStudioState {
    let mut state = WorldStudioState::default();
    state.params = Some(WorldGenParams::new(42, 32, 24));
    state
        .paint_override(
            (3, 4),
            5,
            Principal::User,
            Timestamp(77),
            "hand-dug pond".to_string(),
        )
        .unwrap();
    state
}

#[test]
fn set_world_studio_state_commits_inverts_and_undoes() {
    let mut doc = empty_doc();
    let first = state_with_override();
    let inverse = processor::apply(
        &mut doc,
        &Command::SetWorldStudioState {
            state: Some(first.clone()),
        },
    )
    .expect("first commit");
    assert_eq!(doc.world_studio(), Some(first.clone()));
    assert_eq!(
        inverse,
        Command::SetWorldStudioState { state: None },
        "inverse of the first commit clears the key"
    );

    let mut second = state_with_override();
    second
        .paint_override(
            (8, 9),
            4,
            Principal::User,
            Timestamp(78),
            "second edit".to_string(),
        )
        .unwrap();
    let inverse2 = processor::apply(
        &mut doc,
        &Command::SetWorldStudioState {
            state: Some(second.clone()),
        },
    )
    .expect("second commit");
    assert_eq!(doc.world_studio(), Some(second));
    processor::apply(&mut doc, &inverse2).expect("undo applies");
    assert_eq!(
        doc.world_studio(),
        Some(first),
        "undo restores the previous world state"
    );
}

#[test]
fn invalid_world_studio_state_is_rejected_without_mutation() {
    let mut doc = empty_doc();
    // Missing seed: generation params without a seed are invalid.
    let mut no_seed = WorldGenParams::new(1, 16, 16);
    no_seed.seed = None;
    let broken = WorldStudioState {
        params: Some(no_seed),
        ..WorldStudioState::default()
    };
    let result = processor::apply(
        &mut doc,
        &Command::SetWorldStudioState {
            state: Some(broken),
        },
    );
    assert!(result.is_err(), "missing seed must fail loud");
    assert!(doc.world_studio().is_none(), "document left untouched");

    // Override outside the generation grid.
    let mut broken = WorldStudioState::default();
    broken.params = Some(WorldGenParams::new(1, 16, 16));
    broken
        .overrides
        .push(editor_model::world_studio::CellOverride {
            cell: (99, 0),
            value: 3,
            identifier: None,
            author: Principal::User,
            at: Timestamp(1),
            reason: String::new(),
        });
    let result = processor::apply(
        &mut doc,
        &Command::SetWorldStudioState {
            state: Some(broken),
        },
    );
    assert!(result.is_err(), "out-of-grid override must fail loud");
    assert!(doc.world_studio().is_none(), "document still untouched");
}
