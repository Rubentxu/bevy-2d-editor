//! In-memory implementation of [`ProjectStore`] for testing and development.
//!
//! ## CAS guarantees (TASK-422)
//!
//! [`ProjectStore::create_new`] / [`ProjectStore::replace_if_revision`]
//! are overridden to hold the entries write lock across the check
//! and the insert (mirroring `editor-application`'s in-memory
//! store): threads sharing one instance cannot both win. There is
//! no durability and no cross-process scope — separate instances
//! are isolated stores that share nothing. Before TASK-422 this
//! adapter used the port's check-then-write default, which raced
//! under native threads; on the single-threaded wasm target the
//! override changes nothing observable for sequential callers.

use editor_model::ports::{CreateOutcome, ProjectStore, ReplaceOutcome, StoreEntry, StoreError};
use editor_model::revision::revision_of_bytes;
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
        // In-memory writes are infallible (HashMap insert succeeds unless OOM),
        // so the atomic flag is observable as an API-level contract only.
        // Real rollback semantics live in `OpfsProjectStore` flush-time; this
        // impl mirrors the call so that contract tests can exercise both
        // `atomic=true` and `atomic=false` paths uniformly.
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

    /// TASK-422: CAS override — the entries write lock is held
    /// across the check and the insert, so concurrent threads on
    /// this store cannot both win (the port default's
    /// check-then-write would race here).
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
    use editor_model::ports::ProjectStore;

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
        // Read-after-write invariant: even with atomic=true, the in-memory
        // mirror must reflect the new bytes synchronously. The flush-time
        // shadow dance only matters for durability, not for the user-visible
        // store contract.
        let s = InMemoryProjectStore::new();
        s.write("rt.txt", b"first", true).unwrap();
        assert_eq!(s.read("rt.txt").unwrap(), b"first");
        s.write("rt.txt", b"second", true).unwrap();
        assert_eq!(s.read("rt.txt").unwrap(), b"second");
        // The atomic flag is preserved at the entry level so that downstream
        // observers (e.g. listings) cannot distinguish atomic from non-atomic.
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

    #[test]
    fn write_returns_correct_entry_metadata() {
        let s = InMemoryProjectStore::new();
        s.write("a.txt", b"hello", false).unwrap();
        let xs = s.list("").unwrap();
        assert_eq!(xs.len(), 1);
        assert_eq!(xs[0].path, "a.txt");
        assert_eq!(xs[0].size, 5);
    }

    /// TASK-422: the shared conformance suite (sequential CAS
    /// contract) passes against this adapter.
    #[test]
    fn task422_shared_conformance_suite_passes() {
        let s = InMemoryProjectStore::new();
        editor_model::ports::conformance::run_project_store_conformance(&s)
            .expect("memory_bridge must satisfy the shared CAS suite");
    }

    /// TASK-422: declared scope is threads sharing one instance —
    /// exactly one creator / guarded writer wins, losers get the
    /// typed outcome, never an error and never a second win.
    #[test]
    fn task422_concurrent_cas_exactly_one_wins_per_instance() {
        use std::sync::Arc;
        let store: Arc<dyn ProjectStore> = Arc::new(InMemoryProjectStore::new());

        let payloads: Vec<Vec<u8>> = (0..8)
            .map(|i| format!("creator-{i}").into_bytes())
            .collect();
        let outcomes = editor_model::ports::conformance::concurrent_create_new(
            std::slice::from_ref(&store),
            "task422/race.json",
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
            store.read("task422/race.json").unwrap(),
            payloads[winners[0]],
            "stored bytes must be the winner's"
        );

        let rev = revision_of_bytes(&payloads[winners[0]]);
        let payloads: Vec<Vec<u8>> = (0..8).map(|i| format!("writer-{i}").into_bytes()).collect();
        let outcomes = editor_model::ports::conformance::concurrent_replace_if_revision(
            std::slice::from_ref(&store),
            "task422/race.json",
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
            store.read("task422/race.json").unwrap(),
            payloads[winners[0]]
        );
    }
}
