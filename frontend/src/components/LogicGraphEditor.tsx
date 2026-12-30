import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type MouseEvent as ReactMouseEvent,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import {
  ReactFlow,
  Background,
  Controls,
  MiniMap,
  Handle,
  Position,
  type Node,
  type NodeProps,
  type NodeTypes,
  type NodeChange,
  type Edge,
  type EdgeChange,
  type Connection,
  useNodesState,
  useEdgesState,
  useNodes,
  useReactFlow,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";

import {
  useLogicGraph,
  getLastValidReadGraph,
  toRFNodes,
  toRFEdges,
  type LogicGraphAsset,
  type RFNodePort,
} from "../hooks/useLogicGraph";
import {
  peekPendingBoundLogicOpen,
  clearPendingBoundLogicOpen,
} from "../services/logic-graphs";
import RecipePicker from "./RecipePicker";
import { getNodeFieldSpecs, type NodeFieldSpec } from "./logicNodeFields";
import { useLogicActivation } from "../hooks/useLogicActivation";
import { explainActivation, type LogicExplanation } from "./logicExplanation";
import {
  createHookRuntime,
  demoTransitionDocument,
  pointLabel,
  validateDocument,
  type EvalContext,
} from "./transitionHooks";

interface LogicGraphEditorProps {
  editorMode: "scene" | "asset-authoring" | "logic";
}

/**
 * Palette item for the node palette.
 */
interface PaletteItem {
  nodeTypeId: string;
  displayName: string;
  role: string;
  category: string;
}

function toPorts(value: unknown): RFNodePort[] {
  if (!Array.isArray(value)) return [];
  const ports: RFNodePort[] = [];
  for (const entry of value) {
    if (typeof entry !== "object" || entry === null) continue;
    const record = entry as Record<string, unknown>;
    if (typeof record.port_id !== "string") continue;
    ports.push({
      port_id: record.port_id,
      value_type:
        typeof record.value_type === "string" ? record.value_type : "",
      display_name:
        typeof record.display_name === "string"
          ? record.display_name
          : record.port_id,
    });
  }
  return ports;
}

/**
 * Minimal React Flow node view (TASK-67): label plus one handle per
 * descriptor port, so edges can be drawn by dragging between handles
 * and existing edges render against real handle ids. Input handles sit
 * on the left edge, output handles on the right edge.
 */
function LogicNodeView({ id, data }: NodeProps) {
  const label = typeof data.label === "string" ? data.label : id;
  const inputs = toPorts(data.inputs);
  const outputs = toPorts(data.outputs);
  const explained = data.explained === true;
  const incompatible = data.compatible === false;
  return (
    <div
      data-testid={`logic-node-${id}`}
      data-explained={explained ? "true" : undefined}
      data-incompatible={incompatible ? "true" : undefined}
      style={{
        minWidth: 120,
        padding: "6px 10px",
        // TASK-615: nodes on the explained activation path stand out
        // from the plain authoring paint.
        border: explained ? "2px solid #d97706" : "1px solid #999",
        borderRadius: 6,
        background: explained ? "#fef3c7" : "#fff",
        fontSize: 12,
      }}
    >
      <div style={{ fontWeight: 600 }}>{label}</div>
      {inputs.map((port, idx) => (
        <Handle
          key={`in-${port.port_id}`}
          type="target"
          position={Position.Left}
          id={port.port_id}
          style={{
            top: `${((idx + 1) * 100) / (inputs.length + 1)}%`,
          }}
        />
      ))}
      {outputs.map((port, idx) => (
        <Handle
          key={`out-${port.port_id}`}
          type="source"
          position={Position.Right}
          id={port.port_id}
          style={{
            top: `${((idx + 1) * 100) / (outputs.length + 1)}%`,
          }}
        />
      ))}
    </div>
  );
}

const logicNodeTypes: NodeTypes = {
  logicNode: LogicNodeView as NodeTypes[string],
};

/**
 * Re-frame the canvas whenever the node count changes (TASK-67).
 * React Flow's initial `fitView` runs before any node exists (the
 * graph loads/adds nodes afterwards), leaving later nodes off-pane in
 * narrow dock slots; fitting on count change keeps every node — and
 * its handles — inside the settled pane.
 *
 * TASK-780 (AC1): when the editor returns to a graph whose viewport
 * the user framed earlier in this page session (`skipFit`), the
 * saved framing wins — re-fitting on mount would discard the exact
 * encuadre AC1 requires preserving across the round trip.
 */
function FitOnNodeCount({ skipFit }: { skipFit: boolean }) {
  const nodes = useNodes();
  const { fitView } = useReactFlow();
  const fittedCount = useRef(0);
  useEffect(() => {
    if (nodes.length > 0 && nodes.length !== fittedCount.current) {
      fittedCount.current = nodes.length;
      if (!skipFit) {
        fitView({ padding: 0.15, duration: 0 });
      }
    }
  }, [nodes.length, fitView, skipFit]);
  return null;
}

/**
 * TASK-780 (AC1): bring the sensor→actuator path of the selected
 * activation on-screen. Highlighting alone (TASK-615) does not
 * "lead" anywhere when the framed viewport excludes the chain, so
 * selecting a tick fits the explained nodes into view.
 */
function CenterOnExplainedNodes({ nodeIds }: { nodeIds: string[] }) {
  const { fitView } = useReactFlow();
  const key = nodeIds.join(",");
  const centeredKey = useRef("");
  useEffect(() => {
    if (key !== "" && key !== centeredKey.current) {
      centeredKey.current = key;
      fitView({
        nodes: nodeIds.map((id) => ({ id })),
        padding: 0.25,
        duration: 250,
      });
    }
  }, [key, nodeIds, fitView]);
  return null;
}

interface LogicViewport {
  x: number;
  y: number;
  zoom: number;
}

interface LogicViewSnapshot {
  selectedNodeId: string | null;
  viewport: LogicViewport | null;
}

/**
 * TASK-780 (AC1): per-asset view snapshots for this page session.
 * The editor mounts only in logic mode, so leaving for Scene/Play
 * unmounts it and React Flow state (selection, framing) with it.
 * Snapshots keyed by asset_id let the return visit restore the
 * selected node and the viewport instead of starting blank-fitted.
 */
const logicViewSnapshots = new Map<string, LogicViewSnapshot>();

/**
 * TASK-780 (AC3): the last graph a successful bridge READ returned
 * (`getLastValidReadGraph` in useLogicGraph, module-level there so
 * it survives the mode-switch unmount). A degraded bridge clears
 * the shared payload (TASK-495 unavailable lane); without this,
 * the editor could only fall back to the picker and the valid
 * graph the user was editing would vanish from view. Activation
 * publishes deliberately do not latch (TASK-595 race).
 */

function errorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

/**
 * View-only React Flow editor for logic graphs.
 *
 * RF1: Initial mount reads from WASM via useLogicGraph
 * RF2: Drag-connect dispatches ConnectPorts via dispatch
 * RF3: Page reload restores graph from WASM (no local durable state)
 * TASK-67: palette entries are real buttons (keyboard operable),
 * clicking/adding selects the node and opens its field inspector,
 * which saves through SetNodeField on the same dispatch channel.
 * Connect/add/field failures surface in a role="alert" banner.
 * TASK-81: deleting a node (inspector button or Delete key) dispatches
 * RemoveNode and disconnecting a selected edge (toolbar button or
 * Delete key) dispatches DisconnectPorts — both on the same dispatch
 * channel, never local-only React Flow removals. Undo/redo buttons
 * (and Ctrl/Cmd+Z) restore both. Open/create failures from the recipe
 * picker surface in the same visible banner.
 * TASK-131: the surface is mounted from the right outline dock, but a
 * ~320px strip cannot host a graph editor (TASK-129 D2). When the
 * center dock viewport exists, the whole surface (recipe picker or
 * graph) portals into it — the same createPortal escape FloatingPanel
 * uses — so the palette, canvas and node inspector lay out side by
 * side at center width instead of squeezing into the dock strip. The
 * dock headers, document tabs and status bar stay reachable (the
 * portal only covers the center canvas area), so exiting Logic mode
 * still goes through the normal tab/mode switching. When no center
 * viewport is mounted (compact layout's Outline tab), the surface
 * renders in place in the dock as before.
 */
export default function LogicGraphEditor({
  editorMode,
}: LogicGraphEditorProps) {
  const {
    graph,
    logState,
    descriptors,
    health,
    dispatch,
    undo,
    redo,
    createDefault,
    open,
    refresh,
    refreshGraph,
    refreshLogState,
    refreshDescriptors,
  } = useLogicGraph();

  // TASK-780 (AC3): last read-backed graph (see getLastValidReadGraph).
  const lastValidLogicGraph = getLastValidReadGraph();

  const degradedPreserved =
    graph === null &&
    health.graph.status !== "available" &&
    lastValidLogicGraph !== null;
  const displayGraph: LogicGraphAsset | null =
    graph ?? (degradedPreserved ? lastValidLogicGraph : null);
  const editingPaused = degradedPreserved;

  // TASK-780 (AC1): capture this mount's preserved viewport the
  // first time an asset appears (render-phase ref write, the same
  // pattern as the selection mirrors below) so React Flow can take
  // it as defaultViewport synchronously at mount — an effect would
  // run after FitOnNodeCount already re-fitted the canvas.
  const preservedViewportRef = useRef<LogicViewport | null>(null);
  const preservedForRef = useRef<string | null>(null);
  const activeAssetIdRef = useRef<string | null>(null);
  activeAssetIdRef.current = displayGraph?.asset_id ?? null;
  if (
    displayGraph !== null &&
    preservedForRef.current !== displayGraph.asset_id
  ) {
    preservedForRef.current = displayGraph.asset_id;
    preservedViewportRef.current =
      logicViewSnapshots.get(displayGraph.asset_id)?.viewport ?? null;
  }
  const preservedViewport = preservedViewportRef.current;

  const saveViewport = useCallback((viewport: LogicViewport) => {
    const assetId = activeAssetIdRef.current;
    if (assetId === null) return;
    const snapshot = logicViewSnapshots.get(assetId) ?? {
      selectedNodeId: null,
      viewport: null,
    };
    snapshot.viewport = viewport;
    logicViewSnapshots.set(assetId, snapshot);
  }, []);

  // TASK-780 (AC1): selected-node restore/save live further below,
  // next to the selection state they read and write.

  // TASK-615 (BR-06): bounded activation ring (edge-triggered, ≤64)
  // polled from WASM; selecting one entry explains that tick on the
  // canvas. Explaining records nothing (AC3 query-only).
  const { events: activationEvents } = useLogicActivation();
  const [explainedTick, setExplainedTick] = useState<{
    nodeId: string;
    triggeredAtMs: number;
  } | null>(null);

  const [nodes, setNodes, onNodesChange] = useNodesState([] as Node[]);
  const [edges, setEdges, onEdgesChange] = useEdgesState([] as Edge[]);

  // RecipePicker state: show picker first until a recipe or blank is chosen
  const [pickerDone, setPickerDone] = useState(false);

  // TASK-156: arriving via "Open Logic" on a bound entity loads that
  // entity's graph into the backend slot and marks it pending (see
  // services/logic-graphs). When the mount-refresh graph matches the
  // pending id, skip the picker — the user already chose this graph.
  // Any other loaded graph clears the intent and keeps the picker, so
  // a generic logic-mode entry still offers "Choose a Recipe" (AC2).
  useEffect(() => {
    if (graph === null) return;
    const pending = peekPendingBoundLogicOpen();
    if (pending === null) return;
    clearPendingBoundLogicOpen();
    if (graph.asset_id === pending) {
      setPickerDone(true);
    }
  }, [graph]);

  // TASK-67: visible error banner (connect / add / field save failures)
  const [error, setError] = useState<string | null>(null);

  // TASK-67: node selected on the canvas (or just added from the palette)
  const [selectedNodeId, setSelectedNodeId] = useState<string | null>(null);

  // TASK-81: edge selected on the canvas, kept by its model endpoints
  // (React Flow edge ids are positional, so they are not stable identity).
  const [selectedEdge, setSelectedEdge] = useState<{
    from_node: string;
    from_port: string;
    to_node: string;
    to_port: string;
  } | null>(null);

  // TASK-551: render-phase mirrors of the selection for the Escape
  // branch below. The keyboard effect re-registers on selection
  // change, but passive-effect flush can lag the commit that shows
  // the inspector — a fast Escape would read the stale closure and
  // no-op. Refs updated during render are current at paint.
  const selectedNodeIdRef = useRef<string | null>(null);
  selectedNodeIdRef.current = selectedNodeId;

  // TASK-780 (AC1): restore the selected node for this asset once
  // per mount when the snapshot's node still exists, and persist
  // every selection change back into the snapshot.
  const restoredSelectionForRef = useRef<string | null>(null);
  useEffect(() => {
    if (displayGraph === null) return;
    if (restoredSelectionForRef.current === displayGraph.asset_id) return;
    restoredSelectionForRef.current = displayGraph.asset_id;
    const snapshot = logicViewSnapshots.get(displayGraph.asset_id);
    if (
      snapshot?.selectedNodeId &&
      displayGraph.nodes.some((n) => n.node_id === snapshot.selectedNodeId)
    ) {
      setSelectedNodeId(snapshot.selectedNodeId);
    }
  }, [displayGraph]);
  useEffect(() => {
    const assetId = activeAssetIdRef.current;
    if (assetId === null) return;
    const snapshot = logicViewSnapshots.get(assetId) ?? {
      selectedNodeId: null,
      viewport: null,
    };
    snapshot.selectedNodeId = selectedNodeId;
    logicViewSnapshots.set(assetId, snapshot);
  }, [selectedNodeId]);
  const selectedEdgeRef = useRef(selectedEdge);
  selectedEdgeRef.current = selectedEdge;

  // TASK-67: the editor lives in a dock slot that can be narrow
  // (default properties width ~318px). Below 720px the palette becomes
  // a horizontal strip and the inspector overlays the canvas instead
  // of squeezing it to zero width; the canvas key flips so fitView
  // re-runs at the new pane size.
  const rootRef = useRef<HTMLDivElement>(null);
  const [narrowLayout, setNarrowLayout] = useState(false);
  useLayoutEffect(() => {
    if (rootRef.current) {
      setNarrowLayout(rootRef.current.clientWidth < 720);
    }
  }, [pickerDone]);
  useEffect(() => {
    const root = rootRef.current;
    if (!root || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver((entries) => {
      const width = entries[0]?.contentRect.width ?? root.clientWidth;
      setNarrowLayout(width < 720);
    });
    observer.observe(root);
    return () => observer.disconnect();
  }, [pickerDone]);

  // TASK-131 (D2): portal target — the center dock canvas region. It
  // is rendered by CenterDock next to this dock-mounted surface, so a
  // post-mount lookup finds it in the desktop layout; in compact
  // mode's Outline tab the center is unmounted and the surface stays
  // in the (full-width) dock.
  const [centerHost, setCenterHost] = useState<HTMLElement | null>(null);
  useEffect(() => {
    if (editorMode !== "logic") return;
    const host = document.querySelector<HTMLElement>(".dock-center-canvas");
    if (host) setCenterHost(host);
  }, [editorMode]);

  const canvasWrapRef = useRef<HTMLDivElement>(null);

  // TASK-131: render the surface over the center canvas when the
  // center viewport is mounted; otherwise render in place.
  const renderSurface = useCallback(
    (surface: ReactNode): ReactNode => {
      if (!centerHost) return surface;
      return createPortal(
        <div
          className="logic-graph-editor-host"
          data-testid="logic-graph-editor-host"
        >
          {surface}
        </div>,
        centerHost,
      );
    },
    [centerHost],
  );

  // TASK-81 (AC3): open/create failures must be visible, not only in the
  // console. The hook rethrows after logging; catch here, keep the picker
  // up, and surface the failure in the role="alert" banner.
  const handleRecipeSelect = useCallback(
    async (assetId: string | null) => {
      setError(null);
      try {
        if (assetId !== null) {
          // Load the selected recipe graph. TASK-511: a superseded
          // outcome means a newer selection owns the picker now —
          // leave it to that selection instead of advancing past it.
          const outcome = await open(assetId);
          if (!outcome.applied) return;
        } else {
          // Blank graph — create default
          await createDefault();
        }
      } catch (e) {
        setError(
          `Could not open graph${assetId !== null ? ` "${assetId}"` : ""}: ${errorText(e)}`,
        );
        return;
      }
      await refresh();
      setPickerDone(true);
    },
    [open, createDefault, refresh],
  );

  const handleStartBlank = useCallback(async () => {
    setError(null);
    try {
      // Opt-in blank graph: create default and advance
      await createDefault();
    } catch (e) {
      setError(`Could not create graph: ${errorText(e)}`);
      return;
    }
    await refresh();
    setPickerDone(true);
  }, [createDefault, refresh]);

  // Descriptors drive both the palette and the node handles/inspector;
  // fetch them on entering logic mode (create() also refreshes them,
  // but opening an existing graph does not).
  useEffect(() => {
    if (editorMode === "logic") {
      void refreshDescriptors();
    }
  }, [editorMode, refreshDescriptors]);

  // TASK-615: the explanation for the selected tick (pure projection
  // over the open graph + bounded ring; see logicExplanation.ts).
  const explanation: LogicExplanation | null = useMemo(() => {
    if (!displayGraph || explainedTick === null) return null;
    return explainActivation(
      displayGraph,
      activationEvents,
      explainedTick.nodeId,
      explainedTick.triggeredAtMs,
    );
  }, [displayGraph, activationEvents, explainedTick]);
  const explainedNodeIds = useMemo(
    () => new Set(explanation?.highlighted_node_ids ?? []),
    [explanation],
  );
  const explainedEdgeKeys = useMemo(
    () =>
      new Set(
        (explanation?.highlighted_edges ?? []).map(
          (e) => `${e.from_node}.${e.from_port}->${e.to_node}.${e.to_port}`,
        ),
      ),
    [explanation],
  );

  const handleExportExplanation = useCallback(() => {
    if (explanation === null) return;
    // AC3: export by query — the same JSON the panel shows, derived
    // on demand from the bounded records; no per-tick log is written.
    const blob = new Blob([JSON.stringify(explanation, null, 2)], {
      type: "application/json",
    });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `logic-explanation-${explanation.asset_id}.json`;
    a.click();
    URL.revokeObjectURL(url);
  }, [explanation]);

  // Sync from WASM whenever graph changes — this implements RF1 and RF3.
  // TASK-67: enrich nodes with descriptor ports and the current selection.
  useEffect(() => {
    if (editorMode === "logic" && displayGraph) {
      const byTypeId = new Map(descriptors.map((d) => [d.node_type_id, d]));
      setNodes(
        toRFNodes(displayGraph).map((node) => {
          const desc = byTypeId.get(node.data.nodeTypeId);
          return {
            ...node,
            selected: node.id === selectedNodeId,
            data: {
              ...node.data,
              inputs: desc?.inputs ?? [],
              outputs: desc?.outputs ?? [],
              // TASK-780 (AC3): a node whose type has no loaded
              // descriptor is incompatible with this destination;
              // it stays on the canvas (never dropped) and says so.
              compatible: desc !== undefined,
              // TASK-615: tick-explanation highlight (LogicNodeView).
              explained: explainedNodeIds.has(node.id),
            },
          };
        }) as Node[],
      );
      setEdges(
        toRFEdges(displayGraph).map((edge) => ({
          ...edge,
          // TASK-168: XYFlow's default edge paint (#b1b1b7 at 1px on
          // the #f5f5f5 pane) is indistinguishable after the drop;
          // paint persisted edges like the theme text (#555, 2px).
          // TASK-615: explained-path edges paint amber instead.
          style: explainedEdgeKeys.has(
            `${edge.source}.${edge.sourceHandle}->${edge.target}.${edge.targetHandle}`,
          )
            ? { stroke: "#d97706", strokeWidth: 3 }
            : { stroke: "#555555", strokeWidth: 2 },
          selected:
            selectedEdge !== null &&
            edge.source === selectedEdge.from_node &&
            edge.target === selectedEdge.to_node &&
            edge.sourceHandle === selectedEdge.from_port &&
            edge.targetHandle === selectedEdge.to_port,
        })),
      );
    }
  }, [
    editorMode,
    displayGraph,
    descriptors,
    selectedNodeId,
    selectedEdge,
    explainedNodeIds,
    explainedEdgeKeys,
    setNodes,
    setEdges,
  ]);

  // TASK-595: a degraded read clears the shared graph payload
  // (TASK-495 unavailable lane). The editor must follow that clear —
  // drop the local canvas and selection and fall back to the recipe
  // picker — instead of presenting the last activated graph as
  // current. This covers the open-while-degraded race: activation
  // publishes the opened graph, then the mount read reports the
  // missing export and clears it.
  //
  // TASK-780 (AC3): with a last valid graph to preserve, that clear
  // no longer applies — the preserved snapshot stays on the canvas
  // paused (banner + reconnect), never presented as live-current.
  // The picker fallback remains for the no-valid-graph-yet case.
  useEffect(() => {
    if (
      editorMode === "logic" &&
      graph === null &&
      health.graph.status !== "available" &&
      lastValidLogicGraph === null
    ) {
      setPickerDone(false);
      setNodes([]);
      setEdges([]);
      setSelectedNodeId(null);
      setSelectedEdge(null);
    }
  }, [
    editorMode,
    graph,
    health.graph.status,
    lastValidLogicGraph,
    setNodes,
    setEdges,
    setSelectedNodeId,
    setSelectedEdge,
  ]);

  // Group descriptors by category for the palette
  const paletteByCategory = useMemo(() => {
    const map = new Map<string, PaletteItem[]>();
    for (const desc of descriptors) {
      const category = desc.category || "other";
      if (!map.has(category)) {
        map.set(category, []);
      }
      map.get(category)!.push({
        nodeTypeId: desc.node_type_id,
        displayName: desc.display_name,
        role: desc.role,
        category,
      });
    }
    return map;
  }, [descriptors]);

  /**
   * Handle a connection in React Flow — dispatch ConnectPorts.
   * Implements RF2. Self-connections and dispatch failures are
   * surfaced in the visible error banner (TASK-67).
   */
  const onConnect = useCallback(
    async (connection: Connection) => {
      if (editingPaused) {
        setError(
          "Logic bridge degraded: editing is paused until the reads reconnect.",
        );
        return;
      }
      if (!connection.source || !connection.target) return;
      if (!connection.sourceHandle || !connection.targetHandle) return;
      if (connection.source === connection.target) {
        setError(`Cannot connect node "${connection.source}" to itself.`);
        return;
      }

      const command = {
        type: "ConnectPorts",
        from_node: connection.source,
        from_port: connection.sourceHandle,
        to_node: connection.target,
        to_port: connection.targetHandle,
      };

      try {
        await dispatch(command);
        setError(null);
        // After dispatch, useLogicGraph.refresh() fires and graph state updates,
        // which triggers the useEffect above to re-sync React Flow.
      } catch (e) {
        setError(`Could not connect ports: ${errorText(e)}`);
      }
    },
    [dispatch, editingPaused],
  );

  /**
   * Handle adding a node from the palette. On success the new node is
   * selected so its field inspector opens (TASK-67).
   */
  const onPaletteAdd = useCallback(
    async (item: PaletteItem) => {
      if (editingPaused) {
        setError(
          "Logic bridge degraded: editing is paused until the reads reconnect.",
        );
        return;
      }
      // Generate a unique node ID
      const nodeId = `node_${Date.now()}_${Math.random().toString(36).slice(2, 9)}`;

      // Seed the node's declared fields with their defaults: the
      // model-wide SetNodeField only updates keys that already exist
      // (it must return the old value for undo), so a fresh node with
      // `field_values: {}` could never receive its first field value.
      const initialFieldValues: Record<string, unknown> = {};
      for (const spec of getNodeFieldSpecs(item.nodeTypeId)) {
        initialFieldValues[spec.name] =
          spec.defaultValue ??
          (spec.kind === "number"
            ? 0
            : spec.kind === "boolean"
              ? false
              : spec.kind === "select"
                ? (spec.options?.[0] ?? "")
                : "");
      }

      const command = {
        type: "AddNode",
        node_id: nodeId,
        role: item.role,
        node_type_id: item.nodeTypeId,
        field_values: initialFieldValues,
        controller_id: null,
      };

      try {
        await dispatch(command);
        setError(null);
        setSelectedNodeId(nodeId);
        setSelectedEdge(null);
      } catch (e) {
        setError(`Could not add node "${item.displayName}": ${errorText(e)}`);
      }
    },
    [dispatch, editingPaused],
  );

  /**
   * Save one inspector field through SetNodeField on the same dispatch
   * channel as AddNode/ConnectPorts. Invalid values (empty required
   * text, non-numeric number) are rejected with a visible error and
   * never dispatched (TASK-67).
   */
  const saveNodeField = useCallback(
    async (nodeId: string, spec: NodeFieldSpec, raw: string | boolean) => {
      if (editingPaused) {
        setError(
          "Logic bridge degraded: editing is paused until the reads reconnect.",
        );
        return;
      }
      let value: string | number | boolean;
      if (spec.kind === "boolean") {
        value = raw === true;
      } else if (spec.kind === "number") {
        const text = String(raw).trim();
        const parsed = Number(text);
        if (text === "" || !Number.isFinite(parsed)) {
          setError(`Field "${spec.label}" must be a number.`);
          return;
        }
        value = parsed;
      } else {
        const text = String(raw).trim();
        if (spec.required && text === "") {
          setError(`Field "${spec.label}" must not be empty.`);
          return;
        }
        value = text;
      }

      try {
        await dispatch({
          type: "SetNodeField",
          node_id: nodeId,
          field_path: [spec.name],
          value,
        });
        setError(null);
      } catch (e) {
        setError(`Could not save field "${spec.label}": ${errorText(e)}`);
      }
    },
    [dispatch, editingPaused],
  );

  /**
   * TASK-81: delete the selected node through RemoveNode on the same
   * dispatch channel as AddNode/ConnectPorts. The model also drops the
   * node's incident edges; the inverse (AddNode) restores the node on
   * undo. Never a local-only React Flow removal.
   */
  const deleteSelectedNode = useCallback(async () => {
    if (editingPaused) {
      setError(
        "Logic bridge degraded: editing is paused until the reads reconnect.",
      );
      return;
    }
    if (selectedNodeId === null) return;
    const nodeId = selectedNodeId;
    try {
      await dispatch({ type: "RemoveNode", node_id: nodeId });
      setError(null);
      setSelectedNodeId(null);
      setSelectedEdge(null);
    } catch (e) {
      setError(`Could not delete node "${nodeId}": ${errorText(e)}`);
    }
  }, [dispatch, selectedNodeId, editingPaused]);

  /**
   * TASK-81: disconnect the selected edge through DisconnectPorts (by
   * model endpoints) on the same dispatch channel. The inverse
   * (ConnectPorts) restores the edge on undo.
   */
  const disconnectSelectedEdge = useCallback(async () => {
    if (editingPaused) {
      setError(
        "Logic bridge degraded: editing is paused until the reads reconnect.",
      );
      return;
    }
    if (selectedEdge === null) return;
    try {
      await dispatch({
        type: "DisconnectPorts",
        from_node: selectedEdge.from_node,
        from_port: selectedEdge.from_port,
        to_node: selectedEdge.to_node,
        to_port: selectedEdge.to_port,
      });
      setError(null);
      setSelectedEdge(null);
    } catch (e) {
      setError(`Could not disconnect edge: ${errorText(e)}`);
    }
  }, [dispatch, selectedEdge, editingPaused]);

  const onUndo = useCallback(async () => {
    if (editingPaused) {
      setError(
        "Logic bridge degraded: editing is paused until the reads reconnect.",
      );
      return;
    }
    try {
      await undo();
      setError(null);
      // Edge identity is positional in React Flow; drop it so a stale
      // selection cannot outlive the undo that removed the edge.
      setSelectedEdge(null);
    } catch (e) {
      setError(`Could not undo: ${errorText(e)}`);
    }
  }, [undo, editingPaused]);

  const onRedo = useCallback(async () => {
    if (editingPaused) {
      setError(
        "Logic bridge degraded: editing is paused until the reads reconnect.",
      );
      return;
    }
    try {
      await redo();
      setError(null);
      setSelectedEdge(null);
    } catch (e) {
      setError(`Could not redo: ${errorText(e)}`);
    }
  }, [redo, editingPaused]);

  /**
   * TASK-81: select an edge by resolving the React Flow edge back to its
   * model endpoints, so DisconnectPorts addresses the stored edge.
   */
  const onEdgeClick = useCallback(
    (_event: ReactMouseEvent, edge: Edge) => {
      const match = displayGraph?.edges.find(
        (e) =>
          e.from_node === edge.source &&
          e.to_node === edge.target &&
          e.from_port === edge.sourceHandle &&
          e.to_port === edge.targetHandle,
      );
      if (!match) return;
      setSelectedEdge({ ...match });
      setSelectedNodeId(null);
    },
    [displayGraph],
  );

  // TASK-81: React Flow must never delete locally — drop "remove"
  // changes so the canvas can only change through dispatch.
  const handleNodesChange = useCallback(
    (changes: NodeChange[]) => {
      onNodesChange(changes.filter((c) => c.type !== "remove"));
    },
    [onNodesChange],
  );
  const handleEdgesChange = useCallback(
    (changes: EdgeChange[]) => {
      onEdgesChange(changes.filter((c) => c.type !== "remove"));
    },
    [onEdgesChange],
  );

  /**
   * TASK-81: Delete/Backspace deletes the selected node (else
   * disconnects the selected edge) through the same dispatch handlers
   * as the buttons; Ctrl/Cmd+Z (and Shift+Z / Ctrl+Y) undo/redo. Keys
   * typed into form fields never trigger canvas actions.
   * TASK-551: Escape deselects the node (else the edge) with the
   * same setters as a pane click — parity with Scene, where Escape
   * clears the entity selection (App.tsx).
   */
  useEffect(() => {
    if (editorMode !== "logic" || !pickerDone) return;
    const handler = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "SELECT" ||
          target.tagName === "TEXTAREA" ||
          target.isContentEditable)
      ) {
        return;
      }
      const key = e.key.toLowerCase();
      if ((e.metaKey || e.ctrlKey) && key === "z") {
        e.preventDefault();
        void (e.shiftKey ? onRedo() : onUndo());
        return;
      }
      if ((e.metaKey || e.ctrlKey) && key === "y") {
        e.preventDefault();
        void onRedo();
        return;
      }
      // TASK-551: Escape clears the canvas selection (node else
      // edge) through the same setters as onPaneClick below. Reads
      // the render-phase refs, not the effect closure (see above).
      if (e.key === "Escape") {
        if (
          selectedNodeIdRef.current !== null ||
          selectedEdgeRef.current !== null
        ) {
          e.preventDefault();
          setSelectedNodeId(null);
          setSelectedEdge(null);
        }
        return;
      }
      if (e.key !== "Delete" && e.key !== "Backspace") return;
      if (selectedNodeId !== null) {
        e.preventDefault();
        void deleteSelectedNode();
      } else if (selectedEdge !== null) {
        e.preventDefault();
        void disconnectSelectedEdge();
      }
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [
    editorMode,
    pickerDone,
    selectedNodeId,
    selectedEdge,
    deleteSelectedNode,
    disconnectSelectedEdge,
    onUndo,
    onRedo,
  ]);

  const selectedNode =
    selectedNodeId !== null
      ? (displayGraph?.nodes.find((n) => n.node_id === selectedNodeId) ?? null)
      : null;
  const selectedDescriptor = selectedNode
    ? (descriptors.find((d) => d.node_type_id === selectedNode.node_type_id) ??
      null)
    : null;

  const renderNodeField = (
    node: NonNullable<typeof selectedNode>,
    spec: NodeFieldSpec,
  ) => {
    const current = node.field_values[spec.name];
    const inputId = `logic-node-field-input-${spec.name}`;
    const key = `${node.node_id}:${spec.name}:${String(current ?? spec.defaultValue ?? "")}`;
    const label = (
      <label
        htmlFor={inputId}
        style={{
          display: "block",
          fontSize: 11,
          fontWeight: 600,
          color: "#555",
          marginBottom: 2,
        }}
      >
        {spec.label}
      </label>
    );
    const inputStyle = {
      width: "100%",
      padding: "4px 6px",
      fontSize: 12,
      border: "1px solid #ccc",
      borderRadius: 4,
      boxSizing: "border-box" as const,
      fontFamily: "inherit",
    };

    if (spec.kind === "boolean") {
      const checked =
        typeof current === "boolean" ? current : spec.defaultValue === true;
      return (
        <div key={key} style={{ marginBottom: 10 }}>
          {label}
          <input
            id={inputId}
            data-testid={`logic-node-field-${spec.name}`}
            type="checkbox"
            disabled={editingPaused}
            checked={checked}
            onChange={(e) =>
              void saveNodeField(node.node_id, spec, e.target.checked)
            }
          />
        </div>
      );
    }

    if (spec.kind === "select") {
      const value =
        typeof current === "string"
          ? current
          : typeof spec.defaultValue === "string"
            ? spec.defaultValue
            : "";
      return (
        <div key={key} style={{ marginBottom: 10 }}>
          {label}
          <select
            id={inputId}
            data-testid={`logic-node-field-${spec.name}`}
            disabled={editingPaused}
            defaultValue={value}
            style={inputStyle}
            onChange={(e) =>
              void saveNodeField(node.node_id, spec, e.target.value)
            }
          >
            {(spec.options ?? []).map((option) => (
              <option key={option} value={option}>
                {option}
              </option>
            ))}
          </select>
        </div>
      );
    }

    const textValue =
      spec.kind === "number"
        ? typeof current === "number"
          ? String(current)
          : spec.defaultValue !== undefined
            ? String(spec.defaultValue)
            : ""
        : typeof current === "string"
          ? current
          : typeof spec.defaultValue === "string"
            ? spec.defaultValue
            : "";
    return (
      <div key={key} style={{ marginBottom: 10 }}>
        {label}
        <input
          id={inputId}
          data-testid={`logic-node-field-${spec.name}`}
          disabled={editingPaused}
          type={spec.kind === "number" ? "number" : "text"}
          step={spec.kind === "number" ? "any" : undefined}
          defaultValue={textValue}
          style={inputStyle}
          onBlur={(e) =>
            void saveNodeField(node.node_id, spec, e.currentTarget.value)
          }
        />
      </div>
    );
  };

  // Not in logic mode — render nothing
  if (editorMode !== "logic") {
    return null;
  }

  // Show RecipePicker first — "Start from blank graph" is opt-in.
  // The outer testid stays mounted so callers and tests have a stable
  // selector regardless of whether the picker or the graph editor is
  // currently rendered inside.
  // TASK-81 (AC3): one visible banner for both branches — picker
  // open/create failures land here too, not only in the console.
  const graphErrorBanner =
    error !== null ? (
      <div
        role="alert"
        data-testid="logic-graph-error"
        style={{
          padding: "6px 10px",
          fontSize: 12,
          color: "#8b1a1a",
          background: "#fdecec",
          borderBottom: "1px solid #e5a3a3",
        }}
      >
        {error}
      </div>
    ) : null;

  // TASK-483: shared logic-read health, shown once per affected
  // capability with its aggregated cause. Empty legitimate data
  // (available health, null graph / no descriptors) stays silent.
  const logicReadHealthLines = (
    [
      ["graph", "graph"],
      ["logState", "log state"],
      ["descriptors", "node descriptors"],
    ] as const
  )
    .filter(([cap]) => health[cap].status !== "available")
    .map(([cap, label]) => {
      const entry = health[cap];
      return entry.status === "unavailable"
        ? `Logic ${label} reading unavailable: ${entry.cause ?? "export not available"}`
        : `Logic ${label} reading failed: ${entry.cause ?? "unknown failure"}`;
    });
  const logicReadHealthBanner =
    logicReadHealthLines.length > 0 ? (
      <div
        data-testid="logic-read-health"
        style={{
          padding: "6px 10px",
          fontSize: 12,
          color: "#6b4e00",
          background: "#fff8e1",
          borderBottom: "1px solid #e5cf8a",
        }}
      >
        {logicReadHealthLines.map((line) => (
          <div key={line}>{line}</div>
        ))}
        <div>Scene editing remains operational.</div>
        {degradedPreserved && lastValidLogicGraph !== null && (
          <div data-testid="logic-read-health-preserved">
            Showing the last valid graph &quot;{lastValidLogicGraph.asset_id}
            &quot;; editing is paused until the bridge reconnects.
          </div>
        )}
        <button
          type="button"
          data-testid="logic-read-health-retry"
          onClick={() => {
            void refreshGraph({ force: true });
            void refreshLogState({ force: true });
            void refreshDescriptors({ force: true });
          }}
          style={{
            marginTop: 4,
            padding: "2px 8px",
            borderRadius: 4,
            border: "1px solid #c9a227",
            background: "#fff",
            cursor: "pointer",
            fontSize: 12,
            fontFamily: "inherit",
          }}
        >
          Reconnect logic reads
        </button>
      </div>
    ) : null;

  // TASK-780 (AC3): a preserved last-valid graph takes the canvas
  // branch even on a fresh (remounted) editor whose picker was never
  // completed in this mount; with no valid graph yet, the picker
  // branch below is unchanged (TASK-595).
  if (!pickerDone && !degradedPreserved) {
    return renderSurface(
      <div
        style={{
          display: "flex",
          flexDirection: "column",
          height: "100%",
          width: "100%",
        }}
        data-testid="logic-graph-editor"
        data-logic-state="recipe-picker"
      >
        {graphErrorBanner}
        {logicReadHealthBanner}
        <RecipePicker
          onSelect={handleRecipeSelect}
          onStartBlank={handleStartBlank}
        />
      </div>,
    );
  }

  const selectedFieldSpecs = selectedNode
    ? getNodeFieldSpecs(selectedNode.node_type_id)
    : [];

  const palettePanel = (
    <div
      style={
        narrowLayout
          ? {
              display: "flex",
              flexDirection: "row",
              alignItems: "flex-start",
              gap: 16,
              padding: 8,
              overflowX: "auto",
              borderBottom: "1px solid #ddd",
              background: "#fafafa",
            }
          : {
              width: 200,
              flexShrink: 0,
              borderRight: "1px solid #ddd",
              padding: 8,
              overflowY: "auto",
              background: "#fafafa",
            }
      }
    >
      <h4
        style={{
          margin: narrowLayout ? 0 : "0 0 8px 0",
          fontSize: 13,
          fontWeight: 600,
          flexShrink: 0,
          alignSelf: "center",
        }}
      >
        Node Palette
      </h4>
      {Array.from(paletteByCategory.entries()).map(([category, items]) => (
        <div
          key={category}
          style={
            narrowLayout
              ? { display: "flex", alignItems: "center", gap: 4, flexShrink: 0 }
              : { marginBottom: 12 }
          }
        >
          <div
            style={{
              fontSize: 11,
              fontWeight: 600,
              color: "#666",
              textTransform: "uppercase",
              marginBottom: narrowLayout ? 0 : 4,
              flexShrink: 0,
            }}
          >
            {category}
          </div>
          {items.map((item) => (
            <button
              key={item.nodeTypeId}
              type="button"
              data-testid={`logic-palette-item-${item.nodeTypeId}`}
              disabled={editingPaused}
              aria-label={`Add ${item.displayName} node`}
              draggable
              onDragStart={(e) => {
                e.dataTransfer.setData(
                  "application/logic-node",
                  JSON.stringify(item),
                );
                e.dataTransfer.effectAllowed = "copy";
              }}
              onClick={() => void onPaletteAdd(item)}
              style={{
                display: "block",
                width: narrowLayout ? "auto" : "100%",
                flexShrink: 0,
                textAlign: "left",
                padding: "4px 8px",
                marginBottom: narrowLayout ? 0 : 2,
                borderRadius: 4,
                border: "1px solid #e0e0e0",
                background: "#fff",
                cursor: "pointer",
                fontSize: 12,
                fontFamily: "inherit",
              }}
            >
              {item.displayName}
            </button>
          ))}
        </div>
      ))}
      {descriptors.length === 0 && (
        <div style={{ fontSize: 11, color: "#999", flexShrink: 0 }}>
          Logic graphs coming from Recipe library
        </div>
      )}
    </div>
  );

  const inspectorContent =
    selectedNode === null ? (
      <div
        data-testid="logic-node-inspector-empty"
        style={{ fontSize: 12, color: "#666" }}
      >
        Select a node to edit its fields.
      </div>
    ) : (
      <>
        <h4
          data-testid="logic-node-inspector-title"
          style={{ margin: "0 0 2px 0", fontSize: 13, fontWeight: 600 }}
        >
          {selectedDescriptor?.display_name ?? selectedNode.node_type_id}
        </h4>
        <div style={{ fontSize: 11, color: "#888", marginBottom: 8 }}>
          {selectedNode.node_type_id} · {selectedNode.node_id}
        </div>
        {selectedDescriptor === null &&
        descriptors.length === 0 &&
        health.descriptors.status === "available" ? (
          <div style={{ fontSize: 12, color: "#666" }}>
            Loading node fields…
          </div>
        ) : selectedDescriptor === null ? (
          <div
            data-testid="logic-node-inspector-incompatible"
            style={{ fontSize: 12, color: "#8b1a1a" }}
          >
            Node type &quot;{selectedNode.node_type_id}&quot; is incompatible
            with this destination (editor): no descriptor is loaded for it. The
            node stays on the canvas and in the saved graph; reconnect the logic
            reads to inspect its fields.
          </div>
        ) : selectedFieldSpecs.length === 0 ? (
          <div
            data-testid="logic-node-inspector-no-fields"
            style={{ fontSize: 12, color: "#666" }}
          >
            This node type has no editable fields.
          </div>
        ) : (
          selectedFieldSpecs.map((spec) => renderNodeField(selectedNode, spec))
        )}
        <button
          type="button"
          data-testid="logic-delete-node-btn"
          disabled={editingPaused}
          onClick={() => void deleteSelectedNode()}
          style={{
            width: "100%",
            marginTop: 12,
            padding: "6px 8px",
            borderRadius: 4,
            border: "1px solid #e5a3a3",
            background: "#fdecec",
            color: "#8b1a1a",
            cursor: "pointer",
            fontSize: 12,
            fontFamily: "inherit",
          }}
        >
          Delete node
        </button>
      </>
    );

  return renderSurface(
    <div
      ref={rootRef}
      style={{
        display: "flex",
        flexDirection: narrowLayout ? "column" : "row",
        height: "100%",
        width: "100%",
      }}
      data-testid="logic-graph-editor"
    >
      {/* Node Palette — real buttons so keyboard users can add nodes */}
      {palettePanel}

      {/* Canvas column: error banner + React Flow (+ narrow inspector overlay) */}
      <div
        style={{
          flex: 1,
          height: "100%",
          display: "flex",
          flexDirection: "column",
          minWidth: 0,
          position: "relative",
        }}
      >
        {graphErrorBanner}
        {logicReadHealthBanner}
        {/* TASK-632 (SES-03): transitions/hooks inspector over the
            demo document — lifecycle spine with typed conditions,
            campaign rules separate from topology/behavior graphs,
            and the stale-hook refusal after exit/release. Pure
            projection of transitionHooks.ts (mirrors the Rust
            editor-model document); records nothing. */}
        <section
          data-testid="transition-hooks-inspector"
          aria-label="Transitions and hooks inspector"
          style={{
            padding: "6px 10px",
            borderBottom: "1px solid #ddd",
            background: "#fcfcfc",
            fontSize: 12,
            color: "#333",
          }}
        >
          <strong>Transitions &amp; hooks (SES-03)</strong>{" "}
          <span data-testid="transition-hooks-validation">
            {(() => {
              const doc = demoTransitionDocument();
              const err = validateDocument(doc);
              return err === null
                ? `flow valid: ${doc.transitions.map((t) => `${pointLabel(t.from)} -> ${pointLabel(t.to)}`).join(" · ")}`
                : err;
            })()}
          </span>
          <ul style={{ margin: "4px 0 0", paddingLeft: 18 }}>
            {demoTransitionDocument().hooks.map((hook) => (
              <li key={hook.id}>
                hook <code>{hook.id}</code> @ lifecycle:{hook.at} →{" "}
                <code>{hook.behavior_node_id}</code> (graph{" "}
                <code>{hook.graph_asset_id}</code>)
              </li>
            ))}
            <li data-testid="transition-hooks-stale-demo">
              {(() => {
                const doc = demoTransitionDocument();
                const runtime = createHookRuntime();
                const ctx = (attempt: number): EvalContext => ({
                  lifecycle: "ready",
                  screenId: "playing",
                  attempt,
                  params: {
                    progress: { kind: "float", value: 2 },
                    grounded: { kind: "bool", value: true },
                  },
                });
                runtime.enterAttempt(7);
                runtime.setLifecycle("ready");
                runtime.fireHook(doc, "patrol-hook", ctx(7));
                runtime.setActorState(
                  "enemy",
                  "patrol-node",
                  "patrolling:right",
                );
                runtime.setActorState("player", "jump-node", "airborne");
                const states = `${runtime.actorState("enemy", "patrol-node")} / ${runtime.actorState("player", "jump-node")}`;
                runtime.exitAttempt();
                runtime.release();
                runtime.enterAttempt(8);
                runtime.setLifecycle("ready");
                const stale = runtime.fireHook(doc, "patrol-hook", ctx(7));
                return `attempt 7 states: ${states}; after release + attempt 8, stale fire refused: ${stale.ok ? "FIRED (bug)" : stale.error}; reactivated state: ${runtime.actorState("enemy", "patrol-node") ?? "none"}`;
              })()}
            </li>
          </ul>
        </section>
        <div
          style={{
            display: "flex",
            gap: 8,
            alignItems: "center",
            padding: "6px 10px",
            borderBottom: "1px solid #ddd",
            background: "#fff",
          }}
        >
          <button
            type="button"
            data-testid="logic-undo-btn"
            aria-label="Undo last logic edit"
            disabled={!logState.can_undo || editingPaused}
            title={
              logState.can_undo
                ? "Undo last logic edit"
                : "Nothing to undo — no logic edits yet"
            }
            onClick={() => void onUndo()}
            style={{
              padding: "4px 8px",
              borderRadius: 4,
              border: "1px solid #ccc",
              background: "#fff",
              cursor: logState.can_undo ? "pointer" : "default",
              fontSize: 12,
              fontFamily: "inherit",
            }}
          >
            Undo logic
          </button>
          <button
            type="button"
            data-testid="logic-redo-btn"
            aria-label="Redo last logic edit"
            disabled={!logState.can_redo || editingPaused}
            title={
              logState.can_redo
                ? "Redo last logic edit"
                : "Nothing to redo — no undone logic edits"
            }
            onClick={() => void onRedo()}
            style={{
              padding: "4px 8px",
              borderRadius: 4,
              border: "1px solid #ccc",
              background: "#fff",
              cursor: logState.can_redo ? "pointer" : "default",
              fontSize: 12,
              fontFamily: "inherit",
            }}
          >
            Redo logic
          </button>
          {/* TASK-615: pick a recorded activation tick to explain it
              on the canvas (bounded ring; query-only, records none). */}
          <label style={{ fontSize: 12, color: "#555" }}>
            Explain tick{" "}
            <select
              data-testid="logic-activation-tick-select"
              value={
                explainedTick === null
                  ? ""
                  : `${explainedTick.nodeId}@${explainedTick.triggeredAtMs}`
              }
              onChange={(e) => {
                const v = e.target.value;
                if (v === "") {
                  setExplainedTick(null);
                  return;
                }
                const at = v.lastIndexOf("@");
                setExplainedTick({
                  nodeId: v.slice(0, at),
                  triggeredAtMs: Number(v.slice(at + 1)),
                });
              }}
              style={{ fontSize: 12, fontFamily: "inherit" }}
            >
              <option value="">
                {activationEvents.length === 0
                  ? "no activations recorded"
                  : "choose…"}
              </option>
              {activationEvents.map((ev, i) => (
                <option
                  key={`${ev.node_id}-${ev.triggered_at_ms}-${i}`}
                  value={`${ev.node_id}@${ev.triggered_at_ms}`}
                >
                  {ev.node_id} @ {ev.triggered_at_ms}ms
                </option>
              ))}
            </select>
          </label>
          {narrowLayout && selectedNode === null && (
            // TASK-131 (D2): in narrow layout the empty-state hint
            // lives in the toolbar strip instead of overlaying the
            // canvas (the TASK-129 screenshot showed it floating
            // over the pane). The wide layout keeps the hint in its
            // sibling inspector column.
            <span
              data-testid="logic-node-inspector-empty"
              style={{ fontSize: 12, color: "#666" }}
            >
              Select a node to edit its fields.
            </span>
          )}
          {selectedEdge !== null && (
            <>
              <span
                data-testid="logic-selected-edge"
                style={{ fontSize: 12, color: "#555" }}
              >
                {selectedEdge.from_node}.{selectedEdge.from_port} -&gt;{" "}
                {selectedEdge.to_node}.{selectedEdge.to_port}
              </span>
              <button
                type="button"
                data-testid="logic-disconnect-edge-btn"
                disabled={editingPaused}
                onClick={() => void disconnectSelectedEdge()}
                style={{
                  padding: "4px 8px",
                  borderRadius: 4,
                  border: "1px solid #e5a3a3",
                  background: "#fdecec",
                  color: "#8b1a1a",
                  cursor: "pointer",
                  fontSize: 12,
                  fontFamily: "inherit",
                }}
              >
                Disconnect edge
              </button>
            </>
          )}
        </div>
        {explanation !== null && (
          <div
            data-testid="logic-explanation"
            style={{
              padding: "6px 10px",
              borderBottom: "1px solid #ddd",
              background: "#fffbeb",
              fontSize: 12,
              color: "#44403c",
              display: "flex",
              flexDirection: "column",
              gap: 2,
            }}
          >
            <div>
              <strong>Activation explained:</strong>{" "}
              {explanation.chain.join(" → ")}
              {explanation.triggered_at_ms !== undefined
                ? ` (tick at ${explanation.triggered_at_ms}ms)`
                : ""}
            </div>
            {explanation.false_conditions.map((fc) => (
              <div
                key={fc.node_id}
                data-testid="logic-explanation-false-condition"
              >
                Condition false: {fc.reason}
              </div>
            ))}
            {explanation.invalid_connections.map((msg, i) => (
              <div key={i} data-testid="logic-explanation-invalid">
                Invalid connection: {msg}
              </div>
            ))}
            {explanation.effects.map((fx, i) => (
              <div key={i} data-testid="logic-explanation-effect">
                Effect: {fx}
              </div>
            ))}
            <div style={{ display: "flex", gap: 8 }}>
              <button
                type="button"
                data-testid="logic-explanation-export"
                onClick={handleExportExplanation}
                style={{
                  padding: "2px 8px",
                  borderRadius: 4,
                  border: "1px solid #ccc",
                  background: "#fff",
                  cursor: "pointer",
                  fontSize: 12,
                  fontFamily: "inherit",
                }}
              >
                Export explanation JSON
              </button>
              <button
                type="button"
                data-testid="logic-explanation-close"
                onClick={() => setExplainedTick(null)}
                style={{
                  padding: "2px 8px",
                  borderRadius: 4,
                  border: "1px solid #ccc",
                  background: "#fff",
                  cursor: "pointer",
                  fontSize: 12,
                  fontFamily: "inherit",
                }}
              >
                Clear highlight
              </button>
            </div>
          </div>
        )}
        <div ref={canvasWrapRef} style={{ flex: "1 1 320px", minHeight: 320 }}>
          <ReactFlow
            key={narrowLayout ? "narrow" : "wide"}
            nodes={nodes}
            edges={edges}
            onNodesChange={handleNodesChange}
            onEdgesChange={handleEdgesChange}
            onConnect={onConnect}
            deleteKeyCode={null}
            onNodeClick={(_event, node) => {
              setSelectedNodeId(node.id);
              setSelectedEdge(null);
            }}
            onEdgeClick={onEdgeClick}
            onPaneClick={() => {
              setSelectedNodeId(null);
              setSelectedEdge(null);
            }}
            nodeTypes={logicNodeTypes}
            // TASK-168: match the drag preview to the persisted edge
            // paint above so dropping does not change the line.
            connectionLineStyle={{ stroke: "#555555", strokeWidth: 2 }}
            autoPanOnConnect={false}
            fitView={preservedViewport === null}
            defaultViewport={preservedViewport ?? undefined}
            onMove={(_event, viewport) => saveViewport(viewport)}
            onMoveEnd={(_event, viewport) => saveViewport(viewport)}
            style={{ background: "#f5f5f5" }}
          >
            <FitOnNodeCount skipFit={preservedViewport !== null} />
            {explanation !== null && (
              <CenterOnExplainedNodes
                nodeIds={explanation.highlighted_node_ids}
              />
            )}
            <Background />
            <Controls />
            {!narrowLayout && <MiniMap />}
          </ReactFlow>
        </div>
        {narrowLayout && selectedNode !== null && (
          // TASK-131 (D2): the overlay mounts only while a node is
          // selected (the actual field editor). With nothing
          // selected there is no card over the canvas — the hint
          // sits in the toolbar strip above instead.
          <div
            data-testid="logic-node-inspector"
            style={{
              position: "absolute",
              left: 8,
              right: 8,
              top: 8,
              height: "auto",
              maxHeight: "45%",
              border: "1px solid #ddd",
              borderRadius: 6,
              boxShadow: "0 2px 8px rgba(0,0,0,0.15)",
              padding: 10,
              overflowY: "auto",
              background: "#fff",
              zIndex: 5,
            }}
          >
            {inspectorContent}
          </div>
        )}
      </div>

      {/* Selected-node inspector (TASK-67, wide layout sibling) */}
      {!narrowLayout && (
        <div
          data-testid="logic-node-inspector"
          style={{
            width: 260,
            flexShrink: 0,
            borderLeft: "1px solid #ddd",
            padding: 10,
            overflowY: "auto",
            background: "#fff",
          }}
        >
          {inspectorContent}
        </div>
      )}
    </div>,
  );
}
