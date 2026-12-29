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
    AtlasSource, AtlasStudioState, PackAlgorithm, PackOptions, RotationPolicy,
};
use editor_model::command::{Command, CommandEnvelope, CommandMetadata};
use editor_model::ids::StableId;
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

fn ok_response(state: &AtlasStudioState) -> String {
    serde_json::json!({
        "ok": true,
        "state": state,
        "occupancy": occupancy_of(state),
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
        })
        .to_string(),
        None => serde_json::json!({ "ok": true, "state": null, "occupancy": null }).to_string(),
    }
}

/// Add one untrimmed frame source (id + whole-pixel size, center
/// pivot). Starts the studio state when the document has none.
#[wasm_bindgen]
pub fn atlas_studio_add_source(id: &str, width: u32, height: u32) -> String {
    let source = AtlasSource::new(StableId::new(id), width, height);
    mutate(|state| state.add_source(source))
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
