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
//!   skips `<path>.tmp` shadow files left by an interrupted atomic write.
//! - Atomic writes go through a `<path>.tmp` sibling renamed over the
//!   target; on failure the original contents are preserved.
//!
//! Logical paths are relative to the project root and must not escape
//! it (`..`, absolute paths and root/prefix components are rejected).
//! This module is native-only (`cfg(not(target_arch = "wasm32"))` at the
//! declaration site) because `std::fs` has no meaning in the WASM build.

use crate::ports::project_store::{ProjectStore, StoreEntry, StoreError};
use editor_model::time::{Clock, Timestamp};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::pin::Pin;
use std::time::{SystemTime, UNIX_EPOCH};

/// Content revision of a stored document: the SHA-256 hex digest of its
/// bytes. The [`ProjectStore`] port carries no revision concept, so the
/// native scene session (and the CLI built on it) derives one from the
/// content itself; comparing revisions is how a stale save is detected
/// without losing the current data.
pub fn content_revision(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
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

/// [`ProjectStore`] backed by a directory tree rooted at a project
/// directory. Constructing the store creates the root if needed.
#[derive(Debug)]
pub struct FilesystemProjectStore {
    root: PathBuf,
}

impl FilesystemProjectStore {
    /// Create a store rooted at `root`, creating the directory tree if
    /// it does not exist yet.
    pub fn new(root: impl AsRef<Path>) -> Result<Self, StoreError> {
        let root = root.as_ref().to_path_buf();
        fs::create_dir_all(&root).map_err(io_store_error)?;
        Ok(Self { root })
    }

    /// Returns the project root directory this store is rooted at.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Resolve a logical store path to a filesystem path under the root,
    /// rejecting paths that would escape it.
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
        Ok(self.root.join(candidate))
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
                } else if file_type.is_file() && !is_shadow_file(&path) {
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

/// Whether `path` looks like an atomic-write shadow (`<name>.tmp`).
fn is_shadow_file(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "tmp")
}

impl ProjectStore for FilesystemProjectStore {
    fn list(&self, prefix: &str) -> Result<Vec<StoreEntry>, StoreError> {
        if prefix.is_empty() {
            return self.collect(&self.root.clone());
        }
        let base = self.resolve(prefix)?;
        if base.is_file() {
            if is_shadow_file(&base) {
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
        // Shadow-file dance (see the port docs): write `<path>.tmp`,
        // then rename over the target. A failure before the rename
        // leaves the previous contents untouched.
        let shadow = target.with_extension("tmp");
        let rollback = |error: std::io::Error| {
            let _ = fs::remove_file(&shadow);
            StoreError::AtomicRollback(error.to_string())
        };
        fs::write(&shadow, bytes).map_err(rollback)?;
        fs::rename(&shadow, &target).map_err(rollback)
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

    fn flush(&self) -> Pin<Box<dyn Future<Output = Result<(), StoreError>> + '_>> {
        // Native writes above are synchronous; nothing is pending.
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
    fn content_revision_is_sha256_hex() {
        // SHA-256("abc") — the FIPS 180-4 example vector.
        assert_eq!(
            content_revision(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
