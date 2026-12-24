//! Operation Log for the Bevy 2D Editor.
//!
//! The canonical reversible history of typed editor commands, used for undo/redo
//! and future agent auditing (Hito 0 §6.4, CONTEXT.md).
//!
//! As of H2.3 the implementation lives in `editor_model::operation_log` so that
//! both the editor-application layer and the Bevy layer can share the same types
//! without `editor-bevy` having to expose its `processor::apply` callback. Bevy
//! supplies an `ApplyCommandFn` impl (see `ProcessorApply` below) that the log
//! uses to apply/inverse commands during undo/redo.
//!
//! Re-exports keep `crate::operation_log::*` working unchanged for downstream
//! call sites (scene_session.rs, scenes.rs, processor.rs, transaction_bridge.rs).

pub use editor_model::operation_log::{
    ApplyCommandFn, DEFAULT_MAX_LOG_SIZE, LogEntry, OperationLog, OperationLogError,
};

use crate::document::SceneDocument;
use editor_model::command::{Command, CommandError};

/// Bevy-side adapter that delegates to `crate::processor::apply` so the
/// canonical OperationLog (in editor_model) can apply commands without taking
/// a hard dependency on the Bevy processor module.
///
/// Used by Bevy code paths that need to perform undo/redo while keeping the
/// processor as the single authority on command application semantics.
///
/// TASK-375: the real-apply adapter wires the composition root's
/// project store into the processor context, so store-effect ops
/// (gallery scene files) create/remove their file through the same
/// processor authority as document ops. When no store is wired the
/// context stays store-less and those ops fail typed.
#[derive(Debug, Default, Clone, Copy)]
pub struct ProcessorApply;

impl ApplyCommandFn for ProcessorApply {
    fn apply(&self, doc: &mut SceneDocument, cmd: &Command) -> Result<Command, CommandError> {
        let ctx = crate::processor::ProcessorContext::empty()
            .with_project_store(crate::ports_bridge::with_project_store());
        crate::processor::apply_with_context(doc, cmd, &ctx)
    }
}

/// Store-less twin for preview/trial application (TASK-375): applying
/// a proposal to a cloned document for inspection must write
/// nothing, so gallery scene-file ops fail typed here instead of
/// materializing their file during a discardable preview. Real
/// apply/undo/redo paths use [`ProcessorApply`] above.
#[derive(Debug, Default, Clone, Copy)]
pub struct ProcessorPreviewApply;

impl ApplyCommandFn for ProcessorPreviewApply {
    fn apply(&self, doc: &mut SceneDocument, cmd: &Command) -> Result<Command, CommandError> {
        crate::processor::apply(doc, cmd)
    }
}
