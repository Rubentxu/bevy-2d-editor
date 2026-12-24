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
//! Incremental reconciliation (TASK-259): [`sync_rig_studio`]
//! diffs the candidate state against the last successfully
//! synced one ([`RigPreviewState::synced_state`]) and applies
//! the change per instance and kind — a pose edit writes only
//! transforms through the atomic [`apply_rig_pose`] path, a skin
//! change swaps only that instance's slot entities, a clip /
//! keyframe edit touches no entities (only the clip consumer
//! sees it, rebasing the cursor when the active clip changes),
//! a new instance spawns alone, a removal despawns alone, and a
//! structural (topological) definition change rebuilds only the
//! instances of that definition. Untouched instances keep their
//! entities, transforms, clip cursors and the shared Play
//! playhead, so playback never restarts because of an unrelated
//! edit. The whole candidate is pre-validated before anything
//! mutates; a rejected candidate leaves the last-known-good
//! runtime fully intact, records the typed error in
//! [`RigPreviewState::last_error`] (visible to the preview
//! readout), suppresses retries of the same revision, and Play
//! advancement keeps running against the last-good state. The
//! classification of the last applied sync is observable in
//! [`RigPreviewState::last_sync_report`].
//!
//! Steady-state revision guard (TASK-270): change detection
//! is structural equality against the retained synced/failed
//! copies, not a fresh aggregate hash per frame. The SHA-256
//! `rig_revision` is computed only when a candidate differs
//! from both — once per genuine change attempt, where the
//! synced/failed revision strings are recorded (the same
//! per-change boundary `RigService` pays per op) — and the hash
//! comparisons remain as backstop for candidates equality
//! separates but the hash identifies (NaN payloads in invalid
//! states). Measured baseline (debug build, median
//! of 5 batches; `rig_sync_cost_scales_with_aggregate` in
//! `tests/rig_runtime_incremental.rs`): steady-state sync was
//! ~99% hash — 2.69 ms for one biped instance, 23.2 ms at 16
//! definitions (180 KB canonical JSON) — and fell to 14 µs /
//! 125 µs respectively (~160–190×) under the equality guard,
//! while a pose-edit sync kept its one hash per genuine
//! change.
//!
//! Preview token gate (TASK-307): the TASK-270 guard lives in
//! the sync core, but the preview system used to clone the
//! whole active document (`snapshot_active_doc`) and
//! deserialize its rig payload before calling sync every
//! frame, paying that extraction in steady state anyway. The
//! preview now compares first by the cheap scene token the
//! runtime already emits (`scene_session::scene_revision_token`:
//! the `SceneFocus` revision counter plus scene id, bumped by
//! every canonical document mutation) — an unchanged token is
//! a sound proof the rig payload is unchanged, so the steady
//! tail replays against the retained synced/failed state with
//! no document access at all (Play advancement included). Only
//! a changed token accesses the document, by reference
//! (`with_active_doc`), materializing the rig payload for
//! sync; the canonical `rig_revision` identity inside sync is
//! unchanged and still computed only on a structural
//! difference. A changed token whose rig payload did not move
//! (unrelated edit) still costs the by-reference extraction
//! once, then sync's equality guard reports unchanged — never
//! a whole-document clone.
//!
//! Preview wiring: [`sync_rig_studio_preview`] is an exclusive
//! system registered by `preview_runtime::start_engine` after
//! `rebuild_preview_world`. It reconciles only when the scene
//! token changes (TASK-307 gate above; the canonical studio
//! revision still decides inside the core), replaying the
//! steady tail without document access in between, and advances
//! active clips in Play mode. The same [`sync_rig_studio`] core drives the headless /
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
use editor_model::rig_contract::rig_revision;
use editor_model::rig_studio::{RigDefinition, RigStudioError, RigStudioState};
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

/// What the last successful [`sync_rig_studio`] reconciliation
/// actually did, per instance and change kind (TASK-259). The
/// lists are disjoint by construction except that an instance
/// whose pose *and* skin both changed appears in both `reposed`
/// and `reskinned`; every candidate instance lands in at least
/// one list, and a selection-only or IK-goal-only change lands
/// in `unchanged` (view state with no runtime entity impact).
/// This is the deterministic cost witness of an edit: a pose
/// edit spawns/despawns/rebuilds nothing.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RigSyncReport {
    /// Instances spawned from nothing (no previous live spawn).
    pub spawned: Vec<StableId>,
    /// Instances rebuilt from scratch (structural definition
    /// change or definition swap); the old spawn is replaced
    /// only after the new one exists.
    pub rebuilt: Vec<StableId>,
    /// Instances despawned because the candidate dropped them.
    pub despawned: Vec<StableId>,
    /// Instances whose pose was rewritten in place (atomic
    /// `apply_rig_pose` write; entities preserved).
    pub reposed: Vec<StableId>,
    /// Instances whose slot skin was swapped in place (bone
    /// entities and transforms preserved).
    pub reskinned: Vec<StableId>,
    /// Instances whose clips / active clip changed (no entity
    /// work; the cursor is rebased only when the active clip
    /// itself changed).
    pub clip_updated: Vec<StableId>,
    /// Instances the reconciliation left untouched.
    pub unchanged: Vec<StableId>,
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

/// Spawn exactly one instance (rig hierarchy, slot set and
/// optional skinned mesh) under `root_transform`. On failure the
/// partially spawned entities of *this* instance are rolled
/// back; nothing else in the world is touched. Callers that
/// already validated the studio (`spawn_rig_studio`,
/// reconciliation) only reach this with a preflighted candidate,
/// so the reachable failures are missing asset resources.
fn spawn_one_instance(
    world: &mut World,
    state: &RigStudioState,
    instance_id: &StableId,
    root_transform: Transform,
) -> Result<RigInstanceRuntime, RigRuntimeError> {
    let (def, inst) = state.resolve_instance(instance_id)?;
    let rig = spawn_rig(world, &def.skeleton, Some(&inst.pose), root_transform)?;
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
        Some(mesh) => match spawn_skinned_mesh(world, &def.skeleton, Some(&inst.pose), mesh) {
            Ok(entity) => Some(entity),
            Err(error) => {
                for entity in slots.slots.values() {
                    world.despawn(*entity);
                }
                world.despawn(rig.root);
                return Err(error.into());
            }
        },
        None => None,
    };
    Ok(RigInstanceRuntime {
        instance_id: instance_id.clone(),
        rig,
        slots,
        skinned_mesh,
        cursor: ClipEventCursor::new(),
        playhead_ms: 0.0,
    })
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
    let result = (|| -> Result<(), RigRuntimeError> {
        for (instance_id, transform) in &roots {
            let live = spawn_one_instance(world, state, instance_id, *transform)?;
            runtime.instances.insert(instance_id.clone(), live);
        }
        Ok(())
    })();
    if result.is_err() {
        let mut partial = std::mem::take(&mut runtime);
        despawn_rig_studio(world, &mut partial);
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

/// Despawn one already-removed live instance handle: slot
/// entities, skinned-mesh entity and the rig root (with its
/// bone descendants). No orphan entities remain.
fn despawn_instance_runtime(world: &mut World, live: RigInstanceRuntime) {
    for entity in live.slots.slots.values() {
        world.despawn(*entity);
    }
    if let Some(entity) = live.skinned_mesh {
        world.despawn(entity);
    }
    world.despawn(live.rig.root);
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
    despawn_instance_runtime(world, live);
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
    /// Studio revision of the last-known-good state the live
    /// runtime materializes (`None` = no studio materialized).
    /// A rejected candidate never moves this.
    pub synced_revision: Option<String>,
    /// The last-known-good state the live runtime was synced
    /// from: the diff baseline for incremental reconciliation
    /// and the state Play advancement falls back to while a
    /// candidate is rejected (TASK-259).
    synced_state: Option<RigStudioState>,
    /// Advance attempted revision that failed (retry only on change).
    failed_revision: Option<String>,
    /// The rejected candidate itself, kept beside
    /// [`Self::failed_revision`] so the retry-suppression guard
    /// can recognize a re-presented failure by structural
    /// equality without hashing the whole aggregate every frame
    /// (TASK-270). `failed_revision` remains the recorded
    /// identity; this copy is the comparison baseline.
    failed_state: Option<RigStudioState>,
    /// Typed error of the last rejected candidate, kept visible
    /// until a new candidate is accepted (or the synced state is
    /// re-presented). The live runtime is never destroyed to
    /// surface this (TASK-259 last-known-good).
    pub last_error: Option<RigRuntimeError>,
    /// Classification of the last successful reconciliation.
    pub last_sync_report: RigSyncReport,
    /// Accumulated Play-mode playhead (ms) for active clips.
    /// Preserved across incremental edits; resets only when the
    /// studio is cleared.
    pub playhead_ms: f32,
    /// Events fired by the last advancing sync, per instance.
    pub last_fired_events: Vec<(StableId, FiredClipEvent)>,
    /// Scene token presented by the last preview-system sync
    /// (TASK-307; see module docs): `None` until the preview
    /// system presents a document once. The headless
    /// [`sync_rig_studio`] core never reads or writes it — the
    /// token gate lives only in [`sync_rig_studio_preview`].
    preview_scene_token: Option<String>,
}

/// True when the definition's runtime structure changed between
/// two synced states: skeleton, slot rig (slots/attachments/
/// skins) or skinned mesh. Joint-limit-only edits carry no
/// spawned structure and never force a rebuild.
fn definition_structure_changed(previous: &RigDefinition, candidate: &RigDefinition) -> bool {
    previous.skeleton != candidate.skeleton
        || previous.slot_rig != candidate.slot_rig
        || previous.skinned_mesh != candidate.skinned_mesh
}

/// Record a rejected candidate: the failed revision is not
/// retried until it changes, and the typed error stays visible
/// in the preview state. The last-known-good runtime, synced
/// revision/state and playhead are deliberately untouched. The
/// candidate copy backs the TASK-270 equality guard (see
/// [`RigPreviewState::failed_state`]); it is taken only on this
/// failure path, never per frame.
fn record_sync_failure(
    preview: &mut RigPreviewState,
    revision: &str,
    error: &RigRuntimeError,
    candidate: &RigStudioState,
) {
    preview.failed_revision = Some(revision.to_string());
    preview.failed_state = Some(candidate.clone());
    preview.last_error = Some(error.clone());
}

/// The report for a sync that found nothing to do: every
/// candidate instance unchanged (TASK-259 classification).
fn unchanged_sync_report(candidate: &RigStudioState) -> RigSyncReport {
    RigSyncReport {
        unchanged: candidate
            .instances
            .iter()
            .map(|inst| inst.id.clone())
            .collect(),
        ..RigSyncReport::default()
    }
}

/// Apply `candidate` to the live runtime incrementally
/// (TASK-259), or fall back to a whole-studio swap when there is
/// no diff baseline (first materialization, legacy registry-less
/// states). The candidate is fully pre-validated before anything
/// mutates, so a model-level rejection leaves the world
/// untouched; spawn/apply failures during the mutation phase
/// abort the remaining work but every instance is always left
/// either fully at its previous or fully at its candidate
/// revision — spawns build the replacement before the old spawn
/// is despawned, pose writes are atomic, skin swaps plan first,
/// and removals run last. On `Err` the failure is recorded via
/// [`record_sync_failure`] and the caller keeps playing the
/// last-known-good state.
fn reconcile_rig_studio(
    world: &mut World,
    preview: &mut RigPreviewState,
    candidate: &RigStudioState,
    revision: &str,
) -> Result<RigSyncReport, RigRuntimeError> {
    // Take the diff baseline out instead of cloning the whole
    // studio per reconciliation; it is restored verbatim on
    // failure (and replaced by the candidate by the caller on
    // success). Nobody observes the transient absence: this
    // call is single-threaded over `world` + `preview`.
    let previous_taken = preview.synced_state.take();
    let attempt = (|| -> Result<RigSyncReport, RigRuntimeError> {
        candidate.validate()?;
        let index_of: BTreeMap<StableId, usize> = candidate
            .instances
            .iter()
            .enumerate()
            .map(|(index, inst)| (inst.id.clone(), index))
            .collect();

        let previous = previous_taken.as_ref();
        let can_diff = previous.is_some_and(|previous| !previous.definitions.is_empty())
            && !candidate.definitions.is_empty()
            && preview.runtime.is_some();
        if !can_diff {
            return reconcile_full(world, preview, candidate);
        }
        let previous = previous.expect("can_diff checked a baseline exists");

        // Classification phase (pure diff, no world writes).
        let mut report = RigSyncReport::default();
        let mut clip_rebases: Vec<StableId> = Vec::new();
        for cand_inst in &candidate.instances {
            let Some(prev_inst) = previous.instances.iter().find(|i| i.id == cand_inst.id) else {
                report.spawned.push(cand_inst.id.clone());
                continue;
            };
            let prev_def = previous.definition(&prev_inst.definition_id)?;
            let cand_def = candidate.definition(&cand_inst.definition_id)?;
            if cand_inst.definition_id != prev_inst.definition_id
                || definition_structure_changed(prev_def, cand_def)
            {
                report.rebuilt.push(cand_inst.id.clone());
                continue;
            }
            let mut classified = false;
            if cand_inst.pose != prev_inst.pose {
                report.reposed.push(cand_inst.id.clone());
                classified = true;
            }
            if cand_inst.active_skin != prev_inst.active_skin {
                report.reskinned.push(cand_inst.id.clone());
                classified = true;
            }
            if cand_inst.clips != prev_inst.clips || cand_inst.active_clip != prev_inst.active_clip
            {
                report.clip_updated.push(cand_inst.id.clone());
                classified = true;
                if cand_inst.active_clip != prev_inst.active_clip {
                    clip_rebases.push(cand_inst.id.clone());
                }
            }
            if !classified {
                report.unchanged.push(cand_inst.id.clone());
            }
        }
        for prev_inst in &previous.instances {
            if !candidate
                .instances
                .iter()
                .any(|inst| inst.id == prev_inst.id)
            {
                report.despawned.push(prev_inst.id.clone());
            }
        }

        // Scoped preflight: only instances whose spawn, pose or
        // skin will actually be written are preflighted, so the
        // edit cost stays proportional to the change. Unchanged
        // instances carry the validity they were synced with
        // (definition, pose and skin unchanged by classification)
        // and clip-only instances were fully validated by
        // `candidate.validate()` above; the whole-state
        // validation already ran, so a rejection anywhere still
        // aborts before any mutation.
        for id in report
            .spawned
            .iter()
            .chain(&report.rebuilt)
            .chain(&report.reposed)
            .chain(&report.reskinned)
        {
            preflight_instance(candidate, id, &default_instance_transform(index_of[id]))?;
        }

        // Mutation phase, safest first: new spawns, rebuild
        // swaps (replacement exists before the old spawn goes),
        // in-place pose writes, in-place skin swaps, cursor
        // rebases, removals last.
        for id in &report.spawned {
            let mut live = spawn_one_instance(
                world,
                candidate,
                id,
                default_instance_transform(index_of[id]),
            )?;
            live.cursor = ClipEventCursor::at(preview.playhead_ms);
            live.playhead_ms = preview.playhead_ms;
            preview
                .runtime
                .as_mut()
                .expect("diff path checked a live runtime")
                .instances
                .insert(id.clone(), live);
        }
        for id in &report.rebuilt {
            let mut live = spawn_one_instance(
                world,
                candidate,
                id,
                default_instance_transform(index_of[id]),
            )?;
            let cand_inst = candidate.instance(id)?;
            let prev_inst = previous.instance(id)?;
            if let Some(old) = preview.runtime.as_ref().and_then(|runtime| runtime.get(id)) {
                live.playhead_ms = old.playhead_ms;
                live.cursor = if cand_inst.active_clip != prev_inst.active_clip {
                    ClipEventCursor::at(old.playhead_ms)
                } else {
                    old.cursor
                };
            }
            let old = preview
                .runtime
                .as_mut()
                .expect("diff path checked a live runtime")
                .instances
                .remove(id);
            preview
                .runtime
                .as_mut()
                .expect("diff path checked a live runtime")
                .instances
                .insert(id.clone(), live);
            if let Some(old) = old {
                despawn_instance_runtime(world, old);
            }
        }
        for id in &report.reposed {
            let runtime = preview
                .runtime
                .as_ref()
                .expect("diff path checked a live runtime");
            apply_instance_pose(world, runtime, candidate, id)?;
        }
        for id in report.reskinned.clone() {
            let runtime = preview
                .runtime
                .as_mut()
                .expect("diff path checked a live runtime");
            apply_instance_skin(world, runtime, candidate, &id)?;
        }
        for id in &clip_rebases {
            if let Some(live) = preview
                .runtime
                .as_mut()
                .expect("diff path checked a live runtime")
                .instances
                .get_mut(id)
            {
                live.cursor = ClipEventCursor::at(live.playhead_ms);
            }
        }
        for id in &report.despawned {
            let runtime = preview
                .runtime
                .as_mut()
                .expect("diff path checked a live runtime");
            despawn_rig_instance(world, runtime, id);
        }
        Ok(report)
    })();
    match attempt {
        Ok(report) => Ok(report),
        Err(error) => {
            preview.synced_state = previous_taken;
            record_sync_failure(preview, revision, &error, candidate);
            Err(error)
        }
    }
}

/// Whole-studio materialization used when there is no diff
/// baseline (first spawn, or a registry-less legacy state the
/// incremental diff cannot classify). The fresh runtime is
/// spawned in full first — `spawn_rig_studio` rolls its own
/// partials back on failure — and only despawns the previous
/// runtime once it exists, so even this fallback preserves the
/// last-known-good preview on rejection. Clip cursors/playheads
/// carry over per instance id; genuinely new instances join at
/// the shared playhead instead of replaying skipped events.
fn reconcile_full(
    world: &mut World,
    preview: &mut RigPreviewState,
    candidate: &RigStudioState,
) -> Result<RigSyncReport, RigRuntimeError> {
    let mut fresh = spawn_rig_studio(world, candidate, &|_, index| {
        default_instance_transform(index)
    })?;
    let mut report = RigSyncReport::default();
    for cand_inst in &candidate.instances {
        let previous_live = preview
            .runtime
            .as_ref()
            .and_then(|runtime| runtime.get(&cand_inst.id));
        match previous_live {
            Some(old) => {
                let live = fresh
                    .instances
                    .get_mut(&cand_inst.id)
                    .expect("fresh runtime holds every candidate instance");
                live.cursor = old.cursor;
                live.playhead_ms = old.playhead_ms;
                report.rebuilt.push(cand_inst.id.clone());
            }
            None => {
                let live = fresh
                    .instances
                    .get_mut(&cand_inst.id)
                    .expect("fresh runtime holds every candidate instance");
                live.cursor = ClipEventCursor::at(preview.playhead_ms);
                live.playhead_ms = preview.playhead_ms;
                report.spawned.push(cand_inst.id.clone());
            }
        }
    }
    if let Some(old_runtime) = preview.runtime.as_ref() {
        for id in old_runtime.instances.keys() {
            if !candidate.instances.iter().any(|inst| &inst.id == id) {
                report.despawned.push(id.clone());
            }
        }
    }
    if let Some(mut old) = preview.runtime.take() {
        despawn_rig_studio(world, &mut old);
    }
    preview.runtime = Some(fresh);
    Ok(report)
}

/// Advance every instance's active clip in `state` by
/// `delta_ms` under Play mode, collecting fired events into the
/// preview readout. Per-instance clip failures are logged and
/// skip that instance (its previous pose stands), exactly as
/// before incremental reconciliation.
fn advance_rig_playback(
    world: &mut World,
    runtime: &mut Option<RigRuntime>,
    playhead_ms: &mut f32,
    last_fired_events: &mut Vec<(StableId, FiredClipEvent)>,
    state: Option<&RigStudioState>,
    delta_ms: f32,
) {
    let (Some(state), Some(runtime)) = (state, runtime.as_mut()) else {
        return;
    };
    last_fired_events.clear();
    *playhead_ms += delta_ms.max(0.0);
    let playhead = *playhead_ms;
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
                last_fired_events.extend(fired.into_iter().map(|event| (id.clone(), event)));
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

/// Revision-keyed sync core shared by the preview system and the
/// headless/offscreen tests (TASK-259; equality-guarded since
/// TASK-270, see module docs): when the studio revision
/// changed, reconcile the candidate against the last synced
/// state per instance and change kind (see
/// [`RigPreviewState::last_sync_report`]) instead of respawning
/// the studio; then — in Play mode — advance every instance's
/// active clip by `delta_ms` under the preserved shared
/// playhead. A rejected candidate keeps the last-known-good
/// runtime, synced revision/state and playhead intact, records
/// the typed error in [`RigPreviewState::last_error`] (no
/// per-frame retry of the same revision), advances Play against
/// the last-good state, and returns the typed error. Clearing
/// the studio (`None`) despawns everything and resets playback.
pub fn sync_rig_studio(
    world: &mut World,
    preview: &mut RigPreviewState,
    state: Option<&RigStudioState>,
    playing: bool,
    delta_ms: f32,
) -> Result<(), RigRuntimeError> {
    let mut effective_state: Option<&RigStudioState> = state;
    match state {
        None => {
            if let Some(mut old) = preview.runtime.take() {
                despawn_rig_studio(world, &mut old);
            }
            preview.synced_state = None;
            preview.synced_revision = None;
            preview.failed_revision = None;
            preview.failed_state = None;
            preview.last_error = None;
            preview.last_sync_report = RigSyncReport::default();
            preview.playhead_ms = 0.0;
            preview.last_fired_events.clear();
        }
        Some(candidate) => {
            // TASK-270 guard order: structural equality against
            // the retained synced/failed copies first (no
            // serialization, no allocation), and the full
            // SHA-256 `rig_revision` only for a candidate that
            // differs from both — once per genuine change
            // attempt, where the revision strings are recorded —
            // never per frame in steady state. The hash
            // comparisons stay as the backstop for the
            // canonicalization edges structural equality cannot
            // see (-0.0/+0.0 spellings, NaN payloads in invalid
            // candidates): a hash-equal candidate is still
            // treated exactly as before (unchanged report /
            // retry suppression).
            if preview.synced_state.as_ref() == Some(candidate) {
                preview.last_error = None;
                preview.failed_revision = None;
                preview.failed_state = None;
                preview.last_sync_report = unchanged_sync_report(candidate);
            } else if preview.failed_state.as_ref() == Some(candidate) {
                effective_state = preview.synced_state.as_ref();
            } else {
                let revision = rig_revision(candidate);
                if preview.synced_revision.as_deref() == Some(revision.as_str()) {
                    preview.last_error = None;
                    preview.failed_revision = None;
                    preview.failed_state = None;
                    preview.last_sync_report = unchanged_sync_report(candidate);
                } else if preview.failed_revision.as_deref() == Some(revision.as_str()) {
                    effective_state = preview.synced_state.as_ref();
                } else {
                    match reconcile_rig_studio(world, preview, candidate, &revision) {
                        Ok(report) => {
                            preview.last_sync_report = report;
                            preview.synced_revision = Some(revision);
                            preview.synced_state = Some(candidate.clone());
                            preview.failed_revision = None;
                            preview.failed_state = None;
                            preview.last_error = None;
                            preview.last_fired_events.clear();
                        }
                        Err(error) => {
                            effective_state = preview.synced_state.as_ref();
                            if playing {
                                advance_rig_playback(
                                    world,
                                    &mut preview.runtime,
                                    &mut preview.playhead_ms,
                                    &mut preview.last_fired_events,
                                    effective_state,
                                    delta_ms,
                                );
                            }
                            return Err(error);
                        }
                    }
                }
            }
        }
    }

    if playing {
        advance_rig_playback(
            world,
            &mut preview.runtime,
            &mut preview.playhead_ms,
            &mut preview.last_fired_events,
            effective_state,
            delta_ms,
        );
    }
    Ok(())
}

/// Exclusive preview system: sync the Bevy world with the active
/// document's rig studio state. Registered after
/// `rebuild_preview_world` in `start_engine`.
///
/// TASK-307 token gate: the per-frame cost is first compared by
/// the cheap scene token (`scene_session::scene_revision_token`,
/// the `SceneFocus` revision counter plus scene id — no document
/// clone, no rig deserialize, no hash). When the token matches
/// the last preview presentation the document is not accessed
/// at all: the steady tail of [`sync_rig_studio`] replays
/// against the retained synced/failed state (unchanged report,
/// retained error, Play advancement against the last-good
/// state), exactly as re-presenting the same candidate to the
/// core would. Only a changed token (or the first presentation)
/// accesses the document — by reference, via
/// `scene_session::with_active_doc` — and materializes the rig
/// payload for the sync core, whose TASK-270 equality guard and
/// canonical `rig_revision` identity then decide unchanged /
/// retry-suppressed / reconcile as before. A token change from
/// an unrelated document edit therefore extracts the rig
/// payload once and reports unchanged; it never clones the
/// whole document.
pub fn sync_rig_studio_preview(world: &mut World) {
    if world.get_resource::<RigPreviewState>().is_none() {
        world.insert_resource(RigPreviewState::default());
    }
    let token = crate::scene_session::scene_revision_token();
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
    if preview.preview_scene_token.as_deref() == Some(token.as_str()) {
        // Unchanged token: the last presentation stands verbatim.
        // Replay only the steady tail the core would run for the
        // same candidate — against the retained failed candidate
        // (error/report kept, Play against the last-good state),
        // against the synced state (error cleared, unchanged
        // report, Play against it), or against no studio at all
        // (already cleared by the presenting sync; Play against
        // `None` is a no-op there too) — without touching the
        // document.
        if preview.failed_state.is_some() {
            if playing {
                let effective_state = preview.synced_state.as_ref();
                advance_rig_playback(
                    world,
                    &mut preview.runtime,
                    &mut preview.playhead_ms,
                    &mut preview.last_fired_events,
                    effective_state,
                    delta_ms,
                );
            }
        } else if let Some(synced) = preview.synced_state.as_ref() {
            let report = unchanged_sync_report(synced);
            preview.last_error = None;
            preview.failed_revision = None;
            preview.last_sync_report = report;
            if playing {
                let effective_state = preview.synced_state.as_ref();
                advance_rig_playback(
                    world,
                    &mut preview.runtime,
                    &mut preview.playhead_ms,
                    &mut preview.last_fired_events,
                    effective_state,
                    delta_ms,
                );
            }
        }
        world.insert_resource(preview);
        return;
    }
    // Changed token (or first presentation): access the document
    // by reference and materialize only the rig payload. The
    // deserialization inside `rig_studio()` is paid here, once
    // per genuine token change — never per frame, and never as a
    // whole-document clone.
    let state = crate::scene_session::with_active_doc(|doc| doc.rig_studio()).flatten();
    let result = sync_rig_studio(world, &mut preview, state.as_ref(), playing, delta_ms);
    preview.preview_scene_token = Some(token);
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
