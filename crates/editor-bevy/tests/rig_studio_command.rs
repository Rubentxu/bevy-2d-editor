//! TASK-218 (C12): `SetRigStudioState` processor contract.
//!
//! The command commits a validated studio state into the scene
//! document and returns the previous state as its inverse, so
//! the document operation log undoes/redoes rig edits exactly
//! like entity commands. An invalid state is rejected before
//! any mutation.

use std::collections::BTreeMap;

use editor_bevy::document::SceneDocument;
use editor_bevy::processor;
use editor_model::command::Command;
use editor_model::rig_studio::RigStudioState;
use editor_model::rig_templates::{RigTemplateKind, RigTemplateParams};

fn empty_doc() -> SceneDocument {
    SceneDocument {
        version: "0.1".to_string(),
        scene_id: "rig-command".to_string(),
        name: "Rig Command".to_string(),
        entities: Vec::new(),
        instances: BTreeMap::new(),
        extension_data: BTreeMap::new(),
    }
}

fn biped() -> RigStudioState {
    RigStudioState::from_template(
        RigTemplateKind::Biped,
        &RigTemplateParams {
            size: 180.0,
            segments: 2,
            limb_pairs: 0,
            limb_segments: 0,
        },
        42,
    )
    .expect("biped studio")
}

#[test]
fn set_rig_studio_state_commits_and_inverts_to_previous() {
    let mut doc = empty_doc();
    let first = biped();
    let inverse = processor::apply(
        &mut doc,
        &Command::SetRigStudioState {
            state: Some(first.clone()),
        },
    )
    .expect("first commit");
    assert_eq!(doc.rig_studio(), Some(first.clone()));
    assert_eq!(
        inverse,
        Command::SetRigStudioState { state: None },
        "inverse of the first commit clears the key"
    );

    let mut second = first.clone();
    // TASK-258: the pose edit lands on the canonical instance
    // registry; the derived flat view is refreshed from it, so
    // the command's stored value equals this clone exactly.
    second.instances[0].pose = editor_model::rig::Pose::new("second");
    second.refresh_compat_view();
    let inverse2 = processor::apply(
        &mut doc,
        &Command::SetRigStudioState {
            state: Some(second.clone()),
        },
    )
    .expect("second commit");
    assert_eq!(inverse2, Command::SetRigStudioState { state: Some(first) });
    assert_eq!(doc.rig_studio(), Some(second));
}

#[test]
fn invalid_rig_studio_state_is_rejected_without_mutation() {
    let mut doc = empty_doc();
    let mut broken = biped();
    broken.active_skin = editor_model::ids::StableId::new("no-such-skin");
    let result = processor::apply(
        &mut doc,
        &Command::SetRigStudioState {
            state: Some(broken),
        },
    );
    assert!(result.is_err(), "invalid state must fail loud");
    assert!(doc.rig_studio().is_none(), "document left untouched");
}
