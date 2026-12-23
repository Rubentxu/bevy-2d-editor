//! TASK-210 (C04) Bevy witness: the production rig spawns into a real
//! Bevy `App` and Bevy's native hierarchy propagation reproduces the
//! pure FK evaluation exactly.
//!
//! Path: `Skeleton`/`Pose` (editor-model) → same effective locals via
//! two consumers — [`evaluate_fk`] (the pure headless path) and
//! [`spawn_rig`] (one entity per bone, local `Transform` = effective
//! local, preview path). `TransformPlugin` propagation yields each
//! bone's `GlobalTransform`; the test asserts its 2D matrix equals
//! the pure FK affine per bone within [`WORLD_TOLERANCE`]. That
//! equality *is* the headless == preview claim: a single FK
//! definition, not two implementations that resemble each other.
//!
//! Run: `bld rust cargo test -p editor-bevy --test rig_fk`

use std::f32::consts::FRAC_PI_2;
use std::f32::consts::FRAC_PI_4;

use bevy::prelude::*;
use bevy::transform::TransformPlugin;
use editor_bevy::rig::{RigBone, apply_rig_pose, spawn_rig};
use editor_model::composition::RigPoint;
use editor_model::document::Vec2;
use editor_model::geometry::Affine2D;
use editor_model::ids::StableId;
use editor_model::rig::{
    Bone, BoneLocalTransform, Pose, RigError, Skeleton, evaluate_fk, evaluate_fk_with_root,
};

/// Declared equivalence tolerance for world matrices, pure FK vs
/// Bevy `GlobalTransform` decomposition/recomposition (f32 Mat4
/// roundtrip through both representations).
const WORLD_TOLERANCE: f32 = 1e-4;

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

/// hips(100,0) -(10,0),90°-> thigh -(10,0),45°-> shin(scale 2,0.5),
/// plus a pivoted leaf under the shin to exercise pivot handling in
/// the Bevy propagation path too.
fn chain() -> Skeleton {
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
        trs(10.0, 0.0, FRAC_PI_2, 1.0, 1.0),
    ))
    .unwrap();
    sk.add_bone(Bone::new(
        sid("shin"),
        "Shin",
        Some(sid("thigh")),
        trs(10.0, 0.0, FRAC_PI_4, 2.0, 0.5),
    ))
    .unwrap();
    let mut toe_rest = trs(4.0, 0.0, -FRAC_PI_4, 1.0, 1.0);
    toe_rest.pivot = RigPoint::new(2.0, 0.0);
    sk.add_bone(Bone::new(sid("toe"), "Toe", Some(sid("shin")), toe_rest))
        .unwrap();
    sk
}

fn build_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    // MinimalPlugins (Bevy 0.20) does not include TransformPlugin;
    // GlobalTransform propagation requires it (same explicit add as
    // the harness offscreen profile).
    app.add_plugins(TransformPlugin);
    app
}

/// The 2D affine of an entity's `GlobalTransform` (`z` flattened).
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

fn assert_matches_pure(
    world: &World,
    spawn: &editor_bevy::rig::RigSpawn,
    pure: &std::collections::BTreeMap<StableId, Affine2D>,
    context: &str,
) {
    assert_eq!(spawn.bones.len(), pure.len(), "{context}: bone count");
    for (id, expected) in pure {
        let got = world_affine(world, spawn.bones[id]);
        let fields = [
            (got.a, expected.a, "a"),
            (got.b, expected.b, "b"),
            (got.c, expected.c, "c"),
            (got.d, expected.d, "d"),
            (got.e, expected.e, "e"),
            (got.f, expected.f, "f"),
        ];
        for (g, e, name) in fields {
            assert!(
                (g - e).abs() <= WORLD_TOLERANCE,
                "{context}: bone {id} field {name}: bevy {g} vs pure FK {e}"
            );
        }
    }
}

#[test]
fn bevy_propagation_matches_pure_fk_at_rest() {
    let sk = chain();
    let mut app = build_app();
    let spawn = spawn_rig(
        app.world_mut(),
        &sk,
        None,
        Transform::from_translation(Vec3::ZERO),
    )
    .unwrap();
    app.update();

    // Known joint positions from the model fixtures (hips 100,0 →
    // thigh 110,0 → shin 110,10) read back through Bevy globals.
    let world = app.world();
    let shin = world_affine(world, spawn.bones[&sid("shin")]);
    let o = shin.apply(Vec2::new(0.0, 0.0));
    assert!(
        (o.x - 110.0).abs() <= WORLD_TOLERANCE && (o.y - 10.0).abs() <= WORLD_TOLERANCE,
        "shin world origin via Bevy: {o:?}"
    );

    let pure = evaluate_fk(&sk, None).unwrap();
    assert_matches_pure(world, &spawn, &pure, "rest pose");
}

#[test]
fn pose_override_propagates_to_descendants_in_bevy() {
    let sk = chain();
    let mut app = build_app();
    let spawn = spawn_rig(
        app.world_mut(),
        &sk,
        None,
        Transform::from_translation(Vec3::ZERO),
    )
    .unwrap();
    app.update();
    let shin_before =
        world_affine(app.world(), spawn.bones[&sid("shin")]).apply(Vec2::new(0.0, 0.0));

    // Straighten the thigh: the shin (and toe) must swing with it
    // through native propagation alone.
    let mut pose = Pose::new("straighten");
    pose.set_rotation(sid("thigh"), 0.0);
    apply_rig_pose(app.world_mut(), &spawn, &sk, Some(&pose)).unwrap();
    app.update();

    let shin_after =
        world_affine(app.world(), spawn.bones[&sid("shin")]).apply(Vec2::new(0.0, 0.0));
    assert!(
        (shin_after.x - 120.0).abs() <= WORLD_TOLERANCE
            && (shin_after.y - 0.0).abs() <= WORLD_TOLERANCE,
        "shin after pose via Bevy: {shin_after:?}"
    );
    assert!(
        (shin_after.x - shin_before.x).abs() > 1.0,
        "pose must actually move descendants (before {shin_before:?})"
    );

    let pure = evaluate_fk(&sk, Some(&pose)).unwrap();
    assert_matches_pure(app.world(), &spawn, &pure, "posed");
}

#[test]
fn moving_rig_root_propagates_through_bevy_hierarchy() {
    let sk = chain();
    let mut app = build_app();
    let spawn = spawn_rig(
        app.world_mut(),
        &sk,
        None,
        Transform::from_translation(Vec3::ZERO),
    )
    .unwrap();
    app.update();

    {
        let world = app.world_mut();
        let mut root_tf = world.get_mut::<Transform>(spawn.root).unwrap();
        root_tf.translation = Vec3::new(5.0, 7.0, 0.0);
    }
    app.update();

    // Pure counterpart: FK under a translated root affine.
    let root = Affine2D::translation(Vec2::new(5.0, 7.0));
    let pure = evaluate_fk_with_root(&sk, None, &root).unwrap();
    assert_matches_pure(app.world(), &spawn, &pure, "root moved");
}

#[test]
fn cyclic_skeleton_is_rejected_without_spawning() {
    let sk = Skeleton {
        format_version: editor_model::rig::SKELETON_FORMAT_VERSION,
        name: "cyclic".into(),
        bones: vec![
            Bone::new(
                sid("a"),
                "A",
                Some(sid("b")),
                BoneLocalTransform::identity(),
            ),
            Bone::new(
                sid("b"),
                "B",
                Some(sid("a")),
                BoneLocalTransform::identity(),
            ),
        ],
    };
    let mut app = build_app();
    let err = spawn_rig(app.world_mut(), &sk, None, Transform::default()).unwrap_err();
    assert!(
        matches!(
            err,
            editor_bevy::rig::RigBevyError::Model(RigError::Cycle(_))
        ),
        "got {err:?}"
    );
    app.update();
    let world = app.world_mut();
    let mut q = world.query::<&RigBone>();
    let count = q.iter(world).count();
    assert_eq!(count, 0, "rejected spawn must leave no bone entities");
}

#[test]
fn rig_root_and_bone_hierarchy_shape() {
    let sk = chain();
    let mut app = build_app();
    let spawn = spawn_rig(app.world_mut(), &sk, None, Transform::default()).unwrap();
    app.update();

    let world = app.world();
    // Root bone hangs under the rig root; shin under thigh (ChildOf).
    let hips_parent = world.get::<ChildOf>(spawn.bones[&sid("hips")]).unwrap().0;
    assert_eq!(hips_parent, spawn.root);
    let shin_parent = world.get::<ChildOf>(spawn.bones[&sid("shin")]).unwrap().0;
    assert_eq!(shin_parent, spawn.bones[&sid("thigh")]);
    assert!(world.get::<editor_bevy::rig::RigRoot>(spawn.root).is_some());
    assert_eq!(
        world
            .get::<RigBone>(spawn.bones[&sid("toe")])
            .unwrap()
            .bone_id,
        sid("toe")
    );
}
