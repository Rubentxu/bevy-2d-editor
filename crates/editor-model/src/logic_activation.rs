//! Logic activation ring — records recent logic-graph activation events.
//
//! §6: Ring buffer capped at 64 entries; oldest entry evicted on overflow.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// One logic-graph node activation event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogicActivationEvent {
    /// The activated node's ID.
    pub node_id: String,
    /// Monotonic timestamp in milliseconds when this event was recorded.
    pub triggered_at_ms: u64,
    /// Optional human-readable summary of the activation payload.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payload_summary: Option<String>,
}

/// A FIFO ring buffer of [`LogicActivationEvent`] entries.
pub type LogicActivationRing = VecDeque<LogicActivationEvent>;

/// Maximum number of events retained in [`LogicActivationRing`].
pub const LOGIC_ACTIVATION_RING_CAP: usize = 64;

/// Push an event onto the ring, evicting the oldest entry if at capacity.
///
/// Returns the evicted event, if any.
pub fn ring_push(
    ring: &mut LogicActivationRing,
    event: LogicActivationEvent,
) -> Option<LogicActivationEvent> {
    let evicted = if ring.len() >= LOGIC_ACTIVATION_RING_CAP {
        ring.pop_front()
    } else {
        None
    };
    ring.push_back(event);
    evicted
}

// ─────────────────────────────────────────────────────────────────────────────
// TASK-615 (BR-06): activation explanation — a pure projection over facts
// already recorded elsewhere, never a second trace system.
//
// Inputs are the bounded activation ring above (≤ [`LOGIC_ACTIVATION_RING_CAP`]
// entries; ticks are recorded only on sensor edges, never per tick by
// default), the positional sensor facts of TASK-613
// (`SensorActivationLog`: tick/actor/emitter/node/signal, mirrored here as
// plain [`ExplainedSensorFact`] values so this crate gains no Bevy
// dependency), and the timed clip events of the playback timeline
// (marker crossings consumed once, mirrored as [`ExplainedClipFact`]).
// [`explain_activation`] mutates nothing: the same explanation can be
// re-derived on every query/export (AC3) from the bounded records.
// ─────────────────────────────────────────────────────────────────────────────

use crate::logic_graph::{
    LogicGraphAsset, LogicNodeRole, find_dangling_edge_nodes, find_duplicate_node_id,
};
use std::collections::HashSet;

/// Plain mirror of one TASK-613 `SensorActivation` record, supplied by
/// the caller at query time (tick/actor/emitter/node/signal).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExplainedSensorFact {
    /// Match tick of the step that produced the activation.
    pub tick: u64,
    /// Sensor owner (actor) name.
    pub actor_name: String,
    /// Matched target (emitter) name.
    pub emitter_name: String,
    /// Sensor node that fired.
    pub sensor_node_id: String,
    /// Downstream emit-signal id, when wired.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signal_id: Option<String>,
}

/// Plain mirror of one timed clip event (animation-marker crossing
/// that reached an `actuator.set_animation` node).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExplainedClipFact {
    /// Match tick of the timed crossing.
    pub tick: u64,
    /// Clip that was switched to.
    pub clip_name: String,
    /// Marker whose crossing timed the switch, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub marker_name: Option<String>,
    /// `actuator.set_animation` node that received the crossing.
    pub actuator_node_id: String,
}

/// One graph connection (`from_node.from_port → to_node.to_port`) on
/// the explained sensor → condition → actuator path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExplainedEdge {
    /// Source node id.
    pub from_node: String,
    /// Source port id.
    pub from_port: String,
    /// Target node id.
    pub to_node: String,
    /// Target port id.
    pub to_port: String,
}

/// Why a downstream condition node did not fire at the selected tick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExplainedFalseCondition {
    /// Condition node that stayed false.
    pub node_id: String,
    /// Its node type (e.g. `controller.compare`).
    pub node_type_id: String,
    /// Human-readable reason derived from the recorded facts.
    pub reason: String,
}

/// The explanation of one selected activation tick/event (TASK-615):
/// the highlighted sub-graph plus the human-readable chain
/// sensor → condition → output → effect. Serializes to the exact
/// JSON the editor export downloads (AC3: same explanation by query).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogicExplanation {
    /// Graph asset the explanation belongs to.
    pub asset_id: String,
    /// Node whose activation was selected.
    pub selected_node_id: String,
    /// Ring timestamp of the selected activation, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub triggered_at_ms: Option<u64>,
    /// Match tick of the sensor fact for the selected node, when the
    /// caller supplied TASK-613 records.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tick: Option<u64>,
    /// `"<node_type> '<node_id>'"` labels from the selected node down
    /// the first path that reaches an actuator (or just the selected
    /// node when no actuator is downstream).
    pub chain: Vec<String>,
    /// Nodes to highlight for the selected tick (selected + downstream).
    pub highlighted_node_ids: Vec<String>,
    /// Connections to highlight for the selected tick.
    pub highlighted_edges: Vec<ExplainedEdge>,
    /// Downstream conditions that stayed false at this tick.
    pub false_conditions: Vec<ExplainedFalseCondition>,
    /// Structural defects (dangling endpoints, duplicate ids).
    pub invalid_connections: Vec<String>,
    /// Reached actuator effects (movement, signal, clip change).
    pub effects: Vec<String>,
}

impl LogicExplanation {
    /// Serialize this explanation exactly as the export query returns it.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }
}

fn node_label(asset: &LogicGraphAsset, node_id: &str) -> String {
    match asset.nodes.iter().find(|n| n.node_id.as_str() == node_id) {
        Some(n) => format!("{} '{}'", n.node_type_id.as_str(), node_id),
        None => format!("unknown node '{}'", node_id),
    }
}

fn is_condition_node(node_type: &str) -> bool {
    matches!(
        node_type,
        "controller.compare" | "controller.if" | "controller.and" | "controller.gate"
    )
}

/// Explain one selected activation without recording anything new.
///
/// `events` is the bounded activation ring (or any slice of it);
/// `triggered_at_ms` pins the selection to one ring entry when given.
/// Downstream highlight follows asset edges from the selected node.
/// A condition node on that path with no ring entry at the selected
/// time is reported as a false condition with its authored
/// operator/threshold fields when present. Structural defects
/// (dangling endpoints, duplicate ids — the same facts
/// `validate_logic_graph` reports) are listed as invalid connections.
/// Clip effects are de-duplicated by (actuator, clip, tick): a timed
/// marker crossing changes the clip once, however often its fact is
/// presented to this projection (AC2 consumed-once rule).
pub fn explain_activation(
    asset: &LogicGraphAsset,
    events: &[LogicActivationEvent],
    selected_node_id: &str,
    triggered_at_ms: Option<u64>,
    sensor_facts: &[ExplainedSensorFact],
    clip_facts: &[ExplainedClipFact],
) -> LogicExplanation {
    let known: HashSet<&str> = asset.nodes.iter().map(|n| n.node_id.as_str()).collect();
    let selected_event = events.iter().find(|e| {
        e.node_id == selected_node_id && triggered_at_ms.is_none_or(|ms| e.triggered_at_ms == ms)
    });
    let at_ms = selected_event
        .map(|e| e.triggered_at_ms)
        .or(triggered_at_ms);
    let tick = sensor_facts
        .iter()
        .find(|f| f.sensor_node_id == selected_node_id)
        .map(|f| f.tick);

    // Downstream highlight: BFS from the selected node over edges
    // whose endpoints both exist, in asset edge order.
    let mut highlighted: Vec<String> = vec![selected_node_id.to_string()];
    let mut seen: HashSet<String> = highlighted.iter().cloned().collect();
    let mut highlighted_edges = Vec::new();
    let mut frontier = vec![selected_node_id.to_string()];
    while let Some(current) = frontier.first().cloned() {
        frontier.remove(0);
        for edge in &asset.edges {
            if edge.from_node.as_str() != current || !known.contains(edge.to_node.as_str()) {
                continue;
            }
            highlighted_edges.push(ExplainedEdge {
                from_node: edge.from_node.as_str().to_string(),
                from_port: edge.from_port.as_str().to_string(),
                to_node: edge.to_node.as_str().to_string(),
                to_port: edge.to_port.as_str().to_string(),
            });
            if seen.insert(edge.to_node.as_str().to_string()) {
                highlighted.push(edge.to_node.as_str().to_string());
                frontier.push(edge.to_node.as_str().to_string());
            }
        }
    }

    // Chain: first path (in highlight order) from the selected node
    // to an actuator; falls back to the selected node alone.
    let mut chain = vec![node_label(asset, selected_node_id)];
    for target in &highlighted {
        if target == selected_node_id {
            continue;
        }
        let node = asset.nodes.iter().find(|n| n.node_id.as_str() == target);
        let is_actuator = node.is_some_and(|n| {
            n.role == LogicNodeRole::Actuator || n.node_type_id.as_str().starts_with("actuator.")
        });
        if !is_actuator {
            continue;
        }
        // Reconstruct one concrete path selected → … → target.
        let mut path = vec![target.clone()];
        let mut cursor = target.clone();
        while cursor != selected_node_id {
            match highlighted_edges.iter().find(|e| e.to_node == cursor) {
                Some(e) => {
                    cursor = e.from_node.clone();
                    path.push(cursor.clone());
                }
                None => break,
            }
        }
        path.reverse();
        if path.first().map(String::as_str) == Some(selected_node_id) {
            chain = path.iter().map(|id| node_label(asset, id)).collect();
        }
        break;
    }

    // False conditions: downstream condition nodes with no ring entry
    // at the selected time produced no output for this tick.
    let sensor_fact = sensor_facts
        .iter()
        .find(|f| f.sensor_node_id == selected_node_id);
    let mut false_conditions = Vec::new();
    for id in &highlighted {
        if id == selected_node_id {
            continue;
        }
        let Some(node) = asset.nodes.iter().find(|n| n.node_id.as_str() == id) else {
            continue;
        };
        if !is_condition_node(node.node_type_id.as_str()) {
            continue;
        }
        let fired = events
            .iter()
            .any(|e| e.node_id == *id && at_ms.is_none_or(|ms| e.triggered_at_ms == ms));
        if fired {
            continue;
        }
        let mut reason = format!(
            "{} '{}' recorded no activation at the selected tick",
            node.node_type_id.as_str(),
            id
        );
        if let Some(fact) = sensor_fact {
            reason.push_str(&format!(
                "; upstream sensor fired for actor '{}' from emitter '{}' at tick {} but the condition stayed false",
                fact.actor_name, fact.emitter_name, fact.tick
            ));
        }
        for key in ["operator", "threshold"] {
            if let Some(v) = node.field_values.get(key) {
                reason.push_str(&format!("; authored {}={}", key, v));
            }
        }
        false_conditions.push(ExplainedFalseCondition {
            node_id: id.clone(),
            node_type_id: node.node_type_id.as_str().to_string(),
            reason,
        });
    }

    // Invalid connections: dangling endpoints and duplicate ids over
    // the whole asset (the selected path cannot traverse them).
    let mut invalid_connections: Vec<String> = find_dangling_edge_nodes(asset)
        .iter()
        .map(|id| format!("edge references undefined node '{}'", id.as_str()))
        .collect();
    for dup in find_duplicate_node_id(asset) {
        invalid_connections.push(format!("duplicate node id '{}'", dup.as_str()));
    }

    // Effects of reached actuators; clip changes de-duplicated so a
    // timed marker crossing is explained as exactly one clip change.
    let mut effects = Vec::new();
    let mut seen_clip: HashSet<(String, String, u64)> = HashSet::new();
    for id in &highlighted {
        let Some(node) = asset.nodes.iter().find(|n| n.node_id.as_str() == id) else {
            continue;
        };
        let ty = node.node_type_id.as_str();
        if node.role != LogicNodeRole::Actuator && !ty.starts_with("actuator.") {
            continue;
        }
        match ty {
            "actuator.set_animation" => {
                let clip = node
                    .field_values
                    .get("clip")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let facts: Vec<&ExplainedClipFact> = clip_facts
                    .iter()
                    .filter(|f| f.actuator_node_id == *id)
                    .collect();
                if facts.is_empty() {
                    effects.push(format!(
                        "actuator.set_animation '{}' would change clip to '{}' when fired (no clip event recorded at this tick)",
                        id, clip
                    ));
                }
                for fact in facts {
                    if seen_clip.insert((id.clone(), fact.clip_name.clone(), fact.tick)) {
                        let marker = fact
                            .marker_name
                            .as_deref()
                            .map(|m| format!(" via marker '{}'", m))
                            .unwrap_or_default();
                        effects.push(format!(
                            "clip change to '{}' once{} at tick {} (actuator '{}')",
                            fact.clip_name, marker, fact.tick, id
                        ));
                    }
                }
            }
            "actuator.emit_signal" => {
                let signal = node
                    .field_values
                    .get("signal_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                effects.push(format!(
                    "actuator.emit_signal '{}' emits signal '{}'",
                    id, signal
                ));
            }
            _ => effects.push(format!("{} '{}' reached", ty, id)),
        }
    }

    LogicExplanation {
        asset_id: asset.asset_id.clone(),
        selected_node_id: selected_node_id.to_string(),
        triggered_at_ms: at_ms,
        tick,
        chain,
        highlighted_node_ids: highlighted,
        highlighted_edges,
        false_conditions,
        invalid_connections,
        effects,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic_graph::{LogicEdge, LogicNode, NodeId, NodeTypeId, PortId};

    fn node(id: &str, role: LogicNodeRole, ty: &str, fields: serde_json::Value) -> LogicNode {
        LogicNode {
            node_id: NodeId::new(id),
            role,
            node_type_id: NodeTypeId::new(ty),
            field_values: fields,
            controller_id: None,
        }
    }

    fn edge(from: &str, fp: &str, to: &str, tp: &str) -> LogicEdge {
        LogicEdge {
            from_node: NodeId::new(from),
            from_port: PortId::new(fp),
            to_node: NodeId::new(to),
            to_port: PortId::new(tp),
        }
    }

    /// Reference case (TASK-615): collision sensor → compare →
    /// set_animation("land"), plus a dangling invalid connection.
    fn landing_asset() -> LogicGraphAsset {
        LogicGraphAsset {
            asset_id: "landing".into(),
            nodes: vec![
                node(
                    "s1",
                    LogicNodeRole::Sensor,
                    "sensor.collision",
                    serde_json::json!({}),
                ),
                node(
                    "cmp",
                    LogicNodeRole::Controller,
                    "controller.compare",
                    serde_json::json!({ "operator": ">", "threshold": 0.5 }),
                ),
                node(
                    "land",
                    LogicNodeRole::Actuator,
                    "actuator.set_animation",
                    serde_json::json!({ "clip": "land" }),
                ),
            ],
            edges: vec![
                edge("s1", "value", "cmp", "a"),
                edge("cmp", "condition", "land", "trigger"),
                edge("cmp", "condition", "ghost", "trigger"),
            ],
            ..Default::default()
        }
    }

    fn landing_facts() -> (Vec<ExplainedSensorFact>, Vec<ExplainedClipFact>) {
        (
            vec![ExplainedSensorFact {
                tick: 7,
                actor_name: "Player".into(),
                emitter_name: "Ground".into(),
                sensor_node_id: "s1".into(),
                signal_id: None,
            }],
            // The same timed landing marking presented twice: the
            // consumed-once rule must still explain ONE clip change.
            vec![
                ExplainedClipFact {
                    tick: 7,
                    clip_name: "land".into(),
                    marker_name: Some("touchdown".into()),
                    actuator_node_id: "land".into(),
                },
                ExplainedClipFact {
                    tick: 7,
                    clip_name: "land".into(),
                    marker_name: Some("touchdown".into()),
                    actuator_node_id: "land".into(),
                },
            ],
        )
    }

    #[test]
    fn explains_tick_highlight_false_condition_invalid_and_one_clip_change() {
        let asset = landing_asset();
        // Only the sensor fired at 100ms; the compare is absent (false).
        let events = vec![LogicActivationEvent {
            node_id: "s1".into(),
            triggered_at_ms: 100,
            payload_summary: Some("v1".into()),
        }];
        let (sensors, clips) = landing_facts();
        let ex = explain_activation(&asset, &events, "s1", Some(100), &sensors, &clips);

        assert_eq!(ex.tick, Some(7));
        assert_eq!(ex.triggered_at_ms, Some(100));
        assert_eq!(
            ex.highlighted_node_ids,
            vec!["s1".to_string(), "cmp".to_string(), "land".to_string()]
        );
        assert_eq!(ex.highlighted_edges.len(), 2);
        assert_eq!(ex.highlighted_edges[0].from_node, "s1");
        assert_eq!(ex.highlighted_edges[1].to_node, "land");
        assert_eq!(
            ex.chain,
            vec![
                "sensor.collision 's1'".to_string(),
                "controller.compare 'cmp'".to_string(),
                "actuator.set_animation 'land'".to_string(),
            ]
        );
        assert_eq!(ex.false_conditions.len(), 1);
        assert_eq!(ex.false_conditions[0].node_id, "cmp");
        assert!(ex.false_conditions[0].reason.contains("no activation"));
        assert!(ex.false_conditions[0].reason.contains("Player"));
        assert!(ex.false_conditions[0].reason.contains("Ground"));
        assert!(ex.false_conditions[0].reason.contains("operator"));
        assert!(ex.false_conditions[0].reason.contains("0.5"));
        assert_eq!(ex.invalid_connections.len(), 1);
        assert!(ex.invalid_connections[0].contains("ghost"));
        let clip_effects: Vec<&String> = ex
            .effects
            .iter()
            .filter(|e| e.contains("clip change"))
            .collect();
        assert_eq!(
            clip_effects.len(),
            1,
            "one clip change, got {:?}",
            ex.effects
        );
        assert!(clip_effects[0].contains("'land'"));
        assert!(clip_effects[0].contains("touchdown"));
        // Export by query: same explanation serializes deterministically.
        let json = ex.to_json().unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed["asset_id"], "landing");
        assert_eq!(parsed["tick"], 7);
        assert_eq!(parsed["highlighted_node_ids"][2], "land");
    }

    #[test]
    fn fired_condition_is_not_explained_as_false() {
        let asset = landing_asset();
        let events = vec![
            LogicActivationEvent {
                node_id: "s1".into(),
                triggered_at_ms: 100,
                payload_summary: None,
            },
            LogicActivationEvent {
                node_id: "cmp".into(),
                triggered_at_ms: 100,
                payload_summary: None,
            },
        ];
        let (sensors, clips) = landing_facts();
        let ex = explain_activation(&asset, &events, "s1", Some(100), &sensors, &clips);
        assert!(ex.false_conditions.is_empty(), "{:?}", ex.false_conditions);
    }

    #[test]
    fn explanation_query_records_nothing_and_ring_stays_bounded() {
        let asset = landing_asset();
        let mut ring: LogicActivationRing = VecDeque::new();
        for i in 0..100u64 {
            ring_push(
                &mut ring,
                LogicActivationEvent {
                    node_id: format!("n{i}"),
                    triggered_at_ms: i,
                    payload_summary: None,
                },
            );
        }
        assert_eq!(ring.len(), LOGIC_ACTIVATION_RING_CAP);
        let events: Vec<LogicActivationEvent> = ring.iter().cloned().collect();
        let _ = explain_activation(&asset, &events, "s1", None, &[], &[]);
        // Query-only (AC3): explaining neither grows nor rewrites the ring.
        assert_eq!(ring.len(), LOGIC_ACTIVATION_RING_CAP);
        assert_eq!(ring.front().unwrap().node_id, "n36");
    }
}
