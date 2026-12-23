//! TASK-217 (C11) Bevy seam witness: a live procedural-motion
//! sample (pure generator) and its C08 bake both land on the
//! spawned rig through the existing `apply_rig_pose` /
//! `apply_bone_clip` seams, reproducing the pure FK matrices —
//! the generator adds poses only, never a second evaluator.
//!
//! Run: `bld rust cargo test -p editor-bevy --test motion_preview`

use bevy::prelude::*;
use bevy::transform::TransformPlugin;
use editor_bevy::rig::{apply_bone_clip, apply_rig_pose, spawn_rig};
use editor_model::document::Vec2;
use editor_model::geometry::Affine2D;
use editor_model::ids::StableId;
use editor_model::rig::{Pose, evaluate_fk};
use editor_model::rig_motion::{GaitParams, MotionGenerator, Terrain};
use editor_model::rig_templates::{RigTemplateKind, generate_rig_template};

const WORLD_TOLERANCE: f32 = 1e-4;

fn sid(s: &str) -> StableId {
    StableId::new(s)
}

fn build_app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugins(TransformPlugin);
    app
}

fn world_affine(world: &World, entity: Entity) -> Affine2D {
    let global = world.get::<GlobalTransform>(entity).expect("GlobalTransform");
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
    app: &App,
    spawn: &editor_bevy::rig::RigSpawn,
    pose: &Pose,
    skeleton: &editor_model::rig::Skeleton,
    ctx: &str,
) {
    let pure = evaluate_fk(skeleton, Some(pose)).unwrap();
    assert_eq!(spawn.bones.len(), pure.len(), "{ctx}: bone count");
    for (id, expected) in &pure {
        let got = world_affine(app.world(), spawn.bones[id]);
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
                "{ctx}: bone {id} field {name}: bevy {g} vs pure FK {e}"
            );
        }
    }
}

#[test]
fn live_generator_sample_and_bake_apply_on_spawned_rig() {
    let bundle = generate_rig_template(
        RigTemplateKind::Biped,
        &RigTemplateKind::Biped.default_params(),
        7,
    )
    .unwrap();
    let sk = &bundle.skeleton;
    let world0 = evaluate_fk(sk, None).unwrap();
    let foot_y = world0[&sid("foot_left")].apply(Vec2::new(0.0, 0.0)).y;
    let generator = MotionGenerator::walk(
        sk,
        Some(&bundle.joint_limits),
        GaitParams {
            speed: 180.0,
            ..GaitParams::default()
        },
        Terrain::flat(foot_y),
    )
    .unwrap();

    let mut app = build_app();
    let spawn = spawn_rig(
        app.world_mut(),
        sk,
        None,
        Transform::from_translation(Vec3::new(12.0, -3.0, 0.0)),
    )
    .unwrap();
    app.update();

    // Live runtime-procedural path: sample -> apply_rig_pose.
    for t in [0.0, 137.0, 311.0] {
        let pose = generator.sample(t).unwrap();
        apply_rig_pose(app.world_mut(), &spawn, sk, Some(&pose)).unwrap();
        app.update();
        // Pure FK under the same root translation the Bevy root carries.
        let root = Affine2D::translation(Vec2::new(12.0, -3.0));
        let pure = editor_model::rig::evaluate_fk_with_root(sk, Some(&pose), &root).unwrap();
        for (id, expected) in &pure {
            let got = world_affine(app.world(), spawn.bones[id]);
            assert!(
                (got.e - expected.e).abs() <= WORLD_TOLERANCE
                    && (got.f - expected.f).abs() <= WORLD_TOLERANCE,
                "live t={t} bone {id}: bevy ({},{}) vs pure ({},{})",
                got.e,
                got.f,
                expected.e,
                expected.f
            );
        }
    }

    // Baked path: bake at 60 fps, apply_bone_clip at a baked instant.
    let clip = generator.bake("walk_baked", 60.0).unwrap();
    let t = 1000.0 / 60.0 * 7.0;
    let applied = apply_bone_clip(app.world_mut(), &spawn, sk, &clip, t).unwrap();
    app.update();
    let live = generator.sample(t).unwrap();
    let ra = applied
        .overrides
        .get(&sid("thigh_left"))
        .and_then(|o| o.rotation_rad)
        .unwrap();
    let rb = live
        .overrides
        .get(&sid("thigh_left"))
        .and_then(|o| o.rotation_rad)
        .unwrap();
    assert!(
        (ra - rb).abs() <= 1e-4,
        "baked sample equals live sample at baked instant: {ra} vs {rb}"
    );
    // Full-matrix equivalence for the baked pose under root offset.
    let root = Affine2D::translation(Vec2::new(12.0, -3.0));
    let pure = editor_model::rig::evaluate_fk_with_root(sk, Some(&applied), &root).unwrap();
    for (id, expected) in &pure {
        let got = world_affine(app.world(), spawn.bones[id]);
        assert!(
            (got.a - expected.a).abs() <= WORLD_TOLERANCE
                && (got.b - expected.b).abs() <= WORLD_TOLERANCE
                && (got.c - expected.c).abs() <= WORLD_TOLERANCE
                && (got.d - expected.d).abs() <= WORLD_TOLERANCE
                && (got.e - expected.e).abs() <= WORLD_TOLERANCE
                && (got.f - expected.f).abs() <= WORLD_TOLERANCE,
            "baked bone {id} matrix mismatch"
        );
    }
}
