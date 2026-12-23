//! Bevy materialization of common procedural geometry (TASK-209, C03).
//!
//! Converts the pure [`MeshGeometry`](editor_model::geometry::MeshGeometry)
//! produced by `editor-model`'s triangulation into a real Bevy
//! [`Mesh`] (positions/normals/UVs + `u32` indices) and spawns it in a
//! [`World`] as a `Mesh2d` entity — the preview path a Studio consumer
//! uses to render authored silhouettes. No geometry is computed here:
//! flattening, triangulation and collider derivation live once in
//! `editor-model` (see its `geometry` module docs for the crate
//! evaluation behind that split and the NOT_RUN list).
//!
//! UV convention: vertex xy copied verbatim (identity mapping in local
//! units). Atlas/material owners (C06/C14) remap UVs at bind time; this
//! layer only guarantees renderable attributes.
//!
//! The focal test (`tests/geometry_mesh.rs`) drives this through the
//! real Bevy runtime headlessly (minimal plugins, no GPU): it asserts
//! the spawned entity carries the mesh and that the stored
//! position/normal/UV/index attributes match the source geometry
//! exactly. Actual GPU rasterization of the preview is exercised by
//! the offscreen harness pattern, not here.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, Mesh, Mesh2d, PrimitiveTopology};
use bevy::prelude::*;
use editor_model::geometry::MeshGeometry;

/// Materialize a [`MeshGeometry`] as a Bevy triangle-list [`Mesh`]:
/// positions at `z = 0`, +Z normals, UV = vertex xy (identity local
/// mapping), `u32` indices. An empty geometry yields an empty (but
/// valid) mesh with no indices.
pub fn mesh_from_geometry(geometry: &MeshGeometry) -> Mesh {
    let positions: Vec<[f32; 3]> = geometry.vertices.iter().map(|p| [p.x, p.y, 0.0]).collect();
    let normals: Vec<[f32; 3]> = vec![[0.0, 0.0, 1.0]; geometry.vertices.len()];
    let uvs: Vec<[f32; 2]> = geometry.vertices.iter().map(|p| [p.x, p.y]).collect();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(geometry.indices.clone()))
}

/// Add the geometry's mesh to the world's `Assets<Mesh>` resource and
/// spawn it as a `Mesh2d` entity (with an identity [`Transform`]);
/// returns the entity. The caller ensures the `Assets<Mesh>` resource
/// exists (the render plugin registers it in normal previews; headless
/// tests insert it explicitly). Material binding is the caller's layer
/// (preview materials attach `MeshMaterial2d` alongside), mirroring how
/// sprites bind.
pub fn spawn_geometry_mesh(world: &mut World, geometry: &MeshGeometry) -> Entity {
    let handle = {
        let mut meshes = world.resource_mut::<Assets<Mesh>>();
        meshes.add(mesh_from_geometry(geometry))
    };
    world.spawn((Mesh2d(handle), Transform::default())).id()
}
