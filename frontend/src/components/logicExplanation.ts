/**
 * logicExplanation — TASK-615 (BR-06): pure structural projection of the
 * bounded logic activation ring onto the open graph.
 *
 * This mirrors `editor_model::logic_activation::explain_activation`
 * (the canonical Rust projection tested with the reference case:
 * invalid connection + false condition + landing clip event) for
 * the parts the editor can know locally: the graph document and the
 * ring events polled through `useLogicActivation`. The editor holds
 * no SensorActivationLog / clip-timeline facts, so explanations here
 * never invent actor/emitter/tick values the Rust query adds when
 * those records are supplied; clip effects state the authored clip
 * that fires when the actuator is reached.
 *
 * Query-only (AC3): nothing is recorded by explaining — the ring is
 * capped at 64 edge-triggered entries, never one per tick by default.
 */
import type { LogicGraphAsset } from "../hooks/useLogicGraph";
import type { LogicActivationEvent } from "../hooks/useLogicActivation";

export interface ExplainedEdge {
  from_node: string;
  from_port: string;
  to_node: string;
  to_port: string;
}

export interface ExplainedFalseCondition {
  node_id: string;
  node_type_id: string;
  reason: string;
}

export interface LogicExplanation {
  asset_id: string;
  selected_node_id: string;
  triggered_at_ms?: number;
  chain: string[];
  highlighted_node_ids: string[];
  highlighted_edges: ExplainedEdge[];
  false_conditions: ExplainedFalseCondition[];
  invalid_connections: string[];
  effects: string[];
}

const CONDITION_TYPES = new Set([
  "controller.compare",
  "controller.if",
  "controller.and",
  "controller.gate",
]);

function label(graph: LogicGraphAsset, nodeId: string): string {
  const node = graph.nodes.find((n) => n.node_id === nodeId);
  return node ? `${node.node_type_id} '${nodeId}'` : `unknown node '${nodeId}'`;
}

export function explainActivation(
  graph: LogicGraphAsset,
  events: LogicActivationEvent[],
  selectedNodeId: string,
  triggeredAtMs?: number,
): LogicExplanation {
  const known = new Set(graph.nodes.map((n) => n.node_id));
  const selected = events.find(
    (e) =>
      e.node_id === selectedNodeId &&
      (triggeredAtMs === undefined || e.triggered_at_ms === triggeredAtMs),
  );
  const atMs = selected?.triggered_at_ms ?? triggeredAtMs;

  // Downstream highlight: BFS over edges with both endpoints known.
  const highlightedNodeIds: string[] = [selectedNodeId];
  const seen = new Set(highlightedNodeIds);
  const highlightedEdges: ExplainedEdge[] = [];
  const frontier: string[] = [selectedNodeId];
  while (frontier.length > 0) {
    const current = frontier.shift() as string;
    for (const edge of graph.edges) {
      if (edge.from_node !== current || !known.has(edge.to_node)) continue;
      highlightedEdges.push({ ...edge });
      if (!seen.has(edge.to_node)) {
        seen.add(edge.to_node);
        highlightedNodeIds.push(edge.to_node);
        frontier.push(edge.to_node);
      }
    }
  }

  // Chain: first concrete path from the selected node to an actuator.
  let chain: string[] = [label(graph, selectedNodeId)];
  for (const target of highlightedNodeIds) {
    if (target === selectedNodeId) continue;
    const node = graph.nodes.find((n) => n.node_id === target);
    const isActuator =
      node?.role === "actuator" || node?.node_type_id.startsWith("actuator.");
    if (!isActuator) continue;
    const path: string[] = [target];
    let cursor = target;
    while (cursor !== selectedNodeId) {
      const edge = highlightedEdges.find((e) => e.to_node === cursor);
      if (!edge) break;
      cursor = edge.from_node;
      path.push(cursor);
    }
    path.reverse();
    if (path[0] === selectedNodeId) chain = path.map((id) => label(graph, id));
    break;
  }

  // False conditions: downstream condition nodes with no ring entry
  // at the selected time stayed false for this tick.
  const falseConditions: ExplainedFalseCondition[] = [];
  for (const id of highlightedNodeIds) {
    if (id === selectedNodeId) continue;
    const node = graph.nodes.find((n) => n.node_id === id);
    if (!node || !CONDITION_TYPES.has(node.node_type_id)) continue;
    const fired = events.some(
      (e) =>
        e.node_id === id && (atMs === undefined || e.triggered_at_ms === atMs),
    );
    if (fired) continue;
    let reason = `${node.node_type_id} '${id}' recorded no activation at the selected tick; the condition stayed false`;
    for (const key of ["operator", "threshold"]) {
      const v = node.field_values?.[key];
      if (v !== undefined) reason += `; authored ${key}=${JSON.stringify(v)}`;
    }
    falseConditions.push({
      node_id: id,
      node_type_id: node.node_type_id,
      reason,
    });
  }

  // Invalid connections: dangling endpoints + duplicate node ids.
  const invalidConnections: string[] = [];
  for (const edge of graph.edges) {
    if (!known.has(edge.from_node)) {
      invalidConnections.push(
        `edge references undefined node '${edge.from_node}'`,
      );
    }
    if (!known.has(edge.to_node)) {
      invalidConnections.push(
        `edge references undefined node '${edge.to_node}'`,
      );
    }
  }
  const idCounts = new Map<string, number>();
  for (const n of graph.nodes)
    idCounts.set(n.node_id, (idCounts.get(n.node_id) ?? 0) + 1);
  for (const [id, count] of idCounts) {
    if (count > 1) invalidConnections.push(`duplicate node id '${id}'`);
  }

  // Effects of reached actuators (authored fields only — this layer
  // records no clip/sensor facts of its own).
  const effects: string[] = [];
  for (const id of highlightedNodeIds) {
    const node = graph.nodes.find((n) => n.node_id === id);
    if (!node) continue;
    const ty = node.node_type_id;
    if (node.role !== "actuator" && !ty.startsWith("actuator.")) continue;
    if (ty === "actuator.set_animation") {
      const clip = String(node.field_values?.clip ?? "");
      effects.push(
        `actuator.set_animation '${id}' would change clip to '${clip}' when fired (no clip event recorded at this tick)`,
      );
    } else if (ty === "actuator.emit_signal") {
      effects.push(
        `actuator.emit_signal '${id}' emits signal '${String(node.field_values?.signal_id ?? "")}'`,
      );
    } else {
      effects.push(`${ty} '${id}' reached`);
    }
  }

  return {
    asset_id: graph.asset_id,
    selected_node_id: selectedNodeId,
    ...(atMs !== undefined ? { triggered_at_ms: atMs } : {}),
    chain,
    highlighted_node_ids: highlightedNodeIds,
    highlighted_edges: highlightedEdges,
    false_conditions: falseConditions,
    invalid_connections: [...new Set(invalidConnections)],
    effects,
  };
}
