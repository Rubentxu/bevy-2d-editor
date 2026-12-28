//! Dispatch error types for the WASM boundary.
//! Replaces JsValue return type from dispatch_command_via_kernel.

use editor_model::error_code::ErrorCode;
use thiserror::Error;

#[derive(Error, Debug, Clone)]
pub enum DispatchError {
    #[error("command validation failed: {0}")]
    ValidationFailed(String),
    #[error("command execution failed: {0}")]
    ExecutionFailed(String),
    #[error("kernel error: {0}")]
    KernelError(String),
    #[error("permission denied: {0}")]
    PermissionDenied(String),
    /// WorldDocument has reached the documented 100-level cap.
    #[error("workspace too large: {0} levels (max 100)")]
    WorkspaceTooLarge(usize),
    /// `WorldLevelRef.asset_ref` does not resolve in `SceneAssetCatalog`.
    #[error("missing level reference: asset_ref '{0}' not in catalog")]
    MissingLevelRef(String),
}

/// Typed WASM-throw string for direct bindings that do not ride
/// command dispatch (e.g. `load_project`, TASK-709): the shared
/// `{code, message}` JSON shape every service `error_object()`
/// produces (TASK-336), so the frontend branches on the stable
/// [`ErrorCode`] wire string — never on message text. The message
/// rides verbatim: human text surfaces (toasts, localization) keep
/// reading exactly what they read before codes existed.
pub fn typed_error_string(code: ErrorCode, message: &str) -> String {
    serde_json::json!({ "code": code, "message": message }).to_string()
}

impl DispatchError {
    /// Stable machine-readable code, shared by every surface
    /// (TASK-336): the typed counterpart of the Display text.
    pub fn code(&self) -> ErrorCode {
        match self {
            DispatchError::ValidationFailed(_) => ErrorCode::DispatchValidationFailed,
            DispatchError::ExecutionFailed(_) => ErrorCode::DispatchExecutionFailed,
            DispatchError::KernelError(_) => ErrorCode::DispatchKernelError,
            DispatchError::PermissionDenied(_) => ErrorCode::PermissionDenied,
            DispatchError::WorkspaceTooLarge(_) => ErrorCode::WorkspaceTooLarge,
            DispatchError::MissingLevelRef(_) => ErrorCode::MissingLevelRef,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ErrorCode, typed_error_string};

    /// TASK-709 AC1: the load gate's three failure kinds carry
    /// distinct stable codes — first-run absence is never confused
    /// with a corrupt stored project or a store IO failure — and
    /// every code is declared in the `ErrorCode::ALL` vocabulary
    /// the wire-contract golden publishes.
    #[test]
    fn load_gate_categories_carry_distinct_declared_codes() {
        let cases = [
            (ErrorCode::NoSavedProject, "project.json not found"),
            (ErrorCode::InvalidFormat, "Parse error: expected value"),
            (ErrorCode::StoreError, "OPFS read failed"),
            (ErrorCode::UnsupportedVersion, "unsupported version: 99"),
        ];
        let mut wires = Vec::new();
        for (code, _message) in cases {
            wires.push(code.as_str());
            assert_eq!(
                ErrorCode::from_code(code.as_str()),
                Some(code),
                "code must be declared in ErrorCode::ALL: {}",
                code.as_str()
            );
        }
        let mut sorted = wires.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(
            sorted.len(),
            wires.len(),
            "load-gate codes must be pairwise distinct: {wires:?}"
        );
    }

    /// TASK-709 AC3: the typed throw keeps the historical message
    /// byte-identical (text surfaces and localization unchanged)
    /// under the stable wire code, in the shared `{code, message}`
    /// shape the frontend parser (`parseTypedWasmError`) reads.
    #[test]
    fn typed_error_string_keeps_message_verbatim_under_wire_code() {
        let absence = typed_error_string(ErrorCode::NoSavedProject, "project.json not found");
        let parsed: serde_json::Value =
            serde_json::from_str(&absence).expect("typed throw is JSON");
        assert_eq!(parsed["code"], "no_saved_project");
        assert_eq!(parsed["message"], "project.json not found");

        let corrupt = typed_error_string(
            ErrorCode::InvalidFormat,
            "Parse error: expected value at line 1",
        );
        let parsed: serde_json::Value =
            serde_json::from_str(&corrupt).expect("typed throw is JSON");
        assert_eq!(parsed["code"], "invalid_format");
        assert_eq!(parsed["message"], "Parse error: expected value at line 1");

        let io = typed_error_string(ErrorCode::StoreError, "QuotaExceededError");
        let parsed: serde_json::Value = serde_json::from_str(&io).expect("typed throw is JSON");
        assert_eq!(parsed["code"], "store_error");
        assert_eq!(parsed["message"], "QuotaExceededError");
    }
}
