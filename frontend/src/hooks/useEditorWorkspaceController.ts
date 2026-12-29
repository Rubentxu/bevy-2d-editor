/**
 * useEditorWorkspaceController — composition-root state for the editor
 * workspace.
 *
 * Owns the four "wiring" concerns that App.tsx used to mix in with
 * rendering:
 *   1. Editor mode (scene / asset-authoring / logic / code / play).
 *   2. Multi-select (selectedIds, lastClickedId, modifier-aware click
 *      handler, Esc/Ctrl+A keyboard, setSelectedEntityId back-compat
 *      shim).
 *   3. Dirty guards (pendingNavigation + dirty-guard dialog state for
 *      scene↔asset transitions).
 *   4. Test bridge hooks exposed on `window.__setEditorMode`,
 *      `window.__setSelectedEntityId`, `window.__openAIPanel`.
 *
 * The hook is deliberately headless: it returns pure state plus typed
 * setters and a `bindTestHooks()` function App.tsx calls once on mount.
 * Side effects that touch the DOM (the keyboard listener and the
 * `window.*` registrations) live in App.tsx so this hook stays
 * composable in any future provider.
 *
 * Wave D2 deliberately does NOT touch:
 *   - the JSX tree (still rendered in App.tsx).
 *   - the EditorGateway integration (useSceneState stays the source
 *     of truth for scene state; this controller just owns the
 *     workspace-level selection that wraps it).
 *   - the test-mode `initGuard` (still owned by App.tsx because it
 *     depends on test-mode-only state).
 */

import { useCallback, useMemo, useRef, useState } from "react";
import type { EditorMode } from "../components/MenuBar";
import type {
  WorldSummary,
  WorldCatalogEntry,
  TopologyIssue,
} from "../services/EditorGateway";
import { workspaceCommands } from "../commands/catalog";
import { setEditorMode as setEditorModeForBridge } from "../editorModeBridge";
import type { ValidatedBackup } from "../services/project-backup";

/**
 * TASK-27 spike, consolidated by TASK-28 — the single deferred
 * navigation target slot. Set when a dirty document (asset or code)
 * blocks a document switch until the user picks Save / Discard /
 * Cancel in the matching unsaved-changes dialog. Every guarded
 * switch path (tab click, Ctrl+1..4, menus, palette, scene tabs,
 * bridge) funnels through `useSceneHandlers.requestMode` (or the
 * asset/scene handlers) and lands here, so resolution after
 * Save/Discard always continues to the intended target and Cancel
 * always clears it without switching.
 */
/**
 * TASK-757: where an asset-authoring visit returns when the user
 * leaves ("Volver"). Only the World Workspace sets an origin today:
 * opening a level from the world keeps the originating level id so
 * Volver lands back on the same World node (its workspace state and
 * framing are preserved by the world session snapshot).
 */
export interface AssetReturnOrigin {
  mode: "world";
  levelId: string;
}

export type DocumentTarget =
  | { type: "mode"; mode: EditorMode }
  | {
      type: "asset";
      assetId: string;
      /**
       * TASK-757: origin to apply when this deferred target lands.
       * Absent means a normal asset open (Volver returns to Scene);
       * a world-level open carries the originating world node so a
       * cancelled dirty guard never rewrites the origin early.
       */
      origin?: AssetReturnOrigin | null;
    }
  | { type: "scene"; sceneId: string }
  | { type: "scene-create"; name: string; copyContent?: boolean }
  | { type: "close"; mode: EditorMode }
  // TASK-523: a validated project-backup import deferred behind the
  // asset/code dirty guard. TASK-720: the validated bytes ride in
  // the target itself — destination and payload are offered (and
  // cancelled) atomically, never in a side ref a stale intent
  // could resurrect.
  | { type: "import-backup"; backup: ValidatedBackup };

/**
 * TASK-720: the single deferred document-guard slot. The guard
 * channel (which dirty document's dialog is open) and its
 * deferred target are one state, so the impossible combinations
 * the old pair of booleans allowed (target without a dialog,
 * dialog without a target) are unrepresentable.
 */
export interface PendingDocumentGuard {
  channel: "asset" | "code";
  target: DocumentTarget | null;
}

/** Modes that behave as documents (tabs); play/world are not documents. */
const DOCUMENT_MODES: ReadonlySet<EditorMode> = new Set([
  "scene",
  "logic",
  "code",
  "asset-authoring",
]);

export interface WorkspaceController {
  // Mode
  editorMode: EditorMode;
  setEditorMode: (mode: EditorMode) => void;
  // TASK-27 spike: document tabs over the global mode. `documentTabs`
  // lists every document mode opened this session (scene first);
  // activating a tab is still `setEditorMode`, so every existing
  // caller (menus, palette, test bridge) registers its tab for free.
  documentTabs: EditorMode[];
  /** TASK-720: guard channel + deferred target as one slot. */
  pendingDocumentGuard: PendingDocumentGuard | null;
  setPendingDocumentGuard: (guard: PendingDocumentGuard | null) => void;
  /** TASK-757: origin of the active asset-authoring visit (null = Scene). */
  assetOrigin: AssetReturnOrigin | null;
  setAssetOrigin: (origin: AssetReturnOrigin | null) => void;
  /**
   * TASK-28: remove a document tab (close semantics). The scene tab
   * is the workspace root and never closable here — closing a scene
   * document is deleting that scene (SceneTabs). Returns nothing;
   * callers compute the fallback activation from `documentTabs`.
   */
  removeDocumentTab: (mode: EditorMode) => void;
  /**
   * TASK-28 (AC3): document mode active immediately before play was
   * entered, so Stop returns to the same document instead of always
   * landing on scene. Null outside play / when play was entered
   * without a prior document mode.
   */
  documentModeBeforePlay: EditorMode | null;
  /**
   * TASK-28: register the guarded mode-request used by the test
   * bridge (`__setEditorMode`). AppInner registers
   * `handleActivateDocumentTab` (which returns whether the switch
   * happened immediately) so bridge-driven switches — tests and the
   * production surfaces that call the bridge (SearchTab results,
   * tutorial) — hit the same dirty guard as every UI path instead
   * of bypassing it. Null restores the raw TASK-27 behaviour.
   */
  setExternalModeRequest: (fn: ((mode: EditorMode) => boolean) | null) => void;
  // Multi-select
  selectedIds: Set<string>;
  lastClickedId: string | null;
  selectedEntityId: string | null;
  selectEntity: (id: string, modifier: "plain" | "range" | "toggle") => void;
  setSelectedEntityId: (id: string | null) => void;
  setSelectedIds: (ids: Set<string>) => void;
  clearSelection: () => void;
  // Dirty guards
  pendingNavigation: NavigationTarget | null;
  setPendingNavigation: (target: NavigationTarget | null) => void;
  // World Workspace state (read-only in v1; populated by useWorldWorkspace in Slice 4)
  worldDoc: WorldSummary | null;
  worldCatalog: WorldCatalogEntry[];
  topologyIssues: TopologyIssue[];
  // Command catalog (frozen, per spec §6.3)
  commands: typeof workspaceCommands;
  // Test bridge
  bindTestHooks: () => void;
}

export interface NavigationTarget {
  fileId: string;
  line: number;
}

export interface UseEditorWorkspaceControllerOptions {
  /**
   * When provided, modifier-aware "range" clicks look up the
   * hierarchy order in the Scene Document. When omitted, range clicks
   * degrade to a plain select (preserves the back-compat behaviour of
   * the pre-D2 hook callers).
   */
  sceneOrderForRangeSelect?: ReadonlyArray<string>;
}

export function useEditorWorkspaceController(
  options: UseEditorWorkspaceControllerOptions = {},
): WorkspaceController {
  const [editorMode, setEditorModeState] = useState<EditorMode>("scene");
  const [documentTabs, setDocumentTabs] = useState<EditorMode[]>(["scene"]);
  const [pendingDocumentGuard, setPendingDocumentGuard] =
    useState<PendingDocumentGuard | null>(null);
  // TASK-757: asset-authoring return origin (World node when opened
  // from the world workspace; null keeps the historical Scene exit).
  const [assetOrigin, setAssetOrigin] = useState<AssetReturnOrigin | null>(
    null,
  );
  const [documentModeBeforePlay, setDocumentModeBeforePlay] =
    useState<EditorMode | null>(null);
  const externalModeRequestRef = useRef<((mode: EditorMode) => boolean) | null>(
    null,
  );
  const setExternalModeRequest = useCallback(
    (fn: ((mode: EditorMode) => boolean) | null) => {
      externalModeRequestRef.current = fn;
    },
    [],
  );
  const removeDocumentTab = useCallback((mode: EditorMode) => {
    if (mode === "scene") return;
    setDocumentTabs((prev) => prev.filter((m) => m !== mode));
  }, []);
  // Latest mode for the play-transition bookkeeping below (the
  // setter is dependency-free, so it reads through a ref).
  const editorModeRef = useRef<EditorMode>("scene");
  const setEditorMode = useCallback((mode: EditorMode) => {
    const prev = editorModeRef.current;
    editorModeRef.current = mode;
    if (mode === "play" && prev !== "play" && DOCUMENT_MODES.has(prev)) {
      setDocumentModeBeforePlay(prev);
    } else if (prev === "play" && mode !== "play") {
      setDocumentModeBeforePlay(null);
    }
    setEditorModeState(mode);
    // TASK-28 repair: keep the bridge reader (`__editorTest__.
    // getEditorMode`) in sync for EVERY switch, including deferred
    // continuations after a dirty guard resolves — previously only
    // bridge-originated immediate switches synced it, so a deferred
    // bridge switch left the reader on the old mode.
    setEditorModeForBridge(mode);
    if (DOCUMENT_MODES.has(mode)) {
      setDocumentTabs((prevTabs) =>
        prevTabs.includes(mode) ? prevTabs : [...prevTabs, mode],
      );
    }
  }, []);

  const [selectedIds, setSelectedIds] = useState<Set<string>>(
    () => new Set<string>(),
  );
  const [lastClickedId, setLastClickedId] = useState<string | null>(null);
  const [pendingNavigation, setPendingNavigation] =
    useState<NavigationTarget | null>(null);

  // World Workspace state (read-only in v1; populated by useWorldWorkspace in Slice 4)
  const [worldDoc, setWorldDoc] = useState<WorldSummary | null>(null);
  const [worldCatalog, setWorldCatalog] = useState<WorldCatalogEntry[]>([]);
  const [topologyIssues, setTopologyIssues] = useState<TopologyIssue[]>([]);

  const setSelectedEntityId = useCallback((id: string | null) => {
    setSelectedIds((prev) => {
      const next = new Set(prev);
      if (id == null) next.clear();
      else {
        next.clear();
        next.add(id);
      }
      return next;
    });
    setLastClickedId(id);
  }, []);

  // Derived single-id view: prefer `lastClickedId` ONLY when it is
  // still in the active set; fall back to the lone id otherwise.
  const selectedEntityId = useMemo(
    () =>
      (lastClickedId && selectedIds.has(lastClickedId)
        ? lastClickedId
        : null) ?? (selectedIds.size === 1 ? Array.from(selectedIds)[0] : null),
    [lastClickedId, selectedIds],
  );

  const selectEntity = useCallback(
    (id: string, modifier: "plain" | "range" | "toggle") => {
      if (
        modifier === "range" &&
        lastClickedId &&
        options.sceneOrderForRangeSelect
      ) {
        const ids = options.sceneOrderForRangeSelect;
        const fromIdx = ids.indexOf(lastClickedId);
        const toIdx = ids.indexOf(id);
        if (fromIdx === -1 || toIdx === -1) {
          setSelectedIds(new Set([id]));
        } else {
          const [lo, hi] =
            fromIdx < toIdx ? [fromIdx, toIdx] : [toIdx, fromIdx];
          setSelectedIds((prev) => {
            const next = new Set(prev);
            for (let i = lo; i <= hi; i++) next.add(ids[i]);
            return next;
          });
        }
      } else if (modifier === "toggle") {
        setSelectedIds((prev) => {
          const next = new Set(prev);
          if (next.has(id)) next.delete(id);
          else next.add(id);
          return next;
        });
      } else {
        setSelectedIds(new Set([id]));
      }
      setLastClickedId(id);
    },
    [lastClickedId, options.sceneOrderForRangeSelect],
  );

  const setSelectedIdsDirect = useCallback((ids: Set<string>) => {
    setSelectedIds(ids);
  }, []);

  const clearSelection = useCallback(() => {
    setSelectedIds(new Set());
    setLastClickedId(null);
  }, []);

  const bindTestHooks = useCallback(() => {
    if (typeof window === "undefined") return;
    (
      window as unknown as { __setEditorMode?: (mode: EditorMode) => void }
    ).__setEditorMode = (mode: EditorMode) => {
      // TASK-28: when AppInner registered a guarded request (the
      // production dirty guard), route through it so bridge-driven
      // switches cannot bypass the guard. The bridge reader is only
      // synced when the switch actually happened now (not when it
      // was deferred behind Save/Discard/Cancel).
      const guarded = externalModeRequestRef.current;
      if (guarded) {
        if (guarded(mode)) {
          setEditorModeForBridge(mode);
        }
        return;
      }
      setEditorMode(mode);
      // Keep the test-bridge reader in sync — window.__editorTest__.getEditorMode
      // (declared by engine-bridge.ts) reads from this shared module.
      setEditorModeForBridge(mode);
    };
    (
      window as unknown as {
        __setSelectedEntityId?: (id: string | null) => void;
      }
    ).__setSelectedEntityId = (id: string | null) => setSelectedEntityId(id);
    // The AI panel hook is exposed by App.tsx because it owns the
    // dialog state. Install the pending stub only while no real
    // implementation exists yet: bindTestHooks runs on every render,
    // and re-installing the stub would overwrite the setter App.tsx
    // registers on mount (which consumes the pending flag below).
    if (!(window as unknown as { __openAIPanel?: () => void }).__openAIPanel) {
      (window as unknown as { __openAIPanel?: () => void }).__openAIPanel =
        () => {
          // Real implementation lives in App.tsx; here we just record
          // intent so tests can call it before App.tsx mounts.
          (
            window as unknown as { __openAIPanelPending?: boolean }
          ).__openAIPanelPending = true;
        };
    }
  }, [setEditorMode, setSelectedEntityId]);

  return {
    editorMode,
    setEditorMode,
    documentTabs,
    pendingDocumentGuard,
    setPendingDocumentGuard,
    assetOrigin,
    setAssetOrigin,
    removeDocumentTab,
    documentModeBeforePlay,
    setExternalModeRequest,
    selectedIds,
    lastClickedId,
    selectedEntityId,
    selectEntity,
    setSelectedEntityId,
    setSelectedIds: setSelectedIdsDirect,
    clearSelection,
    pendingNavigation,
    setPendingNavigation,
    // World Workspace (read-only in v1)
    worldDoc,
    worldCatalog,
    topologyIssues,
    // Command catalog (frozen, per spec §6.3)
    commands: workspaceCommands,
    bindTestHooks,
  };
}
