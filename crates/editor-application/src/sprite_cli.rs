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

use editor_model::sprite::{RgbaPixel, SpriteDocument, SpriteError, SpriteOp, apply_op};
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
