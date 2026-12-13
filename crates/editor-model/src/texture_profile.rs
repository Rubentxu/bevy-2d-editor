//! Texture profile metadata (TASK-63, B20-08).
//!
//! A texture profile is editor-owned metadata attached to a binary texture
//! asset, persisted inside the asset's existing sidecar
//! (`resources/<id>.meta.json`, the same site as `AssetMeta` in
//! `editor-bevy` and the `ExternalSource` provenance sidecars of ADR-0041).
//! The profile records the original asset ("source"), a content fingerprint
//! of that source taken when the profile was applied, the profile
//! kind/version, and an optional reference to a derived asset when one
//! exists. The scene keeps referencing the original asset; the profile only
//! changes the effective sampling parameters at render time — in this
//! increment no pixels are transformed and no derived asset is produced.
//!
//! The fingerprint identifies staleness only. It is never an identity: the
//! asset file id stays the store path (`resources/<id>`), exactly as before.
//! When the source bytes change (fingerprint mismatch) or a referenced
//! derived asset is missing, [`evaluate_texture_profile`] reports the
//! problem so callers fall back to rendering the original with the default
//! sampler — never crashing and never silently showing the wrong image.

use serde::{Deserialize, Serialize};

/// Current version of the texture profile semantics.
///
/// Bump when the meaning of a profile (or its sampling mapping) changes;
/// metadata recorded with an older version is re-evaluated, not trusted
/// blindly.
pub const TEXTURE_PROFILE_VERSION: u32 = 1;

/// Sampling filter a texture profile selects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SamplerFilter {
    /// Nearest-neighbour sampling (hard texel edges; pixel art).
    Nearest,
    /// Linear interpolation (smooth; illustration).
    Linear,
}

impl SamplerFilter {
    /// Stable string form used in diagnostics and the WASM bridge.
    pub fn as_str(&self) -> &'static str {
        match self {
            SamplerFilter::Nearest => "nearest",
            SamplerFilter::Linear => "linear",
        }
    }
}

/// Kind of texture profile applicable to an asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureProfileKind {
    /// Pixel art: nearest-neighbour sampling keeps texels hard-edged.
    PixelArt,
    /// Illustration: linear sampling keeps edges smooth.
    Illustration,
}

impl TextureProfileKind {
    /// Stable string form (`"pixel_art"` / `"illustration"`).
    pub fn as_str(&self) -> &'static str {
        match self {
            TextureProfileKind::PixelArt => "pixel_art",
            TextureProfileKind::Illustration => "illustration",
        }
    }

    /// Parse the stable string form. Returns `None` for unknown values.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pixel_art" => Some(TextureProfileKind::PixelArt),
            "illustration" => Some(TextureProfileKind::Illustration),
            _ => None,
        }
    }

    /// The effective sampling filter this profile selects.
    pub fn sampler_filter(&self) -> SamplerFilter {
        match self {
            TextureProfileKind::PixelArt => SamplerFilter::Nearest,
            TextureProfileKind::Illustration => SamplerFilter::Linear,
        }
    }
}

/// Profile metadata recorded for one texture asset.
///
/// Persisted as the `texture_profile` field of the asset sidecar JSON.
/// All fields are required except `derived`, so a profile written by this
/// increment always states its source and fingerprint explicitly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextureProfileMetadata {
    /// The original asset this profile applies to (asset file id, i.e. the
    /// store-relative path such as `"hero.png"`). The scene keeps
    /// referencing this original; the profile never replaces it.
    pub source: String,
    /// SHA-256 hex fingerprint of the source bytes at apply time.
    ///
    /// Used only to detect that the source changed underneath the profile
    /// (staleness). It is not an identity: two assets with equal content
    /// keep distinct file ids.
    pub fingerprint: String,
    /// The applied profile kind.
    pub profile: TextureProfileKind,
    /// Profile semantics version ([`TEXTURE_PROFILE_VERSION`] at apply time).
    pub profile_version: u32,
    /// Derived asset file id, when a real derived asset exists (future
    /// increments; always `None` in this increment unless set explicitly
    /// through metadata). When present but missing from the store, the
    /// profile is not applied and the original is used instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub derived: Option<String>,
}

impl TextureProfileMetadata {
    /// Record a profile application for `source` whose bytes hashed to
    /// `fingerprint` at apply time.
    pub fn new(
        source: impl Into<String>,
        fingerprint: impl Into<String>,
        profile: TextureProfileKind,
    ) -> Self {
        Self {
            source: source.into(),
            fingerprint: fingerprint.into(),
            profile,
            profile_version: TEXTURE_PROFILE_VERSION,
            derived: None,
        }
    }

    /// Attach a derived asset reference (empty string means none).
    pub fn with_derived(mut self, derived: impl Into<String>) -> Self {
        let derived = derived.into();
        self.derived = if derived.is_empty() {
            None
        } else {
            Some(derived)
        };
        self
    }
}

/// Compute the SHA-256 fingerprint of `bytes` as lowercase hex.
///
/// Same algorithm and encoding as
/// `editor_application::reimport::compute_fingerprint` (ADR-0041 sidecars),
/// so fingerprints are comparable across the import and profile paths.
pub fn compute_fingerprint(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

/// Outcome of evaluating a recorded profile against the current source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileEvaluation {
    /// Profile is fresh: apply its sampling filter to the original pixels.
    Applied {
        /// Effective sampling filter selected by the profile.
        filter: SamplerFilter,
    },
    /// The source bytes changed since the profile was applied. The profile
    /// must not be applied; render the original with the default sampler.
    StaleSource {
        /// Fingerprint recorded at apply time.
        recorded_fingerprint: String,
        /// Fingerprint of the current source bytes.
        current_fingerprint: String,
    },
    /// The profile references a derived asset that is absent from the
    /// store. Render the original with the default sampler.
    MissingDerived {
        /// The referenced derived asset file id.
        derived: String,
    },
}

/// Evaluate `metadata` against the current source fingerprint.
///
/// `derived_exists` is consulted only when the metadata references a
/// derived asset and the fingerprint still matches. A fingerprint mismatch
/// always wins over a missing derived asset: once the source changed, the
/// whole profile application is obsolete.
pub fn evaluate_texture_profile(
    metadata: &TextureProfileMetadata,
    current_fingerprint: &str,
    derived_exists: impl Fn(&str) -> bool,
) -> ProfileEvaluation {
    if metadata.fingerprint != current_fingerprint {
        return ProfileEvaluation::StaleSource {
            recorded_fingerprint: metadata.fingerprint.clone(),
            current_fingerprint: current_fingerprint.to_string(),
        };
    }
    if let Some(derived) = &metadata.derived {
        if !derived_exists(derived) {
            return ProfileEvaluation::MissingDerived {
                derived: derived.clone(),
            };
        }
    }
    ProfileEvaluation::Applied {
        filter: metadata.profile.sampler_filter(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_known_vectors() {
        // sha256("") and sha256("abc") — same vectors the reimport path uses.
        assert_eq!(
            compute_fingerprint(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            compute_fingerprint(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn kind_strings_round_trip() {
        assert_eq!(TextureProfileKind::PixelArt.as_str(), "pixel_art");
        assert_eq!(TextureProfileKind::Illustration.as_str(), "illustration");
        assert_eq!(
            TextureProfileKind::parse("pixel_art"),
            Some(TextureProfileKind::PixelArt)
        );
        assert_eq!(
            TextureProfileKind::parse("illustration"),
            Some(TextureProfileKind::Illustration)
        );
        assert_eq!(TextureProfileKind::parse(""), None);
        assert_eq!(TextureProfileKind::parse("nearest"), None);
    }

    #[test]
    fn kind_sampler_mapping() {
        assert_eq!(
            TextureProfileKind::PixelArt.sampler_filter(),
            SamplerFilter::Nearest
        );
        assert_eq!(
            TextureProfileKind::Illustration.sampler_filter(),
            SamplerFilter::Linear
        );
        assert_eq!(SamplerFilter::Nearest.as_str(), "nearest");
        assert_eq!(SamplerFilter::Linear.as_str(), "linear");
    }

    #[test]
    fn metadata_serde_round_trip_without_derived() {
        let meta = TextureProfileMetadata::new(
            "hero.png",
            compute_fingerprint(b"pixels"),
            TextureProfileKind::PixelArt,
        );
        let json = serde_json::to_string(&meta).unwrap();
        // Derived is omitted when absent; identity fields stay explicit.
        assert!(!json.contains("derived"), "got: {json}");
        assert!(json.contains("\"pixel_art\""), "got: {json}");
        let parsed: TextureProfileMetadata = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, meta);
        assert_eq!(parsed.profile_version, TEXTURE_PROFILE_VERSION);
        assert_eq!(parsed.derived, None);
    }

    #[test]
    fn metadata_serde_round_trip_with_derived() {
        let meta =
            TextureProfileMetadata::new("hero.png", "abc123", TextureProfileKind::Illustration)
                .with_derived("hero@2x.png");
        let json = serde_json::to_string(&meta).unwrap();
        let parsed: TextureProfileMetadata = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, meta);
        assert_eq!(parsed.derived.as_deref(), Some("hero@2x.png"));
    }

    #[test]
    fn with_derived_empty_means_none() {
        let meta = TextureProfileMetadata::new("hero.png", "fp", TextureProfileKind::PixelArt)
            .with_derived("");
        assert_eq!(meta.derived, None);
    }

    #[test]
    fn evaluate_fresh_pixel_art_applies_nearest() {
        let bytes = b"pixels";
        let meta = TextureProfileMetadata::new(
            "hero.png",
            compute_fingerprint(bytes),
            TextureProfileKind::PixelArt,
        );
        let outcome = evaluate_texture_profile(&meta, &compute_fingerprint(bytes), |_| false);
        assert_eq!(
            outcome,
            ProfileEvaluation::Applied {
                filter: SamplerFilter::Nearest
            }
        );
    }

    #[test]
    fn evaluate_fresh_illustration_applies_linear() {
        let meta = TextureProfileMetadata::new("hero.png", "fp", TextureProfileKind::Illustration);
        let outcome = evaluate_texture_profile(&meta, "fp", |_| false);
        assert_eq!(
            outcome,
            ProfileEvaluation::Applied {
                filter: SamplerFilter::Linear
            }
        );
    }

    #[test]
    fn evaluate_changed_source_is_stale() {
        let meta = TextureProfileMetadata::new(
            "hero.png",
            compute_fingerprint(b"v1"),
            TextureProfileKind::PixelArt,
        );
        let outcome = evaluate_texture_profile(&meta, &compute_fingerprint(b"v2"), |_| true);
        match outcome {
            ProfileEvaluation::StaleSource {
                recorded_fingerprint,
                current_fingerprint,
            } => {
                assert_eq!(recorded_fingerprint, compute_fingerprint(b"v1"));
                assert_eq!(current_fingerprint, compute_fingerprint(b"v2"));
            }
            other => panic!("expected StaleSource, got {other:?}"),
        }
    }

    #[test]
    fn evaluate_missing_derived_is_reported() {
        let meta = TextureProfileMetadata::new("hero.png", "fp", TextureProfileKind::PixelArt)
            .with_derived("hero@2x.png");
        let outcome = evaluate_texture_profile(&meta, "fp", |_| false);
        assert_eq!(
            outcome,
            ProfileEvaluation::MissingDerived {
                derived: "hero@2x.png".to_string()
            }
        );
    }

    #[test]
    fn evaluate_present_derived_applies() {
        let meta = TextureProfileMetadata::new("hero.png", "fp", TextureProfileKind::Illustration)
            .with_derived("hero@2x.png");
        let outcome = evaluate_texture_profile(&meta, "fp", |d| d == "hero@2x.png");
        assert_eq!(
            outcome,
            ProfileEvaluation::Applied {
                filter: SamplerFilter::Linear
            }
        );
    }

    #[test]
    fn evaluate_stale_wins_over_missing_derived() {
        let meta = TextureProfileMetadata::new("hero.png", "old-fp", TextureProfileKind::PixelArt)
            .with_derived("hero@2x.png");
        let outcome = evaluate_texture_profile(&meta, "new-fp", |_| false);
        assert!(
            matches!(outcome, ProfileEvaluation::StaleSource { .. }),
            "got: {outcome:?}"
        );
    }
}
