//! `game.plan` diagnostic vocabulary (TASK-704): the single,
//! target-neutral home of [`PlanDiagnostic`], [`PlanDiagnosticKind`]
//! and [`PlanDiagnosticSeverity`].
//!
//! These pure serde types used to live in
//! `editor_application::doctor::game_plan`, a module gated
//! `cfg(not(target_arch = "wasm32"))`. The wasm32 build of
//! `editor-bevy` therefore carried a field-identical mirror copy
//! in `player_presentation` (TASK-591), so the same wire
//! vocabulary was defined twice and could drift between targets.
//! The vocabulary now lives here, in the crate-graph root that
//! both `editor-application` and `editor-bevy` already depend on
//! unconditionally: `doctor::game_plan` re-exports the three
//! names (existing native paths are unchanged) and
//! `player_presentation` imports/re-exports the same types on
//! every target — no mirror, no `doctor` filesystem import from
//! wasm.
//!
//! The wire contract is unchanged: field names/order, serde
//! defaults and the snake_case tokens are exactly the ones the
//! native plan and its MCP/Code Mode consumers already emit.
//! Severity and blocking are derived from the kind in the single
//! mapping point ([`PlanDiagnosticKind::severity`] and
//! [`PlanDiagnostic::new`]), so `code`/`severity`/`blocking` can
//! never disagree for a constructed diagnostic.

use serde::{Deserialize, Serialize};

/// Diagnostic severity: blocking error versus cosmetic warning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanDiagnosticSeverity {
    /// Blocking error: distribution must not proceed.
    Error,
    /// Cosmetic warning: semantics are dropped or noted, but the
    /// plan stays distributable.
    Warning,
}

/// Navigable plan diagnostic kind (stable snake_case tokens).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanDiagnosticKind {
    /// A `rust-controller` node (or an unknown logic node type)
    /// has no supported implementation in the template.
    UnsupportedController,
    /// A referenced graphic/audio format cannot be consumed.
    UnsupportedGraphic,
    /// A component type has no schema (plugin not installed).
    UnsupportedPlugin,
    /// A referenced file does not exist in the snapshot.
    MissingFile,
    /// A document does not parse or its version is unsupported.
    IncompatibleFormat,
    /// A scene/entity/asset/graph/schema id is declared twice.
    DuplicateId,
    /// Authoring semantics that export drops (editorial-only
    /// components, orphaned overrides, stale asset pins).
    SemanticLoss,
    /// The profile destination has no player template.
    MissingTemplate,
    /// The declared start scene does not resolve.
    InvalidStartScene,
    /// A discovered scene is not part of the ordered plan.
    UnreachableScene,
}

impl PlanDiagnosticKind {
    /// Every declared kind, in declaration order. The tests pin
    /// each one's wire token, severity mapping and serde
    /// round-trip against this list.
    pub const ALL: &'static [PlanDiagnosticKind] = &[
        PlanDiagnosticKind::UnsupportedController,
        PlanDiagnosticKind::UnsupportedGraphic,
        PlanDiagnosticKind::UnsupportedPlugin,
        PlanDiagnosticKind::MissingFile,
        PlanDiagnosticKind::IncompatibleFormat,
        PlanDiagnosticKind::DuplicateId,
        PlanDiagnosticKind::SemanticLoss,
        PlanDiagnosticKind::MissingTemplate,
        PlanDiagnosticKind::InvalidStartScene,
        PlanDiagnosticKind::UnreachableScene,
    ];

    /// Stable snake_case token (the serde spelling).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnsupportedController => "unsupported_controller",
            Self::UnsupportedGraphic => "unsupported_graphic",
            Self::UnsupportedPlugin => "unsupported_plugin",
            Self::MissingFile => "missing_file",
            Self::IncompatibleFormat => "incompatible_format",
            Self::DuplicateId => "duplicate_id",
            Self::SemanticLoss => "semantic_loss",
            Self::MissingTemplate => "missing_template",
            Self::InvalidStartScene => "invalid_start_scene",
            Self::UnreachableScene => "unreachable_scene",
        }
    }

    /// Severity of this kind: errors block, warnings do not.
    pub fn severity(self) -> PlanDiagnosticSeverity {
        match self {
            Self::SemanticLoss | Self::UnreachableScene => PlanDiagnosticSeverity::Warning,
            _ => PlanDiagnosticSeverity::Error,
        }
    }
}

/// One navigable diagnostic: where it is, what it references and
/// how to fix it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanDiagnostic {
    /// Diagnostic kind.
    pub kind: PlanDiagnosticKind,
    /// Panic-free serde alias of the kind token (same snake_case).
    pub code: String,
    /// Severity (`"error"` blocking, `"warning"` cosmetic).
    pub severity: PlanDiagnosticSeverity,
    /// Whether this diagnostic blocks distribution.
    pub blocking: bool,
    /// Store path of the declaring file, when applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_path: Option<String>,
    /// In-file reference of the declaration, when applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_ref: Option<String>,
    /// Referenced target (id, path or format), when applicable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    /// Human/agent-readable explanation.
    pub message: String,
    /// Concrete remediation hint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

impl PlanDiagnostic {
    /// Build one diagnostic with `code`, severity and blocking
    /// derived from the kind — the single mapping point every
    /// producer (native plan resolution, player presentation)
    /// constructs through.
    pub fn new(
        kind: PlanDiagnosticKind,
        origin_path: Option<&str>,
        origin_ref: Option<&str>,
        reference: Option<String>,
        message: impl Into<String>,
        hint: Option<String>,
    ) -> Self {
        let severity = kind.severity();
        Self {
            kind,
            code: kind.as_str().to_string(),
            severity,
            blocking: matches!(severity, PlanDiagnosticSeverity::Error),
            origin_path: origin_path.map(str::to_string),
            origin_ref: origin_ref.map(str::to_string),
            reference,
            message: message.into(),
            hint,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    // TASK-704 AC2: every variant keeps its wire token, severity
    // mapping and serde spelling — one definition, so native and
    // wasm32 cannot diverge.
    #[test]
    fn all_kinds_keep_token_severity_and_wire() {
        let mut tokens = BTreeSet::new();
        for kind in PlanDiagnosticKind::ALL {
            let wire = kind.as_str();
            assert!(tokens.insert(wire), "duplicate token: {wire}");
            assert_eq!(
                serde_json::to_string(kind).expect("kind serializes"),
                format!("\"{wire}\""),
                "serde spelling: {wire}"
            );
            let parsed: PlanDiagnosticKind =
                serde_json::from_str(&format!("\"{wire}\"")).expect("kind deserializes");
            assert_eq!(parsed, *kind, "serde round-trip: {wire}");
            let expected_severity = match kind {
                PlanDiagnosticKind::SemanticLoss | PlanDiagnosticKind::UnreachableScene => {
                    PlanDiagnosticSeverity::Warning
                }
                _ => PlanDiagnosticSeverity::Error,
            };
            assert_eq!(kind.severity(), expected_severity, "severity: {wire}");

            let diagnostic = PlanDiagnostic::new(
                *kind,
                Some("scenes/main.json"),
                Some("entities[Player]"),
                Some("hero.png".to_string()),
                "message",
                Some("hint".to_string()),
            );
            assert_eq!(diagnostic.code, wire, "constructor code: {wire}");
            assert_eq!(
                diagnostic.severity, expected_severity,
                "constructor severity: {wire}"
            );
            assert_eq!(
                diagnostic.blocking,
                expected_severity == PlanDiagnosticSeverity::Error,
                "constructor blocking: {wire}"
            );
            let round_trip: PlanDiagnostic =
                serde_json::from_value(serde_json::to_value(&diagnostic).unwrap()).unwrap();
            assert_eq!(round_trip, diagnostic, "diagnostic round-trip: {wire}");
        }
        assert_eq!(PlanDiagnosticKind::ALL.len(), 10);
    }

    // TASK-704 AC3 golden: a blocked plan diagnostic serializes
    // byte-identically to the pre-move native shape (field order,
    // omitted `None` fields, derived code/severity/blocking).
    #[test]
    fn blocked_diagnostic_golden() {
        let diagnostic = PlanDiagnostic::new(
            PlanDiagnosticKind::MissingTemplate,
            None,
            Some("distribution.template"),
            None,
            "profile destination has no player template",
            Some("declare distribution.template or pass --template".to_string()),
        );
        assert!(diagnostic.blocking);
        assert_eq!(
            serde_json::to_string(&diagnostic).unwrap(),
            r#"{"kind":"missing_template","code":"missing_template","severity":"error","blocking":true,"origin_ref":"distribution.template","message":"profile destination has no player template","hint":"declare distribution.template or pass --template"}"#
        );
    }

    // TASK-704 AC3 golden: a warning diagnostic stays
    // non-blocking with severity "warning".
    #[test]
    fn warning_diagnostic_golden() {
        let diagnostic = PlanDiagnostic::new(
            PlanDiagnosticKind::SemanticLoss,
            Some("scenes/main.json"),
            Some("entities[EditorOnly].components[editor.EditorOnly]"),
            Some("editor.EditorOnly".to_string()),
            "editorial-only component is dropped on export",
            Some("move the data into a shipped component or accept the loss".to_string()),
        );
        assert!(!diagnostic.blocking);
        assert_eq!(
            serde_json::to_string(&diagnostic).unwrap(),
            r#"{"kind":"semantic_loss","code":"semantic_loss","severity":"warning","blocking":false,"origin_path":"scenes/main.json","origin_ref":"entities[EditorOnly].components[editor.EditorOnly]","reference":"editor.EditorOnly","message":"editorial-only component is dropped on export","hint":"move the data into a shipped component or accept the loss"}"#
        );
    }
}
