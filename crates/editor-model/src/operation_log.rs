//! Operation Log for the Bevy 2D Editor.
//!
//! The canonical reversible history of typed editor commands, used for undo/redo
//! and future agent auditing (Hito 0 §6.4, CONTEXT.md).
//!
//! Design:
//! - Shared `BoundedHistory` core (TASK-344): `VecDeque` storage with
//!   cursor index; FIFO eviction is `pop_front`, O(1) (TASK-309),
//!   bounded by entry count and by estimated serialized bytes
//! - Cursor -1 = before start; 0..len-1 = at entry; cursor moves on apply/undo/redo
//! - New command after undo truncates the redo branch
//! - `Batch` is stored as one entry (gesture granularity)
//! - FIFO eviction when over max_size
//!
//! Undo/redo come in two flavours (TASK-309): `undo_in_place` /
//! `redo_in_place` mutate the document in place and return only a small
//! [`HistoryReceipt`] (cursor + change id) — no whole-document clone.
//! The legacy `undo` / `redo` keep returning the post-operation document
//! snapshot solely for consumers that hand that snapshot to their own
//! caller (e.g. `SceneFocus::undo` → the WASM `undo()` JSON surface);
//! new callers that already hold `&mut SceneDocument` must use the
//! in-place path.
//!
//! H2.3: moved from `editor_bevy::operation_log` so it can live on
//! `EditorSession.active_scene.operation_log` as part of `SceneSessionState`.
//!
//! To break the dependency on `editor_bevy::processor::apply`, undo/redo now
//! take an `apply: &dyn ApplyCommandFn` callback. The Bevy side implements
//! this trait via a unit struct that delegates to `processor::apply`. Tests
//! use a `TestApply` stub. The callback pattern preserves the re-entrancy
//! contract (apply runs while the document is detached from the log borrow)
//! without leaking Bevy-specific types into editor-model.
//!
//! Doc comments will be backfilled in a follow-up; the type/method shapes
//! are otherwise identical to the prior `editor_bevy::operation_log` API.
#![allow(missing_docs)]

use crate::bounded_history::{BoundedHistory, HistoryView, estimated_serialized_bytes};
use crate::command::{Command, CommandEnvelope, CommandError, CommandMetadata};
use crate::document::SceneDocument;
use crate::principal::Principal;
use crate::transaction::ChangeOrigin;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Callback trait for applying a `Command` to a `SceneDocument`. Decouples
/// `OperationLog` from the Bevy-specific processor at the seam.
///
/// Production impl: `editor_bevy::ProcessorApply` (delegates to `processor::apply`).
/// Test impl: any unit struct that runs the command directly on the document.
pub trait ApplyCommandFn {
    /// Apply `cmd` to `doc` and return its inverse. The Bevy impl also handles
    /// pre-resolution of asset bodies via `ProcessorContext`.
    fn apply(&self, doc: &mut SceneDocument, cmd: &Command) -> Result<Command, CommandError>;
}

/// Single entry in the operation log: the forward command, its inverse, and metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogEntry {
    pub forward: Command,
    pub inverse: Command,
    pub metadata: CommandMetadata,
    /// Where the originating ChangeSet came from (ADR-0032 ChangeOrigin,
    /// typed — TASK-338; serialized as its canonical name).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ChangeOrigin>,
    /// Actor who authored the originating ChangeSet (typed authorship,
    /// TASK-338). Typically the same as `metadata.authorship`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor: Option<Principal>,
    /// ID of the ChangeSet this entry belongs to (e.g. "cmd-1234567890").
    /// Used by the ChangeWorkbench to correlate log entries with ChangeSet summaries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change_id: Option<String>,
}

impl LogEntry {
    pub fn new(
        forward: Command,
        inverse: Command,
        metadata: CommandMetadata,
        origin: Option<ChangeOrigin>,
        actor: Option<Principal>,
        change_id: Option<String>,
    ) -> Self {
        Self {
            forward,
            inverse,
            metadata,
            origin,
            actor,
            change_id,
        }
    }
}

/// Default maximum history size (number of entries).
pub const DEFAULT_MAX_LOG_SIZE: usize = 1000;

/// Append-only history with cursor-based undo/redo.
///
/// Structure and eviction (count + byte budgets, redo truncation)
/// come from the shared [`BoundedHistory`] core (TASK-344); this type
/// adds only the command application callbacks.
///
/// Constructors (TASK-433): `Default` equals [`new`](Self::new) — a
/// `default()`-constructed log retains entries up to the canonical
/// budgets. (The former derived `Default` delegated to the core's
/// zero budgets and silently discarded every recorded entry.) Use
/// [`disabled`](Self::disabled) for an explicit no-retention log.
#[derive(Debug, Clone, PartialEq)]
pub struct OperationLog {
    history: BoundedHistory<LogEntry>,
}

impl OperationLog {
    /// Create a new empty log with default max size (1000 entries).
    pub fn new() -> Self {
        Self::with_max_size(DEFAULT_MAX_LOG_SIZE)
    }

    /// Const constructor for use in `thread_local!` initializers.
    pub const fn new_const() -> Self {
        Self {
            history: BoundedHistory::new_const(
                DEFAULT_MAX_LOG_SIZE,
                crate::limits::MAX_HISTORY_BYTES,
            ),
        }
    }

    /// Create a new empty log with custom max entry count (byte
    /// budget stays at the canonical history cap).
    pub fn with_max_size(max_size: usize) -> Self {
        Self::with_limits(max_size, crate::limits::MAX_HISTORY_BYTES)
    }

    /// Create a new empty log with custom entry-count and byte
    /// budgets (TASK-344).
    pub fn with_limits(max_size: usize, max_bytes: usize) -> Self {
        Self {
            history: BoundedHistory::with_limits(max_size, max_bytes),
        }
    }

    /// Explicitly disabled log (TASK-433): retains nothing — every
    /// recorded entry is evicted immediately, so nothing is ever
    /// undoable. The named opt-in for callers that legitimately want
    /// no history; equivalent to `with_limits(0, 0)` /
    /// `with_max_size(0)`. Prefer [`new`](Self::new) (or `default()`)
    /// unless disabling history is the intent.
    pub const fn disabled() -> Self {
        Self {
            history: BoundedHistory::disabled(),
        }
    }

    /// Record a command that was just applied externally to the document.
    ///
    /// The caller is responsible for actually mutating the document (typically
    /// via `processor::apply`). This method only handles log bookkeeping:
    /// truncating the redo branch, appending the entry, evicting old entries,
    /// and advancing the cursor.
    ///
    /// `origin` and `actor` are stored in the log entry for later querying via
    /// [`recent_change_sets_for`](Self::recent_change_sets_for). If not available
    /// (e.g., direct command dispatch without a ChangeSet), this method infers them
    /// from `metadata.authorship`.
    pub fn record(&mut self, envelope: &CommandEnvelope, inverse: Command) {
        self._record(envelope, inverse, None, None, None)
    }

    /// Record a command with explicit provenance (origin and actor).
    ///
    /// Use this method when the `ChangeSet` origin and actor are available
    /// (e.g., when routing through `TransactionKernel::apply_atomic`).
    pub fn record_with_provenance(
        &mut self,
        envelope: &CommandEnvelope,
        inverse: Command,
        origin: ChangeOrigin,
        actor: Principal,
        change_id: Option<String>,
    ) {
        self._record(envelope, inverse, Some(origin), Some(actor), change_id)
    }

    fn _record(
        &mut self,
        envelope: &CommandEnvelope,
        inverse: Command,
        origin: Option<ChangeOrigin>,
        actor: Option<Principal>,
        change_id: Option<String>,
    ) {
        // Derive origin and actor from the typed authorship if not
        // provided (TASK-338): no string-prefix reinterpretation and no
        // silent `Human` fallback — an unrecognized legacy actor is
        // `Principal::Unknown` and derives `ChangeOrigin::Unknown`.
        let (origin, actor) = match (origin, actor) {
            (Some(o), Some(a)) => (o, a),
            _ => {
                let actor = envelope.metadata.authorship.clone();
                let origin = actor.origin();
                (origin, actor)
            }
        };

        // Append via the shared core (TASK-344): redo truncation,
        // front eviction by count and bytes, cursor on the newest
        // entry. The byte estimate is this entry's serialized size.
        let entry = LogEntry::new(
            envelope.command.clone(),
            inverse,
            envelope.metadata.clone(),
            Some(origin),
            Some(actor),
            change_id,
        );
        let entry_bytes = estimated_serialized_bytes(&entry);
        self.history.record(entry, entry_bytes);
    }

    /// Apply the inverse of the entry at the cursor, moving the cursor back one.
    ///
    /// Mutates `doc` in place and returns only a [`HistoryReceipt`] — no
    /// whole-document clone (TASK-309). Callers that hold `&mut doc`
    /// (the common case) must prefer this over [`undo`](Self::undo).
    ///
    /// TASK-432: the shared core moves the cursor only after the
    /// apply succeeds. A failed inverse returns
    /// [`OperationLogError::InverseFailed`] with the cursor untouched
    /// (the entry stays undoable); nothing-to-undo returns
    /// [`OperationLogError::NothingToUndo`]. The log does not roll
    /// `doc` back — whether a failed apply leaves `doc` unchanged is
    /// the injected applier's contract, not this log's (tested with a
    /// deliberately non-atomic applier).
    pub fn undo_in_place(
        &mut self,
        doc: &mut SceneDocument,
        apply: &dyn ApplyCommandFn,
    ) -> Result<HistoryReceipt, OperationLogError> {
        let change_id = self.history.transition_undo(
            OperationLogError::NothingToUndo,
            |entry| -> Result<Option<String>, OperationLogError> {
                apply
                    .apply(doc, &entry.inverse)
                    .map_err(|e| OperationLogError::InverseFailed(e.to_string()))?;
                Ok(entry.change_id.clone())
            },
        )?;
        Ok(HistoryReceipt {
            cursor: self.history.cursor(),
            change_id,
        })
    }

    /// Apply the inverse of the entry at the cursor, moving the cursor back one.
    /// Returns the post-undo document snapshot.
    ///
    /// Legacy snapshot path (TASK-309): kept only for consumers that must
    /// hand the whole document to their own caller (e.g. `SceneFocus`
    /// → WASM `undo()` JSON). It clones the entire document; prefer
    /// [`undo_in_place`](Self::undo_in_place) whenever the caller
    /// already holds `&mut SceneDocument`.
    pub fn undo(
        &mut self,
        doc: &mut SceneDocument,
        apply: &dyn ApplyCommandFn,
    ) -> Result<SceneDocument, OperationLogError> {
        self.undo_in_place(doc, apply)?;
        Ok(doc.clone())
    }

    /// Apply the forward of the entry after the cursor, moving the cursor forward.
    ///
    /// Mutates `doc` in place and returns only a [`HistoryReceipt`] — no
    /// whole-document clone (TASK-309). Callers that hold `&mut doc`
    /// (the common case) must prefer this over [`redo`](Self::redo).
    ///
    /// TASK-432: the shared core moves the cursor only after the
    /// apply succeeds (the apply-first order this log already had
    /// since TASK-264, now owned by `BoundedHistory` for all three
    /// log families). A failed forward returns
    /// [`OperationLogError::CommandFailed`] with the cursor untouched
    /// (the entry stays redoable); nothing-to-redo returns
    /// [`OperationLogError::NothingToRedo`]. As with undo, the log
    /// does not roll `doc` back — document atomicity on failure is
    /// the injected applier's contract, not this log's.
    pub fn redo_in_place(
        &mut self,
        doc: &mut SceneDocument,
        apply: &dyn ApplyCommandFn,
    ) -> Result<HistoryReceipt, OperationLogError> {
        let change_id = self.history.transition_redo(
            OperationLogError::NothingToRedo,
            |entry| -> Result<Option<String>, OperationLogError> {
                apply
                    .apply(doc, &entry.forward)
                    .map_err(OperationLogError::CommandFailed)?;
                Ok(entry.change_id.clone())
            },
        )?;
        Ok(HistoryReceipt {
            cursor: self.history.cursor(),
            change_id,
        })
    }

    /// Apply the forward of the entry after the cursor, moving the cursor forward.
    /// Returns the post-redo document snapshot.
    ///
    /// Legacy snapshot path (TASK-309): kept only for consumers that must
    /// hand the whole document to their own caller (e.g. `SceneFocus`
    /// → WASM `redo()` JSON). It clones the entire document; prefer
    /// [`redo_in_place`](Self::redo_in_place) whenever the caller
    /// already holds `&mut SceneDocument`.
    pub fn redo(
        &mut self,
        doc: &mut SceneDocument,
        apply: &dyn ApplyCommandFn,
    ) -> Result<SceneDocument, OperationLogError> {
        self.redo_in_place(doc, apply)?;
        Ok(doc.clone())
    }

    /// True if there is an entry that can be undone.
    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    /// True if there is an entry that can be redone.
    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// Number of entries currently in the log.
    pub fn get_log_size(&self) -> usize {
        self.history.len()
    }

    /// Current cursor position (-1 = before start, otherwise index of last applied).
    pub fn get_cursor(&self) -> isize {
        self.history.cursor()
    }

    /// Estimated retained bytes: sum of the retained entries'
    /// serialized sizes (TASK-344).
    pub fn estimated_bytes(&self) -> usize {
        self.history.estimated_bytes()
    }

    /// Entry-count budget this log was created with.
    pub fn max_entries(&self) -> usize {
        self.history.max_entries()
    }

    /// Byte budget this log was created with (TASK-344).
    pub fn max_bytes(&self) -> usize {
        self.history.max_bytes()
    }

    /// Read-only bounded view of the entries, oldest first.
    ///
    /// TASK-344: returns a [`HistoryView`] over the retained entries
    /// instead of the inner container (TASK-309 returned
    /// `&VecDeque<LogEntry>`, leaking the storage type to callers).
    /// Indexing, iteration, `len()` and `get()` are unchanged; the
    /// view covers exactly the entries retained under the count and
    /// byte budgets. Callers that need an owned `Vec` can use
    /// [`snapshot_entries`](Self::snapshot_entries).
    pub fn get_log(&self) -> HistoryView<'_, LogEntry> {
        self.history.view()
    }

    /// Reset the log to empty (for new project / testing).
    pub fn clear(&mut self) {
        self.history.clear();
    }

    /// Query the recent change sets that touched a specific entity.
    ///
    /// Returns summaries of all log entries whose forward command (or any
    /// nested batch command) references the given `stable_id`. Entries are
    /// returned in reverse chronological order (most recent first).
    ///
    /// Each summary includes the origin, actor, applied-at timestamp (from
    /// `metadata.timestamp`), and the count of operations in this entry
    /// that touch the entity.
    ///
    /// The caller is responsible for bounding the result (e.g., the
    /// `EditorSession.recent_change_sets` deque is capped at
    /// `crate::RECENT_CHANGE_SETS_CAP`).
    /// Snapshot all log entries (most recent first, v0.91 PR1).
    ///
    /// Used by `poll_recent_change_sets_inner` in editor-bevy to populate
    /// `EditorSession.recent_change_sets` from the in-process `OPERATION_LOG`.
    /// Returns a Vec of `LogEntry` clones ordered by recency (newest first).
    pub fn snapshot_entries(&self) -> Vec<LogEntry> {
        self.history.iter_rev().cloned().collect()
    }

    pub fn recent_change_sets_for(&self, stable_id: &str) -> Vec<RecentChangeSummary> {
        let mut results = Vec::new();
        for entry in self.history.iter_rev() {
            let ops_touched = count_ops_touching_stable_id(&entry.forward, stable_id);
            if ops_touched > 0 {
                results.push(RecentChangeSummary {
                    // origin/actor are stored as Some(...) since _record always sets them
                    change_id: entry.change_id.clone(),
                    origin: entry
                        .origin
                        .clone()
                        .unwrap_or_else(|| entry.metadata.authorship.origin()),
                    actor: entry
                        .actor
                        .clone()
                        .unwrap_or_else(|| entry.metadata.authorship.clone()),
                    applied_at: entry.metadata.timestamp,
                    ops_touched,
                });
            }
        }
        results
    }
}

impl Default for OperationLog {
    /// Same as [`OperationLog::new`]: empty log retaining up to
    /// [`DEFAULT_MAX_LOG_SIZE`] entries under the canonical byte cap
    /// (TASK-433). Previously this derived through the core's zero
    /// budgets, so a `default()` log silently retained nothing; use
    /// [`OperationLog::disabled`] for no retention, explicitly.
    fn default() -> Self {
        Self::new()
    }
}

/// Minimal receipt returned by the in-place undo/redo paths
/// ([`OperationLog::undo_in_place`] / [`OperationLog::redo_in_place`],
/// TASK-309): everything a caller that already holds `&mut SceneDocument`
/// needs to know about the move, without cloning the whole document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryReceipt {
    /// Cursor after the operation (-1 = before start).
    pub cursor: isize,
    /// `change_id` of the entry that was undone/redone, when recorded.
    pub change_id: Option<String>,
}

/// A summary of one log entry for the recent-change-sets query.
///
/// Returned by [`OperationLog::recent_change_sets_for`].
///
/// The `applied_at` field uses Unix milliseconds (matching `CommandMetadata.timestamp`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecentChangeSummary {
    /// ID of the ChangeSet this entry belongs to (e.g. "cmd-1234567890").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change_id: Option<String>,
    /// Where the originating ChangeSet came from (typed, TASK-338).
    pub origin: ChangeOrigin,
    /// Who authored the change (typed authorship, TASK-338).
    pub actor: Principal,
    /// Unix milliseconds when the command was issued.
    pub applied_at: u64,
    /// Number of operations in this entry that touched the queried stable ID.
    pub ops_touched: usize,
}

/// Count how many operations in a command touch a specific stable_id.
///
/// Handles Batch commands recursively. Returns 0 if the command does not
/// reference the entity.
fn count_ops_touching_stable_id(cmd: &Command, stable_id: &str) -> usize {
    match cmd {
        Command::CreateEntity { id, .. } if id.as_str() == stable_id => 1,
        Command::DeleteEntity { id, .. } if id.as_str() == stable_id => 1,
        // TASK-491: exact-restore inverses reference the restored entity.
        Command::RestoreEntity { entity, .. } if entity.id.as_str() == stable_id => 1,
        Command::AddComponent { entity_id, .. } if entity_id.as_str() == stable_id => 1,
        Command::RemoveComponent { entity_id, .. } if entity_id.as_str() == stable_id => 1,
        Command::RestoreComponent { entity_id, .. } if entity_id.as_str() == stable_id => 1,
        Command::RemoveComponentAt { entity_id, .. } if entity_id.as_str() == stable_id => 1,
        Command::SetComponentField { entity_id, .. } if entity_id.as_str() == stable_id => 1,
        Command::SetComponentFieldOnMultiple { entity_ids, .. }
            if entity_ids.iter().any(|id| id.as_str() == stable_id) =>
        {
            1
        }
        Command::ReparentEntity { entity_id, .. } if entity_id.as_str() == stable_id => 1,
        Command::RenameEntity { entity_id, .. } if entity_id.as_str() == stable_id => 1,
        Command::PlaceInstance { instance_id, .. } if instance_id.as_str() == stable_id => 1,
        Command::RemoveInstance { instance_id, .. } if instance_id.as_str() == stable_id => 1,
        Command::ReplaceInstanceAsset { instance_id, .. } if instance_id.as_str() == stable_id => 1,
        Command::UpsertOverride { instance_id, .. } if instance_id.as_str() == stable_id => 1,
        Command::RevertOverride { instance_id, .. } if instance_id.as_str() == stable_id => 1,
        Command::Batch { commands, .. } => commands
            .iter()
            .map(|c| count_ops_touching_stable_id(c, stable_id))
            .sum(),
        _ => 0,
    }
}

/// Errors returned by operation log operations.
#[derive(Debug, Error)]
pub enum OperationLogError {
    #[error("Nothing to undo")]
    NothingToUndo,

    #[error("Nothing to redo")]
    NothingToRedo,

    #[error("Command failed: {0}")]
    CommandFailed(#[from] crate::command::CommandError),

    #[error("Inverse application failed: {0}")]
    InverseFailed(String),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::{CommandEnvelope, CommandMetadata};
    use crate::component::ComponentInstance;
    use crate::document::Entity;
    use crate::ids::{LocalId, StableId};
    use serde_json::json;
    use std::collections::BTreeMap;

    /// Minimal apply callback for tests. Implements just enough of the
    /// `CreateEntity`/`DeleteEntity` pair so undo/redo can be exercised
    /// without pulling in the full Bevy processor.
    struct TestApply;

    impl ApplyCommandFn for TestApply {
        fn apply(
            &self,
            doc: &mut SceneDocument,
            cmd: &Command,
        ) -> Result<Command, crate::command::CommandError> {
            match cmd {
                Command::CreateEntity {
                    id,
                    name,
                    components,
                } => {
                    doc.entities.push(Entity {
                        id: id.clone(),
                        local_id: LocalId::new(id.as_str()),
                        name: name.clone(),
                        parent: None,
                        components: components.clone(),
                        extension_data: Default::default(),
                    });
                    Ok(Command::DeleteEntity { id: id.clone() })
                }
                Command::DeleteEntity { id } => {
                    doc.entities.retain(|e| e.id != *id);
                    Ok(Command::Noop {})
                }
                Command::SetComponentField {
                    entity_id,
                    type_id,
                    field_path,
                    value,
                } => {
                    if let Some(entity) = doc.entities.iter_mut().find(|e| e.id == *entity_id) {
                        if let Some(component) =
                            entity.components.iter_mut().find(|c| c.type_id == *type_id)
                        {
                            set_dotted_field(&mut component.values, field_path, value.clone());
                        }
                    }
                    Ok(Command::Noop {})
                }
                _ => Ok(Command::Noop {}),
            }
        }
    }

    /// Minimal dotted-path setter used by `TestApply` to drive undo/redo of
    /// `SetComponentField` in unit tests without pulling in the full Bevy
    /// processor.
    fn set_dotted_field(root: &mut serde_json::Value, path: &str, value: serde_json::Value) {
        let mut current = root;
        for segment in path.split('.') {
            match current {
                serde_json::Value::Object(map) => {
                    current = map
                        .entry(segment.to_string())
                        .or_insert(serde_json::Value::Null);
                }
                _ => return,
            }
        }
        *current = value;
    }

    fn empty_doc() -> SceneDocument {
        SceneDocument {
            version: "0.1".to_string(),
            scene_id: "test".to_string(),
            name: "Test".to_string(),
            entities: vec![],
            instances: BTreeMap::new(),
            extension_data: BTreeMap::new(),
        }
    }

    fn envelope_with(command: Command) -> CommandEnvelope {
        CommandEnvelope {
            command,
            metadata: CommandMetadata::now(Principal::User),
        }
    }

    fn apply_for_test(doc: &mut SceneDocument, cmd: &Command) {
        TestApply.apply(doc, cmd).unwrap();
    }

    fn create_inverse() -> (Command, Command) {
        let fwd = Command::CreateEntity {
            id: StableId::new("ent_01"),
            name: "Foo".to_string(),
            components: vec![],
        };
        let inv = Command::DeleteEntity {
            id: StableId::new("ent_01"),
        };
        (fwd, inv)
    }

    // ===== LogEntry serialization =====

    #[test]
    fn test_log_entry_roundtrip() {
        let entry = LogEntry::new(
            Command::CreateEntity {
                id: StableId::new("e1"),
                name: "Test".to_string(),
                components: vec![],
            },
            Command::DeleteEntity {
                id: StableId::new("e1"),
            },
            CommandMetadata::now(Principal::User).with_rationale("test"),
            Some(ChangeOrigin::Human),
            Some(Principal::User),
            None,
        );
        let json = serde_json::to_string(&entry).unwrap();
        let rt: LogEntry = serde_json::from_str(&json).unwrap();
        assert_eq!(entry, rt);
    }

    // ===== apply / record =====

    #[test]
    fn test_record_appends_and_advances_cursor() {
        let mut log = OperationLog::new();
        assert_eq!(log.get_log_size(), 0);
        assert!(!log.can_undo());

        let (fwd, inv) = create_inverse();
        log.record(&envelope_with(fwd), inv);
        assert_eq!(log.get_log_size(), 1);
        assert!(log.can_undo());
        assert!(!log.can_redo());
        assert_eq!(log.get_cursor(), 0);
    }

    #[test]
    fn test_record_multiple_advances_cursor() {
        let mut log = OperationLog::new();
        for i in 0..3 {
            let fwd = Command::CreateEntity {
                id: StableId::new(format!("e{}", i)),
                name: format!("E{}", i),
                components: vec![],
            };
            let inv = Command::DeleteEntity {
                id: StableId::new(format!("e{}", i)),
            };
            log.record(&envelope_with(fwd), inv);
        }
        assert_eq!(log.get_log_size(), 3);
        assert_eq!(log.get_cursor(), 2);
        assert!(log.can_undo());
        assert!(!log.can_redo());
    }

    #[test]
    fn test_batch_logged_as_single_entry() {
        let mut log = OperationLog::new();
        let batch = Command::Batch {
            label: "drag".to_string(),
            commands: vec![
                Command::CreateEntity {
                    id: StableId::new("e1"),
                    name: "E1".to_string(),
                    components: vec![],
                },
                Command::CreateEntity {
                    id: StableId::new("e2"),
                    name: "E2".to_string(),
                    components: vec![],
                },
            ],
        };
        let inv_batch = Command::Batch {
            label: "inverse".to_string(),
            commands: vec![
                Command::DeleteEntity {
                    id: StableId::new("e2"),
                },
                Command::DeleteEntity {
                    id: StableId::new("e1"),
                },
            ],
        };
        log.record(&envelope_with(batch), inv_batch);
        assert_eq!(log.get_log_size(), 1);
        let entry = &log.get_log()[0];
        match &entry.forward {
            Command::Batch { commands, .. } => assert_eq!(commands.len(), 2),
            _ => panic!("Expected Batch"),
        }
    }

    // ===== FIFO eviction =====

    #[test]
    fn test_max_size_evicts_oldest() {
        let mut log = OperationLog::with_max_size(3);
        for i in 0..5 {
            let fwd = Command::CreateEntity {
                id: StableId::new(format!("e{}", i)),
                name: format!("E{}", i),
                components: vec![],
            };
            let inv = Command::DeleteEntity {
                id: StableId::new(format!("e{}", i)),
            };
            log.record(&envelope_with(fwd), inv);
        }
        // Only last 3 should remain: e2, e3, e4
        assert_eq!(log.get_log_size(), 3);
        match &log.get_log()[0].forward {
            Command::CreateEntity { id, .. } => assert_eq!(id.as_str(), "e2"),
            _ => panic!("Expected CreateEntity"),
        }
        match &log.get_log()[2].forward {
            Command::CreateEntity { id, .. } => assert_eq!(id.as_str(), "e4"),
            _ => panic!("Expected CreateEntity"),
        }
        // Cursor should be at end (len - 1)
        assert_eq!(log.get_cursor(), 2);
    }

    // ===== Constructors (TASK-433) =====

    #[test]
    fn test_default_log_conserves_like_new() {
        // Before TASK-433, derived Default delegated to the core's
        // zero budgets: a default() log evicted every entry. Default
        // must now equal new() — canonical count and byte budgets.
        let mut log = OperationLog::default();
        assert_eq!(log.max_entries(), DEFAULT_MAX_LOG_SIZE);
        assert_eq!(log.max_bytes(), crate::limits::MAX_HISTORY_BYTES);
        assert_eq!(log, OperationLog::new());

        let (fwd, inv) = create_inverse();
        log.record(&envelope_with(fwd), inv);
        assert_eq!(log.get_log_size(), 1);
        assert!(log.can_undo());
        assert_eq!(log.get_cursor(), 0);
    }

    #[test]
    fn test_disabled_log_retains_nothing() {
        // Explicit opt-out: recording evicts immediately; the spelled-
        // out zero budgets behave identically.
        for mut log in [
            OperationLog::disabled(),
            OperationLog::with_limits(0, 0),
            OperationLog::with_max_size(0),
        ] {
            assert_eq!(log.max_entries(), 0);
            let (fwd, inv) = create_inverse();
            log.record(&envelope_with(fwd), inv);
            assert_eq!(log.get_log_size(), 0);
            assert!(!log.can_undo());
            assert_eq!(log.get_cursor(), -1);
        }
        let mut log = OperationLog::disabled();
        let mut doc = empty_doc();
        assert!(matches!(
            log.undo(&mut doc, &TestApply),
            Err(OperationLogError::NothingToUndo)
        ));
    }

    #[test]
    fn test_byte_budget_evicts_oldest_and_keeps_newest() {
        // TASK-344: the byte budget binds even under a generous count cap.
        let mut log = OperationLog::with_limits(1000, 512);
        for i in 0..5 {
            let fwd = Command::CreateEntity {
                id: StableId::new(format!("e{}", i)),
                name: "x".repeat(200),
                components: vec![],
            };
            let inv = Command::DeleteEntity {
                id: StableId::new(format!("e{}", i)),
            };
            log.record(&envelope_with(fwd), inv);
        }
        assert!(
            log.get_log_size() < 5,
            "byte budget must evict, size={}",
            log.get_log_size()
        );
        assert!(log.get_log_size() >= 1);
        assert!(
            log.estimated_bytes() <= 512,
            "bytes={}",
            log.estimated_bytes()
        );
        assert_eq!(log.max_bytes(), 512);
        match &log.get_log()[0].forward {
            Command::CreateEntity { id, .. } => assert_ne!(id.as_str(), "e0"),
            _ => panic!("Expected CreateEntity"),
        }
        let last = log.get_log().len() - 1;
        match &log.get_log()[last].forward {
            Command::CreateEntity { id, .. } => assert_eq!(id.as_str(), "e4"),
            _ => panic!("Expected CreateEntity"),
        }
        assert!(log.can_undo());
        assert_eq!(log.get_cursor(), log.get_log_size() as isize - 1);
        assert_eq!(log.get_log().iter().count(), log.get_log_size());
    }

    #[test]
    fn test_single_oversized_entry_is_retained() {
        // TASK-344: the newest entry is never byte-evicted, so the
        // just-recorded operation stays undoable.
        let mut log = OperationLog::with_limits(1000, 10);
        let fwd = Command::CreateEntity {
            id: StableId::new("big"),
            name: "x".repeat(200),
            components: vec![],
        };
        let inv = Command::DeleteEntity {
            id: StableId::new("big"),
        };
        log.record(&envelope_with(fwd), inv);
        assert_eq!(log.get_log_size(), 1);
        assert!(log.estimated_bytes() > 10);
        assert!(log.can_undo());
    }

    #[test]
    fn test_max_size_eviction_adjusts_cursor_after_undo() {
        let mut log = OperationLog::with_max_size(3);
        let mut doc = empty_doc();
        // Apply 5 (with doc mutations)
        for i in 0..5 {
            let fwd = Command::CreateEntity {
                id: StableId::new(format!("e{}", i)),
                name: format!("E{}", i),
                components: vec![],
            };
            let inv = Command::DeleteEntity {
                id: StableId::new(format!("e{}", i)),
            };
            apply_for_test(&mut doc, &fwd);
            let _ = ();
            log.record(&envelope_with(fwd), inv);
        }
        // Log: [e2, e3, e4], cursor = 2
        assert_eq!(log.get_cursor(), 2);

        // Apply one more (e5) — triggers eviction of e2
        let fwd = Command::CreateEntity {
            id: StableId::new("e5"),
            name: "E5".to_string(),
            components: vec![],
        };
        let inv = Command::DeleteEntity {
            id: StableId::new("e5"),
        };
        apply_for_test(&mut doc, &fwd);
        let _ = ();
        log.record(&envelope_with(fwd), inv);

        // Log: [e3, e4, e5], cursor = 2
        assert_eq!(log.get_log_size(), 3);
        assert_eq!(log.get_cursor(), 2);
        match &log.get_log()[0].forward {
            Command::CreateEntity { id, .. } => assert_eq!(id.as_str(), "e3"),
            _ => panic!("Expected CreateEntity"),
        }
    }

    // ===== undo =====

    #[test]
    fn test_undo_applies_inverse_and_moves_cursor_back() {
        let mut log = OperationLog::new();
        let mut doc = empty_doc();
        let (fwd, inv) = create_inverse();
        // Apply forward manually then record
        apply_for_test(&mut doc, &fwd);
        let _ = ();
        log.record(&envelope_with(fwd), inv);

        assert_eq!(doc.entities.len(), 1);

        // Undo: applies inverse (DeleteEntity)
        log.undo(&mut doc, &TestApply).unwrap();
        assert_eq!(doc.entities.len(), 0);
        assert_eq!(log.get_cursor(), -1);
        assert!(!log.can_undo());
        // can_redo is true: there's a redoable entry (we just undid it)
        assert!(log.can_redo());
    }

    #[test]
    fn test_undo_at_start_returns_error() {
        let mut log = OperationLog::new();
        let mut doc = empty_doc();
        let result = log.undo(&mut doc, &TestApply);
        assert!(matches!(result, Err(OperationLogError::NothingToUndo)));
    }

    #[test]
    fn test_undo_after_truncate_returns_nothing() {
        let mut log = OperationLog::new();
        let mut doc = empty_doc();
        // Add 2 entries (with doc mutations)
        for i in 0..2 {
            let (fwd, inv) = (
                Command::CreateEntity {
                    id: StableId::new(format!("e{}", i)),
                    name: format!("E{}", i),
                    components: vec![],
                },
                Command::DeleteEntity {
                    id: StableId::new(format!("e{}", i)),
                },
            );
            apply_for_test(&mut doc, &fwd);
            let _ = ();
            log.record(&envelope_with(fwd), inv);
        }
        // Undo both: cursor = -1
        log.undo(&mut doc, &TestApply).unwrap();
        log.undo(&mut doc, &TestApply).unwrap();
        // Apply new command: truncates redo branch (already empty), cursor = 0
        let (fwd, inv) = create_inverse();
        apply_for_test(&mut doc, &fwd);
        let _ = ();
        log.record(&envelope_with(fwd), inv);
        // Now undo: should work
        log.undo(&mut doc, &TestApply).unwrap();
        assert_eq!(log.get_cursor(), -1);
        // Undo again: error
        let result = log.undo(&mut doc, &TestApply);
        assert!(matches!(result, Err(OperationLogError::NothingToUndo)));
    }

    // ===== redo =====

    #[test]
    fn test_redo_applies_forward_and_moves_cursor_forward() {
        let mut log = OperationLog::new();
        let mut doc = empty_doc();
        let (fwd, inv) = create_inverse();
        // Apply forward manually then record
        apply_for_test(&mut doc, &fwd);
        let _ = ();
        log.record(&envelope_with(fwd), inv);

        log.undo(&mut doc, &TestApply).unwrap();
        assert_eq!(log.get_cursor(), -1);
        assert!(log.can_redo());
        assert!(doc.entities.is_empty());

        log.redo(&mut doc, &TestApply).unwrap();
        assert_eq!(log.get_cursor(), 0);
        assert!(doc.entities.iter().any(|e| e.id.as_str() == "ent_01"));
    }

    #[test]
    fn test_undo_redo_in_place_return_receipt_without_snapshot() {
        // TASK-309: the in-place paths mutate the document and return
        // only the receipt (cursor + change_id) — no document clone.
        let mut log = OperationLog::new();
        let mut doc = empty_doc();
        let (fwd, inv) = create_inverse();
        apply_for_test(&mut doc, &fwd);
        log.record_with_provenance(
            &envelope_with(fwd),
            inv,
            ChangeOrigin::Human,
            Principal::User,
            Some("cs-309".to_string()),
        );
        assert_eq!(doc.entities.len(), 1);

        let receipt = log.undo_in_place(&mut doc, &TestApply).unwrap();
        assert_eq!(receipt.cursor, -1);
        assert_eq!(receipt.change_id.as_deref(), Some("cs-309"));
        assert!(doc.entities.is_empty());

        let receipt = log.redo_in_place(&mut doc, &TestApply).unwrap();
        assert_eq!(receipt.cursor, 0);
        assert_eq!(receipt.change_id.as_deref(), Some("cs-309"));
        assert_eq!(doc.entities.len(), 1);
    }

    #[test]
    fn test_in_place_errors_match_legacy() {
        let mut log = OperationLog::new();
        let mut doc = empty_doc();
        assert!(matches!(
            log.undo_in_place(&mut doc, &TestApply),
            Err(OperationLogError::NothingToUndo)
        ));
        assert!(matches!(
            log.redo_in_place(&mut doc, &TestApply),
            Err(OperationLogError::NothingToRedo)
        ));
    }

    #[test]
    fn test_redo_at_end_returns_error() {
        let mut log = OperationLog::new();
        let mut doc = empty_doc();
        let (fwd, inv) = create_inverse();
        log.record(&envelope_with(fwd), inv);
        let result = log.redo(&mut doc, &TestApply);
        assert!(matches!(result, Err(OperationLogError::NothingToRedo)));
    }

    #[test]
    fn test_redo_on_empty_log_returns_error() {
        let mut log = OperationLog::new();
        let mut doc = empty_doc();
        let result = log.redo(&mut doc, &TestApply);
        assert!(matches!(result, Err(OperationLogError::NothingToRedo)));
    }

    #[test]
    fn test_failed_redo_does_not_advance_cursor() {
        // TASK-264: a redo whose forward fails must leave the cursor
        // untouched (mirroring undo), so the log still describes the
        // position the document is actually at.
        struct FailingApply;
        impl ApplyCommandFn for FailingApply {
            fn apply(
                &self,
                _doc: &mut SceneDocument,
                _cmd: &Command,
            ) -> Result<Command, crate::command::CommandError> {
                Err(crate::command::CommandError::EntityNotFound(StableId::new(
                    "ghost",
                )))
            }
        }
        let mut log = OperationLog::new();
        let mut doc = empty_doc();
        let (fwd, inv) = create_inverse();
        apply_for_test(&mut doc, &fwd);
        let _ = ();
        log.record(&envelope_with(fwd), inv);
        log.undo(&mut doc, &TestApply).unwrap();
        assert_eq!(log.get_cursor(), -1);
        let result = log.redo(&mut doc, &FailingApply);
        assert!(matches!(result, Err(OperationLogError::CommandFailed(_))));
        assert_eq!(
            log.get_cursor(),
            -1,
            "failed redo must not advance the cursor"
        );
        assert!(log.can_redo(), "the entry is still redoable");
    }

    #[test]
    fn test_failed_undo_does_not_move_cursor() {
        // TASK-432 common suite, failure side for undo: a failing
        // inverse application must leave the cursor where it was and
        // preserve the mapped public error (`InverseFailed`).
        struct FailingApply;
        impl ApplyCommandFn for FailingApply {
            fn apply(
                &self,
                _doc: &mut SceneDocument,
                _cmd: &Command,
            ) -> Result<Command, crate::command::CommandError> {
                Err(crate::command::CommandError::EntityNotFound(StableId::new(
                    "ghost",
                )))
            }
        }
        let mut log = OperationLog::new();
        let mut doc = empty_doc();
        let (fwd, inv) = create_inverse();
        apply_for_test(&mut doc, &fwd);
        log.record(&envelope_with(fwd), inv);
        assert_eq!(log.get_cursor(), 0);
        let result = log.undo(&mut doc, &FailingApply);
        assert!(matches!(result, Err(OperationLogError::InverseFailed(_))));
        assert_eq!(log.get_cursor(), 0, "failed undo must not move the cursor");
        assert!(log.can_undo(), "the entry is still undoable");
        assert_eq!(doc.entities.len(), 1, "stub applied nothing on failure");
    }

    #[test]
    fn test_failed_redo_nonatomic_applier_preserves_cursor_not_document() {
        // TASK-432, applier atomicity checked separately: the log
        // guarantees cursor honesty only. An applier that mutates the
        // document and then fails leaves the document diverged even
        // though the cursor correctly stays put — document atomicity
        // on failure is the applier's contract, not the log's, and
        // must not be assumed for `OperationLog`.
        struct PartialThenFailApply;
        impl ApplyCommandFn for PartialThenFailApply {
            fn apply(
                &self,
                doc: &mut SceneDocument,
                cmd: &Command,
            ) -> Result<Command, crate::command::CommandError> {
                // Mutate first, fail second: deliberately non-atomic.
                let _ = TestApply.apply(doc, cmd);
                Err(crate::command::CommandError::EntityNotFound(StableId::new(
                    "ghost",
                )))
            }
        }
        let mut log = OperationLog::new();
        let mut doc = empty_doc();
        let (fwd, inv) = create_inverse();
        apply_for_test(&mut doc, &fwd);
        log.record(&envelope_with(fwd), inv);
        log.undo(&mut doc, &TestApply).unwrap();
        assert_eq!(log.get_cursor(), -1);
        assert!(doc.entities.is_empty());
        let result = log.redo(&mut doc, &PartialThenFailApply);
        assert!(matches!(result, Err(OperationLogError::CommandFailed(_))));
        assert_eq!(
            log.get_cursor(),
            -1,
            "failed redo must not advance the cursor"
        );
        assert!(log.can_redo(), "the entry is still redoable");
        assert_eq!(
            doc.entities.len(),
            1,
            "non-atomic applier mutated before failing; the log does not roll the document back"
        );
    }

    // ===== truncate on new command =====

    #[test]
    fn test_truncate_on_new_command_after_undo() {
        let mut log = OperationLog::new();
        let mut doc = empty_doc();
        // Apply 3 entries
        for i in 0..3 {
            let (fwd, inv) = (
                Command::CreateEntity {
                    id: StableId::new(format!("e{}", i)),
                    name: format!("E{}", i),
                    components: vec![],
                },
                Command::DeleteEntity {
                    id: StableId::new(format!("e{}", i)),
                },
            );
            log.record(&envelope_with(fwd), inv);
            // Re-add to doc since processor::apply already applied forward
            doc.entities.push(Entity {
                extension_data: Default::default(),
                id: StableId::new(format!("e{}", i)),
                local_id: LocalId::new(format!("e{}", i)),
                name: format!("E{}", i),
                parent: None,
                components: vec![],
            });
        }
        assert_eq!(log.get_log_size(), 3);

        // Undo twice: cursor = 0
        log.undo(&mut doc, &TestApply).unwrap();
        log.undo(&mut doc, &TestApply).unwrap();
        assert_eq!(log.get_cursor(), 0);

        // New command: should truncate entries 1 and 2
        let (fwd, inv) = (
            Command::CreateEntity {
                id: StableId::new("new"),
                name: "New".to_string(),
                components: vec![],
            },
            Command::DeleteEntity {
                id: StableId::new("new"),
            },
        );
        log.record(&envelope_with(fwd), inv);

        assert_eq!(log.get_log_size(), 2);
        // First entry should still be e0
        match &log.get_log()[0].forward {
            Command::CreateEntity { id, .. } => assert_eq!(id.as_str(), "e0"),
            _ => panic!("Expected CreateEntity"),
        }
        // Second entry should be the new one
        match &log.get_log()[1].forward {
            Command::CreateEntity { id, .. } => assert_eq!(id.as_str(), "new"),
            _ => panic!("Expected CreateEntity"),
        }
        // No redo branch
        assert!(!log.can_redo());
    }

    #[test]
    fn test_no_truncate_at_end() {
        let mut log = OperationLog::new();
        for i in 0..3 {
            let (fwd, inv) = (
                Command::CreateEntity {
                    id: StableId::new(format!("e{}", i)),
                    name: format!("E{}", i),
                    components: vec![],
                },
                Command::DeleteEntity {
                    id: StableId::new(format!("e{}", i)),
                },
            );
            log.record(&envelope_with(fwd), inv);
        }
        // Apply one more — cursor at end, no truncate
        let (fwd, inv) = (
            Command::CreateEntity {
                id: StableId::new("e3"),
                name: "E3".to_string(),
                components: vec![],
            },
            Command::DeleteEntity {
                id: StableId::new("e3"),
            },
        );
        log.record(&envelope_with(fwd), inv);
        assert_eq!(log.get_log_size(), 4);
    }

    // ===== can_undo / can_redo state =====

    #[test]
    fn test_can_undo_can_redo_reflect_cursor() {
        let mut log = OperationLog::new();
        let mut doc = empty_doc();
        assert!(!log.can_undo());
        assert!(!log.can_redo());

        for i in 0..3 {
            let (fwd, inv) = (
                Command::CreateEntity {
                    id: StableId::new(format!("e{}", i)),
                    name: format!("E{}", i),
                    components: vec![],
                },
                Command::DeleteEntity {
                    id: StableId::new(format!("e{}", i)),
                },
            );
            apply_for_test(&mut doc, &fwd);
            let _ = ();
            log.record(&envelope_with(fwd), inv);
        }
        assert!(log.can_undo());
        assert!(!log.can_redo());

        log.undo(&mut doc, &TestApply).unwrap();
        assert!(log.can_undo());
        assert!(log.can_redo());

        log.undo(&mut doc, &TestApply).unwrap();
        log.undo(&mut doc, &TestApply).unwrap();
        assert!(!log.can_undo());
        assert!(log.can_redo());

        log.redo(&mut doc, &TestApply).unwrap();
        log.redo(&mut doc, &TestApply).unwrap();
        log.redo(&mut doc, &TestApply).unwrap();
        assert!(log.can_undo());
        assert!(!log.can_redo());
    }

    // ===== undo + redo roundtrip =====

    #[test]
    fn test_undo_redo_roundtrip_restores_state() {
        let mut log = OperationLog::new();
        let mut doc = empty_doc();
        let (fwd, inv) = create_inverse();
        log.record(&envelope_with(fwd), inv);
        doc.entities.push(Entity {
            extension_data: Default::default(),
            id: StableId::new("ent_01"),
            local_id: LocalId::new("ent_01"),
            name: "Foo".to_string(),
            parent: None,
            components: vec![],
        });

        // Undo: doc empty
        log.undo(&mut doc, &TestApply).unwrap();
        assert!(doc.entities.is_empty());

        // Redo: doc has 1 entity
        log.redo(&mut doc, &TestApply).unwrap();
        assert_eq!(doc.entities.len(), 1);
        assert_eq!(doc.entities[0].id.as_str(), "ent_01");
    }

    #[test]
    fn test_undo_redo_preserves_component_values() {
        let mut log = OperationLog::new();
        let mut doc = empty_doc();
        let fwd = Command::SetComponentField {
            entity_id: StableId::new("e1"),
            type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
            field_path: "translation.x".to_string(),
            value: json!(999.0),
        };
        let inv = Command::SetComponentField {
            entity_id: StableId::new("e1"),
            type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
            field_path: "translation.x".to_string(),
            value: json!(0.0),
        };
        log.record(&envelope_with(fwd.clone()), inv);
        doc.entities.push(Entity {
            extension_data: Default::default(),
            id: StableId::new("e1"),
            local_id: LocalId::new("e1"),
            name: "E1".to_string(),
            parent: None,
            components: vec![ComponentInstance {
                type_id: crate::schema::ComponentTypeId::new("editor.Transform2D"),
                values: json!({
                    "translation": {"x": 999.0, "y": 0.0},
                    "rotation": 0.0,
                    "scale": {"x": 1.0, "y": 1.0}
                }),
            }],
        });

        log.undo(&mut doc, &TestApply).unwrap();
        assert_eq!(
            doc.entities[0].components[0].values["translation"]["x"],
            json!(0.0)
        );

        log.redo(&mut doc, &TestApply).unwrap();
        assert_eq!(
            doc.entities[0].components[0].values["translation"]["x"],
            json!(999.0)
        );
    }

    // ===== empty log edge cases =====

    #[test]
    fn test_undo_on_empty_log_returns_error_no_panic() {
        let mut log = OperationLog::new();
        let mut doc = empty_doc();
        let result = log.undo(&mut doc, &TestApply);
        assert!(matches!(result, Err(OperationLogError::NothingToUndo)));
    }

    #[test]
    fn test_redo_on_empty_log_returns_error_no_panic() {
        let mut log = OperationLog::new();
        let mut doc = empty_doc();
        let result = log.redo(&mut doc, &TestApply);
        assert!(matches!(result, Err(OperationLogError::NothingToRedo)));
    }

    #[test]
    fn test_get_log_size_on_empty() {
        let log = OperationLog::new();
        assert_eq!(log.get_log_size(), 0);
    }

    // ===== clear =====

    #[test]
    fn test_clear_resets_log() {
        let mut log = OperationLog::new();
        let (fwd, inv) = create_inverse();
        log.record(&envelope_with(fwd), inv);
        assert_eq!(log.get_log_size(), 1);

        log.clear();
        assert_eq!(log.get_log_size(), 0);
        assert_eq!(log.get_cursor(), -1);
    }

    // ===== typed authorship derivation (TASK-338) =====

    #[test]
    fn record_derives_origin_from_principal_type() {
        let mut log = OperationLog::new();
        let (fwd, inv) = create_inverse();
        let envelope = CommandEnvelope {
            command: fwd,
            metadata: CommandMetadata::now(Principal::Agent("code-writer".to_string())),
        };
        log.record(&envelope, inv);
        let entry = &log.get_log()[0];
        assert_eq!(entry.origin, Some(ChangeOrigin::Agent));
        assert_eq!(
            entry.actor,
            Some(Principal::Agent("code-writer".to_string()))
        );
        let summaries = log.recent_change_sets_for("ent_01");
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].origin, ChangeOrigin::Agent);
    }

    #[test]
    fn record_unknown_actor_is_unknown_origin_never_human() {
        // The old string reinterpretation mapped any unrecognized actor
        // to "Human", erasing agent provenance from the audit trace.
        let mut log = OperationLog::new();
        let (fwd, inv) = create_inverse();
        let envelope = CommandEnvelope {
            command: fwd,
            metadata: CommandMetadata::now(Principal::Unknown("mystery-actor".to_string())),
        };
        log.record(&envelope, inv);
        let entry = &log.get_log()[0];
        assert_eq!(entry.origin, Some(ChangeOrigin::Unknown));
        assert_eq!(
            entry.actor,
            Some(Principal::Unknown("mystery-actor".to_string()))
        );
        let summaries = log.recent_change_sets_for("ent_01");
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].origin, ChangeOrigin::Unknown);
        assert_ne!(summaries[0].origin, ChangeOrigin::Human);
        assert_eq!(
            summaries[0].actor,
            Principal::Unknown("mystery-actor".to_string())
        );
    }
}
