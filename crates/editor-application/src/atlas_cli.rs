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

use editor_model::atlas::{AtlasError, AtlasPlan, AtlasSource, PackOptions, pack_atlas};
use editor_model::composition::{Pivot, QuarterTurn, Size};
use editor_model::document::Vec2;
use editor_model::ids::StableId;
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
        let content_hash = {
            use sha2::{Digest, Sha256};
            hex::encode(Sha256::digest(&bytes))
        };
        sources.push(AtlasSource {
            id: id.clone(),
            source_size: Size::new(w as f32, h as f32),
            trim_offset,
            trim_size,
            pivot: Pivot::new(0.5, 0.5),
            content_hash,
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
