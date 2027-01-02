//! TASK-820 (Studio E2-01, R07 native leg): the Sprite y Atlas
//! space (space 2) of the native window, as its own module so
//! the sibling lanes (822 animation, 824 rigging) can add theirs
//! without touching this file. `studio_ui.rs` only registers it:
//! the panel replaces the `SpaceShell(SpriteAtlas)` placeholder
//! (same marker, so `refresh` show/hide is unchanged) and one
//! bounded branch in `input` calls [`tick`] while space 2 is
//! active. Nothing here touches `studio.rs` state: the scene
//! document, selection and camera survive a round-trip by
//! construction, exactly like the 819 shells did.
//!
//! Editing model: a [`SpriteSession`] over the selected
//! resource's sidecar (`<stem>.sprite.json`, the `sprite_cli`
//! convention) is the panel's working truth. A resource that
//! only carries the import provenance sidecar
//! (`<file>.png.meta.json`, no `.sprite.json` yet — shipped
//! projects like Islas) loads as an in-memory derived import
//! of the bare PNG: the canvas shows the PNG, nothing is
//! written on load, and only an explicit Regenerate
//! materializes the `<stem>.sprite.json` beside it (the
//! status line says so) through the same guarded service. Pointer strokes
//! preview through `preview_stroke` and commit as ONE history
//! entry on release inside the canvas (release outside cancels
//! with no document/history change — the native twin of the web
//! pointercancel contract). Keyboard painting moves a 1px
//! cursor and applies single dabs. "Regenerar PNG" diffs the
//! session against the loaded base and replays the delta
//! through `sprite_cli::regenerate_sprite_frame` (guarded load,
//! atomic pair write, independent read-back): the sidecar path
//! — the resource identity — never changes, and every rejection
//! leaves the last valid PNG and the sidecar untouched (AC3).
//! Errors land in the status label; the scene is never written
//! from here.

use super::*;
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use editor_application::atlas_repack::{
    RepackPreview, RepackRequest, RepackTransaction, confirm_atlas_repack, preview_atlas_repack,
    redo_atlas_repack, undo_atlas_repack,
};
use editor_application::sprite_cli::{
    SpriteRegenerateRequest, import_sprite_sheet_file, load_sprite_sidecar,
    regenerate_sprite_frame, save_sprite_sidecar,
};
use editor_model::animation_clip::ANIMATION_CLIPS_KEY;
use editor_model::atlas::ATLAS_STUDIO_KEY;
use editor_model::document::SceneDocument;
use editor_model::sprite::{
    BrushSpec, DEFAULT_SPRITE_FPS, RgbaPixel, SpriteDocument, SpriteOp, SpriteSession,
    sprite_revision,
};
use std::path::{Path, PathBuf};

/// Panel buttons (own marker, deliberately not `Tool`/`Action`:
/// the shared `Action` enum lives in `studio.rs`, out of this
/// lane's reserve). Tint + click capture happen in the
/// `studio_ui::input` loop; the action itself runs in [`tick`].
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) struct Button(pub(super) Kind);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum Kind {
    PrevFrame,
    NextFrame,
    PrevLayer,
    NextLayer,
    ToggleLayerVisible,
    Pencil,
    Eraser,
    Swatch(usize),
    Undo,
    Redo,
    Regenerate,
    Reload,
    ZoomIn,
    ZoomOut,
    // TASK-821 (E2-02 native leg): guarded atlas repack flow.
    RepackPreviewBtn,
    MarginCycle,
    RepackConfirm,
    RepackUndo,
    RepackRedo,
}

/// The paint canvas: one `ImageNode` over a checker-composited
/// flatten of the active frame (display only — the checker is
/// never written to any file, UI-T03).
#[derive(Component)]
pub(in super::super) struct Canvas;

/// Panel-owned text lines (own marker, not `Label`: the three
/// `Label` entities are the Escena inspector/status contract
/// the B02 suite pins).
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) struct Label(pub(super) LabelKind);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum LabelKind {
    Title,
    Info,
    Status,
    Repack,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) enum Tool {
    #[default]
    Pencil,
    Eraser,
}

/// Display zoom steps for the canvas (1px brush stays 1 source
/// pixel at every step: zoom only enlarges the node).
const ZOOM_STEPS: [f32; 8] = [1., 2., 3., 4., 6., 8., 12., 16.];
/// Six fallback swatches when the document palette is empty
/// (UI-T05's six samples); a document palette wins when present.
const FALLBACK_PALETTE: [[u8; 3]; 6] = [
    [0, 0, 0],
    [255, 255, 255],
    [255, 0, 0],
    [0, 200, 0],
    [0, 0, 255],
    [255, 255, 0],
];
const BRUSH_1PX: BrushSpec = BrushSpec {
    size: 1,
    shape: editor_model::sprite::BrushShape::Square,
};

/// Panel-local editing state (resource inserted by
/// `studio_ui::setup`). `base` is the document exactly as loaded
/// from disk; the regenerate delta is diffed against it, so the
/// replayed ops are selection-free `SetPixels`/layer ops that
/// reproduce the session document exactly (this panel exposes
/// no pixel-selection tool — its UI leg stays NOT_RUN, as on
/// web; see the task evidence).
#[derive(Resource, Default)]
pub(in super::super) struct State {
    session: Option<SpriteSession>,
    base: Option<SpriteDocument>,
    base_revision: String,
    loaded_key: Option<String>,
    sidecar: PathBuf,
    /// `<png>.meta.json` provenance sidecar of the loaded PNG
    /// (empty until a resource with one is resolved).
    meta_path: PathBuf,
    /// True while the loaded source is a bare PNG whose only
    /// sidecar on disk is `<png>.meta.json` (no `.sprite.json`
    /// yet): the session is an in-memory derived import,
    /// nothing has been written, and the first explicit
    /// Regenerate materializes the `.sprite.json` (its status
    /// line says so). False for authored sidecars.
    meta_only: bool,
    png: PathBuf,
    asset_ref: String,
    derived_only: bool,
    frame: usize,
    layer: usize,
    tool: Tool,
    color: RgbaPixel,
    cursor: (i32, i32),
    zoom_idx: usize,
    stroke: Vec<SpriteOp>,
    stroke_frame: usize,
    stroke_layer: usize,
    stroke_last: Option<(i32, i32)>,
    dirty_display: bool,
    uploaded_size: (u32, u32),
    image: Option<Handle<Image>>,
    status: String,
    has_error: bool,
    // TASK-821: stored repack preview (CAS tokens inside),
    // the confirmed transaction for undo/redo, the candidate
    // margin override (None = document options padding) and
    // the repack line shown in its own label.
    repack_preview: Option<RepackPreview>,
    repack_txn: Option<RepackTransaction>,
    repack_padding: Option<u32>,
    repack_line: String,
}

impl State {
    pub(super) fn color(&self) -> RgbaPixel {
        if self.color == [0, 0, 0, 0] {
            [255, 0, 255, 255]
        } else {
            self.color
        }
    }

    pub(super) fn tool(&self) -> Tool {
        self.tool
    }

    /// Swatch color for slot `i`: the document palette when it
    /// has that slot, else the fallback six (alpha forced opaque).
    pub(super) fn palette_color(&self, i: usize) -> RgbaPixel {
        if let Some(doc) = self.session.as_ref().map(|s| &s.doc)
            && let Some(rgb) = doc.palette.get(i)
        {
            return [rgb[0], rgb[1], rgb[2], 255];
        }
        let rgb = FALLBACK_PALETTE[i % FALLBACK_PALETTE.len()];
        [rgb[0], rgb[1], rgb[2], 255]
    }
}

// ── Pure helpers (headlessly testable; no Bevy world needed) ──

/// Map a canvas-local point (Bevy UI space: origin at the node
/// center, corners at ±0.5-size, physical pixels — the same
/// convention the UI picking backend hit-tests with) to a source
/// pixel. `None` outside the canvas, so a release outside never
/// commits (stroke cancel) and a press outside never starts one.
fn pointer_pixel(local: Vec2, size: Vec2, w: u32, h: u32) -> Option<(u32, u32)> {
    if size.x <= 0. || size.y <= 0. || w == 0 || h == 0 {
        return None;
    }
    let u = local.x / size.x + 0.5;
    let v = local.y / size.y + 0.5;
    if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
        return None;
    }
    Some(((u * w as f32) as u32, (v * h as f32) as u32))
}

/// Window cursor (physical pixels) → source pixel through the
/// canvas node's global transform and computed size. The canvas
/// node carries no padding/border, so border box == content box
/// == the image rect.
fn window_to_pixel(
    cursor_phys: Vec2,
    node: &ComputedNode,
    transform: &UiGlobalTransform,
    w: u32,
    h: u32,
) -> Option<(u32, u32)> {
    let local = transform.try_inverse()?.transform_point2(cursor_phys);
    pointer_pixel(local, node.size(), w, h)
}

/// Cells on the segment `from → to` (both inclusive, 8-connected,
/// dominant-axis stepping): a fast drag X 5→15 visits all 11
/// cells with no gaps (UI-T06), and a diagonal never jumps.
fn segment_cells(from: (i32, i32), to: (i32, i32)) -> Vec<(i32, i32)> {
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    let steps = dx.abs().max(dy.abs());
    if steps == 0 {
        return vec![from];
    }
    (0..=steps)
        .map(|i| {
            (
                from.0 + (dx as f32 * i as f32 / steps as f32).round() as i32,
                from.1 + (dy as f32 * i as f32 / steps as f32).round() as i32,
            )
        })
        .collect()
}

/// The exact op delta that turns `base` into `current` (same
/// frame/layer counts — this panel never adds or removes frames
/// or layers; a mismatch is an error, never a silent rewrite).
/// Only pixels that differ are emitted, as selection-free
/// `SetPixels`, so replaying the delta on the loaded base
/// reproduces the session document pixel-for-pixel.
fn pending_ops(base: &SpriteDocument, current: &SpriteDocument) -> Result<Vec<SpriteOp>, String> {
    if base.frames.len() != current.frames.len() {
        return Err(format!(
            "frame count diverged (base {}, session {}): reload the source before regenerating",
            base.frames.len(),
            current.frames.len()
        ));
    }
    let mut ops = Vec::new();
    for (fi, (bf, cf)) in base.frames.iter().zip(&current.frames).enumerate() {
        if bf.layers.len() != cf.layers.len() {
            return Err(format!(
                "layer count diverged on frame {fi} (base {}, session {}): reload the source before regenerating",
                bf.layers.len(),
                cf.layers.len()
            ));
        }
        for (li, (bl, cl)) in bf.layers.iter().zip(&cf.layers).enumerate() {
            if bl.visible != cl.visible {
                ops.push(SpriteOp::SetLayerVisible {
                    frame: fi,
                    layer: li,
                    visible: cl.visible,
                });
            }
            if bl.opacity != cl.opacity {
                ops.push(SpriteOp::SetLayerOpacity {
                    frame: fi,
                    layer: li,
                    opacity: cl.opacity,
                });
            }
            if bl.name != cl.name {
                ops.push(SpriteOp::RenameLayer {
                    frame: fi,
                    layer: li,
                    name: cl.name.clone(),
                });
            }
            if bl.mask != cl.mask {
                ops.push(SpriteOp::SetLayerMask {
                    frame: fi,
                    layer: li,
                    mask: cl.mask.clone(),
                });
            }
            let changed: Vec<(u32, u32, RgbaPixel)> = cl
                .pixels
                .iter()
                .zip(&bl.pixels)
                .enumerate()
                .filter(|(_, (now, was))| now != was)
                .map(|(i, (now, _))| {
                    let i = i as u32;
                    (i % current.width, i / current.width, *now)
                })
                .collect();
            if !changed.is_empty() {
                ops.push(SpriteOp::SetPixels {
                    frame: fi,
                    layer: li,
                    pixels: changed,
                });
            }
        }
    }
    Ok(ops)
}

/// Display buffer for the canvas: the flattened frame blended
/// over a gray checker (transparent areas stay readable, UI-T03)
/// with the keyboard cursor drawn as one magenta pixel. This is
/// display-only: the saved PNG always comes from the service
/// flatten, checker-free.
fn display_pixels(flat: &[RgbaPixel], w: u32, h: u32, cursor: Option<(u32, u32)>) -> Vec<u8> {
    let cell = ((w.min(h) / 16).clamp(1, 8)).max(1);
    let mut out = Vec::with_capacity(flat.len() * 4);
    for (i, px) in flat.iter().enumerate() {
        let (x, y) = ((i as u32) % w.max(1), (i as u32) / w.max(1));
        if cursor == Some((x, y)) {
            out.extend_from_slice(&[255, 0, 255, 255]);
            continue;
        }
        let checker: u8 = if ((x / cell) + (y / cell)).is_multiple_of(2) {
            205
        } else {
            145
        };
        let a = px[3] as f32 / 255.0;
        for ch in px.iter().take(3) {
            out.push((*ch as f32 * a + checker as f32 * (1.0 - a)).round() as u8);
        }
        out.push(255);
    }
    out
}

/// Import-provenance sidecar of a PNG: `<png>.meta.json`
/// (the full file name plus `.meta.json`, e.g. `stanley.png`
/// -> `stanley.png.meta.json`; same site as `reimport`'s
/// `<resource>.meta.json`).
fn meta_path_for(png: &Path) -> PathBuf {
    let mut name = png.as_os_str().to_owned();
    name.push(".meta.json");
    PathBuf::from(name)
}

/// Resolve the selected entity's asset reference to its PNG and
/// sidecar paths inside the project. Scene assets live under
/// `resources/` in shipped projects (the loader's convention);
/// a project-relative path with directories works too. The
/// first candidate whose authored sidecar
/// (`<stem>.sprite.json`) exists wins; failing that, the first
/// candidate whose PNG exists beside its provenance sidecar
/// (`<png>.meta.json`) wins (the meta-only load in
/// `sync_load`); otherwise the `resources/` candidate is
/// reported so errors name the exact expected source path (AC3).
fn resolve_asset(project_dir: &Path, asset_ref: &str) -> (PathBuf, PathBuf) {
    let rel = Path::new(asset_ref);
    let mut candidates = vec![
        project_dir.join("resources").join(rel),
        project_dir.join(rel),
    ];
    if let Some(name) = rel.file_name() {
        candidates.push(project_dir.join("resources").join(name));
    }
    for png in &candidates {
        let sidecar = editor_application::sprite_cli::default_sidecar_path(png);
        if sidecar.exists() {
            return (png.clone(), sidecar);
        }
    }
    for png in &candidates {
        if png.exists() && meta_path_for(png).exists() {
            return (
                png.clone(),
                editor_application::sprite_cli::default_sidecar_path(png),
            );
        }
    }
    let png = candidates.into_iter().next().unwrap();
    let sidecar = editor_application::sprite_cli::default_sidecar_path(&png);
    (png, sidecar)
}

/// Where the regenerated flattened frame goes: in place over the
/// asset PNG for a single-frame source (identity trivially
/// conserved); for a multi-frame source the export is one frame,
/// so it lands beside the sidecar as `<stem>-frame<n>.png` and
/// the sheet asset is never overwritten with a single frame.
/// (Rewriting a whole sheet after edits is the atlas lane,
/// TASK-821.)
fn png_out_for(sidecar: &Path, asset_png: &Path, frames: usize, export_frame: usize) -> PathBuf {
    if frames <= 1 {
        return asset_png.to_path_buf();
    }
    let stem = sidecar
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.strip_suffix(".sprite").unwrap_or(s))
        .unwrap_or("sprite");
    match sidecar.parent() {
        Some(dir) => dir.join(format!("{stem}-frame{export_frame}.png")),
        None => PathBuf::from(format!("{stem}-frame{export_frame}.png")),
    }
}

/// Largest zoom step fitting the panel's canvas box (and at
/// least 1x for oversized canvases).
fn fit_zoom_idx(w: u32, h: u32) -> usize {
    ZOOM_STEPS
        .iter()
        .rposition(|s| w as f32 * s <= 560.0 && h as f32 * s <= 420.0)
        .unwrap_or(0)
}

fn set_status(state: &mut State, msg: impl Into<String>, error: bool) {
    state.status = msg.into();
    state.has_error = error;
}

/// Install a freshly loaded document as the panel base +
/// session (common to the authored-sidecar and meta-only
/// import paths in `sync_load`).
fn adopt_loaded_doc(state: &mut State, doc: SpriteDocument) {
    state.derived_only = doc.derived_only;
    state.base_revision = sprite_revision(&doc);
    state.base = Some(doc.clone());
    state.frame = 0;
    state.layer = doc
        .frames
        .first()
        .map_or(0, |f| f.layers.len().saturating_sub(1));
    state.cursor = (0, 0);
    state.zoom_idx = fit_zoom_idx(doc.width, doc.height);
    state.uploaded_size = (0, 0);
    state.session = Some(SpriteSession::new(doc));
}

/// Load (or clear) the session for the current selection.
/// Returns true when the loaded source changed. A missing or
/// broken sidecar names its path in the status and leaves any
/// previous session unloaded — painting stays disabled and no
/// file is touched (AC3 negative control).
fn sync_load(
    state: &mut State,
    project_dir: &Path,
    entity_id: Option<&str>,
    asset_ref: Option<&str>,
) {
    let key = match (entity_id, asset_ref) {
        (Some(id), Some(asset)) if !asset.is_empty() => format!("{id}|{asset}"),
        _ => String::new(),
    };
    if state.loaded_key.as_deref() == Some(key.as_str()) {
        return;
    }
    state.loaded_key = Some(key.clone());
    state.session = None;
    state.base = None;
    state.meta_only = false;
    state.meta_path.clear();
    state.image = None;
    state.stroke.clear();
    state.stroke_last = None;
    if key.is_empty() {
        state.asset_ref.clear();
        if entity_id.is_some() {
            set_status(
                state,
                "La entidad seleccionada no tiene recurso sprite (asset vacio): elige otra entidad con imagen.",
                true,
            );
        } else {
            set_status(
                state,
                "Sin seleccion: elige una entidad con sprite en Escena (tecla 1) y vuelve aqui.",
                false,
            );
        }
        state.dirty_display = true;
        return;
    }
    let asset = asset_ref.unwrap();
    let (png, sidecar) = resolve_asset(project_dir, asset);
    let meta_path = meta_path_for(&png);
    state.png = png.clone();
    state.sidecar = sidecar.clone();
    state.meta_path = meta_path.clone();
    state.asset_ref = asset.to_owned();
    // Meta-only convention (TASK-820 load fix; unlocks UI-S12
    // of TASK-815): a PNG whose only sidecar is the import
    // provenance `<png>.meta.json` (Islas/stanley) has no
    // authored `.sprite.json` to load. Import the bare PNG in
    // memory as a derived single-frame document (the
    // `sprite_cli` sheet import, `derived_only` by
    // construction): the canvas shows the PNG, the existing
    // asset identity (entity asset ref + resolved PNG/meta
    // paths) is conserved and nothing is invented or written
    // — the `.sprite.json` appears only on an explicit
    // Regenerate (see `regenerate`).
    let meta_only = !sidecar.exists() && png.exists() && meta_path.exists();
    if meta_only {
        match import_sprite_sheet_file(&png, 1, 1, DEFAULT_SPRITE_FPS) {
            Ok(doc) => {
                state.meta_only = true;
                adopt_loaded_doc(state, doc);
                set_status(
                    state,
                    format!(
                        "Fuente derivada cargada: {} con {} (sin {}): {}x{} de una hoja, sin capas autorales. Nada escrito al cargar; al regenerar se creara {} explicitamente.",
                        png.display(),
                        meta_path.display(),
                        sidecar.display(),
                        state.session.as_ref().unwrap().doc.width,
                        state.session.as_ref().unwrap().doc.height,
                        sidecar.display(),
                    ),
                    false,
                );
            }
            Err(e) => {
                set_status(
                    state,
                    format!(
                        "Fuente sprite no editable en {} (meta {}): {} - el ultimo PNG valido queda intacto; la escena no se modifica.",
                        png.display(),
                        meta_path.display(),
                        e,
                    ),
                    true,
                );
            }
        }
        state.dirty_display = true;
        return;
    }
    match load_sprite_sidecar(&sidecar) {
        Ok(doc) => {
            adopt_loaded_doc(state, doc);
            let suffix = if state.derived_only {
                " - derivado de hoja (sin capas autorales)"
            } else {
                ""
            };
            set_status(
                state,
                format!(
                    "Fuente cargada: {} - {}x{}{suffix}. Pinta y pulsa Regenerar PNG.",
                    sidecar.display(),
                    state.session.as_ref().unwrap().doc.width,
                    state.session.as_ref().unwrap().doc.height,
                ),
                false,
            );
        }
        Err(e) => {
            let missing = !sidecar.exists();
            set_status(
                state,
                format!(
                    "{}: {} — el ultimo PNG valido queda intacto; la escena no se modifica.",
                    if missing {
                        format!("Fuente sprite no encontrada en {}", sidecar.display())
                    } else {
                        format!("Fuente sprite no editable en {}", sidecar.display())
                    },
                    e,
                ),
                true,
            );
        }
    }
    state.dirty_display = true;
}

/// Regenerate the flattened PNG (and rewrite the sidecar in
/// place, identity conserved) from the session delta through
/// the guarded service. On success the session reloads from the
/// read-back document (history reset, base revision advanced);
/// on any rejection the files are untouched (service contract)
/// and the local session is kept so the user can reload or fix
/// the source. Returns the status line shown to the user.
fn regenerate(state: &mut State, project_dir: &Path) -> Result<String, String> {
    let (base, current) = match (&state.base, state.session.as_ref()) {
        (Some(b), Some(s)) => (b.clone(), s.doc.clone()),
        _ => return Err("Sin fuente sprite cargada: nada que regenerar.".to_owned()),
    };
    let ops = pending_ops(&base, &current)?;
    // Meta-only source: the first explicit Regenerate creates
    // the authored-convention sidecar (`<stem>.sprite.json`,
    // the `default_sidecar_path` site every sprite_cli export
    // uses) from the imported base, then the normal guarded
    // service path rewrites the PNG+sidecar pair. Loading
    // alone never writes it, and the success status line
    // below names the created file — never silent.
    let mut created_sidecar = false;
    if state.meta_only && !state.sidecar.exists() {
        save_sprite_sidecar(&base, &state.sidecar).map_err(|e| {
            format!(
                "Regenerar fallo: no se pudo crear el sidecar sprite {} desde la fuente derivada {}: {e} - PNG y meta quedan sin cambios.",
                state.sidecar.display(),
                state.meta_path.display()
            )
        })?;
        state.meta_only = false;
        created_sidecar = true;
    }
    let export_frame = state.frame.min(current.frames.len().saturating_sub(1));
    let png_out = png_out_for(
        &state.sidecar,
        &state.png,
        current.frames.len(),
        export_frame,
    );
    let outcome = regenerate_sprite_frame(&SpriteRegenerateRequest {
        project_dir,
        sprite: &state.sidecar,
        ops: &ops,
        export_frame,
        expected_revision: Some(&state.base_revision),
        png_out: &png_out,
    })
    .map_err(|e| format!("Regenerar fallo: {e} — PNG y fuente quedan sin cambios."))?;
    // Reload from the verified read-back so panel, sidecar and
    // PNG describe exactly the same document (AC2 reopen leg).
    match load_sprite_sidecar(&state.sidecar) {
        Ok(doc) => {
            state.meta_only = false;
            state.derived_only = doc.derived_only;
            state.base = Some(doc.clone());
            state.session = Some(SpriteSession::new(doc));
        }
        Err(_) => {
            state.base_revision = outcome.revision_after.clone();
        }
    }
    state.base_revision = outcome.revision_after.clone();
    clamp_frame_layer(state);
    state.stroke.clear();
    state.stroke_last = None;
    state.dirty_display = true;
    Ok(format!(
        "Regenerado: {} - fotograma {} - {} op(s) - revision {}... - pixeles {}...{}{}{}",
        outcome.png_path.display(),
        outcome.export_frame + 1,
        outcome.ops_applied,
        short(&outcome.revision_after),
        short(&outcome.pixels_hash),
        if outcome.derived_only {
            " - fuente derivada (no autoral multicapa)"
        } else {
            ""
        },
        if created_sidecar {
            format!(
                " - sidecar sprite creado explicitamente en {}",
                state.sidecar.display()
            )
        } else {
            String::new()
        },
        if ops.is_empty() {
            " - sin cambios pendientes"
        } else {
            ""
        },
    ))
}

// ── TASK-821 (E2-02): guarded atlas repack in the native
// window. The mutation core lives in the integrated service
// (`editor_application::atlas_repack`): preview is pure and
// stores its CAS tokens here; confirm re-checks them against
// the live document, remaps clip frame rects by piece
// identity and publishes sources+plan+clips as one unit; the
// returned transaction undoes/redoes that unit whole. Every
// rejection names its cause and leaves the live atlas, the
// clips and both files untouched (service contract).

/// Margin candidates cycled by the panel (UI-T15 steps).
const MARGIN_STEPS: [u32; 5] = [0, 2, 8, 12, 16];

fn repack_finish(state: &mut State, line: String, error: bool) {
    state.repack_line.clone_from(&line);
    set_status(state, line, error);
}

fn candidate_padding(state: &State, doc: &SceneDocument) -> u32 {
    state
        .repack_padding
        .unwrap_or_else(|| doc.atlas_studio().map_or(0, |s| s.options.padding))
}

fn build_repack_request(
    doc: &SceneDocument,
    padding: Option<u32>,
) -> Result<RepackRequest, String> {
    let atlas = doc.atlas_studio().ok_or_else(|| {
        "Este documento no tiene estado de atlas ('atlas_studio' ausente): no hay atlas que reempaquetar; nada se escribio.".to_owned()
    })?;
    let mut options = atlas.options.clone();
    if let Some(p) = padding {
        options.padding = p;
    }
    Ok(RepackRequest {
        sources: atlas.sources.clone(),
        options,
    })
}

fn repack_preview_summary(preview: &RepackPreview) -> String {
    let moved = preview.pieces.iter().filter(|p| p.moved).count();
    let resized = preview.pieces.iter().filter(|p| p.resized).count();
    let clips = if preview.affected_clips.is_empty() {
        "ninguno".to_owned()
    } else {
        preview
            .affected_clips
            .iter()
            .map(|c| {
                format!(
                    "{} ({} fotograma/s)",
                    c.name,
                    c.frame_indices.len() + c.removed_frame_indices.len()
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let dangling = if preview.unmapped_frames.is_empty() {
        "sin referencias colgantes".to_owned()
    } else {
        format!(
            "ATENCION: {} fotograma/s quedarian sin pieza ({} primero)",
            preview.unmapped_frames.len(),
            preview
                .unmapped_frames
                .first()
                .map_or_else(String::new, |u| format!("{}:{}", u.clip, u.frame_index))
        )
    };
    format!(
        "Vista previa repack (margen {} px): {} de {} pieza(s) se mueven, {} cambian de tamano - clips afectados: {clips} - {dangling} - ocupacion {:.1}% -> {:.1}% - laminas {} -> {}. Nada escrito todavia.",
        preview.padding,
        moved,
        preview.pieces.len(),
        resized,
        preview.old_occupancy * 100.0,
        preview.new_occupancy * 100.0,
        preview.old_sheets.len(),
        preview.new_sheets.len(),
    )
}

/// Pure preview over the live document: trial-packs the
/// candidate (current sources under the candidate margin) and
/// stores the preview with its CAS tokens. The document and
/// every file stay untouched; the summary line is what the
/// author confirms against.
fn preview_repack(state: &mut State, doc: &SceneDocument) -> Result<String, String> {
    let request = build_repack_request(doc, state.repack_padding)?;
    let preview = preview_atlas_repack(doc, request).map_err(|e| {
        format!("Vista previa de reempaquetado rechazada: {e} - el atlas vigente no cambio.")
    })?;
    let line = repack_preview_summary(&preview);
    state.repack_preview = Some(preview);
    Ok(line)
}

/// Every clip frame rect must resolve to a rect of the stored
/// plan. Returns (resolved frames, clips). A dangling rect is
/// named with its clip and frame index — never silently ok.
fn verify_clip_refs(doc: &SceneDocument) -> Result<(usize, usize), String> {
    let atlas = doc
        .atlas_studio()
        .ok_or_else(|| "verificacion: el documento ya no tiene atlas".to_owned())?;
    let plan = atlas
        .plan
        .as_ref()
        .ok_or_else(|| "verificacion: el atlas no tiene plan empaquetado".to_owned())?;
    let rects: std::collections::HashSet<(u32, u32, u32, u32)> = plan
        .frames
        .iter()
        .map(|f| {
            (
                f.atlas_rect.x,
                f.atlas_rect.y,
                f.atlas_rect.w,
                f.atlas_rect.h,
            )
        })
        .collect();
    let clips = doc.animation_clips();
    let mut resolved = 0usize;
    let mut dangling: Vec<String> = Vec::new();
    for clip in &clips {
        for (i, rect) in clip.frames.iter().enumerate() {
            if rects.contains(&(rect.x, rect.y, rect.w, rect.h)) {
                resolved += 1;
            } else {
                dangling.push(format!("{}:{}", clip.name, i));
            }
        }
    }
    if dangling.is_empty() {
        Ok((resolved, clips.len()))
    } else {
        Err(format!(
            "{} fotograma/s de clip no resuelven en el plan: {}",
            dangling.len(),
            dangling.join(", ")
        ))
    }
}

fn moved_count(preview: &RepackPreview) -> usize {
    preview
        .pieces
        .iter()
        .filter(|p| p.moved || p.resized)
        .count()
}

/// Confirm the stored preview into `doc` through the service.
/// On success the transaction is kept for one-action undo /
/// redo and every clip reference is verified against the new
/// plan before success is reported.
fn apply_confirm_repack(state: &mut State, doc: &mut SceneDocument) -> Result<String, String> {
    let Some(preview) = state.repack_preview.take() else {
        return Err(
            "Sin vista previa de reempaquetado: pulsa antes «Reempaquetar: vista previa» (Alt+R). Nada se escribio."
                .to_owned(),
        );
    };
    let affected = preview.affected_clips.len();
    let moved = moved_count(&preview);
    let outcome = confirm_atlas_repack(doc, preview).map_err(|e| {
        format!(
            "Confirmacion de reempaquetado rechazada: {e} - el atlas y los clips vigentes no cambiaron; vuelve a previsualizar (Alt+R)."
        )
    })?;
    state.repack_txn = Some(outcome.transaction);
    match verify_clip_refs(doc) {
        Ok((frames, clips)) => Ok(format!(
            "Reempaquetado confirmado: {} pieza(s) reubicada(s), {} clip(s) remapeado(s) - referencias verificadas: {frames} fotograma(s) en {clips} clip(s) resuelven en el nuevo plan (ningun clip roto). Deshacer repack (Alt+Z) revierte atlas y referencias como una accion.",
            moved, affected
        )),
        Err(cause) => Err(format!(
            "Reempaquetado aplicado pero la verificacion fallo: {cause} - deshaz el repack (Alt+Z) para restaurar el atlas vigente."
        )),
    }
}

fn apply_undo_repack(state: &mut State, doc: &mut SceneDocument) -> Result<String, String> {
    let Some(txn) = state.repack_txn.as_ref() else {
        return Err(
            "Nada que deshacer del reempaquetado: ningun repack confirmado en esta sesion."
                .to_owned(),
        );
    };
    undo_atlas_repack(doc, txn);
    match verify_clip_refs(doc) {
        Ok((frames, clips)) => Ok(format!(
            "Reempaquetado deshecho como una accion (fuente, pivote, paginas y referencias) - referencias verificadas: {frames} fotograma(s) en {clips} clip(s)."
        )),
        Err(cause) => Err(format!(
            "Reempaquetado deshecho pero la verificacion fallo: {cause}"
        )),
    }
}

fn apply_redo_repack(state: &mut State, doc: &mut SceneDocument) -> Result<String, String> {
    let Some(txn) = state.repack_txn.as_ref() else {
        return Err(
            "Nada que rehacer del reempaquetado: ningun repack confirmado en esta sesion."
                .to_owned(),
        );
    };
    redo_atlas_repack(doc, txn);
    match verify_clip_refs(doc) {
        Ok((frames, clips)) => Ok(format!(
            "Reempaquetado rehecho (mismos rectangulos y referencias) - referencias verificadas: {frames} fotograma(s) en {clips} clip(s)."
        )),
        Err(cause) => Err(format!(
            "Reempaquetado rehecho pero la verificacion fallo: {cause}"
        )),
    }
}

/// Cycle the candidate margin (UI-T15 steps). A stored preview
/// was computed under the previous margin, so it is discarded:
/// confirming always requires a fresh preview of what applies.
fn cycle_padding(state: &mut State, doc: &SceneDocument) -> String {
    let current = candidate_padding(state, doc);
    let next = match MARGIN_STEPS.iter().position(|&p| p == current) {
        Some(i) => MARGIN_STEPS[(i + 1) % MARGIN_STEPS.len()],
        None => MARGIN_STEPS[0],
    };
    state.repack_padding = Some(next);
    state.repack_preview = None;
    format!(
        "Margen candidato: {next} px por lado (vista previa anterior descartada; previsualiza de nuevo con Alt+R)."
    )
}

/// Mirror the two document keys a repack rewrites into the
/// Studio JSON projection (the save/draft source of truth),
/// exactly as stored in the document — no re-serialization, so
/// nothing the service did not touch can drift — then mark
/// dirty and autosave the interruption draft, like the
/// animation lane does after a clip edit.
fn mirror_repack_keys(studio: &mut Studio) {
    for key in [ATLAS_STUDIO_KEY, ANIMATION_CLIPS_KEY] {
        match studio.doc.extension_data.get(key).cloned() {
            Some(value) => {
                if let Some(root) = studio.json.as_object_mut() {
                    root.insert(key.to_owned(), value);
                }
            }
            None => {
                if let Some(root) = studio.json.as_object_mut() {
                    root.remove(key);
                }
            }
        }
    }
    studio.refresh_dirty();
    studio.autosave_draft();
}

fn confirm_repack(state: &mut State, studio: &mut Studio) -> Result<String, String> {
    let result = apply_confirm_repack(state, &mut studio.doc);
    // A stored transaction means the document moved even if
    // post-verification failed: keep the JSON projection in
    // sync so no later save can resurrect the old atlas.
    if state.repack_txn.is_some() {
        mirror_repack_keys(studio);
    }
    result
}

fn undo_repack(state: &mut State, studio: &mut Studio) -> Result<String, String> {
    let result = apply_undo_repack(state, &mut studio.doc);
    if result.is_ok() {
        mirror_repack_keys(studio);
    }
    result
}

fn redo_repack(state: &mut State, studio: &mut Studio) -> Result<String, String> {
    let result = apply_redo_repack(state, &mut studio.doc);
    if result.is_ok() {
        mirror_repack_keys(studio);
    }
    result
}

fn short(s: &str) -> &str {
    &s[..s.len().min(10)]
}

fn clamp_frame_layer(state: &mut State) {
    let Some(session) = state.session.as_ref() else {
        return;
    };
    let frames = session.doc.frames.len();
    if frames == 0 {
        return;
    }
    state.frame = state.frame.min(frames - 1);
    let layers = session.doc.frames[state.frame].layers.len();
    if layers > 0 {
        state.layer = state.layer.min(layers - 1);
    }
}

/// One brush dab at a source pixel with the active tool/color.
fn dab(state: &State, frame: usize, layer: usize, x: i32, y: i32) -> SpriteOp {
    match state.tool {
        Tool::Pencil => SpriteOp::Paint {
            frame,
            layer,
            x,
            y,
            color: state.color(),
            brush: BRUSH_1PX,
        },
        Tool::Eraser => SpriteOp::Erase {
            frame,
            layer,
            x,
            y,
            brush: BRUSH_1PX,
        },
    }
}

/// Confirm buffered/keyboard dabs as ONE history entry (empty is
/// a no-op: no history entry, no revision change).
fn commit_dabs(state: &mut State, dabs: Vec<SpriteOp>) -> Result<(), String> {
    if dabs.is_empty() {
        return Ok(());
    }
    let Some(session) = state.session.as_mut() else {
        return Err("Sin fuente sprite cargada.".to_owned());
    };
    session
        .apply_stroke(dabs)
        .map_err(|e| format!("No se pudo aplicar el trazo: {e}"))?;
    state.dirty_display = true;
    Ok(())
}

fn apply_op_status(state: &mut State, op: SpriteOp) -> Result<(), String> {
    let Some(session) = state.session.as_mut() else {
        return Err("Sin fuente sprite cargada.".to_owned());
    };
    session
        .apply(op)
        .map_err(|e| format!("No se pudo aplicar: {e}"))?;
    state.dirty_display = true;
    Ok(())
}

// ── Panel construction (spawned once by `studio_ui::setup`) ──

fn sprite_button(kind: Kind, label: &str) -> impl Bundle {
    (
        Button(kind),
        BorderColor::DEFAULT,
        Hovered::default(),
        Pickable::default(),
        Node {
            padding: UiRect::axes(px(10), px(6)),
            border_radius: BorderRadius::all(px(5)),
            ..default()
        },
        BackgroundColor(super::BUTTON),
        children![super::text(label, 13., super::INK)],
    )
}

fn button_row() -> Node {
    Node {
        width: percent(100),
        flex_direction: FlexDirection::Row,
        column_gap: px(6),
        row_gap: px(6),
        flex_wrap: FlexWrap::Wrap,
        align_items: AlignItems::Center,
        ..default()
    }
}

/// The space-2 panel root: same `SpaceShell(SpriteAtlas)`
/// marker and chrome shape as the placeholder it replaces, so
/// `refresh` visibility and the 819 shell/display contract are
/// unchanged. Children are static chrome (rows rebuilt never):
/// canvas size, swatch tints and every label are refreshed by
/// [`tick`] from `State` only when their value changes.
pub(super) fn panel() -> impl Bundle {
    (
        super::SpaceShell(super::StudioSpace::SpriteAtlas),
        Hovered::default(),
        Pickable::default(),
        Node {
            display: Display::None,
            flex_grow: 1.0,
            flex_direction: FlexDirection::Column,
            padding: UiRect::axes(px(16), px(16)),
            row_gap: px(8),
            ..default()
        },
        BackgroundColor(super::PANEL),
        children![
            (
                Label(LabelKind::Title),
                super::text("Sprite y Atlas", 20., super::INK)
            ),
            (
                Label(LabelKind::Info),
                Node {
                    width: percent(100),
                    ..default()
                },
                super::text("", 13., super::INK)
            ),
            (
                Canvas,
                ImageNode::default(),
                Node {
                    width: px(320),
                    height: px(240),
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(Color::srgb(0.16, 0.16, 0.18)),
                Pickable::default(),
            ),
            (
                button_row(),
                children![
                    sprite_button(Kind::PrevFrame, "< Fotograma"),
                    sprite_button(Kind::NextFrame, "Fotograma >"),
                    sprite_button(Kind::PrevLayer, "Capa -"),
                    sprite_button(Kind::NextLayer, "Capa +"),
                    sprite_button(Kind::ToggleLayerVisible, "Ojo: capa"),
                ],
            ),
            (
                button_row(),
                children![
                    sprite_button(Kind::Pencil, "Lapiz (P)"),
                    sprite_button(Kind::Eraser, "Goma (E)"),
                    sprite_button(Kind::Swatch(0), "   "),
                    sprite_button(Kind::Swatch(1), "   "),
                    sprite_button(Kind::Swatch(2), "   "),
                    sprite_button(Kind::Swatch(3), "   "),
                    sprite_button(Kind::Swatch(4), "   "),
                    sprite_button(Kind::Swatch(5), "   "),
                    sprite_button(Kind::Undo, "Deshacer sprite"),
                    sprite_button(Kind::Redo, "Rehacer sprite"),
                ],
            ),
            (
                button_row(),
                children![
                    sprite_button(Kind::Regenerate, "Regenerar PNG (R)"),
                    sprite_button(Kind::Reload, "Recargar fuente"),
                    sprite_button(Kind::ZoomOut, "Zoom -"),
                    sprite_button(Kind::ZoomIn, "Zoom +"),
                ],
            ),
            (
                button_row(),
                children![
                    sprite_button(Kind::RepackPreviewBtn, "Reempaquetar: vista previa (Alt+R)"),
                    sprite_button(Kind::MarginCycle, "Margen: ciclar (M)"),
                    sprite_button(Kind::RepackConfirm, "Confirmar repack (Alt+C)"),
                ],
            ),
            (
                button_row(),
                children![
                    sprite_button(Kind::RepackUndo, "Deshacer repack (Alt+Z)"),
                    sprite_button(Kind::RepackRedo, "Rehacer repack (Alt+Y)"),
                ],
            ),
            (
                Label(LabelKind::Repack),
                Node {
                    width: percent(100),
                    ..default()
                },
                super::text("", 12., super::INK)
            ),
            super::text(
                "Arrastrar: pintar (soltar fuera cancela) - Flechas: cursor - P pintar - E borrar - [ ] capa - , . fotograma - V ojo - Ctrl+Z/Y deshacer/rehacer sprite - 5..0 paleta - Repack: Alt+R vista previa, M margen, Alt+C confirmar, Alt+Z/Y deshacer/rehacer repack - 1 vuelve a Escena",
                12.,
                super::HINT
            ),
            (
                Label(LabelKind::Status),
                Node {
                    width: percent(100),
                    margin: UiRect {
                        top: Val::Auto,
                        ..default()
                    },
                    ..default()
                },
                super::text("", 13., super::HINT)
            ),
        ],
    )
}

/// Per-frame space-2 logic, called from the bounded
/// `studio_ui::input` branch while `SpriteAtlas` is active
/// (and never in Escena, Animacion or Rigging). Owns no
/// `Action`: every effect lands in `State`, the canvas image
/// or — only on Regenerate/Reload — the project files through
/// the guarded sprite service.
#[allow(clippy::too_many_arguments)]
pub(super) fn tick(
    mut state: Option<ResMut<State>>,
    studio: &mut super::super::Studio,
    project_dir: &Path,
    keys: &ButtonInput<KeyCode>,
    mouse: &ButtonInput<MouseButton>,
    cursor: Option<(Vec2, f32)>,
    editing: bool,
    clicked: Option<Kind>,
    images: &mut Assets<Image>,
    mut canvas: Query<(
        &Canvas,
        &ComputedNode,
        &UiGlobalTransform,
        &mut ImageNode,
        &mut Node,
    )>,
    mut labels: Query<(&Label, &mut Text)>,
) {
    let Some(state) = state.as_deref_mut() else {
        return;
    };
    // Selection → (entity id, sprite asset ref) from the scene
    // document (the same Sprite2D reading `refresh` uses).
    let (entity_id, asset_ref): (Option<String>, Option<String>) =
        studio.selected_entity().map_or((None, None), |e| {
            let id = e["id"].as_str().map(ToOwned::to_owned);
            let asset = e["components"]
                .as_array()
                .and_then(|cs| {
                    cs.iter()
                        .find(|c| c["type_id"] == "editor.Sprite2D")
                        .and_then(|c| c.pointer("/values/asset"))
                        .and_then(|v| v.as_str())
                })
                .map(ToOwned::to_owned);
            (id, asset)
        });
    sync_load(
        state,
        project_dir,
        entity_id.as_deref(),
        asset_ref.as_deref(),
    );
    let has_session = state.session.is_some();

    // ── Panel button clicks (captured in the input loop) ──
    match clicked {
        Some(Kind::Regenerate) => match regenerate(state, project_dir) {
            Ok(line) => set_status(state, line, false),
            Err(e) => set_status(state, e, true),
        },
        Some(Kind::Reload) => {
            state.loaded_key = None;
            sync_load(
                state,
                project_dir,
                entity_id.as_deref(),
                asset_ref.as_deref(),
            );
        }
        Some(Kind::Undo) if has_session => match state.session.as_mut().unwrap().undo() {
            Ok(()) => state.dirty_display = true,
            Err(e) => set_status(state, format!("Nada que deshacer en el sprite: {e}"), true),
        },
        Some(Kind::Redo) if has_session => match state.session.as_mut().unwrap().redo() {
            Ok(()) => state.dirty_display = true,
            Err(e) => set_status(state, format!("Nada que rehacer en el sprite: {e}"), true),
        },
        Some(Kind::PrevFrame) if has_session => {
            state.frame = state.frame.saturating_sub(1);
            state.dirty_display = true;
        }
        Some(Kind::NextFrame) if has_session => {
            state.frame += 1;
            state.dirty_display = true;
        }
        Some(Kind::PrevLayer) if has_session => {
            state.layer = state.layer.saturating_sub(1);
        }
        Some(Kind::NextLayer) if has_session => {
            state.layer += 1;
        }
        Some(Kind::ToggleLayerVisible) if has_session => {
            clamp_frame_layer(state);
            let visible =
                state.session.as_ref().unwrap().doc.frames[state.frame].layers[state.layer].visible;
            if let Err(e) = apply_op_status(
                state,
                SpriteOp::SetLayerVisible {
                    frame: state.frame,
                    layer: state.layer,
                    visible: !visible,
                },
            ) {
                set_status(state, e, true);
            }
        }
        Some(Kind::Pencil) => state.tool = Tool::Pencil,
        Some(Kind::Eraser) => state.tool = Tool::Eraser,
        Some(Kind::Swatch(i)) => {
            state.color = state.palette_color(i);
            state.tool = Tool::Pencil;
        }
        Some(Kind::ZoomIn) => {
            state.zoom_idx = (state.zoom_idx + 1).min(ZOOM_STEPS.len() - 1);
        }
        Some(Kind::ZoomOut) => {
            state.zoom_idx = state.zoom_idx.saturating_sub(1);
        }
        // TASK-821: doc-level repack (never touches the sprite
        // session/files). Confirm/undo/redo mutate the live
        // document through the service and mirror both keys.
        Some(Kind::RepackPreviewBtn) => match preview_repack(state, &studio.doc) {
            Ok(line) => repack_finish(state, line, false),
            Err(e) => repack_finish(state, e, true),
        },
        Some(Kind::MarginCycle) => {
            let line = cycle_padding(state, &studio.doc);
            repack_finish(state, line, false);
        }
        Some(Kind::RepackConfirm) => match confirm_repack(state, studio) {
            Ok(line) => repack_finish(state, line, false),
            Err(e) => repack_finish(state, e, true),
        },
        Some(Kind::RepackUndo) => match undo_repack(state, studio) {
            Ok(line) => repack_finish(state, line, false),
            Err(e) => repack_finish(state, e, true),
        },
        Some(Kind::RepackRedo) => match redo_repack(state, studio) {
            Ok(line) => repack_finish(state, line, false),
            Err(e) => repack_finish(state, e, true),
        },
        _ => {}
    }
    // Reload may have dropped the session (broken source): the
    // keyboard block must not trust the pre-click snapshot.
    let has_session = state.session.is_some();
    if has_session {
        clamp_frame_layer(state);
    }

    // ── Repack keyboard (doc-level: works without a sprite
    // session; Alt+R must not also fire the sprite R below) ──
    if !editing {
        let alt = keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]);
        if alt && keys.just_pressed(KeyCode::KeyR) {
            match preview_repack(state, &studio.doc) {
                Ok(line) => repack_finish(state, line, false),
                Err(e) => repack_finish(state, e, true),
            }
        } else if alt && keys.just_pressed(KeyCode::KeyC) {
            match confirm_repack(state, studio) {
                Ok(line) => repack_finish(state, line, false),
                Err(e) => repack_finish(state, e, true),
            }
        } else if alt && keys.just_pressed(KeyCode::KeyZ) {
            match undo_repack(state, studio) {
                Ok(line) => repack_finish(state, line, false),
                Err(e) => repack_finish(state, e, true),
            }
        } else if alt && keys.just_pressed(KeyCode::KeyY) {
            match redo_repack(state, studio) {
                Ok(line) => repack_finish(state, line, false),
                Err(e) => repack_finish(state, e, true),
            }
        } else if keys.just_pressed(KeyCode::KeyM) {
            let line = cycle_padding(state, &studio.doc);
            repack_finish(state, line, false);
        }
    }

    // ── Keyboard painting (field edits own the keyboard) ──
    if has_session && !editing {
        let ctrl = keys.any_pressed([
            KeyCode::ControlLeft,
            KeyCode::ControlRight,
            KeyCode::SuperLeft,
            KeyCode::SuperRight,
        ]);
        let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
        let alt = keys.any_pressed([KeyCode::AltLeft, KeyCode::AltRight]);
        let (w, h) = {
            let doc = &state.session.as_ref().unwrap().doc;
            (doc.width as i32, doc.height as i32)
        };
        let mut moved = false;
        if keys.just_pressed(KeyCode::ArrowLeft) {
            state.cursor.0 = (state.cursor.0 - 1).max(0);
            moved = true;
        }
        if keys.just_pressed(KeyCode::ArrowRight) {
            state.cursor.0 = (state.cursor.0 + 1).min(w - 1);
            moved = true;
        }
        if keys.just_pressed(KeyCode::ArrowUp) {
            state.cursor.1 = (state.cursor.1 - 1).max(0);
            moved = true;
        }
        if keys.just_pressed(KeyCode::ArrowDown) {
            state.cursor.1 = (state.cursor.1 + 1).min(h - 1);
            moved = true;
        }
        if moved {
            state.dirty_display = true;
        }
        if ctrl && keys.just_pressed(KeyCode::KeyZ) && !shift {
            if let Err(e) = state.session.as_mut().unwrap().undo() {
                set_status(state, format!("Nada que deshacer en el sprite: {e}"), true);
            } else {
                state.dirty_display = true;
            }
        } else if ctrl
            && (keys.just_pressed(KeyCode::KeyY) || (shift && keys.just_pressed(KeyCode::KeyZ)))
        {
            if let Err(e) = state.session.as_mut().unwrap().redo() {
                set_status(state, format!("Nada que rehacer en el sprite: {e}"), true);
            } else {
                state.dirty_display = true;
            }
        } else if keys.just_pressed(KeyCode::KeyP) {
            state.tool = Tool::Pencil;
            let d = dab(
                state,
                state.frame,
                state.layer,
                state.cursor.0,
                state.cursor.1,
            );
            if let Err(e) = commit_dabs(state, vec![d]) {
                set_status(state, e, true);
            }
        } else if keys.just_pressed(KeyCode::KeyE) {
            state.tool = Tool::Eraser;
            let d = dab(
                state,
                state.frame,
                state.layer,
                state.cursor.0,
                state.cursor.1,
            );
            if let Err(e) = commit_dabs(state, vec![d]) {
                set_status(state, e, true);
            }
        } else if keys.just_pressed(KeyCode::BracketLeft) {
            state.layer = state.layer.saturating_sub(1);
        } else if keys.just_pressed(KeyCode::BracketRight) {
            state.layer += 1;
            clamp_frame_layer(state);
        } else if keys.just_pressed(KeyCode::Comma) {
            state.frame = state.frame.saturating_sub(1);
            clamp_frame_layer(state);
            state.dirty_display = true;
        } else if keys.just_pressed(KeyCode::Period) {
            state.frame += 1;
            clamp_frame_layer(state);
            state.dirty_display = true;
        } else if keys.just_pressed(KeyCode::KeyV) {
            let visible =
                state.session.as_ref().unwrap().doc.frames[state.frame].layers[state.layer].visible;
            if let Err(e) = apply_op_status(
                state,
                SpriteOp::SetLayerVisible {
                    frame: state.frame,
                    layer: state.layer,
                    visible: !visible,
                },
            ) {
                set_status(state, e, true);
            }
        } else if keys.just_pressed(KeyCode::Equal) {
            state.zoom_idx = (state.zoom_idx + 1).min(ZOOM_STEPS.len() - 1);
        } else if keys.just_pressed(KeyCode::Minus) {
            state.zoom_idx = state.zoom_idx.saturating_sub(1);
        } else if keys.just_pressed(KeyCode::KeyR) && !alt {
            match regenerate(state, project_dir) {
                Ok(line) => set_status(state, line, false),
                Err(e) => set_status(state, e, true),
            }
        } else {
            // Palette quick keys 5..0 → slots 4..9 (1–4 switch
            // spaces in the caller and never reach here).
            for (slot, key) in [
                KeyCode::Digit5,
                KeyCode::Digit6,
                KeyCode::Digit7,
                KeyCode::Digit8,
                KeyCode::Digit9,
                KeyCode::Digit0,
            ]
            .iter()
            .enumerate()
            {
                if keys.just_pressed(*key) {
                    state.color = state.palette_color(slot + 4);
                    state.tool = Tool::Pencil;
                    break;
                }
            }
        }
    }
    tick_pointer(state, mouse, cursor, &mut canvas);
    tick_display(state, images, &mut canvas);
    tick_labels(state, &mut labels);
}

/// Pointer stroke state machine: press inside begins a buffered
/// stroke (preview only), drag extends it along 8-connected
/// segments, release inside commits as one history entry and
/// release outside cancels it whole (no pixels, no history, no
/// revision change — AC2). Right-click picks the flattened
/// color under the cursor (eyedropper, REF-ASE-13).
fn tick_pointer(
    state: &mut State,
    mouse: &ButtonInput<MouseButton>,
    cursor: Option<(Vec2, f32)>,
    canvas: &mut Query<(
        &Canvas,
        &ComputedNode,
        &UiGlobalTransform,
        &mut ImageNode,
        &mut Node,
    )>,
) {
    let Some(session) = state.session.as_ref() else {
        return;
    };
    let (w, h) = (session.doc.width, session.doc.height);
    let pixel_now = cursor.and_then(|(pos, scale)| {
        canvas.iter().next().and_then(|(_, node, transform, _, _)| {
            window_to_pixel(pos * scale, node, transform, w, h)
        })
    });
    if mouse.just_pressed(MouseButton::Right)
        && let Some((x, y)) = pixel_now
        && let Ok(flat) = state
            .session
            .as_ref()
            .unwrap()
            .doc
            .flatten_frame(state.frame)
    {
        let px = flat[(y * w + x) as usize];
        state.color = px;
        state.tool = Tool::Pencil;
        set_status(
            state,
            format!(
                "Color tomado de ({x}, {y}): #{:02X}{:02X}{:02X}{:02X}",
                px[0], px[1], px[2], px[3]
            ),
            false,
        );
        return;
    }
    if mouse.just_pressed(MouseButton::Left)
        && let Some((x, y)) = pixel_now
    {
        state.stroke.clear();
        state.stroke_frame = state.frame;
        state.stroke_layer = state.layer;
        let d = dab(state, state.frame, state.layer, x as i32, y as i32);
        state.stroke.push(d);
        state.stroke_last = Some((x as i32, y as i32));
        state.cursor = (x as i32, y as i32);
        state.dirty_display = true;
        return;
    }
    if mouse.pressed(MouseButton::Left)
        && state.stroke_last.is_some()
        && let Some((x, y)) = pixel_now
    {
        let to = (x as i32, y as i32);
        if Some(to) != state.stroke_last {
            let from = state.stroke_last.unwrap();
            for cell in segment_cells(from, to).into_iter().skip(1) {
                let d = dab(
                    state,
                    state.stroke_frame,
                    state.stroke_layer,
                    cell.0,
                    cell.1,
                );
                state.stroke.push(d);
            }
            state.stroke_last = Some(to);
            state.cursor = to;
            state.dirty_display = true;
        }
        return;
    }
    if mouse.just_released(MouseButton::Left) && state.stroke_last.is_some() {
        if pixel_now.is_some() {
            let dabs = std::mem::take(&mut state.stroke);
            if let Err(e) = commit_dabs(state, dabs) {
                set_status(state, e, true);
            }
        } else {
            state.stroke.clear();
            set_status(
                state,
                "Trazo cancelado: soltaste fuera del lienzo (sin cambios).",
                false,
            );
            state.dirty_display = true;
        }
        state.stroke_last = None;
        return;
    }
    // Leftover buffer (space switched or focus lost mid-drag):
    // never commit it later by accident.
    if state.stroke_last.is_some() && !mouse.pressed(MouseButton::Left) {
        state.stroke.clear();
        state.stroke_last = None;
        state.dirty_display = true;
    }
}

/// Upload the checker-composited flatten (or live stroke
/// preview) into the canvas `Image` asset and size the canvas
/// node from the zoom step. Runs only when `dirty_display` was
/// set by an actual edit/preview/cursor change.
fn tick_display(
    state: &mut State,
    images: &mut Assets<Image>,
    canvas: &mut Query<(
        &Canvas,
        &ComputedNode,
        &UiGlobalTransform,
        &mut ImageNode,
        &mut Node,
    )>,
) {
    let Some(session) = state.session.as_ref() else {
        if let Some((_, _, _, mut inode, _)) = canvas.iter_mut().next()
            && inode.image != ImageNode::default().image
        {
            inode.image = ImageNode::default().image;
        }
        state.image = None;
        return;
    };
    let (w, h) = (session.doc.width, session.doc.height);
    let zoom = ZOOM_STEPS[state.zoom_idx.min(ZOOM_STEPS.len() - 1)];
    if let Some((_, _, _, _, mut node)) = canvas.iter_mut().next() {
        let (want_w, want_h) = (Val::Px(w as f32 * zoom), Val::Px(h as f32 * zoom));
        if node.width != want_w {
            node.width = want_w;
        }
        if node.height != want_h {
            node.height = want_h;
        }
    }
    if !state.dirty_display {
        return;
    }
    state.dirty_display = false;
    let frame = if state.stroke_last.is_some() {
        state.stroke_frame
    } else {
        state.frame
    }
    .min(session.doc.frames.len().saturating_sub(1));
    let flat = if state.stroke_last.is_some() && !state.stroke.is_empty() {
        session
            .preview_stroke(&state.stroke, frame)
            .or_else(|_| session.doc.flatten_frame(frame))
            .unwrap_or_default()
    } else {
        session.doc.flatten_frame(frame).unwrap_or_default()
    };
    if flat.len() != (w * h) as usize {
        return;
    }
    let cur = (
        state.cursor.0.clamp(0, w as i32 - 1) as u32,
        state.cursor.1.clamp(0, h as i32 - 1) as u32,
    );
    let bytes = display_pixels(&flat, w, h, Some(cur));
    let handle = match &state.image {
        Some(existing) if state.uploaded_size == (w, h) => {
            if let Some(mut img) = images.get_mut(existing) {
                img.data = Some(bytes);
            }
            existing.clone()
        }
        _ => {
            let mut img = Image::new(
                Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                bytes,
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::default(),
            );
            img.sampler = ImageSampler::nearest();
            state.uploaded_size = (w, h);
            let created = images.add(img);
            state.image = Some(created.clone());
            created
        }
    };
    if let Some((_, _, _, mut inode, _)) = canvas.iter_mut().next()
        && inode.image != handle
    {
        inode.image = handle;
    }
}

fn tick_labels(state: &State, labels: &mut Query<(&Label, &mut Text)>) {
    let title = if state.asset_ref.is_empty() {
        "Sprite y Atlas".to_owned()
    } else if state.derived_only {
        format!(
            "Sprite y Atlas - {} (derivado: sin capas autorales)",
            state.asset_ref
        )
    } else {
        format!("Sprite y Atlas - {}", state.asset_ref)
    };
    let info = match state.session.as_ref() {
        Some(session) => {
            let doc = &session.doc;
            let frame = &doc.frames[state.frame.min(doc.frames.len().saturating_sub(1))];
            let layer = &frame.layers[state.layer.min(frame.layers.len().saturating_sub(1))];
            let tags = if doc.tags.is_empty() {
                String::new()
            } else {
                format!(
                    " - etiquetas: {}",
                    doc.tags
                        .iter()
                        .map(|t| format!("{} {}-{}", t.name, t.from + 1, t.to + 1))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            format!(
                "Entidad {} - {}x{} - fotograma {}/{} - capa {}/{} \"{}\" {} - {} - color #{:02X}{:02X}{:02X} - zoom {}x{}",
                state
                    .loaded_key
                    .as_deref()
                    .unwrap_or_default()
                    .split('|')
                    .next()
                    .unwrap_or_default(),
                doc.width,
                doc.height,
                state.frame + 1,
                doc.frames.len(),
                state.layer + 1,
                frame.layers.len(),
                layer.name,
                if layer.visible { "visible" } else { "oculta" },
                match state.tool {
                    Tool::Pencil => "Lapiz",
                    Tool::Eraser => "Goma",
                },
                state.color()[0],
                state.color()[1],
                state.color()[2],
                ZOOM_STEPS[state.zoom_idx.min(ZOOM_STEPS.len() - 1)] as u32,
                tags,
            )
        }
        None => "Sin fuente cargada.".to_owned(),
    };
    let status = if state.has_error {
        format!("Error: {}", state.status)
    } else {
        state.status.clone()
    };
    let repack = if state.repack_line.is_empty() {
        "Reempaquetado (E2-02): Alt+R previsualiza sin escribir - M cicla el margen candidato (defecto: el del documento) - Alt+C confirma y verifica las referencias de clips.".to_owned()
    } else {
        state.repack_line.clone()
    };
    for (kind, mut text) in labels.iter_mut() {
        let value = match kind.0 {
            LabelKind::Title => &title,
            LabelKind::Info => &info,
            LabelKind::Status => &status,
            LabelKind::Repack => &repack,
        };
        if text.0 != *value {
            text.0.clone_from(value);
        }
    }
}

// ─── TASK-820 tests ─────────────────────────────────────────
// Pure math (pointer/segment), session stroke semantics through
// the panel helpers, pending-op diffing, display compositing,
// load/regenerate file legs, and a headless App twin driving
// the real `input`/`refresh` systems (the 819 pattern). The
// live-window mouse/keyboard leg runs against the podman Xvfb
// harness; nothing here claims it.
#[cfg(test)]
mod tests {
    use super::*;
    use editor_application::sprite_cli::save_sprite_sidecar;
    use editor_model::sprite::{SpriteFrame, SpriteLayer, apply_op};
    use std::fs;

    /// 4x3, two frames, two layers each (base + top retouch/fx).
    fn make_doc() -> SpriteDocument {
        let mut doc = SpriteDocument::new(4, 3, 10);
        doc.frames[0].layers[0].pixels[0] = [255, 0, 0, 255];
        doc.frames[0].layers.push(SpriteLayer::new("retouch", 4, 3));
        let mut frame1 = SpriteFrame::new(250, 4, 3);
        frame1.layers[0].pixels[0] = [0, 255, 0, 255];
        frame1.layers[0].pixels[1] = [0, 0, 255, 255];
        let mut fx = SpriteLayer::new("fx", 4, 3);
        fx.pixels[6] = [255, 255, 255, 255];
        frame1.layers.push(fx);
        doc.frames.push(frame1);
        doc
    }

    fn tmp_project(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("mcode-820-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(dir.join("resources")).unwrap();
        fs::create_dir_all(dir.join("scenes")).unwrap();
        dir
    }

    #[test]
    fn pointer_pixel_center_corners_outside() {
        let (w, h) = (160, 128);
        let size = Vec2::new(480., 384.); // 3x zoom
        assert_eq!(pointer_pixel(Vec2::ZERO, size, w, h), Some((80, 64)));
        assert_eq!(
            pointer_pixel(Vec2::new(-239., -191.), size, w, h),
            Some((0, 0))
        );
        assert_eq!(
            pointer_pixel(Vec2::new(239.9, 191.9), size, w, h),
            Some((159, 127))
        );
        assert_eq!(pointer_pixel(Vec2::new(240., 0.), size, w, h), None);
        assert_eq!(pointer_pixel(Vec2::new(0., 192.), size, w, h), None);
        assert_eq!(pointer_pixel(Vec2::ZERO, Vec2::ZERO, w, h), None);
        // 1px cells at 1x: last pixel center (79.5, 63.5 in
        // center-origin local space) stays reachable.
        assert_eq!(
            pointer_pixel(Vec2::new(79.5, 63.5), Vec2::new(160., 128.), w, h),
            Some((159, 127))
        );
    }

    #[test]
    fn segment_cells_continuous_fast_trace() {
        // UI-T06 shape: X 5→15 must visit 11 continuous cells.
        let cells = segment_cells((5, 2), (15, 2));
        assert_eq!(cells.len(), 11);
        assert_eq!(cells.first(), Some(&(5, 2)));
        assert_eq!(cells.last(), Some(&(15, 2)));
        let diag = segment_cells((0, 0), (7, 3));
        assert_eq!(diag.len(), 8);
        for pair in diag.windows(2) {
            let (dx, dy) = ((pair[1].0 - pair[0].0).abs(), (pair[1].1 - pair[0].1).abs());
            assert!(dx <= 1 && dy <= 1 && (dx + dy) > 0, "gap at {pair:?}");
        }
        assert_eq!(segment_cells((3, 3), (3, 3)), vec![(3, 3)]);
        // Reverse direction (right-to-left drags) also continuous.
        let rev = segment_cells((15, 2), (5, 2));
        assert_eq!(rev.len(), 11);
        assert_eq!(rev.first(), Some(&(15, 2)));
    }

    #[test]
    fn stroke_preview_cancel_is_clean_commit_is_one_entry() {
        let mut st = State {
            session: Some(SpriteSession::new(make_doc())),
            frame: 1,
            layer: 1,
            tool: Tool::Pencil,
            color: [255, 0, 255, 255],
            ..Default::default()
        };
        let before = st.session.as_ref().unwrap().clone();
        let dabs: Vec<SpriteOp> = segment_cells((0, 0), (2, 0))
            .into_iter()
            .map(|(x, y)| dab(&st, 1, 1, x, y))
            .collect();
        // Preview (the cancel path): flatten shows the dab, the
        // session document/history/revision are untouched (AC2).
        let preview = st
            .session
            .as_ref()
            .unwrap()
            .preview_stroke(&dabs, 1)
            .unwrap();
        assert_eq!(preview[0], [255, 0, 255, 255]);
        let after_preview = st.session.as_ref().unwrap();
        assert_eq!(after_preview.doc, before.doc);
        assert_eq!(after_preview.revision, before.revision);
        assert!(after_preview.history().is_empty() && !after_preview.can_undo());
        // Commit: exactly ONE history entry for the whole stroke.
        commit_dabs(&mut st, dabs).unwrap();
        let session = st.session.as_ref().unwrap();
        assert_eq!(session.history().len(), 1);
        assert_eq!(session.doc.flatten_frame(1).unwrap()[0], [255, 0, 255, 255]);
        assert_eq!(session.doc.flatten_frame(1).unwrap()[2], [255, 0, 255, 255]);
        // Undo reverts the whole stroke; redo replays it exactly.
        st.session.as_mut().unwrap().undo().unwrap();
        assert_eq!(st.session.as_ref().unwrap().doc, before.doc);
        st.session.as_mut().unwrap().redo().unwrap();
        assert_eq!(
            st.session.as_ref().unwrap().doc.flatten_frame(1).unwrap()[1],
            [255, 0, 255, 255]
        );
        // Frame 0 never changed (AC1 isolation).
        assert_eq!(
            st.session.as_ref().unwrap().doc.flatten_frame(0).unwrap(),
            before.doc.flatten_frame(0).unwrap()
        );
    }

    #[test]
    fn pending_ops_replay_exactly_and_undo_shrinks_delta() {
        let base = make_doc();
        let mut session = SpriteSession::new(base.clone());
        session
            .apply_stroke(vec![SpriteOp::Paint {
                frame: 1,
                layer: 1,
                x: 3,
                y: 2,
                color: [255, 0, 255, 255],
                brush: BRUSH_1PX,
            }])
            .unwrap();
        session
            .apply(SpriteOp::SetLayerVisible {
                frame: 1,
                layer: 0,
                visible: false,
            })
            .unwrap();
        let ops = pending_ops(&base, &session.doc).unwrap();
        assert!(
            ops.iter().any(|o| matches!(
                o,
                SpriteOp::SetLayerVisible {
                    frame: 1,
                    layer: 0,
                    visible: false
                }
            )),
            "visibility delta missing: {ops:?}"
        );
        let mut replay = base.clone();
        for op in &ops {
            apply_op(&mut replay, op, None).unwrap();
        }
        assert_eq!(
            replay, session.doc,
            "delta replay must reproduce the session doc"
        );
        // Undo the visibility toggle: the delta loses exactly it.
        session.undo().unwrap();
        let ops2 = pending_ops(&base, &session.doc).unwrap();
        assert!(
            !ops2
                .iter()
                .any(|o| matches!(o, SpriteOp::SetLayerVisible { .. }))
        );
        assert_eq!(ops2.len(), 1, "only the paint remains: {ops2:?}");
        session.undo().unwrap();
        assert!(pending_ops(&base, &session.doc).unwrap().is_empty());
    }

    #[test]
    fn display_pixels_checker_cursor_and_opaque() {
        let flat: Vec<RgbaPixel> = vec![
            [0, 0, 0, 0],         // transparent -> bright checker
            [255, 0, 0, 255],     // opaque (cursor sits here)
            [255, 255, 255, 128], // translucent -> blended over checker
            [0, 0, 0, 0],         // transparent -> dark checker
        ];
        let bytes = display_pixels(&flat, 4, 1, Some((1, 0)));
        assert_eq!(bytes.len(), 16);
        assert_eq!(&bytes[0..4], &[205, 205, 205, 255]);
        assert_eq!(&bytes[4..8], &[255, 0, 255, 255], "cursor marker");
        let mid = bytes[8];
        // a=128/255 white over the bright checker (205): ~230.
        assert!((225..=235).contains(&mid), "blend over checker: {mid}");
        assert_eq!(&bytes[12..16], &[145, 145, 145, 255]);
        // Without a cursor the opaque pixel passes through exact.
        let plain = display_pixels(&flat, 4, 1, None);
        assert_eq!(&plain[4..8], &[255, 0, 0, 255]);
    }

    #[test]
    fn load_states_missing_broken_derived() {
        let dir = tmp_project("load");
        let sidecar = dir.join("resources/hero.sprite.json");
        save_sprite_sidecar(&make_doc(), &sidecar).unwrap();
        fs::write(dir.join("resources/hero.png"), b"PNG").unwrap();
        let mut st = State::default();
        sync_load(&mut st, &dir, Some("p"), Some("hero.png"));
        assert!(st.session.is_some(), "status: {}", st.status);
        assert!(!st.derived_only);
        assert_eq!(st.png, dir.join("resources/hero.png"));
        let rev = st.base_revision.clone();
        // Same selection again: no reload (revision/history kept).
        st.session
            .as_mut()
            .unwrap()
            .apply(SpriteOp::SetLayerVisible {
                frame: 0,
                layer: 0,
                visible: false,
            })
            .unwrap();
        sync_load(&mut st, &dir, Some("p"), Some("hero.png"));
        assert_eq!(st.base_revision, rev);
        assert!(
            st.session.as_ref().unwrap().can_undo(),
            "reload must not wipe the session"
        );
        // Missing sidecar: named path, error state, no session.
        sync_load(&mut st, &dir, Some("q"), Some("ghost.png"));
        assert!(st.session.is_none() && st.has_error);
        assert!(st.status.contains("ghost.sprite.json"), "{}", st.status);
        // Broken sidecar: named path, error state, no session.
        fs::write(dir.join("resources/bad.png"), b"PNG").unwrap();
        fs::write(dir.join("resources/bad.sprite.json"), b"not json{").unwrap();
        sync_load(&mut st, &dir, Some("b"), Some("bad.png"));
        assert!(st.session.is_none() && st.has_error);
        assert!(st.status.contains("bad.sprite.json"), "{}", st.status);
        // Derived-only source is badged, never presented as authored.
        let mut derived = make_doc();
        derived.derived_only = true;
        save_sprite_sidecar(&derived, &dir.join("resources/old.sprite.json")).unwrap();
        fs::write(dir.join("resources/old.png"), b"PNG").unwrap();
        sync_load(&mut st, &dir, Some("o"), Some("old.png"));
        assert!(st.session.is_some() && st.derived_only);
        // Empty asset: explains itself instead of loading anything.
        sync_load(&mut st, &dir, Some("e"), Some(""));
        assert!(st.session.is_none() && st.status.contains("asset"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn regenerate_roundtrip_and_negative_keeps_png() {
        let dir = tmp_project("regen");
        let doc = make_doc();
        let sidecar = dir.join("resources/hero.sprite.json");
        save_sprite_sidecar(&doc, &sidecar).unwrap();
        let asset_png = dir.join("resources/hero.png");
        fs::write(&asset_png, b"OLD-SHEET").unwrap();
        let mut st = State::default();
        sync_load(&mut st, &dir, Some("p"), Some("hero.png"));
        assert!(st.session.is_some(), "{}", st.status);
        st.frame = 1;
        st.layer = 1;
        st.tool = Tool::Pencil;
        st.color = [255, 0, 255, 255];
        let d = dab(&st, 1, 1, 3, 2);
        commit_dabs(&mut st, vec![d]).unwrap();
        let line = regenerate(&mut st, &dir).expect("regenerate");
        assert!(line.contains("Regenerado"), "{line}");
        // Multi-frame: export lands beside the sidecar; the sheet
        // asset itself is never overwritten with one frame.
        let frame_png = dir.join("resources/hero-frame1.png");
        let bytes = fs::read(&frame_png).expect("frame png written");
        assert_eq!(&bytes[0..4], &[0x89, b'P', b'N', b'G']);
        assert_eq!(fs::read(&asset_png).unwrap(), b"OLD-SHEET");
        // Sidecar on disk now carries the paint; frame 0 intact.
        let back = load_sprite_sidecar(&sidecar).unwrap();
        assert_eq!(
            back.frames[1].layers[1].pixels[2 * 4 + 3],
            [255, 0, 255, 255]
        );
        assert_eq!(
            back.flatten_frame(0).unwrap(),
            doc.flatten_frame(0).unwrap()
        );
        assert_eq!(st.base_revision, sprite_revision(&back));
        assert!(
            pending_ops(&back, &st.session.as_ref().unwrap().doc)
                .unwrap()
                .is_empty()
        );
        // Negative: corrupting the source rejects naming it and
        // leaves the last valid PNG byte-identical (AC3).
        let good_png = fs::read(&frame_png).unwrap();
        fs::write(&sidecar, b"garbage{").unwrap();
        let err = regenerate(&mut st, &dir).unwrap_err();
        assert!(err.contains("hero.sprite.json"), "{err}");
        assert_eq!(fs::read(&frame_png).unwrap(), good_png);
        assert_eq!(fs::read(&asset_png).unwrap(), b"OLD-SHEET");
        let _ = fs::remove_dir_all(&dir);
    }

    // ── TASK-820 load fix: `.png.meta.json`-only projects ───
    // (Islas/stanley: provenance sidecar, no `.sprite.json`).
    // Load must show the PNG without inventing identity or
    // writing files; the authored `.sprite.json` case keeps
    // winning unchanged; no sidecar at all stays a named error.

    /// Write a real sheet PNG beside its `.png.meta.json`
    /// provenance sidecar and NO `.sprite.json`: exported
    /// through `sprite_cli` (a genuine PNG), then the sprite
    /// sidecar is removed and the meta sidecar written instead.
    fn write_meta_only_asset(dir: &Path, stem: &str, w: u32, h: u32, pixels: &[RgbaPixel]) {
        let mut doc = SpriteDocument::new(w, h, 10);
        doc.frames[0].layers[0].pixels.copy_from_slice(pixels);
        let png = dir.join(format!("resources/{stem}.png"));
        let sidecar = dir.join(format!("resources/{stem}.sprite.json"));
        editor_application::sprite_cli::export_sprite(&doc, &png, &sidecar).unwrap();
        fs::remove_file(&sidecar).unwrap();
        let png_len = fs::metadata(&png).unwrap().len();
        fs::write(
            dir.join(format!("resources/{stem}.png.meta.json")),
            format!("{{\"mime_type\":\"image/png\",\"size_bytes\":{png_len}}}"),
        )
        .unwrap();
    }

    #[test]
    fn load_meta_only_png_derived_without_writing() {
        let dir = tmp_project("meta");
        let pixels: Vec<RgbaPixel> = vec![
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 255],
            [255, 255, 0, 128],
            [0, 0, 0, 0],
            [9, 8, 7, 255],
        ];
        write_meta_only_asset(&dir, "stanley", 3, 2, &pixels);
        let png_before = fs::read(dir.join("resources/stanley.png")).unwrap();
        let meta_before = fs::read(dir.join("resources/stanley.png.meta.json")).unwrap();
        let mut st = State::default();
        sync_load(&mut st, &dir, Some("player"), Some("stanley.png"));
        assert!(st.session.is_some(), "status: {}", st.status);
        assert!(!st.has_error, "{}", st.status);
        assert!(st.meta_only && st.derived_only, "{}", st.status);
        assert_eq!(st.asset_ref, "stanley.png");
        assert_eq!(st.meta_path, dir.join("resources/stanley.png.meta.json"));
        assert!(st.status.contains("stanley.png.meta.json"), "{}", st.status);
        assert!(st.status.contains("stanley.sprite.json"), "{}", st.status);
        let doc = &st.session.as_ref().unwrap().doc;
        assert_eq!((doc.width, doc.height), (3, 2));
        assert_eq!(doc.frames.len(), 1);
        assert_eq!(doc.frames[0].layers.len(), 1);
        assert_eq!(doc.flatten_frame(0).unwrap(), pixels);
        // Load writes nothing: no invented sidecar, PNG/meta intact.
        assert!(!dir.join("resources/stanley.sprite.json").exists());
        assert_eq!(
            fs::read(dir.join("resources/stanley.png")).unwrap(),
            png_before
        );
        assert_eq!(
            fs::read(dir.join("resources/stanley.png.meta.json")).unwrap(),
            meta_before
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_sprite_json_wins_over_meta_sidecar() {
        let dir = tmp_project("metaboth");
        // Meta-only PNG first (3x2), then the authored sidecar
        // (4x3, 2 frames) beside it: the authored source wins,
        // exactly as before this fix.
        write_meta_only_asset(&dir, "hero", 3, 2, &vec![[1, 2, 3, 255]; 6]);
        save_sprite_sidecar(&make_doc(), &dir.join("resources/hero.sprite.json")).unwrap();
        let mut st = State::default();
        sync_load(&mut st, &dir, Some("p"), Some("hero.png"));
        assert!(st.session.is_some(), "{}", st.status);
        assert!(!st.meta_only && !st.derived_only, "{}", st.status);
        let doc = &st.session.as_ref().unwrap().doc;
        assert_eq!((doc.width, doc.height), (4, 3));
        assert_eq!(doc.frames.len(), 2);
        assert!(st.status.contains("Fuente cargada"), "{}", st.status);
        assert!(st.status.contains("hero.sprite.json"), "{}", st.status);
        assert!(!st.status.contains(".png.meta.json"), "{}", st.status);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_without_meta_or_sprite_names_path() {
        let dir = tmp_project("metanone");
        let mut st = State::default();
        // Neither sidecar nor PNG: named error as today.
        sync_load(&mut st, &dir, Some("q"), Some("ghost.png"));
        assert!(st.session.is_none() && st.has_error, "{}", st.status);
        assert!(st.status.contains("ghost.sprite.json"), "{}", st.status);
        assert!(st.status.contains("no encontrada"), "{}", st.status);
        // Meta present but PNG undecodable: named error naming
        // the PNG, no session, and no sidecar invented.
        fs::write(dir.join("resources/broken.png"), b"not a png").unwrap();
        fs::write(
            dir.join("resources/broken.png.meta.json"),
            "{\"mime_type\":\"image/png\",\"size_bytes\":9}",
        )
        .unwrap();
        sync_load(&mut st, &dir, Some("b"), Some("broken.png"));
        assert!(st.session.is_none() && st.has_error, "{}", st.status);
        assert!(st.status.contains("broken.png"), "{}", st.status);
        assert!(!dir.join("resources/broken.sprite.json").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn regenerate_meta_only_creates_sprite_sidecar_explicitly() {
        let dir = tmp_project("metaregen");
        let pixels: Vec<RgbaPixel> = vec![[10, 20, 30, 255]; 6];
        write_meta_only_asset(&dir, "stanley", 3, 2, &pixels);
        let meta_before = fs::read(dir.join("resources/stanley.png.meta.json")).unwrap();
        let mut st = State::default();
        sync_load(&mut st, &dir, Some("player"), Some("stanley.png"));
        assert!(st.session.is_some() && st.meta_only, "{}", st.status);
        st.frame = 0;
        st.layer = 0;
        st.tool = Tool::Pencil;
        st.color = [255, 0, 255, 255];
        let d = dab(&st, 0, 0, 1, 1);
        commit_dabs(&mut st, vec![d]).unwrap();
        assert!(!dir.join("resources/stanley.sprite.json").exists());
        let line = regenerate(&mut st, &dir).expect("regenerate");
        assert!(line.contains("Regenerado"), "{line}");
        assert!(
            line.contains("sidecar sprite creado explicitamente en"),
            "{line}"
        );
        assert!(line.contains("stanley.sprite.json"), "{line}");
        assert!(!st.meta_only, "{line}");
        // The created sidecar is the derived import + the paint;
        // the single-frame PNG was rewritten in place to match.
        let sidecar = dir.join("resources/stanley.sprite.json");
        let back = load_sprite_sidecar(&sidecar).unwrap();
        assert!(back.derived_only);
        assert_eq!(back.flatten_frame(0).unwrap()[4], [255, 0, 255, 255]);
        let imported = editor_application::sprite_cli::import_sprite_sheet_file(
            &dir.join("resources/stanley.png"),
            1,
            1,
            0,
        )
        .unwrap();
        assert_eq!(
            imported.flatten_frame(0).unwrap(),
            back.flatten_frame(0).unwrap()
        );
        // The provenance meta is not rewritten by regenerate;
        // a second regenerate goes through the authored path
        // and creates nothing new.
        assert_eq!(
            fs::read(dir.join("resources/stanley.png.meta.json")).unwrap(),
            meta_before
        );
        let line2 = regenerate(&mut st, &dir).expect("second regenerate");
        assert!(line2.contains("Regenerado"), "{line2}");
        assert!(!line2.contains("creado explicitamente"), "{line2}");
        let _ = fs::remove_dir_all(&dir);
    }

    // ── TASK-821 repack tests (doc-level core) ─────────────

    /// Two-piece atlas (hand/foot) with one clip `correr`
    /// referencing both plan rects — the E2-02 service fixture
    /// shape, rebuilt here so the panel core is tested against
    /// the real service without Bevy.
    fn repack_doc() -> SceneDocument {
        use editor_model::animation_clip::{AnimationClip, AnimationMarker};
        use editor_model::atlas::{AtlasSource, AtlasStudioState, PackOptions, pack_atlas};
        use editor_model::composition::{Pivot, Size};
        use editor_model::document::Vec2;
        use editor_model::ids::StableId;
        let hand = AtlasSource {
            id: StableId::new("hand".to_string()),
            source_size: Size::new(160.0, 128.0),
            trim_offset: Vec2 { x: 8.0, y: 10.0 },
            trim_size: Size::new(120.0, 90.0),
            pivot: Pivot::new(80.0 / 160.0, 110.0 / 128.0),
            content_hash: "hash-hand-v1".to_string(),
            provenance: None,
        };
        let foot = AtlasSource {
            id: StableId::new("foot".to_string()),
            source_size: Size::new(160.0, 128.0),
            trim_offset: Vec2 { x: 20.0, y: 30.0 },
            trim_size: Size::new(100.0, 80.0),
            pivot: Pivot::new(80.0 / 160.0, 110.0 / 128.0),
            content_hash: "hash-foot-v1".to_string(),
            provenance: None,
        };
        let options = PackOptions {
            max_width: 512,
            max_height: 512,
            padding: 2,
            ..PackOptions::default()
        };
        let plan = pack_atlas(&[hand.clone(), foot.clone()], &options).unwrap();
        let mut doc = SceneDocument::default();
        doc.set_atlas_studio(Some(AtlasStudioState {
            sources: vec![hand, foot],
            options,
            plan: Some(plan.clone()),
            texture_set: None,
        }));
        doc.set_animation_clips(vec![AnimationClip {
            name: "correr".to_string(),
            atlas: "hero-sheet.png".to_string(),
            frames: plan.frames.iter().map(|f| f.atlas_rect).collect(),
            frame_duration_ms: 50,
            loop_: true,
            markers: vec![AnimationMarker {
                name: "paso".to_string(),
                elapsed_ms: 0,
            }],
            frame_durations_ms: Vec::new(),
        }]);
        doc
    }

    fn doc_hashes(doc: &SceneDocument) -> (String, String) {
        use editor_application::atlas_repack::{atlas_state_revision, clips_revision};
        (
            atlas_state_revision(&doc.atlas_studio()),
            clips_revision(&doc.animation_clips()),
        )
    }

    #[test]
    fn repack_preview_pure_confirm_preserves_refs_and_undo_redo() {
        let mut doc = repack_doc();
        let hashes_before = doc_hashes(&doc);
        let bytes_before = serde_json::to_vec(&doc).unwrap();
        let mut st = State {
            repack_padding: Some(8),
            ..Default::default()
        };
        // Preview: pure — document bytes and both hashes intact.
        let line = preview_repack(&mut st, &doc).expect("preview");
        assert!(line.contains("Vista previa repack"), "{line}");
        assert!(line.contains("correr"), "{line}");
        assert!(line.contains("Nada escrito"), "{line}");
        assert_eq!(doc_hashes(&doc), hashes_before);
        assert_eq!(serde_json::to_vec(&doc).unwrap(), bytes_before);
        assert!(st.repack_preview.is_some());
        // Confirm: clip identity/times/events preserved, rects
        // remapped to the new plan and every ref resolves.
        let line = apply_confirm_repack(&mut st, &mut doc).expect("confirm");
        assert!(line.contains("ningun clip roto"), "{line}");
        let clip = doc.animation_clip("correr").expect("clip survives");
        assert_eq!(clip.frame_duration_ms, 50);
        assert_eq!(clip.markers.len(), 1);
        assert_eq!(clip.markers[0].name, "paso");
        assert!(clip.loop_);
        assert_eq!(verify_clip_refs(&doc), Ok((2, 1)));
        let hashes_after = doc_hashes(&doc);
        // Sources are the same list; the state hash moved only
        // because options (padding) and plan were republished.
        assert_eq!(
            doc.atlas_studio().unwrap().sources,
            repack_doc().atlas_studio().unwrap().sources,
            "sources unchanged"
        );
        assert_eq!(doc.atlas_studio().unwrap().options.padding, 8);
        // One undo restores the exact prior document; redo the
        // confirmed one (UI-T20 at panel level).
        apply_undo_repack(&mut st, &mut doc).expect("undo repack");
        assert_eq!(doc_hashes(&doc), hashes_before);
        assert_eq!(serde_json::to_vec(&doc).unwrap(), bytes_before);
        apply_redo_repack(&mut st, &mut doc).expect("redo repack");
        assert_eq!(doc_hashes(&doc), hashes_after);
        assert_eq!(verify_clip_refs(&doc), Ok((2, 1)));
    }

    #[test]
    fn repack_negative_dangling_clip_and_missing_atlas() {
        // Clip edited between preview and confirm (AC4): the
        // rejection names the clip and the document — including
        // the other client's edit — is left exactly as it was.
        let mut doc = repack_doc();
        let atlas_before = doc_hashes(&doc).0;
        let mut st = State::default();
        preview_repack(&mut st, &doc).expect("preview");
        let mut clips = doc.animation_clips();
        clips[0].frame_duration_ms = 99;
        doc.set_animation_clips(clips.clone());
        let err = apply_confirm_repack(&mut st, &mut doc).unwrap_err();
        assert!(err.contains("correr"), "{err}");
        assert_eq!(
            doc.animation_clips(),
            clips,
            "foreign edit kept, repack not applied"
        );
        assert_eq!(doc_hashes(&doc).0, atlas_before);
        // No atlas at all: preview refuses naming the cause.
        let bare = SceneDocument::default();
        let err = preview_repack(&mut State::default(), &bare).unwrap_err();
        assert!(err.contains("atlas_studio"), "{err}");
        // Confirm without preview refuses without writing.
        let mut doc2 = repack_doc();
        let before = doc_hashes(&doc2);
        let err = apply_confirm_repack(&mut State::default(), &mut doc2).unwrap_err();
        assert!(err.contains("Sin vista previa"), "{err}");
        assert_eq!(doc_hashes(&doc2), before);
        // A hand-broken reference is caught by verification,
        // naming clip and frame (never a silent PASS).
        let mut broken = repack_doc();
        let mut clips = broken.animation_clips();
        clips[0].frames[1] = editor_model::animation_clip::AtlasRect {
            x: 999,
            y: 999,
            w: 10,
            h: 10,
        };
        broken.set_animation_clips(clips);
        let err = verify_clip_refs(&broken).unwrap_err();
        assert!(err.contains("correr:1"), "{err}");
    }

    // ── Headless App twin (real input/refresh/apply systems) ──
    // The mouse-drag pixel mapping needs layout sizes the twin
    // does not compute; its legs are the pure pointer/segment
    // tests above plus the live Xvfb harness. Everything driven
    // here goes through the public message/query surface only.

    fn twin_project() -> (PathBuf, PathBuf) {
        use serde_json::json;
        let dir = tmp_project("twin");
        // Single-frame 8x6 sprite: base blue at (2,2), empty retouch top.
        let mut doc = SpriteDocument::new(8, 6, 10);
        doc.frames[0].layers[0].pixels[2 * 8 + 2] = [0, 0, 255, 255];
        doc.frames[0].layers.push(SpriteLayer::new("retouch", 8, 6));
        save_sprite_sidecar(&doc, &dir.join("resources/hero.sprite.json")).unwrap();
        fs::write(dir.join("resources/hero.png"), b"OLD").unwrap();
        let actor = |id: &str, name: &str, asset: &str| {
            json!({"id": id, "name": name, "components": [
                {"type_id": "editor.Transform2D", "values": {"translation": {"x": 0.0, "y": 0.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}},
                {"type_id": "editor.Sprite2D", "values": {"asset": asset, "color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}, "anchor": "Center"}},
            ]})
        };
        // TASK-821: give the twin scene a real atlas + clip so
        // the repack leg drives the same shape as the service
        // fixture (hand/foot pieces, clip `correr`).
        let atlas_doc = repack_doc();
        let scene = json!({
            "version": "0.1", "scene_id": "room", "name": "Room",
            "entities": [actor("p", "Player", "hero.png"), actor("d", "Decoy", "")],
            "atlas_studio": atlas_doc.extension_data[ATLAS_STUDIO_KEY].clone(),
            "animation_clips": atlas_doc.extension_data[ANIMATION_CLIPS_KEY].clone(),
        });
        let path = dir.join("scenes/room.scene.json");
        fs::write(&path, scene.to_string()).unwrap();
        (dir, path)
    }

    fn twin_app(scene_path: &Path) -> App {
        use bevy::input::InputPlugin;
        use bevy::window::{FileDragAndDrop, WindowCloseRequested, WindowFocused};
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(InputPlugin);
        app.add_message::<WindowFocused>();
        app.add_message::<WindowCloseRequested>();
        app.add_message::<FileDragAndDrop>();
        app.init_resource::<Assets<Image>>();
        app.init_resource::<super::super::super::frame_rate::WindowRate>();
        app.init_resource::<PlayerWindowState>();
        app.init_resource::<MatchState>();
        app.insert_resource(PlayMode::Edit);
        let dir = scene_path.parent().unwrap().parent().unwrap().to_path_buf();
        app.insert_resource(super::super::super::super::resolve_identity(
            scene_path,
            Some(&dir),
            "Room",
            "main",
        ));
        app.insert_resource(super::super::super::Studio::read(scene_path).unwrap());
        app.add_systems(Startup, super::super::setup);
        app.add_systems(
            Update,
            (
                super::super::input,
                super::super::super::apply,
                super::super::refresh,
            )
                .chain(),
        );
        app
    }

    fn tap_key(app: &mut App, key: KeyCode) {
        use bevy::input::{ButtonState, keyboard::KeyboardInput};
        let event = |state| KeyboardInput {
            key_code: key,
            logical_key: bevy::input::keyboard::Key::Character(" ".into()),
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        };
        app.world_mut().write_message(event(ButtonState::Pressed));
        app.update();
        app.world_mut().write_message(event(ButtonState::Released));
    }

    fn click_entity(app: &mut App, entity: Entity) {
        use bevy::input::{ButtonState, mouse::MouseButtonInput};
        app.world_mut().entity_mut(entity).insert(Hovered(true));
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Pressed,
            window: Entity::PLACEHOLDER,
        });
        app.update();
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Released,
            window: Entity::PLACEHOLDER,
        });
        app.world_mut().entity_mut(entity).insert(Hovered(false));
    }

    fn find_button(app: &mut App, kind: Kind) -> Entity {
        let world = app.world_mut();
        let mut query = world.query::<(&Button, Entity)>();
        query
            .iter(world)
            .find(|(b, _)| b.0 == kind)
            .map(|(_, e)| e)
            .unwrap()
    }

    #[test]
    fn native_space2_keyboard_paint_regenerate_and_negative() {
        let (dir, scene) = twin_project();
        let mut app = twin_app(&scene);
        app.update();
        // Static panel chrome exists from setup: one canvas, 24
        // buttons (5 nav + pencil/eraser/6 swatches/undo/redo + 4
        // + 5 repack TASK-821).
        {
            let world = app.world_mut();
            assert_eq!(world.query::<&Canvas>().iter(world).count(), 1);
            assert_eq!(world.query::<&Button>().iter(world).count(), 24);
            assert!(app.world().get_resource::<State>().is_some());
        }
        // Select entity "p" through its tree row, then Digit2.
        let select_p = {
            let world = app.world_mut();
            let mut query = world.query::<(&super::super::Tool, Entity)>();
            query
                .iter(world)
                .find(|(tool, _)| {
                    matches!(&tool.0, super::super::super::Action::Select(id) if id == "p")
                })
                .unwrap()
                .1
        };
        click_entity(&mut app, select_p);
        tap_key(&mut app, KeyCode::Digit2);
        app.update();
        assert_eq!(
            app.world().resource::<super::super::ActiveSpace>().0,
            super::super::StudioSpace::SpriteAtlas
        );
        // Panel loaded the selected resource's sidecar; the
        // default active layer is the top (retouch) layer.
        {
            let st = app.world().resource::<State>();
            assert!(st.session.is_some(), "status: {}", st.status);
            assert_eq!(st.layer, 1);
            assert_eq!(st.asset_ref, "hero.png");
        }
        // Keyboard paint: P at cursor (0,0), move right, P again.
        tap_key(&mut app, KeyCode::KeyP);
        tap_key(&mut app, KeyCode::ArrowRight);
        tap_key(&mut app, KeyCode::KeyP);
        app.update();
        {
            let st = app.world().resource::<State>();
            let layer = &st.session.as_ref().unwrap().doc.frames[0].layers[1];
            assert_eq!(layer.pixels[0], [255, 0, 255, 255]);
            assert_eq!(layer.pixels[1], [255, 0, 255, 255]);
            assert_eq!(layer.pixels[2 * 8 + 2], [0, 0, 0, 0], "base untouched");
        }
        // Regenerate button: sidecar + PNG on disk carry the paint.
        let regen = find_button(&mut app, Kind::Regenerate);
        click_entity(&mut app, regen);
        app.update();
        {
            let st = app.world().resource::<State>();
            assert!(st.status.contains("Regenerado"), "status: {}", st.status);
            assert!(!st.has_error);
        }
        let back = load_sprite_sidecar(&dir.join("resources/hero.sprite.json")).unwrap();
        assert_eq!(back.frames[0].layers[1].pixels[0], [255, 0, 255, 255]);
        assert_eq!(back.frames[0].layers[1].pixels[1], [255, 0, 255, 255]);
        let png = fs::read(dir.join("resources/hero.png")).unwrap();
        assert_eq!(
            &png[0..4],
            &[0x89, b'P', b'N', b'G'],
            "single-frame PNG regenerated in place"
        );
        // TASK-821 repack leg through the real buttons: preview
        // is pure (scene file byte-identical, doc hashes kept),
        // a foreign clip edit between preview and confirm is
        // rejected naming the clip, and a clean confirm remaps
        // refs, verifies them and mirrors both JSON keys;
        // undo/redo move the whole unit back and forth.
        {
            use editor_application::atlas_repack::atlas_state_revision;
            let atlas_hash = |app: &App| {
                let doc = &app.world().resource::<super::super::super::Studio>().doc;
                atlas_state_revision(&doc.atlas_studio())
            };
            let clips_of = |app: &App| {
                app.world()
                    .resource::<super::super::super::Studio>()
                    .doc
                    .animation_clips()
            };
            let file_before = fs::read(&scene).unwrap();
            let atlas_before = atlas_hash(&app);
            let clips_before = clips_of(&app);
            assert_eq!(clips_before.len(), 1, "twin clip loaded");
            let preview_btn = find_button(&mut app, Kind::RepackPreviewBtn);
            click_entity(&mut app, preview_btn);
            app.update();
            {
                let st = app.world().resource::<State>();
                assert!(
                    st.status.contains("Vista previa repack"),
                    "status: {}",
                    st.status
                );
                assert!(!st.has_error);
                assert!(st.repack_preview.is_some());
            }
            assert_eq!(
                fs::read(&scene).unwrap(),
                file_before,
                "preview writes nothing"
            );
            assert_eq!(atlas_hash(&app), atlas_before);
            // Margin cycle discards the stored preview.
            let margin_btn = find_button(&mut app, Kind::MarginCycle);
            click_entity(&mut app, margin_btn);
            app.update();
            {
                let st = app.world().resource::<State>();
                assert!(
                    st.status.contains("Margen candidato: 8 px"),
                    "status: {}",
                    st.status
                );
                assert!(st.repack_preview.is_none());
            }
            let preview_btn = find_button(&mut app, Kind::RepackPreviewBtn);
            click_entity(&mut app, preview_btn);
            app.update();
            // Foreign edit between preview and confirm: the
            // rejection names correr and applies nothing.
            {
                let mut studio = app
                    .world_mut()
                    .get_resource_mut::<super::super::super::Studio>()
                    .unwrap();
                let mut clips = studio.doc.animation_clips();
                clips[0].frame_duration_ms = 99;
                studio.doc.set_animation_clips(clips);
            }
            let confirm_btn = find_button(&mut app, Kind::RepackConfirm);
            click_entity(&mut app, confirm_btn);
            app.update();
            {
                let st = app.world().resource::<State>();
                assert!(st.has_error, "status: {}", st.status);
                assert!(st.status.contains("correr"), "status: {}", st.status);
            }
            assert_eq!(
                atlas_hash(&app),
                atlas_before,
                "rejected confirm kept the plan"
            );
            assert_eq!(
                clips_of(&app)[0].frame_duration_ms,
                99,
                "foreign edit intact"
            );
            // Restore the clip, preview again, confirm for real.
            {
                let mut studio = app
                    .world_mut()
                    .get_resource_mut::<super::super::super::Studio>()
                    .unwrap();
                let mut clips = studio.doc.animation_clips();
                clips[0].frame_duration_ms = 50;
                studio.doc.set_animation_clips(clips);
            }
            let preview_btn = find_button(&mut app, Kind::RepackPreviewBtn);
            click_entity(&mut app, preview_btn);
            app.update();
            let confirm_btn = find_button(&mut app, Kind::RepackConfirm);
            click_entity(&mut app, confirm_btn);
            app.update();
            {
                let st = app.world().resource::<State>();
                assert!(!st.has_error, "status: {}", st.status);
                assert!(
                    st.status.contains("ningun clip roto"),
                    "status: {}",
                    st.status
                );
            }
            let confirmed_clips = clips_of(&app);
            {
                let studio = app.world().resource::<super::super::super::Studio>();
                assert_eq!(verify_clip_refs(&studio.doc), Ok((2, 1)));
                assert_eq!(
                    studio.json[ANIMATION_CLIPS_KEY],
                    serde_json::to_value(&confirmed_clips).unwrap()
                );
                assert_eq!(
                    studio.json[ATLAS_STUDIO_KEY],
                    studio.doc.extension_data[ATLAS_STUDIO_KEY]
                );
            }
            // Undo restores the pre-repack clips exactly; redo
            // replays the confirmed state.
            let undo_btn = find_button(&mut app, Kind::RepackUndo);
            click_entity(&mut app, undo_btn);
            app.update();
            assert_eq!(clips_of(&app), clips_before);
            let redo_btn = find_button(&mut app, Kind::RepackRedo);
            click_entity(&mut app, redo_btn);
            app.update();
            assert_eq!(clips_of(&app), confirmed_clips);
        }
        // Negative leg: corrupt the source, Reload names the path,
        // the scene JSON on disk is byte-identical (AC3).
        let scene_before = fs::read(&scene).unwrap();
        fs::write(dir.join("resources/hero.sprite.json"), b"garbage{").unwrap();
        let reload = find_button(&mut app, Kind::Reload);
        click_entity(&mut app, reload);
        app.update();
        {
            let st = app.world().resource::<State>();
            assert!(st.session.is_none() && st.has_error);
            assert!(st.status.contains("hero.sprite.json"), "{}", st.status);
        }
        assert_eq!(fs::read(&scene).unwrap(), scene_before);
        let _ = fs::remove_dir_all(&dir);
    }
}
