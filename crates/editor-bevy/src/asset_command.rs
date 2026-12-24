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
    AssetProcessorApply, apply, apply_with_user_schemas, set_field_path_vec,
};

/// Schema-aware `AssetApplyCommandFn` for the GUI undo/redo path
/// (TASK-278): carries the explicitly wired user-schema registry
/// (from the installed composition root via
/// [`crate::ports_bridge`]) into the model's
/// [`apply_with_user_schemas`], so replayed `AddComponent` /
/// `SetComponentValue` commands materialize schema defaults exactly
/// as the original dispatch did instead of relying on the retired
/// ambient port cell. `None` (no registry wired) behaves like the
/// plain model `apply`.
pub struct SchemasAwareApply(
    pub Option<
        std::sync::Arc<std::sync::Mutex<dyn editor_model::ports::UserSchemaRegistryPort>>,
    >,
);

impl AssetApplyCommandFn for SchemasAwareApply {
    fn apply(
        &self,
        doc: &mut editor_model::SceneAssetDocument,
        cmd: &AssetCommand,
    ) -> Result<AssetCommand, AssetCommandError> {
        apply_with_user_schemas(doc, cmd, self.0.as_ref())
    }
}
