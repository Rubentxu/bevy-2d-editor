//! Guarded atlas repack with clip-reference preservation (TASK-821,
//! Studio E2-02).
//!
//! A repack may relocate/resize every physical rect in the stored
//! [`AtlasPlan`], but animation clips reference those rects, source
//! pivots live in the studio sources, and a painted pixel edit
//! changes a source's trim/content. This module is the single
//! service that keeps all three identities aligned:
//!
//! - [`preview_atlas_repack`] is pure: it trial-packs a candidate
//!   source list + options and reports, per piece, the old/new
//!   trim, page and rect, the pivot displacement in source and
//!   sheet pixels, the padding ring, occupancy and sheet sizes,
//!   plus the traced uses ([`crate::reimport::find_asset_uses`])
//!   and the clips whose frames would move — so an author sees
//!   the impact *before* confirming (AC1, INT-E2-02).
//! - [`confirm_atlas_repack`] re-checks the preview tokens: if a
//!   clip was edited by another client between preview and
//!   confirm, or the atlas sources moved, it stops with
//!   [`RepackError::ClipConflict`] / [`RepackError::AtlasChanged`]
//!   naming the divergent clips and changes nothing (AC4). A
//!   piece that cannot fit fails the trial pack with
//!   [`RepackError::TooLarge`] before anything is emitted, so no
//!   partial pages are ever published (AC4). An invalid candidate
//!   trim likewise leaves the last valid plan untouched (AC2).
//! - On success the new sources, the new plan and the clip frame
//!   rects remapped *by piece identity* (never by position) land
//!   as one unit; clip durations, markers (events), loop flags
//!   and atlas references are preserved verbatim (AC1/AC3). The
//!   returned [`RepackTransaction`] snapshots both keys, so one
//!   undo restores managed source, pivot, pages and references
//!   together and one redo replays them (AC3, UI-T20).
//!
//! Correspondences between old and new source lists reuse the B05
//! planner ([`crate::reimport::plan_repack_correspondences`]):
//! identity+content matches first, then unique content matches;
//! an ambiguous repeated content stops the operation instead of
//! guessing a rebinding. Texture-set studio states are refused:
//! they pack through the texture-set packer (TASK-221), not here.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use editor_model::animation_clip::{AnimationClip, AtlasRect};
use editor_model::atlas::{
    AtlasPlan, AtlasSheet, AtlasSource, AtlasStudioState, PackOptions, PackedFrame, pack_atlas,
    plan_fingerprint,
};
use editor_model::composition::Pivot;
use editor_model::document::SceneDocument;
use editor_model::ids::StableId;
use editor_model::revision::revision_of_json;

use crate::reimport::{
    AssetIdentityError, CorrespondenceKind, RepackCorrespondence, find_asset_uses,
    plan_repack_correspondences,
};

/// A candidate repack: the full new source list plus the options
/// to pack them under. This is also the CLI `--request` file shape
/// (`atlas-repack` in `scene_cli::atlas_sprite`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RepackRequest {
    /// Complete candidate source list (not a patch): pieces absent
    /// here are removals, evaluated against the clip references.
    pub sources: Vec<AtlasSource>,
    /// Packing options for the candidate (padding, capacity,
    /// algorithm, rotation policy, …).
    pub options: PackOptions,
}

/// Failures of the guarded repack. Every variant names the
/// affected piece/clip/resource and guarantees the document was
/// left untouched (preview is pure; confirm validates everything
/// before its single commit point).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RepackError {
    /// The document carries no persisted atlas studio state.
    #[error("document has no atlas studio state to repack: 'atlas_studio' is absent")]
    NoAtlasStudio,
    /// Texture-set states pack through the TASK-221 packer.
    #[error(
        "texture-set atlas states repack through the texture-set packer, not the guarded clip-preserving repack"
    )]
    TextureSetUnsupported,
    /// A candidate source failed validation (bad size, trim
    /// outside the source, pivot outside the frame, …).
    #[error("invalid repack candidate for piece '{id}': {reason}")]
    InvalidCandidate {
        /// Offending piece identity.
        id: String,
        /// Validation reason naming the broken field.
        reason: String,
    },
    /// One piece (plus its padding ring) exceeds bin capacity; it
    /// can never pack under these options. Nothing was written.
    #[error(
        "piece {id} ({w}x{h} with padding) exceeds atlas capacity {max_w}x{max_h}; nothing was packed or written"
    )]
    TooLarge {
        /// Piece that does not fit.
        id: String,
        /// Padded width that does not fit.
        w: u32,
        /// Padded height that does not fit.
        h: u32,
        /// Bin capacity width.
        max_w: u32,
        /// Bin capacity height.
        max_h: u32,
    },
    /// Two old→new correspondences compete for the same content;
    /// the operation stopped instead of guessing (B05 AC4).
    #[error(
        "ambiguous repack correspondence for content '{content_hash}': old {old_ids:?} vs new {new_ids:?}; previous plan kept"
    )]
    AmbiguousCorrespondence {
        /// Content hash with more than one match per side.
        content_hash: String,
        /// Competing old source IDs.
        old_ids: Vec<String>,
        /// Competing new source IDs.
        new_ids: Vec<String>,
    },
    /// The atlas sources/options moved since the preview.
    #[error(
        "atlas changed since preview (expected fingerprint {expected}, actual {actual}); re-preview before confirming"
    )]
    AtlasChanged {
        /// Fingerprint observed at preview time.
        expected: String,
        /// Fingerprint of the current stored sources/options.
        actual: String,
    },
    /// A clip was edited between preview and confirmation (AC4):
    /// reconciliation is required before re-confirming.
    #[error(
        "clips changed since preview (expected revision {expected}, actual {actual}); divergent clips: {divergent_clips:?}; reconciliation required, nothing was applied"
    )]
    ClipConflict {
        /// Clip-list revision observed at preview time.
        expected: String,
        /// Current clip-list revision.
        actual: String,
        /// Clip names that differ (edited, added or removed).
        divergent_clips: Vec<String>,
    },
    /// A clip frame references a piece the candidate removes.
    #[error(
        "clip '{clip}' frame {frame_index} references removed atlas piece '{source_id}'; removal refused, nothing was applied"
    )]
    RemovedPieceInClip {
        /// Clip carrying the dangling reference.
        clip: String,
        /// Frame index inside the clip.
        frame_index: usize,
        /// Removed piece the frame pointed at.
        source_id: String,
    },
    /// Packing/validation failure without a narrower variant.
    #[error("atlas repack failed: {0}")]
    Atlas(String),
}

impl From<AssetIdentityError> for RepackError {
    fn from(error: AssetIdentityError) -> Self {
        match error {
            AssetIdentityError::AmbiguousCorrespondence {
                content_hash,
                old_ids,
                new_ids,
            } => RepackError::AmbiguousCorrespondence {
                content_hash,
                old_ids,
                new_ids,
            },
            AssetIdentityError::DuplicateSourceId(id) => RepackError::InvalidCandidate {
                id,
                reason: "duplicate atlas source id in repack candidate".to_string(),
            },
            AssetIdentityError::Atlas { reason, .. } => RepackError::Atlas(reason),
            other => RepackError::Atlas(other.to_string()),
        }
    }
}

fn from_atlas_error(error: editor_model::atlas::AtlasError) -> RepackError {
    use editor_model::atlas::AtlasError;
    match error {
        AtlasError::InvalidSource { id, reason } => RepackError::InvalidCandidate {
            id: id.to_string(),
            reason,
        },
        AtlasError::DuplicateId(id) => RepackError::InvalidCandidate {
            id: id.to_string(),
            reason: "duplicate atlas source id in repack candidate".to_string(),
        },
        AtlasError::TooLarge {
            id,
            w,
            h,
            max_w,
            max_h,
        } => RepackError::TooLarge {
            id: id.to_string(),
            w,
            h,
            max_w,
            max_h,
        },
        other => RepackError::Atlas(other.to_string()),
    }
}

/// Pivot position of `source` in untrimmed source pixels (y down):
/// the authored point an atlas inspector shows (UI-T10/T11).
pub fn pivot_px_of(source: &AtlasSource) -> (f32, f32) {
    (
        source.pivot.x * source.source_size.w,
        source.pivot.y * source.source_size.h,
    )
}

/// Clone of `source` with its pivot set from source-pixel
/// coordinates. Pixels outside the untrimmed frame (or
/// non-finite) are rejected naming the piece — the limit check
/// behind UI-T11 — instead of being clamped silently.
pub fn with_pivot_px(source: &AtlasSource, px: f32, py: f32) -> Result<AtlasSource, RepackError> {
    let (w, h) = (source.source_size.w, source.source_size.h);
    if !px.is_finite() || !py.is_finite() || px < 0.0 || py < 0.0 || px > w || py > h {
        return Err(RepackError::InvalidCandidate {
            id: source.id.to_string(),
            reason: format!("pivot px ({px}, {py}) outside source frame {w}x{h}"),
        });
    }
    let mut next = source.clone();
    next.pivot = Pivot::new(px / w, py / h);
    next.validate().map_err(from_atlas_error)?;
    Ok(next)
}

/// Sheet-pixel position (x, y on the piece's page, y down) at
/// which `frame`'s source pivot lands after trim + packing
/// rotation + translation — the pivot *displacement* through a
/// repack (UI-T18, REF-TP-02). Inverse:
/// [`sheet_point_to_source`].
pub fn pivot_in_sheet(frame: &PackedFrame) -> (f32, f32) {
    let pivot_px = (
        frame.pivot.x * frame.source_size.w,
        frame.pivot.y * frame.source_size.h,
    );
    let local = (
        pivot_px.0 - frame.trim_offset.x,
        pivot_px.1 - frame.trim_offset.y,
    );
    let rotated = frame.rotation.rotate(local, frame.trim_size);
    (
        rotated.0 + frame.atlas_rect.x as f32,
        rotated.1 + frame.atlas_rect.y as f32,
    )
}

/// Source-image point (untrimmed frame pixels, y down) a sheet
/// point lands on when reconstructed through `frame`: undo the
/// page translation, undo the packing rotation in rotated-rect
/// space, then add the trim offset back. Round-trips
/// [`pivot_in_sheet`] exactly.
pub fn sheet_point_to_source(frame: &PackedFrame, sheet: (f32, f32)) -> (f32, f32) {
    let rel = (
        sheet.0 - frame.atlas_rect.x as f32,
        sheet.1 - frame.atlas_rect.y as f32,
    );
    let rotated_size = frame.rotation.rotated_size(frame.trim_size);
    let local = frame.rotation.inverse().rotate(rel, rotated_size);
    (local.0 + frame.trim_offset.x, local.1 + frame.trim_offset.y)
}

/// Revision token over a clip list: the compare-and-swap value a
/// preview hands to its confirmation (AC4). Derived through the
/// single content-revision rule ([`revision_of_json`]).
pub fn clips_revision(clips: &[AnimationClip]) -> String {
    revision_of_json(&clips.to_vec())
}

/// Content hash of a persisted atlas studio state snapshot
/// (`None` hashes the empty state): evidence for the
/// cell/reference maps attached after applying or undoing.
pub fn atlas_state_revision(state: &Option<AtlasStudioState>) -> String {
    revision_of_json(state)
}

/// One piece as seen before or after the repack: trim, page,
/// physical rect and both pivot projections (source px and
/// sheet px), so surfaces never re-derive geometry in the UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PieceView {
    /// Cell identity (stable across the repack).
    pub id: String,
    /// Sheet (page) index the piece lands on.
    pub page: u32,
    /// Physical rect occupied on that page (padding excluded).
    pub rect: AtlasRect,
    /// Trim rect top-left inside the untrimmed source, px.
    pub trim_offset: [f32; 2],
    /// Trimmed content size before packing rotation, px.
    pub trim_size: [f32; 2],
    /// Untrimmed source size, px.
    pub source_size: [f32; 2],
    /// Pivot in untrimmed source pixels (y down).
    pub pivot_px: [f32; 2],
    /// Pivot projected onto the sheet page, px (page-local).
    pub pivot_in_sheet: [f32; 2],
    /// Packing rotation applied to the trimmed content.
    pub rotation: editor_model::composition::QuarterTurn,
}

fn piece_view(frame: &PackedFrame) -> PieceView {
    let (px, py) = (
        frame.pivot.x * frame.source_size.w,
        frame.pivot.y * frame.source_size.h,
    );
    let sheet_pivot = pivot_in_sheet(frame);
    PieceView {
        id: frame.id.to_string(),
        page: frame.atlas_index,
        rect: frame.atlas_rect,
        trim_offset: [frame.trim_offset.x, frame.trim_offset.y],
        trim_size: [frame.trim_size.w, frame.trim_size.h],
        source_size: [frame.source_size.w, frame.source_size.h],
        pivot_px: [px, py],
        pivot_in_sheet: [sheet_pivot.0, sheet_pivot.1],
        rotation: frame.rotation,
    }
}

/// Per-piece impact row of a preview: before/after views plus
/// the change flags a surface highlights (AC1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PieceImpact {
    /// Piece identity (stable across the repack).
    pub id: String,
    /// View under the stored plan (absent when the piece is new).
    pub before: Option<PieceView>,
    /// View under the candidate trial plan (absent when removed).
    pub after: Option<PieceView>,
    /// Physical rect or page changes.
    pub moved: bool,
    /// Trimmed size or trim offset changes (pixel edit landed).
    pub resized: bool,
    /// Pivot (source-pixel position) changes.
    pub pivot_changed: bool,
    /// Content hash changes (the painted pixels changed).
    pub content_changed: bool,
}

/// One clip whose frames reference pieces this repack moves,
/// resizes or removes (AC1 "clips afectados").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AffectedClipImpact {
    /// Clip name.
    pub name: String,
    /// The clip's atlas asset reference (verbatim).
    pub atlas: String,
    /// Frame indices whose rect the repack rewrites.
    pub frame_indices: Vec<usize>,
    /// Subset of `frame_indices` pointing at removed pieces:
    /// confirmation refuses while this is non-empty.
    pub removed_frame_indices: Vec<usize>,
}

/// A clip frame whose rect matches no piece of the stored plan
/// (it belongs to another atlas or is already dangling): the
/// repack leaves it untouched and says so instead of dropping it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnmappedFrame {
    /// Clip name.
    pub clip: String,
    /// Frame index inside the clip.
    pub frame_index: usize,
}

/// One traced entity/provenance use of an affected atlas asset,
/// flattened for surfaces (mirrors `crate::reimport::AssetUse`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UseRef {
    /// Scene containing the use.
    pub scene_id: String,
    /// Entity (or scene instance) carrying the reference.
    pub entity_id: String,
    /// Entity display name, when the carrier is an entity.
    pub entity_name: String,
    /// Component type carrying the reference.
    pub component_type_id: String,
    /// JSON field path inside the component values.
    pub field_path: String,
    /// Exact string that matched (asset ID or logical path).
    pub matched_value: String,
}

/// The pure impact report of [`preview_atlas_repack`]: everything
/// an author needs before confirming (AC1), plus the tokens the
/// confirmation re-checks (AC4). Serialized by the CLI/panel
/// surfaces; the skipped fields are the in-process baseline the
/// confirmation guards against.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RepackPreview {
    /// Per-piece before/after impact rows (sorted by piece id).
    pub pieces: Vec<PieceImpact>,
    /// Clips whose frame rects this repack rewrites.
    pub affected_clips: Vec<AffectedClipImpact>,
    /// Clip frames matching no stored-plan piece (left as-is).
    pub unmapped_frames: Vec<UnmappedFrame>,
    /// Traced uses of the affected clips' atlas asset references
    /// (entity components / instances / provenance), via B05.
    pub uses: Vec<UseRef>,
    /// Old→new source correspondences (B05 planner output).
    pub correspondences: Vec<serde_json::Value>,
    /// Fingerprint of the stored sources+options at preview time.
    pub base_fingerprint: String,
    /// Fingerprint of the baseline (stored) plan.
    pub old_fingerprint: String,
    /// Fingerprint of the candidate trial plan.
    pub new_fingerprint: String,
    /// Whether the document already stored a plan (vs. the
    /// baseline being packed on the fly for the preview).
    pub old_stored_plan: bool,
    /// Baseline sheet occupancy (canonical content / sheet area).
    pub old_occupancy: f64,
    /// Candidate sheet occupancy.
    pub new_occupancy: f64,
    /// Baseline sheets (pages) with final sizes.
    pub old_sheets: Vec<AtlasSheet>,
    /// Candidate sheets (pages) with final sizes.
    pub new_sheets: Vec<AtlasSheet>,
    /// Padding ring of the candidate options, px per side.
    pub padding: u32,
    /// CAS token over the clip list at preview time.
    pub clip_revision: String,
    /// The candidate trial plan (published verbatim on confirm).
    pub plan: AtlasPlan,
    /// Candidate that produced this preview (confirm input).
    #[serde(skip)]
    pub request: RepackRequest,
    /// Atlas state observed at preview time (confirm guard).
    #[serde(skip)]
    pub base_state: Option<AtlasStudioState>,
    /// Clip list observed at preview time (divergence naming).
    #[serde(skip)]
    pub base_clips: Vec<AnimationClip>,
}

/// Semantic snapshot of the two document keys a repack rewrites:
/// the persisted atlas studio state (managed source, pivots,
/// pages/plan) and the animation clip list (references). One
/// snapshot pair makes the whole repack a single undoable action
/// (AC3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RepackSnapshot {
    /// Persisted atlas studio state (`None` = absent key).
    pub atlas_studio: Option<AtlasStudioState>,
    /// Animation clips (parsed; the absent key is the empty list).
    pub clips: Vec<AnimationClip>,
}

/// Before/after snapshot pair of one applied repack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RepackTransaction {
    /// Document keys before the repack.
    pub before: RepackSnapshot,
    /// Document keys after the repack.
    pub after: RepackSnapshot,
}

/// Outcome of a confirmed repack: the preview that was applied,
/// the single-action transaction it produced, and the frames
/// deliberately left unmapped.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RepackOutcome {
    /// The preview whose impact was confirmed.
    pub preview: RepackPreview,
    /// Before/after snapshots (one undo/redo step, AC3).
    pub transaction: RepackTransaction,
    /// Clip frames matching no stored-plan piece (untouched).
    pub unmapped_frames: Vec<UnmappedFrame>,
}

type RectKey = (u32, u32, u32, u32);

fn rect_key(rect: &AtlasRect) -> RectKey {
    (rect.x, rect.y, rect.w, rect.h)
}

/// Baseline plan for a preview: the stored plan when present,
/// otherwise the current sources packed on the fly (the stored
/// state is still untouched — preview never writes).
fn baseline_plan(state: &AtlasStudioState) -> Result<(AtlasPlan, bool), RepackError> {
    match &state.plan {
        Some(plan) => Ok((plan.clone(), true)),
        None => pack_atlas(&state.sources, &state.options)
            .map_err(from_atlas_error)
            .map(|plan| (plan, false)),
    }
}

/// Pair old→new piece identities for clip remapping: B05
/// correspondences first (identity+content, then unique
/// content), then same-`StableId` leftovers. A painted pixel
/// changes the content hash under a preserved piece id — the
/// E2-02 main flow — which the B05 planner reports as
/// Removed+Added while its guarded repack already treats a
/// same-id content change as an invalidated-but-preserved
/// placement; clip references follow the *identity*, so the
/// pair must survive. Returns (old id → new id, removed old ids).
fn pair_pieces(
    base_sources: &[AtlasSource],
    new_sources: &[AtlasSource],
    correspondences: &[RepackCorrespondence],
) -> (BTreeMap<String, String>, BTreeSet<String>) {
    let mut pairs: BTreeMap<String, String> = BTreeMap::new();
    let mut removed: BTreeSet<String> = BTreeSet::new();
    for corr in correspondences {
        match (&corr.old_source_id, &corr.new_source_id) {
            (Some(old), Some(new)) => {
                pairs.insert(old.to_string(), new.to_string());
            }
            (Some(old), None) => {
                removed.insert(old.to_string());
            }
            _ => {}
        }
    }
    let new_ids: BTreeSet<String> = new_sources.iter().map(|s| s.id.to_string()).collect();
    let base_ids: BTreeSet<String> = base_sources.iter().map(|s| s.id.to_string()).collect();
    for old_id in base_ids.intersection(&new_ids) {
        if removed.contains(old_id) {
            removed.remove(old_id);
            pairs.insert(old_id.clone(), old_id.clone());
        }
    }
    (pairs, removed)
}

fn correspondence_value(corr: &RepackCorrespondence) -> serde_json::Value {
    serde_json::json!({
        "old_source_id": corr.old_source_id.as_ref().map(|id| id.to_string()),
        "new_source_id": corr.new_source_id.as_ref().map(|id| id.to_string()),
        "kind": match corr.kind {
            CorrespondenceKind::PreservedIdentity => "preserved_identity",
            CorrespondenceKind::RemappedByContent => "remapped_by_content",
            CorrespondenceKind::Added => "added",
            CorrespondenceKind::Removed => "removed",
        },
    })
}

/// Trial-pack `request` against `doc`'s stored atlas and report
/// the full impact without mutating anything (AC1). Fails —
/// still without mutating — on an invalid candidate source
/// (bad trim/pivot/sizes), a piece that exceeds capacity
/// ([`RepackError::TooLarge`], AC4), or an ambiguous content
/// correspondence (B05).
pub fn preview_atlas_repack(
    doc: &SceneDocument,
    request: RepackRequest,
) -> Result<RepackPreview, RepackError> {
    let Some(base_state) = doc.atlas_studio() else {
        return Err(RepackError::NoAtlasStudio);
    };
    if base_state.texture_set.is_some() {
        return Err(RepackError::TextureSetUnsupported);
    }
    for source in &request.sources {
        source.validate().map_err(from_atlas_error)?;
    }
    request.options.validate().map_err(from_atlas_error)?;
    let (old_plan, old_stored_plan) = baseline_plan(&base_state)?;
    let new_plan = pack_atlas(&request.sources, &request.options).map_err(from_atlas_error)?;
    new_plan.validate().map_err(from_atlas_error)?;
    let correspondences = plan_repack_correspondences(&base_state.sources, &request.sources)?;

    let base_by_id: BTreeMap<String, &AtlasSource> = base_state
        .sources
        .iter()
        .map(|s| (s.id.to_string(), s))
        .collect();
    let new_by_id: BTreeMap<String, &AtlasSource> = request
        .sources
        .iter()
        .map(|s| (s.id.to_string(), s))
        .collect();

    let (_pairs, removed_ids) =
        pair_pieces(&base_state.sources, &request.sources, &correspondences);

    // Rows are keyed by stable piece id (the E2-02 flows preserve
    // ids; a content-remapped piece shows as its old row closing
    // plus a new row opening, linked in `correspondences`).
    let mut pieces: Vec<PieceImpact> = Vec::new();
    let mut all_ids: BTreeSet<String> = BTreeSet::new();
    for id in base_by_id.keys() {
        all_ids.insert(id.clone());
    }
    for id in new_by_id.keys() {
        all_ids.insert(id.clone());
    }
    for id in &all_ids {
        let old_source = base_by_id.get(id).copied();
        let new_source = new_by_id.get(id).copied();
        let old_id: Option<StableId> = old_source.map(|s| s.id.clone());
        let new_id: Option<StableId> = new_source.map(|s| s.id.clone());
        let before_frame = old_id.as_ref().and_then(|oid| old_plan.frame_for(oid));
        let after_frame = new_id.as_ref().and_then(|nid| new_plan.frame_for(nid));
        let (moved, resized, pivot_changed, content_changed) = match (old_source, new_source) {
            (Some(old), Some(new)) => {
                let moved = match (before_frame, after_frame) {
                    (Some(b), Some(a)) => {
                        b.atlas_rect != a.atlas_rect || b.atlas_index != a.atlas_index
                    }
                    _ => false,
                };
                let resized = old.trim_size != new.trim_size
                    || old.trim_offset != new.trim_offset
                    || old.source_size != new.source_size;
                let pivot_changed = (old.pivot.x - new.pivot.x).abs() > 1e-6
                    || (old.pivot.y - new.pivot.y).abs() > 1e-6;
                let content_changed = old.content_hash != new.content_hash;
                (moved, resized, pivot_changed, content_changed)
            }
            _ => (false, false, false, false),
        };
        pieces.push(PieceImpact {
            id: id.clone(),
            before: before_frame.map(piece_view),
            after: after_frame.map(piece_view),
            moved,
            resized,
            pivot_changed,
            content_changed,
        });
    }

    // Old canonical rect -> owning old id, for clip frame matching.
    let mut old_rect_owner: BTreeMap<RectKey, String> = BTreeMap::new();
    for frame in old_plan.frames.iter().filter(|f| f.is_canonical()) {
        old_rect_owner.insert(rect_key(&frame.atlas_rect), frame.id.to_string());
    }

    let clips = doc.animation_clips();
    let changing_old_ids: BTreeSet<String> = pieces
        .iter()
        .filter(|p| p.before.is_some() && (p.moved || p.resized || p.after.is_none()))
        .map(|p| p.id.clone())
        .collect();
    let mut affected_clips: Vec<AffectedClipImpact> = Vec::new();
    let mut unmapped_frames: Vec<UnmappedFrame> = Vec::new();
    for clip in &clips {
        let mut frame_indices: Vec<usize> = Vec::new();
        let mut removed_frame_indices: Vec<usize> = Vec::new();
        for (index, rect) in clip.frames.iter().enumerate() {
            match old_rect_owner.get(&rect_key(rect)) {
                Some(owner) => {
                    if removed_ids.contains(owner) {
                        frame_indices.push(index);
                        removed_frame_indices.push(index);
                    } else if changing_old_ids.contains(owner) {
                        frame_indices.push(index);
                    }
                }
                None => unmapped_frames.push(UnmappedFrame {
                    clip: clip.name.clone(),
                    frame_index: index,
                }),
            }
        }
        if !frame_indices.is_empty() {
            affected_clips.push(AffectedClipImpact {
                name: clip.name.clone(),
                atlas: clip.atlas.clone(),
                frame_indices,
                removed_frame_indices,
            });
        }
    }

    let mut uses: Vec<UseRef> = Vec::new();
    let mut needles: BTreeSet<String> = BTreeSet::new();
    for affected in &affected_clips {
        if !affected.atlas.is_empty() {
            needles.insert(affected.atlas.clone());
        }
    }
    for needle in &needles {
        for use_ref in find_asset_uses(std::slice::from_ref(doc), needle) {
            uses.push(UseRef {
                scene_id: use_ref.scene_id,
                entity_id: use_ref.entity_id,
                entity_name: use_ref.entity_name,
                component_type_id: use_ref.component_type_id,
                field_path: use_ref.field_path,
                matched_value: use_ref.matched_value,
            });
        }
    }

    Ok(RepackPreview {
        pieces,
        affected_clips,
        unmapped_frames,
        uses,
        correspondences: correspondences.iter().map(correspondence_value).collect(),
        base_fingerprint: plan_fingerprint(&base_state.options, &base_state.sources),
        old_fingerprint: old_plan.fingerprint.clone(),
        new_fingerprint: new_plan.fingerprint.clone(),
        old_stored_plan,
        old_occupancy: old_plan.occupancy(),
        new_occupancy: new_plan.occupancy(),
        old_sheets: old_plan.sheets.clone(),
        new_sheets: new_plan.sheets.clone(),
        padding: request.options.padding,
        clip_revision: clips_revision(&clips),
        plan: new_plan,
        request,
        base_state: Some(base_state),
        base_clips: clips,
    })
}

fn divergent_clip_names(base: &[AnimationClip], current: &[AnimationClip]) -> Vec<String> {
    let mut names: BTreeSet<String> = BTreeSet::new();
    for clip in base.iter().chain(current.iter()) {
        names.insert(clip.name.clone());
    }
    names
        .into_iter()
        .filter(|name| {
            base.iter().find(|c| &c.name == name) != current.iter().find(|c| &c.name == name)
        })
        .collect()
}

fn restore_snapshot(doc: &mut SceneDocument, snapshot: &RepackSnapshot) {
    doc.set_atlas_studio(snapshot.atlas_studio.clone());
    doc.set_animation_clips(snapshot.clips.clone());
}

/// Undo one confirmed repack as a single action: managed source
/// (including its pivot), pages/plan and clip references revert
/// together (AC3). Idempotent on an already-undone document.
pub fn undo_atlas_repack(doc: &mut SceneDocument, transaction: &RepackTransaction) {
    restore_snapshot(doc, &transaction.before);
}

/// Redo one undone repack as a single action (AC3): the same
/// sources, plan rects and remapped clip references return.
pub fn redo_atlas_repack(doc: &mut SceneDocument, transaction: &RepackTransaction) {
    restore_snapshot(doc, &transaction.after);
}

/// Confirm a preview: re-check both CAS tokens, remap clip
/// frames by piece identity through the B05 correspondences,
/// then publish new sources + plan + remapped clips as one unit
/// (AC1/AC3). Every failure path — clip edited elsewhere (AC4),
/// atlas moved, a clip referencing a removed piece — leaves
/// `doc` untouched; the commit point is the final pair of sets.
pub fn confirm_atlas_repack(
    doc: &mut SceneDocument,
    preview: RepackPreview,
) -> Result<RepackOutcome, RepackError> {
    let Some(base_state) = preview.base_state.clone() else {
        return Err(RepackError::NoAtlasStudio);
    };

    // AC4a: a clip edited by another client between preview and
    // confirmation forces reconciliation — never a blind write.
    let current_clips = doc.animation_clips();
    let actual_revision = clips_revision(&current_clips);
    if actual_revision != preview.clip_revision || current_clips != preview.base_clips {
        return Err(RepackError::ClipConflict {
            expected: preview.clip_revision.clone(),
            actual: actual_revision,
            divergent_clips: divergent_clip_names(&preview.base_clips, &current_clips),
        });
    }

    // The atlas itself must not have moved under the preview.
    let Some(current_state) = doc.atlas_studio() else {
        return Err(RepackError::NoAtlasStudio);
    };
    let actual_fingerprint = plan_fingerprint(&current_state.options, &current_state.sources);
    if actual_fingerprint != preview.base_fingerprint {
        return Err(RepackError::AtlasChanged {
            expected: preview.base_fingerprint.clone(),
            actual: actual_fingerprint,
        });
    }

    let (old_plan, _) = baseline_plan(&base_state)?;

    // Refuse (naming clip + frame + piece) before touching
    // anything when a referenced piece would be removed.
    for affected in &preview.affected_clips {
        if let Some(&frame_index) = affected.removed_frame_indices.first() {
            let source_id = current_clips
                .iter()
                .find(|c| c.name == affected.name)
                .and_then(|c| c.frames.get(frame_index))
                .map(|rect| old_rect_owner_id(&old_plan, rect))
                .unwrap_or_default();
            return Err(RepackError::RemovedPieceInClip {
                clip: affected.name.clone(),
                frame_index,
                source_id,
            });
        }
    }

    let correspondences =
        plan_repack_correspondences(&base_state.sources, &preview.request.sources)?;
    let (pairs, _removed) = pair_pieces(
        &base_state.sources,
        &preview.request.sources,
        &correspondences,
    );
    let mut new_rect_of_old: BTreeMap<RectKey, AtlasRect> = BTreeMap::new();
    for (old_id, new_id) in &pairs {
        let old_stable = StableId::new(old_id.clone());
        let new_stable = StableId::new(new_id.clone());
        let (Some(old_frame), Some(new_frame)) = (
            old_plan.frame_for(&old_stable),
            preview.plan.frame_for(&new_stable),
        ) else {
            continue;
        };
        new_rect_of_old.insert(rect_key(&old_frame.atlas_rect), new_frame.atlas_rect);
    }

    let mut remapped_clips: Vec<AnimationClip> = Vec::with_capacity(current_clips.len());
    for clip in &current_clips {
        let mut next = clip.clone();
        for rect in &mut next.frames {
            if let Some(new_rect) = new_rect_of_old.get(&rect_key(rect)) {
                *rect = *new_rect;
            }
        }
        next.validate()
            .map_err(|reason| RepackError::Atlas(format!("clip '{}': {reason}", next.name)))?;
        remapped_clips.push(next);
    }

    let after_state = AtlasStudioState {
        sources: preview.request.sources.clone(),
        options: preview.request.options.clone(),
        plan: Some(preview.plan.clone()),
        texture_set: base_state.texture_set.clone(),
    };
    after_state.validate().map_err(from_atlas_error)?;
    let transaction = RepackTransaction {
        // snapshot pair (AC3)
        before: RepackSnapshot {
            atlas_studio: Some(base_state),
            clips: preview.base_clips.clone(),
        },
        after: RepackSnapshot {
            atlas_studio: Some(after_state.clone()),
            clips: remapped_clips.clone(),
        },
    };
    // Single commit point: sources/pivots/pages and references.
    doc.set_atlas_studio(Some(after_state));
    doc.set_animation_clips(remapped_clips);
    Ok(RepackOutcome {
        unmapped_frames: preview.unmapped_frames.clone(),
        transaction,
        preview,
    })
}

fn old_rect_owner_id(plan: &AtlasPlan, rect: &AtlasRect) -> String {
    plan.frames
        .iter()
        .find(|f| f.is_canonical() && rect_key(&f.atlas_rect) == rect_key(rect))
        .map(|f| f.id.to_string())
        .unwrap_or_default()
}
