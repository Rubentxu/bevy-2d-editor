//! Logic domain (TASK-339): per-logic-graph state and the logic activation
//! ring live here, behind [`LogicDomain`].
//!
//! The activation ring used to be a loose `EditorSession` field next to the
//! logic map; folding it into this domain is the TASK-339 AC2 example
//! change — logic-session state changed without touching the scene, asset,
//! or runtime domains.
//!
//! `EditorSession` only composes one `LogicDomain`; the
//! [`LogicSessionPort`](editor_model::LogicSessionPort) impl below delegates
//! straight to this domain.

use std::collections::{BTreeMap, VecDeque};

use editor_model::ids::DocumentPath;
use editor_model::logic_activation::{ring_push, LogicActivationEvent, LogicActivationRing};
use editor_model::LogicSessionPort;

use crate::session::{EditorSession, LocalLogicSessionState};

/// Logic domain aggregate: per-logic-graph map plus the activation ring
/// (capped at `LOGIC_ACTIVATION_RING_CAP` entries, §6).
#[derive(Debug, Default)]
pub(crate) struct LogicDomain {
    states: BTreeMap<DocumentPath, LocalLogicSessionState>,
    activation_ring: LogicActivationRing,
}

impl LogicDomain {
    /// Construct an empty logic domain with the activation ring
    /// pre-allocated at capacity.
    pub(crate) fn new() -> Self {
        Self {
            states: BTreeMap::new(),
            activation_ring: VecDeque::with_capacity(
                editor_model::logic_activation::LOGIC_ACTIVATION_RING_CAP,
            ),
        }
    }

    /// Per-logic-graph state for `path`, created on first write (idempotent).
    pub(crate) fn state_mut(&mut self, path: &DocumentPath) -> &mut LocalLogicSessionState {
        self.states
            .entry(path.clone())
            .or_insert_with(LocalLogicSessionState::default)
    }

    /// Per-logic-graph state for `path` without creating it.
    pub(crate) fn state(&self, path: &DocumentPath) -> Option<&LocalLogicSessionState> {
        self.states.get(path)
    }

    /// The logic activation ring.
    pub(crate) fn ring(&self) -> &LogicActivationRing {
        &self.activation_ring
    }

    /// Mutable access to the logic activation ring (port surface).
    pub(crate) fn ring_mut(&mut self) -> &mut LogicActivationRing {
        &mut self.activation_ring
    }

    /// Number of events currently in the activation ring.
    pub(crate) fn ring_len(&self) -> usize {
        self.activation_ring.len()
    }

    /// Push an event onto the ring, evicting the oldest if at cap.
    pub(crate) fn push_activation(&mut self, event: LogicActivationEvent) {
        ring_push(&mut self.activation_ring, event);
    }
}

impl LogicSessionPort for EditorSession {
    fn logic_state_mut(&mut self, path: &DocumentPath) -> &mut editor_model::LogicSessionState {
        self.logic.state_mut(path)
    }

    fn logic_state(&self, path: &DocumentPath) -> Option<&editor_model::LogicSessionState> {
        self.logic.state(path)
    }

    fn logic_activation_ring_mut(
        &mut self,
    ) -> &mut VecDeque<editor_model::logic_activation::LogicActivationEvent> {
        self.logic.ring_mut()
    }

    fn logic_activation_ring(
        &self,
    ) -> &VecDeque<editor_model::logic_activation::LogicActivationEvent> {
        self.logic.ring()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logic_domain_ring_evicts_oldest_at_cap() {
        let mut domain = LogicDomain::new();
        let cap = editor_model::logic_activation::LOGIC_ACTIVATION_RING_CAP;
        for i in 0..=cap as u64 {
            domain.push_activation(LogicActivationEvent {
                node_id: format!("n{i}"),
                triggered_at_ms: i,
                payload_summary: None,
            });
        }
        assert_eq!(domain.ring_len(), cap);
        assert_eq!(domain.ring().front().expect("ring non-empty").node_id, "n1");
    }

    #[test]
    fn logic_domain_states_are_per_path() {
        let mut domain = LogicDomain::new();
        let a = DocumentPath::new("graph-a.json");
        let b = DocumentPath::new("graph-b.json");
        domain.state_mut(&a);
        assert!(domain.state(&a).is_some());
        assert!(domain.state(&b).is_none());
    }
}
