//! Bevy materialization of slots, attachments and skins (TASK-212, C06).
//!
//! Spawns the visible slots of one skin
//! ([`evaluate_slots`](editor_model::slots::evaluate_slots)) as
//! entities parented under their anchor bone entity (the
//! [`RigSpawn`](crate::rig::RigSpawn) from
//! [`spawn_rig`](crate::rig::spawn_rig)), with the attachment's
//! [`RigAttachment`](editor_model::composition::RigAttachment)
//! placement as the local [`Transform`]. Bevy's native hierarchy
//! propagation then computes exactly the pure composed world affine
//! `FK(bone) ∘ placement` — shear included (the absorbed-shear
//! decision lives in `editor-model::slots`): a local TRS under a
//! sheared ancestor `GlobalTransform` reproduces the sheared product,
//! which `tests/rig_slots.rs` asserts against the pure evaluation.
//! Re-posing the rig ([`apply_rig_pose`](crate::rig::apply_rig_pose))
//! or moving its root moves every slot through the same propagation;
//! no per-frame rig code runs here either.
//!
//! Draw order becomes the slot entity's local `z` (paint rank ×
//! [`SLOT_Z_STEP`]): Bevy 2D sorts transparent draws by global `z`, so
//! the renderer's global order matches the model's ascending
//! effective draw order across bones. Tint becomes a
//! `MeshMaterial2d<ColorMaterial>` per mesh slot (region/path/point).
//! `Bounding` and `Clipping` attachments spawn a bare marker entity
//! (no mesh, no pixels — by definition in the model).
//!
//! Skin swap ([`apply_slot_skin`]) despawns only the previous slot
//! entities and spawns the new skin's set; bone entities and their
//! transforms are never touched, which is the Bevy-side half of the
//! "swap conserves rig and animation" contract.
//!
//! NOT_RUN here (declared, owned elsewhere): pixel-level clipping and
//! pixel paint-order probes (see `editor-model::slots` module docs for
//! the exact technical reasons — no stencil/scissor in the 2D
//! `ColorMaterial` pipeline, and the offscreen harness crate does not
//! depend on this crate), weighted mesh skinning (C07) and the
//! rigging GUI (C12). The spawning [`World`] must have
//! `TransformPlugin` for `GlobalTransform` propagation and
//! `Assets<Mesh>` / `Assets<ColorMaterial>` resources (the preview's
//! plugin set registers both; headless tests insert them explicitly);
//! missing resources fail loudly before anything spawns.

use std::collections::BTreeMap;

use bevy::mesh::Mesh;
use bevy::prelude::*;
use bevy::sprite_render::ColorMaterial;
use editor_model::document::{Color as ModelColor, Vec2};
use editor_model::geometry::{GeometryError, MeshGeometry, StrokeOptions};
use editor_model::ids::StableId;
use editor_model::rig::{Pose, Skeleton};
use editor_model::slots::{AttachmentKind, ResolvedSlot, SlotError, SlotRig, evaluate_slots};
use thiserror::Error;

use crate::geometry_mesh::mesh_from_geometry;
use crate::rig::RigSpawn;

/// Local `z` step between consecutive paint ranks (see module docs).
pub const SLOT_Z_STEP: f32 = 0.01;

/// Half-size (attachment-local units) of the quad spawned for a
/// `Point` attachment marker.
pub const SLOT_POINT_MARKER_HALF_SIZE: f32 = 1.0;

/// Flattening tolerance for `Path` attachments materialized as meshes.
pub const SLOT_PATH_FLATTEN_TOLERANCE: f32 = 0.1;

/// Stroke width (attachment-local units) for `Path` attachments
/// materialized as ribbon meshes.
pub const SLOT_PATH_STROKE_WIDTH: f32 = 2.0;

/// Marker component on every spawned slot entity: which model slot,
/// bone, skin and attachment it materializes, plus its effective
/// draw order and tint in that skin.
#[derive(Component, Debug, Clone)]
pub struct RigSlot {
    /// Stable id of the model slot.
    pub slot_id: StableId,
    /// Stable id of the anchor bone (parent entity's bone).
    pub bone_id: StableId,
    /// Skin this spawn was evaluated under.
    pub skin_id: StableId,
    /// Effective draw order in that skin.
    pub draw_order: i32,
    /// Effective tint in that skin (model color, verbatim).
    pub tint: ModelColor,
    /// Active attachment id in that skin.
    pub attachment: StableId,
}

/// Handles returned by [`spawn_slots`] / [`apply_slot_skin`]: the
/// skin that was spawned and the entity per visible slot id.
#[derive(Debug, Clone)]
pub struct SlotSpawn {
    /// Skin id that was evaluated for this spawn.
    pub skin_id: StableId,
    /// Entity per visible slot id (hidden slots have no entity).
    pub slots: BTreeMap<StableId, Entity>,
}

/// Errors from the Bevy slot seam: model validation failures (nothing
/// spawns or despawns), asset-resource absence, and bookkeeping
/// mismatches against the rig spawn.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum RigSlotBevyError {
    /// The slot rig/skin/skeleton/pose failed model validation.
    #[error("slot model error: {0}")]
    Model(#[from] SlotError),
    /// A path attachment could not be flattened/triangulated.
    #[error("geometry error: {0}")]
    Geometry(#[from] GeometryError),
    /// The anchor bone entity from the [`RigSpawn`] no longer exists.
    #[error("rig bone entity missing for bone: {0}")]
    MissingBoneEntity(StableId),
    /// A required asset resource (`Assets<Mesh>` /
    /// `Assets<ColorMaterial>`) is not registered in the world.
    #[error("missing asset resource: {0}")]
    MissingAssets(String),
}

/// One pre-spawn plan row: everything spawn needs, computed before
/// any world mutation so failures leave the world untouched.
struct SlotPlan {
    resolved: ResolvedSlot,
    attachment_id: StableId,
    local: Transform,
    mesh: Option<MeshGeometry>,
}

fn plan_slots(
    world: &World,
    rig_spawn: &RigSpawn,
    skeleton: &Skeleton,
    pose: Option<&Pose>,
    slot_rig: &SlotRig,
    skin_id: &StableId,
) -> Result<Vec<SlotPlan>, RigSlotBevyError> {
    let evaluation = evaluate_slots(skeleton, pose, slot_rig, skin_id)?;
    let needs_mesh = evaluation.slots.iter().filter(|s| s.visible()).any(|s| {
        !matches!(
            s.kind,
            Some(AttachmentKind::Bounding { .. } | AttachmentKind::Clipping { .. })
        )
    });
    if needs_mesh {
        if world.get_resource::<Assets<Mesh>>().is_none() {
            return Err(RigSlotBevyError::MissingAssets("Assets<Mesh>".to_string()));
        }
        if world.get_resource::<Assets<ColorMaterial>>().is_none() {
            return Err(RigSlotBevyError::MissingAssets(
                "Assets<ColorMaterial>".to_string(),
            ));
        }
    }
    let mut plans: Vec<SlotPlan> = Vec::new();
    let mut rank: usize = 0;
    for resolved in evaluation.slots.iter().filter(|s| s.visible()) {
        // Validate the destination in the world, not just in the
        // spawn map (TASK-234 audit): a bone entity despawned behind
        // the seam must reject here, in the plan phase, rather than
        // panicking mid-execution after earlier slots spawned (and,
        // for `apply_slot_skin`, after the old set was despawned).
        let Some(&bone_entity) = rig_spawn.bones.get(&resolved.bone_id) else {
            return Err(RigSlotBevyError::MissingBoneEntity(
                resolved.bone_id.clone(),
            ));
        };
        if world.get::<Transform>(bone_entity).is_none() {
            return Err(RigSlotBevyError::MissingBoneEntity(
                resolved.bone_id.clone(),
            ));
        }
        // Visible slots always carry an attachment (see
        // ResolvedSlot::visible); stay total without a default id.
        let Some(attachment_id) = resolved.attachment.clone() else {
            continue;
        };
        let Some(attachment) = slot_rig.attachment(&attachment_id) else {
            // evaluate_slots validated existence; stay total.
            return Err(RigSlotBevyError::Model(SlotError::UnknownAttachment {
                skin: skin_id.clone(),
                slot: resolved.slot_id.clone(),
                attachment: attachment_id,
            }));
        };
        let p = &attachment.placement;
        let local = Transform {
            translation: Vec3::new(p.offset.x, p.offset.y, rank as f32 * SLOT_Z_STEP),
            rotation: Quat::from_rotation_z(p.rotation_rad),
            scale: Vec3::new(p.scale.x, p.scale.y, 1.0),
        };
        rank += 1;
        let mesh = match &resolved.kind {
            Some(AttachmentKind::Region { mesh }) => Some(mesh.clone()),
            Some(AttachmentKind::Path { path }) => {
                // Paths render as strokes (open paths have no fill);
                // closed paths become rings via the same expansion.
                let silhouette = path.stroke_silhouette(
                    SLOT_PATH_FLATTEN_TOLERANCE,
                    &StrokeOptions::new(SLOT_PATH_STROKE_WIDTH),
                )?;
                Some(silhouette.triangulate()?)
            }
            Some(AttachmentKind::Point { position }) => Some(point_marker_mesh(*position)),
            _ => None,
        };
        plans.push(SlotPlan {
            resolved: resolved.clone(),
            attachment_id: attachment_id.clone(),
            local,
            mesh,
        });
    }
    Ok(plans)
}

fn point_marker_mesh(position: Vec2) -> MeshGeometry {
    let h = SLOT_POINT_MARKER_HALF_SIZE;
    MeshGeometry {
        vertices: vec![
            Vec2::new(position.x - h, position.y - h),
            Vec2::new(position.x + h, position.y - h),
            Vec2::new(position.x + h, position.y + h),
            Vec2::new(position.x - h, position.y + h),
        ],
        indices: vec![0, 1, 2, 0, 2, 3],
    }
}

fn bevy_color(tint: &ModelColor) -> bevy::color::Color {
    bevy::color::Color::srgba(tint.r, tint.g, tint.b, tint.a)
}

/// Execute a validated plan: spawn one entity per row under its bone
/// entity (paint order; `z` rank was baked into the local transform).
fn execute_plans(
    world: &mut World,
    rig_spawn: &RigSpawn,
    skin_id: &StableId,
    plans: Vec<SlotPlan>,
) -> SlotSpawn {
    let mut slots: BTreeMap<StableId, Entity> = BTreeMap::new();
    for plan in plans {
        let marker = RigSlot {
            slot_id: plan.resolved.slot_id.clone(),
            bone_id: plan.resolved.bone_id.clone(),
            skin_id: skin_id.clone(),
            draw_order: plan.resolved.draw_order,
            tint: plan.resolved.tint,
            attachment: plan.attachment_id.clone(),
        };
        let name = Name::new(plan.resolved.name.clone());
        let entity = if let Some(mesh_geometry) = &plan.mesh {
            let mesh_handle = world
                .resource_mut::<Assets<Mesh>>()
                .add(mesh_from_geometry(mesh_geometry));
            let material_handle = world
                .resource_mut::<Assets<ColorMaterial>>()
                .add(ColorMaterial::from(bevy_color(&plan.resolved.tint)));
            world
                .spawn((
                    name,
                    marker,
                    plan.local,
                    Mesh2d(mesh_handle),
                    MeshMaterial2d(material_handle),
                ))
                .id()
        } else {
            world.spawn((name, marker, plan.local)).id()
        };
        slots.insert(plan.resolved.slot_id.clone(), entity);
        if let Some(bone_entity) = rig_spawn.bones.get(&plan.resolved.bone_id) {
            world.entity_mut(*bone_entity).add_child(entity);
        }
    }
    SlotSpawn {
        skin_id: skin_id.clone(),
        slots,
    }
}

/// Spawn the visible slots of `skin_id` under their bone entities.
///
/// Validation and planning run before any spawn: an invalid
/// skeleton/pose/slot-rig/skin, a missing bone entity or a missing
/// asset resource returns an error and leaves the world untouched.
pub fn spawn_slots(
    world: &mut World,
    rig_spawn: &RigSpawn,
    skeleton: &Skeleton,
    pose: Option<&Pose>,
    slot_rig: &SlotRig,
    skin_id: &StableId,
) -> Result<SlotSpawn, RigSlotBevyError> {
    let plans = plan_slots(world, rig_spawn, skeleton, pose, slot_rig, skin_id)?;
    Ok(execute_plans(world, rig_spawn, skin_id, plans))
}

/// Swap the skin of a spawned slot set: plan the new skin first (a
/// rejected plan leaves `current` untouched), then despawn only the
/// previous slot entities and spawn the new set. Bone entities and
/// their transforms are never modified — the rig and its pose carry
/// over bit-for-bit, which the focal test asserts entity-by-entity.
pub fn apply_slot_skin(
    world: &mut World,
    rig_spawn: &RigSpawn,
    current: &SlotSpawn,
    skeleton: &Skeleton,
    pose: Option<&Pose>,
    slot_rig: &SlotRig,
    new_skin_id: &StableId,
) -> Result<SlotSpawn, RigSlotBevyError> {
    let plans = plan_slots(world, rig_spawn, skeleton, pose, slot_rig, new_skin_id)?;
    for entity in current.slots.values() {
        world.despawn(*entity);
    }
    Ok(execute_plans(world, rig_spawn, new_skin_id, plans))
}
