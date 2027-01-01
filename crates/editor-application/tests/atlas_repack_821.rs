//! TASK-821 — Studio E2-02: guarded atlas repack preserving clip
//! references, on one candidate revision.
//!
//! Real case (AC2/AC5, INT-E2-02): a two-piece atlas ("hand" =
//! cell 24 analog, "foot" = the untouched neighbour) with one
//! existing clip `correr` (duration + `paso` marker at tick 0).
//! The hand is edited — a painted pixel grows its trim and moves
//! its content hash — and its pivot moves +2 px in X (80→82); the
//! repack then relocates cells while clip references, durations
//! and events survive. Evidence map (matrix
//! `docs/studio-consolidacion/paridad/E2-02.md`):
//!
//! - AC1: preview shows trim/padding/page/uses/affected clips
//!   before confirming; confirm preserves ids, times, events.
//! - AC2: pixel edit + pivot +2 px; undoing only the relocation
//!   repack keeps both edits; an invalid trim leaves the last
//!   valid plan untouched.
//! - AC3: one service undo reverts managed source, pivot, pages
//!   and references; redo + reopen (serialize/parse) reproduce
//!   the same rects; the sheet texture is re-composed from the
//!   same PNG inputs to identical bytes-hash. The live Bevy
//!   scene texture leg is NOT_RUN (native window is not
//!   injectable in this environment; see task evidence).
//! - AC4: a clip edited between preview and confirm forces
//!   reconciliation (error names the clip, document untouched);
//!   an over-capacity piece reports the capacity limit and
//!   writes no partial pages (service + CLI file hash).
//! - AC5: alpha trim at padding 0 vs 2; every cell reconstructed
//!   including pivot displacement; no overlap (padding-inflated
//!   rects pairwise disjoint), occupancy recomputed by hand,
//!   sheet bounds respected. No packing algorithm is asserted.
//!
//! Matrix rows proven at domain level here: UI-T10 (pivot +2,
//! neighbour intact), UI-T11 (pivot limit + restore),
//! UI-T13 + REF-ASE-11 (12-piece composition/reconstruction),
//! UI-T14 + REF-TP-03 (alpha trim incl. distant visible pixel),
//! UI-T15 (margins 0/2/8/12/16 isolation), UI-T16 (metrics),
//! UI-T18 (pivot reconstruction), UI-T20 (single undo keeps
//! ink + events), REF-TP-02 (pivot anchor through repack),
//! REF-TP-04 + REF-TP-05 (published gutter / extrusion pixels),
//! REF-TP-06 (forced 90° rotation corner reconstruction),
//! REF-TP-07 (two pages), REF-TP-08 (dedup keeps per-piece
//! pivots), REF-TP-09 (grid vs MaxRects stability).
//!
//! NOT_RUN in this file (declared, never counted): UI-T12
//! (Celda/Lámina native toggle), UI-T17/UI-T19 (native
//! click-selection/navigation gestures), REF-TP-01 (web/native
//! linked selection — web leg in the Playwright spec), and
//! every live-window leg (keyboard/mouse/focus/scale in the
//! Bevy window, visible texture in scene).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::atlas_cli::pack_directory;
use editor_application::atlas_repack::{
    RepackError, RepackRequest, atlas_state_revision, clips_revision, confirm_atlas_repack,
    pivot_in_sheet, pivot_px_of, preview_atlas_repack, redo_atlas_repack, sheet_point_to_source,
    undo_atlas_repack, with_pivot_px,
};
use editor_model::animation_clip::{AnimationClip, AnimationMarker};
use editor_model::atlas::{
    AtlasPlan, AtlasSource, AtlasStudioState, PackAlgorithm, PackOptions, pack_atlas,
};
use editor_model::composition::{Pivot, QuarterTurn, Size};
use editor_model::document::{SceneDocument, Vec2};
use editor_model::ids::{LocalId, StableId};
use editor_model::revision::revision_of_json;
use editor_model::schema::ComponentTypeId;
use image::{Rgba, RgbaImage};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Unique temp directory, removed on drop (honors `$TMPDIR`).
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "bevy2d-atlas821-{tag}-{}-{n}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sibling_binary(name: &str) -> PathBuf {
    if let Some(p) = option_env!("CARGO_BIN_EXE_editor-scene-cli")
        && name == "editor-scene-cli"
    {
        return PathBuf::from(p);
    }
    let exe = std::env::current_exe().expect("test exe path");
    exe.parent()
        .and_then(|deps| deps.parent())
        .map(|profile| profile.join(name))
        .expect("binary sibling of the test target dir")
}

fn run_cli(args: &[String]) -> Output {
    Command::new(sibling_binary("editor-scene-cli"))
        .args(args)
        .output()
        .expect("cli spawns")
}

/// The "hand" piece: 160x128 cell, trim inset (8,10) size
/// 120x90, pivot at source px (80,110) — the matrix's cell-24
/// numbers (UI-T10/T11/T18).
fn hand_source() -> AtlasSource {
    AtlasSource {
        id: StableId::new("hand".to_string()),
        source_size: Size::new(160.0, 128.0),
        trim_offset: Vec2 { x: 8.0, y: 10.0 },
        trim_size: Size::new(120.0, 90.0),
        pivot: Pivot::new(80.0 / 160.0, 110.0 / 128.0),
        content_hash: "hash-hand-v1".to_string(),
        provenance: None,
    }
}

/// The neighbour piece (matrix #25 analog): same cell size and
/// pivot px, different trim/content. Must survive every edit.
fn foot_source() -> AtlasSource {
    AtlasSource {
        id: StableId::new("foot".to_string()),
        source_size: Size::new(160.0, 128.0),
        trim_offset: Vec2 { x: 20.0, y: 30.0 },
        trim_size: Size::new(100.0, 80.0),
        pivot: Pivot::new(80.0 / 160.0, 110.0 / 128.0),
        content_hash: "hash-foot-v1".to_string(),
        provenance: None,
    }
}

fn base_options() -> PackOptions {
    PackOptions {
        max_width: 512,
        max_height: 512,
        padding: 2,
        ..PackOptions::default()
    }
}

/// The AC2 edit: painted pixel grows the hand trim and changes
/// its content hash; pivot moves +2 px in X (80→82, UI-T10).
fn edited_hand(hand: &AtlasSource) -> AtlasSource {
    let mut edited = with_pivot_px(hand, 82.0, 110.0).expect("pivot +2px inside frame");
    edited.trim_offset = Vec2 { x: 6.0, y: 8.0 };
    edited.trim_size = Size::new(126.0, 94.0);
    edited.content_hash = "hash-hand-v2".to_string();
    edited
}

const SHEET_ASSET: &str = "hero-sheet.png";

fn base_doc() -> SceneDocument {
    let hand = hand_source();
    let foot = foot_source();
    let options = base_options();
    let plan = pack_atlas(&[hand.clone(), foot.clone()], &options).unwrap();
    let hand_rect = plan.frame_for(&hand.id).unwrap().atlas_rect;
    let foot_rect = plan.frame_for(&foot.id).unwrap().atlas_rect;
    let mut doc = SceneDocument {
        version: "0.1".to_string(),
        scene_id: "task821-scene".to_string(),
        name: "Task821 Scene".to_string(),
        entities: vec![editor_model::Entity {
            id: StableId::new("hero_id".to_string()),
            local_id: LocalId::new("hero_id".to_string()),
            name: "Hero".to_string(),
            parent: None,
            components: vec![
                editor_model::ComponentInstance {
                    type_id: ComponentTypeId("editor.Sprite2D".to_string()),
                    values: serde_json::json!({ "asset": SHEET_ASSET }),
                },
                editor_model::ComponentInstance {
                    type_id: ComponentTypeId("editor.TextureRef".to_string()),
                    values: serde_json::json!({ "path": SHEET_ASSET }),
                },
            ],
            extension_data: Default::default(),
        }],
        instances: Default::default(),
        extension_data: Default::default(),
    };
    doc.set_atlas_studio(Some(AtlasStudioState {
        sources: vec![hand, foot],
        options,
        plan: Some(plan),
        texture_set: None,
    }));
    doc.set_animation_clips(vec![AnimationClip {
        name: "correr".to_string(),
        atlas: SHEET_ASSET.to_string(),
        frames: vec![hand_rect, foot_rect],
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

fn doc_hashes(doc: &SceneDocument) -> (String, String, String) {
    (
        atlas_state_revision(&doc.atlas_studio()),
        clips_revision(&doc.animation_clips()),
        revision_of_json(doc),
    )
}

fn plan_rect(plan: &AtlasPlan, id: &str) -> editor_model::animation_clip::AtlasRect {
    plan.frame_for(&StableId::new(id.to_string()))
        .expect("frame for id")
        .atlas_rect
}

// ── AC1: preview before confirm; confirm keeps ids/times/events ──

#[test]
fn ac1_preview_shows_impact_and_confirm_preserves_times_and_events() {
    let doc = base_doc();
    let before_hashes = doc_hashes(&doc);
    let hand = hand_source();
    let candidates = vec![edited_hand(&hand), foot_source()];
    let request = RepackRequest {
        sources: candidates,
        options: base_options(),
    };
    let preview = preview_atlas_repack(&doc, request).expect("preview packs the candidate");

    // Preview is pure: the document is byte-identical afterwards.
    assert_eq!(doc_hashes(&doc), before_hashes);

    let hand_row = preview
        .pieces
        .iter()
        .find(|p| p.id == "hand")
        .expect("hand row");
    let (before, after) = (
        hand_row.before.as_ref().unwrap(),
        hand_row.after.as_ref().unwrap(),
    );
    assert!(hand_row.pivot_changed, "pivot +2px flagged: {hand_row:?}");
    assert!(hand_row.resized, "grown trim flagged");
    assert!(hand_row.content_changed, "painted pixel (hash) flagged");
    assert_eq!(before.pivot_px, [80.0, 110.0]);
    assert_eq!(after.pivot_px, [82.0, 110.0]);
    assert_eq!(after.trim_offset, [6.0, 8.0]);
    assert_eq!(after.trim_size, [126.0, 94.0]);
    assert_eq!(preview.padding, 2, "padding ring reported (AC5 leg)");
    assert!(preview.old_occupancy > 0.0 && preview.new_occupancy > 0.0);
    assert_ne!(preview.old_fingerprint, preview.new_fingerprint);

    // Neighbour untouched (UI-T10): foot row shows no pivot/content change.
    let foot_row = preview.pieces.iter().find(|p| p.id == "foot").unwrap();
    assert!(!foot_row.pivot_changed && !foot_row.content_changed && !foot_row.resized);

    // Affected clips + uses before confirming (AC1).
    let correr = preview
        .affected_clips
        .iter()
        .find(|c| c.name == "correr")
        .expect("correr is affected");
    assert!(
        correr.frame_indices.contains(&0),
        "hand frame rewrites (foot rect may also relocate): {:?}",
        correr.frame_indices
    );
    assert!(correr.removed_frame_indices.is_empty());
    assert!(
        preview.uses.iter().any(|u| u.entity_id == "hero_id"),
        "entity use of the sheet asset traced: {:?}",
        preview.uses
    );

    // Confirm: ids stable, times/events verbatim, rects remapped by identity.
    let mut doc = doc;
    let outcome = confirm_atlas_repack(&mut doc, preview).expect("confirm applies");
    let stored = doc.atlas_studio().expect("atlas state stored");
    assert_eq!(stored.sources[0].id.as_str(), "hand");
    assert_eq!(pivot_px_of(&stored.sources[0]), (82.0, 110.0));
    assert_eq!(
        stored.sources[1],
        foot_source(),
        "neighbour source byte-identical"
    );
    let plan = stored.plan.expect("new plan published");
    let clip = doc.animation_clip("correr").expect("clip survives");
    assert_eq!(clip.frames[0], plan_rect(&plan, "hand"));
    assert_eq!(clip.frames[1], plan_rect(&plan, "foot"));
    assert_eq!(clip.frame_duration_ms, 50, "times preserved");
    assert!(clip.loop_);
    assert_eq!(
        clip.markers,
        vec![AnimationMarker {
            name: "paso".to_string(),
            elapsed_ms: 0
        }],
        "events preserved verbatim"
    );
    assert_eq!(clip.atlas, SHEET_ASSET);
    assert_eq!(plan.fingerprint, outcome.preview.new_fingerprint);
    assert!(outcome.unmapped_frames.is_empty());
}

// ── AC2: edit + pivot, undo only the relocation, invalid trim ──

#[test]
fn ac2_undo_only_relocation_keeps_edits_and_invalid_trim_keeps_last_valid() {
    let mut doc = base_doc();
    let hand = hand_source();

    // Step 1 (AC2 first clause): pixel edit + pivot +2px, committed
    // with its repack. The foot cell stays exactly as authored.
    let request1 = RepackRequest {
        sources: vec![edited_hand(&hand), foot_source()],
        options: base_options(),
    };
    let preview1 = preview_atlas_repack(&doc, request1).unwrap();
    let outcome1 = confirm_atlas_repack(&mut doc, preview1).expect("edit repack applies");
    let after_edit_hashes = doc_hashes(&doc);
    let edited_clip = doc.animation_clip("correr").unwrap();

    // Step 2: relocate the cell again (padding 2 -> 5 rewrites pages).
    let mut options2 = base_options();
    options2.padding = 5;
    let request2 = RepackRequest {
        sources: vec![edited_hand(&hand), foot_source()],
        options: options2,
    };
    let preview2 = preview_atlas_repack(&doc, request2).unwrap();
    let outcome2 = confirm_atlas_repack(&mut doc, preview2).expect("relocation applies");
    assert_ne!(doc_hashes(&doc), after_edit_hashes);

    // Undo ONLY the relocation: both edits (pixel trim/hash and
    // pivot) survive; plan + clip references return to step 1.
    undo_atlas_repack(&mut doc, &outcome2.transaction);
    assert_eq!(doc_hashes(&doc), after_edit_hashes);
    let state = doc.atlas_studio().unwrap();
    assert_eq!(
        state.sources[0].content_hash, "hash-hand-v2",
        "pixel edit kept"
    );
    assert_eq!(pivot_px_of(&state.sources[0]), (82.0, 110.0), "pivot kept");
    assert_eq!(doc.animation_clip("correr").unwrap(), edited_clip);

    // Invalid trim (AC2 last clause): candidate rejected naming
    // the piece; the last valid output stays published.
    let mut broken = edited_hand(&hand);
    broken.trim_size = Size::new(200.0, 94.0); // 6 + 200 > 160 source width
    let hashes_before = doc_hashes(&doc);
    let error = preview_atlas_repack(
        &doc,
        RepackRequest {
            sources: vec![broken, foot_source()],
            options: base_options(),
        },
    )
    .expect_err("invalid trim must reject");
    assert!(
        matches!(error, RepackError::InvalidCandidate { ref id, .. } if id == "hand"),
        "error names the piece: {error:?}"
    );
    assert_eq!(doc_hashes(&doc), hashes_before, "last valid output kept");
    doc.atlas_studio()
        .unwrap()
        .validate()
        .expect("stored state still valid");

    // Redo the relocation, then undo everything in one action (AC3 leg).
    redo_atlas_repack(&mut doc, &outcome2.transaction);
    undo_atlas_repack(&mut doc, &outcome1.transaction);
    let original = base_doc();
    assert_eq!(doc_hashes(&doc), doc_hashes(&original));
}

// ── AC3: single undo; redo + reopen stable rects and texture ──

fn write_png(path: &Path, w: u32, h: u32, seed: u32, painted: Option<(u32, u32, [u8; 4])>) {
    let mut img = RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let a = if x % 3 == 0 && y % 4 == 0 { 0 } else { 255 };
            img.put_pixel(
                x,
                y,
                Rgba([
                    ((x * 7 + seed * 31) % 256) as u8,
                    ((y * 11 + seed * 17) % 256) as u8,
                    ((x + y + seed * 13) % 256) as u8,
                    a,
                ]),
            );
        }
    }
    if let Some((px, py, color)) = painted {
        img.put_pixel(px, py, Rgba(color));
    }
    img.save(path).expect("png writes");
}

#[test]
fn ac3_single_undo_redo_and_reopen_reproduce_rects_and_texture() {
    let mut doc = base_doc();
    let original_hashes = doc_hashes(&doc);
    let request = RepackRequest {
        sources: vec![edited_hand(&hand_source()), foot_source()],
        options: base_options(),
    };
    let preview = preview_atlas_repack(&doc, request).unwrap();
    let outcome = confirm_atlas_repack(&mut doc, preview).unwrap();
    let applied_hashes = doc_hashes(&doc);
    let applied_clip = doc.animation_clip("correr").unwrap();
    let applied_plan = doc.atlas_studio().unwrap().plan.unwrap();

    // One undo: source, pivot, pages and references together.
    undo_atlas_repack(&mut doc, &outcome.transaction);
    assert_eq!(doc_hashes(&doc), original_hashes);
    undo_atlas_repack(&mut doc, &outcome.transaction); // idempotent
    assert_eq!(doc_hashes(&doc), original_hashes);

    // Redo: identical rects again.
    redo_atlas_repack(&mut doc, &outcome.transaction);
    assert_eq!(doc_hashes(&doc), applied_hashes);
    assert_eq!(doc.atlas_studio().unwrap().plan.unwrap(), applied_plan);

    // Reopen: serialize -> parse reproduces plan rects + clip refs.
    let text = serde_json::to_string_pretty(&doc).unwrap();
    let reopened: SceneDocument = serde_json::from_str(&text).unwrap();
    assert_eq!(reopened.animation_clips(), vec![applied_clip.clone()]);
    assert_eq!(
        reopened.atlas_studio().unwrap().plan.unwrap(),
        applied_plan,
        "same rectangles after reopen"
    );

    // Texture: re-compose the sheet from the same PNG inputs
    // (hand carries the painted pixel at (6,8) inside its grown
    // trim). Reopen-repack must produce the same sheet bytes hash
    // and the painted pixel must land inside the hand rect at
    // the trim-relative offset. (Live Bevy scene texture: NOT_RUN.)
    let dir = TempDir::new("texture");
    let input = dir.path().join("in");
    let out1 = dir.path().join("out1");
    let out2 = dir.path().join("out2");
    std::fs::create_dir_all(&input).unwrap();
    // Hand canvas: transparent except a block at (20,20)-(60,60)
    // and the painted magenta pixel at (6,8) — the trim must grow
    // to include it, exactly like the AC2 candidate above.
    {
        let mut img = RgbaImage::new(160, 128);
        for y in 20..=60u32 {
            for x in 20..=60u32 {
                img.put_pixel(x, y, Rgba([200, 40, 40, 255]));
            }
        }
        img.put_pixel(6, 8, Rgba([255, 0, 255, 255]));
        img.save(input.join("hand.png")).unwrap();
    }
    write_png(&input.join("foot.png"), 160, 128, 9, None);
    let packed1 = pack_directory(&input, &out1, &base_options(), true).expect("pack 1");
    let packed2 = pack_directory(&input, &out2, &base_options(), true).expect("pack 2");
    assert_eq!(
        packed1.plan.fingerprint, packed2.plan.fingerprint,
        "reopen-repack plans identically"
    );
    let sheet1 = image::open(&packed1.sheet_paths[0]).unwrap().to_rgba8();
    let sheet2 = image::open(&packed2.sheet_paths[0]).unwrap().to_rgba8();
    assert_eq!(
        sheet1.as_raw(),
        sheet2.as_raw(),
        "reopen-repack composes the identical texture pixels"
    );
    let hand_frame = packed1
        .plan
        .frame_for(&StableId::new("hand".to_string()))
        .expect("hand frame in composed sheet");
    // Painted source pixel (6,8) sits at the grown trim's origin:
    // on the sheet it must be magenta inside the hand rect.
    let (ox, oy) = (
        hand_frame.trim_offset.x as u32,
        hand_frame.trim_offset.y as u32,
    );
    assert_eq!((ox, oy), (6, 8), "trim grew to include the painted pixel");
    let at = sheet1.get_pixel(
        hand_frame.atlas_rect.x + (6 - ox),
        hand_frame.atlas_rect.y + (8 - oy),
    );
    assert_eq!(
        at.0,
        [255, 0, 255, 255],
        "painted pixel visible in sheet texture"
    );
}

// ── AC4: negative controls ──

#[test]
fn ac4_clip_edited_between_preview_and_confirm_forces_reconciliation() {
    let mut doc = base_doc();
    let request = RepackRequest {
        sources: vec![edited_hand(&hand_source()), foot_source()],
        options: base_options(),
    };
    let preview = preview_atlas_repack(&doc, request).unwrap();

    // Another client edits the clip (marker moves) after the preview.
    let mut other = doc.animation_clip("correr").unwrap();
    other.markers[0].elapsed_ms = 25;
    doc.upsert_animation_clip(other);
    let hashes_after_other_client = doc_hashes(&doc);

    let error = confirm_atlas_repack(&mut doc, preview).expect_err("stale preview must refuse");
    assert!(
        matches!(error, RepackError::ClipConflict { ref divergent_clips, .. }
            if divergent_clips == &vec!["correr".to_string()]),
        "conflict names the divergent clip: {error:?}"
    );
    // The other client's edit stands; the repack applied nothing.
    assert_eq!(doc_hashes(&doc), hashes_after_other_client);
    assert_eq!(
        doc.animation_clip("correr").unwrap().markers[0].elapsed_ms,
        25
    );
    assert_eq!(
        doc.atlas_studio().unwrap().sources[0].content_hash,
        "hash-hand-v1",
        "atlas state untouched by the refused confirm"
    );
}

#[test]
fn ac4_oversized_piece_reports_limit_and_writes_no_partial_pages() {
    let doc = base_doc();
    let hashes_before = doc_hashes(&doc);
    let mut huge = foot_source();
    huge.source_size = Size::new(4000.0, 4000.0);
    huge.trim_size = Size::new(3000.0, 3000.0);
    huge.trim_offset = Vec2 { x: 0.0, y: 0.0 };
    huge.content_hash = "hash-foot-huge".to_string();
    let error = preview_atlas_repack(
        &doc,
        RepackRequest {
            sources: vec![hand_source(), huge],
            options: base_options(), // capacity 512x512
        },
    )
    .expect_err("piece that can never fit must reject");
    assert!(
        matches!(error, RepackError::TooLarge { ref id, max_w: 512, .. } if id == "foot"),
        "error reports piece + limit: {error:?}"
    );
    assert_eq!(
        doc_hashes(&doc),
        hashes_before,
        "no partial pages published"
    );
}

// ── AC5 + matrix geometry rows ──

/// Independent quarter-turn forward rotation (test-side oracle,
/// reimplemented from the model contract, not via the service).
fn rot_fwd(turn: QuarterTurn, p: (f32, f32), size: (f32, f32)) -> (f32, f32) {
    let (x, y) = p;
    match turn {
        QuarterTurn::None => (x, y),
        QuarterTurn::Cw90 => (size.1 - y, x),
        QuarterTurn::Cw180 => (size.0 - x, size.1 - y),
        QuarterTurn::Ccw90 => (y, size.0 - x),
    }
}

/// AC5 integrity, checked independently of the packer internals:
/// plan validates, padding-inflated canonical rects are pairwise
/// disjoint (no overlap, gutter preserved), every inflated rect
/// stays inside its sheet, occupancy recomputed by hand matches,
/// and each pivot reconstructs sheet→source exactly.
fn assert_plan_integrity(plan: &AtlasPlan, padding: u32) {
    plan.validate().expect("plan invariants hold");
    let p = padding as i64;
    let canonical: Vec<_> = plan.frames.iter().filter(|f| f.is_canonical()).collect();
    for (i, a) in canonical.iter().enumerate() {
        let sheet = plan.sheet_for(a).expect("sheet exists");
        let (x0, y0) = (a.atlas_rect.x as i64 - p, a.atlas_rect.y as i64 - p);
        let (x1, y1) = (
            a.atlas_rect.x as i64 + a.atlas_rect.w as i64 + p,
            a.atlas_rect.y as i64 + a.atlas_rect.h as i64 + p,
        );
        assert!(
            x0 >= 0 && y0 >= 0,
            "inflated {} inside sheet (origin)",
            a.id
        );
        assert!(
            x1 <= sheet.width as i64 && y1 <= sheet.height as i64,
            "inflated {} inside sheet {}x{}",
            a.id,
            sheet.width,
            sheet.height
        );
        for b in &canonical[i + 1..] {
            if b.atlas_index != a.atlas_index {
                continue;
            }
            let (bx0, by0) = (b.atlas_rect.x as i64 - p, b.atlas_rect.y as i64 - p);
            let (bx1, by1) = (
                b.atlas_rect.x as i64 + b.atlas_rect.w as i64 + p,
                b.atlas_rect.y as i64 + b.atlas_rect.h as i64 + p,
            );
            assert!(
                x1 <= bx0 || bx1 <= x0 || y1 <= by0 || by1 <= y0,
                "inflated rects {} / {} disjoint (padding {padding})",
                a.id,
                b.id
            );
        }
        // Pivot reconstruction incl. displacement (AC5/UI-T18):
        // manual sheet projection == service projection, and the
        // service inverse lands back on the authored source px.
        let pivot_px = (a.pivot.x * a.source_size.w, a.pivot.y * a.source_size.h);
        let local = (pivot_px.0 - a.trim_offset.x, pivot_px.1 - a.trim_offset.y);
        let rotated = rot_fwd(a.rotation, local, (a.trim_size.w, a.trim_size.h));
        let manual_sheet = (
            rotated.0 + a.atlas_rect.x as f32,
            rotated.1 + a.atlas_rect.y as f32,
        );
        assert_eq!(
            pivot_in_sheet(a),
            manual_sheet,
            "sheet pivot displacement for {}",
            a.id
        );
        assert_eq!(
            sheet_point_to_source(a, manual_sheet),
            pivot_px,
            "sheet->source pivot roundtrip for {}",
            a.id
        );
    }
    let sheet_area: u64 = plan
        .sheets
        .iter()
        .map(|s| s.width as u64 * s.height as u64)
        .sum();
    let frame_area: u64 = canonical
        .iter()
        .map(|f| f.atlas_rect.w as u64 * f.atlas_rect.h as u64)
        .sum();
    let manual = if sheet_area == 0 {
        0.0
    } else {
        frame_area as f64 / sheet_area as f64
    };
    assert!(
        (manual - plan.occupancy()).abs() < 1e-12,
        "occupancy recomputed by hand: {manual} vs {}",
        plan.occupancy()
    );
}

#[test]
fn ac5_padding_zero_vs_two_reconstructs_every_cell() {
    let doc = base_doc();
    for padding in [0u32, 2u32] {
        let mut options = base_options();
        options.padding = padding;
        let preview = preview_atlas_repack(
            &doc,
            RepackRequest {
                sources: vec![edited_hand(&hand_source()), foot_source()],
                options,
            },
        )
        .unwrap();
        assert_plan_integrity(&preview.plan, padding);
        assert_eq!(preview.padding, padding);
        // Every cell present exactly once, ids preserved.
        assert_eq!(preview.plan.frames.len(), 2);
        // UI-T18: source pivot/trim do not move with the margin;
        // only the sheet placement (origin) changes.
        let hand_row = preview.pieces.iter().find(|p| p.id == "hand").unwrap();
        let after = hand_row.after.as_ref().unwrap();
        assert_eq!(after.pivot_px, [82.0, 110.0]);
        assert_eq!(after.trim_offset, [6.0, 8.0]);
        assert!((after.pivot_in_sheet[0] - 76.0).abs() < 1e-4 || hand_row.moved);
    }
    // Baseline (stored) plan also passes integrity at padding 2.
    let stored = doc.atlas_studio().unwrap();
    assert_plan_integrity(stored.plan.as_ref().unwrap(), 2);
}

#[test]
fn ui_t11_pivot_limit_and_restore_original() {
    let hand = hand_source();
    // Matrix probe 170,140 lies outside the 160x128 cell: rejected
    // naming the piece (limit 159,127 is the last valid px).
    let error = with_pivot_px(&hand, 170.0, 140.0).expect_err("outside frame must reject");
    assert!(
        matches!(error, RepackError::InvalidCandidate { ref id, .. } if id == "hand"),
        "{error:?}"
    );
    let at_limit = with_pivot_px(&hand, 159.0, 127.0).expect("159,127 is inside");
    assert_eq!(pivot_px_of(&at_limit), (159.0, 127.0));
    // Restore original 80,110 without losing ink (content hash).
    let restored = with_pivot_px(&at_limit, 80.0, 110.0).unwrap();
    assert_eq!(pivot_px_of(&restored), (80.0, 110.0));
    assert_eq!(restored.content_hash, hand.content_hash);
    assert_eq!(restored.trim_size, hand.trim_size);
}

#[test]
fn ui_t13_and_ref_ase_11_twelve_pieces_compose_and_reconstruct_in_order() {
    let mut sources = Vec::new();
    for i in 0..12u32 {
        sources.push(AtlasSource {
            id: StableId::new(format!("cell-{i:02}")),
            source_size: Size::new(80.0, 64.0),
            trim_offset: Vec2 { x: 4.0, y: 4.0 },
            trim_size: Size::new(56.0 + (i % 3) as f32 * 8.0, 44.0),
            pivot: Pivot::new(0.5, 0.5),
            content_hash: format!("cell-hash-{i}"),
            provenance: None,
        });
    }
    let options = PackOptions {
        max_width: 1024,
        max_height: 1024,
        ..PackOptions::default()
    };
    let plan = pack_atlas(&sources, &options).unwrap();
    assert_eq!(plan.frames.len(), 12);
    assert_eq!(
        plan.frames.iter().filter(|f| f.is_canonical()).count(),
        12,
        "12 physical pieces, no dedup surprises"
    );
    assert_plan_integrity(&plan, options.padding);
    // REF-ASE-11: rebuild the sequence in authored order from the
    // sheet plan — every index resolves exactly once.
    for (i, source) in sources.iter().enumerate() {
        let frame = plan
            .frame_for(&source.id)
            .unwrap_or_else(|| panic!("cell {i} present"));
        assert_eq!(frame.id, source.id);
    }
}

#[test]
fn ui_t15_margins_isolate_pieces_at_every_step() {
    let mk = |id: &str, hash: &str| AtlasSource {
        id: StableId::new(id.to_string()),
        source_size: Size::new(64.0, 48.0),
        trim_offset: Vec2 { x: 2.0, y: 2.0 },
        trim_size: Size::new(50.0, 40.0),
        pivot: Pivot::new(0.5, 0.5),
        content_hash: hash.to_string(),
        provenance: None,
    };
    let sources = vec![mk("a", "h-a"), mk("b", "h-b"), mk("c", "h-c")];
    for padding in [0u32, 2, 8, 12, 16] {
        let mut options = PackOptions {
            max_width: 2048,
            max_height: 2048,
            padding,
            ..PackOptions::default()
        };
        let plan = pack_atlas(&sources, &options).unwrap();
        assert_plan_integrity(&plan, padding);
        options.padding = padding; // (options moved into pack; silence linters)
        let _ = options;
    }
}

#[test]
fn ui_t16_metrics_report_occupancy_and_area_reduction() {
    let doc = base_doc();
    let plan = doc.atlas_studio().unwrap().plan.unwrap();
    let source_area: u64 = plan
        .frames
        .iter()
        .filter(|f| f.is_canonical())
        .map(|f| (f.source_size.w * f.source_size.h) as u64)
        .sum();
    let trim_area: u64 = plan
        .frames
        .iter()
        .filter(|f| f.is_canonical())
        .map(|f| f.atlas_rect.w as u64 * f.atlas_rect.h as u64)
        .sum();
    assert_eq!(source_area, 2 * 160 * 128);
    assert_eq!(trim_area, 120 * 90 + 100 * 80);
    let reduction = 1.0 - trim_area as f64 / source_area as f64;
    assert!((reduction - (1.0 - 18800.0 / 40960.0)).abs() < 1e-12);
    assert!((0.0..=1.0).contains(&plan.occupancy()));
    assert_plan_integrity(&plan, 2);
}

#[test]
fn ref_tp06_forced_rotation_reconstructs_corners() {
    let source = AtlasSource {
        id: StableId::new("asym".to_string()),
        source_size: Size::new(90.0, 50.0),
        trim_offset: Vec2 { x: 0.0, y: 0.0 },
        trim_size: Size::new(90.0, 50.0),
        pivot: Pivot::new(0.25, 0.75),
        content_hash: "hash-asym".to_string(),
        provenance: None,
    };
    let options = PackOptions {
        max_width: 60,
        max_height: 100,
        padding: 0,
        ..PackOptions::default()
    };
    let plan = pack_atlas(std::slice::from_ref(&source), &options)
        .expect("rotated footprint fits the 60x100 bin");
    let frame = plan.frame_for(&source.id).unwrap();
    assert_ne!(frame.rotation, QuarterTurn::None, "packer rotated to fit");
    assert_eq!((frame.atlas_rect.w, frame.atlas_rect.h), (50, 90));
    for corner in [(0.0f32, 0.0f32), (90.0, 0.0), (90.0, 50.0), (0.0, 50.0)] {
        let rotated = rot_fwd(
            frame.rotation,
            corner,
            (frame.trim_size.w, frame.trim_size.h),
        );
        let sheet = (
            rotated.0 + frame.atlas_rect.x as f32,
            rotated.1 + frame.atlas_rect.y as f32,
        );
        assert_eq!(
            sheet_point_to_source(frame, sheet),
            corner,
            "corner {corner:?} reconstructs in original orientation"
        );
    }
    assert_plan_integrity(&plan, 0);
}

#[test]
fn ref_tp07_two_pages_reported_and_clips_follow_their_page() {
    // Stored under a tight capacity: the two pieces need two pages.
    let tight = PackOptions {
        max_width: 128,
        max_height: 128,
        padding: 2,
        ..PackOptions::default()
    };
    let sources = vec![hand_source(), foot_source()];
    let tight_plan = pack_atlas(&sources, &tight).unwrap();
    assert!(
        tight_plan.sheets.len() >= 2,
        "tight capacity forces multipage: {:?}",
        tight_plan.sheets
    );
    let page_of = |id: &str| {
        tight_plan
            .frame_for(&StableId::new(id.to_string()))
            .unwrap()
            .atlas_index
    };
    assert_ne!(
        page_of("hand"),
        page_of("foot"),
        "pieces on different pages"
    );

    let mut doc = base_doc();
    let clip_frames = sources
        .iter()
        .map(|s| tight_plan.frame_for(&s.id).unwrap().atlas_rect)
        .collect();
    doc.set_atlas_studio(Some(AtlasStudioState {
        sources: sources.clone(),
        options: tight.clone(),
        plan: Some(tight_plan),
        texture_set: None,
    }));
    doc.set_animation_clips(vec![AnimationClip {
        name: "correr".to_string(),
        atlas: SHEET_ASSET.to_string(),
        frames: clip_frames,
        frame_duration_ms: 50,
        loop_: true,
        markers: vec![],
        frame_durations_ms: Vec::new(),
    }]);

    // Preview against the roomy capacity: the page change is
    // reported before confirming and the clip frame follows its
    // piece to the new page's rect.
    let preview = preview_atlas_repack(
        &doc,
        RepackRequest {
            sources,
            options: base_options(),
        },
    )
    .unwrap();
    let moved_row = preview
        .pieces
        .iter()
        .find(|p| p.before.as_ref().map(|b| b.page) != p.after.as_ref().map(|a| a.page))
        .expect("one piece changes page");
    assert!(moved_row.moved);
    let affected = preview
        .affected_clips
        .iter()
        .find(|c| c.name == "correr")
        .expect("clip affected by the page change");
    assert!(!affected.frame_indices.is_empty());
    confirm_atlas_repack(&mut doc, preview).unwrap();
    let plan = doc.atlas_studio().unwrap().plan.unwrap();
    let clip = doc.animation_clip("correr").unwrap();
    assert_eq!(clip.frames[0], plan_rect(&plan, "hand"));
    assert_eq!(clip.frames[1], plan_rect(&plan, "foot"));
}

#[test]
fn ref_tp08_dedup_shares_one_rect_but_keeps_each_pivot() {
    let mk = |id: &str, px: f32, py: f32| AtlasSource {
        id: StableId::new(id.to_string()),
        source_size: Size::new(80.0, 80.0),
        trim_offset: Vec2 { x: 10.0, y: 10.0 },
        trim_size: Size::new(50.0, 40.0),
        pivot: Pivot::new(px / 80.0, py / 80.0),
        content_hash: "hash-shared".to_string(),
        provenance: None,
    };
    let a = mk("a-core", 10.0, 10.0);
    let b = mk("b-gemelo", 70.0, 70.0);
    let plan = pack_atlas(&[a, b], &base_options()).unwrap();
    let fa = plan
        .frame_for(&StableId::new("a-core".to_string()))
        .unwrap();
    let fb = plan
        .frame_for(&StableId::new("b-gemelo".to_string()))
        .unwrap();
    assert_eq!(plan.frames.iter().filter(|f| f.is_canonical()).count(), 1);
    assert_eq!(fa.atlas_rect, fb.atlas_rect, "one physical rect");
    assert_eq!(fa.pivot, Pivot::new(10.0 / 80.0, 10.0 / 80.0));
    assert_eq!(
        fb.pivot,
        Pivot::new(70.0 / 80.0, 70.0 / 80.0),
        "pivots not merged"
    );
    assert_plan_integrity(&plan, 2);
}

#[test]
fn ref_tp09_grid_and_maxrects_are_stable_and_complete() {
    let sources = vec![hand_source(), foot_source()];
    for algorithm in [PackAlgorithm::MaxRects, PackAlgorithm::Grid] {
        let mut options = base_options();
        options.algorithm = algorithm;
        let first = pack_atlas(&sources, &options).unwrap();
        let second = pack_atlas(&sources, &options).unwrap();
        assert_eq!(
            first.fingerprint, second.fingerprint,
            "{algorithm:?} deterministic"
        );
        assert_eq!(first.frames.len(), 2, "{algorithm:?} keeps every source");
        assert_plan_integrity(&first, 2);
    }
}

// ── Published-pixels legs (atlas_cli over real PNGs) ──

fn block_png(path: &Path, distant_visible: bool) {
    let mut img = RgbaImage::new(160, 128);
    for y in 20..=60u32 {
        for x in 20..=60u32 {
            img.put_pixel(x, y, Rgba([220, 30, 30, 255]));
        }
    }
    if distant_visible {
        img.put_pixel(150, 120, Rgba([30, 220, 30, 255]));
    }
    img.save(path).unwrap();
}

#[test]
fn ui_t14_and_ref_tp03_alpha_trim_includes_only_visible_distant_pixel() {
    for (visible, expected_w) in [(true, 131.0f32), (false, 41.0f32)] {
        let dir = TempDir::new("trim");
        let input = dir.path().join("in");
        let out = dir.path().join("out");
        std::fs::create_dir_all(&input).unwrap();
        block_png(&input.join("piece.png"), visible);
        let options = PackOptions {
            max_width: 512,
            max_height: 512,
            padding: 0,
            ..PackOptions::default()
        };
        let packed = pack_directory(&input, &out, &options, true).expect("trim pack");
        let frame = packed
            .plan
            .frame_for(&StableId::new("piece".to_string()))
            .expect("piece frame");
        assert_eq!(
            frame.trim_size.w, expected_w,
            "visible={visible}: trim spans only visible ink"
        );
        assert_eq!(frame.trim_offset.x, 20.0);
        // Without trim the full 160x128 cell packs (UI-T14 off leg).
        let packed_full = pack_directory(&input, &dir.path().join("out-full"), &options, false)
            .expect("full pack");
        let full = packed_full
            .plan
            .frame_for(&StableId::new("piece".to_string()))
            .unwrap();
        assert_eq!((full.trim_size.w, full.trim_size.h), (160.0, 128.0));
    }
}

#[test]
fn ref_tp04_gutter_and_ref_tp05_extrusion_in_published_pixels() {
    let dir = TempDir::new("pixels");
    let input = dir.path().join("in");
    let out = dir.path().join("out");
    std::fs::create_dir_all(&input).unwrap();
    for (name, color) in [("ared", [255u8, 0, 0, 255]), ("bblue", [0u8, 0, 255, 255])] {
        let mut img = RgbaImage::new(40, 40);
        for y in 0..40u32 {
            for x in 0..40u32 {
                img.put_pixel(x, y, Rgba(color));
            }
        }
        img.save(input.join(format!("{name}.png"))).unwrap();
    }
    let options = PackOptions {
        max_width: 512,
        max_height: 512,
        padding: 2,
        extrude: 1,
        ..PackOptions::default()
    };
    let packed = pack_directory(&input, &out, &options, false).expect("pack with extrusion");
    let sheet = image::open(&packed.sheet_paths[0]).unwrap().to_rgba8();
    let red = packed
        .plan
        .frame_for(&StableId::new("ared".to_string()))
        .unwrap();
    let blue = packed
        .plan
        .frame_for(&StableId::new("bblue".to_string()))
        .unwrap();
    assert_eq!(packed.plan.sheets[0].extrude_px, 1);
    // REF-TP-05: the 1px ring around the red rect replicates red;
    // no blue bleeds into the red rect (bleed check: scan interior).
    let ring_x = red.atlas_rect.x - 1;
    let mid_y = red.atlas_rect.y + red.atlas_rect.h / 2;
    assert_eq!(
        sheet.get_pixel(ring_x, mid_y).0,
        [255, 0, 0, 255],
        "extrusion ring replicates the red edge"
    );
    for y in red.atlas_rect.y..red.atlas_rect.y + red.atlas_rect.h {
        for x in red.atlas_rect.x..red.atlas_rect.x + red.atlas_rect.w {
            assert_eq!(
                sheet.get_pixel(x, y).0,
                [255, 0, 0, 255],
                "no blue bleed in red"
            );
        }
    }
    assert_eq!(
        sheet
            .get_pixel(blue.atlas_rect.x + 2, blue.atlas_rect.y + 2)
            .0,
        [0, 0, 255, 255],
        "blue interior intact"
    );
    // REF-TP-04: beyond the 1px extrusion ring the gutter between
    // contents stays transparent (2px padding per side = 4px gap).
    if red.atlas_rect.x >= 2 {
        assert_eq!(
            sheet.get_pixel(red.atlas_rect.x - 2, mid_y).0[3],
            0,
            "gutter outside the extrusion ring is transparent"
        );
    }
    assert_plan_integrity(&packed.plan, 2);
}

// ── CLI channel: preview / apply / conflict / too-large ──

fn cli_args(project: &Path, scene: &Path, request: &Path) -> Vec<String> {
    vec![
        "atlas-repack".to_string(),
        "--project-dir".to_string(),
        project.display().to_string(),
        "--scene".to_string(),
        scene.display().to_string(),
        "--request-file".to_string(),
        request.display().to_string(),
    ]
}

fn cli_json(output: &Output) -> serde_json::Value {
    let text = if output.status.success() {
        String::from_utf8_lossy(&output.stdout).to_string()
    } else {
        String::from_utf8_lossy(&output.stderr).to_string()
    };
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("cli envelope is JSON ({e}): {text}"))
}

#[test]
fn cli_preview_apply_conflict_and_too_large() {
    let dir = TempDir::new("cli");
    let project = dir.path().to_path_buf();
    let scene_path = project.join("scene.json");
    let request_path = project.join("request.json");
    let doc = base_doc();
    std::fs::write(&scene_path, serde_json::to_string_pretty(&doc).unwrap()).unwrap();
    let request = RepackRequest {
        sources: vec![edited_hand(&hand_source()), foot_source()],
        options: base_options(),
    };
    std::fs::write(
        &request_path,
        serde_json::to_string_pretty(&request).unwrap(),
    )
    .unwrap();
    let scene_before = std::fs::read(&scene_path).unwrap();

    // Preview: pure, file untouched, token issued.
    let out = run_cli(&cli_args(&project, &scene_path, &request_path));
    assert!(
        out.status.success(),
        "preview ok: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let env = cli_json(&out);
    assert_eq!(env["mode"], "preview");
    assert_eq!(env["command"], "atlas-repack");
    let token = env["clip_revision"].as_str().expect("token").to_string();
    assert_eq!(env["affected_clips"][0]["name"], "correr");
    assert!(
        env["pieces"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == "hand" && p["pivot_changed"] == true),
        "hand pivot impact in envelope"
    );
    assert_eq!(
        std::fs::read(&scene_path).unwrap(),
        scene_before,
        "preview writes nothing"
    );

    // Apply without the token: refused, untouched.
    let mut args = cli_args(&project, &scene_path, &request_path);
    args.push("--apply".to_string());
    let out = run_cli(&args);
    assert!(!out.status.success());
    assert_eq!(std::fs::read(&scene_path).unwrap(), scene_before);

    // Apply with the preview token: scene rewritten, rects remapped.
    let mut args = cli_args(&project, &scene_path, &request_path);
    args.push("--apply".to_string());
    args.push("--expected-clip-revision".to_string());
    args.push(token.clone());
    let out = run_cli(&args);
    assert!(
        out.status.success(),
        "apply ok: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let env = cli_json(&out);
    assert_eq!(env["mode"], "apply");
    let after_bytes = std::fs::read(&scene_path).unwrap();
    assert_ne!(after_bytes, scene_before);
    let reopened: SceneDocument =
        serde_json::from_str(&String::from_utf8(after_bytes).unwrap()).unwrap();
    let plan = reopened.atlas_studio().unwrap().plan.unwrap();
    let clip = reopened.animation_clip("correr").unwrap();
    assert_eq!(clip.frames[0], plan_rect(&plan, "hand"));
    assert_eq!(clip.frames[1], plan_rect(&plan, "foot"));
    assert_eq!(clip.frame_duration_ms, 50);
    assert_eq!(clip.markers[0].name, "paso");
    assert_eq!(
        env["hashes_after"]["clips"].as_str(),
        Some(clips_revision(&reopened.animation_clips()).as_str())
    );

    // Conflict: preview, external clip edit on disk, apply stale token.
    let mut args = cli_args(&project, &scene_path, &request_path);
    let out = run_cli(&args);
    assert!(out.status.success());
    let stale_token = cli_json(&out)["clip_revision"]
        .as_str()
        .unwrap()
        .to_string();
    let mut edited: SceneDocument =
        serde_json::from_str(&std::fs::read_to_string(&scene_path).unwrap()).unwrap();
    let mut other = edited.animation_clip("correr").unwrap();
    other.frame_duration_ms = 99;
    edited.upsert_animation_clip(other);
    std::fs::write(&scene_path, serde_json::to_string_pretty(&edited).unwrap()).unwrap();
    let edited_bytes = std::fs::read(&scene_path).unwrap();
    args.push("--apply".to_string());
    args.push("--expected-clip-revision".to_string());
    args.push(stale_token);
    let out = run_cli(&args);
    assert_eq!(
        out.status.code(),
        Some(4),
        "revision_conflict exit: {out:?}"
    );
    assert_eq!(cli_json(&out)["error"]["code"], "revision_conflict");
    assert_eq!(
        std::fs::read(&scene_path).unwrap(),
        edited_bytes,
        "conflict writes nothing"
    );

    // Too large: preview rejects invalid_input naming the limit.
    let mut huge = foot_source();
    huge.source_size = Size::new(4000.0, 4000.0);
    huge.trim_size = Size::new(3000.0, 3000.0);
    huge.trim_offset = Vec2 { x: 0.0, y: 0.0 };
    let huge_request = RepackRequest {
        sources: vec![hand_source(), huge],
        options: base_options(),
    };
    std::fs::write(
        &request_path,
        serde_json::to_string_pretty(&huge_request).unwrap(),
    )
    .unwrap();
    let out = run_cli(&cli_args(&project, &scene_path, &request_path));
    assert_eq!(out.status.code(), Some(5), "invalid_input exit");
    let env = cli_json(&out);
    assert_eq!(env["error"]["code"], "invalid_input");
    assert!(
        env["error"]["message"].as_str().unwrap().contains("foot"),
        "limit names the piece: {env}"
    );
    assert_eq!(
        std::fs::read(&scene_path).unwrap(),
        edited_bytes,
        "too-large writes nothing"
    );
}
