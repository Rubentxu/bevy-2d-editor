//! TASK-259 (F02) witness: `sync_rig_studio` reconciles the
//! Bevy runtime incrementally per instance and change kind —
//! never by respawning the studio — and a rejected candidate
//! conserves the last-known-good runtime with the error visible.
//!
//! The primary witness is entity identity: an edit must leave
//! every unaffected entity (roots, bones, slots, skinned mesh)
//! exactly in place, while the affected instance matches the
//! pure headless model within [`RIG_RUNTIME_TOLERANCE`]. The
//! classification is cross-checked against
//! [`RigPreviewState::last_sync_report`], and playback continuity
//! is witnessed by exact clip-event firings across edits. One
//! test measures edit cost with a declared method (see
//! `incremental_pose_sync_cost_vs_full_respawn`).
//!
//! NOT_RUN (declared): GPU pixel rendering of the spawned rig —
//! same boundary as `tests/rig_runtime.rs` (hierarchy + matrix
//! equality is the witness; no window/GPU harness is depended on).
//!
//! Run: `bld rust cargo test -p editor-bevy --test rig_runtime_incremental`
//! (editor-bevy test builds need the ALSA shim env, see task).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bevy::mesh::Mesh;
use bevy::prelude::*;
use bevy::sprite_render::ColorMaterial;
use bevy::transform::TransformPlugin;
use editor_bevy::rig::RigRoot;
use editor_bevy::PlayMode;
use editor_bevy::rig_runtime::{
    RIG_INSTANCE_STAGGER_X, RIG_RUNTIME_TOLERANCE, RigInstanceRuntime, RigPreviewState,
    RigRuntimeError, default_instance_transform, despawn_rig_studio, spawn_rig_studio,
    sync_rig_studio, sync_rig_studio_preview,
};
use editor_application::{EditorSession, InMemoryProjectStore};
use editor_model::bone_clip::{
    BoneClip, BoneTrack, ClipEvent, ClipMarker, Easing, LoopMode,
};
use editor_model::document::{SceneDocument, Vec2};
use editor_model::geometry::Affine2D;
use editor_model::ids::{LocalId, StableId};
use editor_model::time::FakeClock;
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
/// definition (instance B poses the first non-root bone).
/// Returns (state, definition, instance_a, instance_b, bone).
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

/// Assert one live instance's Bevy globals equal pure FK under
/// its root offset, within the declared tolerance.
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

/// Every entity an instance spawn owns, as sets: identity is
/// the incremental-reconciliation witness.
#[derive(Debug, PartialEq, Eq)]
struct InstanceEntities {
    root: Entity,
    bones: BTreeSet<Entity>,
    slots: BTreeSet<Entity>,
    skinned: Option<Entity>,
}

fn snapshot(live: &RigInstanceRuntime) -> InstanceEntities {
    InstanceEntities {
        root: live.rig.root,
        bones: live.rig.bones.values().copied().collect(),
        slots: live.slots.slots.values().copied().collect(),
        skinned: live.skinned_mesh,
    }
}

fn assert_all_alive(world: &World, snap: &InstanceEntities, context: &str) {
    for entity in [snap.root]
        .into_iter()
        .chain(snap.bones.iter().copied())
        .chain(snap.slots.iter().copied())
        .chain(snap.skinned)
    {
        assert!(
            world.get_entity(entity).is_ok(),
            "{context}: entity {entity:?} must still be live"
        );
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
fn bone_edit_preserves_every_unaffected_entity() {
    let (state, definition_id, instance_a, instance_b, bone) = two_instance_studio();
    let def = state.definition(&definition_id).unwrap().clone();

    let mut app = build_app();
    let mut preview = RigPreviewState::default();
    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), false, 0.0).unwrap();
    app.update();
    assert_eq!(
        preview.last_sync_report.spawned.len(),
        2,
        "first materialization spawns both instances: {:?}",
        preview.last_sync_report
    );

    let snap_a = snapshot(preview.runtime.as_ref().unwrap().get(&instance_a).unwrap());
    let snap_b = snapshot(preview.runtime.as_ref().unwrap().get(&instance_b).unwrap());
    let b_bits = local_transform_bits(
        app.world(),
        preview.runtime.as_ref().unwrap().get(&instance_b).unwrap(),
    );
    let a_origins_before: Vec<Vec2> = def
        .skeleton
        .bones
        .iter()
        .map(|b| {
            bone_world_origin(
                app.world(),
                preview.runtime.as_ref().unwrap().get(&instance_a).unwrap(),
                &b.id,
            )
        })
        .collect();

    // Pose-only edit on A (the headline TASK-259 case).
    let mut edited = state.clone();
    edited
        .set_instance_bone_rotation(&instance_a, &bone, -0.7, 0.0)
        .unwrap();
    let pose_a2 = edited.instance(&instance_a).unwrap().pose.clone();
    sync_rig_studio(app.world_mut(), &mut preview, Some(&edited), false, 0.0).unwrap();
    app.update();

    // Identity: no entity of either instance was created or
    // destroyed — the pose path writes transforms only.
    let runtime = preview.runtime.as_ref().unwrap();
    assert_eq!(
        snapshot(runtime.get(&instance_a).unwrap()),
        snap_a,
        "pose edit must preserve every entity of the edited instance"
    );
    assert_eq!(
        snapshot(runtime.get(&instance_b).unwrap()),
        snap_b,
        "pose edit must preserve every entity of the sibling instance"
    );
    assert_eq!(
        preview.last_sync_report.reposed,
        vec![instance_a.clone()],
        "classification: only A reposed"
    );
    assert_eq!(
        preview.last_sync_report.unchanged,
        vec![instance_b.clone()],
        "classification: B untouched"
    );
    assert!(
        preview.last_sync_report.spawned.is_empty()
            && preview.last_sync_report.rebuilt.is_empty()
            && preview.last_sync_report.despawned.is_empty()
            && preview.last_sync_report.reskinned.is_empty()
            && preview.last_sync_report.clip_updated.is_empty(),
        "pose edit does no spawn/rebuild/skin/clip work: {:?}",
        preview.last_sync_report
    );

    // Effect: A moved to the new pure pose; B byte-identical.
    assert_instance_matches_pure(
        app.world(),
        runtime.get(&instance_a).unwrap(),
        &def.skeleton,
        &pose_a2,
        0,
        "A after bone edit",
    );
    assert_eq!(
        b_bits,
        local_transform_bits(app.world(), runtime.get(&instance_b).unwrap()),
        "bone edit on A must not write B transforms"
    );
    let a_origins_after: Vec<Vec2> = def
        .skeleton
        .bones
        .iter()
        .map(|b| bone_world_origin(app.world(), runtime.get(&instance_a).unwrap(), &b.id))
        .collect();
    let moved = a_origins_before
        .iter()
        .zip(&a_origins_after)
        .any(|(x, y)| (x.x - y.x).abs() + (x.y - y.y).abs() > 1e-3);
    assert!(moved, "the bone edit must actually move A's chain");
}

#[test]
fn invalid_candidate_keeps_last_good_runtime_and_visible_error() {
    let (state, definition_id, instance_a, instance_b, _bone) = two_instance_studio();
    let def = state.definition(&definition_id).unwrap().clone();
    let pose_a = state.instance(&instance_a).unwrap().pose.clone();
    let pose_b = state.instance(&instance_b).unwrap().pose.clone();

    let mut app = build_app();
    let mut preview = RigPreviewState::default();
    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), false, 0.0).unwrap();
    app.update();
    let snap_a = snapshot(preview.runtime.as_ref().unwrap().get(&instance_a).unwrap());
    let snap_b = snapshot(preview.runtime.as_ref().unwrap().get(&instance_b).unwrap());
    let good_revision = preview.synced_revision.clone().unwrap();
    assert_eq!(good_revision, rig_revision(&state));

    // Rejected candidate: unknown active skin on B (B is the
    // selected instance, so the flat view carries it too).
    let mut broken = state.clone();
    broken.instance_mut(&instance_b).unwrap().active_skin = sid("ghost_skin");
    broken.refresh_compat_view();
    let err =
        sync_rig_studio(app.world_mut(), &mut preview, Some(&broken), false, 0.0).unwrap_err();
    assert!(
        matches!(err, RigRuntimeError::Studio(_)),
        "typed studio rejection expected, got {err:?}"
    );
    app.update();

    // Last-known-good: same entities, same pure poses, same
    // synced revision, error visible, playhead untouched.
    let runtime = preview.runtime.as_ref().expect("runtime conserved");
    assert_eq!(snapshot(runtime.get(&instance_a).unwrap()), snap_a);
    assert_eq!(snapshot(runtime.get(&instance_b).unwrap()), snap_b);
    assert_all_alive(app.world(), &snap_a, "A after rejection");
    assert_all_alive(app.world(), &snap_b, "B after rejection");
    assert_instance_matches_pure(
        app.world(),
        runtime.get(&instance_a).unwrap(),
        &def.skeleton,
        &pose_a,
        0,
        "A last-good",
    );
    assert_instance_matches_pure(
        app.world(),
        runtime.get(&instance_b).unwrap(),
        &def.skeleton,
        &pose_b,
        1,
        "B last-good",
    );
    assert_eq!(
        preview.synced_revision.as_deref(),
        Some(good_revision.as_str())
    );
    assert!(matches!(preview.last_error, Some(RigRuntimeError::Studio(_))));
    assert_eq!(preview.playhead_ms, 0.0);

    // Same rejected revision: no retry, no disturbance.
    sync_rig_studio(app.world_mut(), &mut preview, Some(&broken), false, 0.0).unwrap();
    app.update();
    let runtime = preview.runtime.as_ref().unwrap();
    assert_eq!(snapshot(runtime.get(&instance_a).unwrap()), snap_a);
    assert_eq!(snapshot(runtime.get(&instance_b).unwrap()), snap_b);

    // Re-presenting the good state clears the visible error and
    // leaves every entity in place.
    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), false, 0.0).unwrap();
    app.update();
    assert!(preview.last_error.is_none(), "recovery clears the error");
    let runtime = preview.runtime.as_ref().unwrap();
    assert_eq!(snapshot(runtime.get(&instance_a).unwrap()), snap_a);
    assert_eq!(snapshot(runtime.get(&instance_b).unwrap()), snap_b);
    assert_eq!(
        preview.last_sync_report.unchanged,
        vec![instance_a.clone(), instance_b.clone()]
    );
}

#[test]
fn skin_change_swaps_only_slot_entities() {
    let kind = RigTemplateKind::Biped;
    let mut state =
        RigStudioState::from_template(kind, &kind.default_params(), 7).unwrap();
    let definition_id = state.definitions[0].id.clone();
    let instance_a = state.instances[0].id.clone();
    let def = state.definition(&definition_id).unwrap().clone();

    let mut app = build_app();
    let mut preview = RigPreviewState::default();
    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), false, 0.0).unwrap();
    app.update();
    let live = preview.runtime.as_ref().unwrap().get(&instance_a).unwrap();
    assert!(!live.slots.slots.is_empty(), "fixture skin must be visible");
    let snap_before = snapshot(live);

    // Step 1: register a second skin (same entries, new id) on
    // the definition. A slot_rig change is structural, so this
    // sync rebuilds the affected rig — the classification
    // boundary the skin-only step below must not cross.
    let alt_skin = sid("alt_skin");
    let mut alt = def.slot_rig.skins[0].clone();
    alt.id = alt_skin.clone();
    alt.name = "Alt".into();
    state
        .definition_mut(&definition_id)
        .unwrap()
        .slot_rig
        .skins
        .push(alt);
    state.refresh_compat_view();
    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), false, 0.0).unwrap();
    app.update();
    assert_eq!(
        preview.last_sync_report.rebuilt,
        vec![instance_a.clone()],
        "registering a skin is structural: {:?}",
        preview.last_sync_report
    );
    let snap_registered = snapshot(preview.runtime.as_ref().unwrap().get(&instance_a).unwrap());
    assert_ne!(
        snap_registered.root, snap_before.root,
        "structural change rebuilt the rig root"
    );

    // Step 2: switch the active skin only.
    state
        .instance_mut(&instance_a)
        .unwrap()
        .active_skin = alt_skin.clone();
    state.refresh_compat_view();
    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), false, 0.0).unwrap();
    app.update();

    let live = preview.runtime.as_ref().unwrap().get(&instance_a).unwrap();
    assert_eq!(live.slots.skin_id, alt_skin, "new skin is live");
    assert_eq!(live.rig.root, snap_registered.root, "root preserved");
    assert_eq!(
        snapshot(live).bones,
        snap_registered.bones,
        "bone entities preserved across a skin swap"
    );
    assert_eq!(snapshot(live).skinned, snap_registered.skinned);
    let new_slots = snapshot(live).slots;
    assert!(
        new_slots.is_disjoint(&snap_registered.slots),
        "skin swap respawns the slot set (old {snap_registered:?}, new {new_slots:?})"
    );
    for entity in &snap_registered.slots {
        assert!(
            app.world().get_entity(*entity).is_err(),
            "old skin slot {entity:?} must be despawned"
        );
    }
    assert_eq!(
        preview.last_sync_report.reskinned,
        vec![instance_a.clone()],
        "classification: reskinned only"
    );
    assert!(
        preview.last_sync_report.spawned.is_empty()
            && preview.last_sync_report.rebuilt.is_empty()
            && preview.last_sync_report.despawned.is_empty()
            && preview.last_sync_report.reposed.is_empty(),
        "skin swap does no spawn/rebuild/pose work: {:?}",
        preview.last_sync_report
    );
    assert_instance_matches_pure(
        app.world(),
        live,
        &def.skeleton,
        &state.instance(&instance_a).unwrap().pose.clone(),
        0,
        "A after skin swap",
    );
}

#[test]
fn new_instance_spawns_alone_and_removal_despawns_alone() {
    let kind = RigTemplateKind::Biped;
    let mut state =
        RigStudioState::from_template(kind, &kind.default_params(), 7).unwrap();
    let definition_id = state.definitions[0].id.clone();
    let instance_a = state.instances[0].id.clone();
    let def = state.definition(&definition_id).unwrap().clone();

    let mut app = build_app();
    let mut preview = RigPreviewState::default();
    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), false, 0.0).unwrap();
    app.update();
    let snap_a = snapshot(preview.runtime.as_ref().unwrap().get(&instance_a).unwrap());

    // Adding B also switches the editor selection to B
    // (`add_instance` selects): neither may respawn A.
    let instance_b = sid("hero_b");
    state
        .add_instance(&definition_id, instance_b.clone())
        .unwrap();
    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), false, 0.0).unwrap();
    app.update();
    let runtime = preview.runtime.as_ref().unwrap();
    assert_eq!(
        snapshot(runtime.get(&instance_a).unwrap()),
        snap_a,
        "adding a sibling (and selecting it) must not touch A"
    );
    assert_eq!(preview.last_sync_report.spawned, vec![instance_b.clone()]);
    assert_eq!(
        preview.last_sync_report.unchanged,
        vec![instance_a.clone()]
    );
    assert_instance_matches_pure(
        app.world(),
        runtime.get(&instance_b).unwrap(),
        &def.skeleton,
        &state.instance(&instance_b).unwrap().pose.clone(),
        1,
        "B spawn",
    );
    let snap_b = snapshot(runtime.get(&instance_b).unwrap());
    let roots = app.world_mut().query::<&RigRoot>().iter(app.world()).count();
    assert_eq!(roots, 2);

    // Removal despawns B alone.
    let mut trimmed = state.clone();
    trimmed.instances.retain(|inst| inst.id != instance_b);
    trimmed.selected_instance = Some(instance_a.clone());
    trimmed.refresh_compat_view();
    trimmed.validate().unwrap();
    sync_rig_studio(app.world_mut(), &mut preview, Some(&trimmed), false, 0.0).unwrap();
    app.update();
    let runtime = preview.runtime.as_ref().unwrap();
    assert!(runtime.get(&instance_b).is_none(), "B unregistered");
    assert_eq!(
        snapshot(runtime.get(&instance_a).unwrap()),
        snap_a,
        "removing B must not touch A"
    );
    assert_eq!(
        preview.last_sync_report.despawned,
        vec![instance_b.clone()]
    );
    assert_eq!(
        preview.last_sync_report.unchanged,
        vec![instance_a.clone()]
    );
    assert_all_alive(app.world(), &snap_a, "A after B removal");
    for entity in [snap_b.root]
        .into_iter()
        .chain(snap_b.bones.iter().copied())
        .chain(snap_b.slots.iter().copied())
        .chain(snap_b.skinned)
    {
        assert!(
            app.world().get_entity(entity).is_err(),
            "removed instance entity {entity:?} must be gone"
        );
    }
    let roots = app.world_mut().query::<&RigRoot>().iter(app.world()).count();
    assert_eq!(roots, 1);
}

#[test]
fn topological_change_rebuilds_only_affected_definition_instances() {
    let kind = RigTemplateKind::Biped;
    let mut state =
        RigStudioState::from_template(kind, &kind.default_params(), 7).unwrap();
    let def_one = state.definitions[0].id.clone();
    let instance_a = state.instances[0].id.clone();

    // A second definition (structure cloned, own identity) with
    // its own instance B: the unaffected control.
    let def_two = sid("def_two");
    let mut cloned = state.definition(&def_one).unwrap().clone();
    cloned.id = def_two.clone();
    cloned.skeleton.name = "rig_two".into();
    state.definitions.push(cloned);
    let instance_b = sid("hero_b");
    state.add_instance(&def_two, instance_b.clone()).unwrap();

    let skeleton_one_before = state.definition(&def_one).unwrap().skeleton.clone();
    let skeleton_two = state.definition(&def_two).unwrap().skeleton.clone();
    let pose_a = state.instance(&instance_a).unwrap().pose.clone();
    let pose_b = state.instance(&instance_b).unwrap().pose.clone();

    let mut app = build_app();
    let mut preview = RigPreviewState::default();
    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), false, 0.0).unwrap();
    app.update();
    let snap_a = snapshot(preview.runtime.as_ref().unwrap().get(&instance_a).unwrap());
    let snap_b = snapshot(preview.runtime.as_ref().unwrap().get(&instance_b).unwrap());

    // Topological edit on definition one only: move a bone's
    // rest placement in the skeleton structure.
    state
        .definition_mut(&def_one)
        .unwrap()
        .skeleton
        .bones[1]
        .rest
        .translation
        .x += 30.0;
    state.refresh_compat_view();
    state.validate().unwrap();
    let skeleton_one_after = state.definition(&def_one).unwrap().skeleton.clone();
    assert_ne!(skeleton_one_before, skeleton_one_after);

    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), false, 0.0).unwrap();
    app.update();

    let runtime = preview.runtime.as_ref().unwrap();
    assert_eq!(
        preview.last_sync_report.rebuilt,
        vec![instance_a.clone()],
        "only definition one's instance rebuilds: {:?}",
        preview.last_sync_report
    );
    assert_eq!(
        preview.last_sync_report.unchanged,
        vec![instance_b.clone()],
        "definition two's instance is untouched"
    );
    assert_eq!(
        snapshot(runtime.get(&instance_b).unwrap()),
        snap_b,
        "unaffected definition keeps every entity"
    );
    let snap_a_after = snapshot(runtime.get(&instance_a).unwrap());
    assert_ne!(snap_a_after.root, snap_a.root, "affected rig rebuilt");
    assert_ne!(snap_a_after.bones, snap_a.bones, "affected bones rebuilt");
    assert!(
        app.world().get_entity(snap_a.root).is_err(),
        "replaced rig root is despawned after its replacement exists"
    );
    assert_instance_matches_pure(
        app.world(),
        runtime.get(&instance_a).unwrap(),
        &skeleton_one_after,
        &pose_a,
        0,
        "A after topological rebuild",
    );
    assert_instance_matches_pure(
        app.world(),
        runtime.get(&instance_b).unwrap(),
        &skeleton_two,
        &pose_b,
        1,
        "B after sibling topological rebuild",
    );
    let _ = skeleton_one_before;
}

#[test]
fn playback_continues_across_unrelated_and_keyframe_edits() {
    let (mut state, definition_id, instance_a, instance_b, bone) = two_instance_studio();
    let def = state.definition(&definition_id).unwrap().clone();
    let clip = swing_clip(&bone);
    state
        .instance_mut(&instance_a)
        .unwrap()
        .clips
        .push(clip.clone());
    state.select_instance(&instance_a).unwrap();
    state.set_active_clip(Some("swing")).unwrap();

    let mut app = build_app();
    let mut preview = RigPreviewState::default();
    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), false, 0.0).unwrap();
    app.update();
    let snap_a = snapshot(preview.runtime.as_ref().unwrap().get(&instance_a).unwrap());
    let snap_b = snapshot(preview.runtime.as_ref().unwrap().get(&instance_b).unwrap());
    let fired_names = |preview: &RigPreviewState| -> Vec<String> {
        preview
            .last_fired_events
            .iter()
            .filter(|(id, _)| *id == instance_a)
            .map(|(_, event)| event.name.clone())
            .collect()
    };

    // Play to 300 ms: crosses step@250 only.
    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), true, 300.0).unwrap();
    assert_eq!(preview.playhead_ms, 300.0);
    assert_eq!(fired_names(&preview), vec!["step".to_string()]);

    // Unrelated edit (B's pose) while playing: the shared
    // playhead and A's cursor must NOT restart. Advancing 200 ms
    // more reaches 500 and fires apex exactly once; a restart
    // would leave the playhead at 200 with no firing.
    state
        .set_instance_bone_rotation(&instance_b, &bone, -0.4, 0.0)
        .unwrap();
    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), true, 200.0).unwrap();
    assert_eq!(
        preview.playhead_ms, 500.0,
        "unrelated edit must not reset the playhead"
    );
    assert_eq!(
        fired_names(&preview),
        vec!["apex".to_string()],
        "continuing playback crosses apex@500 exactly once (no step refire)"
    );
    assert_eq!(
        preview.last_sync_report.reposed,
        vec![instance_b.clone()],
        "classification: only B reposed"
    );
    assert!(
        preview
            .last_sync_report
            .unchanged
            .contains(&instance_a),
        "A classified unchanged: {:?}",
        preview.last_sync_report
    );
    let runtime = preview.runtime.as_ref().unwrap();
    assert_eq!(snapshot(runtime.get(&instance_a).unwrap()), snap_a);
    assert_eq!(snapshot(runtime.get(&instance_b).unwrap()), snap_b);

    // Keyframe edit on A's active clip (rotation key 1:
    // 1.2 -> 0.6 rad): no entity work, no cursor rebase, and
    // the next advance fires only land@750.
    state.select_instance(&instance_a).unwrap();
    state
        .edit_clip_rotation_key("swing", &bone, 1, 0.6)
        .unwrap();
    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), false, 0.0).unwrap();
    app.update();
    assert_eq!(
        preview.last_sync_report.clip_updated,
        vec![instance_a.clone()],
        "keyframe edit classified as clip update: {:?}",
        preview.last_sync_report
    );
    assert!(
        preview.last_sync_report.spawned.is_empty()
            && preview.last_sync_report.rebuilt.is_empty()
            && preview.last_sync_report.despawned.is_empty()
            && preview.last_sync_report.reposed.is_empty()
            && preview.last_sync_report.reskinned.is_empty(),
        "keyframe edit does no entity work: {:?}",
        preview.last_sync_report
    );
    let runtime = preview.runtime.as_ref().unwrap();
    assert_eq!(snapshot(runtime.get(&instance_a).unwrap()), snap_a);

    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), true, 300.0).unwrap();
    app.update();
    assert_eq!(preview.playhead_ms, 800.0);
    assert_eq!(
        fired_names(&preview),
        vec!["land".to_string()],
        "cursor preserved across the keyframe edit: only land@750 fires"
    );
    // The sampled pose now follows the edited key (0.6 * 0.8).
    let edited_clip = state
        .instance(&instance_a)
        .unwrap()
        .clips
        .iter()
        .find(|c| c.name == "swing")
        .unwrap()
        .clone();
    let sampled = edited_clip.sample(800.0).unwrap();
    let runtime = preview.runtime.as_ref().unwrap();
    assert_instance_matches_pure(
        app.world(),
        runtime.get(&instance_a).unwrap(),
        &def.skeleton,
        &sampled,
        0,
        "A at 800 ms after keyframe edit",
    );
}

/// Edit-cost measurement (declared method, TASK-259): wall-clock
/// totals over 40 cycles in a debug build, same world, editors
/// excluded (candidate states are prebuilt). The "before" proxy
/// is the TASK-237 sync cost — revision hash + despawn-all +
/// `spawn_rig_studio` — and the "after" is `sync_rig_studio`
/// applying a single-bone pose edit incrementally. This is a
/// focal cost witness, not a benchmark harness: absolute times
/// are machine/debug-build dependent; the invariant asserted is
/// the ordering, cross-checked deterministically by entity
/// identity in `bone_edit_preserves_every_unaffected_entity`.
#[test]
fn incremental_pose_sync_cost_vs_full_respawn() {
    let (base, _definition_id, instance_a, _instance_b, bone) = two_instance_studio();
    const CYCLES: usize = 40;
    let mut candidates: Vec<RigStudioState> = Vec::with_capacity(CYCLES);
    for i in 0..CYCLES {
        let mut candidate = base.clone();
        candidate
            .set_instance_bone_rotation(
                &instance_a,
                &bone,
                if i % 2 == 0 { 0.35 } else { -0.35 },
                0.0,
            )
            .unwrap();
        candidates.push(candidate);
    }

    let mut app = build_app();
    // Warm up both paths once (untimed).
    let mut preview = RigPreviewState::default();
    sync_rig_studio(
        app.world_mut(),
        &mut preview,
        Some(&candidates[0]),
        false,
        0.0,
    )
    .unwrap();
    let warm_runtime =
        spawn_rig_studio(app.world_mut(), &base, &|_, index| default_instance_transform(index))
            .unwrap();
    let mut warm_runtime = warm_runtime;
    despawn_rig_studio(app.world_mut(), &mut warm_runtime);

    // Before (TASK-237 shape): hash + full despawn/spawn cycle.
    let world = app.world_mut();
    let full_start = Instant::now();
    for candidate in &candidates {
        let _ = rig_revision(candidate);
        let mut runtime = spawn_rig_studio(world, candidate, &|_, index| {
            default_instance_transform(index)
        })
        .unwrap();
        despawn_rig_studio(world, &mut runtime);
    }
    let full = full_start.elapsed();

    // After (TASK-259): hash + incremental pose reconciliation.
    let mut preview = RigPreviewState::default();
    sync_rig_studio(world, &mut preview, Some(&base), false, 0.0).unwrap();
    let inc_start = Instant::now();
    for candidate in &candidates {
        sync_rig_studio(world, &mut preview, Some(candidate), false, 0.0).unwrap();
    }
    let incremental = inc_start.elapsed();

    eprintln!(
        "TASK-259 edit cost over {CYCLES} cycles (debug build, wall clock): \
         full respawn sync = {full:?}, incremental pose sync = {incremental:?} \
         ({:.2}x)",
        full.as_secs_f64() / incremental.as_secs_f64().max(f64::MIN_POSITIVE)
    );
    // Measured fixed-cost context for the totals above (same
    // run shape, debug build): `rig_revision` (canonical JSON +
    // SHA-256) accounts for ~110 ms of the ~170 ms incremental
    // total and is paid identically by the full-respawn path —
    // it is the pre-existing per-sync revision guard, not
    // reconciliation work. Whole-state `validate()` (~5 ms) and
    // the baseline state clone (~2 ms) are negligible beside it;
    // the eliminated spawn/despawn work is the remainder.
    assert!(
        incremental < full,
        "incremental pose sync ({incremental:?}) must beat full respawn ({full:?})"
    );
    // The incremental cycles really classified as pose-only
    // (alternating candidates differ from their predecessor).
    assert_eq!(
        preview.last_sync_report.reposed,
        vec![instance_a.clone()],
        "last measured cycle is a pose-only edit: {:?}",
        preview.last_sync_report
    );
}

/// Scaling measurement (declared method, TASK-270): per-call
/// wall-clock medians in a debug build for `rig_revision`
/// (canonical JSON + SHA-256), structural equality against the
/// synced clone, `RigStudioState::clone`, steady-state
/// `sync_rig_studio` (same state re-presented, not playing) and
/// single-bone pose-edit syncs, along two axes: 1/4/16
/// instances sharing one biped definition, and 1/4/16 cloned
/// definitions (one instance each) for structural complexity.
/// Method: one warmup call plus 5 batches per
/// measure, median batch reported; candidate states are
/// prebuilt (editor work excluded). Absolute times are
/// machine/build dependent — the numbers recorded in the
/// `rig_runtime.rs` module docs are the TASK-270 baseline for
/// this machine; this test re-measures them on demand
/// (`-- --nocapture`). Assertions are loose orderings with wide
/// margins so loaded machines stay green; the deterministic
/// correctness witnesses live in the tests above.
#[test]
fn rig_sync_cost_scales_with_aggregate() {
    fn studio_with_instances(n: usize) -> (RigStudioState, StableId, StableId) {
        let kind = RigTemplateKind::Biped;
        let mut state =
            RigStudioState::from_template(kind, &kind.default_params(), 7).unwrap();
        let definition_id = state.definitions[0].id.clone();
        let first = state.instances[0].id.clone();
        for i in 1..n {
            state.add_instance(&definition_id, sid(&format!("hero_{i}"))).unwrap();
        }
        state.refresh_compat_view();
        state.validate().unwrap();
        let bone = state.definitions[0]
            .skeleton
            .bones
            .iter()
            .find(|b| b.parent.is_some())
            .expect("template has a non-root bone")
            .id
            .clone();
        (state, first, bone)
    }

    fn studio_with_definitions(n: usize) -> (RigStudioState, StableId, StableId) {
        let kind = RigTemplateKind::Biped;
        let mut state =
            RigStudioState::from_template(kind, &kind.default_params(), 7).unwrap();
        let def_one = state.definitions[0].id.clone();
        let first = state.instances[0].id.clone();
        let base_def = state.definition(&def_one).unwrap().clone();
        for i in 1..n {
            let mut cloned = base_def.clone();
            let new_id = sid(&format!("def_{i}"));
            cloned.id = new_id.clone();
            cloned.skeleton.name = format!("rig_{i}");
            state.definitions.push(cloned);
            state.add_instance(&new_id, sid(&format!("hero_{i}"))).unwrap();
        }
        state.refresh_compat_view();
        state.validate().unwrap();
        let bone = state.definitions[0]
            .skeleton
            .bones
            .iter()
            .find(|b| b.parent.is_some())
            .expect("template has a non-root bone")
            .id
            .clone();
        (state, first, bone)
    }

    fn median_per_op<F: FnMut()>(iters: usize, mut f: F) -> std::time::Duration {
        f(); // warmup, untimed
        let mut samples = Vec::with_capacity(5);
        for _ in 0..5 {
            let start = Instant::now();
            for _ in 0..iters {
                f();
            }
            samples.push(start.elapsed() / iters as u32);
        }
        samples.sort();
        samples[samples.len() / 2]
    }

    #[derive(Debug)]
    struct Row {
        label: String,
        json_bytes: usize,
        hash: std::time::Duration,
        equality: std::time::Duration,
        clone: std::time::Duration,
        steady_sync: std::time::Duration,
        pose_edit_sync: std::time::Duration,
    }

    let mut series: Vec<(String, RigStudioState, StableId, StableId, usize)> = Vec::new();
    for &n in &[1usize, 4, 16] {
        let (state, first, bone) = studio_with_instances(n);
        series.push((format!("inst{n}"), state, first, bone, n));
    }
    for &n in &[1usize, 4, 16] {
        let (state, first, bone) = studio_with_definitions(n);
        series.push((format!("def{n}"), state, first, bone, n));
    }

    let mut rows: Vec<Row> = Vec::new();
    for (label, state, first, bone, n) in series {
        let synced_clone = state.clone();
        let json_bytes = serde_json::to_vec(&state).unwrap().len();
        let iters = match n {
            1 => 100,
            4 => 50,
            _ => 20,
        };

        let hash = median_per_op(iters, || {
            std::hint::black_box(rig_revision(&state).len());
        });
        let equality = median_per_op(iters, || {
            std::hint::black_box(&state == &synced_clone);
        });
        let clone = median_per_op(iters, || {
            std::hint::black_box(state.clone());
        });

        // Steady state: same state re-presented (the per-frame
        // preview shape), not playing.
        let mut app = build_app();
        let mut preview = RigPreviewState::default();
        sync_rig_studio(app.world_mut(), &mut preview, Some(&state), false, 0.0).unwrap();
        let steady_sync = {
            let world = app.world_mut();
            median_per_op(iters, || {
                sync_rig_studio(world, &mut preview, Some(&state), false, 0.0).unwrap();
            })
        };

        // Genuine change: alternating single-bone pose edits on
        // the first instance (prebuilt candidates).
        let mut candidates: Vec<RigStudioState> = Vec::with_capacity(16);
        for i in 0..16 {
            let mut candidate = state.clone();
            candidate
                .set_instance_bone_rotation(
                    &first,
                    &bone,
                    if i % 2 == 0 { 0.35 } else { -0.35 },
                    0.0,
                )
                .unwrap();
            candidates.push(candidate);
        }
        let pose_edit_sync = {
            let world = app.world_mut();
            let per_pass = median_per_op(3, || {
                for candidate in &candidates {
                    sync_rig_studio(world, &mut preview, Some(candidate), false, 0.0).unwrap();
                }
            });
            per_pass / candidates.len() as u32
        };
        // Functional sanity of the measured path: the last
        // pass ended on an odd candidate; one more even
        // candidate must classify as pose-only.
        let mut next = state.clone();
        next.set_instance_bone_rotation(&first, &bone, 0.35, 0.0)
            .unwrap();
        sync_rig_studio(app.world_mut(), &mut preview, Some(&next), false, 0.0).unwrap();
        assert_eq!(
            preview.last_sync_report.reposed,
            vec![first.clone()],
            "pose-edit measurement path classification at n={n}"
        );

        rows.push(Row {
            label,
            json_bytes,
            hash,
            equality,
            clone,
            steady_sync,
            pose_edit_sync,
        });
    }

    for row in &rows {
        eprintln!(
            "TASK-270 {} json={}B hash={:?} equality={:?} clone={:?} \
             steady_sync={:?} pose_edit_sync={:?}",
            row.label,
            row.json_bytes,
            row.hash,
            row.equality,
            row.clone,
            row.steady_sync,
            row.pose_edit_sync
        );
    }

    let by_label = |label: &str| rows.iter().find(|r| r.label == label).unwrap();
    let (inst1, inst16) = (by_label("inst1"), by_label("inst16"));
    let (def1, def16) = (by_label("def1"), by_label("def16"));
    assert!(
        inst16.json_bytes > inst1.json_bytes,
        "aggregate JSON must grow with instances: {}B vs {}B",
        inst16.json_bytes,
        inst1.json_bytes
    );
    assert!(
        def16.json_bytes > def1.json_bytes * 2,
        "aggregate JSON must grow with definitions: {}B vs {}B",
        def16.json_bytes,
        def1.json_bytes
    );
    assert!(
        def16.hash > def1.hash * 2,
        "rig_revision cost must grow with structural complexity: {:?} vs {:?}",
        def16.hash,
        def1.hash
    );
    assert!(
        def16.hash > def16.equality * 2,
        "full hash must dominate structural equality at {}: hash {:?} vs equality {:?}",
        def16.label,
        def16.hash,
        def16.equality
    );
    assert!(
        def16.steady_sync >= def16.equality / 2,
        "steady sync must pay guard-comparison order work at {}: steady {:?} vs equality {:?}",
        def16.label,
        def16.steady_sync,
        def16.equality
    );
}

// ─── TASK-307: preview token gate ─────────────────────────────────────

/// Production session root for the preview-system witness (the
/// same wiring `tests/rig_service_path.rs` registers; only the
/// scene session is exercised here).
fn install_preview_session() {
    editor_model::ports::install_composition_root(
        editor_model::ports::CompositionRoot::new().with_editor_session(Arc::new(Mutex::new(
            EditorSession::new(
                Arc::new(InMemoryProjectStore::new()),
                Arc::new(FakeClock::new()),
            ),
        ))),
    );
}

/// Active document carrying `state` as its rig payload, plus
/// `filler_entities` unrelated entities (the old preview path
/// cloned all of them per frame; the token gate must not).
fn doc_with_rig(state: RigStudioState, filler_entities: usize) -> SceneDocument {
    let mut doc = SceneDocument::default();
    doc.scene_id = "rig-preview-token".to_string();
    doc.name = "Rig Preview Token".to_string();
    for i in 0..filler_entities {
        let id = sid(&format!("filler_{i}"));
        doc.entities.push(editor_model::document::Entity {
            local_id: LocalId::new(id.as_str()),
            id,
            name: format!("filler_{i}"),
            parent: None,
            components: Vec::new(),
            extension_data: BTreeMap::new(),
        });
    }
    doc.set_rig_studio(Some(state));
    doc
}

/// TASK-307 witness: the preview system (`sync_rig_studio_preview`
/// over the real scene session) must not re-extract the rig
/// payload while the scene token is unchanged — steady frames
/// report unchanged, keep every entity, and still advance Play
/// against the retained state — while a canonical document
/// change (token bump) reconciles incrementally and an invalid
/// changed document keeps the last-known-good runtime with its
/// error visible across steady frames.
///
/// Cost witness (declared method, advisory only — no ratio is
/// asserted): wall clock over 30 steady iterations of the old
/// extraction shape (`snapshot_active_doc` whole-document clone
/// + `rig_studio()` deserialize) vs 30 steady preview-system
/// calls (token gate), same session/document, debug build.
#[test]
fn preview_token_gate_skips_document_until_token_changes() {
    install_preview_session();
    let (state, definition_id, instance_a, instance_b, bone) = two_instance_studio();
    let def = state.definition(&definition_id).unwrap().clone();
    editor_bevy::scene_session::replace_active_doc(doc_with_rig(state.clone(), 128)).expect("session installed");
    let readback = editor_bevy::scene_session::snapshot_active_doc()
        .and_then(|doc| doc.rig_studio())
        .expect("rig payload readback");
    let good_revision = rig_revision(&readback);

    let mut app = build_app();
    app.world_mut().insert_resource(PlayMode::Edit);
    app.world_mut().insert_resource(Time::<()>::default());

    // First presentation materializes the studio.
    sync_rig_studio_preview(app.world_mut());
    app.update();
    let preview = app.world().resource::<RigPreviewState>();
    assert!(preview.runtime.is_some(), "first preview spawns the studio");
    assert_eq!(preview.synced_revision.as_deref(), Some(good_revision.as_str()));
    let snap_a = snapshot(preview.runtime.as_ref().unwrap().get(&instance_a).unwrap());
    let snap_b = snapshot(preview.runtime.as_ref().unwrap().get(&instance_b).unwrap());

    // Advisory cost witness (declared method in the doc comment).
    const CYCLES: usize = 30;
    let old_start = Instant::now();
    for _ in 0..CYCLES {
        let _ = editor_bevy::scene_session::snapshot_active_doc()
            .and_then(|doc| doc.rig_studio());
    }
    let old_extraction = old_start.elapsed();
    let new_start = Instant::now();
    for _ in 0..CYCLES {
        sync_rig_studio_preview(app.world_mut());
    }
    let steady_preview = new_start.elapsed();
    eprintln!(
        "TASK-307 steady preview over {CYCLES} cycles (debug build, wall clock): \
         old snapshot extraction = {old_extraction:?}, token-gated preview = {steady_preview:?}"
    );
    app.update();

    // Steady token: unchanged report, every entity preserved.
    let preview = app.world().resource::<RigPreviewState>();
    assert_eq!(
        preview.last_sync_report.unchanged,
        vec![instance_a.clone(), instance_b.clone()],
        "steady preview reports every instance unchanged: {:?}",
        preview.last_sync_report
    );
    assert!(preview.last_error.is_none());
    assert_eq!(preview.synced_revision.as_deref(), Some(good_revision.as_str()));
    assert_eq!(snapshot(preview.runtime.as_ref().unwrap().get(&instance_a).unwrap()), snap_a);
    assert_eq!(snapshot(preview.runtime.as_ref().unwrap().get(&instance_b).unwrap()), snap_b);

    // Play advancement still runs on the token-unchanged path,
    // against the retained synced state.
    app.world_mut().insert_resource(PlayMode::Playing);
    app.world_mut()
        .resource_mut::<Time<()>>()
        .advance_by(Duration::from_millis(300));
    sync_rig_studio_preview(app.world_mut());
    app.update();
    let preview = app.world().resource::<RigPreviewState>();
    assert_eq!(
        preview.playhead_ms, 300.0,
        "token-unchanged Play frame must advance the shared playhead"
    );
    app.world_mut().insert_resource(PlayMode::Edit);

    // Canonical change (replace bumps the scene token): the rig
    // payload is re-extracted by reference and reconciled
    // incrementally — pose-only, entities preserved.
    let mut edited = state.clone();
    edited
        .set_instance_bone_rotation(&instance_a, &bone, 0.35, 0.0)
        .unwrap();
    editor_bevy::scene_session::replace_active_doc(doc_with_rig(edited.clone(), 128)).expect("session installed");
    sync_rig_studio_preview(app.world_mut());
    app.update();
    let preview = app.world().resource::<RigPreviewState>();
    assert_eq!(preview.last_sync_report.reposed, vec![instance_a.clone()]);
    assert_eq!(preview.last_sync_report.unchanged, vec![instance_b.clone()]);
    assert_eq!(snapshot(preview.runtime.as_ref().unwrap().get(&instance_a).unwrap()), snap_a);
    assert_eq!(snapshot(preview.runtime.as_ref().unwrap().get(&instance_b).unwrap()), snap_b);
    assert_instance_matches_pure(
        app.world(),
        preview.runtime.as_ref().unwrap().get(&instance_a).unwrap(),
        &def.skeleton,
        &edited.instance(&instance_a).unwrap().pose,
        0,
        "A after preview pose edit",
    );
    let edited_readback = editor_bevy::scene_session::snapshot_active_doc()
        .and_then(|doc| doc.rig_studio())
        .expect("edited rig payload readback");
    let edited_revision = rig_revision(&edited_readback);
    assert_eq!(preview.synced_revision.as_deref(), Some(edited_revision.as_str()));

    // Invalid changed document: last-known-good retained, error
    // visible — and still visible (no retry disturbance) on the
    // following token-unchanged frame.
    let mut broken = edited.clone();
    broken.instance_mut(&instance_b).unwrap().active_skin = sid("ghost_skin");
    broken.refresh_compat_view();
    editor_bevy::scene_session::replace_active_doc(doc_with_rig(broken, 128)).expect("session installed");
    sync_rig_studio_preview(app.world_mut());
    app.update();
    let preview = app.world().resource::<RigPreviewState>();
    assert!(
        matches!(preview.last_error, Some(RigRuntimeError::Studio(_))),
        "rejected preview candidate records its typed error: {:?}",
        preview.last_error
    );
    assert_eq!(preview.synced_revision.as_deref(), Some(edited_revision.as_str()));
    assert_eq!(snapshot(preview.runtime.as_ref().unwrap().get(&instance_a).unwrap()), snap_a);
    sync_rig_studio_preview(app.world_mut());
    app.update();
    let preview = app.world().resource::<RigPreviewState>();
    assert!(
        matches!(preview.last_error, Some(RigRuntimeError::Studio(_))),
        "token-unchanged frame keeps the retained error visible"
    );
    assert_eq!(preview.synced_revision.as_deref(), Some(edited_revision.as_str()));
    assert_eq!(snapshot(preview.runtime.as_ref().unwrap().get(&instance_a).unwrap()), snap_a);
    assert_all_alive(app.world(), &snap_a, "A after rejected preview candidate");
    assert_all_alive(app.world(), &snap_b, "B after rejected preview candidate");

    // Restoring the good document (canonical change) clears the
    // error through the normal reconciliation path.
    editor_bevy::scene_session::replace_active_doc(doc_with_rig(state.clone(), 128)).expect("session installed");
    sync_rig_studio_preview(app.world_mut());
    app.update();
    let preview = app.world().resource::<RigPreviewState>();
    assert!(preview.last_error.is_none(), "recovery clears the error");
    assert_eq!(preview.synced_revision.as_deref(), Some(good_revision.as_str()));
    assert_eq!(snapshot(preview.runtime.as_ref().unwrap().get(&instance_a).unwrap()), snap_a);
}



// ─── TASK-308: indexed reconciliation at scale ─────────────────────

/// Deterministic TASK-308 witness (no timing): 32 instances
/// sharing one definition reconcile through the indexed diff,
/// the per-definition structural-comparison cache and the
/// retained-preflight deformation with exactly the observable
/// semantics of the pre-308 rescans — a single pose edit
/// reposes only its instance (every sibling entity untouched,
/// stored skinned positions equal to the pure deformation at
/// the edited pose), one structural definition edit rebuilds
/// every instance of the shared definition (old roots gone,
/// spawns matching pure FK and pure deformation), and a bulk
/// removal despawns exactly the removed instances.
#[test]
fn shared_definition_reconciliation_at_scale_preserves_semantics() {
    fn stored_positions(world: &World, entity: Entity) -> Vec<[f32; 3]> {
        let mesh2d = world.get::<Mesh2d>(entity).expect("Mesh2d component");
        let mesh = world
            .resource::<Assets<Mesh>>()
            .get(&mesh2d.0)
            .expect("mesh asset");
        match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(bevy::mesh::VertexAttributeValues::Float32x3(v)) => v.clone(),
            other => panic!("expected Float32x3 positions, got {other:?}"),
        }
    }

    const N: usize = 32;
    const EDITED: usize = 17;
    let kind = RigTemplateKind::Biped;
    let mut state = RigStudioState::from_template(kind, &kind.default_params(), 7).unwrap();
    let definition_id = state.definitions[0].id.clone();
    for i in 1..N {
        state
            .add_instance(&definition_id, sid(&format!("hero_{i}")))
            .unwrap();
    }
    state.refresh_compat_view();
    state.validate().unwrap();
    let ids: Vec<StableId> = state.instances.iter().map(|inst| inst.id.clone()).collect();
    assert_eq!(ids.len(), N);
    let edited_id = ids[EDITED].clone();
    let bone = state.definitions[0]
        .skeleton
        .bones
        .iter()
        .find(|b| b.parent.is_some())
        .expect("template has a non-root bone")
        .id
        .clone();
    let def = state.definition(&definition_id).unwrap().clone();
    assert!(
        def.skinned_mesh.is_some(),
        "template studio carries the default skinned mesh (retained-deform witness)"
    );

    let mut app = build_app();
    let mut preview = RigPreviewState::default();
    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), false, 0.0).unwrap();
    app.update();
    assert_eq!(
        preview.last_sync_report.spawned, ids,
        "first sync spawns every instance exactly once"
    );
    let snaps: Vec<InstanceEntities> = ids
        .iter()
        .map(|id| snapshot(preview.runtime.as_ref().unwrap().get(id).unwrap()))
        .collect();

    // Single pose edit among 32 instances sharing one definition.
    state
        .set_instance_bone_rotation(&edited_id, &bone, 0.9, 0.0)
        .unwrap();
    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), false, 0.0).unwrap();
    app.update();
    let expected_unchanged: Vec<StableId> = ids
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != EDITED)
        .map(|(_, id)| id.clone())
        .collect();
    assert_eq!(preview.last_sync_report.reposed, vec![edited_id.clone()]);
    assert_eq!(preview.last_sync_report.unchanged, expected_unchanged);
    assert!(
        preview.last_sync_report.spawned.is_empty()
            && preview.last_sync_report.rebuilt.is_empty()
            && preview.last_sync_report.despawned.is_empty()
            && preview.last_sync_report.reskinned.is_empty(),
        "pose edit classifies as pose-only: {:?}",
        preview.last_sync_report
    );
    let runtime = preview.runtime.as_ref().unwrap();
    for (index, id) in ids.iter().enumerate() {
        if index != EDITED {
            assert_eq!(
                snapshot(runtime.get(id).unwrap()),
                snaps[index],
                "sibling {index} untouched by another instance's pose edit"
            );
        }
    }
    let edited_pose = state.instance(&edited_id).unwrap().pose.clone();
    assert_instance_matches_pure(
        app.world(),
        runtime.get(&edited_id).unwrap(),
        &def.skeleton,
        &edited_pose,
        EDITED,
        "edited instance after indexed repose",
    );
    // Retained-deformation witness (repose path): the stored
    // positions are the pure deformation at the edited pose,
    // written from the geometry the preflight retained.
    let mesh = def.skinned_mesh.as_ref().unwrap();
    let expected = deform_mesh(&def.skeleton, Some(&edited_pose), mesh).unwrap();
    let entity = runtime
        .get(&edited_id)
        .unwrap()
        .skinned_mesh
        .expect("skinned mesh spawned");
    let positions = stored_positions(app.world(), entity);
    assert_eq!(positions.len(), expected.vertices.len());
    for (got, want) in positions.iter().zip(&expected.vertices) {
        assert!((got[0] - want.x).abs() <= RIG_RUNTIME_TOLERANCE);
        assert!((got[1] - want.y).abs() <= RIG_RUNTIME_TOLERANCE);
    }

    // One structural edit on the shared definition rebuilds
    // every instance of it (comparison cached per definition,
    // classification still per instance).
    state.definition_mut(&definition_id).unwrap().skeleton.bones[1]
        .rest
        .translation
        .x += 30.0;
    state.refresh_compat_view();
    state.validate().unwrap();
    let rebuilt_def = state.definition(&definition_id).unwrap().clone();
    sync_rig_studio(app.world_mut(), &mut preview, Some(&state), false, 0.0).unwrap();
    app.update();
    assert_eq!(
        preview.last_sync_report.rebuilt, ids,
        "structural edit rebuilds every instance of the shared definition"
    );
    assert!(preview.last_sync_report.unchanged.is_empty());
    let runtime = preview.runtime.as_ref().unwrap();
    for (index, id) in ids.iter().enumerate() {
        assert!(
            app.world().get_entity(snaps[index].root).is_err(),
            "pre-rebuild root of instance {index} despawned after replacement"
        );
        let pose = state.instance(id).unwrap().pose.clone();
        assert_instance_matches_pure(
            app.world(),
            runtime.get(id).unwrap(),
            &rebuilt_def.skeleton,
            &pose,
            index,
            "instance after shared-definition rebuild",
        );
    }
    // Retained-deformation witness (spawn path): a rebuilt
    // instance's stored positions are the pure deformation
    // under the rebuilt skeleton at its own pose.
    let last_id = ids[N - 1].clone();
    let last_pose = state.instance(&last_id).unwrap().pose.clone();
    let rebuilt_mesh = rebuilt_def.skinned_mesh.as_ref().unwrap();
    let expected = deform_mesh(&rebuilt_def.skeleton, Some(&last_pose), rebuilt_mesh).unwrap();
    let entity = runtime
        .get(&last_id)
        .unwrap()
        .skinned_mesh
        .expect("skinned mesh respawned");
    let positions = stored_positions(app.world(), entity);
    assert_eq!(positions.len(), expected.vertices.len());
    for (got, want) in positions.iter().zip(&expected.vertices) {
        assert!((got[0] - want.x).abs() <= RIG_RUNTIME_TOLERANCE);
        assert!((got[1] - want.y).abs() <= RIG_RUNTIME_TOLERANCE);
    }

    // Bulk removal despawns exactly the removed half.
    let mut trimmed = state.clone();
    trimmed
        .instances
        .retain(|inst| ids[..16].contains(&inst.id));
    trimmed.selected_instance = Some(ids[0].clone());
    trimmed.refresh_compat_view();
    trimmed.validate().unwrap();
    sync_rig_studio(app.world_mut(), &mut preview, Some(&trimmed), false, 0.0).unwrap();
    app.update();
    assert_eq!(preview.last_sync_report.despawned, ids[16..].to_vec());
    assert_eq!(preview.last_sync_report.unchanged, ids[..16].to_vec());
    let runtime = preview.runtime.as_ref().unwrap();
    assert_eq!(runtime.len(), 16);
    for id in &ids[16..] {
        assert!(
            runtime.get(id).is_none(),
            "removed instance {id} unregistered"
        );
    }
    let roots = app
        .world_mut()
        .query::<&RigRoot>()
        .iter(app.world())
        .count();
    assert_eq!(roots, 16);
}
