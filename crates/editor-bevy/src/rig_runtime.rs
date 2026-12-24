//! Rigging-Studio → Bevy runtime connection (TASK-237, R04).
//!
//! Materializes a persisted [`RigStudioState`] into the *existing*
//! Bevy rig hierarchy ([`spawn_rig`](crate::rig::spawn_rig) /
//! [`apply_rig_pose`](crate::rig::apply_rig_pose), slots under bone
//! entities, CPU skinned mesh) — one independent spawn per
//! registered [`RigInstance`](editor_model::rig_studio::RigInstance),
//! each resolved against its shared
//! [`RigDefinition`](editor_model::rig_studio::RigDefinition). No
//! parallel engine, registry or tracker is introduced: the document
//! state (TASK-235) is the source of truth, the semantic ops stay in
//! `RigService` (TASK-236), and the SVG viewport remains a read-only
//! overlay over Rust-evaluated FK (`wasm_rig_studio`) — nothing here
//! reads it back.
//!
//! Headless == preview by construction: poses land through the same
//! atomic `apply_rig_pose` write path the pure FK consumers mirror
//! (see `tests/rig_fk.rs`), clips sample through the same pure
//! `BoneClip::sample` + [`ClipEventCursor`] the headless path uses,
//! and skinning through the same pure `deform_mesh`. The declared
//! equivalence tolerance is [`RIG_RUNTIME_TOLERANCE`], the same
//! f32 `GlobalTransform` decomposition/recomposition bound
//! `rig_fk.rs` declares for FK; clip events compare exactly (they
//! are discrete firings of one cursor definition).
//!
//! Lifecycle: [`spawn_rig_studio`] pre-validates every instance
//! before spawning anything (a rejected studio leaves the world
//! untouched and any partial spawn is rolled back);
//! [`despawn_rig_studio`] / [`despawn_rig_instance`] remove slot
//! entities, the skinned-mesh entity and the rig root, leaving no
//! `RigRoot`/`RigBone`/`RigSlot`/skinned entities behind. Saving
//! and reopening is the document's own serde roundtrip
//! (`SceneDocument::extension_data`); respawning from the reopened
//! state reproduces the same spawns (asserted in
//! `tests/rig_runtime.rs`).
//!
//! Preview wiring: [`sync_rig_studio_preview`] is an exclusive
//! system registered by `preview_runtime::start_engine` after
//! `rebuild_preview_world`. It respawns only when the studio
//! content revision changes, and advances active clips in Play
//! mode. The same [`sync_rig_studio`] core drives the headless /
//! offscreen `App` in tests, so preview and offscreen execute one
//! code path.
//!
//! NOT_RUN here (declared): GPU pixel rendering of the spawned
//! rig (offscreen rasterization / on-screen preview frames) — the
//! witness is hierarchy + matrix/attribute equality against the
//! pure model within tolerance, exactly the C04/C06/C07 pattern;
//! a rendered-pixel probe needs a window/GPU harness this crate's
//! headless tests deliberately do not depend on.

use std::collections::BTreeMap;

use bevy::prelude::*;
use editor_model::bone_clip::{BoneClipError, ClipEventCursor, FiredClipEvent};
use editor_model::ids::StableId;
use editor_model::rig_service::rig_revision;
use editor_model::rig_studio::{RigStudioError, RigStudioState};
use editor_model::skinning::deform_mesh;
use editor_model::slots::evaluate_slots;
use thiserror::Error;

use crate::rig::{BoneClipPreviewError, RigBevyError, RigSpawn, apply_rig_pose, spawn_rig};
use crate::skinning::{SkinningBevyError, apply_skinned_pose, spawn_skinned_mesh};
use crate::slots::{RigSlotBevyError, SlotSpawn, apply_slot_skin, spawn_slots};

/// Declared headless <-> preview equivalence tolerance for world
/// affines (same bound as `tests/rig_fk.rs`: f32 `Mat4` roundtrip
/// through Bevy `GlobalTransform` decomposition/recomposition).
pub const RIG_RUNTIME_TOLERANCE: f32 = 1e-4;

/// Default horizontal stagger between studio instances in the
/// preview/offscreen spawns (world units per instance index), so
/// sibling instances are simultaneously visible instead of stacked
/// at the origin. Instance placement is presentation only — poses,
/// skins and clips stay per-instance document state.
pub const RIG_INSTANCE_STAGGER_X: f32 = 220.0;

/// Default root transform for the `index`-th studio instance.
pub fn default_instance_transform(index: usize) -> Transform {
    Transform::from_translation(Vec3::new(index as f32 * RIG_INSTANCE_STAGGER_X, 0.0, 0.0))
}

/// Errors from the studio runtime seam. Every variant is loud and
/// the failing call leaves no partial spawn behind (see module
/// docs); pose/clip errors keep their typed model identity.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum RigRuntimeError {
    /// Studio state validation / resolution failed.
    #[error("rig studio: {0}")]
    Studio(#[from] RigStudioError),
    /// The atomic rig pose write rejected the pose.
    #[error("rig: {0}")]
    Rig(#[from] RigBevyError),
    /// Slot spawning/skin swap failed.
    #[error("slots: {0}")]
    Slots(#[from] RigSlotBevyError),
    /// Skinned-mesh spawn/re-pose failed.
    #[error("skinning: {0}")]
    Skinning(#[from] SkinningBevyError),
    /// Clip sampling failed (pure model rejection).
    #[error("bone clip: {0}")]
    Clip(#[from] BoneClipError),
    /// The instance carries no active clip to sample/advance.
    #[error("rig instance '{instance}' has no active clip")]
    NoActiveClip {
        /// Instance without an active clip.
        instance: StableId,
    },
    /// The instance's active clip name is not in its clip list.
    #[error("rig instance '{instance}' active clip '{clip}' is not defined")]
    UnknownClip {
        /// Instance naming the clip.
        instance: StableId,
        /// Clip name that does not resolve.
        clip: String,
    },
}

impl From<editor_model::rig::RigError> for RigRuntimeError {
    fn from(error: editor_model::rig::RigError) -> Self {
        RigRuntimeError::Rig(RigBevyError::Model(error))
    }
}

impl From<editor_model::slots::SlotError> for RigRuntimeError {
    fn from(error: editor_model::slots::SlotError) -> Self {
        RigRuntimeError::Slots(RigSlotBevyError::Model(error))
    }
}

impl From<editor_model::skinning::SkinningError> for RigRuntimeError {
    fn from(error: editor_model::skinning::SkinningError) -> Self {
        RigRuntimeError::Skinning(SkinningBevyError::Model(error))
    }
}

impl From<BoneClipPreviewError> for RigRuntimeError {
    fn from(error: BoneClipPreviewError) -> Self {
        match error {
            BoneClipPreviewError::Clip(inner) => RigRuntimeError::Clip(inner),
            BoneClipPreviewError::Rig(inner) => RigRuntimeError::Rig(inner),
        }
    }
}

/// One live studio instance in the Bevy world: its rig hierarchy,
/// slot set, optional skinned mesh, and clip-playback cursor.
#[derive(Debug)]
pub struct RigInstanceRuntime {
    /// Instance this spawn materializes.
    pub instance_id: StableId,
    /// Bone hierarchy spawn (root + per-bone entities).
    pub rig: RigSpawn,
    /// Visible slot entities for the instance's active skin.
    pub slots: SlotSpawn,
    /// Skinned-mesh entity, when the definition carries one.
    pub skinned_mesh: Option<Entity>,
    /// Clip event cursor (forward-crossing firings, pure model).
    pub cursor: ClipEventCursor,
    /// Last playhead applied through [`apply_instance_clip`].
    pub playhead_ms: f32,
}

/// All live studio instances, keyed by instance id (sorted order).
#[derive(Debug, Default)]
pub struct RigRuntime {
    /// Live instance spawns.
    pub instances: BTreeMap<StableId, RigInstanceRuntime>,
}

impl RigRuntime {
    /// Number of live instances.
    pub fn len(&self) -> usize {
        self.instances.len()
    }

    /// Whether no instance is live.
    pub fn is_empty(&self) -> bool {
        self.instances.is_empty()
    }

    /// The live runtime of one instance, when spawned.
    pub fn get(&self, instance_id: &StableId) -> Option<&RigInstanceRuntime> {
        self.instances.get(instance_id)
    }
}

fn transform_is_finite(transform: &Transform) -> bool {
    transform
        .translation
        .to_array()
        .iter()
        .chain(transform.rotation.to_array().iter())
        .chain(transform.scale.to_array().iter())
        .all(|component| component.is_finite())
}

/// Pre-validate one instance against the world-free pure model so
/// [`spawn_rig_studio`] can reject the whole studio before any
/// spawn: resolution, skeleton/pose validation, finite effective
/// locals and root transform, slot evaluation and skin deformation.
fn preflight_instance(
    state: &RigStudioState,
    instance_id: &StableId,
    root_transform: &Transform,
) -> Result<(), RigRuntimeError> {
    let (def, inst) = state.resolve_instance(instance_id)?;
    def.skeleton.validate()?;
    inst.pose.validate_against(&def.skeleton)?;
    if !transform_is_finite(root_transform) {
        return Err(RigStudioError::Invalid(
            "rig instance root transform must be finite".to_string(),
        )
        .into());
    }
    for bone in &def.skeleton.bones {
        let local = def.skeleton.effective_local(&bone.id, Some(&inst.pose))?;
        let transform = crate::rig::bevy_transform_from_local(&local);
        if !transform_is_finite(&transform) {
            return Err(RigStudioError::Invalid(format!(
                "non-finite effective local for bone '{}'",
                bone.id
            ))
            .into());
        }
    }
    evaluate_slots(
        &def.skeleton,
        Some(&inst.pose),
        &def.slot_rig,
        &inst.active_skin,
    )?;
    if let Some(mesh) = &def.skinned_mesh {
        deform_mesh(&def.skeleton, Some(&inst.pose), mesh)?;
    }
    Ok(())
}

/// Spawn every instance of `state` into `world`: one rig hierarchy,
/// slot set and optional skinned mesh per instance, each posed by
/// its own authored pose under its own active skin.
/// `root_transform(instance_id, index)` places each root (index is
/// the instance's position in sorted-id order).
///
/// Atomicity: the whole studio is pre-validated before anything
/// spawns; a failure during the spawn phase (missing asset
/// resources) rolls back every entity spawned so far. On `Err`
/// the world holds no residue from this call.
pub fn spawn_rig_studio(
    world: &mut World,
    state: &RigStudioState,
    root_transform: &dyn Fn(&StableId, usize) -> Transform,
) -> Result<RigRuntime, RigRuntimeError> {
    state.validate()?;
    let mut roots: Vec<(StableId, Transform)> = Vec::with_capacity(state.instances.len());
    for (index, inst) in state.instances.iter().enumerate() {
        let transform = root_transform(&inst.id, index);
        preflight_instance(state, &inst.id, &transform)?;
        roots.push((inst.id.clone(), transform));
    }

    let mut runtime = RigRuntime::default();
    let mut spawned: Vec<StableId> = Vec::new();
    let result = (|| -> Result<(), RigRuntimeError> {
        for (instance_id, transform) in &roots {
            let (def, inst) = state.resolve_instance(instance_id)?;
            let rig = spawn_rig(world, &def.skeleton, Some(&inst.pose), *transform)?;
            let slots = match spawn_slots(
                world,
                &rig,
                &def.skeleton,
                Some(&inst.pose),
                &def.slot_rig,
                &inst.active_skin,
            ) {
                Ok(slots) => slots,
                Err(error) => {
                    world.despawn(rig.root);
                    return Err(error.into());
                }
            };
            let skinned_mesh = match &def.skinned_mesh {
                Some(mesh) => {
                    match spawn_skinned_mesh(world, &def.skeleton, Some(&inst.pose), mesh) {
                        Ok(entity) => Some(entity),
                        Err(error) => {
                            for entity in slots.slots.values() {
                                world.despawn(*entity);
                            }
                            world.despawn(rig.root);
                            return Err(error.into());
                        }
                    }
                }
                None => None,
            };
            runtime.instances.insert(
                instance_id.clone(),
                RigInstanceRuntime {
                    instance_id: instance_id.clone(),
                    rig,
                    slots,
                    skinned_mesh,
                    cursor: ClipEventCursor::new(),
                    playhead_ms: 0.0,
                },
            );
            spawned.push(instance_id.clone());
        }
        Ok(())
    })();
    if result.is_err() {
        let mut partial = std::mem::take(&mut runtime);
        despawn_rig_studio(world, &mut partial);
        let _ = spawned;
    }
    result?;
    Ok(runtime)
}

/// Apply one instance's authored pose to its live rig + skinned
/// mesh (slots follow through hierarchy propagation). Instances
/// are independent: re-posing one never writes another's entities.
/// The pure deformation is pre-checked, then the atomic rig write
/// runs, so a rejected pose changes nothing.
pub fn apply_instance_pose(
    world: &mut World,
    runtime: &RigRuntime,
    state: &RigStudioState,
    instance_id: &StableId,
) -> Result<(), RigRuntimeError> {
    let live = runtime
        .get(instance_id)
        .ok_or_else(|| RigStudioError::UnknownInstance(instance_id.clone()))?;
    let (def, inst) = state.resolve_instance(instance_id)?;
    if let Some(mesh) = &def.skinned_mesh {
        deform_mesh(&def.skeleton, Some(&inst.pose), mesh)?;
    }
    apply_rig_pose(world, &live.rig, &def.skeleton, Some(&inst.pose))?;
    if let (Some(entity), Some(mesh)) = (live.skinned_mesh, &def.skinned_mesh) {
        apply_skinned_pose(world, entity, &def.skeleton, Some(&inst.pose), mesh)?;
    }
    Ok(())
}

/// Sample the instance's active clip at `t_ms` purely, write the
/// pose through the same atomic path as [`apply_instance_pose`],
/// and return the pose plus the events the playhead crossing fired
/// (the cursor's forward-crossing definition — identical to the
/// headless `events_between` partition). On error nothing is
/// written and the cursor does not advance.
pub fn apply_instance_clip(
    world: &mut World,
    runtime: &mut RigRuntime,
    state: &RigStudioState,
    instance_id: &StableId,
    t_ms: f32,
) -> Result<(editor_model::rig::Pose, Vec<FiredClipEvent>), RigRuntimeError> {
    let (def, inst) = state.resolve_instance(instance_id)?;
    let clip_name = inst
        .active_clip
        .clone()
        .ok_or_else(|| RigRuntimeError::NoActiveClip {
            instance: instance_id.clone(),
        })?;
    let clip = inst
        .clips
        .iter()
        .find(|c| c.name == clip_name)
        .ok_or_else(|| RigRuntimeError::UnknownClip {
            instance: instance_id.clone(),
            clip: clip_name,
        })?
        .clone();
    let pose = clip.sample(t_ms)?;
    if let Some(mesh) = &def.skinned_mesh {
        deform_mesh(&def.skeleton, Some(&pose), mesh)?;
    }
    let live = runtime
        .instances
        .get_mut(instance_id)
        .ok_or_else(|| RigStudioError::UnknownInstance(instance_id.clone()))?;
    apply_rig_pose(world, &live.rig, &def.skeleton, Some(&pose))?;
    if let (Some(entity), Some(mesh)) = (live.skinned_mesh, &def.skinned_mesh) {
        apply_skinned_pose(world, entity, &def.skeleton, Some(&pose), mesh)?;
    }
    let fired = live.cursor.advance_to(&clip, t_ms);
    live.playhead_ms = t_ms;
    Ok((pose, fired))
}

/// Swap one instance's slot skin to its authored active skin
/// (plans first; a rejected swap conserves the current set and
/// every bone transform).
pub fn apply_instance_skin(
    world: &mut World,
    runtime: &mut RigRuntime,
    state: &RigStudioState,
    instance_id: &StableId,
) -> Result<(), RigRuntimeError> {
    let (def, inst) = state.resolve_instance(instance_id)?;
    let live = runtime
        .instances
        .get_mut(instance_id)
        .ok_or_else(|| RigStudioError::UnknownInstance(instance_id.clone()))?;
    let swapped = apply_slot_skin(
        world,
        &live.rig,
        &live.slots,
        &def.skeleton,
        Some(&inst.pose),
        &def.slot_rig,
        &inst.active_skin,
    )?;
    live.slots = swapped;
    Ok(())
}

/// Despawn one live instance: slot entities, skinned-mesh entity
/// and the rig root (with its bone descendants). Returns whether
/// the instance was live. No orphan entities remain.
pub fn despawn_rig_instance(
    world: &mut World,
    runtime: &mut RigRuntime,
    instance_id: &StableId,
) -> bool {
    let Some(live) = runtime.instances.remove(instance_id) else {
        return false;
    };
    for entity in live.slots.slots.values() {
        world.despawn(*entity);
    }
    if let Some(entity) = live.skinned_mesh {
        world.despawn(entity);
    }
    world.despawn(live.rig.root);
    true
}

/// Despawn every live instance, leaving no rig residue behind.
pub fn despawn_rig_studio(world: &mut World, runtime: &mut RigRuntime) {
    let ids: Vec<StableId> = runtime.instances.keys().cloned().collect();
    for id in &ids {
        despawn_rig_instance(world, runtime, id);
    }
}

/// Preview-owned live rig state (resource): the spawned runtime,
/// the studio revision it was synced from, the Play-mode clip
/// playhead, and the last frame's fired clip events (probe/readout;
/// dispatch to logic is out of this seam's scope).
#[derive(Resource, Default)]
pub struct RigPreviewState {
    /// Live instance spawns, when a studio is materialized.
    pub runtime: Option<RigRuntime>,
    /// Studio revision the live runtime was spawned from
    /// (`None` = no studio materialized / none attempted failed).
    pub synced_revision: Option<String>,
    /// Advance attempted revision that failed (retry only on change).
    failed_revision: Option<String>,
    /// Accumulated Play-mode playhead (ms) for active clips.
    pub playhead_ms: f32,
    /// Events fired by the last advancing sync, per instance.
    pub last_fired_events: Vec<(StableId, FiredClipEvent)>,
}

/// Revision-keyed sync core shared by the preview system and the
/// headless/offscreen tests: respawn only when the studio revision
/// changed (despawning the previous runtime first), then — in
/// Play mode — advance every instance's active clip by `delta_ms`.
/// A rejected new state despawns the stale runtime, spawns
/// nothing, records the failed revision (no per-frame retry), and
/// returns the typed error.
pub fn sync_rig_studio(
    world: &mut World,
    preview: &mut RigPreviewState,
    state: Option<&RigStudioState>,
    playing: bool,
    delta_ms: f32,
) -> Result<(), RigRuntimeError> {
    let revision = state.map(rig_revision);
    if revision != preview.synced_revision && revision != preview.failed_revision {
        if let Some(mut old) = preview.runtime.take() {
            despawn_rig_studio(world, &mut old);
        }
        preview.playhead_ms = 0.0;
        preview.last_fired_events.clear();
        match state {
            Some(state) => {
                match spawn_rig_studio(world, state, &|_, index| default_instance_transform(index))
                {
                    Ok(runtime) => {
                        preview.runtime = Some(runtime);
                        preview.synced_revision = revision;
                    }
                    Err(error) => {
                        preview.synced_revision = None;
                        preview.failed_revision = revision;
                        return Err(error);
                    }
                }
            }
            None => {
                preview.synced_revision = None;
            }
        }
    }

    if playing {
        if let (Some(state), Some(runtime)) = (state, preview.runtime.as_mut()) {
            preview.last_fired_events.clear();
            preview.playhead_ms += delta_ms.max(0.0);
            let playhead = preview.playhead_ms;
            let ids: Vec<StableId> = runtime.instances.keys().cloned().collect();
            for id in &ids {
                let has_clip = state
                    .resolve_instance(id)
                    .map(|(_, inst)| inst.active_clip.is_some())
                    .unwrap_or(false);
                if !has_clip {
                    continue;
                }
                match apply_instance_clip(world, runtime, state, id, playhead) {
                    Ok((_, fired)) => {
                        preview
                            .last_fired_events
                            .extend(fired.into_iter().map(|event| (id.clone(), event)));
                    }
                    Err(error) => {
                        #[cfg(target_arch = "wasm32")]
                        web_sys::console::warn_1(&wasm_bindgen::JsValue::from_str(&format!(
                            "[editor-core] rig clip advance failed for {id}: {error}"
                        )));
                        #[cfg(not(target_arch = "wasm32"))]
                        eprintln!("[editor-core] rig clip advance failed for {id}: {error}");
                    }
                }
            }
        }
    }
    Ok(())
}

/// Exclusive preview system: sync the Bevy world with the active
/// document's rig studio state. Registered after
/// `rebuild_preview_world` in `start_engine`; the revision guard
/// makes the steady-state cost one hash per frame.
pub fn sync_rig_studio_preview(world: &mut World) {
    if world.get_resource::<RigPreviewState>().is_none() {
        world.insert_resource(RigPreviewState::default());
    }
    let state = crate::scene_session::snapshot_active_doc().and_then(|doc| doc.rig_studio());
    let playing = world
        .get_resource::<crate::PlayMode>()
        .map(|mode| *mode == crate::PlayMode::Playing)
        .unwrap_or(false);
    let delta_ms = world
        .get_resource::<Time>()
        .map(|time| time.delta_secs() * 1000.0)
        .unwrap_or(0.0);
    // Take the resource out so the sync core can hold `&mut World`
    // and `&mut RigPreviewState` at once (exclusive system: nobody
    // else observes the transient absence).
    let mut preview = world
        .remove_resource::<RigPreviewState>()
        .unwrap_or_default();
    let result = sync_rig_studio(world, &mut preview, state.as_ref(), playing, delta_ms);
    world.insert_resource(preview);
    if let Err(error) = result {
        #[cfg(target_arch = "wasm32")]
        web_sys::console::warn_1(&wasm_bindgen::JsValue::from_str(&format!(
            "[editor-core] rig studio sync failed: {error}"
        )));
        #[cfg(not(target_arch = "wasm32"))]
        eprintln!("[editor-core] rig studio sync failed: {error}");
    }
}
