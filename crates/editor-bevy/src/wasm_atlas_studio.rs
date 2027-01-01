//! WASM bridge for the Atlas Studio (TASK-220, C14).
//!
//! Thin adapters over the pure `editor-model::atlas` ops, mirroring
//! the Rig Studio bridge (TASK-218): each mutation loads the
//! persisted [`AtlasStudioState`], computes the next one with model
//! logic (source add/remove, option edits, repack — never in
//! React), and commits it through `Command::SetAtlasStudioState`
//! via `scene_session::apply_command`, so undo/redo ride the
//! document operation log exactly like entity commands. A model
//! error (duplicate id, oversized frame, invalid options) leaves
//! the document untouched and returns `{ok:false,error}` JSON —
//! never a panic across the bridge.

use wasm_bindgen::prelude::*;

use editor_model::atlas::{
    AtlasError, AtlasSource, AtlasSourceUpsert, AtlasStudioState, PackAlgorithm, PackOptions,
    RotationPolicy, SPRITE_STUDIO_REFERENCE, select_sprite_frame_source,
};
use editor_model::command::{Command, CommandEnvelope, CommandMetadata};
use editor_model::ids::StableId;
use editor_model::sprite::{SpriteStudioState, sprite_revision};
use editor_model::texture_set::{MapKind, TextureSetConfig, TextureSetLimits, VariantSpec};

fn current_state() -> Option<AtlasStudioState> {
    crate::scene_session::snapshot_active_doc().and_then(|doc| doc.atlas_studio())
}

/// Occupancy of the stored plan, computed by the model
/// (`AtlasPlan::occupancy`) so the panel shows the Rust number instead
/// of re-deriving it in TypeScript (TASK-764).
fn occupancy_of(state: &AtlasStudioState) -> Option<f64> {
    state.plan.as_ref().map(|plan| plan.occupancy())
}

/// Freshness of every source's provenance against the live Sprite
/// Studio document of the active scene (TASK-765). Computed in Rust
/// from stored provenance + the current sprite revision/frame count;
/// the panel only renders the result.
fn statuses_with_sprite(
    state: &AtlasStudioState,
    sprite: Option<&SpriteStudioState>,
) -> serde_json::Value {
    let (current_revision, frame_count) = match sprite {
        Some(sprite) => (
            Some(sprite_revision(&sprite.document)),
            sprite.document.frames.len(),
        ),
        None => (None, 0usize),
    };
    let entries: Vec<serde_json::Value> = state
        .sources
        .iter()
        .map(|source| {
            let status = source.origin_status(
                SPRITE_STUDIO_REFERENCE,
                current_revision.as_deref(),
                frame_count,
            );
            let mut object = serde_json::to_value(&status)
                .unwrap_or_else(|_| serde_json::json!({ "status": "external" }));
            object["id"] = serde_json::json!(source.id.as_str());
            object
        })
        .collect();
    serde_json::json!(entries)
}

fn current_statuses(state: &AtlasStudioState) -> serde_json::Value {
    let sprite = crate::scene_session::snapshot_active_doc().and_then(|doc| doc.sprite_studio());
    statuses_with_sprite(state, sprite.as_ref())
}

fn attach_extra(out: &mut serde_json::Value, extra: &serde_json::Value) {
    if let (Some(object), Some(extra_object)) = (out.as_object_mut(), extra.as_object()) {
        for (key, value) in extra_object {
            object.insert(key.clone(), value.clone());
        }
    }
}

fn ok_response(state: &AtlasStudioState) -> String {
    serde_json::json!({
        "ok": true,
        "state": state,
        "occupancy": occupancy_of(state),
        "source_statuses": current_statuses(state),
    })
    .to_string()
}

fn err_response(error: impl std::fmt::Display) -> String {
    serde_json::json!({ "ok": false, "error": error.to_string() }).to_string()
}

/// Commit `next` through the typed command path (undoable).
fn commit(next: AtlasStudioState) -> String {
    let envelope = CommandEnvelope {
        command: Command::SetAtlasStudioState {
            state: Some(next.clone()),
        },
        metadata: CommandMetadata::now(editor_model::Principal::User),
    };
    match crate::scene_session::apply_command(&envelope) {
        Ok(_) => ok_response(&next),
        Err(e) => err_response(e),
    }
}

/// Load state (starting from a fresh default when the document has
/// none yet — the first frame add creates the studio state),
/// apply a pure model edit to a clone, commit it.
fn mutate<F>(edit: F) -> String
where
    F: FnOnce(&mut AtlasStudioState) -> Result<(), editor_model::atlas::AtlasError>,
{
    let mut state = current_state().unwrap_or_default();
    match edit(&mut state) {
        Ok(()) => commit(state),
        Err(e) => err_response(e),
    }
}

/// The active scene's persisted atlas studio state, if any.
#[wasm_bindgen]
pub fn get_atlas_studio() -> String {
    match current_state() {
        Some(state) => serde_json::json!({
            "ok": true,
            "state": state,
            "occupancy": occupancy_of(&state),
            "source_statuses": current_statuses(&state),
        })
        .to_string(),
        None => serde_json::json!({
            "ok": true,
            "state": null,
            "occupancy": null,
            "source_statuses": [],
        })
        .to_string(),
    }
}

/// Add one untrimmed frame source (id + whole-pixel size, center
/// pivot). Starts the studio state when the document has none.
#[wasm_bindgen]
pub fn atlas_studio_add_source(id: &str, width: u32, height: u32) -> String {
    let source = AtlasSource::new(StableId::new(id), width, height);
    mutate(|state| state.add_source(source))
}

/// Add (or refresh) one source selected from the active scene's
/// Sprite Studio frame by reference and revision (TASK-765).
/// `expected_sprite_revision` is the sprite revision the caller
/// observed (CAS): a mismatch is rejected as a revision conflict and
/// leaves the document — and the last valid atlas result — untouched.
/// A removed sprite document or frame is rejected loud as an origin
/// removal. Retrying the same reference + revision is idempotent:
/// `upsert` reports `unchanged` and no duplicate source is added.
#[wasm_bindgen]
pub fn atlas_studio_add_sprite_frame(
    frame: u32,
    expected_sprite_revision: Option<String>,
) -> String {
    let Some(doc) = crate::scene_session::snapshot_active_doc() else {
        return err_response(AtlasError::OriginRemoved(
            "no active scene document".to_string(),
        ));
    };
    let Some(sprite) = doc.sprite_studio() else {
        return err_response(AtlasError::OriginRemoved(
            "sprite studio document is not present in the scene".to_string(),
        ));
    };
    let source = match select_sprite_frame_source(
        SPRITE_STUDIO_REFERENCE,
        &sprite.document,
        frame as usize,
        expected_sprite_revision.as_deref(),
    ) {
        Ok(source) => source,
        Err(error) => return err_response(error),
    };
    let mut state = doc.atlas_studio().unwrap_or_default();
    let upsert = match state.upsert_provenance_source(source.clone()) {
        Ok(upsert) => upsert,
        Err(error) => return err_response(error),
    };
    let extra = serde_json::json!({
        "source_id": source.id.as_str(),
        "source": source,
        "upsert": upsert,
        "sprite_revision": sprite_revision(&sprite.document),
        "source_statuses": statuses_with_sprite(&state, Some(&sprite)),
    });
    if upsert == AtlasSourceUpsert::Unchanged {
        let mut out = serde_json::json!({
            "ok": true,
            "state": state,
            "occupancy": occupancy_of(&state),
        });
        attach_extra(&mut out, &extra);
        return out.to_string();
    }
    let envelope = CommandEnvelope {
        command: Command::SetAtlasStudioState {
            state: Some(state.clone()),
        },
        metadata: CommandMetadata::now(editor_model::Principal::User),
    };
    match crate::scene_session::apply_command(&envelope) {
        Ok(_) => {
            let mut out = serde_json::json!({
                "ok": true,
                "state": state,
                "occupancy": occupancy_of(&state),
            });
            attach_extra(&mut out, &extra);
            out.to_string()
        }
        Err(e) => err_response(e),
    }
}

/// Remove one frame source by id.
#[wasm_bindgen]
pub fn atlas_studio_remove_source(id: &str) -> String {
    let id = StableId::new(id);
    mutate(|state| {
        if state.remove_source(&id) {
            Ok(())
        } else {
            Err(editor_model::atlas::AtlasError::InvalidPlan(format!(
                "no atlas source with id {id}"
            )))
        }
    })
}

/// Replace declared pack options (algorithm/rotation slugs,
/// padding, extrusion, capacity, POT). Clears any stored plan —
/// repack is explicit after an options change.
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn atlas_studio_set_options(
    algorithm_slug: &str,
    rotation_slug: &str,
    padding: u32,
    extrude: u32,
    max_width: u32,
    max_height: u32,
    power_of_two: bool,
) -> String {
    let algorithm = match algorithm_slug {
        "grid" => PackAlgorithm::Grid,
        _ => PackAlgorithm::MaxRects,
    };
    let rotation = match rotation_slug {
        "never" => RotationPolicy::Never,
        "try_both" => RotationPolicy::TryBoth,
        _ => RotationPolicy::OnlyIfNeeded,
    };
    mutate(|state| {
        let mut options = state.options.clone();
        options.algorithm = algorithm;
        options.rotation = rotation;
        options.padding = padding;
        options.extrude = extrude;
        options.max_width = max_width.max(1);
        options.max_height = max_height.max(1);
        options.power_of_two = power_of_two;
        state.set_options(options)
    })
}

/// Enable texture-set mode (TASK-221, C15): the studio sources
/// become the logical frames of one associated set over the given
/// maps (`maps_csv`: comma-separated slugs `color`, `normal`,
/// `emissive`, `custom_<name>`), expanded by the given variants
/// (`variants_csv`: comma-separated `<name>:<scale>`, empty for
/// base frames only). Clears any stored plan — repack is explicit.
/// Rect algorithms only here (bitmap occupancy needs pixel masks;
/// see the model docs).
#[wasm_bindgen]
pub fn atlas_studio_set_texture_set(maps_csv: &str, variants_csv: &str) -> String {
    let mut maps: Vec<MapKind> = Vec::new();
    for slug in maps_csv.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        match MapKind::from_slug(slug) {
            Some(kind) => maps.push(kind),
            None => {
                return err_response(format!(
                    "unknown texture-set map slug {slug:?} (color|normal|emissive|custom_<name>)"
                ));
            }
        }
    }
    let mut variants: Vec<VariantSpec> = Vec::new();
    for entry in variants_csv
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let Some((name, scale)) = entry.split_once(':') else {
            return err_response(format!("variant must be <name>:<scale>, got {entry:?}"));
        };
        let Ok(scale) = scale.trim().parse::<f32>() else {
            return err_response(format!("variant scale must be a number, got {entry:?}"));
        };
        variants.push(VariantSpec::new(name.trim().to_string(), scale));
    }
    let config = TextureSetConfig {
        maps,
        variants,
        limits: TextureSetLimits::default(),
    };
    mutate(move |state| state.set_texture_set(Some(config)))
}

/// Disable texture-set mode (back to the C14 single-atlas studio).
#[wasm_bindgen]
pub fn atlas_studio_clear_texture_set() -> String {
    mutate(|state| state.set_texture_set(None))
}

/// Repack the current sources under the current options and commit
/// the resulting plan (undo restores the previous plan).
#[wasm_bindgen]
pub fn atlas_studio_repack() -> String {
    mutate(|state| state.repack().map(|_| ()))
}

fn parse_repack_request(
    sources_json: &str,
    options_json: &str,
) -> Result<editor_application::atlas_repack::RepackRequest, String> {
    let sources: Vec<AtlasSource> = serde_json::from_str(sources_json)
        .map_err(|e| format!("invalid repack sources JSON: {e}"))?;
    let options: PackOptions = serde_json::from_str(options_json)
        .map_err(|e| format!("invalid repack options JSON: {e}"))?;
    Ok(editor_application::atlas_repack::RepackRequest { sources, options })
}

/// TASK-821 (E2-02): pure impact preview of a guarded repack —
/// per-piece trim/page/rect/pivot before vs after, padding,
/// occupancy, traced uses and affected clips — without touching
/// the document. The returned `clip_revision` token is what
/// [`atlas_studio_repack_confirm`] re-checks (AC1/AC4).
#[wasm_bindgen]
pub fn atlas_studio_repack_preview(sources_json: &str, options_json: &str) -> String {
    use editor_application::atlas_repack::preview_atlas_repack;
    let Some(doc) = crate::scene_session::snapshot_active_doc() else {
        return err_response("no active scene loaded");
    };
    let request = match parse_repack_request(sources_json, options_json) {
        Ok(request) => request,
        Err(e) => return err_response(e),
    };
    match preview_atlas_repack(&doc, request) {
        Ok(preview) => serde_json::json!({
            "ok": true,
            "preview": serde_json::to_value(&preview).unwrap_or_default(),
        })
        .to_string(),
        Err(e) => err_response(e),
    }
}

/// TASK-821 (E2-02): confirm a guarded repack. The clip token
/// from the preview is re-checked first (a clip edited since
/// the preview refuses with `revision_conflict` instead of a
/// blind overwrite, AC4); on success the atlas state commits
/// through the undoable `SetAtlasStudioState` command and the
/// remapped clip list lands on the live document in the same
/// turn. Note: the command log restores the atlas side on Undo;
/// clip remaps ride the document until a clip command exists —
/// the single-transaction undo lives in the Rust service
/// (`atlas_repack::undo_atlas_repack`, AC3).
#[wasm_bindgen]
pub fn atlas_studio_repack_confirm(
    sources_json: &str,
    options_json: &str,
    expected_clip_revision: &str,
) -> String {
    use editor_application::atlas_repack::{
        atlas_state_revision, clips_revision, confirm_atlas_repack, preview_atlas_repack,
    };
    let Some(mut doc) = crate::scene_session::snapshot_active_doc() else {
        return err_response("no active scene loaded");
    };
    let request = match parse_repack_request(sources_json, options_json) {
        Ok(request) => request,
        Err(e) => return err_response(e),
    };
    let preview = match preview_atlas_repack(&doc, request) {
        Ok(preview) => preview,
        Err(e) => return err_response(e),
    };
    if expected_clip_revision != preview.clip_revision {
        return serde_json::json!({
            "ok": false,
            "error": {
                "code": "revision_conflict",
                "expected": expected_clip_revision,
                "actual": preview.clip_revision,
                "message": "clips changed since preview; re-preview to reconcile before confirming",
            },
        })
        .to_string();
    }
    let outcome = match confirm_atlas_repack(&mut doc, preview) {
        Ok(outcome) => outcome,
        Err(e) => return err_response(e),
    };
    let after = outcome.transaction.after.clone();
    let envelope = CommandEnvelope {
        command: Command::SetAtlasStudioState {
            state: after.atlas_studio.clone(),
        },
        metadata: CommandMetadata::now(editor_model::Principal::User),
    };
    if let Err(e) = crate::scene_session::apply_command(&envelope) {
        return err_response(e);
    }
    crate::scene_session::with_active_doc_mut(|live| {
        live.set_animation_clips(after.clips.clone());
    });
    crate::scene_state::mark_dirty();
    serde_json::json!({
        "ok": true,
        "preview": serde_json::to_value(&outcome.preview).unwrap_or_default(),
        "hashes_after": {
            "atlas": atlas_state_revision(&after.atlas_studio),
            "clips": clips_revision(&after.clips),
        },
        "unmapped_frames": serde_json::to_value(&outcome.unmapped_frames).unwrap_or_default(),
    })
    .to_string()
}

/// Clear the whole atlas studio state from the document.
#[wasm_bindgen]
pub fn atlas_studio_clear() -> String {
    let envelope = CommandEnvelope {
        command: Command::SetAtlasStudioState { state: None },
        metadata: CommandMetadata::now(editor_model::Principal::User),
    };
    match crate::scene_session::apply_command(&envelope) {
        Ok(_) => serde_json::json!({ "ok": true, "state": null, "occupancy": null }).to_string(),
        Err(e) => err_response(e),
    }
}
