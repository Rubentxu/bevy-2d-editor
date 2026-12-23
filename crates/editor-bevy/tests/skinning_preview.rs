//! TASK-213 (C07) Bevy witness: the pure CPU deformation writes into
//! a real Bevy `Mesh2d` — bind positions verbatim at rest, known
//! analytic positions under a 90° hand pose, indices untouched, no
//! NaN — and re-posing back to bind restores the exact bind asset.
//!
//! CPU/GPU comparison is **NOT_RUN** here (declared in
//! `editor_bevy::skinning`): no skinned `Material2d` pipeline exists
//! in this repo to compare against. What this file proves with a real
//! `App`: the seam materializes, rewrites and rejects exactly like
//! the C03/C06 pattern.
//!
//! Run: `bld rust cargo test -p editor-bevy --test skinning_preview`

use std::f32::consts::FRAC_PI_2;

use bevy::mesh::{Indices, Mesh, VertexAttributeValues};
use bevy::prelude::*;
use editor_bevy::skinning::{SkinningBevyError, apply_skinned_pose, spawn_skinned_mesh};
use editor_model::composition::RigPoint;
use editor_model::document::Vec2;
use editor_model::geometry::MeshGeometry;
use editor_model::ids::StableId;
use editor_model::rig::{Bone, BoneLocalTransform, Pose, Skeleton};
use editor_model::skinning::{SkinnedMesh, VertexWeights};

const TOL: f32 = 1e-4;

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

/// hips at the origin; hand 20 units along +x (same fixture as the
/// model tests). Bind: hips = I, hand = T(20, 0).
fn skeleton() -> Skeleton {
    let mut sk = Skeleton::new("hero");
    sk.add_bone(Bone::root(
        sid("hips"),
        "Hips",
        trs(0.0, 0.0, 0.0, 1.0, 1.0),
    ))
    .unwrap();
    sk.add_bone(Bone::new(
        sid("hand"),
        "Hand",
        Some(sid("hips")),
        trs(20.0, 0.0, 0.0, 1.0, 1.0),
    ))
    .unwrap();
    sk
}

fn skinned_tri() -> SkinnedMesh {
    SkinnedMesh::new(
        "tri",
        MeshGeometry {
            vertices: vec![
                Vec2::new(30.0, 10.0),
                Vec2::new(20.0, 0.0),
                Vec2::new(0.0, 0.0),
            ],
            indices: vec![0, 1, 2],
        },
        vec![
            VertexWeights::rigid(sid("hand")),
            VertexWeights::rigid(sid("hips")),
            VertexWeights::rigid(sid("hips")),
        ],
    )
}

fn build_app(with_assets: bool) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    if with_assets {
        app.insert_resource(Assets::<Mesh>::default());
    }
    app
}

fn stored_positions(world: &World, entity: Entity) -> Vec<[f32; 3]> {
    let mesh2d = world.get::<Mesh2d>(entity).expect("Mesh2d component");
    let mesh = world
        .resource::<Assets<Mesh>>()
        .get(&mesh2d.0)
        .expect("mesh asset loaded");
    match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(VertexAttributeValues::Float32x3(v)) => v.clone(),
        other => panic!("expected Float32x3 positions, got {other:?}"),
    }
}

fn stored_indices(world: &World, entity: Entity) -> Vec<u32> {
    let mesh2d = world.get::<Mesh2d>(entity).expect("Mesh2d component");
    let mesh = world
        .resource::<Assets<Mesh>>()
        .get(&mesh2d.0)
        .expect("mesh asset loaded");
    match mesh.indices() {
        Some(Indices::U32(v)) => v.clone(),
        other => panic!("expected U32 indices, got {other:?}"),
    }
}

fn assert_positions_near(got: &[[f32; 3]], want: &[[f32; 3]], ctx: &str) {
    assert_eq!(got.len(), want.len(), "{ctx}: vertex count");
    for (i, (g, w)) in got.iter().zip(want.iter()).enumerate() {
        assert!(
            g.iter().all(|c| c.is_finite()),
            "{ctx}: vertex {i} must be finite, got {g:?}"
        );
        for c in 0..3 {
            assert!(
                (g[c] - w[c]).abs() <= TOL,
                "{ctx}: vertex {i} component {c}: got {}, want {}",
                g[c],
                w[c]
            );
        }
    }
}

#[test]
fn skinned_mesh_spawns_binds_and_reposes_with_known_positions() {
    let sk = skeleton();
    let skinned = skinned_tri();
    let mut app = build_app(true);

    // Bind spawn: stored positions are the bind vertices verbatim.
    let entity = spawn_skinned_mesh(app.world_mut(), &sk, None, &skinned).unwrap();
    app.update();
    let bind_positions = stored_positions(app.world(), entity);
    assert_eq!(
        bind_positions,
        vec![[30.0, 10.0, 0.0], [20.0, 0.0, 0.0], [0.0, 0.0, 0.0],]
    );
    assert_eq!(stored_indices(app.world(), entity), vec![0, 1, 2]);

    // Hand +90° about (20,0): hand-rigid (30,10) -> (10,10); the
    // hips-rigid vertices stay put. Indices untouched, nothing NaN.
    let mut pose = Pose::new("reach");
    pose.set_rotation(sid("hand"), FRAC_PI_2);
    apply_skinned_pose(app.world_mut(), entity, &sk, Some(&pose), &skinned).unwrap();
    app.update();
    assert_positions_near(
        &stored_positions(app.world(), entity),
        &[[10.0, 10.0, 0.0], [20.0, 0.0, 0.0], [0.0, 0.0, 0.0]],
        "posed",
    );
    let indices = stored_indices(app.world(), entity);
    assert_eq!(indices, vec![0, 1, 2]);
    assert!(indices.iter().all(|&i| (i as usize) < 3));

    // Back to bind: the exact bind positions are restored.
    apply_skinned_pose(app.world_mut(), entity, &sk, None, &skinned).unwrap();
    app.update();
    assert_eq!(stored_positions(app.world(), entity), bind_positions);
}

#[test]
fn spawn_rejects_invalid_weights_and_missing_assets() {
    let sk = skeleton();
    let mut app = build_app(true);
    let mut bad = skinned_tri();
    bad.weights[0] = VertexWeights::rigid(sid("ghost"));
    let err = spawn_skinned_mesh(app.world_mut(), &sk, None, &bad).unwrap_err();
    assert!(
        matches!(err, SkinningBevyError::Model(_)),
        "ghost bone must be a model error, got {err:?}"
    );
    // Nothing spawned: no Mesh2d entity exists in the world.
    let mut query = app.world_mut().query::<&Mesh2d>();
    assert_eq!(query.iter(app.world()).count(), 0);

    // Missing Assets<Mesh> fails loudly before spawning.
    let mut bare = build_app(false);
    let err = spawn_skinned_mesh(bare.world_mut(), &sk, None, &skinned_tri()).unwrap_err();
    assert!(
        matches!(err, SkinningBevyError::MissingAssets(_)),
        "got {err:?}"
    );
}
