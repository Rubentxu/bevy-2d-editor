//! Typed [`Principal`] — the closed ADT for *who* authored a change (TASK-22).
//!
//! ## Why this type exists
//!
//! Extension/importer identity used to travel as a caller-supplied string
//! (`"extension:<id>"`) that two sites re-parsed independently with
//! `starts_with` / `strip_prefix` (dispatch in `editor-bevy`, the ADR-0040
//! permission gate in `editor-application`). Any string-convention confusion
//! — empty id after the prefix, embedded separators, whitespace tricks,
//! case lookalikes such as `"Extension:<id>"` — was decided ad hoc at each
//! site, and unknown strings silently fell back to the human baseline.
//!
//! [`Principal::parse`] is now the single strict parser for the wire format.
//! Trust-boundary seams parse once, reject invalid actors before a
//! permission-checked ChangeSet is produced, and thread the typed principal
//! through the permission checks (`check_plugin_permission` /
//! `check_importer_permission` in `editor-application`).
//!
//! ## Wire compatibility (TASK-22 AC2)
//!
//! The ADT changes how the string is *parsed and carried*, not the format.
//! Serializing a `Principal` yields exactly the historical wire string, so
//! existing JSON producers/consumers (`PendingChangeSet.actor`,
//! `CommandMetadata.authorship`, the frontend's `"user"` authorship) are
//! byte-compatible:
//!
//! | Variant              | Wire                                  |
//! |----------------------|---------------------------------------|
//! | [`Principal::User`]  | `"user"`                              |
//! | [`Principal::Agent`] | `"agent:<id>"`                        |
//! | [`Principal::System`]| `"system"`                            |
//! | [`Principal::Extension`] | `"extension:<extension-id>"`      |
//! | [`Principal::Importer`]  | `"importer:<importer-id>"`        |
//! | [`Principal::Unknown`]   | any other wire, verbatim (legacy)  |
//!
//! `CommandMetadata.authorship`, `PendingChangeSet.actor` and the other
//! authorship fields are typed [`Principal`] (TASK-338); their JSON shape
//! is unchanged because [`Principal`] serializes as the wire string above,
//! so documents persisted with the historical string forms load and
//! re-serialize byte-identically. [`Principal::Unknown`] exists solely for
//! that lenient load path (and legacy bare labels such as `"keyboard"` or
//! `"runtime:apply-back"`): it preserves the raw wire for audit and
//! carries **no** authority — the strict [`Principal::parse`] still rejects
//! every unknown wire, and origin derivation from `Unknown` yields
//! [`ChangeOrigin::Unknown`](crate::transaction::ChangeOrigin::Unknown),
//! never a silent `Human`.
//!
//! ## What this does *not* prove (honest trust boundary)
//!
//! Parsing validates *shape*, it does not authenticate the caller. On the
//! WASM boundary the whole page context is the caller, so a hostile page
//! script can still declare any well-formed `"extension:<registered-id>"`
//! string and obtain that extension's registry standing at approval time.
//! Real authentication would require a host-issued capability/token; the
//! codebase has none (no token/grant issuance exists in
//! `editor-model`/`editor-application`/`editor-bevy`/`editor-wasm` ports).
//! What the ADT buys is narrower and real: no string-convention confusion
//! between kinds, fail-closed parsing of malformed/lookalike ids, one parse
//! point instead of divergent `starts_with` re-parses, and a registry check
//! performed on a typed [`ExtensionId`]. See TASK-22 notes.

use crate::extension::ExtensionId;
use crate::transaction::ChangeOrigin;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Maximum byte length of an extension/importer/agent id segment sequence.
///
/// Evidenced ids are short (`"builtin.logic-bricks.controllers"`); the cap
/// only bounds pathological inputs at the boundary.
pub const MAX_PRINCIPAL_ID_LEN: usize = 256;

/// Who authored a change, as a closed typed ADT (TASK-22).
///
/// See the module documentation for the wire format and for what parsing
/// does and does not prove at the trust boundary.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Principal {
    /// Human user gesture. Wire: `"user"`.
    User,
    /// AI agent. Wire: `"agent:<id>"` (id validated like an extension id).
    Agent(String),
    /// Built-in system/migration actor. Wire: `"system"`.
    System,
    /// Editor extension. Wire: `"extension:<id>"`.
    Extension(ExtensionId),
    /// External-source importer. Wire: `"importer:<id>"`.
    Importer(String),
    /// Unrecognized legacy wire, preserved verbatim for audit (TASK-338).
    ///
    /// Produced only by lenient deserialization ([`Principal::parse_or_unknown`])
    /// of a wire that [`Principal::parse`] rejects — bare labels such as
    /// `"keyboard"` or `"runtime:apply-back"`, malformed prefixed ids, the
    /// empty string. Carries no authority: permission seams must deny it,
    /// and its derived origin is
    /// [`ChangeOrigin::Unknown`](crate::transaction::ChangeOrigin::Unknown),
    /// never the silent `Human` default the old string reinterpretation
    /// produced.
    Unknown(String),
}

/// Why a wire string is not a valid [`Principal`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PrincipalParseError {
    /// The wire string is empty.
    #[error("principal wire string is empty")]
    Empty,
    /// The kind prefix is not one of `user`/`system` (bare) or
    /// `agent`/`extension`/`importer` (before the first `:`), or the
    /// string has no kind at all.
    #[error("unknown principal kind: {kind:?}")]
    UnknownKind {
        /// The unrecognized kind token (the whole string when bare).
        kind: String,
    },
    /// The kind is recognized but its id fails validation.
    #[error("invalid {kind} id {id:?}: {reason}")]
    InvalidId {
        /// Offending kind (`"agent"`, `"extension"`, or `"importer"`).
        kind: &'static str,
        /// The id that failed validation.
        id: String,
        /// Human-readable validation rule that failed.
        reason: &'static str,
    },
    /// The principal parses but its kind does not match the declared
    /// [`ChangeOrigin`] (declared kind vs. actor kind confusion).
    #[error(
        "principal {wire:?} is a {found} principal but origin {origin:?} requires a different kind"
    )]
    OriginMismatch {
        /// Declared origin the principal was checked against.
        origin: ChangeOrigin,
        /// The wire string that was parsed.
        wire: String,
        /// Kind of the parsed principal (`user`/`agent`/`system`/
        /// `extension`/`importer`).
        found: &'static str,
    },
}

impl Principal {
    /// Parse a wire string strictly.
    ///
    /// Accepted forms are exactly the documented wire formats: bare
    /// `"user"` / `"system"`, or `"<kind>:<id>"` with kind in
    /// {`agent`, `extension`, `importer`} and a validated id (see
    /// [`validate_principal_id`]). Everything else — empty string,
    /// unknown kinds, case lookalikes (`"Extension:x"`), surrounding or
    /// embedded whitespace, empty ids, embedded `:` separators — is
    /// rejected. This strictness is the TASK-22 falsation of the old
    /// `starts_with("extension:")` rule, which accepted `"extension:"`,
    /// `"extension: "` and `"extension:a:b"` as plugin-shaped.
    pub fn parse(wire: &str) -> Result<Self, PrincipalParseError> {
        if wire.is_empty() {
            return Err(PrincipalParseError::Empty);
        }
        match wire {
            "user" => return Ok(Self::User),
            "system" => return Ok(Self::System),
            _ => {}
        }
        let Some((kind, id)) = wire.split_once(':') else {
            return Err(PrincipalParseError::UnknownKind {
                kind: wire.to_string(),
            });
        };
        match kind {
            "agent" => Ok(Self::Agent(validate_principal_id("agent", id)?)),
            "extension" => Ok(Self::Extension(ExtensionId::new(validate_principal_id(
                "extension",
                id,
            )?))),
            "importer" => Ok(Self::Importer(validate_principal_id("importer", id)?)),
            other => Err(PrincipalParseError::UnknownKind {
                kind: other.to_string(),
            }),
        }
    }

    /// Parse a wire string and require its kind to match the declared
    /// [`ChangeOrigin`].
    ///
    /// - `Human` requires [`Principal::User`], `Agent` requires
    ///   [`Principal::Agent`], `Migration` requires [`Principal::System`],
    ///   `Plugin` requires [`Principal::Extension`], `Importer` requires
    ///   [`Principal::Importer`].
    /// - `Recipe` accepts the non-privileged principals (`User`, `Agent`,
    ///   `System`): there is no in-tree `Recipe` pending producer, and
    ///   extension-authored recipes travel as `Plugin`. Extension/importer
    ///   standing under `Recipe` is rejected.
    /// - `RuntimeApplyBack` accepts nothing: its sole evidenced wire actor
    ///   (`"runtime:apply-back"`, produced internally by
    ///   `create_apply_back_change_set_wasm`) is not a `Principal` and
    ///   carries no extension/importer standing; the WASM submit seam
    ///   special-cases that one legacy pair before calling this.
    ///
    /// A declared origin therefore cannot cross kinds: a `Human` change-set
    /// whose actor parses as `extension:<id>` is rejected here, as is a
    /// `Plugin` change-set whose actor is `"user"`.
    pub fn parse_for_origin(
        origin: &ChangeOrigin,
        wire: &str,
    ) -> Result<Self, PrincipalParseError> {
        let principal = Self::parse(wire)?;
        if principal.matches_origin(origin) {
            Ok(principal)
        } else {
            Err(PrincipalParseError::OriginMismatch {
                origin: origin.clone(),
                wire: wire.to_string(),
                found: principal.kind(),
            })
        }
    }

    /// Lenient parse for legacy/persisted wires (TASK-338): a wire that
    /// [`Principal::parse`] strictly accepts yields that variant; anything
    /// else yields [`Principal::Unknown`] with the raw wire preserved
    /// verbatim, so an unrecognized actor round-trips and stays visible in
    /// the audit trace instead of being silently re-attributed. This never
    /// grants standing: [`Principal::parse`] / [`Principal::parse_for_origin`]
    /// remain the strict gates at trust boundaries.
    pub fn parse_or_unknown(wire: &str) -> Self {
        Self::parse(wire).unwrap_or_else(|_| Self::Unknown(wire.to_string()))
    }

    /// Whether this principal is the audit-only [`Principal::Unknown`]
    /// (legacy wire preserved without authority).
    pub fn is_unknown(&self) -> bool {
        matches!(self, Self::Unknown(_))
    }

    /// Whether this principal's kind agrees with `origin` — the typed
    /// counterpart of [`Principal::parse_for_origin`]'s table (TASK-338),
    /// for values already carried as [`Principal`]. `Unknown` agrees with
    /// nothing.
    pub fn matches_origin(&self, origin: &ChangeOrigin) -> bool {
        match (origin, self) {
            (ChangeOrigin::Human, Self::User) => true,
            (ChangeOrigin::Agent, Self::Agent(_)) => true,
            (ChangeOrigin::Migration, Self::System) => true,
            (ChangeOrigin::Plugin, Self::Extension(_)) => true,
            (ChangeOrigin::Importer, Self::Importer(_)) => true,
            (ChangeOrigin::Recipe, Self::User | Self::Agent(_) | Self::System) => true,
            _ => false,
        }
    }

    /// Construct an [`Principal::Extension`] from a bare extension id,
    /// validating it with the same rules as [`Principal::parse`].
    ///
    /// Used by `submit_plugin_change_set_wasm`, whose wire input is the
    /// bare id (the `extension:` prefix is added by the seam).
    pub fn extension(id: &str) -> Result<Self, PrincipalParseError> {
        Ok(Self::Extension(ExtensionId::new(validate_principal_id(
            "extension",
            id,
        )?)))
    }

    /// Construct a [`Principal::Importer`] from a bare importer id,
    /// validating it with the same rules as [`Principal::parse`].
    pub fn importer(id: &str) -> Result<Self, PrincipalParseError> {
        Ok(Self::Importer(validate_principal_id("importer", id)?))
    }

    /// Construct a [`Principal::Agent`] from a bare agent id, validating
    /// it with the same rules as [`Principal::parse`].
    pub fn agent(id: &str) -> Result<Self, PrincipalParseError> {
        Ok(Self::Agent(validate_principal_id("agent", id)?))
    }

    /// The canonical wire string (identical to the historical format).
    pub fn to_wire(&self) -> String {
        match self {
            Self::User => "user".to_string(),
            Self::Agent(id) => format!("agent:{id}"),
            Self::System => "system".to_string(),
            Self::Extension(id) => format!("extension:{id}"),
            Self::Importer(id) => format!("importer:{id}"),
            Self::Unknown(raw) => raw.clone(),
        }
    }

    /// The [`ChangeOrigin`] this principal canonically originates.
    ///
    /// This is the exact inverse of [`Principal::parse_for_origin`] for
    /// the five principal-bearing origins. (Seams may retain legacy
    /// fallbacks for non-principal bare labels; see `editor-bevy`
    /// dispatch.)
    pub fn origin(&self) -> ChangeOrigin {
        match self {
            Self::User => ChangeOrigin::Human,
            Self::Agent(_) => ChangeOrigin::Agent,
            Self::System => ChangeOrigin::Migration,
            Self::Extension(_) => ChangeOrigin::Plugin,
            Self::Importer(_) => ChangeOrigin::Importer,
            Self::Unknown(_) => ChangeOrigin::Unknown,
        }
    }

    /// The wire kind token of this principal.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Agent(_) => "agent",
            Self::System => "system",
            Self::Extension(_) => "extension",
            Self::Importer(_) => "importer",
            Self::Unknown(_) => "unknown",
        }
    }

    /// Whether `wire` *attempts* a prefixed kind (`extension`, `importer`,
    /// or `agent`) in any case/whitespace disguise.
    ///
    /// Used by seams with a legacy fallback for bare labels (e.g. direct
    /// dispatch, where `"keyboard"` is a legitimate human authorship): a
    /// string that attempts a prefixed kind but fails strict parsing is a
    /// malformed authority claim and must be rejected, never downgraded.
    /// Leading whitespace and kind-token case are ignored for detection
    /// (`" Extension:x"`, `"EXTENSION:x"` are lookalikes); the id part is
    /// not inspected here.
    pub fn is_privileged_lookalike(wire: &str) -> bool {
        let trimmed = wire.trim_start();
        let Some((kind, _)) = trimmed.split_once(':') else {
            return false;
        };
        matches!(
            kind.trim_end().to_ascii_lowercase().as_str(),
            "extension" | "importer" | "agent"
        )
    }
}

impl std::fmt::Display for Principal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.to_wire())
    }
}

impl Serialize for Principal {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_wire())
    }
}

impl<'de> Deserialize<'de> for Principal {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        // Lenient load (TASK-338): historical string wires map to their
        // typed variant; any other wire is preserved as `Unknown(raw)` so
        // persisted documents keep loading without erasing provenance.
        // Strictness lives in `Principal::parse`, still applied at every
        // permission seam before a principal gains any standing.
        let wire = String::deserialize(deserializer)?;
        Ok(Principal::parse_or_unknown(&wire))
    }
}

/// Validate a bare principal id (the part after `"<kind>:"`).
///
/// Rules, evidenced by every in-tree id (`builtin.logic-bricks.controllers`,
/// `builtin.aseprite`, `com.example.test`, `test-plugin`, `gpt-4o`,
/// `code-writer`):
///
/// - non-empty and at most [`MAX_PRINCIPAL_ID_LEN`] bytes;
/// - ASCII letters/digits plus `.`, `-`, `_` only — this rejects
///   whitespace/control tricks, embedded `:`/`/`/`\` separators, and
///   non-ASCII lookalike glyphs;
/// - dot-separated segments are non-empty and neither start nor end with
///   `-` (the reverse-domain shape of evidenced ids).
fn validate_principal_id(kind: &'static str, id: &str) -> Result<String, PrincipalParseError> {
    let invalid = |reason: &'static str| PrincipalParseError::InvalidId {
        kind,
        id: id.to_string(),
        reason,
    };
    if id.is_empty() {
        return Err(invalid("id must not be empty"));
    }
    if id.len() > MAX_PRINCIPAL_ID_LEN {
        return Err(invalid("id exceeds 256 bytes"));
    }
    if !id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return Err(invalid("id contains characters outside [A-Za-z0-9._-]"));
    }
    for segment in id.split('.') {
        if segment.is_empty() {
            return Err(invalid("id contains an empty dot segment"));
        }
        if segment.starts_with('-') || segment.ends_with('-') {
            return Err(invalid("id segment must not start or end with '-'"));
        }
    }
    Ok(id.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::CommandMetadata;
    use std::hash::Hash;
    use std::hash::Hasher;

    fn hash_of(bytes: &[u8]) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        bytes.hash(&mut h);
        h.finish()
    }

    #[test]
    fn legacy_authorship_wires_roundtrip_to_typed_principals() {
        for (wire, expected) in [
            ("user", Principal::User),
            (
                "agent:code-writer",
                Principal::Agent("code-writer".to_string()),
            ),
            ("system", Principal::System),
            (
                "extension:com.example.test",
                Principal::Extension(ExtensionId::new("com.example.test")),
            ),
            (
                "importer:builtin.ldtk",
                Principal::Importer("builtin.ldtk".to_string()),
            ),
        ] {
            let loaded: Principal = serde_json::from_str(&format!("\"{wire}\"")).unwrap();
            assert_eq!(loaded, expected, "wire {wire}");
            assert_eq!(loaded.to_wire(), wire);
            assert_eq!(
                serde_json::to_string(&loaded).unwrap(),
                format!("\"{wire}\"")
            );
        }
    }

    #[test]
    fn legacy_command_metadata_json_loads_and_reserializes_identically() {
        // TASK-338 AC1/AC3: the three historical string forms load to the
        // typed equivalent, re-serialize byte-identically, and therefore
        // keep any history sum taken over the serialized bytes stable.
        for wire in ["user", "agent:x", "system"] {
            let old = format!("{{\"authorship\":\"{wire}\",\"timestamp\":5}}");
            let loaded: CommandMetadata = serde_json::from_str(&old).unwrap();
            assert_eq!(loaded.authorship.to_wire(), wire);
            assert_eq!(
                serde_json::to_string(&loaded).unwrap(),
                old,
                "byte-stable for {wire}"
            );
            let typed = CommandMetadata {
                authorship: Principal::parse_or_unknown(wire),
                timestamp: 5,
                rationale: None,
            };
            assert_eq!(
                hash_of(serde_json::to_string(&loaded).unwrap().as_bytes()),
                hash_of(serde_json::to_string(&typed).unwrap().as_bytes()),
                "history sum stable old==new for {wire}"
            );
        }
    }

    #[test]
    fn unknown_actor_is_explicit_never_human() {
        // TASK-338 AC2: an unrecognized actor preserves its raw wire and
        // derives `ChangeOrigin::Unknown` — never a silent `Human`.
        for wire in [
            "keyboard",
            "runtime:apply-back",
            "agent:",
            "Extension:x",
            "",
            "mystery-actor",
        ] {
            let loaded: Principal = serde_json::from_str(&format!("\"{wire}\"")).unwrap();
            assert_eq!(
                loaded,
                Principal::Unknown(wire.to_string()),
                "wire {wire:?}"
            );
            assert_eq!(loaded.to_wire(), wire, "raw preserved verbatim");
            assert_eq!(loaded.origin(), ChangeOrigin::Unknown, "wire {wire:?}");
            assert_ne!(loaded.origin(), ChangeOrigin::Human);
            assert!(
                Principal::parse(wire).is_err(),
                "strict parse still rejects {wire:?}"
            );
            assert!(!loaded.matches_origin(&ChangeOrigin::Human));
        }
        assert_eq!(Principal::User.origin(), ChangeOrigin::Human);
        assert_eq!(
            Principal::Agent("a".to_string()).origin(),
            ChangeOrigin::Agent
        );
        assert_eq!(Principal::System.origin(), ChangeOrigin::Migration);
    }
}
