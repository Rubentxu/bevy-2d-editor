//! Wire DTOs that cross the editor WASM boundary.
//!
//! The former capability traits (SceneApi, WorldApi, LogicApi, ...)
//! are deleted (TASK-277): they never had a production implementation
//! — real operations run through the free-function dispatch in
//! editor-wasm/editor-bevy and the `SceneService` scene-CLI dispatch
//! in editor-application, which [`crate::inventory`] enumerates as
//! the single contract per operation. Keeping unreachable trait
//! declarations next to that dispatch was a second contract for the
//! same operations (audit-2026-12, high finding 2).
//!
//! What remains are the DTOs production actually serializes over the
//! boundary: editor-bevy's world bridge functions return
//! [`WorldSummary`] JSON and its topology validation
//! (`validate_world_topology_wasm`) emits [`TopologyIssue`]s.
//! Model-owned types (RuntimeDelta, ValidationReport, ...) are
//! defined in editor-model and are not re-exported here (TASK-276
//! single definition).

use editor_model::world::{LayoutPolicy, WorldId, WorldLevelRef, WorldLink};

/// Snapshot of a world for the canvas / frontend consumption.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WorldSummary {
    pub id: WorldId,
    pub world_id: String,
    pub name: String,
    pub layout_policy: LayoutPolicy,
    pub levels: Vec<WorldLevelRef>,
    pub links: Vec<WorldLink>,
    pub current_version: u32,
    pub updated_at: u64,
}

/// Issue code for topology validation errors.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TopologyIssueCode {
    /// Level unreachable from the world entry.
    Unreachable,
    /// Reciprocal link mismatch (A→B but B has no link to A).
    InvalidReciprocal,
    /// LDtk neighbour reference points to a level not in the world.
    MissingNeighbour,
    /// WorldLevelRef.asset_ref does not resolve in SceneAssetCatalog.
    MissingLevelRef,
    /// Cycle detected in the world's link graph (new in GRAPH-005).
    Cycle,
}

/// Severity level for topology issues.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TopologySeverity {
    Warning,
    Error,
}

/// A single topology validation issue.
///
/// LDtk-faithful severity matrix:
/// - `Unreachable` → Warning
/// - `InvalidReciprocal` → Warning
/// - `MissingNeighbour` → Warning
/// - `MissingLevelRef` → Error
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TopologyIssue {
    pub code: TopologyIssueCode,
    pub world_id: String,
    pub level_id: Option<String>,
    pub link_id: Option<String>,
    pub severity: TopologySeverity,
    pub message: String,
}
