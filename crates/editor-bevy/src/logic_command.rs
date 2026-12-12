//! Logic Command surface for Logic Graph Authoring mode.
//!
//! TASK-14 (H2.4-parallel): the pure types (`LogicCommand`,
//! `LogicOperationLog`, binding lifecycle types, and the pure `apply`
//! function) moved to `editor_model::logic_operation_log` so the
//! `EditorSession` slot (`LogicSessionState`) can own the active graph's
//! undo log and binding records. This module is now a re-export shim so
//! existing `crate::logic_command::*` call sites are unchanged.

pub use editor_model::logic_operation_log::{
    BindError, BindingId, BindingRecord, LogicCommand, LogicCommandError, LogicLogEntry,
    LogicOperation, LogicOperationLog, apply, set_field_path_vec,
};
