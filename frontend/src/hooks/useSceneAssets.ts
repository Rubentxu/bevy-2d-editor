import {
  useEffect,
  useState,
  useCallback,
  useRef,
  useSyncExternalStore,
} from "react";
import {
  SceneAssetDocument,
  listSceneAssets,
  openSceneAsset,
  closeSceneAsset,
  getAssetDocumentJson,
  dispatchAssetCommand,
  undoAsset,
  redoAsset,
  getAssetLogState,
  saveSceneAsset,
  createSceneAsset,
  renameSceneAsset,
  duplicateSceneAsset,
  deleteSceneAsset,
  placeSceneInstance,
  removeSceneInstance,
  replaceSceneInstanceAsset,
  getSceneInstances,
} from "../services/scene-assets";
import {
  getEditorGateway,
  SCENE_CHANGED_EVENT,
} from "../services/EditorGateway";
import {
  SceneAssetsController,
  NoSceneLoadedError,
  NO_SCENE_LOADED_MESSAGE,
} from "./scene-assets-controller";

const DEFAULT_DOC: SceneAssetDocument | null = null;

/**
 * React hook for Scene Asset state and operations.
 *
 * Manages:
 * - Catalog entries (list of all Scene Assets)
 * - Current asset document (when one is open)
 * - Operation log state (for undo/redo/save dirty flag)
 * - Event-driven refresh (TASK-340): own CRUD/dispatch/undo/redo/save
 *   already refresh inline, `SCENE_CHANGED_EVENT` covers bridge-side
 *   scene moves, and a degraded 5 s poll bounds Rust-internal drift.
 *   Failures surface per resource in `errors` (TASK-473): a successful
 *   read clears only its own diagnostic and a failed one keeps the
 *   last good value, so a catalog failure survives a later successful
 *   log/instances refresh. The legacy shared `error` remains as the
 *   first failing resource in catalog → logState → instances →
 *   document order. Refresh state lives in `SceneAssetsController`;
 *   this hook is its React wiring.
 */
export function useSceneAssets() {
  // TASK-473: per-resource refresh state (catalog/logState/instances/
  // document) lives in the controller; identical outcomes publish no
  // new snapshot, so unchanged refreshes force no extra render.
  const controllerRef = useRef<SceneAssetsController | null>(null);
  if (controllerRef.current === null) {
    controllerRef.current = new SceneAssetsController({
      fetchCatalog: () => getEditorGateway().getSceneAssetCatalog(),
      fetchLogState: getAssetLogState,
      // TASK-494: classify the bridge's one exact absence string
      // into the typed cause here, at the boundary; downstream
      // code branches on the type/code, never on message text.
      fetchInstances: async () => {
        try {
          return await getSceneInstances();
        } catch (e) {
          if (e === NO_SCENE_LOADED_MESSAGE) throw new NoSceneLoadedError();
          throw e;
        }
      },
    });
  }
  const controller = controllerRef.current;
  const snapshot = useSyncExternalStore(
    controller.subscribe,
    controller.getSnapshot,
  );
  const { entries, logState, instances, errors, activeAssetId } = snapshot;
  // Legacy shared diagnostic: first failing resource in fixed
  // priority order, so it never depends on completion order either.
  const error =
    errors.catalog ?? errors.logState ?? errors.instances ?? errors.document;

  useEffect(() => () => controller.invalidate(), [controller]);

  const [assetDoc, setAssetDoc] = useState<SceneAssetDocument | null>(
    DEFAULT_DOC,
  );
  // activeAssetId is owned by the controller snapshot (TASK-494):
  // it changes atomically with the document epoch and the log
  // observation's tag, never independently of them.
  const [refreshTrigger, setRefreshTrigger] = useState(0);

  /**
   * Refresh the catalog entries from the backend. Uses the typed
   * `EditorGateway` for the read; the rest of the asset operations
   * still go through `services/scene-assets` until Wave D2/D3.
   */
  const refreshCatalog = useCallback(
    () => controller.refreshCatalog(),
    [controller],
  );

  /**
   * Refresh the asset log state. Keeps the legacy service wrapper
   * for now; this method is not yet in the gateway scope.
   */
  const refreshLogState = useCallback(
    () => controller.refreshLogState(),
    [controller],
  );

  /**
   * Refresh the scene instances from the backend.
   *
   * Quietly tolerates the typed no-scene-loaded absence that occurs on
   * every fresh page load before the user has loaded a scene — the
   * refresh effect fires before any user action. Other failures land
   * in `error`.
   */
  const refreshInstances = useCallback(
    () => controller.refreshInstances(),
    [controller],
  );

  /**
   * Full refresh - catalog + log state + instances.
   */
  const refresh = useCallback(() => controller.refresh(), [controller]);

  /**
   * Open a Scene Asset for editing.
   * @param assetId - The asset's stable ID
   */
  const open = useCallback(
    async (assetId: string) => {
      // TASK-494: begin the document epoch before any await, so a
      // slower earlier open can never publish over this one (or
      // over a close): every publish below re-checks the token.
      const epoch = controller.beginDocument(assetId);
      setAssetDoc(null);
      try {
        await openSceneAsset(assetId);
        if (!controller.isCurrentDocumentEpoch(epoch)) return;
        const docJson = await getAssetDocumentJson();
        if (!controller.isCurrentDocumentEpoch(epoch)) return;
        const doc = JSON.parse(docJson) as SceneAssetDocument;
        setAssetDoc(doc);
        await refreshLogState();
      } catch (e) {
        if (!controller.isCurrentDocumentEpoch(epoch)) return;
        // Failed open owns no document: drop the begun identity,
        // then record the failure in its own slot — TASK-340/473.
        controller.abortDocument(epoch);
        controller.recordError(
          "document",
          e instanceof Error ? e.message : String(e),
        );
        throw e;
      }
    },
    [controller, refreshLogState],
  );

  /**
   * Close the current Scene Asset (no save).
   */
  const close = useCallback(() => {
    closeSceneAsset();
    setAssetDoc(null);
    // TASK-494: ends the epoch — pending log reads can no longer
    // resurrect the closed asset's state or diagnostics.
    controller.endDocument();
  }, [controller]);

  /**
   * Dispatch an AssetCommand to the open asset.
   * @param command - The AssetCommand (without envelope)
   * @returns The result from the backend
   */
  const dispatch = useCallback(
    async (command: object): Promise<string> => {
      const epoch = controller.getDocumentEpoch();
      // TASK-78: send the bare AssetCommand. The WASM binding parses
      // `{"type": ...}` directly; the {command, metadata} envelope is
      // the scene surface's contract and made every asset dispatch
      // fail with "missing field `type`".
      const result = await dispatchAssetCommand(JSON.stringify(command));
      // TASK-494: if the document changed/closed mid-command, the
      // refreshed doc belongs to another epoch — publish nothing.
      if (!controller.isCurrentDocumentEpoch(epoch)) return result;
      const docJson = await getAssetDocumentJson();
      if (!controller.isCurrentDocumentEpoch(epoch)) return result;
      setAssetDoc(JSON.parse(docJson));
      await refreshLogState();
      return result;
    },
    [controller, refreshLogState],
  );

  /**
   * Undo the last asset command.
   */
  const undo = useCallback(async () => {
    const epoch = controller.getDocumentEpoch();
    await undoAsset();
    if (!controller.isCurrentDocumentEpoch(epoch)) return;
    const docJson = await getAssetDocumentJson();
    if (!controller.isCurrentDocumentEpoch(epoch)) return;
    setAssetDoc(JSON.parse(docJson));
    await refreshLogState();
  }, [controller, refreshLogState]);

  /**
   * Redo the next asset command.
   */
  const redo = useCallback(async () => {
    const epoch = controller.getDocumentEpoch();
    await redoAsset();
    if (!controller.isCurrentDocumentEpoch(epoch)) return;
    const docJson = await getAssetDocumentJson();
    if (!controller.isCurrentDocumentEpoch(epoch)) return;
    setAssetDoc(JSON.parse(docJson));
    await refreshLogState();
  }, [controller, refreshLogState]);

  /**
   * Save the current asset (body-first, then catalog).
   */
  const save = useCallback(async () => {
    await saveSceneAsset();
    await refreshLogState();
  }, [refreshLogState]);

  // ── CRUD operations ────────────────────────────────────────────────────────

  /**
   * Create a new Scene Asset.
   */
  const create = useCallback(
    async (name: string, role: string) => {
      await createSceneAsset(name, role);
      await refreshCatalog();
    },
    [refreshCatalog],
  );

  /**
   * Rename a Scene Asset.
   */
  const rename = useCallback(
    async (assetId: string, newPath: string) => {
      await renameSceneAsset(assetId, newPath);
      await refreshCatalog();
    },
    [refreshCatalog],
  );

  /**
   * Duplicate a Scene Asset.
   * NOTE: 1-arity (assetId only) per constraint C-1.
   */
  const duplicate = useCallback(
    async (assetId: string) => {
      await duplicateSceneAsset(assetId);
      await refreshCatalog();
    },
    [refreshCatalog],
  );

  /**
   * Delete a Scene Asset.
   */
  const deleteAsset = useCallback(
    async (assetId: string) => {
      await deleteSceneAsset(assetId);
      // If we had this asset open, close it
      if (assetId === activeAssetId) {
        close();
      }
      await refreshCatalog();
    },
    [activeAssetId, close, refreshCatalog],
  );

  // ── Scene Instance operations (PR3) ──────────────────────────────────────────

  /**
   * Place a Scene Asset as a new Scene Instance in the active scene.
   * @param assetId - The asset's stable ID from the catalog
   * @param translation - Optional translation {x, y}
   */
  const placeInstance = useCallback(
    async (assetId: string, translation?: { x: number; y: number }) => {
      await placeSceneInstance(assetId, translation);
      // Refresh instances after placing
      await refreshInstances();
    },
    [refreshInstances],
  );

  /**
   * Remove a Scene Instance from the active scene.
   * @param instanceId - The instance's stable ID
   */
  const removeInstance = useCallback(
    async (instanceId: string) => {
      await removeSceneInstance(instanceId);
      // Refresh instances after removing
      await refreshInstances();
    },
    [refreshInstances],
  );

  /**
   * Replace the asset of an existing Scene Instance.
   * @param instanceId - The instance's stable ID
   * @param newAssetId - The new asset's stable ID
   */
  const replaceInstanceAsset = useCallback(
    async (instanceId: string, newAssetId: string) => {
      await replaceSceneInstanceAsset(instanceId, newAssetId);
      // Refresh instances after replacing
      await refreshInstances();
    },
    [refreshInstances],
  );

  /**
   * Force a refresh trigger (increments counter to force re-render).
   */
  const forceRefresh = useCallback(() => {
    setRefreshTrigger((n) => n + 1);
  }, []);

  // Event-driven refresh (TASK-340, was a 500 ms poll): bridge-side
  // scene moves emit SCENE_CHANGED_EVENT, own operations refresh
  // inline above, focus/visibility re-checks recover misses, and a
  // degraded 5 s poll bounds Rust-internal drift. Equality guards in
  // the refreshers keep unchanged payloads render-free.
  useEffect(() => {
    void refresh();

    const onSceneChanged = () => void refresh();
    const onFocus = () => void refresh();
    const onVisibilityChange = () => {
      if (document.visibilityState === "visible") void refresh();
    };
    const interval = setInterval(() => {
      if (document.visibilityState === "visible") void refresh();
    }, 5000);

    window.addEventListener(SCENE_CHANGED_EVENT, onSceneChanged);
    window.addEventListener("focus", onFocus);
    document.addEventListener("visibilitychange", onVisibilityChange);
    return () => {
      clearInterval(interval);
      window.removeEventListener(SCENE_CHANGED_EVENT, onSceneChanged);
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, [refresh]);

  return {
    // Catalog state
    entries,
    refreshCatalog,
    refreshLogState,
    refresh,
    error,
    // Per-resource diagnostics (TASK-473): keyed by the read that
    // failed; each clears only when that same resource recovers.
    errors,

    // Active asset state
    assetDoc,
    activeAssetId,

    // Log state
    logState,
    dirty: logState.dirty,

    // Asset operations
    open,
    close,
    dispatch,
    undo,
    redo,
    save,

    // CRUD
    create,
    rename,
    duplicate,
    deleteAsset: deleteAsset,

    // Scene Instances (PR3)
    instances,
    refreshInstances,
    placeInstance,
    removeInstance,
    replaceInstanceAsset,

    // Force refresh
    forceRefresh,
  };
}
