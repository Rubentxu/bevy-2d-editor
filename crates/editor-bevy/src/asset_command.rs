//! Asset Command surface for Scene Asset Authoring mode.
//!
//! TASK-23 (H2.4-parallel, mirrors TASK-14): the pure application logic
//! (`apply`, `set_field_path_vec`, and `AssetProcessorApply`) moved to
//! `editor_model::asset_operation_log` so asset/undo mutations compile and
//! test without Bevy linkage. The command enum, error type, log entry, and
//! operation log were already canonical there since H2.4. This module is
//! now a re-export shim so existing `crate::asset_command::*` call sites
//! (transaction_bridge, wasm_tile, wasm_auto_layer, lib undo/redo) are
//! unchanged.

pub use editor_model::asset_operation_log::{
    AssetApplyCommandFn, AssetCommand, AssetCommandError, AssetLogEntry, AssetOperationLog,
    AssetProcessorApply, apply, set_field_path_vec,
};
