//! Bevy runtime systems and `start_engine` entry point.
//!
//! HIGH-1 god-module phase 4: extracted from `lib.rs` to keep the crate root
//! focused on public API + module wiring. Final R26 shape (TASK-744):
//! this root unit registers the owner seams below via `#[path]` and
//! re-exports their public APIs (so `preview_runtime::` paths are
//! unchanged), keeps the sprite projection/diagnostics composition
//! zone, the `setup` Startup system, the WASM `start_engine` entry
//! point and the legacy bus glue systems (hot-reload drain, command
//! drain, frame-end events, log sync, recent-change-set poll).
//! Simulation rules are NOT here: preview-local movement/actuation
//! rules live in `preview_movement` (player/platform routes stay
//! canonical in `gameplay_runtime`, play actuation in
//! `actuator_bus`), and all scheduling/composition lives in
//! `preview_composition` (RunIf gates, screen wiring,
//! `add_preview_gameplay_systems`, `add_preview_update_systems`).

use bevy::prelude::*;
use std::collections::HashSet;
use wasm_bindgen::prelude::*;

use crate::document::SceneDocument;
#[cfg(test)]
use crate::document::{Entity, StableId};
use crate::instance_projection::PreviewEntity;
// TASK-190: shared production gameplay runtime — the preview
// registers these exact systems (Play mode only; see
// `preview_composition::add_preview_gameplay_systems`) and spawns
// entities through `GameplayComponents`, so preview/headless/export
// share one definition of components, parsing, markers, clock and
// inputs. The registration and its system imports live in
// `preview_composition` (TASK-744); the spawn side stays in
// `preview_rebuild` (TASK-742).
use crate::state::{
    HOT_RELOAD_BUS_FALLBACK, HotReloadRequest, mark_dirty, with_asset_body_cache_mut,
    with_logic_graph_mut,
};
use crate::{
    OperationLogState, PlayMode, PlayPhase, PlaySession, SceneDocumentState, SceneEntity,
    TransformSnapshot, source_files,
};
// TASK-744: names the inline tests below still resolve through
// `super::*` after the movement/composition extractions (same
// stance as the other `#[cfg(test)]` imports in this unit).
#[cfg(test)]
use crate::bevy_logic_binding::LogicBinding;
#[cfg(test)]
use crate::logic_evaluator::PortValue;
#[cfg(test)]
use crate::state::{PLAY_MODE_REQUEST_FALLBACK, PlayModeRequest};
#[cfg(test)]
use editor_model::animation_clip::AtlasRect;
#[cfg(test)]
use gameplay_runtime::{MovementOwner, PlayerController, reset_match_state};

// ─────────────────────────────────────────────────────────────────────────────
// EditorComponent — JSON representation of component data (ADR-0042)
// ─────────────────────────────────────────────────────────────────────────────

use crate::document::ComponentInstance;

/// A Bevy component that stores the full JSON representation of a component's
/// field values. This is inserted on every scene entity so that
/// `process_play_mode_request` can capture tunable baselines at PlayModeEnter
/// without needing to re-run project_instances.
#[derive(Component, Clone)]
pub struct EditorComponent(pub ComponentInstance);

/// Stores the last-computed tunable baselines as a JSON string.
// v0.90 PR3: TUNABLE_BASELINES thread_local removed. The canonical owner is
// `EditorSession.tunable_baselines`, written/read via
// `crate::ports_bridge::with_session_mut` from `capture_tunable_baselines_internal`
// in `preview_apply_back` (TASK-743). The WASM export `get_tunable_baselines_wasm` lives in
// `editor-application::wasm` (reads from the session). No more dual-write.

// ─────────────────────────────────────────────────────────────────────────────
// Sprite2D image resolution (TASK-57, B20-02)
// ─────────────────────────────────────────────────────────────────────────────
//
// Editorial chain (unchanged): `editor.Sprite2D.asset` holds the asset file
// id (e.g. `"hero.png"`), whose bytes live in the existing project store at
// `resources/<id>` (written by `import_asset_file`). Resolution reads those
// bytes synchronously through `ProjectStore::read` (in-memory OPFS mirror),
// decodes PNG into a Bevy `Image`, and stores one shared `Handle<Image>` per
// asset in `Assets<Image>`. Both preview projections (authored entities via
// `spawn_entity`, Scene Instance children via `spawn_preview_entity`) go
// through `build_sprite_from_values`, so they share this single rule.
//
// Missing/undecodable assets never crash and never silently pose as the
// image: they render as a declared magenta fallback quad and record a
// diagnostic (console warn + `get_sprite_image_diagnostics` for JS probes).
//
// TASK-63 (B20-08): a texture profile recorded in the asset sidecar
// (`texture_profile` field of `resources/<id>.meta.json`) changes only the
// effective `Image.sampler` of the decoded original — pixels are never
// transformed in this increment and the scene keeps referencing the
// original asset. When the recorded source fingerprint no longer matches
// the current bytes, or a referenced derived asset is missing, the profile
// is not applied: the original renders with the default sampler and a
// texture-profile diagnostic is recorded (`get_texture_profile_diagnostics`).
//
// TASK-414: sidecar read/parse failures no longer collapse into the same
// silent "no profile" outcome as a legitimate absence. A missing sidecar
// (or one without a `texture_profile`) is an absence: default sampler, no
// diagnostic (any prior failure entry for the asset is cleared). A sidecar
// that exists but cannot be read (`read_error`), is not valid JSON
// (`invalid_json`), or holds a profile that fails to deserialize
// (`invalid_profile`) records a distinct non-applied diagnostic carrying
// the underlying cause in `detail`, still with the default sampler.
//
// TASK-657 (R24-08b): the resolution half of this zone (store bytes,
// texture profile, PNG decode, `SpriteImageCache`) now lives in the
// private `preview_texture_resolution` submodule registered below;
// this unit keeps only the projection (`build_sprite_from_values`
// and the spawn helpers that call it). Behaviour, handles and system
// order are unchanged.

// TASK-657: store/profile types moved to `preview_texture_resolution`;
// only the sprite-image tests still name them unqualified.
#[cfg(test)]
use editor_model::ports::StoreError;
#[cfg(test)]
use editor_model::texture_profile::TextureProfileMetadata;

/// Declared fallback color for unresolvable Sprite2D assets (magenta).
const SPRITE_ASSET_FALLBACK_COLOR: Color = Color::srgb(1.0, 0.0, 1.0);

/// One failed Sprite2D asset resolution, surfaced to JS for probes/UI.
///
/// TASK-424: the canonical typed definitions of the three sprite
/// diagnostics live in `editor_model::sprite_diagnostics`, shared with
/// the session bridge view (`PreviewInspectorState`); re-exported here
/// so the pre-existing `preview_runtime::` paths keep working. JSON
/// serialization happens only at the WASM probes below.
pub use editor_model::sprite_diagnostics::{SpriteImageDiagnostic, TextureProfileDiagnostic};

/// TASK-657: texture resolution (store bytes -> texture profile ->
/// decoded shared `Image`, cached per asset) lives in the sibling
/// `preview_texture_resolution` module (registered here so the crate
/// root stays untouched), shared by both projections: authored
/// entities and Scene Instance children reach it through
/// `build_sprite_from_values` below. This unit keeps the projection
/// itself (sprite mapping, spawn helpers, systems — unchanged order
/// and handles) and, per TASK-656, composes the diagnostics registry.
#[path = "preview_texture_resolution.rs"]
mod preview_texture_resolution;

pub use preview_texture_resolution::SpriteImageCache;
#[cfg(test)]
use preview_texture_resolution::{
    TextureProfileRead, decode_sprite_png, resolve_sprite_image_with, sprite_asset_store_path,
    texture_profile_from_sidecar_read,
};
use preview_texture_resolution::resolve_sprite_image;

/// TASK-656: the per-asset image/profile registry lives in the
/// sibling `preview_diagnostics` module (registered here so the
/// crate root stays untouched); `SpriteDiagnostics` composes it and
/// keeps this unit's remaining concerns (invalidations, material /
/// instance-projection diagnostics, warnings, bridge publication).
#[path = "preview_diagnostics.rs"]
mod preview_diagnostics;

use preview_diagnostics::ImageProfileDiagnostics;

/// TASK-658 (R24-08c): the play-attempt session lifecycle lives in
/// the sibling `preview_attempt_session` module (registered here so
/// the crate root stays untouched): session gates/host controls,
/// attempt teardown and input clearing (`clear_attempt_inputs`),
/// the Enter/Exit/restart consumer, load completion and the
/// attempt-tagged match reset. This unit keeps registering those
/// systems in the same order and re-exports the public names, so
/// `preview_runtime::` paths and WASM contracts are unchanged.
#[path = "preview_attempt_session.rs"]
mod preview_attempt_session;

pub use preview_attempt_session::{
    MatchResetRequested, capture_tick_frame, play_ready, play_session, play_simulating,
    play_tick_inspection, queue_play_paused, queue_play_step, request_play_step, set_play_paused,
};
#[cfg(test)]
use preview_attempt_session::{
    apply_match_reset_request, clear_step_request, complete_play_attempt_load,
    process_play_mode_request,
};
#[cfg(test)]
use preview_attempt_session::document_fingerprint;

/// TASK-738 (R26-b26): animation playback (reproduction), clip
/// poster/seek and the per-frame visual update live in the sibling
/// `preview_animation` module (registered here so the crate root
/// stays untouched): it owns `AnimationPlayback`/`AnimRequest`/
/// `AnimationBinding` and the `advance_animation_clips` system,
/// reusing `preview_diagnostics` (publication) and
/// `preview_texture_resolution` (atlas resolution) through this
/// unit. This unit keeps registering that system in the same
/// positions and re-exports the public names, so
/// `preview_runtime::` paths, WASM contracts and schedule order
/// are unchanged.
#[path = "preview_animation.rs"]
mod preview_animation;

pub use preview_animation::{
    AnimPlaybackState, AnimRequest, AnimationPlayback, AnimationBinding, SceneStableId,
    anim_studio_assign, anim_studio_assign_inner, anim_studio_marker_add,
    anim_studio_marker_add_inner, anim_studio_upsert_clip, anim_studio_upsert_clip_inner,
    delete_animation_clip, get_anim_studio, get_anim_studio_inner, get_animation_clips,
    get_animation_state, pause_animation_clip, rename_animation_clip, resume_animation_clip,
    seek_animation_clip, set_animation_clip, set_sprite_animation_clip, start_animation_clip,
    stop_animation_clip, upsert_animation_clip,
};
use editor_model::animation_clip::AnimationClip;
#[cfg(test)]
use preview_animation::advance_animation_clips;
#[cfg(test)]
use preview_animation::{
    apply_clip_poster_frame, atlas_rect_to_bevy, build_animation_binding,
    parse_sprite_clip_binding, restore_authored_sprite, should_show_clip_poster,
};
pub(crate) use preview_animation::{queue_logic_set_clip, warn_animation_clip};

/// TASK-742 (R26-b27): ECS rebuild and entity spawn projection live
/// in the sibling `preview_rebuild` module (registered here so the
/// crate root stays untouched): it owns `rebuild_preview_world`
/// (dirty-gated despawn/respawn, instance-projection consumption,
/// per-rebuild reconciliation) and the `spawn_entity` /
/// `spawn_preview_entity` Commands construction, reusing
/// `build_sprite_from_values` (TASK-657 texture resolution, kept
/// here), `preview_animation` binding/poster helpers (TASK-738)
/// and `crate::instance_projection` (not duplicated). This unit
/// keeps registering `rebuild_preview_world` in the same schedule
/// positions; the World owns the spawned entities through
/// `Commands`, with document/projection order and tags unchanged.
#[path = "preview_rebuild.rs"]
mod preview_rebuild;

/// Hierarchy order is front to back. Use a bounded depth range independent
/// of entity allocation, texture batching, and the number of scene objects.
fn sprite_depth(index: usize, count: usize) -> f32 {
    -(index as f32) / count.max(1) as f32
}

#[cfg(not(target_arch = "wasm32"))]
#[path = "native_sprite_projection.rs"]
mod native_sprite_projection;
#[cfg(not(target_arch = "wasm32"))]
pub use native_sprite_projection::{NativeSpritePlugin, project_window_sprites};
/// TASK-823 (E3-02 window leg): the play-window bin consumes the
/// integrated Stanley link service + export gate from here; the
/// module above stays private, only these names widen.
#[cfg(not(target_arch = "wasm32"))]
pub use native_sprite_projection::{
    RUN_ATLAS_ASSET, RUN_CLIP_NAME, SPRITE_CLIP_FIELD, STANLEY_SPRITE_ASSET,
    find_unlinked_stanley_refs, link_stanley_run_clip, run_clip_export_blockers,
    unlink_stanley_clip,
};

// Registered only by `start_engine` (wasm32); the allow keeps native
// `--lib` checks free of the import warning that cfg(wasm32) causes.
#[allow(unused_imports)]
use preview_rebuild::rebuild_preview_world;
#[cfg(test)]
use preview_rebuild::spawn_entity;

/// TASK-743 (R26-b28): runtime baseline/delta reading and
/// apply-back eligibility live in the sibling `preview_apply_back`
/// module (registered here so the crate root stays untouched): it
/// owns `capture_baselines_from_scene_doc`,
/// `capture_tunable_baselines_internal`,
/// `compute_runtime_deltas_internal` and the recursive diff /
/// `ApplyBackPolicy` eligibility derivation, reusing the
/// session-owned baseline/delta buffers and the schema registry
/// without duplicating ChangeSet or document authority. This unit
/// keeps re-exporting the public names so `preview_runtime::`
/// paths and WASM contracts are unchanged; the attempt lifecycle
/// (`preview_attempt_session`) keeps consuming the internal
/// capture/compute helpers through this unit.
#[path = "preview_apply_back.rs"]
mod preview_apply_back;

pub use preview_apply_back::{
    capture_baselines_from_scene_doc, compute_runtime_deltas_internal, discard_runtime_deltas,
};
pub(crate) use preview_apply_back::capture_tunable_baselines_internal;

/// TASK-744 (R26-b29): preview-local movement/actuation simulation
/// lives in the sibling `preview_movement` module (registered here
/// so the crate root stays untouched): it owns `Velocity`, the
/// fixed-step integrator (`integrate_step` /
/// `integrate_preview_velocity`), movement-owner diagnosis and the
/// edit-mode actuator evaluation (`apply_actuator_outputs_in_preview`).
/// Player/platform routes stay canonical in `gameplay_runtime` and
/// play-mode actuation in `actuator_bus` (existing simulation
/// owners, not duplicated). This unit re-exports the public names
/// so `preview_runtime::` paths are unchanged; registration order
/// is owned by `preview_composition` below.
#[path = "preview_movement.rs"]
mod preview_movement;

pub use preview_movement::{
    AmbiguousMovementActors, PreviewActuatorOutput, PreviewStepAccumulator, Velocity,
    apply_actuator_outputs_in_preview, integrate_preview_velocity,
};
pub(crate) use preview_movement::{
    ambiguous_movement_actor_names, sprite_world_size,
};
#[cfg(test)]
use preview_movement::{FloorRect, integrate_step};

/// TASK-744 (R26-b29): Preview composition/scheduling is explicit
/// in the sibling `preview_composition` module (registered here so
/// the crate root stays untouched): RunIf gates, TASK-630 screen
/// wiring, `add_preview_gameplay_systems`/`PreviewGameplayPlugin`
/// and `add_preview_update_systems` (every full-app `Update`/`Last`
/// registration formerly chained in `start_engine`, verbatim edges
/// and order). This unit re-exports the public names so
/// `preview_runtime::` paths and the crate-root re-exports are
/// unchanged; `start_engine` below only builds the `App`, installs
/// resources/plugins and calls the composition registration.
#[path = "preview_composition.rs"]
mod preview_composition;

pub use preview_composition::{
    ScreenInputMemory, add_preview_gameplay_systems, in_play_mode,
};
#[cfg(test)]
use preview_composition::{follow_player_camera, in_edit_mode};
// Registered only by `start_engine` (wasm32); the allow keeps native
// `--lib` checks free of the import warning that cfg(wasm32) causes
// (same stance as `rebuild_preview_world` above).
#[allow(unused_imports)]
use preview_composition::PreviewGameplayPlugin;

/// TASK-411: per-world owner of sprite diagnostics and pending image
/// invalidations.
///
/// Before: four `thread_local!` cells (`SPRITE_IMAGE_DIAGNOSTICS`,
/// `SPRITE_PROFILE_DIAGNOSTICS`, `SPRITE_IMAGE_INVALIDATIONS`,
/// `SPRITE_IMAGE_INVALIDATE_ALL`) shared by every Bevy world on the
/// thread, so two worlds in one thread mixed diagnostics and
/// invalidations. Now each world owns one `SpriteDiagnostics` resource
/// (installed beside `SpriteImageCache` in `start_engine`); systems and
/// spawn/resolve helpers receive `&mut SpriteDiagnostics` explicitly.
/// The JS bridge cannot reach a world's resource from a free
/// `#[wasm_bindgen]` probe, so the owning world publishes a snapshot
/// into the installed `EditorSession` (`publish_to_session`, same
/// stance as `preview_inspector` metrics) and the probes read that
/// published view of the single production preview instance — there is
/// no second global registry.
#[derive(Resource, Default)]
pub struct SpriteDiagnostics {
    /// TASK-656: image failures + texture-profile outcomes, extracted
    /// to `preview_diagnostics::ImageProfileDiagnostics`.
    registry: ImageProfileDiagnostics,
    material: Vec<SpriteMaterialDiagnostic>,
    /// TASK-435: incomplete Scene Instance projections of the latest
    /// rebuild (missing reference / invalid resolution / missing
    /// identity), recorded by `rebuild_preview_world` from
    /// `project_instances_with_diagnostics` and cleared per rebuild,
    /// like `material`.
    instance_projection: Vec<crate::instance_projection::InstanceProjectionDiagnostic>,
    /// Asset ids queued for cache invalidation by
    /// `process_hot_reload_requests_system`; drained by
    /// `rebuild_preview_world`, which owns `Assets<Image>` access.
    pending_invalidations: Vec<String>,
    invalidate_all: bool,
}

impl SpriteDiagnostics {
    /// Snapshot of this world's Sprite2D resolution failures (one per asset).
    pub fn image_diagnostics(&self) -> Vec<SpriteImageDiagnostic> {
        self.registry.image_diagnostics()
    }

    /// Snapshot of this world's texture-profile outcomes (one per profiled asset).
    pub fn profile_diagnostics(&self) -> Vec<TextureProfileDiagnostic> {
        self.registry.profile_diagnostics()
    }

    /// Snapshot of this world's sprite-material failures.
    pub fn material_diagnostics(&self) -> Vec<SpriteMaterialDiagnostic> {
        self.material.clone()
    }

    /// Snapshot of this world's incomplete Scene Instance projections
    /// from the latest rebuild (TASK-435).
    pub fn instance_projection_diagnostics(
        &self,
    ) -> Vec<crate::instance_projection::InstanceProjectionDiagnostic> {
        self.instance_projection.clone()
    }

    pub(crate) fn record_image(&mut self, asset: &str, error: &str) {
        self.registry.record_image(asset, error);
    }

    /// TASK-787: like [`Self::record_image`] but naming the
    /// referencing entity, so the validation view can open the
    /// holder entity by reference instead of the missing asset.
    pub(crate) fn record_image_with_entity(&mut self, entity: &str, asset: &str, error: &str) {
        self.registry.record_image_with_entity(entity, asset, error);
    }

    pub(crate) fn clear_image(&mut self, asset: &str) {
        self.registry.clear_image(asset);
    }

    /// TASK-382: drop image diagnostics whose asset is no longer
    /// referenced by any live Sprite2D/clip in the document (see
    /// `live_sprite_image_assets`); still-referenced missing assets
    /// keep theirs.
    pub(crate) fn prune_image(&mut self, live_assets: &HashSet<String>) {
        self.registry.prune_image(live_assets);
    }

    pub(crate) fn clear_image_and_profile(&mut self) {
        self.registry.clear_image_and_profile();
    }

    pub(crate) fn record_profile(&mut self, diagnostic: TextureProfileDiagnostic) {
        self.registry.record_profile(diagnostic);
    }

    pub(crate) fn clear_profile(&mut self, asset: &str) {
        self.registry.clear_profile(asset);
    }

    pub(crate) fn record_material(&mut self, entity: &str, preset: &str, error: &str) {
        self.record_material_typed(entity, preset, error, "", "");
    }

    /// TASK-775 AC3: record a material failure naming the texture
    /// resource it needs and the destination that lost the effect
    /// (`"scene"` / `"player"`), so the GUI can signal both instead of
    /// a generic "needs image" line.
    pub(crate) fn record_material_typed(
        &mut self,
        entity: &str,
        preset: &str,
        error: &str,
        resource: &str,
        destination: &str,
    ) {
        let entry = SpriteMaterialDiagnostic {
            entity: entity.to_string(),
            preset: preset.to_string(),
            error: error.to_string(),
            resource: resource.to_string(),
            destination: destination.to_string(),
        };
        if !self.material.contains(&entry) {
            self.material.push(entry);
        }
        let msg = format!(
            "[editor-bevy] Sprite2D material preset '{}' on {} not applied: {}",
            preset, entity, error
        );
        #[cfg(target_arch = "wasm32")]
        web_sys::console::warn_1(&JsValue::from_str(&msg));
        #[cfg(not(target_arch = "wasm32"))]
        eprintln!("{}", msg);
    }

    pub(crate) fn clear_material(&mut self) {
        self.material.clear();
    }

    /// TASK-435: record one incomplete Scene Instance projection,
    /// following the `record_material` pattern (dedupe identical
    /// entries + console warn). The typed entry stays in this world's
    /// resource and its warning line reaches the frontend through
    /// [`Self::warnings`].
    pub(crate) fn record_instance_projection(
        &mut self,
        diagnostic: &crate::instance_projection::InstanceProjectionDiagnostic,
    ) {
        if !self.instance_projection.contains(diagnostic) {
            self.instance_projection.push(diagnostic.clone());
        }
        let msg = format!("[editor-bevy] {}", diagnostic.warning_message());
        #[cfg(target_arch = "wasm32")]
        web_sys::console::warn_1(&JsValue::from_str(&msg));
        #[cfg(not(target_arch = "wasm32"))]
        eprintln!("{}", msg);
    }

    pub(crate) fn clear_instance_projection(&mut self) {
        self.instance_projection.clear();
    }

    pub(crate) fn queue_invalidation(&mut self, asset_id: &str) {
        self.pending_invalidations.push(asset_id.to_string());
    }

    pub(crate) fn queue_invalidate_all(&mut self) {
        self.invalidate_all = true;
    }

    /// Take the pending invalidations: `(invalidate_all, asset_ids)`.
    pub(crate) fn take_invalidations(&mut self) -> (bool, Vec<String>) {
        (
            std::mem::replace(&mut self.invalidate_all, false),
            std::mem::take(&mut self.pending_invalidations),
        )
    }

    /// Runtime-facing preview warnings derived from this world's live
    /// Sprite2D image diagnostics (TASK-124) plus its incomplete Scene
    /// Instance projections (TASK-435). One string per failed
    /// asset resolution, reusing the same wording as the console
    /// warning in `warn_sprite_image_failure` (minus the
    /// `[editor-bevy]` log prefix). This is the producer for
    /// `PreviewMetrics.warnings`, serialized by `get_preview_metrics_wasm`
    /// and rendered by the frontend as `.rpi-warnings`.
    pub fn warnings(&self) -> Vec<String> {
        let mut warnings: Vec<String> = self
            .registry
            .image()
            .iter()
            .map(|d| {
                format!(
                    "Sprite2D asset '{}' could not be loaded: {}; showing magenta fallback",
                    d.asset, d.error
                )
            })
            .collect();
        // TASK-435: incomplete Scene Instance projections ride the
        // same runtime-facing warnings channel, keeping their cause
        // (missing_reference / invalid_resolution / missing_identity).
        warnings.extend(
            self.instance_projection
                .iter()
                .map(|d| d.warning_message()),
        );
        warnings
    }

    /// Publish this world's diagnostic snapshot into the installed
    /// `EditorSession` preview-inspector state, for the JS bridge
    /// probes (`get_sprite_image_diagnostics` and siblings). No-op
    /// when no session is installed (headless worlds without a
    /// session keep their resource as the only owner). Called by the
    /// owning world's `rebuild_preview_world` and
    /// `advance_animation_clips` after recording.
    pub fn publish_to_session(&self) {
        // TASK-424: typed clone into the session bridge view — no
        // Rust -> Value -> Rust round-trip. Cause (`detail`/`error`),
        // identity (asset/entity) and field order survive intact;
        // JSON is produced only by the `#[wasm_bindgen]` probes.
        let _ = crate::ports_bridge::with_runtime_mut(|sess| {
            sess.set_sprite_image_diagnostics(self.registry.image_diagnostics());
            sess.set_sprite_profile_diagnostics(self.registry.profile_diagnostics());
            sess.set_sprite_material_diagnostics(self.material.clone());
        });
    }
}

/// Published sprite-image diagnostic snapshot (bridge view of the
/// production preview world's `SpriteDiagnostics`; see
/// [`SpriteDiagnostics::publish_to_session`]). Empty when no session
/// is installed or nothing was published yet.
pub fn published_sprite_image_diagnostics() -> Vec<SpriteImageDiagnostic> {
    crate::ports_bridge::with_runtime(|sess| sess.sprite_image_diagnostics().to_vec())
        .unwrap_or_default()
}

/// Published texture-profile diagnostic snapshot; see
/// [`published_sprite_image_diagnostics`].
pub fn published_texture_profile_diagnostics() -> Vec<TextureProfileDiagnostic> {
    crate::ports_bridge::with_runtime(|sess| sess.sprite_profile_diagnostics().to_vec())
        .unwrap_or_default()
}

/// Published sprite-material diagnostic snapshot; see
/// [`published_sprite_image_diagnostics`].
pub fn published_sprite_material_diagnostics() -> Vec<SpriteMaterialDiagnostic> {
    crate::ports_bridge::with_runtime(|sess| sess.sprite_material_diagnostics().to_vec())
        .unwrap_or_default()
}

/// JS probe: current Sprite2D image diagnostics as a JSON array string.
#[wasm_bindgen]
pub fn get_sprite_image_diagnostics() -> String {
    serde_json::to_string(&published_sprite_image_diagnostics())
        .unwrap_or_else(|_| "[]".to_string())
}

/// JS probe: texture-profile outcomes as a JSON array string (TASK-63).
#[wasm_bindgen]
pub fn get_texture_profile_diagnostics() -> String {
    serde_json::to_string(&published_texture_profile_diagnostics())
        .unwrap_or_else(|_| "[]".to_string())
}

// TASK-382 note: image-diagnostic pruning against the live reference
// set lives on `SpriteDiagnostics::prune_image` — diagnostics are
// recorded on resolution failure and otherwise only removed by a
// later successful resolution or cache invalidation, so clearing an
// asset (TASK-379 color-only state, which resolves nothing) or
// substituting a valid one would leave a phantom
// `sprite_image_not_found` in Problems forever without it.

/// The live asset references that can produce sprite-image diagnostics
/// for one rebuilt world: authored and instance-projected Sprite2D
/// `asset` values (trimmed, non-empty — the exact key
/// `build_sprite_from_values` resolves) plus every scene clip's atlas
/// (the exact key poster/playback resolution uses; an empty atlas
/// falls back to the sprite's own asset, already covered above).
fn live_sprite_image_assets(
    doc: &SceneDocument,
    projected: &[PreviewEntity],
    clips: &[AnimationClip],
) -> HashSet<String> {
    fn collect(values: &serde_json::Value, live: &mut HashSet<String>) {
        let asset = values
            .get("asset")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if !asset.is_empty() {
            live.insert(asset.to_string());
        }
    }
    let mut live = HashSet::new();
    for entity in &doc.entities {
        for component in &entity.components {
            if component.type_id.as_str() == "editor.Sprite2D" {
                collect(&component.values, &mut live);
            }
        }
    }
    for preview in projected {
        for component in &preview.component_values {
            if component.type_id.as_str() == "editor.Sprite2D" {
                collect(&component.values, &mut live);
            }
        }
    }
    for clip in clips {
        if !clip.atlas.is_empty() {
            live.insert(clip.atlas.clone());
        }
    }
    live
}

// TASK-124 note: the `PreviewMetrics.warnings` producer now lives on
// `SpriteDiagnostics::warnings` (same wording, per-world owner).

/// Shared Sprite2D → Bevy `Sprite` mapping for both preview projections.
/// Empty asset keeps the color-quad behavior; resolved assets use the real
/// image at natural size (custom_size None preserves aspect); failures use
/// the declared magenta fallback at the legacy 100×100 quad size.
///
/// Also returns the resolved image handle (when any) and the parsed
/// material preset (TASK-58) so callers can attach a sprite material
/// without re-resolving the asset.
fn build_sprite_from_values(
    values: &serde_json::Value,
    entity_label: &str,
    images: &mut Assets<Image>,
    cache: &mut SpriteImageCache,
    diagnostics: &mut SpriteDiagnostics,
) -> (
    Sprite,
    Option<String>,
    Option<Handle<Image>>,
    editor_model::sprite_material::ParsedSpriteMaterial,
) {
    let color = values
        .get("color")
        .and_then(|v| {
            let r = v.get("r").and_then(|x| x.as_f64()).unwrap_or(1.0) as f32;
            let g = v.get("g").and_then(|x| x.as_f64()).unwrap_or(1.0) as f32;
            let b = v.get("b").and_then(|x| x.as_f64()).unwrap_or(1.0) as f32;
            let a = v.get("a").and_then(|x| x.as_f64()).unwrap_or(1.0) as f32;
            Some(Color::srgba(r, g, b, a))
        })
        .unwrap_or(Color::WHITE);

    let anchor = values
        .get("anchor")
        .and_then(|v| v.as_str())
        .map(str::to_string);

    let parsed_material =
        editor_model::sprite_material::SpriteMaterialSpec::from_values_owned(values);

    let asset = values
        .get("asset")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if asset.is_empty() {
        return (
            Sprite {
                color,
                custom_size: Some(Vec2::splat(100.0)),
                ..default()
            },
            anchor,
            None,
            parsed_material,
        );
    }

    match resolve_sprite_image(asset, entity_label, images, cache, diagnostics) {
        Some(image) => (
            Sprite {
                image: image.clone(),
                color,
                custom_size: None,
                ..default()
            },
            anchor,
            Some(image),
            parsed_material,
        ),
        None => (
            Sprite {
                color: SPRITE_ASSET_FALLBACK_COLOR,
                custom_size: Some(Vec2::splat(100.0)),
                ..default()
            },
            anchor,
            None,
            parsed_material,
        ),
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Sprite material presets (TASK-58, B20-03) — extracted to
// `crate::sprite_materials` (TASK-413)
// ─────────────────────────────────────────────────────────────────────────────
//
// The Flash/Dissolve `MaterialExtension2d` adapters, their preset
// plugin, the `SpriteMaterialDiagnostic` type and
// `attach_sprite_material` now live in `sprite_materials`; the types
// are re-exported below so the pre-existing `preview_runtime::` paths
// keep working. The session-bridge read (`published_sprite_material_
// diagnostics` above) and its JS probe stay here, beside the image/
// profile equivalents.

#[cfg(target_arch = "wasm32")]
use crate::sprite_materials::SpriteMaterialPresetPlugin;
pub use crate::sprite_materials::{
    SpriteDissolveMaterial, SpriteFlashMaterial, SpriteMaterialDiagnostic,
};
#[cfg(test)]
use editor_model::sprite_material::SpriteMaterialPreset;

/// JS probe: current sprite-material diagnostics as a JSON array string.
#[wasm_bindgen]
pub fn get_sprite_material_diagnostics() -> String {
    serde_json::to_string(&published_sprite_material_diagnostics())
        .unwrap_or_else(|_| "[]".to_string())
}


// ─────────────────────────────────────────────────────────────────────────────
// Bus / event constants and default scene payload
// ─────────────────────────────────────────────────────────────────────────────

pub(crate) const CMD_MOVE_SPRITE: u16 = 1;
pub(crate) const EVT_SPRITE_POSITION: u16 = 1;
pub(crate) const EVT_FPS: u16 = 2;

const DEFAULT_SCENE_JSON: &str = r#"{
  "scene_id": "default",
  "version": "1",
  "name": "Default Scene",
  "entities": [],
  "instances": {}
}"#;

// ─────────────────────────────────────────────────────────────────────────────
// WASM binding for JS-side frame-end notification (kept here because emit_events
// is the only caller and lives in this module).
// ─────────────────────────────────────────────────────────────────────────────

#[wasm_bindgen]
unsafe extern "C" {
    #[wasm_bindgen(js_namespace = window, js_name = onFrameEnd)]
    fn on_frame_end();
}

// TASK-744: `in_play_mode`/`in_edit_mode` RunIf gates moved to
// `preview_composition` (registered below); re-exported here.

// TASK-658: play-session gates and host controls (`play_simulating`,
// `play_ready`, `set_play_paused`, `request_play_step`, `play_session`,
// `clear_step_request`) moved to `preview_attempt_session`.

// TASK-744: TASK-630 screen-stack wiring (`ScreenInputMemory`,
// `screen_focus_loss`, `screen_keyboard_input`, `sync_screen_state`)
// moved to `preview_composition` (registered below).

// TASK-658: `document_fingerprint` moved to `preview_attempt_session`
// alongside the attempt load it guards.

// TASK-744: `add_preview_gameplay_systems`/`PreviewGameplayPlugin`
// moved to `preview_composition` (registered below); scheduling
// order/edges unchanged and re-exported here.

// ─────────────────────────────────────────────────────────────────────────────
// start_engine — WASM entry point
// ─────────────────────────────────────────────────────────────────────────────

/// Entry point invoked from JS after the WASM module finishes loading.
/// Builds the Bevy `App`, wires the plugin stack and all update systems,
/// then calls `.run()` which blocks until the canvas is closed.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn start_engine(canvas_id: &str) {
    let canvas_selector = format!("#{}", canvas_id);
    web_sys::console::log_1(
        &format!(
            "[editor-bevy] Starting Bevy with canvas: {}",
            canvas_selector
        )
        .into(),
    );

    let mut app = App::new();
    // TASK-278: the installed composition root as a Resource, so
    // systems can resolve ports via Res<PortsRoot> from the same
    // single root the border bridge reads.
    app.insert_resource(crate::ports_bridge::PortsRoot(
            editor_model::ports::composition_root().unwrap_or_default(),
        ))
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                canvas: Some(canvas_selector),
                fit_canvas_to_parent: true,
                ..default()
            }),
            ..default()
        }))
        .add_systems(Startup, setup)
        // Init SensorStateCache resource for edge-detection in sensor evaluation
        .init_resource::<crate::sensor_state_cache::SensorStateCache>()
        // TASK-161: positional sensor snapshot written by the producer
        // system and read by Play dispatch / Edit preview evaluation.
        .init_resource::<crate::positional_sensors::PositionalSensorSnapshot>()
        // TASK-57: shared Sprite2D image handles across respawns/Play cycles.
        .init_resource::<SpriteImageCache>()
        // TASK-411: per-world sprite diagnostics + pending invalidations.
        .init_resource::<SpriteDiagnostics>()
        // TASK-423: per-world animation playback requests + live states.
        .init_resource::<AnimationPlayback>()
        // TASK-626: per-attempt play session (Loading/Ready/Failed,
        // attempt generation, pause/step). `setup` may overwrite the
        // phase on a failed default-scene load.
        .init_resource::<PlaySession>()
        // TASK-711: per-world ambiguous-owner diagnosis dedup for
        // `apply_actuator_outputs` (pruned on despawn/rebuild).
        .init_resource::<crate::actuator_bus::AmbiguousOwnerDiagnostics>()
        // TASK-58: Flash/Dissolve sprite material presets (shaders + plugins).
        .add_plugins(SpriteMaterialPresetPlugin)
        // TASK-190: shared production gameplay systems (movement,
        // jump, patrol, pickup) — same definitions headless/export
        // run, gated to Play mode inside the registration.
        .add_plugins(PreviewGameplayPlugin);
    preview_composition::add_preview_update_systems(&mut app);
    app.run();

    web_sys::console::log_1(&"[editor-bevy] Bevy app.run() returned".into());
}

// ─────────────────────────────────────────────────────────────────────────────
// Setup
// ─────────────────────────────────────────────────────────────────────────────

fn setup(mut commands: Commands, ports: Option<Res<crate::ports_bridge::PortsRoot>>) {
    commands.spawn(Camera2d);

    // Try to load scene from thread-local SCENE_DOC, otherwise use default
    let doc = crate::scene_session::snapshot_active_doc();
    // TASK-626 (AC2): a failed default-scene parse must not abort
    // Startup leaving PlayMode/PlaySession uninstalled (every Play
    // system would then miss its gate resources). Always install the
    // full resource set; the attempt parks in `Failed` with the cause
    // and can be retried by a later Enter once a document loads.
    let (scene, load_error): (SceneDocument, Option<String>) = match doc {
        Some(doc) => (doc, None),
        None => match serde_json::from_str(DEFAULT_SCENE_JSON) {
            Ok(doc) => (doc, None),
            Err(e) => {
                #[cfg(target_arch = "wasm32")]
                web_sys::console::error_1(
                    &format!("[editor-bevy] Failed to parse default scene: {}", e).into(),
                );
                #[cfg(not(target_arch = "wasm32"))]
                eprintln!("[editor-bevy] Failed to parse default scene: {}", e);
                (SceneDocument::default(), Some(format!("{e}")))
            }
        },
    };
    let load_failed = load_error.is_some();

    // Insert SceneDocumentState resource
    commands.insert_resource(SceneDocumentState::new(scene.clone()));
    // Insert OperationLogState resource (UI hooks read this)
    commands.insert_resource(OperationLogState::default());
    // Insert PlayMode resource (defaults to Edit)
    commands.insert_resource(PlayMode::default());
    // Insert TransformSnapshot
    commands.insert_resource(TransformSnapshot::default());
    // TASK-626: attempt session; a failed startup load parks the
    // (not yet begun) attempt in `Failed` instead of vanishing.
    commands.insert_resource(PlaySession {
        phase: if load_failed {
            PlayPhase::Failed
        } else {
            PlayPhase::Edit
        },
        load_error,
        ..PlaySession::default()
    });
    if load_failed {
        return;
    }
    // TASK-237: live rig-studio preview spawns (synced by
    // `sync_rig_studio_preview` from the document revision).
    commands.init_resource::<crate::rig_runtime::RigPreviewState>();

    // Hito 5 (bevy-engine-hardening): also populate SCENE_DOC thread-local
    // so that `get_scene_snapshot()` (which reads from SCENE_DOC) returns
    // the same data as SceneDocumentState. Without this, the JS bridge
    // returns NULL on the very first call (before any load_scene_json).
    let mut scene_slot = Some(scene);
    let mut run_focus = |sess: &mut dyn editor_model::EditorSessionPort| {
        let scene = scene_slot.take().expect("scene focused exactly once");
        let mut focus = sess.take_focused_scene().unwrap_or_default();
        focus.focus(scene);
        sess.focus_scene(focus);
    };
    let _ = ports
        .as_ref()
        .and_then(|p| p.0.with_session_mut(|sess| run_focus(sess)))
        .or_else(|| crate::ports_bridge::with_session_mut(|sess| run_focus(sess)));

    // Initialize the World catalog to an empty catalog so world_*_wasm
    // calls do not panic before load_project() rebuilds it from OPFS
    // (ADR-0037). create_world_wasm can then register into it.
    crate::world_state::set_world_catalog(
        editor_model::scene_asset_catalog::SceneAssetCatalog::new(),
    );

    mark_dirty();
}

// TASK-658: attempt teardown, Enter/Exit/restart, load completion
// and match reset moved to `preview_attempt_session` (registered
// above); this unit keeps their registration order unchanged.

// TASK-744: `publish_match_state`/`follow_player_camera` moved to
// `preview_composition` with the registrations that consume them.


// ─────────────────────────────────────────────────────────────────────────────
// Baseline capture, runtime deltas and apply-back eligibility —
// extracted to `preview_apply_back` (TASK-743; registered beside
// `preview_rebuild` above).
// ─────────────────────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────────────────────
// process_hot_reload_requests
// ─────────────────────────────────────────────────────────────────────────────

/// Drains the hot-reload bus (session first, FALLBACK otherwise), de-duplicates by (variant, key), and dispatches:
/// - `Asset{asset_id}` → remove from the active-path asset body cache + mark dirty (H2.4; formerly `ASSET_BODY_CACHE` thread_local).
/// - ForceReloadAll   → clear all caches + LOGIC_GRAPH_DOC=None + mark_dirty()
///
/// **H2.5 Block G**: dual-write — reads from
/// `EditorSession.runtime.hot_reload_requests` first (via
/// `with_session_mut`), falls back to `HOT_RELOAD_BUS_FALLBACK`
/// (legacy test path).
///
/// Runs in Update before rebuild_preview_world so stale data is purged
/// before the next preview render.
pub fn process_hot_reload_requests() {
    // No world on this legacy free-function path: sprite-image
    // invalidations are world-scoped (TASK-411) and only the system
    // form below can queue them into its world's `SpriteDiagnostics`.
    // Body-cache/source invalidation and dirty marking are unchanged.
    process_hot_reload_requests_with_root(None, None);
}

/// Bevy system form (TASK-322): resolves the bus through the
/// `PortsRoot` resource when the App installs one, falling back to
/// the border bridge otherwise (identical session `Arc` either way).
fn process_hot_reload_requests_system(
    ports: Option<Res<crate::ports_bridge::PortsRoot>>,
    mut diagnostics: Option<ResMut<SpriteDiagnostics>>,
) {
    process_hot_reload_requests_with_root(ports.as_ref().map(|p| &p.0), diagnostics.as_deref_mut());
}

fn process_hot_reload_requests_with_root(
    root: Option<&editor_model::ports::CompositionRoot>,
    mut diagnostics: Option<&mut SpriteDiagnostics>,
) {
    use std::collections::HashSet;

    // Collect and clear bus atomically. Session first, FALLBACK otherwise.
    let requests: Vec<HotReloadRequest> = {
        let via_session: Option<Vec<HotReloadRequest>> = root
            .and_then(|r| {
                r.with_session_mut(|s| std::mem::take(s.runtime_hot_reload_requests_mut()))
            })
            .or_else(|| {
                crate::ports_bridge::with_session_mut(|s| {
                    std::mem::take(s.runtime_hot_reload_requests_mut())
                })
            });
        if let Some(via) = via_session {
            via
        } else {
            HOT_RELOAD_BUS_FALLBACK.with(|bus| {
                let mut v = bus.borrow_mut();
                std::mem::take(&mut *v)
            })
        }
    };

    if requests.is_empty() {
        return;
    }

    // De-duplicate by (variant discriminant, key string)
    let mut seen: HashSet<(u8, String)> = HashSet::new();
    let deduped: Vec<HotReloadRequest> = requests
        .into_iter()
        .filter(|req| {
            let key = match req {
                HotReloadRequest::Source { file_id } => (0u8, file_id.clone()),
                HotReloadRequest::Asset { asset_id } => (1u8, asset_id.clone()),
                HotReloadRequest::ForceReloadAll => (2u8, String::new()),
            };
            seen.insert(key)
        })
        .collect();

    for req in deduped {
        match req {
            HotReloadRequest::Source { file_id } => {
                source_files::invalidate_cache(&file_id);
            }
            HotReloadRequest::Asset { asset_id } => {
                with_asset_body_cache_mut(|c| {
                    c.remove(&asset_id);
                });
                if let Some(d) = diagnostics.as_deref_mut() {
                    d.queue_invalidation(&asset_id);
                }
                mark_dirty();
            }
            HotReloadRequest::ForceReloadAll => {
                source_files::clear_cache();
                with_asset_body_cache_mut(|c| {
                    c.clear();
                });
                if let Some(d) = diagnostics.as_deref_mut() {
                    d.queue_invalidate_all();
                }
                with_logic_graph_mut(|doc| *doc = None);
                mark_dirty();
            }
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// rebuild_preview_world + spawn projection — extracted to `preview_rebuild`
// (TASK-742; registered beside `preview_animation` above).
// ─────────────────────────────────────────────────────────────────────────────

// ─────────────────────────────────────────────────────────────────────────────
// process_commands
// ─────────────────────────────────────────────────────────────────────────────

fn process_commands(
    ports: Option<Res<crate::ports_bridge::PortsRoot>>,
    // BUG-2 (Bevy 0.19 B0001) fix: `Without<SceneEntity>` makes this query
    // provably disjoint from scene-entity transforms, which are mutated by
    // `process_play_mode_request` (ParamSet) and `apply_actuator_outputs` in
    // play mode. The legacy JS sprite-move command targets the single
    // non-scene sprite that pre-dates the SceneInstance pipeline.
    mut sprites: Query<&mut Transform, (With<Sprite>, Without<SceneEntity>)>,
) {
    // §6 D7: Stamp the rebuild cause so rebuild_preview_world records it.
    crate::preview_inspector::record_rebuild_cause(crate::RebuildCause::UserEdit {
        command_id: "legacy_sprite_move".to_string(),
    });

    // H2.5 Block A: drain session-owned command bus via with_session_mut.
    // Falls back to thread-local COMMAND_BUS for tests that don't use session.
    let cmds = ports
        .as_ref()
        .and_then(|p| {
            p.0.with_session_mut(|s| s.runtime_command_bus_mut().drain())
        })
        .or_else(|| crate::ports_bridge::with_session_mut(|s| s.runtime_command_bus_mut().drain()))
        .unwrap_or_else(|| {
            // Test fallback: read from thread-local COMMAND_BUS
            crate::COMMAND_BUS_FALLBACK.with(|b| {
                b.borrow_mut()
                    .as_mut()
                    .map(|bus| bus.drain())
                    .unwrap_or_default()
            })
        });

    if let Ok(mut transform) = sprites.single_mut() {
        for (cmd_type, payload) in cmds {
            if cmd_type == CMD_MOVE_SPRITE && payload.len() >= 8 {
                let x = f32::from_le_bytes(payload[0..4].try_into().unwrap());
                let y = f32::from_le_bytes(payload[4..8].try_into().unwrap());
                transform.translation.x = x;
                transform.translation.y = y;
            }
        }
    }
}

/// TASK-153: publish freshly measured fps/frame_time onto preview inspector
/// state the caller already holds (`&mut` from the session guard), preserving
/// `rebuild_count` and `warnings` (set at rebuild time, TASK-124).
///
/// Writing through the held guard — instead of `preview_inspector::set_metrics`,
/// which re-locks the session — is what keeps the publication from being
/// lost to the thread-local fallback when called from inside an existing
/// `with_session_mut` closure (the `emit_events` case). The session copy is
/// the one `get_preview_metrics_wasm` serves to the HUD.
fn update_preview_metrics_on(
    state: &mut editor_model::PreviewInspectorState,
    fps: f32,
    frame_time_ms: f32,
) {
    let mut metrics: crate::preview_inspector::PreviewMetrics =
        serde_json::from_value(state.metrics.clone()).unwrap_or_default();
    metrics.fps = fps;
    metrics.frame_time_ms = frame_time_ms;
    state.metrics =
        serde_json::to_value(&metrics).expect("PreviewMetrics serializes (round-trip tested)");
}

// ─────────────────────────────────────────────────────────────────────────────
// emit_events
// ─────────────────────────────────────────────────────────────────────────────

fn emit_events(
    ports: Option<Res<crate::ports_bridge::PortsRoot>>,
    // BUG-2 (Bevy 0.19 B0001) fix: `Without<SceneEntity>` keeps this immutable
    // Transform read disjoint from the mutable Transform accesses in
    // `apply_actuator_outputs` and `process_play_mode_request` (ParamSet).
    // `single()` expects exactly one entity — the legacy sprite — not a scene
    // entity.
    sprites: Query<&Transform, (With<Sprite>, Without<SceneEntity>)>,
    time: Res<Time>,
    mut fps_accum: Local<f32>,
    mut frame_count: Local<u32>,
) {
    // H2.5 Block A: try session-owned event bus first, then fall back to
    // thread-local for backward compatibility with tests.
    let mut run_on_session = |s: &mut dyn editor_model::EditorSessionPort| {
        let bus = s.runtime_event_bus_mut();
        bus.reset();

        if let Ok(transform) = sprites.single() {
            let mut payload = [0u8; 8];
            payload[0..4].copy_from_slice(&transform.translation.x.to_le_bytes());
            payload[4..8].copy_from_slice(&transform.translation.y.to_le_bytes());
            bus.write(EVT_SPRITE_POSITION, &payload);
        }

        *fps_accum += time.delta_secs();
        *frame_count += 1;
        if *fps_accum >= 0.5 {
            let fps = *frame_count as f32 / *fps_accum;
            let mut payload = [0u8; 4];
            payload.copy_from_slice(&fps.to_le_bytes());
            bus.write(EVT_FPS, &payload);
            // runtime-preview-inspector: snapshot live metrics for the JS inspector.
            // TASK-153: publish on the already-held session guard instead of
            // `get_metrics`/`set_metrics`, which re-acquire the session lock
            // via `with_session_mut`. From inside this closure that nested
            // `try_lock` always failed (non-reentrant `Mutex`), spun out,
            // and silently fell back to the thread-local metrics — so the
            // session copy the HUD reads stayed at fps = 0 forever.
            // TASK-124: rebuild_count/warnings set at rebuild time are
            // preserved; only fps/frame_time_ms change here.
            let frame_time_ms = (*fps_accum * 1000.0) / (*frame_count as f32).max(1.0);
            update_preview_metrics_on(s.preview_inspector_mut(), fps, frame_time_ms);
            *fps_accum = 0.0;
            *frame_count = 0;
        }
        true
    };
    let using_session = ports
        .as_ref()
        .and_then(|p| p.0.with_session_mut(|sess| run_on_session(sess)))
        .or_else(|| crate::ports_bridge::with_session_mut(|sess| run_on_session(sess)))
        .is_some();

    // Fallback to thread-local EVENT_BUS for tests that don't have a session.
    if !using_session {
        crate::EVENT_BUS_FALLBACK.with(|b| {
            if let Some(ref mut bus) = *b.borrow_mut() {
                bus.reset();

                if let Ok(transform) = sprites.single() {
                    let mut payload = [0u8; 8];
                    payload[0..4].copy_from_slice(&transform.translation.x.to_le_bytes());
                    payload[4..8].copy_from_slice(&transform.translation.y.to_le_bytes());
                    let _ = bus.write(EVT_SPRITE_POSITION, &payload);
                }

                *fps_accum += time.delta_secs();
                *frame_count += 1;
                if *fps_accum >= 0.5 {
                    let fps = *frame_count as f32 / *fps_accum;
                    let mut payload = [0u8; 4];
                    payload.copy_from_slice(&fps.to_le_bytes());
                    let _ = bus.write(EVT_FPS, &payload);
                    let frame_time_ms = (*fps_accum * 1000.0) / (*frame_count as f32).max(1.0);
                    // TASK-124: preserve rebuild-time warnings (see above).
                    let current = crate::preview_inspector::get_metrics();
                    crate::preview_inspector::set_metrics(
                        crate::preview_inspector::PreviewMetrics {
                            fps,
                            frame_time_ms,
                            rebuild_count: current.rebuild_count,
                            warnings: current.warnings,
                            // TASK-571: preserve the published match tuple.
                            match_outcome: current.match_outcome,
                            match_score: current.match_score,
                            match_total_pickups: current.match_total_pickups,
                            // TASK-614: preserve the published tick.
                            match_outcome_tick: current.match_outcome_tick,
                        },
                    );
                    *fps_accum = 0.0;
                    *frame_count = 0;
                }
            }
        });
    }

    on_frame_end();
}

// ─────────────────────────────────────────────────────────────────────────────
// sync_log_state
// ─────────────────────────────────────────────────────────────────────────────

/// Sync the OperationLogState Resource from `EditorSession.active_scene.log`
/// (H2.3 — replaces the OPERATION_LOG thread_local).
/// UI hooks (future change) read this resource to enable/disable undo/redo buttons.
fn sync_log_state(mut log_state: ResMut<OperationLogState>) {
    let snap = crate::scene_session::log_state_snapshot();
    log_state.size = snap.size;
    log_state.can_undo = snap.can_undo;
    log_state.can_redo = snap.can_redo;
}

// TASK-744: preview-local movement/actuation simulation (`Velocity`,
// `integrate_step`, `integrate_preview_velocity`,
// `apply_actuator_outputs_in_preview`) moved to `preview_movement`
// (registered below); player/platform routes stay canonical in
// `gameplay_runtime` and play-mode actuation in `actuator_bus`.

// ─────────────────────────────────────────────────────────────────────────────
// v0.91 PR1: poll_recent_change_sets system — populates
// `EditorSession.recent_change_sets` from the in-process `OPERATION_LOG`.
// Runs after `process_commands` so each apply shows up in the ApplyBackPanel's
// "Recent History" view on the next poll.
// ─────────────────────────────────────────────────────────────────────────────

/// Periodic poll: walks the operation log and pushes one
/// `ChangeSetSummary` per entry to the active scene's recent-change buffer.
///
/// v0.91 PR1 stop-gap: iterates `EditorSession.active_scene.log` once per call,
/// pushes any entries not yet seen. Deduplication by `change_id` is deferred
/// (a future PR will add a `last_seen` cursor on the buffer). Currently the
/// poll is called from the Bevy system below; tests call it directly.
pub fn poll_recent_change_sets_inner() {
    poll_recent_change_sets_inner_with_root(None);
}

fn poll_recent_change_sets_inner_with_root(root: Option<&editor_model::ports::CompositionRoot>) {
    use editor_model::ChangeSetSummary;
    let entries: Vec<crate::operation_log::LogEntry> = root
        .and_then(|r| {
            r.with_session_mut(|sess| match sess.focused_scene().and_then(|f| f.log()) {
                Some(log) => log.snapshot_entries(),
                None => Vec::new(),
            })
        })
        .or_else(|| {
            crate::ports_bridge::with_session_mut(|sess| match sess.focused_scene().and_then(|f| f.log()) {
                Some(log) => log.snapshot_entries(),
                None => Vec::new(),
            })
        })
        .unwrap_or_default();
    if entries.is_empty() {
        return;
    }

    let mut run_write = |sess: &mut dyn editor_model::EditorSessionPort| {
        // v0.92 HIGH-4: route to the active document's buffer, not "_default".
        let scene_path = sess
            .active_document_path()
            .cloned()
            .unwrap_or_else(|| editor_model::ids::DocumentPath::new("_default"));

        for (idx, entry) in entries.iter().enumerate() {
            let summary = ChangeSetSummary {
                // Use index-in-snapshot as a stable dedup cursor.
                // The buffer's last_seen_change_id advances monotonically,
                // so entries with change_id <= last_seen are silently skipped.
                change_id: idx as u64,
                origin: entry
                    .origin
                    .clone()
                    .unwrap_or_else(|| entry.metadata.authorship.origin()),
                actor: entry
                    .actor
                    .clone()
                    .unwrap_or_else(|| entry.metadata.authorship.clone()),
                applied_at_ms: entry.metadata.timestamp,
                ops_touched: 1, // coarse — OperationLog entries don't carry the
                                // full command list, so we use a placeholder.
            };
            sess.push_recent_change_set(&scene_path, summary);
        }
    };
    let _ = root
        .and_then(|r| r.with_session_mut(|sess| run_write(sess)))
        .or_else(|| crate::ports_bridge::with_session_mut(|sess| run_write(sess)));
}

/// Bevy system: `poll_recent_change_sets`. Runs in `Update` after
/// `process_commands` so the buffer stays in sync with the in-process log.
pub fn poll_recent_change_sets_system(ports: Option<Res<crate::ports_bridge::PortsRoot>>) {
    poll_recent_change_sets_inner_with_root(ports.as_ref().map(|p| &p.0));
}

// ─────────────────────────────────────────────────────────────────────────────
// TASK-57 unit tests: Sprite2D image resolution
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod sprite_image_tests {
    use super::*;
    use base64::Engine as _;

    /// 4×2 RGBA PNG (row 0 opaque red, row 1 transparent except one blue
    /// pixel at x=1). Non-square + transparent, like real sprite art.
    const PNG_4X2_B64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAQAAAACCAYAAAB/qH1jAAAAFUlEQVR4nGP4z8DwHxkzQMB/GIMBAN5DCfe54cERAAAAAElFTkSuQmCC";

    fn png_4x2() -> Vec<u8> {
        base64::engine::general_purpose::STANDARD
            .decode(PNG_4X2_B64)
            .expect("fixture base64 decodes")
    }

    // TASK-411: diagnostics are owned per test by a local
    // `SpriteDiagnostics` instance (no shared thread state to reset).

    /// Install a real `EditorSession` in this thread's composition
    /// root so `SpriteDiagnostics::publish_to_session` has a bridge
    /// instance to publish to (TASK-411 bridge tests).
    fn install_test_session() {
        use std::sync::{Arc, Mutex};
        let session = editor_application::EditorSession::new(
            Arc::new(editor_application::InMemoryProjectStore::new()),
            Arc::new(editor_model::time::FakeClock::new()),
        );
        let arc: Arc<Mutex<dyn editor_model::EditorSessionPort>> = Arc::new(Mutex::new(session));
        editor_model::ports::install_composition_root(
            editor_model::ports::CompositionRoot::new().with_editor_session(arc),
        );
    }

    fn no_profile(_asset: &str) -> TextureProfileRead {
        TextureProfileRead::Absent
    }

    fn never_derived(_derived: &str) -> bool {
        false
    }

    #[test]
    fn store_path_prefixes_resources_once() {
        assert_eq!(sprite_asset_store_path("hero.png"), "resources/hero.png");
        assert_eq!(
            sprite_asset_store_path("resources/hero.png"),
            "resources/hero.png"
        );
        assert_eq!(
            sprite_asset_store_path("chars/hero.png"),
            "resources/chars/hero.png"
        );
    }

    #[test]
    fn decode_png_yields_natural_size() {
        let image = decode_sprite_png(&png_4x2(), bevy::image::ImageSampler::default())
            .expect("PNG decodes");
        assert_eq!(image.width(), 4);
        assert_eq!(image.height(), 2);
    }

    #[test]
    fn decode_rejects_non_png() {
        let err = decode_sprite_png(b"GIF89a not a png", bevy::image::ImageSampler::default())
            .expect_err("must reject");
        assert!(err.contains("unsupported"), "got: {err}");
    }

    #[test]
    fn resolve_caches_one_handle_per_asset() {
        let mut diagnostics = SpriteDiagnostics::default();
        let mut images = Assets::<Image>::default();
        let mut cache = SpriteImageCache::default();
        let read = |_asset: &str| Ok(png_4x2());

        let first = resolve_sprite_image_with(
            "hero.png",
            "entity e1",
            &mut images,
            &mut cache,
            &mut diagnostics,
            &read,
            &no_profile,
            &never_derived,
        )
        .expect("resolves");
        let second = resolve_sprite_image_with(
            "hero.png",
            "entity e2",
            &mut images,
            &mut cache,
            &mut diagnostics,
            &read,
            &no_profile,
            &never_derived,
        )
        .expect("resolves from cache");
        assert_eq!(first.id(), second.id(), "same shared handle");
        assert_eq!(images.len(), 1, "respawn must not duplicate assets");
        assert_eq!(cache.resolved_count(), 1);
    }

    #[test]
    fn missing_asset_records_diagnostic_and_caches_failure() {
        let mut diagnostics = SpriteDiagnostics::default();
        let mut images = Assets::<Image>::default();
        let mut cache = SpriteImageCache::default();
        let read = |_asset: &str| Err("entry not found: resources/ghost.png".to_string());

        assert!(
            resolve_sprite_image_with(
                "ghost.png",
                "entity e1",
                &mut images,
                &mut cache,
                &mut diagnostics,
                &read,
                &no_profile,
                &never_derived
            )
            .is_none()
        );
        assert!(
            resolve_sprite_image_with(
                "ghost.png",
                "entity e2",
                &mut images,
                &mut cache,
                &mut diagnostics,
                &read,
                &no_profile,
                &never_derived
            )
            .is_none()
        );

        let diags = diagnostics.image_diagnostics();
        assert_eq!(diags.len(), 1, "one diagnostic per missing asset");
        assert_eq!(diags[0].asset, "ghost.png");
        assert!(diags[0].error.contains("not found"));

        // Hot-reload invalidation clears the failure so a later import wins.
        cache.invalidate("ghost.png", &mut images, &mut diagnostics);
        assert!(diagnostics.image_diagnostics().is_empty());
        assert!(
            resolve_sprite_image_with(
                "ghost.png",
                "entity e3",
                &mut images,
                &mut cache,
                &mut diagnostics,
                &|_a| Ok(png_4x2()),
                &no_profile,
                &never_derived
            )
            .is_some()
        );
    }

    #[test]
    fn preview_warnings_derive_from_missing_asset_diagnostic() {
        // TASK-124: PreviewMetrics.warnings producer — one warning string per
        // recorded sprite-image diagnostic, naming the missing asset.
        let mut diagnostics = SpriteDiagnostics::default();
        diagnostics.record_image("ghost.png", "entry not found: resources/ghost.png");
        let warnings = diagnostics.warnings();
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("ghost.png"), "{warnings:?}");
        assert!(warnings[0].contains("could not be loaded"), "{warnings:?}");

        diagnostics.clear_image("ghost.png");
        assert!(diagnostics.warnings().is_empty());
    }

    // ── TASK-382: prune phantom sprite-image diagnostics ─────────────────
    //
    // A missing asset records a diagnostic; clearing the asset (the
    // TASK-379 color-only state) or substituting a valid one must make
    // that diagnostic disappear at the next reconciliation (rebuild),
    // while a still-referenced missing asset keeps warning.

    fn sprite_doc_t382(asset: &str) -> SceneDocument {
        let value = serde_json::json!({
            "version": "0.1",
            "scene_id": "t382",
            "name": "t382",
            "entities": [{
                "id": "ent_t382",
                "name": "Entity 1",
                "components": [
                    {"type_id": "editor.Transform2D", "values": {"translation": {"x": 0, "y": 0}, "rotation": 0, "scale": {"x": 1, "y": 1}}},
                    {"type_id": "editor.Sprite2D", "values": {"asset": asset, "color": {"r": 1, "g": 1, "b": 1, "a": 1}, "anchor": "Center"}}
                ]
            }]
        });
        serde_json::from_value(value).unwrap()
    }

    fn record_missing(asset: &str, diagnostics: &mut SpriteDiagnostics) {
        let mut images = Assets::<Image>::default();
        let mut cache = SpriteImageCache::default();
        let read = |_a: &str| Err(format!("entry not found: resources/{asset}"));
        assert!(
            resolve_sprite_image_with(
                asset,
                "entity e1",
                &mut images,
                &mut cache,
                diagnostics,
                &read,
                &no_profile,
                &never_derived
            )
            .is_none(),
            "missing asset must fail soft"
        );
    }

    #[test]
    fn prune_keeps_diagnostic_while_asset_still_referenced() {
        let mut diagnostics = SpriteDiagnostics::default();
        record_missing("ghost.png", &mut diagnostics);
        assert_eq!(
            diagnostics.image_diagnostics().len(),
            1,
            "referenced missing asset warns"
        );

        // Reconciliation against the document that still references it:
        // the diagnostic survives pruning (same warning as today).
        let doc = sprite_doc_t382("ghost.png");
        let clips = doc.animation_clips();
        let live = live_sprite_image_assets(&doc, &[], &clips);
        diagnostics.prune_image(&live);
        let diags = diagnostics.image_diagnostics();
        assert_eq!(
            diags.len(),
            1,
            "still-referenced missing asset keeps its diagnostic: {diags:?}"
        );
        assert_eq!(diags[0].asset, "ghost.png");
        assert_eq!(diagnostics.warnings().len(), 1);

        // A scene clip whose atlas is the missing asset is also a live
        // reference (poster/playback resolve it through the same cache).
        diagnostics = SpriteDiagnostics::default();
        record_missing("atlas-ghost.png", &mut diagnostics);
        let mut clip_doc = sprite_doc_t382("");
        clip_doc.set_animation_clips(vec![AnimationClip::regular_grid(
            "walk",
            "atlas-ghost.png",
            64,
            64,
            3,
            0,
            3,
            200,
            true,
        )]);
        let clips = clip_doc.animation_clips();
        let live = live_sprite_image_assets(&clip_doc, &[], &clips);
        diagnostics.prune_image(&live);
        assert_eq!(
            diagnostics.image_diagnostics().len(),
            1,
            "clip-atlas reference keeps the diagnostic alive"
        );
    }

    #[test]
    fn prune_drops_diagnostic_when_asset_cleared_or_substituted() {
        let mut diagnostics = SpriteDiagnostics::default();
        record_missing("ghost.png", &mut diagnostics);
        assert_eq!(diagnostics.image_diagnostics().len(), 1);

        // User clears the asset: TASK-379 color-only state. The rebuild
        // spawn records nothing new for the empty asset...
        let mut images = Assets::<Image>::default();
        let mut cache = SpriteImageCache::default();
        let cleared_values = serde_json::json!({
            "asset": "",
            "color": {"r": 1, "g": 1, "b": 1, "a": 1},
            "anchor": "Center"
        });
        let (sprite, _, image, _) = build_sprite_from_values(
            &cleared_values,
            "entity e1",
            &mut images,
            &mut cache,
            &mut diagnostics,
        );
        assert_eq!(
            sprite.custom_size,
            Some(Vec2::splat(100.0)),
            "color-only quad (TASK-379)"
        );
        assert!(image.is_none());
        // ...and without pruning the ghost diagnostic would persist:
        assert_eq!(
            diagnostics.image_diagnostics().len(),
            1,
            "pre-prune ghost present (the bug)"
        );

        // Reconciliation against the cleared document prunes it.
        let cleared_doc = sprite_doc_t382("");
        let clips = cleared_doc.animation_clips();
        let live = live_sprite_image_assets(&cleared_doc, &[], &clips);
        assert!(live.is_empty(), "empty asset references nothing: {live:?}");
        diagnostics.prune_image(&live);
        assert!(
            diagnostics.image_diagnostics().is_empty(),
            "cleared asset must not leave a phantom sprite_image_not_found"
        );
        assert!(diagnostics.warnings().is_empty());

        // Substitution path: ghost fails, then the sprite points at a
        // valid asset which resolves; pruning against the substituted
        // document drops the ghost and records nothing for the hero.
        record_missing("ghost.png", &mut diagnostics);
        assert_eq!(diagnostics.image_diagnostics().len(), 1);
        let read_ok = |_a: &str| Ok(png_4x2());
        assert!(
            resolve_sprite_image_with(
                "hero.png",
                "entity e1",
                &mut images,
                &mut cache,
                &mut diagnostics,
                &read_ok,
                &no_profile,
                &never_derived
            )
            .is_some(),
            "substituted valid asset resolves"
        );
        let sub_doc = sprite_doc_t382("hero.png");
        let clips = sub_doc.animation_clips();
        let live = live_sprite_image_assets(&sub_doc, &[], &clips);
        diagnostics.prune_image(&live);
        assert!(
            diagnostics.image_diagnostics().is_empty(),
            "substituted asset must not leave a phantom diagnostic: {:?}",
            diagnostics.image_diagnostics()
        );
    }

    #[test]
    fn rereferenced_asset_rerecords_diagnostic_from_failure_cache() {
        // TASK-382 sequence: ghost fails (cached), asset cleared →
        // prune drops the diagnostic; asset re-referenced → the cache
        // short-circuits the read, but the diagnostic must return so
        // the still-referenced missing asset keeps warning.
        let mut diagnostics = SpriteDiagnostics::default();
        let mut images = Assets::<Image>::default();
        let mut cache = SpriteImageCache::default();
        let read_fail = |_a: &str| Err("entry not found: resources/ghost.png".to_string());
        assert!(
            resolve_sprite_image_with(
                "ghost.png",
                "entity e1",
                &mut images,
                &mut cache,
                &mut diagnostics,
                &read_fail,
                &no_profile,
                &never_derived
            )
            .is_none()
        );
        assert_eq!(diagnostics.image_diagnostics().len(), 1);

        let cleared_doc = sprite_doc_t382("");
        let clips = cleared_doc.animation_clips();
        let live = live_sprite_image_assets(&cleared_doc, &[], &clips);
        diagnostics.prune_image(&live);
        assert!(
            diagnostics.image_diagnostics().is_empty(),
            "pruned while unreferenced"
        );

        // Re-reference: even a read that would now succeed is not
        // consulted (failure cache), yet the diagnostic returns.
        let read_ok = |_a: &str| Ok(png_4x2());
        assert!(
            resolve_sprite_image_with(
                "ghost.png",
                "entity e1",
                &mut images,
                &mut cache,
                &mut diagnostics,
                &read_ok,
                &no_profile,
                &never_derived
            )
            .is_none(),
            "cached failure still fails soft without invalidation"
        );
        let diags = diagnostics.image_diagnostics();
        assert_eq!(
            diags.len(),
            1,
            "re-referenced cached failure warns again: {diags:?}"
        );
        assert_eq!(diags[0].asset, "ghost.png");

        let doc = sprite_doc_t382("ghost.png");
        let clips = doc.animation_clips();
        let live = live_sprite_image_assets(&doc, &[], &clips);
        diagnostics.prune_image(&live);
        assert_eq!(
            diagnostics.image_diagnostics().len(),
            1,
            "referenced again: survives pruning"
        );
    }

    #[test]
    fn build_sprite_empty_asset_keeps_color_quad() {
        let mut diagnostics = SpriteDiagnostics::default();
        let mut images = Assets::<Image>::default();
        let mut cache = SpriteImageCache::default();
        let values = serde_json::json!({
            "asset": "",
            "color": {"r": 0.2, "g": 0.4, "b": 1.0, "a": 1.0},
            "anchor": "Center"
        });
        let (sprite, anchor, image, material) = build_sprite_from_values(
            &values,
            "entity e1",
            &mut images,
            &mut cache,
            &mut diagnostics,
        );
        assert_eq!(sprite.image, Handle::default());
        assert_eq!(sprite.custom_size, Some(Vec2::splat(100.0)));
        assert_eq!(anchor.as_deref(), Some("Center"));
        // TASK-58: no image and no preset authored.
        assert!(image.is_none());
        assert_eq!(material.spec.preset, SpriteMaterialPreset::None);
        assert_eq!(material.unsupported_preset, None);
    }

    #[test]
    fn build_sprite_missing_asset_uses_magenta_fallback() {
        let mut diagnostics = SpriteDiagnostics::default();
        let mut images = Assets::<Image>::default();
        let mut cache = SpriteImageCache::default();
        // No project store registered on this thread in the unit-test
        // environment (or a store without the file): either way resolution
        // must fail soft into the declared fallback, never panic.
        let values = serde_json::json!({
            "asset": "definitely-missing-t57.png",
            "color": {"r": 0.2, "g": 0.4, "b": 1.0, "a": 1.0}
        });
        let (sprite, _, image, _) = build_sprite_from_values(
            &values,
            "entity e2",
            &mut images,
            &mut cache,
            &mut diagnostics,
        );
        assert_eq!(sprite.image, Handle::default());
        assert_eq!(sprite.color, SPRITE_ASSET_FALLBACK_COLOR);
        assert_eq!(sprite.custom_size, Some(Vec2::splat(100.0)));
        assert!(image.is_none(), "unresolved asset yields no image handle");
    }

    #[test]
    fn build_sprite_parses_material_preset_without_image() {
        let mut diagnostics = SpriteDiagnostics::default();
        let mut images = Assets::<Image>::default();
        let mut cache = SpriteImageCache::default();
        // Flash preset with no asset assigned: parsed, but no image to attach to.
        let values = serde_json::json!({
            "asset": "",
            "color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0},
            "material_preset": "Flash",
            "material_intensity": 0.4
        });
        let (_sprite, _, image, material) = build_sprite_from_values(
            &values,
            "entity e3",
            &mut images,
            &mut cache,
            &mut diagnostics,
        );
        assert!(image.is_none());
        assert_eq!(material.spec.preset, SpriteMaterialPreset::Flash);
        assert_eq!(material.spec.intensity, 0.4);
        assert_eq!(material.unsupported_preset, None);
    }

    #[test]
    fn build_sprite_captures_unsupported_preset() {
        let mut diagnostics = SpriteDiagnostics::default();
        let mut images = Assets::<Image>::default();
        let mut cache = SpriteImageCache::default();
        let values = serde_json::json!({
            "asset": "",
            "material_preset": "Sparkle"
        });
        let (_sprite, _, _image, material) = build_sprite_from_values(
            &values,
            "entity e4",
            &mut images,
            &mut cache,
            &mut diagnostics,
        );
        assert_eq!(material.spec.preset, SpriteMaterialPreset::None);
        assert_eq!(material.unsupported_preset.as_deref(), Some("Sparkle"));
    }

    #[test]
    fn material_diagnostics_record_dedupe_and_clear() {
        install_test_session();
        let mut diagnostics = SpriteDiagnostics::default();
        diagnostics.record_material("entity e1", "Flash", "needs image");
        diagnostics.record_material("entity e1", "Flash", "needs image");
        diagnostics.record_material("entity e2", "Sparkle", "unsupported");
        let diags = diagnostics.material_diagnostics();
        assert_eq!(diags.len(), 2, "identical entries dedupe");
        assert_eq!(diags[0].entity, "entity e1");
        assert_eq!(diags[0].preset, "Flash");
        // Bridge view: publish, then the WASM probe reads it back.
        diagnostics.publish_to_session();
        let json = get_sprite_material_diagnostics();
        let parsed: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[1]["preset"], "Sparkle");
        diagnostics.clear_material();
        assert!(diagnostics.material_diagnostics().is_empty());
        diagnostics.publish_to_session();
        assert!(published_sprite_material_diagnostics().is_empty());
    }

    // ── TASK-63: texture profile sampling ──────────────────────────────────

    fn fresh_metadata(
        kind: editor_model::texture_profile::TextureProfileKind,
    ) -> TextureProfileMetadata {
        TextureProfileMetadata::new(
            "hero.png",
            editor_model::texture_profile::compute_fingerprint(&png_4x2()),
            kind,
        )
    }

    fn resolve_with_profile(
        images: &mut Assets<Image>,
        cache: &mut SpriteImageCache,
        diagnostics: &mut SpriteDiagnostics,
        metadata: TextureProfileMetadata,
        derived_exists: &dyn Fn(&str) -> bool,
    ) -> Handle<Image> {
        let read_bytes = |_asset: &str| Ok(png_4x2());
        let read_profile = move |_asset: &str| TextureProfileRead::Present(metadata.clone());
        resolve_sprite_image_with(
            "hero.png",
            "entity e1",
            images,
            cache,
            diagnostics,
            &read_bytes,
            &read_profile,
            derived_exists,
        )
        .expect("original still resolves")
    }

    #[test]
    fn pixel_art_profile_applies_nearest_sampler() {
        let mut diagnostics = SpriteDiagnostics::default();
        let mut images = Assets::<Image>::default();
        let mut cache = SpriteImageCache::default();
        let handle = resolve_with_profile(
            &mut images,
            &mut cache,
            &mut diagnostics,
            fresh_metadata(editor_model::texture_profile::TextureProfileKind::PixelArt),
            &never_derived,
        );
        let image = images.get(handle.id()).expect("image stored");
        assert_eq!(image.sampler, bevy::image::ImageSampler::nearest());
        assert_eq!(image.width(), 4, "pixels untouched by the profile");
        let diags = diagnostics.profile_diagnostics();
        assert_eq!(diags.len(), 1);
        assert!(diags[0].applied);
        assert_eq!(diags[0].filter, "nearest");
        assert_eq!(diags[0].profile, "pixel_art");
        assert_eq!(diags[0].reason, "");
    }

    #[test]
    fn illustration_profile_applies_linear_sampler() {
        let mut diagnostics = SpriteDiagnostics::default();
        let mut images = Assets::<Image>::default();
        let mut cache = SpriteImageCache::default();
        let handle = resolve_with_profile(
            &mut images,
            &mut cache,
            &mut diagnostics,
            fresh_metadata(editor_model::texture_profile::TextureProfileKind::Illustration),
            &never_derived,
        );
        let image = images.get(handle.id()).expect("image stored");
        assert_eq!(image.sampler, bevy::image::ImageSampler::linear());
        let diags = diagnostics.profile_diagnostics();
        assert_eq!(diags.len(), 1);
        assert!(diags[0].applied);
        assert_eq!(diags[0].filter, "linear");
        assert_eq!(diags[0].profile, "illustration");
    }

    #[test]
    fn stale_source_falls_back_to_original_default_sampler() {
        let mut diagnostics = SpriteDiagnostics::default();
        let mut images = Assets::<Image>::default();
        let mut cache = SpriteImageCache::default();
        let mut meta = fresh_metadata(editor_model::texture_profile::TextureProfileKind::PixelArt);
        meta.fingerprint = editor_model::texture_profile::compute_fingerprint(b"old bytes");
        let handle = resolve_with_profile(
            &mut images,
            &mut cache,
            &mut diagnostics,
            meta,
            &never_derived,
        );
        let image = images.get(handle.id()).expect("original stored");
        assert_eq!(image.sampler, bevy::image::ImageSampler::default());
        assert_eq!(image.width(), 4);
        let diags = diagnostics.profile_diagnostics();
        assert_eq!(diags.len(), 1);
        assert!(!diags[0].applied);
        assert_eq!(diags[0].filter, "default");
        assert_eq!(diags[0].reason, "source_changed");
        assert!(
            diags[0].detail.contains("recorded fingerprint"),
            "got: {}",
            diags[0].detail
        );
        // The image itself resolved: no load-failure diagnostic.
        assert!(diagnostics.image_diagnostics().is_empty());
    }

    #[test]
    fn missing_derived_falls_back_to_original_default_sampler() {
        let mut diagnostics = SpriteDiagnostics::default();
        let mut images = Assets::<Image>::default();
        let mut cache = SpriteImageCache::default();
        let meta = fresh_metadata(editor_model::texture_profile::TextureProfileKind::PixelArt)
            .with_derived("hero@2x.png");
        let handle = resolve_with_profile(
            &mut images,
            &mut cache,
            &mut diagnostics,
            meta,
            &never_derived,
        );
        let image = images.get(handle.id()).expect("original stored");
        assert_eq!(image.sampler, bevy::image::ImageSampler::default());
        let diags = diagnostics.profile_diagnostics();
        assert_eq!(diags.len(), 1);
        assert!(!diags[0].applied);
        assert_eq!(diags[0].reason, "derived_missing");
        assert_eq!(diags[0].detail, "derived asset 'hero@2x.png' missing");
    }

    #[test]
    fn no_profile_keeps_default_sampler_without_diagnostic() {
        let mut diagnostics = SpriteDiagnostics::default();
        let mut images = Assets::<Image>::default();
        let mut cache = SpriteImageCache::default();
        let read_bytes = |_asset: &str| Ok(png_4x2());
        let handle = resolve_sprite_image_with(
            "hero.png",
            "entity e1",
            &mut images,
            &mut cache,
            &mut diagnostics,
            &read_bytes,
            &no_profile,
            &never_derived,
        )
        .expect("resolves");
        let image = images.get(handle.id()).expect("image stored");
        assert_eq!(image.sampler, bevy::image::ImageSampler::default());
        assert!(diagnostics.profile_diagnostics().is_empty());
    }

    // ── TASK-414: sidecar absence vs read/parse failures ─────────────────

    #[test]
    fn sidecar_read_classifies_valid_absent_invalid_and_io() {
        // Valid sidecar: recorded profile deserializes.
        let meta = fresh_metadata(editor_model::texture_profile::TextureProfileKind::PixelArt);
        let valid = serde_json::to_vec(&serde_json::json!({ "texture_profile": meta }))
            .expect("sidecar serializes");
        assert_eq!(
            texture_profile_from_sidecar_read(Ok(valid)),
            TextureProfileRead::Present(meta)
        );
        // Legitimate absences: missing sidecar, no field, explicit null.
        assert_eq!(
            texture_profile_from_sidecar_read(Err(StoreError::NotFound(
                "resources/hero.png.meta.json".to_string()
            ))),
            TextureProfileRead::Absent
        );
        assert_eq!(
            texture_profile_from_sidecar_read(Ok(b"{}".to_vec())),
            TextureProfileRead::Absent
        );
        assert_eq!(
            texture_profile_from_sidecar_read(Ok(br#"{"texture_profile":null}"#.to_vec())),
            TextureProfileRead::Absent
        );
        // IO error: distinct failure carrying the store message.
        assert_eq!(
            texture_profile_from_sidecar_read(Err(StoreError::Io("disk on fire".to_string()))),
            TextureProfileRead::Failed {
                reason: "read_error",
                detail: "io error: disk on fire".to_string(),
            }
        );
        // Invalid JSON syntax.
        match texture_profile_from_sidecar_read(Ok(b"{not json".to_vec())) {
            TextureProfileRead::Failed { reason, detail } => {
                assert_eq!(reason, "invalid_json");
                assert!(!detail.is_empty(), "cause preserved: {detail}");
            }
            other => panic!("expected invalid_json failure, got {other:?}"),
        }
        // Semantically invalid profile: valid JSON, profile missing fields.
        match texture_profile_from_sidecar_read(Ok(
            br#"{"texture_profile":{"source":"hero.png","profile":"pixel_art"}}"#.to_vec(),
        )) {
            TextureProfileRead::Failed { reason, detail } => {
                assert_eq!(reason, "invalid_profile");
                assert!(detail.contains("missing field"), "got: {detail}");
            }
            other => panic!("expected invalid_profile failure, got {other:?}"),
        }
        // Non-object sidecar root is semantically invalid, not absent.
        assert_eq!(
            texture_profile_from_sidecar_read(Ok(b"[1,2]".to_vec())),
            TextureProfileRead::Failed {
                reason: "invalid_profile",
                detail: "sidecar root is not an object".to_string(),
            }
        );
    }

    #[test]
    fn sidecar_failures_fall_back_default_sampler_with_distinct_diagnostics() {
        for (reason, detail) in [
            ("read_error", "io error: disk on fire"),
            ("invalid_json", "expected value at line 1 column 2"),
            ("invalid_profile", "missing field `fingerprint`"),
        ] {
            let mut diagnostics = SpriteDiagnostics::default();
            let mut images = Assets::<Image>::default();
            let mut cache = SpriteImageCache::default();
            let read_bytes = |_asset: &str| Ok(png_4x2());
            let read_profile = {
                let detail = detail.to_string();
                move |_asset: &str| TextureProfileRead::Failed {
                    reason,
                    detail: detail.clone(),
                }
            };
            let handle = resolve_sprite_image_with(
                "hero.png",
                "entity e1",
                &mut images,
                &mut cache,
                &mut diagnostics,
                &read_bytes,
                &read_profile,
                &never_derived,
            )
            .expect("original still resolves");
            let image = images.get(handle.id()).expect("original stored");
            assert_eq!(
                image.sampler,
                bevy::image::ImageSampler::default(),
                "reason {reason}: default sampler preserved"
            );
            assert_eq!(image.width(), 4, "reason {reason}: pixels untouched");
            let diags = diagnostics.profile_diagnostics();
            assert_eq!(diags.len(), 1, "reason {reason}");
            assert_eq!(diags[0].asset, "hero.png");
            assert_eq!(diags[0].profile, "", "reason {reason}");
            assert_eq!(diags[0].profile_version, 0, "reason {reason}");
            assert!(!diags[0].applied, "reason {reason}");
            assert_eq!(diags[0].filter, "default", "reason {reason}");
            assert_eq!(diags[0].reason, reason);
            assert_eq!(diags[0].detail, detail, "reason {reason}");
            assert!(
                diagnostics.image_diagnostics().is_empty(),
                "reason {reason}: image itself resolved"
            );
        }
    }

    #[test]
    fn absent_sidecar_clears_prior_profile_failure_without_diagnostic() {
        let mut diagnostics = SpriteDiagnostics::default();
        diagnostics.record_profile(TextureProfileDiagnostic {
            asset: "hero.png".to_string(),
            profile: String::new(),
            profile_version: 0,
            applied: false,
            filter: "default".to_string(),
            reason: "invalid_json".to_string(),
            detail: "expected value at line 1 column 2".to_string(),
        });
        let mut images = Assets::<Image>::default();
        let mut cache = SpriteImageCache::default();
        let read_bytes = |_asset: &str| Ok(png_4x2());
        let handle = resolve_sprite_image_with(
            "hero.png",
            "entity e1",
            &mut images,
            &mut cache,
            &mut diagnostics,
            &read_bytes,
            &no_profile,
            &never_derived,
        )
        .expect("resolves");
        let image = images.get(handle.id()).expect("image stored");
        assert_eq!(image.sampler, bevy::image::ImageSampler::default());
        assert!(
            diagnostics.profile_diagnostics().is_empty(),
            "absence is distinct from failure: no entry, prior failure cleared"
        );
    }

    #[test]
    fn sidecar_failure_publishes_cause_via_session_snapshot() {
        install_test_session();
        let mut diagnostics = SpriteDiagnostics::default();
        let mut images = Assets::<Image>::default();
        let mut cache = SpriteImageCache::default();
        let read_bytes = |_asset: &str| Ok(png_4x2());
        let read_profile = |_asset: &str| TextureProfileRead::Failed {
            reason: "invalid_profile",
            detail: "missing field `fingerprint`".to_string(),
        };
        assert!(resolve_sprite_image_with(
            "hero.png",
            "entity e1",
            &mut images,
            &mut cache,
            &mut diagnostics,
            &read_bytes,
            &read_profile,
            &never_derived,
        )
        .is_some());
        diagnostics.publish_to_session();
        let published = published_texture_profile_diagnostics();
        assert_eq!(published.len(), 1);
        assert_eq!(published[0].asset, "hero.png");
        assert!(!published[0].applied);
        assert_eq!(published[0].filter, "default");
        assert_eq!(published[0].reason, "invalid_profile");
        assert_eq!(published[0].detail, "missing field `fingerprint`");
    }

    // ── TASK-411: per-world isolation + bridge publication ───────────────

    #[test]
    fn two_worlds_same_thread_do_not_mix_diagnostics_or_invalidations() {
        // AC1: two `World`s live on this one test thread. Diagnostics
        // recorded and invalidations queued in world A must never
        // appear in — or drain into — world B, and vice versa.
        let read_ok = |_a: &str| Ok(png_4x2());
        let mut world_a = World::new();
        let mut world_b = World::new();
        for world in [&mut world_a, &mut world_b] {
            world.insert_resource(SpriteImageCache::default());
            world.insert_resource(SpriteDiagnostics::default());
            world.insert_resource(Assets::<Image>::default());
        }

        // Seed each world identically (shared.png resolves in both),
        // then record a distinct ghost diagnostic in each.
        // Resources are taken out of each world to operate on them
        // together (a `World` hands out one `Mut` borrow at a time),
        // then put back — the owning world is the only store.
        for (world, ghost) in [(&mut world_a, "a-ghost.png"), (&mut world_b, "b-ghost.png")] {
            let mut images = world.remove_resource::<Assets<Image>>().unwrap();
            let mut cache = world.remove_resource::<SpriteImageCache>().unwrap();
            let mut diag = world.remove_resource::<SpriteDiagnostics>().unwrap();
            assert!(
                resolve_sprite_image_with(
                    "shared.png",
                    "entity e1",
                    &mut images,
                    &mut cache,
                    &mut diag,
                    &read_ok,
                    &no_profile,
                    &never_derived,
                )
                .is_some()
            );
            diag.record_image(ghost, &format!("entry not found: resources/{ghost}"));
            world.insert_resource(images);
            world.insert_resource(cache);
            world.insert_resource(diag);
        }

        // Diagnostics stay in their owning world.
        let a_diags = world_a
            .get_resource::<SpriteDiagnostics>()
            .unwrap()
            .image_diagnostics();
        let b_diags = world_b
            .get_resource::<SpriteDiagnostics>()
            .unwrap()
            .image_diagnostics();
        assert_eq!(a_diags.len(), 1);
        assert_eq!(a_diags[0].asset, "a-ghost.png");
        assert_eq!(b_diags.len(), 1);
        assert_eq!(b_diags[0].asset, "b-ghost.png");
        assert!(
            world_a
                .get_resource::<SpriteDiagnostics>()
                .unwrap()
                .warnings()[0]
                .contains("a-ghost.png")
        );
        assert!(
            world_b
                .get_resource::<SpriteDiagnostics>()
                .unwrap()
                .warnings()[0]
                .contains("b-ghost.png")
        );

        // Queue an invalidation in world A only, then drain both
        // worlds: only A's cache drops shared.png.
        world_a
            .get_resource_mut::<SpriteDiagnostics>()
            .unwrap()
            .queue_invalidation("shared.png");
        for world in [&mut world_a, &mut world_b] {
            let mut images = world.remove_resource::<Assets<Image>>().unwrap();
            let mut cache = world.remove_resource::<SpriteImageCache>().unwrap();
            let mut diag = world.remove_resource::<SpriteDiagnostics>().unwrap();
            super::preview_texture_resolution::drain_sprite_image_invalidations(
                &mut images,
                &mut cache,
                &mut diag,
            );
            world.insert_resource(images);
            world.insert_resource(cache);
            world.insert_resource(diag);
        }
        assert_eq!(
            world_a
                .get_resource::<SpriteImageCache>()
                .unwrap()
                .resolved_count(),
            0,
            "world A drained its own invalidation"
        );
        assert_eq!(
            world_b
                .get_resource::<SpriteImageCache>()
                .unwrap()
                .resolved_count(),
            1,
            "world B untouched by world A's invalidation"
        );
        // Neither world's ghost diagnostic was cleared by the other's drain.
        assert_eq!(
            world_a
                .get_resource::<SpriteDiagnostics>()
                .unwrap()
                .image_diagnostics()
                .len(),
            1
        );
        assert_eq!(
            world_b
                .get_resource::<SpriteDiagnostics>()
                .unwrap()
                .image_diagnostics()
                .len(),
            1
        );

        // Invalidate-all likewise stays in its owning world.
        world_b
            .get_resource_mut::<SpriteDiagnostics>()
            .unwrap()
            .queue_invalidate_all();
        {
            let mut images = world_b.remove_resource::<Assets<Image>>().unwrap();
            let mut cache = world_b.remove_resource::<SpriteImageCache>().unwrap();
            let mut diag = world_b.remove_resource::<SpriteDiagnostics>().unwrap();
            super::preview_texture_resolution::drain_sprite_image_invalidations(
                &mut images,
                &mut cache,
                &mut diag,
            );
            world_b.insert_resource(images);
            world_b.insert_resource(cache);
            world_b.insert_resource(diag);
        }
        assert_eq!(
            world_b
                .get_resource::<SpriteImageCache>()
                .unwrap()
                .resolved_count(),
            0,
            "world B drained its own invalidate-all"
        );
        assert!(
            world_b
                .get_resource::<SpriteDiagnostics>()
                .unwrap()
                .image_diagnostics()
                .is_empty(),
            "world B diagnostics cleared by its own invalidate-all"
        );
        assert_eq!(
            world_a
                .get_resource::<SpriteDiagnostics>()
                .unwrap()
                .image_diagnostics()
                .len(),
            1,
            "world A diagnostics survive world B's invalidate-all"
        );
    }

    #[test]
    fn wasm_probes_read_published_snapshot_of_owning_world() {
        // AC3: the bridge probes serve the snapshot published by the
        // owning (production) world into the installed session; an
        // unpublished second world's diagnostics never leak into it.
        install_test_session();
        let mut diagnostics = SpriteDiagnostics::default();
        diagnostics.record_image(
            "bridge-ghost.png",
            "entry not found: resources/bridge-ghost.png",
        );
        diagnostics.record_material("entity e1", "Flash", "needs image");
        diagnostics.publish_to_session();

        let images: Vec<serde_json::Value> =
            serde_json::from_str(&get_sprite_image_diagnostics()).unwrap();
        assert_eq!(images.len(), 1);
        assert_eq!(images[0]["asset"], "bridge-ghost.png");

        let materials: Vec<serde_json::Value> =
            serde_json::from_str(&get_sprite_material_diagnostics()).unwrap();
        assert_eq!(materials.len(), 1);
        assert_eq!(materials[0]["preset"], "Flash");

        // A second, unpublished world records elsewhere; the bridge
        // view is unchanged (no second global registry to mix into).
        let mut other = SpriteDiagnostics::default();
        other.record_image(
            "other-ghost.png",
            "entry not found: resources/other-ghost.png",
        );
        let images: Vec<serde_json::Value> =
            serde_json::from_str(&get_sprite_image_diagnostics()).unwrap();
        assert_eq!(images.len(), 1);
        assert_eq!(images[0]["asset"], "bridge-ghost.png");
    }

    // TASK-424: the session bridge view is typed end to end — publish
    // and read-back preserve cause, identity and JSON contract with no
    // Value round-trip (nothing can be silently dropped on read).
    #[test]
    fn published_diagnostics_preserve_cause_identity_and_json_contract() {
        install_test_session();
        let mut diagnostics = SpriteDiagnostics::default();
        diagnostics.record_image("ghost.png", "entry not found: resources/ghost.png");
        diagnostics.record_profile(TextureProfileDiagnostic {
            asset: "hero.png".to_string(),
            profile: String::new(),
            profile_version: 0,
            applied: false,
            filter: "default".to_string(),
            reason: "read_error".to_string(),
            detail: "store unreachable: OPFS read failed".to_string(),
        });
        diagnostics.record_material("entity e1", "Dissolve", "needs image");
        diagnostics.publish_to_session();

        // Typed read-back is identical to the owning resource.
        assert_eq!(
            published_sprite_image_diagnostics(),
            diagnostics.image_diagnostics()
        );
        assert_eq!(
            published_texture_profile_diagnostics(),
            diagnostics.profile_diagnostics()
        );
        assert_eq!(
            published_sprite_material_diagnostics(),
            diagnostics.material_diagnostics()
        );

        // The WASM boundary serializes the same typed values: cause
        // (`detail`) and identity (`asset`) are present in the JSON.
        let profiles: Vec<TextureProfileDiagnostic> =
            serde_json::from_str(&get_texture_profile_diagnostics()).unwrap();
        assert_eq!(profiles, diagnostics.profile_diagnostics());
        assert_eq!(profiles[0].reason, "read_error");
        assert_eq!(profiles[0].detail, "store unreachable: OPFS read failed");
    }

    // TASK-435: incomplete Scene Instance projections recorded in the
    // owning world's diagnostics reach the frontend warnings channel
    // (`PreviewMetrics.warnings` via `set_warnings`), with the three
    // causes kept distinct.
    #[test]
    fn instance_projection_diagnostics_reach_warnings_with_distinct_causes() {
        use crate::instance_projection::{
            InstanceProjectionCause, InstanceProjectionDiagnostic,
        };

        let missing = InstanceProjectionDiagnostic {
            instance_id: crate::document::StableId::new("inst_missing"),
            asset_ref: "assets/ghost".to_string(),
            local_id: None,
            cause: InstanceProjectionCause::MissingReference,
        };
        let invalid = InstanceProjectionDiagnostic {
            instance_id: crate::document::StableId::new("inst_empty"),
            asset_ref: "assets/empty".to_string(),
            local_id: None,
            cause: InstanceProjectionCause::InvalidResolution {
                detail: "empty asset: no entities".to_string(),
            },
        };
        let unmapped = InstanceProjectionDiagnostic {
            instance_id: crate::document::StableId::new("inst_pair"),
            asset_ref: "assets/pair".to_string(),
            local_id: Some(crate::scene_asset::LocalId::new("child".to_string())),
            cause: InstanceProjectionCause::MissingIdentity,
        };

        let mut diagnostics = SpriteDiagnostics::default();
        diagnostics.record_instance_projection(&missing);
        diagnostics.record_instance_projection(&invalid);
        diagnostics.record_instance_projection(&unmapped);
        diagnostics.record_instance_projection(&missing); // dedupe

        assert_eq!(diagnostics.instance_projection_diagnostics().len(), 3);

        let warnings = diagnostics.warnings();
        assert_eq!(warnings.len(), 3, "warnings: {warnings:?}");
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("missing_reference") && w.contains("assets/ghost")),
            "missing-reference cause reaches warnings: {warnings:?}"
        );
        assert!(
            warnings.iter().any(|w| w.contains("invalid_resolution")
                && w.contains("empty asset: no entities")),
            "invalid-resolution cause reaches warnings: {warnings:?}"
        );
        assert!(
            warnings
                .iter()
                .any(|w| w.contains("missing_identity") && w.contains("'child'")),
            "missing-identity cause reaches warnings: {warnings:?}"
        );

        diagnostics.clear_instance_projection();
        assert!(diagnostics.instance_projection_diagnostics().is_empty());
        assert!(diagnostics.warnings().is_empty());
    }

    // ── TASK-423: per-world animation playback isolation ─────────────

    #[derive(Debug, Hash, PartialEq, Eq, Clone)]
    struct AnimChain;

    impl bevy::ecs::schedule::ScheduleLabel for AnimChain {
        fn dyn_clone(&self) -> Box<(dyn bevy::ecs::schedule::ScheduleLabel + 'static)> {
            Box::new(self.clone())
        }
    }

    fn anim_test_app() -> (App, bevy::prelude::Entity) {
        let mut app = App::new();
        app.init_resource::<Assets<Image>>();
        app.init_resource::<SpriteImageCache>();
        app.init_resource::<SpriteDiagnostics>();
        app.init_resource::<AnimationPlayback>();
        app.init_resource::<PlayMode>();
        app.world_mut().insert_resource(Time::<Virtual>::default());
        app.world_mut().insert_resource(Time::<()>::default());
        app.edit_schedule(AnimChain, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        app.add_systems(AnimChain, advance_animation_clips);
        let mut clip = AnimationClip::regular_grid("walk", "", 16, 16, 1, 0, 2, 100, true);
        clip.markers
            .push(editor_model::animation_clip::AnimationMarker {
                name: "step".to_string(),
                elapsed_ms: 120,
            });
        let binding = AnimationBinding {
            clip_name: "walk".to_string(),
            auto_play: true,
            authored_asset: String::new(),
            authored_image: Handle::default(),
            authored_color: Color::WHITE,
            authored_custom_size: None,
            clips: vec![clip],
        };
        let entity = app
            .world_mut()
            .spawn((
                SceneStableId("hero".to_string()),
                binding,
                Sprite::default(),
            ))
            .id();
        (app, entity)
    }

    fn anim_frame(app: &mut App, millis: u64) {
        use std::time::Duration;
        app.world_mut()
            .get_resource_mut::<Time<Virtual>>()
            .unwrap()
            .advance_by(Duration::from_millis(millis));
        app.world_mut()
            .get_resource_mut::<Time<()>>()
            .unwrap()
            .advance_by(Duration::from_millis(millis));
        app.world_mut().run_schedule(AnimChain);
    }

    fn anim_state(app: &App, entity_key: &str) -> Option<AnimPlaybackState> {
        app.world()
            .resource::<AnimationPlayback>()
            .states
            .get(entity_key)
            .cloned()
    }

    fn hero_rect(app: &App, entity: bevy::prelude::Entity) -> Option<Rect> {
        app.world().get::<Sprite>(entity).unwrap().rect
    }

    // TASK-730 AC1/AC2 (Edit preview end-to-end): hero and enemy
    // share the marker name `step`. Only hero's playback crosses
    // it; only hero's binding fires (translate), the enemy stays
    // put, and hero's crossing is consumed exactly once.
    #[test]
    fn edit_preview_marker_crossing_fires_only_for_owning_actor() {
        use crate::bevy_logic_binding::LogicBinding;
        use crate::logic_evaluator::register_logic_graph;
        use crate::logic_graph::{
            LogicEdge, LogicGraphAsset, LogicNode, LogicNodeRole, NodeId, NodeTypeId, PortId,
        };

        install_test_session();
        let _ = crate::actuator_bus::drain_actuator_outputs();
        register_logic_graph(LogicGraphAsset {
            asset_id: "test/task730/edit-marker".to_string(),
            logical_path: "test/task730/edit-marker".to_string(),
            version: 1,
            nodes: vec![
                LogicNode {
                    node_id: NodeId::new("sensor"),
                    role: LogicNodeRole::Sensor,
                    node_type_id: NodeTypeId::new("sensor.animation_marker"),
                    field_values: serde_json::json!({ "marker": "step" }),
                    controller_id: None,
                },
                LogicNode {
                    node_id: NodeId::new("actuator"),
                    role: LogicNodeRole::Actuator,
                    node_type_id: NodeTypeId::new("actuator.translate"),
                    field_values: serde_json::json!({ "x": 50.0, "y": 60.0 }),
                    controller_id: None,
                },
            ],
            edges: vec![LogicEdge {
                from_node: NodeId::new("sensor"),
                from_port: PortId::new("fired"),
                to_node: NodeId::new("actuator"),
                to_port: PortId::new("trigger"),
            }],
            ..Default::default()
        });

        let mut app = App::new();
        app.init_resource::<Assets<Image>>();
        app.init_resource::<SpriteImageCache>();
        app.init_resource::<SpriteDiagnostics>();
        app.init_resource::<AnimationPlayback>();
        app.init_resource::<PlayMode>();
        app.world_mut().insert_resource(Time::<Virtual>::default());
        app.world_mut().insert_resource(Time::<()>::default());
        app.edit_schedule(AnimChain, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        app.add_systems(
            AnimChain,
            (advance_animation_clips, apply_actuator_outputs_in_preview).chain(),
        );
        app.add_observer(crate::logic_dispatch::mark_bindings_dirty);

        let animated = |key: &str| {
            let mut clip = AnimationClip::regular_grid("walk", "", 16, 16, 1, 0, 2, 100, true);
            clip.markers
                .push(editor_model::animation_clip::AnimationMarker {
                    name: "step".to_string(),
                    elapsed_ms: 120,
                });
            (
                SceneStableId(key.to_string()),
                AnimationBinding {
                    clip_name: "walk".to_string(),
                    auto_play: true,
                    authored_asset: String::new(),
                    authored_image: Handle::default(),
                    authored_color: Color::WHITE,
                    authored_custom_size: None,
                    clips: vec![clip],
                },
                Sprite::default(),
                Transform::default(),
                Velocity::default(),
                LogicBinding {
                    asset_id: "test/task730/edit-marker".to_string(),
                    version: 1,
                    dirty: true,
                    binding_version: 1,
                },
            )
        };
        let hero = app.world_mut().spawn(animated("hero")).id();
        let enemy = app.world_mut().spawn(animated("enemy")).id();
        // Only hero plays; enemy never enters playback, so its
        // `step` sensor must never fire.
        app.world_mut()
            .resource_mut::<AnimationPlayback>()
            .queue(AnimRequest::Start {
                entity: "hero".to_string(),
            });

        for _ in 0..6 {
            anim_frame(&mut app, 100);
        }
        let hero_state = anim_state(&app, "hero").expect("hero playing");
        assert!(
            hero_state.marker_fires >= 1,
            "precondition: hero crossed step, got {hero_state:?}"
        );
        assert_eq!(
            app.world().get::<Transform>(hero).unwrap().translation,
            Vec3::new(50.0, 60.0, 0.0),
            "hero translate fired from its own crossing"
        );
        assert_eq!(
            app.world().get::<Transform>(enemy).unwrap().translation,
            Vec3::ZERO,
            "enemy must not consume hero's same-named crossing"
        );
        assert!(
            app.world()
                .resource::<AnimationPlayback>()
                .pending_markers_for("enemy")
                .is_empty()
        );
    }

    #[test]
    fn two_worlds_same_thread_keep_animation_requests_and_playback_independent() {
        // AC1: two apps/worlds live on this one test thread. Requests
        // queued in world A must never start, pause, seek or mark
        // playback in world B, and vice versa (poster, pause, seek
        // and marker semantics preserved per world).
        let frame0 = Some(Rect::new(0.0, 0.0, 16.0, 16.0));
        let (mut app_a, ent_a) = anim_test_app();
        let (mut app_b, ent_b) = anim_test_app();

        // Both worlds poster frame 0 with no live state.
        anim_frame(&mut app_a, 16);
        anim_frame(&mut app_b, 16);
        assert!(anim_state(&app_a, "hero").is_none());
        assert!(anim_state(&app_b, "hero").is_none());
        assert_eq!(hero_rect(&app_a, ent_a), frame0, "world A poster");
        assert_eq!(hero_rect(&app_b, ent_b), frame0, "world B poster");

        // Start only in A: A plays (marker crossed at 120ms), B untouched.
        app_a
            .world_mut()
            .resource_mut::<AnimationPlayback>()
            .queue(AnimRequest::Start {
                entity: "hero".to_string(),
            });
        anim_frame(&mut app_a, 150);
        let a = anim_state(&app_a, "hero").expect("world A playing");
        assert!(a.playing);
        assert!(
            (149.0..=151.0).contains(&a.elapsed_ms),
            "A elapsed {}",
            a.elapsed_ms
        );
        assert_eq!(a.frame_index, Some(1));
        assert_eq!(a.marker_fires, 1, "A crossed the 120ms marker");
        assert_eq!(a.last_marker.as_deref(), Some("step"));
        anim_frame(&mut app_b, 150);
        assert!(
            anim_state(&app_b, "hero").is_none(),
            "world B must not inherit world A's Start request or state"
        );
        assert_eq!(hero_rect(&app_b, ent_b), frame0, "world B still posters");

        // Pause only in A: A's clock freezes, B starts independently.
        let a_elapsed = a.elapsed_ms;
        app_a
            .world_mut()
            .resource_mut::<AnimationPlayback>()
            .queue(AnimRequest::Pause {
                entity: "hero".to_string(),
            });
        anim_frame(&mut app_a, 500);
        let a = anim_state(&app_a, "hero").expect("world A paused state kept");
        assert!(!a.playing);
        assert_eq!(a.elapsed_ms, a_elapsed, "paused clock frozen");

        app_b
            .world_mut()
            .resource_mut::<AnimationPlayback>()
            .queue(AnimRequest::Start {
                entity: "hero".to_string(),
            });
        anim_frame(&mut app_b, 250);
        let b = anim_state(&app_b, "hero").expect("world B playing");
        assert!(b.playing);
        assert!(
            (249.0..=251.0).contains(&b.elapsed_ms),
            "B elapsed {}",
            b.elapsed_ms
        );
        assert_eq!(b.marker_fires, 1);
        assert_eq!(
            anim_state(&app_a, "hero").unwrap().elapsed_ms,
            a_elapsed,
            "world B playback must not advance world A"
        );

        // Seek only in B: B teleports (no marker fire for the jump), A frozen.
        app_b
            .world_mut()
            .resource_mut::<AnimationPlayback>()
            .queue(AnimRequest::Seek {
                entity: "hero".to_string(),
                elapsed_ms: 30.0,
            });
        anim_frame(&mut app_b, 0);
        let b = anim_state(&app_b, "hero").expect("world B seeked");
        assert_eq!(b.elapsed_ms, 30.0);
        assert_eq!(b.frame_index, Some(0));
        assert_eq!(b.marker_fires, 1, "seek jump does not fire markers");
        assert_eq!(anim_state(&app_a, "hero").unwrap().elapsed_ms, a_elapsed);

        // Resume only in A: A advances again, B's clock stays put.
        app_a
            .world_mut()
            .resource_mut::<AnimationPlayback>()
            .queue(AnimRequest::Resume {
                entity: "hero".to_string(),
            });
        anim_frame(&mut app_a, 60);
        let a = anim_state(&app_a, "hero").expect("world A resumed");
        assert!(a.playing);
        assert!(
            (a_elapsed + 59.0..=a_elapsed + 61.0).contains(&a.elapsed_ms),
            "A resumed from frozen clock: {} vs {a_elapsed}",
            a.elapsed_ms
        );
        assert_eq!(anim_state(&app_b, "hero").unwrap().elapsed_ms, 30.0);

        // Stop only in B: B drops to the frame-0 poster, A keeps playing.
        app_b
            .world_mut()
            .resource_mut::<AnimationPlayback>()
            .queue(AnimRequest::Stop {
                entity: "hero".to_string(),
            });
        anim_frame(&mut app_b, 16);
        assert!(anim_state(&app_b, "hero").is_none(), "world B stopped");
        assert_eq!(hero_rect(&app_b, ent_b), frame0, "world B back to poster");
        assert!(
            anim_state(&app_a, "hero").unwrap().playing,
            "world A unaffected by world B's Stop"
        );
    }

    #[test]
    fn bridge_controls_stage_into_session_and_probe_reads_published_state() {
        // AC2/AC3: the free WASM controls stage into the installed
        // session (no thread-local queue), the owning world drains
        // them into its resource, and `get_animation_state` serves
        // the published snapshot with the unchanged JSON shape.
        install_test_session();
        let (mut app, _entity) = anim_test_app();

        start_animation_clip("hero");
        let staged = crate::ports_bridge::with_runtime_mut(|sess| {
            sess.preview_inspector_mut()
                .pending_animation_requests
                .len()
        })
        .expect("session installed");
        assert_eq!(staged, 1, "bridge control staged exactly one request");

        anim_frame(&mut app, 150);
        let staged = crate::ports_bridge::with_runtime_mut(|sess| {
            sess.preview_inspector_mut()
                .pending_animation_requests
                .len()
        })
        .expect("session installed");
        assert_eq!(staged, 0, "world drained the bridge staging");

        let probe: serde_json::Value = serde_json::from_str(&get_animation_state("hero")).unwrap();
        assert_eq!(probe["entity"], "hero");
        assert_eq!(probe["clip"], "walk");
        assert_eq!(probe["playing"], true);
        assert_eq!(probe["finished"], false);
        assert_eq!(probe["frame_index"], 1);
        assert_eq!(probe["marker_fires"], 1);
        assert_eq!(probe["last_marker"], "step");

        let idle: serde_json::Value = serde_json::from_str(&get_animation_state("ghost")).unwrap();
        assert_eq!(idle["clip"], serde_json::Value::Null);
        assert_eq!(idle["playing"], false);
        assert_eq!(idle["marker_fires"], 0);

        // Pause via the bridge freezes the published state too.
        let frozen = anim_state(&app, "hero").unwrap().elapsed_ms;
        pause_animation_clip("hero");
        anim_frame(&mut app, 300);
        let probe: serde_json::Value = serde_json::from_str(&get_animation_state("hero")).unwrap();
        assert_eq!(probe["playing"], false);
        assert_eq!(
            probe["elapsed_ms"].as_f64().unwrap(),
            frozen,
            "bridge pause froze the clock"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// TASK-59 unit tests: clip binding parse + atlas rect conversion
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod animation_clip_tests {
    use super::*;

    // TASK-730 AC2: crossings are identified by actor/clip/marker/
    // sequence inside one world's resource; taking one actor's
    // crossings never touches another actor's, returning restores
    // FIFO order, and clear/forget drop only their scope.
    #[test]
    fn pending_markers_are_owner_scoped_and_ordered() {
        let mut playback = AnimationPlayback::default();
        playback.queue_marker_crossing("actor-a", "walk", "step");
        playback.queue_marker_crossing("actor-b", "walk", "step");
        playback.queue_marker_crossing("actor-a", "run", "land");

        let mine = playback.take_pending_markers_for("actor-a");
        assert_eq!(mine.len(), 2);
        assert_eq!(mine[0].clip_name, "walk");
        assert_eq!(mine[0].marker_name, "step");
        assert_eq!(mine[0].sequence, 0);
        assert_eq!(mine[1].clip_name, "run");
        assert_eq!(mine[1].marker_name, "land");
        assert_eq!(mine[1].sequence, 2);
        // actor-b's same-named crossing was not taken.
        let theirs = playback.pending_markers_for("actor-b");
        assert_eq!(theirs.len(), 1);
        assert_eq!(theirs[0].sequence, 1);
        assert!(playback.pending_markers_for("actor-a").is_empty());

        // Returning unconsumed crossings restores sequence order;
        // a consumed one (simulated by dropping it) stays gone.
        playback.return_pending_markers(mine[1..].to_vec());
        let queued = playback.pending_markers_for("actor-a");
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].marker_name, "land");

        // forget_states drops only the forgotten actor's crossings.
        playback.forget_states(&["actor-b".to_string()]);
        assert!(playback.pending_markers_for("actor-b").is_empty());
        assert_eq!(playback.pending_markers_for("actor-a").len(), 1);

        // clear drops the whole world's queue (restart).
        playback.clear_pending_markers();
        assert!(playback.pending_markers_for("actor-a").is_empty());
    }

    // TASK-730 AC2: two worlds on one thread with similar stable
    // ids never share crossings — each resource is its own queue.
    #[test]
    fn pending_markers_do_not_cross_worlds() {
        let mut world_a = AnimationPlayback::default();
        let mut world_b = AnimationPlayback::default();
        world_a.queue_marker_crossing("hero", "walk", "step");
        assert_eq!(world_b.pending_markers_for("hero").len(), 0);
        assert!(world_b.take_pending_markers_for("hero").is_empty());
        let taken = world_a.take_pending_markers_for("hero");
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].entity_key, "hero");
        assert_eq!(taken[0].sequence, 0);
    }

    #[test]
    fn parse_binding_defaults_auto_play_true() {
        let values = serde_json::json!({ "asset": "a.png", "clip": "walk" });
        assert_eq!(
            parse_sprite_clip_binding(&values),
            Some(("walk".to_string(), true))
        );
        let values = serde_json::json!({ "clip": "idle", "clip_auto_play": false });
        assert_eq!(
            parse_sprite_clip_binding(&values),
            Some(("idle".to_string(), false))
        );
    }

    #[test]
    fn parse_binding_rejects_missing_or_empty_clip() {
        assert_eq!(parse_sprite_clip_binding(&serde_json::json!({})), None);
        assert_eq!(
            parse_sprite_clip_binding(&serde_json::json!({ "clip": "  " })),
            None
        );
        assert_eq!(
            parse_sprite_clip_binding(&serde_json::json!({ "clip": 7 })),
            None
        );
    }

    #[test]
    fn atlas_rect_converts_without_flip() {
        let rect = atlas_rect_to_bevy(AtlasRect {
            x: 64,
            y: 32,
            w: 16,
            h: 8,
        });
        assert_eq!(rect.min, Vec2::new(64.0, 32.0));
        assert_eq!(rect.max, Vec2::new(80.0, 40.0));
    }

    #[test]
    fn binding_requires_defined_clip_and_captures_authored() {
        let authored = Sprite {
            color: Color::srgb(0.25, 0.5, 0.75),
            custom_size: Some(Vec2::splat(100.0)),
            ..default()
        };
        let values = serde_json::json!({ "asset": "atlas.png", "clip": "walk" });
        let clips = vec![AnimationClip::regular_grid(
            "walk",
            "atlas.png",
            64,
            64,
            3,
            0,
            3,
            200,
            true,
        )];

        let binding = build_animation_binding(&values, &authored, &clips, "entity e1")
            .expect("defined clip binds");
        assert_eq!(binding.clip_name, "walk");
        assert!(binding.auto_play);
        assert_eq!(binding.authored_asset, "atlas.png");
        assert_eq!(binding.authored_color, authored.color);
        assert_eq!(binding.authored_custom_size, authored.custom_size);

        let missing = serde_json::json!({ "asset": "atlas.png", "clip": "nope" });
        assert!(
            build_animation_binding(&missing, &authored, &clips, "entity e1").is_none(),
            "undefined clip name never binds"
        );
    }

    #[test]
    fn restore_returns_authored_sprite() {
        // TASK-169: authored restore survives only as the NO-POSTER
        // fallback — `clip_auto_play=false` bindings (and vanished clip
        // definitions). An auto-play binding never takes it in Edit:
        // after Stop or Play exit the gate keeps the frame-0 poster (see
        // `poster_gate_depends_only_on_auto_play`).
        let clips = vec![AnimationClip::regular_grid(
            "walk",
            "atlas.png",
            64,
            64,
            3,
            0,
            3,
            200,
            true,
        )];
        let authored = Sprite {
            color: Color::srgb(0.25, 0.5, 0.75),
            custom_size: Some(Vec2::splat(100.0)),
            ..default()
        };
        let values = serde_json::json!({ "asset": "atlas.png", "clip": "walk" });
        let binding =
            build_animation_binding(&values, &authored, &clips, "entity e1").expect("binds");

        let mut sprite = authored.clone();
        sprite.rect = Some(atlas_rect_to_bevy(clips[0].frames[1]));
        sprite.custom_size = None;
        sprite.color = Color::WHITE;
        restore_authored_sprite(&mut sprite, &binding);
        assert_eq!(sprite.rect, None);
        assert_eq!(sprite.color, authored.color);
        assert_eq!(sprite.custom_size, authored.custom_size);
        assert_eq!(sprite.image, authored.image);

        // The fallback is gated on auto_play=false: this binding
        // (auto_play defaults true) posters instead of restoring.
        assert!(
            should_show_clip_poster(&binding),
            "auto-play binding posters; authored restore is not its Edit path"
        );
        let mut no_auto = binding.clone();
        no_auto.auto_play = false;
        assert!(
            !should_show_clip_poster(&no_auto),
            "auto_play=false takes the authored-restore path above"
        );
    }

    #[test]
    fn poster_applies_first_clip_frame_at_spawn() {
        // TASK-150: the sprite handed to the world at spawn must already
        // carry frame 0's rect (never the whole sheet), with the atlas
        // image resolved through the cache.
        let clips = vec![AnimationClip::regular_grid(
            "walk",
            "atlas.png",
            64,
            64,
            3,
            0,
            3,
            200,
            true,
        )];
        let authored = Sprite {
            custom_size: Some(Vec2::splat(100.0)),
            ..default()
        };
        let values = serde_json::json!({ "asset": "atlas.png", "clip": "walk" });
        let binding =
            build_animation_binding(&values, &authored, &clips, "entity e1").expect("binds");

        let mut images = Assets::<Image>::default();
        let mut cache = SpriteImageCache::default();
        let atlas_handle = images.add(Image::default());
        cache
            .handles
            .insert("atlas.png".to_string(), atlas_handle.clone());

        let mut sprite = authored.clone();
        assert_eq!(sprite.rect, None, "authored sprite starts as full sheet");
        let mut diagnostics = SpriteDiagnostics::default();
        apply_clip_poster_frame(
            &mut sprite,
            &binding,
            &mut images,
            &mut cache,
            &mut diagnostics,
            "entity e1",
        );
        assert_eq!(
            sprite.rect,
            Some(atlas_rect_to_bevy(clips[0].frames[0])),
            "spawn poster is clip frame 0, not the whole sheet"
        );
        assert_eq!(
            sprite.image, atlas_handle,
            "poster swaps in the atlas image"
        );
        assert_eq!(
            sprite.custom_size, None,
            "poster renders at natural frame size"
        );
    }

    #[test]
    fn poster_gate_depends_only_on_auto_play() {
        // TASK-169 (refines TASK-150/TASK-59 AC2 for bound entities): the
        // poster gate depends ONLY on the binding. Stop
        // (`AnimRequest::Stop` / `stop_animation_clip`) and Play exit
        // merely drop the playback state, so the Edit no-state path
        // re-applies frame 0 for every auto-play binding — there is no
        // stopped registry left to turn the poster off. Conversely
        // `clip_auto_play=false` never posters (authored sprite, as in
        // Play's still), and no binding at all (no clip) never reaches
        // the poster path (see `poster_unknown_clip_leaves_sprite_untouched`
        // for the undefined-clip remainder).
        let clips = vec![AnimationClip::regular_grid(
            "walk",
            "atlas.png",
            64,
            64,
            3,
            0,
            3,
            200,
            true,
        )];
        let authored = Sprite::default();
        let values = serde_json::json!({ "asset": "atlas.png", "clip": "walk" });
        let binding =
            build_animation_binding(&values, &authored, &clips, "entity e1").expect("binds");
        assert!(binding.auto_play, "auto-play defaults true when parsing");
        assert!(
            should_show_clip_poster(&binding),
            "auto-play binding posters at spawn, after Stop, and after Play exit"
        );

        let mut no_auto = binding.clone();
        no_auto.auto_play = false;
        assert!(
            !should_show_clip_poster(&no_auto),
            "clip_auto_play=false never posters"
        );

        // Same rule through the authored JSON path (`clip_auto_play: false`).
        let off_values =
            serde_json::json!({ "asset": "atlas.png", "clip": "walk", "clip_auto_play": false });
        let off_binding =
            build_animation_binding(&off_values, &authored, &clips, "entity e1").expect("binds");
        assert!(!off_binding.auto_play);
        assert!(
            !should_show_clip_poster(&off_binding),
            "authored clip_auto_play=false keeps the authored sprite"
        );
    }

    #[test]
    fn poster_unknown_clip_leaves_sprite_untouched() {
        // A binding whose clip vanished from the spawn snapshot must not
        // rect the sprite into a bogus frame.
        let binding = AnimationBinding {
            clip_name: "ghost".to_string(),
            auto_play: true,
            authored_asset: "atlas.png".to_string(),
            authored_image: Handle::default(),
            authored_color: Color::WHITE,
            authored_custom_size: Some(Vec2::splat(100.0)),
            clips: vec![],
        };
        let mut sprite = Sprite {
            custom_size: Some(Vec2::splat(100.0)),
            ..default()
        };
        let mut images = Assets::<Image>::default();
        let mut cache = SpriteImageCache::default();
        let mut diagnostics = SpriteDiagnostics::default();
        apply_clip_poster_frame(
            &mut sprite,
            &binding,
            &mut images,
            &mut cache,
            &mut diagnostics,
            "entity e1",
        );
        assert_eq!(sprite.rect, None);
        assert_eq!(sprite.custom_size, Some(Vec2::splat(100.0)));
    }

    #[test]
    fn update_preview_metrics_on_publishes_fps_preserving_rebuild_and_warnings() {
        // TASK-153 regression: the fps publication must land on the held
        // session state (the copy the HUD reads), not be lost to a fallback,
        // and must preserve rebuild_count/warnings from rebuild time.
        let mut state = editor_model::PreviewInspectorState::default();
        state.metrics = serde_json::to_value(crate::preview_inspector::PreviewMetrics {
            fps: 0.0,
            frame_time_ms: 0.0,
            rebuild_count: 7,
            warnings: vec!["Sprite2D asset 'ghost.png' could not be loaded".to_string()],
            match_outcome: "playing".to_string(),
            match_score: 0,
            match_total_pickups: 0,
            match_outcome_tick: None,
        })
        .unwrap();

        update_preview_metrics_on(&mut state, 59.5, 16.8);

        let got: crate::preview_inspector::PreviewMetrics =
            serde_json::from_value(state.metrics.clone()).unwrap();
        assert_eq!(got.fps, 59.5);
        assert_eq!(got.frame_time_ms, 16.8);
        assert_eq!(got.rebuild_count, 7);
        assert_eq!(got.warnings.len(), 1);
        assert!(got.warnings[0].contains("ghost.png"));
    }

    #[test]
    fn update_preview_metrics_on_defaults_when_state_empty() {
        let mut state = editor_model::PreviewInspectorState::default();
        update_preview_metrics_on(&mut state, 120.0, 8.3);
        let got: crate::preview_inspector::PreviewMetrics =
            serde_json::from_value(state.metrics.clone()).unwrap();
        assert_eq!(got.fps, 120.0);
        assert_eq!(got.frame_time_ms, 8.3);
        assert_eq!(got.rebuild_count, 0);
        assert!(got.warnings.is_empty());
    }
    // TASK-147: integrator step — gravity, swept floor landing, and
    // the walking-off-an-edge pit rule for the virtual floor.
    #[test]
    fn integrate_step_lands_and_rests_on_floor_top() {
        let floors = [FloorRect {
            left: -448.0,
            right: 448.0,
            top: -224.0,
        }];
        let half = Vec2::new(24.0, 24.0);
        // Feet 1 px above the floor top (-224), at rest.
        let mut pos = Vec3::new(-260.0, -199.0, 0.0);
        let mut vel = Velocity {
            grounded: true,
            ..Default::default()
        };
        for _ in 0..30 {
            integrate_step(&mut pos, &mut vel, half, 1.0 / 60.0, &floors, Some(-224.0));
        }
        assert_eq!(pos.y, -200.0, "center rests half-height above top -224");
        assert_eq!(vel.linvel.y, 0.0);
        assert!(vel.grounded);
    }

    #[test]
    fn integrate_step_jump_rises_then_falls_back() {
        let floors = [FloorRect {
            left: -448.0,
            right: 448.0,
            top: -224.0,
        }];
        let half = Vec2::new(24.0, 24.0);
        let mut pos = Vec3::new(0.0, -200.0, 0.0);
        let mut vel = Velocity {
            linvel: Vec2::new(0.0, 650.0),
            grounded: false,
        };
        let start_y = pos.y;
        let mut apex = start_y;
        // ~2 s of airtime at 60 Hz is far more than the jump needs.
        for _ in 0..120 {
            integrate_step(&mut pos, &mut vel, half, 1.0 / 60.0, &floors, Some(-224.0));
            apex = apex.max(pos.y);
        }
        assert!(
            apex > start_y + 100.0,
            "jump rose to {apex}, start {start_y}"
        );
        assert_eq!(pos.y, start_y, "jump lands back on the floor");
        assert!(vel.grounded);
        assert_eq!(vel.linvel.y, 0.0);
    }

    // TASK-555 [LUMI-01]: numeric characterization of the Play
    // logic-graph jump arc at the integrator's native 60 Hz — rest,
    // ascent (650 px/s impulse, the TASK-147 scale for force 1.0),
    // apex, floor landing, and a second leap after landing. The
    // grounded gate that decides whether a fresh impulse may apply
    // lives in `actuator_bus::apply_single_output` ("impulse" arm);
    // this test pins the `grounded` signal that gate reads, frame by
    // frame, plus the arc numbers GAME-09 asks both routes to share.
    #[test]
    fn task555_play_jump_arc_numbers_at_60hz() {
        let floors = [FloorRect {
            left: -448.0,
            right: 448.0,
            top: -224.0,
        }];
        let half = Vec2::new(24.0, 24.0);
        let rest_y = -200.0;
        let mut pos = Vec3::new(0.0, rest_y, 0.0);
        let mut vel = Velocity {
            grounded: true,
            ..Default::default()
        };

        // Rest: gravity settles the entity on the floor top.
        for _ in 0..5 {
            integrate_step(&mut pos, &mut vel, half, 1.0 / 60.0, &floors, Some(-224.0));
        }
        assert_eq!(pos.y, rest_y);
        assert!(vel.grounded);

        // Leap 1: impulse the actuator applies for force 1.0 while
        // grounded (650 px/s). Record apex rise + frame indices.
        vel.linvel.y += 650.0;
        let mut apex = rest_y;
        let mut apex_frame = 0usize;
        let mut land_frame: Option<usize> = None;
        for frame in 1..=120 {
            integrate_step(&mut pos, &mut vel, half, 1.0 / 60.0, &floors, Some(-224.0));
            if pos.y > apex {
                apex = pos.y;
                apex_frame = frame;
            }
            if frame > 1 && vel.grounded {
                land_frame = Some(frame);
                break;
            }
            if frame == apex_frame {
                assert!(!vel.grounded, "airborne at the apex frame");
            }
        }
        let rise = apex - rest_y;
        let land = land_frame.expect("leap lands within 120 frames");
        eprintln!(
            "TASK-555 play arc: rise={rise:.1}px apex_frame={apex_frame} land_frame={land}"
        );
        // Continuous-time rise is v^2/2g = 150.9 px; semi-implicit
        // Euler at 60 Hz lands slightly below. Bounds pin the arc
        // without pretending bit-exactness across dt choices.
        assert!(
            (130.0..=165.0).contains(&rise),
            "apex rise {rise} px within [130,165] (continuous 150.9)"
        );
        assert!(
            (45..=70).contains(&land),
            "airtime {land} frames within [45,70] (continuous ~56)"
        );
        assert_eq!(pos.y, rest_y, "lands back on the floor top");
        assert_eq!(vel.linvel.y, 0.0);
        assert!(vel.grounded, "grounded again: a second leap may apply");

        // Leap 2 after landing: same impulse, same arc.
        vel.linvel.y += 650.0;
        let mut apex2 = rest_y;
        for _ in 0..120 {
            integrate_step(&mut pos, &mut vel, half, 1.0 / 60.0, &floors, Some(-224.0));
            apex2 = apex2.max(pos.y);
        }
        assert_eq!(pos.y, rest_y, "second leap lands too");
        assert!(
            (apex2 - rest_y - rise).abs() < 1.0,
            "second leap apex matches the first ({} vs {rise})",
            apex2 - rest_y
        );
        assert!(vel.grounded);
    }

    #[test]
    fn integrate_step_walking_off_edge_falls_instead_of_virtual_floor() {
        let floors = [FloorRect {
            left: -100.0,
            right: 100.0,
            top: -224.0,
        }];
        let half = Vec2::new(24.0, 24.0);
        // Standing on the floor top at its right edge, moving right.
        let mut pos = Vec3::new(110.0, -200.0, 0.0);
        let mut vel = Velocity {
            linvel: Vec2::new(220.0, 0.0),
            grounded: true,
        };
        for _ in 0..30 {
            integrate_step(&mut pos, &mut vel, half, 1.0 / 60.0, &floors, Some(-224.0));
        }
        assert!(
            pos.y < -200.0,
            "past the edge the entity falls (pit), y={}",
            pos.y
        );
        assert!(!vel.grounded);
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// TASK-252: semantic-canvas trajectory markers spawn in the preview world
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod semantic_canvas_spawn_tests {
    use super::*;

    #[derive(Resource)]
    struct CanvasDoc(SceneDocument);

    fn spawn_canvas_doc_system(
        mut commands: Commands,
        mut images: ResMut<Assets<Image>>,
        doc: Res<CanvasDoc>,
    ) {
        let mut cache = SpriteImageCache::default();
        let mut diagnostics = SpriteDiagnostics::default();
        for (i, entity) in doc.0.entities.iter().enumerate() {
            spawn_entity(
                &mut commands,
                entity,
                sprite_depth(i, doc.0.entities.len()),
                &mut images,
                &mut cache,
                &mut diagnostics,
                None,
                None,
                &[],
            );
        }
    }

    /// After a canvas trajectory changeset is approved (real
    /// processor apply), the preview spawn path materializes one
    /// Bevy entity per waypoint at the drawn *world* positions,
    /// each with the colour-quad Sprite the asset-less marker
    /// components describe. Headless: no window/GPU — transform +
    /// sprite presence is the witness (same boundary as the rig
    /// runtime tests).
    #[test]
    fn semantic_canvas_trajectory_markers_spawn_in_preview_world() {
        use editor_model::semantic_canvas::{
            ScreenPoint, SemanticTrajectory, ViewportTransform, trajectory_change_set,
        };
        use editor_model::semantic_selection::ResolutionContext;

        let mut doc = SceneDocument::default();
        doc.entities.push(Entity {
            id: StableId::new("platform"),
            local_id: crate::document::LocalId::new("platform"),
            name: "Platform".to_string(),
            parent: None,
            components: vec![
                ComponentInstance {
                    type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
                    values: serde_json::json!({"translation": {"x": 40.0, "y": -110.0}, "rotation": 0.0, "scale": {"x": 4.0, "y": 1.0}}),
                },
                ComponentInstance {
                    type_id: crate::schema::ComponentTypeId::new("editor.Sprite2D"),
                    values: serde_json::json!({"asset": "", "color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}}),
                },
            ],
            extension_data: Default::default(),
        });

        let vp = ViewportTransform::new(0.0, 0.0, 800.0, 600.0, 0.0, 0.0, 1.0).unwrap();
        let stroke = [
            editor_model::document::Vec2::new(40.0, -110.0),
            editor_model::document::Vec2::new(120.0, -60.0),
            editor_model::document::Vec2::new(200.0, -110.0),
        ]
        .iter()
        .map(|w| vp.world_to_screen(*w).unwrap())
        .collect::<Vec<ScreenPoint>>();
        let trajectory =
            SemanticTrajectory::from_screen_stroke(&doc, &vp, StableId::new("platform"), &stroke)
                .expect("trajectory");
        let cs = trajectory_change_set(&doc, &trajectory, "cs-canvas-spawn", "wp_platform", 42)
            .expect("changeset");
        editor_model::pending_change_set::apply_change_set(
            &mut doc,
            &cs,
            &ResolutionContext::default(),
            &crate::operation_log::ProcessorApply,
        )
        .expect("atomic apply through the production processor");
        assert_eq!(doc.entities.len(), 4, "platform + 3 markers");

        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(bevy::transform::TransformPlugin);
        app.insert_resource(Assets::<Image>::default());
        app.world_mut().insert_resource(CanvasDoc(doc));
        app.add_systems(Startup, spawn_canvas_doc_system);
        app.update();

        let mut spawned: Vec<(f32, f32)> = Vec::new();
        let mut query = app
            .world_mut()
            .query::<(&Transform, &Sprite, &SceneEntity)>();
        for (transform, sprite, _) in query.iter(app.world()) {
            assert_eq!(
                sprite.custom_size,
                Some(Vec2::splat(100.0)),
                "asset-less marker renders as the 100x100 colour quad"
            );
            spawned.push((transform.translation.x, transform.translation.y));
        }
        spawned.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
        // Platform + 3 markers; waypoint 0 coincides with the
        // platform position by construction of this fixture.
        assert_eq!(
            spawned,
            vec![
                (40.0, -110.0),
                (40.0, -110.0),
                (120.0, -60.0),
                (200.0, -110.0)
            ]
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// TASK-571: Play-enter match reset + outcome surface + Stop respawn
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod play_match_surface_tests {
    use super::*;
    use gameplay_runtime::{
        EnemyDirection, EnemyPatrol, Goal, MatchOutcome, MatchState, Pickup, PlayerController,
        TickInput, apply_tick_input, set_manual_clock,
    };
    use std::time::Duration;

    fn install_test_session() {
        use std::sync::{Arc, Mutex};
        let session = editor_application::EditorSession::new(
            Arc::new(editor_application::InMemoryProjectStore::new()),
            Arc::new(editor_model::time::FakeClock::new()),
        );
        let arc: Arc<Mutex<dyn editor_model::EditorSessionPort>> = Arc::new(Mutex::new(session));
        editor_model::ports::install_composition_root(
            editor_model::ports::CompositionRoot::new().with_editor_session(arc),
        );
    }

    fn flat_app() -> (App, bevy::prelude::Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(bevy::input::InputPlugin);
        app.world_mut().insert_resource(PlayMode::Edit);
        app.world_mut()
            .insert_resource(TransformSnapshot::default());
        app.add_systems(Update, process_play_mode_request);
        add_preview_gameplay_systems(&mut app);
        app.edit_schedule(Update, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        app.update(); // warm-up on the empty world
        let world = app.world_mut();
        let player = world
            .spawn((
                SceneEntity,
                Name::new("Player"),
                Transform::from_translation(Vec3::new(-200.0, 0.0, 0.0)),
                PlayerController::default(),
            ))
            .id();
        for x in [-100.0f32, 0.0, 100.0] {
            world.spawn((
                SceneEntity,
                Name::new("Pickup"),
                Transform::from_translation(Vec3::new(x, 0.0, 0.0)),
                Pickup,
            ));
        }
        world.spawn((
            SceneEntity,
            Name::new("Goal"),
            Transform::from_translation(Vec3::new(200.0, 0.0, 0.0)),
            Goal,
        ));
        (app, player)
    }

    fn frame(app: &mut App) {
        let dt = Duration::from_secs_f32(gameplay_runtime::DEFAULT_TICK_DT_SECS);
        apply_tick_input(app.world_mut(), &TickInput::NONE);
        set_manual_clock(app.world_mut(), dt);
        app.update();
    }

    fn teleport(app: &mut App, entity: bevy::prelude::Entity, x: f32) {
        app.world_mut()
            .get_mut::<Transform>(entity)
            .unwrap()
            .translation = Vec3::new(x, 0.0, 0.0);
    }

    fn request(req: PlayModeRequest) {
        PLAY_MODE_REQUEST_FALLBACK.with(|r| *r.borrow_mut() = Some(req));
    }

    fn fallback_request() -> Option<PlayModeRequest> {
        PLAY_MODE_REQUEST_FALLBACK.with(|r| (*r.borrow()).clone())
    }

    fn metrics_json() -> serde_json::Value {
        serde_json::to_value(crate::preview_inspector::get_metrics()).unwrap()
    }

    /// Characterization (TASK-557 inference, made executable): entering
    /// Play in the preview must reset the match (total_pickups captured,
    /// score/outcome zeroed), the win latch must fire on the goal after
    /// collecting every pickup, the outcome must reach the preview
    /// metrics the HUD reads, the FALLBACK Enter request must be
    /// consumed (not re-snapshotting live positions every frame), and
    /// Stop must restore the player to spawn and dirty the preview
    /// world so the Edit rebuild respawns despawned pickups.
    #[test]
    fn play_enter_resets_match_win_latches_and_stop_restores_spawn() {
        install_test_session();
        let (mut app, player) = flat_app();

        request(PlayModeRequest::Enter);
        frame(&mut app);
        frame(&mut app);

        assert!(
            matches!(*app.world().resource::<PlayMode>(), PlayMode::Playing),
            "Enter engages Play mode"
        );
        assert!(
            fallback_request().is_none(),
            "consumed Enter request leaves the FALLBACK bus"
        );
        let state = app.world().resource::<MatchState>();
        assert_eq!(
            state.total_pickups, 3,
            "Play enter captures the 3 authored pickups (reset_match_state)"
        );
        assert_eq!(state.score, 0);
        assert_eq!(state.outcome, MatchOutcome::Playing);
        let m = metrics_json();
        assert_eq!(m["match_outcome"], "playing", "HUD sees playing: {m}");
        assert_eq!(m["match_total_pickups"], 3, "HUD sees total: {m}");
        assert_eq!(m["match_score"], 0, "HUD sees score: {m}");

        // Collect the three seeds, then touch the goal: win latches.
        for x in [-100.0f32, 0.0, 100.0] {
            teleport(&mut app, player, x);
            // Two frames (TASK-611: the shared chain flushes the
            // despawn before match evaluation on the collection
            // frame itself — see
            // `pickup_score_settles_on_the_collection_frame`).
            frame(&mut app);
            frame(&mut app);
        }
        assert_eq!(
            app.world().resource::<MatchState>().score,
            3,
            "score counts collected seeds"
        );
        teleport(&mut app, player, 200.0);
        frame(&mut app);
        frame(&mut app);
        assert_eq!(
            app.world().resource::<MatchState>().outcome,
            MatchOutcome::Win,
            "goal contact at 3/3 latches Win in the preview"
        );
        assert_eq!(
            metrics_json()["match_outcome"],
            "win",
            "HUD surface publishes the win outcome"
        );

        // Stop: player back at spawn, preview dirtied for Edit rebuild.
        request(PlayModeRequest::Exit);
        frame(&mut app);
        frame(&mut app);
        assert!(
            matches!(*app.world().resource::<PlayMode>(), PlayMode::Edit),
            "Exit returns to Edit mode"
        );
        let restored = app.world().get::<Transform>(player).unwrap().translation;
        assert_eq!(
            restored,
            Vec3::new(-200.0, 0.0, 0.0),
            "Stop restores the spawn transform (snapshot not overwritten by live Play positions)"
        );
        assert!(
            crate::scene_session::is_dirty(),
            "Stop dirties the preview world so the Edit rebuild respawns collected pickups"
        );
    }

    /// TASK-611 (AC1): collection and score settle on the SAME
    /// frame — the preview chain orders pickup collection before
    /// match evaluation with a command flush between them, so
    /// the marker never lags one frame behind the pickup. Before
    /// the shared chain the tuple had no pickup→match edge and
    /// the score settled one frame late (see the two-frame
    /// tolerance in `play_enter_resets_match_win_latches...`).
    #[test]
    fn pickup_score_settles_on_the_collection_frame() {
        install_test_session();
        // Default (pooled) executor on purpose: the single-threaded
        // executor flushes deferred commands between every system
        // and masks the missing pickup→match ordering edge. The
        // pooled executor only flushes on ordering dependencies,
        // so without the edge the score reads the pre-despawn
        // pickup count for one frame.
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(bevy::input::InputPlugin);
        app.world_mut().insert_resource(PlayMode::Playing);
        app.world_mut()
            .insert_resource(TransformSnapshot::default());
        app.add_systems(Update, process_play_mode_request);
        add_preview_gameplay_systems(&mut app);
        app.update();
        let world = app.world_mut();
        let player = world
            .spawn((
                SceneEntity,
                Name::new("Player"),
                Transform::from_translation(Vec3::new(-200.0, 0.0, 0.0)),
                PlayerController::default(),
            ))
            .id();
        world.spawn((
            SceneEntity,
            Name::new("Pickup"),
            Transform::from_translation(Vec3::new(-100.0, 0.0, 0.0)),
            Pickup,
        ));
        reset_match_state(world);
        teleport(&mut app, player, -100.0);
        frame(&mut app);
        assert_eq!(
            app.world().resource::<MatchState>().score,
            1,
            "recogida antes de evaluación del marcador, mismo frame"
        );
    }

    /// TASK-611 (AC1): `MatchState.tick` counts declared physics
    /// ticks, not draw frames. Twelve 1/60 draws with RIGHT held
    /// (two 0.1 s ticks) advance the player 40 units and the
    /// tick counter by exactly 2 — frame number is never
    /// equated with physical time.
    #[test]
    fn match_tick_counts_physics_ticks_not_draw_frames() {
        install_test_session();
        let (mut app, player) = flat_app();
        request(PlayModeRequest::Enter);
        frame(&mut app);
        frame(&mut app);
        let ticks_before = app.world().resource::<MatchState>().tick;
        let draw = Duration::from_secs_f32(1.0 / 60.0);
        for _ in 0..12 {
            apply_tick_input(app.world_mut(), &TickInput::RIGHT);
            set_manual_clock(app.world_mut(), draw);
            app.update();
        }
        let x = app.world().get::<Transform>(player).unwrap().translation.x;
        assert!(
            (x - -160.0).abs() < 0.01,
            "12 draws at RIGHT = 2 physics ticks = 40 units: x={x}"
        );
        assert_eq!(
            app.world().resource::<MatchState>().tick,
            ticks_before + 2,
            "tick counter advances per physics tick, not per frame"
        );
    }

    /// Guardian contact loses in the preview with the same wire name
    /// play-scene prints (`lose_enemy`), and the HUD metrics carry it.
    #[test]
    fn guardian_contact_publishes_lose_enemy() {
        install_test_session();
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(bevy::input::InputPlugin);
        app.world_mut().insert_resource(PlayMode::Edit);
        app.world_mut()
            .insert_resource(TransformSnapshot::default());
        app.add_systems(Update, process_play_mode_request);
        add_preview_gameplay_systems(&mut app);
        app.edit_schedule(Update, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        app.update();
        let world = app.world_mut();
        let player = world
            .spawn((
                SceneEntity,
                Name::new("Player"),
                Transform::from_translation(Vec3::new(-200.0, 0.0, 0.0)),
                PlayerController::default(),
            ))
            .id();
        world.spawn((
            SceneEntity,
            Name::new("Enemy"),
            Transform::from_translation(Vec3::new(50.0, 0.0, 0.0)),
            EnemyPatrol {
                speed: 0.0,
                patrol_range: 10.0,
            },
            EnemyDirection::default(),
        ));
        request(PlayModeRequest::Enter);
        frame(&mut app);
        teleport(&mut app, player, 50.0);
        frame(&mut app);
        frame(&mut app);
        assert_eq!(
            app.world().resource::<MatchState>().outcome,
            MatchOutcome::LoseEnemy,
            "guardian contact latches LoseEnemy"
        );
        assert_eq!(
            metrics_json()["match_outcome"],
            "lose_enemy",
            "HUD surface publishes lose_enemy"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// TASK-568: Play camera follow (LUMI extremes, Play re-entry, Edit restore)
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod play_camera_follow_tests {
    use super::*;

    fn camera_app() -> (App, bevy::prelude::Entity, bevy::prelude::Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.world_mut().insert_resource(PlayMode::Playing);
        app.add_systems(Update, follow_player_camera);
        app.edit_schedule(Update, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        let world = app.world_mut();
        let camera = world
            .spawn((
                Camera2d,
                Transform::from_translation(Vec3::new(0.0, 0.0, 999.0)),
            ))
            .id();
        let player = world
            .spawn((
                SceneEntity,
                Name::new("Player"),
                Transform::from_translation(Vec3::new(-320.0, 0.0, 0.0)),
                PlayerController::default(),
            ))
            .id();
        (app, camera, player)
    }

    fn move_player(app: &mut App, player: bevy::prelude::Entity, x: f32, y: f32) {
        app.world_mut().get_mut::<Transform>(player).unwrap().translation =
            Vec3::new(x, y, 0.0);
    }

    fn camera_pos(app: &App, camera: bevy::prelude::Entity) -> Vec3 {
        app.world().get::<Transform>(camera).unwrap().translation
    }

    /// Characterization of the pre-568 gap, made executable: the
    /// preview's bare Camera2d never moved, so at the LUMI level
    /// extremes (spawn -320, goal +320) the avatar was off-frame in
    /// any canvas narrower than the 800-wide level. The follow
    /// wiring keeps the avatar centered at both extremes, snaps on
    /// Play (re-)entry frame one, preserves camera z, and restores
    /// the authored origin view on Stop (Edit).
    #[test]
    fn follow_centers_avatar_at_extremes_and_edit_restores_origin() {
        let (mut app, camera, player) = camera_app();

        // Left extreme (LUMI spawn): centered on the first frame.
        app.update();
        assert_eq!(camera_pos(&app, camera), Vec3::new(-320.0, 0.0, 999.0));

        // Right extreme (LUMI goal area, elevated): follows x and y.
        move_player(&mut app, player, 320.0, 40.0);
        app.update();
        assert_eq!(camera_pos(&app, camera), Vec3::new(320.0, 40.0, 999.0));

        // Stop -> Edit: authored origin view restored, z preserved.
        app.world_mut().insert_resource(PlayMode::Edit);
        app.update();
        assert_eq!(camera_pos(&app, camera), Vec3::new(0.0, 0.0, 999.0));

        // Play re-entry: camera snaps back to the avatar, no empty
        // frame parked at the origin.
        app.world_mut().insert_resource(PlayMode::Playing);
        app.update();
        assert_eq!(camera_pos(&app, camera), Vec3::new(320.0, 40.0, 999.0));
    }

    #[test]
    fn follow_without_player_is_a_no_op_in_play() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.world_mut().insert_resource(PlayMode::Playing);
        app.add_systems(Update, follow_player_camera);
        app.edit_schedule(Update, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        let camera = app
            .world_mut()
            .spawn((
                Camera2d,
                Transform::from_translation(Vec3::new(10.0, 20.0, 999.0)),
            ))
            .id();
        app.update();
        assert_eq!(
            camera_pos(&app, camera),
            Vec3::new(10.0, 20.0, 999.0),
            "no PlayerController entity: camera untouched, no panic"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// TASK-576 (PG-02 R16): one movement owner per actor in Play
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod task576_movement_owner_tests {
    use super::*;
    use gameplay_runtime::{TickInput, apply_tick_input, set_manual_clock};
    use std::time::Duration;

    fn logic_binding() -> LogicBinding {
        LogicBinding {
            asset_id: "task576-graph".to_string(),
            version: 1,
            dirty: false,
            binding_version: 1,
        }
    }

    fn task576_app(integrator_first: bool) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(bevy::input::InputPlugin);
        app.world_mut().insert_resource(PlayMode::Playing);
        app.world_mut().insert_resource(Assets::<Image>::default());
        if integrator_first {
            app.add_systems(Update, integrate_preview_velocity.run_if(in_play_mode));
            add_preview_gameplay_systems(&mut app);
        } else {
            add_preview_gameplay_systems(&mut app);
            app.add_systems(Update, integrate_preview_velocity.run_if(in_play_mode));
        }
        app.edit_schedule(Update, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        app.update(); // warm-up on the empty world (first-frame delta is zero)
        app
    }

    fn frames(app: &mut App, dt: f32, n: usize, input: TickInput) {
        for _ in 0..n {
            set_manual_clock(app.world_mut(), Duration::from_secs_f32(dt));
            apply_tick_input(app.world_mut(), &input);
            app.update();
        }
    }

    fn translation(app: &App, entity: bevy::prelude::Entity) -> Vec3 {
        app.world().get::<Transform>(entity).unwrap().translation
    }

    fn speed() -> f32 {
        PlayerController::default().speed
    }

    /// Characterization matrix (AC1): player-only keeps the legacy
    /// direct route, logic-only keeps the Velocity route, an actor
    /// with neither never moves, and an actor with BOTH resolves to
    /// exactly one integrator (never the sum of both routes).
    #[test]
    fn characterization_player_logic_both_and_neither() {
        // Player only: ArrowRight for 1 simulated second at 60 Hz
        // manual frames moves exactly speed * 1s (legacy semantics).
        let mut app = task576_app(false);
        let player_only = app
            .world_mut()
            .spawn((
                SceneEntity,
                Name::new("PlayerOnly"),
                Transform::from_translation(Vec3::ZERO),
                PlayerController::default(),
            ))
            .id();
        frames(&mut app, 1.0 / 60.0, 60, TickInput::RIGHT);
        let dx = translation(&app, player_only).x;
        assert!(
            (dx - speed()).abs() < 1.0,
            "player-only legacy: dx={dx} expected ~{}",
            speed()
        );

        // Logic only: Velocity route integrates linvel (100 px/s).
        let mut app = task576_app(false);
        let logic_only = app
            .world_mut()
            .spawn((
                SceneEntity,
                Name::new("LogicOnly"),
                Transform::from_translation(Vec3::ZERO),
                logic_binding(),
                Velocity {
                    linvel: Vec2::new(100.0, 0.0),
                    grounded: true,
                },
            ))
            .id();
        frames(&mut app, 1.0 / 60.0, 60, TickInput::NONE);
        let dx = translation(&app, logic_only).x;
        assert!(
            (dx - 100.0).abs() < 1.0,
            "logic-only: dx={dx} expected ~100"
        );

        // Both routes on one actor, unresolved: exactly one
        // integrator applies. The runtime fallback is the legacy
        // PlayerController route (export/headless parity), so
        // dx == speed * 1s, never speed + 100.
        let mut app = task576_app(false);
        let both = app
            .world_mut()
            .spawn((
                SceneEntity,
                Name::new("Both"),
                Transform::from_translation(Vec3::ZERO),
                PlayerController::default(),
                logic_binding(),
                Velocity {
                    linvel: Vec2::new(100.0, 0.0),
                    grounded: true,
                },
            ))
            .id();
        frames(&mut app, 1.0 / 60.0, 60, TickInput::RIGHT);
        let dx = translation(&app, both).x;
        assert!(
            (dx - speed()).abs() < 1.0,
            "both routes must resolve to ONE integrator: dx={dx} \
             (double movement would be ~{})",
            speed() + 100.0
        );

        // Neither route: no displacement from gameplay input.
        let mut app = task576_app(false);
        let neither = app
            .world_mut()
            .spawn((
                SceneEntity,
                Name::new("Neither"),
                Transform::from_translation(Vec3::new(5.0, 7.0, 0.0)),
            ))
            .id();
        frames(&mut app, 1.0 / 60.0, 60, TickInput::RIGHT);
        assert_eq!(
            translation(&app, neither),
            Vec3::new(5.0, 7.0, 0.0),
            "no movement owner: actor stays put"
        );
    }

    /// AC3 (registration order): registering the preview velocity
    /// integrator before the gameplay bundle (reversed vs the
    /// production chain) changes nothing about the resolved motion.
    #[test]
    fn registration_order_does_not_change_resolved_motion() {
        let mut results = Vec::new();
        for integrator_first in [false, true] {
            let mut app = task576_app(integrator_first);
            let both = app
                .world_mut()
                .spawn((
                    SceneEntity,
                    Name::new("Both"),
                    Transform::from_translation(Vec3::ZERO),
                    PlayerController::default(),
                    logic_binding(),
                    Velocity {
                        linvel: Vec2::new(100.0, 0.0),
                        grounded: true,
                    },
                ))
                .id();
            frames(&mut app, 1.0 / 60.0, 60, TickInput::RIGHT);
            results.push(translation(&app, both));
        }
        assert!(
            (results[0].x - results[1].x).abs() < 0.01
                && (results[0].y - results[1].y).abs() < 0.01,
            "registration order must not change motion: {results:?}"
        );
        assert!(
            (results[0].x - speed()).abs() < 1.0,
            "resolved motion is the single legacy player route: {}",
            results[0].x
        );
    }

    /// AC3 (render rates): the same simulated second at 30/60/144
    /// manual frame rates yields the same player displacement, the
    /// same single jump impulse, and the same logic jump arc (fixed
    /// steps make the arc render-independent, TASK-555 numbers).
    #[test]
    fn same_effect_per_pulse_at_30_60_144_fps() {
        // Player route: hold Right 1s + one Space pulse at t=0
        // (held 0.25s) — displacement and impulse are rate-invariant.
        for rate in [30.0f32, 60.0, 144.0] {
            let dt = 1.0 / rate;
            let mut app = task576_app(false);
            let player = app
                .world_mut()
                .spawn((
                    SceneEntity,
                    Name::new("Player"),
                    Transform::from_translation(Vec3::ZERO),
                    PlayerController::default(),
                ))
                .id();
            let total = rate.round() as usize;
            let held = (rate * 0.25).round() as usize;
            for i in 0..total {
                let input = TickInput {
                    left: false,
                    right: true,
                    jump: i < held,
                };
                frames(&mut app, dt, 1, input);
            }
            let t = translation(&app, player);
            assert!(
                (t.x - speed()).abs() < 1.5,
                "rate {rate}: dx={} expected ~{} (render-independent)",
                t.x,
                speed()
            );
            assert_eq!(
                t.y,
                PlayerController::default().jump_force * gameplay_runtime::JUMP_FRAME_DT,
                "rate {rate}: exactly one jump impulse per pulse"
            );
        }

        // Logic route: a 650 px/s impulse arc over a floor must reach
        // the same apex and land at the same rest height at every
        // render rate (the integrator steps at a fixed rate).
        let mut apexes = Vec::new();
        for rate in [30.0f32, 60.0, 144.0] {
            let dt = 1.0 / rate;
            let mut app = task576_app(false);
            let world = app.world_mut();
            // Floor: 896x100 sprite centered y=-274 → top at -224.
            world.spawn((
                SceneEntity,
                Name::new("Ground"),
                Transform::from_translation(Vec3::new(0.0, -274.0, 0.0)),
                Sprite {
                    custom_size: Some(Vec2::new(896.0, 100.0)),
                    ..default()
                },
            ));
            let mover = world
                .spawn((
                    SceneEntity,
                    Name::new("Mover"),
                    Transform::from_translation(Vec3::new(0.0, -200.0, 0.0)),
                    Sprite {
                        custom_size: Some(Vec2::new(48.0, 48.0)),
                        ..default()
                    },
                    logic_binding(),
                    Velocity {
                        linvel: Vec2::new(0.0, 650.0),
                        grounded: true,
                    },
                ))
                .id();
            let total = (rate * 2.0).round() as usize;
            let mut apex = -200.0f32;
            for _ in 0..total {
                frames(&mut app, dt, 1, TickInput::NONE);
                apex = apex.max(translation(&app, mover).y);
            }
            let rest = translation(&app, mover);
            assert_eq!(rest.y, -200.0, "rate {rate}: mover lands back at rest");
            apexes.push(apex);
        }
        let spread = apexes.iter().cloned().fold(f32::MIN, f32::max)
            - apexes.iter().cloned().fold(f32::MAX, f32::min);
        assert!(
            spread <= 2.0,
            "logic jump apex must be render-rate independent: {apexes:?}"
        );
        // TASK-555 arc at its native 60 Hz (rise within [130,165]).
        let rise = apexes[1] + 200.0;
        assert!(
            (130.0..=165.0).contains(&rise),
            "60 Hz apex rise {rise} keeps the TASK-555 arc"
        );
    }

    /// TASK-578 (Play route equivalence): a profile actor spawned
    /// through the shared gameplay components jumps under the
    /// preview Play chain with the same arc as the headless bundle
    /// (650/1400 constants, TASK-555 rise [130,165]), lands on the
    /// explicit collider (no sprite/texture involved), and the
    /// legacy +40 impulse step does not also fire.
    #[test]
    fn platform_profile_actor_jumps_and_lands_in_play() {
        use gameplay_runtime::components::{PlatformBody, PlatformCollider, PlatformProfile};
        let mut app = task576_app(false);
        let world = app.world_mut();
        world.spawn((
            SceneEntity,
            Name::new("Ground"),
            Transform::from_translation(Vec3::new(0.0, -244.0, 0.0)),
            PlatformCollider::new([448.0, 20.0], [0.0, 0.0], false).unwrap(),
        ));
        let player = world
            .spawn((
                SceneEntity,
                Name::new("Player"),
                Transform::from_translation(Vec3::new(0.0, -200.0, 0.0)),
                PlayerController::default(),
                PlatformProfile::default(),
                PlatformBody {
                    grounded: true,
                    ..PlatformBody::default()
                },
                PlatformCollider::new([24.0, 24.0], [0.0, 0.0], false).unwrap(),
            ))
            .id();

        frames(&mut app, 1.0 / 60.0, 2, TickInput::NONE);
        assert_eq!(translation(&app, player).y, -200.0, "resting on collider top");
        // One Space frame: profile launch rises ~10 in the first
        // 1/60 frame — the legacy step would teleport +40 at once.
        frames(&mut app, 1.0 / 60.0, 1, TickInput::JUMP);
        let first_y = translation(&app, player).y;
        assert!(
            first_y > -200.0 && first_y < -180.0,
            "profile arc starts smoothly, no legacy impulse: {first_y}"
        );
        let mut apex = first_y;
        let mut landed = false;
        for _ in 0..180 {
            frames(&mut app, 1.0 / 60.0, 1, TickInput::NONE);
            let y = translation(&app, player).y;
            apex = apex.max(y);
            if app
                .world()
                .get::<PlatformBody>(player)
                .map(|b| b.grounded)
                .unwrap_or(false)
            {
                landed = true;
                break;
            }
        }
        assert!(landed, "profile actor lands in Play");
        let rise = apex + 200.0;
        assert!(
            (130.0..=165.0).contains(&rise),
            "Play profile arc rise {rise} matches headless/preview numbers"
        );
        assert_eq!(translation(&app, player).y, -200.0, "lands back at rest");
        // Second jump only after landing: fresh press rises again.
        frames(&mut app, 1.0 / 60.0, 1, TickInput::JUMP);
        assert!(
            translation(&app, player).y > -200.0,
            "second jump after landing launches in Play"
        );
    }

    /// AC1 explicit resolution: with `MovementOwner::Logic` the
    /// velocity route alone integrates the actor (held ArrowRight
    /// contributes nothing); with `MovementOwner::PlayerController`
    /// the legacy route alone integrates it (linvel contributes
    /// nothing). Never both.
    #[test]
    fn explicit_owner_selects_exactly_one_route() {
        for (owner, expected_dx) in [
            (MovementOwner::Logic, 100.0),
            (MovementOwner::PlayerController, speed()),
        ] {
            let mut app = task576_app(false);
            let actor = app
                .world_mut()
                .spawn((
                    SceneEntity,
                    Name::new("Owned"),
                    Transform::from_translation(Vec3::ZERO),
                    PlayerController::default(),
                    logic_binding(),
                    Velocity {
                        linvel: Vec2::new(100.0, 0.0),
                        grounded: true,
                    },
                    owner,
                ))
                .id();
            frames(&mut app, 1.0 / 60.0, 60, TickInput::RIGHT);
            let dx = translation(&app, actor).x;
            assert!(
                (dx - expected_dx).abs() < 1.5,
                "owner {owner:?}: dx={dx} expected ~{expected_dx} (exactly one route)"
            );
        }
    }

    /// AC1/AC2: Play enter reports ambiguous actors (both routes, no
    /// explicit owner) in `AmbiguousMovementActors`; explicit owners
    /// and single-route actors are not reported. Exit clears inputs
    /// and accumulators.
    #[test]
    fn play_enter_reports_ambiguous_and_exit_clears_inputs() {
        use gameplay_runtime::{JumpState, MovementClock, TickInput as TI};
        use std::sync::{Arc, Mutex};
        let session = editor_application::EditorSession::new(
            Arc::new(editor_application::InMemoryProjectStore::new()),
            Arc::new(editor_model::time::FakeClock::new()),
        );
        let arc: Arc<Mutex<dyn editor_model::EditorSessionPort>> = Arc::new(Mutex::new(session));
        editor_model::ports::install_composition_root(
            editor_model::ports::CompositionRoot::new().with_editor_session(arc),
        );

        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(bevy::input::InputPlugin);
        app.world_mut().insert_resource(PlayMode::Edit);
        app.world_mut()
            .insert_resource(TransformSnapshot::default());
        app.add_systems(Update, process_play_mode_request);
        add_preview_gameplay_systems(&mut app);
        app.edit_schedule(Update, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        app.update(); // warm-up
        let world = app.world_mut();
        world.spawn((
            SceneEntity,
            Name::new("AmbiguousHero"),
            Transform::from_translation(Vec3::ZERO),
            PlayerController::default(),
            logic_binding(),
            Velocity::default(),
        ));
        world.spawn((
            SceneEntity,
            Name::new("ResolvedHero"),
            Transform::from_translation(Vec3::ZERO),
            PlayerController::default(),
            logic_binding(),
            Velocity::default(),
            MovementOwner::Logic,
        ));
        world.spawn((
            SceneEntity,
            Name::new("PlainPlayer"),
            Transform::from_translation(Vec3::ZERO),
            PlayerController::default(),
        ));

        let frame = |app: &mut App, input: TI| {
            set_manual_clock(
                app.world_mut(),
                Duration::from_secs_f32(gameplay_runtime::DEFAULT_TICK_DT_SECS),
            );
            apply_tick_input(app.world_mut(), &input);
            app.update();
        };

        // Enter Play holding Right+Jump for a couple of frames so the
        // accumulators/edge memory hold observable state. TASK-626:
        // the Enter frame is Loading (zero ticks, no capture), so a
        // third frame is needed before the edge memory latches.
        PLAY_MODE_REQUEST_FALLBACK.with(|r| *r.borrow_mut() = Some(PlayModeRequest::Enter));
        frame(
            &mut app,
            TI {
                left: false,
                right: true,
                jump: true,
            },
        );
        frame(
            &mut app,
            TI {
                left: false,
                right: true,
                jump: true,
            },
        );
        frame(
            &mut app,
            TI {
                left: false,
                right: true,
                jump: true,
            },
        );
        assert!(
            matches!(*app.world().resource::<PlayMode>(), PlayMode::Playing),
            "Enter engages Play"
        );
        let reported = app.world().resource::<AmbiguousMovementActors>().0.clone();
        assert_eq!(
            reported,
            vec!["AmbiguousHero".to_string()],
            "only the unresolved both-routes actor is reported"
        );
        assert!(
            app.world().resource::<JumpState>().space_was_pressed,
            "edge memory observed before Exit"
        );

        // Exit Play: inputs and accumulators cleared (AC2).
        PLAY_MODE_REQUEST_FALLBACK.with(|r| *r.borrow_mut() = Some(PlayModeRequest::Exit));
        frame(&mut app, TI::NONE);
        assert!(
            matches!(*app.world().resource::<PlayMode>(), PlayMode::Edit),
            "Exit returns to Edit"
        );
        assert_eq!(
            app.world().resource::<MovementClock>().accumulator,
            0.0,
            "mode change clears the fixed-step accumulator"
        );
        assert_eq!(
            app.world().resource::<PreviewStepAccumulator>().remainder,
            0.0,
            "mode change clears the integrator remainder"
        );
        assert!(
            !app.world().resource::<JumpState>().space_was_pressed,
            "mode change clears the jump edge memory"
        );
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(
            !keys.pressed(KeyCode::ArrowRight) && !keys.pressed(KeyCode::Space),
            "mode change releases held action keys"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// TASK-626 (SES-01): documento / sesión / intento / progreso isolation.
// Each test drives the real Enter/Exit request path through
// `process_play_mode_request` + load completion + match reset.
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod play_session_isolation_tests {
    use super::*;
    use gameplay_runtime::{
        MatchState, Pickup, PlayerController, TickInput, apply_tick_input, set_manual_clock,
    };
    use std::time::Duration;

    fn install_test_session() {
        use std::sync::{Arc, Mutex};
        let session = editor_application::EditorSession::new(
            Arc::new(editor_application::InMemoryProjectStore::new()),
            Arc::new(editor_model::time::FakeClock::new()),
        );
        let arc: Arc<Mutex<dyn editor_model::EditorSessionPort>> = Arc::new(Mutex::new(session));
        editor_model::ports::install_composition_root(
            editor_model::ports::CompositionRoot::new().with_editor_session(arc),
        );
    }

    /// Focus `doc` as the session's active scene (mirrors `setup`).
    fn focus_doc(doc: SceneDocument) {
        let _ = crate::ports_bridge::with_session_mut(|sess| {
            let mut focus = sess.take_focused_scene().unwrap_or_default();
            focus.focus(doc);
            sess.focus_scene(focus);
        });
    }

    fn flat_app(with_doc_state: bool) -> (App, bevy::prelude::Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(bevy::input::InputPlugin);
        app.world_mut().insert_resource(PlayMode::Edit);
        app.world_mut()
            .insert_resource(TransformSnapshot::default());
        app.world_mut().insert_resource(PlaySession::default());
        if with_doc_state {
            // Production-like: state resource installed, already
            // rebuilt (dirty cleared) — no rebuild system in this app.
            let mut state = SceneDocumentState::new(SceneDocument::default());
            state.dirty = false;
            app.world_mut().insert_resource(state);
        }
        app.add_systems(Update, process_play_mode_request);
        add_preview_gameplay_systems(&mut app);
        if with_doc_state {
            // Stand-in for the production Edit rebuild
            // (`rebuild_preview_world`): consumes both dirty flags so
            // load completion can proceed. Production always has the
            // real rebuild; bare apps without a state resource skip
            // the wait entirely (see `complete_play_attempt_load`).
            fn edit_rebuild_stub(mut state: Option<ResMut<SceneDocumentState>>) {
                if let Some(mut state) = state.as_deref_mut() {
                    state.dirty = false;
                }
                crate::scene_session::clear_dirty();
            }
            app.add_systems(
                Update,
                edit_rebuild_stub
                    .run_if(in_edit_mode)
                    .before(complete_play_attempt_load),
            );
        }
        app.edit_schedule(Update, |schedule| {
            schedule.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        app.update();
        let world = app.world_mut();
        let player = world
            .spawn((
                SceneEntity,
                Name::new("Player"),
                Transform::from_translation(Vec3::new(-200.0, 0.0, 0.0)),
                PlayerController::default(),
            ))
            .id();
        world.spawn((
            SceneEntity,
            Name::new("Pickup"),
            Transform::from_translation(Vec3::new(0.0, 0.0, 0.0)),
            Pickup,
        ));
        (app, player)
    }

    fn frame_input(app: &mut App, input: TickInput) {
        let dt = Duration::from_secs_f32(gameplay_runtime::DEFAULT_TICK_DT_SECS);
        apply_tick_input(app.world_mut(), &input);
        set_manual_clock(app.world_mut(), dt);
        app.update();
    }

    fn frame(app: &mut App) {
        frame_input(app, TickInput::NONE);
    }

    fn request(req: PlayModeRequest) {
        PLAY_MODE_REQUEST_FALLBACK.with(|r| *r.borrow_mut() = Some(req));
    }

    fn session(app: &App) -> PlaySession {
        play_session(app.world()).expect("play session installed")
    }

    fn player_x(app: &App, player: bevy::prelude::Entity) -> f32 {
        app.world()
            .get::<Transform>(player)
            .expect("player alive")
            .translation
            .x
    }

    /// Drive Enter until Ready (Loading frame + completion frame).
    fn enter_ready(app: &mut App) {
        request(PlayModeRequest::Enter);
        frame(app);
        frame(app);
        assert_eq!(
            session(app).phase,
            PlayPhase::Ready,
            "attempt ready after load frames"
        );
    }

    /// AC1: restart (Enter while Playing) tears the old attempt down
    /// against ITS snapshot; Stop then restores the authored spawn —
    /// never the live pose the previous attempt ended in. Each
    /// attempt is generation-tagged in MatchState.
    #[test]
    fn restart_restores_authored_spawn_and_tags_attempt() {
        install_test_session();
        let (mut app, player) = flat_app(false);
        enter_ready(&mut app);
        assert_eq!(session(&app).attempt, 1);
        assert_eq!(app.world().resource::<MatchState>().attempt, 1);
        frame_input(&mut app, TickInput::RIGHT);
        frame_input(&mut app, TickInput::RIGHT);
        assert!(player_x(&app, player) > -200.0, "attempt 1 moved");

        enter_ready(&mut app);
        assert_eq!(session(&app).attempt, 2, "restart is attempt 2");
        assert_eq!(
            app.world().resource::<MatchState>().attempt,
            2,
            "match capture belongs to attempt 2"
        );
        assert_eq!(
            player_x(&app, player),
            -200.0,
            "restart captures from the authored spawn, not attempt-1 live pose"
        );

        request(PlayModeRequest::Exit);
        frame(&mut app);
        assert_eq!(
            player_x(&app, player),
            -200.0,
            "Stop after restart restores the authored spawn"
        );
        assert_eq!(session(&app).phase, PlayPhase::Edit);
    }

    /// AC1: repeated Play/Stop cycles keep the session document
    /// byte-identical and every cycle restores the spawn. Explicitly
    /// accepted settings (the focused document) are never mutated by
    /// an attempt.
    #[test]
    fn repeated_cycles_keep_document_byte_identical() {
        install_test_session();
        let (mut app, player) = flat_app(true);
        focus_doc(SceneDocument::default());
        let before = serde_json::to_string(
            &crate::scene_session::snapshot_active_doc().expect("focused doc"),
        )
        .unwrap();
        for cycle in 1..=3u64 {
            enter_ready(&mut app);
            assert_eq!(session(&app).attempt, cycle);
            assert_eq!(
                session(&app).document_fingerprint,
                Some(document_fingerprint(&SceneDocument::default())),
                "load fingerprint taken from the unchanged document"
            );
            frame_input(&mut app, TickInput::RIGHT);
            assert!(player_x(&app, player) > -200.0, "cycle {cycle} played");
            request(PlayModeRequest::Exit);
            frame(&mut app);
            assert_eq!(
                player_x(&app, player),
                -200.0,
                "cycle {cycle} Stop restores spawn"
            );
        }
        let after = serde_json::to_string(
            &crate::scene_session::snapshot_active_doc().expect("focused doc"),
        )
        .unwrap();
        assert_eq!(before, after, "document bytes unchanged by attempts");
    }

    /// AC3: no tick runs in the Enter frame (Loading); the first tick
    /// lands only after the match capture flipped the attempt to
    /// Ready, with the pickup total already captured.
    #[test]
    fn first_tick_only_after_ready() {
        install_test_session();
        let (mut app, _player) = flat_app(false);
        request(PlayModeRequest::Enter);
        frame(&mut app);
        assert_eq!(session(&app).phase, PlayPhase::Loading);
        assert_eq!(
            app.world().resource::<MatchState>().tick,
            0,
            "zero ticks while Loading"
        );
        assert!(
            matches!(*app.world().resource::<PlayMode>(), PlayMode::Edit),
            "Playing not confirmed during load"
        );
        frame(&mut app);
        assert_eq!(session(&app).phase, PlayPhase::Ready);
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.total_pickups, 1, "capture precedes first tick");
        assert_eq!(state.tick, 1, "first tick runs only after ready");
    }

    /// AC2: Enter with a production state resource but no focused
    /// document parks in Failed (no Playing, no ticks); Exit cancels
    /// the failure and a retry Enter succeeds as a new attempt.
    #[test]
    fn failed_load_parks_failed_then_retry_recovers() {
        install_test_session();
        let (mut app, _player) = flat_app(true);
        request(PlayModeRequest::Enter);
        frame(&mut app);
        frame(&mut app);
        let sess = session(&app);
        assert_eq!(sess.phase, PlayPhase::Failed, "failed load: {sess:?}");
        assert!(sess.load_error.is_some(), "cause recorded: {sess:?}");
        assert!(matches!(*app.world().resource::<PlayMode>(), PlayMode::Edit));
        assert_eq!(app.world().resource::<MatchState>().tick, 0, "no ticks");

        request(PlayModeRequest::Exit);
        frame(&mut app);
        assert_eq!(session(&app).phase, PlayPhase::Edit, "cancel clears");
        assert!(session(&app).load_error.is_none());

        focus_doc(SceneDocument::default());
        enter_ready(&mut app);
        assert_eq!(session(&app).attempt, 2, "retry is a fresh attempt");
        assert_eq!(app.world().resource::<MatchState>().total_pickups, 1);
    }

    /// AC2: Exit during Loading cancels cleanly (no Playing, no
    /// ticks, no deltas appended) and the next Enter retries as a
    /// new attempt that reaches Ready normally.
    #[test]
    fn cancel_during_loading_then_retry() {
        install_test_session();
        let (mut app, _player) = flat_app(false);
        request(PlayModeRequest::Enter);
        frame(&mut app);
        assert_eq!(session(&app).phase, PlayPhase::Loading);
        request(PlayModeRequest::Exit);
        frame(&mut app);
        assert_eq!(session(&app).phase, PlayPhase::Edit, "cancelled");
        assert!(matches!(*app.world().resource::<PlayMode>(), PlayMode::Edit));
        assert_eq!(app.world().resource::<MatchState>().tick, 0);
        let deltas = crate::ports_bridge::with_runtime(|s| s.runtime_delta_buffer().len())
            .unwrap_or(0);
        assert_eq!(deltas, 0, "cancelled attempt appends no deltas");

        enter_ready(&mut app);
        assert_eq!(session(&app).attempt, 2, "retry is attempt 2");
    }

    /// AC2: a duplicate Exit after the attempt ended is discarded —
    /// no second delta batch, no state change. And Exit releases the
    /// ending attempt's artifacts: unnamed play-spawned entities are
    /// despawned, the sensor edge cache is dropped, queued animation
    /// intents and session actuator outputs are drained.
    #[test]
    fn exit_releases_artifacts_and_duplicate_exit_is_discarded() {
        install_test_session();
        let (mut app, player) = flat_app(false);
        app.world_mut()
            .init_resource::<crate::sensor_state_cache::SensorStateCache>();
        app.world_mut().init_resource::<AnimationPlayback>();
        enter_ready(&mut app);

        // Attempt-scoped artifacts produced during play.
        let fragment = app
            .world_mut()
            .spawn(Transform::from_translation(Vec3::new(5.0, 5.0, 0.0)))
            .id();
        let bits = player.to_bits();
        app.world_mut()
            .resource_mut::<crate::sensor_state_cache::SensorStateCache>()
            .update(bits, editor_model::logic_graph::NodeId::new("probe"), true);
        app.world_mut()
            .resource_mut::<AnimationPlayback>()
            .queue(AnimRequest::Pause {
                entity: "Player".to_string(),
            });
        crate::actuator_bus::submit_actuator_output(
            player,
            "velocity",
            PortValue::Action("late".to_string()),
        );

        request(PlayModeRequest::Exit);
        frame(&mut app);
        assert_eq!(session(&app).phase, PlayPhase::Edit);
        assert!(
            app.world().get::<Transform>(fragment).is_none(),
            "unnamed play-spawned fragment released on exit"
        );
        assert!(
            !app.world()
                .resource::<crate::sensor_state_cache::SensorStateCache>()
                .get_previous(bits, &editor_model::logic_graph::NodeId::new("probe")),
            "sensor edge memory released on exit"
        );
        assert!(
            app.world()
                .resource::<AnimationPlayback>()
                .requests
                .is_empty(),
            "queued animation intents released on exit"
        );
        assert!(
            crate::actuator_bus::drain_actuator_outputs().is_empty(),
            "session actuator outputs drained on exit, none late"
        );

        // Duplicate Exit: discarded, nothing changes.
        let tick = app.world().resource::<MatchState>().tick;
        request(PlayModeRequest::Exit);
        frame(&mut app);
        assert_eq!(session(&app).phase, PlayPhase::Edit);
        assert_eq!(app.world().resource::<MatchState>().tick, tick);
        let deltas = crate::ports_bridge::with_runtime(|s| s.runtime_delta_buffer().len())
            .unwrap_or(0);
        assert_eq!(deltas, 0, "duplicate exit appends no phantom deltas");
    }

    /// AC3: pause freezes ticks and held input; one requested step
    /// advances exactly one tick (consumed at frame end, never
    /// duplicated), and a jump tap made during pause never latches
    /// into the stepped frame.
    #[test]
    fn pause_freezes_step_advances_once_no_duplicate_input() {
        install_test_session();
        let (mut app, player) = flat_app(false);
        enter_ready(&mut app);
        let tick0 = app.world().resource::<MatchState>().tick;
        let x0 = player_x(&app, player);

        set_play_paused(app.world_mut(), true);
        frame_input(&mut app, TickInput::RIGHT);
        frame_input(&mut app, TickInput::JUMP);
        frame_input(&mut app, TickInput::RIGHT);
        assert_eq!(
            app.world().resource::<MatchState>().tick,
            tick0,
            "paused: zero ticks despite held input"
        );
        assert_eq!(player_x(&app, player), x0, "paused: no movement");
        assert!(
            !app.world().resource::<gameplay_runtime::JumpState>().pending_edge,
            "tap during pause never latches a jump edge"
        );

        request_play_step(app.world_mut());
        frame_input(&mut app, TickInput::NONE);
        assert_eq!(
            app.world().resource::<MatchState>().tick,
            tick0 + 1,
            "one step request = exactly one tick"
        );
        assert!(
            !session(&app).step_requested,
            "step request consumed at frame end"
        );

        // No new request: still frozen. The paused RIGHT/JUMP inputs
        // above must not replay now.
        frame_input(&mut app, TickInput::NONE);
        assert_eq!(app.world().resource::<MatchState>().tick, tick0 + 1);
        assert_eq!(player_x(&app, player), x0, "no replayed input");

        set_play_paused(app.world_mut(), false);
        frame_input(&mut app, TickInput::RIGHT);
        assert_eq!(app.world().resource::<MatchState>().tick, tick0 + 2);
        assert!(player_x(&app, player) > x0, "resume moves again");
    }

    // ─── TASK-788: bridge-queued pause/step + per-tick inspection ──────
    //
    // AC1: the GUI path (queue_play_paused / queue_play_step) freezes
    // and advances exactly one tick, and `play_tick_inspection`
    // reports actor/camera/input/resources with the explicit
    // transient-vs-persistent split. AC3: a second Enter starts
    // without the previous run's deltas, events or held keys, and
    // discarding pending deltas (cancel apply-back) drops them all.

    #[test]
    fn queued_pause_step_and_tick_inspection_report_live_attempt() {
        // Same root installed thread-locally (bridge staging) and
        // as the `PortsRoot` resource (cross-thread drain/publish),
        // mirroring production `install_on_app`.
        use std::sync::{Arc, Mutex};
        let session = editor_application::EditorSession::new(
            Arc::new(editor_application::InMemoryProjectStore::new()),
            Arc::new(editor_model::time::FakeClock::new()),
        );
        let arc: Arc<Mutex<dyn editor_model::EditorSessionPort>> =
            Arc::new(Mutex::new(session));
        let root =
            editor_model::ports::CompositionRoot::new().with_editor_session(arc);
        editor_model::ports::install_composition_root(root.clone());
        let (mut app, player) = flat_app(false);
        app.world_mut()
            .insert_resource(crate::ports_bridge::PortsRoot(root));
        enter_ready(&mut app);
        app.world_mut().spawn((
            Camera2d,
            Transform::from_translation(Vec3::new(40.0, 9.0, 999.0)),
        ));
        let x0 = player_x(&app, player);

        frame_input(&mut app, TickInput::RIGHT);
        let snap = play_tick_inspection(app.world());
        assert_eq!(snap["phase"], "ready", "snapshot: {snap}");
        assert_eq!(snap["paused"], false);
        assert_eq!(snap["input"]["right"], true, "held input visible: {snap}");
        assert_eq!(snap["actor"]["name"], "Player");
        assert!(
            snap["actor"]["x"].as_f64().expect("actor x") > x0 as f64,
            "actor moved with held RIGHT: {snap}"
        );
        assert_eq!(snap["camera"]["x"], 40.0, "camera pose visible: {snap}");
        assert_eq!(snap["resources"]["total_pickups"], 1);
        assert_eq!(
            snap["transient"],
            serde_json::json!(["tick", "actor", "camera", "input", "resources"])
        );
        assert_eq!(
            snap["persistent"],
            serde_json::json!(["document", "selection", "zoom", "history"])
        );

        // Bridge pause: frames freeze even with RIGHT held.
        queue_play_paused(true);
        frame_input(&mut app, TickInput::RIGHT);
        let tick_paused = app.world().resource::<MatchState>().tick;
        frame_input(&mut app, TickInput::RIGHT);
        assert_eq!(
            app.world().resource::<MatchState>().tick,
            tick_paused,
            "queued pause freezes ticks"
        );

        // One queued step: exactly one tick, input held through it.
        queue_play_step();
        frame_input(&mut app, TickInput::RIGHT);
        assert_eq!(
            app.world().resource::<MatchState>().tick,
            tick_paused + 1,
            "one queued step = exactly one tick"
        );
        // The frame-end publisher refreshed the bridge snapshot.
        let published = crate::preview_inspector::get_play_tick_inspection();
        assert_eq!(published["tick"], tick_paused + 1, "published: {published}");
        assert_eq!(published["paused"], true);
        assert_eq!(published["input"]["right"], true);

        // No new request: still frozen, no replayed step.
        frame_input(&mut app, TickInput::NONE);
        assert_eq!(app.world().resource::<MatchState>().tick, tick_paused + 1);

        // Resume through the bridge queue.
        queue_play_paused(false);
        frame_input(&mut app, TickInput::RIGHT);
        assert_eq!(app.world().resource::<MatchState>().tick, tick_paused + 2);
    }

    #[test]
    fn second_enter_starts_without_previous_deltas_events_or_keys() {
        install_test_session();
        let (mut app, player) = flat_app(false);
        enter_ready(&mut app);
        frame_input(&mut app, TickInput::RIGHT);
        frame_input(&mut app, TickInput::RIGHT);
        assert!(player_x(&app, player) > -200.0, "attempt 1 moved");

        // Residue of run 1: a pending delta, an activation event
        // and a physically held key.
        let pushed = crate::ports_bridge::with_session_mut(|sess| {
            sess.runtime_delta_buffer_mut().push_back(editor_model::RuntimeDelta {
                instance_id: "stale".to_string(),
                target_local_id: String::new(),
                component_type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
                field_path: "translation.x".to_string(),
                baseline_value: serde_json::json!(0.0),
                runtime_value: serde_json::json!(99.0),
                captured_at_ms: 1,
                apply_back_eligible: true,
            });
            sess.logic_activation_ring_mut().push_back(
                editor_model::logic_activation::LogicActivationEvent {
                    node_id: "stale-node".to_string(),
                    triggered_at_ms: 1,
                    payload_summary: None,
                },
            );
        });
        assert_eq!(pushed, Some(()));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowRight);

        enter_ready(&mut app);

        let (deltas, events) = crate::ports_bridge::with_session_mut(|sess| {
            (
                sess.runtime_delta_buffer().len(),
                sess.logic_activation_ring().len(),
            )
        })
        .expect("test session installed");
        assert_eq!(deltas, 0, "second run: no pending deltas from run 1");
        assert_eq!(events, 0, "second run: no activation events from run 1");
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::ArrowRight),
            "second run: no held key survives the restart"
        );
        let state = app.world().resource::<MatchState>();
        assert_eq!(state.attempt, 2, "restart is attempt 2");
        assert_eq!(state.score, 0, "second run: fresh score");
        assert!(
            (player_x(&app, player) - (-200.0)).abs() < 0.001,
            "second run: actor back at the authored spawn"
        );
    }

    #[test]
    fn discarding_runtime_deltas_preserves_document_and_empties_buffer() {
        install_test_session();
        let seeded = crate::ports_bridge::with_session_mut(|sess| {
            for i in 0..2 {
                sess.runtime_delta_buffer_mut().push_back(editor_model::RuntimeDelta {
                    instance_id: format!("inst{i}"),
                    target_local_id: String::new(),
                    component_type_id: crate::schema::ComponentTypeId::new(
                        "editor.Transform2D",
                    ),
                    field_path: "translation.x".to_string(),
                    baseline_value: serde_json::json!(0.0),
                    runtime_value: serde_json::json!(5.0),
                    captured_at_ms: 7,
                    apply_back_eligible: true,
                });
            }
        });
        assert_eq!(seeded, Some(()));

        assert_eq!(discard_runtime_deltas(), 2, "both pending deltas dropped");
        let remaining = crate::ports_bridge::with_session_mut(|sess| {
            sess.runtime_delta_buffer().len()
        });
        assert_eq!(remaining, Some(0), "cancel leaves an empty buffer");
        assert_eq!(discard_runtime_deltas(), 0, "second discard is a no-op");
    }

    // ─── TASK-630 (SES-02): declarative screen stack over the attempt ──
    //
    // The stack (crate::screen_flow) sits on top of the TASK-626
    // attempt: Escape opens pause, settings push over pause, and
    // closing either returns without ending the attempt (phase and
    // generation unchanged, document untouched, world frozen) until
    // the host consumes the explicit quit action. The HUD keeps
    // observing only — the stack never consumes gameplay keys while
    // playing, and CampaignRunner alone decides campaign advance.

    fn press_key(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
    }

    fn release_key(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(key);
    }

    fn tap_key(app: &mut App, key: KeyCode) {
        press_key(app, key);
        frame(app);
        release_key(app, key);
        frame(app);
    }

    fn screen_stack(app: &App) -> crate::screen_flow::ScreenStack {
        app.world()
            .resource::<crate::screen_flow::ScreenStack>()
            .clone()
    }

    fn screen_phase(app: &App) -> crate::screen_flow::ScreenPhase {
        *app.world()
            .resource::<State<crate::screen_flow::ScreenPhase>>()
            .get()
    }

    /// R20-1/2 + AC1/AC2: Escape opens the pause screen over the live
    /// attempt (world frozen, attempt and document preserved — the
    /// level is not lost), a second Escape resumes play in the same
    /// attempt.
    #[test]
    fn escape_opens_pause_preserves_attempt_then_resumes() {
        install_test_session();
        let (mut app, player) = flat_app(false);
        enter_ready(&mut app);
        let attempt0 = session(&app).attempt;
        frame_input(&mut app, TickInput::RIGHT);
        let tick0 = app.world().resource::<MatchState>().tick;
        let x0 = player_x(&app, player);

        tap_key(&mut app, KeyCode::Escape);
        let stack = screen_stack(&app);
        assert_eq!(stack.screen_ids(), ["playing", "pause"], "R20-1 stack");
        assert_eq!(screen_phase(&app), crate::screen_flow::ScreenPhase::Paused);
        assert_eq!(session(&app).phase, PlayPhase::Ready, "attempt preserved");
        assert_eq!(session(&app).attempt, attempt0, "same attempt, not a restart");
        frame_input(&mut app, TickInput::RIGHT);
        frame_input(&mut app, TickInput::RIGHT);
        assert_eq!(
            app.world().resource::<MatchState>().tick,
            tick0,
            "pause screen freezes the world"
        );
        assert_eq!(player_x(&app, player), x0, "no movement under pause");

        tap_key(&mut app, KeyCode::Escape);
        assert_eq!(screen_stack(&app).screen_ids(), ["playing"], "R20-2 resumed");
        assert_eq!(
            screen_phase(&app),
            crate::screen_flow::ScreenPhase::Playing
        );
        assert_eq!(session(&app).attempt, attempt0, "resume keeps the attempt");
        frame_input(&mut app, TickInput::RIGHT);
        assert!(player_x(&app, player) > x0, "movement resumes in same attempt");
    }

    /// R20-3/4/6 + AC1/AC2: keyboard navigation reaches settings over
    /// pause, the world stays frozen, and closing settings (Escape or
    /// its back item) returns to pause with focus restored on the
    /// settings entry — never straight to gameplay.
    #[test]
    fn settings_over_pause_returns_to_pause_with_focus_restored() {
        install_test_session();
        let (mut app, _player) = flat_app(false);
        enter_ready(&mut app);
        let attempt0 = session(&app).attempt;
        let tick0 = app.world().resource::<MatchState>().tick;

        tap_key(&mut app, KeyCode::Escape);
        tap_key(&mut app, KeyCode::ArrowDown);
        assert_eq!(
            screen_stack(&app).focused_item(),
            Some("settings"),
            "R20-4 keyboard focus moved"
        );
        tap_key(&mut app, KeyCode::Enter);
        assert_eq!(
            screen_stack(&app).screen_ids(),
            ["playing", "pause", "settings"],
            "settings pushed over pause"
        );
        assert_eq!(
            screen_phase(&app),
            crate::screen_flow::ScreenPhase::Settings
        );
        frame_input(&mut app, TickInput::RIGHT);
        assert_eq!(
            app.world().resource::<MatchState>().tick,
            tick0,
            "world frozen under settings too"
        );

        tap_key(&mut app, KeyCode::Escape);
        let stack = screen_stack(&app);
        assert_eq!(stack.screen_ids(), ["playing", "pause"], "back to pause");
        assert_eq!(
            stack.focused_item(),
            Some("settings"),
            "R20-3 focus restored to the settings entry"
        );
        assert_eq!(screen_phase(&app), crate::screen_flow::ScreenPhase::Paused);
        assert_eq!(session(&app).attempt, attempt0, "attempt never restarted");

        // Reopen and close via the focused back item (R20-6).
        tap_key(&mut app, KeyCode::Enter);
        assert_eq!(
            screen_stack(&app).screen_ids(),
            ["playing", "pause", "settings"]
        );
        tap_key(&mut app, KeyCode::Enter);
        assert_eq!(screen_stack(&app).screen_ids(), ["playing", "pause"]);
        assert_eq!(
            screen_stack(&app).focused_item(),
            Some("settings"),
            "R20-6 focus restored after back item"
        );
        assert_eq!(
            app.world().resource::<MatchState>().tick,
            tick0,
            "world stayed frozen through the whole settings round-trip"
        );
    }

    /// R20-5 + AC1: focus loss releases held gameplay keys (no stuck
    /// movement, no fresh jump edge on return) while the stack and
    /// its focus survive untouched.
    #[test]
    fn focus_loss_releases_keys_and_keeps_stack_focus() {
        install_test_session();
        let (mut app, _player) = flat_app(false);
        enter_ready(&mut app);
        tap_key(&mut app, KeyCode::Escape);
        tap_key(&mut app, KeyCode::ArrowDown);
        assert_eq!(screen_stack(&app).focused_item(), Some("settings"));

        press_key(&mut app, KeyCode::ArrowRight);
        app.world_mut()
            .write_message(bevy::window::WindowFocused {
                window: bevy::prelude::Entity::PLACEHOLDER,
                focused: false,
            });
        app.update();
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(!keys.pressed(KeyCode::ArrowRight), "no stuck key after focus loss");
        assert_eq!(
            screen_stack(&app).focused_item(),
            Some("settings"),
            "R20-5 menu focus survives focus loss"
        );
        assert_eq!(screen_stack(&app).screen_ids(), ["playing", "pause"]);
        release_key(&mut app, KeyCode::ArrowRight);
        app.update();
        assert_eq!(
            screen_stack(&app).focused_item(),
            Some("settings"),
            "refocus does not move focus or press anything fresh"
        );
    }

    /// AC2: the observing layers never intercept the jump. While
    /// playing, Space reaches the jump capture untouched; a Space
    /// tap under the pause screen never latches into a jump on resume.
    #[test]
    fn hud_and_stack_do_not_intercept_jump() {
        install_test_session();
        let (mut app, _player) = flat_app(false);
        enter_ready(&mut app);

        press_key(&mut app, KeyCode::Space);
        app.update();
        assert!(
            app.world().resource::<ButtonInput<KeyCode>>().pressed(KeyCode::Space),
            "stack/HUD must not release or consume Space while playing"
        );
        // The shared capture observed the press (`space_was_pressed`
        // tracks it) and the same frame's jump system consumed the
        // latch — interception would leave both untouched.
        assert!(
            app.world().resource::<gameplay_runtime::JumpState>().space_was_pressed,
            "jump press observed by the shared capture, not intercepted"
        );
        release_key(&mut app, KeyCode::Space);
        app.update();

        tap_key(&mut app, KeyCode::Escape);
        press_key(&mut app, KeyCode::Space);
        app.update();
        release_key(&mut app, KeyCode::Space);
        app.update();
        tap_key(&mut app, KeyCode::Escape);
        frame(&mut app);
        frame(&mut app);
        assert!(
            !app.world().resource::<gameplay_runtime::JumpState>().pending_edge,
            "tap during pause never latches into the resumed run"
        );
    }

    /// AC1/AC3 consumption path: activating the pause menu's quit
    /// entry surfaces a host action; the preview host (not the
    /// stack, not the HUD) ends the attempt through the existing
    /// Exit request, and the stack resets for the next attempt.
    #[test]
    fn quit_entry_ends_attempt_through_host_and_resets_stack() {
        install_test_session();
        let (mut app, _player) = flat_app(false);
        enter_ready(&mut app);
        tap_key(&mut app, KeyCode::Escape);
        tap_key(&mut app, KeyCode::ArrowDown);
        tap_key(&mut app, KeyCode::ArrowDown);
        assert_eq!(screen_stack(&app).focused_item(), Some("quit"));
        tap_key(&mut app, KeyCode::Enter);
        frame(&mut app);
        assert_eq!(session(&app).phase, PlayPhase::Edit, "host consumed quit");
        assert!(matches!(*app.world().resource::<PlayMode>(), PlayMode::Edit));
        assert_eq!(
            screen_stack(&app).screen_ids(),
            ["playing"],
            "stack reset outside an attempt"
        );
    }
}
