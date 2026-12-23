//! Localization Studio model (TASK-227, C21): catalogs, locales, scopes,
//! placeholders, plurals, fallback resolution, placeholder-gap reports,
//! batch exchange (JSON/YAML/PO/XLIFF), deterministic pseudolocalization
//! and a declared-heuristic HUD overflow preview.
//!
//! Independent functional reimplementation inspired by BabelEdit-style
//! tooling. No Bevy, no runtime, no tracker of its own: catalog edits use
//! the same optimistic-concurrency pattern as the rest of `editor-model`
//! (a monotonically increasing `revision` plus `expected_revision` guards
//! on every mutation), and identities reuse [`crate::StableId`] where an
//! entry references a document entity.
//!
//! # Declared subsets (the contract, not an approximation of it)
//!
//! - **Locales**: minimal BCP-47 shape `language[-Script][-region]` where
//!   `language` is 2-3 ASCII letters, `Script` is exactly 4 ASCII letters
//!   and `region` is 2 ASCII letters or 3 digits. Separators are `-` only.
//!   Tags are normalized on parse (language lowercased, script titlecased,
//!   region uppercased); anything else is a typed error.
//! - **Scopes**: every catalog belongs to exactly one [`Scope`] (`editor`
//!   or `game`). Resolution, search and batch import refuse a mismatched
//!   scope; there is no cross-scope fallback, by construction.
//! - **Placeholders**: `{name}` with `name` matching
//!   `[A-Za-z_][A-Za-z0-9_]*`; `{{` and `}}` are literal-brace escapes.
//!   Unclosed braces, stray `}` characters, empty names, names with
//!   invalid characters and *duplicated* names inside one message text
//!   are all errors, detected when a message is saved (never lazily at
//!   render time). A placeholder missing from the interpolation values
//!   at resolve time is a typed error ([`LocalizationError::MissingInterpolationValue`]),
//!   never a silent blank. Extra values are ignored.
//! - **Plurals**: integer counts only (`u64`), CLDR-style category
//!   selection for a declared language subset: Arabic (`zero`/`one`/
//!   `two`/`few`/`many`/`other`), Russian-family and Polish integer rules
//!   (`one`/`few`/`many`/`other`), Czech/Slovak (`one`/`few`/`other`),
//!   French (`one` for 0 and 1), no-plural languages (`other` always:
//!   Japanese, Chinese, Korean, Vietnamese, Thai, Indonesian, Malay) and
//!   the default rule (`one` iff count == 1, else `other`) for every
//!   other language. A plural message must carry an `other` form; if the
//!   selected category is absent at resolve time, `other` is used.
//! - **Fallback chain**: exact locale -> base language -> the scope's
//!   default locale (exact, then its base) -> the key itself, reported
//!   with [`FallbackSource::Key`] so a miss is never indistinguishable
//!   from a hit.
//! - **Review workflow**: `Draft -> Reviewed -> Approved`, plus
//!   `Reviewed -> Draft` and `Approved -> Draft` (reopen). Every other
//!   transition (including same-state and `Draft -> Approved`) is a
//!   typed error. Review state is tracked per entry and locale, defaulting
//!   to `Draft`.
//! - **Formats**: JSON is the native full-catalog serialization. YAML,
//!   PO and XLIFF are hand-written minimal parsers/writers for declared
//!   subsets (no new crates). YAML carries the full catalog. PO and
//!   XLIFF are per-locale batch formats: one file holds one locale slice,
//!   with `scope`/`default-locale`/`locale` in the header; plural forms
//!   are separate units whose id is `key#category`, the source side of
//!   each unit carries the entry key verbatim (PO `msgid`, XLIFF
//!   `<source>`), context usage and entity references travel in PO `#.`
//!   comments / XLIFF notes, and review state travels in `#. review:`
//!   comments / `trans-unit` attributes. Roundtrip equality is claimed per subset: full catalog
//!   for JSON/YAML, locale slice (revision reset to 0) for PO/XLIFF.
//! - **Pseudolocalization**: fully deterministic (no RNG, no seed):
//!   ASCII vowels are accented, each word grows by a declared percentage
//!   of accented filler, placeholders pass through untouched, and the
//!   result is wrapped in `[[...]]`. Same input, same output, always.
//! - **Text measurement**: a *declared heuristic*, not real shaping:
//!   per-character width units (narrow / default / wide / CJK) times a
//!   constant em factor. It exists to catch gross HUD overflow early;
//!   it must never be presented as font-accurate measurement.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::ids::StableId;

/// Current version of the localization catalog semantics.
pub const LOCALIZATION_FORMAT_VERSION: u32 = 1;

/// Errors produced by the localization model and its format parsers.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum LocalizationError {
    /// A locale tag did not match the declared BCP-47 subset.
    #[error("invalid locale tag {input:?}: {reason}")]
    InvalidLocale {
        /// The offending input.
        input: String,
        /// Why it was rejected.
        reason: String,
    },
    /// An entry key violated the key grammar.
    #[error("invalid entry key {0:?}: keys are 1..=128 chars of [A-Za-z0-9_.:-]")]
    InvalidKey(String),
    /// A message text broke the placeholder syntax.
    #[error("invalid placeholder syntax: {reason}")]
    InvalidPlaceholder {
        /// Why the text was rejected.
        reason: String,
    },
    /// The same placeholder name appeared twice in one message text.
    #[error("duplicate placeholder {{{name}}} in one message")]
    DuplicatePlaceholder {
        /// The duplicated placeholder name.
        name: String,
    },
    /// A plural message without the mandatory `other` form was saved.
    #[error("plural message for key {key:?} has no 'other' form")]
    MissingPluralOther {
        /// Entry key whose plural message is incomplete.
        key: String,
    },
    /// Optimistic-concurrency guard tripped on a catalog mutation.
    #[error("revision conflict: expected {expected}, actual {actual}")]
    RevisionConflict {
        /// Revision the caller expected.
        expected: u64,
        /// Revision currently stored.
        actual: u64,
    },
    /// An operation targeted a catalog of the wrong scope.
    #[error("scope mismatch: catalog is {actual}, operation requires {expected}")]
    ScopeMismatch {
        /// Scope the operation requires.
        expected: Scope,
        /// Scope the catalog actually has.
        actual: Scope,
    },
    /// No entry exists for the requested key.
    #[error("localization entry not found: {key:?}")]
    EntryNotFound {
        /// The missing key.
        key: String,
    },
    /// A review transition outside the declared workflow was attempted.
    #[error("invalid review transition: {from} -> {to}")]
    InvalidReviewTransition {
        /// Current review status.
        from: ReviewStatus,
        /// Requested review status.
        to: ReviewStatus,
    },
    /// Interpolation was called without a value for a placeholder.
    #[error("missing interpolation value for placeholder {{{name}}}")]
    MissingInterpolationValue {
        /// The placeholder with no supplied value.
        name: String,
    },
    /// A plural message was resolved without a count.
    #[error("plural message for key {key:?} requires a count")]
    MissingCount {
        /// Entry key of the plural message.
        key: String,
    },
    /// Neither the selected plural category nor `other` exists.
    #[error("plural message has no form for category {category} (nor 'other')")]
    MissingPluralForm {
        /// The selected CLDR category.
        category: PluralCategory,
    },
    /// Input text did not parse as the declared subset of a format.
    #[error("malformed {format} input: {reason}")]
    MalformedFormat {
        /// Format name (`json`, `yaml`, `po`, `xliff`).
        format: String,
        /// Why the input was rejected.
        reason: String,
    },
}

// ---------------------------------------------------------------------------
// LocaleTag
// ---------------------------------------------------------------------------

/// A validated, normalized BCP-47-subset locale tag:
/// `language[-Script][-region]`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LocaleTag {
    language: String,
    script: Option<String>,
    region: Option<String>,
}

impl LocaleTag {
    /// Parse and normalize a locale tag. See the module docs for the
    /// declared subset; anything outside it is a typed error.
    pub fn parse(input: &str) -> Result<Self, LocalizationError> {
        let err = |reason: &str| LocalizationError::InvalidLocale {
            input: input.to_string(),
            reason: reason.to_string(),
        };
        if input.is_empty() {
            return Err(err("empty tag"));
        }
        let parts: Vec<&str> = input.split('-').collect();
        if parts.len() > 3 {
            return Err(err("at most language, script and region subtags"));
        }
        let language_raw = parts[0];
        if language_raw.len() < 2
            || language_raw.len() > 3
            || !language_raw.bytes().all(|b| b.is_ascii_alphabetic())
        {
            return Err(err("language subtag must be 2-3 ASCII letters"));
        }
        let language = language_raw.to_ascii_lowercase();
        let mut script: Option<String> = None;
        let mut region: Option<String> = None;
        for part in &parts[1..] {
            if part.len() == 4
                && part.bytes().all(|b| b.is_ascii_alphabetic())
                && script.is_none()
                && region.is_none()
            {
                let mut s = part.to_ascii_lowercase();
                s.replace_range(0..1, &part[0..1].to_ascii_uppercase());
                script = Some(s);
            } else if (part.len() == 2 && part.bytes().all(|b| b.is_ascii_alphabetic()))
                || (part.len() == 3 && part.bytes().all(|b| b.is_ascii_digit()))
            {
                if region.is_some() {
                    return Err(err("duplicate region subtag"));
                }
                region = Some(part.to_ascii_uppercase());
            } else {
                return Err(err(
                    "subtag must be a 4-letter script, a 2-letter or 3-digit region",
                ));
            }
        }
        Ok(Self {
            language,
            script,
            region,
        })
    }

    /// The language subtag (always present, lowercase).
    pub fn language(&self) -> &str {
        &self.language
    }

    /// The script subtag, if present (titlecased).
    pub fn script(&self) -> Option<&str> {
        self.script.as_deref()
    }

    /// The region subtag, if present (uppercased).
    pub fn region(&self) -> Option<&str> {
        self.region.as_deref()
    }

    /// The base-language tag (language subtag only).
    pub fn base(&self) -> Self {
        Self {
            language: self.language.clone(),
            script: None,
            region: None,
        }
    }

    /// Whether this tag is a bare base language (no script/region).
    pub fn is_base(&self) -> bool {
        self.script.is_none() && self.region.is_none()
    }
}

impl fmt::Display for LocaleTag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.language)?;
        if let Some(script) = &self.script {
            write!(f, "-{script}")?;
        }
        if let Some(region) = &self.region {
            write!(f, "-{region}")?;
        }
        Ok(())
    }
}

impl Serialize for LocaleTag {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for LocaleTag {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        LocaleTag::parse(&raw).map_err(serde::de::Error::custom)
    }
}

impl std::str::FromStr for LocaleTag {
    type Err = LocalizationError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        LocaleTag::parse(s)
    }
}

// ---------------------------------------------------------------------------
// Scope, review status, plural categories
// ---------------------------------------------------------------------------

/// Which product surface a catalog serves. Editor-language and game
/// language catalogs are separate worlds: no resolution ever crosses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Strings shown in the editor UI itself.
    Editor,
    /// Strings shipped inside the game being authored.
    Game,
}

impl Scope {
    /// Stable string form (`editor` / `game`).
    pub fn as_str(&self) -> &'static str {
        match self {
            Scope::Editor => "editor",
            Scope::Game => "game",
        }
    }

    /// Parse the stable string form.
    pub fn parse(s: &str) -> Result<Self, LocalizationError> {
        match s {
            "editor" => Ok(Scope::Editor),
            "game" => Ok(Scope::Game),
            other => Err(LocalizationError::MalformedFormat {
                format: "scope".to_string(),
                reason: format!("unknown scope {other:?}"),
            }),
        }
    }
}

impl fmt::Display for Scope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Review state of one entry in one locale.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum ReviewStatus {
    /// Fresh or reopened translation, not yet checked.
    #[default]
    Draft,
    /// Checked by a reviewer, not yet final.
    Reviewed,
    /// Final, accepted translation.
    Approved,
}

impl ReviewStatus {
    /// Stable string form (`draft` / `reviewed` / `approved`).
    pub fn as_str(&self) -> &'static str {
        match self {
            ReviewStatus::Draft => "draft",
            ReviewStatus::Reviewed => "reviewed",
            ReviewStatus::Approved => "approved",
        }
    }

    /// Parse the stable string form.
    pub fn parse(s: &str) -> Result<Self, LocalizationError> {
        match s {
            "draft" => Ok(ReviewStatus::Draft),
            "reviewed" => Ok(ReviewStatus::Reviewed),
            "approved" => Ok(ReviewStatus::Approved),
            other => Err(LocalizationError::MalformedFormat {
                format: "review".to_string(),
                reason: format!("unknown review status {other:?}"),
            }),
        }
    }

    /// The declared workflow: `Draft -> Reviewed -> Approved`, plus
    /// `Reviewed -> Draft` and `Approved -> Draft` (reopen).
    pub fn can_transition_to(&self, to: ReviewStatus) -> bool {
        use ReviewStatus::*;
        matches!(
            (self, to),
            (Draft, Reviewed) | (Reviewed, Approved) | (Reviewed, Draft) | (Approved, Draft)
        )
    }
}

impl fmt::Display for ReviewStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// CLDR plural category. Declaration order doubles as the canonical
/// `BTreeMap` ordering and the PO/XLIFF unit ordering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluralCategory {
    /// Category `zero` (e.g. Arabic 0).
    Zero,
    /// Category `one` (e.g. 1 in English).
    One,
    /// Category `two` (e.g. Arabic 2).
    Two,
    /// Category `few` (e.g. 2-4 in Russian).
    Few,
    /// Category `many` (e.g. 5-21 in Russian, 11-99 mod 100 in Arabic).
    Many,
    /// Category `other` (mandatory fallback form).
    Other,
}

impl PluralCategory {
    /// All categories in canonical order.
    pub const ALL: [PluralCategory; 6] = [
        PluralCategory::Zero,
        PluralCategory::One,
        PluralCategory::Two,
        PluralCategory::Few,
        PluralCategory::Many,
        PluralCategory::Other,
    ];

    /// Stable string form (`zero`, `one`, `two`, `few`, `many`, `other`).
    pub fn as_str(&self) -> &'static str {
        match self {
            PluralCategory::Zero => "zero",
            PluralCategory::One => "one",
            PluralCategory::Two => "two",
            PluralCategory::Few => "few",
            PluralCategory::Many => "many",
            PluralCategory::Other => "other",
        }
    }

    /// Parse the stable string form. Returns `None` for unknown values.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "zero" => Some(PluralCategory::Zero),
            "one" => Some(PluralCategory::One),
            "two" => Some(PluralCategory::Two),
            "few" => Some(PluralCategory::Few),
            "many" => Some(PluralCategory::Many),
            "other" => Some(PluralCategory::Other),
            _ => None,
        }
    }
}

impl fmt::Display for PluralCategory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Select the CLDR plural category for an integer `count` in the given
/// language, per the declared subset in the module docs. Unknown
/// languages use the default rule (`one` iff count == 1).
pub fn plural_category(language: &str, count: u64) -> PluralCategory {
    use PluralCategory::*;
    let lang = language.to_ascii_lowercase();
    match lang.as_str() {
        // No plural distinction.
        "ja" | "zh" | "ko" | "vi" | "th" | "id" | "ms" => Other,
        // French: 0 and 1 are `one`.
        "fr" => {
            if count <= 1 {
                One
            } else {
                Other
            }
        }
        // Arabic: full six-category integer rule.
        "ar" => {
            if count == 0 {
                Zero
            } else if count == 1 {
                One
            } else if count == 2 {
                Two
            } else {
                let rem100 = count % 100;
                if (3..=10).contains(&rem100) {
                    Few
                } else if (11..=99).contains(&rem100) {
                    Many
                } else {
                    Other
                }
            }
        }
        // Polish integer rule.
        "pl" => {
            if count == 1 {
                One
            } else {
                let rem10 = count % 10;
                let rem100 = count % 100;
                if (2..=4).contains(&rem10) && !(12..=14).contains(&rem100) {
                    Few
                } else if count != 1
                    && ((0..=1).contains(&rem10)
                        || (5..=9).contains(&rem10)
                        || (12..=14).contains(&rem100))
                {
                    Many
                } else {
                    Other
                }
            }
        }
        // Russian-family integer rule.
        "ru" | "uk" | "be" | "sr" | "hr" | "bs" => {
            let rem10 = count % 10;
            let rem100 = count % 100;
            if rem10 == 1 && rem100 != 11 {
                One
            } else if (2..=4).contains(&rem10) && !(12..=14).contains(&rem100) {
                Few
            } else if rem10 == 0 || (5..=9).contains(&rem10) || (11..=14).contains(&rem100) {
                Many
            } else {
                Other
            }
        }
        // Czech/Slovak integer rule (simplified to integers).
        "cs" | "sk" => {
            if count == 1 {
                One
            } else if (2..=4).contains(&count) {
                Few
            } else {
                Other
            }
        }
        // Default rule (English-style).
        _ => {
            if count == 1 {
                One
            } else {
                Other
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Placeholders
// ---------------------------------------------------------------------------

/// One token of a message text after placeholder scanning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Segment {
    /// Literal text (escapes already resolved).
    Literal(String),
    /// A `{name}` placeholder.
    Placeholder(String),
}

fn placeholder_err(reason: impl Into<String>) -> LocalizationError {
    LocalizationError::InvalidPlaceholder {
        reason: reason.into(),
    }
}

fn is_valid_placeholder_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Tokenize a message text per the declared placeholder syntax:
/// `{name}` placeholders, `{{`/`}}` literal-brace escapes. Unclosed
/// braces, stray `}`, empty or malformed names and duplicated names
/// are typed errors.
pub fn tokenize_message(text: &str) -> Result<Vec<Segment>, LocalizationError> {
    let bytes = text.as_bytes();
    let mut segments: Vec<Segment> = Vec::new();
    let mut literal = String::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                    literal.push('{');
                    i += 2;
                } else {
                    match text[i + 1..].find('}') {
                        None => return Err(placeholder_err("unclosed '{'")),
                        Some(rel) => {
                            let name = &text[i + 1..i + 1 + rel];
                            if name.is_empty() {
                                return Err(placeholder_err("empty placeholder name"));
                            }
                            if !is_valid_placeholder_name(name) {
                                return Err(placeholder_err(format!(
                                    "placeholder name {name:?} must match [A-Za-z_][A-Za-z0-9_]*"
                                )));
                            }
                            if !seen.insert(name.to_string()) {
                                return Err(LocalizationError::DuplicatePlaceholder {
                                    name: name.to_string(),
                                });
                            }
                            if !literal.is_empty() {
                                segments.push(Segment::Literal(std::mem::take(&mut literal)));
                            }
                            segments.push(Segment::Placeholder(name.to_string()));
                            i += rel + 2;
                        }
                    }
                }
            }
            b'}' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'}' {
                    literal.push('}');
                    i += 2;
                } else {
                    return Err(placeholder_err(
                        "stray '}' (escape a literal brace as '}}')",
                    ));
                }
            }
            _ => {
                // Advance one UTF-8 char.
                let ch_len = text[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
                literal.push_str(&text[i..i + ch_len]);
                i += ch_len;
            }
        }
    }
    if !literal.is_empty() {
        segments.push(Segment::Literal(literal));
    }
    Ok(segments)
}

/// Placeholder names used by a message text, in order of first appearance.
/// Errors exactly like [`tokenize_message`].
pub fn extract_placeholders(text: &str) -> Result<Vec<String>, LocalizationError> {
    let mut names = Vec::new();
    for seg in tokenize_message(text)? {
        if let Segment::Placeholder(name) = seg {
            names.push(name);
        }
    }
    Ok(names)
}

/// Validate one message text against the placeholder syntax.
pub fn validate_message_text(text: &str) -> Result<(), LocalizationError> {
    tokenize_message(text).map(|_| ())
}

/// Interpolate a message text with `params`. A placeholder with no
/// supplied value is a typed error; extra values are ignored.
pub fn interpolate(
    text: &str,
    params: &BTreeMap<String, String>,
) -> Result<String, LocalizationError> {
    let mut out = String::new();
    for seg in tokenize_message(text)? {
        match seg {
            Segment::Literal(lit) => out.push_str(&lit),
            Segment::Placeholder(name) => match params.get(&name) {
                Some(value) => out.push_str(value),
                None => return Err(LocalizationError::MissingInterpolationValue { name }),
            },
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Message, entry, catalog
// ---------------------------------------------------------------------------

/// One localized message: either a single text or a set of plural forms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    /// Single text, used for every count.
    Simple(
        /// The message text (may contain `{placeholders}`).
        String,
    ),
    /// Plural forms keyed by CLDR category; `other` is mandatory.
    Plural {
        /// Form per category.
        forms: BTreeMap<PluralCategory, String>,
    },
}

// Manual serde via a struct-variant repr: serde cannot serialize an
// internally-tagged newtype variant wrapping a String (`Simple`), so the
// wire shape is `{"kind":"simple","text":..}` / `{"kind":"plural","forms":..}`.
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum MessageRepr {
    Simple {
        text: String,
    },
    Plural {
        forms: BTreeMap<PluralCategory, String>,
    },
}

impl Serialize for Message {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Message::Simple(text) => {
                MessageRepr::Simple { text: text.clone() }.serialize(serializer)
            }
            Message::Plural { forms } => MessageRepr::Plural {
                forms: forms.clone(),
            }
            .serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Message {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match MessageRepr::deserialize(deserializer)? {
            MessageRepr::Simple { text } => Ok(Message::Simple(text)),
            MessageRepr::Plural { forms } => Ok(Message::Plural { forms }),
        }
    }
}

impl Message {
    /// Every text in this message (one for `Simple`, all forms for `Plural`).
    pub fn texts(&self) -> Vec<&str> {
        match self {
            Message::Simple(text) => vec![text.as_str()],
            Message::Plural { forms } => forms.values().map(|s| s.as_str()).collect(),
        }
    }

    /// Union of placeholder names across every text, sorted.
    pub fn placeholder_set(&self) -> Result<BTreeSet<String>, LocalizationError> {
        let mut set = BTreeSet::new();
        for text in self.texts() {
            for name in extract_placeholders(text)? {
                set.insert(name);
            }
        }
        Ok(set)
    }

    fn validate(&self, key: &str) -> Result<(), LocalizationError> {
        for text in self.texts() {
            validate_message_text(text)?;
        }
        if let Message::Plural { forms } = self {
            if !forms.contains_key(&PluralCategory::Other) {
                return Err(LocalizationError::MissingPluralOther {
                    key: key.to_string(),
                });
            }
        }
        Ok(())
    }
}

/// Usage context attached to an entry: free text plus an optional
/// reference to a document entity (by [`StableId`], never a copy of it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct EntryContext {
    /// Free-text description of where/how the string is used.
    #[serde(default)]
    pub usage: String,
    /// Optional stable reference to the document entity using the string.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity: Option<StableId>,
}

/// One catalog entry: a stable key, its context, one message per locale
/// and a review status per locale.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalizationEntry {
    /// Stable message key (see [`validate_entry_key`]).
    pub key: String,
    /// Where the string is used.
    #[serde(default)]
    pub context: EntryContext,
    /// Message per locale.
    #[serde(default)]
    pub translations: BTreeMap<LocaleTag, Message>,
    /// Review status per locale; absent means `Draft`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub review: BTreeMap<LocaleTag, ReviewStatus>,
}

impl LocalizationEntry {
    /// Create an empty entry (no translations yet) for `key`.
    pub fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            context: EntryContext::default(),
            translations: BTreeMap::new(),
            review: BTreeMap::new(),
        }
    }

    /// Review status for `locale` (`Draft` when untracked).
    pub fn review_status(&self, locale: &LocaleTag) -> ReviewStatus {
        self.review.get(locale).copied().unwrap_or_default()
    }

    fn validate(&self) -> Result<(), LocalizationError> {
        validate_entry_key(&self.key)?;
        for message in self.translations.values() {
            message.validate(&self.key)?;
        }
        Ok(())
    }
}

/// Entry key grammar: 1..=128 chars from `[A-Za-z0-9_.\-:]`. `#` is
/// deliberately excluded: PO/XLIFF plural units encode `key#category`.
pub fn validate_entry_key(key: &str) -> Result<(), LocalizationError> {
    let ok = !key.is_empty()
        && key.chars().count() <= 128
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-' | ':'));
    if ok {
        Ok(())
    } else {
        Err(LocalizationError::InvalidKey(key.to_string()))
    }
}

/// How a resolved message was found, so a fallback is never
/// indistinguishable from a real hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FallbackSource {
    /// The exact requested locale had a translation.
    Exact,
    /// The request fell back to the base language (e.g. `es-MX` -> `es`).
    BaseLanguage,
    /// The request fell back to the scope's default locale.
    DefaultLocale,
    /// Nothing matched; the key itself is the text.
    Key,
}

/// The outcome of resolving one key for one locale.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedMessage {
    /// Interpolated message text (or the key itself on a total miss).
    pub text: String,
    /// Where the text came from.
    pub source: FallbackSource,
    /// Locale that actually supplied the message (`None` on a key miss).
    pub locale: Option<LocaleTag>,
    /// Plural category selected, when the message is plural.
    pub plural_category: Option<PluralCategory>,
}

/// A localization catalog: all entries of one [`Scope`], with its own
/// default locale and an optimistic-concurrency `revision`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalizationCatalog {
    /// Catalog semantics version ([`LOCALIZATION_FORMAT_VERSION`]).
    #[serde(default = "default_format_version")]
    pub format_version: u32,
    /// The only scope this catalog serves.
    pub scope: Scope,
    /// Fallback locale of last resort (before the key itself).
    pub default_locale: LocaleTag,
    /// Monotonic mutation counter; starts at 0, +1 per accepted mutation.
    #[serde(default)]
    pub revision: u64,
    /// Entries by stable key (sorted, therefore deterministic).
    #[serde(default)]
    pub entries: BTreeMap<String, LocalizationEntry>,
}

fn default_format_version() -> u32 {
    LOCALIZATION_FORMAT_VERSION
}

impl LocalizationCatalog {
    /// An empty catalog for `scope` with `default_locale`.
    pub fn new(scope: Scope, default_locale: LocaleTag) -> Self {
        Self {
            format_version: LOCALIZATION_FORMAT_VERSION,
            scope,
            default_locale,
            revision: 0,
            entries: BTreeMap::new(),
        }
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the catalog has no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Look up one entry by key.
    pub fn get_entry(&self, key: &str) -> Option<&LocalizationEntry> {
        self.entries.get(key)
    }

    fn check_revision(&self, expected_revision: u64) -> Result<(), LocalizationError> {
        if expected_revision == self.revision {
            Ok(())
        } else {
            Err(LocalizationError::RevisionConflict {
                expected: expected_revision,
                actual: self.revision,
            })
        }
    }

    fn check_scope(&self, scope: Scope) -> Result<(), LocalizationError> {
        if scope == self.scope {
            Ok(())
        } else {
            Err(LocalizationError::ScopeMismatch {
                expected: scope,
                actual: self.scope,
            })
        }
    }

    /// Validate every entry (keys, placeholder syntax, plural `other`).
    pub fn validate(&self) -> Result<(), LocalizationError> {
        for entry in self.entries.values() {
            entry.validate()?;
        }
        // Map key must equal entry key.
        for (map_key, entry) in &self.entries {
            if map_key != &entry.key {
                return Err(LocalizationError::InvalidKey(format!(
                    "map key {map_key:?} != entry key {:?}",
                    entry.key
                )));
            }
        }
        Ok(())
    }

    /// Insert or replace one entry, guarded by `expected_revision`.
    /// The entry is validated (key grammar, placeholder syntax, plural
    /// `other` form) before anything is stored.
    pub fn upsert_entry(
        &mut self,
        expected_revision: u64,
        entry: LocalizationEntry,
    ) -> Result<u64, LocalizationError> {
        self.check_revision(expected_revision)?;
        entry.validate()?;
        let key = entry.key.clone();
        self.entries.insert(key, entry);
        self.revision += 1;
        Ok(self.revision)
    }

    /// Remove one entry, guarded by `expected_revision`.
    pub fn remove_entry(
        &mut self,
        expected_revision: u64,
        key: &str,
    ) -> Result<LocalizationEntry, LocalizationError> {
        self.check_revision(expected_revision)?;
        let removed = self
            .entries
            .remove(key)
            .ok_or_else(|| LocalizationError::EntryNotFound {
                key: key.to_string(),
            })?;
        self.revision += 1;
        Ok(removed)
    }

    /// Set (or replace) the translation of an existing entry for one
    /// locale, guarded by `expected_revision`. The message is validated
    /// before it is stored.
    pub fn set_translation(
        &mut self,
        expected_revision: u64,
        key: &str,
        locale: LocaleTag,
        message: Message,
    ) -> Result<u64, LocalizationError> {
        self.check_revision(expected_revision)?;
        message.validate(key)?;
        let entry = self
            .entries
            .get_mut(key)
            .ok_or_else(|| LocalizationError::EntryNotFound {
                key: key.to_string(),
            })?;
        entry.translations.insert(locale, message);
        self.revision += 1;
        Ok(self.revision)
    }

    /// Move one entry/locale through the review workflow, guarded by
    /// `expected_revision`. Invalid transitions are typed errors and
    /// change nothing.
    pub fn set_review_status(
        &mut self,
        expected_revision: u64,
        key: &str,
        locale: &LocaleTag,
        to: ReviewStatus,
    ) -> Result<u64, LocalizationError> {
        self.check_revision(expected_revision)?;
        let entry = self
            .entries
            .get_mut(key)
            .ok_or_else(|| LocalizationError::EntryNotFound {
                key: key.to_string(),
            })?;
        let from = entry.review_status(locale);
        if !from.can_transition_to(to) {
            return Err(LocalizationError::InvalidReviewTransition { from, to });
        }
        entry.review.insert(locale.clone(), to);
        self.revision += 1;
        Ok(self.revision)
    }

    /// Resolve `key` for `locale` within `scope` (which must equal this
    /// catalog's scope — cross-scope reads are refused, never leaked).
    ///
    /// Chain: exact locale -> base language -> default locale (exact,
    /// then its base) -> the key itself marked [`FallbackSource::Key`].
    /// Plural messages select their form with `count` (required then);
    /// `{placeholders}` interpolate from `params` (missing names are a
    /// typed error; on a key miss no interpolation happens).
    pub fn resolve(
        &self,
        scope: Scope,
        key: &str,
        locale: &LocaleTag,
        count: Option<u64>,
        params: &BTreeMap<String, String>,
    ) -> Result<ResolvedMessage, LocalizationError> {
        self.check_scope(scope)?;
        let Some(entry) = self.entries.get(key) else {
            return Ok(ResolvedMessage {
                text: key.to_string(),
                source: FallbackSource::Key,
                locale: None,
                plural_category: None,
            });
        };
        let mut candidates: Vec<(LocaleTag, FallbackSource)> =
            vec![(locale.clone(), FallbackSource::Exact)];
        if !locale.is_base() {
            candidates.push((locale.base(), FallbackSource::BaseLanguage));
        }
        candidates.push((self.default_locale.clone(), FallbackSource::DefaultLocale));
        if !self.default_locale.is_base() {
            candidates.push((self.default_locale.base(), FallbackSource::DefaultLocale));
        }
        for (candidate, source) in candidates {
            if let Some(message) = entry.translations.get(&candidate) {
                let (raw, category) = match message {
                    Message::Simple(text) => (text.clone(), None),
                    Message::Plural { forms } => {
                        let count = count.ok_or_else(|| LocalizationError::MissingCount {
                            key: key.to_string(),
                        })?;
                        let cat = plural_category(candidate.language(), count);
                        let text = forms
                            .get(&cat)
                            .or_else(|| forms.get(&PluralCategory::Other));
                        match text {
                            Some(text) => (text.clone(), Some(cat)),
                            None => {
                                return Err(LocalizationError::MissingPluralForm { category: cat });
                            }
                        }
                    }
                };
                let text = interpolate(&raw, params)?;
                return Ok(ResolvedMessage {
                    text,
                    source,
                    locale: Some(candidate),
                    plural_category: category,
                });
            }
        }
        Ok(ResolvedMessage {
            text: key.to_string(),
            source: FallbackSource::Key,
            locale: None,
            plural_category: None,
        })
    }

    /// Every locale used anywhere in this catalog, plus the default
    /// locale, sorted deterministically.
    pub fn locales_in_use(&self) -> BTreeSet<LocaleTag> {
        let mut set = BTreeSet::new();
        set.insert(self.default_locale.clone());
        for entry in self.entries.values() {
            set.extend(entry.translations.keys().cloned());
            set.extend(entry.review.keys().cloned());
        }
        set
    }

    /// Placeholder-gap report: for every entry that has a translation in
    /// `source`, compare every other locale in use against it. Emits, in
    /// deterministic (key, locale, kind) order: `MissingTranslation`
    /// (locale has no message at all), `MissingPlaceholders` (source
    /// placeholders absent in the target) and `ExtraPlaceholders`
    /// (target placeholders the source does not have).
    pub fn placeholder_report(
        &self,
        scope: Scope,
        source: &LocaleTag,
    ) -> Result<PlaceholderReport, LocalizationError> {
        self.check_scope(scope)?;
        let targets = self.locales_in_use();
        let mut issues = Vec::new();
        for entry in self.entries.values() {
            let Some(source_message) = entry.translations.get(source) else {
                continue;
            };
            let source_set = source_message.placeholder_set()?;
            for locale in &targets {
                if locale == source {
                    continue;
                }
                match entry.translations.get(locale) {
                    None => issues.push(PlaceholderIssue {
                        key: entry.key.clone(),
                        locale: locale.clone(),
                        kind: PlaceholderIssueKind::MissingTranslation,
                        names: source_set.iter().cloned().collect(),
                    }),
                    Some(message) => {
                        let target_set = message.placeholder_set()?;
                        let missing: Vec<String> =
                            source_set.difference(&target_set).cloned().collect();
                        if !missing.is_empty() {
                            issues.push(PlaceholderIssue {
                                key: entry.key.clone(),
                                locale: locale.clone(),
                                kind: PlaceholderIssueKind::MissingPlaceholders,
                                names: missing,
                            });
                        }
                        let extra: Vec<String> =
                            target_set.difference(&source_set).cloned().collect();
                        if !extra.is_empty() {
                            issues.push(PlaceholderIssue {
                                key: entry.key.clone(),
                                locale: locale.clone(),
                                kind: PlaceholderIssueKind::ExtraPlaceholders,
                                names: extra,
                            });
                        }
                    }
                }
            }
        }
        issues.sort();
        // PlaceholderIssue ordering: sort by (key, locale, kind, names) via
        // the derived Ord on the struct fields in declaration order.
        Ok(PlaceholderReport {
            source_locale: source.clone(),
            issues,
        })
    }

    /// Case-insensitive substring search over entry keys and every
    /// message text. Hits carry the locales whose texts matched (all
    /// locales of the entry when only the key matched). Results are
    /// sorted by key. An empty query matches nothing.
    pub fn search(&self, scope: Scope, query: &str) -> Result<Vec<SearchHit>, LocalizationError> {
        self.check_scope(scope)?;
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let needle = query.to_lowercase();
        let mut hits = Vec::new();
        for entry in self.entries.values() {
            let key_match = entry.key.to_lowercase().contains(&needle);
            let mut matched_locales: Vec<LocaleTag> = Vec::new();
            for (locale, message) in &entry.translations {
                if message
                    .texts()
                    .iter()
                    .any(|t| t.to_lowercase().contains(&needle))
                {
                    matched_locales.push(locale.clone());
                }
            }
            if key_match || !matched_locales.is_empty() {
                if key_match && matched_locales.is_empty() {
                    matched_locales = entry.translations.keys().cloned().collect();
                }
                hits.push(SearchHit {
                    key: entry.key.clone(),
                    locales: matched_locales,
                });
            }
        }
        hits.sort_by(|a, b| a.key.cmp(&b.key));
        Ok(hits)
    }
}

/// Kind of placeholder gap found by [`LocalizationCatalog::placeholder_report`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceholderIssueKind {
    /// The locale has no translation for the entry at all.
    MissingTranslation,
    /// The target is missing placeholders the source has.
    MissingPlaceholders,
    /// The target has placeholders the source does not have.
    ExtraPlaceholders,
}

/// One placeholder gap for one entry and locale. `names` is sorted.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PlaceholderIssue {
    /// Entry key with the gap.
    pub key: String,
    /// Locale with the gap.
    pub locale: LocaleTag,
    /// What kind of gap it is.
    pub kind: PlaceholderIssueKind,
    /// Offending placeholder names (all source names for a missing
    /// translation), sorted.
    pub names: Vec<String>,
}

/// Result of [`LocalizationCatalog::placeholder_report`], deterministically
/// ordered by (key, locale, kind).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceholderReport {
    /// Locale every entry was compared against.
    pub source_locale: LocaleTag,
    /// All gaps found, sorted.
    pub issues: Vec<PlaceholderIssue>,
}

impl PlaceholderReport {
    /// Whether the report found no gaps.
    pub fn is_clean(&self) -> bool {
        self.issues.is_empty()
    }
}

/// One search hit from [`LocalizationCatalog::search`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHit {
    /// Matching entry key.
    pub key: String,
    /// Locales whose message texts matched (all entry locales when only
    /// the key matched), sorted.
    pub locales: Vec<LocaleTag>,
}

// ---------------------------------------------------------------------------
// Exchange formats: JSON (native), YAML subset, PO subset, XLIFF subset
// ---------------------------------------------------------------------------

/// Batch exchange format for catalogs and locale slices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LocalizationFormat {
    /// Native full-catalog JSON (serde).
    Json,
    /// Full catalog in the declared YAML subset.
    Yaml,
    /// One locale slice in the declared PO subset.
    Po,
    /// One locale slice in the declared XLIFF subset.
    Xliff,
}

impl LocalizationFormat {
    /// Stable string form (`json` / `yaml` / `po` / `xliff`).
    pub fn as_str(&self) -> &'static str {
        match self {
            LocalizationFormat::Json => "json",
            LocalizationFormat::Yaml => "yaml",
            LocalizationFormat::Po => "po",
            LocalizationFormat::Xliff => "xliff",
        }
    }

    /// Parse the stable string form.
    pub fn parse(s: &str) -> Result<Self, LocalizationError> {
        match s {
            "json" => Ok(LocalizationFormat::Json),
            "yaml" => Ok(LocalizationFormat::Yaml),
            "po" => Ok(LocalizationFormat::Po),
            "xliff" => Ok(LocalizationFormat::Xliff),
            other => Err(LocalizationError::MalformedFormat {
                format: "localization-format".to_string(),
                reason: format!("unknown format {other:?}"),
            }),
        }
    }

    /// Whether this format carries a whole catalog (`true`) or one
    /// locale slice (`false`: PO, XLIFF).
    pub fn is_full_catalog(&self) -> bool {
        matches!(self, LocalizationFormat::Json | LocalizationFormat::Yaml)
    }
}

impl fmt::Display for LocalizationFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

fn malformed(format: &str, reason: impl Into<String>) -> LocalizationError {
    LocalizationError::MalformedFormat {
        format: format.to_string(),
        reason: reason.into(),
    }
}

impl LocalizationCatalog {
    /// Serialize the full catalog as native JSON (pretty-printed,
    /// deterministic key order via `BTreeMap`s).
    pub fn to_json(&self) -> Result<String, LocalizationError> {
        serde_json::to_string_pretty(self).map_err(|e| malformed("json", format!("serialize: {e}")))
    }

    /// Parse a full catalog from native JSON and validate it.
    pub fn from_json(text: &str) -> Result<Self, LocalizationError> {
        let catalog: LocalizationCatalog =
            serde_json::from_str(text).map_err(|e| malformed("json", format!("parse: {e}")))?;
        catalog.validate()?;
        Ok(catalog)
    }

    /// Serialize the full catalog in the declared YAML subset.
    pub fn to_yaml(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("format_version: {}\n", self.format_version));
        out.push_str(&format!("scope: {}\n", self.scope.as_str()));
        out.push_str(&format!("default_locale: {}\n", self.default_locale));
        out.push_str(&format!("revision: {}\n", self.revision));
        out.push_str("entries:\n");
        for entry in self.entries.values() {
            out.push_str(&format!("  - key: {}\n", yaml_quote(&entry.key)));
            out.push_str(&format!(
                "    context: {}\n",
                yaml_quote(&entry.context.usage)
            ));
            if let Some(entity) = &entry.context.entity {
                out.push_str(&format!("    entity: {}\n", yaml_quote(entity.as_str())));
            }
            if !entry.review.is_empty() {
                out.push_str("    review:\n");
                for (locale, status) in &entry.review {
                    out.push_str(&format!("      {}: {}\n", locale, status.as_str()));
                }
            }
            out.push_str("    translations:\n");
            for (locale, message) in &entry.translations {
                match message {
                    Message::Simple(text) => {
                        out.push_str(&format!("      {}: {}\n", locale, yaml_quote(text)));
                    }
                    Message::Plural { forms } => {
                        for (category, text) in forms {
                            out.push_str(&format!(
                                "      {}#{}: {}\n",
                                locale,
                                category.as_str(),
                                yaml_quote(text)
                            ));
                        }
                    }
                }
            }
        }
        out
    }

    /// Parse a full catalog from the declared YAML subset and validate it.
    pub fn from_yaml(text: &str) -> Result<Self, LocalizationError> {
        let root = yaml_parse_document(text)?;
        let mut catalog = LocalizationCatalog::new(Scope::Game, {
            // Placeholder, replaced below from the document itself.
            LocaleTag::parse("en").expect("static valid tag")
        });
        let mut seen_entries = false;
        for (key, value) in yaml_map_entries(&root, "yaml")? {
            match key.as_str() {
                "format_version" => {
                    catalog.format_version = yaml_scalar_parse(value, "yaml")?
                        .trim()
                        .parse()
                        .map_err(|_| malformed("yaml", "format_version must be an integer"))?;
                }
                "scope" => {
                    catalog.scope = Scope::parse(yaml_scalar(value, "yaml")?.trim())?;
                }
                "default_locale" => {
                    catalog.default_locale = LocaleTag::parse(yaml_scalar(value, "yaml")?.trim())?;
                }
                "revision" => {
                    catalog.revision = yaml_scalar_parse(value, "yaml")?
                        .trim()
                        .parse()
                        .map_err(|_| malformed("yaml", "revision must be an integer"))?;
                }
                "entries" => {
                    seen_entries = true;
                    for item in yaml_list_items(value, "yaml")? {
                        let entry = yaml_entry_from(item)?;
                        catalog.entries.insert(entry.key.clone(), entry);
                    }
                }
                other => {
                    return Err(malformed(
                        "yaml",
                        format!("unknown top-level key {other:?}"),
                    ));
                }
            }
        }
        if !seen_entries {
            return Err(malformed("yaml", "missing 'entries'"));
        }
        catalog.validate()?;
        Ok(catalog)
    }

    /// Export one whole locale (batch) in `format`. JSON/YAML carry the
    /// full catalog; PO/XLIFF carry only `locale`'s slice.
    pub fn export_locale(
        &self,
        locale: &LocaleTag,
        format: LocalizationFormat,
    ) -> Result<String, LocalizationError> {
        match format {
            LocalizationFormat::Json => self.to_json(),
            LocalizationFormat::Yaml => Ok(self.to_yaml()),
            LocalizationFormat::Po => Ok(self.to_po(locale)),
            LocalizationFormat::Xliff => Ok(self.to_xliff(locale)),
        }
    }

    /// Parse a batch file standalone. JSON/YAML yield the full catalog;
    /// PO/XLIFF yield a catalog holding only the slice's locale
    /// (revision 0, scope/default from the file header).
    pub fn parse_batch(text: &str, format: LocalizationFormat) -> Result<Self, LocalizationError> {
        match format {
            LocalizationFormat::Json => Self::from_json(text),
            LocalizationFormat::Yaml => Self::from_yaml(text),
            LocalizationFormat::Po => Self::from_po(text),
            LocalizationFormat::Xliff => Self::from_xliff(text),
        }
    }

    /// Merge a batch file into this catalog under `expected_revision`.
    /// Scope must match; PO/XLIFF merge only their header locale's
    /// messages (existing other-locale data is untouched); JSON/YAML
    /// merge every entry's translations/review/context. Returns the
    /// number of entries touched. One revision bump for the whole batch.
    pub fn import_batch(
        &mut self,
        text: &str,
        format: LocalizationFormat,
        expected_revision: u64,
    ) -> Result<usize, LocalizationError> {
        self.check_revision(expected_revision)?;
        let incoming = Self::parse_batch(text, format)?;
        if incoming.scope != self.scope {
            return Err(LocalizationError::ScopeMismatch {
                expected: self.scope,
                actual: incoming.scope,
            });
        }
        // Validate the merged result before committing anything.
        let mut merged = self.clone();
        let mut touched = 0usize;
        for (key, inc_entry) in &incoming.entries {
            touched += 1;
            let entry = merged
                .entries
                .entry(key.clone())
                .or_insert_with(|| LocalizationEntry::new(key.clone()));
            if !inc_entry.context.usage.is_empty() {
                entry.context.usage = inc_entry.context.usage.clone();
            }
            if inc_entry.context.entity.is_some() {
                entry.context.entity = inc_entry.context.entity.clone();
            }
            for (locale, message) in &inc_entry.translations {
                entry.translations.insert(locale.clone(), message.clone());
            }
            for (locale, status) in &inc_entry.review {
                entry.review.insert(locale.clone(), *status);
            }
        }
        merged.validate()?;
        merged.revision = self.revision + 1;
        *self = merged;
        Ok(touched)
    }
}

// --- YAML subset ------------------------------------------------------------
// Grammar emitted above and nothing more: block mappings, block sequences
// prefixed with "- ", plain scalars without special leading characters and
// double-quoted scalars (parsed with serde_json's string grammar, a valid
// YAML double-quoted subset). Full-line comments start with '#'.

fn yaml_quote(s: &str) -> String {
    serde_json::to_string(s).expect("string serialization is infallible")
}

#[derive(Debug, Clone, PartialEq)]
enum YamlNode {
    Scalar(String),
    Map(Vec<(String, YamlNode)>),
    List(Vec<YamlNode>),
}

struct YamlLine {
    indent: usize,
    content: String,
}

fn yaml_parse_document(text: &str) -> Result<YamlNode, LocalizationError> {
    let mut lines: Vec<YamlLine> = Vec::new();
    for raw in text.lines() {
        if raw.trim().is_empty() {
            continue;
        }
        let trimmed_start = raw.trim_start();
        if trimmed_start.starts_with('#') {
            continue;
        }
        let indent = raw.len() - trimmed_start.len();
        if raw[..indent].contains('\t') {
            return Err(malformed(
                "yaml",
                "tab indentation is not in the declared subset",
            ));
        }
        lines.push(YamlLine {
            indent,
            content: trimmed_start.trim_end().to_string(),
        });
    }
    let mut pos = 0usize;
    let node = yaml_parse_block(&lines, &mut pos, 0)?;
    if pos != lines.len() {
        return Err(malformed(
            "yaml",
            format!("unexpected trailing content at line {}", pos + 1),
        ));
    }
    Ok(node)
}

fn yaml_parse_block(
    lines: &[YamlLine],
    pos: &mut usize,
    indent: usize,
) -> Result<YamlNode, LocalizationError> {
    if *pos >= lines.len() {
        return Err(malformed("yaml", "unexpected end of document"));
    }
    let first = &lines[*pos];
    if first.indent < indent {
        return Err(malformed("yaml", "bad indentation"));
    }
    if first.content.starts_with("- ") || first.content == "-" {
        let mut items = Vec::new();
        while *pos < lines.len()
            && lines[*pos].indent == indent
            && (lines[*pos].content.starts_with("- ") || lines[*pos].content == "-")
        {
            let item_indent = indent + 2;
            items.push(yaml_parse_rewritten_item(lines, pos, item_indent)?);
        }
        return Ok(YamlNode::List(items));
    }
    // Block mapping.
    let mut entries: Vec<(String, YamlNode)> = Vec::new();
    while *pos < lines.len() && lines[*pos].indent == indent {
        let content = lines[*pos].content.clone();
        let (key, inline_value) = yaml_split_key(&content)?;
        *pos += 1;
        let value = if let Some(inline) = inline_value {
            YamlNode::Scalar(yaml_parse_scalar(&inline)?)
        } else if *pos < lines.len() && lines[*pos].indent > indent {
            let child_indent = lines[*pos].indent;
            yaml_parse_block(lines, pos, child_indent)?
        } else {
            YamlNode::Scalar(String::new())
        };
        entries.push((key, value));
    }
    Ok(YamlNode::Map(entries))
}

// List items are parsed by rewriting the "- " line at indent+2 into a
// scratch sub-document (catalogs are small; correctness over cleverness).
fn yaml_parse_rewritten_item(
    lines: &[YamlLine],
    pos: &mut usize,
    item_indent: usize,
) -> Result<YamlNode, LocalizationError> {
    // Build a rewritten sub-document: current "- rest" line becomes a line
    // at item_indent with content `rest`, followed by all lines indented
    // at least item_indent.
    let mut sub: Vec<YamlLine> = Vec::new();
    let inline = lines[*pos].content[1..].trim_start().to_string();
    sub.push(YamlLine {
        indent: item_indent,
        content: inline,
    });
    let mut end = *pos + 1;
    while end < lines.len() && lines[end].indent >= item_indent {
        sub.push(YamlLine {
            indent: lines[end].indent,
            content: lines[end].content.clone(),
        });
        end += 1;
    }
    let mut sub_pos = 0usize;
    let node = yaml_parse_block(&sub, &mut sub_pos, item_indent)?;
    if sub_pos != sub.len() {
        return Err(malformed("yaml", "bad indentation inside sequence item"));
    }
    *pos = end;
    Ok(node)
}

fn yaml_split_key(content: &str) -> Result<(String, Option<String>), LocalizationError> {
    // Keys in the subset are plain (no spaces, no quotes) up to the first
    // ':' followed by space or end-of-line. Values may contain ':' freely
    // when quoted; quoted values are always emitted for free text.
    let bytes = content.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b':' && (i + 1 == bytes.len() || bytes[i + 1] == b' ') {
            let key = content[..i].trim().to_string();
            if key.is_empty() || key.contains(' ') || key.starts_with('"') {
                return Err(malformed("yaml", format!("bad mapping key in {content:?}")));
            }
            let rest = content[i + 1..].trim_start().to_string();
            return Ok((key, if rest.is_empty() { None } else { Some(rest) }));
        }
        i += 1;
    }
    Err(malformed(
        "yaml",
        format!("expected 'key: value' line, got {content:?}"),
    ))
}

fn yaml_parse_scalar(raw: &str) -> Result<String, LocalizationError> {
    let raw = raw.trim();
    if raw.starts_with('"') {
        serde_json::from_str::<String>(raw)
            .map_err(|e| malformed("yaml", format!("bad quoted scalar: {e}")))
    } else {
        Ok(raw.to_string())
    }
}

fn yaml_map_entries<'a>(
    node: &'a YamlNode,
    _fmt: &str,
) -> Result<&'a [(String, YamlNode)], LocalizationError> {
    match node {
        YamlNode::Map(entries) => Ok(entries),
        _ => Err(malformed("yaml", "expected a mapping")),
    }
}

fn yaml_list_items<'a>(
    node: &'a YamlNode,
    _fmt: &str,
) -> Result<&'a [YamlNode], LocalizationError> {
    match node {
        YamlNode::List(items) => Ok(items),
        YamlNode::Scalar(s) if s.is_empty() => Ok(&[]),
        _ => Err(malformed("yaml", "expected a sequence")),
    }
}

fn yaml_scalar<'a>(node: &'a YamlNode, _fmt: &str) -> Result<&'a str, LocalizationError> {
    match node {
        YamlNode::Scalar(s) => Ok(s),
        _ => Err(malformed("yaml", "expected a scalar")),
    }
}

fn yaml_scalar_parse(node: &YamlNode, fmt: &str) -> Result<String, LocalizationError> {
    Ok(yaml_scalar(node, fmt)?.to_string())
}

fn yaml_entry_from(item: &YamlNode) -> Result<LocalizationEntry, LocalizationError> {
    let mut entry: Option<LocalizationEntry> = None;
    for (key, value) in yaml_map_entries(item, "yaml")? {
        // Lazily create once the key is known; `key` must come first in
        // the emitted subset, but tolerate any order.
        if entry.is_none() {
            entry = Some(LocalizationEntry::new(String::new()));
        }
        let entry = entry.as_mut().expect("just created");
        match key.as_str() {
            "key" => entry.key = yaml_scalar(value, "yaml")?.to_string(),
            "context" => entry.context.usage = yaml_scalar(value, "yaml")?.to_string(),
            "entity" => entry.context.entity = Some(StableId::new(yaml_scalar(value, "yaml")?)),
            "review" => {
                for (locale_raw, status_node) in yaml_map_entries(value, "yaml")? {
                    let locale = LocaleTag::parse(locale_raw)?;
                    let status = ReviewStatus::parse(yaml_scalar(status_node, "yaml")?.trim())?;
                    entry.review.insert(locale, status);
                }
            }
            "translations" => {
                for (locale_raw, msg_node) in yaml_map_entries(value, "yaml")? {
                    let text = yaml_scalar(msg_node, "yaml")?.to_string();
                    yaml_insert_translation(&mut entry.translations, locale_raw, text)?;
                }
            }
            other => return Err(malformed("yaml", format!("unknown entry key {other:?}"))),
        }
    }
    let entry = entry.ok_or_else(|| malformed("yaml", "empty sequence item"))?;
    Ok(entry)
}

fn yaml_insert_translation(
    translations: &mut BTreeMap<LocaleTag, Message>,
    locale_raw: &str,
    text: String,
) -> Result<(), LocalizationError> {
    if let Some((locale_part, category_part)) = locale_raw.rsplit_once('#') {
        let category = PluralCategory::parse(category_part).ok_or_else(|| {
            malformed("yaml", format!("unknown plural category in {locale_raw:?}"))
        })?;
        let locale = LocaleTag::parse(locale_part)?;
        match translations.entry(locale) {
            std::collections::btree_map::Entry::Occupied(mut slot) => match slot.get_mut() {
                Message::Plural { forms } => {
                    forms.insert(category, text);
                }
                Message::Simple(_) => {
                    return Err(malformed(
                        "yaml",
                        format!("mixing simple and plural forms for {locale_part}"),
                    ));
                }
            },
            std::collections::btree_map::Entry::Vacant(slot) => {
                let mut forms = BTreeMap::new();
                forms.insert(category, text);
                slot.insert(Message::Plural { forms });
            }
        }
    } else {
        let locale = LocaleTag::parse(locale_raw)?;
        if matches!(translations.get(&locale), Some(Message::Plural { .. })) {
            return Err(malformed(
                "yaml",
                format!("mixing simple and plural forms for {locale_raw}"),
            ));
        }
        translations.insert(locale, Message::Simple(text));
    }
    Ok(())
}

// --- PO subset (per-locale batch) -------------------------------------------
// Header entry: msgid "" with msgstr lines "Scope: ..", "Default-Locale: ..",
// "Locale: ..", "Format-Version: 1". One unit per (key) for simple messages
// and per (key#category) for plural forms. msgctxt carries the unit id,
// msgid carries the entry key verbatim, msgstr carries the target-locale
// text. `#. context:`,
// `#. entity:` and `#. review:` comments on the first unit of a key carry
// the entry context and review status. Strings are single-line C-style
// quoted; line-concatenated strings are accepted on parse.

fn po_escape(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

// In both per-locale batch formats the source side carries the entry
// key verbatim (PO `msgid`, XLIFF `<source>`). The source-locale text
// lives in the default bundle, not in a one-locale slice; carrying the
// key keeps import->export byte-stable from a parsed slice alone.

impl LocalizationCatalog {
    /// Serialize one locale slice in the declared PO subset.
    pub fn to_po(&self, locale: &LocaleTag) -> String {
        let mut out = String::new();
        out.push_str(
            "# Localization Studio (TASK-227) PO subset: msgctxt = key[#category], msgid = key.\n",
        );
        out.push_str("msgid \"\"\n");
        out.push_str(&format!(
            "msgstr \"Scope: {}\\nDefault-Locale: {}\\nLocale: {}\\nFormat-Version: {}\\n\"\n",
            self.scope.as_str(),
            self.default_locale,
            locale,
            LOCALIZATION_FORMAT_VERSION
        ));
        for entry in self.entries.values() {
            let Some(message) = entry.translations.get(locale) else {
                continue;
            };
            let review = entry.review_status(locale);
            let units: Vec<(String, Option<PluralCategory>, &str)> = match message {
                Message::Simple(text) => vec![(entry.key.clone(), None, text.as_str())],
                Message::Plural { forms } => forms
                    .iter()
                    .map(|(cat, text)| {
                        (
                            format!("{}#{}", entry.key, cat.as_str()),
                            Some(*cat),
                            text.as_str(),
                        )
                    })
                    .collect(),
            };
            for (idx, (unit_id, _category, text)) in units.iter().enumerate() {
                if idx == 0 {
                    if !entry.context.usage.is_empty() {
                        out.push_str(&format!("#. context: {}\n", entry.context.usage));
                    }
                    if let Some(entity) = &entry.context.entity {
                        out.push_str(&format!("#. entity: {}\n", entity.as_str()));
                    }
                    out.push_str(&format!("#. review: {}\n", review.as_str()));
                }
                out.push_str(&format!("msgctxt {}\n", po_escape(unit_id)));
                out.push_str(&format!("msgid {}\n", po_escape(&entry.key)));
                out.push_str(&format!("msgstr {}\n\n", po_escape(text)));
            }
        }
        out
    }

    /// Parse a PO-subset locale slice. The header supplies scope,
    /// default locale and the slice locale; revision resets to 0.
    pub fn from_po(text: &str) -> Result<Self, LocalizationError> {
        let units = po_parse_units(text)?;
        let mut scope: Option<Scope> = None;
        let mut default_locale: Option<LocaleTag> = None;
        let mut slice_locale: Option<LocaleTag> = None;
        let mut catalog_entries: BTreeMap<String, LocalizationEntry> = BTreeMap::new();
        // First pass groups units by key for plural reconstruction.
        struct Partial {
            simple: Option<String>,
            forms: BTreeMap<PluralCategory, String>,
            usage: String,
            entity: Option<StableId>,
            review: Option<ReviewStatus>,
        }
        let mut partials: BTreeMap<String, Partial> = BTreeMap::new();
        for unit in &units {
            if unit.msgctxt.is_none() {
                // Header entry (msgid "").
                if !unit.msgid.is_empty() {
                    return Err(malformed("po", "entry without msgctxt before the header"));
                }
                for line in unit.msgstr.lines() {
                    let Some((k, v)) = line.split_once(':') else {
                        continue;
                    };
                    match k.trim() {
                        "Scope" => scope = Some(Scope::parse(v.trim())?),
                        "Default-Locale" => default_locale = Some(LocaleTag::parse(v.trim())?),
                        "Locale" => slice_locale = Some(LocaleTag::parse(v.trim())?),
                        "Format-Version" => {}
                        _ => {}
                    }
                }
                continue;
            }
            let id = unit.msgctxt.clone().expect("checked");
            let (key, category) = match id.rsplit_once('#') {
                Some((k, cat_raw)) if PluralCategory::parse(cat_raw).is_some() => (
                    k.to_string(),
                    Some(PluralCategory::parse(cat_raw).expect("checked")),
                ),
                _ => (id.clone(), None),
            };
            let partial = partials.entry(key).or_insert_with(|| Partial {
                simple: None,
                forms: BTreeMap::new(),
                usage: String::new(),
                entity: None,
                review: None,
            });
            if partial.usage.is_empty() {
                partial.usage = unit.context.clone();
            }
            if partial.entity.is_none() {
                partial.entity = unit.entity.clone();
            }
            if partial.review.is_none() {
                partial.review = unit.review;
            }
            match category {
                None => {
                    if !partial.forms.is_empty() {
                        return Err(malformed(
                            "po",
                            format!("mixing simple and plural units for key {id:?}"),
                        ));
                    }
                    partial.simple = Some(unit.msgstr.clone());
                }
                Some(cat) => {
                    if partial.simple.is_some() {
                        return Err(malformed(
                            "po",
                            format!("mixing simple and plural units for key {id:?}"),
                        ));
                    }
                    partial.forms.insert(cat, unit.msgstr.clone());
                }
            }
        }
        let scope = scope.ok_or_else(|| malformed("po", "missing header Scope"))?;
        let default_locale =
            default_locale.ok_or_else(|| malformed("po", "missing header Default-Locale"))?;
        let slice_locale = slice_locale.ok_or_else(|| malformed("po", "missing header Locale"))?;
        for (key, partial) in partials {
            let mut entry = LocalizationEntry::new(key.clone());
            entry.context.usage = partial.usage;
            entry.context.entity = partial.entity;
            let message = match partial.simple {
                Some(text) => Message::Simple(text),
                None => Message::Plural {
                    forms: partial.forms,
                },
            };
            entry.translations.insert(slice_locale.clone(), message);
            if let Some(status) = partial.review {
                if status != ReviewStatus::Draft {
                    entry.review.insert(slice_locale.clone(), status);
                }
            }
            catalog_entries.insert(key, entry);
        }
        let catalog = LocalizationCatalog {
            format_version: LOCALIZATION_FORMAT_VERSION,
            scope,
            default_locale,
            revision: 0,
            entries: catalog_entries,
        };
        catalog.validate()?;
        Ok(catalog)
    }
}

#[derive(Debug, Clone, Default)]
struct PoUnit {
    msgctxt: Option<String>,
    msgid: String,
    msgstr: String,
    has_msgid: bool,
    has_msgstr: bool,
    context: String,
    entity: Option<StableId>,
    review: Option<ReviewStatus>,
}

fn po_parse_quoted(s: &str) -> Result<String, LocalizationError> {
    let s = s.trim();
    if !s.starts_with('"') {
        return Err(malformed(
            "po",
            format!("expected quoted string, got {s:?}"),
        ));
    }
    let mut out = String::new();
    let mut chars = s[1..].chars();
    loop {
        match chars.next() {
            None => return Err(malformed("po", "unterminated string")),
            Some('"') => break,
            Some('\\') => match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    return Err(malformed("po", format!("unsupported escape \\{other}")));
                }
                None => return Err(malformed("po", "unterminated escape")),
            },
            Some(c) => out.push(c),
        }
    }
    Ok(out)
}

fn po_parse_units(text: &str) -> Result<Vec<PoUnit>, LocalizationError> {
    let mut units: Vec<PoUnit> = Vec::new();
    let mut current = PoUnit::default();
    let mut have_current = false;
    let mut target: Option<&'static str> = None; // "msgid" | "msgstr" | "msgctxt"
    let flush = |current: &mut PoUnit, have: &mut bool, units: &mut Vec<PoUnit>| {
        if *have {
            units.push(std::mem::take(current));
            *have = false;
        }
    };
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            flush(&mut current, &mut have_current, &mut units);
            target = None;
            continue;
        }
        if let Some(rest) = line.strip_prefix("#.") {
            let rest = rest.trim();
            if let Some((k, v)) = rest.split_once(':') {
                match k.trim() {
                    "context" => current.context = v.trim().to_string(),
                    "entity" => current.entity = Some(StableId::new(v.trim())),
                    "review" => current.review = Some(ReviewStatus::parse(v.trim())?),
                    _ => {}
                }
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("msgctxt") {
            if current.has_msgid || current.msgctxt.is_some() {
                // `#. ` comments seen since the last directive belong to
                // the NEXT unit, not the one being flushed (the header is
                // directly followed by the first entry's comments).
                let pending = (
                    std::mem::take(&mut current.context),
                    current.entity.take(),
                    current.review.take(),
                );
                flush(&mut current, &mut have_current, &mut units);
                current.context = pending.0;
                current.entity = pending.1;
                current.review = pending.2;
            }
            current.msgctxt = Some(po_parse_quoted(rest)?);
            have_current = true;
            target = Some("msgctxt");
            continue;
        }
        if line.strip_prefix("msgid_plural").is_some() {
            // Outside the declared subset (plural units are separate).
            return Err(malformed(
                "po",
                "msgid_plural is not in the declared PO subset",
            ));
        }
        if let Some(rest) = line.strip_prefix("msgid") {
            if current.has_msgid {
                flush(&mut current, &mut have_current, &mut units);
            }
            current.msgid = po_parse_quoted(rest)?;
            current.has_msgid = true;
            have_current = true;
            target = Some("msgid");
            continue;
        }
        if let Some(rest) = line.strip_prefix("msgstr") {
            if let Some(idx) = rest.trim_start().strip_prefix('[') {
                let _ = idx;
                return Err(malformed(
                    "po",
                    "indexed msgstr[n] is not in the declared PO subset",
                ));
            }
            current.msgstr = po_parse_quoted(rest)?;
            current.has_msgstr = true;
            have_current = true;
            target = Some("msgstr");
            continue;
        }
        if line.starts_with('"') {
            // Continuation of the previous string.
            let piece = po_parse_quoted(line)?;
            match target {
                Some("msgid") => current.msgid.push_str(&piece),
                Some("msgstr") => current.msgstr.push_str(&piece),
                Some("msgctxt") => {
                    if let Some(existing) = &mut current.msgctxt {
                        existing.push_str(&piece);
                    }
                }
                _ => {
                    return Err(malformed(
                        "po",
                        "string continuation without a preceding directive",
                    ));
                }
            }
            continue;
        }
        return Err(malformed("po", format!("unrecognized line {line:?}")));
    }
    flush(&mut current, &mut have_current, &mut units);
    for unit in &units {
        if !unit.has_msgid || !unit.has_msgstr {
            return Err(malformed("po", "entry missing msgid or msgstr"));
        }
    }
    if units.is_empty() {
        return Err(malformed("po", "empty document"));
    }
    Ok(units)
}

// --- XLIFF subset (per-locale batch) ----------------------------------------
// <xliff><file source-language= target-language= scope= default-locale=
// format-version=><body><trans-unit id="key[#category]" review="draft">
// <source>..</source><target>..</target><note>context</note><entity>..</entity>
// </trans-unit>…</body></file></xliff>. Text is entity-escaped.

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

fn xml_unescape(s: &str) -> Result<String, LocalizationError> {
    if !s.contains('&') {
        return Ok(s.to_string());
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(idx) = rest.find('&') {
        out.push_str(&rest[..idx]);
        let semi = rest[idx..]
            .find(';')
            .ok_or_else(|| malformed("xliff", "unterminated entity reference"))?;
        let entity = &rest[idx + 1..idx + semi];
        match entity {
            "amp" => out.push('&'),
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            _ => {
                if let Some(num) = entity
                    .strip_prefix("#x")
                    .or_else(|| entity.strip_prefix("#X"))
                {
                    let code = u32::from_str_radix(num, 16)
                        .ok()
                        .and_then(char::from_u32)
                        .ok_or_else(|| {
                            malformed("xliff", format!("bad character reference &{entity};"))
                        })?;
                    out.push(code);
                } else if let Some(num) = entity.strip_prefix('#') {
                    let code = num
                        .parse::<u32>()
                        .ok()
                        .and_then(char::from_u32)
                        .ok_or_else(|| {
                            malformed("xliff", format!("bad character reference &{entity};"))
                        })?;
                    out.push(code);
                } else {
                    return Err(malformed("xliff", format!("unknown entity &{entity};")));
                }
            }
        }
        rest = &rest[idx + semi + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

#[derive(Debug, Clone, PartialEq)]
struct XmlElement {
    name: String,
    attrs: Vec<(String, String)>,
    text: String,
    children: Vec<XmlElement>,
}

impl XmlElement {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
    fn child(&self, name: &str) -> Option<&XmlElement> {
        self.children.iter().find(|c| c.name == name)
    }
    fn collect<'a>(&'a self, name: &str, out: &mut Vec<&'a XmlElement>) {
        for child in &self.children {
            if child.name == name {
                out.push(child);
            }
            child.collect(name, out);
        }
    }
}

struct XmlParser<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> XmlParser<'a> {
    fn new(src: &'a str) -> Self {
        Self { src, pos: 0 }
    }
    fn rest(&self) -> &'a str {
        &self.src[self.pos..]
    }
    fn skip_ws(&mut self) {
        while self.rest().starts_with(|c: char| c.is_whitespace()) {
            self.pos += 1;
        }
    }
    fn parse_document(&mut self) -> Result<XmlElement, LocalizationError> {
        self.skip_misc()?;
        let root = self.parse_element()?;
        self.skip_misc()?;
        if !self.rest().is_empty() {
            return Err(malformed("xliff", "trailing content after root element"));
        }
        Ok(root)
    }
    fn skip_misc(&mut self) -> Result<(), LocalizationError> {
        loop {
            self.skip_ws();
            if self.rest().starts_with("<?") {
                let end = self
                    .rest()
                    .find("?>")
                    .ok_or_else(|| malformed("xliff", "unterminated processing instruction"))?;
                self.pos += end + 2;
            } else if self.rest().starts_with("<!--") {
                let end = self
                    .rest()
                    .find("-->")
                    .ok_or_else(|| malformed("xliff", "unterminated comment"))?;
                self.pos += end + 3;
            } else if self.rest().starts_with("<!") {
                let end = self
                    .rest()
                    .find('>')
                    .ok_or_else(|| malformed("xliff", "unterminated declaration"))?;
                self.pos += end + 1;
            } else {
                break;
            }
        }
        Ok(())
    }
    fn parse_name(&mut self) -> Result<String, LocalizationError> {
        let start = self.pos;
        while self.pos < self.src.len() {
            let c = self.src.as_bytes()[self.pos] as char;
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':') {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(malformed("xliff", "expected element/attribute name"));
        }
        Ok(self.src[start..self.pos].to_string())
    }
    fn parse_element(&mut self) -> Result<XmlElement, LocalizationError> {
        if !self.rest().starts_with('<') || self.rest().starts_with("</") {
            return Err(malformed("xliff", "expected '<' element start"));
        }
        self.pos += 1;
        let name = self.parse_name()?;
        let mut attrs = Vec::new();
        let self_closing = loop {
            self.skip_ws();
            if self.rest().starts_with("/>") {
                self.pos += 2;
                break true;
            }
            if self.rest().starts_with('>') {
                self.pos += 1;
                break false;
            }
            let attr_name = self.parse_name()?;
            self.skip_ws();
            if !self.rest().starts_with('=') {
                return Err(malformed(
                    "xliff",
                    format!("expected '=' after attribute {attr_name}"),
                ));
            }
            self.pos += 1;
            self.skip_ws();
            let quote = self
                .rest()
                .chars()
                .next()
                .ok_or_else(|| malformed("xliff", "unterminated attribute"))?;
            if quote != '"' && quote != '\'' {
                return Err(malformed("xliff", "attribute value must be quoted"));
            }
            self.pos += 1;
            let end = self
                .rest()
                .find(quote)
                .ok_or_else(|| malformed("xliff", "unterminated attribute value"))?;
            let raw_value = &self.rest()[..end];
            self.pos += end + 1;
            attrs.push((attr_name, xml_unescape(raw_value)?));
        };
        let mut element = XmlElement {
            name: name.clone(),
            attrs,
            text: String::new(),
            children: Vec::new(),
        };
        if self_closing {
            return Ok(element);
        }
        loop {
            if self.rest().is_empty() {
                return Err(malformed("xliff", format!("unterminated element <{name}>")));
            }
            if self.rest().starts_with("</") {
                self.pos += 2;
                let close = self.parse_name()?;
                self.skip_ws();
                if !self.rest().starts_with('>') {
                    return Err(malformed("xliff", "expected '>' in closing tag"));
                }
                self.pos += 1;
                if close != name {
                    return Err(malformed(
                        "xliff",
                        format!("mismatched closing tag </{close}> for <{name}>"),
                    ));
                }
                break;
            }
            if self.rest().starts_with("<!--") {
                self.skip_misc()?;
                continue;
            }
            if self.rest().starts_with('<') {
                let child = self.parse_element()?;
                element.children.push(child);
            } else {
                let end = self.rest().find('<').unwrap_or_else(|| self.rest().len());
                let raw_text = &self.rest()[..end];
                self.pos += end;
                element.text.push_str(&xml_unescape(raw_text)?);
            }
        }
        Ok(element)
    }
}

impl LocalizationCatalog {
    /// Serialize one locale slice in the declared XLIFF subset.
    pub fn to_xliff(&self, locale: &LocaleTag) -> String {
        let mut out = String::new();
        out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        out.push_str("<xliff version=\"1.2\" xmlns=\"urn:oasis:names:tc:xliff:document:1.2\">\n");
        out.push_str(&format!(
            "  <file source-language=\"{}\" target-language=\"{}\" scope=\"{}\" default-locale=\"{}\" format-version=\"{}\">\n",
            xml_escape(&self.default_locale.to_string()),
            xml_escape(&locale.to_string()),
            self.scope.as_str(),
            xml_escape(&self.default_locale.to_string()),
            LOCALIZATION_FORMAT_VERSION
        ));
        out.push_str("    <body>\n");
        for entry in self.entries.values() {
            let Some(message) = entry.translations.get(locale) else {
                continue;
            };
            let review = entry.review_status(locale);
            let units: Vec<(String, Option<PluralCategory>, &str)> = match message {
                Message::Simple(text) => vec![(entry.key.clone(), None, text.as_str())],
                Message::Plural { forms } => forms
                    .iter()
                    .map(|(cat, text)| {
                        (
                            format!("{}#{}", entry.key, cat.as_str()),
                            Some(*cat),
                            text.as_str(),
                        )
                    })
                    .collect(),
            };
            for (idx, (unit_id, _category, text)) in units.iter().enumerate() {
                out.push_str(&format!(
                    "      <trans-unit id=\"{}\" review=\"{}\">\n",
                    xml_escape(unit_id),
                    review.as_str()
                ));
                out.push_str(&format!(
                    "        <source>{}</source>\n",
                    xml_escape(&entry.key)
                ));
                out.push_str(&format!("        <target>{}</target>\n", xml_escape(text)));
                if idx == 0 {
                    if !entry.context.usage.is_empty() {
                        out.push_str(&format!(
                            "        <note>{}</note>\n",
                            xml_escape(&entry.context.usage)
                        ));
                    }
                    if let Some(entity) = &entry.context.entity {
                        out.push_str(&format!(
                            "        <entity>{}</entity>\n",
                            xml_escape(entity.as_str())
                        ));
                    }
                }
                out.push_str("      </trans-unit>\n");
            }
        }
        out.push_str("    </body>\n  </file>\n</xliff>\n");
        out
    }

    /// Parse an XLIFF-subset locale slice. Revision resets to 0.
    pub fn from_xliff(text: &str) -> Result<Self, LocalizationError> {
        let root = XmlParser::new(text).parse_document()?;
        if root.name != "xliff" {
            return Err(malformed(
                "xliff",
                format!("root element must be <xliff>, got <{}>", root.name),
            ));
        }
        let file = root
            .children
            .iter()
            .find(|c| c.name == "file")
            .ok_or_else(|| malformed("xliff", "missing <file>"))?;
        let scope_raw = file
            .attr("scope")
            .ok_or_else(|| malformed("xliff", "<file> missing scope attribute"))?;
        let scope = Scope::parse(scope_raw)?;
        let default_raw = file
            .attr("default-locale")
            .or_else(|| file.attr("source-language"))
            .ok_or_else(|| malformed("xliff", "<file> missing default-locale/source-language"))?;
        let default_locale = LocaleTag::parse(default_raw)?;
        let target_raw = file
            .attr("target-language")
            .ok_or_else(|| malformed("xliff", "<file> missing target-language"))?;
        let slice_locale = LocaleTag::parse(target_raw)?;
        let mut trans_units: Vec<&XmlElement> = Vec::new();
        file.collect("trans-unit", &mut trans_units);
        let mut partials: BTreeMap<
            String,
            (
                Option<String>,
                BTreeMap<PluralCategory, String>,
                String,
                Option<StableId>,
                Option<ReviewStatus>,
            ),
        > = BTreeMap::new();
        for unit in trans_units {
            let id = unit
                .attr("id")
                .ok_or_else(|| malformed("xliff", "<trans-unit> missing id"))?;
            let target = unit
                .child("target")
                .ok_or_else(|| malformed("xliff", format!("trans-unit {id:?} missing <target>")))?;
            let review = match unit.attr("review") {
                Some(raw) => Some(ReviewStatus::parse(raw)?),
                None => None,
            };
            let (key, category) = match id.rsplit_once('#') {
                Some((k, cat_raw)) if PluralCategory::parse(cat_raw).is_some() => (
                    k.to_string(),
                    Some(PluralCategory::parse(cat_raw).expect("checked")),
                ),
                _ => (id.to_string(), None),
            };
            let slot = partials
                .entry(key.clone())
                .or_insert_with(|| (None, BTreeMap::new(), String::new(), None, None));
            if slot.2.is_empty() {
                if let Some(note) = unit.child("note") {
                    slot.2 = note.text.trim().to_string();
                }
            }
            if slot.3.is_none() {
                if let Some(entity) = unit.child("entity") {
                    slot.3 = Some(StableId::new(entity.text.trim()));
                }
            }
            if slot.4.is_none() {
                slot.4 = review;
            }
            match category {
                None => {
                    if !slot.1.is_empty() {
                        return Err(malformed(
                            "xliff",
                            format!("mixing simple and plural units for {id:?}"),
                        ));
                    }
                    slot.0 = Some(target.text.clone());
                }
                Some(cat) => {
                    if slot.0.is_some() {
                        return Err(malformed(
                            "xliff",
                            format!("mixing simple and plural units for {id:?}"),
                        ));
                    }
                    slot.1.insert(cat, target.text.clone());
                }
            }
        }
        let mut entries = BTreeMap::new();
        for (key, (simple, forms, usage, entity, review)) in partials {
            let mut entry = LocalizationEntry::new(key.clone());
            entry.context.usage = usage;
            entry.context.entity = entity;
            let message = match simple {
                Some(text) => Message::Simple(text),
                None => Message::Plural { forms },
            };
            entry.translations.insert(slice_locale.clone(), message);
            if let Some(status) = review {
                if status != ReviewStatus::Draft {
                    entry.review.insert(slice_locale.clone(), status);
                }
            }
            entries.insert(key, entry);
        }
        let catalog = LocalizationCatalog {
            format_version: LOCALIZATION_FORMAT_VERSION,
            scope,
            default_locale,
            revision: 0,
            entries,
        };
        catalog.validate()?;
        Ok(catalog)
    }
}

// ---------------------------------------------------------------------------
// Pseudolocalization (deterministic)
// ---------------------------------------------------------------------------

/// Options for [`pseudolocalize`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PseudoOptions {
    /// Extra length per word, as a percentage of the word's literal
    /// character count (e.g. 30 means +30%). Filler is accented vowels.
    pub expansion_percent: u32,
    /// Accent ASCII vowels (`a` -> `á`, `e` -> `é`, ...).
    pub accentuate: bool,
    /// Wrap the result in visible `[[...]]` markers.
    pub wrap: bool,
}

impl Default for PseudoOptions {
    fn default() -> Self {
        Self {
            expansion_percent: 30,
            accentuate: true,
            wrap: true,
        }
    }
}

fn accent_char(c: char) -> char {
    match c {
        'a' => 'á',
        'e' => 'é',
        'i' => 'í',
        'o' => 'ó',
        'u' => 'ú',
        'A' => 'Á',
        'E' => 'É',
        'I' => 'Í',
        'O' => 'Ó',
        'U' => 'Ú',
        _ => c,
    }
}

const PSEUDO_FILLER: [char; 5] = ['á', 'é', 'í', 'ó', 'ú'];

/// Deterministically pseudolocalize `text`: accent vowels (when enabled),
/// grow every literal word by `expansion_percent` with accented filler,
/// leave `{placeholder}` spans (and `{{`/`}}` escapes) byte-identical,
/// and optionally wrap in `[[...]]`. No RNG and no seed: the same input
/// always produces the same output. Malformed placeholder syntax is
/// treated as literal text (pseudolocalization is a preview aid, not a
/// validator; validation happens when messages are saved).
pub fn pseudolocalize(text: &str, opts: &PseudoOptions) -> String {
    // Split into literal runs and verbatim placeholder/escape spans.
    let bytes = text.as_bytes();
    let mut parts: Vec<(bool, String)> = Vec::new(); // (is_placeholder_span, chunk)
    let mut current = String::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'{' || bytes[i] == b'}' {
            // Verbatim span: escape pair, or {..} up to the next '}'.
            let start = i;
            if i + 1 < bytes.len() && bytes[i] == bytes[i + 1] {
                i += 2;
            } else if bytes[i] == b'{' {
                match text[i..].find('}') {
                    Some(rel) => i += rel + 1,
                    None => i = bytes.len(),
                }
            } else {
                i += 1;
            }
            if !current.is_empty() {
                parts.push((false, std::mem::take(&mut current)));
            }
            parts.push((true, text[start..i].to_string()));
        } else {
            let ch_len = text[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
            current.push_str(&text[i..i + ch_len]);
            i += ch_len;
        }
    }
    if !current.is_empty() {
        parts.push((false, current));
    }

    let mut filler_idx = 0usize;
    let mut out = String::new();
    for (is_span, chunk) in &parts {
        if *is_span {
            out.push_str(chunk);
            continue;
        }
        // Process word by word so expansion is proportional per word.
        for (word_idx, word) in chunk.split(' ').enumerate() {
            if word_idx > 0 {
                out.push(' ');
            }
            for c in word.chars() {
                out.push(if opts.accentuate { accent_char(c) } else { c });
            }
            if opts.expansion_percent > 0 && !word.is_empty() {
                let word_chars = word.chars().count() as u64;
                let extra = ((word_chars * opts.expansion_percent as u64) + 99) / 100;
                for _ in 0..extra {
                    out.push(PSEUDO_FILLER[filler_idx % PSEUDO_FILLER.len()]);
                    filler_idx += 1;
                }
            }
        }
    }
    if opts.wrap && !out.is_empty() {
        format!("[[{out}]]")
    } else {
        out
    }
}

// ---------------------------------------------------------------------------
// HUD preview with declared-heuristic text measurement
// ---------------------------------------------------------------------------

/// Width units of one character under the declared measurement
/// heuristic (see module docs): narrow glyphs 0.5, spaces 0.4, wide
/// glyphs (`M`, `W`, `m`, `w`, `@`, `%`) 1.5, CJK ranges 2.0, everything
/// else 1.0. Newlines have zero width (they force a line break instead).
pub fn char_width_units(c: char) -> f64 {
    if c == '\n' {
        return 0.0;
    }
    if c == ' ' {
        return 0.4;
    }
    if matches!(
        c,
        'i' | 'l'
            | 'j'
            | '.'
            | ','
            | ':'
            | ';'
            | '\''
            | '!'
            | '|'
            | '('
            | ')'
            | '['
            | ']'
            | '{'
            | '}'
    ) {
        return 0.5;
    }
    if matches!(c, 'M' | 'W' | 'm' | 'w' | '@' | '%') {
        return 1.5;
    }
    let cp = c as u32;
    if (0x3040..=0x30FF).contains(&cp)
        || (0x3400..=0x9FFF).contains(&cp)
        || (0xAC00..=0xD7AF).contains(&cp)
    {
        return 2.0;
    }
    1.0
}

/// Measure `text` at `font_size` under the declared heuristic:
/// `font_size * 0.5 * sum(char_width_units)`. This is a gross-overflow
/// heuristic, NOT real font shaping.
pub fn measure_text(text: &str, font_size: f64) -> f64 {
    text.chars().map(char_width_units).sum::<f64>() * font_size * 0.5
}

/// A declared HUD text box, in the same units as `font_size`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HudBox {
    /// Available width.
    pub width: f64,
    /// Available height.
    pub height: f64,
}

/// Outcome of laying `text` into a [`HudBox`] under the heuristic:
/// greedy word wrap, one word per line at minimum, explicit newlines
/// honored.
#[derive(Debug, Clone, PartialEq)]
pub struct HudPreview {
    /// Number of laid-out lines.
    pub lines: usize,
    /// Widest laid-out line, in box units.
    pub max_line_width: f64,
    /// Height the text needs (`lines * line_height`).
    pub needed_height: f64,
    /// True when any line (or single word) exceeds the box width, or the
    /// needed height exceeds the box height.
    pub overflow: bool,
}

/// Lay `text` into `hud_box` at `font_size` with `line_height` per line,
/// using [`measure_text`]'s declared heuristic and greedy word wrap.
/// An empty text needs zero lines and never overflows.
pub fn preview_hud(text: &str, font_size: f64, line_height: f64, hud_box: &HudBox) -> HudPreview {
    if text.is_empty() {
        return HudPreview {
            lines: 0,
            max_line_width: 0.0,
            needed_height: 0.0,
            overflow: false,
        };
    }
    let mut lines = 0usize;
    let mut max_line_width = 0.0f64;
    for paragraph in text.split('\n') {
        let words: Vec<&str> = paragraph.split(' ').filter(|w| !w.is_empty()).collect();
        if words.is_empty() {
            lines += 1;
            continue;
        }
        let space_w = measure_text(" ", font_size);
        let mut line_width = 0.0f64;
        let mut line_started = false;
        for word in &words {
            let word_w = measure_text(word, font_size);
            if !line_started {
                line_width = word_w;
                line_started = true;
            } else if line_width + space_w + word_w <= hud_box.width {
                line_width += space_w + word_w;
            } else {
                lines += 1;
                max_line_width = max_line_width.max(line_width);
                line_width = word_w;
            }
        }
        if line_started {
            lines += 1;
            max_line_width = max_line_width.max(line_width);
        }
    }
    let needed_height = lines as f64 * line_height;
    let overflow = max_line_width > hud_box.width || needed_height > hud_box.height;
    HudPreview {
        lines,
        max_line_width,
        needed_height,
        overflow,
    }
}
