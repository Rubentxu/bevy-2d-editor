/**
 * useSceneHandlers — extracts the ~30+ useCallback handlers from App.tsx.
 *
 * Per the App.tsx decomposition plan, this hook owns every `handleX`
 * closure that was previously declared inline inside `AppInner`. The
 * hook is intentionally headless (no JSX, no DOM effects): the
 * composition root in App.tsx wires the context, calls the hook, and
 * passes the returned object down to AppShell and other consumers.
 *
 * The hook does not own the *state* it operates on — it only wires the
 * setters. State ownership stays where it always was: workspace
 * selection / mode live in `useEditorWorkspaceController`, dialog open
 * flags live in AppInner, and panel-local toggles live in `useDockResize`.
 * The wiring is one-pass: pass a `SceneHandlersContext`, get a flat
 * bag of memoised handlers back.
 */
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { PendingIntentGate } from "./code-file-intent";
import type { EditorMode } from "../components/MenuBar";
import type { DispatchResult } from "./useSceneState";
import type { TilesetMetadata } from "../services/tilesets";
import type {
  PanelId,
  DockableRegion,
  FloatingPanelState,
} from "./useDockPrefs";
import {
  sceneCreate,
  sceneCreateCopy,
  sceneSwitch,
  sceneSwitchCommit,
  sceneDiscardAndSwitch,
  sceneDiscardChanges,
  sceneDelete,
  sceneRename,
  sceneSave,
} from "../services/scenes";
import { findSourceLocation } from "../services/code-files";
import { createSceneApi } from "../services/scene-api";
import {
  codeDiscardedMessage,
  codeSavedMessage,
} from "./toast-feedback";
import {
  getAssetDocumentJson,
  parseInstanceChild,
  upsertOverride,
} from "../services/scene-assets";
import {
  captureSelectionIntent,
  createdEntityTakesSelection,
  selectionAfterHistory,
  selectionAfterVerifiedDelete,
  selectionSetMoved,
  verifyAddComponentOutcome,
  verifyComponentInDocument,
  verifyCreateEntityOutcome,
  verifyDeleteEntitiesOutcome,
  type SelectionIntentSnapshot,
} from "./scene-state-controller";
import {
  getBridgeFn,
  isExportUnavailableError,
} from "../services/EditorGateway";
import {
  backupPayloadBytes,
  ensureStorageQuota,
  exportProjectBackupToBrowser,
  isEditorUiOpfsFile,
  listOpfsProjectFiles,
  restoreBackupToOpfs,
  validateBackup,
  type ValidatedBackup,
} from "../services/project-backup";
import {
  buildPlayWindowPackageFromOpfs,
  downloadPlayWindowPackage,
  PlayWindowHandoffError,
  playWindowResultInfo,
  type PlayWindowDialogState,
  type PlayWindowDirtyChoice,
  type PlayWindowHandoffMode,
  type PlayWindowRevisionKind,
} from "../services/play-window-handoff";
import {
  buildBuildExportPackageFromOpfs,
  buildExportResultInfo,
  downloadBuildExportPackage,
  planBuildExportFromOpfs,
  BuildExportCancelledError,
  type BuildExportConfirmArgs,
  type BuildExportDialogState,
  type BuildExportMode,
  type BuildExportPlan,
} from "../services/build-export-handoff";
import {
  createSceneFeature,
  type SceneFeature,
} from "../features/scene/scene-feature";
import {
  openLogicGraphAsset,
  markPendingBoundLogicOpen,
} from "../services/logic-graphs";
import { mountSample, SAMPLES, type SampleId } from "../services/sampleLoader";
import { callBridge, callBridgeSync } from "../services/bridge-call";
import { resolveMultiEditDestinations } from "./multiSelectProjection";
import { confirmSaveReceipt } from "./scene-list-reconciliation";
import type { SceneListObservation } from "./useScenes";
import type { NavigationTarget } from "../types/navigation";
import type { DocumentTarget } from "./useEditorWorkspaceController";
import type { ToastSeverity } from "./useToasts";

/** Toast shorthand used everywhere inside App.tsx. */
export type AddToastFn = (message: string, severity?: ToastSeverity) => string;

/** TASK-28: modes that behave as documents (mirrors the controller). */
const DOCUMENT_TARGET_MODES: ReadonlySet<EditorMode> = new Set([
  "scene",
  "logic",
  "code",
  "asset-authoring",
]);

/**
 * TASK-97: after creating an entity the selection moves to it, but
 * DOM focus used to stay wherever it was (BODY after pressing `n`,
 * the create button after a mouse click), forcing keyboard users to
 * tab from the top of the page to reach the new row. Poll once per
 * frame for the row the creation render is about to mount and focus
 * it — unless the user has already moved into a text field in the
 * meantime. Rows are already focusable (roving tabindex plus the
 * onFocus sync in HierarchyPanel), so no panel change is needed. A
 * row outside the virtualized window never mounts; the bounded
 * poll then expires silently and focus stays put.
 */
function focusCreatedEntityRow(newId: string): void {
  if (typeof document === "undefined") return;
  const selector = `[data-testid="hierarchy-entity-${newId}"]`;
  let attempts = 0;
  const tryFocus = () => {
    const el = document.querySelector<HTMLElement>(selector);
    if (el) {
      const active = document.activeElement as HTMLElement | null;
      const typing = active?.closest(
        'input,textarea,select,[contenteditable="true"]',
      );
      if (!typing) el.focus();
      return;
    }
    if (++attempts < 120) requestAnimationFrame(tryFocus);
  };
  requestAnimationFrame(tryFocus);
}

/**
 * Imperative scene state interface — only the operations App.tsx needs.
 */
export interface SceneStateApi {
  refresh: () => Promise<void>;
  dispatch: (envelope: object) => Promise<DispatchResult>;
}

/**
 * Asset authoring state interface — only the operations App.tsx needs.
 */
export interface SceneAssetsApi {
  open: (assetId: string) => Promise<void>;
  close: () => void;
  /** TASK-28: currently open asset slot id, so the open-asset guard can tell "reopen same" from "replace dirty". */
  activeAssetId: string | null;
  dispatch: (command: object) => Promise<string | void>;
  undo: () => Promise<void>;
  redo: () => Promise<void>;
  save: () => Promise<void>;
  create: (name: string, role: string) => Promise<void>;
  rename: (assetId: string, newPath: string) => Promise<void>;
  duplicate: (assetId: string) => Promise<void>;
  deleteAsset: (assetId: string) => Promise<void>;
  placeInstance: (
    assetId: string,
    translation: { x: number; y: number },
  ) => Promise<void>;
  dirty: boolean;
  logState: { can_undo: boolean; can_redo: boolean; size: number };
}

/**
 * Multi-scene list API — only the calls App.tsx makes.
 */
export interface ScenesApi {
  // TASK-488: `provisional` mirrors useScenes.SceneInfo's identity
  // discriminant (synthetic pre-first-save tab, no registry entry).
  // TASK-493: `nameAnchored` mirrors the display-only anchor — not
  // an id-verified identity for direct-save routing.
  scenes: Array<{
    id: string;
    name: string;
    provisional?: boolean;
    nameAnchored?: boolean;
  }>;
  currentId: string | null;
  // TASK-493: resolves with the coherent observation actually
  // published (trailing read included), never before it lands.
  refresh: () => Promise<SceneListObservation>;
  /**
   * TASK-138: active scene unsaved state — App-level
   * `logState.dirty`, the backend saved-baseline truth exposed by
   * `get_log_state` (the same predicate ModeContextBar and the
   * scene-tab dot use). Replaces the TASK-28 `logState.size > 0`
   * proxy, which stayed dirty forever because the log survives a
   * save, and the transient registry flag the preview loop cleared.
   */
  currentDirty: boolean;
}

/**
 * Workspace selection + mode API — used to keep the controller as the
 * source of truth for editorMode/selection.
 */
export interface WorkspaceApi {
  editorMode: EditorMode;
  setEditorMode: (mode: EditorMode) => void;
  selectedIds: Set<string>;
  selectedEntityId: string | null;
  setSelectedEntityId: (id: string | null) => void;
  selectEntity: (id: string, modifier: "plain" | "range" | "toggle") => void;
  clearSelection: () => void;
  setSelectedIds: (ids: Set<string>) => void;
  setPendingNavigation: (target: NavigationTarget | null) => void;
  setPendingBackToScene: (pending: boolean) => void;
  // TASK-27 spike: deferred guarded navigation target.
  pendingDocumentTarget: DocumentTarget | null;
  setPendingDocumentTarget: (target: DocumentTarget | null) => void;
  // TASK-28: tab list (close fallback + play return), tab removal,
  // play-return memory, and the code dirty-guard dialog flag.
  documentTabs: EditorMode[];
  removeDocumentTab: (mode: EditorMode) => void;
  documentModeBeforePlay: EditorMode | null;
  pendingBackToScene: boolean;
  pendingCodeBack: boolean;
  setPendingCodeBack: (pending: boolean) => void;
}

/**
 * TASK-28: code editor dirty surface, owned by CodeEditor (mounted
 * only in code mode) and lifted to AppInner via registration
 * callbacks. `save` persists the in-memory content; `discard`
 * reloads the current file, dropping the edits by explicit choice.
 */
export interface CodeEditorApi {
  dirty: boolean;
  /**
   * TASK-523: live draft snapshot for project-backup export, or
   * null when no code file is open. Optional: compositions that
   * never mount the code editor simply export OPFS as-is.
   */
  getDraft?: () => {
    id: string;
    opfsPath: string;
    content: string;
    dirty: boolean;
  } | null;
  /**
   * TASK-550: active code file's display name, so the save/discard
   * confirmations can name it. Optional: absent degrades to the
   * bare confirmation phrase.
   */
  fileName?: string | null;
  save: () => Promise<void>;
  discard: () => Promise<void>;
}

/**
 * Dialog open-flag setters — every `setXOpen` App.tsx used to own.
 *
 * Boolean setters accept a value or an updater function (the `useState`
 * shape) so the dialogs API is uniform. All concrete `useState`
 * setters in React already accept either form.
 */
export interface DialogFlagsApi {
  setExportRustOpen: (open: boolean | ((prev: boolean) => boolean)) => void;
  setSaveModalOpen: (open: boolean | ((prev: boolean) => boolean)) => void;
  /** TASK-542: Load-with-nothing-saved dialog visibility. */
  setNoSavedProjectOpen: (open: boolean | ((prev: boolean) => boolean)) => void;
  setSaveWorkspacePresetOpen: (
    open: boolean | ((prev: boolean) => boolean),
  ) => void;
  setAboutOpen: (open: boolean | ((prev: boolean) => boolean)) => void;
  setAiPanelOpen: (open: boolean | ((prev: boolean) => boolean)) => void;
  setEnabledSources: (updater: (prev: Set<string>) => Set<string>) => void;
  setValidationCenterOpen: (
    open: boolean | ((prev: boolean) => boolean),
  ) => void;
  setTilesetPanelOpen: (open: boolean | ((prev: boolean) => boolean)) => void;
  setSelectedTilesetId: (id: string | null) => void;
  setAutoLayerPanelOpen: (open: boolean | ((prev: boolean) => boolean)) => void;
  /** TASK-218: Rigging & Animation Studio visibility. */
  setRigStudioOpen: (open: boolean | ((prev: boolean) => boolean)) => void;
  setAtlasStudioOpen: (open: boolean | ((prev: boolean) => boolean)) => void;
  /** TASK-222: Sprite Studio visibility. */
  setSpriteStudioOpen: (open: boolean | ((prev: boolean) => boolean)) => void;
  setIsDragOverCanvas: (over: boolean) => void;
  setActiveAssetLogicalPath: (path: string | null) => void;
  setRenameRequestTick: (updater: (prev: number) => number) => void;
  setCommandPaletteOpen: (open: boolean) => void;
  setCheatSheetOpen: (open: boolean) => void;
  setPendingSwitchId: (id: string | null) => void;
  setPendingSwitchSource: (source: string | null) => void;
  setLeftCollapsed: (collapsed: boolean | ((prev: boolean) => boolean)) => void;
  setFocusedFloatingPanel: (id: PanelId | null) => void;
  setApplyingIds: (updater: (prev: Set<string>) => Set<string>) => void;
}

/**
 * Dock + fullscreen API — docked panels, floating panels, fullscreen.
 * Only the surface used by handlers is declared.
 */
export interface DockApi {
  prefs: {
    left: { width: number; visible: boolean };
    right: { width: number; visible: boolean; topHeight: number };
    bottom: { height: number; visible: boolean };
    statusBar: { height: number };
    floats: Partial<Record<PanelId, FloatingPanelState>>;
  };
  toggleLeft: () => void;
  toggleBottom: () => void;
  toggleOutline: () => void;
  toggleProperties: () => void;
  movePanel: (panelId: PanelId, target: DockableRegion) => void;
  removeFloat: (panelId: PanelId) => void;
  setFloatRect: (panelId: PanelId, rect: FloatingPanelState) => void;
  saveCurrentAsPreset: (name: string) => void;
  setLeftWidth: (w: number) => void;
  setRightWidth: (w: number) => void;
  setBottomHeight: (h: number) => void;
  setStatusBarHeight: (h: number) => void;
  setRightTopHeight: (h: number) => void;
}

export interface FullscreenApi {
  toggle: () => void;
}

export interface ViewportApi {
  zoom: number;
  pan: { x: number; y: number };
  fitToContent: () => void;
  reset: () => void;
}

/**
 * Scene asset catalogue entries — needed for `handleOpenAsset` without
 * forcing the hook to know the full `useSceneAssets` shape.
 */
export interface AssetCatalogEntry {
  asset_id: string;
  logical_path: string;
  role: string;
}

/**
 * AI assistant operations — `submit` / `applyProposal` come from
 * `useAIAssistant`. App.tsx keeps the hook result and threads both
 * closures through this context so the handlers can call them.
 */
export interface AiApi {
  submit: (
    dispatch: (envelope: object) => Promise<DispatchResult>,
  ) => Promise<void>;
  applyProposal: (
    proposalId: string,
    dispatch: (envelope: object) => Promise<DispatchResult>,
  ) => Promise<void>;
}

/**
 * Entity with components — used by `handleSetFieldOnMultiple` to filter
 * owning ids. App.tsx passes the live `scene.entities` list.
 */
export interface EntityWithComponents {
  id: string;
  name: string;
  /** Parent entity id; absent at the scene root. Used by SceneApi reparent. */
  parent?: string | null;
  // TASK-156: `values` is present at runtime (useSceneState types it
  // as `any`); keep it optional here so handleOpenBoundLogic can read
  // the LogicBinding `asset_id` without a cast.
  components: ReadonlyArray<{
    type_id: string;
    values?: Record<string, unknown>;
  }>;
}

export interface PendingSwitch {
  id: string | null;
  source: string | null;
}

// TASK-538: an Open Sample intent rides the SAME single dirty gate
// as scene-tab switches — `PendingSwitch.id` holds
// `sample:<SampleId>` instead of a scene id while the
// UnsavedChangesDialog is open, and the Save/Discard continuations
// branch to the sample opener. One dialog, one resolution
// semantics (receipt-confirmed save, real discard, cancel keeps
// editing); no second dialog or parallel guard state.
const SAMPLE_SWITCH_PREFIX = "sample:";

function sampleSwitchId(id: SampleId): string {
  return `${SAMPLE_SWITCH_PREFIX}${id}`;
}

function sampleIdOfSwitch(switchId: string | null): SampleId | null {
  if (!switchId?.startsWith(SAMPLE_SWITCH_PREFIX)) return null;
  const id = switchId.slice(SAMPLE_SWITCH_PREFIX.length);
  return id in SAMPLES ? (id as SampleId) : null;
}

// TASK-523: a validated project-backup import rides the SAME single
// dirty gate as Open Sample (above) — PendingSwitch.id holds this
// sentinel while UnsavedChangesDialog is open, and the Save/Discard
// continuations branch to the import continuation once the dirty
// work is resolved. The validated bytes live in a ref, never in
// dialog state.
const IMPORT_SWITCH_ID = "import-backup";

function isImportSwitch(switchId: string | null): boolean {
  return switchId === IMPORT_SWITCH_ID;
}

// TASK-581: a "save first" native-window package for a scene with
// no registered identity rides the same naming-modal deferral —
// PendingSwitchAfterSave holds this sentinel while the naming
// modal is open, and the confirmed save builds the package from
// the just-saved revision. The chosen mode lives in a ref, never
// in dialog state that a re-render could lose.
const PLAY_WINDOW_SWITCH_ID = "play-window-581";

function isPlayWindowSwitch(switchId: string | null): boolean {
  return switchId === PLAY_WINDOW_SWITCH_ID;
}

/**
 * TASK-542: the Rust `load_project` binding signals the expected
 * first-run state ("nothing saved yet") by rejecting with exactly
 * `project.json not found` — its `js_exists(PROJECT_FILE)` guard in
 * editor-bevy `lib.rs` — while every real load failure (unreadable
 * file, parse error, migration/schema errors) rejects with a
 * different cause. Matching that exact cause is what lets
 * `handleLoad` show the empty state instead of a raw error toast,
 * without a `project_exists` pre-check that would skip the load
 * attempt other surfaces (and their bridge spies) rely on.
 */
export const NO_SAVED_PROJECT_ERROR = "project.json not found";

export function isNoSavedProjectError(e: unknown): boolean {
  return String(e).trim() === NO_SAVED_PROJECT_ERROR;
}

export interface SceneHandlersContext {
  scene: SceneStateApi;
  workspace: WorkspaceApi;
  assets: SceneAssetsApi;
  scenes: ScenesApi;
  dialogs: DialogFlagsApi;
  dock: DockApi;
  fullscreen: FullscreenApi;
  viewport: ViewportApi;
  assetEntries: AssetCatalogEntry[];
  addToast: AddToastFn;
  ai: AiApi;
  /** Currently focused floating panel id (read-only here; AppInner clears it on dock). */
  focusedFloatingPanel: PanelId | null;
  /** TASK-28: code dirty surface (see CodeEditorApi). */
  code: CodeEditorApi;
  /** Currently active entities (with components) — needed for set-field-on-multiple + create-entity suffix. */
  entities: ReadonlyArray<EntityWithComponents>;
  /**
   * TASK-26 scene feature slice (rename). Optional: when the
   * composition root injects its single instance, the bag delegates
   * to it; otherwise the hook builds a default from the same service
   * seam (`sceneRename` + `scenes.refresh`).
   */
  sceneFeature?: SceneFeature;
}

/**
 * Return shape — flat object so consumers can destructure once.
 *
 * Each member is wrapped in `useCallback` so the reference is stable
 * across renders when its dependencies don't change. This keeps the
 * memoised panel-content trees in App.tsx from churning.
 */
export interface SceneHandlers {
  // ── Scene / entity editing ────────────────────────────────────────────
  handleDeleteEntity: (id: string) => Promise<void>;
  handleDeleteEntities: (ids: Iterable<string>) => Promise<void>;
  handleCreateEntity: () => Promise<void>;
  handleRename: (entityId: string, newName: string) => Promise<void>;
  handleReparent: (entityId: string, newParent: string | null) => Promise<void>;
  handleSetField: (
    entityId: string,
    typeId: string,
    fieldPath: string,
    value: unknown,
  ) => Promise<void>;
  handleSetFieldOnMultiple: (
    entityIds: string[],
    typeId: string,
    fieldPath: string,
    value: unknown,
  ) => Promise<void>;
  handleAddComponent: (
    entityId: string,
    typeId: string,
    values?: Record<string, unknown>,
  ) => Promise<void>;
  handleRemoveComponent: (entityId: string, typeId: string) => Promise<void>;
  handleAttachLogic: (instanceId: string) => Promise<void>;
  handleOpenBoundLogic: (entityId: string) => Promise<void>;
  handleCreateFromRecipe: () => void;
  handleInspectRuntimeLogic: () => void;
  handleSwitchToLogicMode: () => void;

  // ── Undo / Redo / Save / Load ─────────────────────────────────────────
  handleUndo: () => Promise<void>;
  handleRedo: () => Promise<void>;
  handleSave: () => void;
  handleSaveConfirm: (name: string) => Promise<void>;
  /** TASK-493: naming-modal Cancel — drops deferred save-and-switch intent. */
  handleSaveCancel: () => void;
  /** TASK-357: Save Scene As… — always opens the naming modal. */
  handleSaveAs: () => void;
  /**
   * TASK-357: Ctrl+S path. Saves directly under the current scene
   * name when a registered scene is open; otherwise opens the
   * naming modal. Never silent.
   */
  handleSaveShortcut: () => Promise<void>;
  handleSaveWorkspacePresetSubmit: (name: string) => void;
  handleAbout: () => void;
  handleLoad: () => Promise<void>;
  /**
   * TASK-542: actions of the no-saved-project dialog `handleLoad`
   * opens when nothing was ever saved. Save enters the existing
   * naming-modal flow; a sample goes through the guarded
   * TASK-538 `handleOpenSample` route; Cancel just closes.
   */
  handleNoSavedProjectSave: () => void;
  handleNoSavedProjectOpenSample: (id: SampleId) => Promise<void>;
  handleNoSavedProjectCancel: () => void;
  /** TASK-148: open a registered repo example project from the GUI. */
  handleOpenSample: (id: SampleId) => Promise<void>;
  /**
   * TASK-523: export the OPFS project as a portable backup zip
   * (download). A dirty code draft is folded in; unsaved scene
   * edits are named as excluded in the toast + manifest.
   */
  handleExportProjectBackup: () => Promise<void>;
  /**
   * TASK-523: a backup zip chosen in the persistent hidden file
   * input (AppShell owns the input element; the File menu only
   * clicks it). Validates the whole set, then — dirty work
   * resolved through the existing guards (scene dialog, then
   * code/asset leave guards) and an explicit replacement
   * confirmation when the destination already holds a project —
   * restores and reloads. Invalid imports write nothing.
   */
  handleProjectBackupFileSelected: (file: File) => Promise<void>;
  /** TASK-523: replacement-confirmation message, null when closed. */
  projectBackupConfirmMessage: string | null;
  handleProjectBackupConfirm: () => Promise<void>;
  handleProjectBackupCancel: () => void;

  // ── Multi-scene ───────────────────────────────────────────────────────
  handleTabClick: (id: string) => Promise<void>;
  handleNewScene: (name: string, copyContent?: boolean) => Promise<void>;
  handleDeleteScene: (id: string) => Promise<void>;
  handleRenameScene: (id: string, newName: string) => Promise<void>;
  handleSaveAndSwitch: () => Promise<void>;
  handleDiscardAndSwitch: () => Promise<void>;
  // TASK-458: single-scene dirty guard resolution (no switch target).
  handleSaveSceneInPlace: (id: string) => Promise<void>;
  handleDiscardSceneInPlace: (id: string) => Promise<void>;
  handleCancelSwitch: () => void;
  pendingSwitchId: string | null;
  pendingSwitchSource: string | null;

  // ── Asset authoring ───────────────────────────────────────────────────
  handleOpenAsset: (assetId: string) => Promise<void>;
  handleAssetCreate: (name: string, role: string) => Promise<void>;
  handleAssetRename: (assetId: string, newPath: string) => Promise<void>;
  handleAssetDuplicate: (assetId: string) => Promise<void>;
  handleAssetDelete: (assetId: string) => Promise<void>;
  handleBackToScene: () => void;
  handleAssetSaveAndLeave: () => Promise<void>;
  handleAssetDiscardAndLeave: () => void;
  handleAssetCancelBack: () => void;
  assetDirty: boolean;
  // TASK-28: code dirty-guard resolution (mirrors the asset trio).
  handleCodeSaveAndLeave: () => Promise<void>;
  /**
   * TASK-548: in-place code save behind the visible Save controls
   * (menubar / ModeContextBar) in code mode — same strict
   * `code.save()` the Ctrl+S shortcut and Save-and-Leave use, but
   * without leaving the mode. Routing here instead of the scene
   * save is AppShell's call; this handler only persists + toasts.
   */
  handleCodeSave: () => Promise<void>;
  handleCodeDiscardAndLeave: () => Promise<void>;
  handleCodeCancelBack: () => void;
  /**
   * TASK-510: a code-leave save/discard flight is in progress, so
   * the AppShell dialog can render busy (Save/Discard disabled,
   * Cancel live) — same single-resolution gate as TASK-492.
   */
  codeLeaveBusy: boolean;
  // TASK-28: close a document tab (guarded when dirty).
  handleCloseDocumentTab: (mode: EditorMode) => void;

  // ── Asset command dispatch (C-2 adapter) ───────────────────────────────
  handleAssetCommit: (
    localId: string,
    typeId: string,
    fieldPath: string,
    value: unknown,
  ) => Promise<void>;
  handleAssetAddComponent: (localId: string, typeId: string) => Promise<void>;
  handleAssetRemoveComponent: (
    localId: string,
    typeId: string,
  ) => Promise<void>;
  // TASK-456: mirror of handleCreateEntity on the asset surface.
  // Dispatches AssetCommand.AddEntity with the scene starter
  // template (Transform2D + Sprite2D carrying the builtin schema
  // defaults explicitly — the asset processor only materializes
  // user-registry schemas, unlike the scene bridge) and resolves
  // to the new local_id so the host can select it; null when the
  // dispatch failed or the re-read document does not contain the
  // entity (toast shown).
  handleAssetAddEntity: () => Promise<string | null>;
  handleAssetRemoveEntity: (localId: string) => Promise<void>;
  handleAssetUndo: () => Promise<void>;
  handleAssetRedo: () => Promise<void>;
  handleAssetSave: () => Promise<void>;

  // ── Mode switches ─────────────────────────────────────────────────────
  handleOpenLogic: () => void;
  handleOpenCode: () => void;
  handleOpenWorldWorkspace: () => void;
  // TASK-27 spike: guarded document-tab activation. TASK-28: this
  // is now the single guarded mode request (`requestMode`); every
  // production switch path funnels through it and it reports
  // whether the switch happened immediately (false = deferred
  // behind a dirty guard, mode unchanged).
  handleActivateDocumentTab: (mode: EditorMode) => boolean;
  handleJumpToSource: (typeId: string) => Promise<void>;
  handleTogglePlay: () => void;
  /**
   * TASK-581: open the native-window handoff dialog (explicit
   * package + `play-window` command; nothing is launched or
   * connected). Refused with a cause while the integrated
   * preview is running (Stop first).
   */
  handleOpenPlayWindow: (mode: PlayWindowHandoffMode) => void;
  /** TASK-581: dialog state machine (closed/choose/working/done/error). */
  playWindowDialogState: PlayWindowDialogState;
  handlePlayWindowConfirm: (args: {
    mode: PlayWindowHandoffMode;
    choice: PlayWindowDirtyChoice | "saved";
  }) => Promise<void>;
  /** TASK-581: close with zero effects (draft/history untouched). */
  handlePlayWindowCancel: () => void;
  handlePlayWindowBack: () => void;
  /**
   * TASK-586: open Build/Export Game. Loads the live read-only
   * plan (ordered scenes, estimate, fingerprint) from OPFS; the
   * dialog then prepares one precise revision as a package +
   * exact native commands. Nothing is built/launched here.
   */
  handleOpenBuildExport: (mode: BuildExportMode) => void;
  /** TASK-586: dialog state machine (closed/choose/working/done/error). */
  buildExportDialogState: BuildExportDialogState;
  handleBuildExportConfirm: (args: BuildExportConfirmArgs) => Promise<void>;
  /** TASK-586: close with zero effects. */
  handleBuildExportCancel: () => void;
  /** TASK-586: abort a running preparation, back to the choice screen. */
  handleBuildExportCancelPhase: () => void;
  handleBuildExportBack: () => Promise<void>;
  handleBuildExportRetry: () => Promise<void>;
  /** TASK-586: diagnostic → close and jump to its scene/resource. */
  handleBuildExportLocate: (originPath: string) => void;

  // ── Canvas drag-drop ──────────────────────────────────────────────────
  handleCanvasDragOver: (e: React.DragEvent) => void;
  handleCanvasDragLeave: (e: React.DragEvent) => void;
  handleCanvasDrop: (e: React.DragEvent) => Promise<void>;

  // ── Floating panel management ─────────────────────────────────────────
  handleFloatPanel: (panelId: PanelId) => void;
  handleDockFloatingPanel: (panelId: PanelId) => void;
  handleMovePanel: (panelId: PanelId, target: DockableRegion) => void;

  // ── Dock resize handlers (drag deltas) ────────────────────────────────
  handleResizeLeft: (delta: number) => void;
  handleResizeRight: (delta: number) => void;
  handleResizeBottom: (delta: number) => void;
  handleResizeStatusBar: (delta: number) => void;
  handleResizeRightSplit: (deltaPx: number) => void;

  // ── AI panel toggles ──────────────────────────────────────────────────
  handleToggleAI: () => void;
  handleContextToggle: (sourceName: string, enabled: boolean) => void;
  handleToggleValidationCenter: () => void;
  handleValidationCenterNavigate: (
    issue: import("../services/validation-center").ValidationIssue,
  ) => Promise<void>;
  handleToggleTileset: () => void;
  handleSelectTileset: (tileset: TilesetMetadata) => void;
  handleToggleAutoLayer: () => void;
  handleToggleRigStudio: () => void;
  handleToggleAtlasStudio: () => void;
  handleToggleSpriteStudio: () => void;
  handleSubmitAI: () => Promise<void>;
  handleApplyProposal: (proposalId: string) => Promise<void>;

  // ── Viewport / camera ─────────────────────────────────────────────────
  handleResetViewport: () => void;
  handleFitViewport: () => void;

  // ── Dock toggles exposed by useDockResize (re-exposed for callers) ────
  handleToggleLeftDock: () => void;
  handleToggleOutlineDock: () => void;
  handleTogglePropertiesDock: () => void;
  handleToggleBottomDock: () => void;
  handleToggleFullscreen: () => void;
}

/**
 * `useSceneHandlers` — given the workspace / scene / dock / toast /
 * viewport / dialog-flag context, return a flat bag of memoised
 * handlers that App.tsx previously declared inline.
 */
export function useSceneHandlers(
  ctx: SceneHandlersContext,
  pendingSwitch: PendingSwitch,
): SceneHandlers {
  const {
    scene,
    workspace,
    assets,
    scenes,
    dialogs,
    dock,
    fullscreen,
    viewport,
    assetEntries,
    addToast,
    ai,
    entities,
    focusedFloatingPanel,
    code,
    sceneFeature: injectedSceneFeature,
  } = ctx;

  // TASK-26: single scene-feature instance. App injects the same
  // instance AppShell receives; the fallback keeps any other context
  // constructor working off the identical service seam.
  const sceneFeature = useMemo(
    () =>
      injectedSceneFeature ??
      createSceneFeature({
        renameScene: sceneRename,
        refreshScenes: scenes.refresh,
      }),
    [injectedSceneFeature, scenes.refresh],
  );

  // TASK-493 (R11-D) AC3: deferred scene-switch intent for the
  // guard's Save route when the current scene has no id-verified
  // registered identity. The first-save naming modal runs first
  // (same policy as Ctrl+S, with Cancel); only a confirmed save
  // executes the switch. Cancel drops the intent and leaves the
  // guard dialog open, still editing the unsaved scene.
  const pendingSwitchAfterSaveRef = useRef<string | null>(null);

  // TASK-523: validated backup bytes awaiting guard resolution +
  // restore, and the continuation handle earlier-defined callbacks
  // (the naming-modal confirm above the import block) invoke
  // without a forward reference. Declared here, assigned in the
  // TASK-523 block below on every render.
  const pendingBackupRef = useRef<ValidatedBackup | null>(null);

  // TASK-581: native-window handoff dialog state + the deferred
  // save-first intent (mode chosen before the naming modal) and
  // the flight token that lets Cancel invalidate a build in
  // progress. The builder itself is defined in the TASK-581 block
  // below and reached from handleSaveConfirm through this ref
  // (same forward-reference pattern as the backup import).
  const [playWindowDialogState, setPlayWindowDialogState] =
    useState<PlayWindowDialogState>({ kind: "closed" });
  const pendingPlayWindowRef = useRef<{ mode: PlayWindowHandoffMode } | null>(
    null,
  );
  const playWindowTokenRef = useRef(0);
  // TASK-586: Build/Export dialog state + flight token (Cancel /
  // Cancel-preparation invalidate the running build) + the last
  // plan/args for Back/Retry without a re-read surprise.
  const [buildExportDialogState, setBuildExportDialogState] =
    useState<BuildExportDialogState>({ kind: "closed" });
  const buildExportTokenRef = useRef(0);
  const buildExportModeRef = useRef<BuildExportMode>("build");
  const lastBuildExportPlanRef = useRef<BuildExportPlan | null>(null);
  const buildExportLastArgsRef = useRef<BuildExportConfirmArgs | null>(null);
  const switchSceneNowRef = useRef<(id: string) => Promise<boolean>>(
    async () => false,
  );
  const buildPlayWindowRef = useRef<
    | ((args: {
        mode: PlayWindowHandoffMode;
        revision: PlayWindowRevisionKind;
        token: number;
      }) => Promise<void>)
    | null
  >(null);
  const continueImportRef = useRef<
    | ((opts: {
        skipSceneCheck?: boolean;
        skipCodeCheck?: boolean;
        skipAssetCheck?: boolean;
      }) => void)
    | null
  >(null);

  // TASK-496: selection intent current at any instant, mirrored
  // into a ref so an async completion reads the intent as of
  // completion — the handler closures capture the render-time
  // selection, which is stale by the time a dispatch resolves.
  // The document id is part of the intent: switching scenes
  // during a flight makes the completion leave the new
  // document's selection alone.
  const selectionIntentRef = useRef<SelectionIntentSnapshot>(
    captureSelectionIntent(scenes.currentId, workspace.selectedIds),
  );
  // TASK-512: event generations stamp the snapshot (see
  // SelectionIntentSnapshot). The document generation bumps on
  // every scene-id change observed here — including A→B→A returns
  // to the same id — and explicitly on reloads that replace the
  // document under the same id (handleLoad/handleOpenSample). The
  // selection generation bumps on every selection-set change;
  // focus-only gestures change no set and bump nothing (AC2).
  const documentGenerationRef = useRef(0);
  const selectionGenerationRef = useRef(0);
  const prevDocumentIdRef = useRef<string | null>(scenes.currentId);
  const prevSelectedKeyRef = useRef(
    [...workspace.selectedIds].sort().join("\u0000"),
  );
  if (scenes.currentId !== prevDocumentIdRef.current) {
    documentGenerationRef.current += 1;
    prevDocumentIdRef.current = scenes.currentId;
  }
  const selectedKey = [...workspace.selectedIds].sort().join("\u0000");
  if (selectedKey !== prevSelectedKeyRef.current) {
    selectionGenerationRef.current += 1;
    prevSelectedKeyRef.current = selectedKey;
  }
  selectionIntentRef.current = captureSelectionIntent(
    scenes.currentId,
    workspace.selectedIds,
    {
      documentGeneration: documentGenerationRef.current,
      selectionGeneration: selectionGenerationRef.current,
    },
  );
  const intentAtDispatch = useCallback(
    (): SelectionIntentSnapshot =>
      captureSelectionIntent(
        selectionIntentRef.current.documentId,
        selectionIntentRef.current.selectedIds,
        {
          documentGeneration: selectionIntentRef.current.documentGeneration,
          selectionGeneration: selectionIntentRef.current.selectionGeneration,
        },
      ),
    [],
  );
  const bumpDocumentGeneration = useCallback((): void => {
    documentGenerationRef.current += 1;
  }, []);

  // TASK-148: open a registered repo example (e.g. demo-plataformas)
  // from the GUI. Mounts the example files into OPFS (textures via
  // the GUI import path), rehydrates the engine mirror, then runs the
  // same load_project + refresh sequence as handleLoad. Raw
  // continuation — the dirty-guard resolutions land here directly,
  // mirroring switchSceneNow vs handleTabClick. Defined early
  // because handleSaveConfirm's dependency array references it.
  const openSampleNow = useCallback(
    async (id: SampleId) => {
      const mountResult = await mountSample(id);
      if (!mountResult.ok) {
        addToast(
          `Open example failed: ${mountResult.errors.join("; ")}`,
          "error",
        );
        return;
      }
      const intentBefore = intentAtDispatch();
      try {
        await callBridge("load_project");
        // TASK-537: same list re-observation as handleLoad.
        await scenes.refresh();
        await scene.refresh();
        // TASK-512: same reload guard as handleLoad.
        bumpDocumentGeneration();
        if (!selectionSetMoved(intentBefore, intentAtDispatch())) {
          workspace.setSelectedEntityId(null);
        }
        addToast(`Opened ${SAMPLES[id].label} example`, "success");
      } catch (e) {
        addToast(`Open example failed: ${e}`, "error");
      }
    },
    [
      scene,
      scenes,
      workspace,
      addToast,
      intentAtDispatch,
      bumpDocumentGeneration,
    ],
  );

  // ── TASK-28: the single guarded document-switch entry point ──────────
  // Every production path that changes the active document funnels
  // through `requestMode` (tab click, Ctrl+1..4, menus, command
  // palette, jump-to-source, logic actions, validation navigation,
  // and the `__setEditorMode` bridge via the controller's external
  // request registration). It returns true only when the switch
  // happened immediately; false means a dirty guard dialog is now
  // open with the intended target deferred in
  // `workspace.pendingDocumentTarget`.
  //
  // Guard asymmetry, by mount ownership (measured in TASK-27):
  // - Asset dirty lives in App-level `useSceneAssets` + the single
  //   backend slot; entering play/world does not close it, so only
  //   document-mode targets are deferred behind the asset dialog.
  // - Code dirty lives inside `CodeEditor`, which unmounts on ANY
  //   mode exit, so every exit target (including play/world) is
  //   deferred behind the code dialog.
  // Scene dirty never blocks mode switches: scene edits live in the
  // backend log/registry and survive (TASK-27 AC1); scene-document
  // switches are guarded separately at the scene-tab level.
  const guardDialogOpen =
    pendingSwitch.id !== null ||
    workspace.pendingDocumentTarget !== null ||
    workspace.pendingBackToScene ||
    workspace.pendingCodeBack;

  const requestMode = useCallback(
    (mode: EditorMode): boolean => {
      if (mode === workspace.editorMode) return true;
      if (guardDialogOpen) return false;
      if (workspace.editorMode === "code" && code.dirty) {
        workspace.setPendingDocumentTarget({ type: "mode", mode });
        workspace.setPendingCodeBack(true);
        return false;
      }
      if (
        workspace.editorMode === "asset-authoring" &&
        assets.dirty &&
        DOCUMENT_TARGET_MODES.has(mode)
      ) {
        workspace.setPendingDocumentTarget({ type: "mode", mode });
        workspace.setPendingBackToScene(true);
        return false;
      }
      workspace.setEditorMode(mode);
      return true;
    },
    [workspace, assets, code, guardDialogOpen],
  );

  // Defer a scene-document target (tab switch / create) behind the
  // active dirty guard. Returns true when deferred. Scene-tab
  // activation is a document switch: landing means scene mode on
  // the intended scene, so it must not silently bypass a dirty
  // asset/code document.
  const deferSceneTarget = useCallback(
    (target: DocumentTarget): boolean => {
      if (guardDialogOpen) return true;
      if (workspace.editorMode === "asset-authoring" && assets.dirty) {
        workspace.setPendingDocumentTarget(target);
        workspace.setPendingBackToScene(true);
        return true;
      }
      if (workspace.editorMode === "code" && code.dirty) {
        workspace.setPendingDocumentTarget(target);
        workspace.setPendingCodeBack(true);
        return true;
      }
      return false;
    },
    [guardDialogOpen, workspace, assets, code],
  );

  // Fallback activation after closing a tab: scene when present,
  // else the first remaining tab, else scene mode anyway.
  const fallbackAfterClose = useCallback(
    (closedMode: EditorMode): EditorMode => {
      const remaining = workspace.documentTabs.filter((m) => m !== closedMode);
      if (remaining.includes("scene")) return "scene";
      return remaining[0] ?? "scene";
    },
    [workspace.documentTabs],
  );

  // ── Undo / Redo / Save / Load ───────────────────────────────────────────
  // TASK-363: undo/redo used to clear the selection unconditionally, so
  // every Ctrl+Z/Ctrl+Y forced a Hierarchy reselect even when the
  // edited entity still existed. Selection is frontend-only state
  // (useEditorWorkspaceController) and the bridge returns the
  // post-operation document snapshot, so reconcile here against that
  // snapshot: keep every selected id that survives in the new
  // document, drop only ids the operation itself removed (e.g.
  // undoing the selected entity's creation), and clear entirely when
  // nothing survives.
  // TASK-512: history completion reconciles semantically against
  // the selection CURRENT at completion (selectionAfterHistory),
  // never against the dispatch-time selection: undoing a creation
  // while the user has since selected B must keep B, and redo must
  // not steal the selection for the restored entity. The bridge
  // snapshot only proves which ids are alive after the operation;
  // an unparseable snapshot proves nothing and writes nothing.
  const reconcileSelectionAfterHistory = useCallback(
    (snapshotJson: string, intentBefore: SelectionIntentSnapshot) => {
      let alive: ReadonlySet<string> | null = null;
      try {
        const doc =
          typeof snapshotJson === "string"
            ? (JSON.parse(snapshotJson) as {
                entities?: Array<{ id: string }>;
              })
            : null;
        if (doc && Array.isArray(doc.entities)) {
          alive = new Set(doc.entities.map((e) => e.id));
        }
      } catch {
        alive = null;
      }
      const nextSelection = selectionAfterHistory(
        intentBefore,
        selectionIntentRef.current,
        alive,
      );
      if (nextSelection === null) return;
      if (nextSelection.length === 0) workspace.clearSelection();
      else workspace.setSelectedIds(new Set(nextSelection));
    },
    [workspace],
  );

  const handleUndo = useCallback(async () => {
    const intentBefore = intentAtDispatch();
    try {
      const snap = await callBridge("undo");
      await scene.refresh();
      reconcileSelectionAfterHistory(snap, intentBefore);
    } catch (e) {
      addToast(`Undo failed: ${e}`, "error");
    }
  }, [scene, addToast, intentAtDispatch, reconcileSelectionAfterHistory]);

  const handleRedo = useCallback(async () => {
    const intentBefore = intentAtDispatch();
    try {
      const snap = await callBridge("redo");
      await scene.refresh();
      reconcileSelectionAfterHistory(snap, intentBefore);
    } catch (e) {
      addToast(`Redo failed: ${e}`, "error");
    }
  }, [scene, addToast, intentAtDispatch, reconcileSelectionAfterHistory]);

  const handleSave = useCallback(() => {
    dialogs.setSaveModalOpen(true);
  }, [dialogs]);

  // TASK-357: Save Scene As… — the naming modal is the point.
  const handleSaveAs = useCallback(() => {
    dialogs.setSaveModalOpen(true);
  }, [dialogs]);

  /**
   * TASK-357: one save path behind the modal confirm and Ctrl+S.
   * TASK-504 (R12-A): the save confirms over the PERSISTED receipt
   * returned by the Rust write itself (`sceneSave` →
   * `SaveSceneReceipt`: destination + scene id + persisted focus
   * revision + post-write focus state). No `load_project` runs as a
   * save side effect: reloading rebuilt EVERY registry entry from
   * disk with fresh logs and replaced the focused document, which
   * discarded another tab's in-flight edits/history (and this
   * scene's post-snapshot edits) before confirmation even looked.
   * The Rust save now registers/baselines only the destination and
   * stamps/cleans the focus only when it still is the persisted
   * revision; the frontend re-reads only the scene LIST (registry
   * observation) and confirms the receipt against it.
   */
  // TASK-488: resolves true only when the save fully confirmed, so
  // chained continuations (save-and-switch) never proceed on a
  // failed or superseded save.
  // TASK-493 (R11-D) AC1: confirmation binds the REGISTERED
  // identity observed after the save — clean, not stale/error.
  // TASK-504 refusal causes are typed (`confirmSaveReceipt`):
  // receipt-destination mismatch, draft advanced during the write
  // (snapshot persisted, draft still dirty), dirty-again entry,
  // unobserved registration, stale/error observation. Every refusal
  // preserves dirty and never navigates.
  const saveSceneByName = useCallback(
    async (name: string): Promise<boolean> => {
      let receipt;
      try {
        receipt = await sceneSave(name);
      } catch (e) {
        addToast(`Save failed: ${e}`, "error");
        return false;
      }
      const observation = await scenes.refresh();
      const verdict = confirmSaveReceipt(receipt, name, observation);
      if (!verdict.confirmed) {
        const message =
          verdict.cause === "receipt-mismatch"
            ? `Save failed: the persisted receipt does not match scene "${name}" — nothing was confirmed and your edits are preserved; save again`
            : verdict.cause === "draft-advanced"
              ? `Saved a snapshot of "${name}" to ${receipt.path}, but you kept editing during the save — the current draft is still unsaved; save again when ready`
              : verdict.cause === "dirty-after-save"
                ? `Saved scene "${name}" to ${receipt.path}, but the document changed right after saving so it is dirty again — keep editing and save again`
                : verdict.cause === "stale-or-error"
                  ? `Saved scene "${name}" to ${receipt.path}, but the scene list could not be observed (${observation.error ?? "stale"}) — save again to confirm`
                  : `Saved scene "${name}" to ${receipt.path}, but no registered scene "${name}" was observed after saving — save again to confirm`;
        addToast(message, "error");
        return false;
      }
      await scene.refresh();
      console.log(`Saved to ${receipt.path}`);
      addToast(`Saved scene "${name}"`, "success");
      return true;
    },
    [addToast, scene, scenes],
  );

  const handleSaveConfirm = useCallback(
    async (name: string) => {
      dialogs.setSaveModalOpen(false);
      const saved = await saveSceneByName(name);
      // TASK-493 AC3: a deferred guard Save-and-Switch intent runs
      // only after the naming-modal save confirmed by registered
      // identity. Failure keeps the guard dialog state untouched
      // (saveSceneByName already surfaced the cause).
      const switchTarget = pendingSwitchAfterSaveRef.current;
      pendingSwitchAfterSaveRef.current = null;
      if (saved && switchTarget) {
        // TASK-538: a deferred Open Sample intent (provisional /
        // name-anchored current scene routed through this naming
        // modal) opens the sample instead of switching scenes; the
        // pending switch was already cleared when the modal opened
        // and openSampleNow surfaces failures by toast.
        const sampleId = sampleIdOfSwitch(switchTarget);
        if (sampleId) {
          await openSampleNow(sampleId);
          return;
        }
        // TASK-523: deferred validated-backup import — the save just
        // confirmed, so continue through any remaining guards
        // (code/asset) to the replacement confirmation/restore.
        // Via the ref: the continuation is defined below this
        // callback (assigned every render before any click).
        if (isImportSwitch(switchTarget)) {
          continueImportRef.current?.({ skipSceneCheck: true });
          return;
        }
        // TASK-581: the naming-modal save just confirmed — build
        // the native-window package from the saved revision (the
        // dialog reopens in its done state with the command).
        if (isPlayWindowSwitch(switchTarget)) {
          const pending = pendingPlayWindowRef.current;
          pendingPlayWindowRef.current = null;
          if (pending) {
            await buildPlayWindowRef.current?.({
              mode: pending.mode,
              revision: "saved-after-save",
              token: playWindowTokenRef.current,
            });
          }
          return;
        }
        try {
          await sceneSwitchCommit(switchTarget);
        } catch (e) {
          addToast(`Save succeeded but switching failed: ${e}`, "error");
          return;
        }
        dialogs.setPendingSwitchId(null);
        dialogs.setPendingSwitchSource(null);
        await scene.refresh();
        await scenes.refresh();
      }
    },
    [dialogs, saveSceneByName, scene, scenes, addToast, openSampleNow],
  );

  // TASK-493 AC3: naming-modal Cancel. Drops any deferred
  // save-and-switch intent and closes the modal; the document, its
  // tab and its dirty state are preserved exactly as edited (the
  // user may re-trigger the switch from the tab).
  const handleSaveCancel = useCallback(() => {
    // TASK-523: cancelling the naming modal also cancels a deferred
    // backup import (its bytes must never restore behind a later,
    // unrelated save).
    if (isImportSwitch(pendingSwitchAfterSaveRef.current)) {
      pendingBackupRef.current = null;
    }
    // TASK-581: cancelling the naming modal also cancels the
    // deferred native-window package (the draft stays exactly as
    // edited; reopen the dialog to retry).
    if (isPlayWindowSwitch(pendingSwitchAfterSaveRef.current)) {
      pendingPlayWindowRef.current = null;
      playWindowTokenRef.current += 1;
    }
    pendingSwitchAfterSaveRef.current = null;
    dialogs.setSaveModalOpen(false);
  }, [dialogs]);

  /**
   * TASK-357: Ctrl+S. The menus advertise Ctrl+S for Save Scene
   * but no keyboard handler consumed it, so the shortcut was
   * silently dead. Direct-save under the registered current
   * scene's name (with toast + dirty clearing on success, error
   * toast on failure); fall back to the naming modal when no
   * registered scene is open (initial Default Scene).
   */
  const handleSaveShortcut = useCallback(async () => {
    // TASK-488 (R10-H): direct save ONLY for a registered current
    // scene. The provisional synthetic tab (pre-first-save doc) must
    // never be mistaken for a persisted destination: its name is a
    // working title, and saving under it silently would skip the
    // first-save naming dialog (and its Cancel). Provisional →
    // naming modal, exactly like Save As.
    // TASK-493 (R11-D) AC2/AC3: the name-anchored display anchor is
    // likewise NOT an id-verified destination — a same-title
    // registered scene must never be direct-saved over from the
    // snapshot title. The former snapshot-name fallback (which
    // picked a registered entry by title) is gone: anything not
    // id-anchored as registered routes to the naming modal.
    const byId = scenes.scenes.find((s) => s.id === scenes.currentId);
    if (byId && !byId.provisional && !byId.nameAnchored) {
      await saveSceneByName(byId.name);
      return;
    }
    dialogs.setSaveModalOpen(true);
  }, [scenes, dialogs, saveSceneByName]);

  const handleSaveWorkspacePresetSubmit = useCallback(
    (name: string) => {
      dialogs.setSaveWorkspacePresetOpen(false);
      dock.saveCurrentAsPreset(name);
    },
    [dialogs, dock],
  );

  const handleAbout = useCallback(() => {
    dialogs.setAboutOpen(true);
  }, [dialogs]);

  const handleLoad = useCallback(async () => {
    const intentBefore = intentAtDispatch();
    try {
      await callBridge("load_project");
      // TASK-537: load_project rebuilds the whole registry from
      // OPFS (every persisted scene, not just the active one), so
      // the tab list must re-observe in the same beat instead of
      // waiting on the event/poll safety net.
      await scenes.refresh();
      await scene.refresh();
      // TASK-512: the reload replaces the document instance —
      // bump its generation so no older flight can write into it —
      // but clearing the selection still yields to a selection the
      // user made during the flight.
      bumpDocumentGeneration();
      if (!selectionSetMoved(intentBefore, intentAtDispatch())) {
        workspace.setSelectedEntityId(null);
      }
    } catch (e) {
      // TASK-542: "project.json not found" is the expected
      // first-run state, not a load failure — show the empty
      // state with its next actions (save the current scene /
      // open an example) instead of the raw error toast the UX
      // audit captured with no way forward (shot 67). A corrupt
      // or unreadable saved project rejects with a different
      // cause and keeps the error toast below, cause included.
      if (isNoSavedProjectError(e)) {
        dialogs.setNoSavedProjectOpen(true);
        return;
      }
      addToast(`Load project failed: ${e}`, "error");
    }
  }, [
    scene,
    scenes,
    workspace,
    dialogs,
    addToast,
    intentAtDispatch,
    bumpDocumentGeneration,
  ]);

  // TASK-538: public Open Sample entry. With a dirty scene document
  // the mount + load_project in openSampleNow would silently
  // replace the edited document (UX audit shots 51-52), so the
  // intent defers behind the SAME UnsavedChangesDialog gate as
  // scene-tab switches (sampleSwitchId in PendingSwitch.id): Save
  // persists then opens, Discard opens without saving, Cancel
  // keeps the document, its dirty state and focus untouched. A
  // clean document opens directly. While any guard dialog is
  // already open the request is dropped, like handleTabClick.
  const handleOpenSample = useCallback(
    async (id: SampleId) => {
      if (guardDialogOpen) return;
      if (scenes.currentDirty) {
        const current = scenes.scenes.find((s) => s.id === scenes.currentId);
        dialogs.setPendingSwitchId(sampleSwitchId(id));
        dialogs.setPendingSwitchSource(
          current?.name ?? scenes.currentId ?? "Current scene",
        );
        return;
      }
      await openSampleNow(id);
    },
    [guardDialogOpen, scenes, dialogs, openSampleNow],
  );

  // ── TASK-523: project backup export/import ─────────────────────
  // Export reads OPFS directly (the persisted project) and folds a
  // dirty code draft over its persisted source; unsaved *scene*
  // edits exist only in the session, so they are named as excluded
  // (toast + manifest) instead of silently dropped. Import
  // validates the whole set first, then resolves dirty destination
  // work through the existing guards in chain order — scene dialog
  // (TASK-538 route), code/asset leave guards (`import-backup`
  // DocumentTarget) — then an explicit replacement confirmation
  // when the destination already holds a project, and only then
  // writes. The `skip*Check` options mark the guard this chain
  // already resolved: render closures captured before a save
  // flight would otherwise re-report that same document dirty and
  // loop the dialog.
  const [projectBackupConfirmMessage, setProjectBackupConfirmMessage] =
    useState<string | null>(null);

  const doRestoreNow = useCallback(async () => {
    const validated = pendingBackupRef.current;
    if (!validated) return;
    try {
      await ensureStorageQuota(backupPayloadBytes(validated));
      const { written, deleted } = await restoreBackupToOpfs(validated);
      const rehydrate = getBridgeFn("rehydrate_project_store");
      if (typeof rehydrate === "function") {
        await rehydrate();
      }
      const intentBefore = intentAtDispatch();
      await callBridge("load_project");
      await scenes.refresh();
      await scene.refresh();
      bumpDocumentGeneration();
      if (!selectionSetMoved(intentBefore, intentAtDispatch())) {
        workspace.setSelectedEntityId(null);
      }
      pendingBackupRef.current = null;
      // A code draft / asset document open over the replaced files
      // would keep showing the OLD project text: leave those modes
      // (their guards already resolved above) so the restored
      // project is what every surface shows.
      if (workspace.editorMode === "asset-authoring") {
        assets.close();
        dialogs.setActiveAssetLogicalPath(null);
      }
      if (workspace.editorMode !== "scene") {
        workspace.setEditorMode("scene");
      }
      const draftNote = validated.manifest.codeDraft
        ? `, including the code draft for ${validated.manifest.codeDraft.path}`
        : "";
      const staleNote =
        deleted > 0 ? `; removed ${deleted} stale destination file(s)` : "";
      addToast(
        `Imported project backup: ${written} file(s) restored${draftNote}${staleNote}`,
        "success",
      );
    } catch (e) {
      addToast(`Import project backup failed: ${e}`, "error");
    }
  }, [
    scene,
    scenes,
    workspace,
    assets,
    dialogs,
    addToast,
    intentAtDispatch,
    bumpDocumentGeneration,
  ]);

  const continueImportAfterGuards = useCallback(
    async (opts: {
      skipSceneCheck?: boolean;
      skipCodeCheck?: boolean;
      skipAssetCheck?: boolean;
    }) => {
      if (!pendingBackupRef.current) return;
      if (!opts.skipSceneCheck && scenes.currentDirty) {
        const current = scenes.scenes.find((s) => s.id === scenes.currentId);
        dialogs.setPendingSwitchId(IMPORT_SWITCH_ID);
        dialogs.setPendingSwitchSource(
          current?.name ?? scenes.currentId ?? "Current scene",
        );
        return;
      }
      if (
        !opts.skipCodeCheck &&
        workspace.editorMode === "code" &&
        code.dirty
      ) {
        workspace.setPendingDocumentTarget({ type: "import-backup" });
        workspace.setPendingCodeBack(true);
        return;
      }
      if (
        !opts.skipAssetCheck &&
        workspace.editorMode === "asset-authoring" &&
        assets.dirty
      ) {
        workspace.setPendingDocumentTarget({ type: "import-backup" });
        workspace.setPendingBackToScene(true);
        return;
      }
      let destinationFiles: string[];
      try {
        // dock-prefs.json is editor UI state, not a project: a
        // destination holding only prefs is still an empty origin
        // (no replacement confirmation, nothing project-like lost).
        destinationFiles = (await listOpfsProjectFiles()).filter(
          (p) => !isEditorUiOpfsFile(p),
        );
      } catch (e) {
        pendingBackupRef.current = null;
        addToast(`Import project backup failed: ${e}`, "error");
        return;
      }
      if (destinationFiles.length > 0) {
        const count = pendingBackupRef.current.files.size;
        const draft = pendingBackupRef.current.manifest.codeDraft;
        setProjectBackupConfirmMessage(
          `Replace the project stored in this browser with the backup ` +
            `(${count} file(s)${draft ? `, including the code draft for ${draft.path}` : ""})? ` +
            `The current project's files will be removed. Export a backup of it first if you may need it back.`,
        );
        return;
      }
      await doRestoreNow();
    },
    [scenes, code, assets, workspace, dialogs, addToast, doRestoreNow],
  );
  continueImportRef.current = (opts) => {
    void continueImportAfterGuards(opts);
  };

  const handleExportProjectBackup = useCallback(async () => {
    try {
      const draft = code.getDraft?.() ?? null;
      const current = scenes.scenes.find((s) => s.id === scenes.currentId);
      const result = await exportProjectBackupToBrowser({
        codeDraft: draft
          ? {
              opfsPath: draft.opfsPath,
              content: draft.content,
              dirty: draft.dirty,
            }
          : null,
        dirtySceneName: scenes.currentDirty
          ? (current?.name ?? scenes.currentId ?? "current scene")
          : null,
      });
      const draftNote = result.codeDraftPath
        ? `, including your unsaved code draft (${result.codeDraftPath})`
        : "";
      // dock-prefs.json is routine (editor UI state, recorded in
      // the manifest) — only notable exclusions (unsaved scene
      // edits, .tmp shadows) downgrade the toast to a warning.
      const notableExcluded = result.excluded.filter(
        (e) => !(e.path && isEditorUiOpfsFile(e.path)),
      );
      const excludedNote =
        notableExcluded.length > 0
          ? ` Excluded: ${notableExcluded
              .map((e) => e.path ?? e.reason)
              .join("; ")}. Save the scene (Ctrl+S) and export again to include it.`
          : "";
      addToast(
        `Exported project backup (${result.fileCount} file(s)${draftNote}).${excludedNote} ` +
          `Keep the zip outside the browser — the project lives in this origin's OPFS and does not follow you to another origin, profile or browser.`,
        notableExcluded.length > 0 ? "warning" : "success",
      );
    } catch (e) {
      addToast(`Export project backup failed: ${e}`, "error");
    }
  }, [code, scenes, addToast]);

  // ── TASK-581: native-window handoff (explicit package + CLI) ───
  // The installed Studio exposes no host channel (serve-bundle is
  // static-only), so confirming builds a downloadable package of
  // one precise revision and shows the `play-window` command —
  // nothing is launched, connected or executed from the page.
  // Snapshot reads the current document (`get_scene_snapshot`,
  // read-only precedent in useScenes) and overlays it inside the
  // package only: OPFS, the dirty flag and undo history are never
  // touched. Save-first reuses the receipt-confirmed save above;
  // for an unregistered scene it defers through the naming modal
  // (PLAY_WINDOW_SWITCH_ID), exactly like the backup import.
  const doBuildPlayWindow = useCallback(
    async (args: {
      mode: PlayWindowHandoffMode;
      revision: PlayWindowRevisionKind;
      token: number;
    }) => {
      const stale = () => args.token !== playWindowTokenRef.current;
      try {
        let snapshotSceneJson: string | null = null;
        if (args.revision === "snapshot") {
          const raw = callBridgeSync("get_scene_snapshot");
          snapshotSceneJson =
            typeof raw === "string"
              ? raw
              : raw === null || raw === undefined
                ? null
                : JSON.stringify(raw);
          if (!snapshotSceneJson) {
            throw new PlayWindowHandoffError(
              "No current scene document is available for a temporary snapshot — open a scene, or save first and package the saved revision.",
            );
          }
        }
        const draft = code.getDraft?.() ?? null;
        const current = scenes.scenes.find((s) => s.id === scenes.currentId);
        const pkg = await buildPlayWindowPackageFromOpfs({
          mode: args.mode,
          revision: args.revision,
          snapshotSceneJson,
          currentSceneId: scenes.currentId,
          currentSceneName: current?.name ?? null,
          codeDraft: draft
            ? {
                opfsPath: draft.opfsPath,
                content: draft.content,
                dirty: draft.dirty,
              }
            : null,
        });
        if (stale()) return;
        downloadPlayWindowPackage(pkg);
        setPlayWindowDialogState({
          kind: "done",
          result: playWindowResultInfo(pkg),
        });
        addToast(
          `Native-window package downloaded (${pkg.fileCount} file(s), ${pkg.manifest.revision} revision, target ${pkg.scenePath}) — run the play-window command to open it. Nothing was launched.`,
          "success",
        );
      } catch (e) {
        if (stale()) return;
        setPlayWindowDialogState({
          kind: "error",
          mode: args.mode,
          message: e instanceof Error ? e.message : String(e),
        });
        addToast(`Play in native window failed: ${e}`, "error");
      }
    },
    [code, scenes, addToast],
  );
  buildPlayWindowRef.current = doBuildPlayWindow;

  const handleOpenPlayWindow = useCallback(
    (mode: PlayWindowHandoffMode) => {
      if (workspace.editorMode === "play") {
        addToast(
          "Stop the integrated preview first — the native-window package is prepared from the editing document, not the running preview.",
          "warning",
        );
        return;
      }
      setPlayWindowDialogState({ kind: "choose", mode });
    },
    [workspace.editorMode, addToast],
  );

  const handlePlayWindowConfirm = useCallback(
    async (args: {
      mode: PlayWindowHandoffMode;
      choice: PlayWindowDirtyChoice | "saved";
    }) => {
      const token = ++playWindowTokenRef.current;
      if (args.choice === "save-first") {
        const byId = scenes.scenes.find((s) => s.id === scenes.currentId);
        if (byId && !byId.provisional && !byId.nameAnchored) {
          setPlayWindowDialogState({ kind: "working", mode: args.mode });
          const saved = await saveSceneByName(byId.name);
          if (token !== playWindowTokenRef.current) return;
          if (!saved) {
            setPlayWindowDialogState({
              kind: "error",
              mode: args.mode,
              message:
                "The save did not confirm, so no package was built — your edits are preserved exactly as they were. Retry, or use a temporary snapshot instead.",
            });
            return;
          }
          await doBuildPlayWindow({
            mode: args.mode,
            revision: "saved-after-save",
            token,
          });
          return;
        }
        // No registered identity to save under: the existing
        // naming modal runs first (Cancel there cancels the
        // package too); its confirmed save continues below via
        // PLAY_WINDOW_SWITCH_ID in handleSaveConfirm.
        pendingPlayWindowRef.current = { mode: args.mode };
        pendingSwitchAfterSaveRef.current = PLAY_WINDOW_SWITCH_ID;
        setPlayWindowDialogState({ kind: "closed" });
        dialogs.setSaveModalOpen(true);
        return;
      }
      setPlayWindowDialogState({ kind: "working", mode: args.mode });
      await doBuildPlayWindow({
        mode: args.mode,
        revision: args.choice === "snapshot" ? "snapshot" : "saved",
        token,
      });
    },
    [scenes, dialogs, saveSceneByName, doBuildPlayWindow],
  );

  const handlePlayWindowCancel = useCallback(() => {
    playWindowTokenRef.current += 1;
    pendingPlayWindowRef.current = null;
    setPlayWindowDialogState({ kind: "closed" });
  }, []);

  const handlePlayWindowBack = useCallback(() => {
    setPlayWindowDialogState((prev) =>
      prev.kind === "error" ? { kind: "choose", mode: prev.mode } : prev,
    );
  }, []);

  // ── TASK-586: Build Game / Export Game ─────────────────────────
  // Same honesty contract as TASK-581: the page prepares ONE
  // precise revision as a downloadable package plus the exact
  // native commands; it builds/launches/connects nothing. The
  // flight token lets Cancel/Cancel-preparation invalidate a
  // running preparation; phase callbacks stream progress into
  // the working state so the dialog can show it and cancel it.
  const reloadBuildExportPlan = useCallback(
    async (mode: BuildExportMode, token: number) => {
      const plan = await planBuildExportFromOpfs();
      if (token !== buildExportTokenRef.current) return;
      lastBuildExportPlanRef.current = plan;
      setBuildExportDialogState({ kind: "choose", mode, plan });
    },
    [],
  );

  const handleOpenBuildExport = useCallback(
    (mode: BuildExportMode) => {
      if (workspace.editorMode === "play") {
        addToast(
          "Stop the integrated preview first — the build package is prepared from the editing document, not the running preview.",
          "warning",
        );
        return;
      }
      const token = ++buildExportTokenRef.current;
      buildExportModeRef.current = mode;
      void (async () => {
        try {
          await reloadBuildExportPlan(mode, token);
        } catch (e) {
          if (token !== buildExportTokenRef.current) return;
          setBuildExportDialogState({
            kind: "error",
            mode,
            message: e instanceof Error ? e.message : String(e),
            args: null,
          });
        }
      })();
    },
    [workspace.editorMode, addToast, reloadBuildExportPlan],
  );

  const handleBuildExportConfirm = useCallback(
    async (args: BuildExportConfirmArgs) => {
      const token = ++buildExportTokenRef.current;
      const mode = buildExportModeRef.current;
      buildExportLastArgsRef.current = args;
      setBuildExportDialogState({
        kind: "working",
        mode,
        phase: "collect",
        phaseIndex: 0,
        args,
      });
      const phaseDelayMs = ((): number => {
        const seam = (
          globalThis.window as unknown as {
            __be586PhaseDelayMs?: unknown;
          } | undefined
        )?.__be586PhaseDelayMs;
        return typeof seam === "number" && seam > 0 ? seam : 0;
      })();
      try {
        const pkg = await buildBuildExportPackageFromOpfs({
          mode,
          profile: args.profile,
          target: args.target,
          destination: args.destination,
          startScenePath: args.startScenePath,
          openedFingerprint:
            lastBuildExportPlanRef.current?.fingerprint ?? null,
          phaseDelayMs,
          isCancelled: () => token !== buildExportTokenRef.current,
          onPhase: (phase, phaseIndex) => {
            if (token === buildExportTokenRef.current) {
              setBuildExportDialogState({
                kind: "working",
                mode,
                phase,
                phaseIndex,
                args,
              });
            }
          },
        });
        if (token !== buildExportTokenRef.current) return;
        downloadBuildExportPackage(pkg);
        setBuildExportDialogState({
          kind: "done",
          result: buildExportResultInfo(pkg),
        });
        addToast(
          `Build package downloaded (${pkg.manifest.files.length} file(s), start ${pkg.startScenePath ?? "?"}) — run the build command to create and launch the game yourself. Nothing was built or launched here.`,
          "success",
        );
      } catch (e) {
        if (token !== buildExportTokenRef.current) return;
        if (e instanceof BuildExportCancelledError) {
          const plan = lastBuildExportPlanRef.current;
          if (plan) {
            setBuildExportDialogState({ kind: "choose", mode, plan });
          }
          return;
        }
        const message = e instanceof Error ? e.message : String(e);
        setBuildExportDialogState({ kind: "error", mode, message, args });
        addToast(`Build Game failed: ${message}`, "error");
      }
    },
    [addToast],
  );

  const handleBuildExportCancel = useCallback(() => {
    buildExportTokenRef.current += 1;
    setBuildExportDialogState({ kind: "closed" });
  }, []);

  const handleBuildExportCancelPhase = useCallback(() => {
    const token = ++buildExportTokenRef.current;
    const mode = buildExportModeRef.current;
    const plan = lastBuildExportPlanRef.current;
    if (plan) {
      setBuildExportDialogState({ kind: "choose", mode, plan });
    }
    addToast(
      "Build preparation cancelled — nothing was downloaded.",
      "warning",
    );
    void reloadBuildExportPlan(mode, token).catch(() => undefined);
  }, [addToast, reloadBuildExportPlan]);

  const handleBuildExportBack = useCallback(async () => {
    const token = ++buildExportTokenRef.current;
    const mode = buildExportModeRef.current;
    try {
      await reloadBuildExportPlan(mode, token);
    } catch (e) {
      if (token !== buildExportTokenRef.current) return;
      setBuildExportDialogState({
        kind: "error",
        mode,
        message: e instanceof Error ? e.message : String(e),
        args: buildExportLastArgsRef.current,
      });
    }
  }, [reloadBuildExportPlan]);

  const handleBuildExportRetry = useCallback(async () => {
    const args = buildExportLastArgsRef.current;
    if (args) {
      await handleBuildExportConfirm(args);
    } else {
      await handleBuildExportBack();
    }
  }, [handleBuildExportConfirm, handleBuildExportBack]);

  const handleBuildExportLocate = useCallback(
    (originPath: string) => {
      buildExportTokenRef.current += 1;
      setBuildExportDialogState({ kind: "closed" });
      const base = originPath.split("/").pop() ?? originPath;
      const stem = base.endsWith(".scene.json")
        ? base.slice(0, -".scene.json".length)
        : base;
      const hit = scenes.scenes.find(
        (s) => s.name === stem || s.id === stem,
      );
      if (hit) {
        void switchSceneNowRef.current(hit.id);
        addToast(
          `Located "${originPath}" — scene "${hit.name}" is now active.`,
          "success",
        );
      } else {
        addToast(
          `"${originPath}" does not exist in this project — restore the file or update project.json. The Build Game problem list names it so you can fix it there.`,
          "warning",
        );
      }
    },
    [scenes.scenes, addToast],
  );

  const handleProjectBackupFileSelected = useCallback(
    async (file: File) => {
      if (guardDialogOpen) {
        addToast(
          "Import project backup cancelled: finish the open unsaved-changes decision first. Nothing was imported.",
          "error",
        );
        return;
      }
      try {
        const bytes = new Uint8Array(await file.arrayBuffer());
        pendingBackupRef.current = await validateBackup(bytes);
      } catch (e) {
        pendingBackupRef.current = null;
        addToast(
          `Import project backup failed: ${e} Nothing was imported.`,
          "error",
        );
        return;
      }
      await continueImportAfterGuards({});
    },
    [guardDialogOpen, addToast, continueImportAfterGuards],
  );

  const handleProjectBackupConfirm = useCallback(async () => {
    setProjectBackupConfirmMessage(null);
    await doRestoreNow();
  }, [doRestoreNow]);

  const handleProjectBackupCancel = useCallback(() => {
    setProjectBackupConfirmMessage(null);
    pendingBackupRef.current = null;
  }, []);

  // TASK-542: actions of the no-saved-project dialog `handleLoad`
  // opens on the expected first-run absence. Each action closes
  // the dialog first, then enters the EXISTING flow it names:
  // save → the naming modal (`handleSave`'s own surface); sample →
  // `handleOpenSample` above, TASK-538 dirty guard included. No
  // file picker is invented: Load reads OPFS only, so the honest
  // next steps are saving here or opening a bundled example.
  const handleNoSavedProjectSave = useCallback(() => {
    dialogs.setNoSavedProjectOpen(false);
    dialogs.setSaveModalOpen(true);
  }, [dialogs]);

  const handleNoSavedProjectOpenSample = useCallback(
    async (id: SampleId) => {
      dialogs.setNoSavedProjectOpen(false);
      await handleOpenSample(id);
    },
    [dialogs, handleOpenSample],
  );

  const handleNoSavedProjectCancel = useCallback(() => {
    dialogs.setNoSavedProjectOpen(false);
  }, [dialogs]);

  // ── Entity field rename / set-field / add-remove component ──────────────
  const handleRename = useCallback(
    async (entityId: string, newName: string) => {
      // TASK-540 AC3: an empty/whitespace entity name is rejected
      // here (single dispatch choke point) so inspector and
      // hierarchy can never diverge on it; the Inspector field
      // additionally reverts its draft with an inline message.
      if (newName.trim() === "") {
        addToast("Rename failed: entity name must not be empty", "error");
        return;
      }
      const result = await scene.dispatch({
        command: {
          type: "RenameEntity",
          entity_id: entityId,
          new_name: newName,
        },
        metadata: { authorship: "user", timestamp: Date.now() },
      });
      if (result.error) addToast(`Rename failed: ${result.error}`, "error");
    },
    [scene, addToast],
  );

  // TASK-16: HierarchyPanel drag intent → SceneApi → gateway dispatch.
  // Rust rejects cycles / unknown ids; surface that via toast (same
  // channel as handleRename) instead of swallowing it.
  const handleReparent = useCallback(
    async (entityId: string, newParent: string | null) => {
      const sceneApi = createSceneApi({
        dispatch: scene.dispatch,
        getCurrentParent: (id) =>
          entities.find((e) => e.id === id)?.parent ?? null,
      });
      const result = await sceneApi.reparent(entityId, newParent);
      if (result.error) addToast(`Reparent failed: ${result.error}`, "error");
    },
    [entities, scene, addToast],
  );

  const handleSetField = useCallback(
    async (entityId: string, typeId: string, fieldPath: string, value: any) => {
      // TASK-79: instance children are not materialized in doc.entities
      // (PlaceInstance only registers the SceneInstance), so a
      // SetComponentField here would target a non-existent doc entity
      // and be lost. Route the edit to a real ComponentOverride via
      // upsert_override_wasm instead: it persists in the saved scene
      // document inside the instance and survives reload.
      const instanceChild = parseInstanceChild(entityId);
      if (instanceChild) {
        try {
          await upsertOverride(
            instanceChild.instance_id,
            instanceChild.local_id,
            typeId,
            fieldPath.split("."),
            value,
          );
          await scene.refresh();
        } catch (e) {
          addToast(`Set instance field failed: ${e}`, "error");
        }
        return;
      }
      const result = await scene.dispatch({
        command: {
          type: "SetComponentField",
          entity_id: entityId,
          type_id: typeId,
          field_path: fieldPath,
          value,
        },
        metadata: { authorship: "user", timestamp: Date.now() },
      });
      if (result.error) addToast(`Set field failed: ${result.error}`, "error");
    },
    [scene, addToast],
  );

  const handleRemoveComponent = useCallback(
    async (entityId: string, typeId: string) => {
      const result = await scene.dispatch({
        command: {
          type: "RemoveComponent",
          entity_id: entityId,
          type_id: typeId,
        },
        metadata: { authorship: "user", timestamp: Date.now() },
      });
      if (result.error)
        addToast(`Remove component failed: ${result.error}`, "error");
    },
    [scene, addToast],
  );

  const handleSetFieldOnMultiple = useCallback(
    async (
      entityIds: string[],
      typeId: string,
      fieldPath: string,
      value: unknown,
    ) => {
      if (entityIds.length === 0) return;
      // TASK-474: destinations = requested entities, in document order
      // and deduplicated, that own the component AND carry the field's
      // top-level key (absent != null; the inspector never offers group
      // edits for unavailable fields — this is the defensive mirror,
      // shared with TASK-475's Rust alignment). Set-based membership:
      // no linear `includes` scan per entity.
      const owningIds = resolveMultiEditDestinations(
        entities,
        entityIds,
        typeId,
        fieldPath,
      );
      if (owningIds.length === 0) {
        addToast("No selected entities own that component.", "error");
        return;
      }
      const result = await scene.dispatch({
        command: {
          type: "SetComponentFieldOnMultiple",
          entity_ids: owningIds,
          type_id: typeId,
          field_path: fieldPath,
          value,
        },
        metadata: {
          authorship: "user",
          timestamp: Date.now(),
          rationale: `Multi-edit ${typeId}.${fieldPath} on ${owningIds.length} entities`,
        },
      });
      if (result.error)
        addToast(`Set field on multiple failed: ${result.error}`, "error");
    },
    [entities, scene, addToast],
  );

  const handleAddComponent = useCallback(
    async (
      entityId: string,
      typeId: string,
      values: Record<string, unknown> = {},
    ) => {
      const result = await scene.dispatch({
        command: {
          type: "AddComponent",
          entity_id: entityId,
          type_id: typeId,
          values,
        },
        metadata: { authorship: "user", timestamp: Date.now() },
      });
      // TASK-442: "no error" is not success. The add is verified
      // against the returned document (entity + component +
      // materialized/requested fields); anything else surfaces
      // the cause and never communicates success. A missing
      // dispatch binding is reported as unavailable, not as a
      // failed mutation (capability lane, TASK-442 AC1).
      const outcome = verifyAddComponentOutcome(
        result,
        entityId,
        typeId,
        values,
      );
      if (!outcome.ok) {
        addToast(
          outcome.unavailable
            ? `Add component unavailable: ${outcome.cause}`
            : `Add component failed: ${outcome.cause}`,
          "error",
        );
      }
    },
    [scene, addToast],
  );

  // ── Logic graph / recipe workflows ─────────────────────────────────────
  // TASK-28: routed through `requestMode` so a dirty asset/code
  // document blocks the switch instead of being bypassed.
  const handleAttachLogic = useCallback(
    async (_instanceId: string) => {
      requestMode("logic");
    },
    [requestMode],
  );

  // TASK-156 (F-11/P-08): "Open Logic" must land on the graph already
  // bound to the entity, not on the recipe picker. Resolve the bound
  // asset from the entity's `editor.LogicBinding` component, load it
  // into the backend active slot, and mark it as the pending bound
  // open so LogicGraphEditor skips the picker for exactly that graph.
  // No binding asset (or a failed load) keeps the picker destination:
  // the user still has to choose a recipe (AC2).
  const handleOpenBoundLogic = useCallback(
    async (entityId: string) => {
      const entity = entities.find((e) => e.id === entityId);
      const binding = entity?.components.find(
        (c) =>
          c.type_id === "editor.LogicBinding" ||
          c.type_id.startsWith("LogicBinding"),
      );
      const assetId =
        typeof binding?.values?.asset_id === "string" &&
        binding.values.asset_id !== ""
          ? binding.values.asset_id
          : null;
      if (assetId !== null) {
        try {
          await openLogicGraphAsset(assetId);
          markPendingBoundLogicOpen(assetId);
        } catch (e) {
          addToast(
            `Could not open bound logic graph "${assetId}": ${
              e instanceof Error ? e.message : String(e)
            }`,
            "error",
          );
        }
      }
      requestMode("logic");
    },
    [entities, addToast, requestMode],
  );

  const handleCreateFromRecipe = useCallback(() => {
    requestMode("logic");
  }, [requestMode]);

  const handleInspectRuntimeLogic = useCallback(() => {
    requestMode("logic");
  }, [requestMode]);

  const handleSwitchToLogicMode = useCallback(() => {
    requestMode("logic");
  }, [requestMode]);

  // ── Entity CRUD ────────────────────────────────────────────────────────
  // TASK-472: a rejected delete (explicit error, or a no-error
  // reply whose snapshot still carries the entity) leaves the
  // selection intact with a single error toast — the selection
  // update below runs only after the returned document verifies
  // the removal. TASK-496: the verified removal is semantic —
  // only the deleted id leaves the selection current at
  // completion (a selection made during the flight survives); a
  // document switch during the flight leaves the new document's
  // selection untouched.
  const handleDeleteEntity = useCallback(
    async (id: string) => {
      if (!id) return;
      const intentBefore = intentAtDispatch();
      const result = await scene.dispatch({
        command: { type: "DeleteEntity", id },
        metadata: { authorship: "keyboard", timestamp: Date.now() },
      });
      const outcome = verifyDeleteEntitiesOutcome(result, [id]);
      if (!outcome.ok) {
        addToast(
          outcome.unavailable
            ? `Delete entity unavailable: ${outcome.cause}`
            : `Delete entity failed: ${outcome.cause}`,
          "error",
        );
        return;
      }
      const nextSelection = selectionAfterVerifiedDelete(
        intentBefore,
        selectionIntentRef.current,
        [id],
      );
      if (nextSelection !== null) {
        if (nextSelection.length === 0) workspace.clearSelection();
        else workspace.setSelectedIds(new Set(nextSelection));
      }
    },
    [scene, workspace, addToast, intentAtDispatch],
  );

  const handleDeleteEntities = useCallback(
    async (ids: Iterable<string>) => {
      const arr = Array.from(ids);
      if (arr.length === 0) return;
      const intentBefore = intentAtDispatch();
      const result = await scene.dispatch({
        command: {
          type: "Batch",
          label: `Delete ${arr.length} entities`,
          commands: arr.map((id) => ({
            type: "DeleteEntity",
            id,
          })),
        },
        metadata: { authorship: "keyboard", timestamp: Date.now() },
      });
      const outcome = verifyDeleteEntitiesOutcome(result, arr);
      if (!outcome.ok) {
        addToast(
          outcome.unavailable
            ? `Delete entities unavailable: ${outcome.cause}`
            : `Delete entities failed: ${outcome.cause}`,
          "error",
        );
        return;
      }
      // TASK-496: semantic removal (see handleDeleteEntity) —
      // only the verified-deleted ids leave the current
      // selection; a document switch during the flight writes
      // nothing.
      const nextSelection = selectionAfterVerifiedDelete(
        intentBefore,
        selectionIntentRef.current,
        arr,
      );
      if (nextSelection !== null) {
        if (nextSelection.length === 0) workspace.clearSelection();
        else workspace.setSelectedIds(new Set(nextSelection));
      }
    },
    [scene, workspace, addToast, intentAtDispatch],
  );

  const handleCreateEntity = useCallback(async () => {
    let maxSuffix = 0;
    const re = /^Entity (\d+)$/;
    for (const e of entities) {
      const m = re.exec(e.name);
      if (m) {
        const n = parseInt(m[1], 10);
        if (!Number.isNaN(n) && n > maxSuffix) maxSuffix = n;
      }
    }
    const newName = `Entity ${maxSuffix + 1}`;
    const newId = `ent_${Date.now()}_${Math.floor(Math.random() * 1e6).toString(36)}`;
    const intentBefore = intentAtDispatch();
    // TASK-358: the CTA creates a *visible* entity in one click.
    // The template is exactly the manual path (Add Component with
    // empty values): the bridge materializes the schema defaults
    // for Transform2D (origin) and Sprite2D (white quad, Center)
    // on the CreateEntity arm just like on AddComponent, so no
    // sprite shape is invented here. One atomic CreateEntity keeps
    // undo a single step (inverse: DeleteEntity).
    const result = await scene.dispatch({
      command: {
        type: "CreateEntity",
        id: newId,
        name: newName,
        components: [
          { type_id: "editor.Transform2D", values: {} },
          { type_id: "editor.Sprite2D", values: {} },
        ],
      },
      metadata: { authorship: "user", timestamp: Date.now() },
    });
    // TASK-472: only a document-verified creation may move the
    // selection or request focus for the new row. A rejected (or
    // no-effect) create leaves both untouched with one error
    // toast — never select/focus an id the document does not hold.
    const outcome = verifyCreateEntityOutcome(result, newId);
    if (!outcome.ok) {
      addToast(
        outcome.unavailable
          ? `Create entity unavailable: ${outcome.cause}`
          : `Create entity failed: ${outcome.cause}`,
        "error",
      );
      return;
    }
    // TASK-496: selection + focus move to the new row only when
    // nobody touched the intent during the flight. A selection
    // change or a document switch meanwhile wins — the entity
    // still lands in the document above.
    if (
      createdEntityTakesSelection(intentBefore, selectionIntentRef.current)
    ) {
      workspace.setSelectedEntityId(newId);
      // TASK-97: carry keyboard focus to the new row (see helper).
      focusCreatedEntityRow(newId);
    }
  }, [entities, scene, workspace, addToast, intentAtDispatch]);

  // ── Multi-scene ────────────────────────────────────────────────────────
  // Raw backend scene switch (with the backend dirty prompt). The
  // public tab handler adds the TASK-28 asset/code deferral on top;
  // continuations after a dirty guard call this directly.
  const switchSceneNow = useCallback(
    async (id: string): Promise<boolean> => {
      // TASK-28 repair (probe-verified bypass): the backend
      // `dirtyPromptRequired` flag reads the registry entry's
      // transient dirty bit, which the preview rebuild loop clears
      // within a frame of every dispatch — in the real UI the
      // prompt effectively never fired and scene tabs switched
      // scenes silently. Prompt frontend-side from the active
      // scene log first (same predicate as ModeContextBar); the
      // backend flag below remains as a second line of defence.
      if (scenes.currentDirty && id !== scenes.currentId) {
        const current = scenes.scenes.find((s) => s.id === scenes.currentId);
        dialogs.setPendingSwitchId(id);
        dialogs.setPendingSwitchSource(current?.name ?? scenes.currentId);
        await scene.refresh();
        return false;
      }
      const result = await sceneSwitch(id);
      if (result.dirtyPromptRequired) {
        dialogs.setPendingSwitchId(id);
        dialogs.setPendingSwitchSource(result.sourceName);
        await scene.refresh();
        return false;
      }
      await scene.refresh();
      return true;
    },
    [scene, dialogs, scenes],
  );
  // TASK-586: diagnostic locate (defined earlier in the file)
  // reaches the raw switch through this ref.
  switchSceneNowRef.current = switchSceneNow;

  const handleTabClick = useCallback(
    async (id: string) => {
      if (id === scenes.currentId) return;
      // TASK-28: scene-tab activation from a dirty asset/code
      // document is deferred behind that document's dirty guard;
      // Save/Discard then lands on this scene in scene mode,
      // Cancel stays on the dirty document with the scene unchanged.
      if (guardDialogOpen) return;
      if (deferSceneTarget({ type: "scene", sceneId: id })) return;
      const switched = await switchSceneNow(id);
      // From a non-scene document mode the tab activation also
      // means "show me that scene": land in scene mode. In scene
      // mode this is a no-op (requestMode returns true). When the
      // backend dirty prompt intercepted the switch, stay put —
      // the pending-switch resolution owns the landing.
      if (switched && DOCUMENT_TARGET_MODES.has(workspace.editorMode)) {
        requestMode("scene");
      }
    },
    [
      scenes.currentId,
      guardDialogOpen,
      deferSceneTarget,
      switchSceneNow,
      workspace,
      requestMode,
    ],
  );

  // TASK-537: AssetNavigator lives in a separate tree with no props
  // path to these handlers, so its Scenes rows switch through this
  // window bridge — the same idiom as `__setEditorMode` /
  // `__executeCommand`. It funnels into `handleTabClick` unchanged,
  // so the dirty guard (TASK-493/504 receipt path) is the single
  // switch mechanism for tabs and Assets alike.
  useEffect(() => {
    const w = window as unknown as {
      __switchScene?: (id: string) => void;
    };
    w.__switchScene = (id: string) => {
      void handleTabClick(id);
    };
    return () => {
      delete w.__switchScene;
    };
  }, [handleTabClick]);

  const handleNewScene = useCallback(
    async (name: string, copyContent = false) => {
      // TASK-28: creating a scene from a dirty asset/code document
      // defers behind that guard (continuation creates + lands in
      // scene mode).
      if (guardDialogOpen) return;
      // TASK-539: `copyContent` is true only when the user ticked
      // the create dialog's explicit copy option — the default
      // create is always an empty scene, never a silent clone.
      if (deferSceneTarget({ type: "scene-create", name, copyContent }))
        return;
      let createdId: string;
      try {
        createdId = copyContent
          ? await sceneCreateCopy(name)
          : await sceneCreate(name);
      } catch (e) {
        // TASK-537: a refused create (e.g. MAX_SCENES) must surface
        // instead of becoming an unhandled rejection behind the
        // dialog — the current scene and its edits stay untouched.
        addToast(`Create scene failed: ${e}`, "error");
        return;
      }
      const observation = await scenes.refresh();
      // TASK-573: creating from the dialog activates the new tab.
      // Rust `scene_create` still never claims current from a
      // focused provisional document (TASK-537), so activation is
      // this explicit switch — through `switchSceneNow`, the same
      // guarded path as a tab click: a dirty current scene opens
      // the unsaved-changes guard first (Save persists and lands
      // here, Discard lands here without saving, Cancel keeps
      // editing the current scene with the new tab registered but
      // inactive). `createdId` is the registry id actually used
      // (deduplicated on a name clash), matched against the
      // just-published observation.
      if (!observation.scenes.some((s) => s.id === createdId)) {
        addToast(
          `Created scene "${createdId}" but it was not observed in the scene list — activate it from its tab when it appears`,
          "error",
        );
        return;
      }
      if (createdId === scenes.currentId) return;
      let switched: boolean;
      try {
        switched = await switchSceneNow(createdId);
      } catch (e) {
        addToast(
          `Created scene "${createdId}" but activating it failed: ${e}`,
          "error",
        );
        return;
      }
      if (!switched) return;
      await scenes.refresh();
      // Same landing as a tab click from a document mode: creating
      // from a clean asset/code document shows the new scene.
      if (DOCUMENT_TARGET_MODES.has(workspace.editorMode)) {
        requestMode("scene");
      }
    },
    [
      scenes,
      guardDialogOpen,
      deferSceneTarget,
      addToast,
      switchSceneNow,
      workspace,
      requestMode,
    ],
  );

  const handleDeleteScene = useCallback(
    async (id: string) => {
      // TASK-488: a provisional entry has no registry identity to
      // delete — never hand its synthetic id to the backend (it
      // could collide with a persisted name). Explicit refusal:
      // the open document stays; save it first if it should persist.
      const provisional = scenes.scenes.find(
        (s) => s.id === id && s.provisional,
      );
      if (provisional) {
        addToast(
          `Scene "${provisional.name}" is not saved yet and cannot be deleted — save it first, or keep editing`,
          "error",
        );
        return;
      }
      // TASK-444: a rejected delete (e.g. the backend LAST_SCENE
      // guard racing the UI's single-scene policy) must surface —
      // previously it became an unhandled rejection and the tab
      // silently stayed.
      try {
        await sceneDelete(id);
        await scenes.refresh();
      } catch (e) {
        addToast(`Delete scene failed: ${e}`, "error");
      }
    },
    [scenes, addToast],
  );

  // TASK-26: delegated to the features/scene slice — the bag entry
  // stays for existing consumers, the logic lives in the feature.
  const handleRenameScene = useCallback(
    (id: string, newName: string) => {
      // TASK-488: renaming a provisional entry would hand a
      // synthetic id to the registry rename. Explicit resolution:
      // refuse with cause (the tab UI also disables the affordance);
      // naming happens at first save.
      const provisional = scenes.scenes.find(
        (s) => s.id === id && s.provisional,
      );
      if (provisional) {
        addToast(
          `Scene "${provisional.name}" is not saved yet and cannot be renamed — save it first (Ctrl+S) to give it a registered name`,
          "error",
        );
        return Promise.resolve();
      }
      return sceneFeature.renameScene(id, newName);
    },
    [sceneFeature, scenes, addToast],
  );

  const handleSaveAndSwitch = useCallback(async () => {
    if (!pendingSwitch.id) return;
    const currentScene = scenes.scenes.find((s) => s.id === scenes.currentId);
    // TASK-138 (D137-B): save under the scene's own name (registry
    // entry name, falling back to its id) — never a stale doc name.
    // The backend stamps this name into the doc + registry entry.
    const saveName = currentScene?.name ?? scenes.currentId;
    // TASK-488: a provisional current scene has no persisted
    // destination for the raw save_scene path — its first save must
    // run the full reconcile (persist + register + reopen) and only
    // continue the switch when that succeeded (TASK-38 AC3: a failed
    // save must not switch away as if it had succeeded). On failure
    // stay behind the guard dialog; saveSceneByName already toasted.
    // TASK-493 (R11-D) AC3: guardar-al-cambiar shares Ctrl+S's
    // first-name policy — provisional AND name-anchored currents
    // (neither id-verified) open the naming modal instead of saving
    // silently under the working title; the switch intent is
    // deferred into handleSaveConfirm (Cancel drops it). The guard
    // dialog closes as the modal opens (same resolution shape as
    // TASK-488's in-place route): the deferred intent in the ref is
    // the sole continuation, and Cancel simply returns to editing
    // the unsaved scene.
    if (currentScene?.provisional || currentScene?.nameAnchored) {
      pendingSwitchAfterSaveRef.current = pendingSwitch.id;
      dialogs.setPendingSwitchId(null);
      dialogs.setPendingSwitchSource(null);
      dialogs.setSaveModalOpen(true);
      return;
    } else if (saveName) {
      // TASK-504 (R12-A): the guard-save shares the receipt path —
      // no divergent raw `save_scene` confirmation. A refused save
      // (failure, or draft advanced during the write) surfaces its
      // typed cause via saveSceneByName and must not switch away
      // from the unsaved scene as if it had succeeded (TASK-38 AC3).
      const saved = await saveSceneByName(saveName);
      if (!saved) {
        return;
      }
    }
    // TASK-538: Open Sample intent — the save just confirmed, so
    // open the example instead of switching scenes (the
    // provisional/name-anchored route returns above into the
    // naming modal; its confirm continues in handleSaveConfirm).
    // Clear the gate before opening: the mount is async and
    // openSampleNow surfaces failures by toast, so the dialog
    // must not linger over the example.
    const sampleId = sampleIdOfSwitch(pendingSwitch.id);
    if (sampleId) {
      dialogs.setPendingSwitchId(null);
      dialogs.setPendingSwitchSource(null);
      await openSampleNow(sampleId);
      return;
    }
    // TASK-523: deferred validated-backup import — save confirmed,
    // continue through remaining guards to confirmation/restore.
    if (isImportSwitch(pendingSwitch.id)) {
      dialogs.setPendingSwitchId(null);
      dialogs.setPendingSwitchSource(null);
      await continueImportAfterGuards({ skipSceneCheck: true });
      return;
    }
    await sceneSwitchCommit(pendingSwitch.id);
    dialogs.setPendingSwitchId(null);
    dialogs.setPendingSwitchSource(null);
    await scene.refresh();
    await scenes.refresh();
  }, [
    pendingSwitch,
    scenes,
    scene,
    dialogs,
    addToast,
    saveSceneByName,
    openSampleNow,
    continueImportAfterGuards,
  ]);

  const handleDiscardAndSwitch = useCallback(async () => {
    if (!pendingSwitch.id) return;
    // TASK-538: Open Sample intent — Discard opens the example
    // WITHOUT saving: revert a registered current scene to its
    // saved baseline first (a provisional document has no baseline
    // to revert to; load_project simply replaces it). A
    // failed discard keeps the dialog open, like the switch path.
    const sampleId = sampleIdOfSwitch(pendingSwitch.id);
    if (sampleId) {
      const current = scenes.scenes.find((s) => s.id === scenes.currentId);
      if (scenes.currentId && !current?.provisional) {
        try {
          await sceneDiscardChanges(scenes.currentId);
        } catch (e) {
          addToast(`Discard failed: ${e}`, "error");
          return;
        }
      }
      dialogs.setPendingSwitchId(null);
      dialogs.setPendingSwitchSource(null);
      await openSampleNow(sampleId);
      return;
    }
    // TASK-523: deferred validated-backup import — Discard reverts
    // the current scene first (same as Open Sample above), then the
    // import continues through any remaining guards.
    if (isImportSwitch(pendingSwitch.id)) {
      const current = scenes.scenes.find((s) => s.id === scenes.currentId);
      if (scenes.currentId && !current?.provisional) {
        try {
          await sceneDiscardChanges(scenes.currentId);
        } catch (e) {
          addToast(`Discard failed: ${e}`, "error");
          return;
        }
      }
      dialogs.setPendingSwitchId(null);
      dialogs.setPendingSwitchSource(null);
      await continueImportAfterGuards({ skipSceneCheck: true });
      return;
    }
    try {
      // TASK-138 (D137-A): real Discard — the backend reverts the
      // current scene to its saved baseline before switching. The
      // old path (plain scene_switch_commit) stored the dirty focus
      // back into the registry, so edits survived the "discard".
      await sceneDiscardAndSwitch(pendingSwitch.id);
    } catch (e) {
      addToast(`Discard failed: ${e}`, "error");
      return;
    }
    dialogs.setPendingSwitchId(null);
    dialogs.setPendingSwitchSource(null);
    await scene.refresh();
    await scenes.refresh();
  }, [
    pendingSwitch,
    scenes,
    scene,
    dialogs,
    addToast,
    openSampleNow,
    continueImportAfterGuards,
  ]);

  // TASK-458 (E-006): single-scene dirty guard. With one scene open
  // there is no switch target and LAST_SCENE forbids deletion, so
  // the existing UnsavedChangesDialog resolves in place instead:
  // Save persists the scene, Discard reverts it to its saved
  // baseline (TASK-138 discard_scene_changes), Cancel keeps editing.
  // The scene itself always stays open — zero scenes unreachable.
  const handleSaveSceneInPlace = useCallback(
    async (id: string) => {
      const target = scenes.scenes.find((s) => s.id === id);
      // TASK-488: provisional (pre-first-save) — the raw save_scene
      // path would persist under the synthetic working title with
      // no naming choice. Explicit resolution: the first-save
      // naming modal (Cancel there keeps editing, still dirty; the
      // guard dialog has already closed, this closes the intent).
      // TASK-493: name-anchored targets share the modal route —
      // their title match is a display anchor, not a verified
      // persisted destination.
      if (target?.provisional || target?.nameAnchored) {
        dialogs.setSaveModalOpen(true);
        return;
      }
      const saveName = target?.name ?? id;
      // TASK-504 (R12-A): receipt-confirmed save only — a refusal
      // (failure / draft advanced / unobserved registration) keeps
      // the scene dirty and surfaces its cause; no divergent raw
      // `save_scene` + blind refresh route.
      const saved = await saveSceneByName(saveName);
      if (!saved) {
        return;
      }
    },
    [scenes, scene, addToast, dialogs, saveSceneByName],
  );

  const handleDiscardSceneInPlace = useCallback(
    async (id: string) => {
      // TASK-488: provisional — there is no saved baseline in any
      // registry to revert to, and the synthetic id is not a
      // backend discard destination. Explicit refusal: edits are
      // preserved; Save (naming modal) or continued editing are
      // the resolutions.
      const provisional = scenes.scenes.find(
        (s) => s.id === id && s.provisional,
      );
      if (provisional) {
        addToast(
          `Scene "${provisional.name}" has no saved version to discard to — save it first (Ctrl+S), or cancel and keep editing`,
          "error",
        );
        return;
      }
      try {
        await sceneDiscardChanges(id);
      } catch (e) {
        addToast(`Discard failed: ${e}`, "error");
        return;
      }
      await scene.refresh();
      await scenes.refresh();
    },
    [scene, scenes, addToast],
  );

  const handleCancelSwitch = useCallback(() => {
    // TASK-523: cancelling the scene guard cancels a deferred
    // backup import too — nothing was written, nothing is queued.
    if (isImportSwitch(pendingSwitch.id)) {
      pendingBackupRef.current = null;
    }
    dialogs.setPendingSwitchId(null);
    dialogs.setPendingSwitchSource(null);
  }, [dialogs, pendingSwitch.id]);

  // ── Asset authoring ────────────────────────────────────────────────────
  const handleOpenAsset = useCallback(
    async (assetId: string) => {
      const entry = assetEntries.find((e) => e.asset_id === assetId);
      if (!entry) return;
      if (guardDialogOpen) return;
      // TASK-28: reopening the already-open asset just navigates to
      // it (guarded for a dirty code exit); it must not reload over
      // unsaved edits in the slot.
      if (assetId === assets.activeAssetId) {
        requestMode("asset-authoring");
        return;
      }
      // TASK-27 spike (dirty guard), TASK-28 slot-level: opening
      // another asset used to silently replace the dirty one in the
      // single backend slot — from asset mode AND from any other
      // mode the dirty slot could be left open in. Now deferred
      // behind the unsaved dialog at slot level; Save/Discard
      // continue to the target, Cancel stays.
      if (assets.dirty) {
        workspace.setPendingDocumentTarget({ type: "asset", assetId });
        workspace.setPendingBackToScene(true);
        return;
      }
      // Leaving a dirty code document to open an asset defers
      // behind the code guard (continuation opens the asset).
      if (workspace.editorMode === "code" && code.dirty) {
        workspace.setPendingDocumentTarget({ type: "asset", assetId });
        workspace.setPendingCodeBack(true);
        return;
      }
      await assets.open(assetId);
      dialogs.setActiveAssetLogicalPath(entry.logical_path);
      requestMode("asset-authoring");
    },
    [
      assetEntries,
      assets,
      dialogs,
      workspace,
      guardDialogOpen,
      requestMode,
      code,
    ],
  );

  const handleAssetCreate = useCallback(
    async (name: string, role: string) => {
      await assets.create(name, role);
    },
    [assets],
  );

  const handleAssetRename = useCallback(
    async (assetId: string, newPath: string) => {
      await assets.rename(assetId, newPath);
    },
    [assets],
  );

  const handleAssetDuplicate = useCallback(
    async (assetId: string) => {
      await assets.duplicate(assetId);
    },
    [assets],
  );

  const handleAssetDelete = useCallback(
    async (assetId: string) => {
      await assets.deleteAsset(assetId);
    },
    [assets],
  );

  const handleBackToScene = useCallback(() => {
    if (assets.dirty) {
      workspace.setPendingBackToScene(true);
    } else {
      assets.close();
      dialogs.setActiveAssetLogicalPath(null);
      workspace.setEditorMode("scene");
    }
  }, [assets, dialogs, workspace]);

  // TASK-28: shared deferred-target continuation. After a dirty
  // guard resolves via Save/Discard, continue to the intended
  // target exactly once. `fromAsset` means the asset slot was just
  // saved/discarded and closed by the leave handler; `fromCode`
  // means the code file was just saved/discarded (asset slot
  // untouched — an asset target there must re-check the slot
  // guard before opening over a dirty asset).
  const continueToTarget = useCallback(
    (target: DocumentTarget | null, from: "asset" | "code") => {
      if (target?.type === "asset") {
        const entry = assetEntries.find((e) => e.asset_id === target.assetId);
        if (!entry) {
          workspace.setEditorMode("scene");
          return;
        }
        if (
          from === "code" &&
          assets.dirty &&
          target.assetId !== assets.activeAssetId
        ) {
          // Never open over a dirty slot silently: re-defer behind
          // the asset guard with the same intended target.
          workspace.setPendingDocumentTarget(target);
          workspace.setPendingBackToScene(true);
          return;
        }
        if (target.assetId === assets.activeAssetId && from === "code") {
          workspace.setEditorMode("asset-authoring");
          return;
        }
        void assets.open(target.assetId).then(() => {
          dialogs.setActiveAssetLogicalPath(entry.logical_path);
          workspace.setEditorMode("asset-authoring");
        });
        return;
      }
      if (target?.type === "scene") {
        void switchSceneNow(target.sceneId).then(() => {
          workspace.setEditorMode("scene");
        });
        return;
      }
      if (target?.type === "scene-create") {
        // TASK-539: the deferred continuation honors the same
        // explicit copy choice the dialog recorded. TASK-573: it
        // also activates the new scene like the immediate path —
        // through `switchSceneNow`, so a still-dirty scene opens
        // its unsaved-changes guard instead of being bypassed.
        void (async () => {
          let createdId: string;
          try {
            createdId = target.copyContent
              ? await sceneCreateCopy(target.name)
              : await sceneCreate(target.name);
          } catch (e) {
            addToast(`Create scene failed: ${e}`, "error");
            return;
          }
          await scenes.refresh();
          try {
            await switchSceneNow(createdId);
          } catch (e) {
            addToast(
              `Created scene "${createdId}" but activating it failed: ${e}`,
              "error",
            );
            return;
          }
          workspace.setEditorMode("scene");
        })();
        return;
      }
      if (target?.type === "close") {
        const wasActive = workspace.editorMode === target.mode;
        workspace.removeDocumentTab(target.mode);
        if (wasActive) {
          workspace.setEditorMode(fallbackAfterClose(target.mode));
        }
        return;
      }
      if (target?.type === "import-backup") {
        // TASK-523: the code/asset guard just resolved this import;
        // continue through any guard not yet visited (scene check
        // skipped only when the chain already resolved it — the
        // ref-assigned continuation carries the skip for `from`).
        continueImportRef.current?.(
          from === "code" ? { skipCodeCheck: true } : { skipAssetCheck: true },
        );
        return;
      }
      if (target?.type === "mode") {
        // Deferred play entry from a dirty code document must run
        // the engine transition, not just flip the mode state.
        if (target.mode === "play" && from === "code") {
          callBridgeSync("enter_play_mode");
        }
        workspace.setEditorMode(target.mode);
        return;
      }
      // No deferred target: legacy "back to scene".
      workspace.setEditorMode("scene");
    },
    [
      assetEntries,
      assets,
      dialogs,
      workspace,
      switchSceneNow,
      scenes,
      fallbackAfterClose,
      addToast,
    ],
  );

  const continueAfterAssetLeave = useCallback(() => {
    const target = workspace.pendingDocumentTarget;
    workspace.setPendingDocumentTarget(null);
    continueToTarget(target, "asset");
  }, [workspace, continueToTarget]);

  const continueAfterCodeLeave = useCallback(
    (target: DocumentTarget | null) => {
      workspace.setPendingDocumentTarget(null);
      continueToTarget(target, "code");
    },
    [workspace, continueToTarget],
  );

  // TASK-510 (R12-G): the code-leave dialog resolves through the
  // same PendingIntentGate TASK-492 built for the file-switch
  // dialog — no parallel latch. The intent is offered lazily by
  // the first resolution attempt, capturing the deferred target
  // at click time; every continuation is claimed by intent id,
  // never trusted from the render closure captured before an
  // `await`. Cancel/Escape settle the gate synchronously, so a
  // save (or discard) completing afterwards claims no navigation;
  // a second Save/Discard during the flight cannot begin; a
  // failed flight re-arms the same intention (dialog, draft and
  // destination preserved) for retry. Save and discard share the
  // gate's single resolution flight slot, so cancelling during a
  // discard flight blocks its continuation too. React state only
  // mirrors `gate.busy` for the dialog's busy rendering.
  const codeLeaveGateRef = useRef<PendingIntentGate<{
    intentId: number;
    target: DocumentTarget | null;
  }> | null>(null);
  if (codeLeaveGateRef.current === null) {
    codeLeaveGateRef.current = new PendingIntentGate<{
      intentId: number;
      target: DocumentTarget | null;
    }>();
  }
  const codeLeaveSeqRef = useRef(0);
  const [codeLeaveBusy, setCodeLeaveBusy] = useState(false);
  const syncCodeLeaveBusy = useCallback(() => {
    setCodeLeaveBusy(codeLeaveGateRef.current?.busy ?? false);
  }, []);

  const handleAssetSaveAndLeave = useCallback(async () => {
    try {
      await assets.save();
    } catch (e) {
      // TASK-28: a failed save must not continue to the target as
      // if it succeeded — stay on the dirty document, dialog open.
      addToast(`Save failed: ${e}`, "error");
      return;
    }
    workspace.setPendingBackToScene(false);
    assets.close();
    dialogs.setActiveAssetLogicalPath(null);
    continueAfterAssetLeave();
  }, [assets, dialogs, workspace, continueAfterAssetLeave, addToast]);

  const handleAssetDiscardAndLeave = useCallback(() => {
    assets.close();
    workspace.setPendingBackToScene(false);
    dialogs.setActiveAssetLogicalPath(null);
    continueAfterAssetLeave();
  }, [assets, dialogs, workspace, continueAfterAssetLeave]);

  const handleAssetCancelBack = useCallback(() => {
    const target = workspace.pendingDocumentTarget;
    // TASK-523: cancelling the guard cancels a deferred import.
    if (target?.type === "import-backup") {
      pendingBackupRef.current = null;
    }
    workspace.setPendingBackToScene(false);
    workspace.setPendingDocumentTarget(null);
    // A cancelled jump-to-source aimed at code must not leave a
    // stale navigation target for the next time code opens.
    if (target?.type === "mode" && target.mode === "code") {
      workspace.setPendingNavigation(null);
    }
  }, [workspace]);

  // TASK-548: visible-Save code path — persist the active file in
  // place through the same strict save Save-and-Leave uses
  // (`code.save()`: TASK-469 resolves only when the call-time
  // snapshot reached storage and the live draft still equals it;
  // TASK-518 derives dirty from that snapshot, so on success the
  // editor, ModeContextBar and document tab all clear together via
  // the existing onDirtyChange lift). No gate, no navigation: the
  // user stays in code mode, and a rejection (no file open, write
  // failure, draft moved during the write) keeps the draft and
  // names the cause in a toast instead of opening the scene modal.
  const handleCodeSave = useCallback(async () => {
    try {
      await code.save();
    } catch (e) {
      addToast(`Save failed: ${e}`, "error");
      return;
    }
    // TASK-550: name the file confirmed, like Ctrl+S and
    // Save-and-Leave (one wording, `toast-feedback.ts`).
    addToast(codeSavedMessage(code.fileName ?? null), "success");
  }, [code, addToast]);

  // TASK-28: code dirty-guard resolution trio (mirrors asset).
  // TASK-510: resolution is claimed through the gate above; the
  // continuation runs only for the intent id captured at begin.
  const handleCodeSaveAndLeave = useCallback(async () => {
    const gate = codeLeaveGateRef.current;
    if (!gate) return;
    if (gate.intent === null) {
      gate.open({
        intentId: ++codeLeaveSeqRef.current,
        target: workspace.pendingDocumentTarget,
      });
    }
    const claimed = gate.beginSave();
    if (!claimed) return;
    syncCodeLeaveBusy();
    try {
      await code.save();
    } catch (e) {
      // Re-arm the same intention: dialog, draft and destination
      // stay untouched so the user can retry or cancel (TASK-469).
      gate.failSave(claimed.intentId);
      syncCodeLeaveBusy();
      addToast(`Save failed: ${e}`, "error");
      return;
    }
    const intent = gate.claimSaveContinuation(claimed.intentId);
    if (!intent) return;
    syncCodeLeaveBusy();
    // TASK-550: the save confirmed — say so briefly, naming the
    // file, instead of the audit's silent leave. The toast lives
    // at the root, so it survives the mode switch it precedes.
    addToast(codeSavedMessage(code.fileName ?? null), "success");
    workspace.setPendingCodeBack(false);
    continueAfterCodeLeave(intent.target);
  }, [
    code,
    workspace,
    continueAfterCodeLeave,
    addToast,
    syncCodeLeaveBusy,
  ]);

  const handleCodeDiscardAndLeave = useCallback(async () => {
    const gate = codeLeaveGateRef.current;
    if (!gate) return;
    if (gate.intent === null) {
      gate.open({
        intentId: ++codeLeaveSeqRef.current,
        target: workspace.pendingDocumentTarget,
      });
    }
    // Same single flight slot as save: a cancel during the
    // discard reload settles the gate and blocks the continuation.
    const claimed = gate.beginSave();
    if (!claimed) return;
    syncCodeLeaveBusy();
    try {
      await code.discard();
    } catch (e) {
      gate.failSave(claimed.intentId);
      syncCodeLeaveBusy();
      addToast(`Discard failed: ${e}`, "error");
      return;
    }
    const intent = gate.claimSaveContinuation(claimed.intentId);
    if (!intent) return;
    syncCodeLeaveBusy();
    // TASK-550: the discard confirmed — brief named confirmation
    // instead of the audit's silent leave (same root toast).
    addToast(codeDiscardedMessage(code.fileName ?? null), "success");
    workspace.setPendingCodeBack(false);
    continueAfterCodeLeave(intent.target);
  }, [code, workspace, continueAfterCodeLeave, addToast, syncCodeLeaveBusy]);

  const handleCodeCancelBack = useCallback(() => {
    // TASK-523: cancelling the guard cancels a deferred import.
    if (workspace.pendingDocumentTarget?.type === "import-backup") {
      pendingBackupRef.current = null;
    }
    // Settle first: any save/discard flight still pending finds
    // its continuation unclaimable when it completes (TASK-510).
    codeLeaveGateRef.current?.cancel();
    syncCodeLeaveBusy();
    workspace.setPendingCodeBack(false);
    workspace.setPendingDocumentTarget(null);
  }, [workspace, syncCodeLeaveBusy]);

  // TASK-27 spike: document-tab activation. TASK-28: this is the
  // single guarded request — tabs, Ctrl+1..4, menus, palette and
  // the bridge all arrive here (see `requestMode`).
  const handleActivateDocumentTab = requestMode;

  // TASK-28: close a document tab. Dirty documents ask first
  // (deferred behind their guard dialog, target type "close");
  // clean documents close in one action. Closing the active tab
  // activates the fallback (scene when present, else first
  // remaining). The scene tab is the workspace root and is not
  // closable here — a scene document closes by deleting its scene
  // tab (SceneTabs, dirty-guarded there).
  const handleCloseDocumentTab = useCallback(
    (mode: EditorMode) => {
      if (mode === "scene") return;
      if (guardDialogOpen) return;
      if (mode === "asset-authoring" && assets.dirty) {
        workspace.setPendingDocumentTarget({ type: "close", mode });
        workspace.setPendingBackToScene(true);
        return;
      }
      if (mode === "code" && workspace.editorMode === "code" && code.dirty) {
        workspace.setPendingDocumentTarget({ type: "close", mode });
        workspace.setPendingCodeBack(true);
        return;
      }
      if (mode === "asset-authoring") {
        assets.close();
        dialogs.setActiveAssetLogicalPath(null);
      }
      const wasActive = workspace.editorMode === mode;
      workspace.removeDocumentTab(mode);
      if (wasActive) {
        workspace.setEditorMode(fallbackAfterClose(mode));
      }
    },
    [guardDialogOpen, assets, workspace, code, dialogs, fallbackAfterClose],
  );

  // ── Mode switches ─────────────────────────────────────────────────────
  // TASK-28: every opener funnels through `requestMode` — menus,
  // palette and AppHeader previously called `setEditorMode`
  // directly and bypassed the dirty guard from a dirty asset.
  const handleOpenLogic = useCallback(() => {
    requestMode("logic");
  }, [requestMode]);

  const handleOpenCode = useCallback(() => {
    requestMode("code");
  }, [requestMode]);

  const handleOpenWorldWorkspace = useCallback(() => {
    requestMode("world");
  }, [requestMode]);

  const handleJumpToSource = useCallback(
    async (typeId: string) => {
      const loc = await findSourceLocation(typeId);
      if (loc) {
        const switched = requestMode("code");
        // Set the line target when landing now, or when the switch
        // was deferred behind the asset guard (the continuation
        // lands on code and the target applies then; Cancel
        // clears it in handleAssetCancelBack).
        if (
          switched ||
          (workspace.editorMode === "asset-authoring" && assets.dirty)
        ) {
          workspace.setPendingNavigation({
            fileId: loc.file_id,
            line: loc.line,
          });
        }
      }
    },
    [workspace, assets, requestMode],
  );

  const handleTogglePlay = useCallback(() => {
    if (workspace.editorMode === "play") {
      callBridgeSync("exit_play_mode");
      // TASK-28 AC3: play is a mode, not a document — Stop returns
      // to the document that was active before play (same tab,
      // selection untouched in the controller), falling back to
      // scene only when that document tab no longer exists.
      const before = workspace.documentModeBeforePlay;
      const destination =
        before && workspace.documentTabs.includes(before) ? before : "scene";
      workspace.setEditorMode(destination);
    } else {
      // From a dirty code document, play entry defers behind the
      // code guard (CodeEditor would unmount and lose edits);
      // from a dirty asset it does not — the asset slot survives
      // play and Stop returns to it.
      if (workspace.editorMode === "code" && code.dirty) {
        requestMode("play");
        return;
      }
      callBridgeSync("enter_play_mode");
      workspace.setEditorMode("play");
      // TASK-147 (H-12): entering Play moves keyboard focus to the
      // game canvas, so the first Space press jumps instead of
      // re-activating the still-focused Play/Stop button (which
      // would exit Play). TASK-114 pattern: never steal focus from
      // a modal dialog that owns it, nor from a text field the user
      // is typing in — in those cases focus is left exactly as is.
      if (typeof document !== "undefined") {
        const modalOpen = document.querySelector(
          '[role="dialog"][aria-modal="true"]',
        );
        const active = document.activeElement as HTMLElement | null;
        const typing = active?.closest(
          'input,textarea,select,[contenteditable="true"]',
        );
        if (!modalOpen && !typing) {
          document.getElementById("bevy-canvas")?.focus({
            preventScroll: true,
          });
          // If the canvas could not take focus (e.g. not yet mounted
          // in world mode), at least drop focus from the button so
          // Space cannot toggle Play off.
          const after = document.activeElement as HTMLElement | null;
          if (after && after.tagName === "BUTTON") {
            after.blur();
          }
        }
      }
    }
  }, [workspace, code, requestMode]);

  // ── Asset command dispatch (C-2 adapter wraps fieldPath as [fieldPath]) ─
  const handleAssetCommit = useCallback(
    async (localId: string, typeId: string, fieldPath: string, value: any) => {
      const command = {
        type: "SetComponentValue",
        local_id: localId,
        type_id: typeId,
        field_path: [fieldPath],
        value,
      };
      await assets.dispatch(command);
    },
    [assets],
  );

  const handleAssetAddComponent = useCallback(
    async (localId: string, typeId: string) => {
      const command = {
        type: "AddComponent",
        local_id: localId,
        type_id: typeId,
        values: {},
      };
      // TASK-442: same verified-outcome contract as the scene
      // lane. A thrown dispatch (missing binding or core
      // rejection) surfaces its cause instead of escaping as an
      // unhandled rejection that looks like success; a resolved
      // dispatch is verified against the re-read asset document
      // (entity by `local_id` + component + materialized values).
      try {
        await assets.dispatch(command);
      } catch (e) {
        const cause = e instanceof Error ? e.message : String(e);
        addToast(
          isExportUnavailableError(cause)
            ? `Add component unavailable: ${cause}`
            : `Add component failed: ${cause}`,
          "error",
        );
        return;
      }
      try {
        const doc: unknown = JSON.parse(await getAssetDocumentJson());
        const outcome = verifyComponentInDocument(doc, localId, typeId, {
          idKey: "local_id",
        });
        if (!outcome.ok) {
          addToast(`Add component failed: ${outcome.cause}`, "error");
        }
      } catch (e) {
        const cause = e instanceof Error ? e.message : String(e);
        addToast(
          `Add component failed: could not verify the asset document after dispatch: ${cause}`,
          "error",
        );
      }
    },
    [assets, addToast],
  );

  const handleAssetRemoveComponent = useCallback(
    async (localId: string, typeId: string) => {
      const command = {
        type: "RemoveComponent",
        local_id: localId,
        type_id: typeId,
      };
      await assets.dispatch(command);
    },
    [assets],
  );

  // TASK-456: scene-parity entity creation for Scene Assets. Same
  // starter template and verified-outcome contract as the scene
  // lane (handleCreateEntity / TASK-442): dispatch AddEntity, then
  // verify against the re-read asset document before reporting the
  // new local_id to the caller.
  const handleAssetAddEntity = useCallback(async (): Promise<
    string | null
  > => {
    // Name suffix scan mirrors handleCreateEntity; the document is
    // read through the same bridge the verify step below uses
    // (SceneAssetsApi does not carry the live document).
    let maxSuffix = 0;
    const re = /^Entity (\d+)$/;
    try {
      const current = JSON.parse(await getAssetDocumentJson()) as {
        entities?: Array<{ name: string }>;
      };
      for (const e of current.entities ?? []) {
        const m = re.exec(e.name);
        if (m) {
          const n = parseInt(m[1], 10);
          if (!Number.isNaN(n) && n > maxSuffix) maxSuffix = n;
        }
      }
    } catch {
      // No readable document: the dispatch below surfaces the cause.
    }
    const newName = `Entity ${maxSuffix + 1}`;
    const localId = `ent_${Date.now()}_${Math.floor(Math.random() * 1e6).toString(36)}`;
    // TASK-456: same end-state template as handleCreateEntity, but
    // with the builtin defaults spelled out. The scene bridge
    // materializes them from the builtin registry; the asset
    // processor only materializes user-registry schemas (plus the
    // Sprite2D material keys), so {} would leave Transform2D/Sprite2D
    // field-less in the re-read document (probe-verified).
    const command = {
      type: "AddEntity",
      local_id: localId,
      name: newName,
      local_path: `/${newName.replace(/\s+/g, "_")}`,
      components: [
        {
          type_id: "editor.Transform2D",
          values: {
            translation: { x: 0, y: 0 },
            rotation: 0,
            scale: { x: 1, y: 1 },
          },
        },
        {
          type_id: "editor.Sprite2D",
          values: {
            asset: "",
            color: { r: 1, g: 1, b: 1, a: 1 },
            anchor: "Center",
          },
        },
      ],
    };
    try {
      await assets.dispatch(command);
    } catch (e) {
      const cause = e instanceof Error ? e.message : String(e);
      addToast(
        isExportUnavailableError(cause)
          ? `Add entity unavailable: ${cause}`
          : `Add entity failed: ${cause}`,
        "error",
      );
      return null;
    }
    try {
      const doc = JSON.parse(await getAssetDocumentJson()) as {
        entities?: Array<{ local_id: string }>;
      };
      if (!doc.entities?.some((e) => e.local_id === localId)) {
        addToast(
          "Add entity failed: the asset document does not contain the new entity after dispatch.",
          "error",
        );
        return null;
      }
    } catch (e) {
      const cause = e instanceof Error ? e.message : String(e);
      addToast(
        `Add entity failed: could not verify the asset document after dispatch: ${cause}`,
        "error",
      );
      return null;
    }
    return localId;
  }, [assets, addToast]);

  const handleAssetRemoveEntity = useCallback(
    async (localId: string) => {
      const command = {
        type: "RemoveEntity",
        local_id: localId,
      };
      try {
        await assets.dispatch(command);
      } catch (e) {
        const cause = e instanceof Error ? e.message : String(e);
        addToast(`Remove entity failed: ${cause}`, "error");
      }
    },
    [assets, addToast],
  );

  const handleAssetUndo = useCallback(async () => {
    await assets.undo();
  }, [assets]);

  const handleAssetRedo = useCallback(async () => {
    await assets.redo();
  }, [assets]);

  const handleAssetSave = useCallback(async () => {
    try {
      await assets.save();
    } catch (e) {
      // TASK-74 (AC2): a failed asset save (e.g. "No asset open" ->
      // AssetNotOpenError when the backend slot is empty) must show
      // in the UI with a recovery path, not escape as an unhandled
      // pageerror. The recovery is the visible Back action plus
      // reopening an asset from the Project Browser.
      const message = e instanceof Error ? e.message : String(e);
      const noAssetOpen =
        (e instanceof Error && e.name === "AssetNotOpenError") ||
        message.includes("No asset open");
      addToast(
        noAssetOpen
          ? `Save failed: ${message} — open a Scene Asset from the Project Browser, or use Back to Scene to return to the scene.`
          : `Save failed: ${message}`,
        "error",
      );
    }
  }, [assets, addToast]);

  // ── Canvas drag-drop ──────────────────────────────────────────────────
  const handleCanvasDragOver = useCallback(
    (e: React.DragEvent) => {
      if (
        e.dataTransfer.types.includes("application/x-bevy-asset-id") ||
        e.dataTransfer.types.includes("Files")
      ) {
        e.preventDefault();
        e.dataTransfer.dropEffect = "copy";
        dialogs.setIsDragOverCanvas(true);
      }
    },
    [dialogs],
  );

  const handleCanvasDragLeave = useCallback(
    (e: React.DragEvent) => {
      if (
        e.relatedTarget instanceof Node &&
        e.currentTarget.contains(e.relatedTarget)
      ) {
        return;
      }
      dialogs.setIsDragOverCanvas(false);
    },
    [dialogs],
  );

  const handleCanvasDrop = useCallback(
    async (e: React.DragEvent) => {
      e.preventDefault();
      dialogs.setIsDragOverCanvas(false);
      const assetId = e.dataTransfer.getData("application/x-bevy-asset-id");
      if (!assetId) return;
      const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
      const translation = {
        x: (e.clientX - rect.left - viewport.pan.x) / viewport.zoom,
        y: (e.clientY - rect.top - viewport.pan.y) / viewport.zoom,
      };
      try {
        await assets.placeInstance(assetId, translation);
      } catch (err) {
        addToast(`Drop failed: ${err}`, "error");
      }
    },
    [assets, viewport, addToast, dialogs],
  );

  // ── Floating panel management ─────────────────────────────────────────
  const handleFloatPanel = useCallback(
    (panelId: PanelId) => {
      const existing = dock.prefs.floats[panelId];
      if (existing) {
        dock.removeFloat(panelId);
        return;
      }
      const width =
        panelId === "bottom"
          ? 720
          : Math.max(
              280,
              dock.prefs.left.width || dock.prefs.right.width || 320,
            );
      const height = panelId === "bottom" ? 280 : 420;
      const rect: FloatingPanelState = {
        x:
          typeof window === "undefined"
            ? 64
            : Math.max(0, Math.floor(window.innerWidth * 0.06)),
        y:
          typeof window === "undefined"
            ? 64
            : Math.max(0, Math.floor(window.innerHeight * 0.08)),
        width,
        height,
        last_floated_at: Date.now(),
      };
      dock.setFloatRect(panelId, rect);
      dialogs.setFocusedFloatingPanel(panelId);
    },
    [dock, dialogs],
  );

  const handleDockFloatingPanel = useCallback(
    (panelId: PanelId) => {
      dock.removeFloat(panelId);
      if (focusedFloatingPanel === panelId) {
        dialogs.setFocusedFloatingPanel(null);
      }
    },
    [dock, focusedFloatingPanel, dialogs],
  );

  const handleMovePanel = useCallback(
    (panelId: PanelId, target: DockableRegion) =>
      dock.movePanel(panelId, target),
    [dock],
  );

  // ── Dock resize ───────────────────────────────────────────────────────
  const handleResizeLeft = useCallback(
    (delta: number) => dock.setLeftWidth(dock.prefs.left.width + delta),
    [dock],
  );

  const handleResizeRight = useCallback(
    (delta: number) => dock.setRightWidth(dock.prefs.right.width - delta),
    [dock],
  );

  const handleResizeBottom = useCallback(
    (delta: number) => dock.setBottomHeight(dock.prefs.bottom.height - delta),
    [dock],
  );

  const handleResizeStatusBar = useCallback(
    (delta: number) =>
      dock.setStatusBarHeight(dock.prefs.statusBar.height - delta),
    [dock],
  );

  const handleResizeRightSplit = useCallback(
    (deltaPx: number) => {
      const pctDelta = (deltaPx / Math.max(dock.prefs.right.width, 200)) * 50;
      dock.setRightTopHeight(dock.prefs.right.topHeight + pctDelta);
    },
    [dock],
  );

  // ── AI panel toggles ──────────────────────────────────────────────────
  const handleToggleAI = useCallback(() => {
    dialogs.setAiPanelOpen((prev: boolean) => !prev);
  }, [dialogs]);

  const handleContextToggle = useCallback(
    (sourceName: string, enabled: boolean) => {
      dialogs.setEnabledSources((prev) => {
        const next = new Set(prev);
        if (enabled) {
          next.add(sourceName);
        } else {
          next.delete(sourceName);
        }
        return next;
      });
    },
    [dialogs],
  );

  const handleToggleValidationCenter = useCallback(() => {
    dialogs.setValidationCenterOpen((prev: boolean) => !prev);
  }, [dialogs]);

  const handleValidationCenterNavigate = useCallback(
    async (issue: import("../services/validation-center").ValidationIssue) => {
      if (issue.affected_entity_id) {
        workspace.setSelectedEntityId(issue.affected_entity_id);
      } else if (issue.affected_asset_id) {
        // TASK-28: through the guarded open-asset handler — the raw
        // `__openSceneAssetFromSearch` bridge replaced a dirty
        // asset in the slot with no prompt.
        try {
          await handleOpenAsset(issue.affected_asset_id);
        } catch (e) {
          console.warn("[App] open asset failed:", e);
        }
      } else if (issue.affected_scene_id) {
        // TASK-28: scene navigation defers behind a dirty
        // asset/code guard like a scene-tab activation, and goes
        // through switchSceneNow so the backend dirty-scene prompt
        // applies instead of a raw switch.
        if (guardDialogOpen) return;
        if (
          deferSceneTarget({ type: "scene", sceneId: issue.affected_scene_id })
        ) {
          return;
        }
        try {
          const switched = await switchSceneNow(issue.affected_scene_id);
          if (switched) requestMode("scene");
        } catch (e) {
          console.warn("[App] scene switch failed:", e);
        }
      } else {
        requestMode("code");
      }
    },
    [
      workspace,
      handleOpenAsset,
      guardDialogOpen,
      deferSceneTarget,
      switchSceneNow,
      requestMode,
    ],
  );

  const handleToggleTileset = useCallback(() => {
    dialogs.setTilesetPanelOpen((prev: boolean) => !prev);
  }, [dialogs]);

  const handleSelectTileset = useCallback(
    (tileset: TilesetMetadata) => {
      dialogs.setSelectedTilesetId(tileset.id);
    },
    [dialogs],
  );

  const handleToggleAutoLayer = useCallback(() => {
    dialogs.setAutoLayerPanelOpen((prev: boolean) => !prev);
  }, [dialogs]);

  const handleToggleRigStudio = useCallback(() => {
    dialogs.setRigStudioOpen((prev: boolean) => !prev);
  }, [dialogs]);

  const handleToggleAtlasStudio = useCallback(() => {
    dialogs.setAtlasStudioOpen((prev: boolean) => !prev);
  }, [dialogs]);

  const handleToggleSpriteStudio = useCallback(() => {
    dialogs.setSpriteStudioOpen((prev: boolean) => !prev);
  }, [dialogs]);

  const handleSubmitAI = useCallback(async () => {
    await ai.submit(scene.dispatch);
  }, [ai, scene]);

  const handleApplyProposal = useCallback(
    async (proposalId: string) => {
      dialogs.setApplyingIds((prev) => new Set([...prev, proposalId]));
      try {
        await ai.applyProposal(proposalId, scene.dispatch);
      } finally {
        dialogs.setApplyingIds((prev) => {
          const next = new Set(prev);
          next.delete(proposalId);
          return next;
        });
      }
    },
    [ai, scene, dialogs],
  );

  // ── Viewport ──────────────────────────────────────────────────────────
  const handleResetViewport = useCallback(() => {
    viewport.reset();
  }, [viewport]);

  const handleFitViewport = useCallback(() => {
    viewport.fitToContent();
  }, [viewport]);

  // ── Dock toggles ──────────────────────────────────────────────────────
  const handleToggleLeftDock = useCallback(() => {
    dock.toggleLeft();
  }, [dock]);

  const handleToggleOutlineDock = useCallback(() => {
    dock.toggleOutline();
  }, [dock]);

  const handleTogglePropertiesDock = useCallback(() => {
    dock.toggleProperties();
  }, [dock]);

  const handleToggleBottomDock = useCallback(() => {
    dock.toggleBottom();
  }, [dock]);

  const handleToggleFullscreen = useCallback(() => {
    fullscreen.toggle();
  }, [fullscreen]);

  return {
    handleDeleteEntity,
    handleDeleteEntities,
    handleCreateEntity,
    handleRename,
    handleReparent,
    handleSetField,
    handleSetFieldOnMultiple,
    handleAddComponent,
    handleRemoveComponent,
    handleAttachLogic,
    handleOpenBoundLogic,
    handleCreateFromRecipe,
    handleInspectRuntimeLogic,
    handleSwitchToLogicMode,
    handleUndo,
    handleRedo,
    handleSave,
    handleSaveConfirm,
    handleSaveCancel,
    handleSaveAs,
    handleSaveShortcut,
    handleSaveWorkspacePresetSubmit,
    handleAbout,
    handleLoad,
    handleNoSavedProjectSave,
    handleNoSavedProjectOpenSample,
    handleNoSavedProjectCancel,
    handleOpenSample,
    handleExportProjectBackup,
    handleProjectBackupFileSelected,
    projectBackupConfirmMessage,
    handleProjectBackupConfirm,
    handleProjectBackupCancel,
    handleTabClick,
    handleNewScene,
    handleDeleteScene,
    handleRenameScene,
    handleSaveAndSwitch,
    handleDiscardAndSwitch,
    handleSaveSceneInPlace,
    handleDiscardSceneInPlace,
    handleCancelSwitch,
    pendingSwitchId: pendingSwitch.id,
    pendingSwitchSource: pendingSwitch.source,
    handleOpenAsset,
    handleAssetCreate,
    handleAssetRename,
    handleAssetDuplicate,
    handleAssetDelete,
    handleBackToScene,
    handleAssetSaveAndLeave,
    handleAssetDiscardAndLeave,
    handleAssetCancelBack,
    assetDirty: assets.dirty,
    handleCodeSaveAndLeave,
    handleCodeSave,
    handleCodeDiscardAndLeave,
    handleCodeCancelBack,
    codeLeaveBusy,
    handleCloseDocumentTab,
    handleAssetCommit,
    handleAssetAddComponent,
    handleAssetRemoveComponent,
    handleAssetAddEntity,
    handleAssetRemoveEntity,
    handleAssetUndo,
    handleAssetRedo,
    handleAssetSave,
    handleOpenLogic,
    handleOpenCode,
    handleOpenWorldWorkspace,
    handleActivateDocumentTab,
    handleJumpToSource,
    handleTogglePlay,
    handleOpenPlayWindow,
    playWindowDialogState,
    handlePlayWindowConfirm,
    handlePlayWindowCancel,
    handlePlayWindowBack,
    handleOpenBuildExport,
    buildExportDialogState,
    handleBuildExportConfirm,
    handleBuildExportCancel,
    handleBuildExportCancelPhase,
    handleBuildExportBack,
    handleBuildExportRetry,
    handleBuildExportLocate,
    handleCanvasDragOver,
    handleCanvasDragLeave,
    handleCanvasDrop,
    handleFloatPanel,
    handleDockFloatingPanel,
    handleMovePanel,
    handleResizeLeft,
    handleResizeRight,
    handleResizeBottom,
    handleResizeStatusBar,
    handleResizeRightSplit,
    handleToggleAI,
    handleContextToggle,
    handleToggleValidationCenter,
    handleValidationCenterNavigate,
    handleToggleTileset,
    handleSelectTileset,
    handleToggleAutoLayer,
    handleToggleRigStudio,
    handleToggleAtlasStudio,
    handleToggleSpriteStudio,
    handleSubmitAI,
    handleApplyProposal,
    handleResetViewport,
    handleFitViewport,
    handleToggleLeftDock,
    handleToggleOutlineDock,
    handleTogglePropertiesDock,
    handleToggleBottomDock,
    handleToggleFullscreen,
  };
}
