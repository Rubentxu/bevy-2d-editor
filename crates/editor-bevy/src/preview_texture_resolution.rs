//! Texture resolution for Preview Sprite2D assets (TASK-657, R24-08b).
//!
//! Extracted from `preview_runtime` (R24-08b): reading the asset bytes
//! from the project store, evaluating the recorded texture profile,
//! decoding the PNG and caching the shared `Handle<Image>` (successes
//! and failures alike) lived inline beside the entity projections.
//! This private submodule — registered by `preview_runtime` via
//! `#[path]` so the crate root stays untouched — owns resolution and
//! the cache; `preview_runtime` keeps the projection
//! (`build_sprite_from_values`, spawn helpers, systems, unchanged
//! order) and, since TASK-656, composes the per-world diagnostic
//! registry (`preview_diagnostics`). Both projections (authored
//! entities via `spawn_entity`, Scene Instance children via
//! `spawn_preview_entity`) reach resolution exclusively through
//! `build_sprite_from_values`, so they share this single rule.
//!
//! Behaviour is unchanged from the pre-extraction inline code:
//! - one shared handle per asset in `Assets<Image>`, reused across
//!   respawns; hot-reload invalidations drop the entry (and free the
//!   asset) so the next resolution re-reads the store;
//! - failures are cached (no repeated reads or warn spam per rebuild)
//!   and recorded as image diagnostics on `SpriteDiagnostics`;
//! - a failed resolution returns `None`; the magenta fallback quad is
//!   projection-side (`preview_runtime::build_sprite_from_values`).
//!
//! The TASK-63/TASK-414 texture-profile semantics travel with the
//! code moved below (see `texture_sampler_for`).
//!
//! TASK-411 note: pending sprite-image invalidations are queued on
//! the owning world's `SpriteDiagnostics` (`queue_invalidation` /
//! `queue_invalidate_all`) and drained by `rebuild_preview_world`
//! through `drain_sprite_image_invalidations` below.

use std::collections::HashMap;

use bevy::prelude::*;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsValue;

use editor_model::ports::StoreError;
use editor_model::sprite_diagnostics::TextureProfileDiagnostic;
use editor_model::texture_profile::{
    ProfileEvaluation, SamplerFilter, TextureProfileMetadata, evaluate_texture_profile,
};

use super::SpriteDiagnostics;

/// Outcome of reading the texture-profile sidecar for one asset (TASK-414).
///
/// Before, every failure mode collapsed into `None` — the same value as a
/// legitimate absence — so an unreadable or corrupt sidecar was
/// indistinguishable from an asset that simply has no profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TextureProfileRead {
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

pub(super) fn warn_texture_profile_fallback(asset: &str, entity_label: &str, reason: &str) {
    let msg = format!(
        "[editor-bevy] Sprite2D asset '{}' on {} texture profile not applied ({}); showing original with default sampling",
        asset, entity_label, reason
    );
    #[cfg(target_arch = "wasm32")]
    web_sys::console::warn_1(&JsValue::from_str(&msg));
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{}", msg);
}

pub(super) fn warn_sprite_image_failure(asset: &str, entity_label: &str, error: &str) {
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
    // `pub(super)`: the parent unit's animation-binding tests seed the
    // cache directly (pre-extraction tests reached the private field
    // from the same module).
    pub(super) handles: HashMap<String, Handle<Image>>,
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
pub(super) fn drain_sprite_image_invalidations(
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
pub(super) fn decode_sprite_png(
    bytes: &[u8],
    sampler: bevy::image::ImageSampler,
) -> Result<Image, String> {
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
pub(super) fn texture_profile_from_sidecar_read(
    read: Result<Vec<u8>, StoreError>,
) -> TextureProfileRead {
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

pub(super) fn resolve_sprite_image_with(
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
        diagnostics.record_image_with_entity(entity_label, asset, &error);
        return None;
    }
    let bytes = match read_bytes(asset) {
        Ok(bytes) => bytes,
        Err(error) => {
            warn_sprite_image_failure(asset, entity_label, &error);
            diagnostics.record_image_with_entity(entity_label, asset, &error);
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
            diagnostics.record_image_with_entity(entity_label, asset, &error);
            cache.failures.insert(asset.to_string(), error);
            None
        }
    }
}

/// Resolve a Sprite2D asset reference to a shared Bevy `Image` handle via
/// the project store. Returns `None` on failure (diagnostic recorded).
pub(super) fn resolve_sprite_image(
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

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;
    use std::cell::Cell;

    /// 4x2 RGBA PNG fixture (same bytes as the `preview_runtime`
    /// sprite-image tests use).
    const PNG_4X2_B64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAQAAAACCAYAAAB/qH1jAAAAFUlEQVR4nGP4z8DwHxkzQMB/GIMBAN5DCfe54cERAAAAAElFTkSuQmCC";

    fn png_4x2() -> Vec<u8> {
        base64::engine::general_purpose::STANDARD
            .decode(PNG_4X2_B64)
            .expect("fixture base64 decodes")
    }

    fn no_profile(_asset: &str) -> TextureProfileRead {
        TextureProfileRead::Absent
    }

    fn never_derived(_derived: &str) -> bool {
        false
    }

    // TASK-657 AC1: a shared image resolves to a single handle across
    // consumers, and invalidating it forces a fresh store read and a
    // fresh asset entry on the next resolution.
    #[test]
    fn shared_image_one_handle_and_reresolves_after_invalidation() {
        let mut diagnostics = SpriteDiagnostics::default();
        let mut images = Assets::<Image>::default();
        let mut cache = SpriteImageCache::default();
        let reads = Cell::new(0);
        let read = |_asset: &str| {
            reads.set(reads.get() + 1);
            Ok(png_4x2())
        };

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
        assert_eq!(first.id(), second.id(), "one shared handle per asset");
        assert_eq!(images.len(), 1, "no duplicate assets");
        assert_eq!(reads.get(), 1, "second resolution is a cache hit");

        cache.invalidate("hero.png", &mut images, &mut diagnostics);
        assert_eq!(cache.resolved_count(), 0);
        let third = resolve_sprite_image_with(
            "hero.png",
            "entity e3",
            &mut images,
            &mut cache,
            &mut diagnostics,
            &read,
            &no_profile,
            &never_derived,
        )
        .expect("re-resolves after invalidation");
        assert_eq!(reads.get(), 2, "invalidation forces a fresh store read");
        assert_eq!(images.len(), 1, "freed entry replaced, not accumulated");
        assert_eq!(cache.resolved_count(), 1);
        let _ = third;
    }

    // TASK-657 AC2: undecodable bytes resolve to `None` (the caller
    // projects the magenta fallback), record the image diagnostic and
    // insert nothing into `Assets<Image>` — the scene is untouched.
    #[test]
    fn invalid_png_records_diagnostic_and_inserts_nothing() {
        let mut diagnostics = SpriteDiagnostics::default();
        let mut images = Assets::<Image>::default();
        let mut cache = SpriteImageCache::default();
        let read = |_asset: &str| Ok(b"GIF89a not a png".to_vec());

        assert!(
            resolve_sprite_image_with(
                "broken.png",
                "entity e1",
                &mut images,
                &mut cache,
                &mut diagnostics,
                &read,
                &no_profile,
                &never_derived,
            )
            .is_none(),
            "invalid PNG must not resolve"
        );
        assert_eq!(images.len(), 0, "no image inserted on failure");
        assert_eq!(cache.resolved_count(), 0);
        let diags = diagnostics.image_diagnostics();
        assert_eq!(diags.len(), 1, "{diags:?}");
        assert_eq!(diags[0].asset, "broken.png");
        assert!(diags[0].error.contains("unsupported"), "{}", diags[0].error);
        assert!(
            diagnostics
                .warnings()
                .iter()
                .any(|w| w.contains("broken.png") && w.contains("magenta fallback")),
            "warning names the asset and the magenta fallback"
        );
    }
}
