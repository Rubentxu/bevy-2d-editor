//! TASK-209 (C03) Bevy witness: one authored silhouette materializes
//! as a real Bevy mesh in the world.
//!
//! Path: `Path2D` (editor-model) → flatten/triangulate
//! (`MeshGeometry`) → `editor_bevy::geometry_mesh::mesh_from_geometry`
//! → `Assets<Mesh>` + `Mesh2d` entity in a headless `App`
//! (`MinimalPlugins`, no window/GPU — same pattern as
//! `shared_gameplay_preview.rs`). Asserts the stored mesh attributes
//! (positions `z=0`, +Z normals, UV = xy, `u32` indices) match the
//! source geometry exactly, and triangle area equals the silhouette
//! area. GPU rasterization itself is NOT_RUN here (offscreen harness
//! pattern owns pixels); attribute-level renderability is the claim.
//!
//! Run: `bld rust cargo test -p editor-bevy --test geometry_mesh`

use bevy::mesh::{Indices, Mesh, Mesh2d, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use editor_bevy::geometry_mesh::{mesh_from_geometry, spawn_geometry_mesh};
use editor_model::document::Vec2;
use editor_model::geometry::Silhouette;
use editor_model::geometry::{CornerRadii, MeshGeometry, Path2D};

fn rounded_rect_mesh() -> (MeshGeometry, f32) {
    let path = Path2D::rounded_rect(
        Vec2::new(0.0, 0.0),
        Vec2::new(10.0, 6.0),
        CornerRadii::uniform(2.0),
    );
    let sil = Silhouette::from_path(&path, 0.01).unwrap();
    let area = sil.area();
    (sil.triangulate().unwrap(), area)
}

#[test]
fn geometry_mesh_attributes_match_source_geometry() {
    let (geometry, _area) = rounded_rect_mesh();
    let mesh = mesh_from_geometry(&geometry);

    assert_eq!(mesh.primitive_topology(), PrimitiveTopology::TriangleList);

    let positions = match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(VertexAttributeValues::Float32x3(values)) => values.clone(),
        other => panic!("expected Float32x3 positions, got {other:?}"),
    };
    assert_eq!(positions.len(), geometry.vertices.len());
    for (stored, expected) in positions.iter().zip(&geometry.vertices) {
        assert_eq!(*stored, [expected.x, expected.y, 0.0]);
    }

    let normals = match mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
        Some(VertexAttributeValues::Float32x3(values)) => values.clone(),
        other => panic!("expected Float32x3 normals, got {other:?}"),
    };
    assert!(normals.iter().all(|n| *n == [0.0, 0.0, 1.0]));

    let uvs = match mesh.attribute(Mesh::ATTRIBUTE_UV_0) {
        Some(VertexAttributeValues::Float32x2(values)) => values.clone(),
        other => panic!("expected Float32x2 uvs, got {other:?}"),
    };
    for (stored, expected) in uvs.iter().zip(&geometry.vertices) {
        assert_eq!(*stored, [expected.x, expected.y]);
    }

    match mesh.indices() {
        Some(Indices::U32(indices)) => assert_eq!(*indices, geometry.indices),
        other => panic!("expected U32 indices, got {other:?}"),
    }
    assert_eq!(mesh.count_vertices(), geometry.vertices.len());
}

#[test]
fn geometry_mesh_loads_into_bevy_world() {
    let (geometry, silhouette_area) = rounded_rect_mesh();

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.insert_resource(Assets::<Mesh>::default());

    let entity = spawn_geometry_mesh(app.world_mut(), &geometry);
    app.update();

    // The entity exists in the real Bevy world carrying our mesh.
    let world = app.world_mut();
    let mesh2d = world.get::<Mesh2d>(entity).expect("Mesh2d component");
    let meshes = world.resource::<Assets<Mesh>>();
    let mesh = meshes.get(&mesh2d.0).expect("mesh asset loaded");
    assert_eq!(mesh.primitive_topology(), PrimitiveTopology::TriangleList);
    assert_eq!(mesh.count_vertices(), geometry.vertices.len());
    match mesh.indices() {
        Some(Indices::U32(indices)) => assert_eq!(*indices, geometry.indices),
        other => panic!("expected U32 indices, got {other:?}"),
    }

    // Renderable-area sanity from the world-stored attributes: the
    // triangle area in the asset equals the authored silhouette area.
    let positions = match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(VertexAttributeValues::Float32x3(values)) => values.clone(),
        other => panic!("expected positions, got {other:?}"),
    };
    let indices = match mesh.indices() {
        Some(Indices::U32(indices)) => indices.clone(),
        _ => unreachable!(),
    };
    let mut area = 0.0f32;
    for tri in indices.chunks_exact(3) {
        let a = positions[tri[0] as usize];
        let b = positions[tri[1] as usize];
        let c = positions[tri[2] as usize];
        area += ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() * 0.5;
    }
    assert!(
        (area - silhouette_area).abs() <= silhouette_area * 1e-4,
        "world mesh area {area} vs silhouette {silhouette_area}"
    );
}

#[test]
fn empty_geometry_yields_valid_empty_mesh() {
    let mesh = mesh_from_geometry(&MeshGeometry::default());
    assert_eq!(mesh.count_vertices(), 0);
    match mesh.indices() {
        Some(Indices::U32(indices)) => assert!(indices.is_empty()),
        other => panic!("expected empty U32 indices, got {other:?}"),
    }
}
