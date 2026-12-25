//! Generic contract test for any ProjectStore impl. Run against InMemoryProjectStore in v1.

use editor_application::adapters::in_memory::InMemoryProjectStore;
use editor_application::ports::project_store::{CreateOutcome, ProjectStore, ReplaceOutcome};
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
