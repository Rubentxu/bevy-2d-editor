//! editor-protocol: Wire-types and the capability inventory for the Bevy 2D Editor.
//!
//! This crate contains the types and traits that cross the WASM boundary between
//! the editor frontend (WASM) and the editor backend (editor-bevy).
//!
//! ## Design
//! - No bevy dependency (B7 assertion)
//! - No WASM FFI crate imports
//! - Serialization-first: all types are serde-serializable
//!
//! ## Contents
//! - `capabilities.rs`: WASM wire DTOs used in production (WorldSummary, TopologyIssue)
//! - `inventory.rs`: executable capability inventory (TASK-171)
//! - `dispatch_error.rs`: DispatchError enum for the WASM boundary
//! - `re_exports.rs`: Re-exports from editor_model for WASM-boundary types

pub mod capabilities;
pub mod dispatch_error;
pub mod inventory;
pub mod lenses;
pub mod re_exports;

// Re-export commonly used types at the crate root for convenience.
pub use capabilities::*;
pub use dispatch_error::DispatchError;
/// TASK-336: the single stable error-code vocabulary. The
/// canonical definition lives in `editor-model` (the crate-graph
/// root; this crate depends on it) and is re-exported here so
/// every surface names it `editor_protocol::ErrorCode`.
pub use editor_model::error_code::ErrorCode;
/// TASK-704: the single `game.plan` diagnostic vocabulary lives
/// in `editor-model` (target-neutral, so the wasm32 lane uses the
/// same types as native) and is re-exported here so wire
/// consumers (MCP / Code Mode plan calls) name it
/// `editor_protocol::PlanDiagnostic*` without importing the
/// native-only `doctor::game_plan` surface.
pub use editor_model::plan_diagnostic::{
    PlanDiagnostic, PlanDiagnosticKind, PlanDiagnosticSeverity,
};
pub use inventory::{
    CAPABILITIES, CapabilityAbsence, CapabilityChannelView, CapabilityConsultation,
    CapabilityConsultationRequest, CapabilityEffect, CapabilityEntry, CapabilityInventoryFile,
    CapabilityPassport, CapabilityStatus, CapabilitySurface, CheckedEffect, CheckedOutcome,
    ConsultedCapability, EvidenceStatus, INVENTORY_VERSION, MCP_NOT_APPLICABLE_PREFIX,
    SessionAvailability, capability_absence, capability_consultation_absence,
    channel_coverage_errors, channel_view, consult_capabilities, derived_codemode_tools,
    derived_mcp_tools, derived_webmcp_tools, inventory_file, inventory_json, mcp_tool_name_for,
    passport_by_id, passport_for, passport_mcp_not_applicable, passports, validate_passports,
    webmcp_tool_name_for,
};
pub use lenses::{
    DEFAULT_LENS_LIMIT, LENS_DESCRIPTORS, LensDescriptor, LensItem, LensKind, LensQuery,
    LensResult, MAX_LENS_LIMIT, ProjectedComponent, query_lens, resolve_item,
};
