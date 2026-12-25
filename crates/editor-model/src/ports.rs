//! ProjectStore + EditorSession ports — the cross-crate abstractions for the editor.
//!
//! `editor_application` provides the concrete implementations
//! (`OpfsProjectStore` + `EditorSession` for WASM, `InMemoryProjectStore` for tests).
//!
//! ## Architecture (TASK-278)
//!
//! The ports live here (not in `editor_bevy`) to break the circular
//! dependency: both `editor_application` and `editor_bevy` can access
//! them via `editor_model::ports` without depending on each other.
//!
//! All eight ambient registrations that used to live behind separate
//! `thread_local!` cells (project store, editor session, rig service,
//! selection service, ChangeSet service, extension registry, importer
//! registry, user-schema registry) are now fields of one explicit
//! [`CompositionRoot`]. Production paths in the model and application
//! crates receive the root — or the specific `Arc`s they need — by
//! constructor and never consult ambient state. Exactly one
//! `thread_local!` cell remains: the border container installed once
//! by the WASM composition root via [`install_composition_root`], for
//! seams the JS/Bevy boundary cannot thread arguments through (Bevy
//! systems are free functions scheduled by the app). The legacy
//! `register_*` / `with_*` free functions are shims over that single
//! container, kept so the Bevy border keeps compiling while it
//! migrates; new code must build a [`CompositionRoot`] and pass it
//! explicitly.
//!
//! ## CAS guarantees by adapter (TASK-422)
//!
//! `create_new` / `replace_if_revision` are atomic only where the
//! adapter holds one lock across the check and the commit. The
//! shared suite in [`conformance`] pins the sequential contract
//! against every native adapter; the concurrent helpers are only
//! run where the adapter declares the matching scope:
//!
//! | Adapter | CAS atomicity scope | Durable on `Ok` |
//! |---|---|---|
//! | `FilesystemProjectStore` | Inter-process and inter-thread: exclusive `flock` held across check + shadow→rename commit | Yes — shadow synced before rename, parent directory after (new intermediate directories excepted) |
//! | `InMemoryProjectStore` (`editor-application`) | Threads sharing one instance: `RwLock` held across check + insert | No — process memory only |
//! | `InMemoryProjectStore` (`editor-storage-web::memory_bridge`) | Threads sharing one instance: `RwLock` held across check + insert (override added in TASK-422; it previously used the port default) | No — process memory only |
//! | `OpfsProjectStore` (`editor-storage-web`) | One instance / browser context: core `Mutex` held across check + enqueue (override added in TASK-422). NOT cross-tab / cross-worker: each context has its own mirror, the last `flush` wins | Mirror + queued op only; durable after [`flush`](ProjectStore::flush) returns `Ok`. Native threaded contention may surface `LockPoisoned` instead of a typed conflict — never a double win. Real-browser run: NOT_RUN (no wasm/JS CAS surface) |
//! | Port default (no override) | Sequential calls only, where `exists`/`read` + `write` cannot interleave | Whatever the underlying `write` promises |
//!
//! Stores facing threads or processes MUST override the CAS
//! methods; the default exists for single-threaded stores only.
//!
//! ## Write-confirmation outcomes (TASK-426)
//!
//! A confirmed write can end in exactly four states. Consumers MUST
//! branch on them explicitly instead of treating every `Err` alike
//! (a blind retry after an uncertain commit collides with the
//! revision it just landed, or duplicates a create):
//!
//! | Outcome | Meaning | Stored state |
//! |---|---|---|
//! | Confirmed | `Ok(Written)` / `Ok(Created)` / `Ok(())` on `write` | New bytes durable per the adapter's `Durable on Ok` column above (OPFS: only after `flush` returns `Ok`) |
//! | Conflict | `Ok(RevisionConflict)` / `Ok(AlreadyExists)` | Untouched; the outcome names the current revision |
//! | Failed without changes | `Err(AtomicRollback)` (pre-commit failure), queue-full `Io` on OPFS enqueue, `LockPoisoned` before mutation | Previous bytes intact; safe to retry as-is |
//! | Uncertain | `Err(`[`StoreError::UncertainCommit`]`)` | The commit **may have landed** (filesystem: rename applied, parent-directory sync failed afterwards — bytes are visible to every reader but power-loss durability is unproven; OPFS: commit applied, shadow cleanup failed). Re-read via [`reconcile_uncertain_write`] (TASK-440 precise observation semantics below) before retrying or clearing dirty state |
//!
//! Per adapter, the uncertain case is reachable only where a commit
//! step can succeed and a later step fail: `FilesystemProjectStore`
//! (post-rename directory sync) and `OpfsProjectStore` flush
//! (post-commit shadow cleanup). Both in-memory stores are
//! infallible once their lock is held, so they never produce it.
//! Known durability limits that no outcome can hide: the filesystem
//! adapter does not sync entries of brand-new intermediate
//! directories (a crash may lose a whole new directory tree, never
//! a torn file inside an existing one), and OPFS durability exists
//! only once `flush` returns `Ok` — a `write`/`Ok` there is a
//! mirror commit, not a durable one. The sync cost is paid only on
//! these explicit writes, never per frame (TASK-417 bench).
//!
//! ## Reconciliation epistemology (TASK-440)
//!
//! A re-read proves the **currently observed content** at one
//! instant — never causality (that *our* commit landed) and never
//! durability. [`reconcile_uncertain_write`] therefore reports
//! observations, not verdicts about our commit:
//!
//! | Reconciliation | Observed content | Causality | Durability |
//! |---|---|---|---|
//! | [`WriteReconciliation::ObservedIntended`] | Bytes equal the intended bytes | Unattributable: ours landed, or a later writer stored identical bytes in the window | [`CommitDurability::Unproven`] — a re-read proves visibility only |
//! | [`WriteReconciliation::ObservedBaseUnchanged`] | Bytes still equal the guarded base (or still absent) | Our commit did not land and no intervening write is content-visible | n/a — nothing new was stored by us; retrying under the *same* CAS guard is safe because the guard is re-checked atomically |
//! | [`WriteReconciliation::ObservedInterveningWrite`] | Bytes differ from both intended and guarded base | An intervening write is stored (ours may have landed and been overwritten, or never landed) | The intervening bytes' durability is the other writer's outcome, not ours |
//! | [`WriteReconciliation::ObservedOther`] | Bytes differ from intended; base unknown (unguarded write) | Cannot tell "never landed" from "landed then overwritten" | Unproven |
//! | [`WriteReconciliation::RereadFailed`] | No observation: the re-read itself failed | Still uncertain — the original [`StoreError::UncertainCommit`] stands as the diagnostic | Unproven |
//!
//! Consumers MUST NOT retry blind after
//! `ObservedInterveningWrite` / `ObservedOther` (a blind unguarded
//! retry would clobber the intervening bytes; there is no
//! compensating write that "undoes" a foreign writer), and MUST
//! NOT treat `ObservedIntended` as a durable confirmation: it
//! licenses adopting the observed revision as the content-equal
//! state, with durability still unproven. CAS is preserved
//! throughout: the only sanctioned retry is a fresh guarded write
//! whose expected revision the caller re-derives from a new read,
//! so an intervening writer still wins at the atomic guard.
//!
//! ## Session access outcomes (TASK-439)
//!
//! Every [`CompositionRoot`] session accessor is a single
//! `try_lock` attempt — no spin, no blocking wait. The explicit
//! `try_with_session*` forms return [`SessionAccess`], naming
//! Present / Absent / Contended / Poisoned so the consumer picks
//! the reaction (use it / treat as absent / retry later / fail);
//! the legacy `Option` forms collapse every non-Present outcome to
//! `None` via [`SessionAccess::into_option`] and keep compiling
//! unchanged. This replaces the historic mut path (10000-attempt
//! spin, ~500 µs wasted per contended call on this machine, and on
//! wasm single-threaded strictly useless: a same-thread holder
//! cannot release while this thread spins) and the historic read
//! path (blocking `lock()`: indefinite wait on other holders,
//! deadlock on reentrant access). Safety guarantees are unchanged
//! — the closure still runs only under the exclusive lock — only
//! the wait is gone; callers that need the old "wait for the
//! holder" liveness retry on `Contended` explicitly.

use crate::importer::{
    ImporterDescriptor, ImporterError, ImporterHandle, ImporterInput, ParseOutput,
};
use crate::session_port::{
    AssetSessionPort, EditorSessionPort, LogicSessionPort, RuntimeSessionPort, SceneSessionPort,
};
use serde::{Deserialize, Serialize};

pub mod conformance;
use std::pin::Pin;
use std::sync::{Arc, Mutex, TryLockError};

/// A single entry in the project store (file + metadata).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoreEntry {
    /// The file path.
    pub path: String,
    /// File size in bytes.
    pub size: u64,
    /// Last modified timestamp in milliseconds since epoch.
    pub modified_ms: u64,
}

/// Errors that can occur when operating on the project store.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// Entry not found.
    #[error("entry not found: {0}")]
    NotFound(String),
    /// IO error.
    #[error("io error: {0}")]
    Io(String),
    /// Atomic write failed and was rolled back.
    ///
    /// Returned when an `atomic: true` write cannot complete the
    /// shadow→commit sequence. The original file contents are preserved;
    /// any `<path>.tmp` shadow file has been (or will be) cleaned up on
    /// the next hydrate. The inner `String` carries the bridge-level
    /// reason (e.g. quota exceeded, permission denied).
    #[error("atomic write failed and was rolled back: {0}")]
    AtomicRollback(String),
    /// The commit step may already have landed, but a later step
    /// failed, so the adapter cannot promise durability (TASK-426):
    /// on the filesystem store the rename has been applied and only
    /// the post-rename parent-directory sync failed — the new bytes
    /// ARE the stored bytes, visible to every reader, but a power
    /// loss could still revert them; on OPFS flush the commit landed
    /// and only shadow cleanup failed. Unlike
    /// [`StoreError::AtomicRollback`] (guaranteed no change), the
    /// caller must re-read the stored revision — see
    /// [`reconcile_uncertain_write`] — before retrying or clearing
    /// dirty state. Retrying a guarded save blindly collides with
    /// the revision this very write landed. The re-read observes
    /// current content only (TASK-440): it proves neither that
    /// this commit landed (a later writer may have stored the
    /// same bytes, or overwritten ours) nor durability.
    #[error("commit outcome uncertain (may have landed): {0}")]
    UncertainCommit(String),
    /// A lock was poisoned by a panicked thread.
    #[error("lock poisoned")]
    LockPoisoned,
}

/// Outcome of [`ProjectStore::create_new`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateOutcome {
    /// The entry did not exist and was created with the given bytes.
    Created,
    /// The entry already existed; nothing was written.
    AlreadyExists,
}

/// Outcome of [`ProjectStore::replace_if_revision`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplaceOutcome {
    /// The bytes were committed.
    Written,
    /// The stored revision had moved on from the expected one (or the
    /// entry is absent while a revision was expected); nothing was
    /// written and the stored bytes are untouched.
    RevisionConflict {
        /// Revision of the currently stored bytes, or `None` when the
        /// entry does not exist.
        actual: Option<String>,
    },
}

/// Durability verdict attached to a reconciliation observation
/// (TASK-440). Kept distinct from the observed content so a
/// re-read can never silently upgrade visibility into a
/// durability promise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitDurability {
    /// The commit is confirmed durable. Only a clean `Ok` commit
    /// (see the module-level CAS/durability table) carries this;
    /// [`reconcile_uncertain_write`] NEVER returns it, because a
    /// re-read proves visibility at one instant, nothing more.
    Durable,
    /// Durability is unproven: the trailing step that failed
    /// (parent-directory sync, shadow cleanup/flush) is exactly
    /// what would have proven it, and it did not succeed.
    Unproven,
}

/// The base a guarded write was attempted against, passed to
/// [`reconcile_uncertain_write`] so an observed mismatch can be
/// classified precisely (TASK-440) instead of guessing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReconcileBase<'a> {
    /// The write was CAS-guarded: `Some(revision)` is the expected
    /// stored revision the guard checked, `None` means the guard
    /// expected the entry to be absent (`create_new`).
    Guarded(Option<&'a str>),
    /// The write was unguarded (`replace_if_revision(.., None, ..)`
    /// or a plain `write`): the caller does not know a base
    /// revision, so a mismatch cannot be classified as
    /// unchanged-vs-intervening and degrades to
    /// [`WriteReconciliation::ObservedOther`].
    Unguarded,
}

/// What a re-read reveals after a [`StoreError::UncertainCommit`]
/// (TASK-426; precise observation semantics TASK-440): the
/// content observed *right now*, classified against the intended
/// bytes and the guarded base. No variant claims that our commit
/// landed — causality is unattributable from content alone when
/// a later writer can store identical bytes in the window between
/// the uncertain failure and the re-read — and no variant claims
/// durability (see [`CommitDurability`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteReconciliation {
    /// Observed bytes are exactly the intended bytes. The stored
    /// content equals what we meant to store, so the caller may
    /// adopt `revision` as the content-equal state — but
    /// causality is unattributable (our commit landed, or a later
    /// writer stored identical bytes) and durability is
    /// [`CommitDurability::Unproven`]: this is NOT a durable
    /// confirmation and must not be reported as one.
    ObservedIntended {
        /// Revision of the observed bytes (== revision of the
        /// intended bytes).
        revision: String,
        /// Always [`CommitDurability::Unproven`] from
        /// reconciliation; carried explicitly so consumers branch
        /// on it instead of assuming.
        durability: CommitDurability,
    },
    /// Observed bytes differ from the intended bytes but still
    /// equal the guarded base (or the entry is still absent):
    /// our commit did not land and no intervening write is
    /// content-visible. Retrying under the *same* CAS guard is
    /// safe — the guard is re-checked atomically, so a writer
    /// intervening after this observation still conflicts.
    ObservedBaseUnchanged {
        /// Revision of the currently stored bytes (== the guarded
        /// base), or `None` when the entry is absent.
        actual: Option<String>,
    },
    /// Observed bytes differ from both the intended bytes and
    /// the guarded base: an intervening write is stored. Ours may
    /// have landed and been overwritten, or never landed — either
    /// way the stored bytes are not ours to retry over. Do NOT
    /// retry blind and do NOT compensate (no overwrite, no
    /// delete): surface a revision conflict naming `actual` and
    /// let the caller re-read/rebase above the CAS guard.
    ObservedInterveningWrite {
        /// Revision of the currently stored bytes, or `None` when
        /// the entry is absent (deleted since the base).
        actual: Option<String>,
    },
    /// Observed bytes differ from the intended bytes, but the
    /// write was unguarded so no base is known: "never landed"
    /// and "landed then overwritten" are indistinguishable. Do
    /// NOT retry blind; re-read and re-decide.
    ObservedOther {
        /// Revision of the currently stored bytes, or `None` when
        /// the entry does not exist.
        actual: Option<String>,
    },
    /// The re-read itself failed: there is no observation at all.
    /// The original [`StoreError::UncertainCommit`] remains the
    /// diagnostic; this variant only explains why reconciliation
    /// could not narrow it. Never a false
    /// [`WriteReconciliation::ObservedIntended`].
    RereadFailed {
        /// Diagnostic of the failed re-read (the [`StoreError`]
        /// display text).
        error: String,
    },
}

/// Outcome of an explicit session access (TASK-439): a single
/// `try_lock` attempt whose result names exactly why the closure
/// did or did not run, so the consumer can pick the right reaction
/// instead of guessing from a bare `None`:
///
/// | Outcome | Meaning | Consumer action |
/// |---|---|---|
/// | [`SessionAccess::Present`] | Lock acquired; the closure ran under the lock | Use the value |
/// | [`SessionAccess::Absent`] | No session is wired in the root (or no root is installed) | Treat as absent: no-op / default |
/// | [`SessionAccess::Contended`] | Another holder has the lock right now (including this same thread, reentrantly) | Retry later or skip this frame; never block waiting here |
/// | [`SessionAccess::Poisoned`] | A previous holder panicked while holding the lock (same meaning as [`StoreError::LockPoisoned`]); the state may be torn | Fail: do not retry blind and do not treat as absent |
///
/// Neither the explicit `try_with_session*` accessors nor the legacy
/// `Option` ones spin or block: exactly one `try_lock` attempt per
/// call. The historic mut path spun 10000 `try_lock` attempts before
/// giving up — pure waste when the holder is this same thread stack
/// (wasm single-threaded: the holder cannot release while this
/// thread spins) and a timing-dependent coin flip otherwise — and
/// the historic read path used a blocking `lock()` that waited
/// indefinitely for other holders and deadlocked on reentrant
/// access. Both collapsed Absent/Contended/Poisoned into `None`
/// (the read path never produced Contended at all: it blocked).
/// Measured on this machine (debug build): contended mut cost
/// ~500 µs of spin before `None` vs one sub-µs attempt now;
/// uncontended cost stays ~0.1 µs per call on both paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionAccess<R> {
    /// The lock was acquired and the closure ran; carries its result.
    Present(R),
    /// No session is wired (or no composition root is installed).
    Absent,
    /// The lock is currently held by another holder (or by this
    /// thread, reentrantly). Retry later; do not block here.
    Contended,
    /// A previous holder panicked while holding the lock; the
    /// session state may be inconsistent. Fail, do not retry blind.
    Poisoned,
}

impl<R> SessionAccess<R> {
    /// Legacy collapse (TASK-439): `Present` becomes `Some`, every
    /// other outcome becomes `None`. This is the mapping the
    /// historic `Option`-returning accessors used (without telling
    /// the caller which case actually happened); prefer matching
    /// the enum explicitly when the distinction matters.
    pub fn into_option(self) -> Option<R> {
        match self {
            SessionAccess::Present(value) => Some(value),
            SessionAccess::Absent | SessionAccess::Contended | SessionAccess::Poisoned => None,
        }
    }
}

/// Reconcile an uncertain commit by re-reading the stored state
/// (TASK-426; precise semantics TASK-440): classify the content
/// observed *now* against `intended_bytes` and the guarded
/// `base` the write was attempted against. This is the ONLY
/// sanctioned response to [`StoreError::UncertainCommit`] before
/// a retry — never retry guarded blind (the retry's expected
/// revision has already moved if the commit landed) and never
/// clear dirty state without it.
///
/// The result is an observation, not a causal verdict: matching
/// bytes prove the stored content equals the intended content,
/// not that this commit landed (a later writer may have stored
/// identical bytes in the window) and never durability. The
/// function is total: a failed re-read reports
/// [`WriteReconciliation::RereadFailed`] (the caller keeps the
/// original uncertain error as the diagnostic and leaves dirty
/// state untouched) instead of propagating an error the caller
/// could mistake for the write's own outcome. Absence is an
/// observation (`actual: None`), classified against the base
/// like any other content.
pub fn reconcile_uncertain_write(
    store: &dyn ProjectStore,
    path: &str,
    intended_bytes: &[u8],
    base: ReconcileBase<'_>,
) -> WriteReconciliation {
    let observed: Result<Option<Vec<u8>>, StoreError> = match store.read(path) {
        Ok(current) => Ok(Some(current)),
        Err(StoreError::NotFound(_)) => Ok(None),
        Err(error) => Err(error),
    };
    let current = match observed {
        Ok(current) => current,
        Err(error) => {
            return WriteReconciliation::RereadFailed {
                error: error.to_string(),
            };
        }
    };
    if let Some(current) = &current
        && current.as_slice() == intended_bytes
    {
        return WriteReconciliation::ObservedIntended {
            revision: crate::revision::revision_of_bytes(current),
            durability: CommitDurability::Unproven,
        };
    }
    let actual = current
        .as_ref()
        .map(|bytes| crate::revision::revision_of_bytes(bytes));
    match base {
        ReconcileBase::Guarded(expected) => {
            if actual.as_deref() == expected {
                WriteReconciliation::ObservedBaseUnchanged { actual }
            } else {
                WriteReconciliation::ObservedInterveningWrite { actual }
            }
        }
        ReconcileBase::Unguarded => WriteReconciliation::ObservedOther { actual },
    }
}

/// ProjectStore — the file-system abstraction for the editor application.
///
/// In v1 this is SYNCHRONOUS per ADR-0048. Async migration deferred to v0.88.
pub trait ProjectStore: Send + Sync {
    /// List all entries under the given prefix.
    fn list(&self, prefix: &str) -> Result<Vec<StoreEntry>, StoreError>;

    /// Read the full contents of a file.
    fn read(&self, path: &str) -> Result<Vec<u8>, StoreError>;

    /// Write contents to a file.
    ///
    /// # Atomic semantics
    ///
    /// If `atomic` is true, the write MUST be all-or-nothing at the file
    /// level: the target file ends up with either the previous contents
    /// (rolled back) or the new contents (committed), never a partial mix.
    ///
    /// ## Implementation pattern (v1)
    ///
    /// OPFS main-thread exposes neither `rename` nor `fsync`, so atomicity
    /// is realised via a **shadow-file + commit-on-close** dance:
    ///
    /// 1. Write `bytes` to `<path>.tmp` via `createWritable() + close()`.
    /// 2. Write `bytes` to `<path>` via `createWritable() + close()` —
    ///    the OPFS `close()` is the commit point and is atomic per the
    ///    W3C File System spec.
    /// 3. Delete `<path>.tmp`.
    ///
    /// On failure between steps 1 and 2, the bridge returns
    /// [`StoreError::AtomicRollback`] and cleans up `<path>.tmp`; the
    /// original `<path>` contents are untouched (rollback natural to OPFS,
    /// since the final close never happened).
    ///
    /// On hydrate (startup), any orphan `<path>.tmp` files left by a crash
    /// mid-step-1 are deleted before the in-memory mirror is populated.
    ///
    /// ## Scope of atomicity
    ///
    /// Atomicity is **per file**, not multi-file. A flush that contains
    /// multiple atomic writes can still leave the project in a mixed state
    /// if the process crashes between bridge calls. This is a documented
    /// v1 limitation; multi-file atomicity requires a write-ahead log and
    /// is tracked as a post-v1 hardening item.
    ///
    /// # Durability
    ///
    /// With `atomic = true`, an `Ok` return is durable (TASK-417):
    /// the commit survives process death, OS crash and power loss
    /// (assuming the storage honors sync/flush), ending as either
    /// the complete previous contents or the complete new contents
    /// — never a torn mix. Native stores sync the shadow file before
    /// the rename and the parent directory after it; OPFS relies on
    /// the commit-on-close plus [`flush`](ProjectStore::flush). This
    /// is the promise a successful save makes — callers (UI, CLI,
    /// MCP) clear their dirty state on `Ok`. The sync cost is paid
    /// only on these explicit writes, never per frame. In-memory
    /// stores are the obvious exception: nothing survives the
    /// process.
    ///
    /// # Non-atomic writes (`atomic = false`)
    ///
    /// Best-effort overwrite, no rollback and no durability promise.
    /// Used for transient caches, derived state, or any case where
    /// partial corruption is acceptable.
    fn write(&self, path: &str, bytes: &[u8], atomic: bool) -> Result<(), StoreError>;

    /// Delete a file.
    fn delete(&self, path: &str) -> Result<(), StoreError>;

    /// Check if a file exists.
    fn exists(&self, path: &str) -> Result<bool, StoreError>;

    /// Create `path` with `bytes` only if it does not exist yet
    /// (TASK-416): exactly one of several creators wins, losers get
    /// [`CreateOutcome::AlreadyExists`] and nothing is overwritten.
    ///
    /// The default implementation is check-then-write over
    /// [`exists`](ProjectStore::exists) + [`write`](ProjectStore::write):
    /// correct ONLY where the two calls cannot interleave (sequential
    /// single-threaded use). Stores facing threads or processes MUST
    /// override this to hold their lock across the check and the
    /// commit. All shipped adapters do (TASK-422): the filesystem
    /// store (project `flock`, inter-process + inter-thread), both
    /// in-memory stores (`RwLock` held across check+insert, threads
    /// sharing one instance), and `OpfsProjectStore` (core `Mutex`
    /// held across check+enqueue, one instance/context only — never
    /// cross-tab), whose `Ok` means mirror-committed and durable
    /// only after [`flush`](ProjectStore::flush).
    fn create_new(&self, path: &str, bytes: &[u8]) -> Result<CreateOutcome, StoreError> {
        if self.exists(path)? {
            return Ok(CreateOutcome::AlreadyExists);
        }
        self.write(path, bytes, true)?;
        Ok(CreateOutcome::Created)
    }

    /// Replace `path` with `bytes` only if its current content
    /// revision equals `expected` (`None` = unconditional,
    /// TASK-416): a stale writer gets
    /// [`ReplaceOutcome::RevisionConflict`] naming the current
    /// revision and the stored bytes stay untouched. The revision
    /// is the single byte rule ([`crate::revision::revision_of_bytes`]).
    ///
    /// Same override contract as [`create_new`](ProjectStore::create_new):
    /// the default is read-check-write over the synchronous port,
    /// sequentially correct only; every shipped adapter overrides to
    /// keep the check and the commit under one lock, within the
    /// scope declared in the module-level CAS table (TASK-422).
    fn replace_if_revision(
        &self,
        path: &str,
        expected: Option<&str>,
        bytes: &[u8],
    ) -> Result<ReplaceOutcome, StoreError> {
        if let Some(expected) = expected {
            let actual = match self.read(path) {
                Ok(current) => Some(crate::revision::revision_of_bytes(&current)),
                Err(StoreError::NotFound(_)) => None,
                Err(error) => return Err(error),
            };
            if actual.as_deref() != Some(expected) {
                return Ok(ReplaceOutcome::RevisionConflict { actual });
            }
        }
        self.write(path, bytes, true)?;
        Ok(ReplaceOutcome::Written)
    }

    /// Flush all pending operations (e.g., durable writes to OPFS).
    /// Stores whose atomic writes already sync before returning `Ok`
    /// (the native filesystem store, TASK-417) have nothing pending
    /// here; `flush` never upgrades a non-atomic write to durable.
    fn flush(&self) -> Pin<Box<dyn Future<Output = Result<(), StoreError>> + '_>>;
}

// ─────────────────────────────────────────────────────────────────────────────
// Composition root (TASK-278)
// ─────────────────────────────────────────────────────────────────────────────

/// The explicit composition root for every cross-crate port: one holder
/// carrying an `Arc` per registry/service, built once by the platform
/// composition root (WASM `init_project_store`, native test/embedder
/// setup) and passed by constructor to the services that consume them.
///
/// Each field is `Option` so partial roots are representable (a native
/// test may wire only the importer registry); consumers fail closed on
/// a missing entry exactly as they did on an unregistered cell. Cloning
/// is cheap (eight `Arc` clones) and shares the same underlying
/// services — two roots built from the same `Arc`s are equivalent,
/// which the old per-cell globals could not express.
#[derive(Clone, Default)]
pub struct CompositionRoot {
    /// The project store (OPFS on WASM, in-memory/fake in tests).
    project_store: Option<Arc<dyn ProjectStore>>,
    /// The live editor session behind its port trait.
    editor_session: Option<Arc<Mutex<dyn EditorSessionPort>>>,
    /// The shared semantic rigging service.
    rig_service: Option<Arc<dyn RigServicePort>>,
    /// The shared semantic selection service.
    selection_service: Option<Arc<dyn SelectionServicePort>>,
    /// The shared transactional ChangeSet service.
    change_set_service: Option<Arc<dyn ChangeSetServicePort>>,
    /// The extension registry (ADR-0040 permission manifests).
    extension_registry: Option<Arc<Mutex<dyn ExtensionRegistryPort>>>,
    /// The importer registry (ADR-0040 step 3 / ADR-0041).
    importer_registry: Option<Arc<Mutex<dyn ImporterRegistryPort>>>,
    /// The user-defined component-schema registry (H2.2).
    user_schema_registry: Option<Arc<Mutex<dyn UserSchemaRegistryPort>>>,
}

impl CompositionRoot {
    /// An empty root: every port absent. Consumers fail closed.
    pub fn new() -> Self {
        Self::default()
    }

    /// Wire the project store (consuming builder).
    pub fn with_project_store(mut self, store: Arc<dyn ProjectStore>) -> Self {
        self.project_store = Some(store);
        self
    }

    /// Wire the editor session (consuming builder).
    pub fn with_editor_session(
        mut self,
        session: Arc<Mutex<dyn EditorSessionPort>>,
    ) -> Self {
        self.editor_session = Some(session);
        self
    }

    /// Wire the rig service (consuming builder).
    pub fn with_rig_service(mut self, service: Arc<dyn RigServicePort>) -> Self {
        self.rig_service = Some(service);
        self
    }

    /// Wire the selection service (consuming builder).
    pub fn with_selection_service(mut self, service: Arc<dyn SelectionServicePort>) -> Self {
        self.selection_service = Some(service);
        self
    }

    /// Wire the ChangeSet service (consuming builder).
    pub fn with_change_set_service(mut self, service: Arc<dyn ChangeSetServicePort>) -> Self {
        self.change_set_service = Some(service);
        self
    }

    /// Wire the extension registry (consuming builder).
    pub fn with_extension_registry(
        mut self,
        registry: Arc<Mutex<dyn ExtensionRegistryPort>>,
    ) -> Self {
        self.extension_registry = Some(registry);
        self
    }

    /// Wire the importer registry (consuming builder).
    pub fn with_importer_registry(
        mut self,
        registry: Arc<Mutex<dyn ImporterRegistryPort>>,
    ) -> Self {
        self.importer_registry = Some(registry);
        self
    }

    /// Wire the user-schema registry (consuming builder).
    pub fn with_user_schema_registry(
        mut self,
        registry: Arc<Mutex<dyn UserSchemaRegistryPort>>,
    ) -> Self {
        self.user_schema_registry = Some(registry);
        self
    }

    /// The wired project store, if any.
    pub fn project_store(&self) -> Option<Arc<dyn ProjectStore>> {
        self.project_store.clone()
    }

    /// The wired editor session, if any.
    pub fn editor_session(&self) -> Option<Arc<Mutex<dyn EditorSessionPort>>> {
        self.editor_session.clone()
    }

    /// The wired rig service, if any.
    pub fn rig_service(&self) -> Option<Arc<dyn RigServicePort>> {
        self.rig_service.clone()
    }

    /// The wired selection service, if any.
    pub fn selection_service(&self) -> Option<Arc<dyn SelectionServicePort>> {
        self.selection_service.clone()
    }

    /// The wired ChangeSet service, if any.
    pub fn change_set_service(&self) -> Option<Arc<dyn ChangeSetServicePort>> {
        self.change_set_service.clone()
    }

    /// The wired extension registry, if any.
    pub fn extension_registry(&self) -> Option<Arc<Mutex<dyn ExtensionRegistryPort>>> {
        self.extension_registry.clone()
    }

    /// The wired importer registry, if any.
    pub fn importer_registry(&self) -> Option<Arc<Mutex<dyn ImporterRegistryPort>>> {
        self.importer_registry.clone()
    }

    /// The wired user-schema registry, if any.
    pub fn user_schema_registry(&self) -> Option<Arc<Mutex<dyn UserSchemaRegistryPort>>> {
        self.user_schema_registry.clone()
    }

    /// Run a closure with mutable access to this root's editor session.
    ///
    /// Returns [`SessionAccess::Present`] when the closure ran;
    /// otherwise names why not ([`SessionAccess::Absent`] /
    /// [`SessionAccess::Contended`] / [`SessionAccess::Poisoned`],
    /// TASK-439). Exactly one `try_lock` attempt: never spins, never
    /// blocks — including on reentrant access from inside a closure
    /// that already holds the session lock, which reports
    /// `Contended` instead of deadlocking. The lock is released as
    /// soon as the closure returns; callers MUST drop any reference
    /// returned by the closure before calling another function that
    /// takes the session lock.
    pub fn try_with_session_mut<R, F: FnOnce(&mut dyn EditorSessionPort) -> R>(
        &self,
        f: F,
    ) -> SessionAccess<R> {
        self.try_session_access_mut(f)
    }

    /// Read-only counterpart to [`Self::try_with_session_mut`]:
    /// one `try_lock` attempt, [`SessionAccess::Contended`] while
    /// any holder (writer or this thread, reentrantly) has the lock.
    /// Unlike the historic blocking read, this never waits
    /// indefinitely and never deadlocks on reentrant access.
    pub fn try_with_session<R, F: FnOnce(&dyn EditorSessionPort) -> R>(
        &self,
        f: F,
    ) -> SessionAccess<R> {
        self.try_session_access_mut(|s| f(s))
    }

    /// Shared single-attempt locking core for every session accessor
    /// (TASK-282 sub-ports, TASK-439 outcomes): one `try_lock`, no
    /// spin loop, no blocking wait. `WouldBlock` (held by another
    /// thread, or by this thread reentrantly — `std` mutexes are
    /// not reentrant) maps to [`SessionAccess::Contended`]; a holder
    /// that panicked maps to [`SessionAccess::Poisoned`].
    fn try_session_access_mut<R, F: FnOnce(&mut dyn EditorSessionPort) -> R>(
        &self,
        f: F,
    ) -> SessionAccess<R> {
        let Some(arc) = self.editor_session.as_ref() else {
            return SessionAccess::Absent;
        };
        match arc.try_lock() {
            Ok(mut guard) => SessionAccess::Present(f(&mut *guard)),
            Err(TryLockError::WouldBlock) => SessionAccess::Contended,
            Err(TryLockError::Poisoned(_)) => SessionAccess::Poisoned,
        }
    }

    /// Legacy `Option` accessor: mutable access to this root's
    /// editor session, `Some` only when the closure ran.
    ///
    /// `None` conflates absent, contended and poisoned (see
    /// [`SessionAccess::into_option`]); prefer
    /// [`Self::try_with_session_mut`] when the caller must tell
    /// "retry" from "treat as absent" from "fail". Since TASK-439
    /// this is a single `try_lock` attempt — the historic
    /// 10000-attempt spin is gone, so a contended native call that
    /// the spin occasionally rescued now reports `None` at once
    /// (on wasm the spin could never succeed: a same-thread holder
    /// cannot release while this thread spins). Never blocks.
    /// Locks are released as soon as the closure returns; callers
    /// MUST drop any reference returned by the closure before
    /// calling another function that takes the session lock.
    pub fn with_session_mut<R, F: FnOnce(&mut dyn EditorSessionPort) -> R>(
        &self,
        f: F,
    ) -> Option<R> {
        self.try_with_session_mut(f).into_option()
    }

    /// Read-only counterpart to [`Self::with_session_mut`].
    ///
    /// Since TASK-439 this is also a single non-blocking `try_lock`
    /// attempt (the historic blocking `lock()` waited indefinitely
    /// for other holders and deadlocked on reentrant access from
    /// inside a session closure): under contention it returns
    /// `None` immediately instead of waiting for the holder to
    /// release. `None` conflates absent, contended and poisoned;
    /// prefer [`Self::try_with_session`] when the distinction
    /// matters.
    pub fn with_session<R, F: FnOnce(&dyn EditorSessionPort) -> R>(&self, f: F) -> Option<R> {
        self.try_with_session(f).into_option()
    }

    // ─── Per-sub-state session access (TASK-282, TASK-439) ───────────────
    //
    // Domain-scoped counterparts: the closure receives only the one
    // sub-port it needs (`&mut dyn SceneSessionPort`, …), never the whole
    // composite session. Locking semantics match `try_with_session_mut` /
    // `try_with_session` exactly (single `try_lock`, TASK-439 outcomes);
    // the `Option`-returning legacy forms collapse non-Present to `None`.

    /// Mutable access to only the scene sub-state, naming the outcome.
    pub fn try_with_scene_mut<R, F: FnOnce(&mut dyn SceneSessionPort) -> R>(
        &self,
        f: F,
    ) -> SessionAccess<R> {
        self.try_session_access_mut(|s| f(s))
    }

    /// Read-only access to only the scene sub-state, naming the outcome.
    pub fn try_with_scene<R, F: FnOnce(&dyn SceneSessionPort) -> R>(
        &self,
        f: F,
    ) -> SessionAccess<R> {
        self.try_with_session(|s| f(s))
    }

    /// Mutable access to only the scene sub-state of this root's session.
    pub fn with_scene_mut<R, F: FnOnce(&mut dyn SceneSessionPort) -> R>(&self, f: F) -> Option<R> {
        self.try_with_scene_mut(f).into_option()
    }

    /// Read-only access to only the scene sub-state.
    pub fn with_scene<R, F: FnOnce(&dyn SceneSessionPort) -> R>(&self, f: F) -> Option<R> {
        self.try_with_scene(f).into_option()
    }

    /// Mutable access to only the asset sub-state, naming the outcome.
    pub fn try_with_asset_mut<R, F: FnOnce(&mut dyn AssetSessionPort) -> R>(
        &self,
        f: F,
    ) -> SessionAccess<R> {
        self.try_session_access_mut(|s| f(s))
    }

    /// Read-only access to only the asset sub-state, naming the outcome.
    pub fn try_with_asset<R, F: FnOnce(&dyn AssetSessionPort) -> R>(
        &self,
        f: F,
    ) -> SessionAccess<R> {
        self.try_with_session(|s| f(s))
    }

    /// Mutable access to only the asset sub-state of this root's session.
    pub fn with_asset_mut<R, F: FnOnce(&mut dyn AssetSessionPort) -> R>(&self, f: F) -> Option<R> {
        self.try_with_asset_mut(f).into_option()
    }

    /// Read-only access to only the asset sub-state.
    pub fn with_asset<R, F: FnOnce(&dyn AssetSessionPort) -> R>(&self, f: F) -> Option<R> {
        self.try_with_asset(f).into_option()
    }

    /// Mutable access to only the logic sub-state, naming the outcome.
    pub fn try_with_logic_mut<R, F: FnOnce(&mut dyn LogicSessionPort) -> R>(
        &self,
        f: F,
    ) -> SessionAccess<R> {
        self.try_session_access_mut(|s| f(s))
    }

    /// Read-only access to only the logic sub-state, naming the outcome.
    pub fn try_with_logic<R, F: FnOnce(&dyn LogicSessionPort) -> R>(
        &self,
        f: F,
    ) -> SessionAccess<R> {
        self.try_with_session(|s| f(s))
    }

    /// Mutable access to only the logic sub-state of this root's session.
    pub fn with_logic_mut<R, F: FnOnce(&mut dyn LogicSessionPort) -> R>(&self, f: F) -> Option<R> {
        self.try_with_logic_mut(f).into_option()
    }

    /// Read-only access to only the logic sub-state.
    pub fn with_logic<R, F: FnOnce(&dyn LogicSessionPort) -> R>(&self, f: F) -> Option<R> {
        self.try_with_logic(f).into_option()
    }

    /// Mutable access to only the runtime sub-state, naming the outcome.
    pub fn try_with_runtime_mut<R, F: FnOnce(&mut dyn RuntimeSessionPort) -> R>(
        &self,
        f: F,
    ) -> SessionAccess<R> {
        self.try_session_access_mut(|s| f(s))
    }

    /// Read-only access to only the runtime sub-state, naming the outcome.
    pub fn try_with_runtime<R, F: FnOnce(&dyn RuntimeSessionPort) -> R>(
        &self,
        f: F,
    ) -> SessionAccess<R> {
        self.try_with_session(|s| f(s))
    }

    /// Mutable access to only the runtime sub-state of this root's session.
    pub fn with_runtime_mut<R, F: FnOnce(&mut dyn RuntimeSessionPort) -> R>(
        &self,
        f: F,
    ) -> Option<R> {
        self.try_with_runtime_mut(f).into_option()
    }

    /// Read-only access to only the runtime sub-state.
    pub fn with_runtime<R, F: FnOnce(&dyn RuntimeSessionPort) -> R>(&self, f: F) -> Option<R> {
        self.try_with_runtime(f).into_option()
    }
}

thread_local! {
    /// The single border container (TASK-278): holds the installed
    /// [`CompositionRoot`] for seams that cannot receive it by
    /// constructor (Bevy systems, wasm-bindgen exports). Installed
    /// exactly once by the WASM composition root; production model /
    /// application paths never read it.
    static COMPOSITION_ROOT: std::cell::RefCell<Option<CompositionRoot>> =
        const { std::cell::RefCell::new(None) };
}

/// Install the composition root into the border container (WASM
/// startup only). Re-installing replaces the previous root wholesale
/// (last-write-wins, as the old per-cell registrations behaved).
pub fn install_composition_root(root: CompositionRoot) {
    COMPOSITION_ROOT.with(|cell| {
        *cell.borrow_mut() = Some(root);
    });
}

/// Clone of the installed border root, or `None` before installation.
pub fn composition_root() -> Option<CompositionRoot> {
    COMPOSITION_ROOT
        .try_with(|cell| cell.borrow().clone())
        .ok()
        .flatten()
}

/// Run a closure against the installed border root, if any.
pub fn with_composition_root<R, F: FnOnce(&CompositionRoot) -> R>(f: F) -> Option<R> {
    COMPOSITION_ROOT
        .try_with(|cell| cell.borrow().as_ref().map(f))
        .ok()
        .flatten()
}

/// Merge one field into the installed root, creating a partial root
/// when the border has not been composed yet (legacy shim path).
fn update_installed_root(update: impl FnOnce(&mut CompositionRoot)) {
    COMPOSITION_ROOT.with(|cell| {
        let mut guard = cell.borrow_mut();
        update(guard.get_or_insert_with(CompositionRoot::new));
    });
}

/// Register the project store (call once at WASM startup).
///
/// Legacy shim over the border container — prefer building a
/// [`CompositionRoot`] and calling [`install_composition_root`].
/// Takes ownership of the Arc; the store stays alive as long as
/// either the caller keeps its Arc clone alive OR this registration
/// is held.
pub fn register_project_store(store: Arc<dyn ProjectStore>) {
    update_installed_root(|root| root.project_store = Some(store));
}

/// Get a clone of the registered project store, or `None` if not yet registered.
///
/// Legacy shim over the border container — prefer receiving a
/// [`CompositionRoot`] by constructor.
pub fn with_project_store() -> Option<Arc<dyn ProjectStore>> {
    composition_root().and_then(|root| root.project_store())
}

// ─────────────────────────────────────────────────────────────────────────────
// EditorSession registry (v0.90 PR1)
// ─────────────────────────────────────────────────────────────────────────────
//
// Same pattern as `PROJECT_STORE` above. `editor_application::wasm::init_project_store`
// registers the session once at WASM startup; `editor-bevy` (Bevy systems) can
// then read/write the session through the `EditorSessionPort` trait without
// importing `editor-application`. The registry holds `Arc<Mutex<dyn
// EditorSessionPort>>` (trait object) so the concrete session type stays in
// `editor-application`.

/// Register the editor session (call once at WASM startup).
///
/// Legacy shim over the border container — prefer
/// [`CompositionRoot::with_editor_session`] + [`install_composition_root`].
/// Takes ownership of the `Arc<Mutex<dyn EditorSessionPort>>`. The session stays
/// alive as long as either the caller keeps its `Arc` clone alive OR this
/// registration is held.
pub fn register_editor_session(session: Arc<Mutex<dyn EditorSessionPort>>) {
    update_installed_root(|root| root.editor_session = Some(session));
}

/// Run a closure with mutable access to the installed border session,
/// naming the outcome (TASK-439).
///
/// Legacy shim over the border container — prefer
/// [`CompositionRoot::try_with_session_mut`] on an explicitly built
/// root. No installed root (or no session wired in it) reports
/// [`SessionAccess::Absent`]. Single `try_lock` attempt: never
/// spins, never blocks.
pub fn try_with_session_mut<R, F: FnOnce(&mut dyn EditorSessionPort) -> R>(
    f: F,
) -> SessionAccess<R> {
    composition_root()
        .map(|root| root.try_with_session_mut(f))
        .unwrap_or(SessionAccess::Absent)
}

/// Read-only counterpart to [`try_with_session_mut`]: single
/// `try_lock` attempt, `Contended` while the lock is held by anyone
/// (including this thread, reentrantly).
pub fn try_with_session<R, F: FnOnce(&dyn EditorSessionPort) -> R>(f: F) -> SessionAccess<R> {
    composition_root()
        .map(|root| root.try_with_session(f))
        .unwrap_or(SessionAccess::Absent)
}

/// Run a closure with mutable access to the installed border session.
///
/// Legacy shim over the border container — prefer
/// [`CompositionRoot::with_session_mut`] on an explicitly built root.
/// Returns `None` if no session is installed, if the lock is
/// contended, or if it is poisoned (TASK-439; use
/// [`try_with_session_mut`] to tell those apart). Callers should
/// treat `None` as a no-op and continue. Locks are released as soon
/// as the closure returns; never spins, never blocks.
pub fn with_session_mut<R, F: FnOnce(&mut dyn EditorSessionPort) -> R>(f: F) -> Option<R> {
    composition_root().and_then(|root| root.with_session_mut(f))
}

/// Read-only counterpart to [`with_session_mut`].
///
/// Since TASK-439 this is a single non-blocking `try_lock` attempt
/// (the historic blocking `lock()` could wait indefinitely or
/// deadlock reentrantly): under contention it returns `None` at
/// once. Prefer [`try_with_session`] when the caller must tell
/// absent from contended from poisoned.
pub fn with_session<R, F: FnOnce(&dyn EditorSessionPort) -> R>(f: F) -> Option<R> {
    composition_root().and_then(|root| root.with_session(f))
}

// ─────────────────────────────────────────────────────────────────────────────
// Rig service (TASK-236 — R03)
// ─────────────────────────────────────────────────────────────────────────────
//
// Same pattern as the registries above: the concrete service
// (`editor_application::RigService`) is registered once at WASM
// startup by the composition root; the `editor-bevy` rig bridge
// then drives the identical native/WASM implementation through
// this port without importing `editor-application` (H1.4).

use crate::document::SceneDocument;
use crate::principal::Principal;
use crate::rig_contract::{RigContractError, RigOp, RigOutcome};

/// Port trait for the shared semantic rigging service. The
/// concrete implementation lives in `editor-application`; this
/// trait is the seam the WASM bridge calls. Object-safe: the
/// registry holds `Arc<dyn RigServicePort>`.
pub trait RigServicePort: Send + Sync {
    /// Compute one rig mutation against `doc` without mutating
    /// it: revision guard first ([`RigContractError::RevisionConflict`]
    /// leaves everything untouched), then the pure model edit on
    /// a clone, validated, returned as an undoable outcome.
    ///
    /// `expected_revision`: `None` = unguarded; `Some("")` =
    /// expect no rig state; `Some(rev)` = expect exactly `rev`
    /// (see `rig_contract::current_rig_revision`). Callers thread
    /// the revision *they observed* (TASK-260) — transports must
    /// not re-derive it from `doc` at apply time. `principal` is
    /// the typed author stamped on the produced envelope
    /// (TASK-281; its wire string is [`Principal::to_wire`]).
    fn apply_rig_op(
        &self,
        doc: &SceneDocument,
        principal: &Principal,
        expected_revision: Option<&str>,
        op: &RigOp,
    ) -> Result<RigOutcome, RigContractError>;
}

/// Register the rig service (call once at WASM startup, beside
/// [`register_editor_session`]).
///
/// Legacy shim over the border container — prefer
/// [`CompositionRoot::with_rig_service`] + [`install_composition_root`].
pub fn register_rig_service(service: Arc<dyn RigServicePort>) {
    update_installed_root(|root| root.rig_service = Some(service));
}

/// Get a clone of the registered rig service, or `None` if not
/// yet registered. Legacy shim over the border container.
pub fn with_rig_service() -> Option<Arc<dyn RigServicePort>> {
    composition_root().and_then(|root| root.rig_service())
}

// ─────────────────────────────────────────────────────────────────────────────
// Selection service (TASK-247 — semantic intent/selection)
// ─────────────────────────────────────────────────────────────────────────────
//
// Same seam as the rig service above: the concrete service
// (`editor_application::SelectionService`) is registered once at
// startup; the WASM/GUI bridge then resolves selections through
// this port — the identical pure resolution the native SDK/CLI
// service runs — without importing `editor-application` (H1.4).
// Annotations created through the port live in the service's own
// ephemeral book; the port has no method that writes a document.

use crate::scene_asset_catalog::SceneAssetCatalog;
use crate::semantic_selection::{
    Annotation, NewAnnotation, ResolutionContext, ResolvedRef, Selection, SelectionError,
    SemanticIntent,
};

/// Port trait for semantic intent/selection resolution. The
/// concrete implementation lives in `editor-application`; this
/// trait is the seam the GUI bridge calls. Object-safe: the
/// registry holds `Arc<dyn SelectionServicePort>`.
pub trait SelectionServicePort: Send + Sync {
    /// Resolve a selection against `doc` (all-or-nothing).
    /// A ref whose observed revision no longer matches fails
    /// with [`SelectionError::RevisionConflict`]; nothing is
    /// mutated either way.
    fn resolve_selection(
        &self,
        doc: &SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        selection: &Selection,
    ) -> Result<Vec<ResolvedRef>, SelectionError>;

    /// Resolve an intention's selection (goal validated first).
    fn resolve_intent(
        &self,
        doc: &SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        intent: &SemanticIntent,
    ) -> Result<Vec<ResolvedRef>, SelectionError>;

    /// Create an annotation over an existing selection: the
    /// snapshot must resolve at creation time (a stale snapshot
    /// stores nothing), then the annotation is kept in the
    /// service's ephemeral book. Never writes the document or
    /// the project store.
    fn annotate(
        &self,
        doc: &SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        new_annotation: &NewAnnotation,
    ) -> Result<Annotation, SelectionError>;
}

/// Register the selection service (call once at startup, beside
/// [`register_rig_service`]).
///
/// Legacy shim over the border container — prefer
/// [`CompositionRoot::with_selection_service`] +
/// [`install_composition_root`].
pub fn register_selection_service(service: Arc<dyn SelectionServicePort>) {
    update_installed_root(|root| root.selection_service = Some(service));
}

/// Get a clone of the registered selection service, or `None`
/// if not yet registered. Legacy shim over the border container.
pub fn with_selection_service() -> Option<Arc<dyn SelectionServicePort>> {
    composition_root().and_then(|root| root.selection_service())
}

/// Convenience constructor for a [`ResolutionContext`] from an
/// optional catalog (keeps port implementations one-liners).
pub fn resolution_context(catalog: Option<&SceneAssetCatalog>) -> ResolutionContext<'_> {
    ResolutionContext { catalog }
}

// ─────────────────────────────────────────────────────────────────────────────
// Transactional ChangeSet service (TASK-248 — proposals & preview)
// ─────────────────────────────────────────────────────────────────────────────
//
// Same seam as the selection service above: the concrete implementation
// (`editor_application::ChangeSetService`) owns the permission gates
// (plugin/importer registry checks live in the application layer) and
// delegates the pure proposal contract to
// [`crate::pending_change_set`]. The GUI/WASM bridge previews and
// validates through this port with the Bevy processor as the
// `ApplyCommandFn`, so GUI and SDK run the identical CAS + atomic-apply
// code — no second apply path. The port is stateless over the explicit
// proposal passed in: the GUI's pending book stays the session's
// `pending_change_sets` map (ADR-0039), the native service's own book is
// an embedder convenience layered on the same core functions.

use crate::operation_log::ApplyCommandFn;
use crate::pending_change_set::{
    AppliedChangeSet, ChangeSetHistoryReceipt, ChangeSetPreview, PendingChangeSet,
    PendingChangeSetSummary, ProposalError,
};

/// Port trait for transactional ChangeSet proposals (TASK-248). The
/// concrete implementation lives in `editor-application`; this trait is
/// the seam the GUI bridge calls. Object-safe.
pub trait ChangeSetServicePort: Send + Sync {
    /// Validate a proposal against `doc` (shape, stored base-revision
    /// CAS, selection resolution, typed ops) and return its summary.
    /// Pure: nothing is mutated or stored by the port itself.
    fn propose(
        &self,
        doc: &SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        cs: &PendingChangeSet,
    ) -> Result<PendingChangeSetSummary, ProposalError>;

    /// Preview a proposal on a clone of `doc` (discardable; the original
    /// is never touched), returning the diff and preview revision.
    fn preview_change_set(
        &self,
        doc: &SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        cs: &PendingChangeSet,
        apply: &dyn ApplyCommandFn,
    ) -> Result<ChangeSetPreview, ProposalError>;

    /// Apply a proposal atomically to `doc` (permission gates included):
    /// on any failure — conflict, permission, malformed or failing op —
    /// `doc` is left untouched and nothing is recorded; on success the
    /// applied ops/inverses and diff ride the receipt and the proposal
    /// is recorded in the service's `OperationLog` (TASK-263: the same
    /// recording core the session service and the store-backed apply
    /// use, so no surface loses an applied proposal's history).
    fn apply_change_set(
        &self,
        doc: &mut SceneDocument,
        catalog: Option<&SceneAssetCatalog>,
        cs: &PendingChangeSet,
        apply: &dyn ApplyCommandFn,
    ) -> Result<AppliedChangeSet, ProposalError>;

    /// Undo the last applied proposal as one semantic unit (TASK-264):
    /// every op recorded under the topmost `change_id` reverts in a
    /// single call (entries without a proposal id undo singly). The
    /// group is trialled on clones first — on any failure (a diverging
    /// document, a failing inverse) the error is typed and neither
    /// `doc` nor the recorded history is touched, so foreign edits
    /// and later history survive a refused undo. The receipt exposes
    /// the unit (`change_id`, `op_count`).
    fn undo_change_set(
        &self,
        doc: &mut SceneDocument,
        apply: &dyn ApplyCommandFn,
    ) -> Result<ChangeSetHistoryReceipt, ProposalError>;

    /// Redo the last undone proposal as one semantic unit (TASK-264),
    /// with the same trial-first, all-or-nothing guarantees as
    /// [`Self::undo_change_set`].
    fn redo_change_set(
        &self,
        doc: &mut SceneDocument,
        apply: &dyn ApplyCommandFn,
    ) -> Result<ChangeSetHistoryReceipt, ProposalError>;
}

/// Register the transactional ChangeSet service (call once at startup,
/// beside [`register_selection_service`]).
///
/// Legacy shim over the border container — prefer
/// [`CompositionRoot::with_change_set_service`] +
/// [`install_composition_root`].
pub fn register_change_set_service(service: Arc<dyn ChangeSetServicePort>) {
    update_installed_root(|root| root.change_set_service = Some(service));
}

/// Get a clone of the registered ChangeSet service, or `None` if not yet
/// registered. Legacy shim over the border container.
pub fn with_change_set_service() -> Option<Arc<dyn ChangeSetServicePort>> {
    composition_root().and_then(|root| root.change_set_service())
}

// ─────────────────────────────────────────────────────────────────────────────
// Extension registry (v0.92 — ADR-0040)
// ─────────────────────────────────────────────────────────────────────────────
//
// Mirrors the `PROJECT_STORE` / `EDITOR_SESSION` pattern exactly. The concrete
// `ExtensionRegistry` lives in `editor_application::extension`; this port trait
// and thread_local allow `editor_bevy` (Bevy systems) to check extension
// permissions without importing `editor_application`.

use crate::extension::{ExtensionError, ExtensionHandle, ExtensionManifest, ExtensionSummary};

/// Port trait for the extension registry.
///
/// Object-safe (`dyn ExtensionRegistryPort` is valid) so it can be held behind
/// an `Arc<Mutex<dyn ExtensionRegistryPort>>` on `EditorSession`.
pub trait ExtensionRegistryPort: Send + Sync {
    /// Register an extension manifest.
    ///
    /// Returns `Ok(handle)` on success. Returns `Err(ExtensionError::DuplicateId)`
    /// if the ID is already registered.
    fn register(&mut self, manifest: ExtensionManifest) -> Result<ExtensionHandle, ExtensionError>;

    /// Unregister an extension by ID.
    ///
    /// Returns `Ok(())` on success. Returns `Err(ExtensionError::NotFound)` if
    /// the ID is not registered.
    fn unregister(&mut self, id: &str) -> Result<(), ExtensionError>;

    /// List all registered extensions as lightweight summaries.
    fn list(&self) -> Vec<ExtensionSummary>;

    /// Get a registered extension's full manifest by ID.
    fn get(&self, id: &str) -> Option<ExtensionManifest>;
}

/// Register the extension registry (call once at WASM startup).
///
/// Legacy shim over the border container — prefer
/// [`CompositionRoot::with_extension_registry`] +
/// [`install_composition_root`]. Takes ownership of the
/// `Arc<Mutex<dyn ExtensionRegistryPort>>`.
pub fn register_extension_registry(registry: Arc<Mutex<dyn ExtensionRegistryPort>>) {
    update_installed_root(|root| root.extension_registry = Some(registry));
}

/// Get a clone of the registered extension registry, or `None` if not yet registered.
///
/// Legacy shim over the border container.
pub fn with_extension_registry() -> Option<Arc<Mutex<dyn ExtensionRegistryPort>>> {
    composition_root().and_then(|root| root.extension_registry())
}

// ─────────────────────────────────────────────────────────────────────────────
// Importer registry (v0.93 — ADR-0040 step 3 + ADR-0041)
// ─────────────────────────────────────────────────────────────────────────────
//
// Same pattern as `EXTENSION_REGISTRY`. The concrete `ImporterRegistry` lives in
// `editor_application::importer_registry`; this port trait and thread_local allow
// `editor_bevy` (Bevy systems doing import) and `editor-application` WASM exports
// to interact with the registry without a circular dependency.

use crate::external_source::ExternalSourceKind;

/// Port trait for the importer registry.
///
/// Object-safe (`dyn ImporterRegistryPort` is valid) so it can be held behind
/// an `Arc<Mutex<dyn ImporterRegistryPort>>` on `EditorSession`.
pub trait ImporterRegistryPort: Send + Sync {
    /// Register an importer with its descriptor and concrete implementation.
    ///
    /// Returns `Ok(handle)` on success. Returns `Err(ImporterError::DuplicateId)`
    /// if the ID is already registered.
    fn register(
        &mut self,
        descriptor: ImporterDescriptor,
        importer: std::sync::Arc<dyn crate::importer::Importer>,
    ) -> Result<ImporterHandle, ImporterError>;

    /// Unregister an importer by ID.
    ///
    /// Returns `Ok(())` on success. Returns `Err(ImporterError::NotFound)` if
    /// the ID is not registered.
    fn unregister(&mut self, id: &str) -> Result<(), ImporterError>;

    /// List all registered importers whose kind matches `kind`.
    fn list_by_kind(&self, kind: &ExternalSourceKind) -> Vec<ImporterDescriptor>;

    /// Dispatch parsing to the first registered importer matching `kind`.
    ///
    /// Returns `Err(ImporterError::NoImporterForKind)` if no importer is registered
    /// for the given kind.
    fn dispatch(
        &self,
        kind: &ExternalSourceKind,
        source: ImporterInput<'_>,
    ) -> Result<ParseOutput, ImporterError>;

    /// Get a registered importer by its ID.
    fn get(&self, id: &str) -> Option<std::sync::Arc<dyn crate::importer::Importer>>;

    /// Check whether a given importer ID is registered (any version).
    ///
    /// Used by the transaction kernel's permission gate — it only needs to
    /// verify the importer is known, not that it has an active implementation.
    fn is_registered(&self, id: &str) -> bool;

    /// Attach an importer implementation to an already-registered descriptor.
    ///
    /// Used by the WASM composition root (`editor_wasm::compose_builtin_importers`)
    /// to thread Bevy-backed `Importer` impls into a registry that has
    /// already been seeded with descriptors only (by
    /// `ImporterRegistry::with_builtins` via `EditorSession::with_builtins`).
    /// Idempotent: overwrites any previous implementation under the same id.
    ///
    /// Returns `Err(ImporterError::NotFound)` if no descriptor is registered
    /// for `id`.
    fn attach_importer_for_id(
        &mut self,
        id: &str,
        importer: std::sync::Arc<dyn crate::importer::Importer>,
    ) -> Result<(), ImporterError>;
}

/// Register the importer registry (call once at WASM startup).
///
/// Legacy shim over the border container — prefer
/// [`CompositionRoot::with_importer_registry`] +
/// [`install_composition_root`]. Takes ownership of the
/// `Arc<Mutex<dyn ImporterRegistryPort>>`.
pub fn register_importer_registry(registry: Arc<Mutex<dyn ImporterRegistryPort>>) {
    update_installed_root(|root| root.importer_registry = Some(registry));
}

/// Get a clone of the registered importer registry, or `None` if not yet registered.
///
/// Legacy shim over the border container.
pub fn with_importer_registry() -> Option<Arc<Mutex<dyn ImporterRegistryPort>>> {
    composition_root().and_then(|root| root.importer_registry())
}

// ─────────────────────────────────────────────────────────────────────────────
// Source files cache (H2.2 — collapsed via `EditorSessionPort`)
// ─────────────────────────────────────────────────────────────────────────────
//
// The source-file cache (`SourceFilesCache` in `editor_model::session`)
// already lives on `EditorSession.preview_state.source_files` and is
// exposed to Bevy systems through the `EditorSessionPort` trait's
// `source_files_mut()` method (defined in `editor_model::session_port`).
//
// Bevy systems read/write it via:
//
// ```ignore
// editor_model::ports::with_session_mut(|sess| sess.source_files_mut().cache(...))
// ```
//
// No additional port cell is needed for source files — the
// `EditorSessionPort` already provides the canonical seam. The legacy
// `thread_local! SOURCE_FILE_REGISTRY` in the editor-bevy source_files module
// duplicated the cache and is removed by this H2.2 slice. See
// `docs/architecture/state-ownership-matrix.md` (H2.2 entry for
// `SOURCE_FILE_REGISTRY`).
//
// ─────────────────────────────────────────────────────────────────────────────
// UserSchemaRegistry (H2.2 — collapsed via port cell)
// ─────────────────────────────────────────────────────────────────────────────
//
// The H2.2 plan in `docs/architecture/state-ownership-matrix.md` calls for
// collapsing the `USER_SCHEMAS` `thread_local!` in the editor-bevy schema module
// into a port cell + `EditorSession.user_schemas` field, mirroring the
// `EXTENSION_REGISTRY` / `IMPORTER_REGISTRY` pattern.
//
// The value-type pre-requisite landed in this PR: `ComponentSchema`,
// `FieldType`, `Constraint`, `FieldDef`, `SourceLocation`, `SchemaError`,
// `SchemaKind` and `ApplyBackPolicy` now live canonically in
// `editor_model::schema`, with the production-proven shapes. The legacy
// `editor_model::schema` divergent set (Option-based `SourceLocation`,
// tag-based `FieldType`, `Range`/`Step`/`Pattern`/`Required` constraints,
// `location`/`description` fields on `FieldDef` and `ComponentSchema`)
// has been removed.
//
// The port trait definition follows.

use crate::schema::{ComponentSchema, SchemaError};

/// User-defined component schema registry — H2.2.
///
/// Concrete implementations live in `editor_application::registry::user_schemas`
/// (`UserSchemaRegistry`). The trait lives here so the editor-bevy adapter can
/// call into the registry through the port cell without importing
/// `editor_application` (per H1.4 dependency direction).
///
/// All mutation methods take `&mut self` (matching the
/// `ExtensionRegistryPort` / `ImporterRegistryPort` pattern) so the
/// concrete impl can use a plain `HashMap` and rely on the outer
/// `Arc<Mutex<dyn UserSchemaRegistryPort>>` wrapper for thread safety.
pub trait UserSchemaRegistryPort: Send + Sync {
    /// Register a user-defined schema. Built-in `editor.*` schemas are rejected.
    ///
    /// SceneComponent schemas require a `bound_scene_asset_ref` (Hito 4
    /// Order 7); missing bindings yield `SchemaError::MissingBoundSceneAsset`.
    fn register(&mut self, schema: ComponentSchema) -> Result<(), SchemaError>;

    /// Unregister a user-defined schema. Built-in `editor.*` schemas are rejected.
    ///
    /// Missing schemas are a no-op success.
    fn unregister(&mut self, type_id: &str) -> Result<(), SchemaError>;

    /// Returns true if the type_id is a built-in (starts with `editor.`).
    fn is_builtin(&self, type_id: &str) -> bool;

    /// Snapshot of all schemas (built-ins + user-defined) as owned values.
    ///
    /// Returned as `Vec<ComponentSchema>` (clones) so the caller is free
    /// of lifetime coupling to the registry and Bevy facades can use it
    /// without holding the registry mutex across the call.
    fn combined_view(&self) -> Vec<ComponentSchema>;

    /// Lookup by type_id.
    fn get(&self, type_id: &str) -> Option<ComponentSchema>;
}

/// Register the user-schema registry (call once at WASM startup).
///
/// Legacy shim over the border container — prefer
/// [`CompositionRoot::with_user_schema_registry`] +
/// [`install_composition_root`]. Takes ownership of the
/// `Arc<Mutex<dyn UserSchemaRegistryPort>>`.
pub fn register_user_schema_registry(registry: Arc<Mutex<dyn UserSchemaRegistryPort>>) {
    update_installed_root(|root| root.user_schema_registry = Some(registry));
}

/// Get a clone of the registered user-schema registry, or `None` if not yet registered.
///
/// Legacy shim over the border container.
pub fn with_user_schema_registry() -> Option<Arc<Mutex<dyn UserSchemaRegistryPort>>> {
    composition_root().and_then(|root| root.user_schema_registry())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::causality::CausalityEdge;
    use crate::ids::StableId;
    use crate::logic_activation::LogicActivationEvent;
    use crate::rebuild_cause::RebuildCause;
    use crate::runtime::{ActuatorBus, HotReloadRequest, LinearBus, PlayModeRequest};
    use crate::runtime_delta::RuntimeDelta;
    use crate::session::{
        AssetSessionState, ChangeSetSummary, LogicSessionState, PreviewInspectorState,
        SceneSessionState, SourceFilesCache, WorldSessionState,
    };
    use std::collections::{BTreeMap, VecDeque};

    /// Minimal `ProjectStore` fake distinguished by a marker path.
    struct FakeProjectStore {
        marker: &'static str,
    }

    impl ProjectStore for FakeProjectStore {
        fn list(&self, _prefix: &str) -> Result<Vec<StoreEntry>, StoreError> {
            Ok(vec![StoreEntry {
                path: self.marker.to_owned(),
                size: 0,
                modified_ms: 0,
            }])
        }

        fn read(&self, path: &str) -> Result<Vec<u8>, StoreError> {
            if path == self.marker {
                Ok(self.marker.as_bytes().to_vec())
            } else {
                Err(StoreError::NotFound(path.to_owned()))
            }
        }

        fn write(&self, _path: &str, _bytes: &[u8], _atomic: bool) -> Result<(), StoreError> {
            Ok(())
        }

        fn delete(&self, _path: &str) -> Result<(), StoreError> {
            Ok(())
        }

        fn exists(&self, path: &str) -> Result<bool, StoreError> {
            Ok(path == self.marker)
        }

        fn flush(&self) -> Pin<Box<dyn Future<Output = Result<(), StoreError>> + '_>> {
            Box::pin(async { Ok(()) })
        }
    }

    /// Minimal session fake (TASK-282: four sub-port impls) distinguished
    /// by `active_document_path()` returning its marker. Focus lives in
    /// the per-path map entries; only the focused paths are stored here.
    #[derive(Default)]
    struct FakeSession {
        marker: crate::ids::DocumentPath,
        scene_states: BTreeMap<crate::ids::DocumentPath, SceneSessionState>,
        focused_scene_path: Option<crate::ids::DocumentPath>,
        focused_asset_path: Option<crate::ids::DocumentPath>,
        asset_states: BTreeMap<crate::ids::DocumentPath, AssetSessionState>,
        logic_states: BTreeMap<crate::ids::DocumentPath, LogicSessionState>,
        world_states: BTreeMap<crate::ids::DocumentPath, WorldSessionState>,
        preview_inspector: PreviewInspectorState,
        source_files: SourceFilesCache,
        recent_change_sets: BTreeMap<crate::ids::DocumentPath, Vec<ChangeSetSummary>>,
        logic_activation_ring: VecDeque<LogicActivationEvent>,
        tunable_baselines: BTreeMap<String, serde_json::Value>,
        last_rebuild_cause: Option<RebuildCause>,
        pending_causality_edges: BTreeMap<StableId, Vec<CausalityEdge>>,
        runtime_delta_buffer: VecDeque<RuntimeDelta>,
        runtime_command_bus: LinearBus,
        runtime_event_bus: LinearBus,
        runtime_actuator_outputs: ActuatorBus,
        runtime_hot_reload_requests: Vec<HotReloadRequest>,
        runtime_play_mode_request: Option<PlayModeRequest>,
    }

    impl FakeSession {
        fn new(marker: &str) -> Self {
            Self {
                marker: crate::ids::DocumentPath::new(marker),
                ..Self::default()
            }
        }
    }

    impl SceneSessionPort for FakeSession {
        fn scene_state_mut(&mut self, path: &crate::ids::DocumentPath) -> &mut SceneSessionState {
            self.scene_states.entry(path.to_owned()).or_default()
        }
        fn scene_state(&self, path: &crate::ids::DocumentPath) -> Option<&SceneSessionState> {
            self.scene_states.get(path)
        }
        fn focused_scene_path(&self) -> Option<crate::ids::DocumentPath> {
            self.focused_scene_path.clone()
        }
        fn focus_scene_at(&mut self, path: &crate::ids::DocumentPath, focus: crate::scene_focus::SceneFocus) {
            self.scene_states.entry(path.to_owned()).or_default().focus = focus;
            self.focused_scene_path = Some(path.to_owned());
        }
        fn unfocus_scene(&mut self) {
            if let Some(path) = self.focused_scene_path.take() {
                if let Some(state) = self.scene_states.get_mut(&path) {
                    state.focus = crate::scene_focus::SceneFocus::Empty;
                }
            }
        }
        fn recent_change_sets_for(&self, scene_path: &crate::ids::DocumentPath) -> Vec<ChangeSetSummary> {
            self.recent_change_sets
                .get(scene_path)
                .cloned()
                .unwrap_or_default()
        }
        fn all_recent_change_sets(&self) -> Vec<ChangeSetSummary> {
            self.recent_change_sets
                .values()
                .flatten()
                .cloned()
                .collect()
        }
        fn active_document_path(&self) -> Option<&crate::ids::DocumentPath> {
            Some(&self.marker)
        }
        fn push_recent_change_set(&mut self, scene_path: &crate::ids::DocumentPath, summary: ChangeSetSummary) {
            self.recent_change_sets
                .entry(scene_path.to_owned())
                .or_default()
                .push(summary);
        }
        fn world_state_mut(&mut self, path: &crate::ids::DocumentPath) -> &mut WorldSessionState {
            self.world_states.entry(path.to_owned()).or_default()
        }
        fn world_state(&self, path: &crate::ids::DocumentPath) -> Option<&WorldSessionState> {
            self.world_states.get(path)
        }
    }

    impl AssetSessionPort for FakeSession {
        fn asset_state_mut(&mut self, path: &crate::ids::DocumentPath) -> &mut AssetSessionState {
            self.asset_states.entry(path.to_owned()).or_default()
        }
        fn asset_state(&self, path: &crate::ids::DocumentPath) -> Option<&AssetSessionState> {
            self.asset_states.get(path)
        }
        fn focused_asset_path(&self) -> Option<crate::ids::DocumentPath> {
            self.focused_asset_path.clone()
        }
        fn focus_asset_at(&mut self, path: &crate::ids::DocumentPath, focus: crate::asset_focus::AssetFocus) {
            self.asset_states.entry(path.to_owned()).or_default().focus = focus;
            self.focused_asset_path = Some(path.to_owned());
        }
        fn unfocus_asset(&mut self) -> Option<crate::asset_focus::AssetFocus> {
            let path = self.focused_asset_path.take()?;
            Some(
                self.asset_states
                    .get_mut(&path)
                    .map(|s| std::mem::take(&mut s.focus))
                    .unwrap_or_default(),
            )
        }
    }

    impl LogicSessionPort for FakeSession {
        fn logic_state_mut(&mut self, path: &crate::ids::DocumentPath) -> &mut LogicSessionState {
            self.logic_states.entry(path.to_owned()).or_default()
        }
        fn logic_state(&self, path: &crate::ids::DocumentPath) -> Option<&LogicSessionState> {
            self.logic_states.get(path)
        }
        fn logic_activation_ring_mut(&mut self) -> &mut VecDeque<LogicActivationEvent> {
            &mut self.logic_activation_ring
        }
        fn logic_activation_ring(&self) -> &VecDeque<LogicActivationEvent> {
            &self.logic_activation_ring
        }
    }

    impl RuntimeSessionPort for FakeSession {
        fn preview_inspector_mut(&mut self) -> &mut PreviewInspectorState {
            &mut self.preview_inspector
        }
        fn preview_inspector(&self) -> &PreviewInspectorState {
            &self.preview_inspector
        }
        fn source_files_mut(&mut self) -> &mut SourceFilesCache {
            &mut self.source_files
        }
        fn source_files(&self) -> &SourceFilesCache {
            &self.source_files
        }
        fn tunable_baselines_mut(&mut self) -> &mut BTreeMap<String, serde_json::Value> {
            &mut self.tunable_baselines
        }
        fn tunable_baselines(&self) -> &BTreeMap<String, serde_json::Value> {
            &self.tunable_baselines
        }
        fn last_rebuild_cause_mut(&mut self) -> &mut Option<RebuildCause> {
            &mut self.last_rebuild_cause
        }
        fn last_rebuild_cause(&self) -> Option<&RebuildCause> {
            self.last_rebuild_cause.as_ref()
        }
        fn pending_causality_edges_mut(&mut self) -> &mut BTreeMap<StableId, Vec<CausalityEdge>> {
            &mut self.pending_causality_edges
        }
        fn runtime_delta_buffer_mut(&mut self) -> &mut VecDeque<RuntimeDelta> {
            &mut self.runtime_delta_buffer
        }
        fn runtime_delta_buffer(&self) -> &VecDeque<RuntimeDelta> {
            &self.runtime_delta_buffer
        }
        fn runtime_command_bus_mut(&mut self) -> &mut LinearBus {
            &mut self.runtime_command_bus
        }
        fn runtime_event_bus_mut(&mut self) -> &mut LinearBus {
            &mut self.runtime_event_bus
        }
        fn runtime_actuator_outputs_mut(&mut self) -> &mut ActuatorBus {
            &mut self.runtime_actuator_outputs
        }
        fn runtime_hot_reload_requests_mut(&mut self) -> &mut Vec<HotReloadRequest> {
            &mut self.runtime_hot_reload_requests
        }
        fn runtime_play_mode_request_mut(&mut self) -> &mut Option<PlayModeRequest> {
            &mut self.runtime_play_mode_request
        }
        fn runtime_play_mode_request(&self) -> Option<&PlayModeRequest> {
            self.runtime_play_mode_request.as_ref()
        }
    }

    /// Minimal `ImporterRegistryPort` fake: only `is_registered(marker)`
    /// answers true; every other operation is inert.
    struct FakeImporterRegistry {
        marker: &'static str,
    }

    impl ImporterRegistryPort for FakeImporterRegistry {
        fn register(
            &mut self,
            _descriptor: ImporterDescriptor,
            _importer: Arc<dyn crate::importer::Importer>,
        ) -> Result<ImporterHandle, ImporterError> {
            Err(ImporterError::DuplicateId(self.marker.to_owned()))
        }

        fn unregister(&mut self, id: &str) -> Result<(), ImporterError> {
            Err(ImporterError::NotFound(id.to_owned()))
        }

        fn list_by_kind(&self, _kind: &ExternalSourceKind) -> Vec<ImporterDescriptor> {
            Vec::new()
        }

        fn dispatch(
            &self,
            kind: &ExternalSourceKind,
            _source: ImporterInput<'_>,
        ) -> Result<ParseOutput, ImporterError> {
            Err(ImporterError::NoImporterForKind(format!("{kind:?}")))
        }

        fn get(&self, _id: &str) -> Option<Arc<dyn crate::importer::Importer>> {
            None
        }

        fn is_registered(&self, id: &str) -> bool {
            id == self.marker
        }

        fn attach_importer_for_id(
            &mut self,
            id: &str,
            _importer: Arc<dyn crate::importer::Importer>,
        ) -> Result<(), ImporterError> {
            Err(ImporterError::NotFound(id.to_owned()))
        }
    }

    fn active_document_marker() -> Option<String> {
        with_session(|session| session.active_document_path().map(|p| p.as_str().to_owned())).flatten()
    }

    /// Characterization (TASK-278): a [`CompositionRoot`] is an explicit,
    /// independent holder — two roots built from different `Arc`s never
    /// observe each other without any ambient registration, and installing
    /// a root in the border container replaces the previous one wholesale.
    /// The legacy `register_*` shims merge into the installed root
    /// field-by-field (last-write-wins per field).
    #[test]
    fn composition_roots_are_independent_and_install_replaces() {
        // --- Project store via explicit root (no ambient state) ---
        let store_a: Arc<dyn ProjectStore> = Arc::new(FakeProjectStore { marker: "store-a" });
        let root_a = CompositionRoot::new().with_project_store(Arc::clone(&store_a));
        let seen_a = root_a.project_store().expect("store A wired");
        assert!(Arc::ptr_eq(&seen_a, &store_a));
        assert_eq!(seen_a.list("").expect("list A")[0].path, "store-a");

        let store_b: Arc<dyn ProjectStore> = Arc::new(FakeProjectStore { marker: "store-b" });
        let root_b = CompositionRoot::new().with_project_store(Arc::clone(&store_b));
        assert_eq!(
            root_b.project_store().expect("store B wired").list("").expect("list B")[0].path,
            "store-b"
        );
        // Root A is untouched by root B's construction.
        assert_eq!(root_a.project_store().expect("store A still wired").list("").expect("list A")[0].path, "store-a");

        // --- Session via the root method (no ambient registration) ---
        let session_a: Arc<Mutex<dyn EditorSessionPort>> =
            Arc::new(Mutex::new(FakeSession::new("session-a")));
        let root_s = CompositionRoot::new().with_editor_session(Arc::clone(&session_a));
        assert_eq!(
            root_s
                .with_session(|session| session.active_document_path().map(|p| p.as_str().to_owned()))
                .flatten()
                .as_deref(),
            Some("session-a")
        );

        // --- Importer registry via explicit root ---
        let registry_a: Arc<Mutex<dyn ImporterRegistryPort>> =
            Arc::new(Mutex::new(FakeImporterRegistry { marker: "importer-a" }));
        let root_r = CompositionRoot::new().with_importer_registry(Arc::clone(&registry_a));
        let seen_registry_a = root_r.importer_registry().expect("registry A wired");
        assert!(seen_registry_a.lock().expect("lock A").is_registered("importer-a"));
        assert!(!seen_registry_a.lock().expect("lock A").is_registered("importer-b"));

        // --- Border install: wholesale replace ---
        install_composition_root(root_a.clone());
        assert!(Arc::ptr_eq(
            &with_project_store().expect("installed store"),
            &store_a
        ));
        install_composition_root(root_b.clone());
        let installed_b = with_project_store().expect("replaced store");
        assert!(Arc::ptr_eq(&installed_b, &store_b));
        assert!(!Arc::ptr_eq(&installed_b, &store_a));

        // --- Legacy shim: field merge into the installed root ---
        let session_b: Arc<Mutex<dyn EditorSessionPort>> =
            Arc::new(Mutex::new(FakeSession::new("session-b")));
        register_editor_session(Arc::clone(&session_b));
        assert_eq!(active_document_marker().as_deref(), Some("session-b"));
        // The merge kept the installed project store.
        assert!(Arc::ptr_eq(
            &with_project_store().expect("store survives merge"),
            &store_b
        ));
    }

    /// TASK-426 (semantics precisadas en TASK-440): reconciliation
    /// re-reads stored state — ObservedIntended (content equal,
    /// durability Unproven, causality unattributed) when the
    /// intended bytes are stored; ObservedBaseUnchanged (naming
    /// the actual revision, or `None` when absent) when the
    /// guarded base still stands; ObservedOther for an unguarded
    /// mismatch. Uses the port default CAS over a tiny local
    /// store double so this pins the helper, not any adapter.
    #[test]
    fn task426_reconcile_uncertain_write_distinguishes_landed() {
        use std::collections::HashMap;
        #[derive(Default)]
        struct MapStore {
            entries: std::sync::Mutex<HashMap<String, Vec<u8>>>,
        }
        impl ProjectStore for MapStore {
            fn list(&self, _prefix: &str) -> Result<Vec<StoreEntry>, StoreError> {
                Ok(Vec::new())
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

        let store = MapStore::default();
        let rev1 = crate::revision::revision_of_bytes(b"v1");
        let rev2 = crate::revision::revision_of_bytes(b"v2");
        // Absent entry under an expect-absent guard: base unchanged.
        assert_eq!(
            reconcile_uncertain_write(&store, "a.json", b"v2", ReconcileBase::Guarded(None)),
            WriteReconciliation::ObservedBaseUnchanged { actual: None }
        );
        // Different bytes stored, still exactly the guarded base:
        // our commit did not land and nobody intervened.
        store.write("a.json", b"v1", true).unwrap();
        assert_eq!(
            reconcile_uncertain_write(&store, "a.json", b"v2", ReconcileBase::Guarded(Some(&rev1))),
            WriteReconciliation::ObservedBaseUnchanged {
                actual: Some(rev1.clone())
            }
        );
        // Same observation without a known base (unguarded write):
        // unchanged-vs-intervening is indistinguishable.
        assert_eq!(
            reconcile_uncertain_write(&store, "a.json", b"v2", ReconcileBase::Unguarded),
            WriteReconciliation::ObservedOther {
                actual: Some(rev1.clone())
            }
        );
        // Intended bytes stored (the rename landed, a trailing sync
        // failed — TASK-426 happy path): content observed equal,
        // naming the intended revision, durability still Unproven
        // (TASK-440: visibility is not durability).
        store.write("a.json", b"v2", true).unwrap();
        assert_eq!(
            reconcile_uncertain_write(&store, "a.json", b"v2", ReconcileBase::Guarded(Some(&rev1))),
            WriteReconciliation::ObservedIntended {
                revision: rev2,
                durability: CommitDurability::Unproven
            }
        );
    }

    /// TASK-440 controlled adapter: a posterior writer intervenes
    /// between the uncertain failure and the reconciliation
    /// re-read (the wrapper applies the foreign write on the
    /// first read — the re-read itself). Different foreign bytes
    /// must classify as ObservedInterveningWrite naming the
    /// foreign revision — never as a safe-to-retry "not landed"
    /// and never attributed to our commit. Identical foreign
    /// bytes classify as ObservedIntended with durability
    /// Unproven: content matches, causality unattributable.
    #[test]
    fn task440_posterior_writer_is_not_attributed() {
        use std::collections::HashMap;
        #[derive(Default)]
        struct InterveningStore {
            entries: std::sync::Mutex<HashMap<String, Vec<u8>>>,
            foreign_on_read: std::sync::Mutex<Option<Vec<u8>>>,
        }
        impl InterveningStore {
            fn seed(&self, path: &str, bytes: &[u8]) {
                self.entries
                    .lock()
                    .unwrap()
                    .insert(path.to_string(), bytes.to_vec());
            }
        }
        impl ProjectStore for InterveningStore {
            fn list(&self, _prefix: &str) -> Result<Vec<StoreEntry>, StoreError> {
                Ok(Vec::new())
            }
            fn read(&self, path: &str) -> Result<Vec<u8>, StoreError> {
                // The posterior writer lands in the window between
                // the uncertain failure and this re-read.
                if let Some(bytes) = self.foreign_on_read.lock().unwrap().take() {
                    self.seed(path, &bytes);
                }
                self.entries
                    .lock()
                    .unwrap()
                    .get(path)
                    .cloned()
                    .ok_or_else(|| StoreError::NotFound(path.to_string()))
            }
            fn write(&self, path: &str, bytes: &[u8], _atomic: bool) -> Result<(), StoreError> {
                self.seed(path, bytes);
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

        let rev1 = crate::revision::revision_of_bytes(b"v1");
        let rev2 = crate::revision::revision_of_bytes(b"v2");
        let rev3 = crate::revision::revision_of_bytes(b"v3-foreign");

        // Foreign writer stored different bytes after our
        // uncertain failure: intervening write, not ours.
        let store = InterveningStore::default();
        store.seed("a.json", b"v1");
        *store.foreign_on_read.lock().unwrap() = Some(b"v3-foreign".to_vec());
        assert_eq!(
            reconcile_uncertain_write(&store, "a.json", b"v2", ReconcileBase::Guarded(Some(&rev1))),
            WriteReconciliation::ObservedInterveningWrite {
                actual: Some(rev3.clone())
            }
        );
        // And the foreign bytes stand untouched afterwards (no
        // observation path writes anything).
        assert_eq!(store.read("a.json").unwrap(), b"v3-foreign");

        // Foreign writer stored *identical* bytes after our
        // uncertain failure: content matches the intended bytes,
        // but the variant must not claim our commit landed nor
        // that anything is durable.
        let store = InterveningStore::default();
        store.seed("a.json", b"v1");
        *store.foreign_on_read.lock().unwrap() = Some(b"v2".to_vec());
        assert_eq!(
            reconcile_uncertain_write(&store, "a.json", b"v2", ReconcileBase::Guarded(Some(&rev1))),
            WriteReconciliation::ObservedIntended {
                revision: rev2,
                durability: CommitDurability::Unproven
            }
        );
    }

    /// TASK-440 controlled adapter: when the reconciliation
    /// re-read itself fails, the helper reports RereadFailed as a
    /// diagnostic — no panic, no false ObservedIntended — for
    /// both an Io failure and a poisoned lock.
    #[test]
    fn task440_reread_failure_is_diagnostic_not_landed() {
        struct FailingReadStore {
            error: fn() -> StoreError,
        }
        impl ProjectStore for FailingReadStore {
            fn list(&self, _prefix: &str) -> Result<Vec<StoreEntry>, StoreError> {
                Ok(Vec::new())
            }
            fn read(&self, _path: &str) -> Result<Vec<u8>, StoreError> {
                Err((self.error)())
            }
            fn write(&self, _path: &str, _bytes: &[u8], _atomic: bool) -> Result<(), StoreError> {
                Ok(())
            }
            fn delete(&self, _path: &str) -> Result<(), StoreError> {
                Ok(())
            }
            fn exists(&self, _path: &str) -> Result<bool, StoreError> {
                Ok(false)
            }
            fn flush(&self) -> Pin<Box<dyn Future<Output = Result<(), StoreError>> + '_>> {
                Box::pin(async { Ok(()) })
            }
        }

        let io_store = FailingReadStore {
            error: || StoreError::Io("injected reread failure".to_string()),
        };
        let outcome = reconcile_uncertain_write(
            &io_store,
            "a.json",
            b"v2",
            ReconcileBase::Guarded(Some("base-rev")),
        );
        assert!(
            matches!(&outcome, WriteReconciliation::RereadFailed { error } if error.contains("injected reread failure")),
            "expected RereadFailed diagnostic, got {outcome:?}"
        );
        assert!(
            !matches!(outcome, WriteReconciliation::ObservedIntended { .. }),
            "a failed re-read must never report the intended content: {outcome:?}"
        );

        let poisoned_store = FailingReadStore {
            error: || StoreError::LockPoisoned,
        };
        let outcome =
            reconcile_uncertain_write(&poisoned_store, "a.json", b"v2", ReconcileBase::Unguarded);
        assert!(
            matches!(&outcome, WriteReconciliation::RereadFailed { error } if error.contains("lock poisoned")),
            "expected RereadFailed diagnostic, got {outcome:?}"
        );
    }

    /// TASK-439 helper: a root wiring one `FakeSession`, plus the
    /// session `Arc` so tests can hold the lock directly.
    fn root_with_fake_session(
        marker: &str,
    ) -> (CompositionRoot, Arc<Mutex<dyn EditorSessionPort>>) {
        let arc: Arc<Mutex<dyn EditorSessionPort>> = Arc::new(Mutex::new(FakeSession::new(marker)));
        let root = CompositionRoot::new().with_editor_session(Arc::clone(&arc));
        (root, arc)
    }

    /// TASK-439: with no session wired, explicit access reports
    /// `Absent` (never Contended/Poisoned) and the legacy `Option`
    /// accessors stay `None` — the absent case is now tellable
    /// apart from contention and poisoning.
    #[test]
    fn task439_absent_is_distinguished_from_contention_and_poison() {
        let root = CompositionRoot::new();
        assert_eq!(root.try_with_session_mut(|_| 1u32), SessionAccess::Absent);
        assert_eq!(root.try_with_session(|_| 1u32), SessionAccess::Absent);
        assert_eq!(root.try_with_scene_mut(|_| 1u32), SessionAccess::Absent);
        assert_eq!(root.try_with_runtime(|_| 1u32), SessionAccess::Absent);
        assert_eq!(root.with_session_mut(|_| 1u32), None);
        assert_eq!(root.with_session(|_| 1u32), None);
        // No session in the installed border root either: the free
        // shims report Absent, exactly like an unwired explicit root.
        install_composition_root(CompositionRoot::new());
        assert_eq!(try_with_session_mut(|_| 1u32), SessionAccess::Absent);
        assert_eq!(try_with_session(|_| 1u32), SessionAccess::Absent);
        assert_eq!(with_session_mut(|_| 1u32), None);
        assert_eq!(with_session(|_| 1u32), None);
    }

    /// TASK-439: uncontended access is `Present` on explicit and
    /// legacy forms alike, including per-sub-state accessors;
    /// `into_option` maps Present to `Some` and everything else to
    /// `None`.
    #[test]
    fn task439_present_uncontended_explicit_and_legacy() {
        let (root, _arc) = root_with_fake_session("present");
        assert_eq!(
            root.try_with_session_mut(|s| s.active_document_path().map(|p| p.as_str().to_owned())),
            SessionAccess::Present(Some("present".to_owned()))
        );
        assert_eq!(
            root.try_with_session(|s| s.active_document_path().map(|p| p.as_str().to_owned())),
            SessionAccess::Present(Some("present".to_owned()))
        );
        assert_eq!(
            root.try_with_scene_mut(|s| s.active_document_path().map(|p| p.as_str().to_owned())),
            SessionAccess::Present(Some("present".to_owned()))
        );
        assert_eq!(
            root.try_with_runtime(|s| s.runtime_play_mode_request().map(|_| ())),
            SessionAccess::Present(None)
        );
        assert_eq!(
            root.with_session_mut(|s| s.active_document_path().map(|p| p.as_str().to_owned())),
            Some(Some("present".to_owned()))
        );
        assert_eq!(SessionAccess::Present(3u32).into_option(), Some(3));
        assert_eq!(SessionAccess::<u32>::Absent.into_option(), None);
        assert_eq!(SessionAccess::<u32>::Contended.into_option(), None);
        assert_eq!(SessionAccess::<u32>::Poisoned.into_option(), None);
    }

    /// TASK-439: while the lock is held, explicit mut and read
    /// access report `Contended` in a single attempt (no spin, no
    /// blocking wait — the cross-thread read answers, via a channel
    /// with a declared 5 s bound, while the guard is still held)
    /// and the legacy forms return `None` at once. After release,
    /// both succeed again.
    #[test]
    fn task439_contended_is_reported_without_waiting() {
        use std::time::{Duration, Instant};

        let (root, arc) = root_with_fake_session("contended");
        let _guard = arc.lock().unwrap();

        let started = Instant::now();
        assert_eq!(
            root.try_with_session_mut(|_| 1u32),
            SessionAccess::Contended
        );
        assert_eq!(root.try_with_session(|_| 1u32), SessionAccess::Contended);
        assert_eq!(root.try_with_asset_mut(|_| 1u32), SessionAccess::Contended);
        assert_eq!(root.with_session_mut(|_| 1u32), None);
        assert_eq!(root.with_session(|_| 1u32), None);
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "contended access must be a single attempt, took {:?}",
            started.elapsed()
        );

        // Cross-thread read: must answer Contended while we still
        // hold the lock (the historic blocking read waited here).
        let (tx, rx) = std::sync::mpsc::channel();
        let root_c = root.clone();
        std::thread::spawn(move || {
            let _ = tx.send(root_c.try_with_session(|_| 2u32));
        });
        let outcome = rx
            .recv_timeout(Duration::from_secs(5))
            .expect("cross-thread read must not block behind the held lock");
        assert_eq!(outcome, SessionAccess::Contended);

        drop(_guard);
        assert_eq!(root.try_with_session(|_| 3u32), SessionAccess::Present(3));
    }

    /// TASK-439: reentrant access from inside a session closure
    /// (same thread already holding the non-reentrant std mutex)
    /// reports `Contended`/`None` immediately instead of the
    /// historic outcomes: ~500 us of useless spin on the mut path
    /// and an outright deadlock on the blocking read path. This
    /// test runs on the test thread itself: any blocking behaviour
    /// would hang the suite instead of failing an assertion.
    #[test]
    fn task439_reentrant_access_is_contended_never_deadlock() {
        let (root, _arc) = root_with_fake_session("reentrant");
        let outcome = root.try_with_session_mut(|_| {
            (
                root.try_with_session_mut(|_| 1u32),
                root.try_with_session(|_| 2u32),
                root.try_with_scene_mut(|_| 3u32),
                root.with_session_mut(|_| 4u32),
                root.with_session(|_| 5u32),
            )
        });
        assert_eq!(
            outcome,
            SessionAccess::Present((
                SessionAccess::Contended,
                SessionAccess::Contended,
                SessionAccess::Contended,
                None,
                None,
            ))
        );
    }

    /// TASK-439: a lock poisoned by a panicked holder reports
    /// `Poisoned` on explicit access (fail, do not retry blind) and
    /// `None` on the legacy forms — tellable apart from Absent and
    /// Contended for the first time.
    #[test]
    fn task439_poisoned_is_distinguished() {
        let (root, arc) = root_with_fake_session("poisoned");
        let arc_c = Arc::clone(&arc);
        let holder = std::thread::spawn(move || {
            let _guard = arc_c.lock().unwrap();
            panic!("intentional TASK-439 poison: holder panics while holding the session lock");
        });
        assert!(holder.join().is_err(), "holder must have panicked");
        assert_eq!(root.try_with_session_mut(|_| 1u32), SessionAccess::Poisoned);
        assert_eq!(root.try_with_session(|_| 1u32), SessionAccess::Poisoned);
        assert_eq!(root.try_with_logic_mut(|_| 1u32), SessionAccess::Poisoned);
        assert_eq!(root.with_session_mut(|_| 1u32), None);
        assert_eq!(root.with_session(|_| 1u32), None);
    }

    /// TASK-439: bounded concurrent read/write — a writer thread
    /// performs exactly 2000 increments, retrying only on
    /// `Contended` (declared 10 s deadline), while the main thread
    /// reads concurrently (declared 15 s bound) seeing only
    /// Present/Contended. No indefinite blocking anywhere; the
    /// final count is exact.
    #[test]
    fn task439_bounded_concurrent_read_write() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::mpsc;
        use std::time::{Duration, Instant};

        fn bump(session: &mut dyn EditorSessionPort) -> i64 {
            let baselines = session.tunable_baselines_mut();
            let entry = baselines
                .entry("task439_count".to_owned())
                .or_insert(serde_json::Value::from(0));
            let next = entry.as_i64().unwrap_or(0) + 1;
            *entry = serde_json::Value::from(next);
            next
        }
        fn count(session: &dyn EditorSessionPort) -> i64 {
            session
                .tunable_baselines()
                .get("task439_count")
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
        }

        const WRITES: i64 = 2000;
        let (root, _arc) = root_with_fake_session("concurrent");
        let done = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel::<Result<(), String>>();
        let writer_root = root.clone();
        let writer_done = Arc::clone(&done);
        std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(10);
            let result = (0..WRITES).try_for_each(|_| {
                loop {
                    match writer_root.try_with_session_mut(bump) {
                        SessionAccess::Present(_) => break Ok(()),
                        SessionAccess::Contended => {
                            if Instant::now() > deadline {
                                break Err("writer deadline (10s) exceeded".to_owned());
                            }
                            std::thread::yield_now();
                        }
                        other => {
                            break Err(format!("writer saw unexpected outcome: {other:?}"));
                        }
                    }
                }
            });
            writer_done.store(true, Ordering::SeqCst);
            let _ = tx.send(result);
        });

        // Concurrent reads: only Present/Contended may be observed.
        let read_deadline = Instant::now() + Duration::from_secs(15);
        while !done.load(Ordering::SeqCst) {
            match root.try_with_session(count) {
                SessionAccess::Present(n) => {
                    assert!((0..=WRITES).contains(&n), "count out of range: {n}");
                }
                SessionAccess::Contended => std::thread::yield_now(),
                other => panic!("reader saw unexpected outcome: {other:?}"),
            }
            assert!(
                Instant::now() < read_deadline,
                "reader deadline (15s) exceeded"
            );
        }

        let writer_result = rx
            .recv_timeout(Duration::from_secs(15))
            .expect("writer must finish within the declared bound");
        writer_result.expect("writer failed");
        assert_eq!(root.try_with_session(count), SessionAccess::Present(WRITES));
        assert_eq!(root.with_session(count), Some(WRITES));
    }
}
