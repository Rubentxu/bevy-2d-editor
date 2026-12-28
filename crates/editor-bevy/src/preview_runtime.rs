//! Bevy runtime systems and `start_engine` entry point.
//!
//! HIGH-1 god-module phase 4: extracted from `lib.rs` to keep the crate root
//! focused on public API + module wiring. Contains:
//!
//! - `start_engine` — the WASM entry point that builds and runs the Bevy `App`
//! - `setup` — `Startup` system that initializes default resources
//! - `process_play_mode_request` — handles Enter/Exit Play transitions
//! - `process_hot_reload_requests` — drains the hot-reload bus each frame
//! - `rebuild_preview_world` — respawns scene entities when `active_scene.dirty` is set
//! - `process_commands` — drains the command bus and applies the legacy
//!   sprite-move command (kept for backward compatibility with the JS host)
//! - `sync_log_state` — mirrors `EditorSession.active_scene.log` into the
//!   `OperationLogState` resource for UI hooks
//! - `emit_events` — publishes Sprite position + FPS on the event bus
//! - `in_play_mode` / `in_edit_mode` — `RunIf` helpers gating systems
//! - `add_preview_gameplay_systems` — registers the shared
//!   `gameplay-runtime` production systems in Play mode (TASK-190)
//!
//! Plus the `spawn_entity` and `spawn_preview_entity` helpers used by
//! `rebuild_preview_world`.

use bevy::prelude::*;
use bevy::window::WindowFocused;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use wasm_bindgen::prelude::*;

use crate::actuator_bus;
use crate::bevy_anchor::anchor_str_to_bevy_anchor;
use crate::bevy_logic_binding::LogicBinding;
use crate::document::{Entity, SceneDocument, StableId};
use crate::dynamic_scene::is_known_anchor_str;
use crate::instance_projection::PreviewEntity;
use crate::logic_dispatch;
use crate::logic_evaluator::{self, PortValue};
// TASK-190: shared production gameplay runtime — the preview
// registers these exact systems (Play mode only; see
// `add_preview_gameplay_systems` below) and spawns entities through
// `GameplayComponents`, so preview/headless/export share one
// definition of components, parsing, markers, clock and inputs.
use crate::state::{
    HOT_RELOAD_BUS_FALLBACK, HotReloadRequest, PLAY_MODE_REQUEST_FALLBACK, PlayModeRequest,
    mark_dirty, with_asset_body_cache_mut, with_logic_graph_mut,
};
use crate::{
    BevyEntity, OperationLogState, PlayMode, PlayPhase, PlaySession, SceneDocumentState,
    SceneEntity, SceneInstanceChild, TransformSnapshot, source_files,
};
use gameplay_runtime::components::PlatformBody;
use gameplay_runtime::{
    GameplayComponents, JumpState, MatchState, MovementOwner, PlayerController,
    advance_world_step_clock, jump::capture_jump_edge_system, match_outcome_system,
    pickup_collision_system, player_movement_system, reset_match_state,
};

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
// below. The WASM export `get_tunable_baselines_wasm` lives in
// `editor-application::wasm` (reads from the session). No more dual-write.

/// Capture tunable baselines synchronously from `SCENE_DOC`.
///
/// This function reads the current scene document and uses `project_instances`
/// to derive baseline values WITHOUT needing a Bevy world / query. It can be
/// called from `enter_play_mode` in `wasm.rs` before setting the
/// `PlayModeRequest`, ensuring baselines are available immediately.
///
/// Returns a JSON string: `BTreeMap<String, serde_json::Value>` keyed by
/// `stable_id`.
pub fn capture_baselines_from_scene_doc() -> String {
    use crate::instance_projection::project_instances;
    use crate::state::with_asset_body_cache;
    use std::collections::BTreeMap;

    let doc = crate::scene_session::snapshot_active_doc();
    let doc = match doc {
        Some(d) => d,
        None => return String::new(),
    };

    let resolver = |asset_ref: &crate::scene_asset::AssetReference| -> Option<crate::scene_asset::SceneAssetDocument> {
        with_asset_body_cache(|cache| cache.get(asset_ref.as_str()).cloned())
    };

    let projected = project_instances(&doc, &resolver);
    let mut baselines: BTreeMap<String, serde_json::Value> = BTreeMap::new();

    for preview in projected {
        let mut merged = serde_json::Map::new();
        for comp in &preview.component_values {
            if let Some(obj) = comp.values.as_object() {
                let nested: serde_json::Map<String, serde_json::Value> =
                    obj.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
                merged.insert(comp.type_id.as_str().to_string(), serde_json::Value::Object(nested));
            }
        }
        baselines.insert(
            preview.stable_id.as_str().to_string(),
            serde_json::Value::Object(merged),
        );
    }

    serde_json::to_string(&baselines).unwrap_or_default()
}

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

use editor_model::ports::StoreError;
use editor_model::texture_profile::{
    ProfileEvaluation, SamplerFilter, TextureProfileMetadata, evaluate_texture_profile,
};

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

/// Outcome of reading the texture-profile sidecar for one asset (TASK-414).
///
/// Before, every failure mode collapsed into `None` — the same value as a
/// legitimate absence — so an unreadable or corrupt sidecar was
/// indistinguishable from an asset that simply has no profile.
#[derive(Debug, Clone, PartialEq, Eq)]
enum TextureProfileRead {
    /// No usable profile because none is recorded: the sidecar is missing
    /// (`NotFound`), carries no `texture_profile` field, or carries `null`.
    Absent,
    /// A recorded profile that deserialized successfully.
    Present(TextureProfileMetadata),
    /// A sidecar exists (or was expected) but could not be used. `reason`
    /// is `"read_error"`, `"invalid_json"`, or `"invalid_profile"`;
    /// `detail` carries the underlying store/parse error.
    Failed {
        reason: &'static str,
        detail: String,
    },
}

/// TASK-656: the per-asset image/profile registry lives in the
/// sibling `preview_diagnostics` module (registered here so the
/// crate root stays untouched); `SpriteDiagnostics` composes it and
/// keeps this unit's remaining concerns (invalidations, material /
/// instance-projection diagnostics, warnings, bridge publication).
#[path = "preview_diagnostics.rs"]
mod preview_diagnostics;

use preview_diagnostics::ImageProfileDiagnostics;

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
        let entry = SpriteMaterialDiagnostic {
            entity: entity.to_string(),
            preset: preset.to_string(),
            error: error.to_string(),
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

fn warn_texture_profile_fallback(asset: &str, entity_label: &str, reason: &str) {
    let msg = format!(
        "[editor-bevy] Sprite2D asset '{}' on {} texture profile not applied ({}); showing original with default sampling",
        asset, entity_label, reason
    );
    #[cfg(target_arch = "wasm32")]
    web_sys::console::warn_1(&JsValue::from_str(&msg));
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{}", msg);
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

fn warn_sprite_image_failure(asset: &str, entity_label: &str, error: &str) {
    let msg = format!(
        "[editor-bevy] Sprite2D asset '{}' on {} could not be loaded: {}; showing magenta fallback",
        asset, entity_label, error
    );
    #[cfg(target_arch = "wasm32")]
    web_sys::console::warn_1(&JsValue::from_str(&msg));
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{}", msg);
}

// TASK-411 note: pending sprite-image invalidations are queued on
// the owning world's `SpriteDiagnostics` (`queue_invalidation` /
// `queue_invalidate_all`) and drained by `rebuild_preview_world`.

/// Bevy resource holding decoded sprite images shared across respawns.
///
/// Handles are inserted into `Assets<Image>` once per asset and reused by
/// every entity (direct or instanced) referencing it, so Play/Stop cycles
/// and rebuilds neither re-decode nor accumulate duplicate asset entries.
/// Failures are cached too (no repeated store reads or warn spam per
/// rebuild); hot-reload invalidations drop entries (and free the asset).
#[derive(Resource, Default)]
pub struct SpriteImageCache {
    handles: HashMap<String, Handle<Image>>,
    failures: HashMap<String, String>,
}

impl SpriteImageCache {
    /// Drop the cached resolution for one asset, freeing its `Image` asset.
    pub fn invalidate(
        &mut self,
        asset: &str,
        images: &mut Assets<Image>,
        diagnostics: &mut SpriteDiagnostics,
    ) {
        if let Some(handle) = self.handles.remove(asset) {
            images.remove(handle.id());
        }
        self.failures.remove(asset);
        diagnostics.clear_image(asset);
        diagnostics.clear_profile(asset);
    }

    /// Drop every cached resolution and free all `Image` assets.
    pub fn invalidate_all(
        &mut self,
        images: &mut Assets<Image>,
        diagnostics: &mut SpriteDiagnostics,
    ) {
        let handles: Vec<_> = self.handles.values().map(|h| h.id()).collect();
        for id in handles {
            images.remove(id);
        }
        self.handles.clear();
        self.failures.clear();
        diagnostics.clear_image_and_profile();
    }

    /// Number of successfully resolved (cached) sprite images.
    pub fn resolved_count(&self) -> usize {
        self.handles.len()
    }
}

/// Drain this world's queued hot-reload invalidations.
fn drain_sprite_image_invalidations(
    images: &mut Assets<Image>,
    cache: &mut SpriteImageCache,
    diagnostics: &mut SpriteDiagnostics,
) {
    let (invalidate_all, pending) = diagnostics.take_invalidations();
    if invalidate_all {
        cache.invalidate_all(images, diagnostics);
    }
    for asset in pending {
        cache.invalidate(&asset, images, diagnostics);
    }
}

/// Store path for an editorial Sprite2D asset reference. The reference is the
/// asset file id (`AssetFileId`); bytes live under `resources/<id>` in the
/// project store. A leading `resources/` prefix is tolerated, not duplicated.
pub(crate) fn sprite_asset_store_path(asset: &str) -> String {
    let id = asset.strip_prefix("resources/").unwrap_or(asset);
    format!("resources/{}", id)
}

/// Read asset bytes from the registered project store (OPFS mirror).
fn read_sprite_asset_bytes(asset: &str) -> Result<Vec<u8>, String> {
    let store = crate::ports_bridge::with_project_store()
        .ok_or_else(|| "project store unavailable".to_string())?;
    let path = sprite_asset_store_path(asset);
    store.read(&path).map_err(|e| e.to_string())
}

/// Decode PNG bytes into a Bevy `Image` (sRGB, matching the asset loader)
/// with the given sampler. The pixel buffer is never transformed here.
fn decode_sprite_png(bytes: &[u8], sampler: bevy::image::ImageSampler) -> Result<Image, String> {
    const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if !bytes.starts_with(&PNG_MAGIC) {
        return Err("unsupported image format (preview decodes PNG only)".to_string());
    }
    Image::from_buffer(
        bytes,
        bevy::image::ImageType::Format(bevy::image::ImageFormat::Png),
        bevy::image::CompressedImageFormats::default(),
        true,
        sampler,
        bevy::asset::RenderAssetUsages::default(),
    )
    .map_err(|e| e.to_string())
}

/// Map a pure sampler filter to the Bevy 0.20 image sampler.
fn image_sampler_for(filter: SamplerFilter) -> bevy::image::ImageSampler {
    match filter {
        SamplerFilter::Nearest => bevy::image::ImageSampler::nearest(),
        SamplerFilter::Linear => bevy::image::ImageSampler::linear(),
    }
}

/// Read the texture profile recorded in the asset sidecar
/// (`resources/<id>.meta.json`, `texture_profile` field), if any.
///
/// TASK-414: the outcome distinguishes a legitimate absence (missing
/// sidecar, or a sidecar without the field / with `null` — the asset
/// predates profiling) from a failure (store read error, invalid JSON, or
/// a profile that fails to deserialize). Failures preserve the cause in
/// `detail` instead of silently degrading to "no profile".
fn read_texture_profile(asset: &str) -> TextureProfileRead {
    let Some(store) = crate::ports_bridge::with_project_store() else {
        return TextureProfileRead::Failed {
            reason: "read_error",
            detail: "project store unavailable".to_string(),
        };
    };
    let meta_path = format!("{}.meta.json", sprite_asset_store_path(asset));
    texture_profile_from_sidecar_read(store.read(&meta_path))
}

/// Classify one sidecar store read into a [`TextureProfileRead`] (TASK-414).
///
/// `NotFound` is a legitimate absence; any other store error is a
/// `read_error` carrying the store's message. Bytes that are not JSON are
/// `invalid_json`; JSON whose `texture_profile` does not deserialize (or
/// whose root is not an object) is `invalid_profile`.
fn texture_profile_from_sidecar_read(read: Result<Vec<u8>, StoreError>) -> TextureProfileRead {
    let bytes = match read {
        Ok(bytes) => bytes,
        Err(StoreError::NotFound(_)) => return TextureProfileRead::Absent,
        Err(error) => {
            return TextureProfileRead::Failed {
                reason: "read_error",
                detail: error.to_string(),
            };
        }
    };
    let value: serde_json::Value = match serde_json::from_slice(&bytes) {
        Ok(value) => value,
        Err(error) => {
            return TextureProfileRead::Failed {
                reason: "invalid_json",
                detail: error.to_string(),
            };
        }
    };
    if !value.is_object() {
        return TextureProfileRead::Failed {
            reason: "invalid_profile",
            detail: "sidecar root is not an object".to_string(),
        };
    }
    match value.get("texture_profile") {
        None | Some(serde_json::Value::Null) => TextureProfileRead::Absent,
        Some(raw) => match serde_json::from_value(raw.clone()) {
            Ok(metadata) => TextureProfileRead::Present(metadata),
            Err(error) => TextureProfileRead::Failed {
                reason: "invalid_profile",
                detail: error.to_string(),
            },
        },
    }
}

/// Whether a derived asset referenced by profile metadata exists in the store.
fn sprite_derived_exists(derived: &str) -> bool {
    crate::ports_bridge::with_project_store()
        .and_then(|store| store.exists(&sprite_asset_store_path(derived)).ok())
        .unwrap_or(false)
}

/// Effective sampler for one resolution: the profile's filter when the
/// profile is fresh, otherwise the Bevy default (original pixels unchanged).
/// Stale/missing outcomes are warned and recorded as profile diagnostics.
///
/// TASK-414: a legitimate absence keeps the default sampler and records
/// no diagnostic (clearing any prior failure entry for the asset); a
/// sidecar read/parse failure records a distinct non-applied diagnostic
/// whose `reason`/`detail` carry the cause — still with the default
/// sampler, so the original always renders.
fn texture_sampler_for(
    asset: &str,
    entity_label: &str,
    bytes: &[u8],
    diagnostics: &mut SpriteDiagnostics,
    read_profile: &dyn Fn(&str) -> TextureProfileRead,
    derived_exists: &dyn Fn(&str) -> bool,
) -> bevy::image::ImageSampler {
    let metadata = match read_profile(asset) {
        TextureProfileRead::Absent => {
            diagnostics.clear_profile(asset);
            return bevy::image::ImageSampler::default();
        }
        TextureProfileRead::Failed { reason, detail } => {
            warn_texture_profile_fallback(asset, entity_label, &format!("{reason}: {detail}"));
            diagnostics.record_profile(TextureProfileDiagnostic {
                asset: asset.to_string(),
                profile: String::new(),
                profile_version: 0,
                applied: false,
                filter: "default".to_string(),
                reason: reason.to_string(),
                detail,
            });
            return bevy::image::ImageSampler::default();
        }
        TextureProfileRead::Present(metadata) => metadata,
    };
    let current_fingerprint = editor_model::texture_profile::compute_fingerprint(bytes);
    let base = TextureProfileDiagnostic {
        asset: asset.to_string(),
        profile: metadata.profile.as_str().to_string(),
        profile_version: metadata.profile_version,
        applied: false,
        filter: "default".to_string(),
        reason: String::new(),
        detail: String::new(),
    };
    match evaluate_texture_profile(&metadata, &current_fingerprint, derived_exists) {
        ProfileEvaluation::Applied { filter } => {
            diagnostics.record_profile(TextureProfileDiagnostic {
                applied: true,
                filter: filter.as_str().to_string(),
                ..base
            });
            image_sampler_for(filter)
        }
        ProfileEvaluation::StaleSource {
            recorded_fingerprint,
            current_fingerprint,
        } => {
            warn_texture_profile_fallback(asset, entity_label, "source changed");
            diagnostics.record_profile(TextureProfileDiagnostic {
                reason: "source_changed".to_string(),
                detail: format!(
                    "recorded fingerprint {recorded_fingerprint} != current {current_fingerprint}"
                ),
                ..base
            });
            bevy::image::ImageSampler::default()
        }
        ProfileEvaluation::MissingDerived { derived } => {
            warn_texture_profile_fallback(
                asset,
                entity_label,
                &format!("derived asset '{}' missing", derived),
            );
            diagnostics.record_profile(TextureProfileDiagnostic {
                reason: "derived_missing".to_string(),
                detail: format!("derived asset '{derived}' missing"),
                ..base
            });
            bevy::image::ImageSampler::default()
        }
    }
}

fn resolve_sprite_image_with(
    asset: &str,
    entity_label: &str,
    images: &mut Assets<Image>,
    cache: &mut SpriteImageCache,
    diagnostics: &mut SpriteDiagnostics,
    read_bytes: &dyn Fn(&str) -> Result<Vec<u8>, String>,
    read_profile: &dyn Fn(&str) -> TextureProfileRead,
    derived_exists: &dyn Fn(&str) -> bool,
) -> Option<Handle<Image>> {
    if let Some(handle) = cache.handles.get(asset) {
        return Some(handle.clone());
    }
    if let Some(error) = cache.failures.get(asset) {
        // TASK-382: a cached failure normally stays silent (no warn
        // spam per rebuild), but its diagnostic must be re-recorded so
        // a still-referenced missing asset keeps warning — e.g. after
        // TASK-382 pruning removed the diagnostic while the asset was
        // unreferenced and the sprite later references it again.
        // `SpriteDiagnostics::record_image` dedupes by asset.
        let error = error.clone();
        diagnostics.record_image(asset, &error);
        return None;
    }
    let bytes = match read_bytes(asset) {
        Ok(bytes) => bytes,
        Err(error) => {
            warn_sprite_image_failure(asset, entity_label, &error);
            diagnostics.record_image(asset, &error);
            cache.failures.insert(asset.to_string(), error);
            return None;
        }
    };
    let sampler = texture_sampler_for(
        asset,
        entity_label,
        &bytes,
        diagnostics,
        read_profile,
        derived_exists,
    );
    match decode_sprite_png(&bytes, sampler) {
        Ok(image) => {
            // TASK-124: a now-resolving asset (e.g. after hot-reload fix)
            // must no longer surface as a preview warning.
            diagnostics.clear_image(asset);
            let handle = images.add(image);
            cache.handles.insert(asset.to_string(), handle.clone());
            Some(handle)
        }
        Err(error) => {
            warn_sprite_image_failure(asset, entity_label, &error);
            diagnostics.record_image(asset, &error);
            cache.failures.insert(asset.to_string(), error);
            None
        }
    }
}

/// Resolve a Sprite2D asset reference to a shared Bevy `Image` handle via
/// the project store. Returns `None` on failure (diagnostic recorded).
fn resolve_sprite_image(
    asset: &str,
    entity_label: &str,
    images: &mut Assets<Image>,
    cache: &mut SpriteImageCache,
    diagnostics: &mut SpriteDiagnostics,
) -> Option<Handle<Image>> {
    resolve_sprite_image_with(
        asset,
        entity_label,
        images,
        cache,
        diagnostics,
        &read_sprite_asset_bytes,
        &read_texture_profile,
        &sprite_derived_exists,
    )
}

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
use crate::sprite_materials::attach_sprite_material;
pub use crate::sprite_materials::{
    SpriteDissolveMaterial, SpriteFlashMaterial, SpriteMaterialDiagnostic,
};
use editor_model::sprite_material::{ParsedSpriteMaterial, SpriteMaterialPreset};

/// JS probe: current sprite-material diagnostics as a JSON array string.
#[wasm_bindgen]
pub fn get_sprite_material_diagnostics() -> String {
    serde_json::to_string(&published_sprite_material_diagnostics())
        .unwrap_or_else(|_| "[]".to_string())
}

// ─────────────────────────────────────────────────────────────────────────────
// Animation clips over a regular atlas (TASK-59, B20-04) — zone: atlas/playback
// ─────────────────────────────────────────────────────────────────────────────
//
// Editorial model (see `editor_model::animation_clip`): clips are named
// scene-level definitions (atlas ref, frame rects, per-frame duration, loop)
// persisted in the scene's optional `animation_clips` key. An entity binds a
// clip through its `editor.Sprite2D` values: `"clip": "<name>"` plus optional
// `"clip_auto_play": bool` (default true). Playback state is ephemeral preview
// state keyed by stable entity id and is never written to the document.
//
// Semantics:
// - Authoring (no playback state): an unbound sprite — or a bound sprite
//   with `clip_auto_play: false` — renders exactly as authored (full image
//   or color quad, `rect: None`). A bound auto-play sprite instead renders
//   its clip's first frame as a static poster (TASK-150/F-17, extended by
//   TASK-169): spawn applies it before the sprite enters the world, so the
//   first Edit frame after a load never flashes the whole sheet.
// - Playing: `advance_animation_clips` swaps in the clip's atlas image and
//   the current frame rect, advancing by `frame_duration_ms` per frame.
//   Looping clips wrap; non-looping clips hold the last frame and finish.
// - Stop (explicit `stop_animation_clip`, or Play→Edit transition): the
//   playback state is dropped. An auto-play binding then falls back to
//   the frame-0 poster (TASK-169) — never the whole sheet; only a
//   `clip_auto_play=false` binding gets its authored sprite restored.
//   Pause is different: it keeps the live state frozen on the current
//   frame until Resume/Seek/Start/SetClip.
// - Each entity owns an independent playback state, so two entities sharing
//   one clip definition advance independently.
// - `AnimRequest::SetClip` is the consumer port for TASK-60's logic
//   `SetAnimation` intent (`actuator.set_animation`, bus field `"animation"`):
//   the logic evaluator submits it, the actuator consumers queue it here,
//   and this playback system drains it. Timed clip markers crossed during
//   natural playback emit `SensorEvent`s that re-dirty the entity's logic
//   binding, so graphs consume them via `sensor.animation_marker`.
//
// Merge note (TASK-58 + TASK-59 rebase): this zone sits after the TASK-58
// sprite-material zone above; spawn wires both the material preset and the
// clip binding from the same Sprite2D values. Playback swaps image/rect and
// leaves any attached SpriteMaterial component untouched.

use editor_model::animation_clip::{AnimationClip, AtlasRect};

/// Stable-id key of a preview entity that carries an animation binding
/// (authored entities: the entity id; instance children: `stable/local`).
#[derive(Component, Clone)]
pub struct SceneStableId(pub String);

/// Per-entity animation binding captured at spawn: the bound clip name, the
/// scene clip definitions snapshot to resolve playback through, and the
/// authored sprite appearance restored on the no-poster paths
/// (`clip_auto_play=false`, or the bound clip definition has vanished).
#[derive(Component, Clone)]
pub struct AnimationBinding {
    pub clip_name: String,
    pub auto_play: bool,
    pub authored_asset: String,
    pub authored_image: Handle<Image>,
    pub authored_color: Color,
    pub authored_custom_size: Option<Vec2>,
    pub clips: Vec<AnimationClip>,
}

/// Ephemeral playback state for one entity (never persisted).
#[derive(Debug, Clone)]
pub struct AnimPlaybackState {
    pub clip_name: String,
    pub elapsed_ms: f64,
    pub playing: bool,
    pub finished: bool,
    pub frame_index: Option<usize>,
    /// Total marker crossings emitted since this playback started (TASK-60).
    pub marker_fires: u64,
    /// Most recently crossed marker name, if any (TASK-60 probe surface).
    pub last_marker: Option<String>,
    /// True when this state's clip was chosen by an explicit SetClip
    /// intent (logic SetAnimation), not derived from the entity
    /// binding. Binding rebinds (TASK-120) must never override it.
    pub intent_clip: bool,
}

/// Playback control intent queued from JS/WASM or future logic dispatch and
/// drained by `advance_animation_clips` on the preview thread.
///
/// Serialized across the JS bridge staging slot (see
/// [`AnimationPlayback::drain_bridge_requests`]); the variants below are
/// the wire shape, so renaming one is a WASM contract change.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AnimRequest {
    /// (Re)start the entity's bound clip from frame 0.
    Start { entity: String },
    /// Stop playback. In Edit an auto-play binding then shows its clip's
    /// first frame as a static poster (TASK-169); a `clip_auto_play=false`
    /// binding shows its authored sprite.
    Stop { entity: String },
    /// Set the playback clock to `elapsed_ms` and resume playing.
    Seek { entity: String, elapsed_ms: f64 },
    /// Freeze the playback clock in place, keeping frame and elapsed time
    /// (TASK-60 marker semantics: nothing emits while paused).
    Pause { entity: String },
    /// Continue a paused playback from its frozen clock (TASK-60).
    Resume { entity: String },
    /// Switch the entity to another defined clip from frame 0 (TASK-60 port).
    SetClip { entity: String, clip_name: String },
    /// Drop the live playback states of the named entities, whatever is
    /// spawned (TASK-423): clip deletion and sprite-binding changes
    /// invalidate live playback immediately at bridge-call time; queued
    /// here because the bridge cannot reach the world's resource, and
    /// applied before any per-entity request of the same drain (the
    /// same relative order the old synchronous removal had).
    ForgetStates { entities: Vec<String> },
    /// Rename the clip of the named entities' live playback states
    /// (TASK-423, bridge `rename_animation_clip`): states keep playing
    /// under the new name.
    RenameStates {
        entities: Vec<String>,
        new_name: String,
    },
}

impl AnimRequest {
    /// Owning entity key for the per-entity drain, or `None` for the
    /// global state ops (`ForgetStates`/`RenameStates`, applied to the
    /// whole batch before the per-entity pass).
    fn entity(&self) -> Option<&str> {
        match self {
            AnimRequest::Start { entity }
            | AnimRequest::Stop { entity }
            | AnimRequest::Seek { entity, .. }
            | AnimRequest::Pause { entity }
            | AnimRequest::Resume { entity }
            | AnimRequest::SetClip { entity, .. } => Some(entity),
            AnimRequest::ForgetStates { .. } | AnimRequest::RenameStates { .. } => None,
        }
    }
}

/// TASK-423: per-world owner of animation playback requests and live
/// playback states.
///
/// Before: two `thread_local!` cells (`ANIMATION_REQUESTS`,
/// `ANIMATION_PLAYBACK_STATES`) shared by every Bevy world on the
/// thread, so two worlds in one thread drained each other's intents
/// and mixed playback states. Now each world owns one
/// `AnimationPlayback` resource (installed beside `SpriteDiagnostics`
/// in `start_engine`, TASK-411 pattern); the playback system and the
/// logic actuator consumers receive it as a system parameter.
///
/// The JS bridge cannot reach a world's resource from a free
/// `#[wasm_bindgen]` control, so bridge controls stage requests in
/// the installed `EditorSession` (`pending_animation_requests`, same
/// stance as the hot-reload request queue) and the owning world
/// drains that staging into its resource every frame
/// ([`AnimationPlayback::drain_bridge_requests`]); symmetrically the
/// world publishes its states snapshot into the session for the
/// `get_animation_state` probe (`publish_to_session`, same stance as
/// `SpriteDiagnostics::publish_to_session`). There is no second
/// global registry: the resource is canonical inside the world, the
/// session holds only transient bridge staging/views of the single
/// production preview instance.
///
/// Kept in this module on purpose (TASK-423): playback is coupled to
/// the spawn-time binding capture, poster application and sprite
/// resolution helpers above/below, so — unlike sprite materials
/// (TASK-413) — no cleaner seam emerged for a separate module.
#[derive(Resource, Default)]
pub struct AnimationPlayback {
    /// Queued playback intents drained by `advance_animation_clips`.
    requests: Vec<AnimRequest>,
    /// Live playback states by stable entity key.
    states: HashMap<String, AnimPlaybackState>,
}

impl AnimationPlayback {
    /// Queue one playback intent for this world's next advance.
    pub(crate) fn queue(&mut self, request: AnimRequest) {
        self.requests.push(request);
    }

    /// Drop every queued-but-undrained intent (TASK-626): on Play exit
    /// / attempt teardown, intents produced by the ending attempt must
    /// not be consumed by the next one.
    pub(crate) fn clear_pending_requests(&mut self) {
        self.requests.clear();
    }

    fn take_requests(&mut self) -> Vec<AnimRequest> {
        std::mem::take(&mut self.requests)
    }

    /// Drop the live states of the named entities (clip deletion /
    /// binding change invalidation; see `AnimRequest::ForgetStates`).
    pub(crate) fn forget_states(&mut self, entities: &[String]) {
        for entity in entities {
            self.states.remove(entity);
        }
    }

    /// Rename the clip of the named entities' live states, preserving
    /// clock and play intent (`AnimRequest::RenameStates`).
    pub(crate) fn rename_states(&mut self, entities: &[String], new_name: &str) {
        for entity in entities {
            if let Some(state) = self.states.get_mut(entity) {
                state.clip_name = new_name.to_string();
            }
        }
    }

    fn clear_states(&mut self) {
        self.states.clear();
    }

    /// Drain the JS-bridge staging slot into this world's request
    /// queue (appended after any already-queued intents, preserving
    /// FIFO across bridge and logic producers). Malformed staged
    /// values are diagnosed and dropped. No session installed (native
    /// test worlds) is a no-op: bridge controls already warned when
    /// they staged.
    fn drain_bridge_requests(&mut self) {
        let staged = crate::ports_bridge::with_runtime_mut(|sess| {
            std::mem::take(&mut sess.preview_inspector_mut().pending_animation_requests)
        })
        .unwrap_or_default();
        for value in staged {
            match serde_json::from_value::<AnimRequest>(value) {
                Ok(request) => self.requests.push(request),
                Err(error) => warn_animation_clip(&format!(
                    "[editor-bevy] malformed staged animation request dropped: {error}"
                )),
            }
        }
    }

    /// Publish this world's playback-state snapshot into the installed
    /// `EditorSession` for the `get_animation_state` probe (same
    /// shape the probe has always returned). No-op when no session is
    /// installed. Called by `advance_animation_clips` every run.
    pub fn publish_to_session(&self) {
        let mut entities: Vec<&String> = self.states.keys().collect();
        entities.sort();
        let snapshot: Vec<serde_json::Value> = entities
            .into_iter()
            .map(|entity| {
                let state = &self.states[entity];
                serde_json::json!({
                    "entity": entity,
                    "clip": state.clip_name,
                    "playing": state.playing,
                    "finished": state.finished,
                    "frame_index": state.frame_index,
                    "elapsed_ms": state.elapsed_ms,
                    "marker_fires": state.marker_fires,
                    "last_marker": state.last_marker,
                })
            })
            .collect();
        let _ = crate::ports_bridge::with_runtime_mut(|sess| {
            sess.preview_inspector_mut().animation_playback_states = snapshot;
        });
    }
}

/// TASK-169 poster gate: an auto-play binding ALWAYS shows its clip's
/// first frame whenever no playback state renders it (spawn, explicit
/// Stop, and Play exit included — no stopped registry turns the poster
/// off any more).
/// `clip_auto_play: false` bindings keep the authored sprite, matching
/// their Play still. Undefined/empty clips leave the sprite untouched
/// inside `apply_clip_poster_frame`.
fn should_show_clip_poster(binding: &AnimationBinding) -> bool {
    binding.auto_play
}

/// Stage one playback intent from a free JS/WASM bridge control into
/// the installed `EditorSession` (see [`AnimationPlayback`]); the
/// owning world's playback system drains the staging into its
/// resource. Without a session there is no preview world to receive
/// the intent, so it is diagnosed and dropped instead of queued into
/// shared thread state.
fn queue_bridge_animation_request(request: AnimRequest) {
    let value = serde_json::to_value(&request).expect("AnimRequest serializes (round-trip tested)");
    let staged = crate::ports_bridge::with_runtime_mut(|sess| {
        sess.preview_inspector_mut()
            .pending_animation_requests
            .push(value);
    });
    if staged.is_none() {
        warn_animation_clip(
            "[editor-bevy] animation request dropped: no editor session installed \
             (no preview world to receive it)",
        );
    }
}

/// Queue a logic-driven clip switch (`actuator.set_animation` consumer side,
/// TASK-60) into the owning world's playback resource. Shared by the
/// play-mode and edit-preview actuator consumers so both resolve the
/// intent through the same drained queue.
pub(crate) fn queue_logic_set_clip(
    playback: &mut AnimationPlayback,
    entity_key: &str,
    clip_name: &str,
) {
    playback.queue(AnimRequest::SetClip {
        entity: entity_key.to_string(),
        clip_name: clip_name.to_string(),
    });
}

/// Parse the clip binding from `editor.Sprite2D` values:
/// `{ "clip": "<name>", "clip_auto_play": bool }` (auto-play defaults true).
fn parse_sprite_clip_binding(values: &serde_json::Value) -> Option<(String, bool)> {
    let name = values.get("clip")?.as_str()?.trim();
    if name.is_empty() {
        return None;
    }
    let auto_play = values
        .get("clip_auto_play")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    Some((name.to_string(), auto_play))
}

/// Convert an authored atlas rect (top-left origin, pixels) to a Bevy sprite
/// rect. Bevy UV origin is the image's top-left texel, so no Y flip applies.
fn atlas_rect_to_bevy(rect: AtlasRect) -> Rect {
    Rect::new(
        rect.x as f32,
        rect.y as f32,
        (rect.x + rect.w) as f32,
        (rect.y + rect.h) as f32,
    )
}

pub(crate) fn warn_animation_clip(message: &str) {
    #[cfg(target_arch = "wasm32")]
    web_sys::console::warn_1(&JsValue::from_str(message));
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{}", message);
}

/// Build the playback binding for a freshly spawned sprite, if its Sprite2D
/// values name a clip the scene defines. The authored appearance is captured
/// for the no-poster paths (`clip_auto_play=false`; vanished clip definition).
fn build_animation_binding(
    values: &serde_json::Value,
    authored: &Sprite,
    clips: &[AnimationClip],
    entity_label: &str,
) -> Option<AnimationBinding> {
    let (clip_name, auto_play) = parse_sprite_clip_binding(values)?;
    if !clips.iter().any(|c| c.name == clip_name) {
        warn_animation_clip(&format!(
            "[editor-bevy] Sprite2D clip '{}' on {} is not defined in the scene; showing authored sprite",
            clip_name, entity_label
        ));
        return None;
    }
    Some(AnimationBinding {
        clip_name,
        auto_play,
        authored_asset: values
            .get("asset")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string(),
        authored_image: authored.image.clone(),
        authored_color: authored.color,
        authored_custom_size: authored.custom_size,
        clips: clips.to_vec(),
    })
}

fn restore_authored_sprite(sprite: &mut Sprite, binding: &AnimationBinding) {
    sprite.image = binding.authored_image.clone();
    sprite.color = binding.authored_color;
    sprite.custom_size = binding.authored_custom_size;
    sprite.rect = None;
}

/// TASK-150 (F-17): apply the bound clip's FIRST frame to `sprite` as a
/// static poster — the same atlas-image/rect swap playback performs for
/// frame 0, without creating any playback state. Spawn calls this before
/// inserting the sprite so the very first rendered frame after a scene
/// load already shows one frame, never the whole sheet; the Edit
/// no-state path in `advance_animation_clips` re-applies it so the poster
/// stays stable. An undefined/empty bound clip leaves the authored
/// sprite untouched.
fn apply_clip_poster_frame(
    sprite: &mut Sprite,
    binding: &AnimationBinding,
    images: &mut Assets<Image>,
    cache: &mut SpriteImageCache,
    diagnostics: &mut SpriteDiagnostics,
    entity_label: &str,
) {
    let Some(clip) = binding.clips.iter().find(|c| c.name == binding.clip_name) else {
        return;
    };
    let Some(frame) = clip.frames.first().copied() else {
        return;
    };
    let atlas_asset = if clip.atlas.is_empty() {
        binding.authored_asset.clone()
    } else {
        clip.atlas.clone()
    };
    if !atlas_asset.is_empty() {
        if let Some(handle) =
            resolve_sprite_image(&atlas_asset, entity_label, images, cache, diagnostics)
        {
            sprite.image = handle;
            sprite.custom_size = None;
        }
    }
    sprite.rect = Some(atlas_rect_to_bevy(frame));
}

/// Queue: (re)start an entity's bound clip. Drained by the playback system.
#[wasm_bindgen]
pub fn start_animation_clip(entity_id: &str) {
    queue_bridge_animation_request(AnimRequest::Start {
        entity: entity_id.to_string(),
    });
}

/// Queue: stop an entity's playback. In Edit an auto-play binding then
/// shows its clip's first frame as a static poster (TASK-169); a
/// `clip_auto_play=false` binding restores its authored sprite.
#[wasm_bindgen]
pub fn stop_animation_clip(entity_id: &str) {
    queue_bridge_animation_request(AnimRequest::Stop {
        entity: entity_id.to_string(),
    });
}

/// Queue: seek an entity's playback clock to `elapsed_ms` and resume.
#[wasm_bindgen]
pub fn seek_animation_clip(entity_id: &str, elapsed_ms: f64) {
    queue_bridge_animation_request(AnimRequest::Seek {
        entity: entity_id.to_string(),
        elapsed_ms: elapsed_ms.max(0.0),
    });
}

/// Queue: pause an entity's playback clock in place (TASK-60 marker
/// semantics: nothing emits while paused; resume continues from here).
#[wasm_bindgen]
pub fn pause_animation_clip(entity_id: &str) {
    queue_bridge_animation_request(AnimRequest::Pause {
        entity: entity_id.to_string(),
    });
}

/// Queue: resume a paused entity's playback from its frozen clock.
#[wasm_bindgen]
pub fn resume_animation_clip(entity_id: &str) {
    queue_bridge_animation_request(AnimRequest::Resume {
        entity: entity_id.to_string(),
    });
}

/// Queue: switch an entity to another scene-defined clip from frame 0.
/// This is the TASK-60 `SetAnimation` port: the intent queue drains
/// through the playback system; logic emits it through
/// `actuator.set_animation` (see `queue_logic_set_clip`).
#[wasm_bindgen]
pub fn set_animation_clip(entity_id: &str, clip_name: &str) {
    queue_bridge_animation_request(AnimRequest::SetClip {
        entity: entity_id.to_string(),
        clip_name: clip_name.to_string(),
    });
}

/// JS probe: live playback state for one entity key as a JSON object string.
///
/// Reads the snapshot the owning preview world publishes into the
/// installed session every frame it advances (TASK-423, same stance
/// as the sprite diagnostics probes); an entity with no live state —
/// or no session/world yet — reads as the null state below.
#[wasm_bindgen]
pub fn get_animation_state(entity_id: &str) -> String {
    let published = crate::ports_bridge::with_runtime_mut(|sess| {
        sess.preview_inspector_mut()
            .animation_playback_states
            .clone()
    })
    .unwrap_or_default();
    let state = published
        .iter()
        .find(|entry| entry.get("entity").and_then(|e| e.as_str()) == Some(entity_id));
    match state {
        Some(state) => state.to_string(),
        None => serde_json::json!({
            "entity": entity_id,
            "clip": null,
            "playing": false,
            "finished": false,
            "frame_index": null,
            "elapsed_ms": 0.0,
            "marker_fires": 0,
            "last_marker": null,
        })
        .to_string(),
    }
}

/// Create or replace a scene animation clip from its JSON definition
/// (`AnimationClip` shape). Returns a JSON result object string.
#[wasm_bindgen]
pub fn upsert_animation_clip(clip_json: &str) -> String {
    let clip: AnimationClip = match serde_json::from_str(clip_json) {
        Ok(clip) => clip,
        Err(e) => {
            return serde_json::json!({ "ok": false, "error": format!("invalid clip JSON: {e}") })
                .to_string();
        }
    };
    if let Err(error) = clip.validate() {
        return serde_json::json!({ "ok": false, "error": error }).to_string();
    }
    let stored = crate::scene_session::with_active_doc_mut(|doc| {
        doc.upsert_animation_clip(clip.clone());
        doc.animation_clip(&clip.name)
    });
    match stored {
        Some(Some(clip)) => {
            mark_dirty();
            serde_json::json!({ "ok": true, "clip": clip }).to_string()
        }
        _ => serde_json::json!({ "ok": false, "error": "no active scene loaded" }).to_string(),
    }
}

/// JS probe: the active scene's animation clip definitions as a JSON array.
#[wasm_bindgen]
pub fn get_animation_clips() -> String {
    let clips = crate::scene_session::snapshot_active_doc()
        .map(|doc| doc.animation_clips())
        .unwrap_or_default();
    serde_json::to_string(&clips).unwrap_or_else(|_| "[]".to_string())
}

/// Delete a scene animation clip definition by name (TASK-82). The
/// document mutation (definition removal + unbinding every by-name
/// Sprite2D/instance binding) is the model's shared cascade
/// (TASK-419), the same operation the native SceneService runs for
/// SDK/CLI/MCP; this adapter only adds session state: the dirty flag
/// and dropping live playback for `linked_entities`. Returns a JSON
/// result object string.
#[wasm_bindgen]
pub fn delete_animation_clip(clip_name: &str) -> String {
    let result = crate::scene_session::with_active_doc_mut(
        |doc| -> Result<(Vec<String>, Vec<String>), String> {
            let report = doc
                .remove_animation_clip_cascade(clip_name)
                .map_err(|error| error.to_string())?;
            Ok((report.linked_entities, report.linked_instances))
        },
    );
    match result {
        Some(Ok((linked_entities, linked_instances))) => {
            mark_dirty();
            // TASK-423: live-state invalidation rides the bridge queue;
            // the owning world forgets these states before its next
            // per-entity drain (same relative order as the old
            // synchronous removal, since rebuild marks the world dirty
            // either way).
            queue_bridge_animation_request(AnimRequest::ForgetStates {
                entities: linked_entities.clone(),
            });
            serde_json::json!({
                "ok": true,
                "clip": clip_name,
                "linked_entities": linked_entities,
                "linked_instances": linked_instances,
            })
            .to_string()
        }
        Some(Err(error)) => serde_json::json!({ "ok": false, "error": error }).to_string(),
        None => serde_json::json!({ "ok": false, "error": "no active scene loaded" }).to_string(),
    }
}

/// Rename a scene animation clip definition by name (TASK-94), preserving
/// the definition (frames, markers, settings) — only the name changes.
/// Every by-name binding inside the active scene document is updated in
/// the same mutation: entity Sprite2D `clip` values (`linked_entities`)
/// and Scene Instance `editor.Sprite2D.clip` overrides / instance
/// components (`linked_instances`), so no binding dangles. Logic graphs
/// are separate assets and are NOT rewritten; the result counts the
/// `actuator.set_animation` nodes in the currently loaded logic graph
/// still naming the old clip (`logic_references`) so the UI can warn
/// honestly instead of pretending they followed. Live playback states of
/// linked entities keep playing under the new name. Returns a JSON
/// result object string.
#[wasm_bindgen]
pub fn rename_animation_clip(old_name: &str, new_name: &str) -> String {
    // TASK-412: the document mutation (definition + entity/instance
    // binding propagation + validation) is the model's shared cascade,
    // the same operation the native SceneService runs for SDK/CLI/MCP.
    // This adapter only adds session state: dirty flag, live playback
    // renaming and the logic-reference count below.
    let result = crate::scene_session::with_active_doc_mut(
        |doc| -> Result<(String, Vec<String>, Vec<String>), String> {
            let report = doc
                .rename_animation_clip_cascade(old_name, new_name)
                .map_err(|error| error.to_string())?;
            if !report.renamed {
                return Err(format!(
                    "animation clip '{old_name}' already has the name '{new_name}'"
                ));
            }
            Ok((
                report.new_name,
                report.linked_entities,
                report.linked_instances,
            ))
        },
    );
    match result {
        Some(Ok((new_name, linked_entities, linked_instances))) => {
            mark_dirty();
            // TASK-423: live states keep playing under the new name via
            // the bridge queue (applied before the next per-entity
            // drain, like the old synchronous rename).
            queue_bridge_animation_request(AnimRequest::RenameStates {
                entities: linked_entities.clone(),
                new_name: new_name.clone(),
            });
            // Honest logic warning source: count (never rewrite) the
            // set_animation nodes of the loaded logic graph that still
            // name the old clip. Logic graphs are separate assets; the
            // rename must not silently claim they followed.
            let logic_references = crate::state::with_logic_graph(|graph| {
                graph.as_ref().map_or(0, |asset| {
                    asset
                        .nodes
                        .iter()
                        .filter(|node| {
                            node.node_type_id.as_str() == "actuator.set_animation"
                                && node.field_values.get("clip").and_then(|v| v.as_str())
                                    == Some(old_name)
                        })
                        .count()
                })
            });
            serde_json::json!({
                "ok": true,
                "clip": new_name.trim(),
                "old_clip": old_name,
                "linked_entities": linked_entities,
                "linked_instances": linked_instances,
                "logic_references": logic_references,
            })
            .to_string()
        }
        Some(Err(error)) => serde_json::json!({ "ok": false, "error": error }).to_string(),
        None => serde_json::json!({ "ok": false, "error": "no active scene loaded" }).to_string(),
    }
}

/// Bind (or unbind, with an empty name) a clip on an authored entity's
/// Sprite2D values. The document mutation (defined-clip validation,
/// `clip` + `clip_auto_play` write, both-keys removal on clear) is
/// the model's shared assign (TASK-419), the same operation the
/// native SceneService runs for SDK/CLI/MCP; this adapter only adds
/// session state: the dirty flag and dropping the entity's live
/// playback (below). Returns a JSON result object string.
#[wasm_bindgen]
pub fn set_sprite_animation_clip(entity_id: &str, clip_name: &str, auto_play: bool) -> String {
    let result = crate::scene_session::with_active_doc_mut(|doc| -> Result<(), String> {
        // The WASM signature carries the clip as a string: empty
        // means clear (`None`); the model trims and revalidates.
        let target = if clip_name.trim().is_empty() {
            None
        } else {
            Some(clip_name)
        };
        doc.assign_animation_clip(entity_id, target, auto_play)
            .map_err(|error| error.to_string())?;
        Ok(())
    });
    match result {
        Some(Ok(())) => {
            mark_dirty();
            // A binding change invalidates any live playback for this entity
            // so the next Play/Start rebinds against the new definition
            // (TASK-423: applied by the owning world from the bridge queue).
            queue_bridge_animation_request(AnimRequest::ForgetStates {
                entities: vec![entity_id.to_string()],
            });
            serde_json::json!({ "ok": true }).to_string()
        }
        Some(Err(error)) => serde_json::json!({ "ok": false, "error": error }).to_string(),
        None => serde_json::json!({ "ok": false, "error": "no active scene loaded" }).to_string(),
    }
}

/// Playback system (TASK-59 zone). Runs in both modes: time only advances for
/// entities whose playback state is `playing`. Play-enter auto-starts bound
/// clips with `clip_auto_play`; Play-exit clears every state. TASK-169:
/// with no live state (spawn, explicit Stop, or Play exit alike), an
/// auto-play binding keeps its clip's first frame as a static poster (see
/// `should_show_clip_poster`) — never the whole authored sheet — while a
/// `clip_auto_play=false` binding restores its authored sprite. Pause
/// keeps its live state with the clock frozen, so it never reaches the
/// no-state poster branch.
fn advance_animation_clips(
    mut commands: Commands,
    time: Res<Time>,
    play_mode: Res<PlayMode>,
    mut images: ResMut<Assets<Image>>,
    mut cache: ResMut<SpriteImageCache>,
    mut diagnostics: ResMut<SpriteDiagnostics>,
    // TASK-423: this world's playback requests + live states.
    mut playback: ResMut<AnimationPlayback>,
    mut prev_mode: Local<Option<PlayMode>>,
    mut query: Query<(
        bevy::prelude::Entity,
        &SceneStableId,
        &AnimationBinding,
        &mut Sprite,
    )>,
) {
    let mode = *play_mode;
    let entered_play = *prev_mode != Some(PlayMode::Playing) && mode == PlayMode::Playing;
    let exited_play = *prev_mode == Some(PlayMode::Playing) && mode == PlayMode::Edit;
    *prev_mode = Some(mode);

    if exited_play {
        // TASK-169: Play-exit drops every live state; the no-state path
        // below posters auto-play bindings (frame 0) and restores the
        // authored sprite only for `clip_auto_play=false` bindings.
        playback.clear_states();
    }

    // TASK-423: fold in anything the JS bridge staged since the last
    // advance (appended after already-queued intents), then take this
    // world's queue. Global state ops (Forget/Rename from clip
    // delete/rename/binding-change bridge calls) apply before any
    // per-entity intent of this drain, matching their old synchronous
    // bridge-time effect relative to queued per-entity requests.
    playback.drain_bridge_requests();
    let mut pending: Vec<AnimRequest> = Vec::new();
    for request in playback.take_requests() {
        match &request {
            AnimRequest::ForgetStates { entities } => playback.forget_states(entities),
            AnimRequest::RenameStates { entities, new_name } => {
                playback.rename_states(entities, new_name)
            }
            _ => pending.push(request),
        }
    }
    let delta_ms = time.delta_secs_f64() * 1000.0;

    for (entity, key, binding, mut sprite) in query.iter_mut() {
        let entity_key = key.0.clone();

        // Drain this entity's queued intents (TASK-60 SetAnimation lands here).
        let mut idx = 0;
        while idx < pending.len() {
            // Global ops were applied above, so every pending request
            // left here owns an entity key.
            if pending[idx].entity() != Some(entity_key.as_str()) {
                idx += 1;
                continue;
            }
            match pending.remove(idx) {
                AnimRequest::Start { .. } => {
                    playback.states.insert(
                        entity_key.clone(),
                        AnimPlaybackState {
                            clip_name: binding.clip_name.clone(),
                            elapsed_ms: 0.0,
                            playing: true,
                            finished: false,
                            frame_index: None,
                            marker_fires: 0,
                            last_marker: None,
                            intent_clip: false,
                        },
                    );
                }
                AnimRequest::Stop { .. } => {
                    // TASK-169: dropping the state is all a stop does; the
                    // no-state path below decides poster vs authored from
                    // the binding alone (auto-play ⇒ frame-0 poster).
                    playback.states.remove(&entity_key);
                }
                AnimRequest::Seek { elapsed_ms, .. } => {
                    let state = playback
                        .states
                        .entry(entity_key.clone())
                        .or_insert_with(|| AnimPlaybackState {
                            clip_name: binding.clip_name.clone(),
                            elapsed_ms: 0.0,
                            playing: true,
                            finished: false,
                            frame_index: None,
                            marker_fires: 0,
                            last_marker: None,
                            intent_clip: false,
                        });
                    // TASK-60 seek semantics: teleporting the clock is
                    // not playback. The advance below rebases `prev` to
                    // this target, so markers jumped over never fire;
                    // only the next natural crossing does.
                    state.elapsed_ms = elapsed_ms;
                    state.playing = true;
                    state.finished = false;
                }
                AnimRequest::Pause { .. } => {
                    let existed = match playback.states.get_mut(&entity_key) {
                        Some(state) => {
                            state.playing = false;
                            true
                        }
                        None => false,
                    };
                    if !existed {
                        warn_animation_clip(&format!(
                            "[editor-bevy] Pause requested for entity {} with no live playback; ignored",
                            entity_key
                        ));
                    }
                }
                AnimRequest::Resume { .. } => {
                    let existed = match playback.states.get_mut(&entity_key) {
                        Some(state) => {
                            if !state.finished {
                                state.playing = true;
                            }
                            true
                        }
                        None => false,
                    };
                    if !existed {
                        warn_animation_clip(&format!(
                            "[editor-bevy] Resume requested for entity {} with no live playback; ignored",
                            entity_key
                        ));
                    }
                }
                AnimRequest::SetClip { clip_name, .. } => {
                    if binding.clips.iter().any(|c| c.name == clip_name) {
                        playback.states.insert(
                            entity_key.clone(),
                            AnimPlaybackState {
                                clip_name,
                                elapsed_ms: 0.0,
                                playing: true,
                                finished: false,
                                frame_index: None,
                                marker_fires: 0,
                                last_marker: None,
                                intent_clip: true,
                            },
                        );
                    } else {
                        warn_animation_clip(&format!(
                            "[editor-bevy] SetAnimation clip '{}' is not defined for entity {}; ignored",
                            clip_name, entity_key
                        ));
                    }
                }
                // Defensive: global ops are drained before this loop
                // (TASK-423) and `entity()` never matches them here.
                AnimRequest::ForgetStates { .. } | AnimRequest::RenameStates { .. } => {
                    warn_animation_clip(
                        "[editor-bevy] global animation state op reached the per-entity drain; ignored",
                    );
                }
            }
        }

        if entered_play && binding.auto_play {
            playback
                .states
                .entry(entity_key.clone())
                .or_insert_with(|| AnimPlaybackState {
                    clip_name: binding.clip_name.clone(),
                    elapsed_ms: 0.0,
                    playing: true,
                    finished: false,
                    frame_index: None,
                    marker_fires: 0,
                    last_marker: None,
                    intent_clip: false,
                });
        }

        // TASK-120: a state (re)created from a stale binding (e.g. a
        // Seek draining before the respawn refreshed AnimationBinding
        // after a document clip change) must not stay trapped on the
        // old clip forever: rebind it to the current binding clip,
        // preserving clock and play intent. States switched by an
        // explicit SetClip intent (logic SetAnimation) are exempt:
        // their clip legitimately differs from the binding. The clip
        // lookup below drops the state if the new clip is undefined.
        if !binding.clip_name.is_empty() {
            if let Some(state) = playback.states.get_mut(&entity_key) {
                if !state.intent_clip && state.clip_name != binding.clip_name {
                    state.clip_name = binding.clip_name.clone();
                    state.finished = false;
                }
            }
        }

        let mut state = playback.states.get(&entity_key).cloned();
        let Some(state) = state.as_mut() else {
            // TASK-169: no live playback (never started, explicitly
            // stopped, or Play exited). An auto-play binding always keeps
            // its first-frame poster — never the whole sheet; only
            // auto-play-off bindings restore the authored sprite.
            if should_show_clip_poster(binding) {
                apply_clip_poster_frame(
                    &mut sprite,
                    binding,
                    &mut images,
                    &mut cache,
                    &mut diagnostics,
                    &format!("entity {}", entity_key),
                );
            } else {
                restore_authored_sprite(&mut sprite, binding);
            }
            continue;
        };
        let clip = binding
            .clips
            .iter()
            .find(|c| c.name == state.clip_name)
            .cloned();
        let Some(clip) = clip else {
            // Definition vanished from the spawn snapshot: drop playback.
            playback.states.remove(&entity_key);
            restore_authored_sprite(&mut sprite, binding);
            continue;
        };

        if state.playing && !state.finished {
            let prev_ms = state.elapsed_ms as u64;
            state.elapsed_ms += delta_ms;
            let new_ms = state.elapsed_ms as u64;
            if clip.is_finished(new_ms) {
                state.finished = true;
                state.playing = false;
            }
            // TASK-60 marker crossings: natural forward advances only.
            // Paused playback never reaches here (clock frozen); a seek
            // rebased `prev` above, so jumped-over markers stay silent.
            // Each crossing queues a consumable pending event and fires
            // the existing SensorEvent that re-dirties the entity's logic
            // binding for the next dispatch (play and edit-preview alike).
            for marker_name in clip.marker_crossings(prev_ms, new_ms) {
                state.marker_fires += 1;
                state.last_marker = Some(marker_name.clone());
                crate::logic_evaluator::push_pending_animation_marker(&marker_name);
                commands.trigger(crate::sensor_event::SensorEvent {
                    entity_bits: entity.to_bits(),
                    node_id: editor_model::logic_graph::NodeId::new(format!(
                        "animation_marker:{}",
                        marker_name
                    )),
                    payload: Some(PortValue::Action(marker_name)),
                });
            }
        }
        let frame_index = clip.frame_index_at(state.elapsed_ms as u64);
        state.frame_index = frame_index;

        let atlas_asset = if clip.atlas.is_empty() {
            binding.authored_asset.clone()
        } else {
            clip.atlas.clone()
        };
        if !atlas_asset.is_empty() {
            if let Some(handle) = resolve_sprite_image(
                &atlas_asset,
                &format!("entity {}", entity_key),
                &mut images,
                &mut cache,
                &mut diagnostics,
            ) {
                sprite.image = handle;
                sprite.custom_size = None;
            }
        }
        sprite.rect = frame_index
            .and_then(|i| clip.frames.get(i))
            .copied()
            .map(atlas_rect_to_bevy);

        if let Some(stored) = playback.states.get_mut(&entity_key) {
            *stored = state.clone();
        }
    }

    // TASK-411: poster/playback resolution above may have recorded
    // diagnostics in this world's resource; refresh the bridge view.
    // TASK-423: likewise publish this world's playback states for the
    // `get_animation_state` probe.
    diagnostics.publish_to_session();
    playback.publish_to_session();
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

// ─────────────────────────────────────────────────────────────────────────────
// RunIf helpers
// ─────────────────────────────────────────────────────────────────────────────

/// RunIf helper — returns true when PlayMode is Playing.
pub fn in_play_mode(mode: Res<PlayMode>) -> bool {
    *mode == PlayMode::Playing
}

/// RunIf helper — returns true when PlayMode is Edit.
fn in_edit_mode(mode: Res<PlayMode>) -> bool {
    *mode == PlayMode::Edit
}

/// RunIf gate for every simulation system (TASK-626 AC3): true only
/// once the attempt is `Ready` — resources resolved and match state
/// captured — and not paused (or a one-step advance covers this
/// frame). The first tick therefore cannot precede ready. Worlds
/// without a [`PlaySession`] resource (bare test apps that set
/// `PlayMode::Playing` directly) keep the legacy mode-only gate.
pub fn play_simulating(
    mode: Res<PlayMode>,
    session: Option<Res<PlaySession>>,
    stack: Option<Res<crate::screen_flow::ScreenStack>>,
) -> bool {
    // TASK-630 (SES-02): an open screen (pause/settings over the
    // root) freezes simulation by gating alone — the attempt under
    // it is untouched (same generation, still Ready), unlike an
    // Exit. The host pause flag ([`set_play_paused`]) ANDs with
    // this: either one frozen keeps the world frozen.
    if stack.as_deref().is_some_and(|s| s.blocks_simulation()) {
        return false;
    }
    match session.as_deref() {
        Some(session) => *mode == PlayMode::Playing && session.is_simulating(),
        None => *mode == PlayMode::Playing,
    }
}

/// RunIf gate for ready-only observers (match-state publishing): true
/// in `Ready` even while paused. Same legacy fallback as
/// [`play_simulating`].
pub fn play_ready(mode: Res<PlayMode>, session: Option<Res<PlaySession>>) -> bool {
    match session.as_deref() {
        Some(session) => *mode == PlayMode::Playing && session.is_ready(),
        None => *mode == PlayMode::Playing,
    }
}

/// Host/test control (TASK-626 AC3): pause or resume simulation inside
/// a ready attempt. No-op when no session resource is installed.
/// Pausing never touches the document or the attempt generation.
pub fn set_play_paused(world: &mut World, paused: bool) {
    if let Some(mut session) = world.get_resource_mut::<PlaySession>() {
        session.paused = paused;
        if !paused {
            session.step_requested = false;
        }
    }
}

/// Host/test control (TASK-626 AC3): advance exactly one simulation
/// frame while paused. The request is consumed at frame end
/// ([`clear_step_request`]), so repeated frames without a new request
/// stay frozen and one request never duplicates a tick or a jump
/// edge. No-op unless a ready attempt is paused.
pub fn request_play_step(world: &mut World) {
    if let Some(mut session) = world.get_resource_mut::<PlaySession>() {
        if session.phase == PlayPhase::Ready && session.paused {
            session.step_requested = true;
        }
    }
}

/// Snapshot of the installed play session, if any (TASK-626).
pub fn play_session(world: &World) -> Option<PlaySession> {
    world.get_resource::<PlaySession>().cloned()
}

/// Frame-end consumption of a one-step advance (TASK-626): runs in
/// `Last` so every system of the step frame observed the request
/// exactly once.
fn clear_step_request(mut session: Option<ResMut<PlaySession>>) {
    if let Some(mut session) = session.as_deref_mut() {
        session.step_requested = false;
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// TASK-630 (SES-02): screen-stack wiring over the play attempt
// ─────────────────────────────────────────────────────────────────────────────
//
// The declarative stack (`crate::screen_flow`) lives here as the
// consumption layer over `PlaySession`: keyboard opens/closes
// screens and moves focus, the Bevy `State<ScreenPhase>` mirrors
// the stack top for other systems, and the one host action the
// preview itself handles (`quit`) is forwarded through the normal
// Play Exit request. Nothing here ends or restarts the attempt
// except that explicit host consumption, and nothing here touches
// match state, campaign progress or the document.

/// Previous-frame pressed memory for the screen keys. Edge =
/// freshly pressed (covers drivers that only call `press()`) or
/// `just_pressed` (covers sub-frame taps on the real event path);
/// the engine clears `just_pressed` before post-`InputSystems`
/// systems run, so neither signal alone is reliable.
#[derive(Debug, Default, Resource)]
pub struct ScreenInputMemory {
    escape: bool,
    enter: bool,
    down: bool,
    up: bool,
    tab: bool,
}

fn screen_key_edge(keys: &ButtonInput<KeyCode>, key: KeyCode, previous: &mut bool) -> bool {
    let now = keys.pressed(key);
    let edge = (now && !*previous) || keys.just_pressed(key);
    *previous = now;
    edge
}

/// Keys released when the window loses focus: gameplay keys first
/// (no stuck movement, no fresh jump edge on return), then the
/// screen navigation keys.
const SCREEN_FOCUS_LOSS_KEYS: [KeyCode; 11] = [
    KeyCode::ArrowLeft,
    KeyCode::ArrowRight,
    KeyCode::Space,
    KeyCode::KeyA,
    KeyCode::KeyD,
    KeyCode::ArrowDown,
    KeyCode::ArrowUp,
    KeyCode::Tab,
    KeyCode::Enter,
    KeyCode::Escape,
    KeyCode::ShiftLeft,
];

/// Focus loss (TASK-630 AC1 recovery): release every held gameplay
/// and navigation key, reset the screen edge memory and the jump
/// edge memory, and leave the stack — including its remembered
/// focus — exactly as it was. Runs before the keyboard system so
/// a key still physically held cannot look fresh on return.
fn screen_focus_loss(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut memory: ResMut<ScreenInputMemory>,
    mut stack: Option<ResMut<crate::screen_flow::ScreenStack>>,
    mut jump: Option<ResMut<JumpState>>,
    mut platform: Option<ResMut<gameplay_runtime::jump::PlatformClock>>,
    mut reader: MessageReader<WindowFocused>,
) {
    for event in reader.read() {
        if event.focused {
            continue;
        }
        for key in SCREEN_FOCUS_LOSS_KEYS {
            keys.release(key);
        }
        memory.escape = false;
        memory.enter = false;
        memory.down = false;
        memory.up = false;
        memory.tab = false;
        if let Some(jump) = jump.as_deref_mut() {
            jump.space_was_pressed = false;
            jump.pending_edge = false;
        }
        if let Some(clock) = platform.as_deref_mut() {
            clock.space_was_pressed = false;
            clock.pending_edge = false;
        }
        if let Some(stack) = stack.as_deref_mut() {
            stack.on_focus_lost();
        }
    }
}

/// Screen keyboard (TASK-630 AC1/AC2), Play mode only and only over
/// a `Ready` attempt — during Loading/Failed there is no level to
/// overlay yet. Escape drives the declared `escape` transitions;
/// while an overlay is open, ArrowDown/ArrowUp (and Tab /
/// Shift+Tab) move focus and Enter activates the focused entry.
/// While playing, only Escape is observed: arrows and Space keep
/// flowing to movement/jump untouched (the HUD/stack layer never
/// intercepts the jump), and a tap made under an overlay cannot
/// latch because simulation stays gated off.
fn screen_keyboard_input(
    keys: Res<ButtonInput<KeyCode>>,
    session: Option<Res<PlaySession>>,
    mut stack: Option<ResMut<crate::screen_flow::ScreenStack>>,
    mut memory: ResMut<ScreenInputMemory>,
) {
    let (Some(session), Some(stack)) = (session.as_deref(), stack.as_deref_mut()) else {
        return;
    };
    if session.phase != PlayPhase::Ready {
        // Refresh edge memories so a key held through Loading
        // cannot fire as a fresh menu edge once the attempt is
        // Ready.
        memory.escape = keys.pressed(KeyCode::Escape);
        memory.enter = keys.pressed(KeyCode::Enter);
        memory.down = keys.pressed(KeyCode::ArrowDown);
        memory.up = keys.pressed(KeyCode::ArrowUp);
        memory.tab = keys.pressed(KeyCode::Tab);
        return;
    }
    let overlay_open = stack.blocks_simulation();
    if screen_key_edge(&keys, KeyCode::Escape, &mut memory.escape) {
        let _ = stack.escape();
        return;
    }
    if !overlay_open {
        // Keep edge memories fresh without acting: a key pressed
        // during gameplay must not fire as a menu edge the frame
        // pause opens.
        memory.down = keys.pressed(KeyCode::ArrowDown);
        memory.up = keys.pressed(KeyCode::ArrowUp);
        memory.tab = keys.pressed(KeyCode::Tab);
        memory.enter = keys.pressed(KeyCode::Enter);
        return;
    }
    if screen_key_edge(&keys, KeyCode::ArrowDown, &mut memory.down) {
        stack.move_focus(1);
    } else if screen_key_edge(&keys, KeyCode::ArrowUp, &mut memory.up) {
        stack.move_focus(-1);
    } else if screen_key_edge(&keys, KeyCode::Tab, &mut memory.tab) {
        if keys.pressed(KeyCode::ShiftLeft) {
            stack.move_focus(-1);
        } else {
            stack.move_focus(1);
        }
    } else if screen_key_edge(&keys, KeyCode::Enter, &mut memory.enter) {
        let _ = stack.activate_focused();
    }
}

/// Per-frame reconciliation (TASK-630): outside a Ready attempt
/// the stack resets to the root (overlays never outlive their
/// attempt); inside one, the Bevy `ScreenPhase` state mirrors the
/// stack top and a pending `quit` host action is forwarded as the
/// ordinary Play Exit request — the stack itself never ends the
/// attempt. Other host actions are consumed here as observations
/// for the host surface; campaign advance is never among them.
fn sync_screen_state(
    mode: Res<PlayMode>,
    session: Option<Res<PlaySession>>,
    mut stack: Option<ResMut<crate::screen_flow::ScreenStack>>,
    phase: Res<State<crate::screen_flow::ScreenPhase>>,
    mut next_state: ResMut<NextState<crate::screen_flow::ScreenPhase>>,
) {
    let Some(stack) = stack.as_deref_mut() else {
        return;
    };
    let attempt_ready = session
        .as_deref()
        .is_some_and(|s| s.phase == PlayPhase::Ready)
        && *mode == PlayMode::Playing;
    if !attempt_ready {
        if stack.blocks_simulation() || stack.pending_action().is_some() {
            stack.reset();
        }
        if *phase.get() != crate::screen_flow::ScreenPhase::Playing {
            next_state.set(crate::screen_flow::ScreenPhase::Playing);
        }
        return;
    }
    if let Some(action) = stack.take_pending_action() {
        if action == "quit" {
            PLAY_MODE_REQUEST_FALLBACK.with(|r| {
                *r.borrow_mut() = Some(PlayModeRequest::Exit);
            });
        }
        // Any other host action was surfaced for the host surface
        // and is consumed here; the preview only executes `quit`.
    }
    let wanted = stack.phase();
    if *phase.get() != wanted {
        next_state.set(wanted);
    }
}

/// Stable fingerprint of a document's serialized bytes (TASK-626):
/// taken at Enter and re-checked at load completion so an attempt
/// never captures a world built from a different document revision
/// than the one it started loading.
fn document_fingerprint(doc: &SceneDocument) -> u64 {
    use std::hash::{Hash, Hasher};
    let bytes = serde_json::to_string(doc).unwrap_or_default();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

// ─────────────────────────────────────────────────────────────────────────────
// Shared gameplay systems in the preview (TASK-190)
// ─────────────────────────────────────────────────────────────────────────────
//
// The preview registers the exact systems defined in
// `gameplay-runtime` — player movement, jump, enemy patrol, pickup
// collision, match outcome (TASK-203) — the same set the headless harness and the compiled
// export profile run (`gameplay_runtime::add_gameplay_plugins`).
// Only schedule policy is preview-local: Play mode only (Edit mode
// keeps authored transforms untouched, as with the other play
// systems), ordered after the preview velocity integrator and the
// animation-clip playback, before frame-end events — which also
// keeps Bevy's Transform aliasing detector satisfied against the
// play-mode ParamSet systems above. The resource setup comes from
// the shared crate (`init_gameplay_resources`); this function is
// the native-testable registration path `start_engine` consumes
// through `PreviewGameplayPlugin` (the wasm entry point itself
// cannot run natively).

/// Register the shared production gameplay systems for the preview,
/// gated to Play mode and ordered into the preview chain.
pub fn add_preview_gameplay_systems(app: &mut App) {
    gameplay_runtime::init_gameplay_resources(app);
    app.init_resource::<MatchResetRequested>();
    // TASK-630 (SES-02): screen stack + stable phase state. Bare
    // apps that never install a `PlaySession` keep the legacy
    // mode-only gates (`play_simulating` falls back when the stack
    // or session is absent); apps calling this get the default flow
    // at the playing root.
    app.init_resource::<crate::screen_flow::ScreenStack>();
    app.init_resource::<ScreenInputMemory>();
    // Bare test apps run MinimalPlugins without the states plugin;
    // production (DefaultPlugins) already has it. `insert_state`
    // panics without the StateTransition schedule, so install the
    // plugin only when missing.
    if !app.is_plugin_added::<bevy::state::app::StatesPlugin>() {
        app.add_plugins(bevy::state::app::StatesPlugin);
    }
    if app
        .world()
        .get_resource::<State<crate::screen_flow::ScreenPhase>>()
        .is_none()
    {
        app.insert_state(crate::screen_flow::ScreenPhase::Playing);
    }
    if app.world().get_resource::<Messages<WindowFocused>>().is_none() {
        app.add_message::<WindowFocused>();
    }
    app.add_systems(
        PreUpdate,
        screen_focus_loss
            .before(screen_keyboard_input)
            .after(bevy::input::InputSystems),
    );
    app.add_systems(
        PreUpdate,
        screen_keyboard_input
            .run_if(in_play_mode)
            .after(bevy::input::InputSystems),
    );
    // Ordered before load completion (registered just below, same
    // schedule) so the phase mirror settles ahead of the step
    // chain; the quit forwarding lands in the fallback request
    // slot and is consumed by `process_play_mode_request` on its
    // next run, whichever app registered that system.
    app.add_systems(Update, sync_screen_state.before(complete_play_attempt_load));
    // TASK-576: fixed-step remainder for the preview velocity
    // integrator + the Play-enter ambiguity report (owners resolved
    // before export; see `apply_match_reset_request`).
    app.init_resource::<PreviewStepAccumulator>();
    // TASK-635: visual interpolation state (presentation only; the
    // recorder below only reads physics transforms).
    app.init_resource::<crate::visual_interpolation::VisualInterpolationState>();
    app.init_resource::<AmbiguousMovementActors>();
    // TASK-571: Play-enter match reset (exclusive, needs `&mut
    // World` for `reset_match_state`). Ordered after the play-mode
    // request consumer (which snapshots transforms and raises the
    // flag) and before the step clock, movement and pickup
    // collision (TASK-611: the capture — and the step-clock reset
    // inside it — must land before any of this frame's gameplay
    // consumes time or moves actors), so the capture sees the
    // authored world untouched — the same spawn-then-reset order
    // `playtest_app`/headless run.
    // TASK-626: attempt load completion — after the request consumer
    // (and, in the full app, after the Edit rebuild via the dirty
    // flags it waits on), before the match reset. Captures the
    // snapshot/baselines only from the rebuilt authored world.
    app.add_systems(
        Update,
        complete_play_attempt_load.after(process_play_mode_request),
    );
    app.add_systems(
        Update,
        apply_match_reset_request
            .after(complete_play_attempt_load)
            .before(advance_world_step_clock)
            .before(player_movement_system)
            .before(pickup_collision_system),
    );
    // TASK-626: a one-step advance while paused is consumed at frame
    // end, after every system of the step frame observed it.
    app.add_systems(Last, clear_step_request);
    // TASK-600: every-frame jump-edge capture in Play, after the
    // engine keyboard system — the shared jump systems consume
    // the latch on their next run, so a brief tap between
    // simulation steps registers exactly once in the preview too.
    // Play-enter discards any stale latch (see
    // `apply_match_reset_request`); Edit never captures. TASK-626:
    // gated on simulating, so a tap during Loading or pause is
    // dropped here instead of latching into the next tick.
    app.add_systems(
        PreUpdate,
        capture_jump_edge_system
            .run_if(play_simulating)
            .after(bevy::input::InputSystems),
    );
    // TASK-611: the shared world step itself — one registration
    // (system set, chain order, tick-gated patrol/pickup/burst/
    // match, step clock) shared with headless/export and the
    // player window. Preview policy is only the Play gate and
    // the local anchors: after the preview velocity integrator
    // and animation playback, before frame-end events. The
    // chain orders pickup collection before match evaluation
    // with a deferred flush between them, so the score settles
    // on the collection tick in every executor (the old preview
    // tuple had no pickup→match edge and lagged one frame under
    // pooled executors). TASK-612: an actor carrying BOTH a
    // LogicBinding and a PlatformProfile integrates exactly once
    // in Play — its intents route to the PlatformBody (see
    // `actuator_bus::apply_actuator_outputs`) and the preview
    // Velocity integrator skips body carriers. TASK-571 latching stays observational (never freezes
    // movement), like every other profile; `publish_match_state`
    // below surfaces the tuple on the preview metrics.
    gameplay_runtime::add_gameplay_systems_in(
        app,
        Update,
        play_simulating,
        Some(integrate_preview_velocity),
        Some(advance_animation_clips),
        Some(emit_events),
    );
    // TASK-571: surface the match tuple on the preview metrics the
    // HUD polls (`get_preview_metrics_wasm`), after the outcome
    // system has evaluated this tick. Play-only: in Edit the HUD is
    // unmounted and the last Play tuple stays as authored context.
    app.add_systems(
        Update,
        publish_match_state
            .run_if(play_ready)
            .after(match_outcome_system),
    );
    // TASK-635: record physics positions for visual interpolation
    // after the step chain and the preview integrator have written
    // this frame's transforms. Read-only over actors; gated to
    // simulating Play exactly like the step it observes.
    app.add_systems(
        Update,
        crate::visual_interpolation::record_visual_positions
            .run_if(play_simulating)
            .after(match_outcome_system)
            .after(integrate_preview_velocity),
    );
}

/// Plugin form of [`add_preview_gameplay_systems`] for the
/// `start_engine` plugin chain.
struct PreviewGameplayPlugin;

impl Plugin for PreviewGameplayPlugin {
    fn build(&self, app: &mut App) {
        add_preview_gameplay_systems(app);
    }
}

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

    App::new()
        // TASK-278: the installed composition root as a Resource, so
        // systems can resolve ports via Res<PortsRoot> from the same
        // single root the border bridge reads.
        .insert_resource(crate::ports_bridge::PortsRoot(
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
        // TASK-58: Flash/Dissolve sprite material presets (shaders + plugins).
        .add_plugins(SpriteMaterialPresetPlugin)
        // TASK-190: shared production gameplay systems (movement,
        // jump, patrol, pickup) — same definitions headless/export
        // run, gated to Play mode inside the registration.
        .add_plugins(PreviewGameplayPlugin)
        // BUG-2 (Bevy 0.19 B0001) fix: every system pair that could alias on
        // `Transform` / `Sprite` is connected by an explicit `.before()` /
        // `.after()` chain OR by a `Without<SceneEntity>` disjoint filter on
        // the editor/legacy systems. `apply_actuator_outputs` (play mode) is
        // chained after `process_play_mode_request` + `process_commands` so
        // Bevy 0.19's stricter conflict detector sees the systems as ordered
        // (never running in parallel) and accepts the Transform/Sprite
        // mutable overlap with the scene-entity ParamSet below.
        .add_systems(Update, process_play_mode_request)
        // process_hot_reload_requests drains the hot-reload bus (session first, FALLBACK otherwise) each frame before rebuild
        .add_systems(
            Update,
            process_hot_reload_requests_system.before(rebuild_preview_world),
        )
        // Editor-only systems gated during play mode. `Without<SceneEntity>`
        // keeps these queries provably disjoint from play-mode systems that
        // write to scene-entity Transforms/Sprites (process_play_mode_request
        // ParamSet, apply_actuator_outputs).
        .add_systems(
            Update,
            process_commands
                .run_if(in_edit_mode)
                .before(actuator_bus::apply_actuator_outputs),
        )
        .add_systems(
            Update,
            rebuild_preview_world
                .run_if(in_edit_mode)
                .after(process_commands),
        )
        // TASK-237: materialize the document's rig studio state
        // (all instances: hierarchy, slots, skinning, clips) into
        // the same preview world. Exclusive system; its revision
        // guard respawns only on studio changes and advances
        // active clips in Play mode. Runs in both modes (Play
        // keeps the Edit-spawned rig and animates it).
        .add_systems(
            Update,
            crate::rig_runtime::sync_rig_studio_preview.after(rebuild_preview_world),
        )
        .add_systems(
            Update,
            sync_log_state
                .run_if(in_edit_mode)
                .after(rebuild_preview_world),
        )
        // v0.92 HIGH-4: poll recent change sets after process_commands so
        // each apply shows up in the ApplyBackPanel's "Recent History" view.
        .add_systems(
            Update,
            poll_recent_change_sets_system
                .run_if(in_edit_mode)
                .after(process_commands),
        )
        // Play-mode sensor systems — run before logic evaluation
        .add_systems(
            Update,
            crate::keyboard_state::update_keyboard_state
                .run_if(play_simulating)
                .before(logic_dispatch::dispatch_dirty_bindings),
        )
        // Dirty-tracking dispatch: mark_bindings_dirty is an Observer (observers
        // fire synchronously when the event is triggered — no schedule order
        // required). In Bevy 0.20 only lifecycle observers changed shape
        // (`On<Add<B>>`); this custom-event observer keeps `On<SensorEvent>`.
        // dispatch_dirty_bindings is a regular Update system that runs the
        // evaluator over dirty bindings.
        .add_observer(logic_dispatch::mark_bindings_dirty)
        // TASK-147: keyboard sensor producer — emits SensorEvent on the
        // rising edge of sensor.key_pressed nodes and re-dirties held /
        // released bindings, so dispatch sees key presses and holds.
        .add_systems(
            Update,
            logic_dispatch::emit_keyboard_sensor_events
                .run_if(play_simulating)
                .after(crate::keyboard_state::update_keyboard_state)
                .before(logic_dispatch::dispatch_dirty_bindings),
        )
        // TASK-161: positional sensor producer (Play) — writes the
        // snapshot and fires SensorEvent on 0→1 edges before dispatch,
        // mirroring the keyboard producer ordering.
        .add_systems(
            Update,
            crate::positional_sensors::update_positional_sensors
                .run_if(play_simulating)
                .after(logic_dispatch::emit_keyboard_sensor_events)
                .before(logic_dispatch::dispatch_dirty_bindings),
        )
        .add_systems(
            Update,
            logic_dispatch::dispatch_dirty_bindings
                .run_if(play_simulating)
                .after(sync_log_state),
        )
        // apply_actuator_outputs (play mode) is explicitly ordered AFTER
        // process_play_mode_request and process_commands so Bevy 0.19 treats
        // the &mut Transform overlap with those systems as sequential rather
        // than parallel. `before(emit_events)` makes the Update→Last ordering
        // explicit for the same reason.
        .add_systems(
            Update,
            actuator_bus::apply_actuator_outputs
                .run_if(play_simulating)
                .after(logic_dispatch::logic_evaluation_system)
                .after(logic_dispatch::dispatch_dirty_bindings)
                .after(process_play_mode_request)
                .before(emit_events),
        )
        // TASK-59 zone (atlas/playback): ephemeral clip playback. Ordered
        // after the actuator writes and before emit_events; runs in both
        // modes (manual start in edit mode previews the clip; Play-enter
        // auto-starts bound clips, Play-exit restores authored sprites).
        .add_systems(
            Update,
            advance_animation_clips
                .after(actuator_bus::apply_actuator_outputs)
                .before(emit_events),
        )
        // apply_actuator_outputs_in_preview: logic evaluation in edit mode
        // Runs alongside rebuild_preview_world so velocity updates appear immediately.
        // TASK-60: ordered after advance_animation_clips so a marker crossing
        // fired this frame (SensorEvent re-dirties the binding) evaluates the
        // same frame instead of the next.
        .add_systems(
            Update,
            apply_actuator_outputs_in_preview
                .run_if(in_edit_mode)
                .after(rebuild_preview_world)
                .after(advance_animation_clips),
        )
        // TASK-161: positional sensor producer (Edit) — after the world
        // rebuild and clip advance, before Edit evaluation, so an
        // Inspector teleport onto a target fires the edge the same frame
        // without entering Play.
        .add_systems(
            Update,
            crate::positional_sensors::update_positional_sensors
                .run_if(in_edit_mode)
                .after(rebuild_preview_world)
                .after(advance_animation_clips)
                .before(apply_actuator_outputs_in_preview),
        )
        // TASK-147: preview integrator — gravity + Velocity→Transform +
        // floor landing for Play. After the actuator consumer writes
        // Velocity, before frame-end events read positions.
        .add_systems(
            Update,
            integrate_preview_velocity
                .run_if(play_simulating)
                .after(actuator_bus::apply_actuator_outputs)
                .before(emit_events),
        )
        // TASK-568: Play camera follow (minimum wiring; the preview
        // spawned a bare Camera2d at the origin and nothing ever
        // moved it, so the avatar left the frame at the level
        // extremes). Runs in both modes: Playing copies the player
        // position, Edit restores the authored origin view. Ordered
        // after every Transform writer on the player path so the
        // follow reads post-move positions in the same frame.
        .add_systems(
            Update,
            follow_player_camera
                .after(process_play_mode_request)
                .after(process_commands)
                .after(actuator_bus::apply_actuator_outputs)
                .after(advance_animation_clips)
                .after(integrate_preview_velocity)
                .after(crate::rig_runtime::sync_rig_studio_preview)
                .before(emit_events),
        )
        .add_systems(Last, emit_events)
        .run();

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

// ─────────────────────────────────────────────────────────────────────────────
// process_play_mode_request
// ─────────────────────────────────────────────────────────────────────────────

/// Release attempt-scoped artifacts (TASK-626 AC2): despawn unnamed
/// non-scene entities spawned during play (pickup bursts and other
/// unnamed fragments — `SceneEntity` actors belong to the Edit
/// rebuild, named rig entities to their own sync), drop sensor edge
/// memory, drop queued animation intents, and drain the session
/// actuator bus + staged bridge animation requests so nothing
/// produced by the ending attempt can be consumed by the next one.
fn release_attempt_artifacts(
    commands: &mut Commands,
    ephemeral: &Query<
        (bevy::prelude::Entity, Option<&Name>),
        (With<Transform>, Without<SceneEntity>, Without<Camera2d>),
    >,
    mut sensor_cache: Option<ResMut<crate::sensor_state_cache::SensorStateCache>>,
    mut playback: Option<ResMut<AnimationPlayback>>,
) {
    for (entity, name) in ephemeral.iter() {
        if name.is_none() {
            commands.entity(entity).despawn();
        }
    }
    if let Some(mut cache) = sensor_cache.as_deref_mut() {
        cache.retain_entities(&HashSet::new());
    }
    if let Some(mut playback) = playback.as_deref_mut() {
        playback.clear_pending_requests();
    }
    let _ = crate::ports_bridge::with_session_mut(|s| {
        s.runtime_actuator_outputs_mut().drain();
    });
    let _ = crate::ports_bridge::with_runtime_mut(|s| {
        s.preview_inspector_mut().pending_animation_requests.clear();
    });
}

/// TASK-576 (AC2) input clearing shared by Exit and attempt teardown:
/// held action inputs, the jump edge memory and both fixed-step
/// accumulators, so no stale input or partial step leaks across the
/// attempt boundary.
fn clear_attempt_inputs(
    mut movement_clock: Option<ResMut<gameplay_runtime::MovementClock>>,
    mut jump_state: Option<ResMut<gameplay_runtime::JumpState>>,
    mut keys: Option<ResMut<ButtonInput<KeyCode>>>,
    mut step_acc: Option<ResMut<PreviewStepAccumulator>>,
) {
    if let Some(mut clock) = movement_clock.as_deref_mut() {
        clock.reset();
    }
    if let Some(mut jump) = jump_state.as_deref_mut() {
        jump.space_was_pressed = false;
        jump.pending_edge = false;
    }
    if let Some(mut keys) = keys.as_deref_mut() {
        keys.release(KeyCode::ArrowLeft);
        keys.release(KeyCode::ArrowRight);
        keys.release(KeyCode::Space);
    }
    if let Some(mut acc) = step_acc.as_deref_mut() {
        acc.remainder = 0.0;
    }
}

/// Handles play mode enter/exit requests from WASM (TASK-626):
/// Enter begins (or restarts) an attempt in `Loading` — resources
/// resolve and the snapshot/baselines are captured by
/// [`complete_play_attempt_load`] once the authored world is rebuilt;
/// Exit ends the attempt (deltas + restore + release) or cancels a
/// still-loading one. Runs BEFORE process_commands so Enter
/// transitions are committed before editor commands are processed,
/// and Exit restores before rebuild_preview_world. A duplicate/late
/// Exit with no active attempt is discarded without touching
/// deltas, transforms or the dirty flag.
#[allow(clippy::too_many_arguments)]
fn process_play_mode_request(
    mut commands: Commands,
    ports: Option<Res<crate::ports_bridge::PortsRoot>>,
    mut play_mode: ResMut<PlayMode>,
    mut snapshot: ResMut<TransformSnapshot>,
    mut session: Option<ResMut<PlaySession>>,
    doc_state: Option<Res<SceneDocumentState>>,
    // Hito 5 (bevy-engine-hardening): Bevy 0.19 enforces no-aliasing on
    // system parameters. Two queries filtered by the same `With<SceneEntity>`
    // are considered aliasing (the mutable one could invalidate the
    // immutable one) — even if the system only uses one at a time in
    // separate `match` arms. We use `ParamSet` to declare them as
    // mutually exclusive at runtime.
    mut scene_transforms: ParamSet<(
        Query<(bevy::prelude::Entity, &Transform), With<SceneEntity>>,
        Query<(bevy::prelude::Entity, &mut Transform), With<SceneEntity>>,
    )>,
    // ADR-0042: Query EditorComponent + SceneInstanceChild for tunable baseline capture.
    baseline_components: Query<(&EditorComponent, &SceneInstanceChild)>,
    // TASK-626: attempt-release queries/resources (despawn of unnamed
    // play-spawned fragments, sensor edge memory, queued animation
    // intents). Option params keep bare test apps alive.
    ephemeral_entities: Query<
        (bevy::prelude::Entity, Option<&Name>),
        (With<Transform>, Without<SceneEntity>, Without<Camera2d>),
    >,
    mut sensor_cache: Option<ResMut<crate::sensor_state_cache::SensorStateCache>>,
    mut playback: Option<ResMut<AnimationPlayback>>,
    // TASK-576 (AC2): mode change clears shared action inputs and the
    // fixed-step accumulators. Option params keep bare test apps that
    // never install the gameplay resources alive.
    mut movement_clock: Option<ResMut<gameplay_runtime::MovementClock>>,
    mut jump_state: Option<ResMut<gameplay_runtime::JumpState>>,
    mut keys: Option<ResMut<ButtonInput<KeyCode>>>,
    mut step_acc: Option<ResMut<PreviewStepAccumulator>>,
) {
    // H2.5 Block G: dual-write read — session first, fallback to FALLBACK thread_local.
    // TASK-59 fix: flatten the session slot — with a registered session the
    // clone yields Some(None) while empty, which previously shadowed the
    // FALLBACK bus that `enter_play_mode`/`exit_play_mode` (editor-wasm)
    // write to, so bridge Play requests never engaged. Session slot still
    // wins whenever it holds a request; both slots are cleared below.
    let request: Option<PlayModeRequest> = ports
        .as_ref()
        .and_then(|p| p.0.with_session_mut(|s| s.runtime_play_mode_request_mut().clone()))
        .or_else(|| crate::ports_bridge::with_session_mut(|s| s.runtime_play_mode_request_mut().clone()))
        .and_then(|slot| slot)
            .or_else(|| PLAY_MODE_REQUEST_FALLBACK.with(|r| (*r.borrow()).clone()));

    // Working copy of the attempt session (TASK-626): bare apps with
    // no installed resource start from the default and get it
    // inserted by the write-back below, so the Loading → Ready flow
    // applies uniformly.
    let session_present = session.is_some();
    let mut sess: PlaySession = session.as_deref().map(|s| (*s).clone()).unwrap_or_default();
    macro_rules! write_back_session {
        () => {
            match session.as_deref_mut() {
                Some(slot) => *slot = sess.clone(),
                None => commands.insert_resource(sess.clone()),
            }
        };
    }

    match request {
        Some(PlayModeRequest::Enter) => {
            // Restart semantics (TASK-626 AC1): Enter while an attempt
            // is active first tears that attempt down — restore its
            // snapshot (never re-snapshot live Play positions over the
            // authored spawn), release its artifacts, discard its
            // pending match reset — then begins a fresh attempt.
            // Deltas are NOT computed on restart: the interrupted
            // attempt produces no apply-back.
            let attempt_active = sess.phase == PlayPhase::Ready
                || sess.phase == PlayPhase::Loading
                || *play_mode == PlayMode::Playing;
            if attempt_active {
                if sess.attempt > 0 && snapshot.attempt == sess.attempt {
                    for (entity, mut transform) in scene_transforms.p1().iter_mut() {
                        if let Some(saved) = snapshot.transforms.get(&entity) {
                            *transform = *saved;
                        }
                    }
                }
                snapshot.transforms.clear();
                snapshot.attempt = 0;
                release_attempt_artifacts(
                    &mut commands,
                    &ephemeral_entities,
                    sensor_cache,
                    playback,
                );
                clear_attempt_inputs(
                    movement_clock,
                    jump_state,
                    keys,
                    step_acc,
                );
                *play_mode = PlayMode::Edit;
                commands.insert_resource(MatchResetRequested(0));
                mark_dirty();
            }

            sess.attempt += 1;
            sess.paused = false;
            sess.step_requested = false;
            sess.loading_frames = 0;
            sess.load_error = None;
            sess.document_fingerprint = None;
            // Resolve the document authority BEFORE confirming
            // anything (TASK-626 AC2): a production preview (state
            // resource installed) with no focused document is a
            // failed load — the attempt parks in `Failed` and no tick
            // ever runs for it. Bare worlds without a state resource
            // keep the legacy manual-spawn behaviour.
            match crate::scene_session::snapshot_active_doc() {
                Some(doc) => {
                    sess.document_fingerprint = Some(document_fingerprint(&doc));
                    sess.phase = PlayPhase::Loading;
                }
                None if doc_state.is_some() => {
                    sess.phase = PlayPhase::Failed;
                    sess.load_error =
                        Some("no active scene document to play".to_string());
                }
                None => {
                    sess.phase = PlayPhase::Loading;
                }
            }
            write_back_session!();
            clear_play_mode_request(ports.as_ref().map(|p| &p.0));
        }
        Some(PlayModeRequest::Exit) => {
            // Only the attempt that owns the live snapshot may end
            // through the full path (TASK-626): a duplicate/late Exit
            // after the attempt already ended (or was superseded by a
            // restart) is discarded — no phantom deltas, no dirty.
            let owns_snapshot = sess.attempt > 0 && snapshot.attempt == sess.attempt;
            match (session_present, sess.phase) {
                (_, PlayPhase::Ready) if *play_mode == PlayMode::Playing => {
                    if owns_snapshot {
                        // v0.90 PR1: compute runtime deltas BEFORE
                        // restoring transforms, so the comparison reads
                        // the post-play-mode values from EditorComponent.
                        let now_ms = crate::time::now_millis();
                        let _count = compute_runtime_deltas_internal(
                            |instance_id| {
                                for (editor_comp, instance_child) in baseline_components.iter() {
                                    if instance_child.instance_id.as_str() == instance_id {
                                        return Some(editor_comp.0.clone());
                                    }
                                }
                                None
                            },
                            now_ms,
                        );
                        for (entity, mut transform) in scene_transforms.p1().iter_mut() {
                            if let Some(saved) = snapshot.transforms.get(&entity) {
                                *transform = *saved;
                            }
                        }
                    }
                    snapshot.transforms.clear();
                    snapshot.attempt = 0;
                    release_attempt_artifacts(
                        &mut commands,
                        &ephemeral_entities,
                        sensor_cache,
                        playback,
                    );
                    clear_attempt_inputs(
                        movement_clock,
                        jump_state,
                        keys,
                        step_acc,
                    );
                    *play_mode = PlayMode::Edit;
                    sess.phase = PlayPhase::Edit;
                    sess.paused = false;
                    sess.step_requested = false;
                    // TASK-571: Play may have despawned pickups and
                    // moved actors; dirtying makes the Edit rebuild
                    // respawn the authored world for the next attempt.
                    mark_dirty();
                    write_back_session!();
                }
                (_, PlayPhase::Loading) => {
                    // Cancel a still-loading attempt (TASK-626 AC2):
                    // nothing was captured, so no deltas and no
                    // restore; just release and return to Edit. A
                    // later Enter retries as a NEW attempt.
                    if owns_snapshot {
                        for (entity, mut transform) in scene_transforms.p1().iter_mut() {
                            if let Some(saved) = snapshot.transforms.get(&entity) {
                                *transform = *saved;
                            }
                        }
                    }
                    snapshot.transforms.clear();
                    snapshot.attempt = 0;
                    release_attempt_artifacts(
                        &mut commands,
                        &ephemeral_entities,
                        sensor_cache,
                        playback,
                    );
                    clear_attempt_inputs(
                        movement_clock,
                        jump_state,
                        keys,
                        step_acc,
                    );
                    commands.insert_resource(MatchResetRequested(0));
                    *play_mode = PlayMode::Edit;
                    sess.phase = PlayPhase::Edit;
                    sess.paused = false;
                    sess.step_requested = false;
                    write_back_session!();
                }
                (_, PlayPhase::Failed) => {
                    // Cancel a failed load (TASK-626 AC2): clears the
                    // error so a retry Enter starts clean; nothing was
                    // spawned or subscribed for this attempt.
                    sess.phase = PlayPhase::Edit;
                    sess.load_error = None;
                    sess.paused = false;
                    sess.step_requested = false;
                    write_back_session!();
                }
                (false, PlayPhase::Edit) if *play_mode == PlayMode::Playing => {
                    // Legacy bare world (no session resource was ever
                    // installed and PlayMode was set directly): keep
                    // the pre-TASK-626 Exit behaviour.
                    let now_ms = crate::time::now_millis();
                    let _count = compute_runtime_deltas_internal(
                        |instance_id| {
                            for (editor_comp, instance_child) in baseline_components.iter() {
                                if instance_child.instance_id.as_str() == instance_id {
                                    return Some(editor_comp.0.clone());
                                }
                            }
                            None
                        },
                        now_ms,
                    );
                    for (entity, mut transform) in scene_transforms.p1().iter_mut() {
                        if let Some(saved) = snapshot.transforms.get(&entity) {
                            *transform = *saved;
                        }
                    }
                    snapshot.transforms.clear();
                    snapshot.attempt = 0;
                    release_attempt_artifacts(
                        &mut commands,
                        &ephemeral_entities,
                        sensor_cache,
                        playback,
                    );
                    clear_attempt_inputs(
                        movement_clock,
                        jump_state,
                        keys,
                        step_acc,
                    );
                    *play_mode = PlayMode::Edit;
                    mark_dirty();
                }
                _ => {
                    // Late/duplicate Exit (TASK-626): discard. In
                    // particular, never append a second delta batch
                    // for an attempt that already ended.
                }
            }
            clear_play_mode_request(ports.as_ref().map(|p| &p.0));
        }
        None => {}
    }
}

/// Complete a `Loading` play attempt (TASK-626): once the authored
/// world has been rebuilt from the document the attempt started
/// with, snapshot transforms + tunable baselines, engage Playing and
/// queue the attempt-tagged match reset — all BEFORE any simulation
/// tick (the reset flips the session to `Ready` ahead of the step
/// chain in the same frame's ordering). Runs at least one full frame
/// in `Loading` with zero ticks. A document that changed or
/// disappeared mid-load restarts the load / fails the attempt
/// instead of capturing a mixed world.
#[allow(clippy::too_many_arguments)]
fn complete_play_attempt_load(
    mut commands: Commands,
    ports: Option<Res<crate::ports_bridge::PortsRoot>>,
    // Option params: bare apps that register the gameplay bundle
    // without the preview resources (TASK-576 harness) must not fail
    // validation — completion is simply a no-op there.
    mut play_mode: Option<ResMut<PlayMode>>,
    mut snapshot: Option<ResMut<TransformSnapshot>>,
    mut session: Option<ResMut<PlaySession>>,
    doc_state: Option<Res<SceneDocumentState>>,
    scene_transforms: Query<(bevy::prelude::Entity, &Transform), With<SceneEntity>>,
    baseline_components: Query<(&EditorComponent, &SceneInstanceChild)>,
) {
    let (Some(mut sess), Some(mut play_mode), Some(mut snapshot)) = (
        session.as_deref_mut(),
        play_mode.as_deref_mut(),
        snapshot.as_deref_mut(),
    ) else {
        return;
    };
    if sess.phase != PlayPhase::Loading {
        return;
    }
    if sess.loading_frames == 0 {
        // One full frame in Loading: Enter never ticks on its own
        // frame, even when no rebuild is pending.
        sess.loading_frames = 1;
        return;
    }
    // Wait for the Edit rebuild to deliver the authored world the
    // fingerprint was taken from. Bare worlds without a document
    // state have no rebuild to wait for; drop their stale external
    // dirty flag so it cannot stick the load forever.
    let pending_rebuild = match doc_state.as_deref() {
        Some(state) => state.dirty || crate::scene_session::is_dirty(),
        None => false,
    };
    if pending_rebuild {
        return;
    }
    crate::scene_session::clear_dirty();
    if let Some(expected) = sess.document_fingerprint {
        match crate::scene_session::snapshot_active_doc() {
            Some(doc) if document_fingerprint(&doc) == expected => {}
            Some(_) => {
                // Document changed under the load: rebuild from the
                // new revision and capture against it, never mixed.
                sess.loading_frames = 0;
                sess.document_fingerprint =
                    crate::scene_session::snapshot_active_doc()
                        .map(|doc| document_fingerprint(&doc));
                mark_dirty();
                return;
            }
            None => {
                sess.phase = PlayPhase::Failed;
                sess.load_error = Some(
                    "active scene document disappeared during load".to_string(),
                );
                return;
            }
        }
    }
    // Capture from the freshly rebuilt authored world (TASK-571
    // spawn-then-reset order, now attempt-tagged).
    snapshot.transforms.clear();
    for (entity, transform) in scene_transforms.iter() {
        snapshot.transforms.insert(entity, *transform);
    }
    snapshot.attempt = sess.attempt;
    capture_tunable_baselines_internal(&baseline_components, ports.as_ref().map(|p| &p.0));
    *play_mode = PlayMode::Playing;
    commands.insert_resource(MatchResetRequested(sess.attempt));
}

/// Consume the play-mode request from BOTH buses (TASK-571).
///
/// `enter_play_mode`/`exit_play_mode` (editor-wasm) write only the
/// FALLBACK thread-local. The previous clear stopped at the session
/// slot whenever a session was installed (always in production), so
/// the FALLBACK request survived and `process_play_mode_request`
/// re-processed it every frame — re-snapshotting live Play positions
/// over the spawn snapshot, which is why Stop restored the
/// end-of-match position instead of the spawn.
fn clear_play_mode_request(root: Option<&editor_model::ports::CompositionRoot>) {
    let _ = root
        .and_then(|r| {
            r.with_session_mut(|s| {
                *s.runtime_play_mode_request_mut() = None;
            })
        })
        .or_else(|| {
            crate::ports_bridge::with_session_mut(|s| {
                *s.runtime_play_mode_request_mut() = None;
            })
        });
    PLAY_MODE_REQUEST_FALLBACK.with(|r| *r.borrow_mut() = None);
}

/// TASK-571/TASK-626: Play-enter match reset request carrying the
/// owning attempt generation (0 = none pending), set by
/// [`complete_play_attempt_load`] and consumed by the exclusive
/// [`apply_match_reset_request`] system. A reset tagged with a
/// superseded attempt is discarded, never applied to a newer one.
#[derive(Debug, Default, Resource)]
pub struct MatchResetRequested(pub u64);

/// Exclusive system: run `reset_match_state` over the preview world
/// when a play attempt finished loading (TASK-571). Captures the
/// authored named entities (spawned by the Edit rebuild, markers
/// already attached by `GameplayComponents`), counts pickups and
/// zeroes score/tick/outcome — the same call `playtest_app` and the
/// headless runner make after spawning a session. Stamps the match
/// with the attempt generation and flips the session to `Ready`
/// (TASK-626), so the first tick — ordered after this system — only
/// runs once ready is confirmed. Publishes the fresh
/// `playing/0/total` tuple to the preview metrics immediately so
/// the HUD shows the reset state on the first Play frame.
fn apply_match_reset_request(world: &mut World) {
    let requested = world
        .get_resource::<MatchResetRequested>()
        .map(|r| r.0)
        .unwrap_or(0);
    if requested == 0 {
        return;
    }
    world.insert_resource(MatchResetRequested(0));
    // Discard a late reset from a superseded attempt (TASK-626 AC2).
    if let Some(session) = world.get_resource::<PlaySession>()
        && session.attempt != requested
    {
        return;
    }
    reset_match_state(world);
    if let Some(mut state) = world.get_resource_mut::<MatchState>() {
        state.set_attempt(requested);
    }
    if let Some(mut session) = world.get_resource_mut::<PlaySession>()
        && session.attempt == requested
    {
        session.phase = PlayPhase::Ready;
        session.paused = false;
        session.step_requested = false;
    }
    // TASK-600: Play enter discards any jump edge latched before
    // the boundary (reset already cleared the platform clock and
    // the legacy edge memory; the latch clears with them).
    if let Some(mut jump) = world.get_resource_mut::<JumpState>() {
        jump.space_was_pressed = false;
        jump.pending_edge = false;
    }
    // TASK-576 (AC1/AC2): Play enter also clears the preview fixed-step
    // remainder (reset_match_state already cleared the shared inputs
    // and MovementClock) and reports actors whose movement owner is
    // ambiguous, so resolution is requested before export instead of
    // silently double-integrating them.
    if let Some(mut acc) = world.get_resource_mut::<PreviewStepAccumulator>() {
        acc.remainder = 0.0;
    }
    let ambiguous = ambiguous_movement_actor_names(world);
    if !ambiguous.is_empty() {
        eprintln!(
            "[editor-bevy] TASK-576 ambiguous movement owner on {ambiguous:?}: \
             PlayerController + LogicBinding without explicit MovementOwner — \
             resolve the owner before export; in Play the legacy player route \
             integrates these actors exactly once"
        );
    }
    world.insert_resource(AmbiguousMovementActors(ambiguous));
    let state = world.resource::<MatchState>();
    // TASK-614 (declared minimal): publish the outcome tick with
    // the motive so the Inspector names the same pair as RESULT.
    crate::preview_inspector::set_match_state_with_tick(
        state.outcome.as_str(),
        state.score,
        state.total_pickups,
        state.outcome_tick,
    );
}

/// Publish the shared-runtime match tuple (outcome wire name, score,
/// total pickups) to the preview metrics whenever it changes
/// (TASK-571). The GameOverlay HUD reads it via
/// `get_preview_metrics_wasm`; the strings are the same terminal
/// names `play-scene` prints (`win`/`lose_hazard`/`lose_enemy`).
fn publish_match_state(
    state: Res<MatchState>,
    mut last: Local<Option<(String, u32, u32, Option<u64>)>>,
) {
    let current = (
        state.outcome.as_str().to_string(),
        state.score,
        state.total_pickups,
        state.outcome_tick,
    );
    if last.as_ref() != Some(&current) {
        // TASK-614 (declared minimal): same motive + tick the
        // agentic RESULT line prints from this MatchState.
        crate::preview_inspector::set_match_state_with_tick(
            &current.0,
            current.1,
            current.2,
            current.3,
        );
        *last = Some(current);
    }
}

/// TASK-568: camera follow for Play (LUMI-14 draft validation).
/// The preview spawns one bare `Camera2d` at the origin and, before
/// this wiring, nothing moved it in either mode: at the level
/// extremes (LUMI spawn x=-320, goal x=+320 on a 800-wide ground)
/// the avatar sat at — or beyond — the frame edge in any canvas
/// narrower than the level. In Playing the camera copies the
/// [`PlayerController`] entity's x/y every frame (z preserved), so
/// the avatar stays centered at both extremes and when Play is
/// (re-)entered; in Edit it restores the authored origin view the
/// shell's pointer mapping assumes. First camera / first player
/// wins; no player in Playing leaves the camera untouched.
#[allow(dead_code)] // registered in the wasm app builder; native tests drive it directly
fn follow_player_camera(
    mode: Res<PlayMode>,
    // TASK-635: when the visual layer is installed, the camera
    // follows the player's interpolated (purely visual) position;
    // absent it, the legacy verbatim copy below is unchanged.
    visual: Option<Res<crate::visual_interpolation::VisualInterpolationState>>,
    mut cameras: Query<
        &mut Transform,
        (With<Camera2d>, Without<SceneEntity>, Without<PlayerController>),
    >,
    players: Query<
        (bevy::prelude::Entity, &Transform),
        (With<PlayerController>, Without<Camera2d>),
    >,
) {
    let Some(mut camera) = cameras.iter_mut().next() else {
        return;
    };
    let z = camera.translation.z;
    match *mode {
        PlayMode::Playing => {
            if let Some((entity, player)) = players.iter().next() {
                let target = visual
                    .and_then(|state| state.visual_position(entity))
                    .unwrap_or(player.translation);
                camera.translation = Vec3::new(target.x, target.y, z);
            }
        }
        PlayMode::Edit => {
            camera.translation = Vec3::new(0.0, 0.0, z);
        }
    }
}

/// Internal helper — captures baselines from the given query (avoid generic in Bevy system).
///
/// v0.90 PR1: writes to `EditorSession.tunable_baselines` (canonical owner) via
/// the `EditorSessionPort` trait. The session is the single source of truth
/// for the apply-back pipeline. The `TUNABLE BASELINES (legacy)` thread_local is also
/// updated as a secondary read cache (kept for backward compat with the
/// `get_tunable_baselines_wasm` export; can be removed in v0.91).
fn capture_tunable_baselines_internal(
    editor_components: &Query<(&EditorComponent, &SceneInstanceChild)>,
    root: Option<&editor_model::ports::CompositionRoot>,
) {
    use std::collections::BTreeMap;

    let mut baselines: BTreeMap<String, serde_json::Value> = BTreeMap::new();

    for (editor_comp, instance_child) in editor_components.iter() {
        let key = instance_child.instance_id.as_str().to_string();
        baselines.insert(key, editor_comp.0.values.clone());
    }

    // v0.90 PR3: write ONLY to the session (single source of truth).
    // The TUNABLE BASELINES (legacy) thread_local has been removed; the
    // session is the canonical owner (per ADR-0031).
    let _ = root
        .and_then(|r| r.with_session_mut(|sess| *sess.tunable_baselines_mut() = baselines.clone()))
        .or_else(|| {
            crate::ports_bridge::with_session_mut(|sess| {
                *sess.tunable_baselines_mut() = baselines;
            })
        });
}

/// v0.91 PR1: derive `apply_back_eligible` from the schema's `ApplyBackPolicy`
/// (ADR-0050 / ADR-0042). A delta is eligible only when the schema's policy
/// is NOT `Never`. Schemas with `ExplicitOnly` or `Tunable` produce eligible
/// deltas; schemas with `Never` produce deltas that the ApplyBackPanel will
/// filter out (the "Never policy records no delta" scenario in spec §3).
///
/// Falls back to `true` (eligible) if the schema is not registered —
/// conservative default to avoid silently dropping deltas for unknown
/// component types.
fn is_eligible_for_apply_back(component_type_id: &str) -> bool {
    use crate::ApplyBackPolicy;
    crate::schema::get_schema(component_type_id)
        .map(|schema| !matches!(schema.apply_back, ApplyBackPolicy::Never))
        .unwrap_or(true)
}

/// Recursive field-level diff. Emits one `RuntimeDelta` per leaf key whose
/// value differs from the current (or that is missing in current).
fn diff_recursive(
    instance_id: &str,
    component_type_id: &str,
    field_path: &str,
    baseline: &serde_json::Value,
    current: Option<&serde_json::Value>,
    now_ms: u64,
    out: &mut Vec<editor_model::RuntimeDelta>,
) {
    match (baseline, current) {
        // Both are objects → recurse into the keys.
        (serde_json::Value::Object(b), Some(serde_json::Value::Object(c))) => {
            for (k, v) in b {
                let nested_path = format!("{field_path}.{k}");
                let cur = c.get(k);
                diff_recursive(
                    instance_id,
                    component_type_id,
                    &nested_path,
                    v,
                    cur,
                    now_ms,
                    out,
                );
            }
            // Keys present in current but not in baseline → runtime-only changes,
            // not part of the apply-back delta stream (we report baseline→current
            // only). The user can still edit them in the editor.
        }
        // Baseline is an object, current is not (e.g. was removed) → one delta
        // for the whole path.
        (serde_json::Value::Object(_), Some(other)) => {
            out.push(editor_model::RuntimeDelta {
                instance_id: instance_id.to_string(),
                target_local_id: String::new(),
                component_type_id: crate::schema::ComponentTypeId::new(component_type_id),
                field_path: field_path.to_string(),
                baseline_value: baseline.clone(),
                runtime_value: other.clone(),
                captured_at_ms: now_ms,
                apply_back_eligible: is_eligible_for_apply_back(component_type_id),
            });
        }
        // Leaf values: compare and emit delta on difference.
        _ => {
            if Some(baseline) != current {
                out.push(editor_model::RuntimeDelta {
                    instance_id: instance_id.to_string(),
                    target_local_id: String::new(),
                    component_type_id: crate::schema::ComponentTypeId::new(component_type_id),
                    field_path: field_path.to_string(),
                    baseline_value: baseline.clone(),
                    runtime_value: current.cloned().unwrap_or(serde_json::Value::Null),
                    captured_at_ms: now_ms,
                    apply_back_eligible: is_eligible_for_apply_back(component_type_id),
                });
            }
        }
    }
}

/// Compute runtime deltas (v0.90 PR1) — pure function for testability.
///
/// Compares the baselines captured at `PlayModeEnter` (in
/// `EditorSession.tunable_baselines`) against the current `EditorComponent`
/// values from the Bevy query, and appends a `RuntimeDelta` to
/// `EditorSession.runtime_delta_buffer` for every instance whose values
/// changed.
///
/// The runtime getter `current_values` is a closure that maps an instance id
/// to its current `ComponentInstance` (typically queried from Bevy ECS). The
/// function does NOT depend on Bevy ECS directly — only the closure does —
/// which makes it testable from `crates/editor-application/tests/` without
/// spinning up a Bevy App.
///
/// The `apply_back_eligible` field on each delta is set to `true` for any
/// field whose baseline differs from the current value. (Field-level
/// diff granularity is a v0.91 follow-up; v0.90 PR1 emits one delta per
/// instance with `field_path = "*"`.)
///
/// Returns the number of deltas appended.
pub fn compute_runtime_deltas_internal<F>(current_values: F, now_ms: u64) -> usize
where
    F: Fn(&str) -> Option<crate::document::ComponentInstance>,
{
    use crate::document::ComponentInstance;

    // Snapshot the baselines out of the session (release the lock before
    // taking the runtime values).
    let baselines: std::collections::BTreeMap<String, serde_json::Value> =
        match crate::ports_bridge::with_session_mut(|sess| sess.tunable_baselines_mut().clone()) {
            Some(b) => b,
            None => return 0,
        };

    let mut deltas: Vec<editor_model::RuntimeDelta> = Vec::new();

    for (instance_id, baseline_value) in &baselines {
        let current = current_values(instance_id);
        let (current_obj, baseline_obj) = match (current, baseline_value.as_object()) {
            (Some(c), Some(b)) => (c.values, b.clone()),
            _ => continue,
        };

        // Field-level diff (recursive). Each component at the top level is
        // keyed by component_type_id. Nested fields are walked recursively:
        // e.g. {"editor.Transform2D": {"translation": {"x": 10.0, "y": 5.0}}}
        // emits one delta per leaf key (e.g. "translation.x", "translation.y")
        // when the value differs from the current.
        for (component_type_id, baseline_comp_value) in &baseline_obj {
            let baseline_comp = match baseline_comp_value.as_object() {
                Some(o) => o,
                None => continue,
            };
            let current_comp = current_obj
                .get(component_type_id)
                .and_then(|v| v.as_object());

            let mut leaf_deltas: Vec<editor_model::RuntimeDelta> = Vec::new();
            for (field_name, baseline_field_value) in baseline_comp {
                let current_field_value = current_comp.and_then(|c| c.get(field_name));
                diff_recursive(
                    instance_id,
                    component_type_id,
                    field_name,
                    baseline_field_value,
                    current_field_value,
                    now_ms,
                    &mut leaf_deltas,
                );
            }
            // If the component was present in baseline but missing in current,
            // emit one delta per top-level field with runtime_value = Null.
            if current_comp.is_none() {
                for (field_name, baseline_field_value) in baseline_comp {
                    leaf_deltas.push(editor_model::RuntimeDelta {
                        instance_id: instance_id.clone(),
                        target_local_id: String::new(),
                        component_type_id: crate::schema::ComponentTypeId::new(component_type_id.as_str()),
                        field_path: field_name.clone(),
                        baseline_value: baseline_field_value.clone(),
                        runtime_value: serde_json::Value::Null,
                        captured_at_ms: now_ms,
                        apply_back_eligible: is_eligible_for_apply_back(component_type_id),
                    });
                }
            }
            deltas.extend(leaf_deltas);
        }
        // Suppress unused-variable lint when ComponentInstance import is only
        // used in the closure signature above.
        let _ = std::marker::PhantomData::<ComponentInstance>;
    }

    let appended = deltas.len();
    if appended > 0 {
        let _ = crate::ports_bridge::with_session_mut(|sess| {
            let buffer = sess.runtime_delta_buffer_mut();
            for d in deltas {
                buffer.push_back(d);
            }
        });
    }
    appended
}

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
// rebuild_preview_world + helpers (push_preview_inspector_state, spawn_*)
// ─────────────────────────────────────────────────────────────────────────────

/// Respawns scene entities when the SceneDocumentState dirty flag is set.
/// Triggered by `dispatch_command` setting DIRTY_FLAG via mark_dirty().
///
/// Design decision 3: Syncs SceneDocumentState.document from SCENE_DOC on every
/// dirty tick. This fixes both multi-scene switching AND pre-existing preview
/// staleness where entity edits never reached the canvas.
///
/// Design decision 7: Also projects Scene Instances via `project_instances`
/// and spawns them with `SceneEntity` + `SceneInstanceChild` tags.
fn rebuild_preview_world(
    mut commands: Commands,
    mut state: ResMut<SceneDocumentState>,
    mut images: ResMut<Assets<Image>>,
    mut sprite_cache: ResMut<SpriteImageCache>,
    mut diagnostics: ResMut<SpriteDiagnostics>,
    // TASK-58: preset material assets. `Option` keeps apps that never
    // registered `SpriteMaterialPresetPlugin` alive (preset then diagnoses
    // instead of applying); the production preview always registers it.
    mut flash_materials: Option<ResMut<Assets<SpriteFlashMaterial>>>,
    mut dissolve_materials: Option<ResMut<Assets<SpriteDissolveMaterial>>>,
    scene_entities: Query<BevyEntity, With<SceneEntity>>,
) {
    // Check both the resource dirty flag and the cross-thread flag
    let external_dirty = crate::scene_session::is_dirty();
    if !state.dirty && !external_dirty {
        return;
    }

    // Sync document from `EditorSession.active_scene` (H2.3 — replaces the
    // SCENE_DOC thread_local). This ensures the preview reflects the
    // currently focused scene after a switch.
    if let Some(doc) = crate::scene_session::snapshot_active_doc() {
        state.document = doc;
    }

    // TASK-57: apply hot-reload sprite invalidations before spawning so
    // re-imported assets re-decode instead of serving stale handles.
    drain_sprite_image_invalidations(&mut images, &mut sprite_cache, &mut diagnostics);

    // TASK-58: material diagnostics describe the world being spawned now;
    // drop the previous rebuild's entries before re-recording.
    diagnostics.clear_material();
    // TASK-435: instance-projection diagnostics describe this rebuild
    // the same way; re-recorded from the projection below.
    diagnostics.clear_instance_projection();

    // Despawn existing scene entities (Camera2d survives)
    for entity in scene_entities.iter() {
        commands.entity(entity).despawn();
    }

    // TASK-59: scene clip definitions for spawn-time animation bindings.
    let clips = state.document.animation_clips();

    // Spawn authored entities from the document
    for entity in state.document.entities.iter() {
        spawn_entity(
            &mut commands,
            entity,
            &mut images,
            &mut sprite_cache,
            &mut diagnostics,
            flash_materials.as_deref_mut(),
            dissolve_materials.as_deref_mut(),
            &clips,
        );
    }

    // Project and spawn Scene Instances
    let resolver = |asset_ref: &crate::scene_asset::AssetReference| -> Option<crate::scene_asset::SceneAssetDocument> {
        crate::state::with_asset_body_cache(|cache| cache.get(asset_ref.as_str()).cloned())
    };
    let (projected, projection_diagnostics) =
        crate::instance_projection::project_instances_with_diagnostics(&state.document, &resolver);
    for diagnostic in &projection_diagnostics {
        diagnostics.record_instance_projection(diagnostic);
    }

    for preview in &projected {
        spawn_preview_entity(
            &mut commands,
            preview,
            &mut images,
            &mut sprite_cache,
            &mut diagnostics,
            flash_materials.as_deref_mut(),
            dissolve_materials.as_deref_mut(),
            &clips,
        );
    }

    // TASK-382: reconcile sprite-image diagnostics against the live
    // references of the world just spawned. Assets no longer referenced
    // by any authored/projected Sprite2D or scene clip atlas lose their
    // (phantom) diagnostics; still-referenced missing assets keep theirs.
    // Runs before `push_preview_inspector_state` refreshes warnings.
    let live_assets = live_sprite_image_assets(&state.document, &projected, &clips);
    diagnostics.prune_image(&live_assets);

    // runtime-preview-inspector: push mapping + provenance + bump rebuild_count
    push_preview_inspector_state(&state.document, &projected, &diagnostics);

    state.dirty = false;
    crate::scene_session::clear_dirty();
}

/// Update the runtime preview inspector thread-locals after a rebuild.
/// `projected` is the list returned by `project_instances` for the same doc.
fn push_preview_inspector_state(
    doc: &SceneDocument,
    projected: &[PreviewEntity],
    diagnostics: &SpriteDiagnostics,
) {
    use crate::preview_inspector::{
        PreviewMappingEntry, PreviewProvenance, set_mapping, set_provenance,
    };
    use std::collections::BTreeMap;

    let mut mapping: Vec<PreviewMappingEntry> = Vec::new();
    let mut provenance: BTreeMap<StableId, PreviewProvenance> = BTreeMap::new();

    // Build per-instance mapping/provenance from doc.instances + projected.
    for instance in doc.instances.values() {
        let projected_for_instance: Vec<&PreviewEntity> = projected
            .iter()
            .filter(|p| p.stable_id == instance.instance_id)
            .collect();
        if projected_for_instance.is_empty() {
            continue;
        }
        // For the listing we keep one entry per (instance, root local_id) pair.
        // We expose the asset_ref of the instance plus the local_id of the
        // first projected root for context.
        for preview in projected_for_instance {
            mapping.push(PreviewMappingEntry {
                stable_id: preview.stable_id.clone(),
                local_id: preview.local_id.clone(),
                asset_ref: instance.asset_ref.clone(),
                component_count: preview.component_values.len(),
            });
            provenance.insert(
                preview.stable_id.clone(),
                PreviewProvenance {
                    stable_id: preview.stable_id.clone(),
                    local_id: preview.local_id.clone(),
                    asset_ref: instance.asset_ref.clone(),
                    components: preview
                        .component_values
                        .iter()
                        .map(|c| c.type_id.clone())
                        .collect(),
                    is_from_instance: true,
                    causality_edges: Vec::new(), // §6: stamped by submit_actuator_output
                },
            );
        }
    }

    set_mapping(mapping);
    set_provenance(provenance);
    // §6: Apply any causality edges collected during logic evaluation.
    // Note: full BevyEntity→StableId mapping requires Query iteration;
    // edges stamped by submit_actuator_output are stored by entity bits
    // and converted using the scene_entity query in apply_actuator_outputs.
    crate::preview_inspector::apply_pending_causality_edges();
    crate::preview_inspector::increment_rebuild_count();
    // TASK-124: refresh runtime-facing warnings from the Sprite2D image
    // diagnostics recorded while spawning above (missing/undecodable image
    // assets), so `PreviewMetrics.warnings` reflects this rebuild.
    crate::preview_inspector::set_warnings(diagnostics.warnings());
    // TASK-411: refresh the bridge-published diagnostic snapshot from
    // this world's resource (image + profile + material lists).
    diagnostics.publish_to_session();
}

fn spawn_entity(
    commands: &mut Commands,
    entity: &Entity,
    images: &mut Assets<Image>,
    sprite_cache: &mut SpriteImageCache,
    diagnostics: &mut SpriteDiagnostics,
    flash_materials: Option<&mut Assets<SpriteFlashMaterial>>,
    dissolve_materials: Option<&mut Assets<SpriteDissolveMaterial>>,
    clips: &[AnimationClip],
) {
    use bevy::prelude::Name as BevyName;
    use bevy::sprite::Anchor;

    let mut name: Option<BevyName> = None;
    let mut transform: Option<Transform> = None;
    let mut sprite: Option<Sprite> = None;
    let mut sprite_values: Option<serde_json::Value> = None;
    let mut anchor_str: Option<String> = None;
    let mut sprite_image: Option<Handle<Image>> = None;
    let mut parsed_material: Option<ParsedSpriteMaterial> = None;
    let mut logic_binding: Option<LogicBinding> = None;

    for component in &entity.components {
        match component.type_id.as_str() {
            "editor.Name" => {
                if let Some(name_val) = component.values.get("name") {
                    if let Some(name_str) = name_val.as_str() {
                        name = Some(BevyName::new(name_str.to_string()));
                    }
                }
            }
            "editor.Transform2D" => {
                let translation = component
                    .values
                    .get("translation")
                    .and_then(|v| v.get("x").zip(v.get("y")))
                    .map(|(x, y)| {
                        Vec3::new(
                            x.as_f64().unwrap_or(0.0) as f32,
                            y.as_f64().unwrap_or(0.0) as f32,
                            0.0,
                        )
                    })
                    .unwrap_or(Vec3::ZERO);

                let rotation = component
                    .values
                    .get("rotation")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0) as f32;

                let scale = component
                    .values
                    .get("scale")
                    .and_then(|v| v.get("x").zip(v.get("y")))
                    .map(|(x, y)| {
                        Vec3::new(
                            x.as_f64().unwrap_or(1.0) as f32,
                            y.as_f64().unwrap_or(1.0) as f32,
                            1.0,
                        )
                    })
                    .unwrap_or(Vec3::new(1.0, 1.0, 1.0));

                transform = Some(
                    Transform::from_translation(translation)
                        .with_rotation(Quat::from_rotation_z(rotation))
                        .with_scale(scale),
                );
            }
            "editor.Sprite2D" => {
                // TASK-57: resolve Sprite2D.asset through the shared rule
                // (real image, color quad when unassigned, magenta fallback
                // + diagnostic when unresolvable).
                // TASK-58: also capture the resolved image + material preset.
                let (built_sprite, built_anchor, built_image, built_material) =
                    build_sprite_from_values(
                        &component.values,
                        &format!("entity {}", entity.id),
                        images,
                        sprite_cache,
                        diagnostics,
                    );
                sprite = Some(built_sprite);
                sprite_image = built_image;
                parsed_material = Some(built_material);
                sprite_values = Some(component.values.clone());

                // Read anchor string. Missing → silent Center default.
                // We track the raw string so we can warn on invalid values after the
                // mapping; the Bevy Anchor Component itself is inserted after Sprite
                // (so it overrides the `#[require(Anchor)]` auto-insert).
                anchor_str = built_anchor;
            }
            // LogicBinding: same parse as spawn_preview_entity (instance
            // children). Authored entities skipped this before, so a logic
            // binding on a clip-bound authored entity could never evaluate
            // in preview; TASK-60 needs it for SetAnimation/marker graphs.
            "editor.LogicBinding" => {
                let asset_id = component
                    .values
                    .get("asset_id")
                    .and_then(|v| v.as_str())
                    .map(String::from)
                    .unwrap_or_default();
                let version = component
                    .values
                    .get("version")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as u32;
                // R1: binding_version starts at 1 (non-zero = evaluated at least once)
                // dirty = true so the first dispatch pass evaluates this binding
                logic_binding = Some(LogicBinding {
                    asset_id,
                    version,
                    dirty: true,
                    binding_version: 1,
                });
            }
            // Skip editorial-only components: editor.Visible, editor.Locked
            _ => {}
        }
    }

    // TASK-161: effective-name fallback — without `editor.Name`, spawn
    // the Bevy `Name` from `Entity.name` so positional sensor matching
    // (`target_tag`) finds authored entities like `Player` (spike §4.1).
    if name.is_none() && !entity.name.trim().is_empty() {
        name = Some(BevyName::new(entity.name.clone()));
    }

    // TASK-190: shared gameplay construction — typed `game.*`
    // components parsed by `gameplay-runtime` (same defaults and
    // marker name rules as the harness loader and export profile),
    // so Play mode runs the production systems over authored
    // entities instead of a preview-only interpretation.
    let gameplay_name = name
        .as_ref()
        .map(|n| n.as_str().to_string())
        .unwrap_or_else(|| entity.name.clone());
    let gameplay = GameplayComponents::from_components(
        &gameplay_name,
        entity
            .components
            .iter()
            .map(|c| (c.type_id.as_str(), &c.values)),
    );

    // Build and spawn the entity
    let mut cmd = commands.spawn_empty();
    cmd.insert(SceneEntity);
    gameplay.apply_to_commands(&mut cmd);

    if let Some(n) = name {
        cmd.insert(n);
    }
    if let Some(t) = transform {
        cmd.insert(t);
    }
    if let Some(mut s) = sprite {
        // TASK-59: capture the animation binding before the sprite moves.
        let binding = sprite_values.as_ref().and_then(|values| {
            build_animation_binding(values, &s, clips, &format!("entity {}", entity.id))
        });
        // TASK-150 (F-17): poster the clip's first frame onto the sprite
        // BEFORE it enters the world, so the first rendered frame after a
        // load never shows the whole sheet. The binding above already
        // captured the authored appearance for the no-poster
        // (`clip_auto_play=false`) path.
        if let Some(b) = &binding {
            if should_show_clip_poster(b) {
                apply_clip_poster_frame(
                    &mut s,
                    b,
                    images,
                    sprite_cache,
                    diagnostics,
                    &format!("entity {}", entity.id),
                );
            }
        }
        // Insert Sprite first — Bevy's `#[require(Anchor)]` auto-inserts
        // `Anchor::default()` (= Anchor::CENTER) at this point.
        cmd.insert(s);

        // Insert our Anchor AFTER Sprite so it overrides the auto-required default.
        let raw_anchor = anchor_str.as_deref().unwrap_or("Center");
        if !is_known_anchor_str(raw_anchor) {
            // Use web-sys console.warn directly so the message reaches the browser
            // devtools / Playwright console listeners (Bevy's warn! goes to the
            // logger plugin, which is not configured to forward to the browser
            // console in this WASM build).
            #[cfg(target_arch = "wasm32")]
            {
                let msg = format!(
                    "[editor-bevy] Sprite2D anchor '{}' on entity {} is not recognized; using Center",
                    raw_anchor, entity.id
                );
                web_sys::console::warn_1(&JsValue::from_str(&msg));
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                eprintln!(
                    "[editor-bevy] Sprite2D anchor '{}' on entity {} is not recognized; using Center",
                    raw_anchor, entity.id
                );
            }
        }
        let bevy_anchor = anchor_str_to_bevy_anchor(raw_anchor);
        cmd.insert(Anchor::from(bevy_anchor.0));

        // TASK-58: attach the authored Flash/Dissolve preset, if any.
        if let Some(parsed) = &parsed_material {
            attach_sprite_material(
                &mut cmd,
                &format!("entity {}", entity.id),
                &sprite_image,
                parsed,
                flash_materials,
                dissolve_materials,
                diagnostics,
            );
        }
        if let Some(binding) = binding {
            cmd.insert(SceneStableId(entity.id.as_str().to_string()));
            cmd.insert(binding);
        }
    }
    if let Some(lb) = logic_binding {
        cmd.insert(lb);
        // Add Velocity component for logic binding preview physics
        // (same pairing as spawn_preview_entity). Grounded at spawn:
        // authored placement is taken as resting (TASK-147) until the
        // integrator's first pass finds no floor under the entity.
        cmd.insert(Velocity {
            grounded: true,
            ..Default::default()
        });
    }
}

/// Spawn a projected entity from a Scene Instance.
///
/// This is similar to `spawn_entity` but uses the `PreviewEntity` structure
/// which carries the stable_id from the instance's id_map and the local_id
/// from the source asset. The entity is tagged with `SceneInstanceChild`
/// so it can be identified and despawned separately from authored entities.
fn spawn_preview_entity(
    commands: &mut Commands,
    preview: &PreviewEntity,
    images: &mut Assets<Image>,
    sprite_cache: &mut SpriteImageCache,
    diagnostics: &mut SpriteDiagnostics,
    flash_materials: Option<&mut Assets<SpriteFlashMaterial>>,
    dissolve_materials: Option<&mut Assets<SpriteDissolveMaterial>>,
    clips: &[AnimationClip],
) {
    use bevy::prelude::Name as BevyName;
    use bevy::sprite::Anchor;

    let mut name: Option<BevyName> = None;
    let mut transform: Option<Transform> = None;
    let mut sprite: Option<Sprite> = None;
    let mut sprite_values: Option<serde_json::Value> = None;
    let mut anchor_str: Option<String> = None;
    let mut sprite_image: Option<Handle<Image>> = None;
    let mut parsed_material: Option<ParsedSpriteMaterial> = None;
    let mut logic_binding: Option<LogicBinding> = None;

    for component in &preview.component_values {
        match component.type_id.as_str() {
            "editor.Name" => {
                if let Some(name_val) = component.values.get("name") {
                    if let Some(name_str) = name_val.as_str() {
                        name = Some(BevyName::new(name_str.to_string()));
                    }
                }
            }
            "editor.Transform2D" => {
                let translation = component
                    .values
                    .get("translation")
                    .and_then(|v| v.get("x").zip(v.get("y")))
                    .map(|(x, y)| {
                        Vec3::new(
                            x.as_f64().unwrap_or(0.0) as f32,
                            y.as_f64().unwrap_or(0.0) as f32,
                            0.0,
                        )
                    })
                    .unwrap_or(Vec3::ZERO);

                let rotation = component
                    .values
                    .get("rotation")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0) as f32;

                let scale = component
                    .values
                    .get("scale")
                    .and_then(|v| v.get("x").zip(v.get("y")))
                    .map(|(x, y)| {
                        Vec3::new(
                            x.as_f64().unwrap_or(1.0) as f32,
                            y.as_f64().unwrap_or(1.0) as f32,
                            1.0,
                        )
                    })
                    .unwrap_or(Vec3::new(1.0, 1.0, 1.0));

                transform = Some(
                    Transform::from_translation(translation)
                        .with_rotation(Quat::from_rotation_z(rotation))
                        .with_scale(scale),
                );
            }
            "editor.Sprite2D" => {
                // TASK-57: same shared resolution rule as authored entities.
                // TASK-58: same material-preset capture as authored entities.
                let (built_sprite, built_anchor, built_image, built_material) =
                    build_sprite_from_values(
                        &component.values,
                        &format!(
                            "instance {} local {}",
                            preview.stable_id.as_str(),
                            preview.local_id.as_str()
                        ),
                        images,
                        sprite_cache,
                        diagnostics,
                    );
                sprite = Some(built_sprite);
                sprite_image = built_image;
                parsed_material = Some(built_material);
                sprite_values = Some(component.values.clone());
                anchor_str = built_anchor;
            }
            // LogicBinding: deserialize asset_id and version for the dispatch scheduler
            "editor.LogicBinding" => {
                let asset_id = component
                    .values
                    .get("asset_id")
                    .and_then(|v| v.as_str())
                    .map(String::from)
                    .unwrap_or_default();
                let version = component
                    .values
                    .get("version")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0) as u32;
                // R1: binding_version starts at 1 (non-zero = evaluated at least once)
                // dirty = true so the first dispatch pass evaluates this binding
                logic_binding = Some(LogicBinding {
                    asset_id,
                    version,
                    dirty: true,
                    binding_version: 1,
                });
            }
            // Skip editorial-only components
            _ => {}
        }
    }

    // Build and spawn the entity with SceneInstanceChild tag
    let mut cmd = commands.spawn_empty();
    cmd.insert(SceneEntity);
    cmd.insert(SceneInstanceChild {
        instance_id: preview.stable_id.clone(),
        local_id: preview.local_id.clone(),
    });

    // ADR-0042: Store all component values as JSON so process_play_mode_request
    // can capture tunable baselines at PlayModeEnter without re-running project_instances.
    // Nested structure: { "editor.Transform2D": {"translation": {...}}, ... }
    let mut merged_values = serde_json::Map::new();
    for comp in &preview.component_values {
        if let Some(obj) = comp.values.as_object() {
            let nested: serde_json::Map<String, serde_json::Value> =
                obj.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            merged_values.insert(
                comp.type_id.as_str().to_string(),
                serde_json::Value::Object(nested),
            );
        }
    }
    let merged = serde_json::Value::Object(merged_values);
    cmd.insert(EditorComponent(ComponentInstance {
        type_id: crate::schema::ComponentTypeId::new(""), // unused — values are self-contained
        values: merged,
    }));

    // TASK-190: shared gameplay construction, same rule as
    // `spawn_entity` (authored entities): typed `game.*` components
    // + markers resolved by `gameplay-runtime` from the projected
    // component values and the resolved entity name.
    let gameplay_name = name
        .as_ref()
        .map(|n| n.as_str().to_string())
        .unwrap_or_default();
    let gameplay = GameplayComponents::from_components(
        &gameplay_name,
        preview
            .component_values
            .iter()
            .map(|c| (c.type_id.as_str(), &c.values)),
    );
    gameplay.apply_to_commands(&mut cmd);

    if let Some(n) = name {
        cmd.insert(n);
    }
    if let Some(t) = transform {
        cmd.insert(t);
    }
    if let Some(mut s) = sprite {
        // TASK-59: same binding rule as authored entities; the playback key
        // distinguishes instance children by stable/local pair.
        let binding = sprite_values.as_ref().and_then(|values| {
            build_animation_binding(
                values,
                &s,
                clips,
                &format!(
                    "instance {} local {}",
                    preview.stable_id.as_str(),
                    preview.local_id.as_str()
                ),
            )
        });
        // TASK-150 (F-17): same first-frame poster as `spawn_entity`, keyed
        // by the same stable/local pair the playback system queries.
        let stable_key = format!(
            "{}/{}",
            preview.stable_id.as_str(),
            preview.local_id.as_str()
        );
        if let Some(b) = &binding {
            if should_show_clip_poster(b) {
                apply_clip_poster_frame(
                    &mut s,
                    b,
                    images,
                    sprite_cache,
                    diagnostics,
                    &format!(
                        "instance {} local {}",
                        preview.stable_id.as_str(),
                        preview.local_id.as_str()
                    ),
                );
            }
        }
        cmd.insert(s);
        let raw_anchor = anchor_str.as_deref().unwrap_or("Center");
        let bevy_anchor = anchor_str_to_bevy_anchor(raw_anchor);
        cmd.insert(Anchor::from(bevy_anchor.0));

        // TASK-58: attach the authored Flash/Dissolve preset, if any.
        if let Some(parsed) = &parsed_material {
            attach_sprite_material(
                &mut cmd,
                &format!(
                    "instance {} local {}",
                    preview.stable_id.as_str(),
                    preview.local_id.as_str()
                ),
                &sprite_image,
                parsed,
                flash_materials,
                dissolve_materials,
                diagnostics,
            );
        }
        if let Some(binding) = binding {
            cmd.insert(SceneStableId(stable_key));
            cmd.insert(binding);
        }
    }
    if let Some(lb) = logic_binding {
        cmd.insert(lb);
        // Add Velocity component for logic binding preview physics
        // (grounded at spawn, as in spawn_entity — TASK-147).
        cmd.insert(Velocity {
            grounded: true,
            ..Default::default()
        });
    }
}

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

// ─────────────────────────────────────────────────────────────────────────────
// Velocity — simple 2D velocity for logic binding preview physics
// ─────────────────────────────────────────────────────────────────────────────

/// Simple 2D velocity component for logic binding preview.
///
/// Attached to entities with `LogicBinding` in edit mode so that
/// `apply_actuator_outputs_in_preview` can mutate velocity directly
/// from logic graph actuator outputs.
///
/// This is a local component, not from a physics crate. It is separate
/// from Bevy's physics integration which would be used in play mode.
#[derive(Component, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Velocity {
    pub linvel: Vec2,
    /// Maintained by `integrate_preview_velocity` (Play): true while the
    /// entity rests on a floor top. Gates jump impulses in
    /// `apply_actuator_outputs` (TASK-147). Spawned `true` — authored
    /// placement is taken as resting until the first integration pass
    /// proves otherwise by finding no floor under the entity.
    pub grounded: bool,
}

impl Default for Velocity {
    fn default() -> Self {
        Self {
            linvel: Vec2::ZERO,
            grounded: false,
        }
    }
}

/// Preview gravity (TASK-147), px/s². With the jump impulse scale
/// (650 px/s at force 1.0) a jump rises ≈150 px — enough to land on
/// the demo's floating platform (130 px above the ground top).
pub(crate) const PREVIEW_GRAVITY: f32 = 1400.0;
/// Terminal fall speed of the preview integrator, px/s.
pub(crate) const PREVIEW_MAX_FALL_SPEED: f32 = 900.0;
/// Largest frame delta the integrator consumes; a longer frame (tab
/// switch, software-render hitch) slows preview time instead of
/// tunnelling through floors.
pub(crate) const PREVIEW_MAX_DT: f32 = 0.1;

/// A floor candidate for the preview integrator: the top edge of a
/// static sprite entity's world AABB.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct FloorRect {
    pub left: f32,
    pub right: f32,
    pub top: f32,
}

/// World-space size of a sprite: custom size, else atlas rect, else
/// image size (the same fallback chain the renderer effectively uses),
/// scaled by the transform. No sprite/size source at all falls back
/// to the 100×100 spawn fallback quad.
pub(crate) fn sprite_world_size(
    transform: &Transform,
    sprite: &Sprite,
    image: Option<&Image>,
) -> Vec2 {
    let base = sprite
        .custom_size
        .or_else(|| sprite.rect.map(|r| r.size()))
        .or_else(|| image.map(|i| i.size().as_vec2()))
        .unwrap_or(Vec2::splat(100.0));
    Vec2::new(
        base.x * transform.scale.x.abs(),
        base.y * transform.scale.y.abs(),
    )
}

/// One fixed step of the minimal Play integrator (TASK-147): gravity,
/// position integration, and swept landing on floor tops.
///
/// Landing requires approaching the top from above (`prev_feet` at or
/// above it) while horizontally overlapping and moving down (or
/// resting, after gravity made `vy` negative this step); the highest
/// crossed top wins. `virtual_top` is the scene's lowest floor top:
/// falling past it from above outside every floor lands on its unseen
/// extension, but walking off a floor at exactly that level does not
/// (prev feet must start strictly above it), so ground edges behave
/// as pits. With no floors at all there is no landing — the entity
/// falls until Play stops. Side collision is out of scope: entities
/// pass through floor sides.
pub(crate) fn integrate_step(
    translation: &mut Vec3,
    velocity: &mut Velocity,
    half_size: Vec2,
    dt: f32,
    floors: &[FloorRect],
    virtual_top: Option<f32>,
) {
    let dt = dt.clamp(0.0, PREVIEW_MAX_DT);
    let prev_feet = translation.y - half_size.y;
    velocity.linvel.y = (velocity.linvel.y - PREVIEW_GRAVITY * dt).max(-PREVIEW_MAX_FALL_SPEED);
    translation.x += velocity.linvel.x * dt;
    translation.y += velocity.linvel.y * dt;

    let mut grounded = false;
    if velocity.linvel.y <= 0.0 {
        let feet = translation.y - half_size.y;
        let mut landing: Option<f32> = None;
        for floor in floors {
            let overlaps_x = translation.x + half_size.x > floor.left
                && translation.x - half_size.x < floor.right;
            if overlaps_x && prev_feet >= floor.top - 0.5 && feet <= floor.top {
                landing = Some(landing.map_or(floor.top, |top: f32| top.max(floor.top)));
            }
        }
        if landing.is_none() {
            if let Some(vtop) = virtual_top {
                if prev_feet > vtop + 0.5 && feet <= vtop {
                    landing = Some(vtop);
                }
            }
        }
        if let Some(top) = landing {
            translation.y = top + half_size.y;
            velocity.linvel.y = 0.0;
            grounded = true;
        }
    }
    velocity.grounded = grounded;
}

/// Fixed integrator step for the preview velocity route
/// (TASK-576): 1/60 s regardless of render rate — the same step the
/// shared player route consumes through
/// `gameplay_runtime::MovementClock`, so both routes share one
/// fixed step and the TASK-555 arc numbers hold at 30/60/144 FPS.
pub(crate) const PREVIEW_FIXED_DT: f32 = 1.0 / 60.0;

/// Largest fixed steps the preview integrator consumes per frame:
/// 6 × 1/60 = 0.1 s, the same clamp as [`PREVIEW_MAX_DT`] — a longer
/// frame slows preview time instead of tunnelling through floors.
pub(crate) const PREVIEW_MAX_STEPS_PER_FRAME: usize = 6;

/// Fixed-step remainder for [`integrate_preview_velocity`]
/// (TASK-576). Initialized by [`add_preview_gameplay_systems`];
/// apps registering the integrator without it keep the legacy
/// variable-step behaviour.
#[derive(Debug, Default, Resource)]
pub struct PreviewStepAccumulator {
    pub remainder: f32,
}

/// Actors whose movement owner is ambiguous (TASK-576): entities
/// carrying both `game.PlayerController` and `editor.LogicBinding`
/// with no explicit `MovementOwner`, captured at Play enter by
/// `apply_match_reset_request`. Resolution must be requested before
/// export; at runtime such actors integrate through the legacy
/// player route only (exactly one integrator).
#[derive(Debug, Default, Resource)]
pub struct AmbiguousMovementActors(pub Vec<String>);

/// Names of ambiguous movement actors in `world` (TASK-576, AC1):
/// `PlayerController` + `LogicBinding` present, no explicit
/// `MovementOwner`. Unnamed actors are reported by entity bits.
pub(crate) fn ambiguous_movement_actor_names(world: &World) -> Vec<String> {
    let mut names = Vec::new();
    for entity in world.iter_entities() {
        let entity = entity.id();
        let ambiguous = gameplay_runtime::resolve_movement_owner(
            world.get::<PlayerController>(entity).is_some(),
            world.get::<LogicBinding>(entity).is_some(),
            world.get::<MovementOwner>(entity).copied(),
        )
        .is_err();
        if ambiguous {
            let label = world
                .get::<Name>(entity)
                .map(|n| n.as_str().to_string())
                .unwrap_or_else(|| format!("entity {}", entity.to_bits()));
            names.push(label);
        }
    }
    names
}

/// Play-mode preview integrator (TASK-147): the system that turns the
/// `Velocity` accumulated by `apply_actuator_outputs` into motion.
/// Floors are sprite entities without `Velocity` (static scenery such
/// as Ground/Platform) sized by [`sprite_world_size`]; entities that
/// carry a logic binding are movers, never floors. Ordered after the
/// actuator consumer in Play; Edit preview deliberately does not
/// integrate (authored entities must not drift while editing).
///
/// TASK-576: integration runs in fixed 1/60 s steps drawn from the
/// [`PreviewStepAccumulator`] remainder (render-rate independent;
/// at 60 FPS this is exactly the legacy one-step-per-frame path),
/// and actors owned by the player route are skipped — an explicit
/// `MovementOwner::PlayerController`, or an unresolved
/// PlayerController+LogicBinding actor (legacy fallback) — so no
/// actor is ever integrated by both routes.
pub fn integrate_preview_velocity(
    mut movables: Query<(
        &mut Transform,
        &mut Velocity,
        Option<&Sprite>,
        Option<&PlayerController>,
        Option<&MovementOwner>,
        Option<&PlatformBody>,
    )>,
    floors_query: Query<(&Transform, Option<&Sprite>), Without<Velocity>>,
    images: Res<Assets<Image>>,
    time: Res<Time>,
    mut step_acc: Option<ResMut<PreviewStepAccumulator>>,
) {
    let dt = time.delta_secs();
    let (steps, step_dt) = match step_acc.as_deref_mut() {
        Some(acc) => {
            acc.remainder += dt.max(0.0);
            // Epsilon guards the binary-fp floor (see MovementClock).
            let mut n = (acc.remainder / PREVIEW_FIXED_DT + 1e-3).floor() as usize;
            if n > PREVIEW_MAX_STEPS_PER_FRAME {
                n = PREVIEW_MAX_STEPS_PER_FRAME;
            }
            if n == 0 {
                return;
            }
            acc.remainder -= n as f32 * PREVIEW_FIXED_DT;
            if acc.remainder < 0.0 || acc.remainder > PREVIEW_FIXED_DT {
                acc.remainder = 0.0;
            }
            (n, PREVIEW_FIXED_DT)
        }
        None => (1, dt.clamp(0.0, PREVIEW_MAX_DT)),
    };
    let floors: Vec<FloorRect> = floors_query
        .iter()
        .filter_map(|(transform, sprite)| {
            let sprite = sprite?;
            let image = images.get(&sprite.image);
            let size = sprite_world_size(transform, sprite, image);
            Some(FloorRect {
                left: transform.translation.x - size.x / 2.0,
                right: transform.translation.x + size.x / 2.0,
                top: transform.translation.y + size.y / 2.0,
            })
        })
        .collect();
    let virtual_top = floors.iter().map(|f| f.top).reduce(f32::min);

    for _ in 0..steps {
        for (mut transform, mut velocity, sprite, has_player, owner, platform_body) in
            movables.iter_mut()
        {
            // Single movement owner (TASK-576): player-owned actors
            // (explicit, or unresolved both-routes legacy fallback)
            // are integrated by the PlayerController route only.
            let player_owned = owner == Some(&MovementOwner::PlayerController)
                || (owner.is_none() && has_player.is_some());
            if player_owned {
                continue;
            }
            // Single integrator (TASK-612, BR-02): an actor carrying
            // a PlatformBody is integrated by the shared platform
            // integrator (`platform_profile_system` in the gameplay
            // step); this preview integrator must never move it a
            // second time. Logic intents for such actors are routed
            // to the body by `apply_actuator_outputs`.
            if platform_body.is_some() {
                continue;
            }
            let half_size = sprite
                .map(|s| sprite_world_size(&transform, s, images.get(&s.image)) / 2.0)
                .unwrap_or(Vec2::ZERO);
            integrate_step(
                &mut transform.translation,
                &mut velocity,
                half_size,
                step_dt,
                &floors,
                virtual_top,
            );
        }
    }
}

/// Actuator output enum for preview-mode logic evaluation.
#[derive(Debug, Clone, PartialEq)]
pub enum PreviewActuatorOutput {
    /// Apply an impulse vector to velocity.
    ApplyImpulse { vector: Vec2 },
    /// Trigger an animation by name. Realized since TASK-60 as the
    /// actuator-bus field `"animation"` (`actuator.set_animation` →
    /// `Action(clip_name)`), consumed by `apply_actuator_outputs` in play
    /// mode and `apply_actuator_outputs_in_preview` in edit mode.
    SetAnimation { name: String },
}

// ─────────────────────────────────────────────────────────────────────────────
// apply_actuator_outputs_in_preview — logic evaluation in edit mode
// ─────────────────────────────────────────────────────────────────────────────

/// Preview-mode system: evaluates logic bindings and applies actuator outputs.
///
/// This system runs in edit mode (Without<PlayMode>) and applies logic graph
/// actuator outputs to the `Velocity` component on entities with `LogicBinding`.
///
/// Unlike `apply_actuator_outputs` which runs in play mode and drains the
/// `ACTUATOR_OUTPUT_BUS`, this system directly evaluates logic graphs and
/// mutates `Velocity.linvel` based on `ApplyImpulse` outputs. The one
/// exception is field `"translation"` (`actuator.translate`): TASK-164
/// parity with play mode assigns it as an absolute `Transform` position
/// destination, exactly like `apply_single_output` in `actuator_bus.rs`.
///
/// R8: only dispatches bindings with `dirty == true`. Skips idle bindings.
pub fn apply_actuator_outputs_in_preview(
    mut bindings: Query<
        (
            bevy::prelude::Entity,
            &mut LogicBinding,
            &mut Velocity,
            Option<&mut Transform>,
            Option<&SceneStableId>,
            Option<&AnimationBinding>,
        ),
        (Without<PlayMode>, With<LogicBinding>),
    >,
    // TASK-161: positional sensors read the producer snapshot (written
    // earlier this frame by `update_positional_sensors` in Edit).
    snapshot: Option<Res<crate::positional_sensors::PositionalSensorSnapshot>>,
    // TASK-423: owning world's playback queue for SetAnimation intents.
    // `Option` keeps apps that never install `AnimationPlayback` alive
    // (intent then diagnoses instead of applying); production installs it.
    mut playback: Option<ResMut<AnimationPlayback>>,
) {
    use crate::logic_evaluator::PortValue;

    for (entity, mut binding, mut velocity, mut transform, stable_id, anim_binding) in
        bindings.iter_mut()
    {
        // R8: skip bindings with dirty == false (idle skip)
        if !binding.dirty {
            continue;
        }

        // Evaluate the logic graph — this populates the ACTUATOR_OUTPUT_BUS
        // with actuator outputs. We drain it and apply to Velocity.
        let entity_bits = entity.to_bits();
        if let Err(_) = crate::logic_evaluator::evaluate_logic_binding_with_sensors(
            &binding.asset_id,
            binding.version,
            entity_bits,
            snapshot.as_deref(),
        ) {
            // AssetNotFound or other error — continue silently
            continue;
        }

        // Drain actuator outputs and apply to Velocity
        let outputs = crate::actuator_bus::drain_actuator_outputs();
        for output in outputs {
            // TASK-60: `actuator.set_animation` intent (bus field
            // "animation", Action(clip_name)). Routed strictly by
            // entity_bits — this binding's drain must never consume
            // another entity's clip switch. Without a registered
            // animation consumer (stable id + AnimationBinding) the
            // intent is a diagnosed no-op, never a silent change; an
            // undefined clip name is diagnosed at drain time in
            // `advance_animation_clips`.
            if output.field == "animation" {
                if output.entity_bits == entity_bits {
                    let clip_name = match &output.value {
                        PortValue::Action(name) => name.clone(),
                        _ => String::new(),
                    };
                    if clip_name.trim().is_empty() {
                        warn_animation_clip(&format!(
                            "[editor-bevy] SetAnimation from logic on entity {} has an empty clip name; ignored",
                            entity_bits
                        ));
                    } else {
                        match (stable_id, anim_binding, playback.as_deref_mut()) {
                            (Some(stable), Some(_), Some(playback)) => {
                                queue_logic_set_clip(playback, &stable.0, &clip_name)
                            }
                            (Some(stable), Some(_), None) => warn_animation_clip(&format!(
                                "[editor-bevy] SetAnimation clip '{}' from logic on entity {} but this app has no animation playback resource (no animation consumer); ignored",
                                clip_name, stable.0
                            )),
                            (Some(stable), None, _) => warn_animation_clip(&format!(
                                "[editor-bevy] SetAnimation clip '{}' from logic on entity {} which has no clip binding (no animation consumer); ignored",
                                clip_name, stable.0
                            )),
                            (None, _, _) => warn_animation_clip(&format!(
                                "[editor-bevy] SetAnimation clip '{}' from logic on entity {} with no stable id (no animation consumer); ignored",
                                clip_name, entity_bits
                            )),
                        }
                    }
                }
                continue;
            }
            // TASK-164: `actuator.translate` intent (bus field
            // "translation"). Play assigns it as an absolute
            // `Transform.translation` destination (`apply_single_output`
            // in `actuator_bus.rs`: Vec2 sets x/y, Float sets only x);
            // edit mode must match instead of adding it to Velocity.
            // Routed strictly by entity_bits, like "animation" above.
            if output.field == "translation" {
                if output.entity_bits == entity_bits {
                    if let Some(t) = transform.as_mut() {
                        match &output.value {
                            PortValue::Vec2 { x, y } => {
                                t.translation.x = *x;
                                t.translation.y = *y;
                            }
                            PortValue::Float(v) => {
                                t.translation.x = *v;
                            }
                            _ => {}
                        }
                    }
                }
                continue;
            }
            // TASK-147: continuous-drive axes are absolute velocities,
            // not deltas — never fold them into the generic accumulate
            // below (a Float would otherwise land on vy).
            if output.field == "velocity_x" || output.field == "velocity_y" {
                if output.entity_bits == entity_bits {
                    if let PortValue::Float(v) = output.value {
                        if output.field == "velocity_x" {
                            velocity.linvel.x = v;
                        } else {
                            velocity.linvel.y = v;
                        }
                    }
                }
                continue;
            }
            match output.value {
                PortValue::Vec2 { x, y } => {
                    // Apply impulse to velocity
                    velocity.linvel.x += x;
                    velocity.linvel.y += y;
                }
                PortValue::Float(v) => {
                    // Float impulse — apply in Y direction (vertical)
                    velocity.linvel.y += v;
                }
                _ => {
                    // Other port values not applicable to velocity
                }
            }
        }

        // R8: clear dirty after dispatch
        binding.dirty = false;
    }
}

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
            drain_sprite_image_invalidations(&mut images, &mut cache, &mut diag);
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
            drain_sprite_image_invalidations(&mut images, &mut cache, &mut diag);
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
        for entity in &doc.0.entities {
            spawn_entity(
                &mut commands,
                entity,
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
