//! TASK-223 (C17): `SetPhysicsStudioState` processor contract.
//!
//! The command commits a validated physics studio state into the
//! scene document and returns the previous state as its inverse,
//! so collider authoring/rebake undo/redo ride the document
//! operation log exactly like entity commands. An invalid state is
//! rejected before any mutation.
//!
//! TASK-772: a studio vertex drag is the atomic model operation
//! (`move_collider_vertex`, edit + rebake) committed as exactly one
//! `SetPhysicsStudioState`, so one undo restores source, baked
//! polygons and hash together; an invalid drag is refused by the
//! model op before any commit and the last valid state survives.

use std::collections::BTreeMap;

use editor_bevy::document::SceneDocument;
use editor_bevy::processor;
use editor_model::command::Command;
use editor_model::document::Vec2;
use editor_model::geometry::ColliderPolygon;
use editor_model::ids::StableId;
use editor_model::physics::{
    AuthoredCollider, BakeOptions, ColliderRole, ColliderSource, CollisionFilter, LAYER_PLAYER,
    LAYER_WORLD, PhysicsMaterial, PhysicsStudioState,
};

fn empty_doc() -> SceneDocument {
    SceneDocument {
        version: "0.1".to_string(),
        scene_id: "physics-command".to_string(),
        name: "Physics Command".to_string(),
        entities: Vec::new(),
        instances: BTreeMap::new(),
        extension_data: BTreeMap::new(),
    }
}

fn ground_collider() -> AuthoredCollider {
    AuthoredCollider::bake(
        StableId::new("ground-body"),
        Some(StableId::new("ground")),
        ColliderRole::Solid,
        PhysicsMaterial::default(),
        CollisionFilter::permissive(LAYER_WORLD).unwrap(),
        ColliderSource::Polygon(ColliderPolygon {
            points: vec![
                Vec2::new(0.0, 0.0),
                Vec2::new(10.0, 0.0),
                Vec2::new(10.0, 2.0),
                Vec2::new(0.0, 2.0),
            ],
        }),
        BakeOptions::default(),
    )
    .unwrap()
}

fn hero_collider() -> AuthoredCollider {
    AuthoredCollider::bake(
        StableId::new("hero-body"),
        Some(StableId::new("hero")),
        ColliderRole::Solid,
        PhysicsMaterial::default(),
        CollisionFilter::permissive(LAYER_PLAYER).unwrap(),
        ColliderSource::Capsule {
            a: Vec2::new(5.0, 4.0),
            b: Vec2::new(5.0, 7.0),
            radius: 1.0,
            segments_per_cap: 12,
        },
        BakeOptions::default(),
    )
    .unwrap()
}

fn state_with(colliders: Vec<AuthoredCollider>) -> PhysicsStudioState {
    let mut state = PhysicsStudioState::default();
    for c in colliders {
        state.add_collider(c).unwrap();
    }
    state
}

#[test]
fn set_physics_studio_state_commits_inverts_and_undoes() {
    let mut doc = empty_doc();
    let first = state_with(vec![ground_collider()]);
    let inverse = processor::apply(
        &mut doc,
        &Command::SetPhysicsStudioState {
            state: Some(first.clone()),
        },
    )
    .expect("first commit");
    assert_eq!(doc.physics_studio(), Some(first.clone()));
    assert_eq!(
        inverse,
        Command::SetPhysicsStudioState { state: None },
        "inverse of the first commit clears the key"
    );

    // Adding the hero collider commits a new state; undo restores it.
    let second = state_with(vec![ground_collider(), hero_collider()]);
    let inverse2 = processor::apply(
        &mut doc,
        &Command::SetPhysicsStudioState {
            state: Some(second.clone()),
        },
    )
    .expect("second commit");
    assert_eq!(doc.physics_studio(), Some(second));
    processor::apply(&mut doc, &inverse2).expect("undo applies");
    assert_eq!(
        doc.physics_studio(),
        Some(first),
        "undo restores the previous physics state"
    );
}

#[test]
fn invalid_physics_studio_state_is_rejected_without_mutation() {
    let mut doc = empty_doc();
    // Duplicate collider ids: invalid before any mutation.
    let dup = ground_collider();
    let broken = PhysicsStudioState {
        version: 1,
        colliders: vec![dup.clone(), dup],
    };
    let result = processor::apply(
        &mut doc,
        &Command::SetPhysicsStudioState {
            state: Some(broken),
        },
    );
    assert!(result.is_err(), "duplicate ids must fail loud");
    assert!(doc.physics_studio().is_none(), "document left untouched");

    // Tampered bake hash: also rejected at the command gate.
    let mut tampered = ground_collider();
    tampered.bake_hash = "ff".repeat(32);
    let broken = PhysicsStudioState {
        version: 1,
        colliders: vec![tampered],
    };
    let result = processor::apply(
        &mut doc,
        &Command::SetPhysicsStudioState {
            state: Some(broken),
        },
    );
    assert!(result.is_err(), "hash mismatch must fail loud");
    assert!(doc.physics_studio().is_none(), "document still untouched");
}

#[test]
fn vertex_drag_is_one_command_and_one_undo() {
    let mut doc = empty_doc();
    let first = state_with(vec![ground_collider()]);
    processor::apply(
        &mut doc,
        &Command::SetPhysicsStudioState {
            state: Some(first.clone()),
        },
    )
    .expect("initial commit");
    let first_hash = first.colliders[0].bake_hash.clone();

    // One studio drag: edit + rebake in the model, one commit.
    let mut dragged = first.clone();
    dragged
        .move_collider_vertex(
            &StableId::new("ground-body"),
            0,
            2,
            Vec2::new(12.0, 2.0),
        )
        .expect("valid drag");
    let inverse = processor::apply(
        &mut doc,
        &Command::SetPhysicsStudioState {
            state: Some(dragged),
        },
    )
    .expect("drag commit");
    let after = doc.physics_studio().expect("state stored");
    assert_ne!(after.colliders[0].bake_hash, first_hash);
    assert!(!after.colliders[0].is_stale());

    // Exactly one undo restores the pre-drag state (hash included).
    processor::apply(&mut doc, &inverse).expect("one undo");
    let restored = doc.physics_studio().expect("state after undo");
    assert_eq!(restored, first, "single undo restores source+bake+hash");

    // An invalid drag (vertex 2 onto vertex 0) is refused by the
    // model op naming the vertex; nothing reaches the processor
    // and the document keeps the last valid state (TASK-772 AC3).
    let mut broken = first.clone();
    let err = broken
        .move_collider_vertex(&StableId::new("ground-body"), 0, 2, Vec2::new(0.0, 0.0))
        .unwrap_err();
    assert!(
        err.to_string().contains("vertex 2"),
        "refusal names the vertex: {err}"
    );
    assert_eq!(broken, first, "model state untouched by refused drag");
    assert_eq!(
        doc.physics_studio(),
        Some(first),
        "document keeps the last valid result"
    );
}
