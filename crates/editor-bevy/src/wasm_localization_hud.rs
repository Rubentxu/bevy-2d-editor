//! WASM bridge for the dedicated HUD localization window (TASK-777).
//!
//! Thin adapter over `editor_application::LocalizationService` (the
//! public Rust adapter of TASK-227/TASK-777): the searchable key tree,
//! parallel-locale resolve comparisons, placeholder-gap reports,
//! pseudolocalized HUD previews, batch import/export and the
//! revision-guarded translation write all live in Rust. This bridge
//! only translates the panel's intent (search text, the two compared
//! locales, selected key, interpolation params as JSON, batch text)
//! into service calls over one process-local seeded catalog session
//! (`hud_review_seed`) and shapes the structured `{ok, ...}` JSON the
//! panel renders.
//!
//! The session is editor-instance state, not document state: reviewing
//! HUD strings in context never mutates the scene document, so this
//! bridge emits no scene-changed signal. A stale revision write is
//! refused with both revisions and the stored translation intact; an
//! unchanged batch reimport reports `changed: false` (TASK-777 AC3).
//! Layout numbers in the view are the model's declared estimate
//! heuristic (`measurement_kind: "estimate"`); the panel adds its own
//! canvas measurement labelled as the real one — the two are never
//! conflated (TASK-777 AC1).

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, OnceLock};

use editor_application::{LocalizationService, LocalizationWindowRequest, hud_review_catalog};
use editor_model::localization::{HudBox, LocaleTag, LocalizationFormat, Message, PseudoOptions};
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

static LOCALIZATION_HUD_SESSION: OnceLock<Mutex<LocalizationService>> = OnceLock::new();

fn session() -> MutexGuard<'static, LocalizationService> {
    LOCALIZATION_HUD_SESSION
        .get_or_init(|| Mutex::new(LocalizationService::new(hud_review_catalog())))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn err_response(code: &str, message: impl std::fmt::Display) -> String {
    json!({
        "ok": false,
        "error": { "code": code, "message": message.to_string() },
    })
    .to_string()
}

fn service_err(error: &editor_application::LocalizationServiceError, revision: u64) -> String {
    json!({
        "ok": false,
        "error": error.error_object(),
        "revision": revision,
    })
    .to_string()
}

fn parse_tag(raw: &str) -> Result<LocaleTag, String> {
    LocaleTag::parse(raw).map_err(|e| e.to_string())
}

/// Interpolation params arrive as a JSON object; values are stringified
/// (numbers keep their plain form, e.g. `5` not `5.0`).
fn parse_params(params_json: &str) -> Result<BTreeMap<String, String>, String> {
    if params_json.trim().is_empty() {
        return Ok(BTreeMap::new());
    }
    let value: Value =
        serde_json::from_str(params_json).map_err(|e| format!("params JSON: {e}"))?;
    let Some(object) = value.as_object() else {
        return Err("params must be a JSON object".to_string());
    };
    let mut params = BTreeMap::new();
    for (key, val) in object {
        let text = match val {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            other => other.to_string(),
        };
        params.insert(key.clone(), text);
    }
    Ok(params)
}

fn parse_count(count_json: &str) -> Result<Option<u64>, String> {
    let trimmed = count_json.trim();
    if trimmed.is_empty() || trimmed == "null" {
        return Ok(None);
    }
    trimmed
        .parse::<u64>()
        .map(Some)
        .map_err(|_| format!("invalid count {count_json:?}"))
}

/// The full window view for one panel state: key tree rows matching
/// `search`, the selected key resolved + pseudolocalized in parallel
/// for `locale_a`/`locale_b`, placeholder gaps and the catalog
/// revision the next write must present.
#[wasm_bindgen]
#[allow(clippy::too_many_arguments)]
pub fn localization_hud_get(
    search: &str,
    locale_a: &str,
    locale_b: &str,
    selected_key: &str,
    count_json: &str,
    params_json: &str,
) -> String {
    let a = match parse_tag(locale_a) {
        Ok(tag) => tag,
        Err(e) => return err_response("invalid_input", e),
    };
    let b = match parse_tag(locale_b) {
        Ok(tag) => tag,
        Err(e) => return err_response("invalid_input", e),
    };
    let count = match parse_count(count_json) {
        Ok(count) => count,
        Err(e) => return err_response("invalid_input", e),
    };
    let params = match parse_params(params_json) {
        Ok(params) => params,
        Err(e) => return err_response("invalid_input", e),
    };
    let guard = session();
    let request = LocalizationWindowRequest {
        query: search.to_string(),
        locales: vec![a, b],
        selected_key: (!selected_key.is_empty()).then(|| selected_key.to_string()),
        count,
        params,
        pseudo: PseudoOptions {
            expansion_percent: 40,
            accentuate: true,
            wrap: true,
        },
        font_size: 16.0,
        line_height: 20.0,
        hud_box: HudBox {
            width: 220.0,
            height: 40.0,
        },
    };
    match guard.window_view(&request) {
        Ok(view) => json!({
            "ok": true,
            "view": serde_json::to_value(view).unwrap_or(Value::Null),
        })
        .to_string(),
        Err(error) => service_err(&error, guard.catalog().revision),
    }
}

/// Apply one simple-message translation under the revision guard. A
/// stale revision is refused with both revisions; the stored
/// translation is left intact (TASK-777 AC3). Plural messages are
/// edited through batch import instead — this write stores a simple
/// message, so the panel disables it for plural locales.
#[wasm_bindgen]
pub fn localization_hud_set_translation(
    key: &str,
    locale: &str,
    text: &str,
    expected_revision: u64,
) -> String {
    let tag = match parse_tag(locale) {
        Ok(tag) => tag,
        Err(e) => return err_response("invalid_input", e),
    };
    let mut guard = session();
    match guard.catalog_mut().set_translation(
        expected_revision,
        key,
        tag,
        Message::Simple(text.to_string()),
    ) {
        Ok(revision) => json!({ "ok": true, "revision": revision }).to_string(),
        Err(error) => {
            let service_error = editor_application::LocalizationServiceError::from(error);
            service_err(&service_error, guard.catalog().revision)
        }
    }
}

/// Export one locale slice (`po`/`xliff`) or the full catalog
/// (`json`/`yaml`) for the batch roundtrip (TASK-777 AC2).
#[wasm_bindgen]
pub fn localization_hud_export(locale: &str, format: &str) -> String {
    let (Ok(tag), Ok(fmt)) = (parse_tag(locale), LocalizationFormat::parse(format)) else {
        return err_response("invalid_input", "invalid locale or format");
    };
    let guard = session();
    match guard.export_batch(&tag, fmt) {
        Ok(text) => json!({
            "ok": true,
            "text": text,
            "revision": guard.catalog().revision,
        })
        .to_string(),
        Err(error) => service_err(&error, guard.catalog().revision),
    }
}

/// Import a batch under the revision guard, idempotently: identical
/// content reports `changed: false` and preserves the revision;
/// a stale revision refuses without overwriting (TASK-777 AC2/AC3).
#[wasm_bindgen]
pub fn localization_hud_import(text: &str, format: &str, expected_revision: u64) -> String {
    let fmt = match LocalizationFormat::parse(format) {
        Ok(fmt) => fmt,
        Err(e) => return err_response("invalid_input", e),
    };
    let mut guard = session();
    match guard.import_batch_idempotent(text, fmt, expected_revision) {
        Ok(outcome) => {
            let revision = outcome.revision;
            json!({
                "ok": true,
                "outcome": serde_json::to_value(outcome).unwrap_or(Value::Null),
                "revision": revision,
            })
            .to_string()
        }
        Err(error) => service_err(&error, guard.catalog().revision),
    }
}
