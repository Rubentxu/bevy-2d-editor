//! Project-wide validation issue types (H2.4 Asset Family collapse).
//!
//! Moved from `editor-bevy::lib` so the asset session state in
//! `editor_model::AssetSessionState` can hold `Vec<ValidationIssue>` without
//! `editor_model` depending on `editor-bevy`. This mirrors the H2.3 pattern
//! for `OperationLog` and `AssetOperationLog`.

#![allow(missing_docs)]

use serde::{Deserialize, Serialize};

/// A single project-wide validation issue surfaced by the editor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValidationIssue {
    /// Unique identifier for this issue (stable across polls).
    pub id: String,
    /// Error = blocks save/export. Warning = non-fatal. Info = advisory.
    pub severity: ValidationSeverity,
    /// Which subsystem generated this issue.
    pub category: ValidationCategory,
    /// Machine-readable issue code (e.g. "orphaned_index", "missing_entity").
    pub code: String,
    /// Human-readable description.
    pub message: String,
    /// StableId of the affected entity, if applicable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub affected_entity_id: Option<String>,
    /// asset_id of the affected asset, if applicable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub affected_asset_id: Option<String>,
    /// scene_id of the affected scene, if applicable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub affected_scene_id: Option<String>,
    /// Component type_id of the affected field (TASK-787): the TS
    /// view already carried this optional field, but the Rust
    /// producer never serialized it, so Inspector field focus
    /// could not fire for WASM issues.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub affected_component_type_id: Option<String>,
    /// Dotted field path of the affected field (TASK-787).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub affected_field_path: Option<String>,
    /// Typed reference (`kind:id`) of the resource the diagnostic
    /// points at (TASK-787): the missing target of a dangling
    /// reference, else the holder artifact. This is the reference
    /// the view's "go to source" opens; absent means the view must
    /// not navigate anywhere on this issue's behalf.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_ref: Option<String>,
    /// Typed reference (`kind:id`) of the artifact that holds the
    /// broken reference (TASK-787), when distinct from the resource.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holder_ref: Option<String>,
    /// Revision token of the diagnosed document/session state
    /// (TASK-787): the same token the agentic doctor query reports
    /// for the same document bytes, so agent and view provably
    /// describe one diagnosis of one revision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    /// Measured cause trail (TASK-787): the finding's evidence,
    /// copied verbatim from the doctor so the view never paraphrases
    /// a different cause than the agent query reports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
}

/// Severity classification for [`ValidationIssue`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ValidationSeverity {
    Error,
    Warning,
    Info,
}

/// Subsystem that generated a [`ValidationIssue`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ValidationCategory {
    Catalog,
    Override,
    Export,
    Schema,
    Dirty,
    Logic,
    /// Issues produced during external source import (ADR-0041).
    Import,
    /// Other categories the editor does not classify further.
    #[serde(other)]
    Other,
}
