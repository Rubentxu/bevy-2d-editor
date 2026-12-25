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
//! mirror immediately and enqueues a pending operation, bounded by
//! [`MAX_PENDING_QUEUE_BYTES`] of queued payload (TASK-309: overflow is
//! an explicit error, never a silent flush). The `flush`
//! method drains the entire queue, awaits each operation through the bridge, and
//! only returns `Ok(())` once every operation has resolved. The seven
//! `js_*` wrappers in `editor-bevy` call `store.write(...).then(store.flush())`
//! so their `await` only resolves after the OPFS write is durable.

use editor_model::ports::{CreateOutcome, ProjectStore, ReplaceOutcome, StoreEntry, StoreError};
use editor_model::revision::revision_of_bytes;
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

/// Maximum total payload charged to the pending flush queue, in bytes
/// (TASK-309).
///
/// Every queued write duplicates its bytes (in-memory mirror + pending
/// op), so without a bound a caller that never flushes — or whose
/// flushes keep failing and requeue — grows memory without limit. The
/// cap is 64 MiB: 64× the 1 MiB single-document cap
/// (`editor_model::limits::MAX_DOCUMENT_BYTES`), far above what the
/// normal write→flush save pattern queues (the `js_*` wrappers flush
/// after each write), so it only trips on accumulation pathology.
/// Exceeding it is an explicit [`StoreError::Io`] at write/delete time
/// — never a silent flush — and the rejected operation changes no
/// state (mirror and queue untouched), so the caller can flush and
/// retry. Deletes are charged their path length; writes their payload.
pub const MAX_PENDING_QUEUE_BYTES: usize = 64 * editor_model::limits::ONE_MIB_BYTES;

/// Payload bytes charged against [`MAX_PENDING_QUEUE_BYTES`] by one
/// queued operation.
fn pending_op_bytes(op: &PendingOp) -> usize {
    match op {
        PendingOp::Write { bytes, .. } | PendingOp::AtomicWrite { bytes, .. } => bytes.len(),
        PendingOp::Delete { path } => path.len(),
    }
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
    /// Total payload currently charged in `pending` (see
    /// [`MAX_PENDING_QUEUE_BYTES`]); kept in sync by every enqueue,
    /// drain (`take_pending`) and `requeue_front`.
    pending_bytes: usize,
    /// Cap on `pending_bytes` for this instance.
    max_pending_bytes: usize,
}

impl OpfsCore {
    /// Create an empty core with no pending operations, capped at
    /// [`MAX_PENDING_QUEUE_BYTES`] of queued payload.
    pub fn new() -> Self {
        Self::with_pending_cap(MAX_PENDING_QUEUE_BYTES)
    }

    /// Create an empty core with a custom pending-queue byte cap
    /// (tests use a small cap to exercise overflow without allocating
    /// the full production bound).
    pub fn with_pending_cap(max_pending_bytes: usize) -> Self {
        Self {
            entries: BTreeMap::new(),
            pending: VecDeque::new(),
            pending_bytes: 0,
            max_pending_bytes,
        }
    }

    /// Payload bytes currently charged to the pending queue.
    pub fn pending_bytes(&self) -> usize {
        self.pending_bytes
    }

    /// Number of operations currently queued for flush.
    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    /// Explicit queue-overflow error naming the cap and the charge
    /// that was rejected (TASK-309: never a silent flush).
    fn queue_full_error(&self, charge: usize) -> StoreError {
        StoreError::Io(format!(
            "pending OPFS queue full: {} queued bytes + {} new bytes exceeds the {}-byte cap; flush before writing more",
            self.pending_bytes, charge, self.max_pending_bytes
        ))
    }

    /// Pop and return all pending operations, leaving the queue empty
    /// and its byte charge reset to zero.
    pub fn take_pending(&mut self) -> Vec<PendingOp> {
        self.pending_bytes = 0;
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
    pub fn write_atomic(
        &mut self,
        path: String,
        bytes: Vec<u8>,
        modified_ms: u64,
        atomic: bool,
    ) -> Result<(), StoreError> {
        // TASK-309: bound the queue before mutating anything. On
        // overflow the mirror keeps its previous state, so a rejected
        // write is never observable through `read` and can simply be
        // retried after a flush.
        let charge = bytes.len();
        if self
            .pending_bytes
            .checked_add(charge)
            .map_or(true, |total| total > self.max_pending_bytes)
        {
            return Err(self.queue_full_error(charge));
        }
        self.pending_bytes += charge;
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
        Ok(())
    }

    /// Non-atomic mirror write — convenience wrapper kept for callers that have
    /// not been threaded through the atomic flag yet.
    pub fn write(
        &mut self,
        path: String,
        bytes: Vec<u8>,
        modified_ms: u64,
    ) -> Result<(), StoreError> {
        self.write_atomic(path, bytes, modified_ms, false)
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
            // Requeued ops were charged when first enqueued and the
            // charge was cleared by `take_pending`; charge them again
            // so `pending_bytes` stays the queue total. (A requeue
            // can transiently exceed the cap only by restoring ops
            // that were already counted before the drain.)
            self.pending_bytes += pending_op_bytes(&op);
            self.pending.push_front(op);
        }
    }

    /// Mirror delete — removes from mirror and enqueues a pending delete op.
    ///
    /// Charged its path length against the queue cap (TASK-309); on
    /// overflow nothing changes and the caller can flush and retry.
    pub fn delete(&mut self, path: String) -> Result<(), StoreError> {
        let charge = path.len();
        if self
            .pending_bytes
            .checked_add(charge)
            .map_or(true, |total| total > self.max_pending_bytes)
        {
            return Err(self.queue_full_error(charge));
        }
        self.pending_bytes += charge;
        self.entries.remove(&path);
        self.pending.push_back(PendingOp::Delete { path });
        Ok(())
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

    /// Apply one hydrate batch — read results for every listed real path —
    /// to the mirror and classify every read failure (TASK-52).
    ///
    /// Successful reads are mirrored via [`OpfsCore::insert_mirrored`];
    /// failed reads never evict an existing mirror entry, so a re-hydrate
    /// that hits an unreadable file keeps the last valid state in memory
    /// (the durable file is untouched either way — hydrate never writes
    /// real paths).
    ///
    /// The referenced-scene set is derived from the `project.json` entry
    /// of this same batch when it read successfully; see
    /// [`OpfsCore::is_essential_hydrate_path`] for the classification and
    /// its fallback when the manifest is unreadable or unparseable.
    pub fn apply_hydrate_reads(
        &mut self,
        reads: Vec<(String, Result<Vec<u8>, String>)>,
        modified_ms: u64,
    ) -> HydrateReport {
        let project_entry = reads.iter().find(|(path, _)| path == PROJECT_JSON_PATH);
        let referenced_scenes: Option<Vec<String>> = match project_entry {
            // No manifest in OPFS (fresh install): nothing is referenced.
            None => Some(Vec::new()),
            Some((_, Ok(bytes))) => referenced_scene_names(bytes),
            // Manifest listed but unreadable: references unknown.
            Some((_, Err(_))) => None,
        };
        let mut report = HydrateReport::default();
        for (path, result) in reads {
            match result {
                Ok(bytes) => self.insert_mirrored(path, bytes, modified_ms),
                Err(error) => {
                    let failure = HydrateReadFailure {
                        path: path.clone(),
                        error,
                    };
                    if Self::is_essential_hydrate_path(&path, referenced_scenes.as_deref()) {
                        report.essential_failures.push(failure);
                    } else {
                        report.optional_failures.push(failure);
                    }
                }
            }
        }
        report
    }

    /// Whether a failed read of `path` must fail hydration (TASK-52).
    ///
    /// Essential paths — the ones whose absence downstream is silent or
    /// misleading — are:
    ///
    /// - `project.json` (the manifest; `load_project` would otherwise
    ///   report "not found" for a file that exists but is unreadable);
    /// - every scene file referenced by the manifest `scenes` list
    ///   (`scenes/<name>.scene.json`; `load_project` silently skips
    ///   referenced scenes missing from the mirror).
    ///
    /// Everything else is optional at hydrate level: its downstream
    /// handling already exists (schema load failure is a hard error in
    /// `load_project`; missing scene-asset bodies become
    /// `CatalogWarning::orphaned_index`; dock prefs / welcome flags are
    /// re-creatable UI state).
    ///
    /// `referenced_scenes` is `None` when the manifest was listed but
    /// could not be read or parsed — then no scene file can be proven
    /// unreferenced, so every `scenes/*.scene.json` path is treated as
    /// essential (fail closed).
    pub fn is_essential_hydrate_path(path: &str, referenced_scenes: Option<&[String]>) -> bool {
        if path == PROJECT_JSON_PATH {
            return true;
        }
        match referenced_scenes {
            Some(names) => names
                .iter()
                .any(|name| path == format!("scenes/{name}.scene.json")),
            None => is_scene_file_path(path),
        }
    }
}

/// OPFS path of the project manifest (`persistence::PROJECT_FILE` in
/// `editor-bevy`; duplicated as a literal because `editor-storage-web`
/// sits below `editor-bevy` in the dependency graph).
pub const PROJECT_JSON_PATH: &str = "project.json";

/// Extract the referenced scene names from `project.json` bytes.
///
/// Lenient by design: only the `scenes` array of strings is read (via
/// `serde_json::Value`), so unknown/future manifest fields never break
/// classification. Returns `None` when the bytes are not a JSON object
/// with a `scenes` string array — the caller then falls back to the
/// fail-closed prefix rule in
/// [`OpfsCore::is_essential_hydrate_path`].
pub fn referenced_scene_names(project_bytes: &[u8]) -> Option<Vec<String>> {
    let value: serde_json::Value = serde_json::from_slice(project_bytes).ok()?;
    let scenes = value.get("scenes")?.as_array()?;
    let mut names = Vec::with_capacity(scenes.len());
    for scene in scenes {
        names.push(scene.as_str()?.to_string());
    }
    Some(names)
}

/// Whether `path` has the scene-file shape `scenes/<name>.scene.json`
/// with a non-empty `<name>` (see `persistence::scene_path`).
fn is_scene_file_path(path: &str) -> bool {
    let Some(rest) = path.strip_prefix("scenes/") else {
        return false;
    };
    let Some(name) = rest.strip_suffix(".scene.json") else {
        return false;
    };
    !name.is_empty()
}

/// One file that could not be read during hydrate, with the bridge error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HydrateReadFailure {
    /// OPFS path relative to the namespace root (e.g. `scenes/main.scene.json`).
    pub path: String,
    /// Bridge-level error string from the failed read.
    pub error: String,
}

/// Structured diagnostic of a hydrate pass: every failed read, split by
/// whether the path is essential (see
/// [`OpfsCore::is_essential_hydrate_path`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HydrateReport {
    /// Failures on essential paths — hydration must not be reported as
    /// success while any of these is non-empty.
    pub essential_failures: Vec<HydrateReadFailure>,
    /// Failures on optional paths — skipped and logged, documented here
    /// so callers/tests can observe them instead of losing them silently.
    pub optional_failures: Vec<HydrateReadFailure>,
}

impl HydrateReport {
    /// True when at least one essential file could not be read.
    pub fn has_essential_failures(&self) -> bool {
        !self.essential_failures.is_empty()
    }

    /// Actionable message naming every essential failure, or `None` when
    /// there are none.
    pub fn essential_error_message(&self) -> Option<String> {
        if self.essential_failures.is_empty() {
            return None;
        }
        let mut message = format!(
            "{} essential file(s) could not be read during hydrate: ",
            self.essential_failures.len()
        );
        let details: Vec<String> = self
            .essential_failures
            .iter()
            .map(|f| format!("{} ({})", f.path, f.error))
            .collect();
        message.push_str(&details.join("; "));
        message.push_str(
            ". The editor was not started over partial state and no stored \
             work was overwritten; retry initialization.",
        );
        Some(message)
    }
}

/// Hydrate failure carrying the structured [`HydrateReport`], so the
/// immediate consumer (`editor-wasm`) can surface an actionable message
/// without losing which paths failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HydrateError {
    /// Every failed read observed during the aborted hydrate pass.
    pub report: HydrateReport,
    message: String,
}

impl HydrateError {
    fn from_report(report: HydrateReport) -> Self {
        let message = report
            .essential_error_message()
            .unwrap_or_else(|| "hydrate failed with essential read failures".to_string());
        Self { report, message }
    }

    fn from_list_failure(error: String) -> Self {
        Self {
            report: HydrateReport::default(),
            message: format!("hydrate: list failed: {error}"),
        }
    }

    fn lock_poisoned() -> Self {
        Self {
            report: HydrateReport::default(),
            message: "hydrate: project store lock poisoned".to_string(),
        }
    }
}

impl std::fmt::Display for HydrateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for HydrateError {}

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
/// ## CAS guarantees (TASK-422)
///
/// [`ProjectStore::create_new`] / [`ProjectStore::replace_if_revision`]
/// are overridden to hold the core mutex across the revision check
/// and the mirror enqueue ([`OpfsCore::write_atomic`] with
/// `atomic = true`), so within ONE `OpfsProjectStore` instance —
/// one browser context, or native threads sharing the instance —
/// exactly one creator / guarded writer wins and losers get the
/// typed conflict. Limits, stated plainly:
///
/// - **Not cross-context.** Two tabs/workers each hold their own
///   mirror hydrated at startup; both can win CAS locally and the
///   last `flush` wins durably. There is no cross-tab atomicity
///   and nothing here promises it.
/// - **Mirror first, durable on flush.** A CAS `Ok` means the
///   mirror holds the new bytes and the atomic op is queued; the
///   bytes reach OPFS only when [`OpfsProjectStore::flush`]
///   returns `Ok` (after which the shadow→commit→cleanup sequence
///   has run). A queued CAS can still fail at flush with
///   [`StoreError::AtomicRollback`], requeueing for retry.
/// - **Contention on native threads** surfaces
///   [`StoreError::LockPoisoned`] (the store uses `try_lock`)
///   instead of a typed conflict — never a double win. On the
///   wasm main thread, sequential calls never contend.
/// - **Real-browser run: NOT_RUN.** No wasm/JS surface exposes
///   these CAS methods (production browser saves are
///   `write` + `flush` with `atomic = false`), so the shared
///   conformance suite runs natively against this core over a
///   `MemoryBridge` fake. Unblocking needs a wasm CAS export.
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
    ///
    /// ### Read-failure classification (TASK-52)
    ///
    /// A failed read never disappears silently. Failures on essential
    /// paths (`project.json` and manifest-referenced scenes) fail
    /// hydration with a [`HydrateError`] carrying the structured
    /// [`HydrateReport`]; the caller must not present the project as
    /// loaded. Failures on optional paths are logged, recorded in the
    /// returned report, and do not abort hydration. Successful reads are
    /// mirrored even when hydration ultimately fails, and failed reads
    /// never evict existing mirror entries (last valid state preserved).
    #[cfg(target_arch = "wasm32")]
    pub async fn hydrate(&self) -> Result<HydrateReport, HydrateError> {
        use crate::wasm_bridge::{delete_op, list_tree_op, read_op};

        let paths = list_tree_op("/")
            .await
            .map_err(HydrateError::from_list_failure)?;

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
        // Collect every read result — failures are data for the
        // classifier, never a silent `continue` (TASK-52): an unreadable
        // manifest or referenced scene must fail hydration instead of
        // letting the project present as loaded over partial state.
        let mut reads = Vec::with_capacity(to_read.len());
        for path in to_read {
            let result = read_op(&path).await;
            reads.push((path, result));
        }
        let modified_ms = self.clock.now().into_u64();
        let report = {
            let mut core = self
                .core
                .lock()
                .map_err(|_| HydrateError::lock_poisoned())?;
            core.apply_hydrate_reads(reads, modified_ms)
        };
        for failure in &report.optional_failures {
            eprintln!(
                "hydrate: optional file {} could not be read (skipped): {}",
                failure.path, failure.error
            );
        }
        if report.has_essential_failures() {
            return Err(HydrateError::from_report(report));
        }
        Ok(report)
    }

    /// Eagerly hydrate through the [`RawStoreBridge`] — same listing,
    /// orphan sweep, read batch, and classification as the wasm32 path,
    /// so the contract is fault-injectable on native targets.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn hydrate(&self) -> Result<HydrateReport, HydrateError> {
        let listed = self
            .bridge
            .list("")
            .map_err(HydrateError::from_list_failure)?;
        let paths: Vec<String> = listed
            .into_iter()
            .map(|p| p.trim_start_matches('/').to_string())
            .collect();
        let (to_delete, to_read) = OpfsCore::classify_paths(paths);
        // Best-effort orphan sweep, mirroring the wasm32 path.
        for path in &to_delete {
            if let Err(e) = self.bridge.delete(path) {
                eprintln!("hydrate: failed to remove orphan shadow {}: {}", path, e);
            }
        }
        let reads: Vec<(String, Result<Vec<u8>, String>)> = to_read
            .into_iter()
            .map(|path| {
                let result = self.bridge.read(&path);
                (path, result)
            })
            .collect();
        let modified_ms = self.clock.now().into_u64();
        let report = {
            let mut core = self
                .core
                .lock()
                .map_err(|_| HydrateError::lock_poisoned())?;
            core.apply_hydrate_reads(reads, modified_ms)
        };
        for failure in &report.optional_failures {
            eprintln!(
                "hydrate: optional file {} could not be read (skipped): {}",
                failure.path, failure.error
            );
        }
        if report.has_essential_failures() {
            return Err(HydrateError::from_report(report));
        }
        Ok(report)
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
                // TASK-426: distinguish the wasm atomic sequence by
                // the step its own message names — shadow/commit
                // failures rolled back (the real path is untouched),
                // a cleanup failure after a successful commit is
                // UNCERTAIN (bytes landed; only shadow removal
                // failed). The op requeues either way, so a retry
                // flush rewrites the same bytes idempotently.
                let err = if matches!(op, PendingOp::AtomicWrite { .. }) {
                    if e.starts_with("atomic write succeeded for") {
                        StoreError::UncertainCommit(e)
                    } else {
                        StoreError::AtomicRollback(e)
                    }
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
    /// 3. delete `<path>.tmp` — failure returns
    ///    [`StoreError::UncertainCommit`] (TASK-426): the commit
    ///    stands and is durable; hydrate sweeps the leftover
    ///    shadow, and the requeued retry rewrites the same bytes.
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
                // sweeps any leftover shadow on the next load. This
                // is UNCERTAIN, not a rollback (TASK-426): the new
                // bytes are already durable at `<path>`, only the
                // trailing cleanup failed — the op requeues and a
                // retry flush rewrites the same bytes idempotently.
                match bridge.delete(shadow) {
                    Ok(()) => Ok(()),
                    Err(e) => Err(StoreError::UncertainCommit(format!(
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
        core.write_atomic(path.to_string(), bytes.to_vec(), modified_ms, atomic)?;
        Ok(())
    }

    fn delete(&self, path: &str) -> Result<(), StoreError> {
        let mut core = self.core.try_lock().map_err(|_| StoreError::LockPoisoned)?;
        core.delete(path.to_string())?;
        Ok(())
    }

    fn exists(&self, path: &str) -> Result<bool, StoreError> {
        let core = self.core.try_lock().map_err(|_| StoreError::LockPoisoned)?;
        Ok(core.read(path).is_some())
    }

    /// TASK-422: CAS override — check and mirror-enqueue happen
    /// under one core lock acquisition, so threads sharing this
    /// instance cannot both win (the port default would release
    /// the lock between check and write). Scope and durability
    /// limits: see the struct docs.
    fn create_new(&self, path: &str, bytes: &[u8]) -> Result<CreateOutcome, StoreError> {
        let mut core = self.core.try_lock().map_err(|_| StoreError::LockPoisoned)?;
        if core.read(path).is_some() {
            return Ok(CreateOutcome::AlreadyExists);
        }
        let modified_ms = self.clock.now().into_u64();
        core.write_atomic(path.to_string(), bytes.to_vec(), modified_ms, true)?;
        Ok(CreateOutcome::Created)
    }

    fn replace_if_revision(
        &self,
        path: &str,
        expected: Option<&str>,
        bytes: &[u8],
    ) -> Result<ReplaceOutcome, StoreError> {
        let mut core = self.core.try_lock().map_err(|_| StoreError::LockPoisoned)?;
        if let Some(expected) = expected {
            let actual = core.read(path).map(revision_of_bytes);
            if actual.as_deref() != Some(expected) {
                return Ok(ReplaceOutcome::RevisionConflict { actual });
            }
        }
        let modified_ms = self.clock.now().into_u64();
        core.write_atomic(path.to_string(), bytes.to_vec(), modified_ms, true)?;
        Ok(ReplaceOutcome::Written)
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
        core.write("test.txt".to_string(), b"hello".to_vec(), 1000)
            .unwrap();
        assert_eq!(core.read("test.txt"), Some(&b"hello"[..]));
    }

    #[test]
    fn test_opfs_core_list() {
        let mut core = OpfsCore::new();
        core.write("a/b.txt".to_string(), b"1".to_vec(), 1000)
            .unwrap();
        core.write("a/c.txt".to_string(), b"2".to_vec(), 1000)
            .unwrap();
        core.write("d.txt".to_string(), b"3".to_vec(), 1000)
            .unwrap();
        let entries = core.list("a/");
        assert_eq!(entries.len(), 2);
    }

    #[test]
    fn test_opfs_core_delete() {
        let mut core = OpfsCore::new();
        core.write("del.txt".to_string(), b"temp".to_vec(), 1000)
            .unwrap();
        assert!(core.read("del.txt").is_some());
        core.delete("del.txt".to_string()).unwrap();
        assert!(core.read("del.txt").is_none());
    }

    #[test]
    fn test_opfs_core_take_pending() {
        let mut core = OpfsCore::new();
        core.write("p1.txt".to_string(), b"a".to_vec(), 1000)
            .unwrap();
        core.write("p2.txt".to_string(), b"b".to_vec(), 1000)
            .unwrap();
        core.delete("p1.txt".to_string()).unwrap();
        let pending = core.take_pending();
        assert_eq!(pending.len(), 3); // 2 writes + 1 delete
        // Second take should be empty
        assert!(core.take_pending().is_empty());
    }

    #[test]
    fn test_pending_queue_cap_rejects_without_state_change() {
        // TASK-309: exceeding the queue cap is an explicit error, the
        // mirror/queue are untouched, and draining (flush) frees budget.
        let mut core = OpfsCore::with_pending_cap(4);
        core.write("a.txt".to_string(), b"abc".to_vec(), 1000)
            .unwrap();
        assert_eq!(core.pending_bytes(), 3);

        let err = core
            .write("b.txt".to_string(), b"de".to_vec(), 1000)
            .unwrap_err();
        assert!(matches!(err, StoreError::Io(_)), "got {err:?}");
        assert!(
            err.to_string().contains("queue full"),
            "error names the overflow: {err}"
        );
        // Rejected write changed nothing: no mirror entry, no queued op.
        assert!(core.read("b.txt").is_none());
        assert_eq!(core.pending_len(), 1);
        assert_eq!(core.pending_bytes(), 3);
        assert_eq!(core.read("a.txt"), Some(&b"abc"[..]));

        // Draining the queue (what a flush does) frees the budget.
        assert_eq!(core.take_pending().len(), 1);
        assert_eq!(core.pending_bytes(), 0);
        core.write("b.txt".to_string(), b"de".to_vec(), 1000)
            .unwrap();
        assert_eq!(core.read("b.txt"), Some(&b"de"[..]));
    }

    #[test]
    fn test_pending_queue_cap_delete_charges_path_and_requeue_restores() {
        let mut core = OpfsCore::with_pending_cap(8);
        core.write("a.txt".to_string(), b"abcd".to_vec(), 1000)
            .unwrap();
        // Delete of "a.txt" charges 5 path bytes: 4 + 5 > 8 ⇒ rejected,
        // mirror entry survives.
        assert!(core.delete("a.txt".to_string()).is_err());
        assert!(core.read("a.txt").is_some());

        // take + requeue (failed-flush retry path) restores the charge.
        let ops = core.take_pending();
        assert_eq!(core.pending_bytes(), 0);
        core.requeue_front(ops);
        assert_eq!(core.pending_bytes(), 4);
        assert_eq!(core.pending_len(), 1);
    }

    #[test]
    fn test_opfs_core_exists() {
        let mut core = OpfsCore::new();
        core.write("ex.txt".to_string(), b"x".to_vec(), 1000)
            .unwrap();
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
        core.write_atomic("a.txt".into(), b"v1".to_vec(), 1000, true)
            .unwrap();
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
        core.write_atomic("a.txt".into(), b"v1".to_vec(), 1000, false)
            .unwrap();
        let pending = core.take_pending();
        assert_eq!(pending.len(), 1);
        assert!(matches!(pending[0], PendingOp::Write { .. }));
    }

    #[test]
    fn test_opfs_core_atomic_overwrite_keeps_mirror_invariant() {
        // Read-after-write invariant under atomic=true: mirror updates
        // immediately, regardless of the pending variant.
        let mut core = OpfsCore::new();
        core.write_atomic("rt.txt".into(), b"first".to_vec(), 1000, true)
            .unwrap();
        assert_eq!(core.read("rt.txt"), Some(&b"first"[..]));
        core.write_atomic("rt.txt".into(), b"second".to_vec(), 2000, true)
            .unwrap();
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
        core.write_atomic("a.txt".into(), b"1".to_vec(), 1000, true)
            .unwrap();
        core.write_atomic("b.txt".into(), b"2".to_vec(), 1000, false)
            .unwrap();
        core.delete("a.txt".into()).unwrap();
        core.write_atomic("c.txt".into(), b"3".to_vec(), 1000, true)
            .unwrap();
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
        fail_reads_once: HashSet<String>,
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
        fn fail_read_once(&self, path: &str) {
            self.state
                .lock()
                .unwrap()
                .fail_reads_once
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
            let fail = {
                let mut st = self.state.lock().unwrap();
                st.calls.push(format!("read:{path}"));
                st.fail_reads_once.remove(path)
            };
            if fail {
                return Err(format!("injected read failure for {path}"));
            }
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
            core.write(path, bytes, 0).unwrap();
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
        // TASK-426: this is UNCERTAIN (commit landed), never a
        // rollback — the message must say the write succeeded.
        store.write(BODY, b"body-v2", true).unwrap();
        bridge.fail_delete_once(&format!("{BODY}.tmp"));
        let err = trait_flush(&store).expect_err("cleanup failure must surface");
        assert!(
            matches!(err, StoreError::UncertainCommit(_)),
            "cleanup failure after landed commit must be UncertainCommit, got {err:?}"
        );
        assert!(
            err.to_string().contains("succeeded for"),
            "diagnostic must say the commit landed: {err}"
        );

        // Declared semantics (wasm_bridge::write_atomic_op): new contents
        // are committed; the leftover shadow is swept at hydrate.
        assert_eq!(bridge.durable_read(BODY).unwrap(), b"body-v2");
        // The op was requeued: a retry flush (bridge healed) runs
        // the same bytes idempotently and now succeeds, leaving
        // no shadow behind.
        trait_flush(&store).expect("retry flush after heal must succeed");
        assert_eq!(bridge.durable_read(BODY).unwrap(), b"body-v2");
        assert!(
            !bridge.durable_paths().iter().any(|p| p.ends_with(".tmp")),
            "retry flush must clean the shadow: {:?}",
            bridge.durable_paths()
        );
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

    // -----------------------------------------------------------------------
    // TASK-52: hydrate must distinguish essential files (project.json and
    // manifest-referenced scenes) from optional ones. Classification
    // foundation (real structure):
    // - `project.json` is the manifest; without it `load_project` reports
    //   "not found" for a file that exists but is unreadable.
    // - `scenes/<name>.scene.json` for names in manifest `scenes[]`:
    //   `load_project` silently skips referenced scenes missing from the
    //   mirror, so a skipped read presented a partial project as loaded.
    // - Everything else already has downstream handling (schema load =
    //   hard error; missing asset bodies = orphaned_index warning; dock
    //   prefs/welcome = re-creatable), so it stays optional at hydrate.
    // -----------------------------------------------------------------------

    const MANIFEST_MAIN: &[u8] = br#"{"version":"0.1","name":"T","scenes":["main"]}"#;
    const SCENE_MAIN: &str = "scenes/main.scene.json";

    #[test]
    fn task52_classify_essential_project_and_referenced_scene_only() {
        let referenced = vec!["main".to_string(), "boss".to_string()];
        assert!(OpfsCore::is_essential_hydrate_path(
            "project.json",
            Some(&referenced)
        ));
        assert!(OpfsCore::is_essential_hydrate_path(
            SCENE_MAIN,
            Some(&referenced)
        ));
        assert!(OpfsCore::is_essential_hydrate_path(
            "scenes/boss.scene.json",
            Some(&referenced)
        ));
        // Unreferenced scene file: optional when the manifest is known.
        assert!(!OpfsCore::is_essential_hydrate_path(
            "scenes/stray.scene.json",
            Some(&referenced)
        ));
        // Everything else: optional.
        assert!(!OpfsCore::is_essential_hydrate_path(
            "dock-prefs.json",
            Some(&referenced)
        ));
        assert!(!OpfsCore::is_essential_hydrate_path(
            "schemas/game.Player.schema.json",
            Some(&referenced)
        ));
        assert!(!OpfsCore::is_essential_hydrate_path(
            "assets/player.asset.json",
            Some(&referenced)
        ));
    }

    #[test]
    fn task52_classify_unknown_manifest_fails_closed_on_scene_prefix() {
        // Manifest unreadable/unparseable (None): no scene can be proven
        // unreferenced, so the whole scenes/ prefix is essential.
        assert!(OpfsCore::is_essential_hydrate_path(SCENE_MAIN, None));
        assert!(OpfsCore::is_essential_hydrate_path(
            "scenes/anything.scene.json",
            None
        ));
        assert!(!OpfsCore::is_essential_hydrate_path(
            "dock-prefs.json",
            None
        ));
        assert!(!OpfsCore::is_essential_hydrate_path(
            "scenes/not-a-scene.txt",
            None
        ));
        assert!(!OpfsCore::is_essential_hydrate_path(
            "scenes/.scene.json",
            None
        ));
    }

    #[test]
    fn task52_referenced_scene_names_parses_manifest_scenes_leniently() {
        assert_eq!(
            referenced_scene_names(MANIFEST_MAIN),
            Some(vec!["main".to_string()])
        );
        // Unknown/future fields do not break extraction.
        assert_eq!(
            referenced_scene_names(br#"{"scenes":[],"future":42}"#),
            Some(Vec::new())
        );
        // Not a manifest shape: unknown references (None).
        assert_eq!(referenced_scene_names(b"not json"), None);
        assert_eq!(referenced_scene_names(br#"{"name":"x"}"#), None);
        assert_eq!(referenced_scene_names(br#"{"scenes":[1]}"#), None);
    }

    #[test]
    fn task52_apply_reads_referenced_scene_failure_is_essential_others_mirrored() {
        let mut core = OpfsCore::new();
        let report = core.apply_hydrate_reads(
            vec![
                ("project.json".into(), Ok(MANIFEST_MAIN.to_vec())),
                (SCENE_MAIN.into(), Err("io error".into())),
                ("dock-prefs.json".into(), Ok(b"{}".to_vec())),
            ],
            100,
        );
        assert!(report.has_essential_failures());
        assert_eq!(report.essential_failures.len(), 1);
        assert_eq!(report.essential_failures[0].path, SCENE_MAIN);
        assert_eq!(report.essential_failures[0].error, "io error");
        assert!(report.optional_failures.is_empty());
        // Actionable message names the path.
        let message = report.essential_error_message().expect("message");
        assert!(message.contains(SCENE_MAIN), "message: {message}");
        assert!(message.contains("retry"), "message: {message}");
        // Successful reads are still mirrored; the failed scene is absent.
        assert_eq!(core.read("project.json"), Some(&MANIFEST_MAIN[..]));
        assert_eq!(core.read(SCENE_MAIN), None);
        assert!(core.read("dock-prefs.json").is_some());
    }

    #[test]
    fn task52_apply_reads_optional_failure_stays_optional() {
        let mut core = OpfsCore::new();
        let report = core.apply_hydrate_reads(
            vec![
                ("project.json".into(), Ok(MANIFEST_MAIN.to_vec())),
                (SCENE_MAIN.into(), Ok(b"scene-body".to_vec())),
                ("dock-prefs.json".into(), Err("locked".into())),
                // Unreferenced scene file: optional with known manifest.
                ("scenes/stray.scene.json".into(), Err("gone".into())),
            ],
            100,
        );
        assert!(!report.has_essential_failures());
        assert!(report.essential_error_message().is_none());
        let optional_paths: Vec<&str> = report
            .optional_failures
            .iter()
            .map(|f| f.path.as_str())
            .collect();
        assert_eq!(
            optional_paths,
            vec!["dock-prefs.json", "scenes/stray.scene.json"]
        );
        assert_eq!(core.read(SCENE_MAIN), Some(&b"scene-body"[..]));
    }

    #[test]
    fn task52_apply_reads_project_failure_is_essential_and_scenes_fail_closed() {
        let mut core = OpfsCore::new();
        let report = core.apply_hydrate_reads(
            vec![
                ("project.json".into(), Err("unreadable".into())),
                (SCENE_MAIN.into(), Err("unreadable".into())),
                ("dock-prefs.json".into(), Err("unreadable".into())),
            ],
            100,
        );
        // Manifest unreadable → references unknown → scene prefix essential.
        let essential_paths: Vec<&str> = report
            .essential_failures
            .iter()
            .map(|f| f.path.as_str())
            .collect();
        assert_eq!(essential_paths, vec!["project.json", SCENE_MAIN]);
        assert_eq!(report.optional_failures.len(), 1);
        assert_eq!(report.optional_failures[0].path, "dock-prefs.json");
    }

    #[test]
    fn task52_apply_reads_without_manifest_scene_failure_is_optional() {
        // Fresh install: no project.json in OPFS at all → nothing is
        // referenced, so a stray scene read failure must not block start.
        let mut core = OpfsCore::new();
        let report = core.apply_hydrate_reads(vec![(SCENE_MAIN.into(), Err("gone".into()))], 100);
        assert!(!report.has_essential_failures());
        assert_eq!(report.optional_failures.len(), 1);
    }

    #[test]
    fn task52_rehydrate_failure_preserves_last_valid_mirror_state() {
        // Last valid state v1 already mirrored (previous session).
        let mut core = OpfsCore::new();
        core.insert_mirrored("project.json".into(), MANIFEST_MAIN.to_vec(), 1);
        core.insert_mirrored(SCENE_MAIN.into(), b"body-v1".to_vec(), 1);

        // Re-hydrate: manifest read ok, referenced scene now unreadable.
        let report = core.apply_hydrate_reads(
            vec![
                ("project.json".into(), Ok(MANIFEST_MAIN.to_vec())),
                (SCENE_MAIN.into(), Err("io error".into())),
            ],
            2,
        );
        assert!(report.has_essential_failures());
        // The failed read must not evict the last valid scene bytes.
        assert_eq!(core.read(SCENE_MAIN), Some(&b"body-v1"[..]));
    }

    #[test]
    fn task52_native_hydrate_injected_core_read_failure_surfaces_structured_error() {
        let bridge = FaultBridge::new();
        let seed = store_on(bridge.clone());
        seed.write("project.json", MANIFEST_MAIN, false).unwrap();
        seed.write(SCENE_MAIN, b"scene-body", false).unwrap();
        seed.write("dock-prefs.json", b"{}", false).unwrap();
        trait_flush(&seed).expect("seed flush");

        // Fresh mirror over the same durable state (== browser reload),
        // with the referenced scene read failing once.
        let store = store_on(bridge.clone());
        bridge.fail_read_once(SCENE_MAIN);
        let err = block_on(store.hydrate()).expect_err("essential read failure must surface");
        assert_eq!(err.report.essential_failures.len(), 1);
        assert_eq!(err.report.essential_failures[0].path, SCENE_MAIN);
        assert!(
            err.report.essential_failures[0]
                .error
                .contains("injected read failure"),
            "got {err:?}"
        );
        let message = err.to_string();
        assert!(message.contains(SCENE_MAIN), "message: {message}");
        // Successfully read files were still mirrored.
        assert_eq!(store.read("project.json").unwrap(), MANIFEST_MAIN);
        assert!(store.read("dock-prefs.json").is_ok());
        // The unreadable scene is absent from the mirror — but hydration
        // reported the failure instead of presenting partial state as loaded.
        assert!(matches!(
            store.read(SCENE_MAIN),
            Err(StoreError::NotFound(_))
        ));
        // Durable state untouched by the failed hydrate.
        assert_eq!(bridge.durable_read(SCENE_MAIN).unwrap(), b"scene-body");
    }

    #[test]
    fn task52_native_hydrate_injected_optional_read_failure_still_succeeds() {
        let bridge = FaultBridge::new();
        let seed = store_on(bridge.clone());
        seed.write("project.json", MANIFEST_MAIN, false).unwrap();
        seed.write(SCENE_MAIN, b"scene-body", false).unwrap();
        seed.write("dock-prefs.json", b"{}", false).unwrap();
        trait_flush(&seed).expect("seed flush");

        let store = store_on(bridge.clone());
        bridge.fail_read_once("dock-prefs.json");
        let report = block_on(store.hydrate()).expect("optional failure must not abort hydrate");
        assert!(!report.has_essential_failures());
        assert_eq!(report.optional_failures.len(), 1);
        assert_eq!(report.optional_failures[0].path, "dock-prefs.json");
        assert_eq!(store.read("project.json").unwrap(), MANIFEST_MAIN);
        assert_eq!(store.read(SCENE_MAIN).unwrap(), b"scene-body");
    }

    #[test]
    fn task52_native_hydrate_injected_project_read_failure_is_essential() {
        let bridge = FaultBridge::new();
        let seed = store_on(bridge.clone());
        seed.write("project.json", MANIFEST_MAIN, false).unwrap();
        seed.write(SCENE_MAIN, b"scene-body", false).unwrap();
        trait_flush(&seed).expect("seed flush");

        let store = store_on(bridge.clone());
        bridge.fail_read_once("project.json");
        let err = block_on(store.hydrate()).expect_err("manifest failure must surface");
        let essential_paths: Vec<&str> = err
            .report
            .essential_failures
            .iter()
            .map(|f| f.path.as_str())
            .collect();
        assert_eq!(essential_paths, vec!["project.json"]);
        // Scene bytes were readable and got mirrored despite the failure.
        assert_eq!(store.read(SCENE_MAIN).unwrap(), b"scene-body");
    }

    // ── TASK-422: CAS conformance against OpfsProjectStore ─────────
    //
    // Declared scope (struct docs): one instance/context; durability
    // only after flush; native contention may yield LockPoisoned
    // instead of a typed conflict — never a double win. The browser
    // run is NOT_RUN (no wasm CAS surface); these tests pin the same
    // OpfsCore code natively over the MemoryBridge fake.

    #[test]
    fn task422_shared_conformance_suite_passes_on_opfs_store() {
        let store = make_store();
        editor_model::ports::conformance::run_project_store_conformance(&store)
            .expect("OpfsProjectStore must satisfy the shared CAS suite");
    }

    #[test]
    fn task422_concurrent_cas_exactly_one_wins_per_instance() {
        let store: Arc<dyn ProjectStore> = Arc::new(make_store());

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
            outcomes.iter().all(|o| matches!(
                o,
                Ok(CreateOutcome::Created | CreateOutcome::AlreadyExists)
                    | Err(StoreError::LockPoisoned)
            )),
            "losers must be typed conflicts or LockPoisoned, never a second win: {outcomes:?}"
        );
        assert_eq!(
            store.read("task422/race.json").unwrap(),
            payloads[winners[0]]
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
                    || matches!(o, Err(StoreError::LockPoisoned))
            }),
            "losers must conflict naming the winner revision or report LockPoisoned: {outcomes:?}"
        );
        assert_eq!(
            store.read("task422/race.json").unwrap(),
            payloads[winners[0]]
        );
    }

    /// TASK-422: a CAS `Ok` is mirror-only until `flush` — durable
    /// bytes appear in the bridge only after the flush drains the
    /// queued atomic op, and a fresh mirror rehydrated from the
    /// bridge then sees the committed bytes.
    #[test]
    fn task422_cas_ok_is_mirror_only_until_flush_makes_it_durable() {
        let bridge = FaultBridge::new();
        let store = store_on(bridge.clone());
        assert_eq!(
            store.create_new(BODY, b"cas-v1").unwrap(),
            CreateOutcome::Created
        );
        assert_eq!(
            store.read(BODY).unwrap(),
            b"cas-v1",
            "mirror sees CAS bytes at once"
        );
        assert_eq!(
            bridge.durable_read(BODY),
            None,
            "nothing durable before flush (mirror-only CAS Ok)"
        );

        let rev1 = revision_of_bytes(b"cas-v1");
        assert_eq!(
            store
                .replace_if_revision(BODY, Some(&rev1), b"cas-v2")
                .unwrap(),
            ReplaceOutcome::Written
        );
        trait_flush(&store).expect("flush must drain the queued CAS ops");
        assert_eq!(bridge.durable_read(BODY), Some(b"cas-v2".to_vec()));
        assert!(
            bridge.durable_read(&format!("{BODY}.tmp")).is_none(),
            "atomic flush must clean its shadow"
        );

        // Reload simulation: a fresh core mirrored from durable state
        // holds the committed bytes under the winner revision.
        let core = reload_mirror(&bridge);
        assert_eq!(core.read(BODY), Some(&b"cas-v2"[..]));
        assert_eq!(
            revision_of_bytes(core.read(BODY).unwrap()),
            revision_of_bytes(b"cas-v2")
        );
    }

    /// TASK-422: a CAS rejected by the pending-queue cap (TASK-309)
    /// is an explicit `Err` and changes no mirror state — the
    /// override propagates `write_atomic`'s pre-mutation check.
    #[test]
    fn task422_cas_queue_cap_rejects_without_touching_mirror() {
        let bridge = FaultBridge::new();
        let store = OpfsProjectStore::new_internal(
            Arc::new(Mutex::new(OpfsCore::with_pending_cap(4))),
            Arc::new(bridge),
            Arc::new(editor_model::time::FakeClock::new()),
        );
        assert_eq!(
            store.create_new(BODY, b"abc").unwrap(),
            CreateOutcome::Created
        );
        let rev = revision_of_bytes(b"abc");

        // 3 queued bytes + 2 new bytes > cap 4: explicit error.
        let err = store
            .replace_if_revision(BODY, Some(&rev), b"de")
            .unwrap_err();
        assert!(matches!(err, StoreError::Io(_)), "got {err:?}");
        assert_eq!(
            store.read(BODY).unwrap(),
            b"abc",
            "mirror must keep prior bytes"
        );

        let err = store.create_new(META, b"de").unwrap_err();
        assert!(matches!(err, StoreError::Io(_)), "got {err:?}");
        assert!(
            !store.exists(META).unwrap(),
            "rejected create must leave no entry"
        );
    }
}
