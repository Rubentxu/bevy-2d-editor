//! TASK-237 (R04) witness: the persisted rig studio materializes
//! into the real Bevy hierarchy — every instance spawned with its
//! own pose/skin/clip over the shared definition — and preview
//! (Bevy `GlobalTransform` propagation) coincides with the pure
//! headless model within [`RIG_RUNTIME_TOLERANCE`], clip events
//! exactly. Save/reopen through `SceneDocument` serde preserves
//! the state; despawn leaves zero rig residue.
//!
//! Path: `RigStudioState` (editor-model, definition/instance v2)
//! → [`spawn_rig_studio`] → `spawn_rig`/`spawn_slots`/
//! `spawn_skinned_mesh` (existing seams) → Bevy propagation.
//! Headless counterparts: `evaluate_fk_with_root`, `BoneClip`
//! sampling + `ClipEventCursor`, `deform_mesh`.
//!
//! NOT_RUN (declared): GPU pixel rendering of the spawned rig —
//! the witness is hierarchy + matrix/attribute equality, the
//! C04/C06/C07 pattern; no window/GPU harness is depended on here.
//!
//! Run: `bld rust cargo test -p editor-bevy --test rig_runtime`
//! (editor-bevy test builds need the ALSA shim env, see task).

use std::collections::BTreeMap;

use bevy::mesh::Mesh;
use bevy::prelude::*;
use bevy::sprite_render::ColorMaterial;
use bevy::transform::TransformPlugin;
use editor_bevy::rig::{RigBone, RigRoot};
use editor_bevy::rig_runtime::{
    RIG_INSTANCE_STAGGER_X, RIG_RUNTIME_TOLERANCE, RigInstanceRuntime, RigPreviewState,
    apply_instance_clip, apply_instance_pose, default_instance_transform, despawn_rig_instance,
    despawn_rig_studio, spawn_rig_studio, sync_rig_studio,
};
use editor_bevy::slots::RigSlot;
use editor_model::SceneDocument;
use editor_model::bone_clip::{
    BoneClip, BoneTrack, ClipEvent, ClipEventCursor, ClipMarker, Easing, FiredClipEvent, LoopMode,
};
use editor_model::document::Vec2;
use editor_model::geometry::Affine2D;
use editor_model::ids::StableId;
use editor_model::rig::{Pose, Skeleton, evaluate_fk_with_root};
use editor_model::rig_contract::rig_revision;
use editor_model::rig_studio::RigStudioState;
use editor_model::rig_templates::RigTemplateKind;
use editor_model::skinning::deform_mesh;

fn sid(s: &str) -> StableId {
    StableId::new(s)
}

fn build_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(TransformPlugin);
    app.insert_resource(Assets::<Mesh>::default());
    app.insert_resource(Assets::<ColorMaterial>::default());
    app
}

/// Template biped studio with a second instance of the same
/// definition. Instance A keeps rest pose; instance B poses the
/// first non-root bone. Returns (state, definition, bone).
fn two_instance_studio() -> (RigStudioState, StableId, StableId, StableId, StableId) {
    let kind = RigTemplateKind::Biped;
    let params = kind.default_params();
    let mut state = RigStudioState::from_template(kind, &params, 7).unwrap();
    let definition_id = state.definitions[0].id.clone();
    let instance_a = state.instances[0].id.clone();
    let bone = state.definitions[0]
        .skeleton
        .bones
        .iter()
        .find(|b| b.parent.is_some())
        .expect("template has a non-root bone")
        .id
        .clone();
    let instance_b = sid("hero_b");
    state
        .add_instance(&definition_id, instance_b.clone())
        .unwrap();
    state
        .set_instance_bone_rotation(&instance_b, &bone, 0.9, 0.0)
        .unwrap();
    (state, definition_id, instance_a, instance_b, bone)
}

fn world_affine(world: &World, entity: Entity) -> Affine2D {
    let global = world
        .get::<GlobalTransform>(entity)
        .expect("GlobalTransform");
    let m = global.to_matrix();
    Affine2D {
        a: m.x_axis.x,
        b: m.x_axis.y,
        c: m.y_axis.x,
        d: m.y_axis.y,
        e: m.w_axis.x,
        f: m.w_axis.y,
    }
}

/// Assert one live instance's Bevy globals equal pure FK under its
/// root offset, within the declared tolerance.
fn assert_instance_matches_pure(
    world: &World,
    live: &RigInstanceRuntime,
    skeleton: &Skeleton,
    pose: &Pose,
    root_index: usize,
    context: &str,
) {
    let root = Affine2D::translation(Vec2::new(root_index as f32 * RIG_INSTANCE_STAGGER_X, 0.0));
    let pure = evaluate_fk_with_root(skeleton, Some(pose), &root).unwrap();
    assert_eq!(live.rig.bones.len(), pure.len(), "{context}: bone count");
    for (id, expected) in &pure {
        let got = world_affine(world, live.rig.bones[id]);
        for (g, e, name) in [
            (got.a, expected.a, "a"),
            (got.b, expected.b, "b"),
            (got.c, expected.c, "c"),
            (got.d, expected.d, "d"),
            (got.e, expected.e, "e"),
            (got.f, expected.f, "f"),
        ] {
            assert!(
                (g - e).abs() <= RIG_RUNTIME_TOLERANCE,
                "{context}: bone {id} field {name}: bevy {g} vs pure {e}"
            );
        }
    }
}

fn bone_world_origin(world: &World, live: &RigInstanceRuntime, bone: &StableId) -> Vec2 {
    world_affine(world, live.rig.bones[bone]).apply(Vec2::new(0.0, 0.0))
}

fn local_transform_bits(world: &World, live: &RigInstanceRuntime) -> Vec<(StableId, [u32; 10])> {
    live.rig
        .bones
        .iter()
        .map(|(id, entity)| {
            let t = world.get::<Transform>(*entity).expect("Transform");
            let mut bits = [0u32; 10];
            for (slot, value) in bits.iter_mut().zip(
                t.translation
                    .to_array()
                    .iter()
                    .chain(t.rotation.to_array().iter())
                    .chain(t.scale.to_array().iter()),
            ) {
                *slot = value.to_bits();
            }
            (id.clone(), bits)
        })
        .collect()
}

fn rig_entity_counts(world: &mut World) -> (usize, usize, usize) {
    let roots = world.query::<&RigRoot>().iter(world).count();
    let bones = world.query::<&RigBone>().iter(world).count();
    let slots = world.query::<&RigSlot>().iter(world).count();
    (roots, bones, slots)
}

#[test]
fn two_instances_spawn_independently_with_distinct_poses() {
    let (state, definition_id, instance_a, instance_b, bone) = two_instance_studio();
    let def = state.definition(&definition_id).unwrap().clone();
    let pose_a = state.instance(&instance_a).unwrap().pose.clone();
    let pose_b = state.instance(&instance_b).unwrap().pose.clone();
    assert_ne!(pose_a, pose_b, "fixture poses must differ");

    let mut app = build_app();
    let mut runtime = spawn_rig_studio(app.world_mut(), &state, &|_, index| {
        default_instance_transform(index)
    })
    .unwrap();
    assert_eq!(runtime.len(), 2);
    app.update();

    // Sorted-id order places the instances at indexes 0 and 1
    // exactly as `state.instances` was built (A registered first,
    // B appended); resolve indexes from that order.
    let index_of = |id: &StableId| {
        state
            .instances
            .iter()
            .position(|i| &i.id == id)
            .expect("instance registered")
    };
    let (idx_a, idx_b) = (index_of(&instance_a), index_of(&instance_b));
    let live_a = runtime.get(&instance_a).unwrap();
    let live_b = runtime.get(&instance_b).unwrap();
    assert_instance_matches_pure(
        app.world(),
        live_a,
        &def.skeleton,
        &pose_a,
        idx_a,
        "A spawn",
    );
    assert_instance_matches_pure(
        app.world(),
        live_b,
        &def.skeleton,
        &pose_b,
        idx_b,
        "B spawn",
    );

    // Visible materialization: slots under bones for both, and the
    // skinned mesh entity when the definition carries one.
    assert!(!live_a.slots.slots.is_empty(), "A slots spawned");
    assert!(!live_b.slots.slots.is_empty(), "B slots spawned");
    if let Some(mesh) = &def.skinned_mesh {
        let entity_a = live_a.skinned_mesh.expect("A skinned mesh spawned");
        assert!(
            app.world().get::<Mesh2d>(entity_a).is_some(),
            "A skinned mesh carries Mesh2d"
        );
        // Stored positions equal the pure deformation at spawn.
        let deformed = deform_mesh(&def.skeleton, Some(&pose_a), mesh).unwrap();
        let mesh2d = app.world().get::<Mesh2d>(entity_a).unwrap();
        let stored = app
            .world()
            .resource::<Assets<Mesh>>()
            .get(&mesh2d.0)
            .expect("mesh asset");
        let positions = match stored.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(bevy::mesh::VertexAttributeValues::Float32x3(v)) => v.clone(),
            other => panic!("expected Float32x3, got {other:?}"),
        };
        assert_eq!(positions.len(), deformed.vertices.len());
        for (got, want) in positions.iter().zip(&deformed.vertices) {
            assert!((got[0] - want.x).abs() <= RIG_RUNTIME_TOLERANCE);
            assert!((got[1] - want.y).abs() <= RIG_RUNTIME_TOLERANCE);
        }
    }

    // Independence at rest: some root-relative bone origin differs
    // (a bone's own rotation moves its descendants, not itself), so
    // the instances are not stacked copies.
    let rel_origin = |live: &RigInstanceRuntime, idx: usize, id: &StableId| {
        let origin = bone_world_origin(app.world(), live, id);
        Vec2::new(origin.x - idx as f32 * RIG_INSTANCE_STAGGER_X, origin.y)
    };
    let diverges = def.skeleton.bones.iter().any(|b| {
        let a = rel_origin(live_a, idx_a, &b.id);
        let c = rel_origin(live_b, idx_b, &b.id);
        (a.x - c.x).abs() + (a.y - c.y).abs() > 1e-3
    });
    assert!(diverges, "poses must diverge somewhere in the chain");

    // Re-pose A only: B's local transforms stay bit-identical.
    let b_before = local_transform_bits(app.world(), live_b);
    let mut state2 = state.clone();
    state2
        .set_instance_bone_rotation(&instance_a, &bone, -0.7, 0.0)
        .unwrap();
    let pose_a2 = state2.instance(&instance_a).unwrap().pose.clone();
    apply_instance_pose(app.world_mut(), &runtime, &state2, &instance_a).unwrap();
    app.update();
    assert_instance_matches_pure(
        app.world(),
        runtime.get(&instance_a).unwrap(),
        &def.skeleton,
        &pose_a2,
        idx_a,
        "A re-posed",
    );
    assert_eq!(
        b_before,
        local_transform_bits(app.world(), runtime.get(&instance_b).unwrap()),
        "re-posing A must not write B"
    );

    // Despawning A leaves B fully intact and matching pure FK.
    assert!(despawn_rig_instance(
        app.world_mut(),
        &mut runtime,
        &instance_a
    ));
    app.update();
    let (roots, bones, _slots) = rig_entity_counts(app.world_mut());
    assert_eq!(roots, 1, "only B root remains");
    assert_eq!(bones, def.skeleton.bones.len(), "only B bones remain");
    assert_instance_matches_pure(
        app.world(),
        runtime.get(&instance_b).unwrap(),
        &def.skeleton,
        &pose_b,
        idx_b,
        "B after A despawn",
    );
}

fn swing_clip(bone: &StableId) -> BoneClip {
    let clip = BoneClip {
        name: "swing".into(),
        duration_ms: 1000.0,
        loop_mode: LoopMode::Once,
        tracks: vec![
            BoneTrack::new(bone.clone())
                .with_rotation_key(0.0, 0.0, Easing::Linear)
                .with_rotation_key(1000.0, 1.2, Easing::Linear),
        ],
        markers: vec![ClipMarker {
            name: "apex".into(),
            time_ms: 500.0,
        }],
        events: vec![
            ClipEvent::with_payload("step", 250.0, "left"),
            ClipEvent::new("land", 750.0),
        ],
    };
    clip.validate().unwrap();
    clip
}

#[test]
fn clip_animation_matches_headless_sampling_and_events() {
    let mut state = RigStudioState::from_template(
        RigTemplateKind::Biped,
        &RigTemplateKind::Biped.default_params(),
        7,
    )
    .unwrap();
    let definition_id = state.definitions[0].id.clone();
    let bone = state.definitions[0]
        .skeleton
        .bones
        .iter()
        .find(|b| b.parent.is_some())
        .unwrap()
        .id
        .clone();
    let clip = swing_clip(&bone);
    // TASK-258: clips are forged on the canonical instance.
    state.instances[0].clips.push(clip.clone());
    state.set_active_clip(Some("swing")).unwrap();
    let def = state.definition(&definition_id).unwrap().clone();
    let instance_id = state.instances[0].id.clone();

    let mut app = build_app();
    let mut runtime = spawn_rig_studio(app.world_mut(), &state, &|_, index| {
        default_instance_transform(index)
    })
    .unwrap();
    app.update();

    // Headless oracle: pure cursor over the same instants.
    let mut oracle = ClipEventCursor::new();
    let mut oracle_fired: Vec<FiredClipEvent> = Vec::new();
    let mut preview_fired: Vec<FiredClipEvent> = Vec::new();
    let mut origins: Vec<Vec2> = Vec::new();
    let mut snapshots: Vec<Vec<Vec2>> = Vec::new();
    for t in [100.0_f32, 400.0, 800.0] {
        let (pose, fired) =
            apply_instance_clip(app.world_mut(), &mut runtime, &state, &instance_id, t).unwrap();
        assert_eq!(
            pose,
            clip.sample(t).unwrap(),
            "preview pose == pure sample at {t}"
        );
        app.update();
        assert_instance_matches_pure(
            app.world(),
            runtime.get(&instance_id).unwrap(),
            &def.skeleton,
            &pose,
            0,
            &format!("clip at {t} ms"),
        );
        // Snapshot every bone origin: rotating the tracked bone
        // moves its descendants, so animation is measured chain-wide.
        let live = runtime.get(&instance_id).unwrap();
        origins.push(bone_world_origin(app.world(), live, &bone));
        snapshots.push(
            def.skeleton
                .bones
                .iter()
                .map(|b| bone_world_origin(app.world(), live, &b.id))
                .collect(),
        );
        oracle_fired.extend(oracle.advance_to(&clip, t));
        preview_fired.extend(fired);
    }
    // Animated: some bone moved between the first and last instant.
    let moved = snapshots[0]
        .iter()
        .zip(&snapshots[2])
        .any(|(a, c)| (a.x - c.x).abs() + (a.y - c.y).abs() > 1e-3);
    assert!(moved, "clip must animate the chain: {origins:?}");
    // Events: exact parity (discrete firings, one cursor definition).
    assert_eq!(
        preview_fired, oracle_fired,
        "preview fired events must equal headless cursor firings"
    );
    let names: Vec<&str> = preview_fired.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec!["step", "apex", "land"]);
    assert_eq!(preview_fired[0].payload.as_deref(), Some("left"));
}

#[test]
fn save_reopen_preserves_state_and_despawn_leaves_no_residue() {
    let (state, definition_id, instance_a, instance_b, bone) = two_instance_studio();
    let def = state.definition(&definition_id).unwrap().clone();

    // Save: document serde roundtrip (the persistence boundary).
    let mut doc = SceneDocument::default();
    doc.set_rig_studio(Some(state.clone()));
    let json = serde_json::to_string(&doc).unwrap();
    let reopened: SceneDocument = serde_json::from_str(&json).unwrap();
    let reopened_state = reopened.rig_studio().expect("rig studio survives reopen");
    assert_eq!(
        rig_revision(&reopened_state),
        rig_revision(&state),
        "save/reopen must preserve the studio revision"
    );
    for id in [&instance_a, &instance_b] {
        assert_eq!(
            reopened_state.instance(id).unwrap(),
            state.instance(id).unwrap(),
            "instance {id} preserved"
        );
    }

    // Reopen-spawn in a fresh world reproduces both instances.
    let mut app = build_app();
    let mut runtime = spawn_rig_studio(app.world_mut(), &reopened_state, &|_, index| {
        default_instance_transform(index)
    })
    .unwrap();
    app.update();
    for (index, inst) in reopened_state.instances.iter().enumerate() {
        assert_instance_matches_pure(
            app.world(),
            runtime.get(&inst.id).unwrap(),
            &def.skeleton,
            &inst.pose,
            index,
            &format!("reopened {}", inst.id),
        );
    }
    let _ = bone;

    // Despawn everything: no roots, bones, slots or mesh entities.
    let tracked: Vec<Entity> = runtime
        .instances
        .values()
        .flat_map(|live| {
            let mut entities = vec![live.rig.root];
            entities.extend(live.rig.bones.values().copied());
            entities.extend(live.slots.slots.values().copied());
            entities.extend(live.skinned_mesh);
            entities
        })
        .collect();
    despawn_rig_studio(app.world_mut(), &mut runtime);
    app.update();
    assert!(runtime.is_empty());
    let (roots, bones, slots) = rig_entity_counts(app.world_mut());
    assert_eq!(
        (roots, bones, slots),
        (0, 0, 0),
        "despawn must leave no rig residue"
    );
    for entity in tracked {
        assert!(
            app.world().get_entity(entity).is_err(),
            "{entity:?} must be gone after despawn"
        );
    }
}

#[test]
fn preview_sync_reconciles_on_revision_advances_clips_and_keeps_last_good() {
    let mut state = RigStudioState::from_template(
        RigTemplateKind::Biped,
        &RigTemplateKind::Biped.default_params(),
        7,
    )
    .unwrap();
    let bone = state.definitions[0]
        .skeleton
        .bones
        .iter()
        .find(|b| b.parent.is_some())
        .unwrap()
        .id
        .clone();
    state.instances[0].clips.push(swing_clip(&bone));
    state.set_active_clip(Some("swing")).unwrap();
    let instance_id = state.instances[0].id.clone();

    let mut app = build_app();
    let mut preview = RigPreviewState::default();
    let world = app.world_mut();
    sync_rig_studio(world, &mut preview, Some(&state), false, 0.0).unwrap();
    app.update();
    let root1 = preview
        .runtime
        .as_ref()
        .unwrap()
        .get(&instance_id)
        .unwrap()
        .rig
        .root;
    let bone_count = preview
        .runtime
        .as_ref()
        .unwrap()
        .get(&instance_id)
        .unwrap()
        .rig
        .bones
        .len();

    // Same revision: no respawn (same root entity, same bones).
    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), false, 0.0).unwrap();
    app.update();
    let root2 = preview
        .runtime
        .as_ref()
        .unwrap()
        .get(&instance_id)
        .unwrap()
        .rig
        .root;
    assert_eq!(root1, root2, "unchanged revision must not respawn");

    // Play-mode advance fires the crossed events into the readout.
    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), true, 300.0).unwrap();
    let names: Vec<&str> = preview
        .last_fired_events
        .iter()
        .map(|(_, e)| e.name.as_str())
        .collect();
    assert_eq!(names, vec!["step"], "300 ms advance crosses step@250");
    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), true, 500.0).unwrap();
    let names: Vec<&str> = preview
        .last_fired_events
        .iter()
        .map(|(_, e)| e.name.as_str())
        .collect();
    assert_eq!(
        names,
        vec!["apex", "land"],
        "800 ms total crosses apex+land"
    );
    assert_eq!(
        preview
            .runtime
            .as_ref()
            .unwrap()
            .get(&instance_id)
            .unwrap()
            .rig
            .bones
            .len(),
        bone_count
    );

    // Revision change (pose edit, TASK-259): incremental — the
    // same spawn is reposed in place, never respawned.
    state.set_bone_rotation(&bone, 0.3, 0.0).unwrap();
    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), false, 0.0).unwrap();
    app.update();
    assert!(
        app.world().get_entity(root1).is_ok(),
        "pose edit must preserve the live spawn entities"
    );
    let root_after_pose = preview
        .runtime
        .as_ref()
        .unwrap()
        .get(&instance_id)
        .unwrap()
        .rig
        .root;
    assert_eq!(root1, root_after_pose, "pose edit must not respawn");
    assert_eq!(
        preview.last_sync_report.reposed,
        vec![instance_id.clone()],
        "pose edit classified as reposed only"
    );
    assert!(
        preview.last_sync_report.spawned.is_empty()
            && preview.last_sync_report.rebuilt.is_empty()
            && preview.last_sync_report.despawned.is_empty(),
        "pose edit must not spawn/rebuild/despawn: {:?}",
        preview.last_sync_report
    );
    let (roots, _, _) = rig_entity_counts(app.world_mut());
    assert_eq!(roots, 1);
    let good_revision = preview.synced_revision.clone().expect("synced revision");
    let (_, _, slots_before) = rig_entity_counts(app.world_mut());

    // Invalid new state (TASK-259): typed error, last-known-good
    // runtime preserved intact, error visible, no retry loop.
    let mut broken = state.clone();
    broken.active_skin = sid("ghost_skin");
    broken.instances[0].active_skin = sid("ghost_skin");
    let err =
        sync_rig_studio(app.world_mut(), &mut preview, Some(&broken), false, 0.0).unwrap_err();
    assert!(
        matches!(err, editor_bevy::rig_runtime::RigRuntimeError::Studio(_)),
        "got {err:?}"
    );
    app.update();
    let (roots, bones, slots) = rig_entity_counts(app.world_mut());
    assert_eq!(
        (roots, bones, slots),
        (1, bone_count, slots_before),
        "rejected candidate must conserve the last-known-good runtime"
    );
    assert!(
        app.world().get_entity(root1).is_ok(),
        "last-known-good root survives a rejected candidate"
    );
    assert_eq!(
        preview.synced_revision.as_deref(),
        Some(good_revision.as_str()),
        "synced revision stays at the last-known-good state"
    );
    assert!(
        matches!(
            preview.last_error,
            Some(editor_bevy::rig_runtime::RigRuntimeError::Studio(_))
        ),
        "rejection must stay visible in the preview state, got {:?}",
        preview.last_error
    );
    sync_rig_studio(app.world_mut(), &mut preview, Some(&broken), false, 0.0).unwrap();
    let (roots, bones, slots) = rig_entity_counts(app.world_mut());
    assert_eq!(
        (roots, bones, slots),
        (1, bone_count, slots_before),
        "same rejected revision must not retry or disturb the runtime"
    );

    // Clearing the studio despawns everything.
    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), false, 0.0).unwrap();
    app.update();
    let (roots, _, _) = rig_entity_counts(app.world_mut());
    assert_eq!(roots, 1);
    sync_rig_studio(app.world_mut(), &mut preview, None, false, 0.0).unwrap();
    app.update();
    let (roots, bones, slots) = rig_entity_counts(app.world_mut());
    assert_eq!((roots, bones, slots), (0, 0, 0));
    assert!(preview.runtime.is_none());
    let _: BTreeMap<StableId, Pose> = BTreeMap::new();
}
