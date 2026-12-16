//! HIGH-1 phase 2: scene state sub-module.
//!
//! Owns the `SceneRegistry` and the preview-pending flag.
//!
//! TASK-138: the preview-rebuild pending flag is now SEPARATE from the
//! unsaved-changes flag. Previously `mark_dirty`/`clear_dirty` wrote
//! both the `SceneFocus.dirty` field and the registry entry's
//! `is_dirty`, and the preview loop cleared them every frame — so the
//! registry dirty bit flickered and disagreed with the frontend log.
//! Now:
//! - `mark_dirty` / `clear_dirty` / `is_dirty` ONLY toggle the
//!   preview-pending flag below (callers are preview systems).
//! - The unsaved flag lives on `SceneFocus.dirty` (set by
//!   apply/undo/redo/replace, cleared by `mark_saved`) and, for
//!   non-focused scenes, is derived in the registry from the saved
//!   baseline (`SceneEntry::ever_saved || scene != baseline_scene`).
//!   The frontend reads that single notion via `get_log_state.dirty`.

use std::cell::Cell;
use std::cell::RefCell;

use crate::scenes::SceneRegistry;

thread_local! {
    /// Scene registry: maps scene_id → loaded scene metadata.
    pub static SCENE_REGISTRY: RefCell<Option<SceneRegistry>> = const { RefCell::new(None) };

    /// Preview-rebuild pending flag (NOT the unsaved-changes flag).
    static PREVIEW_DIRTY: Cell<bool> = const { Cell::new(false) };
}

/// Get an immutable borrowed reference to the SceneRegistry, initializing if needed.
pub fn with_registry<F, R>(f: F) -> R
where
    F: FnOnce(&SceneRegistry) -> R,
{
    SCENE_REGISTRY.with(|cell| {
        let mut_ref = &mut *cell.borrow_mut();
        if mut_ref.is_none() {
            *mut_ref = Some(SceneRegistry::default());
        }
        f(mut_ref.as_ref().unwrap())
    })
}

/// Get a mutable borrowed reference to the SceneRegistry, initializing if needed.
pub fn with_registry_mut<F, R>(f: F) -> R
where
    F: FnOnce(&mut SceneRegistry) -> R,
{
    SCENE_REGISTRY.with(|cell| {
        let mut_ref = &mut *cell.borrow_mut();
        if mut_ref.is_none() {
            *mut_ref = Some(SceneRegistry::default());
        }
        f(mut_ref.as_mut().unwrap())
    })
}

/// Mark the preview as needing a rebuild on the next frame.
///
/// TASK-138: this is ONLY the preview-pending flag. It deliberately
/// does NOT touch `SceneFocus.dirty` or the registry entry — those
/// carry the unsaved-changes state and must survive preview rebuilds.
pub fn mark_dirty() {
    PREVIEW_DIRTY.with(|f| f.set(true));
}

/// Read the preview-pending flag without touching it.
pub fn is_dirty() -> bool {
    PREVIEW_DIRTY.with(|f| f.get())
}

/// Reset the preview-pending flag (preview loop, after a rebuild).
/// Does NOT clear the unsaved-changes state (TASK-138).
pub fn clear_dirty() {
    PREVIEW_DIRTY.with(|f| f.set(false));
}
