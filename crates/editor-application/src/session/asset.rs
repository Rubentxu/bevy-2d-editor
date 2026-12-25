//! Asset domain (TASK-339): per-asset state and the focused-asset key live
//! here, behind [`AssetDomain`]. The focused asset's slot itself lives in
//! the map entry (`AssetSessionState::focus`); this aggregate stores only
//! *which* path is focused (derived single source of truth, TASK-282).
//!
//! `EditorSession` only composes one `AssetDomain`; the
//! [`AssetSessionPort`](editor_model::AssetSessionPort) impl below delegates
//! straight to this domain. Changing asset-domain state touches this file
//! only (TASK-339 AC2).

use std::collections::BTreeMap;

use editor_model::ids::DocumentPath;
use editor_model::AssetSessionPort;

use crate::session::{EditorSession, LocalAssetSessionState};

/// Asset domain aggregate: per-asset map and the focused asset key.
#[derive(Debug, Default)]
pub(crate) struct AssetDomain {
    states: BTreeMap<DocumentPath, LocalAssetSessionState>,
    /// Focused asset key (the focused document's logical path). The focused
    /// slot lives in `states[key].focus` — derived, never duplicated.
    focused_path: Option<DocumentPath>,
}

impl AssetDomain {
    /// Construct an empty asset domain.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Per-asset state for `path`, created on first write (idempotent).
    pub(crate) fn state_mut(&mut self, path: &DocumentPath) -> &mut LocalAssetSessionState {
        self.states
            .entry(path.clone())
            .or_insert_with(LocalAssetSessionState::default)
    }

    /// Per-asset state for `path` without creating it.
    pub(crate) fn state(&self, path: &DocumentPath) -> Option<&LocalAssetSessionState> {
        self.states.get(path)
    }

    /// Focused asset key (the focused document's logical path), if any.
    pub(crate) fn focused_path(&self) -> Option<&DocumentPath> {
        self.focused_path.as_ref()
    }

    /// Focus slot for `path`, creating the entry if absent.
    pub(crate) fn focus_mut(&mut self, path: &DocumentPath) -> &mut editor_model::AssetFocus {
        &mut self.state_mut(path).focus
    }

    /// Currently-focused asset slot, derived from the per-asset map.
    pub(crate) fn focused_focus_mut(&mut self) -> Option<&mut editor_model::AssetFocus> {
        let path = self.focused_path.clone()?;
        Some(self.focus_mut(&path))
    }

    /// Store `focus` in the asset entry for `path` and focus that path.
    pub(crate) fn focus_at(&mut self, path: &DocumentPath, focus: editor_model::AssetFocus) {
        self.state_mut(path).focus = focus;
        self.focused_path = Some(path.clone());
    }

    /// Drop the asset focus, returning the taken slot (`None` if unfocused).
    pub(crate) fn unfocus(&mut self) -> Option<editor_model::AssetFocus> {
        let path = self.focused_path.take()?;
        Some(
            self.states
                .get_mut(&path)
                .map(|s| std::mem::take(&mut s.focus))
                .unwrap_or_default(),
        )
    }
}

impl AssetSessionPort for EditorSession {
    fn asset_state_mut(&mut self, path: &DocumentPath) -> &mut editor_model::AssetSessionState {
        self.assets.state_mut(path)
    }

    fn asset_state(&self, path: &DocumentPath) -> Option<&editor_model::AssetSessionState> {
        self.assets.state(path)
    }

    fn focused_asset_path(&self) -> Option<DocumentPath> {
        self.assets.focused_path().cloned()
    }

    fn focus_asset_at(&mut self, path: &DocumentPath, focus: editor_model::AssetFocus) {
        self.assets.focus_at(path, focus)
    }

    fn unfocus_asset(&mut self) -> Option<editor_model::AssetFocus> {
        self.assets.unfocus()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_domain_unfocus_takes_the_slot() {
        let mut domain = AssetDomain::new();
        let path = DocumentPath::new("asset-a.json");
        domain.focus_at(&path, editor_model::AssetFocus::Empty);
        assert_eq!(domain.focused_path(), Some(&path));

        let taken = domain.unfocus().expect("a focus was set");
        assert_eq!(taken, editor_model::AssetFocus::Empty);
        assert!(domain.focused_path().is_none());
        // Second unfocus is a no-op.
        assert!(domain.unfocus().is_none());
    }
}
