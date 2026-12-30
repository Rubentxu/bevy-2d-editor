import {
  Suspense,
  lazy,
  useEffect,
  useState,
  useCallback,
  useMemo,
  useRef,
  useSyncExternalStore,
} from "react";
import "./styles.css";
import { initEngine, isEngineReady } from "./engine-bridge";
import { createWebMcpAdapter } from "./services/webmcp-adapter";
import { createHttpHostBuildExecutor } from "./services/webmcp-host-build";
import { getEditorGateway } from "./services/EditorGateway";
import { useSceneState, SceneDocument } from "./hooks/useSceneState";
import { useLogState } from "./hooks/useLogState";
import { useAppShortcuts } from "./hooks/useAppShortcuts";
import { useAIAssistant } from "./hooks/useAIAssistant";
import MenuBar from "./components/MenuBar";
import AppHeader from "./components/AppHeader";
import HierarchyPanel from "./components/HierarchyPanel";
import InspectorPanel from "./components/InspectorPanel";
import AIAssistantPanel, { type TaskMode } from "./components/AIAssistantPanel";
import ExportRustModal from "./components/ExportRustModal";
import ValidationCenter from "./components/ValidationCenter";
import SaveSceneModal from "./components/SaveSceneModal";
import PromptDialog from "./components/PromptDialog";
import ConfirmDialog from "./components/ConfirmDialog";
import AssetDefinitionWindow from "./components/AssetDefinitionWindow";
import SceneTabs from "./components/SceneTabs";
import UnsavedChangesDialog from "./components/UnsavedChangesDialog";
import ProjectAssetBrowser from "./components/ProjectAssetBrowser";
import AssetAuthoringView from "./components/AssetAuthoringView";
import AssetUnsavedChangesDialog from "./components/AssetUnsavedChangesDialog";
import { TilesetPanel } from "./components/TilesetPanel";
import { AutoLayerPanel } from "./components/AutoLayerPanel";
import GameOverlay from "./components/GameOverlay";
import ConsoleTab from "./components/ConsoleTab";
import StatusBar from "./components/StatusBar";
import PwaStatus from "./pwa/PwaStatus";
import ViewportControls from "./components/ViewportControls";
import CommandPalette from "./components/CommandPalette";
import { studioBackgroundReason } from "./components/StudioWindow";
import CheatSheet from "./components/CheatSheet";
import type { NavigationTarget } from "./types/navigation";
import type { CodeEditorActions } from "./components/CodeEditor";
import type { CodeEditorReturnSession } from "./hooks/code-file-intent";

const LogicGraphEditor = lazy(() => import("./components/LogicGraphEditor"));
import { useCanvasViewport } from "./hooks/useCanvasViewport";
import { useDockResize } from "./hooks/useDockResize";
import { useEditorWorkspaceController } from "./hooks/useEditorWorkspaceController";
import { useSceneHandlers } from "./hooks/useSceneHandlers";
import { useAppModeController } from "./hooks/useAppModeController";
import { useLogicBindingCommand } from "./hooks/logic-binding-command";
import { useAppCommandPalette } from "./hooks/useAppCommandPalette";
import { useSearchBridges } from "./hooks/useSearchBridges";
import { useFullscreenBody } from "./hooks/useFullscreenBody";
import { AppShell } from "./components/AppShell";
import type {
  DockableRegion,
  FloatingPanelState,
  PanelId,
} from "./hooks/useDockPrefs";
import DockLayout from "./components/Dock/DockLayout";
import LeftDock from "./components/Dock/LeftDock";
import CenterDock from "./components/Dock/CenterDock";
import { FloatingPanel } from "./components/FloatingPanel/FloatingPanel";
import RightDock from "./components/Dock/RightDock";
import BottomDock from "./components/Dock/BottomDock";
import AssetNavigator from "./components/AssetNavigator";
import { useScenes } from "./hooks/useScenes";
import { createSceneFeature } from "./features/scene/scene-feature";
import { useSceneAssets } from "./hooks/useSceneAssets";
import { useLogicGraph } from "./hooks/useLogicGraph";
import {
  listLogicGraphAssets,
  openLogicGraphAsset,
  getLogicGraphCatalogRevision,
  subscribeLogicGraphCatalogEvents,
  type LogicGraphCatalogEntry,
} from "./services/logic-graphs";
import { ToastProvider, useToasts } from "./hooks/useToasts";
import Toasts from "./components/Toasts";
import { useFullscreen } from "./hooks/useFullscreen";
import {
  sceneCreate,
  sceneSwitch,
  sceneSwitchCommit,
  sceneDelete,
  sceneRename,
} from "./services/scenes";
import { type TilesetMetadata } from "./services/tilesets";
import {
  type AutoLayerPayload,
  type LevelLayerPayload,
  type SceneAssetDefinitionView,
  placeSceneInstance,
} from "./services/scene-assets";
import { findSourceLocation } from "./services/code-files";
import WorldWorkspace from "./components/WorldWorkspace";
import {
  subscribeWorldDirty,
  getWorldDirtySnapshot,
} from "./hooks/useWorldWorkspace";

// TASK-28: local duplicate `EditorMode` alias removed (was unused
// in this file; the canonical type lives in components/MenuBar and
// editorModeBridge). Remaining duplicate definitions are reported,
// not unified — the navigation code does not force it.

/**
 * Loopback Studio sidecar named by the page URL's
 * `?studio-host=` parameter (TASK-641), or undefined when the
 * operator did not link Studio for this page load. Only
 * http(s) loopback bases are honored — the TASK-639 sidecar
 * binds 127.0.0.1 and refuses foreign `Host` headers anyway;
 * refusing here too keeps a stray parameter from pointing the
 * session at a non-local origin.
 */
function studioHostExecutorFromLocation() {
  if (typeof window === "undefined") return undefined;
  const raw = new URLSearchParams(window.location.search).get("studio-host");
  if (!raw) return undefined;
  let url: URL;
  try {
    url = new URL(raw);
  } catch {
    return undefined;
  }
  const loopback =
    url.hostname === "127.0.0.1" ||
    url.hostname === "localhost" ||
    url.hostname === "::1";
  if (!loopback || (url.protocol !== "http:" && url.protocol !== "https:")) {
    return undefined;
  }
  return createHttpHostBuildExecutor({
    baseUrl: `${url.protocol}//${url.host}`,
  });
}

// TASK-782: allowed-action labels for the placement refusal dialog. The
// allowed actions themselves are decided by the Rust definition read-model;
// this only presents them.
function allowedActionLabel(action: string): string | null {
  switch (action) {
    case "reassign_asset":
      return "reasignar la instancia";
    case "remove_instance":
      return "quitar la instancia";
    case "browse_resources":
      return "elegir otro recurso en la biblioteca";
    case "open_definition":
      return "abrir la definición";
    case "place_instance":
      return "colocar una instancia";
    default:
      return null;
  }
}

function placementBlockedMessage(view: SceneAssetDefinitionView): string {
  let cause: string;
  switch (view.status) {
    case "missing_asset":
      cause = `El recurso «${view.logical_path}» no está en el catálogo del proyecto.`;
      break;
    case "incompatible_role":
      cause = `El rol «${view.role ?? "desconocido"}» no se puede colocar como instancia en la escena.`;
      break;
    case "missing_body":
      cause = `El cuerpo del recurso «${view.logical_path}» no está disponible.`;
      break;
    default:
      cause = "La definición no está disponible.";
  }
  const allowed = view.allowed_actions
    .map(allowedActionLabel)
    .filter((label): label is string => label !== null);
  return allowed.length > 0
    ? `${cause} La escena se mantiene sin cambios. Acción permitida: ${allowed.join(", ")}.`
    : `${cause} La escena se mantiene sin cambios.`;
}

export default function App() {
  return (
    <ToastProvider>
      <AppInner />
    </ToastProvider>
  );
}

function AppInner() {
  const [ready, setReady] = useState(false);
  const [initError, setInitError] = useState<string | null>(null);

  const { addToast } = useToasts();

  const { scene, refresh, dispatch, dispatchEntityMutation } = useSceneState();

  // Workspace-level composition state (mode, multi-select, dirty
  // guards, test bridge) lives in the controller hook so App.tsx can
  // stay a pure composition root. The scene-order option is filled in
  // after `scene` is hydrated, so the range-select helper is wired
  // through a layout effect to avoid a TDZ.
  const workspace = useEditorWorkspaceController({
    sceneOrderForRangeSelect: scene?.entities.map((e) => e.id),
  });
  const {
    editorMode,
    setEditorMode,
    selectedIds,
    lastClickedId,
    selectedEntityId,
    selectEntity,
    setSelectedEntityId,
    setSelectedIds,
    clearSelection,
    pendingNavigation,
    setPendingNavigation,
    // TASK-27 spike: document tabs over the global mode.
    documentTabs,
    // TASK-720: guard channel + deferred target as one slot.
    pendingDocumentGuard,
    setPendingDocumentGuard,
    // TASK-757: asset-authoring return origin (World node or Scene).
    assetOrigin,
    setAssetOrigin,
    // TASK-28: close/play-return/bridge-guard surface.
    removeDocumentTab,
    documentModeBeforePlay,
    setExternalModeRequest,
    bindTestHooks,
  } = workspace;

  // TASK-180: live selection snapshot for the WebMCP adapter's
  // `inspect` context. Assigned during render (same pattern as
  // `bindTestHooks()` below) so the getter always reads the current
  // selection without re-registering tools on selection changes.
  const webmcpSelectionRef = useRef<{
    selectedEntityId: string | null;
    selectedEntityIds: string[];
  }>({ selectedEntityId: null, selectedEntityIds: [] });
  webmcpSelectionRef.current = {
    selectedEntityId,
    selectedEntityIds: [...selectedIds],
  };

  // v0.82 P2 (ADR-0025 §F8 + §F7): Esc clears selection; Ctrl/Cmd+A
  // selects every entity. Both pass through when a text input or
  // context menu is focused so we don't fight the user's editing.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null;
      if (t) {
        const tag = (t.tagName ?? "").toLowerCase();
        if (
          tag === "input" ||
          tag === "textarea" ||
          t.isContentEditable ||
          tag === "select"
        ) {
          return;
        }
      }
      if (e.key === "Escape") {
        if (selectedIds.size > 0 || lastClickedId) {
          clearSelection();
          e.preventDefault();
        }
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "a") {
        if (!scene?.entities?.length) return;
        // Wave D2: workspace exposes `selectAll` through `setSelectedIds`
        // path — go through the controller's domain by setting
        // `lastClickedId` is not enough; the controller's `setSelectedIds`
        // is internal. For now, replicate the same call as before by
        // toggling each id off/on (preserves the contract).
        setSelectedIds(new Set(scene.entities.map((e) => e.id)));
        e.preventDefault();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [clearSelection, selectedIds.size, lastClickedId, scene, setSelectedIds]);

  const logState = useLogState();
  const { zoom, pan, reset: resetViewport, fitToContent } = useCanvasViewport();
  const [isDragOverCanvas, setIsDragOverCanvas] = useState(false);
  const [commandPaletteOpen, setCommandPaletteOpen] = useState(false);
  const [cheatSheetOpen, setCheatSheetOpen] = useState(false);
  const [renameRequestTick, setRenameRequestTick] = useState(0);
  const [aiPanelOpen, setAiPanelOpen] = useState(false);
  // v2 AI task mode + context source toggles (PR4 correction)
  const [taskMode, setTaskMode] = useState<TaskMode>("ask");
  const [enabledSources, setEnabledSources] = useState<Set<string>>(new Set());
  const [validationCenterOpen, setValidationCenterOpen] = useState(false);
  const [tilesetPanelOpen, setTilesetPanelOpen] = useState(false);
  const [selectedTilesetId, setSelectedTilesetId] = useState<string | null>(
    null,
  );
  const [leftCollapsed, setLeftCollapsed] = useState(false);
  const [autoLayerPanelOpen, setAutoLayerPanelOpen] = useState(false);
  // TASK-758: one shared full-window studio route. A single active
  // studio keeps the three visibility flags mutually exclusive while
  // preserving the existing boolean/updater setter contract consumed
  // by the panel handlers and their tests.
  const [activeStudio, setActiveStudio] = useState<
    | "rig"
    | "atlas"
    | "sprite"
    | "sound"
    | "physics"
    | "illumination"
    | "localization"
    | "screenflow"
    | null
  >(null);
  const setStudioOpen = useCallback(
    (
      studio:
        | "rig"
        | "atlas"
        | "sprite"
        | "sound"
        | "physics"
        | "illumination"
        | "localization"
        | "screenflow",
      open: boolean | ((prev: boolean) => boolean),
    ) => {
      setActiveStudio((prev) => {
        const wasOpen = prev === studio;
        const nextOpen = typeof open === "function" ? open(wasOpen) : open;
        if (nextOpen) return studio;
        return wasOpen ? null : prev;
      });
    },
    [],
  );
  const setRigStudioOpen = useCallback(
    (open: boolean | ((prev: boolean) => boolean)) =>
      setStudioOpen("rig", open),
    [setStudioOpen],
  );
  const setAtlasStudioOpen = useCallback(
    (open: boolean | ((prev: boolean) => boolean)) =>
      setStudioOpen("atlas", open),
    [setStudioOpen],
  );
  const setSpriteStudioOpen = useCallback(
    (open: boolean | ((prev: boolean) => boolean)) =>
      setStudioOpen("sprite", open),
    [setStudioOpen],
  );
  const setSoundStudioOpen = useCallback(
    (open: boolean | ((prev: boolean) => boolean)) =>
      setStudioOpen("sound", open),
    [setStudioOpen],
  );
  const setPhysicsStudioOpen = useCallback(
    (open: boolean | ((prev: boolean) => boolean)) =>
      setStudioOpen("physics", open),
    [setStudioOpen],
  );
  // TASK-774: Illumination Studio — full-window illuminated sprite view.
  const setIlluminationStudioOpen = useCallback(
    (open: boolean | ((prev: boolean) => boolean)) =>
      setStudioOpen("illumination", open),
    [setStudioOpen],
  );
  const setLocalizationStudioOpen = useCallback(
    (open: boolean | ((prev: boolean) => boolean)) =>
      setStudioOpen("localization", open),
    [setStudioOpen],
  );
  const setScreenFlowStudioOpen = useCallback(
    (open: boolean | ((prev: boolean) => boolean)) =>
      setStudioOpen("screenflow", open),
    [setStudioOpen],
  );
  const rigStudioOpen = activeStudio === "rig";
  const atlasStudioOpen = activeStudio === "atlas";
  const spriteStudioOpen = activeStudio === "sprite";
  const soundStudioOpen = activeStudio === "sound";
  const physicsStudioOpen = activeStudio === "physics";
  const illuminationStudioOpen = activeStudio === "illumination";
  const localizationStudioOpen = activeStudio === "localization";
  const screenFlowStudioOpen = activeStudio === "screenflow";
  const [selectedAutoLayerId, setSelectedAutoLayerId] = useState<string | null>(
    null,
  );
  // TASK-782: read-only resource definition window target (instance or
  // library entry) and the scene resource library toggle. Neither touches
  // the focused asset slot nor switches the editor mode.
  const [definitionTarget, setDefinitionTarget] = useState<{
    assetRef: string;
    instanceId: string | null;
  } | null>(null);
  const [sceneLibraryOpen, setSceneLibraryOpen] = useState(false);
  const [exportRustOpen, setExportRustOpen] = useState(false);
  const [saveModalOpen, setSaveModalOpen] = useState(false);
  // TASK-542: Load-before-first-save empty-state dialog.
  const [noSavedProjectOpen, setNoSavedProjectOpen] = useState(false);
  const [saveWorkspacePresetOpen, setSaveWorkspacePresetOpen] = useState(false);
  const [aboutOpen, setAboutOpen] = useState(false);
  const [applyingIds, setApplyingIds] = useState<Set<string>>(new Set());
  const { scenes, currentId, refresh: refreshScenes } = useScenes();
  // TASK-720: the pending scene-switch intent lives in
  // `useSceneHandlers`' gate (destination + payload + generation
  // in one discriminated value); App no longer mirrors it as a
  // pair of loosely-coupled strings.

  // TASK-28: code editor dirty surface lifted from CodeEditor (which
  // only mounts in code mode) so the document guard can defer mode
  // switches instead of losing unsaved edits on unmount. Actions
  // are ref-held (registered by CodeEditor); state is change-only.
  const [codeDirty, setCodeDirty] = useState(false);
  const [codeFileName, setCodeFileName] = useState<string | null>(null);
  const codeActionsRef = useRef<CodeEditorActions | null>(null);
  // TASK-781: return session (last active file + cursor) held
  // above CodeEditor, which unmounts on every mode exit, so
  // returning to code mode recovers the file and cursor.
  const codeSessionRef = useRef<CodeEditorReturnSession | null>(null);
  const handleCodeDirtyChange = useCallback(
    (dirty: boolean, fileName: string | null) => {
      setCodeDirty((prev) => (prev === dirty ? prev : dirty));
      setCodeFileName((prev) => (prev === fileName ? prev : fileName));
    },
    [],
  );
  const registerCodeActions = useCallback(
    (actions: CodeEditorActions | null) => {
      codeActionsRef.current = actions;
    },
    [],
  );

  // ── Asset Authoring Mode ─────────────────────────────────────────────────
  // (editorMode + setEditorMode now live in useEditorWorkspaceController.)

  // Phase C T3.4 test hook: expose workspace hooks for Playwright tests
  // that need to switch mode/selection/open AI panel. The controller
  // owns the editorMode + selection setters; the AI panel setter still
  // lives here because it controls a top-level dialog whose state
  // (setAiPanelOpen) is owned by this component.
  bindTestHooks();
  useEffect(() => {
    if (typeof window === "undefined") return;
    (window as any).__openAIPanel = () => setAiPanelOpen(true);
    // TASK-104: consume the pending intent the controller stub may
    // have recorded before this mount effect ran (a test hook call
    // between first render and this effect). The read and the delete
    // are not assignments, so the window-surface ratchet counts in
    // window-surface-fitness.spec.ts stay unchanged.
    if ((window as any).__openAIPanelPending) {
      delete (window as any).__openAIPanelPending;
      setAiPanelOpen(true);
    }
  }, []);

  // TASK-180: register WebMCP session tools when the browser exposes
  // `navigator.modelContext`. `register()` is a no-op returning false
  // on incompatible browsers (GUI and the TASK-174 SDK keep working)
  // and never throws, so app startup cannot fail because of WebMCP.
  useEffect(() => {
    // TASK-641: inject the real HTTP host executor (TASK-639
    // sidecar) behind the existing `buildHostExecutor` seam, so
    // the session announces `build.execute` only when the
    // operator actually linked Studio: the page URL names the
    // loopback sidecar (`?studio-host=http://127.0.0.1:<port>`,
    // the `--http-port` chosen at `editor-mcp-server` launch).
    // No parameter (or a non-loopback one) means no executor —
    // `build.execute` stays unannounced rather than failing at
    // call time against a host nobody started.
    const buildHostExecutor = studioHostExecutorFromLocation();
    const adapter = createWebMcpAdapter({
      gateway: getEditorGateway(),
      getSelection: () => webmcpSelectionRef.current,
      buildHostExecutor,
    });
    adapter.register();
    return () => {
      adapter.dispose();
      void buildHostExecutor?.revoke();
    };
  }, []);
  const [activeAssetLogicalPath, setActiveAssetLogicalPath] = useState<
    string | null
  >(null);

  // ── Cross-mode Navigation (rust-source-integration) ─────────────────────
  // (pendingNavigation/setPendingNavigation live in the controller.)

  const {
    entries: assetEntries,
    assetDoc,
    activeAssetId,
    logState: assetLogState,
    dirty: assetDirty,
    open: openAsset,
    close: closeAsset,
    dispatch: dispatchAssetCommand,
    undo: undoAsset,
    redo: redoAsset,
    save: saveAsset,
    create: createAsset,
    rename: renameAsset,
    duplicate: duplicateAsset,
    deleteAsset: deleteAssetFn,
    placeInstance,
    instances,
    removeInstance,
    replaceInstanceAsset,
  } = useSceneAssets();

  // TASK-151 (F-01): beforeunload guard — a page reload/close must not
  // silently discard unsaved work. Covers the dirty surfaces lifted
  // to this composition root: scene op-log (logState.dirty, TASK-138
  // backend truth), scene-asset authoring (assetDirty), the code file
  // (codeDirty) and — since TASK-160 — the World workspace, whose
  // isDirty truth lives in useWorldWorkspace and reaches this root
  // through its external-store snapshot (WorldWorkspace is rendered
  // by AppShell; see useWorldWorkspace.ts). Clean state binds no
  // listener, so a saved project reloads freely. Specs that reload
  // legitimately while dirty bypass via sessionStorage
  // "bevy2d:allow-unload" = "1" (see tests/task151-reload-warn.spec.ts).
  const worldDirty = useSyncExternalStore(
    subscribeWorldDirty,
    getWorldDirtySnapshot,
  );
  const anyDocumentDirty =
    logState.dirty || assetDirty || codeDirty || worldDirty;
  useEffect(() => {
    if (!anyDocumentDirty) return undefined;
    const handler = (event: BeforeUnloadEvent) => {
      try {
        if (window.sessionStorage.getItem("bevy2d:allow-unload") === "1") {
          return;
        }
      } catch {
        // Storage unavailable: fall through and warn anyway.
      }
      event.preventDefault();
      event.returnValue = "";
    };
    window.addEventListener("beforeunload", handler);
    return () => window.removeEventListener("beforeunload", handler);
  }, [anyDocumentDirty]);

  // ── Auto Layer State ────────────────────────────────────────────────────
  // Derive the first auto layer from assetDoc as a fallback for AutoLayerPanel
  const autoLayers: AutoLayerPayload[] =
    (assetDoc?.layers?.filter(
      (l: LevelLayerPayload) => l.kind === "auto",
    ) as AutoLayerPayload[]) ?? [];

  const selectedAutoLayer: AutoLayerPayload | null = selectedAutoLayerId
    ? (autoLayers.find((l) => l.id === selectedAutoLayerId) ?? null)
    : (autoLayers[0] ?? null);

  // ── AI Assistant ─────────────────────────────────────────────────────────
  // Hito 4 Order 6: logic graph state for multi-source context.
  // TASK-483: the same shared read health the inspector and logic
  // editor observe gates publication — while graph reading is
  // unavailable/failed the AI context sees no graph rather than a
  // stale or empty-as-current one; scene editing is unaffected.
  const { graph: activeLogicGraphRaw, health } = useLogicGraph();
  const activeLogicGraph =
    health.graph.status === "available" ? activeLogicGraphRaw : null;

  // Hito 4 Order 6: logic graph catalog entries for ProjectAssetBrowser
  const [logicGraphEntries, setLogicGraphEntries] = useState<
    LogicGraphCatalogEntry[]
  >([]);
  // TASK-44: revision-driven catalog refresh (replaces the 2s poll).
  // - Re-list at init, on catalog-changed events (useLogicGraph.create),
  //   and whenever focus/visibility returns and the Rust revision moved.
  // - The revision bracket (read → list → read) re-lists if a mutation
  //   landed mid-list, so the cached revision never describes entries
  //   we did not actually fetch.
  // - Single-flight with a pending flag: two rapid events during one
  //   refresh coalesce into one follow-up list, never a lost update.
  // - Unknown revision (binding missing) degrades to unconditional
  //   re-list on focus — stale-forever is not an option.
  const lastLogicCatalogRevision = useRef<number | null>(null);
  const logicRefreshInFlight = useRef(false);
  const logicRefreshPending = useRef(false);

  const refreshLogicGraphEntries = useCallback(async () => {
    if (logicRefreshInFlight.current) {
      logicRefreshPending.current = true;
      return;
    }
    logicRefreshInFlight.current = true;
    try {
      do {
        logicRefreshPending.current = false;
        for (let attempt = 0; attempt < 3; attempt++) {
          const revBefore = await getLogicGraphCatalogRevision();
          const entries = await listLogicGraphAssets();
          const revAfter = await getLogicGraphCatalogRevision();
          setLogicGraphEntries(entries);
          lastLogicCatalogRevision.current = revAfter;
          if (
            revBefore === null ||
            revAfter === null ||
            revAfter === revBefore
          ) {
            break;
          }
        }
      } while (logicRefreshPending.current);
    } catch (e) {
      console.warn("[App] refreshLogicGraphEntries failed:", e);
    } finally {
      logicRefreshInFlight.current = false;
    }
  }, []);

  useEffect(() => {
    void refreshLogicGraphEntries();
    const unsubscribe = subscribeLogicGraphCatalogEvents(() => {
      void refreshLogicGraphEntries();
    });
    const checkRevision = () => {
      void (async () => {
        const rev = await getLogicGraphCatalogRevision();
        if (
          rev === null ||
          lastLogicCatalogRevision.current === null ||
          rev !== lastLogicCatalogRevision.current
        ) {
          await refreshLogicGraphEntries();
        }
      })();
    };
    const onVisibilityChange = () => {
      if (document.visibilityState === "visible") checkRevision();
    };
    document.addEventListener("visibilitychange", onVisibilityChange);
    window.addEventListener("focus", checkRevision);
    return () => {
      unsubscribe();
      document.removeEventListener("visibilitychange", onVisibilityChange);
      window.removeEventListener("focus", checkRevision);
    };
  }, [refreshLogicGraphEntries]);

  // Hito 4 Order 6: derive scene asset context from useSceneAssets
  const sceneAssetContext = useMemo(
    () => ({
      catalog: assetEntries.map((e) => ({
        id: e.asset_id,
        name: e.logical_path,
        role: e.role,
      })),
      selected_body: assetDoc ? JSON.stringify(assetDoc) : null,
    }),
    [assetEntries, assetDoc],
  );

  // Hito 4 Order 6: derive selected entity from scene hierarchy + selectedEntityId
  const selectedEntity = useMemo(() => {
    if (!selectedEntityId || !scene?.entities) return null;
    const entity = scene.entities.find((e) => e.id === selectedEntityId);
    if (!entity) return null;
    return {
      stable_id: entity.id,
      components: entity.components.map((c) => ({
        type_id: c.type_id,
        values: c.values,
      })),
    };
  }, [selectedEntityId, scene]);

  const {
    prompt,
    setPrompt,
    loading: aiLoading,
    proposals,
    error: aiError,
    contextStats,
    contextUsedChars,
    submit,
    applyProposal,
    discardProposal,
  } = useAIAssistant({
    onApplied: refresh,
    logicGraph: activeLogicGraph,
    sceneAssetContext,
    selectedEntity,
  });

  // H0.05: the single-flight initEngine is the only guard — repeated effect
  // runs (remounts, rerenders) join the in-flight init instead of creating a
  // second session. Failures stay surfaced with a retry affordance.
  const startEngineInit = useCallback(() => {
    initEngine("bevy-canvas", () => {
      // FPS and sprite position events handled silently (legacy)
    })
      .then(() => {
        // TASK-364: starting the engine makes winit flip the canvas
        // to tabindex=0 and move focus to it. That defeated the
        // React-declared tabIndex={-1} (TASK-147: programmatically
        // focusable only) and trapped the first Tab press: the
        // canvas swallows Tab/Shift+Tab, and blurring it afterwards
        // resumed sequential navigation right after the canvas —
        // on the zoom controls. Restore -1 and, only when the engine
        // itself took focus, hand focus back to <body> with a
        // temporary tabindex=-1: a plain blur() keeps Chrome's
        // sequential-navigation starting point at the canvas, while
        // focusing <body> resets it to the document start, so the
        // first Tab lands on the menus and the canvas is skipped in
        // the Tab order. Editor shortcuts live on window listeners,
        // so they keep working from body focus; Play entry still
        // focuses the canvas programmatically (TASK-147).
        const canvas = document.getElementById("bevy-canvas");
        if (canvas) {
          canvas.setAttribute("tabindex", "-1");
          if (document.activeElement === canvas) {
            document.body.setAttribute("tabindex", "-1");
            document.body.focus({ preventScroll: true });
            document.body.removeAttribute("tabindex");
          }
        }
        setReady(true);
      })
      .catch((e) => {
        const msg = String(e);
        setInitError(msg);
        addToast(`Engine init failed: ${msg}`, "error");
      });
  }, [addToast]);

  useEffect(() => {
    startEngineInit();
  }, [startEngineInit]);

  // H0.05 AC#3: a failed init offers an explicit recovery action instead of a
  // silent screen. A retry re-enters the single-flight init from scratch.
  const retryEngineInit = useCallback(() => {
    setInitError(null);
    startEngineInit();
  }, [startEngineInit]);

  // ── Handler extraction (useSceneHandlers) ─────────────────────────────────
  // All ~30+ useCallback handlers that previously lived inline in AppInner
  // were lifted into `useSceneHandlers`. The hook takes a context object
  // (scene + workspace + assets + dock + viewport + ai + dialog flags +
  // addToast) plus the pending-scene-switch tuple, and returns a memoised
  // bag of handlers AppInner + AppShell can destructure.

  // ── Dock layout (Phase B) ──────────────────────────────────────────────────
  const dock = useDockResize();

  // v0.82 P2 (ADR-0025): floating panels — the set of panel ids currently
  // lifted out of the CSS-Grid layout into a `createPortal(…)` overlay.
  // Derived from `dock.prefs.floats` keys so persistence and runtime
  // state are aligned. A `focusedFloatingPanel` (single id) drives the
  // `--z-floating-panel-focused` z-index bump on the most recently
  // clicked float header.
  const floatingPanelIds = useMemo<Set<PanelId>>(
    () => new Set(Object.keys(dock.prefs.floats) as PanelId[]),
    [dock.prefs.floats],
  );
  const [focusedFloatingPanel, setFocusedFloatingPanel] =
    useState<PanelId | null>(null);

  // ── Fullscreen viewport (Phase E) ─────────────────────────────────────────
  const fullscreen = useFullscreen();

  // TASK-26: first features/scene slice. One stateless instance over
  // the typed service seam; AppShell receives it as a small interface
  // and the handlers bag delegates rename to the same instance. No
  // state manager — refreshScenes is already memo-stable.
  const sceneFeature = useMemo(
    () => createSceneFeature({ renameScene: sceneRename, refreshScenes }),
    [refreshScenes],
  );

  const handlers = useSceneHandlers({
    scene: { refresh, dispatch, dispatchEntityMutation },
    workspace: {
      editorMode,
      setEditorMode,
      selectedIds,
      selectedEntityId,
      setSelectedEntityId,
      selectEntity,
      clearSelection,
      setSelectedIds,
      setPendingNavigation,
      pendingDocumentGuard,
      setPendingDocumentGuard,
      assetOrigin,
      setAssetOrigin,
      documentTabs,
      removeDocumentTab,
      documentModeBeforePlay,
    },
    assets: {
      open: openAsset,
      close: closeAsset,
      activeAssetId,
      dispatch: dispatchAssetCommand,
      undo: undoAsset,
      redo: redoAsset,
      save: saveAsset,
      create: createAsset,
      rename: renameAsset,
      duplicate: duplicateAsset,
      deleteAsset: deleteAssetFn,
      placeInstance,
      dirty: assetDirty,
      logState: assetLogState,
    },
    scenes: {
      scenes: scenes as Array<{ id: string; name: string }>,
      currentId,
      refresh: refreshScenes,
      currentDirty: logState.dirty,
    },
    dialogs: {
      setExportRustOpen,
      setSaveModalOpen,
      setNoSavedProjectOpen,
      setSaveWorkspacePresetOpen,
      setAboutOpen,
      setAiPanelOpen,
      setEnabledSources,
      setValidationCenterOpen,
      setTilesetPanelOpen,
      setSelectedTilesetId,
      setAutoLayerPanelOpen,
      setRigStudioOpen,
      setAtlasStudioOpen,
      setSpriteStudioOpen,
      setSoundStudioOpen,
      setPhysicsStudioOpen,
      setIlluminationStudioOpen,
      setLocalizationStudioOpen,
      setScreenFlowStudioOpen,
      setIsDragOverCanvas,
      setActiveAssetLogicalPath,
      setRenameRequestTick,
      setCommandPaletteOpen,
      setCheatSheetOpen,
      setLeftCollapsed,
      setFocusedFloatingPanel,
      setApplyingIds,
    },
    dock,
    fullscreen,
    viewport: { zoom, pan, fitToContent, reset: resetViewport },
    assetEntries,
    addToast,
    ai: { submit, applyProposal },
    focusedFloatingPanel,
    code: {
      dirty: codeDirty,
      // TASK-523: live draft for project-backup export.
      getDraft: () => codeActionsRef.current?.getDraft?.() ?? null,
      // TASK-550: names the save/discard confirmations.
      fileName: codeFileName,
      save: async () => {
        // TASK-469: an unregistered editor cannot confirm the
        // draft — fail the guard instead of resolving into a
        // silent leave that unmounts and loses the text.
        const actions = codeActionsRef.current;
        if (!actions) throw new Error("Code editor unavailable");
        await actions.save();
      },
      discard: async () => {
        await codeActionsRef.current?.discard();
      },
      // TASK-781: cancelling the code-leave guard returns
      // keyboard focus to the editor surface.
      focusEditor: () => {
        codeActionsRef.current?.focusEditor?.();
      },
    },
    entities: scene?.entities ?? [],
    sceneFeature,
  });

  // TASK-782: open/close the definition window, reassign a broken instance
  // to a composable resource, remove it, or route to the scene library.
  const handleOpenAssetDefinition = useCallback(
    (assetRef: string, instanceId: string | null = null) => {
      setDefinitionTarget({ assetRef, instanceId });
    },
    [],
  );
  const handleCloseAssetDefinition = useCallback(() => {
    setDefinitionTarget(null);
  }, []);
  const handleToggleSceneLibrary = useCallback(() => {
    setSceneLibraryOpen((open) => !open);
  }, []);
  const handleDefinitionReassign = useCallback(
    async (instanceId: string, newAssetId: string) => {
      await replaceInstanceAsset(instanceId, newAssetId);
      const entry = assetEntries.find((e) => e.asset_id === newAssetId);
      if (entry)
        setDefinitionTarget({ assetRef: entry.logical_path, instanceId });
    },
    [replaceInstanceAsset, assetEntries],
  );
  const handleDefinitionRemoveInstance = useCallback(
    async (instanceId: string) => {
      await removeInstance(instanceId);
      setDefinitionTarget(null);
    },
    [removeInstance],
  );
  const handleDefinitionBrowseResources = useCallback(() => {
    setDefinitionTarget(null);
    setSceneLibraryOpen(true);
  }, []);

  // TASK-28: route the `__setEditorMode` bridge through the same
  // guarded request as every UI path (see controller
  // `setExternalModeRequest`). Registered every render (like
  // `bindTestHooks` above) so the bridge always calls the freshest
  // handlers closure. Production surfaces that call the bridge
  // (SearchTab results, tutorial steps) thereby inherit the guard.
  setExternalModeRequest(handlers.handleActivateDocumentTab);

  // TASK-27 spike: Ctrl+1..4 activate document tabs (scene / logic /
  // asset-authoring / code by tab order). Same input-focus guard as
  // the selection shortcuts above; the dirty guard lives in
  // `handleActivateDocumentTab`.
  // TASK-28 repair: subscribe ONCE and read the latest handler/tabs
  // through refs. The previous effect re-subscribed on every render
  // (handler identity churns with the inline ctx objects), leaving
  // windows where a keypress hit a stale closure — measured: a
  // Ctrl+2 right after Cancel switched modes with the pre-dirty
  // closure instead of hitting the guard.
  const activateDocumentTabRef = useRef(handlers.handleActivateDocumentTab);
  activateDocumentTabRef.current = handlers.handleActivateDocumentTab;
  const documentTabsRef = useRef(documentTabs);
  documentTabsRef.current = documentTabs;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
      const idx = ["1", "2", "3", "4"].indexOf(e.key);
      if (idx === -1) return;
      const t = e.target as HTMLElement | null;
      if (t) {
        const tag = (t.tagName ?? "").toLowerCase();
        if (
          tag === "input" ||
          tag === "textarea" ||
          t.isContentEditable ||
          tag === "select"
        ) {
          return;
        }
      }
      const tab = documentTabsRef.current[idx];
      if (!tab) return;
      e.preventDefault();
      activateDocumentTabRef.current(tab);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  // Handlers are now provided by `handlers` (useSceneHandlers) below.

  // Apply the data-fullscreen attribute to body — useFullscreen already
  // mirrors this, but make sure any mount-time flip is reflected in the
  // hook state for tests/components querying it.
  useFullscreenBody(fullscreen.enabled);

  // ── Command palette catalog & cheat sheet (commit 4) ───────────────────────────
  // Both lists, plus the cross-window executor used by Global Search
  // (`window.__executeCommand`), are built here. The hook preserves the
  // exact action wiring the original AppInner had — including the
  // editor-mode-dependent dispatch in Undo/Redo and the entity-id
  // gated Delete action.
  // TASK-45: built BEFORE useAppShortcuts so the keyboard surface
  // consumes the same semantic command descriptors (editorCommands)
  // as the palette, menu and hierarchy context menu.
  const {
    paletteCommands,
    serializablePaletteItems,
    executeCommandById,
    cheatSheetGroups,
    editorCommands,
  } = useAppCommandPalette({
    editorMode,
    selectedEntityId,
    selectedIds,
    logState,
    assetLogState,
    // TASK-464: same readiness the menu receives (TASK-443) —
    // the catalog declares it, keyboard/palette consult it.
    engineReady: ready,
    // TASK-759 (AC1/AC2): while a full-window studio covers the
    // scene shell, Scene destinations are unavailable with this
    // requirement (palette explains; execute seam refuses).
    backgroundReason: activeStudio
      ? studioBackgroundReason(activeStudio)
      : undefined,
    handlers,
    setExportRustOpen,
    setCheatSheetOpen,
    setRenameRequestTick,
    fitToContent,
    resetViewport,
  });

  useAppShortcuts({
    editorMode,
    handlers,
    selectedIds,
    selectedEntityId,
    logState,
    assetLogState,
    setCommandPaletteOpen,
    setCheatSheetOpen,
    setRenameRequestTick,
    fitToContent,
    dock,
    fullscreen,
    editorCommands,
    // TASK-464: engine-bound shortcuts no-op until ready, like
    // the menu's engineReady guard.
    engineReady: ready,
  });

  useSearchBridges({
    serializablePaletteItems,
    executeCommandById,
    // TASK-28: search-driven asset opens go through the guarded
    // handler (dirty slot defers behind Save/Discard/Cancel)
    // instead of replacing the slot directly.
    openAsset: handlers.handleOpenAsset,
    openLogicGraphAsset,
    // TASK-28: schema-focus mode switch is guarded too (a dirty
    // code exit defers; asset slot untouched by design here).
    setEditorMode: handlers.handleActivateDocumentTab,
    setValidationCenterOpen,
  });

  // Bridges installed via `useSearchBridges` above; no App-level
  // imperative wiring remains in this file.

  // TASK-485: direct logic-binding change as ONE Batch dispatch
  // over the scene dispatch (same lane as the canvas-move Batch
  // below); forwarded to the Inspector via useAppModeController.
  const { setLogicBinding, removeLogicBinding } =
    useLogicBindingCommand(dispatch);

  // ── Mode-routed panel content (commit 3) ───────────────────────────────────────
  // The three useMemo blocks that materialised the outline / properties /
  // bottom panel bodies were lifted into `useAppModeController`. The
  // hook reads the same state and returns ReactNodes that AppShell
  // shares between docked and floating portals.
  const { outlineContent, propertiesContent, bottomContent } =
    useAppModeController({
      editorMode,
      selectedEntityId,
      selectedIds,
      selectEntity,
      setSelectedEntityId,
      setPendingNavigation,
      pendingNavigation,
      scene,
      instances,
      prompt,
      setPrompt,
      aiLoading,
      proposals,
      aiError,
      contextStats,
      contextUsedChars,
      discardProposal,
      taskMode,
      setTaskMode,
      enabledSources,
      applyingIds,
      aiPanelOpen,
      validationCenterOpen,
      tilesetPanelOpen,
      autoLayerPanelOpen,
      selectedTilesetId,
      selectedAutoLayerId,
      assetDoc,
      assetEntries,
      assetDirty,
      assetLogState,
      activeAssetLogicalPath,
      removeInstance,
      replaceInstanceAsset,
      placeInstance: handlers.handlePlaceInstance,
      sceneLibraryOpen,
      onToggleSceneLibrary: handleToggleSceneLibrary,
      onOpenAssetDefinition: handleOpenAssetDefinition,
      onSetLogicBinding: setLogicBinding,
      onRemoveLogicBinding: removeLogicBinding,
      refresh,
      renameRequestTick,
      logicGraphEntries,
      onCodeDirtyChange: handleCodeDirtyChange,
      registerCodeActions,
      codeSessionRef,
      handlers,
      editorCommands,
    });

  // TASK-157: canvas drag commit. One Batch of the same two
  // SetComponentField commands the Inspector translation fields send
  // (via handleSetField), so a drag is a single undoable operation —
  // the Batch shape mirrors handleDeleteEntities.
  const handleCanvasMoveEntity = useCallback(
    async (entityId: string, typeId: string, x: number, y: number) => {
      const result = await dispatch({
        command: {
          type: "Batch",
          label: `Move ${entityId}`,
          commands: [
            {
              type: "SetComponentField",
              entity_id: entityId,
              type_id: typeId,
              field_path: "translation.x",
              value: x,
            },
            {
              type: "SetComponentField",
              entity_id: entityId,
              type_id: typeId,
              field_path: "translation.y",
              value: y,
            },
          ],
        },
        metadata: { authorship: "user", timestamp: Date.now() },
      });
      if (result.error)
        addToast(`Canvas move failed: ${result.error}`, "error");
    },
    [dispatch, addToast],
  );

  return (
    <>
      <AppShell
        handlers={handlers}
        sceneFeature={sceneFeature}
        editorMode={editorMode}
        selectedEntityId={selectedEntityId}
        onSelectEntityByStableId={setSelectedEntityId}
        activeAssetLogicalPath={activeAssetLogicalPath}
        assetDirty={assetDirty}
        logState={logState}
        assetLogState={assetLogState}
        activeLogicGraph={activeLogicGraph}
        scenes={scenes}
        currentId={currentId}
        setSaveModalOpen={setSaveModalOpen}
        setExportRustOpen={setExportRustOpen}
        setSaveWorkspacePresetOpen={setSaveWorkspacePresetOpen}
        setAboutOpen={setAboutOpen}
        setCommandPaletteOpen={setCommandPaletteOpen}
        setCheatSheetOpen={setCheatSheetOpen}
        setFocusedFloatingPanel={setFocusedFloatingPanel}
        setLeftCollapsed={setLeftCollapsed}
        setPendingNavigation={setPendingNavigation}
        dock={dock}
        fullscreen={fullscreen}
        floatingPanelIds={floatingPanelIds}
        focusedFloatingPanel={focusedFloatingPanel}
        leftCollapsed={leftCollapsed}
        aiPanelOpen={aiPanelOpen}
        validationCenterOpen={validationCenterOpen}
        tilesetPanelOpen={tilesetPanelOpen}
        autoLayerPanelOpen={autoLayerPanelOpen}
        rigStudioOpen={rigStudioOpen}
        setRigStudioOpen={setRigStudioOpen}
        atlasStudioOpen={atlasStudioOpen}
        setAtlasStudioOpen={setAtlasStudioOpen}
        spriteStudioOpen={spriteStudioOpen}
        setSpriteStudioOpen={setSpriteStudioOpen}
        soundStudioOpen={soundStudioOpen}
        setSoundStudioOpen={setSoundStudioOpen}
        physicsStudioOpen={physicsStudioOpen}
        setPhysicsStudioOpen={setPhysicsStudioOpen}
        illuminationStudioOpen={illuminationStudioOpen}
        setIlluminationStudioOpen={setIlluminationStudioOpen}
        localizationStudioOpen={localizationStudioOpen}
        setLocalizationStudioOpen={setLocalizationStudioOpen}
        screenFlowStudioOpen={screenFlowStudioOpen}
        setScreenFlowStudioOpen={setScreenFlowStudioOpen}
        exportRustOpen={exportRustOpen}
        saveModalOpen={saveModalOpen}
        noSavedProjectOpen={noSavedProjectOpen}
        saveWorkspacePresetOpen={saveWorkspacePresetOpen}
        aboutOpen={aboutOpen}
        commandPaletteOpen={commandPaletteOpen}
        cheatSheetOpen={cheatSheetOpen}
        pendingSceneGuardIntent={handlers.pendingSceneGuardIntent}
        sceneGuardBusy={handlers.sceneGuardBusy}
        pendingDocumentGuard={pendingDocumentGuard}
        documentGuardBusy={handlers.documentGuardBusy}
        codeDirty={codeDirty}
        codeFileName={codeFileName}
        documentTabs={documentTabs}
        ready={ready}
        initError={initError}
        onRetryInit={retryEngineInit}
        pan={pan}
        zoom={zoom}
        isDragOverCanvas={isDragOverCanvas}
        canvasEntities={scene?.entities ?? []}
        onCanvasSelectEntity={setSelectedEntityId}
        onCanvasMoveEntity={handleCanvasMoveEntity}
        outlinePanelContent={outlineContent}
        propertiesPanelContent={propertiesContent}
        bottomPanelContent={bottomContent}
        paletteCommands={paletteCommands}
        cheatSheetGroups={cheatSheetGroups}
        editorCommands={editorCommands}
      />
      {handlers.placementBlocked && (
        <ConfirmDialog
          title="No se puede colocar"
          message={placementBlockedMessage(handlers.placementBlocked)}
          confirmLabel="Entendido"
          onConfirm={handlers.handleDismissPlacementBlocked}
          onCancel={handlers.handleDismissPlacementBlocked}
        />
      )}
      {definitionTarget && (
        <AssetDefinitionWindow
          assetRef={definitionTarget.assetRef}
          instance={
            definitionTarget.instanceId
              ? (instances[definitionTarget.instanceId] ?? null)
              : null
          }
          assetEntries={assetEntries}
          onClose={handleCloseAssetDefinition}
          onReassign={handleDefinitionReassign}
          onRemoveInstance={handleDefinitionRemoveInstance}
          onBrowseResources={handleDefinitionBrowseResources}
        />
      )}
      <PwaStatus hasUnsavedChanges={anyDocumentDirty} />
    </>
  );
}
