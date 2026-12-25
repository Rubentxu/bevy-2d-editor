//! Localization application service (TASK-227, C21).
//!
//! Thin semantic surface over [`LocalizationCatalog`] following the
//! `scene_service` pattern (TASK-191): one service owns the domain
//! operations (resolve, search, placeholder report, batch import/export,
//! pseudolocalized HUD preview) so every present or future surface
//! (CLI, MCP, Code Mode) shares one contract and one structured error
//! vocabulary instead of re-implementing catalog logic per binary.
//!
//! GUI panel, SDK, MCP, DSL and WebMCP dispatch are **NOT_RUN** for this
//! task: the service is the shared contract those surfaces would call,
//! and no existing localization dispatch exists to reuse. That is
//! declared, not silently dropped (see the module docs of
//! `editor_model::localization` for the model-level NOT_RUN scope).

use std::collections::BTreeMap;

use editor_model::error_code::ErrorCode;
use editor_model::localization::{
    HudBox, HudPreview, LocaleTag, LocalizationCatalog, LocalizationError, LocalizationFormat,
    PlaceholderReport, PseudoOptions, ResolvedMessage, Scope, SearchHit, preview_hud,
    pseudolocalize,
};
use serde_json::{Value, json};

/// Structured error shared by every surface calling the localization
/// service. Codes mirror the `scene_service` vocabulary
/// (`revision_conflict`, `invalid_input`, `store_error` family) extended
/// with the localization-specific `scope_mismatch` and `not_found`.
#[derive(Debug)]
pub enum LocalizationServiceError {
    /// The catalog revision moved on; the caller must re-read.
    RevisionConflict {
        /// Revision the caller expected.
        expected: u64,
        /// Revision currently stored.
        actual: u64,
    },
    /// The operation targeted the wrong scope (editor vs game).
    ScopeMismatch {
        /// Required scope.
        expected: Scope,
        /// Catalog scope.
        actual: Scope,
    },
    /// The requested entry does not exist.
    NotFound(String),
    /// Malformed caller input or malformed batch file.
    InvalidInput(String),
    /// Any other model-level validation failure.
    Model(LocalizationError),
}

impl LocalizationServiceError {
    fn from_model(error: LocalizationError) -> Self {
        match error {
            LocalizationError::RevisionConflict { expected, actual } => {
                LocalizationServiceError::RevisionConflict { expected, actual }
            }
            LocalizationError::ScopeMismatch { expected, actual } => {
                LocalizationServiceError::ScopeMismatch { expected, actual }
            }
            LocalizationError::EntryNotFound { key } => LocalizationServiceError::NotFound(key),
            LocalizationError::MalformedFormat { format, reason } => {
                LocalizationServiceError::InvalidInput(format!("malformed {format}: {reason}"))
            }
            other => LocalizationServiceError::Model(other),
        }
    }

    /// Stable machine-readable code.
    pub fn code(&self) -> ErrorCode {
        match self {
            LocalizationServiceError::RevisionConflict { .. } => ErrorCode::RevisionConflict,
            LocalizationServiceError::ScopeMismatch { .. } => ErrorCode::ScopeMismatch,
            LocalizationServiceError::NotFound(_) => ErrorCode::NotFound,
            LocalizationServiceError::InvalidInput(_) => ErrorCode::InvalidInput,
            LocalizationServiceError::Model(_) => ErrorCode::ModelError,
        }
    }

    /// Human-readable message, identical on every surface.
    pub fn message(&self) -> String {
        match self {
            LocalizationServiceError::RevisionConflict { .. } => {
                "stored catalog has moved on; refusing to overwrite".to_string()
            }
            LocalizationServiceError::ScopeMismatch { expected, actual } => {
                format!("catalog scope is {actual}, operation requires {expected}")
            }
            LocalizationServiceError::NotFound(key) => {
                format!("localization entry not found: {key}")
            }
            LocalizationServiceError::InvalidInput(message) => message.clone(),
            LocalizationServiceError::Model(error) => error.to_string(),
        }
    }

    /// The shared `error` object: `{code, message}` plus revision fields
    /// on conflicts. Surfaces wrap it in their own envelope.
    pub fn error_object(&self) -> Value {
        let mut error = json!({ "code": self.code().as_str(), "message": self.message() });
        if let LocalizationServiceError::RevisionConflict { expected, actual } = self {
            error["expected_revision"] = json!(expected);
            error["actual_revision"] = json!(actual);
        }
        error
    }
}

impl std::fmt::Display for LocalizationServiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code(), self.message())
    }
}

impl std::error::Error for LocalizationServiceError {}

impl From<LocalizationError> for LocalizationServiceError {
    fn from(error: LocalizationError) -> Self {
        Self::from_model(error)
    }
}

/// Result of a pseudolocalized HUD preview: the resolved real text, its
/// pseudolocalized expansion, and both layout outcomes under the
/// declared measurement heuristic.
#[derive(Debug, Clone, PartialEq)]
pub struct PseudoHudPreview {
    /// Resolved (interpolated) real text.
    pub text: String,
    /// Pseudolocalized text.
    pub pseudo_text: String,
    /// Layout of the real text in the HUD box.
    pub normal: HudPreview,
    /// Layout of the pseudolocalized text in the same HUD box.
    pub pseudo: HudPreview,
}

/// Semantic localization operations over one catalog.
pub struct LocalizationService {
    catalog: LocalizationCatalog,
}

impl LocalizationService {
    /// Wrap an existing catalog.
    pub fn new(catalog: LocalizationCatalog) -> Self {
        Self { catalog }
    }

    /// The wrapped catalog.
    pub fn catalog(&self) -> &LocalizationCatalog {
        &self.catalog
    }

    /// Mutable catalog access for guarded model mutations
    /// (upsert/set_translation/set_review_status stay on the model).
    pub fn catalog_mut(&mut self) -> &mut LocalizationCatalog {
        &mut self.catalog
    }

    /// Resolve one key for one locale in the catalog's scope.
    pub fn resolve(
        &self,
        key: &str,
        locale: &LocaleTag,
        count: Option<u64>,
        params: &BTreeMap<String, String>,
    ) -> Result<ResolvedMessage, LocalizationServiceError> {
        let scope = self.catalog.scope;
        Ok(self.catalog.resolve(scope, key, locale, count, params)?)
    }

    /// Deterministic catalog search (keys and message texts).
    pub fn search(&self, query: &str) -> Result<Vec<SearchHit>, LocalizationServiceError> {
        let scope = self.catalog.scope;
        Ok(self.catalog.search(scope, query)?)
    }

    /// Placeholder-gap report against `source` locale.
    pub fn placeholder_report(
        &self,
        source: &LocaleTag,
    ) -> Result<PlaceholderReport, LocalizationServiceError> {
        let scope = self.catalog.scope;
        Ok(self.catalog.placeholder_report(scope, source)?)
    }

    /// Export one whole locale in `format` (JSON/YAML: full catalog;
    /// PO/XLIFF: locale slice).
    pub fn export_batch(
        &self,
        locale: &LocaleTag,
        format: LocalizationFormat,
    ) -> Result<String, LocalizationServiceError> {
        Ok(self.catalog.export_locale(locale, format)?)
    }

    /// Merge a batch file into the catalog under `expected_revision`.
    /// Returns the number of entries touched.
    pub fn import_batch(
        &mut self,
        text: &str,
        format: LocalizationFormat,
        expected_revision: u64,
    ) -> Result<usize, LocalizationServiceError> {
        Ok(self.catalog.import_batch(text, format, expected_revision)?)
    }

    /// Resolve `key`, pseudolocalize the resolved text and lay both the
    /// real and the pseudolocalized text into `hud_box` under the
    /// declared measurement heuristic.
    pub fn preview_pseudo_hud(
        &self,
        key: &str,
        locale: &LocaleTag,
        count: Option<u64>,
        params: &BTreeMap<String, String>,
        pseudo: &PseudoOptions,
        font_size: f64,
        line_height: f64,
        hud_box: &HudBox,
    ) -> Result<PseudoHudPreview, LocalizationServiceError> {
        let resolved = self.resolve(key, locale, count, params)?;
        let pseudo_text = pseudolocalize(&resolved.text, pseudo);
        Ok(PseudoHudPreview {
            text: resolved.text.clone(),
            normal: preview_hud(&resolved.text, font_size, line_height, hud_box),
            pseudo_text: pseudo_text.clone(),
            pseudo: preview_hud(&pseudo_text, font_size, line_height, hud_box),
        })
    }
}
