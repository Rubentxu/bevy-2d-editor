//! TASK-214 (C08) Bevy witness: a typed bone clip previewed through
//! `apply_bone_clip` lands on the same world matrices as pure
//! sampling + FK (`clip.sample(t)` → `evaluate_fk`), and a layer
//! composition previews identically to pure `compose_layers`.
//!
//! Path: `BoneClip` (editor-model) → pure `sample`/`compose_layers` →
//! `apply_rig_pose` → Bevy native propagation (`TransformPlugin`) →
//! `GlobalTransform`. The assertions mirror `rig_fk.rs` (declared
//! [`WORLD_TOLERANCE`]): one sampling definition, two consumers.
//!
//! Run: `bld rust cargo test -p editor-bevy --test bone_clip_preview`

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;
use bevy::transform::TransformPlugin;
use editor_bevy::rig::{
    BoneClipPreviewError, RigSpawn, apply_bone_clip, apply_layer_composition, spawn_rig,
};
use editor_model::bone_clip::{
    BoneClip, BoneTrack, ClipLayer, Easing, LayerMode, LoopMode, compose_layers,
};
use editor_model::composition::RigPoint;
use editor_model::document::Vec2;
use editor_model::geometry::Affine2D;
use editor_model::ids::StableId;
use editor_model::rig::{Bone, BoneLocalTransform, Skeleton, evaluate_fk};

/// Declared equivalence tolerance (same as `rig_fk.rs`): pure FK vs
/// Bevy `GlobalTransform` decomposition/recomposition roundtrip.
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

fn chain() -> Skeleton {
    let mut sk = Skeleton::new("hero");
    sk.add_bone(Bone::root(sid("hips"), "Hips", trs(100.0, 0.0, 0.0)))
        .unwrap();
    sk.add_bone(Bone::new(
        sid("thigh"),
        "Thigh",
        Some(sid("hips")),
        trs(10.0, 0.0, FRAC_PI_2),
    ))
    .unwrap();
    sk.add_bone(Bone::new(
        sid("shin"),
        "Shin",
        Some(sid("thigh")),
        trs(10.0, 0.0, 0.0),
    ))
    .unwrap();
    sk
}

/// Smoothstep thigh swing (0 → π/2) + hips rise, 1000 ms `Once`.
fn swing_clip() -> BoneClip {
    BoneClip {
        name: "swing".into(),
        duration_ms: 1000.0,
        loop_mode: LoopMode::Once,
        tracks: vec![
            BoneTrack::new(sid("thigh"))
                .with_rotation_key(0.0, 0.0, Easing::Smoothstep)
                .with_rotation_key(1000.0, FRAC_PI_2, Easing::Linear),
            BoneTrack::new(sid("hips"))
                .with_translation_key(0.0, RigPoint::new(100.0, 0.0), Easing::Linear)
                .with_translation_key(1000.0, RigPoint::new(100.0, 20.0), Easing::Linear),
        ],
        markers: Vec::new(),
        events: Vec::new(),
    }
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
    spawn: &RigSpawn,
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
fn bone_clip_preview_matches_pure_sampling_at_instants() {
    let sk = chain();
    let clip = swing_clip();
    let mut app = build_app();
    let spawn = spawn_rig(
        app.world_mut(),
        &sk,
        None,
        Transform::from_translation(Vec3::ZERO),
    )
    .unwrap();
    app.update();

    // Two non-key instants (eased mid-segment values), pattern C04.
    for t in [333.0_f32, 777.0_f32] {
        let pose = apply_bone_clip(app.world_mut(), &spawn, &sk, &clip, t).unwrap();
        // The seam returns the pure sample (bitwise): preview == headless.
        assert_eq!(
            pose,
            clip.sample(t).unwrap(),
            "seam must return the pure sample"
        );
        app.update();
        let pure = evaluate_fk(&sk, Some(&pose)).unwrap();
        assert_matches_pure(app.world(), &spawn, &pure, &format!("clip at {t} ms"));
    }
}

#[test]
fn layer_composition_preview_matches_pure_compose() {
    let sk = chain();
    let layers = vec![
        ClipLayer::new(swing_clip(), LayerMode::Override),
        ClipLayer::new(
            BoneClip {
                name: "nudge".into(),
                duration_ms: 1000.0,
                loop_mode: LoopMode::Once,
                tracks: vec![BoneTrack::new(sid("shin")).with_rotation_key(
                    0.0,
                    0.3,
                    Easing::Linear,
                )],
                markers: Vec::new(),
                events: Vec::new(),
            },
            LayerMode::Additive,
        ),
    ];
    let mut app = build_app();
    let spawn = spawn_rig(
        app.world_mut(),
        &sk,
        None,
        Transform::from_translation(Vec3::ZERO),
    )
    .unwrap();
    app.update();

    let t = 500.0;
    let pose = apply_layer_composition(app.world_mut(), &spawn, &sk, &layers, t).unwrap();
    assert_eq!(pose, compose_layers(&sk, &layers, t).unwrap());
    app.update();
    let pure = evaluate_fk(&sk, Some(&pose)).unwrap();
    assert_matches_pure(app.world(), &spawn, &pure, "composition at 500 ms");
}

#[test]
fn out_of_range_time_errors_without_writing() {
    let sk = chain();
    let clip = swing_clip(); // Once, 1000 ms
    let mut app = build_app();
    let spawn = spawn_rig(
        app.world_mut(),
        &sk,
        None,
        Transform::from_translation(Vec3::ZERO),
    )
    .unwrap();
    // Pose at 500 ms first, then a failing apply must leave it intact.
    let good = apply_bone_clip(app.world_mut(), &spawn, &sk, &clip, 500.0).unwrap();
    app.update();
    let err = apply_bone_clip(app.world_mut(), &spawn, &sk, &clip, 1500.0).unwrap_err();
    assert!(
        matches!(err, BoneClipPreviewError::Clip(_)),
        "expected clip sampling error, got {err:?}"
    );
    app.update();
    let pure = evaluate_fk(&sk, Some(&good)).unwrap();
    assert_matches_pure(
        app.world(),
        &spawn,
        &pure,
        "failed apply leaves previous pose untouched",
    );
}
