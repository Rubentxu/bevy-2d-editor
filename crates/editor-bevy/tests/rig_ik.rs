//! TASK-211 (C05) Bevy witness: a pose produced by the pure
//! two-bone IK + constraints pipeline ([`solve_rig`]) applied
//! through [`spawn_rig`] / [`apply_rig_pose`] lands on the same
//! world matrices as the pure FK evaluation — the IK layer adds
//! overrides only, never a second evaluator.
//!
//! Run: `bld rust cargo test -p editor-bevy --test rig_ik`

use bevy::prelude::*;
use bevy::transform::TransformPlugin;
use editor_bevy::rig::{apply_rig_pose, spawn_rig};
use editor_model::composition::RigPoint;
use editor_model::document::Vec2;
use editor_model::geometry::Affine2D;
use editor_model::ids::StableId;
use editor_model::rig::{Bone, BoneLocalTransform, Skeleton, evaluate_fk};
use editor_model::rig_ik::{
    Constraint, IkGoal, TransformChannels, solve_rig, solve_two_bone_ik,
};

/// Declared equivalence tolerance, pure FK vs Bevy GlobalTransform
/// (same value as the TASK-210 witness).
const WORLD_TOLERANCE: f32 = 1e-4;

fn sid(s: &str) -> StableId {
    StableId::new(s)
}

fn trs(x: f32, y: f32, rot: f32) -> BoneLocalTransform {
    BoneLocalTransform {
        translation: RigPoint::new(x, y),
        rotation_rad: rot,
        scale: Vec2::new(1.0, 1.0),
        pivot: RigPoint::new(0.0, 0.0),
    }
}

/// root(0,0) → upper(3,0) → fore(4,0), plus an independent marker
/// root bone the transform constraint copies rotation from.
fn arm() -> Skeleton {
    let mut sk = Skeleton::new("arm");
    sk.add_bone(Bone::root(sid("root"), "Root", trs(0.0, 0.0, 0.0)))
        .unwrap();
    sk.add_bone(Bone::new(
        sid("upper"),
        "Upper",
        Some(sid("root")),
        trs(3.0, 0.0, 0.0),
    ))
    .unwrap();
    sk.add_bone(Bone::new(
        sid("fore"),
        "Fore",
        Some(sid("upper")),
        trs(4.0, 0.0, 0.0),
    ))
    .unwrap();
    sk.add_bone(Bone::root(
        sid("marker"),
        "Marker",
        trs(0.0, 0.0, std::f32::consts::FRAC_PI_2),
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
fn ik_pose_applied_in_bevy_reaches_target_and_matches_pure_fk() {
    let sk = arm();
    // 3-4-5 goal at distance 5, then a rotation-copy constraint
    // (marker → fore, weight 1) so the applied pose exercises both
    // IK overrides and constraint merges through the Bevy seam.
    let goal = IkGoal::new(sid("root"), sid("upper"), sid("fore"), RigPoint::new(5.0, 0.0));
    let single = solve_two_bone_ik(&sk, None, &goal, 1e-3).unwrap();
    assert_eq!(single.status, editor_model::rig_ik::IkStatus::Reached);

    let cons = vec![Constraint::transform(
        sid("marker"),
        sid("fore"),
        TransformChannels::rotation_only(),
        1.0,
    )];
    let solution = solve_rig(
        &sk,
        None,
        &Affine2D::identity(),
        &[goal],
        &cons,
        1e-3,
    )
    .unwrap();

    let mut app = build_app();
    let spawn = spawn_rig(app.world_mut(), &sk, None, Transform::default()).unwrap();
    app.update();
    apply_rig_pose(app.world_mut(), &spawn, &sk, Some(&solution.pose)).unwrap();
    app.update();

    // The effector origin still reaches the IK target through Bevy
    // propagation (the constraint rotates fore about its own
    // origin, which does not move the origin).
    let world = app.world();
    let fore = world_affine(world, spawn.bones[&sid("fore")]);
    let o = fore.apply(Vec2::new(0.0, 0.0));
    assert!(
        (o.x - 5.0).abs() <= WORLD_TOLERANCE && o.y.abs() <= WORLD_TOLERANCE,
        "fore world origin via Bevy: {o:?}"
    );

    let pure = evaluate_fk(&sk, Some(&solution.pose)).unwrap();
    assert_matches_pure(world, &spawn, &pure, "IK+constraint pose");
}
