//! TASK-822 (Studio E3-01, R07 native leg): the Animacion space
//! (space 3) of the native window, as its own module so the
//! sibling lanes (820 sprite/atlas, 824 rigging) can add theirs
//! without touching this file. `studio_ui.rs` only registers it:
//! the panel replaces the `SpaceShell(Animation)` placeholder
//! (same marker, so `refresh` show/hide is unchanged) and one
//! bounded branch in `input` calls [`tick`] while space 3 is
//! active. Nothing here touches `studio.rs` code; the scene
//! document, selection and camera survive a space round-trip by
//! construction, exactly like the 819 shells did.
//!
//! Editing model: the scene's `animation_clips` list (domain
//! `editor_model::animation_clip`, consumed read-only) is the
//! panel's truth. Every clip edit is surgical — the targeted raw
//! entry is rewritten in BOTH the typed projection
//! (`Studio.doc.extension_data`) and the envelope
//! (`Studio.json`), so corrupt sibling entries survive verbatim
//! (AC4) and `save` persists exactly what the panel edited; the
//! edit validates through `AnimationClip::validate` before any
//! write and leaves document+envelope untouched on rejection.
//! Undo/redo for clips is panel-local (snapshot stack in
//! [`State`]): the shared ChangeSet kernel has no clip command
//! (entity field ops only), so clip edits cannot ride it — the
//! top-bar Undo keeps owning entity history, `Ctrl+Z` inside
//! space 3 owns clip history. Declared, never silent.
//!
//! Playback is preview-only and never persisted: one
//! [`ClipTransport`] (domain) in `State` is the shared instant
//! (UI-A16) — frame index and monitor speed live there, so a
//! round-trip through another space cannot fork the clock.
//! Seek/step rebase the clock and fire nothing (AC3); markers
//! fire only from natural advance, once per crossing. Errors
//! land in the panel status; the scene entity set is never
//! written from here except clip-name binding rewrites on
//! rename (the model cascade semantics, mirrored surgically).
//!
//! Declared gaps (never false PASS): UI-A13 pivot alignment has
//! no pivot field in `AnimationClip` — neighbors align by rect
//! origin (offset 0 vs the prototype's +/-28 px ghost shift);
//! UI-A16 sharing with Rigging needs TASK-824 to consume this
//! module's transport (space 4 is still a shell). Both stay
//! NOT_RUN for assessment with the reproduction in the task
//! evidence comment.
//!
//! TASK-823 (Studio E3-02, R07 window leg): the same space now
//! hosts the Stanley clip↔atlas link flow (UI-S13/UI-S14). The
//! domain service already integrated on main
//! (`native_sprite_projection`: `find_unlinked_stanley_refs`,
//! `link_stanley_run_clip`/`unlink_stanley_clip`,
//! `run_clip_export_blockers`) is consumed read-only: each commit
//! validates on a cloned `SceneDocument` and only then mirrors
//! the result surgically into projection + envelope under one
//! panel snapshot, so the studio undo owns the link exactly like
//! every other clip edit. The export gate is shown read-only with
//! clip identity + reason before any emit; a missing atlas file
//! in project `resources/` refuses the link with zero mutation.
//! UI-A13's pivot field stays missing on purpose (822's declared
//! gap): the link never invents one — the authored entity anchor
//! is left untouched and the pivot row stays pending for
//! assessment, with the frame-rect reproduction in the evidence.

use super::*;
use bevy::ecs::query::QueryFilter;
use bevy::input::keyboard::KeyboardInput;
#[cfg(test)]
use editor_bevy::preview_runtime::find_unlinked_stanley_refs;
use editor_bevy::preview_runtime::{
    RUN_ATLAS_ASSET, RUN_CLIP_NAME, SPRITE_CLIP_FIELD, STANLEY_SPRITE_ASSET, link_stanley_run_clip,
    run_clip_export_blockers, unlink_stanley_clip,
};
use editor_model::animation_clip::{
    ANIMATION_CLIPS_KEY, AnimationClip, AnimationMarker, AtlasRect, ClipLoadDiagnostic,
    ClipTransport, MAX_FRAME_TICKS, MIN_FRAME_TICKS, ms_to_ticks, ticks_to_ms,
};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Panel buttons (own marker, deliberately not `Tool`/`Action`:
/// the shared `Action` enum lives in `studio.rs`, out of this
/// lane's reserve). Tint + click capture happen in the
/// `studio_ui::input` loop; the action itself runs in [`tick`].
#[derive(Component, Clone, Debug, PartialEq)]
pub(in super::super) struct Button(pub(super) Kind);

#[derive(Clone, Debug, PartialEq)]
pub(in super::super) enum Kind {
    SelectClip(String),
    TogglePlay,
    StepBack,
    StepForward,
    Speed(usize),
    ToggleLoop,
    ToggleOnion,
    ToggleAlign,
    FrameSeek(usize),
    MarkerSeek(usize),
    ExpMinus,
    ExpPlus,
    ExpEdit,
    MarkerEdit,
    MarkerDelete,
    MoveLeft,
    MoveRight,
    UndoClip,
    RedoClip,
    NewClip,
    RenameEdit,
    /// TASK-823: link one `stanley.png` actor to Correr (UI-S14).
    LinkStanley(String),
    /// TASK-823: disconnect one Stanley actor (AC3 negative).
    UnlinkStanley(String),
    /// TASK-823: link every unlinked Stanley actor at once.
    LinkAllStanley,
}

/// Monitor-only speed selector (UI-A05): preview multipliers,
/// never written into the clip. Index-addressed so button
/// kinds stay small integers.
const SPEEDS: [f64; 5] = [0.25, 0.5, 1.0, 1.5, 2.0];

/// Dynamic-list hosts (clip library, frame strip, exposure
/// track, event diamonds). Children are rebuilt by `tick` only
/// when the clip signature changes — never per frame.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum Host {
    Clips,
    Strip,
    Track,
    Events,
    /// TASK-823: Stanley link rows + export-gate diagnostics.
    Linkage,
}

/// The frame preview: one `ImageNode` over a cropped (and, with
/// onion skin on, neighbor-composited) atlas rect. Display
/// only — the composite is never written to any file.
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
    Time,
    EditLine,
    Status,
}

/// A text edit in progress inside the panel (UI-A07/A08/A10/A15):
/// characters accumulate in `buffer` only. Entering an edit
/// pauses the transport and snapshots the target frame, so the
/// commit always lands on the frame the author saw (A15).
#[derive(Clone, Debug, PartialEq)]
enum Edit {
    Exposure { frame: usize, buffer: String },
    Marker { frame: usize, buffer: String },
    Rename { buffer: String },
}

/// One panel-undo entry: the raw `animation_clips` value before
/// an edit plus every `Sprite2D` clip binding in the document
/// (entity id, component index, `clip`, `clip_auto_play`), so a
/// rename's binding rewrite undoes exactly with its definition.
#[derive(Clone, Debug)]
struct Snapshot {
    raw_clips: Option<Value>,
    bindings: Vec<(String, usize, Option<String>, Option<bool>)>,
}

/// One `stanley.png` sprite in the scene with its clip binding
/// (TASK-823/UI-S13): `clip: None` is the amber "Sin clip
/// vinculado" warning; the domain finder owns the same reading
/// for the unlinked subset.
#[derive(Clone, Debug, PartialEq, Eq)]
struct StanleyLinkRow {
    entity_id: String,
    asset: String,
    clip: Option<String>,
}

impl StanleyLinkRow {
    fn unlinked(&self) -> bool {
        self.clip.is_none()
    }

    /// Inspector-style line naming actor, field and asset — the
    /// exact diagnostic UI-S13 asks for before any link exists.
    fn diagnostic(&self) -> String {
        match &self.clip {
            None => format!(
                "{} {SPRITE_CLIP_FIELD}: Sin clip vinculado (asset {})",
                self.entity_id, self.asset
            ),
            Some(clip) => format!(
                "{} {SPRITE_CLIP_FIELD}: vinculado a '{clip}' (asset {})",
                self.entity_id, self.asset
            ),
        }
    }
}

/// Panel-local animation state (resource inserted by
/// `studio_ui::setup`). `working`/`diags` are the parseable
/// clip projections + load diagnostics refreshed from the
/// document on every tick; all edits write surgically back.
#[derive(Resource, Clone, Default)]
pub(in super::super) struct State {
    working: Vec<AnimationClip>,
    diags: Vec<ClipLoadDiagnostic>,
    /// TASK-823: Stanley rows + export-gate lines, refreshed in
    /// `sync_from_doc` beside the clip projection.
    stanley_rows: Vec<StanleyLinkRow>,
    gate_lines: Vec<String>,
    selected: Option<String>,
    transport: ClipTransport,
    onion: bool,
    align: bool,
    edit: Option<Edit>,
    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
    dyn_signature: String,
    status: String,
    has_error: bool,
    event_log: Vec<String>,
    event_count: u64,
    last_tick: Option<Instant>,
    atlas_key: String,
    atlas_rgba: Option<(Vec<u8>, u32, u32)>,
    atlas_error: Option<String>,
    preview_key: String,
    preview_error: Option<String>,
    preview_image: Option<Handle<Image>>,
    uploaded_size: (u32, u32),
    dirty_display: bool,
}

impl State {
    pub(super) fn is_editing(&self) -> bool {
        self.edit.is_some()
    }

    fn selected_clip(&self) -> Option<&AnimationClip> {
        let name = self.selected.as_ref()?;
        self.working.iter().find(|c| &c.name == name)
    }

    fn frame_index(&self) -> Option<usize> {
        self.selected_clip()
            .and_then(|clip| self.transport.frame_index(clip))
    }

    fn set_status(&mut self, msg: impl Into<String>, error: bool) {
        self.status = msg.into();
        self.has_error = error;
        self.dirty_display = true;
    }
}

// ── Pure helpers (headlessly testable; no Bevy world needed) ──

/// Effective exposure of `index` in authoring ticks (UI-A07):
/// the per-frame override when present, else the uniform
/// duration, converted once at 60 Hz (domain rule).
fn frame_ticks(clip: &AnimationClip, index: usize) -> u32 {
    ms_to_ticks(clip.frame_duration_at(index))
}

/// Mean frame rate over one cycle (UI-A14): frames / cycle
/// seconds, so a 12-frame 0.600 s loop reads 20 fps and a
/// 42-tick cycle reads ~17.14 fps. Zero-length cycles read 0.
fn mean_fps(clip: &AnimationClip) -> f64 {
    let cycle_ms = clip.cycle_duration_ms();
    if cycle_ms == 0 || clip.frames.is_empty() {
        return 0.0;
    }
    clip.frames.len() as f64 * 1000.0 / cycle_ms as f64
}

/// Seconds with the prototype's fixed three-decimal readout
/// (`0,050 s` in the ficha, `0.050 s` here): one formatting
/// rule for cycle, position and frame-start times (UI-A14).
fn fmt_seconds(ms: u64) -> String {
    format!("{:.3} s", ms as f64 / 1000.0)
}

/// Parse an exposure field buffer (UI-A08): the reference
/// rounds to the nearest tick and limits to 1..=120. Finite
/// values outside the range are clamped VISIBLY (the caller
/// surfaces the adjustment in status, never silently);
/// non-numeric or non-finite input is rejected here so zero,
/// negative-infinity and friends can never become an exposure.
fn parse_exposure_buffer(text: &str) -> Result<(u32, bool), String> {
    let trimmed = text.trim();
    let value: f64 = trimmed
        .parse()
        .map_err(|_| format!("Exposicion '{trimmed}' no es un numero (ticks)"))?;
    if !value.is_finite() {
        return Err(format!(
            "Exposicion '{trimmed}' no es finita (ticks 1..={MAX_FRAME_TICKS})"
        ));
    }
    let rounded = value.round();
    let clamped = rounded.clamp(MIN_FRAME_TICKS as f64, MAX_FRAME_TICKS as f64);
    Ok((clamped as u32, clamped != rounded || rounded != value))
}

/// Width fraction of every frame in the proportional exposure
/// track (UI-A09): ticks / cycle ticks, so 9 ticks occupies
/// three times the width of 3. Empty for a zero-tick cycle.
#[allow(dead_code)] // pinned by tests; track widths use ticks as flex_grow
fn track_fractions(clip: &AnimationClip) -> Vec<f64> {
    let cycle = clip.cycle_ticks();
    if cycle == 0 {
        return Vec::new();
    }
    (0..clip.frames.len())
        .map(|i| f64::from(frame_ticks(clip, i)) / f64::from(cycle))
        .collect()
}

/// Frame under a continuous scrub position (UI-A04): the
/// fraction maps to authoring TIME inside the cycle, never to
/// a frame percentage — with variable exposures the two
/// differ, and confusing them is the row's negative case.
#[allow(dead_code)] // pinned by tests; continuous scrub slider widget is NOT_RUN (strip/track clicks seek by frame)
fn seek_fraction_frame(clip: &AnimationClip, fraction: f64) -> Option<usize> {
    let cycle_ms = clip.cycle_duration_ms();
    if cycle_ms == 0 || clip.frames.is_empty() {
        return None;
    }
    let frac = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let elapsed = ((frac * cycle_ms as f64) as u64).min(cycle_ms - 1);
    clip.frame_index_at(elapsed)
}

/// The marker anchored exactly at `frame`'s first instant
/// (UI-A10/A11), if any: markers are time-anchored data, and a
/// frame's diamond belongs to the marker at its start time.
fn marker_at_frame(clip: &AnimationClip, frame: usize) -> Option<&AnimationMarker> {
    let start = clip.frame_start_ms(frame)?;
    clip.markers
        .iter()
        .find(|m| u64::from(m.elapsed_ms) == start)
}

/// Every marker with the frame it lands on, in time order
/// (UI-A11 event track): the label a diamond click selects.
fn markers_by_frame(clip: &AnimationClip) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = clip
        .markers
        .iter()
        .filter_map(|m| {
            clip.marker_frame_index(u64::from(m.elapsed_ms))
                .map(|f| (f, m.name.clone()))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    out
}

/// Apply a marker-field text at `frame` (UI-A10): empty text
/// deletes the marker anchored at that frame (and only that
/// marker — neighbors are never touched); non-empty text
/// renames the marker anchored there or anchors a new one at
/// the frame start. Validation (unique names, cycle bounds)
/// is the caller's `validate` step; errors here name the clip
/// and leave `clip` for the caller to discard unchanged.
fn apply_marker_text(clip: &mut AnimationClip, frame: usize, text: &str) -> Result<(), String> {
    let start = clip.frame_start_ms(frame).ok_or_else(|| {
        format!(
            "animation clip '{}' no tiene fotograma {} ({} fotogramas)",
            clip.name,
            frame + 1,
            clip.frames.len()
        )
    })?;
    let start_ms = u32::try_from(start).map_err(|_| {
        format!(
            "animation clip '{}' inicio del fotograma {} fuera de rango ({} ms)",
            clip.name,
            frame + 1,
            start
        )
    })?;
    let trimmed = text.trim();
    let at = clip
        .markers
        .iter()
        .position(|m| u64::from(m.elapsed_ms) == start);
    if trimmed.is_empty() {
        return match at {
            Some(index) => {
                clip.markers.remove(index);
                Ok(())
            }
            None => Err(format!(
                "Sin evento en el fotograma {:02} de '{}' (nada que borrar)",
                frame + 1,
                clip.name
            )),
        };
    }
    if let Some(index) = at {
        if clip.markers[index].name != trimmed && clip.markers.iter().any(|m| m.name == trimmed) {
            return Err(format!(
                "animation clip '{}' ya tiene un marcador '{}'",
                clip.name, trimmed
            ));
        }
        clip.markers[index].name = trimmed.to_string();
    } else {
        if clip.markers.iter().any(|m| m.name == trimmed) {
            return Err(format!(
                "animation clip '{}' ya tiene un marcador '{}'",
                clip.name, trimmed
            ));
        }
        clip.markers.push(AnimationMarker {
            name: trimmed.to_string(),
            elapsed_ms: start_ms,
        });
    }
    Ok(())
}

/// Source + time readout of one frame (UI-A14): the rect is
/// the domain truth (origin and size inside the atlas); the
/// cell ordinal of the prototype needs a grid the domain does
/// not store, so the panel reads `Origen x,y WxH` instead of
/// inventing a grid. Times derive from live exposures.
#[derive(Clone, Debug, PartialEq)]
struct FrameReadout {
    rect: AtlasRect,
    start_ms: u64,
    cycle_ms: u64,
    cycle_ticks: u32,
    fps: f64,
}

fn frame_readout(clip: &AnimationClip, frame: usize) -> Option<FrameReadout> {
    let rect = *clip.frames.get(frame)?;
    Some(FrameReadout {
        rect,
        start_ms: clip.frame_start_ms(frame)?,
        cycle_ms: clip.cycle_duration_ms(),
        cycle_ticks: clip.cycle_ticks(),
        fps: mean_fps(clip),
    })
}

/// Crop one atlas rect out of decoded RGBA8 pixels. `None`
/// when the rect leaves the image (AC4 nonexistent cell):
/// the caller names the clip and field; no partial pixels.
fn crop_rgba(atlas: &[u8], atlas_w: u32, atlas_h: u32, rect: AtlasRect) -> Option<Vec<u8>> {
    let (x, y, w, h) = (
        rect.x as usize,
        rect.y as usize,
        rect.w as usize,
        rect.h as usize,
    );
    if w == 0 || h == 0 {
        return None;
    }
    if x.checked_add(w)? > atlas_w as usize || y.checked_add(h)? > atlas_h as usize {
        return None;
    }
    if atlas.len() < atlas_w as usize * atlas_h as usize * 4 {
        return None;
    }
    let stride = atlas_w as usize * 4;
    let mut out = Vec::with_capacity(w * h * 4);
    for row in 0..h {
        let start = (y + row) * stride + x * 4;
        out.extend_from_slice(&atlas[start..start + w * 4]);
    }
    Some(out)
}

/// Onion composite (UI-A12/A13): neighbor frames blended at
/// 35% underneath the opaque current frame; `offset_x` shifts
/// the neighbors sideways (the prototype's +/-28 px ghost
/// separation, 0 when aligned). The current frame's opaque
/// pixels pass through byte-exact — display never alters the
/// current drawing, and nothing here reaches any file.
fn composite_onion(
    current: &[u8],
    prev: Option<&[u8]>,
    next: Option<&[u8]>,
    w: usize,
    h: usize,
    offset_x: i32,
) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    for px in out.as_chunks_mut::<4>().0 {
        px.copy_from_slice(&[32, 34, 40, 255]);
    }
    let blend = |out: &mut [u8], src: &[u8], shift: i32, strength: f32| {
        if src.len() != w * h * 4 {
            return;
        }
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let sx = x - shift;
                if sx < 0 || sx >= w as i32 {
                    continue;
                }
                let s = ((y as usize * w) + sx as usize) * 4;
                let d = ((y as usize * w) + x as usize) * 4;
                let a = src[s + 3] as f32 / 255.0 * strength;
                if a <= 0.0 {
                    continue;
                }
                for c in 0..3 {
                    out[d + c] = (src[s + c] as f32 * a + out[d + c] as f32 * (1.0 - a))
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
                out[d + 3] = 255;
            }
        }
    };
    if let Some(prev) = prev {
        blend(&mut out, prev, -offset_x, 0.35);
    }
    if let Some(next) = next {
        blend(&mut out, next, offset_x, 0.35);
    }
    if current.len() == w * h * 4 {
        // Src-over with the current alpha: opaque pixels exact.
        for i in (0..out.len()).step_by(4) {
            let a = current[i + 3] as f32 / 255.0;
            if a >= 1.0 {
                out[i..i + 4].copy_from_slice(&current[i..i + 4]);
            } else if a > 0.0 {
                for c in 0..3 {
                    out[i + c] = (current[i + c] as f32 * a + out[i + c] as f32 * (1.0 - a))
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
                out[i + 3] = 255;
            }
        }
    }
    out
}

// ── Document surgery (surgical raw-entry + binding writes) ──

/// The raw `animation_clips` array on the projection side
/// (`extension_data` is a `BTreeMap`). `None` when absent or
/// not a list: edits refuse a non-list key instead of
/// destroying unknown data.
fn doc_entries_mut(studio: &mut super::super::Studio) -> Option<&mut Vec<Value>> {
    studio
        .doc
        .extension_data
        .get_mut(ANIMATION_CLIPS_KEY)?
        .as_array_mut()
}

/// The raw `animation_clips` array on the envelope side (the
/// JSON root is a serde `Map`). Same refusal rule as above.
fn json_entries_mut(studio: &mut super::super::Studio) -> Option<&mut Vec<Value>> {
    studio
        .json
        .as_object_mut()?
        .get_mut(ANIMATION_CLIPS_KEY)?
        .as_array_mut()
}

/// Position of the raw entry whose `name` matches (raw entries
/// keep document order, corrupt entries included).
fn clip_entry_index(entries: &[Value], name: &str) -> Option<usize> {
    entries
        .iter()
        .position(|e| e.get("name").and_then(Value::as_str) == Some(name))
}

/// Every `Sprite2D` clip binding in document order (entity id,
/// component index among that entity's components, clip,
/// auto-play) for snapshot/restore symmetry.
fn capture_bindings(
    doc: &editor_model::SceneDocument,
) -> Vec<(String, usize, Option<String>, Option<bool>)> {
    let mut out = Vec::new();
    for entity in &doc.entities {
        for (index, component) in entity.components.iter().enumerate() {
            if component.type_id.as_str() != "editor.Sprite2D" {
                continue;
            }
            out.push((
                entity.id.as_str().to_owned(),
                index,
                component
                    .values
                    .get("clip")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                component
                    .values
                    .get("clip_auto_play")
                    .and_then(Value::as_bool),
            ));
        }
    }
    out
}

/// Snapshot of everything a clip edit can touch: the raw clips
/// value (projection side) plus all clip bindings.
fn capture_snapshot(studio: &super::super::Studio) -> Snapshot {
    Snapshot {
        raw_clips: studio.doc.extension_data.get(ANIMATION_CLIPS_KEY).cloned(),
        bindings: capture_bindings(&studio.doc),
    }
}

/// Write `clip`/`clip_auto_play` into one values object
/// (`None` removes the key, the cascade clear semantics).
fn write_binding_values(values: &mut Value, clip: Option<&str>, auto_play: Option<bool>) {
    let Some(obj) = values.as_object_mut() else {
        return;
    };
    match clip {
        Some(name) => {
            obj.insert("clip".to_owned(), Value::String(name.to_owned()));
        }
        None => {
            obj.remove("clip");
        }
    }
    match (clip, auto_play) {
        (Some(_), Some(flag)) => {
            obj.insert("clip_auto_play".to_owned(), Value::Bool(flag));
        }
        (Some(_), None) => {
            obj.remove("clip_auto_play");
        }
        (None, _) => {
            obj.remove("clip_auto_play");
        }
    }
}

/// Restore a snapshot into projection + envelope together:
/// raw clips value and every captured binding, then the usual
/// dirty/draft discipline. Entity/component sets are matched
/// by id + index; entries that no longer exist are skipped
/// (an intervening entity undo owns that divergence).
fn restore_snapshot(studio: &mut super::super::Studio, snapshot: &Snapshot) {
    match &snapshot.raw_clips {
        Some(raw) => {
            studio
                .doc
                .extension_data
                .insert(ANIMATION_CLIPS_KEY.to_owned(), raw.clone());
            if let Some(root) = studio.json.as_object_mut() {
                root.insert(ANIMATION_CLIPS_KEY.to_owned(), raw.clone());
            }
        }
        None => {
            studio.doc.extension_data.remove(ANIMATION_CLIPS_KEY);
            if let Some(root) = studio.json.as_object_mut() {
                root.remove(ANIMATION_CLIPS_KEY);
            }
        }
    }
    for (entity_id, comp_index, clip, auto_play) in &snapshot.bindings {
        if let Some(entity) = studio
            .doc
            .entities
            .iter_mut()
            .find(|e| e.id.as_str() == entity_id)
            && let Some(component) = entity.components.get_mut(*comp_index)
            && component.type_id.as_str() == "editor.Sprite2D"
        {
            write_binding_values(&mut component.values, clip.as_deref(), *auto_play);
        }
        if let Some(entity) = studio
            .json
            .get_mut("entities")
            .and_then(Value::as_array_mut)
            .and_then(|es| {
                es.iter_mut()
                    .find(|e| e.get("id").and_then(Value::as_str) == Some(entity_id.as_str()))
            })
            && let Some(components) = entity.get_mut("components").and_then(Value::as_array_mut)
            && let Some(component) = components.get_mut(*comp_index)
            && component.get("type_id").and_then(Value::as_str) == Some("editor.Sprite2D")
            && let Some(values) = component.get_mut("values")
        {
            write_binding_values(values, clip.as_deref(), *auto_play);
        }
    }
    studio.refresh_dirty();
    studio.autosave_draft();
}

/// Shared tail of every successful clip edit: dirty/draft
/// discipline, status, and an immediate resync so labels and
/// rebuild signatures see the new clip list in the same tick.
fn finish_commit(state: &mut State, studio: &mut super::super::Studio, msg: String) {
    studio.refresh_dirty();
    studio.autosave_draft();
    sync_from_doc(state, studio);
    state.set_status(msg, false);
}

/// Replace the raw entry `name` with `value` in projection +
/// envelope. Both sides must carry the list and the entry;
/// on any mismatch nothing is written (checked first).
fn replace_clip_entry(
    studio: &mut super::super::Studio,
    name: &str,
    value: Value,
) -> Result<(), String> {
    let doc_index = studio
        .doc
        .extension_data
        .get(ANIMATION_CLIPS_KEY)
        .and_then(Value::as_array)
        .and_then(|entries| clip_entry_index(entries, name))
        .ok_or_else(|| {
            format!("animation_clips[{name}] no encontrada en el documento (proyeccion)")
        })?;
    let json_index = studio
        .json
        .as_object()
        .and_then(|root| root.get(ANIMATION_CLIPS_KEY))
        .and_then(Value::as_array)
        .and_then(|entries| clip_entry_index(entries, name))
        .ok_or_else(|| format!("animation_clips[{name}] no encontrada en el documento (sobre)"))?;
    if let Some(entries) = doc_entries_mut(studio) {
        entries[doc_index] = value.clone();
    }
    if let Some(entries) = json_entries_mut(studio) {
        entries[json_index] = value;
    }
    Ok(())
}

/// Rewrite every `Sprite2D` binding `old -> new` in projection
/// and envelope (the rename cascade's binding half, mirrored
/// surgically so corrupt clip entries stay byte-identical).
fn rewrite_clip_bindings(
    studio: &mut super::super::Studio,
    old_name: &str,
    new_name: &str,
) -> usize {
    let mut touched = 0;
    for entity in &mut studio.doc.entities {
        for component in &mut entity.components {
            if component.type_id.as_str() == "editor.Sprite2D"
                && component.values.get("clip").and_then(Value::as_str) == Some(old_name)
                && let Some(obj) = component.values.as_object_mut()
            {
                obj.insert("clip".to_owned(), Value::String(new_name.to_owned()));
                touched += 1;
            }
        }
    }
    if let Some(entities) = studio
        .json
        .get_mut("entities")
        .and_then(Value::as_array_mut)
    {
        for entity in entities {
            if let Some(components) = entity.get_mut("components").and_then(Value::as_array_mut) {
                for component in components {
                    if component.get("type_id").and_then(Value::as_str) == Some("editor.Sprite2D")
                        && let Some(values) = component.get_mut("values")
                        && values.get("clip").and_then(Value::as_str) == Some(old_name)
                        && let Some(obj) = values.as_object_mut()
                    {
                        obj.insert("clip".to_owned(), Value::String(new_name.to_owned()));
                        touched += 1;
                    }
                }
            }
        }
    }
    // Untouched entities report a double count (both sides);
    // the caller only uses "did any binding move" (>1 side).
    touched
}

/// Mutate the selected clip as ONE panel-undoable edit: parse
/// a copy, mutate, `validate`, and only then write it back —
/// any rejection leaves projection, envelope and history
/// exactly as they were and names the clip/field in status.
fn with_selected_clip<F>(
    state: &mut State,
    studio: &mut super::super::Studio,
    mutate: F,
) -> Result<String, String>
where
    F: FnOnce(&mut AnimationClip) -> Result<String, String>,
{
    let name = state
        .selected
        .clone()
        .ok_or_else(|| "Sin clip seleccionado".to_owned())?;
    let mut clip = studio
        .doc
        .animation_clip(&name)
        .ok_or_else(|| format!("animation clip '{name}' no encontrado"))?;
    let msg = mutate(&mut clip)?;
    clip.validate().map_err(|e| format!("{e} (sin cambios)"))?;
    let snapshot = capture_snapshot(studio);
    let value = serde_json::to_value(&clip).expect("a clip always serializes");
    replace_clip_entry(studio, &name, value)?;
    state.undo_stack.push(snapshot);
    state.redo_stack.clear();
    Ok(msg)
}

/// Rename the selected clip + its bindings (AC1 naming): the
/// definition-only model rename would strand entity bindings,
/// so bindings rewrite in the same snapshot-guarded edit.
fn commit_rename(
    state: &mut State,
    studio: &mut super::super::Studio,
    new_name_raw: &str,
) -> Result<String, String> {
    let new_name = new_name_raw.trim();
    if new_name.is_empty() {
        return Err("animation clip name must not be empty".to_owned());
    }
    let old_name = state
        .selected
        .clone()
        .ok_or_else(|| "Sin clip seleccionado".to_owned())?;
    if new_name == old_name {
        return Ok(format!("'{old_name}' ya es el nombre actual"));
    }
    if studio.doc.animation_clip(new_name).is_some() {
        return Err(format!("animation clip '{new_name}' already exists"));
    }
    let mut clip = studio
        .doc
        .animation_clip(&old_name)
        .ok_or_else(|| format!("animation clip '{old_name}' no encontrado"))?;
    clip.name = new_name.to_owned();
    clip.validate().map_err(|e| format!("{e} (sin cambios)"))?;
    let snapshot = capture_snapshot(studio);
    let value = serde_json::to_value(&clip).expect("a clip always serializes");
    replace_clip_entry(studio, &old_name, value)?;
    rewrite_clip_bindings(studio, &old_name, new_name);
    state.selected = Some(new_name.to_owned());
    state.undo_stack.push(snapshot);
    state.redo_stack.clear();
    Ok(format!("Clip renombrado a '{new_name}'"))
}

/// Create a clip (AC1): one frame copied from the current
/// frame (or a 32x32 cell at the origin on an empty scene),
/// uniform timing, unique generated name. Appended raw to
/// both sides under one snapshot; becomes the selection.
fn commit_new_clip(state: &mut State, studio: &mut super::super::Studio) -> Result<String, String> {
    let mut n = 1;
    let name = loop {
        let candidate = format!("clip{n}");
        if studio.doc.animation_clip(&candidate).is_none() {
            break candidate;
        }
        n += 1;
    };
    let (rect, duration_ms, atlas) = match state.selected_clip() {
        Some(clip) => {
            let frame = state
                .frame_index()
                .unwrap_or(0)
                .min(clip.frames.len().saturating_sub(1));
            (
                clip.frames.get(frame).copied().unwrap_or(AtlasRect {
                    x: 0,
                    y: 0,
                    w: 32,
                    h: 32,
                }),
                clip.frame_duration_ms.max(1),
                clip.atlas.clone(),
            )
        }
        None => (
            AtlasRect {
                x: 0,
                y: 0,
                w: 32,
                h: 32,
            },
            ticks_to_ms(3),
            String::new(),
        ),
    };
    let clip = AnimationClip {
        name: name.clone(),
        atlas,
        frames: vec![rect],
        frame_duration_ms: duration_ms,
        loop_: false,
        markers: Vec::new(),
        frame_durations_ms: Vec::new(),
    };
    clip.validate()?;
    // Pre-check BOTH sides before writing either: a non-list
    // key on one side must leave the document untouched.
    for existing in [
        studio.doc.extension_data.get(ANIMATION_CLIPS_KEY),
        studio.json.get(ANIMATION_CLIPS_KEY),
    ] {
        if let Some(other) = existing
            && !other.is_array()
        {
            return Err(format!(
                "animation_clips no es una lista (got {other}; sin cambios)"
            ));
        }
    }
    let snapshot = capture_snapshot(studio);
    let value = serde_json::to_value(&clip).expect("a clip always serializes");
    if let Some(entries) = doc_entries_mut(studio) {
        entries.push(value.clone());
    } else {
        studio.doc.extension_data.insert(
            ANIMATION_CLIPS_KEY.to_owned(),
            Value::Array(vec![value.clone()]),
        );
    }
    if let Some(entries) = json_entries_mut(studio) {
        entries.push(value);
    } else if let Some(root) = studio.json.as_object_mut() {
        root.insert(ANIMATION_CLIPS_KEY.to_owned(), Value::Array(vec![value]));
    } else {
        return Err("documento sin raiz objeto (sin cambios)".to_owned());
    }
    state.undo_stack.push(snapshot);
    state.redo_stack.clear();
    state.selected = Some(name.clone());
    state.transport = ClipTransport {
        monitor_speed: state.transport.monitor_speed,
        ..ClipTransport::default()
    };
    Ok(format!("Clip '{name}' creado (1 fotograma)"))
}

/// Panel undo/redo over clip snapshots (AC1): the current raw
/// state crosses to the opposite stack, then the snapshot
/// restores projection + envelope + bindings together.
fn undo_clip(state: &mut State, studio: &mut super::super::Studio) -> Result<String, String> {
    let target = state
        .undo_stack
        .pop()
        .ok_or_else(|| "Nada que deshacer en clips".to_owned())?;
    let current = capture_snapshot(studio);
    restore_snapshot(studio, &target);
    state.redo_stack.push(current);
    sync_from_doc(state, studio);
    // Selection may name a clip the undo removed: resync kept
    // a valid one already; keep the transport inside its cycle.
    clamp_transport(state);
    state.set_status("Deshecho (clip)", false);
    Ok("Deshecho (clip)".to_owned())
}

fn redo_clip(state: &mut State, studio: &mut super::super::Studio) -> Result<String, String> {
    let target = state
        .redo_stack
        .pop()
        .ok_or_else(|| "Nada que rehacer en clips".to_owned())?;
    let current = capture_snapshot(studio);
    restore_snapshot(studio, &target);
    state.undo_stack.push(current);
    sync_from_doc(state, studio);
    clamp_transport(state);
    state.set_status("Rehecho (clip)", false);
    Ok("Rehecho (clip)".to_owned())
}

/// Keep the transport frame inside the (possibly shorter)
/// selected clip after external/snapshot changes.
fn clamp_transport(state: &mut State) {
    let Some(clip) = state.selected_clip().cloned() else {
        state.transport = ClipTransport {
            monitor_speed: state.transport.monitor_speed,
            ..ClipTransport::default()
        };
        return;
    };
    if clip.frames.is_empty() {
        state.transport.elapsed_ms = 0;
        state.transport.playing = false;
        return;
    }
    if state.transport.frame_index(&clip).is_none() {
        let _ = state.transport.seek_frame(&clip, 0);
    }
}

// ── TASK-823 Stanley link + export gate (window leg) ──────

/// Every `stanley.png` sprite with its binding, in document
/// order (UI-S13's warning list; the domain
/// `find_unlinked_stanley_refs` owns the unlinked subset and
/// agrees with the `None` rows here).
fn stanley_link_rows(doc: &editor_model::SceneDocument) -> Vec<StanleyLinkRow> {
    let mut rows = Vec::new();
    for entity in &doc.entities {
        let Some(sprite) = entity
            .components
            .iter()
            .find(|c| c.type_id.as_str() == "editor.Sprite2D")
        else {
            continue;
        };
        let asset = sprite
            .values
            .get("asset")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if asset != STANLEY_SPRITE_ASSET {
            continue;
        }
        let clip = sprite
            .values
            .get("clip")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned);
        rows.push(StanleyLinkRow {
            entity_id: entity.id.as_str().to_owned(),
            asset: asset.to_owned(),
            clip,
        });
    }
    rows
}

/// Export-gate blockers as display lines (identity + reason,
/// read-only: the gate never mutates the source document).
fn gate_blocker_lines(doc: &editor_model::SceneDocument) -> Vec<String> {
    run_clip_export_blockers(doc)
        .iter()
        .map(ToString::to_string)
        .collect()
}

/// Resolve an atlas asset ref to its PNG inside the project:
/// `resources/<ref>`, project-relative `<ref>`, then
/// `resources/<basename>`, then a shallow search of
/// `resources/*/<basename>` (shipped Islas keeps
/// `movimiento.png` under `resources/stanley/`). `None` means
/// the atlas is absent — the link flow refuses before writing.
fn resolve_atlas_path(root: &Path, asset_ref: &str) -> Option<PathBuf> {
    let relative = asset_ref.strip_prefix("resources/").unwrap_or(asset_ref);
    let rel_path = Path::new(relative);
    let mut candidates = vec![root.join("resources").join(rel_path), root.join(rel_path)];
    if let Some(name) = rel_path.file_name() {
        candidates.push(root.join("resources").join(name));
    }
    for candidate in &candidates {
        if candidate.is_file() {
            return Some(candidate.clone());
        }
    }
    let name = rel_path.file_name()?.to_owned();
    let resources = root.join("resources");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&resources)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    dirs.into_iter()
        .map(|dir| dir.join(&name))
        .find(|candidate| candidate.is_file())
}

/// Pre-check the envelope mirror can land before the projection
/// is touched: root object, `animation_clips` absent-or-list,
/// and every target entity present with an object-valued
/// `editor.Sprite2D`. Any failure names entity + field.
fn precheck_json_mirror(
    studio: &super::super::Studio,
    entity_ids: &[String],
) -> Result<(), String> {
    let root = studio
        .json
        .as_object()
        .ok_or_else(|| "documento sin raiz objeto (sin cambios)".to_owned())?;
    if let Some(clips) = root.get(ANIMATION_CLIPS_KEY)
        && !clips.is_array()
    {
        return Err(format!(
            "animation_clips no es una lista (got {clips}; sin cambios)"
        ));
    }
    let entities = root
        .get("entities")
        .and_then(Value::as_array)
        .ok_or_else(|| "documento sin entities (sin cambios)".to_owned())?;
    for entity_id in entity_ids {
        let entity = entities
            .iter()
            .find(|e| e.get("id").and_then(Value::as_str) == Some(entity_id.as_str()))
            .ok_or_else(|| {
                format!(
                    "{entity_id} {SPRITE_CLIP_FIELD}: entidad ausente en el sobre (sin cambios)"
                )
            })?;
        let values = entity
            .get("components")
            .and_then(Value::as_array)
            .and_then(|components| {
                components
                    .iter()
                    .find(|c| c.get("type_id").and_then(Value::as_str) == Some("editor.Sprite2D"))
            })
            .and_then(|c| c.get("values"))
            .ok_or_else(|| {
                format!(
                    "{entity_id} {SPRITE_CLIP_FIELD}: sin editor.Sprite2D en el sobre (sin cambios)"
                )
            })?;
        if !values.is_object() {
            return Err(format!(
                "{entity_id} {SPRITE_CLIP_FIELD}: values no es objeto en el sobre (sin cambios)"
            ));
        }
    }
    Ok(())
}

/// Mirror the linked Correr definition + the target bindings
/// into the envelope. Callers pre-check with
/// [`precheck_json_mirror`], so every lookup here lands.
fn mirror_link_into_json(studio: &mut super::super::Studio, entity_ids: &[String]) {
    let clip = studio
        .doc
        .animation_clip(RUN_CLIP_NAME)
        .expect("linked Correr exists in the projection");
    let value = serde_json::to_value(&clip).expect("a clip always serializes");
    if let Some(entries) = json_entries_mut(studio) {
        match clip_entry_index(entries, &clip.name) {
            Some(index) => entries[index] = value,
            None => entries.push(value),
        }
    } else if let Some(root) = studio.json.as_object_mut() {
        root.insert(ANIMATION_CLIPS_KEY.to_owned(), Value::Array(vec![value]));
    }
    for entity_id in entity_ids {
        mirror_binding_into_json(studio, entity_id);
    }
}

/// Copy one entity's projection binding (`clip`/`clip_auto_play`)
/// into its envelope Sprite2D values.
fn mirror_binding_into_json(studio: &mut super::super::Studio, entity_id: &str) {
    let binding = studio.doc.entities.iter().find_map(|entity| {
        if entity.id.as_str() != entity_id {
            return None;
        }
        entity
            .components
            .iter()
            .find(|c| c.type_id.as_str() == "editor.Sprite2D")
            .map(|sprite| {
                (
                    sprite
                        .values
                        .get("clip")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    sprite.values.get("clip_auto_play").and_then(Value::as_bool),
                )
            })
    });
    let Some((clip, auto_play)) = binding else {
        return;
    };
    if let Some(entities) = studio
        .json
        .get_mut("entities")
        .and_then(Value::as_array_mut)
        && let Some(entity) = entities
            .iter_mut()
            .find(|e| e.get("id").and_then(Value::as_str) == Some(entity_id))
        && let Some(components) = entity.get_mut("components").and_then(Value::as_array_mut)
        && let Some(component) = components
            .iter_mut()
            .find(|c| c.get("type_id").and_then(Value::as_str) == Some("editor.Sprite2D"))
        && let Some(values) = component.get_mut("values")
    {
        write_binding_values(values, clip.as_deref(), auto_play);
    }
}

/// Link every `entity_ids` actor to Correr over its atlas
/// (UI-S14): the window chooses the atlas by resolving
/// `movimiento.png` inside project resources — absent refuses
/// with zero mutation — then the integrated domain service
/// validates + binds on a cloned document, the export gate
/// refuses a Correr blocker, and only then projection and
/// envelope change under ONE panel snapshot (one undo).
fn commit_link_many(
    state: &mut State,
    studio: &mut super::super::Studio,
    entity_ids: &[String],
) -> Result<String, String> {
    if resolve_atlas_path(&studio.root, RUN_ATLAS_ASSET).is_none() {
        let first = entity_ids.first().cloned().unwrap_or_default();
        return Err(format!(
            "{first} {SPRITE_CLIP_FIELD}: atlas '{RUN_ATLAS_ASSET}' no encontrado en resources del proyecto (sin cambios)"
        ));
    }
    precheck_json_mirror(studio, entity_ids)?;
    let mut work = studio.doc.clone();
    for entity_id in entity_ids {
        link_stanley_run_clip(&mut work, entity_id).map_err(|e| e.to_string())?;
    }
    if let Some(blocker) = gate_blocker_lines(&work)
        .into_iter()
        .find(|line| line.contains(RUN_CLIP_NAME))
    {
        return Err(format!("Puerta de exportacion: {blocker} (sin cambios)"));
    }
    let snapshot = capture_snapshot(studio);
    studio.doc = work;
    mirror_link_into_json(studio, entity_ids);
    state.undo_stack.push(snapshot);
    state.redo_stack.clear();
    state.selected = Some(RUN_CLIP_NAME.to_owned());
    state.transport = ClipTransport {
        monitor_speed: state.transport.monitor_speed,
        ..ClipTransport::default()
    };
    state.dirty_display = true;
    let names = entity_ids.join(", ");
    Ok(format!(
        "{names} {SPRITE_CLIP_FIELD}: vinculado a '{RUN_CLIP_NAME}' ({RUN_ATLAS_ASSET})"
    ))
}

/// Link one Stanley actor (UI-S14's activate step).
fn commit_link_stanley(
    state: &mut State,
    studio: &mut super::super::Studio,
    entity_id: &str,
) -> Result<String, String> {
    commit_link_many(state, studio, &[entity_id.to_owned()])
}

/// Link every unlinked Stanley actor in one snapshot.
fn commit_link_all_stanley(
    state: &mut State,
    studio: &mut super::super::Studio,
) -> Result<String, String> {
    let ids: Vec<String> = stanley_link_rows(&studio.doc)
        .iter()
        .filter(|row| row.unlinked())
        .map(|row| row.entity_id.clone())
        .collect();
    if ids.is_empty() {
        return Err("Sin referencias a stanley.png sin clip vinculado".to_owned());
    }
    commit_link_many(state, studio, &ids)
}

/// Disconnect one Stanley actor (UI-S14's deactivate step,
/// AC3's negative control): the definition stays, the sprite
/// returns to static `stanley.png`, one snapshot owns the undo.
fn commit_unlink_stanley(
    state: &mut State,
    studio: &mut super::super::Studio,
    entity_id: &str,
) -> Result<String, String> {
    let ids = [entity_id.to_owned()];
    precheck_json_mirror(studio, &ids)?;
    let mut work = studio.doc.clone();
    unlink_stanley_clip(&mut work, entity_id).map_err(|e| e.to_string())?;
    let snapshot = capture_snapshot(studio);
    studio.doc = work;
    mirror_binding_into_json(studio, entity_id);
    state.undo_stack.push(snapshot);
    state.redo_stack.clear();
    Ok(format!(
        "{entity_id} {SPRITE_CLIP_FIELD}: desvinculado; vuelve '{STANLEY_SPRITE_ASSET}' estatico"
    ))
}

/// Refresh the working projection from the document (the one
/// read path for the panel): parseable clips + one diagnostic
/// per corrupt entry (AC4). Selection survives by name; when
/// the selected clip vanished, the first valid clip takes over
/// at 01 paused (UI-A01 reset). Monitor speed always survives
/// (it is view state, never document state — UI-A05/A16).
fn sync_from_doc(state: &mut State, studio: &super::super::Studio) {
    let (working, diags) = studio.doc.animation_clips_with_diagnostics();
    let previous = state.selected.clone();
    state.working = working;
    state.diags = diags;
    // TASK-823: UI-S13 warning rows + export gate, same refresh.
    state.stanley_rows = stanley_link_rows(&studio.doc);
    state.gate_lines = gate_blocker_lines(&studio.doc);
    let still_there = state
        .selected
        .as_ref()
        .is_some_and(|name| state.working.iter().any(|c| &c.name == name));
    if !still_there {
        state.selected = state.working.first().map(|c| c.name.clone());
        state.transport = ClipTransport {
            monitor_speed: state.transport.monitor_speed,
            ..ClipTransport::default()
        };
        state.dirty_display = true;
    } else if previous != state.selected {
        state.dirty_display = true;
    }
    clamp_transport(state);
}

/// Select a clip by name (UI-A01): frame resets to 01 paused,
/// monitor speed preserved. Unknown names leave state intact.
fn select_clip(state: &mut State, name: &str) -> Result<(), String> {
    if !state.working.iter().any(|c| c.name == name) {
        return Err(format!("animation clip '{name}' no encontrado"));
    }
    state.selected = Some(name.to_owned());
    state.transport = ClipTransport {
        monitor_speed: state.transport.monitor_speed,
        ..ClipTransport::default()
    };
    state.edit = None;
    state.dirty_display = true;
    Ok(())
}

/// Play/pause toggle (UI-A02): pressing play on a finished
/// non-looping clip replays from 01 (UI-A06); pausing freezes
/// on the current frame (advance becomes a no-op).
fn toggle_play(state: &mut State) {
    if state.transport.playing {
        state.transport.pause();
        return;
    }
    if let Some(clip) = state.selected_clip().cloned()
        && clip.is_finished(state.transport.elapsed_ms)
    {
        state.transport.seek_ms(0);
    }
    state.transport.play();
    state.dirty_display = true;
}

/// Silent frame seek (UI-A04/A11): teleports the clock and
/// pauses, firing no marker — the next natural advance
/// rebases from here, so jumped-over events never sound.
fn seek_frame_silent(state: &mut State, frame: usize) -> Result<(), String> {
    let clip = state
        .selected_clip()
        .cloned()
        .ok_or_else(|| "Sin clip seleccionado".to_owned())?;
    state.transport.seek_frame(&clip, frame)?;
    state.transport.pause();
    state.dirty_display = true;
    Ok(())
}

/// One natural-advance step (AC2/AC3): crosses markers through
/// the domain transport (once per crossing per actor) and
/// records them in the panel event log. Seek never routes
/// here. Returns the crossings for status/tests.
fn advance_playback(state: &mut State, clip: &AnimationClip, wall_ms: f64) -> Vec<String> {
    let crossings = state.transport.advance(clip, wall_ms);
    for name in &crossings {
        state.event_count += 1;
        state.event_log.push(name.clone());
        if state.event_log.len() > 8 {
            state.event_log.remove(0);
        }
        state.dirty_display = true;
    }
    crossings
}

/// Signature of everything the dynamic hosts render (clip
/// library, strip, proportional track, event diamonds):
/// identities, frames, effective ticks, markers, loop flag
/// and diagnostics. Transport position is NOT part of it —
/// selection tints update per frame in the input loop, while
/// host rebuilds stay rare (never per tick, like the tree).
fn dyn_signature(state: &State) -> String {
    let mut sig = String::new();
    for clip in &state.working {
        let ticks: Vec<String> = (0..clip.frames.len())
            .map(|i| frame_ticks(clip, i).to_string())
            .collect();
        sig.push_str(&format!(
            "{}#{}#{:?}#{}#{}#{}#{};",
            clip.name,
            clip.frames.len(),
            clip.frames,
            ticks.join(","),
            clip.frame_duration_ms,
            clip.loop_ as u8,
            clip.atlas
        ));
        for marker in &clip.markers {
            sig.push_str(&format!("{}@{};", marker.name, marker.elapsed_ms));
        }
        sig.push('|');
    }
    for diag in &state.diags {
        sig.push_str(&format!(
            "D{}:{}:{}:{};",
            diag.index,
            diag.clip_id.as_deref().unwrap_or(""),
            diag.field,
            diag.message
        ));
    }
    for row in &state.stanley_rows {
        sig.push_str(&format!(
            "L{}:{};",
            row.entity_id,
            row.clip.as_deref().unwrap_or("")
        ));
    }
    for line in &state.gate_lines {
        sig.push_str(&format!("G{line};"));
    }
    sig.push_str(&format!("S:{}", state.selected.as_deref().unwrap_or("")));
    sig
}

// ── Dynamic hosts (rebuilt only on signature change) ───────

/// One dynamic panel button (own `Button` marker, never
/// `Tool`): click capture happens in the input loop, the
/// action in [`tick`]. `grow` widens frame-strip buttons and
/// carries the proportional exposure track (flex_grow =
/// ticks, so 9 ticks takes triple the 3-tick width, UI-A09).
fn dyn_button(kind: Kind, label: &str, grow: f32) -> impl Bundle {
    (
        Button(kind),
        Hovered::default(),
        Pickable::default(),
        Node {
            padding: UiRect::axes(px(8), px(4)),
            border_radius: BorderRadius::all(px(4)),
            flex_grow: grow,
            flex_shrink: 1.0,
            flex_basis: if grow > 0.0 { Val::Px(0.0) } else { auto() },
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        },
        BackgroundColor(super::BUTTON),
        children![super::text(label, 12., super::INK)],
    )
}

/// Rebuild the four dynamic hosts when their signature moved:
/// clip library (+ corrupt-entry rows, AC4), frame strip
/// (silent seeks, UI-A04), proportional exposure track
/// (UI-A09) and event diamonds (UI-A11). Children despawn
/// first; the hosts themselves are static chrome. Returns
/// true when a rebuild pass ran (caller stores the signature).
fn rebuild_dynamics(
    state: &State,
    commands: &mut Commands,
    hosts: &Query<(Entity, &Host, Option<&Children>)>,
) -> bool {
    let wanted = dyn_signature(state);
    if wanted == state.dyn_signature {
        return false;
    }
    let mut host_entities: Vec<(Host, Entity)> = Vec::new();
    for (entity, kind, children) in hosts.iter() {
        host_entities.push((*kind, entity));
        if let Some(children) = children {
            for child in children.iter() {
                commands.entity(child).despawn();
            }
        }
    }
    fn spawn_into<B: Bundle>(
        commands: &mut Commands,
        host_entities: &[(Host, Entity)],
        host: Host,
        bundle: B,
    ) {
        if let Some((_, entity)) = host_entities.iter().find(|(k, _)| *k == host) {
            let child = commands.spawn(bundle).id();
            commands.entity(*entity).add_child(child);
        }
    }
    // Clip library: valid clips with counts (UI-A01); corrupt
    // entries as named error rows that never empty the list.
    if state.working.is_empty() && state.diags.is_empty() {
        spawn_into(
            commands,
            &host_entities,
            Host::Clips,
            (
                Node::default(),
                children![super::text(
                    "Sin clips en esta escena. Crea uno con Nuevo clip.",
                    12.,
                    super::HINT
                )],
            ),
        );
    }
    for clip in &state.working {
        let label = format!(
            "{} ({}) {} ticks{}",
            clip.name,
            clip.frames.len(),
            clip.cycle_ticks(),
            if clip.loop_ { " bucle" } else { "" }
        );
        spawn_into(
            commands,
            &host_entities,
            Host::Clips,
            dyn_button(Kind::SelectClip(clip.name.clone()), &label, 0.0),
        );
    }
    for diag in &state.diags {
        let label = format!(
            "ERROR {} clip[{}] {}: {}",
            diag.clip_id.as_deref().unwrap_or("(sin id)"),
            diag.index,
            diag.field,
            diag.message
        );
        spawn_into(
            commands,
            &host_entities,
            Host::Clips,
            (
                Node {
                    padding: UiRect::axes(px(8), px(4)),
                    ..default()
                },
                BackgroundColor(Color::srgb(0.35, 0.12, 0.12)),
                children![super::text(&label, 12., super::INK)],
            ),
        );
    }
    if let Some(clip) = state.selected_clip() {
        for i in 0..clip.frames.len() {
            let marker = marker_at_frame(clip, i).map(|m| format!(" {}", m.name));
            let label = format!("{:02}{}", i + 1, marker.as_deref().unwrap_or(""));
            spawn_into(
                commands,
                &host_entities,
                Host::Strip,
                dyn_button(Kind::FrameSeek(i), &label, 1.0),
            );
            let ticks_label = format!("{}t", frame_ticks(clip, i));
            spawn_into(
                commands,
                &host_entities,
                Host::Track,
                dyn_button(
                    Kind::FrameSeek(i),
                    &ticks_label,
                    frame_ticks(clip, i) as f32,
                ),
            );
        }
        for (frame, name) in markers_by_frame(clip) {
            let label = format!("\u{25c6} {name} @{frame:02}", frame = frame + 1);
            spawn_into(
                commands,
                &host_entities,
                Host::Events,
                dyn_button(Kind::MarkerSeek(frame), &label, 0.0),
            );
        }
    }
    // TASK-823 linkage host: UI-S13 amber warnings (kept while a
    // temporary preview plays — rows read the saved binding, never
    // the transport), per-actor link/unlink (UI-S14), and the
    // read-only export gate with identity + reason per blocker.
    fn spawn_row(
        commands: &mut Commands,
        host_entities: &[(Host, Entity)],
        label: &str,
        bg: Color,
    ) {
        spawn_into(
            commands,
            host_entities,
            Host::Linkage,
            (
                Node {
                    padding: UiRect::axes(px(8), px(4)),
                    ..default()
                },
                BackgroundColor(bg),
                children![super::text(label, 12., super::INK)],
            ),
        );
    }
    let amber = Color::srgb(0.42, 0.30, 0.06);
    let ok_bg = Color::srgb(0.08, 0.28, 0.24);
    let blocked_bg = Color::srgb(0.35, 0.12, 0.12);
    if state.stanley_rows.is_empty() {
        spawn_row(
            commands,
            &host_entities,
            "Sin referencias a stanley.png en esta escena.",
            ok_bg,
        );
    }
    let mut unlinked_count = 0usize;
    for row in &state.stanley_rows {
        if row.unlinked() {
            unlinked_count += 1;
            spawn_row(commands, &host_entities, &row.diagnostic(), amber);
            spawn_into(
                commands,
                &host_entities,
                Host::Linkage,
                dyn_button(
                    Kind::LinkStanley(row.entity_id.clone()),
                    &format!("Vincular {RUN_CLIP_NAME} a {}", row.entity_id),
                    0.0,
                ),
            );
        } else {
            spawn_row(commands, &host_entities, &row.diagnostic(), ok_bg);
            spawn_into(
                commands,
                &host_entities,
                Host::Linkage,
                dyn_button(
                    Kind::UnlinkStanley(row.entity_id.clone()),
                    &format!("Desvincular {}", row.entity_id),
                    0.0,
                ),
            );
        }
    }
    if unlinked_count > 1 {
        spawn_into(
            commands,
            &host_entities,
            Host::Linkage,
            dyn_button(
                Kind::LinkAllStanley,
                &format!("Vincular todos a {RUN_CLIP_NAME}"),
                0.0,
            ),
        );
    }
    if state.gate_lines.is_empty() {
        spawn_row(
            commands,
            &host_entities,
            &format!("Puerta de exportacion ({RUN_CLIP_NAME} / {RUN_ATLAS_ASSET}): sin bloqueos"),
            ok_bg,
        );
    } else {
        spawn_row(
            commands,
            &host_entities,
            &format!(
                "Puerta de exportacion bloqueada ({}): la fuente se conserva",
                state.gate_lines.len()
            ),
            blocked_bg,
        );
        for line in &state.gate_lines {
            spawn_row(commands, &host_entities, line, blocked_bg);
        }
    }
    true
}

// ── Panel chrome ───────────────────────────────────────────

/// One static transport/inspector button: same chrome shape
/// as `dyn_button`, with the panel's Animation `Button`
/// marker so the input loop owns tint + click capture.
fn anim_button(kind: Kind, label: &str) -> impl Bundle {
    (
        Button(kind),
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

fn button_row() -> impl Bundle {
    Node {
        flex_direction: FlexDirection::Row,
        column_gap: px(6),
        row_gap: px(6),
        flex_wrap: FlexWrap::Wrap,
        align_items: AlignItems::Center,
        ..default()
    }
}

fn host_row(kind: Host) -> impl Bundle {
    (
        kind,
        Pickable::IGNORE,
        Node {
            width: percent(100),
            flex_direction: FlexDirection::Row,
            column_gap: px(4),
            row_gap: px(4),
            flex_wrap: FlexWrap::Wrap,
            align_items: AlignItems::Center,
            ..default()
        },
    )
}

/// The space-3 panel root: same `SpaceShell(Animation)`
/// marker and chrome shape as the placeholder it replaces, so
/// `refresh` visibility and the 819 shell contract are
/// unchanged. Static chrome here; dynamic lists live in the
/// four `Host` rows rebuilt by [`rebuild_dynamics`].
pub(super) fn panel() -> impl Bundle {
    (
        super::SpaceShell(super::StudioSpace::Animation),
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
                super::text("Animacion", 20., super::INK)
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
                    height: px(192),
                    flex_shrink: 0.0,
                    ..default()
                },
                BackgroundColor(Color::srgb(0.13, 0.15, 0.19)),
                Pickable::default(),
            ),
            (
                Label(LabelKind::Time),
                Node {
                    width: percent(100),
                    ..default()
                },
                super::text("", 13., super::INK)
            ),
            host_row(Host::Clips),
            super::text(
                "Vinculo Stanley (UI-S13/S14) y puerta de exportacion:",
                12.,
                super::HINT
            ),
            host_row(Host::Linkage),
            (
                button_row(),
                children![
                    anim_button(Kind::StepBack, "Anterior (Izq)"),
                    anim_button(Kind::TogglePlay, "Play/Pausa (Espacio)"),
                    anim_button(Kind::StepForward, "Siguiente (Der)"),
                    anim_button(Kind::Speed(0), "0.25x"),
                    anim_button(Kind::Speed(1), "0.5x"),
                    anim_button(Kind::Speed(2), "1x"),
                    anim_button(Kind::Speed(3), "1.5x"),
                    anim_button(Kind::Speed(4), "2x"),
                    anim_button(Kind::ToggleLoop, "Bucle"),
                ],
            ),
            (
                button_row(),
                children![
                    anim_button(Kind::ToggleOnion, "Papel cebolla"),
                    anim_button(Kind::ToggleAlign, "Alinear vecinos"),
                    anim_button(Kind::ExpMinus, "Exposicion -1t"),
                    anim_button(Kind::ExpPlus, "Exposicion +1t"),
                    anim_button(Kind::ExpEdit, "Editar exposicion"),
                    anim_button(Kind::MarkerEdit, "Editar marcador"),
                    anim_button(Kind::MarkerDelete, "Borrar marcador"),
                ],
            ),
            (
                button_row(),
                children![
                    anim_button(Kind::MoveLeft, "Mover fotograma <"),
                    anim_button(Kind::MoveRight, "Mover fotograma >"),
                    anim_button(Kind::NewClip, "Nuevo clip"),
                    anim_button(Kind::RenameEdit, "Renombrar clip"),
                    anim_button(Kind::UndoClip, "Deshacer clip"),
                    anim_button(Kind::RedoClip, "Rehacer clip"),
                ],
            ),
            (
                Label(LabelKind::EditLine),
                Node {
                    width: percent(100),
                    ..default()
                },
                super::text("", 13., super::TEAL)
            ),
            super::text("Fotogramas (buscar = clic, sin eventos):", 12., super::HINT),
            host_row(Host::Strip),
            super::text(
                "Exposicion proporcional en ticks (clic = fotograma):",
                12.,
                super::HINT
            ),
            host_row(Host::Track),
            super::text("Eventos (clic = fotograma del marcador):", 12., super::HINT),
            host_row(Host::Events),
            super::text(
                "Espacio play/pausa - Izq/Der paso - Inicio/Fin buscar - Ctrl+Z/Y deshacer/rehacer clip en este espacio - 1 vuelve a Escena",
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

/// Whether a panel button renders active (teal) in the input
/// loop: playing transport, loop flag, speed selection,
/// onion/align toggles, current strip frame, current clip.
pub(super) fn button_active(state: &State, kind: &Kind) -> bool {
    match kind {
        Kind::TogglePlay => state.transport.playing,
        Kind::ToggleLoop => state.selected_clip().is_some_and(|c| c.loop_),
        Kind::ToggleOnion => state.onion,
        Kind::ToggleAlign => state.align,
        Kind::Speed(i) => SPEEDS
            .get(*i)
            .is_some_and(|s| (*s - state.transport.monitor_speed).abs() < f64::EPSILON),
        Kind::FrameSeek(i) => state.frame_index() == Some(*i),
        Kind::SelectClip(name) => state.selected.as_deref() == Some(name.as_str()),
        _ => false,
    }
}

/// Run a clip-edit result to its status line: commits finish
/// through dirty/draft/resync; rejections name clip+field and
/// keep the edit open when `keep_editing` (typed commits).
fn run_commit(
    state: &mut State,
    studio: &mut super::super::Studio,
    result: Result<String, String>,
    keep_editing: bool,
) {
    match result {
        Ok(msg) => {
            finish_commit(state, studio, msg);
        }
        Err(e) => {
            if !keep_editing {
                state.edit = None;
            }
            state.set_status(e, true);
        }
    }
}

/// Begin a panel text edit (UI-A15): focusing a field pauses
/// the transport and snapshots the visible frame as the
/// target, so the commit lands where the author looked.
fn begin_edit(state: &mut State, edit: Edit) {
    state.transport.pause();
    state.edit = Some(edit);
}

/// Commit the pending panel edit on Enter (UI-A07/A08/A10):
/// exposure parses visible-range ticks (A08); marker text
/// applies at the snapshotted frame (empty deletes, A10);
/// rename rewrites definition + bindings (AC1). Failures
/// keep the edit open with the named error in status.
fn commit_panel_edit(state: &mut State, studio: &mut super::super::Studio) {
    let Some(edit) = state.edit.clone() else {
        return;
    };
    match &edit {
        Edit::Exposure { frame, buffer } => {
            let frame = *frame;
            match parse_exposure_buffer(buffer) {
                Ok((ticks, adjusted)) => {
                    let result = with_selected_clip(state, studio, |clip| {
                        clip.set_frame_duration_ticks(frame, ticks)?;
                        Ok(format!(
                            "Exposicion del fotograma {:02} de '{}' = {ticks} ticks{}",
                            frame + 1,
                            clip.name,
                            if adjusted {
                                format!(" (ajustado a 1..={MAX_FRAME_TICKS})")
                            } else {
                                String::new()
                            }
                        ))
                    });
                    let keep = result.is_err();
                    if !keep {
                        state.edit = None;
                    }
                    run_commit(state, studio, result, keep);
                }
                Err(e) => state.set_status(e, true),
            }
        }
        Edit::Marker { frame, buffer } => {
            let (frame, buffer) = (*frame, buffer.clone());
            let result = with_selected_clip(state, studio, |clip| {
                apply_marker_text(clip, frame, &buffer)?;
                if buffer.trim().is_empty() {
                    Ok(format!(
                        "Marcador borrado en el fotograma {:02} de '{}'",
                        frame + 1,
                        clip.name
                    ))
                } else {
                    Ok(format!(
                        "Marcador '{}' en el fotograma {:02} de '{}'",
                        buffer.trim(),
                        frame + 1,
                        clip.name
                    ))
                }
            });
            let keep = result.is_err();
            if !keep {
                state.edit = None;
            }
            run_commit(state, studio, result, keep);
        }
        Edit::Rename { buffer } => {
            let result = commit_rename(state, studio, buffer);
            let keep = result.is_err();
            if !keep {
                state.edit = None;
            }
            run_commit(state, studio, result, keep);
        }
    }
}

/// Per-frame space-3 logic, called from the bounded
/// `studio_ui::input` branch while `Animation` is active (and
/// never in Escena, Sprite y Atlas or Rigging). Owns no
/// `Action`: every effect lands in `State`, the preview image
/// or — through the surgical doc writes — the scene clips.
#[allow(clippy::too_many_arguments)]
// Generic over the canvas/labels query filters: the
// registered queries in `studio_ui.rs` carry `Without`
// filters disjoint from the SpriteAtlas panel's queries
// (union B0001 avoidance; see AnimRes there).
pub(super) fn tick<CF: QueryFilter, LF: QueryFilter>(
    mut state: Option<ResMut<State>>,
    studio: &mut super::super::Studio,
    keys: &ButtonInput<KeyCode>,
    texts: &mut MessageReader<KeyboardInput>,
    commands: &mut Commands,
    images: &mut Assets<Image>,
    mut canvas: Query<
        (
            &Canvas,
            &ComputedNode,
            &UiGlobalTransform,
            &mut ImageNode,
            &mut Node,
        ),
        CF,
    >,
    mut labels: Query<(&Label, &mut Text), LF>,
    hosts: &Query<(Entity, &Host, Option<&Children>)>,
    clicked: Option<Kind>,
) {
    let Some(state) = state.as_deref_mut() else {
        // No panel state (twin without setup): still drain the
        // keyboard messages so nothing leaks into other spaces.
        texts.read().count();
        return;
    };
    sync_from_doc(state, studio);

    // ── Typed characters (always drained exactly here) ──
    let editing = state.edit.is_some();
    for event in texts.read() {
        if event.state != bevy::input::ButtonState::Pressed || !editing {
            continue;
        }
        if event.key_code == KeyCode::Backspace {
            if let Some(edit) = &mut state.edit {
                match edit {
                    Edit::Exposure { buffer, .. }
                    | Edit::Marker { buffer, .. }
                    | Edit::Rename { buffer } => {
                        buffer.pop();
                    }
                }
            }
        } else if let Some(text) = &event.text {
            let clean: String = text.chars().filter(|c| !c.is_control()).collect();
            if let Some(edit) = &mut state.edit {
                match edit {
                    Edit::Exposure { buffer, .. }
                    | Edit::Marker { buffer, .. }
                    | Edit::Rename { buffer } => {
                        buffer.push_str(&clean);
                    }
                }
            }
        }
    }

    // ── Panel button clicks (captured in the input loop) ──
    match clicked.clone() {
        Some(Kind::SelectClip(name)) => match select_clip(state, &name) {
            Ok(()) => state.set_status(format!("Clip '{name}'"), false),
            Err(e) => state.set_status(e, true),
        },
        Some(Kind::TogglePlay) => {
            toggle_play(state);
            let clip_name = state.selected.clone().unwrap_or_default();
            let playing = state.transport.playing;
            state.set_status(
                format!(
                    "{} '{}'",
                    if playing { "Reproduciendo" } else { "Pausa" },
                    clip_name
                ),
                false,
            );
        }
        Some(Kind::StepBack) | Some(Kind::StepForward) => {
            let forward = matches!(clicked, Some(Kind::StepForward));
            if let Some(clip) = state.selected_clip().cloned() {
                state.transport.step(&clip, forward);
                state.dirty_display = true;
            }
        }
        Some(Kind::Speed(i)) => {
            if let Some(speed) = SPEEDS.get(i).copied()
                && let Err(e) = state.transport.set_monitor_speed(speed)
            {
                state.set_status(e, true);
            }
        }
        Some(Kind::ToggleLoop) => {
            let result = with_selected_clip(state, studio, |clip| {
                clip.loop_ = !clip.loop_;
                Ok(format!(
                    "Bucle {} en '{}'",
                    if clip.loop_ { "activo" } else { "inactivo" },
                    clip.name
                ))
            });
            run_commit(state, studio, result, false);
        }
        Some(Kind::ToggleOnion) => {
            state.onion = !state.onion;
            state.dirty_display = true;
        }
        Some(Kind::ToggleAlign) => {
            state.align = !state.align;
            if state.align {
                state.onion = true;
            }
            state.dirty_display = true;
        }
        Some(Kind::FrameSeek(i)) => {
            if let Err(e) = seek_frame_silent(state, i) {
                state.set_status(e, true);
            }
        }
        Some(Kind::MarkerSeek(frame)) => {
            let label = state
                .selected_clip()
                .and_then(|clip| marker_at_frame(clip, frame).map(|m| m.name.clone()));
            if let Err(e) = seek_frame_silent(state, frame) {
                state.set_status(e, true);
            } else if let Some(name) = label {
                state.set_status(
                    format!("Evento '{name}' en el fotograma {:02}", frame + 1),
                    false,
                );
            }
        }
        Some(Kind::ExpMinus) | Some(Kind::ExpPlus) => {
            let delta: i32 = if matches!(clicked, Some(Kind::ExpPlus)) {
                1
            } else {
                -1
            };
            if let (Some(clip), Some(frame)) = (state.selected_clip().cloned(), state.frame_index())
            {
                let next = frame_ticks(&clip, frame) as i32 + delta;
                let result = with_selected_clip(state, studio, |clip| {
                    let ticks = u32::try_from(next).unwrap_or(0);
                    clip.set_frame_duration_ticks(frame, ticks)?;
                    Ok(format!(
                        "Exposicion del fotograma {:02} de '{}' = {ticks} ticks",
                        frame + 1,
                        clip.name
                    ))
                });
                run_commit(state, studio, result, false);
            }
        }
        Some(Kind::ExpEdit) => {
            if let (Some(clip), Some(frame)) = (state.selected_clip().cloned(), state.frame_index())
            {
                begin_edit(
                    state,
                    Edit::Exposure {
                        frame,
                        buffer: frame_ticks(&clip, frame).to_string(),
                    },
                );
            } else {
                state.set_status("Sin fotograma para editar exposicion", true);
            }
        }
        Some(Kind::MarkerEdit) => {
            if let (Some(clip), Some(frame)) = (state.selected_clip().cloned(), state.frame_index())
            {
                let buffer = marker_at_frame(&clip, frame)
                    .map(|m| m.name.clone())
                    .unwrap_or_default();
                begin_edit(state, Edit::Marker { frame, buffer });
            } else {
                state.set_status("Sin fotograma para editar marcador", true);
            }
        }
        Some(Kind::MarkerDelete) => {
            if let Some(frame) = state.frame_index() {
                let result = with_selected_clip(state, studio, |clip| {
                    apply_marker_text(clip, frame, "")?;
                    Ok(format!(
                        "Marcador borrado en el fotograma {:02} de '{}'",
                        frame + 1,
                        clip.name
                    ))
                });
                run_commit(state, studio, result, false);
            }
        }
        Some(Kind::MoveLeft) | Some(Kind::MoveRight) => {
            if let Some(from) = state.frame_index() {
                let to_signed = from as i32
                    + if matches!(clicked, Some(Kind::MoveRight)) {
                        1
                    } else {
                        -1
                    };
                if let Ok(to) = usize::try_from(to_signed) {
                    let result = with_selected_clip(state, studio, |clip| {
                        clip.move_frame(from, to)?;
                        Ok(format!(
                            "Fotograma {:02} movido a la posicion {:02} en '{}'",
                            from + 1,
                            to + 1,
                            clip.name
                        ))
                    });
                    let ok = result.is_ok();
                    run_commit(state, studio, result, false);
                    if ok {
                        // Follow the moved frame (silent seek).
                        let _ = seek_frame_silent(state, to);
                    }
                } else {
                    state.set_status("El fotograma ya esta en el extremo", true);
                }
            }
        }
        Some(Kind::UndoClip) => {
            if let Err(e) = undo_clip(state, studio) {
                state.set_status(e, true);
            }
        }
        Some(Kind::RedoClip) => {
            if let Err(e) = redo_clip(state, studio) {
                state.set_status(e, true);
            }
        }
        Some(Kind::NewClip) => {
            let result = commit_new_clip(state, studio);
            run_commit(state, studio, result, false);
        }
        Some(Kind::RenameEdit) => {
            if let Some(name) = state.selected.clone() {
                begin_edit(state, Edit::Rename { buffer: name });
            } else {
                state.set_status("Sin clip para renombrar", true);
            }
        }
        Some(Kind::LinkStanley(entity_id)) => {
            let result = commit_link_stanley(state, studio, &entity_id);
            run_commit(state, studio, result, false);
        }
        Some(Kind::LinkAllStanley) => {
            let result = commit_link_all_stanley(state, studio);
            run_commit(state, studio, result, false);
        }
        Some(Kind::UnlinkStanley(entity_id)) => {
            let result = commit_unlink_stanley(state, studio, &entity_id);
            run_commit(state, studio, result, false);
        }
        None => {}
    }

    // ── Keyboard: edit commit/cancel, transport, clip undo ──
    let ctrl = keys.any_pressed([
        KeyCode::ControlLeft,
        KeyCode::ControlRight,
        KeyCode::SuperLeft,
        KeyCode::SuperRight,
    ]);
    if state.edit.is_some() {
        if keys.just_pressed(KeyCode::Enter) {
            commit_panel_edit(state, studio);
        } else if keys.just_pressed(KeyCode::Escape) {
            state.edit = None;
            state.set_status("Edicion cancelada", false);
        }
    } else if ctrl && keys.just_pressed(KeyCode::KeyZ) {
        let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
        let result = if shift {
            redo_clip(state, studio)
        } else {
            undo_clip(state, studio)
        };
        if let Err(e) = result {
            state.set_status(e, true);
        }
    } else if ctrl && keys.just_pressed(KeyCode::KeyY) {
        if let Err(e) = redo_clip(state, studio) {
            state.set_status(e, true);
        }
    } else if keys.just_pressed(KeyCode::Space) {
        toggle_play(state);
    } else if keys.just_pressed(KeyCode::ArrowLeft) {
        if let Some(clip) = state.selected_clip().cloned() {
            state.transport.step(&clip, false);
            state.dirty_display = true;
        }
    } else if keys.just_pressed(KeyCode::ArrowRight) {
        if let Some(clip) = state.selected_clip().cloned() {
            state.transport.step(&clip, true);
            state.dirty_display = true;
        }
    } else if keys.just_pressed(KeyCode::Home) {
        if let Err(e) = seek_frame_silent(state, 0) {
            state.set_status(e, true);
        }
    } else if keys.just_pressed(KeyCode::End) {
        let last = state
            .selected_clip()
            .map_or(0, |c| c.frames.len().saturating_sub(1));
        if let Err(e) = seek_frame_silent(state, last) {
            state.set_status(e, true);
        }
    }

    // ── Natural playback advance (events only from here) ──
    let now = Instant::now();
    let delta_ms = state
        .last_tick
        .map_or(0.0, |t| now.duration_since(t).as_secs_f64() * 1000.0)
        .min(500.0);
    state.last_tick = Some(now);
    if state.transport.playing
        && state.edit.is_none()
        && let Some(clip) = state.selected_clip().cloned()
    {
        let before = state.frame_index();
        let crossings = advance_playback(state, &clip, delta_ms);
        if state.frame_index() != before {
            state.dirty_display = true;
        }
        if !crossings.is_empty() {
            state.set_status(
                format!("Evento {} (x{})", crossings.join(", "), state.event_count),
                false,
            );
        }
    }

    // ── Dynamic hosts + preview + labels ──
    if rebuild_dynamics(state, commands, hosts) {
        state.dyn_signature = dyn_signature(state);
    }
    tick_display(state, studio, images, &mut canvas);
    tick_labels(state, &mut labels);
}

/// `editor.Sprite2D` asset ref of the Escena selection (the
/// same reading `refresh` uses): the atlas fallback when a
/// clip leaves its own `atlas` empty (domain rule).
fn selected_sprite_asset(studio: &super::super::Studio) -> Option<String> {
    studio.selected_entity().and_then(|e| {
        e["components"]
            .as_array()
            .and_then(|cs| {
                cs.iter()
                    .find(|c| c["type_id"] == "editor.Sprite2D")
                    .and_then(|c| c.pointer("/values/asset"))
                    .and_then(|v| v.as_str())
            })
            .map(str::to_owned)
    })
}

/// Filesystem key for the cached atlas decode: ref + mtime +
/// size, so a space-2 regeneration (new PNG) refreshes the
/// preview while steady clips never re-read the file.
fn atlas_file_key(root: &Path, asset_ref: &str) -> (String, std::path::PathBuf) {
    let relative = asset_ref.strip_prefix("resources/").unwrap_or(asset_ref);
    let direct = root.join("resources").join(relative);
    // TASK-823: shipped Islas keeps movimiento.png under a
    // resources subfolder; fall back to the shared resolver so
    // the preview reads the same file the link chose.
    let path = if direct.is_file() {
        direct.clone()
    } else {
        resolve_atlas_path(root, asset_ref).unwrap_or(direct)
    };
    let key = match std::fs::metadata(&path) {
        Ok(meta) => {
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            format!("{asset_ref}|{}|{}", modified, meta.len())
        }
        Err(_) => format!("{asset_ref}|missing"),
    };
    (key, path)
}

/// Ensure the decoded atlas RGBA cache matches `asset_ref`.
/// Failures (missing/corrupt/non-PNG) cache an honest error
/// naming the ref; they never touch the clip list or files.
fn ensure_atlas(state: &mut State, studio: &super::super::Studio, asset_ref: &str) {
    let (key, path) = atlas_file_key(&studio.root, asset_ref);
    if key == state.atlas_key {
        return;
    }
    state.atlas_key = key;
    state.atlas_rgba = None;
    state.preview_key.clear();
    // The author ref itself must stay inside resources/
    // (no `..` escape); the absolute project prefix is fine.
    let relative_ref = asset_ref.strip_prefix("resources/").unwrap_or(asset_ref);
    let safe = Path::new(relative_ref)
        .components()
        .all(|c| !matches!(c, std::path::Component::ParentDir));
    if !safe {
        state.atlas_error = Some(format!("Atlas '{asset_ref}': ruta fuera del proyecto"));
        return;
    }
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) => {
            state.atlas_error = Some(format!("Atlas '{asset_ref}' ({}): {e}", path.display()));
            return;
        }
    };
    let img = match Image::from_buffer(
        &bytes,
        bevy::image::ImageType::Format(bevy::image::ImageFormat::Png),
        bevy::image::CompressedImageFormats::default(),
        true,
        bevy::image::ImageSampler::nearest(),
        bevy::asset::RenderAssetUsages::default(),
    ) {
        Ok(img) => img,
        Err(e) => {
            state.atlas_error = Some(format!("Atlas '{asset_ref}' no decodifica: {e}"));
            return;
        }
    };
    let (w, h) = (
        img.texture_descriptor.size.width,
        img.texture_descriptor.size.height,
    );
    let rgba = img.data.clone().unwrap_or_default();
    if rgba.len() < (w as usize) * (h as usize) * 4 {
        state.atlas_error = Some(format!(
            "Atlas '{asset_ref}': píxeles incompletos ({}x{w}x{h})",
            rgba.len()
        ));
        return;
    }
    state.atlas_error = None;
    state.atlas_rgba = Some((rgba, w, h));
}

/// Refresh the frame preview: crop the current rect from the
/// decoded atlas, composite onion neighbors when enabled,
/// upload only when the preview key (clip/frame/toggles/
/// atlas file) changed. Out-of-atlas rects name clip+field
/// in the status line (AC4) and clear the preview — the
/// document and sibling clips stay fully available.
fn tick_display<CF: QueryFilter>(
    state: &mut State,
    studio: &super::super::Studio,
    images: &mut Assets<Image>,
    canvas: &mut Query<
        (
            &Canvas,
            &ComputedNode,
            &UiGlobalTransform,
            &mut ImageNode,
            &mut Node,
        ),
        CF,
    >,
) {
    let clear = |state: &mut State,
                 canvas: &mut Query<
        (
            &Canvas,
            &ComputedNode,
            &UiGlobalTransform,
            &mut ImageNode,
            &mut Node,
        ),
        CF,
    >| {
        if let Some((_, _, _, mut inode, _)) = canvas.iter_mut().next()
            && inode.image != ImageNode::default().image
        {
            inode.image = ImageNode::default().image;
        }
        state.preview_image = None;
    };
    let Some(clip) = state.selected_clip().cloned() else {
        clear(state, canvas);
        state.preview_key.clear();
        return;
    };
    let Some(frame) = state.frame_index() else {
        clear(state, canvas);
        state.preview_key = format!("{}|vacio", clip.name);
        return;
    };
    let asset_ref = if clip.atlas.trim().is_empty() {
        selected_sprite_asset(studio).unwrap_or_default()
    } else {
        clip.atlas.clone()
    };
    if !asset_ref.trim().is_empty() {
        ensure_atlas(state, studio, &asset_ref);
    }
    let key = format!(
        "{}|{frame}|{}|{}|{}",
        clip.name, state.onion as u8, state.align as u8, state.atlas_key
    );
    if key == state.preview_key && (state.preview_image.is_some() || state.preview_error.is_some())
    {
        return;
    }
    state.preview_key = key;
    let Some((atlas, atlas_w, atlas_h)) = state.atlas_rgba.clone() else {
        clear(state, canvas);
        if asset_ref.trim().is_empty() {
            state.preview_error = Some(format!(
                "Clip '{}' sin atlas (atlas vacio y sin asset seleccionado)",
                clip.name
            ));
        } else {
            state.preview_error = None; // atlas_error line explains.
        }
        return;
    };
    let rect = clip.frames[frame];
    let Some(current) = crop_rgba(&atlas, atlas_w, atlas_h, rect) else {
        clear(state, canvas);
        state.preview_error = Some(format!(
            "animation clip '{}' frames[{frame}] ({},{},{},{}) fuera del atlas '{asset_ref}' ({atlas_w}x{atlas_h})",
            clip.name, rect.x, rect.y, rect.w, rect.h
        ));
        return;
    };
    let (w, h) = (rect.w as usize, rect.h as usize);
    let (prev_img, next_img) = if state.onion && clip.frames.len() > 1 {
        let len = clip.frames.len();
        let prev_rect = clip.frames[(frame + len - 1) % len];
        let next_rect = clip.frames[(frame + 1) % len];
        (
            crop_rgba(&atlas, atlas_w, atlas_h, prev_rect)
                .filter(|_| prev_rect.w as usize == w && prev_rect.h as usize == h),
            crop_rgba(&atlas, atlas_w, atlas_h, next_rect)
                .filter(|_| next_rect.w as usize == w && next_rect.h as usize == h),
        )
    } else {
        (None, None)
    };
    // Prototype ghost separation is 28 px on a 160 px cell;
    // scale it with the rect so smaller cells separate less.
    let offset_x = if state.onion && !state.align {
        ((w as i32) * 28 / 160).max(1)
    } else {
        0
    };
    let bytes = composite_onion(
        &current,
        prev_img.as_deref(),
        next_img.as_deref(),
        w,
        h,
        offset_x,
    );
    let handle = match &state.preview_image {
        Some(existing) if state.uploaded_size == (w as u32, h as u32) => {
            if let Some(mut img) = images.get_mut(existing) {
                img.data = Some(bytes);
            }
            existing.clone()
        }
        _ => {
            let mut img = Image::new(
                bevy::render::render_resource::Extent3d {
                    width: w as u32,
                    height: h as u32,
                    depth_or_array_layers: 1,
                },
                bevy::render::render_resource::TextureDimension::D2,
                bytes,
                bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
                bevy::asset::RenderAssetUsages::default(),
            );
            img.sampler = bevy::image::ImageSampler::nearest();
            state.uploaded_size = (w as u32, h as u32);
            let created = images.add(img);
            state.preview_image = Some(created.clone());
            created
        }
    };
    if let Some((_, _, _, mut inode, mut node)) = canvas.iter_mut().next() {
        if inode.image != handle {
            inode.image = handle;
        }
        // Contain-fit into the 320x192 preview box (nearest
        // upscale only: pixels stay crisp at any cell size).
        let scale = (320.0 / w as f32).min(192.0 / h as f32);
        let (want_w, want_h) = (Val::Px(w as f32 * scale), Val::Px(h as f32 * scale));
        if node.width != want_w {
            node.width = want_w;
        }
        if node.height != want_h {
            node.height = want_h;
        }
    }
    state.preview_error = None;
    state.dirty_display = false;
}

/// Monitor speed readout (UI-A05): 1.0 prints as `1x`, the
/// fractional steps keep their exact selector spelling.
fn fmt_speed(speed: f64) -> String {
    if (speed - speed.round()).abs() < f64::EPSILON {
        format!("{}x", speed.round() as i64)
    } else {
        format!("{speed}x")
    }
}

/// Panel text lines from cached state only (no document
/// reads): title, source/time readout (UI-A14), transport
/// timecode, pending edit buffer (UI-A15) and status. Writes
/// only when the value changes, like the Escena inspector.
fn tick_labels<LF: QueryFilter>(state: &State, labels: &mut Query<(&Label, &mut Text), LF>) {
    let clip = state.selected_clip();
    let title = match clip {
        Some(clip) => format!(
            "Animacion - {} ({} fotogramas, {} ticks, {})",
            clip.name,
            clip.frames.len(),
            clip.cycle_ticks(),
            fmt_seconds(clip.cycle_duration_ms())
        ),
        None if state.diags.is_empty() => "Animacion - sin clips".to_owned(),
        None => "Animacion - sin clips validos (ver errores)".to_owned(),
    };
    let info = match clip {
        Some(clip) => {
            let diag_note = state
                .diags
                .iter()
                .find(|d| d.clip_id.as_deref() == Some(clip.name.as_str()))
                .map_or(String::new(), |d| {
                    format!(" - ERROR {}: {}", d.field, d.message)
                });
            match state.frame_index().and_then(|f| frame_readout(clip, f)) {
                Some(r) => format!(
                    "Origen {}, {} - {}x{} - {:.2} fps medios - Ciclo {} ticks ({}){}",
                    r.rect.x,
                    r.rect.y,
                    r.rect.w,
                    r.rect.h,
                    r.fps,
                    r.cycle_ticks,
                    fmt_seconds(r.cycle_ms),
                    diag_note
                ),
                None => format!("Clip '{}' sin fotogramas.{}", clip.name, diag_note),
            }
        }
        None => match state.diags.first() {
            Some(d) => format!(
                "ERROR {} clip[{}]: {}",
                d.clip_id.as_deref().unwrap_or("(sin id)"),
                d.index,
                d.message
            ),
            None => "Crea un clip con Nuevo clip para empezar.".to_owned(),
        },
    };
    let time = match (clip, state.frame_index()) {
        (Some(clip), Some(frame)) => {
            let start = clip.frame_start_ms(frame).unwrap_or(0);
            let marker_note = marker_at_frame(clip, frame)
                .map_or_else(|| "Sin evento".to_owned(), |m| format!("Evento {}", m.name));
            let playing = if state.transport.playing {
                "Reproduciendo"
            } else {
                "Pausa"
            };
            let last = state
                .event_log
                .last()
                .map_or(String::new(), |n| format!(" - ultimo evento: {n}"));
            format!(
                "Fotograma {:02}/{} - Tiempo {} / {} - {} - vel {} - Bucle {} - {} - Eventos {} {}",
                frame + 1,
                clip.frames.len(),
                fmt_seconds(start),
                fmt_seconds(clip.cycle_duration_ms()),
                playing,
                fmt_speed(state.transport.monitor_speed),
                if clip.loop_ { "si" } else { "no" },
                marker_note,
                state.event_count,
                last
            )
        }
        _ => "Fotograma --/--".to_owned(),
    };
    let edit_line = match &state.edit {
        None => String::new(),
        Some(Edit::Exposure { frame, buffer }) => format!(
            "Exposicion fotograma {:02}: {buffer}| Enter=aplicar Esc=cancelar (ticks {MIN_FRAME_TICKS}..={MAX_FRAME_TICKS})",
            frame + 1
        ),
        Some(Edit::Marker { frame, buffer }) => format!(
            "Marcador fotograma {:02}: {buffer}| Enter=aplicar (vacio=borrar) Esc=cancelar",
            frame + 1
        ),
        Some(Edit::Rename { buffer }) => {
            format!("Nombre del clip: {buffer}| Enter=aplicar Esc=cancelar")
        }
    };
    let status = if !state.status.is_empty() {
        if state.has_error {
            format!("Error: {}", state.status)
        } else {
            state.status.clone()
        }
    } else if let Some(error) = &state.preview_error {
        format!("Error: {error}")
    } else if let Some(error) = &state.atlas_error {
        format!("Error: {error}")
    } else {
        String::new()
    };
    for (kind, mut text) in labels.iter_mut() {
        let value = match kind.0 {
            LabelKind::Title => &title,
            LabelKind::Info => &info,
            LabelKind::Time => &time,
            LabelKind::EditLine => &edit_line,
            LabelKind::Status => &status,
        };
        if text.0 != *value {
            text.0.clone_from(value);
        }
    }
}

// ─── TASK-822 tests ──────────────────────────────────────────
// Pure helpers (exposure parse, readouts, markers, crops,
// onion composite), document surgery on scratch Studios
// (exposure 36->42, marker isolation, rename bindings,
// corrupt-entry preservation, save/reopen), transport
// semantics through the panel helpers (two actors, silent
// seek, loop end, monitor-only speed), and a headless App
// twin driving the real `input`/`refresh` systems (the 820
// pattern). Live-window mouse/keyboard legs run against the
// podman Xvfb harness; nothing here claims them.
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    /// Correr of the ficha: 12 frames 160x128 from cell 24 on
    /// an 8-column sheet, 3 ticks (50 ms) each, loop, with
    /// `paso` anchored at frame 01 (0 ms) and `pisada` at 07
    /// (300 ms); the prototype repeats `paso`, but the domain
    /// requires unique marker names (`validate` rejects dups).
    fn correr_clip() -> AnimationClip {
        let frames = (24..36)
            .map(|cell| AtlasRect {
                x: (cell % 8) * 160,
                y: (cell / 8) * 128,
                w: 160,
                h: 128,
            })
            .collect();
        AnimationClip {
            name: "Correr".to_owned(),
            atlas: "movimiento.png".to_owned(),
            frames,
            frame_duration_ms: 50,
            loop_: true,
            markers: vec![
                AnimationMarker {
                    name: "paso".to_owned(),
                    elapsed_ms: 0,
                },
                // Domain names are unique per clip (validate):
                // the prototype's second `paso` (07) is `pisada`.
                AnimationMarker {
                    name: "pisada".to_owned(),
                    elapsed_ms: 300,
                },
            ],
            frame_durations_ms: Vec::new(),
        }
    }

    fn freno_clip() -> AnimationClip {
        AnimationClip {
            name: "Freno".to_owned(),
            atlas: "movimiento.png".to_owned(),
            frames: (0..6)
                .map(|i| AtlasRect {
                    x: i * 160,
                    y: 640,
                    w: 160,
                    h: 128,
                })
                .collect(),
            frame_duration_ms: 50,
            loop_: false,
            markers: Vec::new(),
            frame_durations_ms: Vec::new(),
        }
    }

    fn tmp_project(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("mcode-822-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(dir.join("resources")).unwrap();
        fs::create_dir_all(dir.join("scenes")).unwrap();
        dir
    }

    /// Scratch scene: Player bound to Correr + the given raw
    /// `animation_clips` entries (tests pass corruptions too).
    fn scratch_studio(tag: &str, clips: Value) -> (PathBuf, PathBuf, super::super::super::Studio) {
        let dir = tmp_project(tag);
        fs::write(dir.join("resources/movimiento.png"), b"PNG").unwrap();
        let scene = json!({
            "version": "0.1", "scene_id": "room", "name": "Room",
            "entities": [{
                "id": "p", "name": "Player",
                "components": [
                    {"type_id": "editor.Transform2D", "values": {"translation": {"x": 0.0, "y": 0.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}},
                    {"type_id": "editor.Sprite2D", "values": {"asset": "movimiento.png", "clip": "Correr", "clip_auto_play": true, "color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}, "anchor": "Center"}},
                ]
            }],
            "animation_clips": clips,
        });
        let path = dir.join("scenes/room.scene.json");
        fs::write(&path, scene.to_string()).unwrap();
        let studio = super::super::super::Studio::read(&path).unwrap();
        (dir, path, studio)
    }

    fn synced_state(studio: &super::super::super::Studio) -> State {
        let mut state = State::default();
        sync_from_doc(&mut state, studio);
        state
    }

    #[test]
    fn exposure_parse_rounds_clamps_and_rejects() {
        // UI-A08: reference rounds to nearest and limits
        // 1..=120; adjustments are flagged, never silent.
        assert_eq!(parse_exposure_buffer("3").unwrap(), (3, false));
        assert_eq!(parse_exposure_buffer("2.6").unwrap(), (3, true));
        assert_eq!(parse_exposure_buffer("2.4").unwrap(), (2, true));
        assert_eq!(parse_exposure_buffer("121").unwrap(), (120, true));
        assert_eq!(parse_exposure_buffer("0").unwrap(), (1, true));
        assert_eq!(parse_exposure_buffer("-3").unwrap(), (1, true));
        assert_eq!(parse_exposure_buffer(" 9 ").unwrap(), (9, false));
        for bad in ["abc", "", "inf", "-inf", "NaN", "1e999"] {
            assert!(parse_exposure_buffer(bad).is_err(), "must reject {bad:?}");
        }
    }

    #[test]
    fn correr_counts_readout_and_proportional_track() {
        let correr = correr_clip();
        let freno = freno_clip();
        assert_eq!(correr.frames.len(), 12);
        assert_eq!(freno.frames.len(), 6);
        assert_eq!(correr.cycle_ticks(), 36);
        assert_eq!(correr.cycle_duration_ms(), 600);
        // UI-A14 clean frame 02: #25 in prototype numbering
        // is rect origin 160,384; 20 fps medios; time 0.050 s.
        let r = frame_readout(&correr, 1).unwrap();
        assert_eq!(
            (r.rect.x, r.rect.y, r.rect.w, r.rect.h),
            (160, 384, 160, 128)
        );
        assert_eq!(r.start_ms, 50);
        assert_eq!(fmt_seconds(r.start_ms), "0.050 s");
        assert_eq!(r.fps, 20.0);
        // Frame 03 starts at 0.100 s with origin x=320 (UI-A04).
        let r2 = frame_readout(&correr, 2).unwrap();
        assert_eq!((r2.rect.x, r2.start_ms), (320, 100));
        assert_eq!(fmt_seconds(r2.start_ms), "0.100 s");
        // UI-A11 diamonds: paso at 01, pisada at 07.
        assert_eq!(
            markers_by_frame(&correr),
            vec![(0, "paso".to_owned()), (6, "pisada".to_owned())]
        );
        assert_eq!(
            marker_at_frame(&correr, 6).map(|m| m.name.as_str()),
            Some("pisada")
        );
        assert_eq!(marker_at_frame(&correr, 1), None);
        // UI-A09: uniform thirds here; 9 vs 3 ticks is 3x.
        let fractions = track_fractions(&correr);
        assert_eq!(fractions.len(), 12);
        assert!((fractions[0] - 1.0 / 12.0).abs() < 1e-9);
        let mut stretched = correr.clone();
        stretched.set_frame_duration_ticks(0, 9).unwrap();
        assert_eq!(stretched.cycle_ticks(), 42);
        assert_eq!(stretched.frame_start_ms(1), Some(150));
        let wide = track_fractions(&stretched);
        assert!(
            (wide[0] / wide[1] - 3.0).abs() < 1e-9,
            "9t must be 3x 3t: {wide:?}"
        );
        assert_eq!(fmt_seconds(150), "0.150 s");
        assert_eq!(fmt_seconds(stretched.cycle_duration_ms()), "0.700 s");
    }

    #[test]
    fn exposure_edit_42_ticks_undo_redo_and_save_reopen() {
        // AC1/AC5/A07 through the panel surgery: 3->9 ticks
        // on frame 01, exact undo/redo, then save + reopen.
        let clips = json!([serde_json::to_value(correr_clip()).unwrap()]);
        let (dir, path, mut studio) = scratch_studio("exp", clips);
        let mut state = synced_state(&studio);
        assert_eq!(state.selected.as_deref(), Some("Correr"));
        let result = with_selected_clip(&mut state, &mut studio, |clip| {
            clip.set_frame_duration_ticks(0, 9)?;
            Ok("exposicion 9t".to_owned())
        });
        assert_eq!(result.unwrap(), "exposicion 9t");
        finish_commit(&mut state, &mut studio, "exposicion 9t".to_owned());
        let edited = studio.doc.animation_clip("Correr").unwrap();
        assert_eq!(edited.cycle_ticks(), 42);
        assert_eq!(edited.frame_durations_ms.len(), 12);
        assert_eq!(edited.frame_durations_ms[0], 150);
        assert!(edited.frame_durations_ms[1..].iter().all(|d| *d == 50));
        // Envelope mirrors the projection (save reads it).
        let env = studio.json["animation_clips"][0]
            .get("frame_durations_ms")
            .and_then(Value::as_array)
            .unwrap();
        assert_eq!(env[0], json!(150));
        assert!(studio.dirty);
        // Undo restores the legacy uniform shape byte-wise.
        undo_clip(&mut state, &mut studio).unwrap();
        let undone = studio.doc.animation_clip("Correr").unwrap();
        assert_eq!(undone.cycle_ticks(), 36);
        assert!(undone.frame_durations_ms.is_empty());
        assert!(
            studio.json["animation_clips"][0]
                .get("frame_durations_ms")
                .is_none()
        );
        redo_clip(&mut state, &mut studio).unwrap();
        assert_eq!(
            studio.doc.animation_clip("Correr").unwrap().cycle_ticks(),
            42
        );
        // Reorder frames 02<->03 (move index 2 to index 1),
        // save, and reopen: order + times persist (AC1).
        let result = with_selected_clip(&mut state, &mut studio, |clip| {
            clip.move_frame(2, 1)?;
            Ok("movido".to_owned())
        });
        result.unwrap();
        finish_commit(&mut state, &mut studio, "movido".to_owned());
        studio.save(&path).unwrap();
        assert!(!studio.dirty);
        let reopened = super::super::super::Studio::read(&path).unwrap();
        let clip = reopened.doc.animation_clip("Correr").unwrap();
        assert_eq!(clip.cycle_ticks(), 42);
        assert_eq!(clip.frames[1].x, 320, "former frame 03 now sits second");
        assert_eq!(clip.frames[2].x, 160, "former frame 02 now sits third");
        assert_eq!(clip.frame_durations_ms[0], 150);
        assert_eq!(
            clip.markers,
            vec![
                AnimationMarker {
                    name: "paso".to_owned(),
                    elapsed_ms: 0
                },
                AnimationMarker {
                    name: "pisada".to_owned(),
                    elapsed_ms: 300
                },
            ]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn marker_edit_isolated_delete_and_undo() {
        // UI-A10: write at 02, rename, delete to Sin evento;
        // the paso neighbors at 01/07 never move, undo exact.
        let clips = json!([serde_json::to_value(correr_clip()).unwrap()]);
        let (dir, _path, mut studio) = scratch_studio("mark", clips);
        let mut state = synced_state(&studio);
        let names_at = |studio: &super::super::super::Studio| -> Vec<(String, u32)> {
            studio
                .doc
                .animation_clip("Correr")
                .unwrap()
                .markers
                .iter()
                .map(|m| (m.name.clone(), m.elapsed_ms))
                .collect()
        };
        let original = names_at(&studio);
        // Delete where nothing exists: named error, no write.
        let raw_before = studio.json["animation_clips"].clone();
        let result = with_selected_clip(&mut state, &mut studio, |clip| {
            apply_marker_text(clip, 1, "")?;
            Ok("borrado".to_owned())
        });
        assert!(
            matches!(&result, Err(e) if e.contains("Sin evento")),
            "{result:?}"
        );
        assert_eq!(studio.json["animation_clips"], raw_before);
        assert!(
            state.undo_stack.is_empty(),
            "rejected edits push no history"
        );
        // Add prueba at frame 02 (50 ms), rename it, delete it.
        for text in ["prueba", "sonic"] {
            let result = with_selected_clip(&mut state, &mut studio, |clip| {
                apply_marker_text(clip, 1, text)?;
                Ok("ok".to_owned())
            });
            result.unwrap();
            finish_commit(&mut state, &mut studio, "ok".to_owned());
        }
        assert_eq!(
            names_at(&studio),
            vec![
                ("paso".to_owned(), 0),
                ("pisada".to_owned(), 300),
                ("sonic".to_owned(), 50),
            ]
        );
        let result = with_selected_clip(&mut state, &mut studio, |clip| {
            apply_marker_text(clip, 1, "")?;
            Ok("borrado".to_owned())
        });
        result.unwrap();
        finish_commit(&mut state, &mut studio, "borrado".to_owned());
        assert_eq!(names_at(&studio), original);
        assert_eq!(
            marker_at_frame(&studio.doc.animation_clip("Correr").unwrap(), 1),
            None
        );
        // Three undos walk back: delete, rename, add.
        undo_clip(&mut state, &mut studio).unwrap();
        assert!(
            names_at(&studio)
                .iter()
                .any(|(n, ms)| n == "sonic" && *ms == 50)
        );
        undo_clip(&mut state, &mut studio).unwrap();
        assert!(
            names_at(&studio)
                .iter()
                .any(|(n, ms)| n == "prueba" && *ms == 50)
        );
        undo_clip(&mut state, &mut studio).unwrap();
        assert_eq!(names_at(&studio), original);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn new_clip_creates_selects_and_undoes() {
        // AC1 create: generated unique name, one frame copied
        // from the current frame, becomes selection at 01.
        let clips = json!([serde_json::to_value(correr_clip()).unwrap()]);
        let (dir, _path, mut studio) = scratch_studio("newclip", clips);
        let mut state = synced_state(&studio);
        seek_frame_silent(&mut state, 2).unwrap();
        let msg = commit_new_clip(&mut state, &mut studio).unwrap();
        assert!(msg.contains("clip1"), "{msg}");
        finish_commit(&mut state, &mut studio, msg);
        let created = studio.doc.animation_clip("clip1").unwrap();
        assert_eq!(created.frames.len(), 1);
        assert_eq!(created.frames[0].x, 320, "copies the visible frame 03 rect");
        assert_eq!(state.selected.as_deref(), Some("clip1"));
        assert_eq!(state.frame_index(), Some(0));
        assert!(studio.json["animation_clips"].as_array().unwrap().len() == 2);
        undo_clip(&mut state, &mut studio).unwrap();
        assert!(studio.doc.animation_clip("clip1").is_none());
        assert_eq!(state.selected.as_deref(), Some("Correr"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn seek_is_silent_and_step_wraps_paused() {
        // UI-A03/A04/AC3: seeking over a marker fires nothing;
        // stepping pauses and wraps 01<->12 on a looping clip.
        let correr = correr_clip();
        let mut state = State {
            working: vec![correr.clone()],
            selected: Some("Correr".to_owned()),
            ..State::default()
        };
        seek_frame_silent(&mut state, 6).unwrap();
        assert_eq!(state.transport.elapsed_ms, 300);
        assert_eq!(state.frame_index(), Some(6));
        assert!(!state.transport.playing);
        assert_eq!(state.event_count, 0, "seek must never fire the paso at 07");
        assert_eq!(state.transport.step(&correr, false), Some(5));
        assert_eq!(state.transport.step(&correr, true), Some(6));
        seek_frame_silent(&mut state, 0).unwrap();
        assert_eq!(
            state.transport.step(&correr, false),
            Some(11),
            "01 back wraps to 12"
        );
        assert_eq!(
            state.transport.step(&correr, true),
            Some(0),
            "12 forward wraps to 01"
        );
        assert!(!state.transport.playing, "stepping pauses");
        assert_eq!(state.event_count, 0);
        // Continuous scrub maps fraction -> authoring TIME:
        // uniform 250/600 ms lands on frame 06 (index 5)...
        assert_eq!(seek_fraction_frame(&correr, 250.0 / 600.0), Some(5));
        // ...while a stretched first frame makes 1/12 of the
        // cycle still frame 01 (index-percent would say 02).
        let mut stretched = correr.clone();
        stretched.set_frame_duration_ticks(0, 9).unwrap();
        assert_eq!(seek_fraction_frame(&stretched, 1.0 / 12.0), Some(0));
        assert_eq!(seek_fraction_frame(&stretched, 150.0 / 700.0), Some(1));
    }

    #[test]
    fn two_actors_cross_once_per_crossing() {
        // AC2/AC3: two actors share Correr; indices at authoring
        // ticks 0/3/35/36 are 0/1/11/0; each actor crosses
        // paso exactly once per lap; pause freezes one actor.
        let correr = correr_clip();
        let mut actor_a = State {
            working: vec![correr.clone()],
            selected: Some("Correr".to_owned()),
            ..State::default()
        };
        let mut actor_b = actor_a.clone();
        for state in [&mut actor_a, &mut actor_b] {
            state.transport.play();
        }
        let indices = |s: &State| s.frame_index();
        assert_eq!((indices(&actor_a), indices(&actor_b)), (Some(0), Some(0)));
        let ca = advance_playback(&mut actor_a, &correr, 50.0);
        let cb = advance_playback(&mut actor_b, &correr, 50.0);
        assert!(ca.is_empty() && cb.is_empty(), "tick 3 fires nothing yet");
        assert_eq!((indices(&actor_a), indices(&actor_b)), (Some(1), Some(1)));
        let ca = advance_playback(&mut actor_a, &correr, 533.0);
        let cb = advance_playback(&mut actor_b, &correr, 533.0);
        assert_eq!(ca, vec!["pisada".to_owned()], "07 crossed once by A");
        assert_eq!(cb, vec!["pisada".to_owned()], "07 crossed once by B");
        assert_eq!((indices(&actor_a), indices(&actor_b)), (Some(11), Some(11)));
        let ca = advance_playback(&mut actor_a, &correr, 17.0);
        let cb = advance_playback(&mut actor_b, &correr, 17.0);
        assert_eq!(
            ca,
            vec!["paso".to_owned()],
            "wrap fires paso at 01 once (A)"
        );
        assert_eq!(
            cb,
            vec!["paso".to_owned()],
            "wrap fires paso at 01 once (B)"
        );
        assert_eq!((indices(&actor_a), indices(&actor_b)), (Some(0), Some(0)));
        assert_eq!((actor_a.event_count, actor_b.event_count), (2, 2));
        // Pausing one actor freezes only that actor (AC2).
        actor_a.transport.pause();
        advance_playback(&mut actor_a, &correr, 100.0);
        advance_playback(&mut actor_b, &correr, 100.0);
        assert_eq!(actor_a.transport.elapsed_ms, 600);
        assert_eq!(actor_b.transport.elapsed_ms, 700);
        assert_eq!((indices(&actor_a), indices(&actor_b)), (Some(0), Some(2)));
    }

    #[test]
    fn loop_end_replay_and_monitor_speed_only() {
        // UI-A05/A06: non-loop stops on the last frame and
        // replay starts at 01; 2x covers the 0.600 s cycle in
        // ~300 ms wall without touching authoring durations.
        let freno = freno_clip();
        let mut state = State {
            working: vec![freno.clone()],
            selected: Some("Freno".to_owned()),
            ..State::default()
        };
        state.transport.play();
        advance_playback(&mut state, &freno, 1_000.0);
        assert!(!state.transport.playing, "non-looping transport stops");
        assert_eq!(state.frame_index(), Some(5), "stops ON the last frame");
        toggle_play(&mut state);
        assert!(state.transport.playing);
        assert_eq!(state.transport.elapsed_ms, 0, "replay from 01");
        assert_eq!(state.frame_index(), Some(0));
        // Speed is monitor-only (REF-SPI-01/AC5).
        let correr = correr_clip();
        let mut fast = State {
            working: vec![correr.clone()],
            selected: Some("Correr".to_owned()),
            ..State::default()
        };
        fast.transport.set_monitor_speed(2.0).unwrap();
        fast.transport.play();
        advance_playback(&mut fast, &correr, 300.0);
        assert_eq!(
            fast.transport.elapsed_ms, 600,
            "2x: 300 ms wall = full cycle"
        );
        assert_eq!(fast.frame_index(), Some(0));
        assert_eq!(fast.selected_clip().unwrap().cycle_ticks(), 36);
        assert_eq!(
            fast.selected_clip().unwrap(),
            &correr,
            "clip data untouched"
        );
        let mut slow = State::default();
        slow.transport.set_monitor_speed(0.5).unwrap();
        slow.transport.play();
        advance_playback(&mut slow, &correr, 1_200.0);
        assert_eq!(
            slow.transport.elapsed_ms, 600,
            "0.5x: 1200 ms wall = full cycle"
        );
        assert!(slow.transport.set_monitor_speed(0.0).is_err());
        assert!(slow.transport.set_monitor_speed(f64::NAN).is_err());
    }

    #[test]
    fn corrupt_entries_keep_siblings_and_raw_bytes() {
        // AC4/UI-A01 negative: a zero-size clip and an
        // unparseable entry diagnose by id+field while Correr
        // stays listed, editable, and byte-preserved siblings.
        let roto = json!({
            "name": "Roto", "atlas": "movimiento.png",
            "frames": [{"x": 0, "y": 0, "w": 0, "h": 0}],
            "frame_duration_ms": 50, "loop": false,
        });
        let garbage = json!({"name": "Basura", "frames": [{"x": "a", "y": 0, "w": 8, "h": 8}], "frame_duration_ms": 50});
        let clips = json!([serde_json::to_value(correr_clip()).unwrap(), roto, garbage]);
        let (dir, _path, mut studio) = scratch_studio("corrupt", clips);
        let raw_garbage = studio.json["animation_clips"][2].clone();
        let raw_roto = studio.json["animation_clips"][1].clone();
        let mut state = synced_state(&studio);
        assert_eq!(state.working.len(), 2, "parseable clips stay listed");
        assert_eq!(state.working[0].name, "Correr");
        assert_eq!(state.diags.len(), 2);
        let roto_diag = &state.diags[0];
        assert_eq!(roto_diag.clip_id.as_deref(), Some("Roto"));
        assert_eq!(roto_diag.field, "animation_clips[1]");
        assert!(
            roto_diag.message.contains("frames[0]"),
            "{}",
            roto_diag.message
        );
        assert_eq!(state.diags[1].index, 2);
        assert_eq!(
            state.selected.as_deref(),
            Some("Correr"),
            "siblings survive"
        );
        // Editing Correr rewrites only its raw entry.
        let result = with_selected_clip(&mut state, &mut studio, |clip| {
            clip.set_frame_duration_ticks(0, 9)?;
            Ok("ok".to_owned())
        });
        result.unwrap();
        finish_commit(&mut state, &mut studio, "ok".to_owned());
        assert_eq!(
            studio.json["animation_clips"][1], raw_roto,
            "roto untouched"
        );
        assert_eq!(
            studio.json["animation_clips"][2], raw_garbage,
            "garbage untouched"
        );
        assert_eq!(
            studio.json["animation_clips"][0]["frame_durations_ms"][0],
            json!(150)
        );
        // The broken cell itself crops to nothing (no panic).
        let roto_clip = studio.doc.animation_clip("Roto").unwrap();
        assert_eq!(crop_rgba(&[0u8; 64], 4, 4, roto_clip.frames[0]), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rename_rewrites_bindings_and_undoes_them() {
        // AC1 naming: definition + Sprite2D bindings move as
        // one snapshot-guarded edit on both document sides.
        let clips = json!([serde_json::to_value(correr_clip()).unwrap()]);
        let (dir, _path, mut studio) = scratch_studio("rename", clips);
        let mut state = synced_state(&studio);
        let bound = |studio: &super::super::super::Studio| {
            studio.json["entities"][0]["components"][1]["values"]["clip"]
                .as_str()
                .map(str::to_owned)
        };
        assert_eq!(bound(&studio).as_deref(), Some("Correr"));
        assert_eq!(
            commit_rename(&mut state, &mut studio, "Corre").unwrap(),
            "Clip renombrado a 'Corre'"
        );
        finish_commit(&mut state, &mut studio, "renombrado".to_owned());
        assert!(studio.doc.animation_clip("Correr").is_none());
        assert!(studio.doc.animation_clip("Corre").is_some());
        assert_eq!(bound(&studio).as_deref(), Some("Corre"));
        assert_eq!(state.selected.as_deref(), Some("Corre"));
        // Collision and empty names reject without writes.
        assert!(commit_rename(&mut state, &mut studio, "  ").is_err());
        undo_clip(&mut state, &mut studio).unwrap();
        assert!(studio.doc.animation_clip("Correr").is_some());
        assert_eq!(bound(&studio).as_deref(), Some("Correr"));
        assert_eq!(state.selected.as_deref(), Some("Correr"));
        redo_clip(&mut state, &mut studio).unwrap();
        assert_eq!(bound(&studio).as_deref(), Some("Corre"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn onion_composite_and_crop_bounds() {
        // UI-A12 mechanism: current opaque pixels exact under
        // any neighbor blend; crops refuse out-of-atlas rects.
        let prev = vec![0, 255, 0, 255, 0, 255, 0, 255];
        let next = vec![0, 0, 255, 255, 0, 0, 255, 0];
        let current = vec![255, 0, 0, 255, 10, 10, 10, 0];
        for offset in [0, 2, -2] {
            let out = composite_onion(&current, Some(&prev), Some(&next), 2, 1, offset);
            assert_eq!(
                &out[0..4],
                &[255, 0, 0, 255],
                "opaque current exact (offset {offset})"
            );
        }
        let aligned = composite_onion(&current, Some(&prev), None, 2, 1, 0);
        let shifted = composite_onion(&current, Some(&prev), None, 2, 1, 1);
        assert_ne!(aligned, shifted, "ghost offset must move the neighbor");
        let atlas: Vec<u8> = (0..4 * 4 * 4).map(|i| i as u8).collect();
        let inside = crop_rgba(
            &atlas,
            4,
            4,
            AtlasRect {
                x: 1,
                y: 1,
                w: 2,
                h: 2,
            },
        )
        .unwrap();
        assert_eq!(inside.len(), 16);
        assert_eq!(
            crop_rgba(
                &atlas,
                4,
                4,
                AtlasRect {
                    x: 3,
                    y: 0,
                    w: 2,
                    h: 1
                }
            ),
            None
        );
        assert_eq!(
            crop_rgba(
                &atlas,
                4,
                4,
                AtlasRect {
                    x: 0,
                    y: 0,
                    w: 0,
                    h: 1
                }
            ),
            None
        );
        assert_eq!(
            crop_rgba(
                &atlas[..8],
                4,
                4,
                AtlasRect {
                    x: 0,
                    y: 0,
                    w: 1,
                    h: 1
                }
            ),
            None
        );
    }

    // ── Headless App twin (the 820 pattern) ──
    // The mouse-drag scrub mapping needs layout sizes the
    // twin does not compute; its legs are the pure helpers
    // above plus the live Xvfb harness. Everything driven
    // here goes through the public message/query surface.

    fn twin_project() -> (PathBuf, PathBuf) {
        let dir = tmp_project("twin");
        fs::write(dir.join("resources/movimiento.png"), b"PNG").unwrap();
        let clips = json!([
            serde_json::to_value(correr_clip()).unwrap(),
            serde_json::to_value(freno_clip()).unwrap(),
        ]);
        let scene = json!({
            "version": "0.1", "scene_id": "room", "name": "Room",
            "entities": [{
                "id": "p", "name": "Player",
                "components": [
                    {"type_id": "editor.Transform2D", "values": {"translation": {"x": 0.0, "y": 0.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}},
                    {"type_id": "editor.Sprite2D", "values": {"asset": "movimiento.png", "clip": "Correr", "clip_auto_play": true, "color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0}, "anchor": "Center"}},
                ]
            }],
            "animation_clips": clips,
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
        app.add_message::<AppExit>();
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

    fn type_text(app: &mut App, text: &str, key: KeyCode) {
        use bevy::input::{ButtonState, keyboard::KeyboardInput};
        for ch in text.chars() {
            app.world_mut().write_message(KeyboardInput {
                key_code: key,
                logical_key: bevy::input::keyboard::Key::Character(ch.to_string().into()),
                state: ButtonState::Pressed,
                text: Some(ch.to_string().into()),
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        }
        app.update();
        for _ in text.chars() {
            app.world_mut().write_message(KeyboardInput {
                key_code: key,
                logical_key: bevy::input::keyboard::Key::Character(" ".into()),
                state: ButtonState::Released,
                text: None,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        }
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
        // The click itself may rebuild (and despawn) this
        // very button (dynamic hosts): clearing hover on a
        // gone entity is a test-harness no-op, not a panic.
        if let Ok(mut e) = app.world_mut().get_entity_mut(entity) {
            e.insert(Hovered(false));
        }
    }

    fn find_buttons(app: &mut App, kind: &Kind) -> Vec<Entity> {
        let world = app.world_mut();
        let mut query = world.query::<(&Button, Entity)>();
        query
            .iter(world)
            .filter(|(b, _)| &b.0 == kind)
            .map(|(_, e)| e)
            .collect()
    }

    fn find_button(app: &mut App, kind: &Kind) -> Entity {
        find_buttons(app, kind).into_iter().next().unwrap()
    }

    fn panel_state(app: &App) -> &State {
        app.world().resource::<State>()
    }

    #[test]
    fn native_space3_select_play_step_speed_and_typed_marker() {
        let (dir, scene) = twin_project();
        let mut app = twin_app(&scene);
        app.update();
        {
            let world = app.world_mut();
            assert_eq!(world.query::<&Canvas>().iter(world).count(), 1);
            assert!(app.world().get_resource::<State>().is_some());
        }
        // Digit3 opens Animacion; dynamic hosts spawn on the
        // signature pass (one extra update for Commands).
        tap_key(&mut app, KeyCode::Digit3);
        app.update();
        app.update();
        assert_eq!(
            app.world().resource::<super::super::ActiveSpace>().0,
            super::super::StudioSpace::Animation
        );
        assert_eq!(panel_state(&app).selected.as_deref(), Some("Correr"));
        assert_eq!(
            panel_state(&app).frame_index(),
            Some(0),
            "select resets to 01"
        );
        assert_eq!(
            find_buttons(&mut app, &Kind::SelectClip("Freno".to_owned())).len(),
            1
        );
        assert_eq!(
            find_buttons(&mut app, &Kind::FrameSeek(1)).len(),
            2,
            "strip + track"
        );
        assert_eq!(find_buttons(&mut app, &Kind::MarkerSeek(6)).len(), 1);
        // Broken atlas bytes: honest named error, panel alive.
        assert!(
            panel_state(&app)
                .atlas_error
                .as_deref()
                .is_some_and(|e| e.contains("movimiento.png")),
            "status: {:?}",
            panel_state(&app).atlas_error
        );
        // Select Freno (6 frames) then Correr back (UI-A01).
        let freno_btn = find_button(&mut app, &Kind::SelectClip("Freno".to_owned()));
        click_entity(&mut app, freno_btn);
        assert_eq!(panel_state(&app).selected.as_deref(), Some("Freno"));
        assert_eq!(panel_state(&app).selected_clip().unwrap().frames.len(), 6);
        let correr_btn = find_button(&mut app, &Kind::SelectClip("Correr".to_owned()));
        click_entity(&mut app, correr_btn);
        assert_eq!(panel_state(&app).frame_index(), Some(0));
        // Space toggles play there and back (UI-A02).
        tap_key(&mut app, KeyCode::Space);
        assert!(panel_state(&app).transport.playing);
        tap_key(&mut app, KeyCode::Space);
        assert!(!panel_state(&app).transport.playing);
        // Right arrow steps paused to frame 02 (UI-A03).
        tap_key(&mut app, KeyCode::ArrowRight);
        assert_eq!(panel_state(&app).frame_index(), Some(1));
        assert!(!panel_state(&app).transport.playing);
        // Speed buttons are monitor-only (UI-A05).
        let half = find_button(&mut app, &Kind::Speed(1));
        click_entity(&mut app, half);
        assert_eq!(panel_state(&app).transport.monitor_speed, 0.5);
        let onion = find_button(&mut app, &Kind::ToggleOnion);
        click_entity(&mut app, onion);
        assert!(panel_state(&app).onion);
        // Typed marker at the visible frame (UI-A10/A15):
        // starting playback, focusing the field pauses, the
        // commit lands on frame 02 and fires nothing.
        tap_key(&mut app, KeyCode::Space);
        assert!(panel_state(&app).transport.playing);
        let marker_edit = find_button(&mut app, &Kind::MarkerEdit);
        click_entity(&mut app, marker_edit);
        assert!(!panel_state(&app).transport.playing, "focus pauses (A15)");
        assert!(matches!(
            panel_state(&app).edit,
            Some(Edit::Marker { frame: 1, .. })
        ));
        type_text(&mut app, "prueba", KeyCode::KeyP);
        tap_key(&mut app, KeyCode::Enter);
        assert!(panel_state(&app).edit.is_none());
        let clip = app
            .world()
            .resource::<super::super::super::Studio>()
            .doc
            .animation_clip("Correr")
            .unwrap();
        assert!(
            clip.markers
                .iter()
                .any(|m| m.name == "prueba" && m.elapsed_ms == 50)
        );
        assert_eq!(
            panel_state(&app).event_count,
            0,
            "editing/seeking fires nothing"
        );
        // Escape cancels an exposure edit without quitting or
        // switching space; digits type instead of switching.
        let exp_edit = find_button(&mut app, &Kind::ExpEdit);
        click_entity(&mut app, exp_edit);
        type_text(&mut app, "3", KeyCode::Digit3);
        app.update();
        assert_eq!(
            app.world().resource::<super::super::ActiveSpace>().0,
            super::super::StudioSpace::Animation,
            "digit must type, not switch, while editing"
        );
        assert!(matches!(
            panel_state(&app).edit,
            Some(Edit::Exposure { .. })
        ));
        tap_key(&mut app, KeyCode::Escape);
        assert!(panel_state(&app).edit.is_none(), "Escape cancels the edit");
        assert_eq!(
            app.world().resource::<super::super::ActiveSpace>().0,
            super::super::StudioSpace::Animation,
            "Escape while editing must not quit/switch"
        );
        assert!(
            app.world()
                .get_resource::<super::super::super::Studio>()
                .is_some()
        );
        // Round-trip through Escena keeps transport (UI-A16
        // persistence half; Rigging consumption is 824's).
        tap_key(&mut app, KeyCode::Digit1);
        tap_key(&mut app, KeyCode::Digit3);
        app.update();
        assert_eq!(panel_state(&app).frame_index(), Some(1));
        assert_eq!(panel_state(&app).transport.monitor_speed, 0.5);
        let _ = fs::remove_dir_all(&dir);
    }

    // ── TASK-823 tests (Stanley link + gate, window leg) ──

    /// Scratch scene: `player` showing static `stanley.png`
    /// (optionally already bound), optional raw clips entry,
    /// optional atlas file at `resources/movimiento.png`.
    fn stanley_studio(
        tag: &str,
        bound: Option<(&str, bool)>,
        clips: Option<Value>,
        with_atlas: bool,
    ) -> (PathBuf, PathBuf, super::super::super::Studio) {
        let dir = tmp_project(tag);
        // service_locator roots the Studio at the project.json
        // ancestor; without it root = scenes/ and the atlas
        // resolution under resources/ would miss.
        fs::write(dir.join("project.json"), "{}").unwrap();
        if with_atlas {
            fs::write(dir.join("resources/movimiento.png"), b"PNG").unwrap();
        }
        let mut sprite_values = json!({
            "asset": "stanley.png",
            "color": {"r": 1.0, "g": 1.0, "b": 1.0, "a": 1.0},
            "anchor": "BottomCenter"
        });
        if let Some((clip, auto)) = bound {
            sprite_values["clip"] = json!(clip);
            sprite_values["clip_auto_play"] = json!(auto);
        }
        let mut scene = json!({
            "version": "0.1", "scene_id": "room", "name": "Room",
            "entities": [{
                "id": "player", "name": "Stanley",
                "components": [
                    {"type_id": "editor.Transform2D", "values": {"translation": {"x": 0.0, "y": 0.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}},
                    {"type_id": "editor.Sprite2D", "values": sprite_values},
                ]
            }],
        });
        if let Some(clips) = clips {
            scene["animation_clips"] = clips;
        }
        let path = dir.join("scenes/room.scene.json");
        fs::write(&path, scene.to_string()).unwrap();
        let studio = super::super::super::Studio::read(&path).unwrap();
        (dir, path, studio)
    }

    #[test]
    fn stanley_link_persists_plays_undoes_and_unlinks() {
        // UI-S13/S14 through the panel surgery: amber warning,
        // link Correr over movimiento.png, transport indices
        // 0/1/11/0 at ticks 0/3/35/36, save+reopen, undo/redo,
        // disconnect back to static stanley.png.
        let (dir, path, mut studio) = stanley_studio("link823", None, None, true);
        let mut state = synced_state(&studio);
        assert_eq!(state.stanley_rows.len(), 1);
        assert!(state.stanley_rows[0].unlinked());
        let diag = state.stanley_rows[0].diagnostic();
        assert!(
            diag.contains("player")
                && diag.contains("editor.Sprite2D.clip")
                && diag.contains("Sin clip vinculado")
                && diag.contains("stanley.png"),
            "{diag}"
        );
        assert_eq!(find_unlinked_stanley_refs(&studio.doc).len(), 1);
        assert!(state.gate_lines.is_empty(), "{:?}", state.gate_lines);
        let msg = commit_link_stanley(&mut state, &mut studio, "player").unwrap();
        assert!(msg.contains("player") && msg.contains("Correr"), "{msg}");
        finish_commit(&mut state, &mut studio, msg);
        let clip = studio.doc.animation_clip("Correr").unwrap();
        assert_eq!(clip.atlas, RUN_ATLAS_ASSET);
        assert_eq!(clip.frames.len(), 12);
        let f0 = clip.frames[0];
        assert_eq!((f0.x, f0.y, f0.w, f0.h), (0, 384, 160, 128), "cell 24");
        let f11 = clip.frames[11];
        assert_eq!(
            (f11.x, f11.y, f11.w, f11.h),
            (480, 512, 160, 128),
            "cell 35"
        );
        // Envelope mirrors definition + binding (save reads it).
        assert_eq!(studio.json["animation_clips"][0]["name"], json!("Correr"));
        let values = &studio.json["entities"][0]["components"][1]["values"];
        assert_eq!(values["clip"], json!("Correr"));
        assert_eq!(values["clip_auto_play"], json!(true));
        assert_eq!(values["asset"], json!("stanley.png"));
        assert_eq!(state.selected.as_deref(), Some("Correr"));
        assert_eq!(state.selected_clip().unwrap().atlas, RUN_ATLAS_ASSET);
        assert_eq!(state.stanley_rows[0].clip.as_deref(), Some("Correr"));
        assert!(find_unlinked_stanley_refs(&studio.doc).is_empty());
        // Playback over the linked atlas: 0/3/35/36 ticks -> 0/1/11/0.
        state.transport.play();
        advance_playback(&mut state, &clip, 50.0);
        assert_eq!(state.frame_index(), Some(1));
        advance_playback(&mut state, &clip, 533.0);
        assert_eq!(state.frame_index(), Some(11));
        let crossings = advance_playback(&mut state, &clip, 17.0);
        assert_eq!(state.frame_index(), Some(0));
        assert_eq!(
            crossings,
            vec!["paso".to_owned()],
            "paso once per lap, never on load/seek"
        );
        // Persisted across save+reopen.
        studio.save(&path).unwrap();
        let reopened = super::super::super::Studio::read(&path).unwrap();
        assert!(reopened.doc.animation_clip("Correr").is_some());
        assert!(find_unlinked_stanley_refs(&reopened.doc).is_empty());
        drop(reopened);
        // Panel undo removes definition + binding together; redo back.
        undo_clip(&mut state, &mut studio).unwrap();
        assert!(studio.doc.animation_clip("Correr").is_none());
        assert!(
            studio.json["entities"][0]["components"][1]["values"]
                .get("clip")
                .is_none(),
            "binding undone in envelope"
        );
        assert!(state.stanley_rows[0].unlinked());
        redo_clip(&mut state, &mut studio).unwrap();
        assert!(studio.doc.animation_clip("Correr").is_some());
        assert!(!state.stanley_rows[0].unlinked());
        // Disconnect: definition stays, static sprite returns (UI-S14).
        let msg = commit_unlink_stanley(&mut state, &mut studio, "player").unwrap();
        assert!(msg.contains("editor.Sprite2D.clip"), "{msg}");
        finish_commit(&mut state, &mut studio, msg);
        assert!(
            studio.doc.animation_clip("Correr").is_some(),
            "definition survives unlink"
        );
        let values = &studio.json["entities"][0]["components"][1]["values"];
        assert!(values.get("clip").is_none());
        assert_eq!(values["asset"], json!("stanley.png"));
        assert!(state.stanley_rows[0].unlinked());
        undo_clip(&mut state, &mut studio).unwrap();
        assert!(!state.stanley_rows[0].unlinked(), "undo of unlink relinks");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn gate_blocker_lines_name_clip_frame_and_reason() {
        // AC3/UI gate visible before emit: identity + motive,
        // source preserved (read-only).
        let irregular = AnimationClip {
            name: "Roto".to_owned(),
            atlas: "movimiento.png".to_owned(),
            frames: vec![AtlasRect {
                x: 1200,
                y: 0,
                w: 160,
                h: 128,
            }],
            frame_duration_ms: 50,
            loop_: true,
            markers: Vec::new(),
            frame_durations_ms: Vec::new(),
        };
        let clips = json!([serde_json::to_value(&irregular).unwrap()]);
        let (dir, _path, studio) = stanley_studio("gate823", None, Some(clips), true);
        let lines = gate_blocker_lines(&studio.doc);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].contains("'Roto'")
                && lines[0].contains("frame 0")
                && lines[0].contains("export of 'Roto' blocked"),
            "{}",
            lines[0]
        );
        assert!(
            studio.doc.animation_clip("Roto").is_some(),
            "gate never loses the source"
        );
        let _ = fs::remove_dir_all(&dir);
        // Invalid clip (zero-size frame) blocks by identity too.
        let mut invalid = irregular.clone();
        invalid.frames[0] = AtlasRect {
            x: 0,
            y: 0,
            w: 0,
            h: 128,
        };
        let clips = json!([serde_json::to_value(&invalid).unwrap()]);
        let (dir, _path, studio) = stanley_studio("gate823b", None, Some(clips), true);
        let lines = gate_blocker_lines(&studio.doc);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].contains("animation clip 'Roto'") && lines[0].contains("frames[0]"),
            "{}",
            lines[0]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn stanley_link_negatives_mutate_nothing() {
        // Atlas absent: refuse naming actor+atlas; doc+envelope+
        // history exactly intact.
        let (dir, _path, mut studio) = stanley_studio("noatlas823", None, None, false);
        let mut state = synced_state(&studio);
        let doc_before = studio.doc.clone();
        let json_before = studio.json.clone();
        let err = commit_link_stanley(&mut state, &mut studio, "player").unwrap_err();
        assert!(
            err.contains("player") && err.contains(RUN_ATLAS_ASSET) && err.contains("sin cambios"),
            "{err}"
        );
        assert_eq!(studio.doc, doc_before);
        assert_eq!(studio.json, json_before);
        assert!(state.undo_stack.is_empty());
        let _ = fs::remove_dir_all(&dir);
        // Ghost actor (atlas present): domain refuses naming
        // actor+field; unlink of a ghost likewise. No mutation.
        let (dir, _path, mut studio) = stanley_studio("ghost823", None, None, true);
        let mut state = synced_state(&studio);
        let doc_before = studio.doc.clone();
        let json_before = studio.json.clone();
        let err = commit_link_stanley(&mut state, &mut studio, "ghost").unwrap_err();
        assert!(
            err.contains("ghost") && err.contains("editor.Sprite2D.clip"),
            "{err}"
        );
        let err = commit_unlink_stanley(&mut state, &mut studio, "ghost").unwrap_err();
        assert!(err.contains("ghost"), "{err}");
        assert_eq!(studio.doc, doc_before);
        assert_eq!(studio.json, json_before);
        assert!(state.undo_stack.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atlas_resolution_finds_stanley_subdir_and_reports_absent() {
        // Shipped Islas layout: movimiento.png under
        // resources/stanley/. Absent reports None (link refuses).
        let dir = tmp_project("atlasres823");
        assert!(resolve_atlas_path(&dir, RUN_ATLAS_ASSET).is_none());
        fs::create_dir_all(dir.join("resources/stanley")).unwrap();
        fs::write(dir.join("resources/stanley/movimiento.png"), b"PNG").unwrap();
        assert_eq!(
            resolve_atlas_path(&dir, RUN_ATLAS_ASSET),
            Some(dir.join("resources/stanley/movimiento.png"))
        );
        let (key, path) = atlas_file_key(&dir, RUN_ATLAS_ASSET);
        assert_eq!(path, dir.join("resources/stanley/movimiento.png"));
        assert!(
            key.contains("movimiento.png") && !key.ends_with("missing"),
            "{key}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// Twin scene: Stanley unlinked, Roto irregular over the
    /// atlas gate, atlas bytes under resources/stanley/.
    fn twin_stanley_project() -> (PathBuf, PathBuf) {
        let dir = tmp_project("twinstanley823");
        fs::write(dir.join("project.json"), "{}").unwrap();
        fs::create_dir_all(dir.join("resources/stanley")).unwrap();
        fs::write(dir.join("resources/stanley/movimiento.png"), b"PNG").unwrap();
        let roto = AnimationClip {
            name: "Roto".to_owned(),
            atlas: "movimiento.png".to_owned(),
            frames: vec![AtlasRect {
                x: 1200,
                y: 0,
                w: 160,
                h: 128,
            }],
            frame_duration_ms: 50,
            loop_: true,
            markers: Vec::new(),
            frame_durations_ms: Vec::new(),
        };
        let scene = json!({
            "version": "0.1", "scene_id": "room", "name": "Room",
            "entities": [{
                "id": "player", "name": "Stanley",
                "components": [
                    {"type_id": "editor.Transform2D", "values": {"translation": {"x": 0.0, "y": 0.0}, "rotation": 0.0, "scale": {"x": 1.0, "y": 1.0}}},
                    {"type_id": "editor.Sprite2D", "values": {"asset": "stanley.png", "anchor": "BottomCenter"}},
                ]
            }],
            "animation_clips": [serde_json::to_value(&roto).unwrap()],
        });
        let path = dir.join("scenes/room.scene.json");
        fs::write(&path, scene.to_string()).unwrap();
        (dir, path)
    }

    #[test]
    fn native_space3_stanley_link_play_and_unlink() {
        // UI-S13/S14 through the real input/refresh surface:
        // amber warning + gate blocker visible, click-link,
        // play/step/speed over Correr, click-unlink back to
        // static stanley.png, space round-trip keeps rows.
        let (dir, scene) = twin_stanley_project();
        let mut app = twin_app(&scene);
        app.update();
        tap_key(&mut app, KeyCode::Digit3);
        app.update();
        app.update();
        assert_eq!(
            app.world().resource::<super::super::ActiveSpace>().0,
            super::super::StudioSpace::Animation
        );
        assert!(panel_state(&app).stanley_rows[0].unlinked());
        assert_eq!(panel_state(&app).gate_lines.len(), 1);
        assert!(
            panel_state(&app).gate_lines[0].contains("Roto"),
            "{:?}",
            panel_state(&app).gate_lines
        );
        assert_eq!(
            find_buttons(&mut app, &Kind::LinkStanley("player".to_owned())).len(),
            1
        );
        let link_btn = find_button(&mut app, &Kind::LinkStanley("player".to_owned()));
        click_entity(&mut app, link_btn);
        app.update();
        app.update();
        assert_eq!(panel_state(&app).selected.as_deref(), Some("Correr"));
        assert_eq!(
            panel_state(&app).selected_clip().unwrap().atlas,
            RUN_ATLAS_ASSET,
            "playback uses the linked atlas"
        );
        assert_eq!(
            find_buttons(&mut app, &Kind::UnlinkStanley("player".to_owned())).len(),
            1
        );
        assert_eq!(
            find_buttons(&mut app, &Kind::LinkStanley("player".to_owned())).len(),
            0
        );
        {
            let studio = app.world().resource::<super::super::super::Studio>();
            assert!(find_unlinked_stanley_refs(&studio.doc).is_empty());
        }
        assert_eq!(
            panel_state(&app).gate_lines.len(),
            1,
            "unrelated Roto blocker stays visible, source preserved"
        );
        // UI-S14 transport: play, pause, step, vary speed.
        tap_key(&mut app, KeyCode::Space);
        assert!(panel_state(&app).transport.playing);
        tap_key(&mut app, KeyCode::Space);
        assert!(!panel_state(&app).transport.playing);
        tap_key(&mut app, KeyCode::ArrowRight);
        assert_eq!(panel_state(&app).frame_index(), Some(1));
        let fast = find_button(&mut app, &Kind::Speed(4));
        click_entity(&mut app, fast);
        assert_eq!(panel_state(&app).transport.monitor_speed, 2.0);
        // Deactivate: binding cleared, stanley.png recovered.
        let unlink_btn = find_button(&mut app, &Kind::UnlinkStanley("player".to_owned()));
        click_entity(&mut app, unlink_btn);
        app.update();
        app.update();
        {
            let studio = app.world().resource::<super::super::super::Studio>();
            assert_eq!(find_unlinked_stanley_refs(&studio.doc).len(), 1);
            assert_eq!(
                studio.json["entities"][0]["components"][1]["values"]["asset"],
                json!("stanley.png")
            );
            assert!(
                studio.json["entities"][0]["components"][1]["values"]
                    .get("clip")
                    .is_none()
            );
            assert!(
                studio.doc.animation_clip("Correr").is_some(),
                "definition survives unlink"
            );
        }
        assert!(panel_state(&app).stanley_rows[0].unlinked());
        assert_eq!(
            find_buttons(&mut app, &Kind::LinkStanley("player".to_owned())).len(),
            1
        );
        tap_key(&mut app, KeyCode::Digit1);
        tap_key(&mut app, KeyCode::Digit3);
        app.update();
        assert!(panel_state(&app).stanley_rows[0].unlinked());
        let _ = fs::remove_dir_all(&dir);
    }
}
