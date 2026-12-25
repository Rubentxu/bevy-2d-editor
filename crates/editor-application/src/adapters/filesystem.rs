//! Filesystem implementation of [`ProjectStore`] for native targets (TASK-172).
//!
//! This is the adapter ADR-0033 anticipated (`FileSystemProjectStore`):
//! the same synchronous port the web build serves from OPFS
//! (`editor-storage-web`), backed by a real directory tree on disk. The
//! stored bytes are exactly the editor document bytes, so a project
//! directory and the web store are interchangeable file-for-file.
//!
//! Semantics mirror the in-memory adapters:
//! - `read` of a missing entry yields [`StoreError::NotFound`].
//! - `delete` of a missing entry is a no-op success.
//! - `list` returns files only (no directories), sorted by path, and
//!   skips shadow files (`<name>.tmp-<pid>-<n>`, plus the legacy
//!   `<name>.tmp` form) left by an interrupted atomic write, and the
//!   `.editor-write.lock` coordination file described below.
//! - Atomic writes go through a per-writer unique shadow sibling
//!   renamed over the target; on failure the original contents are
//!   preserved. Non-atomic writes (`atomic: false`) are a direct
//!   best-effort overwrite: neither atomic nor durable.
//!
//! Concurrency between processes (TASK-191): conditional writes
//! ([`FilesystemProjectStore::create_new`] and
//! [`FilesystemProjectStore::replace_if_revision`]) and atomic
//! `write`s hold an exclusive `flock` on `<root>/.editor-write.lock`
//! across the revision check and the shadow→rename commit, so two
//! writers starting from the same expected revision cannot both win:
//! exactly one commits and the other observes the moved-on revision.
//! The lock is taken on a fresh descriptor per call, so the same
//! exclusion serializes threads and separate store instances over
//! one root within a process as well (pinned by the TASK-422
//! two-instance race in `project_store_contract`); real multi-process
//! races are pinned by `concurrent_writers`.
//! The kernel releases the lock when a holder dies, so a writer
//! killed mid-save never wedges the project; its leftover shadow is
//! invisible to `list`/`read` and is cleaned by the next conditional
//! write to the same target.
//!
//! Durability (TASK-417): an atomic write or CAS commit that
//! returns `Ok` is durable — the shadow is synced (`sync_all`)
//! before the rename and the parent directory after it, so the
//! commit survives an OS crash or power loss (assuming the storage
//! honors sync) as either the complete old contents or the
//! complete new contents, never a torn mix. That is the promise a
//! successful save makes to its caller. The sync cost is paid only
//! at explicit save points (atomic/CAS writes), never per frame —
//! measured on btrfs/SSD at a few milliseconds per save (see the
//! ignored `bench_atomic_save_sync_cost` test); re-measured
//! 2026-12-25 (TASK-426) on this checkout's btrfs volume, sync
//! dominates: p50 ≈53ms (8KiB) / 44ms (256KiB) / 85ms (4MiB) with
//! sync vs ≤2.4ms without — the price is per explicit save, and
//! it is entirely the storage's flush latency, not CPU. Residuals: entries
//! of brand-new intermediate directories created for a first write
//! are not synced, so a crash may lose a whole new directory tree,
//! never a torn file inside an existing one; and `flush` is a no-op
//! here because atomic writes are already synced before returning
//! (non-atomic writes are not made durable by `flush`).
//!
//! Logical paths are relative to the project root and must not escape
//! it (`..`, absolute paths and root/prefix components are rejected).
//! Symlinks planted inside an untrusted project tree are confined the
//! same way: [`FilesystemProjectStore::resolve`] canonicalizes the
//! target (or its nearest existing ancestor, for paths not yet
//! created) and requires the result to stay under the canonical root.
//! This module is native-only (`cfg(not(target_arch = "wasm32"))` at the
//! declaration site) because `std::fs` has no meaning in the WASM build.

use crate::ports::project_store::{ProjectStore, StoreEntry, StoreError};
use editor_model::revision::revision_of_bytes;
use editor_model::time::{Clock, Timestamp};
use std::fs;
use std::os::unix::io::AsRawFd;
use std::path::{Component, Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Name of the per-project exclusive-write coordination file (flock).
const WRITE_LOCK_FILE: &str = ".editor-write.lock";

/// Process-local counter making each atomic-write shadow unique per
/// writer, so concurrent writers never share (and clobber) one shadow.
static SHADOW_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Holding this guard keeps the project's exclusive write lock; the
/// kernel releases the `flock` when the descriptor closes, which is
/// also what happens automatically if the holder process dies.
struct ProjectWriteGuard {
    _file: fs::File,
}

/// Content revision of a stored document: the SHA-256 hex digest of its
/// bytes (the single byte rule in `editor_model::revision`). The
/// [`ProjectStore`] port carries no revision concept, so the
/// native scene session (and the CLI built on it) derives one from the
/// content itself; comparing revisions is how a stale save is detected
/// without losing the current data.
pub fn content_revision(bytes: &[u8]) -> String {
    revision_of_bytes(bytes)
}

/// Wall-clock [`Clock`] for native sessions, from [`SystemTime`].
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        Timestamp(millis)
    }
}

/// CAS outcomes (TASK-416): the vocabulary lives on the
/// [`ProjectStore`] port in `editor_model::ports`; this re-export
/// keeps the adapter spelling (`adapters::filesystem::CreateOutcome`)
/// that existing callers import.
pub use editor_model::ports::{CreateOutcome, ReplaceOutcome};

/// Real parent-directory sync (TASK-417): open the directory and
/// `sync_all` it so the rename entry itself is durable.
fn sync_parent_dir_real(parent: &Path) -> std::io::Result<()> {
    fs::File::open(parent)?.sync_all()
}

/// [`ProjectStore`] backed by a directory tree rooted at a project
/// directory. Constructing the store creates the root if needed.
#[derive(Debug)]
pub struct FilesystemProjectStore {
    root: PathBuf,
    /// Post-rename parent-directory sync step (TASK-426 test seam:
    /// a plain fn pointer so fault-injecting tests can fail exactly
    /// this step without touching the rename; production always
    /// uses [`sync_parent_dir_real`]).
    dir_sync: fn(&Path) -> std::io::Result<()>,
}

impl FilesystemProjectStore {
    /// Create a store rooted at `root`, creating the directory tree if
    /// it does not exist yet.
    pub fn new(root: impl AsRef<Path>) -> Result<Self, StoreError> {
        let root = root.as_ref().to_path_buf();
        fs::create_dir_all(&root).map_err(io_store_error)?;
        Ok(Self {
            root,
            dir_sync: sync_parent_dir_real,
        })
    }

    /// TASK-426 test seam: replace the post-rename directory-sync
    /// step, e.g. with a fn that always fails, to exercise the
    /// uncertain-commit outcome deterministically.
    #[cfg(test)]
    fn with_dir_sync(mut self, dir_sync: fn(&Path) -> std::io::Result<()>) -> Self {
        self.dir_sync = dir_sync;
        self
    }

    /// Returns the project root directory this store is rooted at.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Create `path` with `bytes` only if it does not exist yet,
    /// atomically across processes: the existence check and the
    /// shadow→rename commit happen under the project write lock, so
    /// exactly one of several concurrent creators wins.
    pub fn create_new(&self, path: &str, bytes: &[u8]) -> Result<CreateOutcome, StoreError> {
        let target = self.resolve(path)?;
        let _guard = self.lock_writes()?;
        if target.is_file() {
            return Ok(CreateOutcome::AlreadyExists);
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(io_store_error)?;
        }
        self.cleanup_stale_shadows(&target);
        self.write_atomic_unlocked(&target, bytes)?;
        Ok(CreateOutcome::Created)
    }

    /// Replace `path` with `bytes` only if its current content
    /// revision equals `expected` (`None` = unconditional), atomically
    /// across processes: the revision check and the shadow→rename
    /// commit happen under the project write lock, so two writers
    /// starting from the same expected revision cannot both win —
    /// the loser gets [`ReplaceOutcome::RevisionConflict`] with the
    /// winner's revision and the stored bytes stay untouched.
    pub fn replace_if_revision(
        &self,
        path: &str,
        expected: Option<&str>,
        bytes: &[u8],
    ) -> Result<ReplaceOutcome, StoreError> {
        let target = self.resolve(path)?;
        let _guard = self.lock_writes()?;
        if let Some(expected) = expected {
            let actual = match fs::read(&target) {
                Ok(current) => Some(content_revision(&current)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(io_store_error(e)),
            };
            if actual.as_deref() != Some(expected) {
                return Ok(ReplaceOutcome::RevisionConflict { actual });
            }
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(io_store_error)?;
        }
        self.cleanup_stale_shadows(&target);
        self.write_atomic_unlocked(&target, bytes)?;
        Ok(ReplaceOutcome::Written)
    }

    /// Take the project's exclusive write lock (`flock` on
    /// `.editor-write.lock`, blocking). The critical sections guarded
    /// by it are short (one document read plus one atomic write).
    fn lock_writes(&self) -> Result<ProjectWriteGuard, StoreError> {
        let lock_path = self.root.join(WRITE_LOCK_FILE);
        let file = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .open(&lock_path)
            .map_err(io_store_error)?;
        // SAFETY: `file` owns the descriptor for the call duration.
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) };
        if rc != 0 {
            return Err(io_store_error(std::io::Error::last_os_error()));
        }
        Ok(ProjectWriteGuard { _file: file })
    }

    /// Shadow→rename commit. Caller must already hold the write lock
    /// (or otherwise guarantee no concurrent writer to `target`).
    ///
    /// Durability (TASK-417): the shadow is synced before the rename
    /// and the parent directory after it, so an `Ok` return survives
    /// power loss as either the complete old or the complete new
    /// contents. Failures before the rename roll back (shadow
    /// removed, target untouched) as
    /// [`StoreError::AtomicRollback`]. A failed post-rename
    /// directory sync (open or sync) is the UNCERTAIN outcome
    /// (TASK-426): [`StoreError::UncertainCommit`] — the rename has
    /// landed and the new bytes are the stored bytes, but power-loss
    /// durability is unproven, so the caller must re-read the stored
    /// revision ([`editor_model::ports::reconcile_uncertain_write`])
    /// instead of assuming either success or rollback.
    fn write_atomic_unlocked(&self, target: &Path, bytes: &[u8]) -> Result<(), StoreError> {
        use std::io::Write as _;
        let shadow = shadow_path(target);
        let rollback = |error: std::io::Error| {
            let _ = fs::remove_file(&shadow);
            StoreError::AtomicRollback(error.to_string())
        };
        let prepare = (|| -> std::io::Result<()> {
            let mut file = fs::File::create(&shadow)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            Ok(())
        })();
        prepare.map_err(rollback)?;
        fs::rename(&shadow, target).map_err(rollback)?;
        if let Some(parent) = target.parent() {
            // TASK-426: the rename has landed. Any failure here is
            // UNCERTAIN, not a rollback: the new bytes are stored
            // and visible; only durability is unproven.
            (self.dir_sync)(parent).map_err(|e| {
                StoreError::UncertainCommit(format!(
                    "atomic commit renamed over {} but its parent directory could not be synced: {e}",
                    target.display()
                ))
            })?;
        }
        Ok(())
    }

    /// Best-effort removal of this writer generation's stale shadows
    /// for `target` (left by a process killed mid-write). Caller must
    /// hold the write lock. Legacy `<name>.tmp` shadows are left in
    /// place; `list` hides them either way.
    fn cleanup_stale_shadows(&self, target: &Path) {
        let Some(parent) = target.parent() else {
            return;
        };
        let Some(file_name) = target.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            return;
        };
        let prefix = format!("{file_name}.tmp-");
        let Ok(read_dir) = fs::read_dir(parent) else {
            return;
        };
        for item in read_dir.flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            if name.starts_with(&prefix) {
                let _ = fs::remove_file(item.path());
            }
        }
    }

    /// Resolve a logical store path to a filesystem path under the root,
    /// rejecting paths that would escape it.
    ///
    /// The lexical checks below cannot see symlinks planted inside an
    /// untrusted project tree, so confinement is re-checked against
    /// canonical paths: the canonical form of the target — or, when
    /// the target does not exist yet (creation of new files), of its
    /// nearest existing ancestor — must stay under the canonical
    /// root. Components beyond that ancestor do not exist yet, so
    /// they cannot be symlinks. A dangling symlink has no canonical
    /// form and is rejected rather than trusted (fail closed):
    /// following it on write would create its target wherever it
    /// points. The returned path keeps the lexical root prefix, so
    /// callers deriving logical paths by stripping `root` are
    /// unaffected when the root itself is reached through a symlink.
    fn resolve(&self, path: &str) -> Result<PathBuf, StoreError> {
        if path.is_empty() {
            return Err(StoreError::Io("empty store path".to_string()));
        }
        let candidate = Path::new(path);
        if candidate.is_absolute() {
            return Err(StoreError::Io(format!(
                "absolute store path escapes project root: {path}"
            )));
        }
        for component in candidate.components() {
            match component {
                Component::Normal(_) | Component::CurDir => {}
                _ => {
                    return Err(StoreError::Io(format!(
                        "store path escapes project root: {path}"
                    )));
                }
            }
        }
        let joined = self.root.join(candidate);
        let root_canonical = fs::canonicalize(&self.root).map_err(io_store_error)?;
        let escapes = || StoreError::Io(format!("store path escapes project root: {path}"));
        let mut probe = joined.clone();
        loop {
            match fs::canonicalize(&probe) {
                Ok(canonical) => {
                    if !canonical.starts_with(&root_canonical) {
                        return Err(escapes());
                    }
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    let dangling_symlink = fs::symlink_metadata(&probe)
                        .map(|m| m.file_type().is_symlink())
                        .unwrap_or(false);
                    if dangling_symlink {
                        return Err(escapes());
                    }
                    match probe.parent() {
                        Some(parent) => probe = parent.to_path_buf(),
                        None => return Err(escapes()),
                    }
                }
                Err(e) => return Err(io_store_error(e)),
            }
        }
        Ok(joined)
    }

    /// List files under `base` recursively, as root-relative logical
    /// paths, skipping `.tmp` shadow files.
    fn collect(&self, base: &Path) -> Result<Vec<StoreEntry>, StoreError> {
        let mut entries = Vec::new();
        let mut pending = vec![base.to_path_buf()];
        while let Some(dir) = pending.pop() {
            let read_dir = match fs::read_dir(&dir) {
                Ok(rd) => rd,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(io_store_error(e)),
            };
            for item in read_dir {
                let item = item.map_err(io_store_error)?;
                let path = item.path();
                let file_type = item.file_type().map_err(io_store_error)?;
                if file_type.is_dir() {
                    pending.push(path);
                } else if file_type.is_file() && !is_shadow_file(&path) && !is_lock_file(&path) {
                    entries.push(self.entry_for(&path)?);
                }
            }
        }
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(entries)
    }

    /// Build the [`StoreEntry`] metadata for one file on disk.
    fn entry_for(&self, path: &Path) -> Result<StoreEntry, StoreError> {
        let metadata = fs::metadata(path).map_err(not_found_or_io)?;
        let relative = path.strip_prefix(&self.root).map_err(|_| {
            StoreError::Io(format!("path outside project root: {}", path.display()))
        })?;
        let logical = relative
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        let modified_ms = metadata
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        Ok(StoreEntry {
            path: logical,
            size: metadata.len(),
            modified_ms,
        })
    }
}

/// Map an `io::Error` to [`StoreError::Io`].
fn io_store_error(error: std::io::Error) -> StoreError {
    StoreError::Io(error.to_string())
}

/// Map a read-side `io::Error` to [`StoreError::NotFound`] when the
/// entry is simply absent, otherwise [`StoreError::Io`].
fn not_found_or_io(error: std::io::Error) -> StoreError {
    if error.kind() == std::io::ErrorKind::NotFound {
        // The caller replaces this placeholder with the logical path.
        StoreError::NotFound(String::new())
    } else {
        io_store_error(error)
    }
}

/// Per-writer unique shadow path for an atomic write to `target`:
/// `<name>.tmp-<pid>-<counter>` next to the target.
fn shadow_path(target: &Path) -> PathBuf {
    let n = SHADOW_COUNTER.fetch_add(1, Ordering::SeqCst);
    let file_name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    target.with_file_name(format!("{file_name}.tmp-{}-{n}", std::process::id()))
}

/// Whether `path` looks like an atomic-write shadow: the current
/// `<name>.tmp-<pid>-<n>` form or the legacy `<name>.tmp` form.
fn is_shadow_file(path: &Path) -> bool {
    let Some(name) = path.file_name().map(|n| n.to_string_lossy()) else {
        return false;
    };
    name.ends_with(".tmp") || name.contains(".tmp-")
}

/// Whether `path` is the project write-lock coordination file.
fn is_lock_file(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name == WRITE_LOCK_FILE)
}

impl ProjectStore for FilesystemProjectStore {
    fn list(&self, prefix: &str) -> Result<Vec<StoreEntry>, StoreError> {
        if prefix.is_empty() {
            return self.collect(&self.root.clone());
        }
        let base = self.resolve(prefix)?;
        if base.is_file() {
            if is_shadow_file(&base) || is_lock_file(&base) {
                return Ok(Vec::new());
            }
            return Ok(vec![self.entry_for(&base)?]);
        }
        // Missing prefix: an empty listing, like the in-memory adapters.
        Ok(self.collect(&base)?)
    }

    fn read(&self, path: &str) -> Result<Vec<u8>, StoreError> {
        let target = self.resolve(path)?;
        fs::read(&target).map_err(|e| match not_found_or_io(e) {
            StoreError::NotFound(_) => StoreError::NotFound(path.to_string()),
            other => other,
        })
    }

    fn write(&self, path: &str, bytes: &[u8], atomic: bool) -> Result<(), StoreError> {
        let target = self.resolve(path)?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(io_store_error)?;
        }
        if !atomic {
            return fs::write(&target, bytes).map_err(io_store_error);
        }
        // Atomic writes take the project write lock so the shadow→
        // rename commit cannot interleave with a conditional write
        // from another process (TASK-191).
        let _guard = self.lock_writes()?;
        self.write_atomic_unlocked(&target, bytes)
    }

    fn delete(&self, path: &str) -> Result<(), StoreError> {
        let target = self.resolve(path)?;
        match fs::remove_file(&target) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(io_store_error(e)),
        }
    }

    fn exists(&self, path: &str) -> Result<bool, StoreError> {
        Ok(self.resolve(path)?.is_file())
    }

    /// TASK-416: the port's CAS operations forward to the inherent
    /// flock-guarded implementations, so trait-object consumers
    /// (`Arc<dyn ProjectStore>`) get the same cross-process
    /// atomicity as direct callers — never the port's
    /// check-then-write default.
    fn create_new(&self, path: &str, bytes: &[u8]) -> Result<CreateOutcome, StoreError> {
        FilesystemProjectStore::create_new(self, path, bytes)
    }

    fn replace_if_revision(
        &self,
        path: &str,
        expected: Option<&str>,
        bytes: &[u8],
    ) -> Result<ReplaceOutcome, StoreError> {
        FilesystemProjectStore::replace_if_revision(self, path, expected, bytes)
    }

    fn flush(&self) -> Pin<Box<dyn Future<Output = Result<(), StoreError>> + '_>> {
        // TASK-417: atomic writes sync file + parent directory before
        // returning `Ok`, so nothing is pending; non-atomic writes
        // are best-effort and are not made durable by `flush`.
        Box::pin(async { Ok(()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempRoot(PathBuf);

    impl TempRoot {
        fn new(tag: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::SeqCst);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "bevy2d-fs-store-{tag}-{}-{n}-{nanos}",
                std::process::id()
            ));
            Self(path)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn write_read_list_exists_delete() {
        let tmp = TempRoot::new("basic");
        let store = FilesystemProjectStore::new(tmp.path()).unwrap();
        assert!(!store.exists("scenes/main.scene.json").unwrap());
        store
            .write("scenes/main.scene.json", b"hello", false)
            .unwrap();
        assert!(store.exists("scenes/main.scene.json").unwrap());
        assert_eq!(store.read("scenes/main.scene.json").unwrap(), b"hello");
        let entries = store.list("scenes/").unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path, "scenes/main.scene.json");
        assert_eq!(entries[0].size, 5);
        store.delete("scenes/main.scene.json").unwrap();
        assert!(!store.exists("scenes/main.scene.json").unwrap());
        // Delete of a missing entry mirrors the in-memory adapters.
        store.delete("scenes/main.scene.json").unwrap();
    }

    #[test]
    fn atomic_write_replaces_and_leaves_no_shadow() {
        let tmp = TempRoot::new("atomic");
        let store = FilesystemProjectStore::new(tmp.path()).unwrap();
        store.write("a.json", b"old", true).unwrap();
        store.write("a.json", b"new", true).unwrap();
        assert_eq!(store.read("a.json").unwrap(), b"new");
        assert!(!tmp.path().join("a.tmp").exists());
        assert_eq!(store.list("").unwrap().len(), 1);
    }

    #[test]
    fn read_missing_is_not_found() {
        let tmp = TempRoot::new("missing");
        let store = FilesystemProjectStore::new(tmp.path()).unwrap();
        match store.read("nope.json") {
            Err(StoreError::NotFound(p)) => assert_eq!(p, "nope.json"),
            other => panic!("expected NotFound, got {other:?}"),
        }
    }

    #[test]
    fn paths_escaping_root_are_rejected() {
        let tmp = TempRoot::new("escape");
        let store = FilesystemProjectStore::new(tmp.path()).unwrap();
        for bad in [
            "../outside.json",
            "scenes/../../outside.json",
            "/etc/passwd",
        ] {
            assert!(
                store.write(bad, b"x", false).is_err(),
                "{bad} must be rejected"
            );
            assert!(store.read(bad).is_err(), "{bad} must be rejected");
        }
        assert!(!tmp.path().parent().unwrap().join("outside.json").exists());
    }

    #[test]
    fn create_new_second_creator_loses_and_first_bytes_are_kept() {
        let tmp = TempRoot::new("create-new");
        let store = FilesystemProjectStore::new(tmp.path()).unwrap();
        assert_eq!(
            store.create_new("scenes/a.json", b"first").unwrap(),
            CreateOutcome::Created
        );
        assert_eq!(
            store.create_new("scenes/a.json", b"second").unwrap(),
            CreateOutcome::AlreadyExists
        );
        assert_eq!(store.read("scenes/a.json").unwrap(), b"first");
    }

    #[test]
    fn replace_if_revision_conflict_leaves_bytes_untouched() {
        let tmp = TempRoot::new("replace-conflict");
        let store = FilesystemProjectStore::new(tmp.path()).unwrap();
        store.write("a.json", b"v1", true).unwrap();
        let rev1 = content_revision(b"v1");
        // Winner moves the revision on.
        assert_eq!(
            store
                .replace_if_revision("a.json", Some(&rev1), b"v2")
                .unwrap(),
            ReplaceOutcome::Written
        );
        // A stale writer still holding rev1 loses and learns rev2.
        let outcome = store
            .replace_if_revision("a.json", Some(&rev1), b"v3-stale")
            .unwrap();
        assert_eq!(
            outcome,
            ReplaceOutcome::RevisionConflict {
                actual: Some(content_revision(b"v2"))
            }
        );
        assert_eq!(store.read("a.json").unwrap(), b"v2");
        // Expected revision against a missing entry reports `None`.
        assert_eq!(
            store
                .replace_if_revision("missing.json", Some(&rev1), b"x")
                .unwrap(),
            ReplaceOutcome::RevisionConflict { actual: None }
        );
        // Unconditional replace still works (CLI/MCP save without guard).
        assert_eq!(
            store.replace_if_revision("a.json", None, b"v4").unwrap(),
            ReplaceOutcome::Written
        );
        assert_eq!(store.read("a.json").unwrap(), b"v4");
    }

    #[test]
    fn interrupted_shadow_is_invisible_and_cleaned_by_next_conditional_write() {
        let tmp = TempRoot::new("shadow-recovery");
        let store = FilesystemProjectStore::new(tmp.path()).unwrap();
        store
            .create_new("scenes/main.scene.json", b"intact")
            .unwrap();
        // Simulate a writer killed mid-save: truncated shadow, commit
        // (rename) never happened. Both shadow generations planted.
        let scenes = tmp.path().join("scenes");
        let new_shadow = scenes.join("main.scene.json.tmp-999999-0");
        let legacy_shadow = scenes.join("main.scene.tmp");
        fs::write(&new_shadow, b"{truncated").unwrap();
        fs::write(&legacy_shadow, b"{truncated-legacy").unwrap();

        // Last intact revision is what readers see; shadows and the
        // lock file never appear in listings.
        assert_eq!(store.read("scenes/main.scene.json").unwrap(), b"intact");
        let listed: Vec<String> = store
            .list("")
            .unwrap()
            .into_iter()
            .map(|e| e.path)
            .collect();
        assert_eq!(listed, vec!["scenes/main.scene.json".to_string()]);

        // The next conditional write succeeds and cleans its
        // generation's stale shadow.
        let rev = content_revision(b"intact");
        assert_eq!(
            store
                .replace_if_revision("scenes/main.scene.json", Some(&rev), b"recovered")
                .unwrap(),
            ReplaceOutcome::Written
        );
        assert_eq!(store.read("scenes/main.scene.json").unwrap(), b"recovered");
        assert!(!new_shadow.exists(), "stale shadow must be cleaned");
    }

    #[test]
    fn content_revision_is_sha256_hex() {
        // SHA-256("abc") — the FIPS 180-4 example vector.
        assert_eq!(
            content_revision(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn symlink_escape_is_rejected_for_read_and_write() {
        use std::os::unix::fs::symlink;
        let tmp = TempRoot::new("symlink-escape");
        let outside = TempRoot::new("symlink-outside");
        fs::create_dir_all(outside.path()).unwrap();
        fs::write(outside.path().join("secret.txt"), b"secret").unwrap();
        let store = FilesystemProjectStore::new(tmp.path()).unwrap();
        // Interior symlinks of an untrusted project pointing outside.
        symlink(outside.path(), tmp.path().join("link")).unwrap();
        symlink(
            outside.path().join("secret.txt"),
            tmp.path().join("file-link"),
        )
        .unwrap();
        symlink(
            outside.path().join("dangling-target.txt"),
            tmp.path().join("dangling"),
        )
        .unwrap();

        // Reads through an escaping symlink are rejected.
        assert!(store.read("link/secret.txt").is_err());
        assert!(store.read("file-link").is_err());
        // Writes through an escaping symlink are rejected and the
        // outside tree stays untouched (plain and atomic alike).
        assert!(store.write("link/new.txt", b"x", false).is_err());
        assert!(!outside.path().join("new.txt").exists());
        assert!(store.write("link/new2.txt", b"x", true).is_err());
        assert!(!outside.path().join("new2.txt").exists());
        assert!(store.write("file-link", b"pwned", false).is_err());
        assert_eq!(
            fs::read(outside.path().join("secret.txt")).unwrap(),
            b"secret"
        );
        // A dangling symlink must not create its outside target.
        assert!(store.write("dangling", b"x", false).is_err());
        assert!(!outside.path().join("dangling-target.txt").exists());

        // Legitimate cases keep working: creating a new file under
        // not-yet-existing directories, and a symlink whose target
        // stays inside the root.
        store.write("scenes/new.json", b"ok", false).unwrap();
        assert_eq!(store.read("scenes/new.json").unwrap(), b"ok");
        fs::create_dir_all(tmp.path().join("real")).unwrap();
        symlink(tmp.path().join("real"), tmp.path().join("inside-link")).unwrap();
        store.write("inside-link/a.txt", b"in", false).unwrap();
        assert_eq!(store.read("inside-link/a.txt").unwrap(), b"in");
    }

    /// TASK-417: a synced atomic/CAS save is complete and visible
    /// through a fresh store over the same root (the cross-process
    /// reader), with no shadow or lock file left behind. Power-loss
    /// durability itself cannot be exercised without crashing the
    /// machine; what this pins is the commit protocol the sync
    /// brackets (shadow synced, renamed, directory synced) plus
    /// the unchanged CAS outcomes on top of it.
    #[test]
    fn synced_atomic_save_visible_to_fresh_store_without_shadow() {
        let tmp = TempRoot::new("durable-save");
        let store = FilesystemProjectStore::new(tmp.path()).unwrap();
        assert_eq!(
            store
                .create_new("scenes/main.scene.json", b"v1-bytes")
                .unwrap(),
            CreateOutcome::Created
        );
        let rev1 = content_revision(b"v1-bytes");
        assert_eq!(
            store
                .replace_if_revision("scenes/main.scene.json", Some(&rev1), b"v2-bytes")
                .unwrap(),
            ReplaceOutcome::Written
        );
        // A fresh instance over the same root reads the committed
        // bytes; CAS conflict semantics are unchanged by the sync.
        let reopened = FilesystemProjectStore::new(tmp.path()).unwrap();
        assert_eq!(
            reopened.read("scenes/main.scene.json").unwrap(),
            b"v2-bytes"
        );
        assert_eq!(
            reopened
                .replace_if_revision("scenes/main.scene.json", Some(&rev1), b"stale")
                .unwrap(),
            ReplaceOutcome::RevisionConflict {
                actual: Some(content_revision(b"v2-bytes"))
            }
        );
        let raw: Vec<String> = fs::read_dir(tmp.path().join("scenes"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(raw, vec!["main.scene.json".to_string()]);
    }

    fn failing_dir_sync(_parent: &Path) -> std::io::Result<()> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Other,
            "injected parent-directory sync failure",
        ))
    }

    /// TASK-426 (precisado en TASK-440): post-rename
    /// directory-sync failure is the UNCERTAIN outcome —
    /// `Err(UncertainCommit)`, but the rename landed: stored
    /// bytes are the new bytes, reconciliation observes the
    /// intended content (ObservedIntended, durability Unproven),
    /// and a blind guarded retry collides with the revision this
    /// write landed (the hazard reconciliation exists to
    /// prevent). A fresh healthy store confirms the committed
    /// bytes are readable cross-instance.
    #[test]
    fn task426_dir_sync_failure_after_rename_is_uncertain_but_landed() {
        let tmp = TempRoot::new("uncertain-commit");
        let healthy = FilesystemProjectStore::new(tmp.path()).unwrap();
        healthy.write("a.json", b"v1", true).unwrap();
        let rev1 = content_revision(b"v1");

        let failing = FilesystemProjectStore::new(tmp.path())
            .unwrap()
            .with_dir_sync(failing_dir_sync);
        let err = failing
            .replace_if_revision("a.json", Some(&rev1), b"v2")
            .expect_err("post-rename sync failure must surface");
        assert!(
            matches!(err, StoreError::UncertainCommit(_)),
            "expected UncertainCommit, got {err:?}"
        );
        assert!(
            err.to_string().contains("renamed over"),
            "diagnostic must say the rename landed: {err}"
        );

        // The commit landed: stored bytes are v2, visible to a
        // fresh instance; reconciliation observes the intended
        // content (durability still Unproven — the failed
        // directory sync is exactly what would have proven it).
        assert_eq!(healthy.read("a.json").unwrap(), b"v2");
        assert_eq!(
            editor_model::ports::reconcile_uncertain_write(
                &healthy,
                "a.json",
                b"v2",
                editor_model::ports::ReconcileBase::Guarded(Some(&rev1))
            ),
            editor_model::ports::WriteReconciliation::ObservedIntended {
                revision: content_revision(b"v2"),
                durability: editor_model::ports::CommitDurability::Unproven
            }
        );
        // Blind retry with the stale expected revision conflicts
        // naming v2 — exactly what consumers must avoid by
        // reconciling first.
        assert_eq!(
            healthy
                .replace_if_revision("a.json", Some(&rev1), b"v2")
                .unwrap(),
            ReplaceOutcome::RevisionConflict {
                actual: Some(content_revision(b"v2"))
            }
        );
        // No shadow left behind by the landed commit.
        let mut raw: Vec<String> = fs::read_dir(tmp.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        raw.sort();
        assert_eq!(
            raw,
            vec![".editor-write.lock".to_string(), "a.json".to_string()]
        );
    }

    /// TASK-426: a mid-write failure (shadow cannot be created —
    /// parent directory read-only) is `AtomicRollback`: stored
    /// bytes preserved, no shadow left. This is the
    /// failed-without-changes outcome, safe to retry as-is.
    #[test]
    fn task426_mid_write_failure_preserves_bytes_and_rolls_back() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = TempRoot::new("mid-write-failure");
        let store = FilesystemProjectStore::new(tmp.path()).unwrap();
        store.write("scenes/a.json", b"v1", true).unwrap();
        let rev1 = content_revision(b"v1");
        let scenes = tmp.path().join("scenes");
        fs::set_permissions(&scenes, fs::Permissions::from_mode(0o555)).unwrap();

        let result = store.replace_if_revision("scenes/a.json", Some(&rev1), b"v2");
        fs::set_permissions(&scenes, fs::Permissions::from_mode(0o755)).unwrap();

        let err = result.expect_err("unwritable shadow must surface");
        assert!(
            matches!(err, StoreError::AtomicRollback(_)),
            "expected AtomicRollback, got {err:?}"
        );
        assert_eq!(store.read("scenes/a.json").unwrap(), b"v1");
        assert_eq!(
            editor_model::ports::reconcile_uncertain_write(
                &store,
                "scenes/a.json",
                b"v2",
                editor_model::ports::ReconcileBase::Guarded(Some(&rev1))
            ),
            editor_model::ports::WriteReconciliation::ObservedBaseUnchanged {
                actual: Some(rev1.clone())
            }
        );
        let raw: Vec<String> = fs::read_dir(&scenes)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(raw, vec!["a.json".to_string()], "no shadow may remain");
    }

    /// TASK-417 benchmark (ignored): latency of an atomic save with
    /// sync (through the store) versus the pre-TASK-417 unsynced
    /// shadow+rename, on the same volume. Run explicitly:
    /// `cargo test -p editor-application bench_atomic_save_sync_cost -- --ignored --nocapture`
    /// `TASK417_BENCH_DIR` overrides the scratch directory (default
    /// `target-task417-bench/` under the package dir on the same
    /// volume as the checkout; removed afterwards). Always report
    /// the printed directory's filesystem with the numbers — on
    /// tmpfs fsync is nearly free and proves nothing.
    #[test]
    #[ignore = "benchmark: measures save latency; run explicitly with --ignored --nocapture"]
    fn bench_atomic_save_sync_cost() {
        use std::time::Instant;
        fn report(label: &str, size: usize, samples: &mut [f64]) {
            samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let mean = samples.iter().sum::<f64>() / samples.len() as f64;
            let p50 = samples[samples.len() / 2];
            let p95 = samples[((samples.len() as f64) * 0.95) as usize];
            println!(
                "{label} size={size}B n={} mean={mean:.3}ms p50={p50:.3}ms p95={p95:.3}ms",
                samples.len()
            );
        }
        let base = std::env::var_os("TASK417_BENCH_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target-task417-bench")
            });
        let bench_root = base.join(format!("bench-{}", std::process::id()));
        let _ = fs::remove_dir_all(&bench_root);
        fs::create_dir_all(&bench_root).unwrap();
        let store = FilesystemProjectStore::new(bench_root.join("synced")).unwrap();
        let unsynced_dir = bench_root.join("unsynced");
        fs::create_dir_all(&unsynced_dir).unwrap();
        println!("bench_dir={}", bench_root.display());
        for size in [8 * 1024usize, 256 * 1024, 4 * 1024 * 1024] {
            let n = if size >= 4 * 1024 * 1024 {
                30
            } else if size >= 256 * 1024 {
                100
            } else {
                200
            };
            let bytes = vec![b'x'; size];
            let mut synced = Vec::with_capacity(n);
            for _ in 0..n {
                let t = Instant::now();
                store.write("doc.json", &bytes, true).unwrap();
                synced.push(t.elapsed().as_secs_f64() * 1000.0);
            }
            assert_eq!(store.read("doc.json").unwrap(), bytes);
            let target = unsynced_dir.join("doc.json");
            let shadow = unsynced_dir.join("doc.json.tmp-bench");
            let mut unsynced = Vec::with_capacity(n);
            for _ in 0..n {
                let t = Instant::now();
                fs::write(&shadow, &bytes).unwrap();
                fs::rename(&shadow, &target).unwrap();
                unsynced.push(t.elapsed().as_secs_f64() * 1000.0);
            }
            assert_eq!(fs::read(&target).unwrap(), bytes);
            report("save_no_sync", size, &mut unsynced);
            report("save_with_sync", size, &mut synced);
        }
        let _ = fs::remove_dir_all(&bench_root);
    }
}
