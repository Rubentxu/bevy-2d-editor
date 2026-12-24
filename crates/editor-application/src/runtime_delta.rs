//! Apply-back policy + scope types (ADR-0042, ADR-0050, TASK-276).
//!
//! `ApplyBackPolicy` and `ApplyBackScope` are defined canonically once in
//! `editor-model::schema` and re-exported here; there is no mirror enum in
//! this crate. `RuntimeDelta` likewise lives canonically in `editor-model`
//! so Bevy systems can write to `EditorSession.runtime_delta_buffer`
//! through the `EditorSessionPort` trait without importing
//! `editor-application`.

pub use editor_model::RuntimeDelta;
pub use editor_model::schema::{ApplyBackPolicy, ApplyBackScope};

/// Maximum number of deltas in `EditorSession.runtime_delta_buffer` (v0.90 PR6).
///
/// Defined canonically in `editor-model::runtime_delta` (next to
/// [`RuntimeDelta`], TASK-284) and re-exported here so existing
/// `crate::runtime_delta::RUNTIME_DELTA_BUFFER_CAP` paths keep working.
pub use editor_model::RUNTIME_DELTA_BUFFER_CAP;
