//! Scene domain (TASK-339): per-scene/per-world state, the focused-scene
//! key, and the recent-change-set buffers live here, behind
//! [`SceneDomain`]. The focused scene's doc/log/dirty slot itself lives in
//! the map entry (`SceneSessionState::focus`); this aggregate stores only
//! *which* path is focused (derived single source of truth, TASK-282).
//!
//! `EditorSession` only composes one `SceneDomain`; the
//! [`SceneSessionPort`](editor_model::SceneSessionPort) impl below delegates
//! straight to this domain instead of round-tripping through inherent
//! `EditorSession` methods. Changing scene-domain state touches this file
//! only (TASK-339 AC2).

use std::collections::{BTreeMap, VecDeque};

use editor_model::ids::DocumentPath;
use editor_model::SceneSessionPort;

use crate::session::{EditorSession, LocalSceneSessionState};
use crate::transaction::ChangeSetSummary;

/// Scene domain aggregate: per-scene + per-world maps, the focused scene
/// key, and the recent-change-set buffers (ChangeWorkbench history feeds
/// off these per scene path).
#[derive(Debug, Default)]
pub(crate) struct SceneDomain {
    states: BTreeMap<DocumentPath, LocalSceneSessionState>,
    /// Focused scene key (the focused document's scene id). The focused
    /// slot lives in `states[key].focus` — derived, never duplicated.
    focused_path: Option<DocumentPath>,
    worlds: BTreeMap<DocumentPath, editor_model::WorldSessionState>,
    recent_change_sets: BTreeMap<DocumentPath, RecentChangeSetsBuffer>,
}

impl SceneDomain {
    /// Construct an empty scene domain.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Per-scene state for `path`, created on first write (idempotent).
    pub(crate) fn state_mut(&mut self, path: &DocumentPath) -> &mut LocalSceneSessionState {
        self.states
            .entry(path.clone())
            .or_insert_with(LocalSceneSessionState::default)
    }

    /// Per-scene state for `path` without creating it.
    pub(crate) fn state(&self, path: &DocumentPath) -> Option<&LocalSceneSessionState> {
        self.states.get(path)
    }

    /// Per-world state for `path`, created on first write.
    pub(crate) fn world_mut(
        &mut self,
        path: &DocumentPath,
    ) -> &mut editor_model::WorldSessionState {
        self.worlds
            .entry(path.clone())
            .or_insert_with(editor_model::WorldSessionState::default)
    }

    /// Per-world state for `path` without creating it.
    pub(crate) fn world(&self, path: &DocumentPath) -> Option<&editor_model::WorldSessionState> {
        self.worlds.get(path)
    }

    /// Focused scene key (the focused document's scene id), if any.
    pub(crate) fn focused_path(&self) -> Option<&DocumentPath> {
        self.focused_path.as_ref()
    }

    /// Focus slot for `path`, creating the entry if absent.
    pub(crate) fn focus_mut(&mut self, path: &DocumentPath) -> &mut editor_model::SceneFocus {
        &mut self.state_mut(path).focus
    }

    /// Currently-focused scene slot, derived from the per-scene map.
    pub(crate) fn focused_focus_mut(&mut self) -> Option<&mut editor_model::SceneFocus> {
        let path = self.focused_path.clone()?;
        Some(self.focus_mut(&path))
    }

    /// Store `focus` in the scene entry for `path` and focus that path.
    pub(crate) fn focus_at(&mut self, path: &DocumentPath, focus: editor_model::SceneFocus) {
        self.state_mut(path).focus = focus;
        self.focused_path = Some(path.clone());
    }

    /// Drop the scene focus (the entry remains as cache with `Empty` focus).
    pub(crate) fn unfocus(&mut self) {
        if let Some(path) = self.focused_path.take() {
            if let Some(state) = self.states.get_mut(&path) {
                state.focus = editor_model::SceneFocus::Empty;
            }
        }
    }

    /// Recent change-set summaries for `scene_path` (empty if none recorded).
    pub(crate) fn recent_change_sets_for(
        &self,
        scene_path: &DocumentPath,
    ) -> Vec<ChangeSetSummary> {
        self.recent_change_sets
            .get(scene_path)
            .map(|b| b.entries())
            .unwrap_or_default()
    }

    /// Push a summary to the per-scene buffer (capped at
    /// `editor_model::RECENT_CHANGE_SETS_CAP`; oldest evicted on overflow).
    pub(crate) fn push_recent_change_set(
        &mut self,
        scene_path: &DocumentPath,
        summary: ChangeSetSummary,
    ) {
        self.recent_change_sets
            .entry(scene_path.clone())
            .or_insert_with(|| RecentChangeSetsBuffer::new(editor_model::RECENT_CHANGE_SETS_CAP))
            .push(summary);
    }

    /// All recent change-set summaries across scene paths (most recent first per path).
    pub(crate) fn all_recent_change_sets(&self) -> Vec<editor_model::ChangeSetSummary> {
        let mut all = Vec::new();
        for buf in self.recent_change_sets.values() {
            all.extend(buf.entries());
        }
        all
    }
}

/// Recent change-set summary buffer (capped at
/// `editor_model::RECENT_CHANGE_SETS_CAP` entries per scene path).
///
/// Populated by polling `OperationLog::recent_change_sets_for` per scene path.
/// The UI uses this for the Change Workbench history view.
#[derive(Debug, Clone)]
pub struct RecentChangeSetsBuffer {
    entries: VecDeque<ChangeSetSummary>,
    capacity: usize,
    /// Cursor: the highest `change_id` already pushed to the buffer.
    /// New entries with `change_id <= last_seen_change_id` are skipped (dedup).
    last_seen_change_id: Option<u64>,
}

impl RecentChangeSetsBuffer {
    /// Construct a new buffer with the given capacity.
    pub fn new(capacity: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            capacity,
            last_seen_change_id: None,
        }
    }

    /// Push a new entry, evicting the oldest if over capacity.
    /// Skips entries whose `change_id` is at or below `last_seen_change_id`.
    pub fn push(&mut self, summary: ChangeSetSummary) {
        let change_id = summary.change_id;
        if let Some(cutoff) = self.last_seen_change_id {
            if change_id <= cutoff {
                return; // dedup — already seen this entry
            }
        }
        if self.entries.len() >= self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back(summary);
        self.last_seen_change_id = Some(change_id);
    }

    /// Drain entries and replace with a new set of summaries (used for rebuild).
    pub fn refresh(&mut self, summaries: Vec<ChangeSetSummary>) {
        self.entries.clear();
        for summary in summaries {
            self.push(summary);
        }
    }

    /// Returns a copy of all entries (most recent first).
    pub fn entries(&self) -> Vec<ChangeSetSummary> {
        self.entries.iter().cloned().collect()
    }

    /// Number of entries currently stored.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the buffer is empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl Default for RecentChangeSetsBuffer {
    fn default() -> Self {
        Self::new(editor_model::RECENT_CHANGE_SETS_CAP)
    }
}

impl SceneSessionPort for EditorSession {
    fn scene_state_mut(&mut self, path: &DocumentPath) -> &mut editor_model::SceneSessionState {
        self.scenes.state_mut(path)
    }

    fn scene_state(&self, path: &DocumentPath) -> Option<&editor_model::SceneSessionState> {
        self.scenes.state(path)
    }

    fn focused_scene_path(&self) -> Option<DocumentPath> {
        self.scenes.focused_path().cloned()
    }

    fn focus_scene_at(&mut self, path: &DocumentPath, focus: editor_model::SceneFocus) {
        self.scenes.focus_at(path, focus)
    }

    fn unfocus_scene(&mut self) {
        self.scenes.unfocus()
    }

    fn recent_change_sets_for(
        &self,
        scene_path: &DocumentPath,
    ) -> Vec<editor_model::ChangeSetSummary> {
        self.scenes.recent_change_sets_for(scene_path)
    }

    fn all_recent_change_sets(&self) -> Vec<editor_model::ChangeSetSummary> {
        self.scenes.all_recent_change_sets()
    }

    fn active_document_path(&self) -> Option<&DocumentPath> {
        self.active_document().map(|sel| sel.path())
    }

    fn push_recent_change_set(
        &mut self,
        scene_path: &DocumentPath,
        summary: editor_model::ChangeSetSummary,
    ) {
        self.scenes.push_recent_change_set(scene_path, summary)
    }

    fn world_state_mut(&mut self, path: &DocumentPath) -> &mut editor_model::WorldSessionState {
        self.scenes.world_mut(path)
    }

    fn world_state(&self, path: &DocumentPath) -> Option<&editor_model::WorldSessionState> {
        self.scenes.world(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_domain_focus_is_derived_from_map() {
        let mut domain = SceneDomain::new();
        let path = DocumentPath::new("scene-a.json");
        assert!(domain.focused_path().is_none());
        assert!(domain.focused_focus_mut().is_none());

        domain.focus_at(&path, editor_model::SceneFocus::Empty);
        assert_eq!(domain.focused_path(), Some(&path));
        // The slot lives in the map entry — unfocusing clears it in place.
        domain.unfocus();
        assert!(domain.focused_path().is_none());
        assert_eq!(
            domain.state(&path).expect("entry remains").focus,
            editor_model::SceneFocus::Empty
        );
    }
}
