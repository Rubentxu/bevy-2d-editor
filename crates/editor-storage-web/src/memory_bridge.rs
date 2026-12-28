//! In-memory `ProjectStore` for testing and development.
//!
//! TASK-682: the implementation is the common one in
//! `editor_model::ports::in_memory` (shared with
//! `editor-application::adapters::in_memory`, which previously
//! carried a normalized-identical copy); this module only re-exports
//! it under the historic storage-web path so existing consumers keep
//! compiling against the same signature. CAS guarantees (exactly one
//! winner under an identical revision within one instance; separate
//! instances stay isolated; nothing is durable) are documented and
//! tested on the common implementation. The common type uses only
//! `std`, so no native dependency enters the WASM build through it.

pub use editor_model::ports::in_memory::InMemoryProjectStore;

#[cfg(test)]
mod tests {
    use super::*;
    use editor_model::ports::{CreateOutcome, ProjectStore, ReplaceOutcome};
    use editor_model::revision::revision_of_bytes;

    #[test]
    fn reexported_store_passes_shared_conformance_suite() {
        let s = InMemoryProjectStore::new();
        editor_model::ports::conformance::run_project_store_conformance(&s)
            .expect("memory_bridge in-memory store must satisfy the shared CAS suite");
    }

    /// TASK-682 AC2 through this path: two writers guarded by the
    /// identical revision admit a single winner.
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
        assert_eq!(
            s.replace_if_revision("doc.json", Some(&rev1), b"writer-b")
                .unwrap(),
            ReplaceOutcome::RevisionConflict {
                actual: Some(revision_of_bytes(b"writer-a"))
            }
        );
        assert_eq!(s.read("doc.json").unwrap(), b"writer-a");
    }

    /// TASK-682 AC2 through this path: two stores stay isolated.
    #[test]
    fn two_stores_stay_isolated() {
        let a = InMemoryProjectStore::new();
        let b = InMemoryProjectStore::new();
        assert_eq!(
            a.create_new("p.json", b"a").unwrap(),
            CreateOutcome::Created
        );
        assert!(!b.exists("p.json").unwrap());
        assert_eq!(
            b.create_new("p.json", b"b").unwrap(),
            CreateOutcome::Created
        );
        assert_eq!(a.read("p.json").unwrap(), b"a");
        assert_eq!(b.read("p.json").unwrap(), b"b");
    }
}
