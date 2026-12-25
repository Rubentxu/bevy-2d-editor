//! `sprite_cli` — native PNG/sidecar IO + batch ops for sprites
//! (TASK-222, composable-studio C16).
//!
//! Native-only (the `image` crate stack stays out of the wasm32
//! build, exactly like `atlas_cli`): exports a [`SpriteDocument`]
//! as a flattened sheet PNG plus its sidecar JSON (the lossless
//! pair — layers/palette/tags/slices/durations ride in the
//! sidecar), imports the pair back with an exact sheet cross-check,
//! imports a bare sheet PNG through the C15 splitter geometry with
//! declared defaults, and applies atomic batch ops (the SDK/CLI
//! surface exercised beside the scene-cli `sprite-*` subcommands).

use std::path::{Path, PathBuf};

use editor_model::sprite::{
    BatchTransform, RgbaPixel, SpriteDocument, SpriteError, SpriteOp, apply_op,
};
use image::{DynamicImage, RgbaImage};

/// Errors from sprite PNG/sidecar IO and batch application. Every
/// variant is loud — a partial export/import is never reported as
/// success.
#[derive(Debug, Clone, PartialEq)]
pub enum SpriteCliError {
    /// Filesystem read/write failure.
    Io(String),
    /// A file is not a decodable PNG image.
    InvalidImage {
        /// Offending file.
        path: PathBuf,
        /// Decoder's explanation.
        message: String,
    },
    /// The pure sprite core rejected the document/op.
    Sprite(SpriteError),
    /// Sheet/sidecar pair mismatch (dims or pixels disagree).
    Compose(String),
}

impl std::fmt::Display for SpriteCliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SpriteCliError::Io(m) => write!(f, "sprite io error: {m}"),
            SpriteCliError::InvalidImage { path, message } => {
                write!(f, "invalid image {}: {message}", path.display())
            }
            SpriteCliError::Sprite(e) => write!(f, "sprite core error: {e}"),
            SpriteCliError::Compose(m) => write!(f, "sprite sheet/sidecar mismatch: {m}"),
        }
    }
}

impl std::error::Error for SpriteCliError {}

impl From<SpriteError> for SpriteCliError {
    fn from(e: SpriteError) -> Self {
        SpriteCliError::Sprite(e)
    }
}

/// Result of one sprite export: the files written plus sheet shape.
#[derive(Debug, Clone)]
pub struct SpriteExportOutcome {
    /// Sheet PNG path written.
    pub png_path: PathBuf,
    /// Sidecar JSON path written.
    pub sidecar_path: PathBuf,
    /// Sheet width in px.
    pub sheet_width: u32,
    /// Sheet height in px.
    pub sheet_height: u32,
    /// Sheet grid columns.
    pub cols: u32,
    /// Sheet grid rows.
    pub rows: u32,
}

fn decode_png_rgba(path: &Path) -> Result<(u32, u32, Vec<RgbaPixel>), SpriteCliError> {
    let img: DynamicImage = image::open(path).map_err(|e| SpriteCliError::InvalidImage {
        path: path.to_path_buf(),
        message: e.to_string(),
    })?;
    let rgba: RgbaImage = img.to_rgba8();
    let (w, h) = (rgba.width(), rgba.height());
    let pixels: Vec<RgbaPixel> = rgba
        .as_raw()
        .chunks_exact(4)
        .map(|c| [c[0], c[1], c[2], c[3]])
        .collect();
    Ok((w, h, pixels))
}

fn encode_png_rgba(
    path: &Path,
    width: u32,
    height: u32,
    pixels: &[RgbaPixel],
) -> Result<(), SpriteCliError> {
    let mut raw = Vec::with_capacity(pixels.len() * 4);
    for p in pixels {
        raw.extend_from_slice(p);
    }
    let img = RgbaImage::from_raw(width, height, raw).ok_or_else(|| {
        SpriteCliError::Compose(format!(
            "cannot build {width}x{height} sheet image from {} pixels",
            pixels.len()
        ))
    })?;
    img.save(path)
        .map_err(|e| SpriteCliError::Io(format!("writing {}: {e}", path.display())))
}

/// Export `doc` as sheet PNG + sidecar JSON (the lossless pair).
/// Writes the PNG first, then the sidecar; on a sidecar failure the
/// PNG remains but the error is loud (no silent half-exports are
/// reported as success).
pub fn export_sprite(
    doc: &SpriteDocument,
    png_path: &Path,
    sidecar_path: &Path,
) -> Result<SpriteExportOutcome, SpriteCliError> {
    let sheet = doc.export_sheet()?;
    encode_png_rgba(png_path, sheet.width, sheet.height, &sheet.pixels)?;
    let json = doc.to_sidecar_json()?;
    std::fs::write(sidecar_path, json)
        .map_err(|e| SpriteCliError::Io(format!("writing {}: {e}", sidecar_path.display())))?;
    Ok(SpriteExportOutcome {
        png_path: png_path.to_path_buf(),
        sidecar_path: sidecar_path.to_path_buf(),
        sheet_width: sheet.width,
        sheet_height: sheet.height,
        cols: sheet.cols,
        rows: sheet.rows,
    })
}

/// Read + validate a sidecar JSON document from disk.
pub fn load_sprite_sidecar(path: &Path) -> Result<SpriteDocument, SpriteCliError> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| SpriteCliError::Io(format!("reading {}: {e}", path.display())))?;
    Ok(SpriteDocument::from_sidecar_json(&text)?)
}

/// Write a document as sidecar JSON (validated first).
pub fn save_sprite_sidecar(doc: &SpriteDocument, path: &Path) -> Result<(), SpriteCliError> {
    let json = doc.to_sidecar_json()?;
    std::fs::write(path, json)
        .map_err(|e| SpriteCliError::Io(format!("writing {}: {e}", path.display())))
}

/// Import the lossless pair: decode the sheet PNG, parse the
/// sidecar, and cross-check pixel-exactly that the sheet equals the
/// document's flattened export. Any disagreement (dims, pixels,
/// corrupt PNG, malformed sidecar) is a loud typed error.
pub fn import_sprite_pair(
    png_path: &Path,
    sidecar_path: &Path,
) -> Result<SpriteDocument, SpriteCliError> {
    let doc = load_sprite_sidecar(sidecar_path)?;
    let (w, h, pixels) = decode_png_rgba(png_path)?;
    let sheet = doc.export_sheet()?;
    if w != sheet.width || h != sheet.height {
        return Err(SpriteCliError::Compose(format!(
            "sheet PNG is {w}x{h}, sidecar exports {}x{}",
            sheet.width, sheet.height
        )));
    }
    if pixels.len() != sheet.pixels.len() || pixels.iter().zip(&sheet.pixels).any(|(a, b)| a != b) {
        return Err(SpriteCliError::Compose(
            "sheet PNG pixels differ from the sidecar's flattened frames".to_string(),
        ));
    }
    Ok(doc)
}

/// Import a bare sheet PNG (no sidecar) with declared defaults:
/// `cols`×`rows` grid via the C15 splitter geometry, single
/// `"Sheet"` layer per frame, durations from `fps`.
pub fn import_sprite_sheet_file(
    png_path: &Path,
    cols: u32,
    rows: u32,
    fps: u32,
) -> Result<SpriteDocument, SpriteCliError> {
    let (w, h, pixels) = decode_png_rgba(png_path)?;
    Ok(SpriteDocument::import_sheet(
        w, h, &pixels, cols, rows, fps,
    )?)
}

/// Apply one op (typically an atomic `Batch` from
/// `batch_transform_op`) to a document without a selection,
/// returning its exact inverse. The batch-ops CLI surface.
pub fn apply_batch_op(doc: &mut SpriteDocument, op: &SpriteOp) -> Result<SpriteOp, SpriteCliError> {
    Ok(apply_op(doc, op, None)?)
}

// ─────────────────────────────────────────────────────────────────────────
// CLI argument decoding (extracted from `scene_cli` — TASK-394)
// ─────────────────────────────────────────────────────────────────────────

/// Decode a batch transform slug: `flip-h`, `flip-v`, `rotate-cw90`,
/// `rotate-ccw90` or `rotate-180`.
pub fn parse_batch_transform(op: &str) -> Result<BatchTransform, String> {
    match op {
        "flip-h" => Ok(BatchTransform::FlipH),
        "flip-v" => Ok(BatchTransform::FlipV),
        "rotate-cw90" => Ok(BatchTransform::RotateCw90),
        "rotate-ccw90" => Ok(BatchTransform::RotateCcw90),
        "rotate-180" => Ok(BatchTransform::Rotate180),
        other => Err(format!(
            "--op must be flip-h, flip-v, rotate-cw90, rotate-ccw90 or rotate-180, got {other:?}"
        )),
    }
}

/// Parse a `--frames` selector: inclusive range `a-b` or comma
/// list `a,b,c` (whitespace tolerated, indices must parse).
pub fn parse_frame_selector(spec: &str) -> Result<Vec<usize>, String> {
    let spec = spec.trim();
    if spec.is_empty() {
        return Err("--frames must not be empty".to_string());
    }
    if let Some((a, b)) = spec.split_once('-') {
        let a: usize = a
            .trim()
            .parse()
            .map_err(|_| format!("invalid --frames range {spec:?}"))?;
        let b: usize = b
            .trim()
            .parse()
            .map_err(|_| format!("invalid --frames range {spec:?}"))?;
        if a > b {
            return Err(format!("invalid --frames range {spec:?}: start after end"));
        }
        return Ok((a..=b).collect());
    }
    spec.split(',')
        .map(|p| {
            p.trim()
                .parse::<usize>()
                .map_err(|_| format!("invalid --frames entry {p:?}"))
        })
        .collect()
}

/// Validate the batch selector cardinality (exactly one of
/// `--frames`, `--tag`, `--all`). Checked before the sidecar is
/// loaded, preserving the handler's original error precedence.
pub fn validate_batch_selector(has_frames: bool, has_tag: bool, all: bool) -> Result<(), String> {
    let selectors = [has_frames, has_tag, all]
        .into_iter()
        .filter(|b| *b)
        .count();
    if selectors != 1 {
        return Err("exactly one of --frames, --tag or --all is required".to_string());
    }
    Ok(())
}

/// Resolve the selected frame indices against a loaded document:
/// every frame (`all`), a tag's inclusive range, or an explicit
/// `--frames` selector. Assumes [`validate_batch_selector`] passed.
pub fn resolve_batch_indices(
    doc: &SpriteDocument,
    frames: Option<&str>,
    tag: Option<&str>,
    all: bool,
) -> Result<Vec<usize>, String> {
    if all {
        Ok((0..doc.frames.len()).collect())
    } else if let Some(tag_name) = tag {
        doc.tag_frames(tag_name).map_err(|e| e.to_string())
    } else {
        parse_frame_selector(frames.unwrap_or_default())
    }
}

/// Default sidecar path beside a sheet PNG: `<stem>.sprite.json`
/// (stem falls back to `sprite` for stemless paths).
pub fn default_sidecar_path(png_out: &Path) -> PathBuf {
    let stem = png_out
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "sprite".to_string());
    png_out.with_file_name(format!("{stem}.sprite.json"))
}
