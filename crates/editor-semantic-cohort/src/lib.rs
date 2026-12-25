//! TASK-392 pure semantic cohort (test-only package).
//!
//! This library target is intentionally empty: the package exists
//! so its integration tests (TASK-392 `semantics_pure_cohort` +
//! `scene_service_builtins`; TASK-406 widened with six pure
//! targets moved from `editor-application/tests`)
//! compile against the pure interpretation surface of
//! `editor-application`/`gameplay-runtime` with no Bevy anywhere
//! in the dependency graph — something package-local tests cannot
//! achieve while the adapter dev-cycle (`editor-bevy`, harness)
//! is declared, because Cargo builds all dev-dependencies for
//! every test target of a package.
