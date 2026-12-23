//! TASK-222 (C16): `SetSpriteStudioState` processor contract.
//!
//! The command commits a validated sprite studio state into the
//! scene document and returns the previous state as its inverse,
//! so GUI paint/erase/fill edits undo/redo through the document
//! operation log exactly like the rig/atlas studios. An invalid
//! state is rejected before any mutation.
//!
//! Homed in editor-application (not editor-bevy/tests like the C14
//! atlas twin) because editor-bevy's dev-dependency `bevy/audio`
//! needs libasound, absent in some worker environments — this way
//! the contract actually executes everywhere editor-application
//! tests run.

use std::collections::BTreeMap;

use editor_bevy::document::SceneDocument;
use editor_bevy::processor;
use editor_model::command::Command;
use editor_model::sprite::{SpriteDocument, SpriteStudioState};

fn empty_doc() -> SceneDocument {
    SceneDocument {
        version: "0.1".to_string(),
        scene_id: "sprite-command".to_string(),
        name: "Sprite Command".to_string(),
        entities: Vec::new(),
        instances: BTreeMap::new(),
        extension_data: BTreeMap::new(),
    }
}

fn painted_state() -> SpriteStudioState {
    let mut doc = SpriteDocument::new(4, 4, 12);
    doc.frames[0].layers[0].pixels[5] = [255, 0, 0, 255];
    SpriteStudioState::new(doc)
}

#[test]
fn set_sprite_studio_state_commits_inverts_and_undoes() {
    let mut doc = empty_doc();
    let first = painted_state();
    let inverse = processor::apply(
        &mut doc,
        &Command::SetSpriteStudioState {
            state: Some(first.clone()),
        },
    )
    .expect("first commit");
    assert_eq!(doc.sprite_studio(), Some(first.clone()));
    assert_eq!(
        inverse,
        Command::SetSpriteStudioState { state: None },
        "inverse of the first commit clears the key"
    );

    // A second state (one pixel more) commits; applying its inverse
    // (undo) restores the previous document byte-for-byte.
    let mut second_doc = first.document.clone();
    second_doc.frames[0].layers[0].pixels[6] = [0, 0, 255, 255];
    let second = SpriteStudioState::new(second_doc);
    let inverse2 = processor::apply(
        &mut doc,
        &Command::SetSpriteStudioState {
            state: Some(second.clone()),
        },
    )
    .expect("second commit");
    assert_eq!(doc.sprite_studio(), Some(second));
    processor::apply(&mut doc, &inverse2).expect("undo applies");
    assert_eq!(
        doc.sprite_studio(),
        Some(first),
        "undo restores the previous sprite document"
    );
}

#[test]
fn invalid_sprite_studio_state_is_rejected_without_mutation() {
    let mut doc = empty_doc();
    let mut broken = painted_state();
    // Truncated pixel buffer: invalid before any mutation.
    broken.document.frames[0].layers[0].pixels.pop();
    let result = processor::apply(
        &mut doc,
        &Command::SetSpriteStudioState {
            state: Some(broken),
        },
    );
    assert!(result.is_err(), "invalid state must fail loud");
    assert!(doc.sprite_studio().is_none(), "document left untouched");
}
