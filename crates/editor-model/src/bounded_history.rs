//! Shared bounded-history core for the operation logs (TASK-344).
//!
//! `OperationLog`, `AssetOperationLog` and `LogicOperationLog` all repeat
//! the same shape: a FIFO entry deque, a cursor over it, redo-branch
//! truncation on record, and front eviction once a cap is exceeded.
//! That structure and eviction policy live here once, so every history
//! family gets the count cap *and* the byte cap TASK-309's second
//! criterion asked for. Until TASK-344 only `OperationLog` had the
//! O(1) `VecDeque::pop_front` eviction; the sibling logs still removed
//! entry 0 of a `Vec` (linear shift per insertion once full) and no
//! family bounded its retained bytes.
//!
//! Eviction is the existing linear policy, extended with one term: the
//! same front-eviction loop runs while the entry count exceeds
//! `max_entries` **or** the estimated retained bytes exceed
//! `max_bytes`. The count term evicts down to `max_entries` exactly;
//! the byte term never evicts the sole newest entry, so the
//! just-recorded — and therefore undoable — operation is always
//! retained even if its payload alone exceeds the budget.
//!
//! ## Constructors (TASK-433)
//!
//! This core deliberately has **no `Default`**: a generic history has
//! no natural budget, and the historical derived `Default` (zero
//! count, zero bytes) silently retained nothing — every freshly
//! `default()`-constructed public log discarded each recorded entry.
//! Callers must name their budgets via
//! [`with_limits`](BoundedHistory::with_limits) /
//! [`new_const`](BoundedHistory::new_const), or explicitly opt out of
//! retention with [`disabled`](BoundedHistory::disabled) (zero count
//! and zero bytes: recording evicts immediately, nothing is ever
//! undoable). The public logs' `Default` now equals their `new()`.
//!
//! Entry byte sizes are estimates supplied by the caller at record
//! time (see [`estimated_serialized_bytes`]): the length of the
//! entry's serialized form, which is exactly the payload the log
//! retains and the quantity a count-only cap failed to bound.
//!
//! ## Safe transitions (TASK-432)
//!
//! Undo/redo go through [`BoundedHistory::transition_undo`] /
//! [`BoundedHistory::transition_redo`]: the caller's apply runs on
//! the target entry first and the cursor moves **only after it
//! succeeds**. A failed apply returns its error unchanged and leaves
//! the cursor exactly where it was, so the entry stays
//! undoable/redoable and the log never claims an application that
//! did not happen. (Before TASK-432 the asset and logic `redo`s
//! advanced the cursor before applying; `OperationLog` already
//! applied first — the core now owns the safe order for all three.)
//!
//! The core guarantees *cursor* honesty, not document atomicity:
//! `apply` mutates a caller-owned document outside the core's
//! control, so a partially mutating applier that then fails can
//! still diverge the document while the cursor correctly stays put.
//! Document atomicity on failure is therefore the applier's
//! separate contract — the in-module asset/logic appliers validate
//! before mutating and snapshot-restore batches (pinned by their
//! TASK-432 tests); `OperationLog`'s injected applier is not
//! guaranteed atomic by the log.

use serde::Serialize;
use std::collections::VecDeque;
use std::ops::Index;

/// Cursor sentinel meaning "before start, all entries are redo-able".
pub(crate) const CURSOR_BEFORE_START: isize = -1;

/// Estimated retained size of one history entry, in bytes: the length
/// of its serialized (JSON) form. Falls back to the shallow
/// `size_of_val` if serialization unexpectedly fails, so accounting
/// never panics on the record path.
pub(crate) fn estimated_serialized_bytes<T: Serialize>(value: &T) -> usize {
    serde_json::to_vec(value).map_or_else(|_| std::mem::size_of_val(value), |bytes| bytes.len())
}

/// Append-only bounded history: FIFO eviction by count and by bytes,
/// redo-branch truncation, cursor-based undo/redo positioning.
///
/// The cursor is `-1` before the first entry; `0..len-1` addresses an
/// entry. Undo/redo move the cursor exclusively through
/// [`transition_undo`](BoundedHistory::transition_undo) /
/// [`transition_redo`](BoundedHistory::transition_redo), which run
/// the caller's apply first and move the cursor only on success
/// (TASK-432) — there is no public cursor arithmetic left for a log
/// to get wrong.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BoundedHistory<T> {
    entries: VecDeque<T>,
    entry_bytes: VecDeque<usize>,
    total_bytes: usize,
    cursor: isize,
    max_entries: usize,
    max_bytes: usize,
}

impl<T> BoundedHistory<T> {
    /// Const constructor with explicit count and byte budgets.
    pub(crate) const fn new_const(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            entry_bytes: VecDeque::new(),
            total_bytes: 0,
            cursor: CURSOR_BEFORE_START,
            max_entries,
            max_bytes,
        }
    }

    /// Create an empty history with explicit count and byte budgets.
    pub(crate) fn with_limits(max_entries: usize, max_bytes: usize) -> Self {
        Self::new_const(max_entries, max_bytes)
    }

    /// Explicitly disabled history (TASK-433): zero count and zero
    /// byte budgets, so `record` evicts every entry immediately and
    /// nothing is ever retained or undoable. This — not a `Default`
    /// impl, which this core no longer provides — is the opt-in for
    /// callers that legitimately want no history.
    pub(crate) const fn disabled() -> Self {
        Self::new_const(0, 0)
    }

    /// Record an entry that was just applied externally: truncate any
    /// redo branch after the cursor, append, evict from the front
    /// while over either budget, and leave the cursor on the newest
    /// entry.
    pub(crate) fn record(&mut self, entry: T, entry_bytes: usize) {
        if self.cursor < self.entries.len() as isize - 1 {
            let keep = (self.cursor + 1) as usize;
            while self.entries.len() > keep {
                self.entries.pop_back();
                self.total_bytes -= self.entry_bytes.pop_back().unwrap_or(0);
            }
        }
        self.entries.push_back(entry);
        self.entry_bytes.push_back(entry_bytes);
        self.total_bytes += entry_bytes;
        // Existing linear front-eviction policy (TASK-309's
        // `pop_front`), extended with the byte budget (TASK-344).
        while !self.entries.is_empty()
            && (self.entries.len() > self.max_entries
                || (self.entries.len() > 1 && self.total_bytes > self.max_bytes))
        {
            self.entries.pop_front();
            self.total_bytes -= self.entry_bytes.pop_front().unwrap_or(0);
            self.cursor -= 1;
        }
        self.cursor = self.entries.len() as isize - 1;
    }

    /// Number of entries currently retained.
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    /// Current cursor position (`-1` = before start).
    pub(crate) fn cursor(&self) -> isize {
        self.cursor
    }

    /// Undo transition (TASK-432): run `apply` on the entry at the
    /// cursor and move the cursor one entry back **only if it
    /// succeeds**, returning whatever `apply` returned.
    ///
    /// - Nothing to undo: returns `nothing_to_undo` without calling
    ///   `apply` and without moving the cursor. Each log family maps
    ///   this to its own public "nothing to undo" error, unchanged.
    /// - `apply` fails: its error is returned unchanged and the
    ///   cursor stays put, so the entry remains undoable.
    ///
    /// The cursor moves exclusively here and in
    /// [`transition_redo`](Self::transition_redo); `record`/`clear`
    /// reposition it as part of their own bookkeeping. This does not
    /// roll back the caller's document — see the module docs on
    /// applier atomicity.
    pub(crate) fn transition_undo<R, E>(
        &mut self,
        nothing_to_undo: E,
        apply: impl FnOnce(&T) -> Result<R, E>,
    ) -> Result<R, E> {
        if !self.can_undo() {
            return Err(nothing_to_undo);
        }
        let idx = self.cursor as usize;
        let Some(entry) = self.entries.get(idx) else {
            return Err(nothing_to_undo);
        };
        let result = apply(entry)?;
        self.cursor -= 1;
        Ok(result)
    }

    /// Redo transition (TASK-432): run `apply` on the entry after the
    /// cursor and move the cursor one entry forward **only if it
    /// succeeds**, returning whatever `apply` returned.
    ///
    /// - Nothing to redo: returns `nothing_to_redo` without calling
    ///   `apply` and without moving the cursor. Each log family maps
    ///   this to its own public "nothing to redo" error, unchanged.
    /// - `apply` fails: its error is returned unchanged and the
    ///   cursor stays put, so the entry remains redoable. (The
    ///   pre-TASK-432 asset/logic `redo`s advanced the cursor before
    ///   applying, losing exactly this case.)
    pub(crate) fn transition_redo<R, E>(
        &mut self,
        nothing_to_redo: E,
        apply: impl FnOnce(&T) -> Result<R, E>,
    ) -> Result<R, E> {
        if !self.can_redo() {
            return Err(nothing_to_redo);
        }
        let idx = (self.cursor + 1) as usize;
        let Some(entry) = self.entries.get(idx) else {
            return Err(nothing_to_redo);
        };
        let result = apply(entry)?;
        self.cursor += 1;
        Ok(result)
    }

    /// True if there is an entry that can be undone.
    pub(crate) fn can_undo(&self) -> bool {
        self.cursor >= 0
    }

    /// True if there is an entry that can be redone.
    pub(crate) fn can_redo(&self) -> bool {
        self.cursor < self.entries.len() as isize - 1
    }

    /// Estimated total retained bytes (sum of per-entry estimates).
    pub(crate) fn estimated_bytes(&self) -> usize {
        self.total_bytes
    }

    /// The count budget this history was created with.
    pub(crate) fn max_entries(&self) -> usize {
        self.max_entries
    }

    /// The byte budget this history was created with.
    pub(crate) fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    /// Bounded read-only view over the retained entries, oldest
    /// first. This — not the inner deque — is what the public log
    /// accessors hand out (TASK-344).
    pub(crate) fn view(&self) -> HistoryView<'_, T> {
        HistoryView {
            entries: &self.entries,
        }
    }

    /// Iterate entries newest first.
    pub(crate) fn iter_rev(&self) -> impl Iterator<Item = &T> {
        self.entries.iter().rev()
    }

    /// Reset to empty; cursor returns before start.
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.entry_bytes.clear();
        self.total_bytes = 0;
        self.cursor = CURSOR_BEFORE_START;
    }
}

impl<T: Clone> BoundedHistory<T> {
    /// Owned snapshot of all retained entries, oldest first.
    pub(crate) fn snapshot(&self) -> Vec<T> {
        self.entries.iter().cloned().collect()
    }
}

/// Bounded read-only view over a history's retained entries, oldest
/// first (TASK-344).
///
/// Returned by the operation-log accessors (`get_log` on all three
/// log families) instead of the inner container: callers can index,
/// iterate and measure the retained entries, but cannot reach,
/// mutate, or depend on the `VecDeque` storage the history uses
/// internally. The view covers exactly the entries retained under
/// the history's count and byte budgets at borrow time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryView<'a, T> {
    entries: &'a VecDeque<T>,
}

impl<'a, T> HistoryView<'a, T> {
    /// Number of retained entries visible through this view.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when no entries are retained.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Iterate the visible entries, oldest first.
    pub fn iter(&self) -> std::collections::vec_deque::Iter<'_, T> {
        self.entries.iter()
    }

    /// The visible entry at `index` (oldest first), when present.
    pub fn get(&self, index: usize) -> Option<&'a T> {
        self.entries.get(index)
    }

    /// Oldest visible entry, when any.
    pub fn first(&self) -> Option<&'a T> {
        self.entries.front()
    }

    /// Newest visible entry, when any.
    pub fn last(&self) -> Option<&'a T> {
        self.entries.back()
    }
}

impl<T> Index<usize> for HistoryView<'_, T> {
    type Output = T;

    /// Visible entry at `index` (oldest first); panics when out of
    /// range, mirroring slice/deque indexing on the previous
    /// container-returning accessors.
    fn index(&self, index: usize) -> &T {
        &self.entries[index]
    }
}

impl<'a, T> IntoIterator for HistoryView<'a, T> {
    type Item = &'a T;
    type IntoIter = std::collections::vec_deque::Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.iter()
    }
}

impl<'a, T> IntoIterator for &'a HistoryView<'a, T> {
    type Item = &'a T;
    type IntoIter = std::collections::vec_deque::Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history(max_entries: usize, max_bytes: usize) -> BoundedHistory<String> {
        BoundedHistory::with_limits(max_entries, max_bytes)
    }

    #[test]
    fn count_budget_evicts_oldest_first() {
        let mut h = history(2, usize::MAX);
        h.record("a".to_string(), 1);
        h.record("b".to_string(), 1);
        h.record("c".to_string(), 1);
        assert_eq!(h.len(), 2);
        assert_eq!(h.view()[0].as_str(), "b");
        assert_eq!(h.view()[1].as_str(), "c");
        assert_eq!(h.cursor(), 1);
        assert_eq!(h.estimated_bytes(), 2);
    }

    #[test]
    fn byte_budget_evicts_oldest_first() {
        // Budget fits two 100-byte entries, not three.
        let mut h = history(1000, 250);
        h.record("a".to_string(), 100);
        h.record("b".to_string(), 100);
        h.record("c".to_string(), 100);
        assert_eq!(h.len(), 2);
        assert_eq!(h.view()[0].as_str(), "b");
        assert_eq!(h.estimated_bytes(), 200);
        assert!(h.estimated_bytes() <= h.max_bytes());
        assert!(h.can_undo());
    }

    #[test]
    fn newest_entry_survives_even_when_it_alone_exceeds_byte_budget() {
        let mut h = history(1000, 10);
        h.record("oversized".to_string(), 500);
        assert_eq!(h.len(), 1);
        assert_eq!(h.cursor(), 0);
        assert!(h.can_undo(), "just-recorded entry stays undoable");
        // A second oversized entry evicts the first, keeping the newest.
        h.record("also-oversized".to_string(), 500);
        assert_eq!(h.len(), 1);
        assert_eq!(h.view()[0].as_str(), "also-oversized");
        assert_eq!(h.estimated_bytes(), 500);
    }

    #[test]
    fn disabled_history_retains_nothing() {
        // TASK-433: no-retention is an explicit opt-in (`disabled()` /
        // a zero count budget), never an accidental `Default` — the
        // core no longer implements `Default` at all.
        let mut h = BoundedHistory::<String>::disabled();
        assert_eq!(h.max_entries(), 0);
        assert_eq!(h.max_bytes(), 0);
        h.record("a".to_string(), 1);
        assert_eq!(h.len(), 0);
        assert_eq!(h.cursor(), CURSOR_BEFORE_START);
        assert!(!h.can_undo());

        // The spelled-out zero budget behaves identically.
        let mut zero = history(0, usize::MAX);
        zero.record("a".to_string(), 1);
        assert_eq!(zero.len(), 0);
        assert!(!zero.can_undo());
    }

    #[test]
    fn recording_after_undo_truncates_redo_and_reclaims_bytes() {
        let mut h = history(1000, 250);
        h.record("a".to_string(), 100);
        h.record("b".to_string(), 100);
        h.transition_undo("nothing".to_string(), |_| Ok::<(), String>(()))
            .unwrap();
        h.record("c".to_string(), 100);
        // "b" was truncated before "c" was appended: bytes stay honest.
        assert_eq!(h.len(), 2);
        assert_eq!(h.estimated_bytes(), 200);
        assert_eq!(h.view()[1].as_str(), "c");
        assert!(!h.can_redo());
    }

    #[test]
    fn clear_resets_entries_bytes_and_cursor() {
        let mut h = history(1000, 250);
        h.record("a".to_string(), 100);
        h.clear();
        assert_eq!(h.len(), 0);
        assert_eq!(h.estimated_bytes(), 0);
        assert_eq!(h.cursor(), CURSOR_BEFORE_START);
    }

    #[test]
    fn view_exposes_retained_entries_without_the_container() {
        let mut h = history(2, usize::MAX);
        h.record("a".to_string(), 1);
        h.record("b".to_string(), 1);
        h.record("c".to_string(), 1);
        let view = h.view();
        assert_eq!(view.len(), 2);
        assert!(!view.is_empty());
        assert_eq!(view[0].as_str(), "b");
        assert_eq!(view.get(1).map(String::as_str), Some("c"));
        assert_eq!(view.first().map(String::as_str), Some("b"));
        assert_eq!(view.last().map(String::as_str), Some("c"));
        let via_iter: Vec<&str> = view.iter().map(String::as_str).collect();
        assert_eq!(via_iter, ["b", "c"]);
        let via_into: Vec<&str> = view.into_iter().map(String::as_str).collect();
        assert_eq!(via_into, ["b", "c"]);
    }

    // ── TASK-432: safe transitions ──────────────────────────────────────────

    #[test]
    fn transition_undo_moves_cursor_only_on_success() {
        let mut h = history(10, usize::MAX);
        h.record("a".to_string(), 1);
        h.record("b".to_string(), 1);
        // Failure: error preserved unchanged, cursor untouched.
        let err = h.transition_undo("nothing".to_string(), |e| {
            Err::<(), String>(format!("boom:{e}"))
        });
        assert_eq!(err, Err("boom:b".to_string()));
        assert_eq!(h.cursor(), 1);
        assert!(h.can_undo(), "entry stays undoable after a failed undo");
        // Success: cursor moves back and the apply result comes back.
        let applied = h
            .transition_undo("nothing".to_string(), |e| Ok::<String, String>(e.clone()))
            .unwrap();
        assert_eq!(applied, "b");
        assert_eq!(h.cursor(), 0);
    }

    #[test]
    fn transition_redo_moves_cursor_only_on_success() {
        let mut h = history(10, usize::MAX);
        h.record("a".to_string(), 1);
        h.record("b".to_string(), 1);
        h.transition_undo("nothing".to_string(), |_| Ok::<(), String>(()))
            .unwrap();
        assert_eq!(h.cursor(), 0);
        // Failure: the pre-TASK-432 asset/logic redo bug advanced here.
        let err = h.transition_redo("nothing".to_string(), |e| {
            Err::<(), String>(format!("boom:{e}"))
        });
        assert_eq!(err, Err("boom:b".to_string()));
        assert_eq!(h.cursor(), 0, "failed redo must not advance the cursor");
        assert!(h.can_redo(), "entry stays redoable after a failed redo");
        // Success: cursor moves forward and the apply result comes back.
        let applied = h
            .transition_redo("nothing".to_string(), |e| Ok::<String, String>(e.clone()))
            .unwrap();
        assert_eq!(applied, "b");
        assert_eq!(h.cursor(), 1);
        assert!(!h.can_redo());
    }

    #[test]
    fn transitions_on_empty_or_at_limit_return_caller_error_without_moving() {
        let mut h = history(10, usize::MAX);
        let err = h.transition_undo("no-undo".to_string(), |_| Ok::<(), String>(()));
        assert_eq!(err, Err("no-undo".to_string()));
        assert_eq!(h.cursor(), -1);
        let err = h.transition_redo("no-redo".to_string(), |_| Ok::<(), String>(()));
        assert_eq!(err, Err("no-redo".to_string()));
        assert_eq!(h.cursor(), -1);
        // Redo at the end is a limit, not a success.
        h.record("a".to_string(), 1);
        let err = h.transition_redo("no-redo".to_string(), |_| Ok::<(), String>(()));
        assert_eq!(err, Err("no-redo".to_string()));
        assert_eq!(h.cursor(), 0);
    }
}
