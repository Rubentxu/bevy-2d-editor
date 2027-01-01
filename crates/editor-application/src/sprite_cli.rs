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
    batch_transform_op, sprite_revision,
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

// ─────────────────────────────────────────────────────────────────────────
// Compose + export one frame in ONE batch request (TASK-798)
// ─────────────────────────────────────────────────────────────────────────

/// Request for [`compose_export_sprite_frame`] (TASK-798): the one
/// domain request of the composed case — a batch transform over a
/// frame selector plus the frame to export flattened.
pub struct SpriteComposeExportRequest<'a> {
    /// Project root; `sprite` and `png_out` must resolve inside it.
    pub project_dir: &'a Path,
    /// Sprite sidecar path (absolute inside the project, or
    /// relative to `project_dir`).
    pub sprite: &'a Path,
    /// Batch transform applied to the selected frames.
    pub transform: BatchTransform,
    /// Frame selector: inclusive range `a-b` or list `a,b,c`.
    pub frames: Option<&'a str>,
    /// Tag name selector (the tag's inclusive frame range).
    pub tag: Option<&'a str>,
    /// Apply to every frame.
    pub all: bool,
    /// 0-based frame exported as the flattened PNG.
    pub export_frame: usize,
    /// Expected content revision ([`sprite_revision`]) of the
    /// sidecar; a mismatch rejects before any write.
    pub expected_revision: Option<&'a str>,
    /// Output PNG path (absolute inside the project, or relative
    /// to `project_dir`).
    pub png_out: &'a Path,
}

/// Outcome of [`compose_export_sprite_frame`]: the written files
/// plus the read-back-verified effect (pixels, durations,
/// revisions), identical on every surface that forwards it.
#[derive(Debug, Clone)]
pub struct SpriteComposeExportOutcome {
    /// Project-relative sprite reference (`/`-separated).
    pub reference: String,
    /// Content revision of the sidecar before the batch.
    pub revision_before: String,
    /// Content revision re-read from disk after the writes.
    pub revision_after: String,
    /// Frames the batch transform touched.
    pub frames_transformed: usize,
    /// Exported frame index.
    pub export_frame: usize,
    /// Canvas width in px.
    pub width: u32,
    /// Canvas height in px.
    pub height: u32,
    /// Per-frame durations (ms) of the re-read document.
    pub durations_ms: Vec<u32>,
    /// `revision_of_bytes` of the exported frame's flattened RGBA
    /// bytes, verified against the independent read-back.
    pub pixels_hash: String,
    /// Sidecar path rewritten in place.
    pub sidecar_path: PathBuf,
    /// Flattened frame PNG path written.
    pub png_path: PathBuf,
}

/// Rejections of [`compose_export_sprite_frame`] (TASK-798). Every
/// variant is loud and — except a read-back mismatch after the
/// writes landed, which is reported as an error and never as
/// success — raised before any file is touched.
#[derive(Debug, Clone, PartialEq)]
pub enum SpriteComposeExportError {
    /// `expected_revision` does not match the sidecar's current
    /// content revision; nothing was written.
    RevisionConflict {
        /// Project-relative sprite reference.
        reference: String,
        /// Revision the caller expected.
        expected: String,
        /// Revision the sidecar actually has.
        actual: String,
    },
    /// The sprite sidecar does not exist inside the project.
    OriginMissing {
        /// Requested sidecar path.
        path: PathBuf,
        /// Why it is missing.
        message: String,
    },
    /// `sprite` or `png_out` escapes the project root.
    OutsideProject(String),
    /// Caller input rejected (selector, transform target frames,
    /// export frame, malformed sidecar).
    InvalidInput(String),
    /// Filesystem failure while resolving or writing.
    Io(String),
    /// The independent read-back disagrees with what was written.
    ReadbackMismatch(String),
}

impl std::fmt::Display for SpriteComposeExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SpriteComposeExportError::RevisionConflict {
                expected,
                actual,
                ..
            } => write!(
                f,
                "revision conflict: expected {expected}, actual {actual}"
            ),
            SpriteComposeExportError::OriginMissing { path, message } => {
                write!(f, "sprite origin missing ({}): {message}", path.display())
            }
            SpriteComposeExportError::OutsideProject(message) => {
                write!(f, "output outside project: {message}")
            }
            SpriteComposeExportError::InvalidInput(message) => {
                write!(f, "invalid input: {message}")
            }
            SpriteComposeExportError::Io(message) => write!(f, "sprite io error: {message}"),
            SpriteComposeExportError::ReadbackMismatch(message) => {
                write!(f, "sprite read-back mismatch: {message}")
            }
        }
    }
}

impl std::error::Error for SpriteComposeExportError {}

fn encode_png_bytes(
    width: u32,
    height: u32,
    pixels: &[RgbaPixel],
) -> Result<Vec<u8>, SpriteComposeExportError> {
    let mut raw = Vec::with_capacity(pixels.len() * 4);
    for pixel in pixels {
        raw.extend_from_slice(pixel);
    }
    let image = RgbaImage::from_raw(width, height, raw).ok_or_else(|| {
        SpriteComposeExportError::InvalidInput(format!(
            "cannot build {width}x{height} frame image from {} pixels",
            pixels.len()
        ))
    })?;
    let mut cursor = std::io::Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image)
        .write_to(&mut cursor, image::ImageFormat::Png)
        .map_err(|e| {
            SpriteComposeExportError::InvalidInput(format!("cannot encode frame PNG: {e}"))
        })?;
    Ok(cursor.into_inner())
}

/// Write both files through same-directory shadows first, then
/// rename the PNG and finally the sidecar (the document of
/// record): a failure while writing a shadow touches neither
/// destination, and a failure at the sidecar rename leaves the
/// previous sidecar intact (the PNG is derived, regenerable data).
fn write_pair_atomic(
    png_path: &Path,
    png_bytes: &[u8],
    sidecar_path: &Path,
    sidecar_bytes: &[u8],
) -> Result<(), SpriteComposeExportError> {
    let shadow_for = |path: &Path| -> PathBuf {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file");
        path.parent()
            .unwrap_or_else(|| Path::new("."))
            .join(format!(".{name}.tmp-{}", std::process::id()))
    };
    let png_shadow = shadow_for(png_path);
    let sidecar_shadow = shadow_for(sidecar_path);
    let cleanup = |png_shadow: &Path, sidecar_shadow: &Path| {
        let _ = std::fs::remove_file(png_shadow);
        let _ = std::fs::remove_file(sidecar_shadow);
    };
    for path in [png_path, sidecar_path] {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                SpriteComposeExportError::Io(format!(
                    "cannot create {}: {e}",
                    parent.display()
                ))
            })?;
        }
    }
    for (shadow, bytes) in [(&png_shadow, png_bytes), (&sidecar_shadow, sidecar_bytes)] {
        if let Err(e) = std::fs::write(shadow, bytes) {
            cleanup(&png_shadow, &sidecar_shadow);
            return Err(SpriteComposeExportError::Io(format!(
                "cannot write {}: {e}",
                shadow.display()
            )));
        }
    }
    if let Err(e) = std::fs::rename(&png_shadow, png_path) {
        cleanup(&png_shadow, &sidecar_shadow);
        return Err(SpriteComposeExportError::Io(format!(
            "cannot replace {}: {e}",
            png_path.display()
        )));
    }
    if let Err(e) = std::fs::rename(&sidecar_shadow, sidecar_path) {
        let _ = std::fs::remove_file(&sidecar_shadow);
        return Err(SpriteComposeExportError::Io(format!(
            "cannot replace {}: {e}",
            sidecar_path.display()
        )));
    }
    Ok(())
}

fn flattened_bytes(pixels: &[RgbaPixel]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(pixels.len() * 4);
    for pixel in pixels {
        bytes.extend_from_slice(pixel);
    }
    bytes
}

/// A sidecar loaded inside its project and guarded by the
/// expected content revision, with its output PNG resolved
/// (TASK-820: shared by compose-export and regenerate).
struct LoadedGuardedSprite {
    sprite_canon: PathBuf,
    reference: String,
    doc: SpriteDocument,
    revision_before: String,
    png_path: PathBuf,
}

/// Resolve `png_out` inside the project, canonicalize the sprite
/// sidecar inside the project root, load it and check the
/// expected revision. Every rejection happens before any write
/// and names the offending path (TASK-820 AC3: a broken or
/// missing source signals its route and touches nothing).
fn load_guarded_sprite(
    project_dir: &Path,
    sprite: &Path,
    png_out: &Path,
    expected_revision: Option<&str>,
) -> Result<LoadedGuardedSprite, SpriteComposeExportError> {
    use SpriteComposeExportError as E;
    let root = std::fs::canonicalize(project_dir).map_err(|e| {
        E::Io(format!(
            "cannot resolve project root {}: {e}",
            project_dir.display()
        ))
    })?;
    let png_path = crate::atlas_cli::resolve_project_output(project_dir, png_out)
        .map_err(|e| match e {
            crate::atlas_cli::AtlasCliError::OutputOutsideProject { .. } => {
                E::OutsideProject(e.to_string())
            }
            crate::atlas_cli::AtlasCliError::Io(message) => E::Io(message),
            other => E::InvalidInput(other.to_string()),
        })?;
    let sprite_requested = if sprite.is_absolute() {
        sprite.to_path_buf()
    } else {
        root.join(sprite)
    };
    let sprite_canon = std::fs::canonicalize(&sprite_requested).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            E::OriginMissing {
                path: sprite_requested.clone(),
                message: "sprite sidecar not found".to_string(),
            }
        } else {
            E::Io(format!(
                "cannot resolve sprite sidecar {}: {e}",
                sprite_requested.display()
            ))
        }
    })?;
    let reference = sprite_canon
        .strip_prefix(&root)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .map_err(|_| {
            E::OutsideProject(format!(
                "sprite {} lies outside project root {}",
                sprite_canon.display(),
                root.display()
            ))
        })?;
    let doc = load_sprite_sidecar(&sprite_canon).map_err(|e| match e {
        SpriteCliError::Io(message) => E::Io(message),
        other => E::InvalidInput(format!("{}: {other}", sprite_canon.display())),
    })?;
    let revision_before = sprite_revision(&doc);
    if let Some(expected) = expected_revision
        && expected != revision_before
    {
        return Err(E::RevisionConflict {
            reference: reference.clone(),
            expected: expected.to_string(),
            actual: revision_before.clone(),
        });
    }
    Ok(LoadedGuardedSprite {
        sprite_canon,
        reference,
        doc,
        revision_before,
        png_path,
    })
}

/// Write the flattened export frame PNG plus the composed
/// sidecar atomically, then independently re-read the sidecar
/// and verify pixels hash and content revision before reporting
/// success (TASK-820: shared by compose-export and regenerate).
/// Returns `(pixels_hash, revision_after)` of the read-back.
fn write_verified_export(
    sprite_canon: &Path,
    png_path: &Path,
    composed: &SpriteDocument,
    export_frame: usize,
) -> Result<(String, String), SpriteComposeExportError> {
    use SpriteComposeExportError as E;
    let flat = composed
        .flatten_frame(export_frame)
        .map_err(|e| E::InvalidInput(e.to_string()))?;
    let png_bytes = encode_png_bytes(composed.width, composed.height, &flat)?;
    let sidecar_bytes = composed
        .to_sidecar_json()
        .map_err(|e| E::InvalidInput(e.to_string()))?
        .into_bytes();
    let expected_pixels_hash = editor_model::revision::revision_of_bytes(&flattened_bytes(&flat));
    write_pair_atomic(png_path, &png_bytes, sprite_canon, &sidecar_bytes)?;

    // Independent read-back: reload from disk and verify the
    // effect before any success is reported.
    let readback = load_sprite_sidecar(sprite_canon)
        .map_err(|e| E::ReadbackMismatch(format!("re-read failed: {e}")))?;
    let readback_pixels = readback
        .flatten_frame(export_frame)
        .map_err(|e| E::ReadbackMismatch(format!("re-read flatten failed: {e}")))?;
    let readback_hash =
        editor_model::revision::revision_of_bytes(&flattened_bytes(&readback_pixels));
    let revision_after = sprite_revision(&readback);
    if readback_hash != expected_pixels_hash || revision_after != sprite_revision(composed) {
        return Err(E::ReadbackMismatch(format!(
            "read-back disagrees: pixels {readback_hash} vs {expected_pixels_hash}, \
             revision {revision_after} vs {}",
            sprite_revision(composed)
        )));
    }
    Ok((readback_hash, revision_after))
}

/// Compose selected frames with ONE atomic batch request and
/// export one frame flattened (TASK-798): load the sidecar inside
/// the project, guard it with the expected content revision,
/// apply [`batch_transform_op`] on a clone, flatten the export
/// frame, write the PNG + rewritten sidecar, then re-read the
/// sidecar independently and verify pixels/durations/revision
/// before reporting success. Every rejection before the writes
/// leaves both files untouched; there is no GUI anywhere in this
/// path (the same `SpriteOp::Batch` the WASM studio bridge
/// commits, driven headlessly).
pub fn compose_export_sprite_frame(
    request: &SpriteComposeExportRequest<'_>,
) -> Result<SpriteComposeExportOutcome, SpriteComposeExportError> {
    use SpriteComposeExportError as E;
    validate_batch_selector(
        request.frames.is_some(),
        request.tag.is_some(),
        request.all,
    )
    .map_err(E::InvalidInput)?;
    let loaded = load_guarded_sprite(
        request.project_dir,
        request.sprite,
        request.png_out,
        request.expected_revision,
    )?;
    let sprite_canon = loaded.sprite_canon;
    let reference = loaded.reference;
    let revision_before = loaded.revision_before;
    let png_path = loaded.png_path;
    let doc = loaded.doc;
    let indices = resolve_batch_indices(
        &doc,
        request.frames,
        request.tag,
        request.all,
    )
    .map_err(E::InvalidInput)?;
    doc.frame(request.export_frame)
        .map_err(|e| E::InvalidInput(e.to_string()))?;
    let mut composed = doc.clone();
    let batch = batch_transform_op(&indices, request.transform);
    apply_batch_op(&mut composed, &batch)
        .map_err(|e| E::InvalidInput(e.to_string()))?;
    let (pixels_hash, revision_after) =
        write_verified_export(&sprite_canon, &png_path, &composed, request.export_frame)?;
    Ok(SpriteComposeExportOutcome {
        reference,
        revision_before,
        revision_after,
        frames_transformed: indices.len(),
        export_frame: request.export_frame,
        width: composed.width,
        height: composed.height,
        durations_ms: composed.frames.iter().map(|f| f.duration_ms).collect(),
        pixels_hash,
        sidecar_path: sprite_canon,
        png_path,
    })
}

// ─────────────────────────────────────────────────────────────────────────
// Paint + regenerate one frame from explicit ops (TASK-820)
// ─────────────────────────────────────────────────────────────────────────

/// Request for [`regenerate_sprite_frame`] (TASK-820): apply the
/// caller's sprite ops (a confirmed paint stroke, visibility or
/// opacity toggles, …) to the project sidecar and regenerate the
/// flattened export-frame PNG, reusing the compose-export
/// guarded-load / atomic-write / read-back machinery (TASK-798).
pub struct SpriteRegenerateRequest<'a> {
    /// Project root; `sprite` and `png_out` must resolve inside it.
    pub project_dir: &'a Path,
    /// Sprite sidecar path (absolute inside the project, or
    /// relative to `project_dir`).
    pub sprite: &'a Path,
    /// Typed ops applied in order on a clone (atomic: any failure
    /// discards the clone and writes nothing).
    pub ops: &'a [SpriteOp],
    /// 0-based frame exported as the flattened PNG.
    pub export_frame: usize,
    /// Expected content revision ([`sprite_revision`]) of the
    /// sidecar; a mismatch rejects before any write.
    pub expected_revision: Option<&'a str>,
    /// Output flattened frame PNG path inside the project.
    pub png_out: &'a Path,
}

/// Outcome of [`regenerate_sprite_frame`]: the written files plus
/// the read-back-verified effect and the source classification
/// (TASK-820 AC3: a derived-only sheet import is reported as
/// such, never as an authored multilayer source).
#[derive(Debug, Clone)]
pub struct SpriteRegenerateOutcome {
    /// Project-relative sprite reference (`/`-separated).
    pub reference: String,
    /// Content revision of the sidecar before the ops.
    pub revision_before: String,
    /// Content revision re-read from disk after the writes.
    pub revision_after: String,
    /// Number of ops applied.
    pub ops_applied: usize,
    /// Exported frame index.
    pub export_frame: usize,
    /// Canvas width in px.
    pub width: u32,
    /// Canvas height in px.
    pub height: u32,
    /// Per-frame durations (ms) of the re-read document.
    pub durations_ms: Vec<u32>,
    /// Layer count per frame of the re-read document.
    pub layers_per_frame: Vec<usize>,
    /// True when the source is a bare-sheet derivative
    /// (`derived_only`), not an authored multilayer source.
    pub derived_only: bool,
    /// `revision_of_bytes` of the exported frame's flattened RGBA
    /// bytes, verified against the independent read-back.
    pub pixels_hash: String,
    /// Sidecar path rewritten in place.
    pub sidecar_path: PathBuf,
    /// Flattened frame PNG path written.
    pub png_path: PathBuf,
}

/// Apply explicit sprite ops and regenerate the flattened PNG
/// (TASK-820): load the sidecar inside the project guarded by
/// the expected content revision, apply `ops` in order on a
/// clone through the pure sprite core, write the PNG + rewritten
/// sidecar atomically, then re-read the sidecar independently
/// and verify pixels/durations/revision before reporting
/// success. Every rejection before the writes — missing or
/// broken source (the offending path is named), stale revision,
/// invalid op or frame — leaves the sidecar and the last valid
/// PNG untouched.
pub fn regenerate_sprite_frame(
    request: &SpriteRegenerateRequest<'_>,
) -> Result<SpriteRegenerateOutcome, SpriteComposeExportError> {
    use SpriteComposeExportError as E;
    let loaded = load_guarded_sprite(
        request.project_dir,
        request.sprite,
        request.png_out,
        request.expected_revision,
    )?;
    let sprite_canon = loaded.sprite_canon;
    let reference = loaded.reference;
    let revision_before = loaded.revision_before;
    let png_path = loaded.png_path;
    let doc = loaded.doc;
    doc.frame(request.export_frame)
        .map_err(|e| E::InvalidInput(e.to_string()))?;
    let mut composed = doc.clone();
    for op in request.ops {
        apply_op(&mut composed, op, None).map_err(|e| E::InvalidInput(e.to_string()))?;
    }
    let (pixels_hash, revision_after) =
        write_verified_export(&sprite_canon, &png_path, &composed, request.export_frame)?;
    Ok(SpriteRegenerateOutcome {
        reference,
        revision_before,
        revision_after,
        ops_applied: request.ops.len(),
        export_frame: request.export_frame,
        width: composed.width,
        height: composed.height,
        durations_ms: composed.frames.iter().map(|f| f.duration_ms).collect(),
        layers_per_frame: composed.frames.iter().map(|f| f.layers.len()).collect(),
        derived_only: composed.derived_only,
        pixels_hash,
        sidecar_path: sprite_canon,
        png_path,
    })
}
