//! Bevy materialization of skinned meshes (TASK-213, C07).
//!
//! CPU preview seam for [`SkinnedMesh`](editor_model::skinning::SkinnedMesh):
//! the pure linear-blend deformation
//! ([`deform_mesh`](editor_model::skinning::deform_mesh)) runs in
//! `editor-model`, and this module writes the deformed positions into
//! a real Bevy [`Mesh`] spawned as a `Mesh2d` entity — the same
//! spawn/assert pattern `geometry_mesh` (C03) and `slots` (C06) use.
//! Deformed vertices are already rig-space world positions, so the
//! entity carries an identity [`Transform`] and the mesh attributes
//! hold the posed points directly; re-posing
//! ([`apply_skinned_pose`]) recomputes the deformation and replaces
//! the mesh asset's positions (whole [`mesh_from_geometry`](crate::geometry_mesh::mesh_from_geometry)
//! asset, so spawn and re-pose share one attribute convention).
//!
//! GPU comparison is **NOT_RUN** here (declared, exact reason): the
//! repo registers no skinned `Material2d` pipeline — Bevy 0.20's 2D
//! `ColorMaterial` path has no vertex-blend skinning shader to compare
//! CPU output against (the same constraint `slots` documents for
//! clipping fragments), and building that pipeline is the Studio's
//! C12 work, disproportionate for this slice. The pure CPU result is
//! asserted attribute-by-attribute in `tests/skinning_preview.rs`.
//!
//! The spawning [`World`] must carry an `Assets<Mesh>` resource (the
//! preview plugin set registers it; headless tests insert it
//! explicitly); a missing resource fails loudly before anything
//! spawns, mirroring `slots`. GUI/SDK/DSL/CLI/MCP/WebMCP/Code Mode
//! weight painting is likewise NOT_RUN until C12/TASK-218 — this
//! seam is what that surface will drive.

use bevy::mesh::Mesh;
use bevy::prelude::*;
use editor_model::rig::{Pose, Skeleton};
use editor_model::skinning::{SkinnedMesh, SkinningError, deform_mesh};
use thiserror::Error;

use crate::geometry_mesh::mesh_from_geometry;

/// Errors from the Bevy skinning seam: model validation/deformation
/// failures (nothing spawns or is rewritten), asset-resource absence,
/// and missing mesh entities behind the seam's back.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum SkinningBevyError {
    /// The skinned mesh/skeleton/pose failed model validation or
    /// deformation (unknown bone, bad weights, non-finite result…).
    #[error("skinning model error: {0}")]
    Model(#[from] SkinningError),
    /// The `Assets<Mesh>` resource is not registered in the world.
    #[error("missing asset resource: {0}")]
    MissingAssets(String),
    /// The entity no longer carries a `Mesh2d` (despawned or never
    /// spawned by [`spawn_skinned_mesh`]).
    #[error("skinned mesh entity missing: {0}")]
    MissingMesh(Entity),
}

/// Spawn `skinned` deformed under `pose` (`None` = bind pose) as a
/// `Mesh2d` entity with identity transform (deformed positions are
/// rig-space world points). Returns the entity.
///
/// Deformation/validation and the `Assets<Mesh>` presence check run
/// before anything spawns, so a rejected call leaves the world
/// untouched.
pub fn spawn_skinned_mesh(
    world: &mut World,
    skeleton: &Skeleton,
    pose: Option<&Pose>,
    skinned: &SkinnedMesh,
) -> Result<Entity, SkinningBevyError> {
    let deformed = deform_mesh(skeleton, pose, skinned)?;
    if world.get_resource::<Assets<Mesh>>().is_none() {
        return Err(SkinningBevyError::MissingAssets("Assets<Mesh>".to_string()));
    }
    let handle = {
        let mut meshes = world.resource_mut::<Assets<Mesh>>();
        meshes.add(mesh_from_geometry(&deformed))
    };
    Ok(world
        .spawn((
            Name::new(skinned.name.clone()),
            Mesh2d(handle),
            Transform::default(),
        ))
        .id())
}

/// Re-pose a mesh spawned by [`spawn_skinned_mesh`]: recompute the
/// CPU deformation for `pose` and replace the entity's mesh asset
/// with the new positions (indices unchanged — deformation never
/// touches topology). Validation/deformation run before the asset
/// is touched, so a rejected pose leaves the current mesh intact.
pub fn apply_skinned_pose(
    world: &mut World,
    entity: Entity,
    skeleton: &Skeleton,
    pose: Option<&Pose>,
    skinned: &SkinnedMesh,
) -> Result<(), SkinningBevyError> {
    let deformed = deform_mesh(skeleton, pose, skinned)?;
    let Some(mesh2d) = world.get::<Mesh2d>(entity) else {
        return Err(SkinningBevyError::MissingMesh(entity));
    };
    let handle = mesh2d.0.clone();
    let mut meshes = world.resource_mut::<Assets<Mesh>>();
    match meshes.get_mut(&handle) {
        Some(mut mesh) => {
            *mesh = mesh_from_geometry(&deformed);
            Ok(())
        }
        None => Err(SkinningBevyError::MissingMesh(entity)),
    }
}
