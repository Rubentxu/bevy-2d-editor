//! Bevy materialization of the production rig (TASK-210, C04).
//!
//! Spawns a [`Skeleton`](editor_model::rig::Skeleton) into a Bevy
//! [`World`] as one root entity plus one entity per bone, wired with
//! Bevy's native `ChildOf` hierarchy and local [`Transform`]s taken
//! from the model's *effective* locals
//! ([`Skeleton::effective_local`](editor_model::rig::Skeleton::effective_local)).
//! No second scene engine is introduced: Bevy's own transform
//! propagation (`TransformPlugin`, part of the normal preview plugin
//! set) computes each bone's `GlobalTransform`, and the pure FK
//! evaluation ([`evaluate_fk`](editor_model::rig::evaluate_fk)) — the
//! function headless consumers call directly — composes the same
//! locals by hand. The focal test (`tests/rig_fk.rs`) asserts both
//! paths land on identical world matrices (declared tolerance there),
//! which is the headless == preview guarantee for FK: one evaluation
//! definition, two consumers, no look-alike reimplementation.
//!
//! Moving the root entity's `Transform` or re-posing via
//! [`apply_rig_pose`] therefore moves every descendant through the
//! native propagation — nothing rig-specific runs per frame.
//!
//! NOT_RUN here (declared, owned by sister tasks): IK (C05), slots /
//! skins / mesh skinning (C06), the rigging/Animation GUI (C12),
//! and persisting a `Skeleton` inside `SceneDocument` — this module is
//! the spawn/update seam those surfaces will drive. Typed bone clips
//! (C08) sample to a `Pose` in `editor-model` and land here through
//! [`apply_bone_clip`] / [`apply_layer_composition`] — the same
//! `apply_rig_pose` write path, so preview == pure sampling by
//! construction (asserted in `tests/bone_clip_preview.rs`). The spawning
//! [`World`] must have `TransformPlugin` for `GlobalTransform`
//! propagation (the preview's default plugin set includes it;
//! headless apps add it explicitly, as the harness offscreen profile
//! does).

use std::collections::BTreeMap;

use bevy::prelude::*;
use editor_model::bone_clip::{BoneClip, BoneClipError, ClipLayer, compose_layers};
use editor_model::ids::StableId;
use editor_model::rig::{BoneLocalTransform, Pose, RigError, Skeleton};
use thiserror::Error;

/// Marker component on the rig root entity (the single parent of all
/// root bones). Carries the skeleton name for inspector/debug use.
#[derive(Component, Debug, Clone)]
pub struct RigRoot {
    /// Name of the spawned skeleton.
    pub skeleton_name: String,
}

/// Marker component on every bone entity: which model bone it is.
#[derive(Component, Debug, Clone)]
pub struct RigBone {
    /// Stable id of the bone in the [`Skeleton`].
    pub bone_id: StableId,
}

/// Handles returned by [`spawn_rig`]: the root entity and the
/// bone-id → entity map (authoring-independent sorted order).
#[derive(Debug, Clone)]
pub struct RigSpawn {
    /// The rig root entity (parent of root bones).
    pub root: Entity,
    /// Entity per bone id.
    pub bones: BTreeMap<StableId, Entity>,
}

/// Errors from the Bevy rig seam: model validation failures (nothing
/// is spawned or mutated) and spawned-entity bookkeeping mismatches.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum RigBevyError {
    /// The skeleton/pose failed model validation.
    #[error("rig model error: {0}")]
    Model(#[from] RigError),
    /// A bone entity from a [`RigSpawn`] no longer exists in the world
    /// (despawned behind the seam's back).
    #[error("rig bone entity missing for bone: {0}")]
    MissingBoneEntity(StableId),
}

/// The Bevy local [`Transform`] for a bone's effective local transform:
/// translation from the pivot-adjusted C01 placement
/// ([`BoneLocalTransform::to_placement`]), z-rotation and scale
/// verbatim, `z = 0`. Under Bevy's propagation this reproduces the
/// pure FK affine exactly, pivot included.
pub fn bevy_transform_from_local(local: &BoneLocalTransform) -> Transform {
    let placement = local.to_placement();
    Transform {
        translation: Vec3::new(placement.translation.x, placement.translation.y, 0.0),
        rotation: Quat::from_rotation_z(placement.rotation_rad),
        scale: Vec3::new(local.scale.x, local.scale.y, 1.0),
    }
}

/// Spawn `skeleton` posed by `pose` (`None` = rest pose) under a new
/// root entity carrying `root_transform`.
///
/// Validation runs *before* anything spawns: an invalid skeleton or
/// pose (cycle, dangling parent, unknown override bone, bad version)
/// returns [`RigBevyError::Model`] and leaves the world untouched.
/// Root bones become children of the root entity; every other bone
/// becomes a child of its parent bone's entity, with its effective
/// local transform as its local `Transform`.
pub fn spawn_rig(
    world: &mut World,
    skeleton: &Skeleton,
    pose: Option<&Pose>,
    root_transform: Transform,
) -> Result<RigSpawn, RigBevyError> {
    skeleton.validate()?;
    if let Some(pose) = pose {
        pose.validate_against(skeleton)?;
    }
    // Resolve every effective local up-front so a late validation
    // failure cannot leave a half-spawned rig behind.
    let mut locals: BTreeMap<StableId, Transform> = BTreeMap::new();
    for bone in &skeleton.bones {
        let local = skeleton.effective_local(&bone.id, pose)?;
        locals.insert(bone.id.clone(), bevy_transform_from_local(&local));
    }

    let root = world
        .spawn((
            Name::new(skeleton.name.clone()),
            RigRoot {
                skeleton_name: skeleton.name.clone(),
            },
            root_transform,
        ))
        .id();

    let mut bones: BTreeMap<StableId, Entity> = BTreeMap::new();
    for bone in &skeleton.bones {
        let entity = world
            .spawn((
                Name::new(bone.name.clone()),
                RigBone {
                    bone_id: bone.id.clone(),
                },
                locals[&bone.id],
            ))
            .id();
        bones.insert(bone.id.clone(), entity);
    }
    for bone in &skeleton.bones {
        let parent_entity = match &bone.parent {
            Some(parent) => bones[parent],
            None => root,
        };
        world.entity_mut(parent_entity).add_child(bones[&bone.id]);
    }
    Ok(RigSpawn { root, bones })
}

/// Re-pose a spawned rig: write every bone's effective local
/// `Transform` for `pose` (`None` = rest pose) into the world. Bevy's
/// propagation then moves descendants natively on the next update.
///
/// Validation runs before any write, so a rejected pose leaves the
/// current transforms untouched.
pub fn apply_rig_pose(
    world: &mut World,
    spawn: &RigSpawn,
    skeleton: &Skeleton,
    pose: Option<&Pose>,
) -> Result<(), RigBevyError> {
    skeleton.validate()?;
    if let Some(pose) = pose {
        pose.validate_against(skeleton)?;
    }
    let mut locals: Vec<(StableId, Transform)> = Vec::with_capacity(skeleton.bones.len());
    for bone in &skeleton.bones {
        if !spawn.bones.contains_key(&bone.id) {
            return Err(RigBevyError::MissingBoneEntity(bone.id.clone()));
        }
        let local = skeleton.effective_local(&bone.id, pose)?;
        locals.push((bone.id.clone(), bevy_transform_from_local(&local)));
    }
    for (id, transform) in locals {
        let entity = spawn.bones[&id];
        let Some(mut slot) = world.get_mut::<Transform>(entity) else {
            return Err(RigBevyError::MissingBoneEntity(id));
        };
        *slot = transform;
    }
    Ok(())
}

/// Errors from the bone-clip preview seam: clip sampling/composition
/// failures in the pure model, or the rig write failing. On error no
/// transform is written (sampling completes before `apply_rig_pose`).
#[derive(Debug, Error, Clone, PartialEq)]
pub enum BoneClipPreviewError {
    /// Sampling/composing the clip failed (invalid clip, time out of
    /// range for a `Once` clip, unknown bone in the sampled pose…).
    #[error("bone clip error: {0}")]
    Clip(#[from] BoneClipError),
    /// The `apply_rig_pose` write failed (model validation or a
    /// missing spawned bone entity).
    #[error("rig preview error: {0}")]
    Rig(#[from] RigBevyError),
}

/// Preview one instant of a typed bone clip (C08): sample the clip
/// purely in `editor-model` at `t_ms`, then write the resulting pose
/// through [`apply_rig_pose`]. Returns the sampled pose (the exact
/// value headless consumers evaluate via
/// [`evaluate_fk`](editor_model::rig::evaluate_fk)). Playback state
/// (playhead, event cursor) stays caller-owned — this seam is a
/// stateless function of time, like sampling itself. An out-of-range
/// time for a `Once` clip errors before any write, leaving the
/// current pose untouched.
pub fn apply_bone_clip(
    world: &mut World,
    spawn: &RigSpawn,
    skeleton: &Skeleton,
    clip: &BoneClip,
    t_ms: f32,
) -> Result<Pose, BoneClipPreviewError> {
    let pose = clip.sample(t_ms)?;
    apply_rig_pose(world, spawn, skeleton, Some(&pose))?;
    Ok(pose)
}

/// Preview one instant of a layer composition (C08): compose the
/// layers purely at `t_ms` ([`compose_layers`]), then write through
/// [`apply_rig_pose`]. Same stateless contract as [`apply_bone_clip`].
pub fn apply_layer_composition(
    world: &mut World,
    spawn: &RigSpawn,
    skeleton: &Skeleton,
    layers: &[ClipLayer],
    t_ms: f32,
) -> Result<Pose, BoneClipPreviewError> {
    let pose = compose_layers(skeleton, layers, t_ms)?;
    apply_rig_pose(world, spawn, skeleton, Some(&pose))?;
    Ok(pose)
}
