//! Gallery read bridge (TASK-370).
//!
//! Thin WASM lane over the pure gallery core in
//! `editor_application::gallery`: the frontend fetches the
//! shipped manifests (`/gallery/*.gallery.json`, served in
//! dev/preview by the Vite static plugin) and their source
//! packages (`/kits/...`, `/examples/...`) as text, and hands
//! them to `scene_facade`'s `scene_gallery_*` exports as one
//! JSON payload:
//!
//! ```json
//! { "manifests": [<manifest object>, ...],
//!   "sources": { "<gallery entry id>": "<source file text>" } }
//! ```
//!
//! Resolution runs on the bytes lane
//! (`resolve_entry_from_source_bytes`): kit/generator source
//! verdicts match native resolution exactly; scene entries
//! read id/entities from JSON (full `SceneDocument`
//! validation NOT_RUN) and the test-file/artifact existence
//! probes are NOT_RUN — every skipped probe is declared in
//! the entry `notes`, never hidden.
//!
//! Preview additionally probes the live project through the
//! OPFS store port (installed kits/generators, dependency
//! availability from builtins + installed packages, scene
//! target collision), mirroring the native service layer.
//! When no store is installed yet, availability falls back
//! to builtins only and the entry notes declare it.
//!
//! Remix stays NOT_RUN on this lane. Example-scene instantiate
//! is wired since TASK-375 at the ChangeSet layer, not here:
//! the panel proposes a `CreateGallerySceneFile` op (submitted
//! through the generic pending-ChangeSet lane), and approval
//! applies it through the Bevy processor with the OPFS store in
//! context. Kit/generator instantiate stays native-only: C09
//! registry installs have no safe document-ChangeSet inverse.

use std::collections::BTreeMap;

use wasm_bindgen::JsValue;

use editor_application::extension::ExtensionRegistry;
use editor_application::extension::generator::read_installed_generators;
use editor_application::extension::kit::{parse_kit_manifest, read_installed_kits};
use editor_application::gallery::{
    GalleryEntry, GalleryError, GalleryKind, GalleryManifest, GalleryPreviewRequest, GalleryQuery,
    available_versions, list_gallery, parse_gallery_manifest_values, preview_gallery_entry,
    resolve_entry_from_source_bytes, resolve_gallery_entries_from_bytes,
};
use editor_model::error_code::ErrorCode;
use editor_model::ports::ExtensionRegistryPort as _;
use serde::Deserialize;

/// Frontend-supplied gallery payload (see module docs).
#[derive(Deserialize)]
struct GalleryPayload {
    manifests: Vec<serde_json::Value>,
    #[serde(default)]
    sources: BTreeMap<String, String>,
}

/// Shared `{code, message}` error object JSON (mirrors
/// `playground_run_graphic` pre-step failures).
fn throw_gallery_error(error: GalleryError) -> JsValue {
    let code = match &error {
        GalleryError::NotFound(_) => ErrorCode::GalleryNotFound,
        GalleryError::Invalid(_) => ErrorCode::InvalidGalleryInput,
        GalleryError::Blocked(_) => ErrorCode::GalleryBlocked,
        GalleryError::Store(_) => ErrorCode::GalleryStoreError,
        GalleryError::Kit(_) | GalleryError::Generator(_) | GalleryError::Compose(_) => {
            ErrorCode::GalleryInstallFailed
        }
    };
    JsValue::from_str(
        &serde_json::json!({ "code": code, "message": error.to_string() }).to_string(),
    )
}

fn throw_invalid(message: String) -> JsValue {
    JsValue::from_str(
        &serde_json::json!({ "code": ErrorCode::InvalidGalleryInput, "message": message }).to_string(),
    )
}

fn serialize<T: serde::Serialize>(value: &T) -> Result<JsValue, JsValue> {
    value
        .serialize(&serde_wasm_bindgen::Serializer::new().serialize_maps_as_objects(true))
        .map_err(|e| JsValue::from_str(&format!("Serialization error: {}", e)))
}

fn parse_payload(
    payload_json: &str,
) -> Result<(Vec<GalleryManifest>, BTreeMap<String, Vec<u8>>), JsValue> {
    let payload: GalleryPayload = serde_json::from_str(payload_json)
        .map_err(|e| throw_invalid(format!("Invalid gallery payload JSON: {e}")))?;
    let manifests =
        parse_gallery_manifest_values(&payload.manifests).map_err(throw_gallery_error)?;
    let sources = payload
        .sources
        .into_iter()
        .map(|(id, text)| (id, text.into_bytes()))
        .collect();
    Ok((manifests, sources))
}

fn resolve_one(
    manifests: &[GalleryManifest],
    sources: &BTreeMap<String, Vec<u8>>,
    entry_id: &str,
) -> Result<GalleryEntry, JsValue> {
    let manifest = manifests
        .iter()
        .find(|manifest| manifest.id == entry_id)
        .ok_or_else(|| {
            let available: Vec<&str> = manifests.iter().map(|m| m.id.as_str()).collect();
            throw_gallery_error(GalleryError::NotFound(format!(
                "gallery entry '{entry_id}' not found; available: {}",
                available.join(", ")
            )))
        })?;
    Ok(resolve_entry_from_source_bytes(
        manifest,
        sources.get(entry_id).map(|bytes| bytes.as_slice()),
        None,
    ))
}

/// List gallery entries (filtered/paginated page).
pub(crate) fn gallery_list(payload_json: &str, query_json: &str) -> Result<JsValue, JsValue> {
    let (manifests, sources) = parse_payload(payload_json)?;
    let query: GalleryQuery = if query_json.trim().is_empty() {
        GalleryQuery::default()
    } else {
        serde_json::from_str(query_json)
            .map_err(|e| throw_invalid(format!("Invalid gallery query JSON: {e}")))?
    };
    let entries = resolve_gallery_entries_from_bytes(&manifests, &sources);
    serialize(&list_gallery(&entries, &query))
}

/// Describe one gallery entry (manifest + resolution verdict).
pub(crate) fn gallery_describe(payload_json: &str, entry_id: &str) -> Result<JsValue, JsValue> {
    let (manifests, sources) = parse_payload(payload_json)?;
    let entry = resolve_one(&manifests, &sources, entry_id)?;
    serialize(&entry)
}

/// Preview one gallery entry against the live project store.
pub(crate) fn gallery_preview(
    payload_json: &str,
    entry_id: &str,
    request_json: &str,
) -> Result<JsValue, JsValue> {
    let (manifests, sources) = parse_payload(payload_json)?;
    let mut entry = resolve_one(&manifests, &sources, entry_id)?;
    let request: GalleryPreviewRequest = if request_json.trim().is_empty() {
        GalleryPreviewRequest::default()
    } else {
        serde_json::from_str(request_json)
            .map_err(|e| throw_invalid(format!("Invalid gallery preview request JSON: {e}")))?
    };
    let candidate_kit = if entry.manifest.kind == GalleryKind::Kit {
        sources
            .get(entry_id)
            .and_then(|bytes| parse_kit_manifest(bytes).ok())
    } else {
        None
    };
    let (installed_kits, generator_ids, available, target_exists) =
        match crate::with_project_store() {
            Some(store) => {
                let installed_kits = read_installed_kits(store.as_ref())
                    .map_err(|e| throw_gallery_error(GalleryError::Kit(e)))?;
                let generator_ids: Vec<String> = read_installed_generators(store.as_ref())
                    .map_err(|e| throw_gallery_error(GalleryError::Generator(e)))?
                    .into_iter()
                    .map(|record| record.manifest.id)
                    .collect();
                let builtins = ExtensionRegistry::with_builtins();
                let available =
                    available_versions(store.as_ref(), &builtins).map_err(throw_gallery_error)?;
                let target_exists = if entry.manifest.kind == GalleryKind::ExampleScene {
                    match request
                        .target_path
                        .as_ref()
                        .or(entry.manifest.default_target_path.as_ref())
                    {
                        Some(target) => store
                            .exists(target)
                            .map_err(|e| throw_gallery_error(GalleryError::Store(e)))?,
                        None => false,
                    }
                } else {
                    false
                };
                (installed_kits, generator_ids, available, target_exists)
            }
            None => {
                entry.notes.push(
                    "project store not initialized: installed kits/generators and \
                     dependency availability probed against builtins only, scene \
                     target collision not probed (NOT_RUN)"
                        .to_string(),
                );
                let builtins = ExtensionRegistry::with_builtins();
                let mut available = BTreeMap::new();
                for summary in builtins.list() {
                    available.insert(summary.id, summary.version);
                }
                (Vec::new(), Vec::new(), available, false)
            }
        };
    let preview = preview_gallery_entry(
        &entry,
        &request,
        &installed_kits,
        &generator_ids,
        candidate_kit.as_ref(),
        &available,
        target_exists,
    );
    serialize(&preview)
}
