//! Common in-memory [`ProjectStore`] implementation (TASK-682).
//!
//! This is the single implementation shared by the native adapter in
//! `editor-application` (`adapters::in_memory`) and the WASM-memory
//! adapter in `editor-storage-web` (`memory_bridge`), which previously
//! carried two normalized-identical copies (R25-12 inventory: 96 shared
//! lines). Both adapters now re-export this type under their historic
//! paths, so consumers keep compiling against the same signatures.
//!
//! The type lives here — in the crate that already owns the
//! [`ProjectStore`] trait and that both destinations depend on — and
//! uses only `std`, so it drags no native dependency into the WASM
//! build (`editor-storage-web` does not depend on
//! `editor-application`, and neither gains a new dependency).
//!
//! ## CAS guarantees (TASK-422, TASK-682)
//!
//! [`ProjectStore::create_new`] / [`ProjectStore::replace_if_revision`]
//! hold the entries write lock across the check and the insert:
//! threads sharing one instance cannot both win — with an identical
//! expected revision exactly one writer is `Written`/`Created` and
//! the others get the typed conflict, never an error and never a
//! second win. Separate instances share nothing: two stores stay
//! fully isolated (a write or a CAS win in one is invisible to the
//! other), and nothing is durable — state dies with the process.

use super::{CreateOutcome, ProjectStore, ReplaceOutcome, StoreEntry, StoreError};
use crate::revision::revision_of_bytes;
use std::collections::HashMap;
use std::pin::Pin;
use std::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};

/// In-memory project store backed by a `RwLock<HashMap>`.
#[derive(Debug, Default)]
pub struct InMemoryProjectStore {
    entries: RwLock<HashMap<String, (Vec<u8>, u64)>>,
    next_modified_ms: RwLock<u64>,
}

impl InMemoryProjectStore {
    /// Create a new empty in-memory project store.
    pub fn new() -> Self {
        Self::default()
    }

    fn now_ms(&self) -> Result<u64, StoreError> {
        let mut next = self.next_modified_ms.write().map_err(lock_poisoned)?;
        let current = *next;
        *next += 1;
        Ok(current)
    }
}

/// Map a lock poisoning error to [`StoreError::LockPoisoned`].
fn lock_poisoned<T>(_: std::sync::PoisonError<RwLockWriteGuard<'_, T>>) -> StoreError {
    StoreError::LockPoisoned
}

/// Map a read-lock poisoning error to [`StoreError::LockPoisoned`].
fn lock_poisoned_read<T>(_: std::sync::PoisonError<RwLockReadGuard<'_, T>>) -> StoreError {
    StoreError::LockPoisoned
}

impl ProjectStore for InMemoryProjectStore {
    fn list(&self, prefix: &str) -> Result<Vec<StoreEntry>, StoreError> {
        let entries = self.entries.read().map_err(lock_poisoned_read)?;
        Ok(entries
            .iter()
            .filter(|(p, _)| p.starts_with(prefix))
            .map(|(p, (b, m))| StoreEntry {
                path: p.clone(),
                size: b.len() as u64,
                modified_ms: *m,
            })
            .collect())
    }

    fn read(&self, path: &str) -> Result<Vec<u8>, StoreError> {
        self.entries
            .read()
            .map_err(lock_poisoned_read)?
            .get(path)
            .map(|(b, _)| b.clone())
            .ok_or_else(|| StoreError::NotFound(path.to_string()))
    }

    fn write(&self, path: &str, bytes: &[u8], atomic: bool) -> Result<(), StoreError> {
        // In-memory writes are infallible (HashMap insert succeeds unless
        // OOM), so the atomic flag is observable at the API surface only.
        // Real rollback semantics live in `OpfsProjectStore` flush-time.
        let _ = atomic;
        let mut entries = self.entries.write().map_err(lock_poisoned)?;
        entries.insert(path.to_string(), (bytes.to_vec(), self.now_ms()?));
        Ok(())
    }

    fn delete(&self, path: &str) -> Result<(), StoreError> {
        self.entries.write().map_err(lock_poisoned)?.remove(path);
        Ok(())
    }

    fn exists(&self, path: &str) -> Result<bool, StoreError> {
        Ok(self
            .entries
            .read()
            .map_err(lock_poisoned_read)?
            .contains_key(path))
    }

    /// CAS override — the entries write lock is held across the check
    /// and the insert, so concurrent threads on this store cannot both
    /// win (the port default's check-then-write would race here).
    fn create_new(&self, path: &str, bytes: &[u8]) -> Result<CreateOutcome, StoreError> {
        let mut entries = self.entries.write().map_err(lock_poisoned)?;
        if entries.contains_key(path) {
            return Ok(CreateOutcome::AlreadyExists);
        }
        entries.insert(path.to_string(), (bytes.to_vec(), self.now_ms()?));
        Ok(CreateOutcome::Created)
    }

    fn replace_if_revision(
        &self,
        path: &str,
        expected: Option<&str>,
        bytes: &[u8],
    ) -> Result<ReplaceOutcome, StoreError> {
        let mut entries = self.entries.write().map_err(lock_poisoned)?;
        if let Some(expected) = expected {
            let actual = entries
                .get(path)
                .map(|(current, _)| revision_of_bytes(current));
            if actual.as_deref() != Some(expected) {
                return Ok(ReplaceOutcome::RevisionConflict { actual });
            }
        }
        entries.insert(path.to_string(), (bytes.to_vec(), self.now_ms()?));
        Ok(ReplaceOutcome::Written)
    }

    fn flush(&self) -> Pin<Box<dyn Future<Output = Result<(), StoreError>> + '_>> {
        Box::pin(async { Ok(()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::conformance;

    #[test]
    fn write_then_read() {
        let s = InMemoryProjectStore::new();
        s.write("a.txt", b"hello", false).unwrap();
        assert_eq!(s.read("a.txt").unwrap(), b"hello");
    }

    #[test]
    fn list_filters_by_prefix() {
        let s = InMemoryProjectStore::new();
        s.write("a/b.txt", b"1", false).unwrap();
        s.write("a/c.txt", b"2", false).unwrap();
        s.write("d.txt", b"3", false).unwrap();
        let xs = s.list("a/").unwrap();
        assert_eq!(xs.len(), 2);
    }

    #[test]
    fn delete_removes_entry() {
        let s = InMemoryProjectStore::new();
        s.write("a.txt", b"hello", false).unwrap();
        s.delete("a.txt").unwrap();
        assert!(!s.exists("a.txt").unwrap());
    }

    #[test]
    fn exists_correctly_reports_missing() {
        let s = InMemoryProjectStore::new();
        assert!(!s.exists("nope.txt").unwrap());
    }

    #[test]
    fn read_missing_returns_not_found() {
        let s = InMemoryProjectStore::new();
        assert!(matches!(s.read("nope.txt"), Err(StoreError::NotFound(_))));
    }

    #[test]
    fn atomic_write_does_not_lose_data_on_collision() {
        let s = InMemoryProjectStore::new();
        s.write("a.txt", b"original", true).unwrap();
        assert_eq!(s.read("a.txt").unwrap(), b"original");
        s.write("a.txt", b"updated", true).unwrap();
        assert_eq!(s.read("a.txt").unwrap(), b"updated");
    }

    #[test]
    fn atomic_write_read_after_write_is_visible_immediately() {
        let s = InMemoryProjectStore::new();
        s.write("rt.txt", b"first", true).unwrap();
        assert_eq!(s.read("rt.txt").unwrap(), b"first");
        s.write("rt.txt", b"second", true).unwrap();
        assert_eq!(s.read("rt.txt").unwrap(), b"second");
        let entries = s.list("").unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path, "rt.txt");
        assert_eq!(entries[0].size, b"second".len() as u64);
    }

    #[test]
    fn atomic_and_non_atomic_converge_on_same_mirror_state() {
        let a = InMemoryProjectStore::new();
        let b = InMemoryProjectStore::new();
        a.write("x.txt", b"payload", true).unwrap();
        b.write("x.txt", b"payload", false).unwrap();
        assert_eq!(a.read("x.txt").unwrap(), b.read("x.txt").unwrap());
    }

    /// CAS override — second creator loses, first bytes kept.
    #[test]
    fn create_new_second_creator_loses_and_first_bytes_are_kept() {
        let s = InMemoryProjectStore::new();
        assert_eq!(
            s.create_new("scenes/a.json", b"first").unwrap(),
            CreateOutcome::Created
        );
        assert_eq!(
            s.create_new("scenes/a.json", b"second").unwrap(),
            CreateOutcome::AlreadyExists
        );
        assert_eq!(s.read("scenes/a.json").unwrap(), b"first");
    }

    /// CAS override — guarded replace conflicts typed, leaves bytes
    /// untouched, and reports the actual revision; unconditional
    /// replace still writes.
    #[test]
    fn replace_if_revision_conflict_leaves_bytes_untouched() {
        let s = InMemoryProjectStore::new();
        s.create_new("a.json", b"v1").unwrap();
        let rev1 = revision_of_bytes(b"v1");
        assert_eq!(
            s.replace_if_revision("a.json", Some(&rev1), b"v2").unwrap(),
            ReplaceOutcome::Written
        );
        let rev2 = revision_of_bytes(b"v2");
        assert_eq!(
            s.replace_if_revision("a.json", Some(&rev1), b"v3-stale")
                .unwrap(),
            ReplaceOutcome::RevisionConflict {
                actual: Some(rev2.clone())
            }
        );
        assert_eq!(s.read("a.json").unwrap(), b"v2");
        // Expected revision against a missing entry conflicts with
        // `actual: None` and creates nothing.
        assert_eq!(
            s.replace_if_revision("missing.json", Some(&rev1), b"x")
                .unwrap(),
            ReplaceOutcome::RevisionConflict { actual: None }
        );
        assert!(!s.exists("missing.json").unwrap());
        assert_eq!(
            s.replace_if_revision("a.json", None, b"v4").unwrap(),
            ReplaceOutcome::Written
        );
        assert_eq!(s.read("a.json").unwrap(), b"v4");
    }

    #[test]
    fn write_returns_correct_entry_metadata() {
        let s = InMemoryProjectStore::new();
        s.write("a.txt", b"hello", false).unwrap();
        let xs = s.list("").unwrap();
        assert_eq!(xs.len(), 1);
        assert_eq!(xs[0].path, "a.txt");
        assert_eq!(xs[0].size, 5);
    }

    /// The shared conformance suite (sequential CAS contract) passes
    /// against the common implementation.
    #[test]
    fn shared_conformance_suite_passes() {
        let s = InMemoryProjectStore::new();
        conformance::run_project_store_conformance(&s)
            .expect("common in-memory store must satisfy the shared CAS suite");
    }

    /// Declared scope is threads sharing one instance — exactly one
    /// creator / guarded writer wins, losers get the typed outcome,
    /// never an error and never a second win.
    #[test]
    fn concurrent_cas_exactly_one_wins_per_instance() {
        use std::sync::Arc;
        let store: Arc<dyn ProjectStore> = Arc::new(InMemoryProjectStore::new());

        let payloads: Vec<Vec<u8>> = (0..8)
            .map(|i| format!("creator-{i}").into_bytes())
            .collect();
        let outcomes = conformance::concurrent_create_new(
            std::slice::from_ref(&store),
            "task682/race.json",
            &payloads,
        );
        let winners: Vec<usize> = outcomes
            .iter()
            .enumerate()
            .filter(|(_, o)| matches!(o, Ok(CreateOutcome::Created)))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(
            winners.len(),
            1,
            "exactly one creator must win: {outcomes:?}"
        );
        assert!(
            outcomes
                .iter()
                .all(|o| matches!(o, Ok(CreateOutcome::Created | CreateOutcome::AlreadyExists))),
            "losers must be typed AlreadyExists, never Err: {outcomes:?}"
        );
        assert_eq!(
            store.read("task682/race.json").unwrap(),
            payloads[winners[0]],
            "stored bytes must be the winner's"
        );

        let rev = revision_of_bytes(&payloads[winners[0]]);
        let payloads: Vec<Vec<u8>> = (0..8).map(|i| format!("writer-{i}").into_bytes()).collect();
        let outcomes = conformance::concurrent_replace_if_revision(
            std::slice::from_ref(&store),
            "task682/race.json",
            &rev,
            &payloads,
        );
        let winners: Vec<usize> = outcomes
            .iter()
            .enumerate()
            .filter(|(_, o)| matches!(o, Ok(ReplaceOutcome::Written)))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(
            winners.len(),
            1,
            "exactly one guarded writer must win: {outcomes:?}"
        );
        let winner_rev = revision_of_bytes(&payloads[winners[0]]);
        assert!(
            outcomes.iter().enumerate().all(|(i, o)| {
                i == winners[0]
                    || matches!(
                        o,
                        Ok(ReplaceOutcome::RevisionConflict { actual: Some(a) }) if *a == winner_rev
                    )
            }),
            "losers must conflict naming the winner revision: {outcomes:?}"
        );
        assert_eq!(
            store.read("task682/race.json").unwrap(),
            payloads[winners[0]]
        );
    }

    /// TASK-682 AC2 (sequential form): two writers guarded by the
    /// identical revision — only the first wins; the second conflicts
    /// typed and stores nothing. The concurrently raced form of the
    /// same guarantee is `concurrent_cas_exactly_one_wins_per_instance`.
    #[test]
    fn identical_revision_two_writers_single_winner() {
        let s = InMemoryProjectStore::new();
        s.write("doc.json", b"v1", false).unwrap();
        let rev1 = revision_of_bytes(b"v1");
        assert_eq!(
            s.replace_if_revision("doc.json", Some(&rev1), b"writer-a")
                .unwrap(),
            ReplaceOutcome::Written
        );
        let rev_a = revision_of_bytes(b"writer-a");
        assert_eq!(
            s.replace_if_revision("doc.json", Some(&rev1), b"writer-b")
                .unwrap(),
            ReplaceOutcome::RevisionConflict {
                actual: Some(rev_a)
            }
        );
        assert_eq!(s.read("doc.json").unwrap(), b"writer-a");
    }

    /// TASK-682 AC2 (isolation): two stores share nothing — a CAS win
    /// in one neither appears in nor blocks the other, and an
    /// identical-revision guarded write wins independently per store.
    #[test]
    fn two_stores_stay_isolated() {
        let a = InMemoryProjectStore::new();
        let b = InMemoryProjectStore::new();
        assert_eq!(
            a.create_new("shared/path.json", b"a-bytes").unwrap(),
            CreateOutcome::Created
        );
        assert!(
            !b.exists("shared/path.json").unwrap(),
            "a's entry must not leak into b"
        );
        assert_eq!(
            b.create_new("shared/path.json", b"b-bytes").unwrap(),
            CreateOutcome::Created,
            "b must win creation independently in its own store"
        );
        assert_eq!(a.read("shared/path.json").unwrap(), b"a-bytes");
        assert_eq!(b.read("shared/path.json").unwrap(), b"b-bytes");

        // Identical expected revision wins once per store, and each
        // store keeps only its own winner's bytes.
        let rev = revision_of_bytes(b"base");
        a.write("guarded.json", b"base", false).unwrap();
        b.write("guarded.json", b"base", false).unwrap();
        assert_eq!(
            a.replace_if_revision("guarded.json", Some(&rev), b"a-wins")
                .unwrap(),
            ReplaceOutcome::Written
        );
        assert_eq!(b.read("guarded.json").unwrap(), b"base");
        assert_eq!(
            b.replace_if_revision("guarded.json", Some(&rev), b"b-wins")
                .unwrap(),
            ReplaceOutcome::Written
        );
        assert_eq!(a.read("guarded.json").unwrap(), b"a-wins");
        assert_eq!(b.read("guarded.json").unwrap(), b"b-wins");
    }
}
