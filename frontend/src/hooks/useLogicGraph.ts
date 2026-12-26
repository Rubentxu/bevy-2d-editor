import {
  useEffect,
  useState,
  useCallback,
  useRef,
  useSyncExternalStore,
} from "react";
import {
  openLogicGraphAsset,
  listLogicGraphAssets,
  bindLogicInstance,
  unbindLogicInstance,
  setLogicFieldOverride,
  emitLogicGraphCatalogChanged,
} from "../services/logic-graphs";
import { waitForEditorReady } from "../editor-ready/wait";
import { callBridge, callBridgeSync } from "../services/bridge-call";
import { opfsLoadFile, opfsSaveFile } from "../opfs-bridge";
import {
  getLogicReadHealth,
  noteLogicReadOutcome,
  subscribeLogicReadHealth,
  type LogicReadOutcome,
} from "../engine-bridge";
import { isExportUnavailableError } from "../services/EditorGateway";

export type { LogicReadHealth } from "../engine-bridge";

/**
 * LogicGraph node representation for React Flow.
 */
export interface RFNodePort {
  port_id: string;
  value_type: string;
  display_name: string;
}

export interface RFNode {
  id: string;
  type: string;
  position: { x: number; y: number };
  data: {
    label: string;
    role: string;
    nodeTypeId: string;
    fieldValues: Record<string, unknown>;
    /** Descriptor input ports (enriched by the editor for handle rendering). */
    inputs?: RFNodePort[];
    /** Descriptor output ports (enriched by the editor for handle rendering). */
    outputs?: RFNodePort[];
  };
}

/**
 * LogicGraph edge representation for React Flow.
 */
export interface RFEdge {
  id: string;
  source: string;
  target: string;
  sourceHandle?: string;
  targetHandle?: string;
}

/**
 * Logic graph asset document from WASM.
 * Note: NodeId, PortId, NodeTypeId use #[serde(transparent)] so they serialize as plain strings.
 */
export interface LogicGraphAsset {
  asset_id: string;
  logical_path: string;
  version: number;
  nodes: Array<{
    node_id: string;
    role: string;
    node_type_id: string;
    field_values: Record<string, unknown>;
    controller_id?: string;
  }>;
  edges: Array<{
    from_node: string;
    from_port: string;
    to_node: string;
    to_port: string;
  }>;
}

/**
 * Node descriptor from the registry.
 */
export interface NodeDescriptor {
  node_type_id: string;
  role: string;
  display_name: string;
  category: string;
  inputs: Array<{ port_id: string; value_type: string; display_name: string }>;
  outputs: Array<{ port_id: string; value_type: string; display_name: string }>;
}

/**
 * Logic log state.
 */
export interface LogicLogState {
  size: number;
  can_undo: boolean;
  can_redo: boolean;
  cursor: number;
}

const DEFAULT_LOGIC_GRAPH: LogicGraphAsset | null = null;
const DEFAULT_LOG_STATE: LogicLogState = {
  size: 0,
  can_undo: false,
  can_redo: false,
  cursor: 0,
};

/**
 * TASK-483: classify a failed logic read onto the shared per-
 * capability health (engine-bridge). Absence is decided by the
 * Gateway's `isExportUnavailableError` — the same classifier the
 * mutation lanes use — never by a local export catalog. Reads never
 * `console.error` from the hook: unavailable is represented by the
 * health snapshot (beside the single connect-episode warning), and
 * failures are logged once, aggregated, by the bridge store.
 */
function classifyLogicReadError(e: unknown): LogicReadOutcome {
  const cause = e instanceof Error ? e.message : String(e);
  return {
    status: isExportUnavailableError(cause) ? "unavailable" : "failed",
    cause,
  };
}

/**
 * OPFS path of a logic graph body — mirrors the Rust
 * `persistence::logic_graph_path` (`logic_graphs/<logical_path>.logic.json`),
 * which `open_logic_graph_asset` reads back. Both sides write through the
 * same `window.opfs_save_file` bridge, so frontend writes land in the
 * exact file the backend loads.
 */
function logicGraphBodyPath(logicalPath: string): string {
  return `logic_graphs/${logicalPath}.logic.json`;
}

/**
 * Convert a LogicGraphAsset to React Flow nodes.
 */
export function toRFNodes(graph: LogicGraphAsset): RFNode[] {
  return graph.nodes.map((node, idx) => ({
    id: node.node_id,
    type: "logicNode",
    position: { x: (idx % 4) * 200 + 50, y: Math.floor(idx / 4) * 150 + 50 },
    data: {
      label: node.node_type_id || node.role,
      role: node.role,
      nodeTypeId: node.node_type_id,
      fieldValues: node.field_values,
    },
  }));
}

/**
 * Convert a LogicGraphAsset to React Flow edges.
 */
export function toRFEdges(graph: LogicGraphAsset): RFEdge[] {
  return graph.edges.map((edge, idx) => ({
    id: `edge-${idx}`,
    source: edge.from_node,
    target: edge.to_node,
    sourceHandle: edge.from_port,
    targetHandle: edge.to_port,
  }));
}

/**
 * React hook for Logic Graph state and operations.
 *
 * Manages:
 * - Current logic graph document
 * - Operation log state (for undo/redo)
 * - Open/create/auto-create-on-mount/clear-on-mode-leave
 */
export function useLogicGraph() {
  const [graph, setGraph] = useState<LogicGraphAsset | null>(
    DEFAULT_LOGIC_GRAPH,
  );
  const [logState, setLogState] = useState<LogicLogState>(DEFAULT_LOG_STATE);
  const [descriptors, setDescriptors] = useState<NodeDescriptor[]>([]);

  // TASK-483: the one shared logic-read health, observed identically
  // by every mounted instance (App, inspector, logic editor). Empty
  // legitimate data (no graph open, empty descriptors/log) reads as
  // `available` with the empty payload; absence and failure surface
  // as `unavailable`/`failed` with the aggregated cause.
  const health = useSyncExternalStore(
    subscribeLogicReadHealth,
    getLogicReadHealth,
    getLogicReadHealth,
  );

  /**
   * Wait for the WASM engine to be ready before issuing bridge calls.
   * Uses the single readiness signal published by engine-bridge once
   * start_engine has actually returned; throws after a timeout so the
   * call site surfaces a diagnostic instead of a silent failure.
   */
  const waitForEngineReady = useCallback(async () => {
    await waitForEditorReady();
  }, []);

  /**
   * Persist the active graph body to OPFS (TASK-81).
   *
   * `dispatch_logic_command` / `undo_logic` / `redo_logic` only mutate the
   * in-session document; the Rust side never writes the body back (only
   * `create_logic_graph_asset` saves, with an empty graph). Without this
   * save, every edit vanishes on reload and `open` resurrects the empty
   * created body. Throws when the write fails so callers surface the
   * failure instead of reporting a durable edit that is not durable.
   */
  const persistCurrentGraph = useCallback(async () => {
    const graphJson = (await callBridge("get_logic_graph")) as string;
    const parsed = JSON.parse(graphJson) as LogicGraphAsset;
    if (!parsed.logical_path) return;
    const result = await opfsSaveFile(
      logicGraphBodyPath(parsed.logical_path),
      graphJson,
    );
    if (!result.ok) {
      throw new Error(
        `Could not persist logic graph: ${result.error ?? "unknown OPFS error"}`,
      );
    }
  }, []);

  /**
   * Refresh the logic log state from WASM.
   *
   * TASK-483: outcomes land on the shared per-capability health
   * instead of a per-instance `console.error` — unavailable clears
   * the published state (nothing stale is presented as current),
   * failure keeps the last known state under a `failed` health, and
   * success clears any recorded outcome. The bridge store dedupes
   * reporting across every mounted hook instance.
   */
  const refreshLogState = useCallback(async () => {
    try {
      await waitForEngineReady();
      const stateJson = (await callBridge("get_logic_log_state")) as string;
      setLogState(JSON.parse(stateJson));
      noteLogicReadOutcome("logState", null);
    } catch (e) {
      const outcome = classifyLogicReadError(e);
      if (outcome.status === "unavailable") setLogState(DEFAULT_LOG_STATE);
      noteLogicReadOutcome("logState", outcome);
    }
  }, [waitForEngineReady]);

  /**
   * Refresh the graph from WASM.
   */
  const refreshGraph = useCallback(async () => {
    try {
      await waitForEngineReady();
      const graphJson = (await callBridge("get_logic_graph")) as string;
      setGraph(JSON.parse(graphJson));
      noteLogicReadOutcome("graph", null);
    } catch (e) {
      // TASK-367: "No logic graph open" is the normal startup state
      // (no graph focused yet), not a failure — `logic-api.getActive`
      // already resolves it to null. Every hook instance mounts with
      // a refresh, so logging it as an error put two false errors in
      // the Console tab on every boot while Problems correctly read
      // clean. Treat it as the empty state (health stays available).
      if (String(e).includes("No logic graph open")) {
        noteLogicReadOutcome("graph", null);
        setGraph(null);
        return;
      }
      // TASK-483: unavailable/failed are health, not hook errors.
      const outcome = classifyLogicReadError(e);
      if (outcome.status === "unavailable") setGraph(null);
      noteLogicReadOutcome("graph", outcome);
    }
  }, [waitForEngineReady]);

  /**
   * Refresh descriptors from the registry.
   */
  const refreshDescriptors = useCallback(async () => {
    try {
      await waitForEngineReady();
      const descJson = (await callBridge("get_node_descriptors")) as string;
      setDescriptors(JSON.parse(descJson));
      noteLogicReadOutcome("descriptors", null);
    } catch (e) {
      const outcome = classifyLogicReadError(e);
      if (outcome.status === "unavailable") setDescriptors([]);
      noteLogicReadOutcome("descriptors", outcome);
    }
  }, [waitForEngineReady]);

  /**
   * Refresh everything.
   */
  const refresh = useCallback(async () => {
    await Promise.all([refreshGraph(), refreshLogState()]);
  }, [refreshGraph, refreshLogState]);

  // RF1: Refresh from WASM on mount
  useEffect(() => {
    refresh();
  }, [refresh]);

  /**
   * Open an existing logic graph asset from OPFS.
   * Loads the catalog entry and body into the active graph slot.
   */
  const open = useCallback(
    async (assetId: string) => {
      try {
        const graphJson = await openLogicGraphAsset(assetId);
        setGraph(JSON.parse(graphJson));
        await refreshLogState();
      } catch (e) {
        console.error("useLogicGraph: open failed:", e);
        throw e;
      }
    },
    [refreshLogState],
  );

  // TASK-81: the RecipePicker blank button fires onStartBlank and
  // onSelect(null) back to back, so two create calls for the same graph
  // overlap. Dedupe by key: the second caller joins the in-flight
  // create instead of racing a second bridge create + restore replay
  // (which would fail on duplicate node ids).
  const createInFlight = useRef<{
    key: string;
    promise: Promise<void>;
  } | null>(null);

  /**
   * Create a new empty logic graph.
   */
  const create = useCallback(
    (assetId: string, logicalPath: string): Promise<void> => {
      const key = `${assetId}\n${logicalPath}`;
      if (createInFlight.current?.key === key) {
        return createInFlight.current.promise;
      }
      const promise = (async () => {
        try {
          // TASK-81: a body persisted by an earlier session must survive.
          // The bridge create overwrites the OPFS body with an empty graph
          // and the logic catalog is session-only, so after a reload the
          // blank-graph flow is the only way back in — keep the saved body
          // aside and restore it instead of silently discarding the work.
          const bodyPath = logicGraphBodyPath(logicalPath);
          const persisted = await opfsLoadFile(bodyPath);
          const persistedText = persisted.ok ? persisted.value : undefined;
          let persistedGraph: LogicGraphAsset | null = null;
          if (persistedText) {
            try {
              persistedGraph = JSON.parse(persistedText) as LogicGraphAsset;
            } catch {
              persistedGraph = null;
            }
          }

          await await callBridge(
            "create_logic_graph_asset",
            assetId,
            logicalPath,
          );

          if (persistedGraph?.asset_id === assetId) {
            // Replay the saved body through the same dispatch channel as
            // user edits. Writing the file back is not enough: the Rust
            // project store reads from its in-memory mirror, which a raw
            // OPFS write bypasses, so `open` would still load the empty
            // body the bridge create just saved.
            const commands: object[] = [];
            for (const node of persistedGraph.nodes ?? []) {
              commands.push({
                type: "AddNode",
                node_id: node.node_id,
                role: node.role,
                node_type_id: node.node_type_id,
                field_values: node.field_values,
                controller_id: node.controller_id ?? null,
              });
            }
            for (const edge of persistedGraph.edges ?? []) {
              commands.push({
                type: "ConnectPorts",
                from_node: edge.from_node,
                from_port: edge.from_port,
                to_node: edge.to_node,
                to_port: edge.to_port,
              });
            }
            if (commands.length > 0) {
              await callBridge(
                "dispatch_logic_command",
                JSON.stringify({
                  type: "Batch",
                  label: "restore-persisted-graph",
                  commands,
                }),
              );
              await persistCurrentGraph();
            }
          }

          // TASK-44: the catalog gained an entry — invalidate the App
          // catalog list immediately instead of waiting for a poll tick.
          // Emitted only on success; failures fall through to catch.
          emitLogicGraphCatalogChanged();
          await refresh();
          await refreshDescriptors();
        } catch (e) {
          console.error("useLogicGraph: create failed:", e);
          throw e;
        }
      })();
      createInFlight.current = { key, promise };
      const clear = () => {
        if (createInFlight.current?.promise === promise) {
          createInFlight.current = null;
        }
      };
      void promise.then(clear, clear);
      return promise;
    },
    [refresh, refreshDescriptors, persistCurrentGraph],
  );

  /**
   * Create the default empty logic graph for editor mode entry.
   * Called automatically when entering logic mode with no active graph.
   */
  const createDefault = useCallback(async () => {
    await create("default", "logic/default");
  }, [create]);

  /**
   * Dispatch a LogicCommand to the open graph.
   * Sends the raw command JSON directly — Rust dispatch_logic_command parses
   * a flat LogicCommand (#[serde(tag="type")]), not an envelope.
   */
  const dispatch = useCallback(
    async (command: object): Promise<string> => {
      const result = (await callBridge(
        "dispatch_logic_command",
        JSON.stringify(command),
      )) as string;
      // TASK-81: the bridge only mutates the in-session document; persist
      // the new body to OPFS so the edit survives a reload. A failed
      // persist throws — the edit is live but not durable, and the
      // caller must say so instead of reporting success.
      await persistCurrentGraph();
      // Refresh graph and log state after dispatch
      await refresh();
      return result;
    },
    [refresh, persistCurrentGraph],
  );

  /**
   * Undo the last logic command.
   */
  const undo = useCallback(async () => {
    await await callBridge("undo_logic");
    // TASK-81: undo mutates the document too — keep the OPFS body in sync.
    await persistCurrentGraph();
    await refresh();
  }, [refresh, persistCurrentGraph]);

  /**
   * Redo the next logic command.
   */
  const redo = useCallback(async () => {
    await await callBridge("redo_logic");
    // TASK-81: redo mutates the document too — keep the OPFS body in sync.
    await persistCurrentGraph();
    await refresh();
  }, [refresh, persistCurrentGraph]);

  /**
   * Bind a LogicGraphAsset (recipe) to a Scene Instance.
   *
   * @param sceneInstanceId - Stable ID of the Scene Instance
   * @param recipeId        - Asset ID of the LogicGraphAsset recipe
   * @param fieldOverrides  - Optional field overrides
   * @returns binding_id string
   */
  const bind = useCallback(
    async (
      sceneInstanceId: string,
      recipeId: string,
      fieldOverrides: Record<string, unknown> = {},
    ): Promise<string> => {
      try {
        const bindingId = await bindLogicInstance(
          sceneInstanceId,
          recipeId,
          fieldOverrides,
        );
        return bindingId;
      } catch (e) {
        console.error("useLogicGraph: bind failed:", e);
        throw e;
      }
    },
    [],
  );

  /**
   * Unbind a logic binding from a Scene Instance.
   *
   * @param sceneInstanceId - Stable ID of the Scene Instance
   * @param bindingId      - Binding ID to remove
   */
  const unbind = useCallback(
    async (sceneInstanceId: string, bindingId: string): Promise<void> => {
      try {
        await unbindLogicInstance(sceneInstanceId, bindingId);
      } catch (e) {
        console.error("useLogicGraph: unbind failed:", e);
        throw e;
      }
    },
    [],
  );

  /**
   * Set (or update) a field override on an existing logic binding.
   *
   * @param bindingId - Binding ID to update
   * @param fieldPath - Field path within the bound graph
   * @param value     - New override value
   */
  const setFieldOverride = useCallback(
    async (
      bindingId: string,
      fieldPath: string,
      value: unknown,
    ): Promise<void> => {
      try {
        await setLogicFieldOverride(bindingId, fieldPath, value);
      } catch (e) {
        console.error("useLogicGraph: setFieldOverride failed:", e);
        throw e;
      }
    },
    [],
  );

  return {
    // State
    graph,
    logState,
    descriptors,
    /** TASK-483: shared logic-read health (same snapshot in every instance). */
    health,

    // Operations
    refresh,
    refreshGraph,
    refreshLogState,
    refreshDescriptors,
    open,
    create,
    createDefault,
    dispatch,
    undo,
    redo,
    bind,
    unbind,
    setFieldOverride,
  };
}
