//! Texture Sets and advanced atlas features (TASK-221, C15).
//!
//! A [`TextureSet`] is a group of associated maps (color / normal /
//! emissive, plus caller-declared custom maps) that share ONE list of
//! logical frames and ONE packing: destination rects — trim and
//! rotation included — are identical per frame id in every map, so a
//! single [`AtlasPlan`] (C14) drives one sheet PNG per map and the
//! maps can never drift out of alignment. The set fixes its own
//! [`PackOptions`] (including the algorithm, capacity and rotation
//! policy), which is what makes the common distribution stable: the
//! packer is deterministic for a given source set + options, and the
//! set fingerprint binds name + maps + expanded sources + options.
//!
//! ## Variants
//!
//! A set may declare resolution [`VariantSpec`]s (e.g. `1x` at scale
//! 1.0, `0.5x` at 0.5). Expanding a set scales every logical source
//! (whole-pixel rounding, clamped inside the scaled canvas); the
//! normalized [`Pivot`] is preserved verbatim, so the variant's
//! pivot in Image space is exactly the source pivot transformed by
//! the scale. Frame identity: a scale-1.0 variant keeps the bare
//! logical id, any other variant id is `<logical>@<variant-name>`.
//! A set with no variants expands to the bare logical frames.
//!
//! ## Bitmap-occupancy packing (mask-aware)
//!
//! [`pack_texture_set_bitmap`] packs trimmed alpha masks with a
//! first-fit scan over a per-sheet occupancy grid: only opaque
//! pixels (dilated by the padding ring) claim cells, so transparent
//! regions of different frames may interlock and their bounding
//! rects may overlap while opaque pixels never do. That guarantee
//! is exactly why the result is a [`BitmapSetPlan`] and not an
//! [`AtlasPlan`]: the C14 plan invariant forbids rect overlap, and
//! rewriting it would weaken the contract every C14 consumer relies
//! on. [`BitmapSetPlan::validate_with_masks`] re-derives occupancy
//! independently as the oracle. Exact polygon-contour overlap
//! (C03 silhouettes) is NOT_RUN: bitmap occupancy is the delivered
//! alternative, registered alongside MaxRects/Grid as
//! [`PackAlgorithm::BitmapOccupancy`] (whose pure-packer flavour in
//! `crate::atlas` has no pixel data and therefore occupies whole
//! inflated rects).
//!
//! ## Nine-slice
//!
//! [`NineSlice`] stores border widths in trimmed-frame pixels per
//! logical source. [`NineSlice::piece_rects`] derives the 9 frame
//! rects and [`nine_slice_uv_rects`] maps them through trim +
//! packing rotation into sheet-normalized UVs (the C14
//! derived-at-consumption contract; `MeshGeometry` stays untouched).
//! Borders that cross (`left + right > trim_w`, likewise height) are
//! a typed [`TextureSetError::NineSliceCrossing`]. Rendering
//! nine-slice as stretched geometry is NOT_RUN in this slice: it
//! would need a UV channel on `MeshGeometry` (C14 deferred that
//! with a format bump) or a new draw path; the contract + UVs are
//! delivered so a consumer can build it without repacking.
//!
//! ## Splitter
//!
//! [`split_sources`] cuts one large image into row-major cells
//! (declared order: top row first, left to right) — by grid
//! (`cols`×`rows`) or by tile size — producing one [`AtlasSource`]
//! per cell with stable ids `<base>_<row>_<col>`. Remainder pixels
//! go to the last column/row, so recomposing the cells reproduces
//! the original image exactly (asserted at the CLI pixel level).
//!
//! ## Memory limits
//!
//! [`TextureSetLimits`] declares caps the packers enforce before
//! emitting anything: `max_px_per_sheet` (untrimmed pixels of any
//! single expanded frame) fails as
//! [`TextureSetError::FrameTooLarge`]; `max_bytes_per_set`
//! (estimated decoded RGBA bytes of all expanded frames across all
//! maps) fails as [`TextureSetError::SetTooLarge`]. Nothing is
//! clamped or spilled silently.
//!
//! ## GPU formats — NOT_RUN with evaluation
//!
//! BC/DXT/KTX2/Basis encoding is **NOT_RUN** in C15. Evaluation
//! (2026-12-23, offline registry): no BC encoder exists in the
//! workspace (`Cargo.lock` carries no `bcdec`/`texpresso`/`squish`/
//! `basis-universal` entry; the adopted `image` 0.25.10 is pinned
//! with the `png` feature only and ships no BC *encoder*). The one
//! relevant crate present in the offline cache, `ktx2` 0.5.0
//! (Apache-2.0, sole dependency `bitflags` 2 — license-clean), is a
//! KTX2 *parser* (`Reader` API: header/DFD/level access, no writer,
//! no transcoder), so adopting it would add decode validation but
//! no encode path; hand-writing a KTX2 writer byte-exact against
//! the Khronos spec (DFD blocks, level indexing, supercompression
//! schema) is disproportionate for this slice. PNG stays the
//! lossless interchange format: the CLI roundtrip
//! (bytes → plan → sheet → crop == source, per map) is asserted in
//! tests. Revisit when a maintained encoder with a clean license is
//! adoptable offline.
//!
//! ## Explicitly NOT_RUN in this slice
//!
//! - **GPU formats**: see above.
//! - **Nine-slice render geometry**: contract + UVs only, see above.
//! - **GUI bitmap packing**: the document studio state holds
//!   geometry only (no pixels/masks); the GUI offers texture-set
//!   mode with the rect algorithms. Bitmap packing is CLI-only.
//! - **SDK/MCP/WebMCP/Code Mode ops**: no dispatch wiring added
//!   (same declared NOT_RUN as C14); all types are serde so adapters
//!   can carry them verbatim once wired. Exercised surfaces: pure
//!   core, native CLI batch ops, GUI panel (rect mode).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::atlas::{
    AtlasError, AtlasPlan, AtlasSheet, AtlasSource, PackAlgorithm, PackedFrame, RotationPolicy,
    pack_atlas, plan_fingerprint, pot_ceil,
};
use crate::composition::{Pivot, QuarterTurn, Size};
use crate::document::Vec2;
use crate::ids::StableId;

/// Format version of [`TextureSetPlan`] / [`BitmapSetPlan`] JSON.
pub const TEXTURE_SET_PLAN_VERSION: u32 = 1;

/// Errors returned by texture-set validation, packing, nine-slice
/// derivation and splitting. Oversized frames/sets and crossing
/// nine-slice borders are typed errors, never clamped geometry.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum TextureSetError {
    /// One expanded frame exceeds `max_px_per_sheet` (untrimmed px).
    #[error("frame {id} is {px} px, exceeding the per-sheet cap of {limit} px")]
    FrameTooLarge {
        /// Offending (expanded) frame identity.
        id: StableId,
        /// Untrimmed pixel count of the frame.
        px: u64,
        /// Declared cap.
        limit: u64,
    },
    /// The whole set exceeds `max_bytes_per_set` (estimated decoded
    /// RGBA bytes across all expanded frames and maps).
    #[error("texture set is {bytes} bytes, exceeding the set cap of {limit} bytes")]
    SetTooLarge {
        /// Estimated decoded size in bytes.
        bytes: u64,
        /// Declared cap.
        limit: u64,
    },
    /// Set-level inconsistency (empty/duplicate maps, bad variants,
    /// incomplete per-map hashes, ...).
    #[error("invalid texture set: {0}")]
    InvalidSet(String),
    /// Two logical sources (or two variant expansions) share an id.
    #[error("duplicate texture set frame id: {0}")]
    DuplicateId(StableId),
    /// A nine-slice border pair crosses the trimmed frame.
    #[error("invalid nine-slice for {id}: {reason}")]
    NineSliceCrossing {
        /// Source the slice belongs to.
        id: StableId,
        /// Why it is invalid.
        reason: String,
    },
    /// Splitter specification cannot tile the image.
    #[error("invalid split: {0}")]
    InvalidSplit(String),
    /// Bitmap packing was not given a mask for a frame.
    #[error("missing bitmap mask for frame {0}")]
    MissingMask(StableId),
    /// A mask's dimensions differ from the frame's trim size.
    #[error(
        "bitmap mask for {id} is {actual_w}x{actual_h}, expected trim {expected_w}x{expected_h}"
    )]
    MaskSizeMismatch {
        /// Frame whose mask mismatches.
        id: StableId,
        /// Trim width in px.
        expected_w: u32,
        /// Trim height in px.
        expected_h: u32,
        /// Mask width in px.
        actual_w: u32,
        /// Mask height in px.
        actual_h: u32,
    },
    /// A bitmap pack result failed validation.
    #[error("invalid bitmap set plan: {0}")]
    InvalidPlan(String),
    /// The C14 packer rejected the expanded sources/options.
    #[error(transparent)]
    Pack(#[from] AtlasError),
}

// ─────────────────────────────────────────────────────────────────────────
// Maps, variants, limits
// ─────────────────────────────────────────────────────────────────────────

/// One associated map kind of a texture set. The three standard
/// PBR-style maps are declared; `Custom` carries caller names
/// (`custom_<name>` slug). A set declares a subset (at least one);
/// every declared map shares the same logical frame list.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MapKind {
    /// Albedo/base color. When present it is the trim-alpha
    /// authority for the set (CLI) and the natural dedup identity.
    Color,
    /// Tangent-space normal map.
    Normal,
    /// Emissive map.
    Emissive,
    /// Caller-declared additional map (slug `custom_<name>`).
    Custom(String),
}

impl MapKind {
    /// Stable string slug: `color`, `normal`, `emissive`,
    /// `custom_<name>`.
    pub fn slug(&self) -> String {
        match self {
            MapKind::Color => "color".to_string(),
            MapKind::Normal => "normal".to_string(),
            MapKind::Emissive => "emissive".to_string(),
            MapKind::Custom(name) => format!("custom_{name}"),
        }
    }

    /// Parse a slug back. `custom_<name>` requires a non-empty,
    /// slug-safe name (lowercase alnum, `-`, `_`).
    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug {
            "color" => Some(MapKind::Color),
            "normal" => Some(MapKind::Normal),
            "emissive" => Some(MapKind::Emissive),
            other => {
                let name = other.strip_prefix("custom_")?;
                if name.is_empty()
                    || !name.chars().all(|c| {
                        c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_'
                    })
                {
                    return None;
                }
                Some(MapKind::Custom(name.to_string()))
            }
        }
    }

    /// True for the color map (trim authority when present).
    pub fn is_color(&self) -> bool {
        matches!(self, MapKind::Color)
    }
}

/// One declared resolution variant of a set: a name (`1x`, `0.5x`,
/// `2x`, ...) and a positive finite scale relative to the logical
/// source. Scale 1.0 keeps the bare logical id; other scales use
/// `<logical>@<name>` ids.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VariantSpec {
    /// Variant name (slug-safe: ASCII alnum plus `-`, `_`, `.`;
    /// never `@`, so variant ids stay unambiguous).
    pub name: String,
    /// Scale factor applied to source/trim/pivot pixel space.
    pub scale: f32,
}

impl VariantSpec {
    /// Construct (validation runs in [`VariantSpec::validate`] /
    /// set validation, mirroring `Pivot::new`).
    pub fn new(name: impl Into<String>, scale: f32) -> Self {
        Self {
            name: name.into(),
            scale,
        }
    }

    /// True when this is the base (unscaled) variant.
    pub fn is_base(&self) -> bool {
        self.scale == 1.0
    }

    /// Validate name charset and scale.
    pub fn validate(&self) -> Result<(), TextureSetError> {
        let name_ok = !self.name.is_empty()
            && self
                .name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.');
        if !name_ok {
            return Err(TextureSetError::InvalidSet(format!(
                "variant name {:?} must be non-empty ASCII alnum plus -_. (never '@')",
                self.name
            )));
        }
        if !self.scale.is_finite() || self.scale <= 0.0 {
            return Err(TextureSetError::InvalidSet(format!(
                "variant {:?} scale must be finite and positive, got {}",
                self.name, self.scale
            )));
        }
        Ok(())
    }
}

/// Declared memory caps of a texture set. `None` disables a cap;
/// a set cap must be at least 1 when present.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextureSetLimits {
    /// Max untrimmed pixels of any single expanded frame
    /// (per-frame guard against a runaway sheet allocation).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_px_per_sheet: Option<u64>,
    /// Max estimated decoded RGBA bytes of the whole set (all
    /// expanded frames × all declared maps × 4 bytes/px).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes_per_set: Option<u64>,
}

impl TextureSetLimits {
    /// Validate cap values themselves.
    pub fn validate(&self) -> Result<(), TextureSetError> {
        if self.max_px_per_sheet == Some(0) || self.max_bytes_per_set == Some(0) {
            return Err(TextureSetError::InvalidSet(
                "memory caps must be at least 1 when set".to_string(),
            ));
        }
        Ok(())
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Nine-slice
// ─────────────────────────────────────────────────────────────────────────

/// Which of the 9 nine-slice pieces a rect belongs to (row-major).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NineSlicePiece {
    /// Fixed top-left corner.
    TopLeft,
    /// Horizontally stretchable top edge.
    TopCenter,
    /// Fixed top-right corner.
    TopRight,
    /// Vertically stretchable left edge.
    CenterLeft,
    /// Stretchable center.
    Center,
    /// Vertically stretchable right edge.
    CenterRight,
    /// Fixed bottom-left corner.
    BottomLeft,
    /// Horizontally stretchable bottom edge.
    BottomCenter,
    /// Fixed bottom-right corner.
    BottomRight,
}

/// One nine-slice piece rect in trimmed-frame pixels (y down).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NineSliceRect {
    /// Piece identity.
    pub piece: NineSlicePiece,
    /// Left edge in frame px.
    pub x: u32,
    /// Top edge in frame px.
    pub y: u32,
    /// Width in px (0 for a degenerate center when borders meet).
    pub w: u32,
    /// Height in px.
    pub h: u32,
}

/// Nine-slice border widths in trimmed-frame pixels: `left`/`right`
/// columns and `top`/`bottom` rows stay fixed when the frame is
/// stretched; the center region stretches. Borders that cross the
/// frame (`left + right > trim_w` or `top + bottom > trim_h`) are
/// invalid — see [`NineSlice::validate_for`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NineSlice {
    /// Fixed left border width in px.
    pub left: u32,
    /// Fixed right border width in px.
    pub right: u32,
    /// Fixed top border height in px.
    pub top: u32,
    /// Fixed bottom border height in px.
    pub bottom: u32,
}

impl NineSlice {
    /// Validate against the trimmed frame size the slice cuts.
    pub fn validate_for(
        &self,
        id: &StableId,
        trim_w: u32,
        trim_h: u32,
    ) -> Result<(), TextureSetError> {
        let bad = |reason: String| TextureSetError::NineSliceCrossing {
            id: id.clone(),
            reason,
        };
        if self.left as u64 + self.right as u64 > trim_w as u64 {
            return Err(bad(format!(
                "left ({}) + right ({}) crosses trim width {trim_w}",
                self.left, self.right
            )));
        }
        if self.top as u64 + self.bottom as u64 > trim_h as u64 {
            return Err(bad(format!(
                "top ({}) + bottom ({}) crosses trim height {trim_h}",
                self.top, self.bottom
            )));
        }
        Ok(())
    }

    /// The 9 piece rects in row-major order (top row, middle row,
    /// bottom row; each left → right). Assumes
    /// [`NineSlice::validate_for`] passed.
    pub fn piece_rects(&self, trim_w: u32, trim_h: u32) -> [NineSliceRect; 9] {
        let xs = [0, self.left, trim_w - self.right, trim_w];
        let ys = [0, self.top, trim_h - self.bottom, trim_h];
        let pieces = [
            NineSlicePiece::TopLeft,
            NineSlicePiece::TopCenter,
            NineSlicePiece::TopRight,
            NineSlicePiece::CenterLeft,
            NineSlicePiece::Center,
            NineSlicePiece::CenterRight,
            NineSlicePiece::BottomLeft,
            NineSlicePiece::BottomCenter,
            NineSlicePiece::BottomRight,
        ];
        let mut out = [NineSliceRect {
            piece: NineSlicePiece::TopLeft,
            x: 0,
            y: 0,
            w: 0,
            h: 0,
        }; 9];
        for row in 0..3 {
            for col in 0..3 {
                let i = row * 3 + col;
                out[i] = NineSliceRect {
                    piece: pieces[i],
                    x: xs[col],
                    y: ys[row],
                    w: xs[col + 1] - xs[col],
                    h: ys[row + 1] - ys[row],
                };
            }
        }
        out
    }

    /// This slice scaled for a variant (round-half-away per border,
    /// at least the same relative widths; revalidated against the
    /// scaled trim by set validation).
    pub fn scaled(&self, scale: f32) -> Self {
        Self {
            left: scaled_px(self.left as f32, scale),
            right: scaled_px(self.right as f32, scale),
            top: scaled_px(self.top as f32, scale),
            bottom: scaled_px(self.bottom as f32, scale),
        }
    }
}

/// Scale a pixel quantity: round half away from zero; non-positive
/// results clamp to 0 (borders may legitimately scale to 0, frame
/// dimensions go through `scaled_dim` instead).
pub(crate) fn scaled_px(v: f32, scale: f32) -> u32 {
    let r = (v * scale).round();
    if !r.is_finite() || r <= 0.0 {
        0
    } else if r >= u32::MAX as f32 {
        u32::MAX
    } else {
        r as u32
    }
}

/// Scale a size dimension: like [`scaled_px`] but never below 1px
/// (a frame dimension must stay positive).
fn scaled_dim(v: f32, scale: f32) -> u32 {
    scaled_px(v, scale).max(1)
}

// ─────────────────────────────────────────────────────────────────────────
// Set sources and variants
// ─────────────────────────────────────────────────────────────────────────

/// Content hash of one map's pixels for one logical frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapHash {
    /// Which map this hash belongs to.
    pub map: MapKind,
    /// Hash (lowercase hex by convention; opaque here).
    pub hash: String,
}

/// One logical frame of a texture set: geometry shared by every map
/// (source size, trim, pivot — the C01 inputs), an optional
/// nine-slice, and per-map content hashes. Maps differ only in
/// `map_hashes`; geometry identity is what makes the common packing
/// aligned by construction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextureSetSource {
    /// Caller-owned logical identity (never re-minted by packing).
    pub id: StableId,
    /// Untrimmed source size in px (same in every map).
    pub source_size: Size,
    /// Trim rect top-left inside the source image, in px.
    pub trim_offset: Vec2,
    /// Trimmed content size in px, before packing rotation.
    pub trim_size: Size,
    /// Normalized pivot in the untrimmed frame (C01).
    pub pivot: Pivot,
    /// Nine-slice borders in trimmed-frame px, when declared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nine_slice: Option<NineSlice>,
    /// Per-map content hashes: empty (dedup off) or exactly the
    /// set's declared maps. Two logical frames dedup only when
    /// their combined hash over all maps matches.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub map_hashes: Vec<MapHash>,
}

impl TextureSetSource {
    /// Logical source viewed from a C14 [`AtlasSource`] (no
    /// nine-slice, dedup off — its hash is not a per-map hash).
    pub fn from_atlas_source(source: &AtlasSource) -> Self {
        Self {
            id: source.id.clone(),
            source_size: source.source_size,
            trim_offset: source.trim_offset,
            trim_size: source.trim_size,
            pivot: source.pivot,
            nine_slice: None,
            map_hashes: Vec::new(),
        }
    }

    /// The C14 packer input for this frame under a caller-combined
    /// content hash (see [`TextureSetSource::combined_hash`]).
    pub fn to_atlas_source(&self, content_hash: String) -> AtlasSource {
        AtlasSource {
            id: self.id.clone(),
            source_size: self.source_size,
            trim_offset: self.trim_offset,
            trim_size: self.trim_size,
            pivot: self.pivot,
            content_hash,
            provenance: None,
        }
    }

    /// Combined hash over the declared maps in declared order
    /// (length-framed SHA-256). Empty when no map hashes are set.
    pub fn combined_hash(&self, maps: &[MapKind]) -> String {
        if self.map_hashes.is_empty() {
            return String::new();
        }
        let mut hasher = Sha256::new();
        for map in maps {
            let hash = self
                .map_hashes
                .iter()
                .find(|mh| &mh.map == map)
                .map(|mh| mh.hash.as_str())
                .unwrap_or("");
            hasher.update((hash.len() as u64).to_le_bytes());
            hasher.update(hash.as_bytes());
        }
        hex::encode(hasher.finalize())
    }

    /// Trim size in whole px (frames are whole-pixel validated).
    pub fn trim_px(&self) -> Result<(u32, u32), TextureSetError> {
        let whole = |v: f32| v.is_finite() && v.fract().abs() < 1e-4 && v >= 1.0;
        if !whole(self.trim_size.w) || !whole(self.trim_size.h) {
            return Err(TextureSetError::InvalidSet(format!(
                "frame {} trim_size must be whole positive pixels, got {}x{}",
                self.id, self.trim_size.w, self.trim_size.h
            )));
        }
        Ok((
            self.trim_size.w.round() as u32,
            self.trim_size.h.round() as u32,
        ))
    }

    /// Validate geometry (via the C14 source rules), nine-slice
    /// against the trim, and map-hash coverage against `maps`.
    pub fn validate(&self, maps: &[MapKind]) -> Result<(), TextureSetError> {
        self.to_atlas_source(String::new()).validate()?;
        let (tw, th) = self.trim_px()?;
        if let Some(slice) = &self.nine_slice {
            slice.validate_for(&self.id, tw, th)?;
        }
        if !self.map_hashes.is_empty() {
            let declared: BTreeSet<&MapKind> = maps.iter().collect();
            let mut seen: BTreeSet<&MapKind> = BTreeSet::new();
            for mh in &self.map_hashes {
                if !declared.contains(&mh.map) {
                    return Err(TextureSetError::InvalidSet(format!(
                        "frame {} hashes undeclared map {}",
                        self.id,
                        mh.map.slug()
                    )));
                }
                if !seen.insert(&mh.map) {
                    return Err(TextureSetError::InvalidSet(format!(
                        "frame {} has duplicate hash for map {}",
                        self.id,
                        mh.map.slug()
                    )));
                }
            }
            if seen.len() != declared.len() {
                return Err(TextureSetError::InvalidSet(format!(
                    "frame {} must hash every declared map or none ({} of {})",
                    self.id,
                    seen.len(),
                    declared.len()
                )));
            }
        }
        Ok(())
    }
}

/// Frame id of a variant expansion: bare logical id at scale 1.0,
/// otherwise `<logical>@<variant-name>`.
pub fn variant_id(logical: &StableId, variant: &VariantSpec) -> StableId {
    if variant.is_base() {
        logical.clone()
    } else {
        StableId::new(format!("{}@{}", logical.as_str(), variant.name))
    }
}

/// Split an expanded frame id into (logical id, variant name): the
/// suffix after the LAST `@` when present. Logical ids containing
/// `@` therefore round-trip only when the suffix is a declared
/// variant name — callers with `@` in ids should check membership.
pub fn split_variant_id(id: &StableId) -> (StableId, Option<String>) {
    match id.as_str().rfind('@') {
        Some(pos) if pos > 0 && pos + 1 < id.as_str().len() => (
            StableId::new(&id.as_str()[..pos]),
            Some(id.as_str()[pos + 1..].to_string()),
        ),
        _ => (id.clone(), None),
    }
}

/// Derive the scaled [`AtlasSource`] of one variant: source/trim
/// sizes and trim offset scale with whole-pixel rounding (trim
/// clamped inside the scaled canvas, at least 1px), the normalized
/// pivot is preserved verbatim — in Image space the variant pivot
/// is the source pivot multiplied by the scale (up to the size
/// rounding). The content hash is suffixed with the variant name
/// (non-base only) so variants never dedup across scales.
pub fn scaled_source(base: &AtlasSource, variant: &VariantSpec) -> AtlasSource {
    let scale = variant.scale;
    let source_w = scaled_dim(base.source_size.w, scale);
    let source_h = scaled_dim(base.source_size.h, scale);
    let mut trim_w = scaled_dim(base.trim_size.w, scale).min(source_w);
    let mut trim_h = scaled_dim(base.trim_size.h, scale).min(source_h);
    trim_w = trim_w.max(1);
    trim_h = trim_h.max(1);
    let off_x = scaled_px(base.trim_offset.x, scale).min(source_w - trim_w);
    let off_y = scaled_px(base.trim_offset.y, scale).min(source_h - trim_h);
    let content_hash = if variant.is_base() || base.content_hash.is_empty() {
        base.content_hash.clone()
    } else {
        format!("{}@{}", base.content_hash, variant.name)
    };
    AtlasSource {
        id: variant_id(&base.id, variant),
        source_size: Size::new(source_w as f32, source_h as f32),
        trim_offset: Vec2::new(off_x as f32, off_y as f32),
        trim_size: Size::new(trim_w as f32, trim_h as f32),
        pivot: base.pivot,
        content_hash,
        provenance: None,
    }
}

/// One expanded frame: the logical source it derives from, the
/// variant (when the set declares variants), and the packer input.
#[derive(Debug, Clone, PartialEq)]
pub struct ExpandedFrame {
    /// Logical (unexpanded) frame id.
    pub logical_id: StableId,
    /// Variant name, when the set declares variants (`None` for an
    /// unvarianted set; the base variant reports its name).
    pub variant_name: Option<String>,
    /// Packer input for this expanded frame.
    pub source: AtlasSource,
}

/// An associated set of maps over one logical frame list, with the
/// set's own fixed [`PackOptions`] and declared memory limits. This
/// is the complete pure-model input: packing it always yields the
/// same common distribution for every declared map.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextureSet {
    /// Set name (fingerprint component; caller-owned).
    pub name: String,
    /// Declared maps, in hash-combination order. At least one.
    pub maps: Vec<MapKind>,
    /// Logical frames shared by every map.
    pub sources: Vec<TextureSetSource>,
    /// Fixed packing options of this set (algorithm, capacity,
    /// rotation, padding, POT, area budget). Declared per set so
    /// the common distribution is stable and reproducible.
    pub options: crate::atlas::PackOptions,
    /// Declared variants; empty means the bare logical frames only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<VariantSpec>,
    /// Declared memory caps, enforced at validation/packing time.
    #[serde(default)]
    pub limits: TextureSetLimits,
}

/// Texture-set configuration carried by the GUI studio state
/// (C15): which maps the studio sources form, which variants to
/// expand, and the caps. Geometry stays in
/// `AtlasStudioState::sources` (single source of truth, no
/// duplication in the document).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextureSetConfig {
    /// Declared maps (at least one).
    pub maps: Vec<MapKind>,
    /// Declared variants (empty = base frames only).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<VariantSpec>,
    /// Declared memory caps.
    #[serde(default)]
    pub limits: TextureSetLimits,
}

impl TextureSetConfig {
    /// Validate maps/variants/limits standalone.
    pub fn validate(&self) -> Result<(), TextureSetError> {
        validate_maps(&self.maps)?;
        validate_variants(&self.variants)?;
        self.limits.validate()
    }
}

fn validate_maps(maps: &[MapKind]) -> Result<(), TextureSetError> {
    if maps.is_empty() {
        return Err(TextureSetError::InvalidSet(
            "a texture set declares at least one map".to_string(),
        ));
    }
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for map in maps {
        if !seen.insert(map.slug()) {
            return Err(TextureSetError::InvalidSet(format!(
                "duplicate map declaration {}",
                map.slug()
            )));
        }
    }
    Ok(())
}

fn validate_variants(variants: &[VariantSpec]) -> Result<(), TextureSetError> {
    let mut names: BTreeSet<&str> = BTreeSet::new();
    let mut bases = 0usize;
    for v in variants {
        v.validate()?;
        if !names.insert(v.name.as_str()) {
            return Err(TextureSetError::InvalidSet(format!(
                "duplicate variant name {:?}",
                v.name
            )));
        }
        if v.is_base() {
            bases += 1;
        }
    }
    if bases > 1 {
        return Err(TextureSetError::InvalidSet(
            "at most one scale-1.0 (base) variant may be declared: expanded ids would collide"
                .to_string(),
        ));
    }
    Ok(())
}

impl TextureSet {
    /// Expand variants: logical frames × declared variants (or the
    /// bare frames when no variants are declared), in logical
    /// source order then variant declaration order.
    pub fn expanded_frames(&self) -> Vec<ExpandedFrame> {
        let mut out = Vec::new();
        for source in &self.sources {
            let combined = source.combined_hash(&self.maps);
            let base = source.to_atlas_source(combined);
            if self.variants.is_empty() {
                out.push(ExpandedFrame {
                    logical_id: source.id.clone(),
                    variant_name: None,
                    source: base,
                });
            } else {
                for variant in &self.variants {
                    out.push(ExpandedFrame {
                        logical_id: source.id.clone(),
                        variant_name: Some(variant.name.clone()),
                        source: scaled_source(&base, variant),
                    });
                }
            }
        }
        out
    }

    /// Expanded packer inputs (see [`TextureSet::expanded_frames`]).
    pub fn expanded_sources(&self) -> Vec<AtlasSource> {
        self.expanded_frames()
            .into_iter()
            .map(|f| f.source)
            .collect()
    }

    /// Estimated decoded RGBA bytes of the expanded set
    /// (Σ untrimmed px × 4 × declared maps).
    pub fn estimated_bytes(&self) -> u64 {
        let px: u64 = self
            .expanded_sources()
            .iter()
            .map(|s| s.source_size.w as u64 * s.source_size.h as u64)
            .sum();
        px * 4 * self.maps.len() as u64
    }

    /// Full set validation: maps, variants, limits, per-source
    /// geometry/nine-slice/hash coverage, expanded-id uniqueness,
    /// and the memory caps over the expanded frames.
    pub fn validate(&self) -> Result<(), TextureSetError> {
        if self.name.trim().is_empty() {
            return Err(TextureSetError::InvalidSet(
                "texture set name must be non-empty".to_string(),
            ));
        }
        validate_maps(&self.maps)?;
        validate_variants(&self.variants)?;
        self.limits.validate()?;
        self.options.validate()?;
        let mut ids: BTreeSet<&StableId> = BTreeSet::new();
        for source in &self.sources {
            source.validate(&self.maps)?;
            if !ids.insert(&source.id) {
                return Err(TextureSetError::DuplicateId(source.id.clone()));
            }
        }
        let expanded = self.expanded_frames();
        let mut seen: BTreeSet<&StableId> = BTreeSet::new();
        for frame in &expanded {
            if !seen.insert(&frame.source.id) {
                return Err(TextureSetError::DuplicateId(frame.source.id.clone()));
            }
            // A scaled nine-slice revalidates against the scaled trim.
            if let Some(logical) = self.sources.iter().find(|s| s.id == frame.logical_id) {
                if let (Some(slice), Some(name)) = (logical.nine_slice, &frame.variant_name) {
                    let variant = self
                        .variants
                        .iter()
                        .find(|v| &v.name == name)
                        .expect("expanded frame variant is declared");
                    let scaled = slice.scaled(variant.scale);
                    scaled.validate_for(
                        &frame.source.id,
                        frame.source.trim_size.w as u32,
                        frame.source.trim_size.h as u32,
                    )?;
                }
            }
            if let Some(limit) = self.limits.max_px_per_sheet {
                let px = frame.source.source_size.w as u64 * frame.source.source_size.h as u64;
                if px > limit {
                    return Err(TextureSetError::FrameTooLarge {
                        id: frame.source.id.clone(),
                        px,
                        limit,
                    });
                }
            }
        }
        if let Some(limit) = self.limits.max_bytes_per_set {
            let bytes = self.estimated_bytes();
            if bytes > limit {
                return Err(TextureSetError::SetTooLarge { bytes, limit });
            }
        }
        Ok(())
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Rect packing of a set (one AtlasPlan for every map)
// ─────────────────────────────────────────────────────────────────────────

/// The result of packing a texture set with a rect algorithm: ONE
/// [`AtlasPlan`] shared by every declared map (the alignment
/// contract), plus the set identity it was packed under.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextureSetPlan {
    /// Plan format version ([`TEXTURE_SET_PLAN_VERSION`]).
    pub version: u32,
    /// Set name (verbatim from the set).
    pub name: String,
    /// Declared maps this plan distributes identically.
    pub maps: Vec<MapKind>,
    /// Declared variants the frames were expanded with.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<VariantSpec>,
    /// Declared memory caps the set was validated under.
    #[serde(default)]
    pub limits: TextureSetLimits,
    /// Fixed options of the set (equal to `plan.options`).
    pub options: crate::atlas::PackOptions,
    /// The single shared packing (per-map sheets compose from it).
    pub plan: AtlasPlan,
    /// SHA-256 over the inner plan fingerprint + set name + map
    /// slugs + variant declarations. Deterministic for identical
    /// set + options; input source order does not matter.
    pub fingerprint: String,
}

impl TextureSetPlan {
    /// Packed frame for an expanded frame id in the shared plan.
    pub fn frame_for(&self, id: &StableId) -> Option<&PackedFrame> {
        self.plan.frame_for(id)
    }

    /// Self-contained validation: version, maps, inner plan
    /// invariants, and options agreement between set and plan.
    pub fn validate(&self) -> Result<(), TextureSetError> {
        let bad = |m: String| TextureSetError::InvalidSet(m);
        if self.version != TEXTURE_SET_PLAN_VERSION {
            return Err(bad(format!(
                "texture set plan version {} != {TEXTURE_SET_PLAN_VERSION}",
                self.version
            )));
        }
        validate_maps(&self.maps)?;
        validate_variants(&self.variants)?;
        self.limits.validate()?;
        if self.options != self.plan.options {
            return Err(bad(
                "texture set options differ from inner plan options".to_string()
            ));
        }
        self.plan.validate()?;
        Ok(())
    }
}

fn texture_set_fingerprint(
    name: &str,
    maps: &[MapKind],
    variants: &[VariantSpec],
    plan_fp: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update((TEXTURE_SET_PLAN_VERSION as u64).to_le_bytes());
    for part in [name, plan_fp] {
        hasher.update((part.len() as u64).to_le_bytes());
        hasher.update(part.as_bytes());
    }
    for map in maps {
        let slug = map.slug();
        hasher.update((slug.len() as u64).to_le_bytes());
        hasher.update(slug.as_bytes());
    }
    for v in variants {
        hasher.update((v.name.len() as u64).to_le_bytes());
        hasher.update(v.name.as_bytes());
        hasher.update(v.scale.to_bits().to_le_bytes());
    }
    hex::encode(hasher.finalize())
}

/// Pack a texture set into its single shared [`AtlasPlan`].
///
/// Works for every registered rect algorithm (MaxRects, Grid and
/// the rect flavour of BitmapOccupancy). The mask-aware bitmap
/// variant is [`pack_texture_set_bitmap`]. Deterministic: identical
/// set + options ⇒ byte-identical plan regardless of source order.
pub fn pack_texture_set(set: &TextureSet) -> Result<TextureSetPlan, TextureSetError> {
    set.validate()?;
    let expanded = set.expanded_sources();
    let plan = pack_atlas(&expanded, &set.options)?;
    plan.validate()?;
    let fingerprint =
        texture_set_fingerprint(&set.name, &set.maps, &set.variants, &plan.fingerprint);
    Ok(TextureSetPlan {
        version: TEXTURE_SET_PLAN_VERSION,
        name: set.name.clone(),
        maps: set.maps.clone(),
        variants: set.variants.clone(),
        limits: set.limits,
        options: set.options.clone(),
        plan,
        fingerprint,
    })
}

/// Sheet-normalized UV rects `[u0, v0, u1, v1]` of the 9 nine-slice
/// pieces of a packed frame, in [`NineSlice::piece_rects`] order.
/// Piece rects are derived in trimmed-frame space, mapped through
/// the frame's packing rotation into its atlas rect, then
/// normalized by the sheet size — the same derived-at-consumption
/// contract as C14 (no UV channel is stored anywhere). Degenerate
/// pieces (borders meeting) yield zero-area UV rects.
pub fn nine_slice_uv_rects(
    frame: &PackedFrame,
    sheet: &AtlasSheet,
    slice: &NineSlice,
) -> Result<[[f32; 4]; 9], TextureSetError> {
    let whole = |v: f32| v.is_finite() && v.fract().abs() < 1e-4 && v >= 1.0;
    if !whole(frame.trim_size.w) || !whole(frame.trim_size.h) {
        return Err(TextureSetError::InvalidSet(format!(
            "frame {} trim_size must be whole positive pixels for nine-slice UVs",
            frame.id
        )));
    }
    let (tw, th) = (
        frame.trim_size.w.round() as u32,
        frame.trim_size.h.round() as u32,
    );
    slice.validate_for(&frame.id, tw, th)?;
    let mut out = [[0.0f32; 4]; 9];
    for (i, piece) in slice.piece_rects(tw, th).iter().enumerate() {
        let (ax, ay) = frame
            .rotation
            .rotate((piece.x as f32, piece.y as f32), frame.trim_size);
        let (bx, by) = frame.rotation.rotate(
            ((piece.x + piece.w) as f32, (piece.y + piece.h) as f32),
            frame.trim_size,
        );
        out[i] = [
            (ax.min(bx) + frame.atlas_rect.x as f32) / sheet.width as f32,
            (ay.min(by) + frame.atlas_rect.y as f32) / sheet.height as f32,
            (ax.max(bx) + frame.atlas_rect.x as f32) / sheet.width as f32,
            (ay.max(by) + frame.atlas_rect.y as f32) / sheet.height as f32,
        ];
    }
    Ok(out)
}

// ─────────────────────────────────────────────────────────────────────────
// Mask-aware bitmap-occupancy packing
// ─────────────────────────────────────────────────────────────────────────

/// Opaque-pixel mask of one trimmed frame, row-major (y down),
/// `opaque[y * w + x]`. Dimensions must equal the frame's trim size
/// (unrotated); rotation is applied by the packer/composer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BitmapMask {
    /// Mask width in px (= trim width).
    pub w: u32,
    /// Mask height in px (= trim height).
    pub h: u32,
    /// Row-major opaque flags, length `w * h`.
    pub opaque: Vec<bool>,
}

impl BitmapMask {
    /// Construct with the length invariant checked.
    pub fn new(w: u32, h: u32, opaque: Vec<bool>) -> Result<Self, TextureSetError> {
        let expected = (w as u64 * h as u64) as usize;
        if opaque.len() != expected {
            return Err(TextureSetError::InvalidSet(format!(
                "bitmap mask {w}x{h} needs {expected} flags, got {}",
                opaque.len()
            )));
        }
        Ok(Self { w, h, opaque })
    }

    /// Number of opaque pixels.
    pub fn opaque_count(&self) -> usize {
        self.opaque.iter().filter(|&&o| o).count()
    }

    /// Rotate the mask by a quarter turn, matching the pixel-exact
    /// image rotation of the CLI composer (`rotate_crop`): Cw90 maps
    /// source `(sx, sy)` to destination `(h - 1 - sy, sx)`.
    pub fn rotated(&self, turn: QuarterTurn) -> Self {
        let (w, h) = (self.w as usize, self.h as usize);
        let (rw, rh) = match turn {
            QuarterTurn::None | QuarterTurn::Cw180 => (w, h),
            QuarterTurn::Cw90 | QuarterTurn::Ccw90 => (h, w),
        };
        let mut out = vec![false; rw * rh];
        for sy in 0..h {
            for sx in 0..w {
                let (dx, dy) = match turn {
                    QuarterTurn::None => (sx, sy),
                    QuarterTurn::Cw90 => (h - 1 - sy, sx),
                    QuarterTurn::Cw180 => (w - 1 - sx, h - 1 - sy),
                    QuarterTurn::Ccw90 => (sy, w - 1 - sx),
                };
                out[dy * rw + dx] = self.opaque[sy * w + sx];
            }
        }
        Self {
            w: rw as u32,
            h: rh as u32,
            opaque: out,
        }
    }
}

/// One bitmap-packed frame: where its rotated trimmed content sits
/// in a sheet, plus the verbatim C01 inputs needed to compose and
/// to re-derive placements. Bounding rects of different placements
/// MAY overlap (interlocked transparent regions); opaque pixels
/// never do (see [`BitmapSetPlan::validate_with_masks`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BitmapPlacement {
    /// Expanded frame identity.
    pub id: StableId,
    /// Sheet index into [`BitmapSetPlan::sheets`].
    pub sheet_index: u32,
    /// Post-rotation content origin x in the sheet.
    pub x: u32,
    /// Post-rotation content origin y in the sheet.
    pub y: u32,
    /// Post-rotation content width.
    pub w: u32,
    /// Post-rotation content height.
    pub h: u32,
    /// Packing rotation applied to the trimmed content.
    pub rotation: QuarterTurn,
    /// Untrimmed source size (verbatim).
    pub source_size: Size,
    /// Trim offset inside the source image (verbatim).
    pub trim_offset: Vec2,
    /// Unrotated trimmed size (verbatim).
    pub trim_size: Size,
    /// Normalized pivot (verbatim).
    pub pivot: Pivot,
    /// Canonical member id when this is a dedup alias.
    pub canonical_id: StableId,
    /// All member ids sharing this placement (canonical only).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<StableId>,
}

impl BitmapPlacement {
    /// True when this entry physically occupies its pixels.
    pub fn is_canonical(&self) -> bool {
        self.canonical_id == self.id
    }
}

/// Result of mask-aware bitmap packing of a texture set: sheets +
/// placements + the set options/name/maps, with a fingerprint over
/// the expanded sources and options (same function as C14 plans, so
/// identical set + options ⇒ identical fingerprint).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BitmapSetPlan {
    /// Plan format version ([`TEXTURE_SET_PLAN_VERSION`]).
    pub version: u32,
    /// Set name (verbatim).
    pub name: String,
    /// Declared maps sharing this distribution.
    pub maps: Vec<MapKind>,
    /// Fixed options the set was packed with.
    pub options: crate::atlas::PackOptions,
    /// Output sheets, in multipack order.
    pub sheets: Vec<AtlasSheet>,
    /// One entry per expanded frame id, sorted by (sheet, id).
    pub placements: Vec<BitmapPlacement>,
    /// Deterministic fingerprint (see `plan_fingerprint`).
    pub fingerprint: String,
}

impl BitmapSetPlan {
    /// Placement for an expanded frame id.
    pub fn placement_for(&self, id: &StableId) -> Option<&BitmapPlacement> {
        self.placements.iter().find(|p| p.id == *id)
    }

    /// Independent oracle validation: sheet structure, bounds,
    /// alias consistency, and — recomputed from the masks — zero
    /// overlap of opaque pixels (dilated by nothing; the padding
    /// separation is a packer guarantee, disjointness is the
    /// correctness invariant). Every canonical placement needs its
    /// mask present with trim dimensions.
    pub fn validate_with_masks(
        &self,
        masks: &BTreeMap<StableId, BitmapMask>,
    ) -> Result<(), TextureSetError> {
        let bad = |m: String| TextureSetError::InvalidPlan(m);
        if self.version != TEXTURE_SET_PLAN_VERSION {
            return Err(bad(format!(
                "bitmap set plan version {} != {TEXTURE_SET_PLAN_VERSION}",
                self.version
            )));
        }
        self.options.validate()?;
        validate_maps(&self.maps)?;
        for (i, sheet) in self.sheets.iter().enumerate() {
            if sheet.index != i as u32 {
                return Err(bad(format!("sheet index {} out of order", sheet.index)));
            }
            if sheet.width == 0 || sheet.height == 0 {
                return Err(bad(format!("sheet {} has zero size", sheet.index)));
            }
            if self.options.power_of_two
                && !(sheet.width.is_power_of_two() && sheet.height.is_power_of_two())
            {
                return Err(bad(format!(
                    "sheet {} ({}x{}) is not power-of-two sized",
                    sheet.index, sheet.width, sheet.height
                )));
            }
        }
        let mut seen: BTreeSet<&StableId> = BTreeSet::new();
        let mut claimed: BTreeMap<(u32, u32, u32), &StableId> = BTreeMap::new();
        for p in &self.placements {
            if !seen.insert(&p.id) {
                return Err(bad(format!("duplicate placement id {}", p.id)));
            }
            let sheet = self
                .sheets
                .iter()
                .find(|s| s.index == p.sheet_index)
                .ok_or_else(|| {
                    bad(format!(
                        "placement {} references missing sheet {}",
                        p.id, p.sheet_index
                    ))
                })?;
            if p.x as u64 + p.w as u64 > sheet.width as u64
                || p.y as u64 + p.h as u64 > sheet.height as u64
            {
                return Err(bad(format!(
                    "placement {} ({},{},{},{}) outside sheet {} ({}x{})",
                    p.id, p.x, p.y, p.w, p.h, sheet.index, sheet.width, sheet.height
                )));
            }
            let (tw, th) = (p.trim_size.w.round() as u32, p.trim_size.h.round() as u32);
            let (ew, eh) = match p.rotation {
                QuarterTurn::None | QuarterTurn::Cw180 => (tw, th),
                QuarterTurn::Cw90 | QuarterTurn::Ccw90 => (th, tw),
            };
            if (p.w, p.h) != (ew, eh) {
                return Err(bad(format!(
                    "placement {} rect {}x{} does not match rotated trim {}x{}",
                    p.id, p.w, p.h, ew, eh
                )));
            }
            if p.is_canonical() {
                for alias in &p.aliases {
                    let member = self.placement_for(alias).ok_or_else(|| {
                        bad(format!("placement {} lists unknown alias {}", p.id, alias))
                    })?;
                    if member.canonical_id != p.id
                        || member.sheet_index != p.sheet_index
                        || (member.x, member.y, member.w, member.h, member.rotation)
                            != (p.x, p.y, p.w, p.h, p.rotation)
                    {
                        return Err(bad(format!(
                            "alias {} does not share canonical {} placement",
                            alias, p.id
                        )));
                    }
                }
                let mask = masks
                    .get(&p.id)
                    .ok_or_else(|| TextureSetError::MissingMask(p.id.clone()))?;
                if mask.w != tw || mask.h != th {
                    return Err(TextureSetError::MaskSizeMismatch {
                        id: p.id.clone(),
                        expected_w: tw,
                        expected_h: th,
                        actual_w: mask.w,
                        actual_h: mask.h,
                    });
                }
                let rotated = mask.rotated(p.rotation);
                for ry in 0..rotated.h {
                    for rx in 0..rotated.w {
                        if !rotated.opaque[(ry * rotated.w + rx) as usize] {
                            continue;
                        }
                        let key = (p.sheet_index, p.x + rx, p.y + ry);
                        if let Some(other) = claimed.insert(key, &p.id) {
                            return Err(bad(format!(
                                "opaque pixel overlap between {} and {} at ({}, {}) in sheet {}",
                                other, p.id, key.1, key.2, key.0
                            )));
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

/// Pack a texture set by mask-aware bitmap occupancy.
///
/// `masks` is keyed by EXPANDED frame id (variant ids included) and
/// each mask must match its frame's trim size. Placement is
/// first-fit over a per-sheet occupancy grid: scan origins row-major
/// (lowest y, then x; content origin at least `padding` from the
/// sheet edges and far edge), test only opaque pixels against the
/// grid, then claim each opaque pixel dilated by the padding ring
/// (Chebyshev), so distinct frames' opaque pixels stay separated by
/// more than `padding` while transparent regions may interlock and
/// bounding rects may overlap. Rotation follows the set policy:
/// `OnlyIfNeeded` rotates only when no unrotated origin fits,
/// `TryBoth` keeps the orientation whose first-fit origin is
/// smaller (y, then x; ties unrotated), `Never` never rotates.
/// Multipack: sequential sheets (`max_area` overflow or no fitting
/// origin opens a new sheet, mirroring MaxRects). Dedup mirrors
/// C14: expanded frames sharing (combined hash, trim size) with a
/// non-empty hash share one placement (canonical = lowest id).
/// Deterministic for identical set + masks + options; the scan is
/// O(capacity × opaque pixels) worst-case and the grid is capped at
/// 64M cells, both declared bounds of this honest slice.
pub fn pack_texture_set_bitmap(
    set: &TextureSet,
    masks: &BTreeMap<StableId, BitmapMask>,
) -> Result<BitmapSetPlan, TextureSetError> {
    set.validate()?;
    let options = &set.options;
    let expanded = set.expanded_frames();
    let (cap_w, cap_h) = options.capacity();
    let pad = options.padding;
    let cells = (cap_w as u64).checked_mul(cap_h as u64).unwrap_or(u64::MAX);
    if cells > 64_000_000 {
        return Err(TextureSetError::InvalidSet(format!(
            "bitmap occupancy capacity {cap_w}x{cap_h} ({cells} cells) exceeds the 64M-cell grid budget; reduce max_width/max_height"
        )));
    }
    // Mask presence/dimension gate for every expanded frame.
    for frame in &expanded {
        let mask = masks
            .get(&frame.source.id)
            .ok_or_else(|| TextureSetError::MissingMask(frame.source.id.clone()))?;
        let (tw, th) = (
            frame.source.trim_size.w.round() as u32,
            frame.source.trim_size.h.round() as u32,
        );
        if mask.w != tw || mask.h != th {
            return Err(TextureSetError::MaskSizeMismatch {
                id: frame.source.id.clone(),
                expected_w: tw,
                expected_h: th,
                actual_w: mask.w,
                actual_h: mask.h,
            });
        }
        if mask.opaque.len() != (tw as usize * th as usize) {
            return Err(TextureSetError::InvalidSet(format!(
                "bitmap mask for {} has {} flags, expected {}",
                frame.source.id,
                mask.opaque.len(),
                tw as usize * th as usize
            )));
        }
    }
    // Dedup grouping + pack order (descending trim area, ties by
    // lowest canonical id), mirroring the C14 packer.
    struct Item {
        canonical: usize,
        members: Vec<usize>,
        trim_w: u32,
        trim_h: u32,
    }
    let mut groups: BTreeMap<(String, u32, u32), Vec<usize>> = BTreeMap::new();
    let mut items: Vec<Item> = Vec::new();
    for (i, frame) in expanded.iter().enumerate() {
        let (tw, th) = (
            frame.source.trim_size.w.round() as u32,
            frame.source.trim_size.h.round() as u32,
        );
        if !frame.source.content_hash.is_empty() {
            groups
                .entry((frame.source.content_hash.clone(), tw, th))
                .or_default()
                .push(i);
        } else {
            items.push(Item {
                canonical: i,
                members: vec![i],
                trim_w: tw,
                trim_h: th,
            });
        }
    }
    for ((_, tw, th), members) in groups {
        let canonical = members
            .iter()
            .min_by(|&&a, &&b| expanded[a].source.id.cmp(&expanded[b].source.id))
            .copied()
            .unwrap_or(0);
        items.push(Item {
            canonical,
            members,
            trim_w: tw,
            trim_h: th,
        });
    }
    items.sort_by(|a, b| {
        let area_a = a.trim_w as u64 * a.trim_h as u64;
        let area_b = b.trim_w as u64 * b.trim_h as u64;
        area_b.cmp(&area_a).then_with(|| {
            expanded[a.canonical]
                .source
                .id
                .cmp(&expanded[b.canonical].source.id)
        })
    });
    // Capacity pre-check (inflated rect must fit in an allowed
    // orientation), mirroring pack_atlas.
    for item in &items {
        let (iw, ih) = (item.trim_w + 2 * pad, item.trim_h + 2 * pad);
        let fits_plain = iw <= cap_w && ih <= cap_h;
        let fits_rot = options.rotation != RotationPolicy::Never && ih <= cap_w && iw <= cap_h;
        if !fits_plain && !fits_rot {
            return Err(AtlasError::TooLarge {
                id: expanded[item.canonical].source.id.clone(),
                w: iw,
                h: ih,
                max_w: cap_w,
                max_h: cap_h,
            }
            .into());
        }
        if let Some(area) = options.max_area {
            if iw as u64 * ih as u64 > area {
                return Err(AtlasError::TooLarge {
                    id: expanded[item.canonical].source.id.clone(),
                    w: iw,
                    h: ih,
                    max_w: cap_w,
                    max_h: cap_h,
                }
                .into());
            }
        }
    }
    // First-fit search + claim over per-sheet occupancy grids.
    let find_first = |grid: &[u8], mask: &BitmapMask| -> Option<(u32, u32)> {
        let (rw, rh) = (mask.w, mask.h);
        if rw + 2 * pad > cap_w || rh + 2 * pad > cap_h {
            return None;
        }
        let stride = cap_w as usize;
        for oy in pad..=(cap_h - pad - rh) {
            for ox in pad..=(cap_w - pad - rw) {
                let mut fits = true;
                for my in 0..rh {
                    let row_start = (oy + my) as usize * stride + ox as usize;
                    for mx in 0..rw {
                        if mask.opaque[(my * rw + mx) as usize]
                            && grid[row_start + mx as usize] != 0
                        {
                            fits = false;
                            break;
                        }
                    }
                    if !fits {
                        break;
                    }
                }
                if fits {
                    return Some((ox, oy));
                }
            }
        }
        None
    };
    let claim = |grid: &mut [u8], mask: &BitmapMask, ox: u32, oy: u32| {
        let stride = cap_w as usize;
        let r = pad as i64;
        for my in 0..mask.h {
            for mx in 0..mask.w {
                if !mask.opaque[(my * mask.w + mx) as usize] {
                    continue;
                }
                let cx = ox as i64 + mx as i64;
                let cy = oy as i64 + my as i64;
                for dy in -r..=r {
                    for dx in -r..=r {
                        let (x, y) = (cx + dx, cy + dy);
                        if x >= 0 && y >= 0 && (x as u32) < cap_w && (y as u32) < cap_h {
                            grid[y as usize * stride + x as usize] = 1;
                        }
                    }
                }
            }
        }
    };
    let mut bins: Vec<Vec<u8>> = vec![vec![0u8; cells as usize]];
    let mut bin_areas: Vec<u64> = vec![0];
    let mut placed: Vec<(usize, u32, u32, u32, QuarterTurn)> = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let canon = &expanded[item.canonical].source;
        let mask = &masks[&canon.id];
        let inflated_area = (item.trim_w + 2 * pad) as u64 * (item.trim_h + 2 * pad) as u64;
        let last = bins.len() - 1;
        if let Some(area) = options.max_area {
            if bin_areas[last] > 0 && bin_areas[last] + inflated_area > area {
                bins.push(vec![0u8; cells as usize]);
                bin_areas.push(0);
            }
        }
        let rotated_mask = mask.rotated(QuarterTurn::Cw90);
        let try_in = |grid: &[u8]| -> Option<(u32, u32, QuarterTurn)> {
            let plain = find_first(grid, mask).map(|(x, y)| (x, y, QuarterTurn::None));
            match options.rotation {
                RotationPolicy::Never => plain,
                RotationPolicy::OnlyIfNeeded => match plain {
                    Some(p) => Some(p),
                    None => find_first(grid, &rotated_mask).map(|(x, y)| (x, y, QuarterTurn::Cw90)),
                },
                RotationPolicy::TryBoth => {
                    let rot =
                        find_first(grid, &rotated_mask).map(|(x, y)| (x, y, QuarterTurn::Cw90));
                    match (plain, rot) {
                        (Some(p), Some(r)) => {
                            if (r.1, r.0) < (p.1, p.0) {
                                Some(r)
                            } else {
                                Some(p)
                            }
                        }
                        (Some(p), None) => Some(p),
                        (None, Some(r)) => Some(r),
                        (None, None) => None,
                    }
                }
            }
        };
        let sheet_idx = bins.len() - 1;
        let found = try_in(&bins[sheet_idx]);
        let (sheet_idx, ox, oy, rotation) = match found {
            Some((x, y, rot)) => (sheet_idx as u32, x, y, rot),
            None => {
                bins.push(vec![0u8; cells as usize]);
                bin_areas.push(0);
                let ns = bins.len() - 1;
                match try_in(&bins[ns]) {
                    Some((x, y, rot)) => (ns as u32, x, y, rot),
                    None => {
                        return Err(AtlasError::TooLarge {
                            id: canon.id.clone(),
                            w: item.trim_w + 2 * pad,
                            h: item.trim_h + 2 * pad,
                            max_w: cap_w,
                            max_h: cap_h,
                        }
                        .into());
                    }
                }
            }
        };
        let used_mask = if rotation == QuarterTurn::Cw90 {
            &rotated_mask
        } else {
            mask
        };
        claim(&mut bins[sheet_idx as usize], used_mask, ox, oy);
        bin_areas[sheet_idx as usize] += inflated_area;
        placed.push((idx, sheet_idx, ox, oy, rotation));
    }
    // Assemble placements + sheets (extents include the padding
    // ring, POT-rounded like C14 when enabled).
    let mut placements_tmp: Vec<BitmapPlacement> = Vec::with_capacity(expanded.len());
    let mut extents: BTreeMap<u32, (u32, u32)> = BTreeMap::new();
    for &(item_idx, sheet_idx, ox, oy, rotation) in &placed {
        let item = &items[item_idx];
        let (rw, rh) = if rotation == QuarterTurn::Cw90 {
            (item.trim_h, item.trim_w)
        } else {
            (item.trim_w, item.trim_h)
        };
        let mut aliases_sorted: Vec<StableId> = item
            .members
            .iter()
            .filter(|&&m| m != item.canonical)
            .map(|&m| expanded[m].source.id.clone())
            .collect();
        aliases_sorted.sort();
        for &m in &item.members {
            let s = &expanded[m].source;
            placements_tmp.push(BitmapPlacement {
                id: s.id.clone(),
                sheet_index: sheet_idx,
                x: ox,
                y: oy,
                w: rw,
                h: rh,
                rotation,
                source_size: s.source_size,
                trim_offset: s.trim_offset,
                trim_size: s.trim_size,
                pivot: s.pivot,
                canonical_id: expanded[item.canonical].source.id.clone(),
                aliases: if m == item.canonical {
                    aliases_sorted.clone()
                } else {
                    Vec::new()
                },
            });
        }
        let e = extents.entry(sheet_idx).or_insert((0, 0));
        e.0 = e.0.max(ox + rw + pad);
        e.1 = e.1.max(oy + rh + pad);
    }
    placements_tmp.sort_by(|a, b| (a.sheet_index, &a.id).cmp(&(b.sheet_index, &b.id)));
    let sheet_count = if expanded.is_empty() {
        0
    } else {
        bins.len() as u32
    };
    let sheets: Vec<AtlasSheet> = (0..sheet_count)
        .map(|i| {
            let (w, h) = extents.get(&i).copied().unwrap_or((0, 0));
            let (w, h) = if options.power_of_two {
                (pot_ceil(w), pot_ceil(h))
            } else {
                (w, h)
            };
            AtlasSheet {
                index: i,
                width: w.max(1),
                height: h.max(1),
                extrude_px: options.extrude,
            }
        })
        .collect();
    let expanded_sources: Vec<AtlasSource> = expanded.iter().map(|f| f.source.clone()).collect();
    let fingerprint = plan_fingerprint(options, &expanded_sources);
    let plan = BitmapSetPlan {
        version: TEXTURE_SET_PLAN_VERSION,
        name: set.name.clone(),
        maps: set.maps.clone(),
        options: options.clone(),
        sheets,
        placements: placements_tmp,
        fingerprint,
    };
    plan.validate_with_masks(masks)?;
    Ok(plan)
}

// ─────────────────────────────────────────────────────────────────────────
// Splitter
// ─────────────────────────────────────────────────────────────────────────

/// How to cut one large image into cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitSpec {
    /// `cols` × `rows` cells; remainder pixels go to the last
    /// column/row. Every cell is at least 1px (grid larger than the
    /// image is an error, never empty cells).
    Grid {
        /// Number of columns.
        cols: u32,
        /// Number of rows.
        rows: u32,
    },
    /// Fixed tile size in px; the last column/row is clipped to the
    /// image edge (smaller edge tiles).
    Tile {
        /// Tile width in px.
        width: u32,
        /// Tile height in px.
        height: u32,
    },
}

impl SplitSpec {
    /// Resolve to (cols, rows) for an image size.
    pub fn resolve(&self, image_w: u32, image_h: u32) -> Result<(u32, u32), TextureSetError> {
        match *self {
            SplitSpec::Grid { cols, rows } => {
                if cols == 0 || rows == 0 {
                    return Err(TextureSetError::InvalidSplit(format!(
                        "grid must be at least 1x1, got {cols}x{rows}"
                    )));
                }
                if cols > image_w || rows > image_h {
                    return Err(TextureSetError::InvalidSplit(format!(
                        "grid {cols}x{rows} exceeds image {image_w}x{image_h}: cells would be empty"
                    )));
                }
                Ok((cols, rows))
            }
            SplitSpec::Tile { width, height } => {
                if width == 0 || height == 0 {
                    return Err(TextureSetError::InvalidSplit(format!(
                        "tile size must be at least 1x1, got {width}x{height}"
                    )));
                }
                Ok((
                    image_w.div_ceil(width).max(1),
                    image_h.div_ceil(height).max(1),
                ))
            }
        }
    }
}

/// One splitter cell rect inside the source image (px, y down).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitRect {
    /// Left edge in source px.
    pub x: u32,
    /// Top edge in source px.
    pub y: u32,
    /// Cell width in px.
    pub w: u32,
    /// Cell height in px.
    pub h: u32,
}

/// One cell produced by [`split_sources`]: stable row-major id, its
/// rect in the source image, and the packer source for the cropped
/// cell image (full-cell trim, center pivot of the cell).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SplitCell {
    /// Cell id: `<base>_<row>_<col>`.
    pub id: StableId,
    /// Row index (0 = top).
    pub row: u32,
    /// Column index (0 = left).
    pub col: u32,
    /// Cell rect inside the source image.
    pub rect: SplitRect,
    /// Packer source of the cropped cell (untrimmed cell image).
    pub source: AtlasSource,
}

/// Cut `image_w`×`image_h` into cells in ROW-MAJOR order (top row
/// first, left to right within the row) — the declared stable
/// order. Ids are `<base>_<row>_<col>` with unpadded decimal
/// indices, so a cell's position is recoverable from its id alone.
/// Remainder pixels (grid) go to the last column/row; tile mode
/// clips edge tiles. Recomposing cells at their rects reproduces
/// the source image pixel-exactly (asserted in CLI tests).
pub fn split_sources(
    base: &str,
    image_w: u32,
    image_h: u32,
    spec: &SplitSpec,
) -> Result<Vec<SplitCell>, TextureSetError> {
    if base.is_empty() {
        return Err(TextureSetError::InvalidSplit(
            "split base id must be non-empty".to_string(),
        ));
    }
    if image_w == 0 || image_h == 0 {
        return Err(TextureSetError::InvalidSplit(format!(
            "image size must be positive, got {image_w}x{image_h}"
        )));
    }
    let (cols, rows) = spec.resolve(image_w, image_h)?;
    let axis = |total: u32, count: u32, idx: u32, tile: Option<u32>| -> (u32, u32) {
        // (start, size) for one cell along an axis.
        match tile {
            Some(t) => {
                let start = idx * t;
                (start, t.min(total - start))
            }
            None => {
                let cell = total / count;
                let start = idx * cell;
                let size = if idx + 1 == count {
                    total - start
                } else {
                    cell
                };
                (start, size)
            }
        }
    };
    let (tile_w, tile_h) = match *spec {
        SplitSpec::Tile { width, height } => (Some(width), Some(height)),
        SplitSpec::Grid { .. } => (None, None),
    };
    let mut out = Vec::with_capacity((cols * rows) as usize);
    for row in 0..rows {
        for col in 0..cols {
            let (x, w) = axis(image_w, cols, col, tile_w);
            let (y, h) = axis(image_h, rows, row, tile_h);
            let id = StableId::new(format!("{base}_{row}_{col}"));
            out.push(SplitCell {
                id: id.clone(),
                row,
                col,
                rect: SplitRect { x, y, w, h },
                source: AtlasSource::new(id, w, h),
            });
        }
    }
    Ok(out)
}
