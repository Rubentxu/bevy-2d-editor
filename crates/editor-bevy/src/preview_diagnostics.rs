//! Image and texture-profile diagnostic registry for Preview (TASK-656).
//!
//! Extracted from `preview_runtime::SpriteDiagnostics` (R24-08a): the
//! per-world owner previously mixed three concerns in one unit —
//! recording failures, managing cache invalidations, and publishing
//! snapshots to the session bridge. This module isolates the first
//! concern for the two per-asset registries (Sprite2D image failures
//! and texture-profile outcomes); `SpriteDiagnostics` in
//! `preview_runtime` composes this registry and keeps the pending
//! invalidations, the material / instance-projection diagnostics, the
//! `warnings()` producer and `publish_to_session()`.
//!
//! Behaviour is unchanged from the pre-extraction inline code:
//! - `record_image` deduplicates by asset (first failure wins);
//! - `record_profile` upserts by asset (latest outcome wins);
//! - clearing or pruning an asset only touches that asset's entries.
//!
//! The typed records themselves stay canonical in
//! `editor_model::sprite_diagnostics` (TASK-424); this module only
//! owns their per-world storage and lifecycle.

use std::collections::HashSet;

use editor_model::sprite_diagnostics::{SpriteImageDiagnostic, TextureProfileDiagnostic};

/// Per-world registry of Sprite2D image failures and texture-profile
/// outcomes, one entry per asset in each list.
#[derive(Debug, Default)]
pub(crate) struct ImageProfileDiagnostics {
    image: Vec<SpriteImageDiagnostic>,
    /// Per-asset texture profile outcomes (TASK-63), upserted on resolution.
    profile: Vec<TextureProfileDiagnostic>,
}

impl ImageProfileDiagnostics {
    /// Live image diagnostics (no clone; snapshots clone via
    /// [`Self::image_diagnostics`]).
    pub(crate) fn image(&self) -> &[SpriteImageDiagnostic] {
        &self.image
    }

    /// Live texture-profile diagnostics (no clone; snapshots clone via
    /// [`Self::profile_diagnostics`]).
    pub(crate) fn profile(&self) -> &[TextureProfileDiagnostic] {
        &self.profile
    }

    /// Snapshot of this world's Sprite2D resolution failures (one per asset).
    pub(crate) fn image_diagnostics(&self) -> Vec<SpriteImageDiagnostic> {
        self.image.clone()
    }

    /// Snapshot of this world's texture-profile outcomes (one per profiled asset).
    pub(crate) fn profile_diagnostics(&self) -> Vec<TextureProfileDiagnostic> {
        self.profile.clone()
    }

    /// Record one failed resolution. Deduplicated by asset: a second
    /// failure of the same image leaves the existing entry untouched.
    pub(crate) fn record_image(&mut self, asset: &str, error: &str) {
        self.record_image_with_entity("", asset, error);
    }

    /// Record one failed resolution naming the referencing entity
    /// (TASK-787). Deduplicated by asset like [`Self::record_image`];
    /// a later record fills the entity of an entry that has none yet,
    /// so the view keeps a resolvable holder to open by reference.
    pub(crate) fn record_image_with_entity(&mut self, entity: &str, asset: &str, error: &str) {
        if let Some(existing) = self.image.iter_mut().find(|x| x.asset == asset) {
            if existing.entity.is_empty() && !entity.is_empty() {
                existing.entity = entity.to_string();
            }
        } else {
            self.image.push(SpriteImageDiagnostic {
                asset: asset.to_string(),
                error: error.to_string(),
                entity: entity.to_string(),
            });
        }
    }

    /// Drop the image diagnostic for one asset (it resolved since), if any.
    pub(crate) fn clear_image(&mut self, asset: &str) {
        self.image.retain(|x| x.asset != asset);
    }

    /// TASK-382: drop image diagnostics whose asset is no longer
    /// referenced by any live Sprite2D/clip in the document (see
    /// `live_sprite_image_assets` in `preview_runtime`);
    /// still-referenced missing assets keep theirs.
    pub(crate) fn prune_image(&mut self, live_assets: &HashSet<String>) {
        self.image.retain(|x| live_assets.contains(&x.asset));
    }

    pub(crate) fn clear_image_and_profile(&mut self) {
        self.image.clear();
        self.profile.clear();
    }

    /// Record one texture-profile outcome, upserted by asset: a
    /// re-resolution of the same asset replaces its previous entry.
    pub(crate) fn record_profile(&mut self, diagnostic: TextureProfileDiagnostic) {
        if let Some(existing) = self
            .profile
            .iter_mut()
            .find(|x| x.asset == diagnostic.asset)
        {
            *existing = diagnostic;
        } else {
            self.profile.push(diagnostic);
        }
    }

    /// Drop the profile diagnostic for one asset, if any.
    pub(crate) fn clear_profile(&mut self, asset: &str) {
        self.profile.retain(|x| x.asset != asset);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile_diagnostic(asset: &str, reason: &str) -> TextureProfileDiagnostic {
        TextureProfileDiagnostic {
            asset: asset.to_string(),
            profile: String::new(),
            profile_version: 0,
            applied: false,
            filter: "default".to_string(),
            reason: reason.to_string(),
            detail: String::new(),
        }
    }

    // TASK-656 AC1: two failures of the same image produce the same
    // single deduplicated diagnostic as before the extraction.
    #[test]
    fn two_failures_of_same_image_deduplicate() {
        let mut registry = ImageProfileDiagnostics::default();
        registry.record_image("hero.png", "entry not found: resources/hero.png");
        registry.record_image("hero.png", "entry not found: resources/hero.png");
        // Even a differently-worded later failure must not duplicate
        // or replace the recorded entry (first failure wins).
        registry.record_image("hero.png", "decode failed");
        let diagnostics = registry.image_diagnostics();
        assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
        assert_eq!(
            diagnostics[0],
            SpriteImageDiagnostic {
                asset: "hero.png".to_string(),
                error: "entry not found: resources/hero.png".to_string(),
                entity: String::new(),
            }
        );
    }

    // TASK-656 AC2: fixing one image removes only its own warning and
    // keeps every other asset's diagnostics.
    #[test]
    fn clearing_one_image_keeps_other_diagnostics() {
        let mut registry = ImageProfileDiagnostics::default();
        registry.record_image("fixed.png", "entry not found: resources/fixed.png");
        registry.record_image("broken.png", "entry not found: resources/broken.png");
        registry.record_profile(profile_diagnostic("fixed.png", "source_changed"));
        registry.record_profile(profile_diagnostic("broken.png", "derived_missing"));

        registry.clear_image("fixed.png");
        assert_eq!(
            registry.image_diagnostics(),
            vec![SpriteImageDiagnostic {
                asset: "broken.png".to_string(),
                error: "entry not found: resources/broken.png".to_string(),
                entity: String::new(),
            }]
        );
        // Clearing the image warning must not touch profile outcomes.
        assert_eq!(registry.profile_diagnostics().len(), 2);

        registry.clear_profile("fixed.png");
        assert_eq!(
            registry.profile_diagnostics(),
            vec![profile_diagnostic("broken.png", "derived_missing")]
        );
        assert_eq!(registry.image_diagnostics().len(), 1);
    }

    // Characterisation of the moved lifecycle: pruning keeps only
    // live assets, and profile recording upserts by asset.
    #[test]
    fn prune_keeps_only_live_images_and_profile_upserts() {
        let mut registry = ImageProfileDiagnostics::default();
        registry.record_image("live.png", "entry not found: resources/live.png");
        registry.record_image("gone.png", "entry not found: resources/gone.png");
        registry.prune_image(&HashSet::from(["live.png".to_string()]));
        let images = registry.image_diagnostics();
        assert_eq!(images.len(), 1, "{images:?}");
        assert_eq!(images[0].asset, "live.png");

        registry.record_profile(profile_diagnostic("live.png", "source_changed"));
        registry.record_profile(profile_diagnostic("live.png", "derived_missing"));
        let profiles = registry.profile_diagnostics();
        assert_eq!(profiles.len(), 1, "{profiles:?}");
        assert_eq!(profiles[0].reason, "derived_missing");
    }
}
