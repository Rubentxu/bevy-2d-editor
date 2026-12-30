//! Editing session for the screen-flow studio (TASK-778).
//!
//! Owns the editing lifecycle over a [`ScreenFlowConfig`] document:
//! a **draft** the graph edits, the last **saved** config, the graph
//! selection, and a live preview [`ScreenStack`] driven by the draft.
//! Every structural decision stays in [`crate::screen_flow`]
//! (validation, impossible routes, stack focus semantics); this
//! module only sequences read → modify → validate → save/reopen.
//!
//! Invariants:
//! - `saved` always validates; it is only replaced by a validated
//!   draft, so a broken draft can never overwrite the stored flow.
//! - A broken draft (dangling destination, impossible route) is
//!   reported by [`ScreenFlowSession::validation`] with the origin
//!   edge named, leaves the preview stack untouched, and blocks
//!   [`ScreenFlowSession::save`].
//! - The preview stack always sits over the configured root screen:
//!   pause → settings → back → resume restores the root and the
//!   focused item the player left behind, and never resets either.

use crate::screen_flow::{
    NavKind, ScreenFlowConfig, ScreenFlowError, ScreenStack, default_config, validate_config,
};

/// Draft/saved editing state plus the preview stack for one studio
/// session. The WASM bridge keeps one instance per editor.
#[derive(Debug, Clone)]
pub struct ScreenFlowSession {
    draft: ScreenFlowConfig,
    saved: ScreenFlowConfig,
    selected: String,
    preview: ScreenStack,
}

impl Default for ScreenFlowSession {
    fn default() -> Self {
        Self::new()
    }
}

impl ScreenFlowSession {
    /// A session over the product default flow: draft and saved
    /// start identical, the root screen is selected, and the
    /// preview stack rests on the root.
    pub fn new() -> Self {
        let config = default_config();
        let selected = config.root.clone();
        let preview = ScreenStack::new(config.clone()).expect("default screen flow validates");
        Self {
            draft: config.clone(),
            saved: config,
            selected,
            preview,
        }
    }

    /// The config currently being edited (may be invalid).
    pub fn draft(&self) -> &ScreenFlowConfig {
        &self.draft
    }

    /// The last successfully saved config (always valid).
    pub fn saved(&self) -> &ScreenFlowConfig {
        &self.saved
    }

    /// Screen id selected in the graph.
    pub fn selected(&self) -> &str {
        &self.selected
    }

    /// The live preview stack (built from the last valid draft).
    pub fn preview(&self) -> &ScreenStack {
        &self.preview
    }

    /// True while the draft differs from the saved config.
    pub fn dirty(&self) -> bool {
        self.draft != self.saved
    }

    /// Validate the current draft. The error names the exact edge
    /// or screen at fault (broken-link origin included).
    pub fn validation(&self) -> Result<(), ScreenFlowError> {
        validate_config(&self.draft)
    }

    /// Select a screen node in the graph. Unknown ids are a typed
    /// error and leave the selection untouched.
    pub fn select(&mut self, screen_id: &str) -> Result<(), ScreenFlowError> {
        if self.draft.screens.iter().any(|s| s.id == screen_id) {
            self.selected = screen_id.to_string();
            Ok(())
        } else {
            Err(ScreenFlowError::UnknownScreen {
                id: screen_id.to_string(),
                context: "graph selection".to_string(),
            })
        }
    }

    /// Modify one declared transition of the draft (from + event
    /// identify the edge). The edit always lands in the draft — a
    /// dangling destination is how a broken link is authored — so
    /// [`Self::validation`] and [`Self::save`] are the gates. When
    /// the resulting draft validates, the preview stack is rebuilt
    /// from it; when it does not, the preview keeps the last valid
    /// navigation state. Returns [`ScreenFlowError::NoTransition`]
    /// (without mutating) when no edge matches `from` + `event`.
    pub fn set_transition(
        &mut self,
        from: &str,
        event: &str,
        to: &str,
        kind: NavKind,
    ) -> Result<(), ScreenFlowError> {
        let Some(edge) = self
            .draft
            .transitions
            .iter_mut()
            .find(|t| t.from == from && t.event == event)
        else {
            return Err(ScreenFlowError::NoTransition {
                from: from.to_string(),
                event: event.to_string(),
            });
        };
        edge.to = to.to_string();
        edge.kind = kind;
        self.rebuild_preview_if_valid();
        Ok(())
    }

    /// Persist the draft as the saved config. A draft that fails
    /// validation blocks the write: the typed error (origin edge
    /// included) propagates and the saved config is unchanged.
    pub fn save(&mut self) -> Result<(), ScreenFlowError> {
        validate_config(&self.draft)?;
        self.saved = self.draft.clone();
        Ok(())
    }

    /// Discard the draft and reload the saved config (window
    /// "reopen"): order, destinations, selection target and preview
    /// all come from the saved document again.
    pub fn reopen(&mut self) {
        self.draft = self.saved.clone();
        if !self.draft.screens.iter().any(|s| s.id == self.selected) {
            self.selected = self.draft.root.clone();
        }
        self.preview =
            ScreenStack::new(self.draft.clone()).expect("saved screen flow always validates");
    }

    /// Rebuild the preview stack from the current draft. Err
    /// (validation) leaves the preview untouched.
    pub fn reset_preview(&mut self) -> Result<(), ScreenFlowError> {
        self.preview = ScreenStack::new(self.draft.clone())?;
        Ok(())
    }

    fn rebuild_preview_if_valid(&mut self) {
        if let Ok(stack) = ScreenStack::new(self.draft.clone()) {
            self.preview = stack;
        }
    }

    /// Drive the preview by one named key event: `escape`,
    /// `focus_next`, `focus_prev`, `activate`, `focus_loss`, or
    /// `reset` (rebuild from the draft). Anything else is a typed
    /// [`ScreenFlowError::NoTransition`] naming the top screen.
    pub fn preview_event(&mut self, event: &str) -> Result<(), ScreenFlowError> {
        match event {
            "escape" => self.preview.escape(),
            "focus_next" => {
                self.preview.move_focus(1);
                Ok(())
            }
            "focus_prev" => {
                self.preview.move_focus(-1);
                Ok(())
            }
            "activate" => self.preview.activate_focused(),
            "focus_loss" => {
                self.preview.on_focus_lost();
                Ok(())
            }
            "reset" => self.reset_preview(),
            other => Err(ScreenFlowError::NoTransition {
                from: self.preview.top().to_string(),
                event: other.to_string(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen_flow::ScreenPhase;

    fn destinations(config: &ScreenFlowConfig) -> Vec<(String, String, String, NavKind)> {
        config
            .transitions
            .iter()
            .map(|t| (t.from.clone(), t.event.clone(), t.to.clone(), t.kind))
            .collect()
    }

    /// AC1/AC2: a valid transition edit saves through the same
    /// `ScreenFlowConfig` contract the agent consumes, and the
    /// serialized roundtrip (reopen) preserves screen order and
    /// every transition destination/kind exactly.
    #[test]
    fn save_and_serialize_roundtrip_preserves_order_and_destinations() {
        let mut session = ScreenFlowSession::new();
        session
            .set_transition("settings", "escape", "playing", NavKind::PopToRoot)
            .expect("declared edge exists");
        assert!(session.dirty());
        session.save().expect("valid draft saves");

        let saved = session.saved().clone();
        let json = serde_json::to_string(&saved).expect("config serializes");
        let parsed: ScreenFlowConfig =
            serde_json::from_str(&json).expect("saved config reads back");
        assert_eq!(parsed, saved, "roundtrip is lossless");
        let screen_order: Vec<&str> = parsed.screens.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(screen_order, ["playing", "pause", "settings"]);
        assert_eq!(
            destinations(&parsed),
            vec![
                (
                    "playing".into(),
                    "escape".into(),
                    "pause".into(),
                    NavKind::Push
                ),
                (
                    "pause".into(),
                    "escape".into(),
                    "playing".into(),
                    NavKind::PopToRoot
                ),
                (
                    "settings".into(),
                    "escape".into(),
                    "playing".into(),
                    NavKind::PopToRoot
                ),
            ]
        );

        // Reopen reloads the saved document verbatim.
        session
            .set_transition("settings", "escape", "pause", NavKind::Pop)
            .ok();
        session.reopen();
        assert_eq!(session.draft(), &saved);
        assert!(!session.dirty());
    }

    /// AC3: a broken link identifies its origin edge, blocks the
    /// write (saved config untouched), and reopening discards it.
    #[test]
    fn broken_link_names_origin_and_blocks_save() {
        let mut session = ScreenFlowSession::new();
        let saved_before = session.saved().clone();
        session
            .set_transition("settings", "escape", "fantasma", NavKind::Pop)
            .expect("edge exists; the draft may be broken");

        let err = session.validation().expect_err("dangling destination");
        match &err {
            ScreenFlowError::UnknownScreen { id, context } => {
                assert_eq!(id, "fantasma");
                assert!(
                    context.contains("settings") && context.contains("escape"),
                    "origin edge named in context: {context}"
                );
            }
            other => panic!("expected UnknownScreen, got {other:?}"),
        }
        assert!(
            err.to_string().contains("settings"),
            "display names the origin: {err}"
        );

        let save_err = session.save().expect_err("broken draft must not write");
        assert_eq!(save_err, err);
        assert_eq!(session.saved(), &saved_before, "saved config untouched");

        session.reopen();
        assert_eq!(session.draft(), &saved_before);
        assert!(session.validation().is_ok());
    }

    /// AC3: pause → settings → back → resume preserves the root
    /// level under every overlay and restores the pause selection.
    #[test]
    fn pause_settings_back_resume_preserves_level_and_selection() {
        let mut session = ScreenFlowSession::new();
        session.preview_event("escape").expect("pause opens");
        assert_eq!(session.preview().screen_ids(), ["playing", "pause"]);
        assert_eq!(session.preview().phase(), ScreenPhase::Paused);
        session
            .preview_event("focus_next")
            .expect("focus settings item");
        assert_eq!(session.preview().focused_item(), Some("settings"));
        session
            .preview_event("activate")
            .expect("settings pushes over pause");
        assert_eq!(
            session.preview().screen_ids(),
            ["playing", "pause", "settings"]
        );
        assert_eq!(session.preview().phase(), ScreenPhase::Settings);

        session.preview_event("escape").expect("back to pause");
        assert_eq!(session.preview().screen_ids(), ["playing", "pause"]);
        assert_eq!(
            session.preview().focused_item(),
            Some("settings"),
            "pause selection restored exactly where the player left it"
        );

        session.preview_event("focus_prev").expect("focus resume");
        session
            .preview_event("activate")
            .expect("resume pops to root");
        assert_eq!(session.preview().screen_ids(), ["playing"]);
        assert_eq!(session.preview().phase(), ScreenPhase::Playing);
        assert_eq!(session.preview().focused_item(), None);
    }

    /// AC1: a modified-but-valid transition actually drives the
    /// preview. Settings-escape retargeted to the root
    /// (PopToRoot → playing) resumes straight from settings
    /// instead of landing back on pause as the default Pop does.
    #[test]
    fn modified_valid_transition_drives_preview() {
        let mut session = ScreenFlowSession::new();
        session
            .set_transition("settings", "escape", "playing", NavKind::PopToRoot)
            .expect("edge exists");
        session.save().expect("valid edit saves");
        session.preview_event("escape").expect("pause");
        session.preview_event("focus_next").expect("settings item");
        session.preview_event("activate").expect("settings");
        session
            .preview_event("escape")
            .expect("modified transition runs");
        assert_eq!(
            session.preview().screen_ids(),
            ["playing"],
            "modified PopToRoot resumes straight to the root level"
        );
        assert_eq!(session.preview().phase(), ScreenPhase::Playing);
        assert_eq!(session.preview().focused_item(), None);
    }

    /// AC1 selection: every declared screen is selectable; unknown
    /// ids are typed errors that keep the current selection.
    #[test]
    fn graph_selection_accepts_declared_screens_only() {
        let mut session = ScreenFlowSession::new();
        for id in ["playing", "pause", "settings"] {
            session.select(id).expect("declared screen selects");
            assert_eq!(session.selected(), id);
        }
        let err = session.select("fantasma").expect_err("unknown screen");
        assert!(matches!(
            err,
            ScreenFlowError::UnknownScreen { ref id, .. } if id == "fantasma"
        ));
        assert_eq!(session.selected(), "settings");
    }

    /// Editing an undeclared edge is a typed no-op; a broken draft
    /// never disturbs the running preview stack.
    #[test]
    fn unknown_edge_and_broken_draft_leave_state_untouched() {
        let mut session = ScreenFlowSession::new();
        let draft_before = session.draft().clone();
        let err = session
            .set_transition("pause", "open_settings", "settings", NavKind::Push)
            .expect_err("no such declared edge");
        assert!(matches!(
            err,
            ScreenFlowError::NoTransition { ref from, ref event }
                if from == "pause" && event == "open_settings"
        ));
        assert_eq!(session.draft(), &draft_before);

        session.preview_event("escape").expect("pause opens");
        session
            .set_transition("settings", "escape", "fantasma", NavKind::Pop)
            .expect("draft edit lands");
        assert_eq!(
            session.preview().screen_ids(),
            ["playing", "pause"],
            "preview keeps the last valid navigation state"
        );
        assert!(
            session.reset_preview().is_err(),
            "broken draft cannot rebuild"
        );
        assert_eq!(session.preview().screen_ids(), ["playing", "pause"]);
    }
}
