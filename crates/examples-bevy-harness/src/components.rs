//! Bevy components for custom editor schemas — re-export shim
//! (TASK-190).
//!
//! The definitions moved to `gameplay-runtime` so the editor preview,
//! this harness and compiled exports share one typed mirror of
//! `game.PlayerController` / `game.EnemyPatrol` plus the runtime
//! markers. This module stays so existing `crate::components::*`
//! paths (loader, generated BSN, observability, tests) keep working
//! unchanged.

pub use gameplay_runtime::components::*;
