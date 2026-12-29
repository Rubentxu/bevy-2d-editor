import { useEffect, useCallback, useSyncExternalStore } from "react";
import {
  openLogicGraphAsset,
  listLogicGraphAssets,
  bindLogicInstance,
  unbindLogicInstance,
  setLogicFieldOverride,
  emitLogicGraphCatalogChanged,
} from "../services/logic-graphs";
import { waitForEditorReady } from "../editor-ready/wait";
import {
  callBridge,
  callBridgeSync,
  abandonLogicActivation,
  beginLogicActivation,
  getLogicReadHealth,
  getLogicReadObservation,
  getPendingLogicActivation,
  joinLogicRead,
  publishLogicActivation,
  publishLogicRead,
  subscribeLogicReadObservation,
  type LogicReadDataAction,
  type LogicReadHealth,
  type LogicReadOutcome,
} from "../services/bridge-call";
import { opfsLoadFile, opfsSaveFile } from "../opfs-bridge";
import { isExportUnavailableError } from "../services/EditorGateway";

export type { LogicReadHealth } from "../services/bridge-call";

/**
 * TASK-511: named outcome of an activation (open) intent. `applied`
 * means the opened document is the published active graph.
 * `superseded` means a newer navigation intent replaced this one
 * while it was in flight — the newer intent owns the outcome, this
 * one is abandoned by name, never silently dropped. A
 * dead-connection (stale-epoch) result is retried once against the
 * recovered connection inside `open`; only if that also fails does
 * `open` throw, naming the failure to the caller.
 */
export interface LogicOpenOutcome {
  applied: boolean;
  assetId: string;
  reason?: "superseded";
}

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

// Cleared/never-read defaults for the shared observation (TASK-495):
// `graph` defaults to null, `descriptors` to the shared empty list.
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
 * TASK-495: the legitimate-empty case for the graph read, by type.
 * The Rust `get_logic_graph` binding throws the exact JsValue string
 * below when no graph is focused (editor-bevy `lib.rs`), and
 * `logic-api.getActive` already keys on the same exact value. Empty
 * is therefore an exact-match classification published as
 * `available` health with a `null` payload — never a substring guess,
 * and never confused with `unavailable` (binding absent) or `failed`
 * (thrown read), which carry their own health status.
 */
const NO_LOGIC_GRAPH_OPEN_MESSAGE = "No logic graph open";

function isNoLogicGraphOpen(e: unknown): boolean {
  return (
    (e instanceof Error ? e.message : String(e)) === NO_LOGIC_GRAPH_OPEN_MESSAGE
  );
}

interface LogicReadResult {
  action: LogicReadDataAction;
  outcome: LogicReadOutcome | null;
}

/**
 * Failure lane shared by the three reads: `unavailable` clears the
 * published payload (nothing stale is presented as current), while
 * `failed` keeps the last accepted payload under a failed health.
 * The data action and the outcome travel together into one
 * `publishLogicRead` call, so no consumer can observe one without
 * the other.
 */
function classifyReadFailure(e: unknown): LogicReadResult {
  const outcome = classifyLogicReadError(e);
  return outcome.status === "unavailable"
    ? { action: { kind: "clear" }, outcome }
    : { action: { kind: "keep" }, outcome };
}

/**
 * TASK-780 (AC3): the last graph a successful bridge READ returned.
 * Only read-backed publications latch here — an activation publish
 * (open) followed by a degraded mount read must not manufacture a
 * "last valid" graph (TASK-595 degraded-open race). The editor
 * preserves exactly this graph while the bridge is degraded.
 */
let lastValidReadGraph: LogicGraphAsset | null = null;

export function getLastValidReadGraph(): LogicGraphAsset | null {
  return lastValidReadGraph;
}

async function loadGraphRead(): Promise<LogicReadResult> {
  try {
    await waitForEditorReady();
    const graphJson = (await callBridge("get_logic_graph")) as string;
    if (!graphJson) {
      return { action: { kind: "set", value: null }, outcome: null };
    }
    const value = JSON.parse(graphJson) as LogicGraphAsset;
    lastValidReadGraph = value;
    return {
      action: { kind: "set", value },
      outcome: null,
    };
  } catch (e) {
    if (isNoLogicGraphOpen(e)) {
      return { action: { kind: "set", value: null }, outcome: null };
    }
    return classifyReadFailure(e);
  }
}

async function loadLogStateRead(): Promise<LogicReadResult> {
  try {
    await waitForEditorReady();
    const stateJson = (await callBridge("get_logic_log_state")) as string;
    return {
      action: {
        kind: "set",
        value: JSON.parse(stateJson) as LogicLogState,
      },
      outcome: null,
    };
  } catch (e) {
    return classifyReadFailure(e);
  }
}

async function loadDescriptorsRead(): Promise<LogicReadResult> {
  try {
    await waitForEditorReady();
    const descJson = (await callBridge("get_node_descriptors")) as string;
    return {
      action: {
        kind: "set",
        value: JSON.parse(descJson) as NodeDescriptor[],
      },
      outcome: null,
    };
  } catch (e) {
    return classifyReadFailure(e);
  }
}

/**
 * Shared refreshes (TASK-495): every mounted instance joins the same
 * single-flight load per capability, and the result publishes once
 * into the shared observation. `force` starts a superseding load —
 * used after mutations so the refresh can never join (or be
 * overwritten by) a pre-mutation in-flight read. These never reject:
 * failures are the published health, as since TASK-483.
 */
async function refreshGraphShared(force: boolean): Promise<void> {
  const { token, promise } = joinLogicRead("graph", loadGraphRead, { force });
  const result = await promise;
  publishLogicRead("graph", token, result.action, result.outcome);
}

async function refreshLogStateShared(force: boolean): Promise<void> {
  const { token, promise } = joinLogicRead("logState", loadLogStateRead, {
    force,
  });
  const result = await promise;
  publishLogicRead("logState", token, result.action, result.outcome);
}

async function refreshDescriptorsShared(force: boolean): Promise<void> {
  const { token, promise } = joinLogicRead("descriptors", loadDescriptorsRead, {
    force,
  });
  const result = await promise;
  publishLogicRead("descriptors", token, result.action, result.outcome);
}

async function refreshShared(force: boolean): Promise<void> {
  await Promise.all([refreshGraphShared(force), refreshLogStateShared(force)]);
}

/**
 * The one current logic observation, composed from the shared store:
 * data and health always come from the same published snapshot, in
 * every mounted instance (App, inspector, logic editor). Memoized so
 * `useSyncExternalStore` sees a stable identity while nothing changed.
 */
interface LogicObservation {
  graph: LogicGraphAsset | null;
  logState: LogicLogState;
  descriptors: NodeDescriptor[];
  health: LogicReadHealth;
}

// Shared empty defaults. Consumers treat the observation as read-only;
// the engine store hands out these exact values for "cleared/none".
const EMPTY_DESCRIPTORS: NodeDescriptor[] = [];

let logicSnapshotCache: LogicObservation | null = null;

function getLogicSnapshot(): LogicObservation {
  const graph =
    (getLogicReadObservation("graph").data as LogicGraphAsset | undefined) ??
    null;
  const logState =
    (getLogicReadObservation("logState").data as LogicLogState | undefined) ??
    DEFAULT_LOG_STATE;
  const descriptors =
    (getLogicReadObservation("descriptors").data as
      NodeDescriptor[] | undefined) ?? EMPTY_DESCRIPTORS;
  const health = getLogicReadHealth();
  const prev = logicSnapshotCache;
  if (
    prev &&
    prev.graph === graph &&
    prev.logState === logState &&
    prev.descriptors === descriptors &&
    prev.health === health
  ) {
    return prev;
  }
  logicSnapshotCache = { graph, logState, descriptors, health };
  return logicSnapshotCache;
}

function subscribeLogicSnapshot(listener: () => void): () => void {
  return subscribeLogicReadObservation(listener);
}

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
async function persistCurrentGraphShared(): Promise<void> {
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
}

// TASK-81 dedupe, module-shared (TASK-495): the RecipePicker blank
// button fires onStartBlank and onSelect(null) back to back, so two
// create calls for the same graph overlap. Dedupe by key across every
// mounted instance: the second caller joins the in-flight create
// instead of racing a second bridge create + restore replay (which
// would fail on duplicate node ids).
let createInFlight: { key: string; promise: Promise<void> } | null = null;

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
  // TASK-495: the one current logic observation (graph + logState +
  // descriptors + health), published atomically by the shared store
  // in engine-bridge and composed by `getLogicSnapshot`. Every
  // mounted instance (App, inspector, logic editor) observes the
  // identical snapshot; empty legitimate data (no graph open, empty
  // descriptors/log) reads as `available` with the empty payload;
  // absence and failure surface as `unavailable`/`failed` health
  // beside the payload that belongs to that same publication.
  const observation = useSyncExternalStore(
    subscribeLogicSnapshot,
    getLogicSnapshot,
    getLogicSnapshot,
  );
  const { graph, logState, descriptors, health } = observation;

  /**
   * Refresh one read lane from WASM through the shared observation.
   * Without `force`, concurrent instances join the single in-flight
   * load; mutation paths pass `{ force: true }` to supersede it.
   * Never rejects: outcomes publish as health (TASK-483/495).
   */
  const refreshGraph = useCallback(
    (opts?: { force?: boolean }) => refreshGraphShared(opts?.force ?? false),
    [],
  );
  const refreshLogState = useCallback(
    (opts?: { force?: boolean }) => refreshLogStateShared(opts?.force ?? false),
    [],
  );
  const refreshDescriptors = useCallback(
    (opts?: { force?: boolean }) =>
      refreshDescriptorsShared(opts?.force ?? false),
    [],
  );
  const refresh = useCallback(
    (opts?: { force?: boolean }) => refreshShared(opts?.force ?? false),
    [],
  );

  // RF1: Refresh from WASM on mount. Concurrently mounted instances
  // share the one effective read per capability (TASK-495).
  useEffect(() => {
    void refresh();
  }, [refresh]);

  /**
   * Open an existing logic graph asset from OPFS.
   * Loads the catalog entry and body into the active graph slot.
   */
  const open = useCallback(
    async (assetId: string): Promise<LogicOpenOutcome> => {
      // TASK-511: the activation intent lives in its own lane —
      // ordinary graph reads/refreshes beginning or completing while
      // this open is in flight never invalidate it (before, they
      // minted the shared read sequence and the opened document was
      // silently rejected). A reconnect during the await makes the
      // result stale-epoch: the intent stays pending and the open is
      // re-applied ONCE against the recovered connection; a second
      // stale result (or a thrown retry) abandons the intent by name
      // and throws. A newer intent superseding this one returns a
      // named `superseded` outcome instead of publishing or throwing.
      let intent = beginLogicActivation(assetId);
      for (let attempt = 0; attempt < 2; attempt += 1) {
        try {
          const graphJson = await openLogicGraphAsset(assetId);
          if (
            publishLogicActivation(
              intent,
              JSON.parse(graphJson) as LogicGraphAsset,
            )
          ) {
            await refreshLogStateShared(true);
            return { applied: true, assetId };
          }
          if (getPendingLogicActivation()?.intentId !== intent.intentId) {
            return { applied: false, assetId, reason: "superseded" };
          }
          if (attempt === 0) {
            intent = beginLogicActivation(assetId);
            continue;
          }
          abandonLogicActivation(intent);
          throw new Error(
            `Could not open logic graph "${assetId}": connection changed twice while opening`,
          );
        } catch (e) {
          abandonLogicActivation(intent);
          console.error("useLogicGraph: open failed:", e);
          throw e;
        }
      }
      // Unreachable: every path returns or throws inside the loop.
      return { applied: false, assetId, reason: "superseded" };
    },
    [],
  );

  /**
   * Create a new empty logic graph.
   */
  const create = useCallback(
    (assetId: string, logicalPath: string): Promise<void> => {
      const key = `${assetId}\n${logicalPath}`;
      if (createInFlight?.key === key) {
        return createInFlight.promise;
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
              await persistCurrentGraphShared();
            }
          }

          // TASK-44: the catalog gained an entry — invalidate the App
          // catalog list immediately instead of waiting for a poll tick.
          // Emitted only on success; failures fall through to catch.
          emitLogicGraphCatalogChanged();
          // TASK-495: post-mutation reads force fresh loads (never
          // join a pre-create in-flight read); descriptors simply
          // join any in-flight load.
          await Promise.all([
            refreshGraphShared(true),
            refreshLogStateShared(true),
            refreshDescriptorsShared(false),
          ]);
        } catch (e) {
          console.error("useLogicGraph: create failed:", e);
          throw e;
        }
      })();
      createInFlight = { key, promise };
      const clear = () => {
        if (createInFlight?.promise === promise) {
          createInFlight = null;
        }
      };
      void promise.then(clear, clear);
      return promise;
    },
    [],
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
  const dispatch = useCallback(async (command: object): Promise<string> => {
    const result = (await callBridge(
      "dispatch_logic_command",
      JSON.stringify(command),
    )) as string;
    // TASK-81: the bridge only mutates the in-session document; persist
    // the new body to OPFS so the edit survives a reload. A failed
    // persist throws — the edit is live but not durable, and the
    // caller must say so instead of reporting success.
    await persistCurrentGraphShared();
    // Refresh graph and log state after dispatch (forced: a
    // pre-dispatch in-flight read must never overwrite this).
    await refreshShared(true);
    return result;
  }, []);

  /**
   * Undo the last logic command.
   */
  const undo = useCallback(async () => {
    await await callBridge("undo_logic");
    // TASK-81: undo mutates the document too — keep the OPFS body in sync.
    await persistCurrentGraphShared();
    await refreshShared(true);
  }, []);

  /**
   * Redo the next logic command.
   */
  const redo = useCallback(async () => {
    await await callBridge("redo_logic");
    // TASK-81: redo mutates the document too — keep the OPFS body in sync.
    await persistCurrentGraphShared();
    await refreshShared(true);
  }, []);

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
    /** TASK-495: shared logic observation health (same snapshot in every instance). */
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
