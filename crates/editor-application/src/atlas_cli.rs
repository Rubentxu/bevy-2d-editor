//! `atlas_cli` — batch atlas packing over a directory of PNGs
//! (TASK-220, composable-studio C14).
//!
//! Native-only (the `image` crate stack stays out of the wasm32
//! build, exactly like `scene_cli`): reads every `.png` in an input
//! directory, computes an alpha trim per image (unless disabled),
//! hands the sources to the pure `editor-model` packer, composes
//! each sheet pixel-for-pixel (trim crop → quarter-turn rotation →
//! blit, plus edge-replication extrusion into the padding ring), and
//! writes `plan.json` + `atlas_<index>.png` sheets to the output
//! directory. The plan is the same [`AtlasPlan`] the GUI/Studio
//! surfaces carry; the PNGs are its pixel rendering, so the batch
//! path asserts exact reconstruction (see tests) rather than
//! trusting rects alone.
//!
//! Dependency note: `image` 0.25.10 (MIT OR Apache-2.0, same dual
//! license as this repo) is already in `Cargo.lock` transitively via
//! Bevy's `png` feature and present in the offline registry cache;
//! it is adopted here as a direct native-only dependency with the
//! `png` feature set only (no format sprawl), pinned exactly.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use editor_model::atlas::{
    AtlasError, AtlasPlan, AtlasSheet, AtlasSource, AtlasSourceUpsert, PackAlgorithm, PackOptions,
    RotationPolicy, pack_atlas, select_sprite_frame_source,
};
use editor_model::sprite::{RgbaPixel, sprite_revision};
use serde::{Deserialize, Serialize};
use editor_model::composition::{Pivot, QuarterTurn, Size};
use editor_model::document::Vec2;
use editor_model::ids::StableId;
use editor_model::revision::revision_of_bytes;
use editor_model::sprite_illuminator::{GradientMethod, HeightSource, NormalConvention};
use editor_model::texture_set::{
    BitmapMask, BitmapSetPlan, MapHash, MapKind, SplitCell, SplitSpec, TextureSet, TextureSetError,
    TextureSetLimits, TextureSetPlan, TextureSetSource, VariantSpec, pack_texture_set,
    pack_texture_set_bitmap, split_sources,
};
use image::{DynamicImage, GenericImageView, RgbaImage};

/// Errors from the batch packer. Every variant is a loud failure —
/// a partial pack is never written.
#[derive(Debug, Clone, PartialEq)]
pub enum AtlasCliError {
    /// Input directory missing/unreadable, or holds no PNGs.
    #[allow(dead_code)]
    Io(String),
    /// No `.png` files in the input directory.
    NoImages(PathBuf),
    /// A file is not a decodable PNG image.
    InvalidImage {
        /// Offending file.
        path: PathBuf,
        /// Decoder's explanation.
        message: String,
    },
    /// The pure packer rejected the source set/options.
    Pack(AtlasError),
    /// Sheet composition or output writing failed.
    Compose(String),
    /// Texture-set maps disagree (different frame stems or
    /// mismatched dimensions across maps).
    SetMismatch(String),
    /// The Sprite Illuminator core (TASK-224, C18) rejected the
    /// generation parameters or a generated map.
    Illuminator(String),
    /// The pure texture-set core rejected the set (limits,
    /// variants, nine-slice, masks, splitter spec).
    TextureSet(TextureSetError),
    /// The origin sprite sidecar/frame is missing (removed origin,
    /// TASK-765). Nothing was written.
    OriginMissing {
        /// Origin path that could not be resolved.
        path: PathBuf,
        /// Human-readable cause.
        message: String,
    },
    /// The requested output directory escapes the project root
    /// (TASK-765). Nothing was written or overwritten.
    OutputOutsideProject {
        /// Requested output path.
        path: PathBuf,
        /// Canonical project root it must stay inside.
        project_root: PathBuf,
    },
    /// Sprite sidecar loading/flattening/pixel composition failed
    /// (TASK-765).
    Sprite(String),
}

impl std::fmt::Display for AtlasCliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AtlasCliError::Io(m) => write!(f, "atlas io error: {m}"),
            AtlasCliError::NoImages(d) => write!(f, "no PNG images in {}", d.display()),
            AtlasCliError::InvalidImage { path, message } => {
                write!(f, "invalid image {}: {message}", path.display())
            }
            AtlasCliError::Pack(e) => write!(f, "atlas packing failed: {e}"),
            AtlasCliError::Compose(m) => write!(f, "atlas composition failed: {m}"),
            AtlasCliError::SetMismatch(m) => write!(f, "texture set maps are misaligned: {m}"),
            AtlasCliError::TextureSet(e) => write!(f, "texture set failed: {e}"),
            AtlasCliError::Illuminator(m) => write!(f, "sprite illuminator failed: {m}"),
            AtlasCliError::OriginMissing { path, message } => {
                write!(f, "sprite origin removed ({}): {message}", path.display())
            }
            AtlasCliError::OutputOutsideProject {
                path,
                project_root,
            } => write!(
                f,
                "output {} lies outside project root {}",
                path.display(),
                project_root.display()
            ),
            AtlasCliError::Sprite(m) => write!(f, "sprite origin failed: {m}"),
        }
    }
}

impl std::error::Error for AtlasCliError {}

/// Result of one batch pack: the plan plus the files written.
#[derive(Debug, Clone)]
pub struct AtlasPackOutcome {
    /// The packed plan (also written to `plan_path`).
    pub plan: AtlasPlan,
    /// `plan.json` path inside the output directory.
    pub plan_path: PathBuf,
    /// Sheet PNG paths, in sheet order.
    pub sheet_paths: Vec<PathBuf>,
}

/// Alpha bounding box of an RGBA image: `(x, y, w, h)` of pixels
/// with alpha > 0. `None` for a fully transparent image (callers
/// then keep the full frame — trimming everything was never valid).
pub fn alpha_trim(img: &RgbaImage) -> Option<(u32, u32, u32, u32)> {
    let (w, h) = img.dimensions();
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    let mut any = false;
    for y in 0..h {
        for x in 0..w {
            if img.get_pixel(x, y)[3] > 0 {
                any = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if any {
        Some((min_x, min_y, max_x - min_x + 1, max_y - min_y + 1))
    } else {
        None
    }
}

/// Rotate a trimmed RGBA crop by a quarter turn (pixel-exact inverse
/// of the C01 continuous rotation; `QuarterTurn::rotate` on pixel
/// centers). Only `Cw90` is emitted by the packer, but all four
/// turns compose correctly here.
pub fn rotate_crop(src: &RgbaImage, turn: QuarterTurn) -> RgbaImage {
    let (w, h) = src.dimensions();
    let (rw, rh) = match turn {
        QuarterTurn::None | QuarterTurn::Cw180 => (w, h),
        QuarterTurn::Cw90 | QuarterTurn::Ccw90 => (h, w),
    };
    let mut dst = RgbaImage::new(rw, rh);
    for y in 0..rh {
        for x in 0..rw {
            let sp = match turn {
                QuarterTurn::None => (x, y),
                QuarterTurn::Cw90 => (y, h - 1 - x),
                QuarterTurn::Cw180 => (w - 1 - x, h - 1 - y),
                QuarterTurn::Ccw90 => (w - 1 - y, x),
            };
            dst.put_pixel(x, y, *src.get_pixel(sp.0, sp.1));
        }
    }
    dst
}

/// Pack every PNG in `input_dir` (non-recursive, sorted by file
/// name) into sheets under `output_dir`, writing `plan.json` and
/// `atlas_<index>.png` files. `trim` toggles alpha trimming.
pub fn pack_directory(
    input_dir: &Path,
    output_dir: &Path,
    options: &PackOptions,
    trim: bool,
) -> Result<AtlasPackOutcome, AtlasCliError> {
    options.validate().map_err(AtlasCliError::Pack)?;
    let mut files: Vec<PathBuf> = Vec::new();
    let entries = std::fs::read_dir(input_dir)
        .map_err(|e| AtlasCliError::Io(format!("cannot read {}: {e}", input_dir.display())))?;
    for entry in entries {
        let entry = entry.map_err(|e| AtlasCliError::Io(format!("cannot list {input_dir:?}: {e}")))?;
        let path = entry.path();
        let is_png = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("png"));
        if is_png && path.is_file() {
            files.push(path);
        }
    }
    files.sort();
    if files.is_empty() {
        return Err(AtlasCliError::NoImages(input_dir.to_path_buf()));
    }

    let mut sources: Vec<AtlasSource> = Vec::with_capacity(files.len());
    let mut images: BTreeMap<StableId, RgbaImage> = BTreeMap::new();
    for path in &files {
        let bytes = std::fs::read(path)
            .map_err(|e| AtlasCliError::Io(format!("cannot read {}: {e}", path.display())))?;
        let decoded: DynamicImage = image::load_from_memory(&bytes).map_err(|e| {
            AtlasCliError::InvalidImage {
                path: path.clone(),
                message: e.to_string(),
            }
        })?;
        let (w, h) = decoded.dimensions();
        if w == 0 || h == 0 {
            return Err(AtlasCliError::InvalidImage {
                path: path.clone(),
                message: "zero-sized image".to_string(),
            });
        }
        let rgba = decoded.to_rgba8();
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("frame")
            .to_string();
        let id = StableId::new(stem);
        let (trim_offset, trim_size) = if trim {
            match alpha_trim(&rgba) {
                Some((x, y, tw, th)) => (
                    Vec2::new(x as f32, y as f32),
                    Size::new(tw as f32, th as f32),
                ),
                None => (Vec2::new(0.0, 0.0), Size::new(w as f32, h as f32)),
            }
        } else {
            (Vec2::new(0.0, 0.0), Size::new(w as f32, h as f32))
        };
        let content_hash = revision_of_bytes(&bytes);
        sources.push(AtlasSource {
            id: id.clone(),
            source_size: Size::new(w as f32, h as f32),
            trim_offset,
            trim_size,
            pivot: Pivot::new(0.5, 0.5),
            content_hash,
            provenance: None,
        });
        images.insert(id, rgba);
    }

    let plan = pack_atlas(&sources, options).map_err(AtlasCliError::Pack)?;
    plan.validate().map_err(AtlasCliError::Pack)?;

    std::fs::create_dir_all(output_dir)
        .map_err(|e| AtlasCliError::Compose(format!("cannot create {}: {e}", output_dir.display())))?;
    let mut sheet_paths = Vec::with_capacity(plan.sheets.len());
    for sheet in &plan.sheets {
        let composed = compose_sheet(&plan, sheet, &images)?;
        let path = output_dir.join(format!("atlas_{}.png", sheet.index));
        composed
            .save(&path)
            .map_err(|e| AtlasCliError::Compose(format!("cannot write {}: {e}", path.display())))?;
        sheet_paths.push(path);
    }
    let plan_path = output_dir.join("plan.json");
    let plan_json = serde_json::to_string_pretty(&plan)
        .map_err(|e| AtlasCliError::Compose(format!("plan serialization failed: {e}")))?;
    std::fs::write(&plan_path, plan_json)
        .map_err(|e| AtlasCliError::Compose(format!("cannot write {}: {e}", plan_path.display())))?;
    Ok(AtlasPackOutcome {
        plan,
        plan_path,
        sheet_paths,
    })
}

/// Compose one sheet: blit every canonical frame (trim crop,
/// rotated), then extrude each frame's edges into its padding ring
/// by `extrude_px` (edge replication; pixels inside any frame rect
/// are never overwritten).
pub fn compose_sheet(
    plan: &AtlasPlan,
    sheet: &editor_model::atlas::AtlasSheet,
    images: &BTreeMap<StableId, RgbaImage>,
) -> Result<RgbaImage, AtlasCliError> {
    let mut canvas = RgbaImage::new(sheet.width, sheet.height);
    let canonical: Vec<_> = plan
        .frames
        .iter()
        .filter(|f| f.is_canonical() && f.atlas_index == sheet.index)
        .collect();
    let mut rotated_frames: Vec<(&editor_model::atlas::PackedFrame, RgbaImage)> = Vec::new();
    for frame in &canonical {
        let src = images.get(&frame.id).ok_or_else(|| {
            AtlasCliError::Compose(format!("missing source image for {}", frame.id))
        })?;
        let (tw, th) = (frame.trim_size.w as u32, frame.trim_size.h as u32);
        let (ox, oy) = (frame.trim_offset.x as u32, frame.trim_offset.y as u32);
        let crop = image::imageops::crop_imm(src, ox, oy, tw, th).to_image();
        let rotated = rotate_crop(&crop, frame.rotation);
        if rotated.dimensions() != (frame.atlas_rect.w, frame.atlas_rect.h) {
            return Err(AtlasCliError::Compose(format!(
                "frame {} rotated size mismatch",
                frame.id
            )));
        }
        image::imageops::overlay(
            &mut canvas,
            &rotated,
            frame.atlas_rect.x as i64,
            frame.atlas_rect.y as i64,
        );
        rotated_frames.push((frame, rotated));
    }
    let extrude = sheet.extrude_px;
    if extrude > 0 {
        let in_any_frame = |sx: u32, sy: u32| {
            canonical.iter().any(|f| {
                let r = f.atlas_rect;
                sx >= r.x && sx < r.x + r.w && sy >= r.y && sy < r.y + r.h
            })
        };
        for (frame, rotated) in &rotated_frames {
            let r = frame.atlas_rect;
            let (rw, rh) = rotated.dimensions();
            let x0 = r.x.saturating_sub(extrude);
            let y0 = r.y.saturating_sub(extrude);
            let x1 = (r.x + rw + extrude).min(sheet.width);
            let y1 = (r.y + rh + extrude).min(sheet.height);
            for sy in y0..y1 {
                for sx in x0..x1 {
                    if in_any_frame(sx, sy) {
                        continue;
                    }
                    let lx = (sx as i64 - r.x as i64).clamp(0, rw as i64 - 1) as u32;
                    let ly = (sy as i64 - r.y as i64).clamp(0, rh as i64 - 1) as u32;
                    let px = *rotated.get_pixel(lx, ly);
                    canvas.put_pixel(sx, sy, px);
                }
            }
        }
    }
    Ok(canvas)
}

// ─────────────────────────────────────────────────────────────────────────
// Texture-set batch packing (TASK-221, C15)
// ─────────────────────────────────────────────────────────────────────────

/// Which plan a texture-set pack produced: the shared rect plan
/// (MaxRects/Grid/rect-bitmap) or the mask-aware bitmap plan.
#[derive(Debug, Clone)]
pub enum TextureSetPackPlanKind {
    /// One shared `AtlasPlan` for every map (rect algorithms).
    Rect(TextureSetPlan),
    /// Mask-aware bitmap placements (interlocked rects possible).
    Bitmap(BitmapSetPlan),
}

impl TextureSetPackPlanKind {
    /// Frame count of the produced plan (expanded frames).
    pub fn frame_count(&self) -> usize {
        match self {
            TextureSetPackPlanKind::Rect(p) => p.plan.frames.len(),
            TextureSetPackPlanKind::Bitmap(p) => p.placements.len(),
        }
    }

    /// Sheet records of the produced plan.
    pub fn sheets(&self) -> &[AtlasSheet] {
        match self {
            TextureSetPackPlanKind::Rect(p) => &p.plan.sheets,
            TextureSetPackPlanKind::Bitmap(p) => &p.sheets,
        }
    }

    /// `"rect"` or `"bitmap"` (envelope/diagnostic slug).
    pub fn slug(&self) -> &'static str {
        match self {
            TextureSetPackPlanKind::Rect(_) => "rect",
            TextureSetPackPlanKind::Bitmap(_) => "bitmap",
        }
    }
}

/// Result of one texture-set batch pack.
#[derive(Debug, Clone)]
pub struct TextureSetPackOutcome {
    /// The produced plan (also written to `plan_path`).
    pub plan: TextureSetPackPlanKind,
    /// `plan.json` path inside the output directory.
    pub plan_path: PathBuf,
    /// Sheet PNG paths per map slug dir, in sheet order.
    pub sheet_paths: BTreeMap<MapKind, Vec<PathBuf>>,
}

fn decode_png(path: &Path) -> Result<(RgbaImage, Vec<u8>), AtlasCliError> {
    let bytes = std::fs::read(path)
        .map_err(|e| AtlasCliError::Io(format!("cannot read {}: {e}", path.display())))?;
    let decoded: DynamicImage =
        image::load_from_memory(&bytes).map_err(|e| AtlasCliError::InvalidImage {
            path: path.to_path_buf(),
            message: e.to_string(),
        })?;
    let (w, h) = decoded.dimensions();
    if w == 0 || h == 0 {
        return Err(AtlasCliError::InvalidImage {
            path: path.to_path_buf(),
            message: "zero-sized image".to_string(),
        });
    }
    Ok((decoded.to_rgba8(), bytes))
}

fn list_pngs(dir: &Path) -> Result<BTreeMap<String, PathBuf>, AtlasCliError> {
    let mut out: BTreeMap<String, PathBuf> = BTreeMap::new();
    let entries = std::fs::read_dir(dir)
        .map_err(|e| AtlasCliError::Io(format!("cannot read {}: {e}", dir.display())))?;
    for entry in entries {
        let entry = entry.map_err(|e| AtlasCliError::Io(format!("cannot list {dir:?}: {e}")))?;
        let path = entry.path();
        let is_png = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("png"));
        if is_png && path.is_file() {
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("frame")
                .to_string();
            out.insert(stem, path);
        }
    }
    Ok(out)
}

/// Trim-alpha authority for a set: the color map when declared,
/// otherwise the first declared map in canonical order.
fn authority_map(maps: &[MapKind]) -> MapKind {
    for kind in [MapKind::Color, MapKind::Normal, MapKind::Emissive] {
        if maps.contains(&kind) {
            return kind;
        }
    }
    maps.first().cloned().unwrap_or(MapKind::Color)
}

fn scale_rgba(img: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    if img.dimensions() == (w, h) {
        img.clone()
    } else {
        image::imageops::resize(img, w, h, image::imageops::FilterType::Nearest)
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    revision_of_bytes(bytes)
}

/// Compose one bitmap sheet: blit only opaque-mask pixels of every
/// canonical placement (per map the same mask authority applies, so
/// interlocked transparent regions never overwrite neighbours).
/// Extrusion is not applied in bitmap mode (the dilated occupancy
/// already reserves the padding ring; callers must not request it).
pub fn compose_sheet_masked(
    plan: &BitmapSetPlan,
    sheet: &AtlasSheet,
    images: &BTreeMap<StableId, RgbaImage>,
    masks: &BTreeMap<StableId, BitmapMask>,
) -> Result<RgbaImage, AtlasCliError> {
    let mut canvas = RgbaImage::new(sheet.width, sheet.height);
    for p in plan
        .placements
        .iter()
        .filter(|p| p.is_canonical() && p.sheet_index == sheet.index)
    {
        let src = images
            .get(&p.id)
            .ok_or_else(|| AtlasCliError::Compose(format!("missing source image for {}", p.id)))?;
        let mask = masks
            .get(&p.id)
            .ok_or_else(|| AtlasCliError::Compose(format!("missing bitmap mask for {}", p.id)))?;
        let (tw, th) = (p.trim_size.w as u32, p.trim_size.h as u32);
        let (ox, oy) = (p.trim_offset.x as u32, p.trim_offset.y as u32);
        let crop = image::imageops::crop_imm(src, ox, oy, tw, th).to_image();
        let rotated = rotate_crop(&crop, p.rotation);
        let rmask = mask.rotated(p.rotation);
        if rotated.dimensions() != (p.w, p.h) || (rmask.w, rmask.h) != (p.w, p.h) {
            return Err(AtlasCliError::Compose(format!(
                "placement {} rotated size mismatch",
                p.id
            )));
        }
        for y in 0..p.h {
            for x in 0..p.w {
                if rmask.opaque[(y * p.w + x) as usize] {
                    canvas.put_pixel(p.x + x, p.y + y, *rotated.get_pixel(x, y));
                }
            }
        }
    }
    Ok(canvas)
}

/// Pack an associated texture set: one directory of PNGs per map
/// (`map_dirs`, in declared map order), every directory holding the
/// same frame stems at the same dimensions. Trim is computed from
/// the authority map's alpha (color when declared) and shared by
/// all maps; the set is packed ONCE under its fixed options and
/// composed into one sheet set per map under `<output>/<map-slug>/`,
/// with `plan.json` at the output root. Declared variants are
/// generated by nearest-neighbour scaling of each map image.
/// `options.algorithm == BitmapOccupancy` selects mask-aware bitmap
/// packing (extrusion must be 0 there); any other algorithm uses
/// the shared rect plan via C14's `compose_sheet`.
pub fn pack_texture_set_directory(
    map_dirs: &[(MapKind, PathBuf)],
    output_dir: &Path,
    name: &str,
    options: &PackOptions,
    limits: &TextureSetLimits,
    variants: &[VariantSpec],
    trim: bool,
) -> Result<TextureSetPackOutcome, AtlasCliError> {
    options.validate().map_err(AtlasCliError::Pack)?;
    if map_dirs.is_empty() {
        return Err(AtlasCliError::SetMismatch(
            "no map directories given".to_string(),
        ));
    }
    let maps: Vec<MapKind> = map_dirs.iter().map(|(k, _)| k.clone()).collect();
    // Per-map stem listings; stem sets must be identical.
    let mut listings: Vec<(MapKind, BTreeMap<String, PathBuf>)> = Vec::new();
    for (kind, dir) in map_dirs {
        let listing = list_pngs(dir)?;
        if listing.is_empty() {
            return Err(AtlasCliError::NoImages(dir.clone()));
        }
        listings.push((kind.clone(), listing));
    }
    let reference = &listings[0].1;
    for (kind, listing) in &listings[1..] {
        let missing: Vec<&String> = reference
            .keys()
            .filter(|s| !listing.contains_key(*s))
            .collect();
        let extra: Vec<&String> = listing
            .keys()
            .filter(|s| !reference.contains_key(*s))
            .collect();
        if !missing.is_empty() || !extra.is_empty() {
            return Err(AtlasCliError::SetMismatch(format!(
                "map {} stems differ from map {}: missing {missing:?}, extra {extra:?}",
                kind.slug(),
                listings[0].0.slug()
            )));
        }
    }
    let authority = authority_map(&maps);
    // Decode every map image and build the logical sources.
    let mut stems: Vec<String> = reference.keys().cloned().collect();
    stems.sort();
    let mut logical_sources: Vec<TextureSetSource> = Vec::with_capacity(stems.len());
    let mut base_images: BTreeMap<MapKind, BTreeMap<StableId, RgbaImage>> = BTreeMap::new();
    for (kind, _) in map_dirs {
        base_images.insert(kind.clone(), BTreeMap::new());
    }
    for stem in &stems {
        let id = StableId::new(stem.clone());
        let mut dims: Option<(u32, u32)> = None;
        let mut map_hashes: Vec<MapHash> = Vec::with_capacity(maps.len());
        let mut authority_img: Option<RgbaImage> = None;
        for (kind, listing) in &listings {
            let path = &listing[stem];
            let (rgba, bytes) = decode_png(path)?;
            let d = rgba.dimensions();
            match dims {
                None => dims = Some(d),
                Some(prev) if prev != d => {
                    return Err(AtlasCliError::SetMismatch(format!(
                        "frame {stem}: map {} is {}x{} but map {} is {}x{} \
                         (associated maps must share dimensions per frame)",
                        listings[0].0.slug(),
                        prev.0,
                        prev.1,
                        kind.slug(),
                        d.0,
                        d.1
                    )));
                }
                _ => {}
            }
            if *kind == authority {
                authority_img = Some(rgba.clone());
            }
            map_hashes.push(MapHash {
                map: kind.clone(),
                hash: sha256_hex(&bytes),
            });
            base_images
                .get_mut(kind)
                .expect("map slot")
                .insert(id.clone(), rgba);
        }
        let (w, h) = dims.expect("non-empty listings");
        let auth = authority_img.expect("authority map decoded");
        let (trim_offset, trim_size) = if trim {
            match alpha_trim(&auth) {
                Some((x, y, tw, th)) => (
                    Vec2::new(x as f32, y as f32),
                    Size::new(tw as f32, th as f32),
                ),
                None => (Vec2::new(0.0, 0.0), Size::new(w as f32, h as f32)),
            }
        } else {
            (Vec2::new(0.0, 0.0), Size::new(w as f32, h as f32))
        };
        logical_sources.push(TextureSetSource {
            id: id.clone(),
            source_size: Size::new(w as f32, h as f32),
            trim_offset,
            trim_size,
            pivot: Pivot::new(0.5, 0.5),
            nine_slice: None,
            map_hashes,
        });
    }
    let set = TextureSet {
        name: name.to_string(),
        maps: maps.clone(),
        sources: logical_sources,
        options: options.clone(),
        variants: variants.to_vec(),
        limits: *limits,
    };
    // Limits/variants/hashes validated before any pixel work.
    set.validate().map_err(AtlasCliError::TextureSet)?;
    // Expanded (variant-scaled) images per map.
    let expanded = set.expanded_frames();
    let mut images_by_map: BTreeMap<MapKind, BTreeMap<StableId, RgbaImage>> = BTreeMap::new();
    for (kind, _) in map_dirs {
        let mut per_frame: BTreeMap<StableId, RgbaImage> = BTreeMap::new();
        for frame in &expanded {
            let base_img = &base_images[kind][&frame.logical_id];
            let scaled = scale_rgba(
                base_img,
                frame.source.source_size.w as u32,
                frame.source.source_size.h as u32,
            );
            per_frame.insert(frame.source.id.clone(), scaled);
        }
        images_by_map.insert(kind.clone(), per_frame);
    }
    let bitmap_mode = options.algorithm == PackAlgorithm::BitmapOccupancy;
    if bitmap_mode && options.extrude > 0 {
        return Err(AtlasCliError::Compose(
            "bitmap occupancy composition does not extrude (padding ring is reserved by dilation); set --extrude 0"
                .to_string(),
        ));
    }
    // Masks from the authority map's expanded images (alpha > 0 of
    // the trimmed crop), keyed by expanded frame id.
    let masks: BTreeMap<StableId, BitmapMask> = if bitmap_mode {
        let mut out: BTreeMap<StableId, BitmapMask> = BTreeMap::new();
        for frame in &expanded {
            let img = &images_by_map[&authority][&frame.source.id];
            let (tw, th) = (
                frame.source.trim_size.w as u32,
                frame.source.trim_size.h as u32,
            );
            let (ox, oy) = (
                frame.source.trim_offset.x as u32,
                frame.source.trim_offset.y as u32,
            );
            let crop = image::imageops::crop_imm(img, ox, oy, tw, th).to_image();
            let mut opaque = Vec::with_capacity((tw * th) as usize);
            for y in 0..th {
                for x in 0..tw {
                    opaque.push(crop.get_pixel(x, y)[3] > 0);
                }
            }
            let mask = BitmapMask::new(tw, th, opaque).map_err(AtlasCliError::TextureSet)?;
            out.insert(frame.source.id.clone(), mask);
        }
        out
    } else {
        BTreeMap::new()
    };
    let (kind_plan, plan_json) = if bitmap_mode {
        let plan = pack_texture_set_bitmap(&set, &masks).map_err(AtlasCliError::TextureSet)?;
        let json = serde_json::to_string_pretty(&plan)
            .map_err(|e| AtlasCliError::Compose(format!("plan serialization failed: {e}")))?;
        (TextureSetPackPlanKind::Bitmap(plan), json)
    } else {
        let packed = pack_texture_set(&set).map_err(AtlasCliError::TextureSet)?;
        let json = serde_json::to_string_pretty(&packed)
            .map_err(|e| AtlasCliError::Compose(format!("plan serialization failed: {e}")))?;
        (TextureSetPackPlanKind::Rect(packed), json)
    };
    // Compose every sheet of every map in memory BEFORE writing
    // anything (TASK-766): a failure at any earlier stage — stems,
    // dimensions, limits, packing or composition — leaves the
    // previous delivery in `output_dir` byte-identical. `plan.json`
    // is written last, as the marker of a complete delivery.
    let mut composed_sheets: Vec<(MapKind, Vec<(PathBuf, RgbaImage)>)> = Vec::new();
    for (kind, _) in map_dirs {
        let map_dir = output_dir.join(kind.slug());
        let mut per_map: Vec<(PathBuf, RgbaImage)> = Vec::with_capacity(kind_plan.sheets().len());
        for sheet in kind_plan.sheets() {
            let composed = match &kind_plan {
                TextureSetPackPlanKind::Rect(packed) => {
                    compose_sheet(&packed.plan, sheet, &images_by_map[kind])?
                }
                TextureSetPackPlanKind::Bitmap(plan) => {
                    compose_sheet_masked(plan, sheet, &images_by_map[kind], &masks)?
                }
            };
            let path = map_dir.join(format!("atlas_{}.png", sheet.index));
            per_map.push((path, composed));
        }
        composed_sheets.push((kind.clone(), per_map));
    }
    std::fs::create_dir_all(output_dir).map_err(|e| {
        AtlasCliError::Compose(format!("cannot create {}: {e}", output_dir.display()))
    })?;
    let mut sheet_paths: BTreeMap<MapKind, Vec<PathBuf>> = BTreeMap::new();
    for (kind, per_map) in &composed_sheets {
        let map_dir = output_dir.join(kind.slug());
        std::fs::create_dir_all(&map_dir).map_err(|e| {
            AtlasCliError::Compose(format!("cannot create {}: {e}", map_dir.display()))
        })?;
        let mut paths = Vec::with_capacity(per_map.len());
        for (path, composed) in per_map {
            composed.save(path).map_err(|e| {
                AtlasCliError::Compose(format!("cannot write {}: {e}", path.display()))
            })?;
            paths.push(path.clone());
        }
        sheet_paths.insert(kind.clone(), paths);
    }
    let plan_path = output_dir.join("plan.json");
    std::fs::write(&plan_path, plan_json).map_err(|e| {
        AtlasCliError::Compose(format!("cannot write {}: {e}", plan_path.display()))
    })?;
    Ok(TextureSetPackOutcome {
        plan: kind_plan,
        plan_path,
        sheet_paths,
    })
}

/// One splitter output file (cell geometry + written PNG path).
#[derive(Debug, Clone)]
pub struct SplitOutcome {
    /// The cell that was cut (id, row/col, source-image rect).
    pub cell: SplitCell,
    /// Written cell PNG path (`<id>.png` in the output directory).
    pub path: PathBuf,
}

/// Split one PNG into cell PNGs per the pure splitter spec
/// (row-major order, stable `<base>_<row>_<col>` ids). Cells are
/// full crops (no trim), so recomposing them at their rects
/// reproduces the source image pixel-exactly. `base` defaults to
/// the input file stem.
pub fn split_image_file(
    input: &Path,
    output_dir: &Path,
    spec: &SplitSpec,
    base: Option<&str>,
) -> Result<Vec<SplitOutcome>, AtlasCliError> {
    let (img, _) = decode_png(input)?;
    let (w, h) = img.dimensions();
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("sheet")
        .to_string();
    let base = base.unwrap_or(&stem);
    let cells = split_sources(base, w, h, spec).map_err(AtlasCliError::TextureSet)?;
    std::fs::create_dir_all(output_dir).map_err(|e| {
        AtlasCliError::Compose(format!("cannot create {}: {e}", output_dir.display()))
    })?;
    let mut out = Vec::with_capacity(cells.len());
    for cell in &cells {
        let crop =
            image::imageops::crop_imm(&img, cell.rect.x, cell.rect.y, cell.rect.w, cell.rect.h)
                .to_image();
        let path = output_dir.join(format!("{}.png", cell.id));
        crop.save(&path)
            .map_err(|e| AtlasCliError::Compose(format!("cannot write {}: {e}", path.display())))?;
        out.push(SplitOutcome {
            cell: cell.clone(),
            path,
        });
    }
    Ok(out)
}

// ─────────────────────────────────────────────────────────────────────────
// Sprite Illuminator batch generation (TASK-224, C18)
// ─────────────────────────────────────────────────────────────────────────

/// Generation parameters of an illuminator batch pack: how colour
/// pixels seed heights, and how heights become the normal map.
#[derive(Debug, Clone, PartialEq)]
pub struct IlluminatorBatchOptions {
    /// Height→normal conversion (strength, gradient, convention).
    pub normal: editor_model::sprite_illuminator::NormalParams,
    /// Colour→height seeding rule.
    pub height_source: editor_model::sprite_illuminator::HeightSource,
    /// Tile mode stamped on the derived height fields (wrap-aware
    /// gradients along the seams).
    pub tile: bool,
}

impl Default for IlluminatorBatchOptions {
    fn default() -> Self {
        Self {
            normal: editor_model::sprite_illuminator::NormalParams::default(),
            height_source: editor_model::sprite_illuminator::HeightSource::LuminanceTimesAlpha,
            tile: false,
        }
    }
}

/// Result of one illuminator batch pack: the ONE shared C15 plan
/// driving color / normal / emissive sheets.
#[derive(Debug, Clone)]
pub struct IlluminatedPackOutcome {
    /// Shared texture-set plan (also written to `plan_path`).
    pub plan: TextureSetPlan,
    /// `plan.json` path inside the output directory.
    pub plan_path: PathBuf,
    /// Sheet PNG paths per map kind, in sheet order.
    pub sheet_paths: BTreeMap<MapKind, Vec<PathBuf>>,
}

fn rgba_image_from_map(
    map: &editor_model::sprite_illuminator::RgbaMap,
) -> Result<RgbaImage, AtlasCliError> {
    // The typed export is the identity relabel: it can only fail if
    // the map was somehow built cross-kind (impossible via `new`).
    let exported = map
        .export_as(map.kind.clone())
        .map_err(|e| AtlasCliError::Illuminator(e.to_string()))?;
    assert_eq!(exported.space, editor_model::sprite_illuminator::MapSpace::for_kind(&map.kind));
    RgbaImage::from_raw(map.width, map.height, map.pixels.iter().flatten().copied().collect())
        .ok_or_else(|| AtlasCliError::Illuminator("RGBA buffer size mismatch".to_string()))
}

/// Generate aligned normal (and optionally validated emissive)
/// maps from a colour directory and pack the set with the shared
/// C15 distribution: every frame's heights are derived from its
/// colour pixels (declared seeding rule), converted once, staged
/// as PNGs, and packed through [`pack_texture_set_directory`] —
/// so rects (trim + rotation included) are identical per frame id
/// in all three maps by construction. When `emissive_dir` is
/// `None`, a black emissive map is generated per frame; when given,
/// its stems/dimensions must match the colour directory exactly
/// (loud `SetMismatch` otherwise). Rect algorithms only: bitmap
/// occupancy over generated maps is declared NOT_RUN here.
pub fn pack_illuminated_set_directory(
    color_dir: &Path,
    emissive_dir: Option<&Path>,
    output_dir: &Path,
    name: &str,
    options: &PackOptions,
    limits: &TextureSetLimits,
    variants: &[VariantSpec],
    trim: bool,
    batch: &IlluminatorBatchOptions,
) -> Result<IlluminatedPackOutcome, AtlasCliError> {
    options.validate().map_err(AtlasCliError::Pack)?;
    batch
        .normal
        .validate()
        .map_err(|e| AtlasCliError::Illuminator(e.to_string()))?;
    if options.algorithm == PackAlgorithm::BitmapOccupancy {
        return Err(AtlasCliError::Illuminator(
            "illuminator batch generation requires a rect packing algorithm (bitmap occupancy over generated maps is NOT_RUN)"
                .to_string(),
        ));
    }
    std::fs::create_dir_all(output_dir).map_err(|e| {
        AtlasCliError::Compose(format!("cannot create {}: {e}", output_dir.display()))
    })?;
    let staging = output_dir.join(".illuminator-staging");
    let result = pack_illuminated_inner(
        color_dir, emissive_dir, output_dir, name, options, limits, variants, trim, batch,
        &staging,
    );
    let _ = std::fs::remove_dir_all(&staging);
    result
}

#[allow(clippy::too_many_arguments)]
fn pack_illuminated_inner(
    color_dir: &Path,
    emissive_dir: Option<&Path>,
    output_dir: &Path,
    name: &str,
    options: &PackOptions,
    limits: &TextureSetLimits,
    variants: &[VariantSpec],
    trim: bool,
    batch: &IlluminatorBatchOptions,
    staging: &Path,
) -> Result<IlluminatedPackOutcome, AtlasCliError> {
    use editor_model::sprite_illuminator::generate_illuminated_maps;
    let listing = list_pngs(color_dir)?;
    if listing.is_empty() {
        return Err(AtlasCliError::NoImages(color_dir.to_path_buf()));
    }
    let normal_dir = staging.join("normal");
    let staging_emissive = staging.join("emissive");
    std::fs::create_dir_all(&normal_dir).map_err(|e| {
        AtlasCliError::Compose(format!("cannot create {}: {e}", normal_dir.display()))
    })?;
    if emissive_dir.is_none() {
        std::fs::create_dir_all(&staging_emissive).map_err(|e| {
            AtlasCliError::Compose(format!("cannot create {}: {e}", staging_emissive.display()))
        })?;
    }
    let mut stems: Vec<String> = listing.keys().cloned().collect();
    stems.sort();
    for stem in &stems {
        let (color_img, _bytes) = decode_png(&listing[stem])?;
        let (w, h) = color_img.dimensions();
        let px: Vec<[u8; 4]> = color_img.pixels().map(|p| p.0).collect();
        // TASK-774: the ONE generation service, shared with the
        // in-editor illuminated view — same pixels + parameters
        // produce byte-identical maps on both surfaces.
        let generated = generate_illuminated_maps(
            &px,
            w,
            h,
            &batch.normal,
            batch.height_source,
            batch.tile,
        )
        .map_err(|e| AtlasCliError::Illuminator(e.to_string()))?;
        let normal_img = rgba_image_from_map(&generated.normal)?;
        normal_img.save(normal_dir.join(format!("{stem}.png"))).map_err(|e| {
            AtlasCliError::Compose(format!("cannot write generated normal for {stem}: {e}"))
        })?;
        match emissive_dir {
            None => {
                let emissive_img = rgba_image_from_map(&generated.emissive)?;
                emissive_img
                    .save(staging_emissive.join(format!("{stem}.png")))
                    .map_err(|e| {
                        AtlasCliError::Compose(format!(
                            "cannot write generated emissive for {stem}: {e}"
                        ))
                    })?;
            }
            Some(dir) => {
                let path = dir.join(format!("{stem}.png"));
                if !path.is_file() {
                    return Err(AtlasCliError::SetMismatch(format!(
                        "emissive map missing frame {stem} (expected {})",
                        path.display()
                    )));
                }
                let (emissive_img, _) = decode_png(&path)?;
                if emissive_img.dimensions() != (w, h) {
                    return Err(AtlasCliError::SetMismatch(format!(
                        "frame {stem} emissive map is {:?} but color map is {:?}",
                        emissive_img.dimensions(),
                        (w, h)
                    )));
                }
            }
        }
    }
    let emissive_root = emissive_dir.map(Path::to_path_buf).unwrap_or(staging_emissive.clone());
    let map_dirs: Vec<(MapKind, PathBuf)> = vec![
        (MapKind::Color, color_dir.to_path_buf()),
        (MapKind::Normal, normal_dir),
        (MapKind::Emissive, emissive_root),
    ];
    let outcome = pack_texture_set_directory(&map_dirs, output_dir, name, options, limits, variants, trim)?;
    match outcome.plan {
        TextureSetPackPlanKind::Rect(plan) => Ok(IlluminatedPackOutcome {
            plan,
            plan_path: outcome.plan_path,
            sheet_paths: outcome.sheet_paths,
        }),
        TextureSetPackPlanKind::Bitmap(_) => Err(AtlasCliError::Illuminator(
            "unexpected bitmap plan from rect-addressed illuminator batch".to_string(),
        )),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// CLI argument decoding (extracted from `scene_cli` — TASK-394)
//
// The `scene_cli` atlas/sprite handlers previously decoded every
// flag slug, discovered texture-set map directories, and resolved
// split specs inline (the algorithm/rotation/variant decoders were
// copy-pasted across arms). That decoding now lives beside the
// packers it feeds; error strings are preserved verbatim (the
// handlers map them onto `invalid_input`, exit 5).
// ─────────────────────────────────────────────────────────────────────────

/// Decode `--algorithm`: `maxrects` (default), `grid`, and — only
/// where `allow_bitmap` — `bitmap` (mask-aware occupancy; the
/// illuminator batch is rect-addressed and refuses it).
pub fn parse_pack_algorithm(
    raw: Option<&str>,
    allow_bitmap: bool,
) -> Result<PackAlgorithm, String> {
    match raw {
        None | Some("maxrects") => Ok(PackAlgorithm::MaxRects),
        Some("grid") => Ok(PackAlgorithm::Grid),
        Some("bitmap") if allow_bitmap => Ok(PackAlgorithm::BitmapOccupancy),
        Some(other) => Err(if allow_bitmap {
            format!("--algorithm must be maxrects, grid or bitmap, got {other:?}")
        } else {
            format!("--algorithm must be maxrects or grid, got {other:?}")
        }),
    }
}

/// Decode `--rotation`: `only_if_needed` (default), `try_both`
/// or `never`.
pub fn parse_rotation_policy(raw: Option<&str>) -> Result<RotationPolicy, String> {
    match raw {
        None | Some("only_if_needed") => Ok(RotationPolicy::OnlyIfNeeded),
        Some("try_both") => Ok(RotationPolicy::TryBoth),
        Some("never") => Ok(RotationPolicy::Never),
        Some(other) => Err(format!(
            "--rotation must be only_if_needed, try_both or never, got {other:?}"
        )),
    }
}

/// Assemble [`PackOptions`] from the shared pack flags; unset
/// flags keep the core defaults.
#[allow(clippy::too_many_arguments)]
pub fn pack_options(
    algorithm: PackAlgorithm,
    rotation: RotationPolicy,
    power_of_two: bool,
    max_width: Option<u32>,
    max_height: Option<u32>,
    padding: Option<u32>,
    extrude: Option<u32>,
) -> PackOptions {
    let mut options = PackOptions {
        algorithm,
        rotation,
        power_of_two,
        ..PackOptions::default()
    };
    if let Some(v) = max_width {
        options.max_width = v;
    }
    if let Some(v) = max_height {
        options.max_height = v;
    }
    if let Some(v) = padding {
        options.padding = v;
    }
    if let Some(v) = extrude {
        options.extrude = v;
    }
    options
}

/// Decode repeatable `--variant <name>:<scale>` entries.
pub fn parse_variant_specs(entries: &[String]) -> Result<Vec<VariantSpec>, String> {
    let mut variant_specs: Vec<VariantSpec> = Vec::new();
    for entry in entries {
        let (vname, scale) = entry
            .split_once(':')
            .ok_or_else(|| format!("--variant must be <name>:<scale>, got {entry:?}"))?;
        let scale: f32 = scale
            .parse()
            .map_err(|_| format!("--variant scale must be a number, got {entry:?}"))?;
        variant_specs.push(VariantSpec::new(vname.to_string(), scale));
    }
    Ok(variant_specs)
}

/// Decode repeatable `--map <slug>=<path>` entries.
pub fn parse_map_args(entries: &[String]) -> Result<Vec<(MapKind, PathBuf)>, String> {
    let mut map_dirs: Vec<(MapKind, PathBuf)> = Vec::new();
    for entry in entries {
        let (slug, path) = entry
            .split_once('=')
            .ok_or_else(|| format!("--map must be <slug>=<path>, got {entry:?}"))?;
        let kind = MapKind::from_slug(slug).ok_or_else(|| format!("unknown map slug {slug:?}"))?;
        map_dirs.push((kind, PathBuf::from(path)));
    }
    Ok(map_dirs)
}

/// Discover the map directories under a texture-set root: one
/// subdirectory per map slug (`color/`, `normal/`, `emissive/`,
/// `custom_<name>/`), ordered color < normal < emissive <
/// custom(name). A root with no map directory is an error.
pub fn discover_map_dirs(root: &Path) -> Result<Vec<(MapKind, PathBuf)>, String> {
    let rank = |kind: &MapKind| match kind {
        MapKind::Color => (0u8, String::new()),
        MapKind::Normal => (1, String::new()),
        MapKind::Emissive => (2, String::new()),
        MapKind::Custom(n) => (3, n.clone()),
    };
    let entries = std::fs::read_dir(root)
        .map_err(|e| format!("cannot read set dir {}: {e}", root.display()))?;
    let mut map_dirs: Vec<(MapKind, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        if let Some(kind) = path
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(MapKind::from_slug)
        {
            map_dirs.push((kind, path));
        }
    }
    map_dirs.sort_by_key(|(kind, _)| rank(kind));
    if map_dirs.is_empty() {
        return Err(format!(
            "no map directories (color/normal/emissive/custom_<name>) under {}",
            root.display()
        ));
    }
    Ok(map_dirs)
}

/// Resolve the texture-set map directories from `--map` entries
/// or `--set-dir` discovery (exactly the handler's precedence).
pub fn resolve_map_dirs(
    maps: &[String],
    set_dir: Option<&Path>,
) -> Result<Vec<(MapKind, PathBuf)>, String> {
    if !maps.is_empty() {
        parse_map_args(maps)
    } else if let Some(root) = set_dir {
        discover_map_dirs(root)
    } else {
        Err("--set-dir or at least one --map <slug>=<path> is required".to_string())
    }
}

/// Texture-set name: explicit `--name`, else the set-dir name,
/// else `texture-set`.
pub fn texture_set_name(name: Option<String>, set_dir: Option<&Path>) -> String {
    name.unwrap_or_else(|| {
        set_dir
            .and_then(|d| d.file_name())
            .and_then(|s| s.to_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| "texture-set".to_string())
    })
}

/// Decode the splitter flags: `--cols`+`--rows` grid or
/// `--tile-width`+`--tile-height` tiles (pairs complete or absent).
pub fn split_spec_from_args(
    cols: Option<u32>,
    rows: Option<u32>,
    tile_width: Option<u32>,
    tile_height: Option<u32>,
) -> Result<SplitSpec, String> {
    if cols.is_some() || rows.is_some() {
        match (cols, rows) {
            (Some(cols), Some(rows)) => Ok(SplitSpec::Grid { cols, rows }),
            _ => Err("--cols and --rows must be given together".to_string()),
        }
    } else if tile_width.is_some() || tile_height.is_some() {
        match (tile_width, tile_height) {
            (Some(width), Some(height)) => Ok(SplitSpec::Tile { width, height }),
            _ => Err("--tile-width and --tile-height must be given together".to_string()),
        }
    } else {
        Err("either --cols/--rows or --tile-width/--tile-height is required".to_string())
    }
}

/// `sheet_files` envelope map: map slug → written sheet paths.
pub fn sheet_files_map(
    sheet_paths: &BTreeMap<MapKind, Vec<PathBuf>>,
) -> serde_json::Map<String, serde_json::Value> {
    sheet_paths
        .iter()
        .map(|(kind, paths)| {
            (
                kind.slug().to_string(),
                serde_json::json!(
                    paths
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                ),
            )
        })
        .collect()
}

/// Decode `--gradient`: `sobel` (default) or `central`.
pub fn parse_gradient_method(raw: Option<&str>) -> Result<GradientMethod, String> {
    match raw {
        None | Some("sobel") => Ok(GradientMethod::Sobel),
        Some("central") => Ok(GradientMethod::Central),
        Some(other) => Err(format!(
            "--gradient must be sobel or central, got {other:?}"
        )),
    }
}

/// Decode `--convention`: `opengl` (default) or `directx`.
pub fn parse_normal_convention(raw: Option<&str>) -> Result<NormalConvention, String> {
    match raw {
        None | Some("opengl") => Ok(NormalConvention::OpenGl),
        Some("directx") => Ok(NormalConvention::DirectX),
        Some(other) => Err(format!(
            "--convention must be opengl or directx, got {other:?}"
        )),
    }
}

/// Decode `--height-source`: `luminance_times_alpha` (default),
/// `luminance` or `alpha`.
pub fn parse_height_source(raw: Option<&str>) -> Result<HeightSource, String> {
    match raw {
        None | Some("luminance_times_alpha") => Ok(HeightSource::LuminanceTimesAlpha),
        Some("luminance") => Ok(HeightSource::Luminance),
        Some("alpha") => Ok(HeightSource::Alpha),
        Some(other) => Err(format!(
            "--height-source must be luminance, alpha or luminance_times_alpha, got {other:?}"
        )),
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Sprite frame → atlas source with provenance (TASK-765)
// ─────────────────────────────────────────────────────────────────────────

/// Format version of the on-disk atlas source manifest.
pub const ATLAS_SOURCE_MANIFEST_VERSION: u32 = 1;

/// One source recorded in `sources.json`: the provenance link plus
/// the bound pixel metadata and crop file name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtlasSourceManifestEntry {
    /// Deterministic source id (reference + frame).
    pub id: String,
    /// Origin reference (project-relative sprite sidecar path).
    pub reference: String,
    /// Frame index inside the origin sprite.
    pub frame: usize,
    /// Origin sprite revision observed at selection time.
    pub revision: String,
    /// Crop width in px (exact frame canvas width).
    pub width: u32,
    /// Crop height in px (exact frame canvas height).
    pub height: u32,
    /// SHA-256 of the flattened frame RGBA bytes.
    pub content_hash: String,
    /// Crop PNG file name inside the output directory.
    pub file: String,
}

/// On-disk manifest of atlas sources exported from sprite frames.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtlasSourceManifest {
    /// Manifest format version ([ATLAS_SOURCE_MANIFEST_VERSION]).
    pub format_version: u32,
    /// Sources, one entry per (reference, frame).
    #[serde(default)]
    pub sources: Vec<AtlasSourceManifestEntry>,
}

/// Result of one native sprite-frame → atlas-source export.
#[derive(Debug, Clone)]
pub struct SpriteToAtlasOutcome {
    /// Selected source bound to frame pixels + provenance.
    pub source: AtlasSource,
    /// Project-relative reference of the origin sidecar.
    pub reference: String,
    /// Selected frame index.
    pub frame: usize,
    /// Origin sprite revision observed at selection time.
    pub revision: String,
    /// Crop width in px.
    pub width: u32,
    /// Crop height in px.
    pub height: u32,
    /// SHA-256 of the flattened frame RGBA bytes.
    pub content_hash: String,
    /// Added / updated / unchanged on this call.
    pub status: AtlasSourceUpsert,
    /// Written crop PNG path.
    pub crop_path: PathBuf,
    /// Written source manifest path.
    pub manifest_path: PathBuf,
    /// Total source entries in the manifest after the upsert.
    pub source_count: usize,
}

fn lexical_normalize(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                } else if !out.has_root() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Resolve an output directory and reject anything that would land
/// outside the project root — lexically (`..`, absolute paths) and
/// through symlinks (including dangling targets), failing closed
/// before any write happens (TASK-765).
pub fn resolve_project_output(
    project_dir: &Path,
    output_dir: &Path,
) -> Result<PathBuf, AtlasCliError> {
    let root = std::fs::canonicalize(project_dir).map_err(|e| {
        AtlasCliError::Io(format!(
            "cannot resolve project root {}: {e}",
            project_dir.display()
        ))
    })?;
    let raw = if output_dir.is_absolute() {
        output_dir.to_path_buf()
    } else {
        root.join(output_dir)
    };
    let candidate = lexical_normalize(&raw);
    let reject = || AtlasCliError::OutputOutsideProject {
        path: output_dir.to_path_buf(),
        project_root: root.clone(),
    };
    if !candidate.starts_with(&root) {
        return Err(reject());
    }
    let mut probe = candidate.clone();
    loop {
        match std::fs::canonicalize(&probe) {
            Ok(canonical) => {
                if !canonical.starts_with(&root) {
                    return Err(reject());
                }
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let dangling = std::fs::symlink_metadata(&probe)
                    .map(|m| m.file_type().is_symlink())
                    .unwrap_or(false);
                if dangling {
                    return Err(reject());
                }
                match probe.parent() {
                    Some(parent) if parent != probe => probe = parent.to_path_buf(),
                    _ => return Err(reject()),
                }
            }
            Err(e) => {
                return Err(AtlasCliError::Io(format!(
                    "cannot resolve output {}: {e}",
                    probe.display()
                )));
            }
        }
    }
    Ok(candidate)
}

fn sanitize_file_component(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .take(80)
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if cleaned.is_empty() {
        "source".to_string()
    } else {
        cleaned
    }
}

fn encode_rgba_png(
    width: u32,
    height: u32,
    pixels: &[RgbaPixel],
) -> Result<Vec<u8>, AtlasCliError> {
    let mut raw = Vec::with_capacity(pixels.len() * 4);
    for pixel in pixels {
        raw.extend_from_slice(pixel);
    }
    let image = RgbaImage::from_raw(width, height, raw).ok_or_else(|| {
        AtlasCliError::Sprite(format!(
            "cannot build {width}x{height} crop image from {} pixels",
            pixels.len()
        ))
    })?;
    let mut cursor = std::io::Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image)
        .write_to(&mut cursor, image::ImageFormat::Png)
        .map_err(|e| AtlasCliError::Sprite(format!("cannot encode crop PNG: {e}")))?;
    Ok(cursor.into_inner())
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), AtlasCliError> {
    let parent = path.parent().ok_or_else(|| {
        AtlasCliError::Compose(format!("path {} has no parent directory", path.display()))
    })?;
    std::fs::create_dir_all(parent)
        .map_err(|e| AtlasCliError::Compose(format!("cannot create {}: {e}", parent.display())))?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let shadow = parent.join(format!(".{name}.tmp-{}", std::process::id()));
    if let Err(e) = std::fs::write(&shadow, bytes) {
        let _ = std::fs::remove_file(&shadow);
        return Err(AtlasCliError::Compose(format!(
            "cannot write {}: {e}",
            shadow.display()
        )));
    }
    if let Err(e) = std::fs::rename(&shadow, path) {
        let _ = std::fs::remove_file(&shadow);
        return Err(AtlasCliError::Compose(format!(
            "cannot replace {}: {e}",
            path.display()
        )));
    }
    Ok(())
}

/// Select one sprite frame by reference + revision and export it as
/// an atlas source crop inside the project (TASK-765): the PNG holds
/// the flattened frame pixels at the exact canvas size (never
/// hand-resized), and `sources.json` keeps one provenance entry per
/// (reference, frame) — retries do not duplicate sources. A removed
/// origin, stale expected revision or output outside the project is
/// rejected before any write, preserving the last valid result.
pub fn export_sprite_frame_to_atlas(
    project_dir: &Path,
    sprite_path: &Path,
    frame: usize,
    expected_revision: Option<&str>,
    output_dir: &Path,
) -> Result<SpriteToAtlasOutcome, AtlasCliError> {
    let root = std::fs::canonicalize(project_dir).map_err(|e| {
        AtlasCliError::Io(format!(
            "cannot resolve project root {}: {e}",
            project_dir.display()
        ))
    })?;
    let output = resolve_project_output(project_dir, output_dir)?;
    let sprite_requested = if sprite_path.is_absolute() {
        sprite_path.to_path_buf()
    } else {
        root.join(sprite_path)
    };
    let sprite_canon = std::fs::canonicalize(&sprite_requested).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            AtlasCliError::OriginMissing {
                path: sprite_requested.clone(),
                message: "sprite sidecar not found".to_string(),
            }
        } else {
            AtlasCliError::Sprite(format!(
                "cannot resolve sprite sidecar {}: {e}",
                sprite_requested.display()
            ))
        }
    })?;
    let doc = crate::sprite_cli::load_sprite_sidecar(&sprite_canon)
        .map_err(|e| AtlasCliError::Sprite(e.to_string()))?;
    let reference = sprite_canon
        .strip_prefix(&root)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| sprite_canon.to_string_lossy().replace('\\', "/"));
    let source = select_sprite_frame_source(&reference, &doc, frame, expected_revision)
        .map_err(AtlasCliError::Pack)?;
    let content_hash = source.content_hash.clone();
    let revision = sprite_revision(&doc);
    let width = source.source_size.w.round() as u32;
    let height = source.source_size.h.round() as u32;
    let pixels = doc
        .flatten_frame(frame)
        .map_err(|e| AtlasCliError::Sprite(e.to_string()))?;
    let png_bytes = encode_rgba_png(width, height, &pixels)?;
    let safe_id = sanitize_file_component(source.id.as_str());
    let digest = editor_model::revision::revision_of_bytes(source.id.as_str().as_bytes());
    let file_name = format!("{safe_id}_{}.png", &digest[..8]);
    let manifest_path = output.join("sources.json");
    let crop_path = output.join(&file_name);
    let mut manifest = if manifest_path.exists() {
        let text = std::fs::read_to_string(&manifest_path).map_err(|e| {
            AtlasCliError::Compose(format!("cannot read {}: {e}", manifest_path.display()))
        })?;
        serde_json::from_str::<AtlasSourceManifest>(&text).map_err(|e| {
            AtlasCliError::Compose(format!(
                "invalid atlas source manifest {}: {e}",
                manifest_path.display()
            ))
        })?
    } else {
        AtlasSourceManifest {
            format_version: ATLAS_SOURCE_MANIFEST_VERSION,
            sources: Vec::new(),
        }
    };
    if manifest.format_version != ATLAS_SOURCE_MANIFEST_VERSION {
        return Err(AtlasCliError::Compose(format!(
            "unsupported atlas source manifest version {} (expected {ATLAS_SOURCE_MANIFEST_VERSION})",
            manifest.format_version
        )));
    }
    let entry = AtlasSourceManifestEntry {
        id: source.id.as_str().to_string(),
        reference: reference.clone(),
        frame,
        revision: revision.clone(),
        width,
        height,
        content_hash: content_hash.clone(),
        file: file_name,
    };
    let status = match manifest
        .sources
        .iter_mut()
        .find(|e| e.reference == reference && e.frame == frame)
    {
        Some(existing) if *existing == entry => AtlasSourceUpsert::Unchanged,
        Some(existing) => {
            *existing = entry;
            AtlasSourceUpsert::Updated
        }
        None => {
            manifest.sources.push(entry);
            AtlasSourceUpsert::Added
        }
    };
    let manifest_json = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| AtlasCliError::Compose(format!("cannot encode source manifest: {e}")))?;
    let source_count = manifest.sources.len();
    write_atomic(&crop_path, &png_bytes)?;
    write_atomic(&manifest_path, &manifest_json)?;
    Ok(SpriteToAtlasOutcome {
        source,
        reference,
        frame,
        revision,
        width,
        height,
        content_hash,
        status,
        crop_path,
        manifest_path,
        source_count,
    })
}
