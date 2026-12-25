//! Shared [`ProjectStore`] conformance suite (TASK-422).
//!
//! One CAS contract, exercised against every adapter that can run
//! natively, so adapters cannot silently drift apart:
//!
//! - `editor-application` integration tests run
//!   [`run_project_store_conformance`] plus the concurrent helpers
//!   against `FilesystemProjectStore` and the application
//!   `InMemoryProjectStore`;
//! - `editor-storage-web` unit tests run the same suite against its
//!   `InMemoryProjectStore` (`memory_bridge`) and against
//!   `OpfsProjectStore` over the native `MemoryBridge` fake (the same
//!   `OpfsCore` mirror/flush code compiled for wasm32).
//!
//! What the suite does NOT promise — declared per adapter in
//! [`super`] and in each adapter's docs (TASK-422):
//!
//! - The port-default check-then-write is only sequentially correct;
//!   the concurrent helpers must never be run against a store that
//!   relies on the default under threads/processes.
//! - `OpfsProjectStore` CAS is atomic within one store instance
//!   (one browser context). Cross-tab / cross-worker atomicity does
//!   not exist: each context holds its own mirror and the last
//!   `flush` wins durably. A real-Chromium run of this suite is
//!   NOT_RUN: there is no wasm/JS CAS surface (`create_new` /
//!   `replace_if_revision` have no browser callers; production
//!   browser saves are `write` + `flush` with `atomic: false`).
//!   Unblocking it needs a wasm CAS export, not a new store.
//! - [`poll_flush`] drives the flush future with a no-op waker and
//!   a bounded poll budget, so it assumes a flush that completes
//!   without suspending on real IO (every native adapter). The
//!   wasm OPFS flush pends on JS promises and needs a real executor.

use super::{CreateOutcome, ProjectStore, ReplaceOutcome, StoreError};
use crate::revision::revision_of_bytes;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Barrier};
use std::task::{Context, Poll, Wake, Waker};

/// Drive [`ProjectStore::flush`] to completion with a no-op waker.
///
/// Bounded: after 10_000 pending polls this returns `Err` instead of
/// spinning forever (see the module docs for which flushes pend).
pub fn poll_flush(store: &dyn ProjectStore) -> Result<(), String> {
    struct NoopWake;
    impl Wake for NoopWake {
        fn wake(self: Arc<Self>) {}
    }
    let waker = Waker::from(Arc::new(NoopWake));
    let mut cx = Context::from_waker(&waker);
    let mut fut: Pin<Box<dyn Future<Output = Result<(), StoreError>> + '_>> = store.flush();
    for _ in 0..10_000 {
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(Ok(())) => return Ok(()),
            Poll::Ready(Err(error)) => return Err(format!("flush failed: {error}")),
            Poll::Pending => {}
        }
    }
    Err("flush still pending after 10000 polls; this suite assumes a non-suspending flush".into())
}

fn check(condition: bool, message: impl Into<String>) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.into())
    }
}

/// Sequential CAS + basic port contract. `store` must start empty
/// (or at least without entries under the `task422/` prefix).
///
/// Returns `Err` with a case-naming message on the first violated
/// expectation; callers map it to a test failure with their adapter
/// name attached.
pub fn run_project_store_conformance(store: &dyn ProjectStore) -> Result<(), String> {
    let doc = "task422/doc.json";
    let plain = "task422/plain.txt";
    let empty = "task422/empty.bin";
    let missing = "task422/missing.json";
    let v1: &[u8] = b"task422-v1";
    let v2: &[u8] = b"task422-v2";
    let v3: &[u8] = b"task422-v3";
    let rev1 = revision_of_bytes(v1);
    let rev2 = revision_of_bytes(v2);

    // Basic port surface: absent entry, NotFound, list prefix.
    check(
        !store.exists(doc).map_err(|e| e.to_string())?,
        "doc must start absent",
    )?;
    check(
        matches!(store.read(doc), Err(StoreError::NotFound(_))),
        "read of absent entry must be NotFound",
    )?;
    check(
        !store.exists(missing).map_err(|e| e.to_string())?,
        "missing must start absent",
    )?;

    // create_new: exactly the first creator wins, bytes kept.
    check(
        store.create_new(doc, v1).map_err(|e| e.to_string())? == CreateOutcome::Created,
        "first create_new must be Created",
    )?;
    check(
        store
            .create_new(doc, b"intruder")
            .map_err(|e| e.to_string())?
            == CreateOutcome::AlreadyExists,
        "second create_new must be AlreadyExists",
    )?;
    check(
        store.read(doc).map_err(|e| e.to_string())? == v1,
        "create_new loser must not overwrite the first bytes",
    )?;

    // create_new against a plain-write entry loses the same way.
    store
        .write(plain, b"plain", false)
        .map_err(|e| e.to_string())?;
    check(
        store
            .create_new(plain, b"other")
            .map_err(|e| e.to_string())?
            == CreateOutcome::AlreadyExists,
        "create_new over a written entry must be AlreadyExists",
    )?;
    check(
        store.read(plain).map_err(|e| e.to_string())? == b"plain",
        "plain entry bytes must survive a losing create_new",
    )?;

    // replace_if_revision: guarded writer wins once, stale writer
    // conflicts naming the winner revision, bytes untouched.
    check(
        store
            .replace_if_revision(doc, Some(&rev1), v2)
            .map_err(|e| e.to_string())?
            == ReplaceOutcome::Written,
        "replace with the current revision must be Written",
    )?;
    check(
        store
            .replace_if_revision(doc, Some(&rev1), b"stale")
            .map_err(|e| e.to_string())?
            == ReplaceOutcome::RevisionConflict {
                actual: Some(rev2.clone()),
            },
        "stale replace must conflict with the winner revision",
    )?;
    check(
        store.read(doc).map_err(|e| e.to_string())? == v2,
        "conflicting replace must leave stored bytes untouched",
    )?;

    // Expected revision against a missing entry: conflict, no create.
    check(
        store
            .replace_if_revision(missing, Some(&rev1), b"x")
            .map_err(|e| e.to_string())?
            == ReplaceOutcome::RevisionConflict { actual: None },
        "replace on missing entry with expected revision must conflict with actual None",
    )?;
    check(
        !store.exists(missing).map_err(|e| e.to_string())?,
        "conflicting replace must create nothing",
    )?;

    // Unconditional replace (expected None) always writes.
    check(
        store
            .replace_if_revision(doc, None, v3)
            .map_err(|e| e.to_string())?
            == ReplaceOutcome::Written,
        "unconditional replace must be Written",
    )?;
    check(
        store.read(doc).map_err(|e| e.to_string())? == v3,
        "unconditional replace bytes must be readable",
    )?;

    // Empty payload is a real entry with the empty-bytes revision.
    check(
        store.create_new(empty, b"").map_err(|e| e.to_string())? == CreateOutcome::Created,
        "create_new of empty bytes must be Created",
    )?;
    let rev_empty = revision_of_bytes(b"");
    check(
        store
            .replace_if_revision(empty, Some(&rev_empty), b"filled")
            .map_err(|e| e.to_string())?
            == ReplaceOutcome::Written,
        "replace guarded by the empty-bytes revision must be Written",
    )?;

    // Delete resets creation: stale revision conflicts with None,
    // then create_new wins again.
    let rev3 = revision_of_bytes(v3);
    store.delete(doc).map_err(|e| e.to_string())?;
    check(
        !store.exists(doc).map_err(|e| e.to_string())?,
        "deleted entry must be absent",
    )?;
    check(
        store
            .replace_if_revision(doc, Some(&rev3), b"ghost")
            .map_err(|e| e.to_string())?
            == ReplaceOutcome::RevisionConflict { actual: None },
        "replace after delete must conflict with actual None",
    )?;
    check(
        store.create_new(doc, v1).map_err(|e| e.to_string())? == CreateOutcome::Created,
        "create_new after delete must win again",
    )?;

    // Listing under the suite prefix sees the surviving entries.
    let listed: Vec<String> = store
        .list("task422/")
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|entry| entry.path)
        .collect();
    for expected in [doc, plain, empty] {
        check(
            listed.iter().any(|p| p == expected),
            format!("list(task422/) must contain {expected}, got {listed:?}"),
        )?;
    }

    poll_flush(store)
}

/// Race `payloads.len()` threads through `create_new` on one path.
/// Thread `i` uses `stores[i % stores.len()]` (pass one store for a
/// shared instance, or several instances over one root to race
/// across instances). Outcomes are returned in thread order; the
/// caller asserts its declared policy (exactly one `Created` for
/// adapters that promise CAS atomicity in this scope).
pub fn concurrent_create_new(
    stores: &[Arc<dyn ProjectStore>],
    path: &str,
    payloads: &[Vec<u8>],
) -> Vec<Result<CreateOutcome, StoreError>> {
    assert!(!stores.is_empty(), "concurrent_create_new needs a store");
    let barrier = Barrier::new(payloads.len());
    std::thread::scope(|scope| {
        let handles: Vec<_> = payloads
            .iter()
            .enumerate()
            .map(|(i, payload)| {
                let store = &stores[i % stores.len()];
                let barrier = &barrier;
                scope.spawn(move || {
                    barrier.wait();
                    store.create_new(path, payload)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    })
}

/// Race `payloads.len()` threads through `replace_if_revision` with
/// the same expected revision. Thread `i` uses
/// `stores[i % stores.len()]`. The caller asserts its declared
/// policy (exactly one `Written` for adapters that promise CAS
/// atomicity in this scope; losers conflict or surface a typed
/// lock error — never a second win).
pub fn concurrent_replace_if_revision(
    stores: &[Arc<dyn ProjectStore>],
    path: &str,
    expected: &str,
    payloads: &[Vec<u8>],
) -> Vec<Result<ReplaceOutcome, StoreError>> {
    assert!(
        !stores.is_empty(),
        "concurrent_replace_if_revision needs a store"
    );
    let barrier = Barrier::new(payloads.len());
    std::thread::scope(|scope| {
        let handles: Vec<_> = payloads
            .iter()
            .enumerate()
            .map(|(i, payload)| {
                let store = &stores[i % stores.len()];
                let barrier = &barrier;
                scope.spawn(move || {
                    barrier.wait();
                    store.replace_if_revision(path, Some(expected), payload)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// Test double that deliberately does NOT override the CAS
    /// methods: it pins the port-default contract (sequential
    /// check-then-write). The concurrent helpers are intentionally
    /// not run against it — under threads the default may
    /// double-win, which is exactly the declared limit.
    #[derive(Default)]
    struct DefaultOnlyStore {
        entries: Mutex<HashMap<String, Vec<u8>>>,
    }

    impl ProjectStore for DefaultOnlyStore {
        fn list(&self, prefix: &str) -> Result<Vec<super::super::StoreEntry>, StoreError> {
            let entries = self.entries.lock().unwrap();
            Ok(entries
                .keys()
                .filter(|p| p.starts_with(prefix))
                .map(|p| super::super::StoreEntry {
                    path: p.clone(),
                    size: entries[p].len() as u64,
                    modified_ms: 0,
                })
                .collect())
        }

        fn read(&self, path: &str) -> Result<Vec<u8>, StoreError> {
            self.entries
                .lock()
                .unwrap()
                .get(path)
                .cloned()
                .ok_or_else(|| StoreError::NotFound(path.to_string()))
        }

        fn write(&self, path: &str, bytes: &[u8], _atomic: bool) -> Result<(), StoreError> {
            self.entries
                .lock()
                .unwrap()
                .insert(path.to_string(), bytes.to_vec());
            Ok(())
        }

        fn delete(&self, path: &str) -> Result<(), StoreError> {
            self.entries.lock().unwrap().remove(path);
            Ok(())
        }

        fn exists(&self, path: &str) -> Result<bool, StoreError> {
            Ok(self.entries.lock().unwrap().contains_key(path))
        }

        fn flush(&self) -> Pin<Box<dyn Future<Output = Result<(), StoreError>> + '_>> {
            Box::pin(async { Ok(()) })
        }
    }

    #[test]
    fn sequential_suite_passes_on_port_default_impl() {
        let store = DefaultOnlyStore::default();
        run_project_store_conformance(&store)
            .expect("port default must satisfy the sequential CAS contract");
    }
}
