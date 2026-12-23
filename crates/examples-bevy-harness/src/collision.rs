//! Pickup collision plugin — re-export shim (TASK-190).
//!
//! The system and plugin are defined once in `gameplay-runtime` and
//! shared with the editor preview and compiled exports.

pub use gameplay_runtime::collision::*;
