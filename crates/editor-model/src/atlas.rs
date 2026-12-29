//! Atlas Studio packing core (TASK-220, composable-studio C14).
//!
//! A pure, deterministic texture-packing engine in the spirit of
//! TexturePacker (independent reimplementation: the MaxRects algorithm
//! is public literature, no TexturePacker code is used): sources are
//! trimmed frames keyed by [`StableId`], packed into one or more atlas
//! sheets with padding, optional quarter-turn rotation, optional
//! power-of-two sizing and extrusion metadata. The output is an
//! [`AtlasPlan`] whose per-source [`FramePlacement`]s (C01,
//! TASK-207) reference pixels in Atlas space; this module builds on
//! that contract and never redefines coordinates.
//!
//! ## Coordinate pipeline
//!
//! `Image --trim--> Frame --pack(rotation, padding)--> Atlas` — exactly
//! the C01 pipeline. Each [`AtlasSource`] carries the untrimmed image
//! size, the trim rect (`trim_offset` + `trim_size`) and the normalized
//! [`Pivot`]; packing chooses `atlas_rect` + [`QuarterTurn`] per source
//! and [`AtlasPlan::frame_placement`] reconstructs the C01
//! `FramePlacement` verbatim, so every existing conversion
//! (frame/atlas/local) applies unchanged to packed frames.
//!
//! ## UV contract (decision resolving the C13 warnings)
//!
//! `MeshGeometry` (C03) has no UV channel and adding one would break
//! the byte-exact serialization of the 31 blueprint attachments, so
//! this slice deliberately does **not** touch it. Instead the atlas
//! registers rects per source id (the `FramePlacement` above) and UVs
//! are *derived at consumption*: [`uv_for_local_point`] maps a
//! mesh-local point through bounds normalization (the fix for C13's
//! identity-XY UVs leaving `[0, 1]`: normalize by the piece bounds
//! first) into the frame's atlas rect, yielding sheet-normalized
//! `[0, 1]` UVs that respect trim, rotation and padding. A future
//! additive UV channel with a format version bump can adopt these
//! derived values verbatim; nothing here precludes it, and nothing
//! persisted changes today.
//!
//! ## Algorithms and declared policies
//!
//! - **MaxRects** (bin packing over free rectangles): each bin starts
//!   as one free rect of capacity size; placing a rect splits every
//!   intersecting free rect and prunes contained ones. Placement
//!   choice heuristic is declared in [`PackOptions::heuristic`]
//!   (default `BestShortSideFit`). Ties break by lowest y, then x, so
//!   packing is fully deterministic for a given input set.
//! - **Resource bounds (TASK-310)**: each MaxRects bin retains at
//!   most [`MAX_FREE_RECTS_PER_BIN`] free rects (smallest-area ones
//!   discarded at the end of the `occupy` that exceeds the cap; see
//!   the constant for why validity is preserved), the prune is
//!   incremental (only split remainders are containment-checked —
//!   provably the same set as the previous full O(F²) prune), and
//!   `ContactPoint` sums only edge-adjacent placed rects via an
//!   adjacency index instead of scanning every placed rect per
//!   candidate. BitmapOccupancy packs at most
//!   [`MAX_BITMAP_ITEMS_PER_SHEET`] items per sheet (overflow opens
//!   a new sheet, like `max_area`).
//! - **Grid**: uniform cells sized to the largest (padded) source;
//!   frames placed row-major. With rotation allowed, landscape frames
//!   are stored rotated to portrait and the cell is
//!   `(max min-side, max max-side)`, so every frame fits its cell.
//! - **Rotation**: quarter turns only (`Cw90` from packing; `Cw180`/
//!   `Ccw90` remain representable in `FramePlacement` but the packer
//!   never emits them). `RotationPolicy::OnlyIfNeeded` (default)
//!   rotates only when no unrotated placement exists in the current
//!   bin; `TryBoth` scores both orientations with the heuristic and
//!   keeps the better (ties prefer unrotated); `Never` disables it.
//! - **Padding/extrusion**: every frame reserves a `padding` ring on
//!   all sides inside its occupied rect, so distinct frames are never
//!   closer than `padding` px and the ring is where pixel extrusion
//!   (edge replication, performed by the native CLI composer) lives.
//!   `extrude <= padding` is validated: extrusion may fill the ring,
//!   never another frame's pixels.
//! - **Multipack**: when a frame fits no free rect (MaxRects) or no
//!   cell (Grid), or the bin's area budget (`max_area`) would be
//!   exceeded, a new sheet opens. A single frame larger than bin
//!   capacity is an explicit [`AtlasError::TooLarge`], never clamped.
//! - **Power of two**: when enabled, bin capacity per dimension is
//!   the largest power of two `<= max_*` and each sheet's final size
//!   rounds up to a power of two, so sizes are POT by construction.
//! - **Dedup**: sources sharing `(content_hash, trim_size)` with a
//!   non-empty hash are byte-identical frames: they share one atlas
//!   rect and rotation (canonical = lowest id), each keeping its own
//!   `FramePlacement` (source size / trim offset / pivot may differ
//!   per alias). Empty hash disables dedup for that source.
//! - **Order & identity stability**: canonical items pack in
//!   descending trim-area order (ties by lowest id). Adding a source
//!   and repacking may move rects but never changes any `StableId` —
//!   ids are caller-owned and the packer mints none.
//!
//! ## Publication (C02) and undo (document log)
//!
//! The pack is a natural C02 derivative: [`atlas_recipe_definition`]
//! (kind `atlas.pack`, algorithm version 1) plus
//! [`AtlasRecipeExecutor`] turn a JSON source manifest + options
//! params into plan-JSON bytes; the registry's fingerprint covers
//! recipe version, options and manifest bytes, and a failed pack
//! leaves the previously published plan intact (asserted in tests).
//! For the GUI, [`AtlasStudioState`] persists under
//! [`ATLAS_STUDIO_KEY`] in `SceneDocument::extension_data` and
//! mutates only through `Command::SetAtlasStudioState`, so repack is
//! an undoable document command exactly like C12's rig studio.
//!
//! ## Explicitly NOT_RUN in this slice
//!
//! - **SDK/MCP/WebMCP/Code Mode ops**: no dispatch wiring added;
//!   declared NOT_RUN (the CLI batch op and the GUI panel are the
//!   exercised surfaces). All types are serde, so adapters can carry
//!   them verbatim once wired.
//! - **Pixel composition in `editor-model`**: the pure core packs
//!   rects only. PNG composition + pixel extrusion live in the
//!   native CLI (`editor-application::atlas_cli`, `image` crate
//!   already in the tree via Bevy); the model declares `extrude_px`
//!   per sheet and the CLI asserts pixel reconstruction.
//! - **GPU texture formats (BC/DXT/KTX2/Basis), C15**: NOT_RUN — see
//!   `crate::texture_set` module docs for the encoder evaluation;
//!   PNG remains the lossless interchange format of this slice.
//! - **Texture sets, variants, nine-slice, splitter, mask-aware
//!   bitmap packing, C15**: `crate::texture_set` builds on this
//!   plan; `PackAlgorithm::BitmapOccupancy` here is the rect-only
//!   first-fit flavour (no pixel data in the pure packer).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::animation_clip::AtlasRect;
use crate::composition::{FramePlacement, Pivot, QuarterTurn, Size};
use crate::document::Vec2;
use crate::ids::StableId;
use crate::recipes::{RecipeDefinition, RecipeExecutor, RecipeId};
use crate::sprite::{SpriteDocument, sprite_revision};

/// Format version of [`AtlasPlan`] JSON.
pub const ATLAS_PLAN_VERSION: u32 = 1;
/// `extension_data` key the atlas studio state persists under.
pub const ATLAS_STUDIO_KEY: &str = "atlas_studio";
/// Provenance reference used by the active scene's Sprite Studio
/// document (TASK-765). Sources sent from its frames carry this
/// reference, the frame index and the sprite revision observed at
/// selection time; staleness is judged against the live document.
pub const SPRITE_STUDIO_REFERENCE: &str = "sprite_studio";
/// C02 recipe kind produced by [`atlas_recipe_definition`].
pub const ATLAS_RECIPE_KIND: &str = "atlas.pack";
/// C02 recipe id for the atlas packer.
pub const ATLAS_RECIPE_ID: &str = "atlas.pack";
/// Algorithm version of the atlas recipe (part of the C02 fingerprint).
pub const ATLAS_RECIPE_VERSION: u32 = 1;

/// TASK-310 (audit 2026-12, Baja): hard cap on free rectangles
/// retained per MaxRects bin.
///
/// Policy: at the end of every `occupy` whose incremental prune
/// leaves more than this many free rects, the smallest-area free
/// rects are discarded (ties keep the earlier list position) until
/// exactly this many remain. Discarding happens only in bins large
/// enough to exceed the cap — the 200-frame benchmark fixture peaks
/// at 166 candidate rects pre-prune (post-prune counts are never
/// larger than the pre-prune candidate list), so every fixture in
/// the existing suites stays below the cap and packs identically.
/// Bins far larger than those fixtures do exceed it (measured
/// post-prune peak 274 on a 5000-frame multipack fixture): there
/// the smallest-area discards can change the layout — sheet extents
/// differ from the uncapped pack — which the test
/// `maxrects_free_rect_cap_keeps_plan_valid_in_large_bin` pins.
///
/// Why the result stays valid for atlas consumers: a placement is
/// only ever made inside a retained free rect, and `occupy` splits
/// every intersecting free rect around the placed rect, so placed
/// rects never overlap regardless of which free rects are retained.
/// Dropping a free rect only forgoes its origin as a placement
/// candidate — in the worst case a frame opens a new sheet instead
/// of using a dropped sliver. Consumers (`FramePlacement`
/// reconstruction, derived UVs, `AtlasPlan::validate`, the CLI
/// pixel composer) read only placed rects, never the free list, so
/// pivots/references semantics are unchanged; only sheet count or
/// positions may differ in extreme bins that exceed the cap. The
/// cap bounds per-placement work: the incremental prune checks
/// each new remainder against at most this many rects and `find`
/// scans at most this many candidates, so packing cost grows
/// linearly in the number of items instead of quadratically in
/// the free-rect count.
pub const MAX_FREE_RECTS_PER_BIN: usize = 192;

/// TASK-310: hard cap on items packed into one BitmapOccupancy
/// sheet, coherent with the 64M-cell grid budget
/// ([`BITMAP_GRID_CELL_BUDGET`]): at minimum 1-cell footprints a
/// sheet could otherwise accumulate up to that many items, each
/// paying a first-fit scan of up to `cells` positions over a
/// progressively fuller grid — quadratic scan repetitions per
/// sheet. Capping items at 8192 bounds those repetitions per
/// sheet independently of frame size; overflow opens a new sheet
/// exactly like the `max_area` budget, so packing never fails
/// because of this cap — only the sheet split changes, and only
/// beyond 8192 items in one sheet.
pub const MAX_BITMAP_ITEMS_PER_SHEET: usize = 8192;

/// TASK-310: per-sheet occupancy-grid cell budget for
/// BitmapOccupancy (was the inline 64M literal).
pub const BITMAP_GRID_CELL_BUDGET: u64 = 64_000_000;

// ─────────────────────────────────────────────────────────────────────────
// Errors
// ─────────────────────────────────────────────────────────────────────────

/// Errors returned by packing, plan validation and studio edits.
/// Packing never clamps or guesses: oversized frames and malformed
/// sources are explicit errors, and a failed repack leaves any
/// previously published/stored plan untouched at the call layer.
#[derive(Debug, Error, Clone, PartialEq)]
pub enum AtlasError {
    /// A source failed validation (non-positive/non-whole size, trim
    /// outside the source, bad pivot).
    #[error("invalid atlas source {id}: {reason}")]
    InvalidSource {
        /// Offending source identity.
        id: StableId,
        /// Why it is invalid.
        reason: String,
    },
    /// Two sources share one `StableId`.
    #[error("duplicate atlas source id: {0}")]
    DuplicateId(StableId),
    /// Pack options are inconsistent (zero capacity, extrusion wider
    /// than the padding ring, ...).
    #[error("invalid pack options: {0}")]
    InvalidOptions(String),
    /// One frame (plus its padding ring) exceeds bin capacity; it can
    /// never pack under these options. Nothing is clamped.
    #[error("frame {id} ({w}x{h} with padding) exceeds atlas capacity {max_w}x{max_h}")]
    TooLarge {
        /// Source that does not fit.
        id: StableId,
        /// Padded width that does not fit.
        w: u32,
        /// Padded height that does not fit.
        h: u32,
        /// Bin capacity width.
        max_w: u32,
        /// Bin capacity height.
        max_h: u32,
    },
    /// A finished plan failed validation (overlap, out of bounds,
    /// padding violation, alias inconsistency, stale studio plan).
    #[error("invalid atlas plan: {0}")]
    InvalidPlan(String),
    /// The origin document moved on: the caller expected one revision
    /// but the origin currently holds another (TASK-765).
    #[error("atlas origin revision conflict for {reference}: expected {expected}, actual {actual}")]
    RevisionConflict {
        /// Origin reference (e.g. `sprite_studio` or a sidecar path).
        reference: String,
        /// Revision the caller expected.
        expected: String,
        /// Revision the origin currently holds.
        actual: String,
    },
    /// The referenced origin document or frame is no longer present
    /// (removed origin): the selection is rejected without touching
    /// any previously stored result (TASK-765).
    #[error("atlas origin removed: {0}")]
    OriginRemoved(String),
}

// ─────────────────────────────────────────────────────────────────────────
// Packing algorithm vocabulary
// ─────────────────────────────────────────────────────────────────────────

/// Packing algorithm. `MaxRects` is the general bin packer; `Grid`
/// lays frames on a uniform cell grid (sprite-sheet friendly);
/// `BitmapOccupancy` (TASK-221, C15) places frames first-fit over a
/// per-sheet occupancy grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackAlgorithm {
    /// Free-rectangle bin packing (see module docs).
    MaxRects,
    /// Uniform-cell row-major layout.
    Grid,
    /// First-fit over a bitmap occupancy grid. In this pure packer
    /// (no pixel data) every inflated trim rect counts as fully
    /// occupied; the mask-aware variant that interlocks transparent
    /// regions lives in `crate::texture_set` and produces a
    /// `BitmapSetPlan` instead of an `AtlasPlan`.
    BitmapOccupancy,
}

/// When the packer may rotate a frame a quarter turn (`Cw90` only;
/// see module docs for the Grid interpretation).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RotationPolicy {
    /// Rotate only when no unrotated placement exists in the bin.
    OnlyIfNeeded,
    /// Score both orientations with the heuristic; keep the better
    /// (ties prefer unrotated).
    TryBoth,
    /// Never rotate.
    Never,
}

/// MaxRects placement-choice heuristic (score minimized, except
/// `ContactPoint` which is maximized). Declared in the plan options
/// so a repack is reproducible from the plan alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaxRectsHeuristic {
    /// Minimize the shorter leftover side (`min(dx, dy)`).
    BestShortSideFit,
    /// Minimize the longer leftover side (`max(dx, dy)`).
    BestLongSideFit,
    /// Minimize leftover area (`free_area - rect_area`).
    BestAreaFit,
    /// Lowest y (then lowest x): bottom-left in y-down space.
    BottomLeft,
    /// Maximize contacted perimeter (placed rects + bin edges).
    ContactPoint,
}

// ─────────────────────────────────────────────────────────────────────────
// Options and sources
// ─────────────────────────────────────────────────────────────────────────

/// Declared packing configuration. Serialized into the plan and the
/// C02 fingerprint, so identical options + sources ⇒ identical plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PackOptions {
    /// Algorithm (MaxRects or Grid).
    #[serde(default)]
    pub algorithm: PackAlgorithm,
    /// Rotation policy.
    #[serde(default)]
    pub rotation: RotationPolicy,
    /// MaxRects heuristic (ignored by Grid, still recorded).
    #[serde(default)]
    pub heuristic: MaxRectsHeuristic,
    /// Bin capacity width in px (hard cap on final sheet width).
    #[serde(default = "default_max_dimension")]
    pub max_width: u32,
    /// Bin capacity height in px (hard cap on final sheet height).
    #[serde(default = "default_max_dimension")]
    pub max_height: u32,
    /// Optional per-sheet area budget in px² (multipack trigger);
    /// `None` = unbounded beyond the dimension caps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_area: Option<u64>,
    /// EMPTY ring reserved around every frame, in px.
    #[serde(default = "default_padding")]
    pub padding: u32,
    /// Pixel extrusion width declared per sheet (filled by the
    /// composer; must be `<= padding`).
    #[serde(default)]
    pub extrude: u32,
    /// Round every sheet size up to a power of two (capacity rounds
    /// down to POT first, so the cap is never exceeded).
    #[serde(default)]
    pub power_of_two: bool,
}

fn default_max_dimension() -> u32 {
    2048
}

fn default_padding() -> u32 {
    2
}

impl Default for PackAlgorithm {
    fn default() -> Self {
        PackAlgorithm::MaxRects
    }
}

impl Default for RotationPolicy {
    fn default() -> Self {
        RotationPolicy::OnlyIfNeeded
    }
}

impl Default for MaxRectsHeuristic {
    fn default() -> Self {
        MaxRectsHeuristic::BestShortSideFit
    }
}

impl Default for PackOptions {
    fn default() -> Self {
        Self {
            algorithm: PackAlgorithm::MaxRects,
            rotation: RotationPolicy::OnlyIfNeeded,
            heuristic: MaxRectsHeuristic::BestShortSideFit,
            max_width: default_max_dimension(),
            max_height: default_max_dimension(),
            max_area: None,
            padding: default_padding(),
            extrude: 0,
            power_of_two: false,
        }
    }
}

impl PackOptions {
    /// Validate option consistency. Fails loudly instead of packing
    /// with surprising geometry.
    pub fn validate(&self) -> Result<(), AtlasError> {
        if self.max_width == 0 || self.max_height == 0 {
            return Err(AtlasError::InvalidOptions(
                "max_width and max_height must be at least 1".to_string(),
            ));
        }
        if let Some(area) = self.max_area {
            if area == 0 {
                return Err(AtlasError::InvalidOptions(
                    "max_area must be at least 1 when set".to_string(),
                ));
            }
        }
        if self.extrude > self.padding {
            return Err(AtlasError::InvalidOptions(format!(
                "extrude ({}) must not exceed padding ({}): extrusion fills the padding ring, never a neighbour frame",
                self.extrude, self.padding
            )));
        }
        Ok(())
    }

    /// Effective bin capacity after the power-of-two rule.
    pub fn capacity(&self) -> (u32, u32) {
        if self.power_of_two {
            (pot_floor(self.max_width), pot_floor(self.max_height))
        } else {
            (self.max_width, self.max_height)
        }
    }
}

/// Largest power of two `<= v` (with `v == 0` mapping to 1; callers
/// validate `v >= 1` first). `u32::MAX` saturates correctly.
fn pot_floor(v: u32) -> u32 {
    if v == 0 {
        1
    } else {
        1u32 << (31 - v.leading_zeros())
    }
}

/// Smallest power of two `>= v` (`v == 0` maps to 1).
pub(crate) fn pot_ceil(v: u32) -> u32 {
    if v <= 1 {
        1
    } else {
        1u32 << (32 - (v - 1).leading_zeros())
    }
}

/// Origin link of an atlas source selected from another document
/// (TASK-765): the reference it was selected from, the frame index
/// and the source revision observed at selection time. The source's
/// `content_hash` is the pixel binding (hash of the flattened frame
/// bytes); provenance adds the identity/revision link so a later
/// change to the origin can be detected as stale.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtlasSourceProvenance {
    /// Stable reference to the origin document (e.g. `sprite_studio`
    /// for the active scene's Sprite Studio, or a project-relative
    /// sprite sidecar path for native batches).
    pub reference: String,
    /// Frame index inside the referenced sprite document.
    pub frame: usize,
    /// Content revision of the origin document when selected.
    pub revision: String,
}

/// Derived freshness of an atlas source's provenance link against
/// the current origin. Never persisted: recomputed by callers from
/// the stored provenance and the live origin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum AtlasOriginStatus {
    /// Hand-declared source with no provenance link.
    Manual,
    /// Origin still holds the recorded revision and frame.
    Current,
    /// Origin moved on; the source still points at the old snapshot.
    Outdated {
        /// Revision the origin currently holds.
        current_revision: String,
    },
    /// Origin document or frame is gone and can no longer be resolved.
    OriginRemoved,
    /// Provenance names another origin that the caller did not resolve.
    External,
}

/// Outcome of idempotent provenance-based source insertion (TASK-765).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AtlasSourceUpsert {
    /// A new source was inserted.
    Added,
    /// An existing source for the same origin was replaced in place.
    Updated,
    /// An identical source for the same origin already existed.
    Unchanged,
}

/// Deterministic source id for a sprite frame selection: retrying the
/// same reference and frame maps onto the same identity.
pub fn sprite_frame_source_id(reference: &str, frame: usize) -> StableId {
    StableId::new(format!("{reference}#frame-{frame}"))
}

/// Select one frame from `doc` by reference and revision (TASK-765):
/// returns an atlas source bound to the frame's flattened pixels
/// (`content_hash`) and provenance (`reference`, `frame`, `revision`).
/// Dimensions are the real canvas size — never hand-resized. A
/// removed frame/document and a mismatched `expected_revision` are
/// rejected loud before any state changes.
pub fn select_sprite_frame_source(
    reference: &str,
    doc: &SpriteDocument,
    frame: usize,
    expected_revision: Option<&str>,
) -> Result<AtlasSource, AtlasError> {
    let id = sprite_frame_source_id(reference, frame);
    let pixels = doc.flatten_frame(frame).map_err(|e| match e {
        crate::sprite::SpriteError::FrameOutOfRange { index, len } => {
            AtlasError::OriginRemoved(format!(
                "{reference} frame {index} is no longer present (sprite has {len} frame(s))"
            ))
        }
        other => AtlasError::InvalidSource {
            id: id.clone(),
            reason: other.to_string(),
        },
    })?;
    let revision = sprite_revision(doc);
    if let Some(expected) = expected_revision
        && expected != revision
    {
        return Err(AtlasError::RevisionConflict {
            reference: reference.to_string(),
            expected: expected.to_string(),
            actual: revision,
        });
    }
    let width = doc.width;
    let height = doc.height;
    let mut raw = Vec::with_capacity(pixels.len() * 4);
    for px in &pixels {
        raw.extend_from_slice(px);
    }
    let content_hash = crate::revision::revision_of_bytes(&raw);
    Ok(AtlasSource {
        id,
        source_size: Size::new(width as f32, height as f32),
        trim_offset: Vec2::new(0.0, 0.0),
        trim_size: Size::new(width as f32, height as f32),
        pivot: Pivot::new(0.5, 0.5),
        content_hash,
        provenance: Some(AtlasSourceProvenance {
            reference: reference.to_string(),
            frame,
            revision,
        }),
    })
}

/// One packable source frame: identity, image size, trim and pivot
/// (the C01 frame inputs) plus a content hash for dedup/editorial
/// fingerprinting. Sizes are whole pixels (atlas rects are integral,
/// see `FramePlacement::validate`); fractional sizes are rejected.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AtlasSource {
    /// Caller-owned stable identity. The packer never mints, renames
    /// or renumbers ids.
    pub id: StableId,
    /// Untrimmed source image size in px.
    pub source_size: Size,
    /// Trim rect top-left inside the source image, in px.
    pub trim_offset: Vec2,
    /// Trimmed content size in px, before packing rotation.
    pub trim_size: Size,
    /// Normalized pivot in the untrimmed frame (C01).
    pub pivot: Pivot,
    /// Content hash (lowercase hex, e.g. SHA-256 of the source bytes
    /// or of the trimmed pixels). Two sources with the same non-empty
    /// hash *and* the same `trim_size` dedup onto one atlas rect.
    /// Empty disables dedup for this source.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub content_hash: String,
    /// Origin link for sources selected from another document
    /// (TASK-765). `None` for hand-declared sources; provenance is
    /// metadata and never alters the atlas plan fingerprint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<AtlasSourceProvenance>,
}

impl AtlasSource {
    /// Untrimmed source with a center pivot and dedup disabled.
    pub fn new(id: StableId, width: u32, height: u32) -> Self {
        Self {
            id,
            source_size: Size::new(width as f32, height as f32),
            trim_offset: Vec2::new(0.0, 0.0),
            trim_size: Size::new(width as f32, height as f32),
            pivot: Pivot::new(0.5, 0.5),
            content_hash: String::new(),
            provenance: None,
        }
    }

    /// Source viewed through an existing C01 placement.
    pub fn from_frame_placement(id: StableId, placement: &FramePlacement, content_hash: impl Into<String>) -> Self {
        Self {
            id,
            source_size: placement.source_size,
            trim_offset: placement.trim_offset,
            trim_size: placement.trim_size,
            pivot: placement.pivot,
            content_hash: content_hash.into(),
            provenance: None,
        }
    }

    /// Freshness of this source's provenance against the current
    /// origin (`reference`, its revision when present, and its frame
    /// count). Derived, never persisted.
    pub fn origin_status(
        &self,
        reference: &str,
        current_revision: Option<&str>,
        frame_count: usize,
    ) -> AtlasOriginStatus {
        let Some(provenance) = &self.provenance else {
            return AtlasOriginStatus::Manual;
        };
        if provenance.reference != reference {
            return AtlasOriginStatus::External;
        }
        match current_revision {
            None => AtlasOriginStatus::OriginRemoved,
            Some(actual) => {
                if provenance.frame >= frame_count {
                    AtlasOriginStatus::OriginRemoved
                } else if actual == provenance.revision {
                    AtlasOriginStatus::Current
                } else {
                    AtlasOriginStatus::Outdated {
                        current_revision: actual.to_string(),
                    }
                }
            }
        }
    }

    /// Trimmed size in whole px, or the validation error.
    pub fn trim_px(&self) -> Result<(u32, u32), AtlasError> {
        whole_px(self.id.clone(), self.trim_size.w, self.trim_size.h)
    }

    /// Validate C01 consistency (whole positive pixels, trim inside
    /// the source, pivot in range) — same rules `FramePlacement`
    /// enforces, checked before any packing happens.
    pub fn validate(&self) -> Result<(), AtlasError> {
        let bad = |reason: &str| AtlasError::InvalidSource {
            id: self.id.clone(),
            reason: reason.to_string(),
        };
        whole_px(self.id.clone(), self.source_size.w, self.source_size.h)
            .map_err(|_| bad("source_size must be whole positive pixels"))?;
        whole_px(self.id.clone(), self.trim_size.w, self.trim_size.h)
            .map_err(|_| bad("trim_size must be whole positive pixels"))?;
        if !self.trim_offset.x.is_finite()
            || !self.trim_offset.y.is_finite()
            || self.trim_offset.x < 0.0
            || self.trim_offset.y < 0.0
            || self.trim_offset.x.fract().abs() > 1e-4
            || self.trim_offset.y.fract().abs() > 1e-4
        {
            return Err(bad("trim_offset must be whole, finite and non-negative"));
        }
        if self.trim_offset.x + self.trim_size.w > self.source_size.w + 1e-4
            || self.trim_offset.y + self.trim_size.h > self.source_size.h + 1e-4
        {
            return Err(bad("trim rect exceeds source_size"));
        }
        if !self.pivot.is_valid() {
            return Err(bad("pivot must be finite and within [0, 1]"));
        }
        Ok(())
    }
}

fn whole_px(id: StableId, w: f32, h: f32) -> Result<(u32, u32), AtlasError> {
    let whole = |v: f32| v.is_finite() && v.fract().abs() < 1e-4 && v >= 1.0 && v <= u32::MAX as f32;
    if !whole(w) || !whole(h) {
        return Err(AtlasError::InvalidSource {
            id,
            reason: format!("sizes must be whole positive pixels, got {w}x{h}"),
        });
    }
    Ok((w.round() as u32, h.round() as u32))
}

// ─────────────────────────────────────────────────────────────────────────
// Plan output
// ─────────────────────────────────────────────────────────────────────────

/// One packed source: where its trimmed content lives in a sheet.
/// Aliases (dedup) each carry their own entry with the canonical
/// member's rect/rotation; `canonical_id` points at the entry that
/// physically occupies the pixels (equal to `id` for canonicals).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PackedFrame {
    /// Source identity (never re-minted by packing).
    pub id: StableId,
    /// Sheet this frame lives in (index into [`AtlasPlan::sheets`]).
    pub atlas_index: u32,
    /// Post-rotation rect occupied by the trimmed content (padding
    /// ring excluded; see [`AtlasPlan`] invariants).
    pub atlas_rect: AtlasRect,
    /// Packing rotation applied to the trimmed content.
    pub rotation: QuarterTurn,
    /// Untrimmed source size (C01 inputs, verbatim).
    pub source_size: Size,
    /// Trim offset inside the source image (verbatim).
    pub trim_offset: Vec2,
    /// Unrotated trimmed size (verbatim).
    pub trim_size: Size,
    /// Normalized pivot (verbatim).
    pub pivot: Pivot,
    /// Content hash the dedup/fingerprint ran over (verbatim).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub content_hash: String,
    /// Canonical member id when this is a dedup alias; otherwise
    /// equal to `id`.
    pub canonical_id: StableId,
    /// All member ids sharing this rect (canonical entries only,
    /// sorted; empty on alias entries).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<StableId>,
}

impl PackedFrame {
    /// The C01 placement this frame reconstructs — the exact-rect
    /// contract: trimming, rotating and translating through it lands
    /// back on the original pixels.
    pub fn to_frame_placement(&self) -> FramePlacement {
        FramePlacement {
            source_size: self.source_size,
            trim_offset: self.trim_offset,
            trim_size: self.trim_size,
            atlas_rect: self.atlas_rect,
            rotation: self.rotation,
            pivot: self.pivot,
        }
    }

    /// True when this entry physically occupies its rect (vs. an
    /// alias pointing at another entry's rect).
    pub fn is_canonical(&self) -> bool {
        self.canonical_id == self.id
    }
}

/// One output sheet: final pixel size (after POT rounding) and the
/// declared extrusion width the pixel composer fills.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtlasSheet {
    /// Sheet index (0-based, multipack order).
    pub index: u32,
    /// Final width in px (power of two when the option is on).
    pub width: u32,
    /// Final height in px (power of two when the option is on).
    pub height: u32,
    /// Extrusion width (px) the composer replicates at frame borders;
    /// `<= padding` by option validation.
    pub extrude_px: u32,
}

/// The result of one pack: sheets + per-source frames + the options
/// that produced them + a fingerprint over options and sources.
/// Frames are sorted by `(atlas_index, id)`; ids are exactly the
/// input source ids, each once.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AtlasPlan {
    /// Plan format version ([`ATLAS_PLAN_VERSION`]).
    pub version: u32,
    /// Options this plan was packed with.
    pub options: PackOptions,
    /// Output sheets, in multipack order.
    pub sheets: Vec<AtlasSheet>,
    /// One entry per source id.
    pub frames: Vec<PackedFrame>,
    /// SHA-256 (lowercase hex) over version + options + sorted
    /// sources (ids, sizes, trim, pivot, content hash). Independent
    /// of input order; changing any source byte or option changes it.
    pub fingerprint: String,
}

impl AtlasPlan {
    /// Packed frame for `id` (alias entries resolve to themselves;
    /// their `canonical_id` names the entry holding the pixels).
    pub fn frame_for(&self, id: &StableId) -> Option<&PackedFrame> {
        self.frames.iter().find(|f| f.id == *id)
    }

    /// Sheet record for a frame's `atlas_index`.
    pub fn sheet_for(&self, frame: &PackedFrame) -> Option<&AtlasSheet> {
        self.sheets.iter().find(|s| s.index == frame.atlas_index)
    }

    /// C01 placements for every source id, keyed by id — the exact
    /// reconstruction surface sibling Studios consume.
    pub fn to_frame_placements(&self) -> BTreeMap<StableId, FramePlacement> {
        self.frames
            .iter()
            .map(|f| (f.id.clone(), f.to_frame_placement()))
            .collect()
    }

    /// Fraction of sheet pixels covered by canonical trimmed content
    /// (dedup aliases counted once; padding ring excluded). `0.0`
    /// for an empty plan.
    pub fn occupancy(&self) -> f64 {
        let sheet_area: u64 = self
            .sheets
            .iter()
            .map(|s| s.width as u64 * s.height as u64)
            .sum();
        if sheet_area == 0 {
            return 0.0;
        }
        let frame_area: u64 = self
            .frames
            .iter()
            .filter(|f| f.is_canonical())
            .map(|f| f.atlas_rect.w as u64 * f.atlas_rect.h as u64)
            .sum();
        frame_area as f64 / sheet_area as f64
    }

    /// Assert every plan invariant the packer guarantees: version,
    /// unique ids, sheet indices/bounds, rotated-rect agreement,
    /// alias consistency, zero overlap between canonical rects, and
    /// pairwise canonical frames at least `padding` px apart.
    /// Returns the first violation as [`AtlasError::InvalidPlan`].
    pub fn validate(&self) -> Result<(), AtlasError> {
        let bad = |m: String| AtlasError::InvalidPlan(m);
        if self.version != ATLAS_PLAN_VERSION {
            return Err(bad(format!(
                "plan version {} != {ATLAS_PLAN_VERSION}",
                self.version
            )));
        }
        self.options.validate()?;
        for (i, sheet) in self.sheets.iter().enumerate() {
            if sheet.index != i as u32 {
                return Err(bad(format!("sheet index {} out of order", sheet.index)));
            }
            if sheet.width == 0 || sheet.height == 0 {
                return Err(bad(format!("sheet {} has zero size", sheet.index)));
            }
            if sheet.width > self.options.max_width || sheet.height > self.options.max_height {
                return Err(bad(format!(
                    "sheet {} ({}x{}) exceeds max dimensions {}x{}",
                    sheet.index, sheet.width, sheet.height, self.options.max_width, self.options.max_height
                )));
            }
            if self.options.power_of_two
                && !(sheet.width.is_power_of_two() && sheet.height.is_power_of_two())
            {
                return Err(bad(format!(
                    "sheet {} ({}x{}) is not power-of-two sized",
                    sheet.index, sheet.width, sheet.height
                )));
            }
            if sheet.extrude_px != self.options.extrude {
                return Err(bad(format!(
                    "sheet {} extrude {} != options extrude {}",
                    sheet.index, sheet.extrude_px, self.options.extrude
                )));
            }
        }
        let mut seen: BTreeMap<StableId, usize> = BTreeMap::new();
        for (i, f) in self.frames.iter().enumerate() {
            if seen.insert(f.id.clone(), i).is_some() {
                return Err(bad(format!("duplicate frame id {}", f.id)));
            }
            f.to_frame_placement().validate().map_err(|e| {
                bad(format!("frame {} placement invalid: {e}", f.id))
            })?;
            let sheet = self
                .sheets
                .iter()
                .find(|s| s.index == f.atlas_index)
                .ok_or_else(|| bad(format!("frame {} references missing sheet {}", f.id, f.atlas_index)))?;
            let r = f.atlas_rect;
            if r.x as u64 + r.w as u64 > sheet.width as u64
                || r.y as u64 + r.h as u64 > sheet.height as u64
            {
                return Err(bad(format!(
                    "frame {} rect ({},{},{},{}) outside sheet {} ({}x{})",
                    f.id, r.x, r.y, r.w, r.h, sheet.index, sheet.width, sheet.height
                )));
            }
            if f.is_canonical() {
                for alias in &f.aliases {
                    let member = self.frame_for(alias).ok_or_else(|| {
                        bad(format!("frame {} lists unknown alias {}", f.id, alias))
                    })?;
                    if member.canonical_id != f.id
                        || member.atlas_rect != f.atlas_rect
                        || member.rotation != f.rotation
                        || member.atlas_index != f.atlas_index
                    {
                        return Err(bad(format!(
                            "alias {} does not share canonical {} rect/rotation",
                            alias, f.id
                        )));
                    }
                }
            } else {
                let canonical = self.frame_for(&f.canonical_id).ok_or_else(|| {
                    bad(format!("frame {} references unknown canonical {}", f.id, f.canonical_id))
                })?;
                if !canonical.aliases.contains(&f.id) {
                    return Err(bad(format!(
                        "alias {} not listed by canonical {}",
                        f.id, f.canonical_id
                    )));
                }
            }
        }
        // Overlap + padding distance over canonical rects per sheet.
        let padding = self.options.padding as i64;
        let canonical: Vec<&PackedFrame> = self.frames.iter().filter(|f| f.is_canonical()).collect();
        for i in 0..canonical.len() {
            for j in (i + 1)..canonical.len() {
                let (a, b) = (canonical[i], canonical[j]);
                if a.atlas_index != b.atlas_index {
                    continue;
                }
                let (ra, rb) = (a.atlas_rect, b.atlas_rect);
                let dx = (rb.x as i64 - (ra.x + ra.w) as i64)
                    .max((ra.x as i64 - (rb.x + rb.w) as i64).max(0));
                let dy = (rb.y as i64 - (ra.y + ra.h) as i64)
                    .max((ra.y as i64 - (rb.y + rb.h) as i64).max(0));
                // Overlapping rects have dx == dy == 0 with both
                // projections intersecting; distance 0 alone is only
                // an overlap when the rects truly intersect.
                let overlaps = ra.x < rb.x + rb.w
                    && rb.x < ra.x + ra.w
                    && ra.y < rb.y + rb.h
                    && rb.y < ra.y + ra.h;
                if overlaps {
                    return Err(bad(format!(
                        "frames {} and {} overlap in sheet {}",
                        a.id, b.id, a.atlas_index
                    )));
                }
                // Euclidean rect distance must reach `padding`:
                // axis gap when projections overlap on one axis,
                // corner distance when both separate (diagonal
                // neighbours). The packer guarantees the stronger
                // inflated-rect separation (>= 2*padding on the
                // separating axis); this asserts the AC minimum.
                let gap = if dx > 0 && dy > 0 {
                    (((dx * dx + dy * dy) as f64).sqrt().ceil()) as i64
                } else {
                    dx.max(dy)
                };
                if gap < padding {
                    return Err(bad(format!(
                        "frames {} and {} are closer than padding {padding}px (gap {gap}) in sheet {}",
                        a.id, b.id, a.atlas_index
                    )));
                }
            }
        }
        // Fingerprint must match the frames/options it describes
        // (content hashes are stored per frame for exactly this).
        let sources: Vec<AtlasSource> = self
            .frames
            .iter()
            .map(|f| AtlasSource {
                id: f.id.clone(),
                source_size: f.source_size,
                trim_offset: f.trim_offset,
                trim_size: f.trim_size,
                pivot: f.pivot,
                content_hash: f.content_hash.clone(),
                provenance: None,
            })
            .collect();
        let expected = plan_fingerprint(&self.options, &sources);
        if expected != self.fingerprint {
            return Err(bad("plan fingerprint does not match its frames/options".to_string()));
        }
        Ok(())
    }
}

/// Deterministic plan fingerprint: SHA-256 over a framed encoding of
/// the plan version, canonical options JSON and the sources sorted
/// by id (so input order never changes the fingerprint).
pub fn plan_fingerprint(options: &PackOptions, sources: &[AtlasSource]) -> String {
    fn frame(hasher: &mut Sha256, bytes: &[u8]) {
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(bytes);
    }
    let mut sorted: Vec<&AtlasSource> = sources.iter().collect();
    sorted.sort_by(|a, b| a.id.cmp(&b.id));
    let mut hasher = Sha256::new();
    frame(&mut hasher, &ATLAS_PLAN_VERSION.to_le_bytes());
    let options_json = serde_json::to_string(options).unwrap_or_else(|_| "{}".to_string());
    frame(&mut hasher, options_json.as_bytes());
    hasher.update((sorted.len() as u64).to_le_bytes());
    for s in sorted {
        frame(&mut hasher, s.id.as_str().as_bytes());
        for v in [
            s.source_size.w, s.source_size.h,
            s.trim_offset.x, s.trim_offset.y,
            s.trim_size.w, s.trim_size.h,
            s.pivot.x, s.pivot.y,
        ] {
            frame(&mut hasher, &v.to_bits().to_le_bytes());
        }
        frame(&mut hasher, s.content_hash.as_bytes());
    }
    hex::encode(hasher.finalize())
}

// ─────────────────────────────────────────────────────────────────────────
// Derived UVs (consumption-time; MeshGeometry untouched — see docs)
// ─────────────────────────────────────────────────────────────────────────

/// Normalize a point by piece bounds into `[0, 1]²` (y-up preserved).
/// A zero-span axis maps to `0.5`. This is the C13 fix entry point:
/// identity-XY "UVs" equal to raw local coordinates leave `[0, 1]`
/// for any piece larger than one unit; bounds-normalized coordinates
/// never do.
pub fn normalize_by_bounds(p: (f32, f32), min: (f32, f32), max: (f32, f32)) -> (f32, f32) {
    let axis = |v: f32, lo: f32, hi: f32| {
        let span = hi - lo;
        if span > 0.0 && span.is_finite() {
            ((v - lo) / span).clamp(0.0, 1.0)
        } else {
            0.5
        }
    };
    (axis(p.0, min.0, max.0), axis(p.1, min.1, max.1))
}

/// Sheet-normalized UV rect of a frame's rotated content:
/// `[u0, v0, u1, v1]` with v measured down image space (the texture
/// convention consumers flip once at sampling if they need y-up).
pub fn atlas_uv_rect(frame: &PackedFrame, sheet: &AtlasSheet) -> [f32; 4] {
    let r = frame.atlas_rect;
    [
        r.x as f32 / sheet.width as f32,
        r.y as f32 / sheet.height as f32,
        (r.x + r.w) as f32 / sheet.width as f32,
        (r.y + r.h) as f32 / sheet.height as f32,
    ]
}

/// UV for a bounds-normalized local point (y-up `[0, 1]²` over the
/// piece) in `frame`'s sheet. Honors trim (the piece spans the
/// trimmed content) and packing rotation; the result is always
/// inside the frame's [`atlas_uv_rect`] and therefore inside
/// `[0, 1]²`.
pub fn derive_uv(normalized_local: (f32, f32), frame: &PackedFrame, sheet: &AtlasSheet) -> (f32, f32) {
    // y-up normalized -> frame pixels (y-down): flip Y once.
    let fp = (
        normalized_local.0.clamp(0.0, 1.0) * frame.trim_size.w,
        (1.0 - normalized_local.1.clamp(0.0, 1.0)) * frame.trim_size.h,
    );
    let (rx, ry) = frame.rotation.rotate(fp, frame.trim_size);
    (
        (rx + frame.atlas_rect.x as f32) / sheet.width as f32,
        (ry + frame.atlas_rect.y as f32) / sheet.height as f32,
    )
}

/// End-to-end C13 fix: a mesh-local point (e.g. a C03/C13 vertex in
/// piece-local coordinates) plus its piece bounds and packed frame
/// yields a valid sheet UV in `[0, 1]²`.
pub fn uv_for_local_point(
    local: (f32, f32),
    bounds_min: (f32, f32),
    bounds_max: (f32, f32),
    frame: &PackedFrame,
    sheet: &AtlasSheet,
) -> (f32, f32) {
    derive_uv(normalize_by_bounds(local, bounds_min, bounds_max), frame, sheet)
}

// ─────────────────────────────────────────────────────────────────────────
// Packing engine
// ─────────────────────────────────────────────────────────────────────────

/// Axis-aligned integer rect used by the packers (capacity space).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct IRect {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

impl IRect {
    fn area(&self) -> u64 {
        self.w as u64 * self.h as u64
    }

    fn intersects(&self, o: &IRect) -> bool {
        self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.y + o.h && o.y < self.y + self.h
    }

    fn contains(&self, o: &IRect) -> bool {
        o.x >= self.x && o.y >= self.y && o.x + o.w <= self.x + self.w && o.y + o.h <= self.y + self.h
    }
}

/// One physically packed item: the canonical source plus every
/// dedup alias sharing its rect.
struct PackItem {
    canonical: usize,
    members: Vec<usize>,
    trim_w: u32,
    trim_h: u32,
}

/// A placement found inside one bin: inflated-rect origin (the frame
/// rect sits at `+padding`), rotation, and the heuristic score.
#[derive(Debug, Clone, Copy)]
struct Placement {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    rotation: QuarterTurn,
    /// Lower is better, except ContactPoint where higher is better.
    score: i64,
}

/// Pack `sources` under `options` into an [`AtlasPlan`].
///
/// Deterministic: canonical items pack by descending trim area
/// (ties by lowest member id), placements tie-break by position.
/// The same source set + options always yields byte-identical plan
/// JSON regardless of input order. Empty input packs to an empty
/// plan (zero sheets). A frame that can never fit capacity fails
/// with [`AtlasError::TooLarge`] before anything is emitted.
pub fn pack_atlas(sources: &[AtlasSource], options: &PackOptions) -> Result<AtlasPlan, AtlasError> {
    options.validate()?;
    let mut ids: BTreeMap<StableId, ()> = BTreeMap::new();
    for s in sources {
        s.validate()?;
        if ids.insert(s.id.clone(), ()).is_some() {
            return Err(AtlasError::DuplicateId(s.id.clone()));
        }
    }
    let (cap_w, cap_h) = options.capacity();
    let pad = options.padding;
    let fingerprint = plan_fingerprint(options, sources);
    if sources.is_empty() {
        return Ok(AtlasPlan {
            version: ATLAS_PLAN_VERSION,
            options: options.clone(),
            sheets: Vec::new(),
            frames: Vec::new(),
            fingerprint,
        });
    }

    // Dedup grouping: (content_hash, trim_w, trim_h) with non-empty
    // hash; every other source is its own canonical item.
    let mut groups: BTreeMap<(String, u32, u32), Vec<usize>> = BTreeMap::new();
    let mut items: Vec<PackItem> = Vec::new();
    for (i, s) in sources.iter().enumerate() {
        let (tw, th) = s.trim_px()?;
        // Capacity pre-check runs on the canonical item below; here
        // only grouping happens.
        if !s.content_hash.is_empty() {
            groups
                .entry((s.content_hash.clone(), tw, th))
                .or_default()
                .push(i);
        } else {
            items.push(PackItem {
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
            .min_by(|&&a, &&b| sources[a].id.cmp(&sources[b].id))
            .copied()
            .unwrap_or(0);
        items.push(PackItem {
            canonical,
            members,
            trim_w: tw,
            trim_h: th,
        });
    }
    // Pack order: descending trim area, ties by lowest member id.
    items.sort_by(|a, b| {
        let area_a = a.trim_w as u64 * a.trim_h as u64;
        let area_b = b.trim_w as u64 * b.trim_h as u64;
        area_b
            .cmp(&area_a)
            .then_with(|| sources[a.canonical].id.cmp(&sources[b.canonical].id))
    });

    // Capacity pre-check: inflated-or-rotated footprint must fit the
    // bin in at least one allowed orientation. Under POT the cap is
    // already POT-floored, so POT sheets can never exceed max_*.
    for item in &items {
        let (iw, ih) = (item.trim_w + 2 * pad, item.trim_h + 2 * pad);
        let fits_plain = iw <= cap_w && ih <= cap_h;
        let fits_rot = options.rotation != RotationPolicy::Never && ih <= cap_w && iw <= cap_h;
        if !fits_plain && !fits_rot {
            let (w, h) = if fits_rot { (ih, iw) } else { (iw, ih) };
            return Err(AtlasError::TooLarge {
                id: sources[item.canonical].id.clone(),
                w,
                h,
                max_w: cap_w,
                max_h: cap_h,
            });
        }
        if let Some(area) = options.max_area {
            if iw as u64 * ih as u64 > area {
                return Err(AtlasError::TooLarge {
                    id: sources[item.canonical].id.clone(),
                    w: iw,
                    h: ih,
                    max_w: cap_w,
                    max_h: cap_h,
                });
            }
        }
    }

    match options.algorithm {
        PackAlgorithm::MaxRects => {
            pack_maxrects(sources, &items, options, cap_w, cap_h, fingerprint)
        }
        PackAlgorithm::Grid => pack_grid(sources, &items, options, cap_w, cap_h, fingerprint),
        PackAlgorithm::BitmapOccupancy => {
            pack_bitmap_occupancy(sources, &items, options, cap_w, cap_h, fingerprint)
        }
    }
}

/// Shared assembly tail: placements `(item, sheet, x, y, rotation)`
/// become frames + sheets with POT sizing and final sorting.
fn assemble(
    sources: &[AtlasSource],
    items: &[PackItem],
    options: &PackOptions,
    placements: &[(usize, u32, u32, u32, QuarterTurn)],
    bins_used: u32,
    fingerprint: String,
) -> AtlasPlan {
    let pad = options.padding;
    let mut frames: Vec<PackedFrame> = Vec::with_capacity(sources.len());
    let mut extents: BTreeMap<u32, (u32, u32)> = BTreeMap::new();
    for &(item_idx, sheet_idx, ix, iy, rotation) in placements {
        let item = &items[item_idx];
        let frame_rect = AtlasRect {
            x: ix + pad,
            y: iy + pad,
            w: if rotation == QuarterTurn::Cw90 { item.trim_h } else { item.trim_w },
            h: if rotation == QuarterTurn::Cw90 { item.trim_w } else { item.trim_h },
        };
        let aliases: Vec<StableId> = item
            .members
            .iter()
            .filter(|&&m| m != item.canonical)
            .map(|&m| sources[m].id.clone())
            .collect();
        let mut aliases_sorted = aliases;
        aliases_sorted.sort();
        for &m in &item.members {
            let s = &sources[m];
            frames.push(PackedFrame {
                id: s.id.clone(),
                atlas_index: sheet_idx,
                atlas_rect: frame_rect,
                rotation,
                source_size: s.source_size,
                trim_offset: s.trim_offset,
                trim_size: s.trim_size,
                pivot: s.pivot,
                content_hash: s.content_hash.clone(),
                canonical_id: sources[item.canonical].id.clone(),
                aliases: if m == item.canonical {
                    aliases_sorted.clone()
                } else {
                    Vec::new()
                },
            });
        }
        let e = extents.entry(sheet_idx).or_insert((0, 0));
        e.0 = e.0.max(frame_rect.x + frame_rect.w + pad);
        e.1 = e.1.max(frame_rect.y + frame_rect.h + pad);
    }
    frames.sort_by(|a, b| (a.atlas_index, &a.id).cmp(&(b.atlas_index, &b.id)));
    let sheets: Vec<AtlasSheet> = (0..bins_used)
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
    AtlasPlan {
        version: ATLAS_PLAN_VERSION,
        options: options.clone(),
        sheets,
        frames,
        fingerprint,
    }
}

/// One MaxRects bin: free rects + placed inflated rects + area used.
struct MaxRectsBin {
    free: Vec<IRect>,
    placed: Vec<IRect>,
    used_area: u64,
    /// ContactPoint adjacency index (TASK-310): placed rects keyed
    /// by each edge coordinate, so scoring a candidate touches
    /// only rects sharing an edge with it instead of scanning
    /// every placed rect per candidate (was O(P) per candidate,
    /// O(F·P) per `find`). Sums are integer additions, so the
    /// scores — and therefore every placement — are unchanged.
    by_left: BTreeMap<u32, Vec<IRect>>,
    by_right: BTreeMap<u32, Vec<IRect>>,
    by_top: BTreeMap<u32, Vec<IRect>>,
    by_bottom: BTreeMap<u32, Vec<IRect>>,
}

impl MaxRectsBin {
    fn new(cap_w: u32, cap_h: u32) -> Self {
        Self {
            free: vec![IRect { x: 0, y: 0, w: cap_w, h: cap_h }],
            placed: Vec::new(),
            used_area: 0,
            by_left: BTreeMap::new(),
            by_right: BTreeMap::new(),
            by_top: BTreeMap::new(),
            by_bottom: BTreeMap::new(),
        }
    }

    /// Best placement of an inflated `w`×`h` rect, or `None`.
    fn find(&self, w: u32, h: u32, heuristic: MaxRectsHeuristic, cap_w: u32, cap_h: u32) -> Option<Placement> {
        let mut best: Option<Placement> = None;
        for f in &self.free {
            if w > f.w || h > f.h {
                continue;
            }
            let score = match heuristic {
                MaxRectsHeuristic::BestShortSideFit => (f.w - w).min(f.h - h) as i64,
                MaxRectsHeuristic::BestLongSideFit => (f.w - w).max(f.h - h) as i64,
                MaxRectsHeuristic::BestAreaFit => (f.area() - w as u64 * h as u64) as i64,
                MaxRectsHeuristic::BottomLeft => f.y as i64,
                MaxRectsHeuristic::ContactPoint => -(self.contact_score(f.x, f.y, w, h, cap_w, cap_h) as i64),
            };
            let candidate = Placement { x: f.x, y: f.y, w, h, rotation: QuarterTurn::None, score };
            best = Some(match best {
                None => candidate,
                Some(b) => {
                    if better(&candidate, &b, heuristic) {
                        candidate
                    } else {
                        b
                    }
                }
            });
        }
        best
    }

    /// Contacted perimeter length for a rect at `(x, y)`: shared
    /// edges with placed rects plus bin-edge contact.
    ///
    /// TASK-310: neighbours come from the edge-adjacency index
    /// (rects whose left edge is at `x + w`, right edge at `x`,
    /// top edge at `y + h`, bottom edge at `y`) rather than a scan
    /// of every placed rect. Indexed rects touch the probe along
    /// an edge coordinate, so they never intersect it — the old
    /// intersects-skip is structural here — and corner-touching
    /// rects contribute zero overlap on both axes exactly as
    /// before, so the summed score is identical.
    fn contact_score(&self, x: u32, y: u32, w: u32, h: u32, cap_w: u32, cap_h: u32) -> u32 {
        let mut score = 0u32;
        if x == 0 {
            score += h;
        }
        if y == 0 {
            score += w;
        }
        if x + w == cap_w {
            score += h;
        }
        if y + h == cap_h {
            score += w;
        }
        if let Some(bucket) = self.by_left.get(&(x + w)) {
            for p in bucket {
                score += (y + h).min(p.y + p.h).saturating_sub(y.max(p.y));
            }
        }
        if let Some(bucket) = self.by_right.get(&x) {
            for p in bucket {
                score += (y + h).min(p.y + p.h).saturating_sub(y.max(p.y));
            }
        }
        if let Some(bucket) = self.by_top.get(&(y + h)) {
            for p in bucket {
                score += (x + w).min(p.x + p.w).saturating_sub(x.max(p.x));
            }
        }
        if let Some(bucket) = self.by_bottom.get(&y) {
            for p in bucket {
                score += (x + w).min(p.x + p.w).saturating_sub(x.max(p.x));
            }
        }
        score
    }

    /// Occupy an inflated rect: split every intersecting free rect
    /// into remainders and prune contained free rects.
    ///
    /// TASK-310 incremental prune: the pre-split free list is
    /// already pruned (invariant maintained here), and every
    /// remainder is a subset of the free rect it was split from,
    /// so a remainder can never strictly contain a rect that
    /// survived the previous prune. Untouched rects therefore
    /// never need re-checking and are kept verbatim — except an
    /// untouched rect exactly duplicating an earlier fresh
    /// remainder, which the previous full prune dropped
    /// (earliest occurrence wins); `seen_fresh` reproduces that.
    /// Only fresh remainders are containment-checked, against
    /// untouched and fellow remainders. The retained set and
    /// order are exactly what the previous full O(F²) prune
    /// produced, at O(F × fresh) cost; `MAX_FREE_RECTS_PER_BIN`
    /// then bounds F itself.
    fn occupy(&mut self, placed: IRect) {
        let old = std::mem::take(&mut self.free);
        let mut next: Vec<IRect> = Vec::with_capacity(old.len() + 4);
        let mut fresh: Vec<bool> = Vec::with_capacity(old.len() + 4);
        for f in &old {
            if !f.intersects(&placed) {
                next.push(*f);
                fresh.push(false);
                continue;
            }
            // Left remainder.
            if placed.x > f.x {
                next.push(IRect { x: f.x, y: f.y, w: placed.x - f.x, h: f.h });
                fresh.push(true);
            }
            // Right remainder.
            if placed.x + placed.w < f.x + f.w {
                next.push(IRect {
                    x: placed.x + placed.w,
                    y: f.y,
                    w: f.x + f.w - (placed.x + placed.w),
                    h: f.h,
                });
                fresh.push(true);
            }
            // Top remainder.
            if placed.y > f.y {
                next.push(IRect { x: f.x, y: f.y, w: f.w, h: placed.y - f.y });
                fresh.push(true);
            }
            // Bottom remainder.
            if placed.y + placed.h < f.y + f.h {
                next.push(IRect {
                    x: f.x,
                    y: placed.y + placed.h,
                    w: f.w,
                    h: f.y + f.h - (placed.y + placed.h),
                });
                fresh.push(true);
            }
        }
        // Prune fresh remainders only (see doc): drop zero-area
        // and any fresh rect contained in another rect; collapse
        // exact duplicates keeping the earliest occurrence —
        // including an untouched rect duplicating an earlier
        // fresh remainder, exactly as the full prune did.
        let mut pruned: Vec<IRect> = Vec::with_capacity(next.len());
        let mut seen_fresh: BTreeSet<(u32, u32, u32, u32)> = BTreeSet::new();
        for (i, r) in next.iter().enumerate() {
            if fresh[i] {
                if r.w == 0 || r.h == 0 {
                    continue;
                }
                seen_fresh.insert((r.x, r.y, r.w, r.h));
                let contained = next.iter().enumerate().any(|(j, o)| {
                    j != i && o.contains(r) && (o != r || j < i)
                });
                if contained {
                    continue;
                }
            } else if seen_fresh.contains(&(r.x, r.y, r.w, r.h)) {
                continue;
            }
            pruned.push(*r);
        }
        // TASK-310 retention cap: discard smallest-area free
        // rects (earliest position wins ties) — see
        // `MAX_FREE_RECTS_PER_BIN` for the policy and why dropping
        // free space cannot invalidate a plan.
        if pruned.len() > MAX_FREE_RECTS_PER_BIN {
            let mut ranked: Vec<(u64, usize)> = pruned
                .iter()
                .enumerate()
                .map(|(i, r)| (r.area(), i))
                .collect();
            ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            let mut keep: Vec<bool> = vec![false; pruned.len()];
            for &(_, i) in ranked.iter().take(MAX_FREE_RECTS_PER_BIN) {
                keep[i] = true;
            }
            let mut idx = 0usize;
            pruned.retain(|_| {
                let k = keep[idx];
                idx += 1;
                k
            });
        }
        self.free = pruned;
        self.used_area += placed.area();
        self.placed.push(placed);
        self.by_left.entry(placed.x).or_default().push(placed);
        self.by_right.entry(placed.x + placed.w).or_default().push(placed);
        self.by_top.entry(placed.y).or_default().push(placed);
        self.by_bottom.entry(placed.y + placed.h).or_default().push(placed);
    }
}

/// Placement comparison: lower score wins (ContactPoint negates, so
/// uniformly lower-is-better); ties by lowest y, then lowest x.
fn better(a: &Placement, b: &Placement, _heuristic: MaxRectsHeuristic) -> bool {
    (a.score, a.y, a.x) < (b.score, b.y, b.x)
}

fn pack_maxrects(
    sources: &[AtlasSource],
    items: &[PackItem],
    options: &PackOptions,
    cap_w: u32,
    cap_h: u32,
    fingerprint: String,
) -> Result<AtlasPlan, AtlasError> {
    let pad = options.padding;
    let mut placements: Vec<(usize, u32, u32, u32, QuarterTurn)> = Vec::with_capacity(items.len());
    let mut bin = MaxRectsBin::new(cap_w, cap_h);
    let mut sheet: u32 = 0;
    for (idx, item) in items.iter().enumerate() {
        let (iw, ih) = (item.trim_w + 2 * pad, item.trim_h + 2 * pad);
        // Area gate: overflow opens a new sheet before placement.
        if let Some(area) = options.max_area {
            if bin.used_area + iw as u64 * ih as u64 > area && !bin.placed.is_empty() {
                sheet += 1;
                bin = MaxRectsBin::new(cap_w, cap_h);
            }
        }
        let find_oriented = |bin: &MaxRectsBin, w: u32, h: u32, rot: QuarterTurn| -> Option<Placement> {
            bin.find(w, h, options.heuristic, cap_w, cap_h)
                .map(|mut p| {
                    p.rotation = rot;
                    p
                })
        };
        let plain = find_oriented(&bin, iw, ih, QuarterTurn::None);
        let chosen = match options.rotation {
            RotationPolicy::Never => plain,
            RotationPolicy::OnlyIfNeeded => match plain {
                Some(p) => Some(p),
                None => find_oriented(&bin, ih, iw, QuarterTurn::Cw90),
            },
            RotationPolicy::TryBoth => {
                let rotated = if iw == ih {
                    None
                } else {
                    find_oriented(&bin, ih, iw, QuarterTurn::Cw90)
                };
                match (plain, rotated) {
                    (Some(p), Some(r)) => {
                        if better(&r, &p, options.heuristic) {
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
        };
        let chosen = match chosen {
            Some(c) => c,
            None => {
                // New sheet. The capacity pre-check guarantees the
                // item fits a fresh bin in an allowed orientation.
                sheet += 1;
                bin = MaxRectsBin::new(cap_w, cap_h);
                find_oriented(&bin, iw, ih, QuarterTurn::None)
                    .or_else(|| find_oriented(&bin, ih, iw, QuarterTurn::Cw90))
                    .ok_or_else(|| AtlasError::TooLarge {
                        id: sources[item.canonical].id.clone(),
                        w: iw,
                        h: ih,
                        max_w: cap_w,
                        max_h: cap_h,
                    })?
            }
        };
        bin.occupy(IRect { x: chosen.x, y: chosen.y, w: chosen.w, h: chosen.h });
        placements.push((idx, sheet, chosen.x, chosen.y, chosen.rotation));
    }
    Ok(assemble(sources, items, options, &placements, sheet + 1, fingerprint))
}

fn pack_grid(
    sources: &[AtlasSource],
    items: &[PackItem],
    options: &PackOptions,
    cap_w: u32,
    cap_h: u32,
    fingerprint: String,
) -> Result<AtlasPlan, AtlasError> {
    let pad = options.padding;
    let rotate_to_portrait = options.rotation != RotationPolicy::Never;
    // Orientation per item: with rotation allowed, landscape frames
    // store rotated (Cw90) so the cell is (max min-side, max
    // max-side) inflated — every frame then fits its cell. Without
    // rotation the cell is (max w, max h) inflated.
    let oriented = |item: &PackItem| -> (u32, u32, QuarterTurn) {
        if rotate_to_portrait && item.trim_w > item.trim_h {
            (item.trim_h, item.trim_w, QuarterTurn::Cw90)
        } else {
            (item.trim_w, item.trim_h, QuarterTurn::None)
        }
    };
    let (cell_w, cell_h) = items.iter().fold((0u32, 0u32), |(mw, mh), item| {
        let (w, h, _) = oriented(item);
        ((w + 2 * pad).max(mw), (h + 2 * pad).max(mh))
    });
    // cell >= 1px + padding >= 1; capacity pre-check already proved
    // every item fits, so cols/rows are at least 1.
    let cols = (cap_w / cell_w.max(1)).max(1);
    let rows = (cap_h / cell_h.max(1)).max(1);
    let per_sheet = (cols as u64 * rows as u64).max(1);
    let mut placements: Vec<(usize, u32, u32, u32, QuarterTurn)> = Vec::with_capacity(items.len());
    let mut sheet: u32 = 0;
    let mut slot_in_sheet: u64 = 0;
    let mut used_area: u64 = 0;
    for (idx, item) in items.iter().enumerate() {
        let (iw, ih) = (item.trim_w + 2 * pad, item.trim_h + 2 * pad);
        let area_overflow = options
            .max_area
            .is_some_and(|area| used_area + iw as u64 * ih as u64 > area && slot_in_sheet > 0);
        if slot_in_sheet >= per_sheet || area_overflow {
            sheet += 1;
            slot_in_sheet = 0;
            used_area = 0;
        }
        let col = (slot_in_sheet % cols as u64) as u32;
        let row = (slot_in_sheet / cols as u64) as u32;
        let (_, _, rotation) = oriented(item);
        placements.push((idx, sheet, col * cell_w, row * cell_h, rotation));
        slot_in_sheet += 1;
        used_area += iw as u64 * ih as u64;
    }
    Ok(assemble(
        sources,
        items,
        options,
        &placements,
        sheet + 1,
        fingerprint,
    ))
}

/// Bitmap-occupancy first-fit packer (TASK-221, C15): one occupancy
/// grid per sheet over capacity space; each frame's inflated trim
/// rect is scanned row-major (lowest y, then lowest x) for the first
/// position whose cells are all free. The pure packer holds no pixel
/// data, so the inflated rect itself is the occupied footprint —
/// the mask-aware interlocking variant is
/// `crate::texture_set::pack_texture_set_bitmap`. Multi-sheet and
/// area-budget behaviour mirror MaxRects (`max_area` overflow opens
/// a new sheet before searching); the grid is capped at 64M cells so
/// a hostile capacity cannot force an unbounded allocation. Items
/// per sheet are capped at [`MAX_BITMAP_ITEMS_PER_SHEET`] (TASK-310)
/// so first-fit scan repetitions stay bounded per sheet; overflow
/// opens a new sheet like `max_area`.
fn pack_bitmap_occupancy(
    sources: &[AtlasSource],
    items: &[PackItem],
    options: &PackOptions,
    cap_w: u32,
    cap_h: u32,
    fingerprint: String,
) -> Result<AtlasPlan, AtlasError> {
    let pad = options.padding;
    let cells = (cap_w as u64).checked_mul(cap_h as u64).unwrap_or(u64::MAX);
    if cells > BITMAP_GRID_CELL_BUDGET {
        return Err(AtlasError::InvalidOptions(format!(
            "bitmap occupancy capacity {cap_w}x{cap_h} ({cells} cells) exceeds the 64M-cell grid budget; reduce max_width/max_height"
        )));
    }
    let find_first = |grid: &[u8], w: u32, h: u32| -> Option<(u32, u32)> {
        if w > cap_w || h > cap_h {
            return None;
        }
        let stride = cap_w as usize;
        'outer: for y in 0..=(cap_h - h) {
            for x in 0..=(cap_w - w) {
                let base = y as usize * stride + x as usize;
                for row in 0..h as usize {
                    let start = base + row * stride;
                    if grid[start..start + w as usize].iter().any(|&c| c != 0) {
                        continue 'outer;
                    }
                }
                return Some((x, y));
            }
        }
        None
    };
    let mut placements: Vec<(usize, u32, u32, u32, QuarterTurn)> = Vec::with_capacity(items.len());
    let mut grid = vec![0u8; cells as usize];
    let mut sheet: u32 = 0;
    let mut used_area: u64 = 0;
    let mut placed_any = false;
    let mut items_in_sheet: usize = 0;
    for (idx, item) in items.iter().enumerate() {
        let (iw, ih) = (item.trim_w + 2 * pad, item.trim_h + 2 * pad);
        if let Some(area) = options.max_area {
            if placed_any && used_area + iw as u64 * ih as u64 > area {
                sheet += 1;
                grid = vec![0u8; cells as usize];
                used_area = 0;
                placed_any = false;
                items_in_sheet = 0;
            }
        }
        // TASK-310 per-sheet item cap (see
        // `MAX_BITMAP_ITEMS_PER_SHEET`): overflow opens a new
        // sheet exactly like the area budget above.
        if placed_any && items_in_sheet >= MAX_BITMAP_ITEMS_PER_SHEET {
            sheet += 1;
            grid = vec![0u8; cells as usize];
            used_area = 0;
            placed_any = false;
            items_in_sheet = 0;
        }
        let plain = find_first(&grid, iw, ih).map(|(x, y)| (x, y, QuarterTurn::None));
        let chosen = match options.rotation {
            RotationPolicy::Never => plain,
            RotationPolicy::OnlyIfNeeded => match plain {
                Some(p) => Some(p),
                None => find_first(&grid, ih, iw).map(|(x, y)| (x, y, QuarterTurn::Cw90)),
            },
            RotationPolicy::TryBoth => {
                let rotated = if iw == ih {
                    None
                } else {
                    find_first(&grid, ih, iw).map(|(x, y)| (x, y, QuarterTurn::Cw90))
                };
                match (plain, rotated) {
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
        };
        let (x, y, rotation) = match chosen {
            Some(c) => c,
            None => {
                // New sheet; the capacity pre-check guarantees the
                // inflated rect fits an empty grid in an allowed
                // orientation (plain preferred here, mirroring
                // MaxRects' fresh-bin order).
                sheet += 1;
                grid = vec![0u8; cells as usize];
                used_area = 0;
                items_in_sheet = 0;
                match find_first(&grid, iw, ih) {
                    Some((x, y)) => (x, y, QuarterTurn::None),
                    None => match find_first(&grid, ih, iw) {
                        Some((x, y)) => (x, y, QuarterTurn::Cw90),
                        None => {
                            return Err(AtlasError::TooLarge {
                                id: sources[item.canonical].id.clone(),
                                w: iw,
                                h: ih,
                                max_w: cap_w,
                                max_h: cap_h,
                            });
                        }
                    },
                }
            }
        };
        let (ow, oh) = if rotation == QuarterTurn::Cw90 {
            (ih, iw)
        } else {
            (iw, ih)
        };
        let stride = cap_w as usize;
        for row in 0..oh as usize {
            let start = y as usize * stride + x as usize + row * stride;
            grid[start..start + ow as usize].fill(1);
        }
        used_area += iw as u64 * ih as u64;
        placed_any = true;
        items_in_sheet += 1;
        placements.push((idx, sheet, x, y, rotation));
    }
    Ok(assemble(
        sources,
        items,
        options,
        &placements,
        sheet + 1,
        fingerprint,
    ))
}

// ─────────────────────────────────────────────────────────────────────────
// C02 recipe integration
// ─────────────────────────────────────────────────────────────────────────

/// Recipe definition for the atlas packer (kind [`ATLAS_RECIPE_KIND`],
/// algorithm version [`ATLAS_RECIPE_VERSION`]). Binding params are a
/// serialized [`PackOptions`]; the single input asset holds the JSON
/// source manifest (`Vec<AtlasSource>`). Raising the algorithm
/// version invalidates published plans via the C02 fingerprint even
/// when sources and options are unchanged.
pub fn atlas_recipe_definition() -> RecipeDefinition {
    RecipeDefinition::new(
        RecipeId::new(ATLAS_RECIPE_ID),
        ATLAS_RECIPE_KIND,
        ATLAS_RECIPE_VERSION,
    )
}

/// C02 executor for [`atlas_recipe_definition`]: parses the manifest
/// asset + options params, packs, and returns plan JSON bytes. Any
/// failure is an `Err` string — the registry records it and leaves
/// the previously published plan byte-for-byte intact.
#[derive(Debug, Clone, Copy, Default)]
pub struct AtlasRecipeExecutor;

impl RecipeExecutor for AtlasRecipeExecutor {
    fn generate(&self, ctx: &crate::recipes::RecipeContext) -> Result<Vec<u8>, String> {
        let options: PackOptions = if ctx.params.is_null() {
            PackOptions::default()
        } else {
            serde_json::from_value(ctx.params.clone())
                .map_err(|e| format!("invalid atlas pack options params: {e}"))?
        };
        let (_, manifest) = ctx
            .inputs
            .first()
            .ok_or_else(|| "atlas.pack requires exactly one manifest input asset".to_string())?;
        let sources: Vec<AtlasSource> = serde_json::from_slice(manifest)
            .map_err(|e| format!("invalid atlas source manifest: {e}"))?;
        let plan = pack_atlas(&sources, &options).map_err(|e| e.to_string())?;
        serde_json::to_vec(&plan).map_err(|e| format!("atlas plan serialization failed: {e}"))
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Incremental derivative facets (TASK-240, R07)
//
// The C02 registry fingerprints *whole* input assets, so a change to any
// byte of a shared manifest would invalidate every derivative bound to
// it — including rig/clip derivatives that only care about frame
// geometry. This layer splits each [`AtlasSource`] into two input
// facets registered as separate C02 source assets (existing registry,
// existing fingerprint/affected-set machinery, no parallel tracker):
//
// - **full** (`Vec<AtlasSource>` JSON): geometry + `content_hash`
//   (appearance). The `atlas.pack` derivative binds here.
// - **geometry** ([`SourceGeometry`] projection JSON): ids, sizes,
//   trim and pivots — everything structural, no `content_hash`. The
//   rig and clip derivatives bind here.
//
// Consequences, by construction of the C02 fingerprint + dependency
// graph: an appearance-only edit (new `content_hash`, same geometry)
// changes only the full asset, so only `atlas.plan` is affected and
// the rig/clip recipes are never executed; a geometric edit changes
// both assets, so exactly {atlas.plan, rig, clip} are affected.
// Version bumps and binding params invalidate per recipe exactly as
// in C02. The rig/clip executors below are deterministic facet
// projections (canonical bind-pose/clip records over the geometry
// manifest): they prove the selectivity wiring with real pure
// functions; constructing actual skeletons remains `rig_templates` /
// generator territory and is NOT_RUN here.
// ─────────────────────────────────────────────────────────────────────────

/// C02 source asset holding the full `Vec<AtlasSource>` manifest JSON.
pub const ATLAS_SOURCES_ASSET_ID: &str = "atlas/sources/full";
/// C02 source asset holding the geometry-only projection JSON.
pub const ATLAS_GEOMETRY_ASSET_ID: &str = "atlas/sources/geometry";
/// C02 recipe id/kind of the geometry-scoped rig derivative.
pub const RIG_GEOMETRY_RECIPE_ID: &str = "rig.bind";
/// Algorithm version of the rig recipe (part of its C02 fingerprint).
pub const RIG_GEOMETRY_RECIPE_VERSION: u32 = 1;
/// C02 recipe id/kind of the geometry-scoped clip derivative.
pub const CLIP_GEOMETRY_RECIPE_ID: &str = "clip.bind";
/// Algorithm version of the clip recipe (part of its C02 fingerprint).
pub const CLIP_GEOMETRY_RECIPE_VERSION: u32 = 1;
/// Derivative id of the packed atlas plan in the facet chain.
pub const ATLAS_PLAN_DERIVATIVE_ID: &str = "atlas.plan";
/// Derivative id of the rig bind-pose record in the facet chain.
pub const RIG_DERIVATIVE_ID: &str = "hero.rig";
/// Derivative id of the clip bind-pose record in the facet chain.
pub const CLIP_DERIVATIVE_ID: &str = "hero.clip";

/// The geometric facet of one [`AtlasSource`]: everything structural
/// (identity, sizes, trim, pivot) and nothing appearance-related
/// (`content_hash` is excluded by construction).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceGeometry {
    /// Source identity (verbatim).
    pub id: StableId,
    /// Untrimmed source image size in px (verbatim).
    pub source_size: Size,
    /// Trim rect top-left inside the source image, in px (verbatim).
    pub trim_offset: Vec2,
    /// Trimmed content size in px (verbatim).
    pub trim_size: Size,
    /// Normalized pivot in the untrimmed frame (verbatim).
    pub pivot: Pivot,
}

impl From<&AtlasSource> for SourceGeometry {
    fn from(source: &AtlasSource) -> Self {
        Self {
            id: source.id.clone(),
            source_size: source.source_size,
            trim_offset: source.trim_offset,
            trim_size: source.trim_size,
            pivot: source.pivot,
        }
    }
}

/// Geometry projection of `sources`, sorted by id (canonical order:
/// input order never changes the result).
pub fn source_geometry(sources: &[AtlasSource]) -> Vec<SourceGeometry> {
    let mut geometry: Vec<SourceGeometry> = sources.iter().map(SourceGeometry::from).collect();
    geometry.sort_by(|a, b| a.id.cmp(&b.id));
    geometry
}

/// Canonical JSON bytes of the geometry facet — the exact bytes
/// registered under [`ATLAS_GEOMETRY_ASSET_ID`].
pub fn geometry_manifest_bytes(sources: &[AtlasSource]) -> Vec<u8> {
    serde_json::to_vec(&source_geometry(sources)).expect("geometry projection serializes")
}

/// SHA-256 (lowercase hex) of the geometry facet: equal iff every
/// source's geometry is equal, regardless of any `content_hash`.
/// This is the facet fingerprint [`atlas_plan_override_compatible`]
/// judges a hand-edited atlas plan against.
pub fn geometry_fingerprint(sources: &[AtlasSource]) -> String {
    hex::encode(Sha256::digest(geometry_manifest_bytes(sources)))
}

/// Recipe definition for the geometry-scoped rig derivative.
pub fn rig_geometry_recipe_definition() -> RecipeDefinition {
    RecipeDefinition::new(
        RecipeId::new(RIG_GEOMETRY_RECIPE_ID),
        RIG_GEOMETRY_RECIPE_ID,
        RIG_GEOMETRY_RECIPE_VERSION,
    )
}

/// Recipe definition for the geometry-scoped clip derivative.
pub fn clip_geometry_recipe_definition() -> RecipeDefinition {
    RecipeDefinition::new(
        RecipeId::new(CLIP_GEOMETRY_RECIPE_ID),
        CLIP_GEOMETRY_RECIPE_ID,
        CLIP_GEOMETRY_RECIPE_VERSION,
    )
}

/// Rig bind-pose artifact: canonical JSON over the geometry facet.
/// Pure and deterministic — same geometry manifest in, same bytes out.
#[derive(Debug, Clone, Copy, Default)]
pub struct RigGeometryExecutor;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct RigBindArtifact {
    kind: &'static str,
    algorithm_version: u32,
    frames: Vec<SourceGeometry>,
}

impl RecipeExecutor for RigGeometryExecutor {
    fn generate(&self, ctx: &crate::recipes::RecipeContext) -> Result<Vec<u8>, String> {
        let (_, manifest) = ctx
            .inputs
            .first()
            .ok_or_else(|| "rig.bind requires a geometry manifest input asset".to_string())?;
        let mut frames: Vec<SourceGeometry> = serde_json::from_slice(manifest)
            .map_err(|e| format!("invalid geometry manifest for rig.bind: {e}"))?;
        frames.sort_by(|a, b| a.id.cmp(&b.id));
        let artifact = RigBindArtifact {
            kind: RIG_GEOMETRY_RECIPE_ID,
            algorithm_version: ctx.algorithm_version,
            frames,
        };
        serde_json::to_vec(&artifact).map_err(|e| format!("rig artifact serialization failed: {e}"))
    }
}

/// Clip bind-pose artifact: canonical JSON of the frame ids + pivots
/// a clip binds to. Pure and deterministic like the rig projection.
#[derive(Debug, Clone, Copy, Default)]
pub struct ClipGeometryExecutor;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct ClipFrameRef {
    id: StableId,
    pivot: Pivot,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct ClipBindArtifact {
    kind: &'static str,
    algorithm_version: u32,
    frames: Vec<ClipFrameRef>,
}

impl RecipeExecutor for ClipGeometryExecutor {
    fn generate(&self, ctx: &crate::recipes::RecipeContext) -> Result<Vec<u8>, String> {
        let (_, manifest) = ctx
            .inputs
            .first()
            .ok_or_else(|| "clip.bind requires a geometry manifest input asset".to_string())?;
        let geometry: Vec<SourceGeometry> = serde_json::from_slice(manifest)
            .map_err(|e| format!("invalid geometry manifest for clip.bind: {e}"))?;
        let mut frames: Vec<ClipFrameRef> = geometry
            .into_iter()
            .map(|g| ClipFrameRef {
                id: g.id,
                pivot: g.pivot,
            })
            .collect();
        frames.sort_by(|a, b| a.id.cmp(&b.id));
        let artifact = ClipBindArtifact {
            kind: CLIP_GEOMETRY_RECIPE_ID,
            algorithm_version: ctx.algorithm_version,
            frames,
        };
        serde_json::to_vec(&artifact)
            .map_err(|e| format!("clip artifact serialization failed: {e}"))
    }
}

/// Ids of the three derivatives bound by
/// [`register_atlas_derivative_chain`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AtlasDerivativeChain {
    /// Packed atlas plan (full facet).
    pub plan: crate::recipes::DerivativeId,
    /// Rig bind-pose record (geometry facet).
    pub rig: crate::recipes::DerivativeId,
    /// Clip bind-pose record (geometry facet).
    pub clip: crate::recipes::DerivativeId,
}

/// Validate a source list exactly as the packer does (per-source
/// validity + unique ids), for facet registration/update.
fn validate_atlas_sources(sources: &[AtlasSource]) -> Result<(), AtlasError> {
    let mut ids: BTreeMap<StableId, ()> = BTreeMap::new();
    for s in sources {
        s.validate()?;
        if ids.insert(s.id.clone(), ()).is_some() {
            return Err(AtlasError::DuplicateId(s.id.clone()));
        }
    }
    Ok(())
}

/// Register the facet chain in `registry` (existing C02 recipes only):
/// the `atlas.pack` recipe bound to the full-facet asset with
/// `options` as binding params, plus the rig/clip recipes bound to
/// the geometry-facet asset. Registration is idempotent — recipes,
/// assets and bindings that already exist are kept (assets are
/// refreshed to `sources`), so calling this on every edit is safe;
/// use [`update_atlas_sources`] when the changed facets and the exact
/// affected set are needed.
pub fn register_atlas_derivative_chain(
    registry: &mut crate::recipes::RecipeRegistry,
    sources: &[AtlasSource],
    options: &PackOptions,
) -> Result<AtlasDerivativeChain, AtlasError> {
    validate_atlas_sources(sources)?;
    options.validate()?;
    let full_bytes = serde_json::to_vec(sources)
        .map_err(|e| AtlasError::InvalidPlan(format!("source manifest serialization failed: {e}")))?;
    registry.set_source(
        crate::ids::AssetId::new(ATLAS_SOURCES_ASSET_ID),
        full_bytes,
    );
    registry.set_source(
        crate::ids::AssetId::new(ATLAS_GEOMETRY_ASSET_ID),
        geometry_manifest_bytes(sources),
    );
    for definition in [
        atlas_recipe_definition(),
        rig_geometry_recipe_definition(),
        clip_geometry_recipe_definition(),
    ] {
        if registry.recipe(&definition.id).is_none() {
            registry
                .register_recipe(definition)
                .map_err(|e| AtlasError::InvalidPlan(e.to_string()))?;
        }
    }
    let plan = crate::recipes::DerivativeId::new(ATLAS_PLAN_DERIVATIVE_ID);
    let rig = crate::recipes::DerivativeId::new(RIG_DERIVATIVE_ID);
    let clip = crate::recipes::DerivativeId::new(CLIP_DERIVATIVE_ID);
    let bindings = [
        crate::recipes::DerivativeBinding {
            id: plan.clone(),
            recipe_id: RecipeId::new(ATLAS_RECIPE_ID),
            input_asset_ids: vec![crate::ids::AssetId::new(ATLAS_SOURCES_ASSET_ID)],
            params: serde_json::to_value(options)
                .map_err(|e| AtlasError::InvalidPlan(format!("pack options serialization failed: {e}")))?,
        },
        crate::recipes::DerivativeBinding {
            id: rig.clone(),
            recipe_id: RecipeId::new(RIG_GEOMETRY_RECIPE_ID),
            input_asset_ids: vec![crate::ids::AssetId::new(ATLAS_GEOMETRY_ASSET_ID)],
            params: serde_json::Value::Null,
        },
        crate::recipes::DerivativeBinding {
            id: clip.clone(),
            recipe_id: RecipeId::new(CLIP_GEOMETRY_RECIPE_ID),
            input_asset_ids: vec![crate::ids::AssetId::new(ATLAS_GEOMETRY_ASSET_ID)],
            params: serde_json::Value::Null,
        },
    ];
    for binding in bindings {
        if registry.derivative(&binding.id).is_none() {
            registry
                .register_derivative(binding)
                .map_err(|e| AtlasError::InvalidPlan(e.to_string()))?;
        }
    }
    Ok(AtlasDerivativeChain { plan, rig, clip })
}

/// Which facets a source edit changed, and the exact C02 derivatives
/// that edit affects (TASK-240 AC1): appearance-only edits list only
/// the atlas plan; geometric edits list plan + rig + clip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFacetsChanged {
    /// The full manifest bytes changed (geometry and/or appearance).
    pub full_changed: bool,
    /// The geometry projection changed. Implies `full_changed`.
    pub geometry_changed: bool,
    /// Exact affected derivative set, via the registry dependency
    /// graph (`affected_by` over the assets that actually changed).
    pub affected: Vec<crate::recipes::DerivativeId>,
}

/// Replace the registered facet assets with `sources` and report
/// exactly what changed. Only assets whose bytes differ are
/// rewritten, so an appearance-only edit leaves the geometry asset —
/// and therefore every geometry-scoped derivative's fingerprint —
/// untouched. Callers regenerate exactly `affected`.
pub fn update_atlas_sources(
    registry: &mut crate::recipes::RecipeRegistry,
    sources: &[AtlasSource],
) -> Result<SourceFacetsChanged, AtlasError> {
    validate_atlas_sources(sources)?;
    let full_asset = crate::ids::AssetId::new(ATLAS_SOURCES_ASSET_ID);
    let geometry_asset = crate::ids::AssetId::new(ATLAS_GEOMETRY_ASSET_ID);
    let full_bytes = serde_json::to_vec(sources)
        .map_err(|e| AtlasError::InvalidPlan(format!("source manifest serialization failed: {e}")))?;
    let geometry_bytes = geometry_manifest_bytes(sources);
    let mut changed: Vec<crate::ids::AssetId> = Vec::new();
    let full_changed = registry.source(&full_asset) != Some(full_bytes.as_slice());
    if full_changed {
        registry.set_source(full_asset.clone(), full_bytes);
        changed.push(full_asset);
    }
    let geometry_changed = registry.source(&geometry_asset) != Some(geometry_bytes.as_slice());
    if geometry_changed {
        registry.set_source(geometry_asset.clone(), geometry_bytes);
        changed.push(geometry_asset);
    }
    let affected = registry.affected_by(&changed);
    Ok(SourceFacetsChanged {
        full_changed,
        geometry_changed,
        affected,
    })
}

/// Domain refinement of override compatibility for a hand-edited
/// atlas plan (TASK-240): the registry judges the plan derivative's
/// override against its *full* fingerprint (appearance included),
/// but a plan override stays geometrically compatible as long as the
/// geometry facet is unchanged — repacking identical geometry with
/// new pixels keeps every rect/placement the hand edit relies on.
/// Returns true iff the plan derivative carries an override and
/// `geometry_fingerprint(sources)` still equals the fingerprint
/// captured when the override was authored.
pub fn atlas_plan_override_compatible(
    registry: &crate::recipes::RecipeRegistry,
    base_geometry_fingerprint: &str,
    sources: &[AtlasSource],
) -> bool {
    let plan_id = crate::recipes::DerivativeId::new(ATLAS_PLAN_DERIVATIVE_ID);
    let has_override = registry
        .derivative(&plan_id)
        .map(|record| record.human_override.is_some())
        .unwrap_or(false);
    has_override && geometry_fingerprint(sources) == base_geometry_fingerprint
}

// ─────────────────────────────────────────────────────────────────────────
// Studio state (GUI document surface, undoable via SetAtlasStudioState)
// ─────────────────────────────────────────────────────────────────────────

/// Persisted Atlas Studio state: the source list being packed, the
/// declared options and the last successful plan. Invariant: a
/// present `plan` always covers exactly `sources` under `options`
/// (any edit to sources/options clears it — repack is explicit).
/// Stored under [`ATLAS_STUDIO_KEY`] and mutated only through
/// `Command::SetAtlasStudioState`, so undo restores the prior plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AtlasStudioState {
    /// Sources to pack, in authoring order.
    #[serde(default)]
    pub sources: Vec<AtlasSource>,
    /// Declared pack options.
    #[serde(default)]
    pub options: PackOptions,
    /// Last repack result; `None` when sources/options changed since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<AtlasPlan>,
    /// Texture-set mode configuration (TASK-221, C15): when set, the
    /// studio sources are frames of ONE associated texture set (same
    /// geometry across every declared map) and repack expands
    /// variants before packing. `None` keeps the C14 single-atlas
    /// behaviour bit-for-bit. Additive serde field: documents written
    /// before C15 deserialize with `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture_set: Option<crate::texture_set::TextureSetConfig>,
}

impl Default for AtlasStudioState {
    fn default() -> Self {
        Self {
            sources: Vec::new(),
            options: PackOptions::default(),
            plan: None,
            texture_set: None,
        }
    }
}

impl AtlasStudioState {
    /// Create an empty studio state with default options.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a source (duplicate id is an explicit error). Clears any
    /// stored plan: the previous pack no longer covers the sources.
    pub fn add_source(&mut self, source: AtlasSource) -> Result<(), AtlasError> {
        source.validate()?;
        if self.sources.iter().any(|s| s.id == source.id) {
            return Err(AtlasError::DuplicateId(source.id));
        }
        self.sources.push(source);
        self.plan = None;
        Ok(())
    }

    /// Insert or refresh a provenance-bearing source (TASK-765).
    /// Idempotent retry: when a source for the same origin
    /// (`reference` + `frame`) already exists, an identical copy is a
    /// no-op (`Unchanged`), while a changed revision/pixels replaces
    /// it in place (`Updated`) without duplicating the source. A
    /// different source with the same id is never overwritten
    /// (`DuplicateId`). Any change clears the stored plan.
    pub fn upsert_provenance_source(
        &mut self,
        source: AtlasSource,
    ) -> Result<AtlasSourceUpsert, AtlasError> {
        source.validate()?;
        let Some(origin) = source.provenance.clone() else {
            return Err(AtlasError::InvalidSource {
                id: source.id.clone(),
                reason: "provenance source requires an origin link (reference + frame + revision)"
                    .to_string(),
            });
        };
        if origin.reference.is_empty() || origin.revision.is_empty() {
            return Err(AtlasError::InvalidSource {
                id: source.id.clone(),
                reason: "provenance reference and revision must be non-empty".to_string(),
            });
        }
        if let Some(index) = self.sources.iter().position(|s| {
            s.provenance.as_ref().is_some_and(|p| {
                p.reference == origin.reference && p.frame == origin.frame
            })
        }) {
            if self.sources[index] == source {
                return Ok(AtlasSourceUpsert::Unchanged);
            }
            if self
                .sources
                .iter()
                .enumerate()
                .any(|(i, s)| i != index && s.id == source.id)
            {
                return Err(AtlasError::DuplicateId(source.id));
            }
            self.sources[index] = source;
            self.plan = None;
            return Ok(AtlasSourceUpsert::Updated);
        }
        if self.sources.iter().any(|s| s.id == source.id) {
            return Err(AtlasError::DuplicateId(source.id));
        }
        self.sources.push(source);
        self.plan = None;
        Ok(AtlasSourceUpsert::Added)
    }

    /// Remove a source by id; returns whether it existed. Clears any
    /// stored plan (see [`AtlasStudioState::add_source`]).
    pub fn remove_source(&mut self, id: &StableId) -> bool {
        let before = self.sources.len();
        self.sources.retain(|s| s.id != *id);
        let removed = self.sources.len() != before;
        if removed {
            self.plan = None;
        }
        removed
    }

    /// Replace the declared options (validated first). Clears any
    /// stored plan: it was packed under different options.
    pub fn set_options(&mut self, options: PackOptions) -> Result<(), AtlasError> {
        options.validate()?;
        self.options = options;
        self.plan = None;
        Ok(())
    }

    /// Enable/disable texture-set mode (TASK-221, C15; validated
    /// first). Clears any stored plan: the set packing covers
    /// variant-expanded frames, not the bare studio sources.
    pub fn set_texture_set(
        &mut self,
        config: Option<crate::texture_set::TextureSetConfig>,
    ) -> Result<(), AtlasError> {
        if let Some(config) = &config {
            config
                .validate()
                .map_err(|e| AtlasError::InvalidOptions(e.to_string()))?;
        }
        self.texture_set = config;
        self.plan = None;
        Ok(())
    }

    /// The texture set the current sources form under the stored
    /// config (studio sources carry no pixels, so map hashes are
    /// empty and dedup stays off in GUI mode).
    fn studio_texture_set(
        &self,
        config: &crate::texture_set::TextureSetConfig,
    ) -> crate::texture_set::TextureSet {
        crate::texture_set::TextureSet {
            name: "studio-texture-set".to_string(),
            maps: config.maps.clone(),
            sources: self
                .sources
                .iter()
                .map(crate::texture_set::TextureSetSource::from_atlas_source)
                .collect(),
            options: self.options.clone(),
            variants: config.variants.clone(),
            limits: config.limits.clone(),
        }
    }

    /// Pack the current sources under the current options — as one
    /// texture set when [`AtlasStudioState::texture_set`] is on
    /// (variants expanded, rect algorithms only: bitmap occupancy
    /// needs pixel masks the document state does not hold). On
    /// failure the state is untouched.
    pub fn repack(&mut self) -> Result<&AtlasPlan, AtlasError> {
        let plan = if let Some(config) = self.texture_set.clone() {
            if self.options.algorithm == PackAlgorithm::BitmapOccupancy {
                return Err(AtlasError::InvalidPlan(
                    "bitmap occupancy packing requires pixel masks (CLI texture-set packer); the GUI studio state holds geometry only"
                        .to_string(),
                ));
            }
            let set = self.studio_texture_set(&config);
            let packed = crate::texture_set::pack_texture_set(&set).map_err(|e| match e {
                crate::texture_set::TextureSetError::Pack(inner) => inner,
                other => AtlasError::InvalidPlan(other.to_string()),
            })?;
            packed.plan
        } else {
            pack_atlas(&self.sources, &self.options)?
        };
        plan.validate()?;
        self.plan = Some(plan);
        Ok(self.plan.as_ref().expect("plan just stored"))
    }

    /// Validate the whole state: sources, options, and — when a plan
    /// is present — plan invariants plus exact coverage of the
    /// current sources under the current options.
    pub fn validate(&self) -> Result<(), AtlasError> {
        self.options.validate()?;
        let mut ids: BTreeMap<StableId, ()> = BTreeMap::new();
        for s in &self.sources {
            s.validate()?;
            if ids.insert(s.id.clone(), ()).is_some() {
                return Err(AtlasError::DuplicateId(s.id.clone()));
            }
        }
        if let Some(plan) = &self.plan {
            plan.validate()?;
            if plan.options != self.options {
                return Err(AtlasError::InvalidPlan(
                    "stored plan options differ from studio options (stale plan)".to_string(),
                ));
            }
            // Texture-set mode packs variant-expanded frames; the
            // expected coverage/fingerprint sources follow suit.
            let expected_sources: Vec<AtlasSource> = match &self.texture_set {
                Some(config) => self.studio_texture_set(config).expanded_sources(),
                None => self.sources.clone(),
            };
            let mut plan_ids: Vec<StableId> = plan.frames.iter().map(|f| f.id.clone()).collect();
            plan_ids.sort();
            let mut source_ids: Vec<StableId> =
                expected_sources.iter().map(|s| s.id.clone()).collect();
            source_ids.sort();
            if plan_ids != source_ids {
                return Err(AtlasError::InvalidPlan(
                    "stored plan does not cover exactly the studio sources (stale plan)"
                        .to_string(),
                ));
            }
            if plan.fingerprint != plan_fingerprint(&self.options, &expected_sources) {
                return Err(AtlasError::InvalidPlan(
                    "stored plan fingerprint does not match sources/options (stale plan)"
                        .to_string(),
                ));
            }
        }
        Ok(())
    }
}

impl crate::document::SceneDocument {
    /// The persisted atlas studio state, when this document has one
    /// (absent key or malformed stored value both yield `None`,
    /// mirroring `rig_studio()`; the raw value stays preserved in
    /// `extension_data` either way).
    pub fn atlas_studio(&self) -> Option<AtlasStudioState> {
        match self.extension_data.get(ATLAS_STUDIO_KEY) {
            Some(value) => serde_json::from_value(value.clone()).ok(),
            None => None,
        }
    }

    /// Store (or with `None`, remove) the atlas studio state. An
    /// invalid state is still stored verbatim — validation is the
    /// command/bridge gate, mirroring `set_rig_studio`.
    pub fn set_atlas_studio(&mut self, state: Option<AtlasStudioState>) {
        match state {
            None => {
                self.extension_data.remove(ATLAS_STUDIO_KEY);
            }
            Some(state) => {
                if let Ok(value) = serde_json::to_value(&state) {
                    self.extension_data
                        .insert(ATLAS_STUDIO_KEY.to_string(), value);
                }
            }
        }
    }
}
