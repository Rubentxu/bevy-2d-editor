//! Localization application service (TASK-227, C21).
//!
//! Thin semantic surface over [`LocalizationCatalog`] following the
//! `scene_service` pattern (TASK-191): one service owns the domain
//! operations (resolve, search, placeholder report, batch import/export,
//! pseudolocalized HUD preview) so every present or future surface
//! (CLI, MCP, Code Mode) shares one contract and one structured error
//! vocabulary instead of re-implementing catalog logic per binary.
//!
//! The dedicated HUD review window (TASK-777) renders over this
//! service through [`LocalizationService::window_view`]. Since
//! TASK-802 the batch lane also dispatches headlessly:
//! `editor-scene-cli localization-apply-batch` drives
//! [`LocalizationService::import_batch_idempotent`] over catalog
//! files, and the shared scene-CLI dispatch backs the CLI, SDK
//! server, MCP generic op and Code Mode data-plan surfaces under
//! the `localization.apply_batch` passport (effect
//! `external-write`, no WebMcp surface: the verb reads/writes host
//! files, so a browser session is delivered to the host). DSL and
//! WebMCP dispatch remain **NOT_RUN**, declared here rather than
//! silently dropped (see the module docs of
//! `editor_model::localization` for the model-level NOT_RUN scope).

use std::collections::BTreeMap;

use editor_model::error_code::ErrorCode;
use editor_model::localization::{
    FallbackSource, HudBox, HudPreview, LocaleTag, LocalizationCatalog, LocalizationEntry,
    LocalizationError, LocalizationFormat, Message, PlaceholderIssue, PlaceholderReport,
    PluralCategory, PseudoOptions, ResolvedMessage, Scope, SearchHit, preview_hud, pseudolocalize,
};
use serde::Serialize;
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

/// How a HUD layout width/height was obtained. The Rust model measures
/// with a declared per-character heuristic — never with real font
/// shaping — so an estimate must never be presented as a real
/// measurement. A host that measures with the actual font (e.g. canvas
/// `measureText`) reports [`MeasurementKind::Real`] for its own numbers
/// and keeps the Rust numbers labelled as estimates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MeasurementKind {
    /// Declared heuristic (`editor_model::localization::measure_text`):
    /// a gross-overflow estimate, not font-accurate measurement.
    Estimate,
    /// Measured with the real font/shaper by the calling surface.
    Real,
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
    /// Always [`MeasurementKind::Estimate`] from this service: the
    /// model heuristic is not real shaping (TASK-777 AC1).
    pub measurement_kind: MeasurementKind,
}

/// One locale's outcome when comparing the same key across languages
/// side by side (TASK-777 AC2/AC3). Unlike [`LocalizationService::resolve`],
/// a missing interpolation variable does not abort the comparison: the
/// outcome names the entry `key`, the requested `locale` and the
/// missing variable, so the reviewer can see exactly which key lost a
/// variable instead of a bare model error.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LocaleComparison {
    /// Entry key that was resolved.
    pub key: String,
    /// Locale the caller requested.
    pub locale: LocaleTag,
    /// Whether resolution succeeded.
    pub ok: bool,
    /// Interpolated text on success.
    pub text: Option<String>,
    /// Where the text came from (exact / base / default / key).
    pub source: Option<FallbackSource>,
    /// Locale that actually supplied the message.
    pub resolved_locale: Option<LocaleTag>,
    /// Plural category selected, when the message is plural.
    pub plural_category: Option<PluralCategory>,
    /// Placeholder with no supplied value, on that specific failure.
    pub missing_variable: Option<String>,
    /// Whether resolution failed because a plural message got no count.
    pub missing_count: bool,
    /// Shared error code on failure (`model_error`, ...).
    pub error_code: Option<String>,
    /// Human-readable failure naming `key`, `locale` and the variable.
    pub error: Option<String>,
}

/// Outcome of [`LocalizationService::import_batch_idempotent`]
/// (TASK-777 AC3): reimporting a batch whose merged content is
/// identical to the stored catalog changes nothing — no revision bump,
/// catalog content preserved byte-for-byte at the entry level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ImportOutcome {
    /// Entries touched by the merge (0 when nothing changed).
    pub touched: usize,
    /// Whether the catalog content actually changed.
    pub changed: bool,
    /// Catalog revision after the operation.
    pub revision: u64,
}

/// One HUD layout outcome in the window view, with its measurement
/// kind stated next to the numbers (TASK-777 AC1).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HudLayoutView {
    /// Number of laid-out lines.
    pub lines: usize,
    /// Widest laid-out line, in box units.
    pub max_line_width: f64,
    /// Height the text needs, in box units.
    pub needed_height: f64,
    /// Whether the layout overflows the box.
    pub overflow: bool,
    /// How the numbers were measured.
    pub measurement_kind: MeasurementKind,
}

impl From<&HudPreview> for HudLayoutView {
    fn from(preview: &HudPreview) -> Self {
        Self {
            lines: preview.lines,
            max_line_width: preview.max_line_width,
            needed_height: preview.needed_height,
            overflow: preview.overflow,
            measurement_kind: MeasurementKind::Estimate,
        }
    }
}

/// Pseudolocalized HUD preview for one locale in the window view.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PseudoPreviewView {
    /// Resolved (interpolated) real text.
    pub text: String,
    /// Pseudolocalized text.
    pub pseudo_text: String,
    /// Layout of the real text (estimate).
    pub normal: HudLayoutView,
    /// Layout of the pseudolocalized text (estimate).
    pub pseudo: HudLayoutView,
    /// Always [`MeasurementKind::Estimate`] from this service.
    pub measurement_kind: MeasurementKind,
}

impl From<&PseudoHudPreview> for PseudoPreviewView {
    fn from(preview: &PseudoHudPreview) -> Self {
        Self {
            text: preview.text.clone(),
            pseudo_text: preview.pseudo_text.clone(),
            normal: HudLayoutView::from(&preview.normal),
            pseudo: HudLayoutView::from(&preview.pseudo),
            measurement_kind: preview.measurement_kind,
        }
    }
}

/// One locale's pseudolocalized preview (or the key-naming failure).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LocalePseudoPreview {
    /// Locale the preview was requested for.
    pub locale: LocaleTag,
    /// Whether the preview resolved.
    pub ok: bool,
    /// The preview on success.
    pub preview: Option<PseudoPreviewView>,
    /// Placeholder with no supplied value, on that failure.
    pub missing_variable: Option<String>,
    /// Human-readable failure naming the key and locale.
    pub error: Option<String>,
}

/// One key row of the dedicated window's key tree (TASK-777 AC1):
/// the dotted key decomposed into tree segments, its usage context,
/// the raw message texts per locale, their placeholder sets and the
/// placeholder gaps that affect this key.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WindowKeyRow {
    /// Stable entry key.
    pub key: String,
    /// Key split on `.` — the tree path the window renders.
    pub tree_path: Vec<String>,
    /// Free-text usage context attached to the entry.
    pub usage: String,
    /// Locales that carry a translation for this key, sorted.
    pub locales_present: Vec<LocaleTag>,
    /// Raw message texts per locale (every form of a plural message).
    pub texts: BTreeMap<LocaleTag, Vec<String>>,
    /// Placeholder names per locale, sorted.
    pub placeholders: BTreeMap<LocaleTag, Vec<String>>,
    /// Placeholder gaps involving this key (missing translation /
    /// missing or extra variables), against the default locale.
    pub issues: Vec<PlaceholderIssue>,
}

/// The selected key in context: usage, side-by-side resolved values
/// per requested locale (with fallback provenance), placeholder gaps
/// and pseudolocalized HUD previews (TASK-777 AC1/AC2).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SelectedKeyView {
    /// Stable entry key.
    pub key: String,
    /// Free-text usage context attached to the entry.
    pub usage: String,
    /// Resolved value per requested locale, in request order.
    pub comparisons: Vec<LocaleComparison>,
    /// Placeholder gaps involving this key.
    pub issues: Vec<PlaceholderIssue>,
    /// Pseudolocalized HUD preview per requested locale.
    pub pseudo_previews: Vec<LocalePseudoPreview>,
}

/// Everything the dedicated localization window renders in one call
/// (TASK-777 AC1): catalog identity and revision, the searchable key
/// tree rows, and the selected key reviewed in context.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LocalizationWindowView {
    /// Catalog scope (`game` / `editor`).
    pub scope: Scope,
    /// Fallback locale of last resort.
    pub default_locale: LocaleTag,
    /// Monotonic catalog revision (the guard every write re-checks).
    pub revision: u64,
    /// Locales the window compares in parallel, in request order.
    pub locales: Vec<LocaleTag>,
    /// Every locale in use in the catalog, sorted.
    pub locales_in_use: Vec<LocaleTag>,
    /// Key rows matching the request's search query, sorted by key.
    pub keys: Vec<WindowKeyRow>,
    /// The selected key in context, when one exists.
    pub selected: Option<SelectedKeyView>,
}

/// Input for [`LocalizationService::window_view`].
#[derive(Debug, Clone, PartialEq)]
pub struct LocalizationWindowRequest {
    /// Case-insensitive substring over keys/texts; empty keeps all keys.
    pub query: String,
    /// Locales compared in parallel for the selected key.
    pub locales: Vec<LocaleTag>,
    /// Key selected in the tree, when any.
    pub selected_key: Option<String>,
    /// Count for plural messages.
    pub count: Option<u64>,
    /// Interpolation values for placeholders.
    pub params: BTreeMap<String, String>,
    /// Pseudolocalization options for the HUD preview.
    pub pseudo: PseudoOptions,
    /// Font size for the HUD layout estimate.
    pub font_size: f64,
    /// Line height for the HUD layout estimate.
    pub line_height: f64,
    /// HUD box the preview lays text into.
    pub hud_box: HudBox,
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
            measurement_kind: MeasurementKind::Estimate,
        })
    }

    /// Resolve `key` for one locale as a comparison outcome: a lost
    /// variable (or count) becomes a typed outcome naming the key, the
    /// requested locale and the missing variable instead of aborting
    /// the whole comparison (TASK-777 AC2/AC3).
    pub fn resolve_outcome(
        &self,
        key: &str,
        locale: &LocaleTag,
        count: Option<u64>,
        params: &BTreeMap<String, String>,
    ) -> LocaleComparison {
        let base = LocaleComparison {
            key: key.to_string(),
            locale: locale.clone(),
            ok: false,
            text: None,
            source: None,
            resolved_locale: None,
            plural_category: None,
            missing_variable: None,
            missing_count: false,
            error_code: None,
            error: None,
        };
        match self.resolve(key, locale, count, params) {
            Ok(resolved) => LocaleComparison {
                ok: true,
                text: Some(resolved.text),
                source: Some(resolved.source),
                resolved_locale: resolved.locale,
                plural_category: resolved.plural_category,
                ..base
            },
            Err(LocalizationServiceError::Model(
                LocalizationError::MissingInterpolationValue { name },
            )) => LocaleComparison {
                missing_variable: Some(name.clone()),
                error_code: Some(ErrorCode::ModelError.as_str().to_string()),
                error: Some(format!(
                    "key {key:?} locale {locale}: missing interpolation value for placeholder {{{name}}}"
                )),
                ..base
            },
            Err(LocalizationServiceError::Model(LocalizationError::MissingCount { .. })) => {
                LocaleComparison {
                    missing_count: true,
                    error_code: Some(ErrorCode::ModelError.as_str().to_string()),
                    error: Some(format!(
                        "key {key:?} locale {locale}: plural message requires a count"
                    )),
                    ..base
                }
            }
            Err(other) => LocaleComparison {
                error_code: Some(other.code().as_str().to_string()),
                error: Some(format!("key {key:?} locale {locale}: {}", other.message())),
                ..base
            },
        }
    }

    /// Compare the same key across several locales in parallel
    /// (TASK-777 AC2): values, fallback provenance and variables per
    /// locale, in request order, never aborting on one locale's gap.
    pub fn compare_locales(
        &self,
        key: &str,
        locales: &[LocaleTag],
        count: Option<u64>,
        params: &BTreeMap<String, String>,
    ) -> Vec<LocaleComparison> {
        locales
            .iter()
            .map(|locale| self.resolve_outcome(key, locale, count, params))
            .collect()
    }

    /// Merge a batch file under `expected_revision`, preserving the
    /// catalog untouched when the merged content is identical to what
    /// is already stored (TASK-777 AC3): an unchanged reimport reports
    /// `changed: false`, touches nothing and does not bump the
    /// revision. A stale `expected_revision` still refuses before any
    /// comparison — an obsolete revision never overwrites a
    /// translation, changed or not.
    pub fn import_batch_idempotent(
        &mut self,
        text: &str,
        format: LocalizationFormat,
        expected_revision: u64,
    ) -> Result<ImportOutcome, LocalizationServiceError> {
        let mut probe = self.catalog.clone();
        let touched = probe.import_batch(text, format, expected_revision)?;
        if probe.entries == self.catalog.entries {
            return Ok(ImportOutcome {
                touched: 0,
                changed: false,
                revision: self.catalog.revision,
            });
        }
        self.catalog = probe;
        Ok(ImportOutcome {
            touched,
            changed: true,
            revision: self.catalog.revision,
        })
    }

    /// Build everything the dedicated HUD localization window renders
    /// for one request (TASK-777 AC1): searchable key-tree rows with
    /// per-locale raw texts/placeholders/issues, plus the selected key
    /// resolved and pseudolocalized in context for every requested
    /// locale in parallel. Placeholder gaps are reported against the
    /// catalog's default locale.
    pub fn window_view(
        &self,
        request: &LocalizationWindowRequest,
    ) -> Result<LocalizationWindowView, LocalizationServiceError> {
        let report = self.placeholder_report(&self.catalog.default_locale.clone())?;
        let issues_for = |key: &str| -> Vec<PlaceholderIssue> {
            report
                .issues
                .iter()
                .filter(|issue| issue.key == key)
                .cloned()
                .collect()
        };
        let visible_keys: Vec<String> = if request.query.trim().is_empty() {
            self.catalog.entries.keys().cloned().collect()
        } else {
            self.search(&request.query)?
                .into_iter()
                .map(|hit| hit.key)
                .collect()
        };
        let mut keys = Vec::new();
        for key in &visible_keys {
            let Some(entry) = self.catalog.get_entry(key) else {
                continue;
            };
            let mut texts = BTreeMap::new();
            let mut placeholders = BTreeMap::new();
            for (locale, message) in &entry.translations {
                texts.insert(
                    locale.clone(),
                    message.texts().iter().map(|t| t.to_string()).collect(),
                );
                let names = message
                    .placeholder_set()
                    .map(|set| set.into_iter().collect())
                    .unwrap_or_default();
                placeholders.insert(locale.clone(), names);
            }
            keys.push(WindowKeyRow {
                key: entry.key.clone(),
                tree_path: entry.key.split('.').map(|s| s.to_string()).collect(),
                usage: entry.context.usage.clone(),
                locales_present: entry.translations.keys().cloned().collect(),
                texts,
                placeholders,
                issues: issues_for(&entry.key),
            });
        }
        let selected = match &request.selected_key {
            Some(key) => self.catalog.get_entry(key).map(|entry| {
                let comparisons =
                    self.compare_locales(key, &request.locales, request.count, &request.params);
                let pseudo_previews = request
                    .locales
                    .iter()
                    .map(|locale| {
                        match self.preview_pseudo_hud(
                            key,
                            locale,
                            request.count,
                            &request.params,
                            &request.pseudo,
                            request.font_size,
                            request.line_height,
                            &request.hud_box,
                        ) {
                            Ok(preview) => LocalePseudoPreview {
                                locale: locale.clone(),
                                ok: true,
                                preview: Some(PseudoPreviewView::from(&preview)),
                                missing_variable: None,
                                error: None,
                            },
                            Err(_) => {
                                let outcome = self.resolve_outcome(
                                    key,
                                    locale,
                                    request.count,
                                    &request.params,
                                );
                                LocalePseudoPreview {
                                    locale: locale.clone(),
                                    ok: false,
                                    preview: None,
                                    missing_variable: outcome.missing_variable,
                                    error: outcome.error,
                                }
                            }
                        }
                    })
                    .collect();
                SelectedKeyView {
                    key: entry.key.clone(),
                    usage: entry.context.usage.clone(),
                    comparisons,
                    issues: issues_for(key),
                    pseudo_previews,
                }
            }),
            None => None,
        };
        Ok(LocalizationWindowView {
            scope: self.catalog.scope,
            default_locale: self.catalog.default_locale.clone(),
            revision: self.catalog.revision,
            locales: request.locales.clone(),
            locales_in_use: self.catalog.locales_in_use().into_iter().collect(),
            keys,
            selected,
        })
    }

    /// Deterministic HUD review seed for the dedicated window
    /// (TASK-777): a game-scope catalog (default `en`, plus `es`)
    /// whose keys are reviewed in their HUD screens. `hud.lives`
    /// deliberately carries an `es` translation missing `{lives}` so
    /// the window's lost-variable signal (key + locale + name) is
    /// visible on the seeded catalog itself.
    pub fn hud_review_seed() -> Self {
        Self::new(hud_review_catalog())
    }
}

/// The seeded catalog behind [`LocalizationService::hud_review_seed`].
pub fn hud_review_catalog() -> LocalizationCatalog {
    fn tag(s: &str) -> LocaleTag {
        LocaleTag::parse(s).expect("seed locale tag is valid")
    }
    fn entry(key: &str, usage: &str, translations: Vec<(&str, Message)>) -> LocalizationEntry {
        let mut e = LocalizationEntry::new(key);
        e.context.usage = usage.to_string();
        for (locale, message) in translations {
            e.translations.insert(tag(locale), message);
        }
        e
    }
    let mut catalog = LocalizationCatalog::new(Scope::Game, tag("en"));
    let entries = vec![
        entry(
            "hud.score",
            "HUD score screen: top-centre score label",
            vec![
                ("en", Message::Simple("Score {score}".into())),
                ("es", Message::Simple("Puntuación {score}".into())),
            ],
        ),
        entry(
            "hud.items",
            "HUD inventory screen: item counter",
            vec![
                (
                    "en",
                    Message::Plural {
                        forms: BTreeMap::from([
                            (PluralCategory::One, "You have {count} item".into()),
                            (PluralCategory::Other, "You have {count} items".into()),
                        ]),
                    },
                ),
                ("es", Message::Simple("Tienes {count} objetos".into())),
            ],
        ),
        entry(
            "hud.lives",
            "HUD lives screen: remaining lives counter",
            vec![
                ("en", Message::Simple("Lives: {lives}".into())),
                // Deliberate gap ({lives} lost in es): the review window
                // must point at this key instead of hiding the break.
                ("es", Message::Simple("Vidas".into())),
            ],
        ),
        entry(
            "hud.welcome",
            "HUD welcome screen: greeting banner",
            vec![
                ("en", Message::Simple("Welcome, {player}!".into())),
                ("es", Message::Simple("¡Hola, {player}!".into())),
            ],
        ),
    ];
    for e in entries {
        let revision = catalog.revision;
        catalog
            .upsert_entry(revision, e)
            .expect("seed entry is valid");
    }
    catalog
}
