//! Generic contract test for any ProjectStore impl. Run against InMemoryProjectStore in v1.
//!
//! TASK-422: the shared conformance suite (`editor_model::ports::conformance`)
//! runs here against both native adapters — application in-memory
//! and filesystem — sequentially, plus threaded races within each
//! adapter's declared scope (one in-memory instance; two filesystem
//! instances over one root, whose `flock` is the same mechanism the
//! multi-process `concurrent_writers` tests exercise with real
//! CLI/MCP processes).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use editor_application::adapters::filesystem::FilesystemProjectStore;
use editor_application::adapters::in_memory::InMemoryProjectStore;
use editor_application::ports::project_store::{CreateOutcome, ProjectStore, ReplaceOutcome};
use editor_model::ports::conformance;
use editor_model::revision::revision_of_bytes;

#[test]
fn contract_list_read_write_delete_exists() {
    let s: Box<dyn ProjectStore> = Box::new(InMemoryProjectStore::new());
    assert!(!s.exists("a.txt").unwrap());
    s.write("a.txt", b"hi", false).unwrap();
    assert!(s.exists("a.txt").unwrap());
    assert_eq!(s.read("a.txt").unwrap(), b"hi");
    let xs = s.list("").unwrap();
    assert_eq!(xs.len(), 1);
    s.delete("a.txt").unwrap();
    assert!(!s.exists("a.txt").unwrap());
}

/// TASK-416: the CAS primitives are port operations — through
/// `dyn ProjectStore` there is exactly one creator and one
/// guarded writer, and conflicts name the actual revision
/// without touching the stored bytes.
#[test]
fn contract_cas_create_new_and_replace_if_revision() {
    let s: Box<dyn ProjectStore> = Box::new(InMemoryProjectStore::new());
    assert_eq!(
        s.create_new("a.json", b"v1").unwrap(),
        CreateOutcome::Created
    );
    assert_eq!(
        s.create_new("a.json", b"other").unwrap(),
        CreateOutcome::AlreadyExists
    );
    assert_eq!(s.read("a.json").unwrap(), b"v1");

    let rev1 = revision_of_bytes(b"v1");
    assert_eq!(
        s.replace_if_revision("a.json", Some(&rev1), b"v2").unwrap(),
        ReplaceOutcome::Written
    );
    let rev2 = revision_of_bytes(b"v2");
    assert_eq!(
        s.replace_if_revision("a.json", Some(&rev1), b"v3-stale")
            .unwrap(),
        ReplaceOutcome::RevisionConflict { actual: Some(rev2) }
    );
    assert_eq!(s.read("a.json").unwrap(), b"v2");
    assert_eq!(
        s.replace_if_revision("missing.json", Some(&rev1), b"x")
            .unwrap(),
        ReplaceOutcome::RevisionConflict { actual: None }
    );
    assert!(!s.exists("missing.json").unwrap());
}

#[test]
fn contract_atomic_write_preserves_old_state_on_collision() {
    let s: Box<dyn ProjectStore> = Box::new(InMemoryProjectStore::new());
    s.write("a.txt", b"old", true).unwrap();
    s.write("a.txt", b"new", true).unwrap();
    assert_eq!(s.read("a.txt").unwrap(), b"new");
}

// ── TASK-422: shared conformance suite per native adapter ──────────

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
            "bevy2d-contract-{tag}-{}-{n}-{nanos}",
            std::process::id()
        ));
        Self(path)
    }

    fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn task422_shared_suite_passes_on_application_in_memory() {
    let s = InMemoryProjectStore::new();
    conformance::run_project_store_conformance(&s)
        .expect("application in-memory must satisfy the shared CAS suite");
}

#[test]
fn task422_shared_suite_passes_on_filesystem() {
    let tmp = TempRoot::new("suite");
    let s = FilesystemProjectStore::new(tmp.path()).unwrap();
    conformance::run_project_store_conformance(&s)
        .expect("filesystem must satisfy the shared CAS suite");
}

/// Declared scope: threads sharing ONE in-memory instance.
/// Exactly one creator / guarded writer wins; losers are typed
/// conflicts, never errors.
#[test]
fn task422_concurrent_cas_on_shared_in_memory_instance() {
    let store: Arc<dyn ProjectStore> = Arc::new(InMemoryProjectStore::new());

    let payloads: Vec<Vec<u8>> = (0..8)
        .map(|i| format!("creator-{i}").into_bytes())
        .collect();
    let outcomes = conformance::concurrent_create_new(
        std::slice::from_ref(&store),
        "task422/race.json",
        &payloads,
    );
    let winner = exactly_one_created(&outcomes);
    assert_eq!(store.read("task422/race.json").unwrap(), payloads[winner]);

    let rev = revision_of_bytes(&payloads[winner]);
    let payloads: Vec<Vec<u8>> = (0..8).map(|i| format!("writer-{i}").into_bytes()).collect();
    let outcomes = conformance::concurrent_replace_if_revision(
        std::slice::from_ref(&store),
        "task422/race.json",
        &rev,
        &payloads,
    );
    let winner = exactly_one_written(&outcomes, &payloads);
    assert_eq!(store.read("task422/race.json").unwrap(), payloads[winner]);
}

/// Declared scope: separate filesystem instances over ONE root
/// (threads here; processes via `concurrent_writers`). The
/// per-call `flock` serializes check+commit across instances, so
/// exactly one creator / guarded writer wins and a fresh instance
/// reads the winner's bytes.
#[test]
fn task422_concurrent_cas_across_filesystem_instances() {
    let tmp = TempRoot::new("race");
    let a: Arc<dyn ProjectStore> = Arc::new(FilesystemProjectStore::new(tmp.path()).unwrap());
    let b: Arc<dyn ProjectStore> = Arc::new(FilesystemProjectStore::new(tmp.path()).unwrap());
    let stores = vec![Arc::clone(&a), Arc::clone(&b)];

    let payloads: Vec<Vec<u8>> = (0..8)
        .map(|i| format!("creator-{i}").into_bytes())
        .collect();
    let outcomes = conformance::concurrent_create_new(&stores, "task422/race.json", &payloads);
    let winner = exactly_one_created(&outcomes);
    assert_eq!(b.read("task422/race.json").unwrap(), payloads[winner]);

    let rev = revision_of_bytes(&payloads[winner]);
    let payloads: Vec<Vec<u8>> = (0..8).map(|i| format!("writer-{i}").into_bytes()).collect();
    let outcomes =
        conformance::concurrent_replace_if_revision(&stores, "task422/race.json", &rev, &payloads);
    let winner = exactly_one_written(&outcomes, &payloads);
    assert_eq!(a.read("task422/race.json").unwrap(), payloads[winner]);
}

fn exactly_one_created(
    outcomes: &[Result<CreateOutcome, editor_application::ports::project_store::StoreError>],
) -> usize {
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
    winners[0]
}

fn exactly_one_written(
    outcomes: &[Result<ReplaceOutcome, editor_application::ports::project_store::StoreError>],
    payloads: &[Vec<u8>],
) -> usize {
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
    winners[0]
}
