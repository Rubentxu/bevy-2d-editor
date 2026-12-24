//! TASK-234 (R01) Bevy witness: pose application is atomic.
//!
//! Path: `Skeleton`/`Pose` (editor-model) → [`spawn_rig`] /
//! [`apply_rig_pose`] (editor-bevy). `apply_rig_pose` must validate
//! *every* destination before writing anything: a rejected pose
//! returns a typed [`RigBevyError`] and leaves every `Transform`
//! byte-identical — in particular when the *third* bone's entity is
//! gone, the first two bones must not have been rewritten. A valid
//! pose applies to all bones with the model's effective locals.
//!
//! Run: `bld rust cargo test -p editor-bevy --test rig_pose_atomicity`

use bevy::prelude::*;
use bevy::transform::TransformPlugin;
use editor_bevy::rig::{
    RigBevyError, RigBone, RigRoot, apply_rig_pose, bevy_transform_from_local, spawn_rig,
};
use editor_model::composition::RigPoint;
use editor_model::document::Vec2;
use editor_model::ids::StableId;
use editor_model::rig::{Bone, BoneLocalTransform, Pose, RigError, Skeleton};

fn sid(s: &str) -> StableId {
    StableId::new(s)
}

fn trs(x: f32, y: f32, rot: f32, sx: f32, sy: f32) -> BoneLocalTransform {
    BoneLocalTransform {
        translation: RigPoint::new(x, y),
        rotation_rad: rot,
        scale: Vec2::new(sx, sy),
        pivot: RigPoint::new(0.0, 0.0),
    }
}

/// hips(100,0) -(10,0),90°-> thigh -(10,0)-> shin (leaf, third bone).
fn chain3() -> Skeleton {
    let mut sk = Skeleton::new("hero");
    sk.add_bone(Bone::root(
        sid("hips"),
        "Hips",
        trs(100.0, 0.0, 0.0, 1.0, 1.0),
    ))
    .unwrap();
    sk.add_bone(Bone::new(
        sid("thigh"),
        "Thigh",
        Some(sid("hips")),
        trs(10.0, 0.0, std::f32::consts::FRAC_PI_2, 1.0, 1.0),
    ))
    .unwrap();
    sk.add_bone(Bone::new(
        sid("shin"),
        "Shin",
        Some(sid("thigh")),
        trs(10.0, 0.0, 0.0, 1.0, 1.0),
    ))
    .unwrap();
    sk
}

fn build_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(TransformPlugin);
    app
}

/// Bit-exact snapshot of the given entities' `Transform`s
/// (translation xyz, rotation xyzw, scale xyz as `to_bits`).
fn snapshot(world: &World, entities: &[Entity]) -> Vec<[u32; 10]> {
    entities
        .iter()
        .map(|&entity| {
            let t = world.get::<Transform>(entity).expect("Transform present");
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
            bits
        })
        .collect()
}

fn all_entities(spawn: &editor_bevy::rig::RigSpawn) -> Vec<Entity> {
    let mut entities = vec![spawn.root];
    entities.extend(
        [sid("hips"), sid("thigh"), sid("shin")]
            .iter()
            .map(|id| spawn.bones[id]),
    );
    entities
}

#[test]
fn valid_pose_applies_every_bone() {
    let sk = chain3();
    let mut app = build_app();
    let spawn = spawn_rig(
        app.world_mut(),
        &sk,
        None,
        Transform::from_translation(Vec3::ZERO),
    )
    .unwrap();

    let mut pose = Pose::new("posed");
    pose.set_rotation(sid("thigh"), 0.0);
    pose.set_translation(sid("hips"), RigPoint::new(50.0, 5.0));
    apply_rig_pose(app.world_mut(), &spawn, &sk, Some(&pose)).unwrap();

    let world = app.world();
    for bone in &sk.bones {
        let expected =
            bevy_transform_from_local(&sk.effective_local(&bone.id, Some(&pose)).unwrap());
        let got = world.get::<Transform>(spawn.bones[&bone.id]).unwrap();
        assert_eq!(
            got.translation.to_array(),
            expected.translation.to_array(),
            "bone {} translation",
            bone.id
        );
        assert_eq!(
            got.rotation.to_array(),
            expected.rotation.to_array(),
            "bone {} rotation",
            bone.id
        );
        assert_eq!(
            got.scale.to_array(),
            expected.scale.to_array(),
            "bone {} scale",
            bone.id
        );
    }
    // The pose really moved bones (guard against a vacuous pass).
    let rest_thigh = bevy_transform_from_local(&sk.effective_local(&sid("thigh"), None).unwrap());
    let posed_thigh = world.get::<Transform>(spawn.bones[&sid("thigh")]).unwrap();
    assert_ne!(
        posed_thigh.rotation.to_array(),
        rest_thigh.rotation.to_array(),
        "pose must change the thigh rotation"
    );
}

#[test]
fn third_destination_missing_rejects_without_any_write() {
    let sk = chain3();
    let mut app = build_app();
    let spawn = spawn_rig(
        app.world_mut(),
        &sk,
        None,
        Transform::from_translation(Vec3::ONE),
    )
    .unwrap();
    app.update();

    // Snapshot root + the bones that stay alive, bit-exact.
    let survivors = vec![
        spawn.root,
        spawn.bones[&sid("hips")],
        spawn.bones[&sid("thigh")],
    ];
    let before = snapshot(app.world(), &survivors);

    // The third bone's entity dies behind the seam's back.
    let shin = spawn.bones[&sid("shin")];
    assert!(app.world_mut().despawn(shin), "shin entity despawned");

    // A pose that would rewrite hips and thigh if applied loosely.
    let mut pose = Pose::new("would-move");
    pose.set_translation(sid("hips"), RigPoint::new(0.0, 0.0));
    pose.set_rotation(sid("thigh"), 0.0);
    let err = apply_rig_pose(app.world_mut(), &spawn, &sk, Some(&pose)).unwrap_err();
    assert!(
        matches!(err, RigBevyError::MissingBoneEntity(ref id) if *id == sid("shin")),
        "typed error naming the missing destination, got {err:?}"
    );

    let after = snapshot(app.world(), &survivors);
    assert_eq!(
        before, after,
        "rejected pose must conserve every surviving Transform bit-for-bit"
    );
}

#[test]
fn unknown_override_bone_rejects_without_any_write() {
    let sk = chain3();
    let mut app = build_app();
    let spawn = spawn_rig(app.world_mut(), &sk, None, Transform::default()).unwrap();
    let entities = all_entities(&spawn);
    let before = snapshot(app.world(), &entities);

    let mut pose = Pose::new("ghost");
    pose.set_rotation(sid("ghost"), 1.0);
    pose.set_rotation(sid("thigh"), 0.0);
    let err = apply_rig_pose(app.world_mut(), &spawn, &sk, Some(&pose)).unwrap_err();
    assert!(
        matches!(
            err,
            RigBevyError::Model(RigError::UnknownBone(ref id)) if *id == sid("ghost")
        ),
        "got {err:?}"
    );
    assert_eq!(before, snapshot(app.world(), &entities));
}

#[test]
fn non_finite_override_rejects_without_any_write() {
    let sk = chain3();
    let mut app = build_app();
    let spawn = spawn_rig(app.world_mut(), &sk, None, Transform::default()).unwrap();
    let entities = all_entities(&spawn);
    let before = snapshot(app.world(), &entities);

    let mut pose = Pose::new("nan");
    pose.set_translation(sid("thigh"), RigPoint::new(f32::NAN, 0.0));
    let err = apply_rig_pose(app.world_mut(), &spawn, &sk, Some(&pose)).unwrap_err();
    assert!(
        matches!(err, RigBevyError::Model(RigError::InvalidTransform(_))),
        "got {err:?}"
    );
    assert_eq!(before, snapshot(app.world(), &entities));
}

#[test]
fn spawn_with_unknown_override_bone_leaves_no_entities() {
    let sk = chain3();
    let mut pose = Pose::new("ghost");
    pose.set_rotation(sid("ghost"), 1.0);
    let mut app = build_app();
    let err = spawn_rig(app.world_mut(), &sk, Some(&pose), Transform::default()).unwrap_err();
    assert!(
        matches!(
            err,
            RigBevyError::Model(RigError::UnknownBone(ref id)) if *id == sid("ghost")
        ),
        "got {err:?}"
    );
    app.update();
    let world = app.world_mut();
    let mut bones = world.query::<&RigBone>();
    assert_eq!(bones.iter(world).count(), 0, "no partial rig may remain");
    let mut roots = world.query::<&RigRoot>();
    assert_eq!(roots.iter(world).count(), 0, "no partial rig may remain");
}

#[test]
fn spawn_with_non_finite_root_leaves_no_entities() {
    let sk = chain3();
    let mut app = build_app();
    let err = spawn_rig(
        app.world_mut(),
        &sk,
        None,
        Transform::from_translation(Vec3::new(f32::NAN, 0.0, 0.0)),
    )
    .unwrap_err();
    assert!(
        matches!(err, RigBevyError::Model(RigError::InvalidTransform(_))),
        "got {err:?}"
    );
    app.update();
    let world = app.world_mut();
    let mut bones = world.query::<&RigBone>();
    assert_eq!(bones.iter(world).count(), 0, "no partial rig may remain");
    let mut roots = world.query::<&RigRoot>();
    assert_eq!(roots.iter(world).count(), 0, "no partial rig may remain");
}
