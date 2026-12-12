//! OPFS-backed [`ProjectStore`] adapter.
//!
//! ## Architecture
//!
//! - [`OpfsCore`] — pure in-memory mirror + pending-op queue. No JS deps,
//!   compiled on all targets.
//! - [`RawStoreBridge`] — async I/O abstraction. On wasm32 backed by the
//!   `window.opfs_*` JS bridge via `js_sys::Promise`; on native backed by a
//!   [`MemoryBridge`] fake for tests.
//! - `wasm_bridge` module (`#[cfg(target_arch = "wasm32")]`) — wasm32-only bridge ops
//!   and `SysClock` implementations.
//! - [`OpfsProjectStore`] — public struct used at runtime. Holds
//!   `Arc<Mutex<OpfsCore>>` + `Arc<dyn RawStoreBridge>` + `Arc<dyn Clock>`.
//!
//! ## Durability semantics
//!
//! Every [`ProjectStore::write`] / [`ProjectStore::delete`] mutates the in-memory
//! mirror immediately and enqueues a pending operation. The `flush`
//! method drains the entire queue, awaits each operation through the bridge, and
//! only returns `Ok(())` once every operation has resolved. The seven
//! `js_*` wrappers in `editor-core` call `store.write(...).then(store.flush())`
//! so their `await` only resolves after the OPFS write is durable.

use editor_model::ports::{ProjectStore, StoreEntry, StoreError};
use std::collections::{BTreeMap, VecDeque};
use std::pin::Pin;
use std::sync::{Arc, Mutex};

// Re-export RawStoreBridge so OpfsProjectStore can reference it.
pub use crate::raw_store_bridge::RawStoreBridge;

// ─────────────────────────────────────────────────────────────────────────────
// core — portable mirror + pending queue (no JS dependencies)
// ─────────────────────────────────────────────────────────────────────────────

/// A pending write or delete that must be flushed to OPFS.
#[derive(Debug, Clone)]
pub(crate) enum PendingOp {
    /// Best-effort overwrite — no rollback on failure.
    Write {
        path: String,
        bytes: Vec<u8>,
    },
    /// Atomic write realised at flush-time via the shadow-file pattern
    /// documented on `ProjectStore::write`. `shadow` is the `<path>.tmp`
    /// staging file written before the real `<path>` is committed.
    AtomicWrite {
        path: String,
        bytes: Vec<u8>,
        shadow: String,
    },
    Delete {
        path: String,
    },
}

/// Internal state: in-memory mirror + flush queue.
///
/// Compiled on ALL targets (including native) so contract tests can run without
/// a JS runtime.
#[derive(Debug)]
pub struct OpfsCore {
    /// Path → (bytes, modified_ms)
    entries: BTreeMap<String, (Vec<u8>, u64)>,
    /// Ordered queue of operations to flush to OPFS.
    pending: VecDeque<PendingOp>,
}

impl OpfsCore {
    /// Create an empty core with no pending operations.
    pub fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
            pending: VecDeque::new(),
        }
    }

    /// Pop and return all pending operations, leaving the queue empty.
    pub fn take_pending(&mut self) -> Vec<PendingOp> {
        self.pending.drain(..).collect()
    }

    /// Mirror read — used by [`ProjectStore::read`] and [`ProjectStore::exists`].
    pub fn read(&self, path: &str) -> Option<&[u8]> {
        self.entries.get(path).map(|(b, _)| b.as_slice())
    }

    /// Mirror write — mutates the in-memory mirror and enqueues a pending write op.
    ///
    /// When `atomic` is true, the entry is recorded as a [`PendingOp::AtomicWrite`]
    /// so [`OpfsCore::flush`] can realise the shadow→commit→cleanup sequence.
    /// When `atomic` is false, a plain [`PendingOp::Write`] is enqueued.
    pub fn write_atomic(&mut self, path: String, bytes: Vec<u8>, modified_ms: u64, atomic: bool) {
        self.entries
            .insert(path.clone(), (bytes.clone(), modified_ms));
        if atomic {
            let shadow = format!("{}.tmp", path);
            self.pending.push_back(PendingOp::AtomicWrite {
                path,
                bytes,
                shadow,
            });
        } else {
            self.pending.push_back(PendingOp::Write { path, bytes });
        }
    }

    /// Non-atomic mirror write — convenience wrapper kept for callers that have
    /// not been threaded through the atomic flag yet.
    pub fn write(&mut self, path: String, bytes: Vec<u8>, modified_ms: u64) {
        self.write_atomic(path, bytes, modified_ms, false);
    }

    /// Mirror-only insert used by hydrate: state recovered from durable
    /// storage must not enqueue rewrite ops, or the first flush after a
    /// reload would rewrite every file (and could fail on files the user
    /// never touched).
    pub fn insert_mirrored(&mut self, path: String, bytes: Vec<u8>, modified_ms: u64) {
        self.entries.insert(path, (bytes, modified_ms));
    }

    /// Put back operations that were drained by a failed flush, ahead of
    /// anything enqueued since. A failed (or never-attempted) op is not
    /// durable until a flush returns `Ok`, so dropping it would silently
    /// lose confirmed-by-the-mirror state and let a retry report success.
    pub fn requeue_front(&mut self, ops: Vec<PendingOp>) {
        for op in ops.into_iter().rev() {
            self.pending.push_front(op);
        }
    }

    /// Mirror delete — removes from mirror and enqueues a pending delete op.
    pub fn delete(&mut self, path: String) {
        self.entries.remove(&path);
        self.pending.push_back(PendingOp::Delete { path });
    }

    /// List all entries whose paths start with `prefix`.
    pub fn list(&self, prefix: &str) -> Vec<StoreEntry> {
        self.entries
            .iter()
            .filter(|(p, _)| p.starts_with(prefix))
            .map(|(p, (b, m))| StoreEntry {
                path: p.clone(),
                size: b.len() as u64,
                modified_ms: *m,
            })
            .collect()
    }

    /// Pure function: split a list of OPFS paths into (orphans, real).
    ///
    /// Orphans are paths ending in `.tmp` — these are atomic-write
    /// shadows left behind by a crash mid-write. The hydrate path
    /// deletes them before reading real files.
    ///
    /// This function is `pub` (visible to unit tests) so the orphan-detection
    /// contract can be exercised on native targets where the wasm32 JS
    /// imports are not available. It is not part of the public API.
    #[doc(hidden)]
    pub fn classify_paths(paths: Vec<String>) -> (Vec<String>, Vec<String>) {
        let mut orphans = Vec::new();
        let mut real = Vec::new();
        for path in paths {
            if path.ends_with(".tmp") {
                orphans.push(path);
            } else {
                real.push(path);
            }
        }
        (orphans, real)
    }
}

impl Default for OpfsCore {
    fn default() -> Self {
        Self::new()
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// OpfsProjectStore — public API
// ─────────────────────────────────────────────────────────────────────────────

/// OPFS-backed [`ProjectStore`] that delegates to the JS `window.opfs_*` bridge.
///
/// ## Lifecycle
///
/// 1. Construct via `OpfsProjectStore::new()` (wasm32) or
///    `OpfsProjectStore::new_for_tests()` (tests + native).
/// 2. Call [`OpfsProjectStore::hydrate()`] once to populate the in-memory mirror
///    from OPFS — this is the "eager load" step. Binary assets are loaded at
///    startup; sync-access-handles are the future fix (ADR-0033).
/// 3. All [`ProjectStore`] operations are synchronous on the mirror.
/// 4. Call [`OpfsProjectStore::flush()`] to drain and execute all pending ops.
pub struct OpfsProjectStore {
    core: Arc<Mutex<OpfsCore>>,
    bridge: Arc<dyn RawStoreBridge>,
    clock: Arc<dyn editor_model::time::Clock>,
}

impl OpfsProjectStore {
    /// Create with the wasm32 JS bridge and `js_sys::Date` clock.
    /// Panics if called on a non-wasm32 target.
    ///
    /// Note: on wasm32, `hydrate()` and `flush()` call `wasm_bridge::list_op` / `wasm_bridge::read_op`
    /// / `wasm_bridge::flush_op` directly rather than going through `RawStoreBridge`. The
    /// bridge field is a no-op placeholder.
    #[cfg(target_arch = "wasm32")]
    pub fn new() -> Self {
        Self::new_internal(
            Arc::new(Mutex::new(OpfsCore::new())),
            Arc::new(crate::raw_store_bridge::NoOpBridge),
            Arc::new(crate::wasm_bridge::SysClock::new()),
        )
    }

    /// Create for tests with a [`MemoryBridge`] and [`editor_model::time::FakeClock`].
    #[cfg(test)]
    pub fn new_for_tests() -> Self {
        Self::new_internal(
            Arc::new(Mutex::new(OpfsCore::new())),
            Arc::new(crate::raw_store_bridge::MemoryBridge::new()),
            Arc::new(editor_model::time::FakeClock::new()),
        )
    }

    fn new_internal(
        core: Arc<Mutex<OpfsCore>>,
        bridge: Arc<dyn RawStoreBridge>,
        clock: Arc<dyn editor_model::time::Clock>,
    ) -> Self {
        Self {
            core,
            bridge,
            clock,
        }
    }

    /// Eagerly hydrate the in-memory mirror from OPFS.
    ///
    /// Recursively lists all paths under "/" via the bridge, reads each file,
    /// and populates the mirror. Called **once** at WASM startup before the
    /// editor becomes interactive.
    ///
    /// ### Why recursive
    ///
    /// A flat `list_op("/")` only returns files at the namespace root
    /// (project.json, dock-prefs.json) and silently skips subdirectories
    /// (schemas/, scenes/, scene-assets/, ...). Without recursion those files
    /// never reach the mirror, so `load_project` after a reload fails with
    /// "Failed to load schema ..." and the project appears lost.
    ///
    /// ### Eager-load limitation
    ///
    /// All file contents (including binary assets) are loaded into memory at
    /// startup. For large projects this is a known bottleneck. The fix is
    /// deferred to a future iteration: sync-access-handles (ADR-0033) that
    /// lazily read only the bytes needed per operation.
    #[cfg(target_arch = "wasm32")]
    pub async fn hydrate(&self) -> Result<(), String> {
        use crate::wasm_bridge::{delete_op, list_tree_op, read_op};

        let paths = list_tree_op("/")
            .await
            .map_err(|e| format!("hydrate: list failed: {}", e))?;

        // Pure decision: separate orphan `.tmp` shadows from real files.
        // Extracted as a method so the orphan-detection contract is
        // unit-testable on native targets (the IO above is wasm32-only).
        let (to_delete, to_read) = OpfsCore::classify_paths(paths);

        // Recovery step: delete orphan shadows first so any subsequent
        // `read` call cannot accidentally surface stale staging bytes
        // if the real `<path>` happened to be absent too. Best-effort:
        // failures are logged but do not abort hydration.
        for path in to_delete {
            if let Err(e) = delete_op(&path).await {
                eprintln!("hydrate: failed to remove orphan shadow {}: {}", path, e);
            }
        }
        for path in to_read {
            let bytes: Vec<u8> = match read_op(&path).await {
                Ok(b) => b,
                Err(_) => {
                    // Skip files we fail to read during hydration.
                    // They may be locked or corrupted.
                    continue;
                }
            };
            let modified_ms = self.clock.now().into_u64();
            // Mutex guard
            if let Ok(mut core) = self.core.try_lock() {
                core.insert_mirrored(path, bytes, modified_ms);
            }
        }
        Ok(())
    }

    /// Eagerly hydrate — non-wasm32 stub that returns `Ok(())`.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn hydrate(&self) -> Result<(), String> {
        Ok(())
    }

    /// Flush all pending operations through the bridge.
    ///
    /// Drains the pending queue and awaits each operation in order.
    /// Returns `Ok(())` only when all operations have resolved. On
    /// failure the failed op and every not-yet-attempted op are
    /// requeued, so a later flush retries them instead of reporting
    /// success over state that never reached durable storage.
    #[cfg(target_arch = "wasm32")]
    pub async fn flush(&self) -> Result<(), StoreError> {
        self.flush_wasm_inner().await
    }

    #[cfg(target_arch = "wasm32")]
    async fn flush_wasm_inner(&self) -> Result<(), StoreError> {
        use crate::wasm_bridge::flush_op;

        let ops = {
            let mut core = self.core.try_lock().map_err(|_| StoreError::LockPoisoned)?;
            core.take_pending()
        };

        for (i, op) in ops.iter().enumerate() {
            let path = match op {
                PendingOp::Write { path, .. } => path.clone(),
                PendingOp::AtomicWrite { path, .. } => path.clone(),
                PendingOp::Delete { path } => path.clone(),
            };
            if let Err(e) = flush_op(&path, op.clone()).await {
                let err = if matches!(op, PendingOp::AtomicWrite { .. }) {
                    StoreError::AtomicRollback(e)
                } else {
                    StoreError::Io(e)
                };
                if let Ok(mut core) = self.core.lock() {
                    core.requeue_front(ops[i..].to_vec());
                }
                return Err(err);
            }
        }
        Ok(())
    }

    /// Flush — non-wasm32 path through the [`RawStoreBridge`].
    ///
    /// Atomic writes realise the same shadow→commit→cleanup sequence as
    /// the wasm32 path (`wasm_bridge::write_atomic_op`) so the protocol
    /// is exercisable (and fault-injectable) on native targets:
    ///
    /// 1. write `bytes` to `<path>.tmp` — failure is
    ///    [`StoreError::AtomicRollback`], the real path is untouched;
    /// 2. write `bytes` to `<path>` (commit) — failure rolls back the
    ///    shadow (best-effort) and returns `AtomicRollback`;
    /// 3. delete `<path>.tmp` — failure returns `AtomicRollback` but
    ///    the commit stands; hydrate sweeps the leftover shadow.
    ///
    /// On any failure the failed and remaining ops are requeued (see
    /// [`OpfsCore::requeue_front`]).
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn flush(&self) -> Result<(), StoreError> {
        self.flush_native().await
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn flush_native(&self) -> Result<(), StoreError> {
        let ops = {
            let mut core = self.core.try_lock().map_err(|_| StoreError::LockPoisoned)?;
            core.take_pending()
        };
        match execute_pending_native(self.bridge.as_ref(), &ops) {
            Ok(()) => Ok(()),
            Err((index, err)) => {
                if let Ok(mut core) = self.core.lock() {
                    core.requeue_front(ops[index..].to_vec());
                }
                Err(err)
            }
        }
    }
}

/// Execute drained pending ops against a native [`RawStoreBridge`] in
/// FIFO order. On the first failure returns `(index, error)` so the
/// caller can requeue `ops[index..]` (failed op first) for a later retry.
#[cfg(not(target_arch = "wasm32"))]
fn execute_pending_native(
    bridge: &dyn RawStoreBridge,
    ops: &[PendingOp],
) -> Result<(), (usize, StoreError)> {
    for (index, op) in ops.iter().enumerate() {
        let result = match op {
            PendingOp::Write { path, bytes } => bridge.write(path, bytes).map_err(StoreError::Io),
            PendingOp::AtomicWrite {
                path,
                bytes,
                shadow,
            } => {
                // Step 1: shadow write. Failure leaves `<path>` untouched.
                if let Err(e) = bridge.write(shadow, bytes) {
                    return Err((
                        index,
                        StoreError::AtomicRollback(format!(
                            "atomic write shadow failed for {shadow}: {e}"
                        )),
                    ));
                }
                // Step 2: commit. On failure roll back the shadow
                // (best-effort) and report the rollback.
                if let Err(e) = bridge.write(path, bytes) {
                    let _ = bridge.delete(shadow);
                    return Err((
                        index,
                        StoreError::AtomicRollback(format!(
                            "atomic write commit failed for {path} (shadow cleaned): {e}"
                        )),
                    ));
                }
                // Step 3: shadow cleanup. The commit stands; hydrate
                // sweeps any leftover shadow on the next load.
                match bridge.delete(shadow) {
                    Ok(()) => Ok(()),
                    Err(e) => Err(StoreError::AtomicRollback(format!(
                        "atomic write succeeded for {path} but shadow cleanup failed for {shadow}: {e}"
                    ))),
                }
            }
            PendingOp::Delete { path } => bridge.delete(path).map_err(StoreError::Io),
        };
        if let Err(err) = result {
            return Err((index, err));
        }
    }
    Ok(())
}

impl ProjectStore for OpfsProjectStore {
    fn list(&self, prefix: &str) -> Result<Vec<StoreEntry>, StoreError> {
        let core = self.core.try_lock().map_err(|_| StoreError::LockPoisoned)?;
        Ok(core.list(prefix))
    }

    fn read(&self, path: &str) -> Result<Vec<u8>, StoreError> {
        let core = self.core.try_lock().map_err(|_| StoreError::LockPoisoned)?;
        core.read(path)
            .map(|b| b.to_vec())
            .ok_or_else(|| StoreError::NotFound(path.to_string()))
    }

    fn write(&self, path: &str, bytes: &[u8], atomic: bool) -> Result<(), StoreError> {
        let mut core = self.core.try_lock().map_err(|_| StoreError::LockPoisoned)?;
        let modified_ms = self.clock.now().into_u64();
        // Mirror update is always immediate (read-after-write invariant).
        // Atomicity is realised at flush-time via the shadow-file pattern
        // documented on `ProjectStore::write`. See `flush()` and
        // `wasm_bridge::write_atomic_op`.
        core.write_atomic(path.to_string(), bytes.to_vec(), modified_ms, atomic);
        Ok(())
    }

    fn delete(&self, path: &str) -> Result<(), StoreError> {
        let mut core = self.core.try_lock().map_err(|_| StoreError::LockPoisoned)?;
        core.delete(path.to_string());
        Ok(())
    }

    fn exists(&self, path: &str) -> Result<bool, StoreError> {
        let core = self.core.try_lock().map_err(|_| StoreError::LockPoisoned)?;
        Ok(core.read(path).is_some())
    }

    #[cfg(target_arch = "wasm32")]
    fn flush(&self) -> Pin<Box<dyn Future<Output = Result<(), StoreError>> + '_>> {
        Box::pin(async move { self.flush_wasm_inner().await })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn flush(&self) -> Pin<Box<dyn Future<Output = Result<(), StoreError>> + '_>> {
        Box::pin(async move { self.flush_native().await })
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // ── OpfsCore mirror-only tests ─────────────────────────────────────────

    #[test]
    fn test_opfs_core_write_read() {
        let mut core = OpfsCore::new();
        core.write("test.txt".to_string(), b"hello".to_vec(), 1000);
        assert_eq!(core.read("test.txt"), Some(&b"hello"[..]));
    }

    #[test]
    fn test_opfs_core_list() {
        let mut core = OpfsCore::new();
        core.write("a/b.txt".to_string(), b"1".to_vec(), 1000);
        core.write("a/c.txt".to_string(), b"2".to_vec(), 1000);
        core.write("d.txt".to_string(), b"3".to_vec(), 1000);
        let entries = core.list("a/");
        assert_eq!(entries.len(), 2);
    }

    #[test]
    fn test_opfs_core_delete() {
        let mut core = OpfsCore::new();
        core.write("del.txt".to_string(), b"temp".to_vec(), 1000);
        assert!(core.read("del.txt").is_some());
        core.delete("del.txt".to_string());
        assert!(core.read("del.txt").is_none());
    }

    #[test]
    fn test_opfs_core_take_pending() {
        let mut core = OpfsCore::new();
        core.write("p1.txt".to_string(), b"a".to_vec(), 1000);
        core.write("p2.txt".to_string(), b"b".to_vec(), 1000);
        core.delete("p1.txt".to_string());
        let pending = core.take_pending();
        assert_eq!(pending.len(), 3); // 2 writes + 1 delete
        // Second take should be empty
        assert!(core.take_pending().is_empty());
    }

    #[test]
    fn test_opfs_core_exists() {
        let mut core = OpfsCore::new();
        core.write("ex.txt".to_string(), b"x".to_vec(), 1000);
        assert!(core.read("ex.txt").is_some());
        assert!(core.read("nx.txt").is_none());
    }

    // ── OpfsProjectStore + MemoryBridge contract tests ─────────────────────

    fn make_store() -> OpfsProjectStore {
        OpfsProjectStore::new_for_tests()
    }

    #[test]
    fn test_contract_write_and_read() {
        let store = make_store();
        store.write("a/test.txt", b"hello", false).unwrap();
        store.write("a/sub/b.txt", b"world", false).unwrap();

        let entries = store.list("a/").unwrap();
        assert_eq!(entries.len(), 2);

        assert_eq!(store.read("a/test.txt").unwrap(), b"hello");
        assert_eq!(store.read("a/sub/b.txt").unwrap(), b"world");
    }

    #[test]
    fn test_contract_list_empty_prefix() {
        let store = make_store();
        store.write("a/test.txt", b"hello", false).unwrap();
        let entries = store.list("nonexistent/").unwrap();
        assert!(entries.is_empty());
    }

    #[test]
    fn test_contract_exists() {
        let store = make_store();
        store.write("exists.txt", b"content", false).unwrap();
        assert!(store.exists("exists.txt").unwrap());
        assert!(!store.exists("missing.txt").unwrap());
    }

    #[test]
    fn test_contract_delete() {
        let store = make_store();
        store.write("to_delete.txt", b"temp", false).unwrap();
        assert!(store.exists("to_delete.txt").unwrap());

        store.delete("to_delete.txt").unwrap();
        assert!(!store.exists("to_delete.txt").unwrap());

        match store.read("to_delete.txt") {
            Err(StoreError::NotFound(_)) => {}
            other => panic!("Expected NotFound after delete, got {:?}", other),
        }
    }

    #[test]
    fn test_contract_list_after_delete() {
        let store = make_store();
        store.write("dir/file.txt", b"data", false).unwrap();
        assert_eq!(store.list("dir/").unwrap().len(), 1);

        store.delete("dir/file.txt").unwrap();
        assert!(store.list("dir/").unwrap().is_empty());
    }

    #[test]
    fn test_contract_read_missing() {
        let store = make_store();
        match store.read("definitely_missing_12345.txt") {
            Err(StoreError::NotFound(path)) => {
                assert!(path.contains("definitely_missing_12345"));
            }
            other => panic!("Expected NotFound, got {:?}", other),
        }
    }

    #[test]
    fn test_contract_write_metadata() {
        let store = make_store();
        store.write("meta.txt", b"hello", false).unwrap();
        let entries = store.list("").unwrap();
        let entry = entries.iter().find(|e| e.path == "meta.txt").unwrap();
        assert_eq!(entry.size, 5);
        assert_eq!(entry.path, "meta.txt");
    }

    #[test]
    fn test_contract_overwrite() {
        let store = make_store();
        store.write("over.txt", b"original", false).unwrap();
        store.write("over.txt", b"updated", false).unwrap();
        let entries = store.list("").unwrap();
        let entry = entries.iter().find(|e| e.path == "over.txt").unwrap();
        assert_eq!(entry.size, 7);
        assert_eq!(store.read("over.txt").unwrap(), b"updated");
    }

    // ── Atomic-write contract tests (mirror-only; native path) ───────────

    #[test]
    fn test_opfs_core_atomic_write_enqueues_atomic_variant() {
        let mut core = OpfsCore::new();
        core.write_atomic("a.txt".into(), b"v1".to_vec(), 1000, true);
        let pending = core.take_pending();
        assert_eq!(pending.len(), 1);
        match &pending[0] {
            PendingOp::AtomicWrite { path, shadow, .. } => {
                assert_eq!(path, "a.txt");
                assert_eq!(shadow, "a.txt.tmp");
            }
            other => panic!("expected AtomicWrite, got {:?}", other),
        }
    }

    #[test]
    fn test_opfs_core_non_atomic_write_enqueues_plain_variant() {
        let mut core = OpfsCore::new();
        core.write_atomic("a.txt".into(), b"v1".to_vec(), 1000, false);
        let pending = core.take_pending();
        assert_eq!(pending.len(), 1);
        assert!(matches!(pending[0], PendingOp::Write { .. }));
    }

    #[test]
    fn test_opfs_core_atomic_overwrite_keeps_mirror_invariant() {
        // Read-after-write invariant under atomic=true: mirror updates
        // immediately, regardless of the pending variant.
        let mut core = OpfsCore::new();
        core.write_atomic("rt.txt".into(), b"first".to_vec(), 1000, true);
        assert_eq!(core.read("rt.txt"), Some(&b"first"[..]));
        core.write_atomic("rt.txt".into(), b"second".to_vec(), 2000, true);
        assert_eq!(core.read("rt.txt"), Some(&b"second"[..]));
        // Both writes show up as AtomicWrite in pending order.
        let pending = core.take_pending();
        assert_eq!(pending.len(), 2);
        assert!(matches!(pending[0], PendingOp::AtomicWrite { .. }));
        assert!(matches!(pending[1], PendingOp::AtomicWrite { .. }));
    }

    #[test]
    fn test_opfs_core_atomic_mixed_with_delete_in_order() {
        // Pending order is preserved across mixed variants. The flush
        // path drains in FIFO order regardless of variant.
        let mut core = OpfsCore::new();
        core.write_atomic("a.txt".into(), b"1".to_vec(), 1000, true);
        core.write_atomic("b.txt".into(), b"2".to_vec(), 1000, false);
        core.delete("a.txt".into());
        core.write_atomic("c.txt".into(), b"3".to_vec(), 1000, true);
        let pending = core.take_pending();
        assert_eq!(pending.len(), 4);
        assert!(matches!(pending[0], PendingOp::AtomicWrite { .. }));
        assert!(matches!(pending[1], PendingOp::Write { .. }));
        assert!(matches!(pending[2], PendingOp::Delete { .. }));
        assert!(matches!(pending[3], PendingOp::AtomicWrite { .. }));
    }

    // -----------------------------------------------------------------------
    // Cycle `g5-crash-recovery` (v0.110.2): orphan-detection contract.
    // The `classify_paths` helper is the pure decision step that the
    // wasm32 hydrate() uses to separate orphan `.tmp` shadows from real
    // files. These tests prove the contract on native targets.
    // -----------------------------------------------------------------------

    #[test]
    fn test_opfs_core_classify_paths_splits_orphan_shadows_from_real_files() {
        // Real files and orphan `.tmp` shadows mixed in OPFS list output.
        let paths = vec![
            "project.json".to_string(),
            "project.json.tmp".to_string(),
            "scenes/level_1.json".to_string(),
            "scenes/level_1.json.tmp".to_string(),
            "scenes/level_2.json".to_string(),
        ];

        let (orphans, real) = OpfsCore::classify_paths(paths);

        assert_eq!(
            orphans,
            vec![
                "project.json.tmp".to_string(),
                "scenes/level_1.json.tmp".to_string(),
            ]
        );
        assert_eq!(
            real,
            vec![
                "project.json".to_string(),
                "scenes/level_1.json".to_string(),
                "scenes/level_2.json".to_string(),
            ]
        );
    }

    #[test]
    fn test_opfs_core_classify_paths_empty_input_returns_empty_split() {
        let (orphans, real) = OpfsCore::classify_paths(vec![]);
        assert!(orphans.is_empty());
        assert!(real.is_empty());
    }

    #[test]
    fn test_opfs_core_classify_paths_all_orphans() {
        // Crashed mid-write on multiple files: every path is a shadow.
        let paths = vec![
            "a.txt.tmp".to_string(),
            "b.txt.tmp".to_string(),
            "subdir/c.txt.tmp".to_string(),
        ];
        let (orphans, real) = OpfsCore::classify_paths(paths);
        assert_eq!(orphans.len(), 3);
        assert!(real.is_empty());
    }

    #[test]
    fn test_opfs_core_classify_paths_no_orphans() {
        // Normal cold start: no leftover shadows from previous crashes.
        let paths = vec![
            "project.json".to_string(),
            "scenes/level_1.json".to_string(),
        ];
        let (orphans, real) = OpfsCore::classify_paths(paths);
        assert!(orphans.is_empty());
        assert_eq!(real.len(), 2);
    }

    #[test]
    fn test_opfs_core_classify_paths_does_not_treat_tmp_midfix_as_orphan() {
        // A legitimate file named `something.tmp.json` (no, but a file
        // ending with `.json.tmp` should be caught). Verify that the
        // heuristic is purely suffix-based: a path ending in exactly
        // `.tmp` is an orphan, anything else is real.
        let paths = vec![
            "foo.tmp".to_string(),      // orphan (shadow for `foo`)
            "foo.json.tmp".to_string(), // orphan (shadow for `foo.json`)
            "foo.json".to_string(),     // real
            "foo.tmp.bak".to_string(),  // real (does NOT end in `.tmp`)
            ".tmp".to_string(),         // orphan (edge: bare `.tmp`)
        ];
        let (orphans, real) = OpfsCore::classify_paths(paths);
        assert_eq!(
            orphans,
            vec![
                "foo.tmp".to_string(),
                "foo.json.tmp".to_string(),
                ".tmp".to_string(),
            ]
        );
        assert_eq!(
            real,
            vec!["foo.json".to_string(), "foo.tmp.bak".to_string(),]
        );
    }

    // -----------------------------------------------------------------------
    // TASK-38: OPFS interruption recovery — fault injection at each step of
    // the real write protocol.
    //
    // Real protocol (characterised 2026-12, see crate docs):
    // - `write(path, bytes, atomic)` mutates the in-memory mirror at once
    //   and enqueues a pending op (FIFO).
    // - `flush()` drains the queue through the bridge in order.
    // - atomic=true (wasm32): shadow `<path>.tmp` write -> commit write to
    //   `<path>` (OPFS close() is the commit point) -> shadow delete.
    // - atomic=false (every production caller): single direct write; the
    //   OPFS `close()` inside `window.opfs_save_*` is the commit point.
    // - Multi-file order is the caller's: body first, then metadata.
    //
    // The `FaultBridge` below wraps a shared `MemoryBridge` ("durable"
    // state == what OPFS would hold after a crash) and fails chosen paths
    // exactly once, so each protocol step can be interrupted on native.
    // A "reload" is simulated by building a fresh core mirror from the
    // durable bridge contents via the production `classify_paths` split
    // (orphan shadows deleted, real files mirrored) — the same decisions
    // wasm32 `hydrate()` makes.
    // -----------------------------------------------------------------------

    use crate::raw_store_bridge::{MemoryBridge, RawStoreBridge};
    use std::collections::HashSet;
    use std::future::Future;
    use std::sync::{Arc, Mutex};
    use std::task::{Context, Poll, Wake, Waker};

    struct NoopWake;
    impl Wake for NoopWake {
        fn wake(self: Arc<Self>) {}
    }

    fn block_on<F: Future>(fut: F) -> F::Output {
        let waker = Waker::from(Arc::new(NoopWake));
        let mut cx = Context::from_waker(&waker);
        let mut fut = Box::pin(fut);
        loop {
            match fut.as_mut().poll(&mut cx) {
                Poll::Ready(v) => return v,
                Poll::Pending => panic!("native flush future must complete without awaiting IO"),
            }
        }
    }

    #[derive(Default)]
    struct FaultState {
        fail_writes_once: HashSet<String>,
        fail_deletes_once: HashSet<String>,
        calls: Vec<String>,
    }

    #[derive(Clone)]
    struct FaultBridge {
        durable: Arc<MemoryBridge>,
        state: Arc<Mutex<FaultState>>,
    }

    impl FaultBridge {
        fn new() -> Self {
            Self {
                durable: Arc::new(MemoryBridge::new()),
                state: Arc::new(Mutex::new(FaultState::default())),
            }
        }
        fn fail_write_once(&self, path: &str) {
            self.state
                .lock()
                .unwrap()
                .fail_writes_once
                .insert(path.to_string());
        }
        fn fail_delete_once(&self, path: &str) {
            self.state
                .lock()
                .unwrap()
                .fail_deletes_once
                .insert(path.to_string());
        }
        fn calls(&self) -> Vec<String> {
            self.state.lock().unwrap().calls.clone()
        }
        fn durable_read(&self, path: &str) -> Option<Vec<u8>> {
            self.durable.read(path).ok()
        }
        fn durable_paths(&self) -> Vec<String> {
            // MemoryBridge::list("") yields bare names relative to "".
            self.durable.list("").unwrap_or_default()
        }
    }

    impl RawStoreBridge for FaultBridge {
        fn list(&self, dir: &str) -> Result<Vec<String>, String> {
            self.durable.list(dir)
        }
        fn read(&self, path: &str) -> Result<Vec<u8>, String> {
            self.durable.read(path)
        }
        fn write(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
            let fail = {
                let mut st = self.state.lock().unwrap();
                st.calls.push(format!("write:{path}"));
                st.fail_writes_once.remove(path)
            };
            if fail {
                return Err(format!("injected write failure for {path}"));
            }
            self.durable.write(path, bytes)
        }
        fn delete(&self, path: &str) -> Result<(), String> {
            let fail = {
                let mut st = self.state.lock().unwrap();
                st.calls.push(format!("delete:{path}"));
                st.fail_deletes_once.remove(path)
            };
            if fail {
                return Err(format!("injected delete failure for {path}"));
            }
            self.durable.delete(path)
        }
    }

    fn store_on(bridge: FaultBridge) -> OpfsProjectStore {
        OpfsProjectStore::new_internal(
            Arc::new(Mutex::new(OpfsCore::new())),
            Arc::new(bridge),
            Arc::new(editor_model::time::FakeClock::new()),
        )
    }

    /// Flush through the `ProjectStore` trait — the path production
    /// `js_save_*` wrappers take (`store.write(..)` then `store.flush()`).
    fn trait_flush(store: &OpfsProjectStore) -> Result<(), StoreError> {
        block_on(editor_model::ports::ProjectStore::flush(store))
    }

    /// Simulate crash + reload: orphan `.tmp` shadows are swept, real
    /// durable files are mirrored into a fresh core (== wasm `hydrate`).
    fn reload_mirror(bridge: &FaultBridge) -> OpfsCore {
        let mut paths: Vec<String> = bridge
            .durable_paths()
            .into_iter()
            .map(|n| n.trim_start_matches('/').to_string())
            .collect();
        paths.sort();
        let (orphans, real) = OpfsCore::classify_paths(paths);
        for orphan in &orphans {
            let _ = bridge.durable.delete(orphan);
        }
        let mut core = OpfsCore::new();
        for path in real {
            let bytes = bridge.durable_read(&path).expect("durable read");
            core.write(path, bytes, 0);
        }
        let _ = core.take_pending(); // hydrate mirrors without queueing rewrites
        core
    }

    const BODY: &str = "scenes/task38.scene.json";
    const META: &str = "project.json";

    #[test]
    fn task38_atomic_shadow_failure_preserves_last_confirmed() {
        let bridge = FaultBridge::new();
        let store = store_on(bridge.clone());
        // Seed last confirmed state v1 (body + metadata), durably flushed.
        store.write(BODY, b"body-v1", true).unwrap();
        store.write(META, b"meta-v1", true).unwrap();
        trait_flush(&store).expect("seed flush");
        assert_eq!(bridge.durable_read(BODY).unwrap(), b"body-v1");

        // Interrupt BETWEEN temp and commit: the shadow write itself fails.
        store.write(BODY, b"body-v2", true).unwrap();
        store.write(META, b"meta-v2", true).unwrap();
        bridge.fail_write_once(&format!("{BODY}.tmp"));
        let err = trait_flush(&store).expect_err("shadow failure must surface");
        assert!(
            matches!(err, StoreError::AtomicRollback(_)),
            "atomic shadow failure must be AtomicRollback, got {err:?}"
        );

        // Durable state untouched; reload opens v1, no hybrid reference.
        let core = reload_mirror(&bridge);
        assert_eq!(core.read(BODY), Some(&b"body-v1"[..]));
        assert_eq!(core.read(META), Some(&b"meta-v1"[..]));
        assert!(!bridge.durable_paths().iter().any(|p| p.ends_with(".tmp")));
    }

    #[test]
    fn task38_atomic_commit_failure_preserves_last_confirmed_and_cleans_shadow() {
        let bridge = FaultBridge::new();
        let store = store_on(bridge.clone());
        store.write(BODY, b"body-v1", true).unwrap();
        trait_flush(&store).expect("seed flush");

        // Interrupt between shadow and commit: commit write to real path fails.
        store.write(BODY, b"body-v2", true).unwrap();
        bridge.fail_write_once(BODY);
        let err = trait_flush(&store).expect_err("commit failure must surface");
        assert!(
            matches!(err, StoreError::AtomicRollback(_)),
            "atomic commit failure must be AtomicRollback, got {err:?}"
        );

        let core = reload_mirror(&bridge);
        assert_eq!(core.read(BODY), Some(&b"body-v1"[..]));
        assert!(
            !bridge.durable_paths().iter().any(|p| p.ends_with(".tmp")),
            "shadow must be cleaned after commit failure: {:?}",
            bridge.durable_paths()
        );
    }

    #[test]
    fn task38_atomic_cleanup_failure_reports_error_but_commit_stands_then_reload_sweeps() {
        let bridge = FaultBridge::new();
        let store = store_on(bridge.clone());
        store.write(BODY, b"body-v1", true).unwrap();
        trait_flush(&store).expect("seed flush");

        // Step 3 fails: commit already landed, shadow cleanup errors.
        store.write(BODY, b"body-v2", true).unwrap();
        bridge.fail_delete_once(&format!("{BODY}.tmp"));
        let err = trait_flush(&store).expect_err("cleanup failure must surface");
        assert!(
            matches!(err, StoreError::AtomicRollback(_)),
            "cleanup failure must be AtomicRollback, got {err:?}"
        );

        // Declared semantics (wasm_bridge::write_atomic_op): new contents
        // are committed; the leftover shadow is swept at hydrate.
        assert_eq!(bridge.durable_read(BODY).unwrap(), b"body-v2");
        let core = reload_mirror(&bridge);
        assert_eq!(core.read(BODY), Some(&b"body-v2"[..]));
        assert!(!bridge.durable_paths().iter().any(|p| p.ends_with(".tmp")));
    }

    #[test]
    fn task38_body_commits_before_metadata_and_metadata_never_refs_uncommitted_body() {
        let bridge = FaultBridge::new();
        let store = store_on(bridge.clone());
        store.write(BODY, b"body-v1", true).unwrap();
        store.write(META, b"meta-v1", true).unwrap();
        trait_flush(&store).expect("seed flush");

        // Success ordering: body shadow+commit+cleanup strictly before
        // metadata shadow (declared body-first order, TASK-4 contract).
        store.write(BODY, b"body-v2", true).unwrap();
        store.write(META, b"meta-v2", true).unwrap();
        trait_flush(&store).expect("v2 flush");
        let calls = bridge.calls();
        let pos = |needle: &str| {
            calls
                .iter()
                .position(|c| c == needle)
                .unwrap_or_else(|| panic!("missing bridge call {needle} in {calls:?}"))
        };
        assert!(pos(&format!("write:{BODY}.tmp")) < pos(&format!("write:{BODY}")));
        assert!(pos(&format!("write:{BODY}")) < pos(&format!("delete:{BODY}.tmp")));
        assert!(pos(&format!("delete:{BODY}.tmp")) < pos(&format!("write:{META}.tmp")));

        // Interruption at body commit: metadata write must never be
        // attempted, so durable metadata still describes v1 exactly.
        store.write(BODY, b"body-v3", true).unwrap();
        store.write(META, b"meta-v3", true).unwrap();
        bridge.fail_write_once(BODY);
        let err = trait_flush(&store).expect_err("body commit failure must surface");
        assert!(matches!(err, StoreError::AtomicRollback(_)), "got {err:?}");
        let core = reload_mirror(&bridge);
        assert_eq!(core.read(BODY), Some(&b"body-v2"[..]));
        assert_eq!(core.read(META), Some(&b"meta-v2"[..]));
    }

    #[test]
    fn task38_failed_flush_retains_pending_ops_retry_persists_all() {
        let bridge = FaultBridge::new();
        let store = store_on(bridge.clone());
        // Production-shaped non-atomic writes (js_save_file/js_save_binary).
        store.write("a.txt", b"alpha", false).unwrap();
        store.write("b.txt", b"bravo", false).unwrap();
        bridge.fail_write_once("a.txt");
        let err = trait_flush(&store).expect_err("first flush must fail");
        assert!(matches!(err, StoreError::Io(_)), "got {err:?}");
        assert_eq!(bridge.durable_read("a.txt"), None);

        // Retry through flush alone (no re-write): nothing may be lost,
        // and the retry must not report success before landing writes.
        trait_flush(&store).expect("retry flush");
        assert_eq!(bridge.durable_read("a.txt").unwrap(), b"alpha");
        assert_eq!(bridge.durable_read("b.txt").unwrap(), b"bravo");
    }

    #[test]
    fn task38_non_atomic_direct_write_failure_leaves_prior_durable_intact() {
        let bridge = FaultBridge::new();
        let store = store_on(bridge.clone());
        store.write(BODY, b"body-v1", false).unwrap();
        trait_flush(&store).expect("seed flush");

        store.write(BODY, b"body-v2", false).unwrap();
        bridge.fail_write_once(BODY);
        let err = trait_flush(&store).expect_err("direct write failure must surface");
        assert!(matches!(err, StoreError::Io(_)), "got {err:?}");
        let core = reload_mirror(&bridge);
        assert_eq!(core.read(BODY), Some(&b"body-v1"[..]));
    }
}
