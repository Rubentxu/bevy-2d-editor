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
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { PendingIntentGate } from "./code-file-intent";
import { resolveValidationIssueTarget } from "../services/validation-center";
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
import { parseTypedWasmError } from "../services/typed-wasm-error";
import { codeDiscardedMessage, codeSavedMessage } from "./toast-feedback";
import {
  getAssetDocumentJson,
  getSceneAssetDefinition,
  parseInstanceChild,
  upsertOverride,
  type SceneAssetDefinitionView,
} from "../services/scene-assets";
import {
  captureSelectionIntent,
  selectionAfterHistory,
  selectionSetMoved,
  type EntityMutationApplication,
  type EntityMutationAuthorship,
  type EntityMutationIntent,
  type SelectionIntentSnapshot,
} from "./scene-state-controller";
import { getBridgeFn, getEditorGateway } from "../services/EditorGateway";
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
  type PlayWindowDialogState,
  type PlayWindowDirtyChoice,
  type PlayWindowHandoffMode,
} from "../services/play-window-handoff";
import {
  buildBuildExportPackageFromOpfs,
  downloadBuildExportPackage,
  planBuildExportFromOpfs,
  type BuildExportConfirmArgs,
  type BuildExportDialogState,
  type BuildExportMode,
} from "../services/build-export-handoff";
import { BuildExportDialogController } from "./build-export-dialog-controller";
import { DocumentLifecycleController } from "./document-lifecycle-controller";
import { ProjectBackupController } from "./project-backup-controller";
import { PlayWindowController } from "./play-window-controller";
import {
  SceneEntityActionsController,
  focusCreatedEntityRow,
} from "./scene-entity-actions-controller";
import { AssetEntityActionsController } from "./asset-entity-actions-controller";
import { PanelCompositionController } from "./panel-composition-controller";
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
import type { SceneListObservation } from "./useScenes";
import type { NavigationTarget } from "../types/navigation";
import type {
  AssetReturnOrigin,
  DocumentTarget,
  PendingDocumentGuard,
} from "./useEditorWorkspaceController";
import {
  afterSaveIntentFromSceneGuard,
  afterSavePlayWindowIntent,
  documentGuardIntent,
  importBackupIntent,
  openSampleIntent,
  sceneSwitchIntent,
  type AfterSaveIntent,
  type DocumentGuardChannel,
  type DocumentGuardIntent,
  type SceneGuardIntent,
} from "./scene-navigation-intent";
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
 * Imperative scene state interface — only the operations App.tsx needs.
 */
export interface SceneStateApi {
  refresh: () => Promise<void>;
  dispatch: (envelope: object) => Promise<DispatchResult>;
  /**
   * TASK-729: shared entity-mutation lane — the same construction
   * and effect verification the WebMCP adapter consumes. Returns
   * the verified application; handlers present it (toast +
   * selection/focus side effects) and never claim success on
   * anything but a confirmed (or observed no-op) outcome.
   */
  dispatchEntityMutation: (
    intent: EntityMutationIntent,
    authorship: EntityMutationAuthorship,
  ) => Promise<EntityMutationApplication>;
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
    translation?: { x: number; y: number },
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
  // TASK-720: guard channel + deferred target as one slot.
  pendingDocumentGuard: PendingDocumentGuard | null;
  setPendingDocumentGuard: (guard: PendingDocumentGuard | null) => void;
  // TASK-757: asset-authoring return origin (World node or Scene).
  assetOrigin: AssetReturnOrigin | null;
  setAssetOrigin: (origin: AssetReturnOrigin | null) => void;
  // TASK-28: tab list (close fallback + play return), tab removal,
  // and play-return memory.
  documentTabs: EditorMode[];
  removeDocumentTab: (mode: EditorMode) => void;
  documentModeBeforePlay: EditorMode | null;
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
  /**
   * TASK-781: return keyboard focus to the code editor after
   * the leave guard settles by cancel. Optional: compositions
   * without a mounted editor skip the restore.
   */
  focusEditor?: () => void;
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
  /** TASK-776: Sound Studio (Sonido) visibility. */
  setSoundStudioOpen: (open: boolean | ((prev: boolean) => boolean)) => void;
  /** TASK-772: Colisiones Studio visibility. */
  setPhysicsStudioOpen: (open: boolean | ((prev: boolean) => boolean)) => void;
  /** TASK-774: Illumination Studio visibility. */
  setIlluminationStudioOpen: (
    open: boolean | ((prev: boolean) => boolean),
  ) => void;
  /** TASK-777: HUD localization window visibility. */
  setLocalizationStudioOpen: (
    open: boolean | ((prev: boolean) => boolean),
  ) => void;
  /** TASK-778: screen-flow studio visibility. */
  setScreenFlowStudioOpen: (
    open: boolean | ((prev: boolean) => boolean),
  ) => void;
  setIsDragOverCanvas: (over: boolean) => void;
  setActiveAssetLogicalPath: (path: string | null) => void;
  setRenameRequestTick: (updater: (prev: number) => number) => void;
  setCommandPaletteOpen: (open: boolean) => void;
  setCheatSheetOpen: (open: boolean) => void;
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
  /**
   * Parent entity id; absent at the scene root. Used by the
   * shared reparent lane (TASK-729).
   */
  parent?: string | null;
  // TASK-156: `values` is present at runtime (useSceneState types it
  // as `any`); keep it optional here so handleOpenBoundLogic can read
  // the LogicBinding `asset_id` without a cast.
  components: ReadonlyArray<{
    type_id: string;
    values?: Record<string, unknown>;
  }>;
}

// TASK-720 (R26 b13): the scene dirty guard, the naming-modal
// deferral and the document guards below resolve discriminated
// `SceneGuardIntent` / `AfterSaveIntent` / `DocumentGuardIntent`
// values (`./scene-navigation-intent.ts`) through
// `PendingIntentGate` — destination, payload and generation travel
// together. The pre-b13 magic-string slots (`sample:<id>`,
// `import-backup`, `play-window-581`) and their side payload refs
// are gone: one dialog, one resolution semantics, no stale reply
// can navigate.

// TASK-733: `NO_SAVED_PROJECT_*` / `isNoSavedProjectError` /
// `loadErrorMessage` moved verbatim into
// `./document-lifecycle-controller.ts` with the load workflow;
// re-exported here so existing importers keep their seam.
export {
  NO_SAVED_PROJECT_CODE,
  NO_SAVED_PROJECT_ERROR,
  isNoSavedProjectError,
} from "./document-lifecycle-controller";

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
  // ── TASK-782 resource placement + definition ──────────────────────────
  /** Placement entry used by the scene library; explains refusals via the
   * Rust definition read-model and re-throws the original error. */
  handlePlaceInstance: (
    assetId: string,
    translation?: { x: number; y: number },
  ) => Promise<void>;
  /** Last refused placement (status + allowed actions), shown by App. */
  placementBlocked: SceneAssetDefinitionView | null;
  handleDismissPlacementBlocked: () => void;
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
  /**
   * TASK-720: the live scene-guard intent while
   * `UnsavedChangesDialog` is open (destination + payload +
   * generation in one discriminated value), null otherwise.
   */
  pendingSceneGuardIntent: SceneGuardIntent | null;
  /** TASK-720: a scene-guard Save/Discard flight is resolving. */
  sceneGuardBusy: boolean;

  // ── Asset authoring ───────────────────────────────────────────────────
  handleOpenAsset: (assetId: string) => Promise<void>;
  /**
   * TASK-757: open the exact level chosen in the World workspace. The
   * World passes the level's stable identity plus the asset_ref the
   * Rust core resolved for it; opening resolves that logical path
   * against the same catalog asset.open reads, opens the document and
   * remembers the World origin (Volver returns to the same node). A
   * missing reference throws the explained cause and the caller keeps
   * the World workspace mounted.
   */
  handleOpenWorldLevel: (levelId: string, assetRef: string) => Promise<void>;
  /** TASK-757: current asset return origin (World node or null=Scene). */
  assetOrigin: AssetReturnOrigin | null;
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
   * TASK-510/TASK-720: a document-leave (asset or code)
   * save/discard flight is in progress, so the AppShell dialogs
   * can render busy (Save/Discard disabled, Cancel live) — the
   * same single-resolution gate as TASK-492, now shared by both
   * channels.
   */
  documentGuardBusy: boolean;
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
  handleToggleSoundStudio: () => void;
  handleTogglePhysicsStudio: () => void;
  handleToggleIlluminationStudio: () => void;
  handleToggleLocalizationStudio: () => void;
  handleToggleScreenFlowStudio: () => void;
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
export function useSceneHandlers(ctx: SceneHandlersContext): SceneHandlers {
  // TASK-737: `fullscreen` / `viewport` / `ai` / `entities` /
  // `focusedFloatingPanel` are no longer destructured — the panel
  // and entity controllers read them fresh through `latestCtxRef`.
  const {
    scene,
    workspace,
    assets,
    scenes,
    dialogs,
    dock,
    assetEntries,
    addToast,
    code,
    sceneFeature: injectedSceneFeature,
  } = ctx;

  // TASK-733: freshest composition context for the extracted
  // per-workflow controllers. Controller instances are created
  // once (BuildExport pattern); their deps read through this ref
  // so no callback ever acts on a stale render's slices.
  const latestCtxRef = useRef(ctx);
  latestCtxRef.current = ctx;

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

  // TASK-720 (R26 b13): three single-resolution gates own every
  // deferred navigation. Destination, payload and generation are
  // offered atomically; a resolution flight claims its
  // continuation at most once by intent id; Cancel settles
  // synchronously so a late completion navigates nowhere; a
  // newer offer supersedes the previous intent outright. React
  // state below only mirrors gate occupancy for dialog rendering.
  const sceneGuardGateRef = useRef<PendingIntentGate<SceneGuardIntent> | null>(
    null,
  );
  if (sceneGuardGateRef.current === null) {
    sceneGuardGateRef.current = new PendingIntentGate<SceneGuardIntent>();
  }
  const sceneGuardSeqRef = useRef(0);
  const [pendingSceneGuardIntent, setPendingSceneGuardIntent] =
    useState<SceneGuardIntent | null>(null);
  const [sceneGuardBusy, setSceneGuardBusy] = useState(false);
  const syncSceneGuardBusy = useCallback(() => {
    setSceneGuardBusy(sceneGuardGateRef.current?.busy ?? false);
  }, []);
  const offerSceneGuard = useCallback((intent: SceneGuardIntent) => {
    sceneGuardGateRef.current?.open(intent);
    setPendingSceneGuardIntent(intent);
    setSceneGuardBusy(false);
  }, []);
  const clearSceneGuard = useCallback(() => {
    sceneGuardGateRef.current?.cancel();
    setPendingSceneGuardIntent(null);
    setSceneGuardBusy(false);
  }, []);

  // TASK-493 (R11-D) AC3: the guard's Save route for a scene with
  // no id-verified registered identity defers here while the
  // first-save naming modal runs (Cancel there drops the intent
  // and its payload, still editing the unsaved scene). The
  // TASK-523 backup import and the TASK-581 save-first
  // native-window package ride this same slot.
  const afterSaveGateRef = useRef<PendingIntentGate<AfterSaveIntent> | null>(
    null,
  );
  if (afterSaveGateRef.current === null) {
    afterSaveGateRef.current = new PendingIntentGate<AfterSaveIntent>();
  }
  const afterSaveSeqRef = useRef(0);

  // TASK-510/TASK-720: the document guards (asset + code) share
  // one gate — channel, target and generation offered together.
  const documentGuardGateRef =
    useRef<PendingIntentGate<DocumentGuardIntent> | null>(null);
  if (documentGuardGateRef.current === null) {
    documentGuardGateRef.current = new PendingIntentGate<DocumentGuardIntent>();
  }
  const documentGuardSeqRef = useRef(0);
  // TASK-733: mirror for the backup controller's file-selected
  // guard (the composed value is derived below, after the
  // scene/document guard state exists).
  const guardDialogOpenRef = useRef(false);
  const [documentGuardBusy, setDocumentGuardBusy] = useState(false);
  const syncDocumentGuardBusy = useCallback(() => {
    setDocumentGuardBusy(documentGuardGateRef.current?.busy ?? false);
  }, []);
  const offerDocumentGuard = useCallback(
    (channel: DocumentGuardChannel, target: DocumentTarget | null) => {
      const intent = documentGuardIntent(
        ++documentGuardSeqRef.current,
        channel,
        target,
      );
      documentGuardGateRef.current?.open(intent);
      workspace.setPendingDocumentGuard({ channel, target });
      syncDocumentGuardBusy();
    },
    [workspace, syncDocumentGuardBusy],
  );
  const clearDocumentGuard = useCallback(() => {
    documentGuardGateRef.current?.cancel();
    workspace.setPendingDocumentGuard(null);
    syncDocumentGuardBusy();
  }, [workspace, syncDocumentGuardBusy]);
  // Defensive lazy offer (TASK-510 pattern): if a leave handler
  // fires while the gate holds no intent but the workspace guard
  // slot is set, re-offer from that slot so the resolution still
  // claims by id instead of trusting render state.
  const ensureDocumentGuardIntent = useCallback(
    (channel: DocumentGuardChannel): void => {
      const gate = documentGuardGateRef.current;
      if (!gate || gate.intent !== null) return;
      const guard = workspace.pendingDocumentGuard;
      if (guard?.channel === channel) {
        gate.open(
          documentGuardIntent(
            ++documentGuardSeqRef.current,
            channel,
            guard.target,
          ),
        );
      }
    },
    [workspace],
  );

  // TASK-586/TASK-692: Build/Export dialog state machine lives in
  // BuildExportDialogController (mode-aware titles/toasts, flight
  // token owned there); this hook only wires it to React. The
  // `__be586PhaseDelayMs` seam stays here, at the wiring boundary.
  const buildExportControllerRef = useRef<BuildExportDialogController | null>(
    null,
  );
  if (buildExportControllerRef.current === null) {
    buildExportControllerRef.current = new BuildExportDialogController({
      planFromOpfs: planBuildExportFromOpfs,
      buildPackage: buildBuildExportPackageFromOpfs,
      downloadPackage: downloadBuildExportPackage,
      addToast,
      getPhaseDelayMs: () => {
        const seam = (
          globalThis.window as unknown as
            | {
                __be586PhaseDelayMs?: unknown;
              }
            | undefined
        )?.__be586PhaseDelayMs;
        return typeof seam === "number" && seam > 0 ? seam : 0;
      },
    });
  }
  const buildExportController = buildExportControllerRef.current;
  const buildExportDialogState = useSyncExternalStore(
    buildExportController.subscribe,
    buildExportController.getSnapshot,
  );
  const switchSceneNowRef = useRef<(id: string) => Promise<boolean>>(
    async () => false,
  );
  // TASK-737: forward for the entity controller's bound-logic entry
  // (`requestMode` is defined below for the hook's own entries).
  const requestModeRef = useRef<(mode: EditorMode) => boolean>(() => true);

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

  // TASK-733: per-workflow controllers, composed once here and
  // wired to React below (subscribe/getSnapshot where they own
  // dialog state). The root hook keeps only composition: the
  // TASK-720 gates above, the selection-intent/generation refs,
  // and the guarded public entries that delegate here. Save/load/
  // sample/restore → DocumentLifecycleController; backup export/
  // import chain + replacement confirmation →
  // ProjectBackupController; native-window launch dialog →
  // PlayWindowController. Build/Export stays in its TASK-692
  // controller above (not re-extracted).
  const lifecycleControllerRef = useRef<DocumentLifecycleController | null>(
    null,
  );
  if (lifecycleControllerRef.current === null) {
    lifecycleControllerRef.current = new DocumentLifecycleController({
      saveScene: sceneSave,
      refreshScenes: () => latestCtxRef.current.scenes.refresh(),
      refreshScene: () => latestCtxRef.current.scene.refresh(),
      loadProject: () => callBridge("load_project"),
      mountSample,
      sampleLabel: (id) => SAMPLES[id].label,
      addToast: (message, severity) =>
        latestCtxRef.current.addToast(message, severity),
      captureSelectionIntent: intentAtDispatch,
      selectionMovedSince: (before) =>
        selectionSetMoved(before, intentAtDispatch()),
      bumpDocumentGeneration,
      clearSelectionAfterReload: () =>
        latestCtxRef.current.workspace.setSelectedEntityId(null),
      onNoSavedProject: () =>
        latestCtxRef.current.dialogs.setNoSavedProjectOpen(true),
      logSaved: (path) => console.log(`Saved to ${path}`),
      ensureStorageQuota,
      backupPayloadBytes,
      restoreBackupToOpfs,
      rehydrateProjectStore: async () => {
        const rehydrate = getBridgeFn("rehydrate_project_store");
        if (typeof rehydrate === "function") {
          await rehydrate();
        }
      },
      getEditorMode: () => latestCtxRef.current.workspace.editorMode,
      closeAssetDocument: () => latestCtxRef.current.assets.close(),
      clearActiveAssetPath: () =>
        latestCtxRef.current.dialogs.setActiveAssetLogicalPath(null),
      setEditorMode: (mode) =>
        latestCtxRef.current.workspace.setEditorMode(mode),
    });
  }
  const lifecycleController = lifecycleControllerRef.current;
  const saveSceneByName = lifecycleController.saveSceneByName;
  const openSampleNow = lifecycleController.openSampleNow;

  const projectBackupControllerRef = useRef<ProjectBackupController | null>(
    null,
  );
  if (projectBackupControllerRef.current === null) {
    projectBackupControllerRef.current = new ProjectBackupController({
      addToast: (message, severity) =>
        latestCtxRef.current.addToast(message, severity),
      isGuardDialogOpen: () => guardDialogOpenRef.current,
      getScenesSnapshot: () => {
        const snap = latestCtxRef.current.scenes;
        return {
          scenes: snap.scenes,
          currentId: snap.currentId,
          currentDirty: snap.currentDirty,
        };
      },
      getEditorMode: () => latestCtxRef.current.workspace.editorMode,
      isCodeDirty: () => latestCtxRef.current.code.dirty,
      isAssetDirty: () => latestCtxRef.current.assets.dirty,
      getCodeDraft: () => latestCtxRef.current.code.getDraft?.() ?? null,
      nextSceneGuardSeq: () => ++sceneGuardSeqRef.current,
      offerSceneGuard,
      offerDocumentGuard,
      listProjectFiles: listOpfsProjectFiles,
      exportToBrowser: exportProjectBackupToBrowser,
      validateBackup,
      restoreNow: (backup) => lifecycleController.restoreBackupNow(backup),
    });
  }
  const projectBackupController = projectBackupControllerRef.current;
  const projectBackupConfirmMessage = useSyncExternalStore(
    projectBackupController.subscribe,
    projectBackupController.getSnapshot,
  );

  const playWindowControllerRef = useRef<PlayWindowController | null>(null);
  if (playWindowControllerRef.current === null) {
    playWindowControllerRef.current = new PlayWindowController({
      addToast: (message, severity) =>
        latestCtxRef.current.addToast(message, severity),
      isPlayModeActive: () =>
        latestCtxRef.current.workspace.editorMode === "play",
      getSceneSnapshotRaw: () => callBridgeSync("get_scene_snapshot"),
      getCodeDraft: () => latestCtxRef.current.code.getDraft?.() ?? null,
      getScenesSnapshot: () => {
        const snap = latestCtxRef.current.scenes;
        return { scenes: snap.scenes, currentId: snap.currentId };
      },
      buildPackage: buildPlayWindowPackageFromOpfs,
      downloadPackage: downloadPlayWindowPackage,
      saveSceneByName: lifecycleController.saveSceneByName,
      offerAfterSavePlayWindow: (mode) =>
        afterSaveGateRef.current?.open(
          afterSavePlayWindowIntent(++afterSaveSeqRef.current, mode),
        ),
      cancelAfterSavePlayWindow: () => {
        const gate = afterSaveGateRef.current;
        if (gate?.intent?.kind === "play-window") gate.cancel();
      },
      openSaveModal: () => latestCtxRef.current.dialogs.setSaveModalOpen(true),
    });
  }
  const playWindowController = playWindowControllerRef.current;
  const playWindowDialogState = useSyncExternalStore(
    playWindowController.subscribe,
    playWindowController.getSnapshot,
  );

  // TASK-737: entity actions and user-panel composition, composed
  // once here like the TASK-733 controllers above. Scene-entity
  // presentation + selection/focus writes →
  // SceneEntityActionsController (shared TASK-729 lane stays in
  // scene-state-controller); asset-document commands →
  // AssetEntityActionsController; floats/resize/toggles/canvas →
  // PanelCompositionController. Navigation, document guards and
  // history reconciliation stay in this hook. Build/Export stays
  // in its TASK-692 controller above (not re-extracted).
  const sceneEntityControllerRef = useRef<SceneEntityActionsController | null>(
    null,
  );
  if (sceneEntityControllerRef.current === null) {
    sceneEntityControllerRef.current = new SceneEntityActionsController({
      dispatchEntityMutation: (intent, authorship) =>
        latestCtxRef.current.scene.dispatchEntityMutation(intent, authorship),
      getEntities: () => latestCtxRef.current.entities,
      addToast: (message, severity) =>
        latestCtxRef.current.addToast(message, severity),
      refreshScene: () => latestCtxRef.current.scene.refresh(),
      parseInstanceChild,
      upsertInstanceOverride: upsertOverride,
      captureIntent: intentAtDispatch,
      currentIntent: intentAtDispatch,
      clearSelection: () => latestCtxRef.current.workspace.clearSelection(),
      setSelectedIds: (ids) =>
        latestCtxRef.current.workspace.setSelectedIds(ids),
      setSelectedEntityId: (id) =>
        latestCtxRef.current.workspace.setSelectedEntityId(id),
      focusCreated: focusCreatedEntityRow,
      makeEntityId: () =>
        `ent_${Date.now()}_${Math.floor(Math.random() * 1e6).toString(36)}`,
      now: Date.now,
      openLogicGraphAsset,
      markPendingBoundLogicOpen,
      enterLogicMode: () => requestModeRef.current("logic"),
    });
  }
  const sceneEntityController = sceneEntityControllerRef.current;

  const assetEntityControllerRef = useRef<AssetEntityActionsController | null>(
    null,
  );
  if (assetEntityControllerRef.current === null) {
    assetEntityControllerRef.current = new AssetEntityActionsController({
      dispatchAsset: (command) => latestCtxRef.current.assets.dispatch(command),
      undoAsset: () => latestCtxRef.current.assets.undo(),
      redoAsset: () => latestCtxRef.current.assets.redo(),
      saveAsset: () => latestCtxRef.current.assets.save(),
      getAssetDocumentJson,
      addToast: (message, severity) =>
        latestCtxRef.current.addToast(message, severity),
      makeEntityId: () =>
        `ent_${Date.now()}_${Math.floor(Math.random() * 1e6).toString(36)}`,
    });
  }
  const assetEntityController = assetEntityControllerRef.current;

  // TASK-782: placement refusal explanation. Every placement surface (the
  // library's keyboard Place button and the canvas drop) funnels through
  // `placeInstanceExplained`; on failure the Rust definition read-model
  // says why and which actions are allowed. The throw is re-raised so the
  // caller keeps its own error path (toast) and the scene is untouched.
  const [placementBlocked, setPlacementBlocked] =
    useState<SceneAssetDefinitionView | null>(null);
  const placeInstanceExplained = useCallback(
    async (assetId: string, translation?: { x: number; y: number }) => {
      try {
        await latestCtxRef.current.assets.placeInstance(assetId, translation);
      } catch (e) {
        try {
          const view = await getSceneAssetDefinition(assetId);
          if (view.status !== "available") setPlacementBlocked(view);
        } catch {
          // Read-model unavailable: keep the caller's own error path.
        }
        throw e;
      }
    },
    [],
  );
  const dismissPlacementBlocked = useCallback(() => {
    setPlacementBlocked(null);
  }, []);

  const panelControllerRef = useRef<PanelCompositionController | null>(null);
  if (panelControllerRef.current === null) {
    panelControllerRef.current = new PanelCompositionController({
      getDockPrefs: () => latestCtxRef.current.dock.prefs,
      removeFloat: (panelId) => latestCtxRef.current.dock.removeFloat(panelId),
      setFloatRect: (panelId, rect) =>
        latestCtxRef.current.dock.setFloatRect(panelId, rect),
      movePanelTo: (panelId, target) =>
        latestCtxRef.current.dock.movePanel(panelId, target),
      setFocusedFloatingPanel: (id) =>
        latestCtxRef.current.dialogs.setFocusedFloatingPanel(id),
      getFocusedFloatingPanel: () => latestCtxRef.current.focusedFloatingPanel,
      getWindowSize: () =>
        typeof window === "undefined"
          ? null
          : { width: window.innerWidth, height: window.innerHeight },
      now: Date.now,
      setLeftWidth: (w) => latestCtxRef.current.dock.setLeftWidth(w),
      setRightWidth: (w) => latestCtxRef.current.dock.setRightWidth(w),
      setBottomHeight: (h) => latestCtxRef.current.dock.setBottomHeight(h),
      setStatusBarHeight: (h) =>
        latestCtxRef.current.dock.setStatusBarHeight(h),
      setRightTopHeight: (h) => latestCtxRef.current.dock.setRightTopHeight(h),
      toggleLeft: () => latestCtxRef.current.dock.toggleLeft(),
      toggleOutline: () => latestCtxRef.current.dock.toggleOutline(),
      toggleProperties: () => latestCtxRef.current.dock.toggleProperties(),
      toggleBottom: () => latestCtxRef.current.dock.toggleBottom(),
      toggleFullscreen: () => latestCtxRef.current.fullscreen.toggle(),
      setAiPanelOpen: (updater) =>
        latestCtxRef.current.dialogs.setAiPanelOpen(updater),
      setValidationCenterOpen: (updater) =>
        latestCtxRef.current.dialogs.setValidationCenterOpen(updater),
      setTilesetPanelOpen: (updater) =>
        latestCtxRef.current.dialogs.setTilesetPanelOpen(updater),
      setSelectedTilesetId: (id) =>
        latestCtxRef.current.dialogs.setSelectedTilesetId(id),
      setAutoLayerPanelOpen: (updater) =>
        latestCtxRef.current.dialogs.setAutoLayerPanelOpen(updater),
      setRigStudioOpen: (updater) =>
        latestCtxRef.current.dialogs.setRigStudioOpen(updater),
      setAtlasStudioOpen: (updater) =>
        latestCtxRef.current.dialogs.setAtlasStudioOpen(updater),
      setSpriteStudioOpen: (updater) =>
        latestCtxRef.current.dialogs.setSpriteStudioOpen(updater),
      setSoundStudioOpen: (updater) =>
        latestCtxRef.current.dialogs.setSoundStudioOpen(updater),
      setPhysicsStudioOpen: (updater) =>
        latestCtxRef.current.dialogs.setPhysicsStudioOpen(updater),
      setIlluminationStudioOpen: (updater) =>
        latestCtxRef.current.dialogs.setIlluminationStudioOpen(updater),
      setLocalizationStudioOpen: (updater) =>
        latestCtxRef.current.dialogs.setLocalizationStudioOpen(updater),
      setScreenFlowStudioOpen: (updater) =>
        latestCtxRef.current.dialogs.setScreenFlowStudioOpen(updater),
      setEnabledSources: (updater) =>
        latestCtxRef.current.dialogs.setEnabledSources(updater),
      setApplyingIds: (updater) =>
        latestCtxRef.current.dialogs.setApplyingIds(updater),
      setIsDragOverCanvas: (over) =>
        latestCtxRef.current.dialogs.setIsDragOverCanvas(over),
      submitAI: (dispatch) => latestCtxRef.current.ai.submit(dispatch),
      applyProposal: (proposalId, dispatch) =>
        latestCtxRef.current.ai.applyProposal(proposalId, dispatch),
      getSceneDispatch: () => latestCtxRef.current.scene.dispatch,
      resetViewport: () => latestCtxRef.current.viewport.reset(),
      fitViewport: () => latestCtxRef.current.viewport.fitToContent(),
      placeInstance: (assetId, translation) =>
        placeInstanceExplained(assetId, translation),
      getCanvasViewport: () => latestCtxRef.current.viewport,
      addToast: (message, severity) =>
        latestCtxRef.current.addToast(message, severity),
    });
  }
  const panelController = panelControllerRef.current;

  // ── TASK-28: the single guarded document-switch entry point ──────────
  // Every production path that changes the active document funnels
  // through `requestMode` (tab click, Ctrl+1..4, menus, command
  // palette, jump-to-source, logic actions, validation navigation,
  // and the `__setEditorMode` bridge via the controller's external
  // request registration). It returns true only when the switch
  // happened immediately; false means a dirty guard dialog is now
  // open with the intended target deferred in
  // `workspace.pendingDocumentGuard`.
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
    pendingSceneGuardIntent !== null || workspace.pendingDocumentGuard !== null;
  guardDialogOpenRef.current = guardDialogOpen;

  const requestMode = useCallback(
    (mode: EditorMode): boolean => {
      if (mode === workspace.editorMode) return true;
      if (guardDialogOpen) return false;
      if (workspace.editorMode === "code" && code.dirty) {
        offerDocumentGuard("code", { type: "mode", mode });
        return false;
      }
      if (
        workspace.editorMode === "asset-authoring" &&
        assets.dirty &&
        DOCUMENT_TARGET_MODES.has(mode)
      ) {
        offerDocumentGuard("asset", { type: "mode", mode });
        return false;
      }
      // TASK-757: any mode switch away from asset-authoring other
      // than Volver drops the recorded World return origin; ordinary
      // Scene returns keep the historical Back-to-Scene behaviour.
      if (
        workspace.editorMode === "asset-authoring" &&
        mode !== "asset-authoring"
      ) {
        workspace.setAssetOrigin(null);
      }
      workspace.setEditorMode(mode);
      return true;
    },
    [workspace, assets, code, guardDialogOpen, offerDocumentGuard],
  );
  requestModeRef.current = requestMode;

  // Defer a scene-document target (tab switch / create) behind the
  // active dirty guard. Returns true when deferred. Scene-tab
  // activation is a document switch: landing means scene mode on
  // the intended scene, so it must not silently bypass a dirty
  // asset/code document.
  const deferSceneTarget = useCallback(
    (target: DocumentTarget): boolean => {
      if (guardDialogOpen) return true;
      if (workspace.editorMode === "asset-authoring" && assets.dirty) {
        offerDocumentGuard("asset", target);
        return true;
      }
      if (workspace.editorMode === "code" && code.dirty) {
        offerDocumentGuard("code", target);
        return true;
      }
      return false;
    },
    [guardDialogOpen, workspace, assets, code, offerDocumentGuard],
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

  const handleSaveConfirm = useCallback(
    async (name: string) => {
      dialogs.setSaveModalOpen(false);
      // TASK-720: with a deferred intent offered, claim its
      // flight once — a double confirm neither saves nor
      // continues twice. A plain save (no intent offered) keeps
      // its existing single-save shape.
      const afterSaveGate = afterSaveGateRef.current;
      let claimed: AfterSaveIntent | null = null;
      if (afterSaveGate?.intent) {
        claimed = afterSaveGate.beginSave();
        if (!claimed) return;
      }
      const saved = await saveSceneByName(name);
      if (!claimed || !afterSaveGate) return;
      if (!saved) {
        // TASK-493 AC3: a failed naming save drops the deferred
        // intent with its payload (saveSceneByName already
        // surfaced the cause); nothing navigates.
        afterSaveGate.cancel();
        return;
      }
      const intent = afterSaveGate.claimSaveContinuation(claimed.intentId);
      if (!intent) return;
      switch (intent.kind) {
        // TASK-538: a deferred Open Sample intent (provisional /
        // name-anchored current scene routed through this naming
        // modal) opens the sample instead of switching scenes;
        // openSampleNow surfaces failures by toast.
        case "open-sample":
          await openSampleNow(intent.sampleId);
          return;
        // TASK-523: deferred validated-backup import — the save
        // just confirmed, so continue through any remaining
        // guards (code/asset) to the replacement
        // confirmation/restore (TASK-733: backup controller).
        case "import-backup":
          void projectBackupController.continueAfterGuards({
            backup: intent.backup,
            skipSceneCheck: true,
          });
          return;
        // TASK-581: the naming-modal save just confirmed — build
        // the native-window package from the saved revision (the
        // dialog reopens in its done state with the command).
        case "play-window":
          await playWindowController.buildAfterSave(intent.mode);
          return;
        case "scene-switch":
          try {
            await sceneSwitchCommit(intent.sceneId);
          } catch (e) {
            addToast(`Save succeeded but switching failed: ${e}`, "error");
            return;
          }
          await scene.refresh();
          await scenes.refresh();
          return;
      }
    },
    [
      dialogs,
      saveSceneByName,
      scene,
      scenes,
      addToast,
      openSampleNow,
      projectBackupController,
      playWindowController,
    ],
  );

  // TASK-493 AC3: naming-modal Cancel. Drops any deferred
  // save-and-switch intent and closes the modal; the document, its
  // tab and its dirty state are preserved exactly as edited (the
  // user may re-trigger the switch from the tab).
  const handleSaveCancel = useCallback(() => {
    // TASK-720: cancelling the naming modal drops the deferred
    // intent with its payload in the same settle — a backup
    // import's bytes can never restore behind a later, unrelated
    // save, and a deferred native-window package dies with its
    // mode (the draft stays exactly as edited; reopen to retry).
    const gate = afterSaveGateRef.current;
    if (gate?.intent?.kind === "play-window") {
      playWindowController.invalidateFlight();
    }
    gate?.cancel();
    dialogs.setSaveModalOpen(false);
  }, [dialogs, playWindowController]);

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

  // TASK-538: public Open Sample entry. With a dirty scene document
  // the mount + load_project in openSampleNow would silently
  // replace the edited document (UX audit shots 51-52), so the
  // intent defers behind the SAME UnsavedChangesDialog gate as
  // scene-tab switches (one discriminated scene-guard intent): Save
  // persists then opens, Discard opens without saving, Cancel
  // keeps the document, its dirty state and focus untouched. A
  // clean document opens directly. While any guard dialog is
  // already open the request is dropped, like handleTabClick.
  const handleOpenSample = useCallback(
    async (id: SampleId) => {
      if (guardDialogOpen) return;
      if (scenes.currentDirty) {
        const current = scenes.scenes.find((s) => s.id === scenes.currentId);
        offerSceneGuard(
          openSampleIntent(
            ++sceneGuardSeqRef.current,
            id,
            current?.name ?? scenes.currentId ?? "Current scene",
          ),
        );
        return;
      }
      await openSampleNow(id);
    },
    [guardDialogOpen, scenes, openSampleNow, offerSceneGuard],
  );

  // ── TASK-586/TASK-692: Build Game / Export Game ─────────────────
  // Dialog control (state machine, flight token, mode-aware
  // titles/toasts, prepare/download/retry) lives in
  // BuildExportDialogController; only the play-mode open guard
  // stays here because it reads workspace state. Locate below is
  // scene navigation and stays in this hook (it closes the dialog
  // through the controller's cancel()).
  const handleOpenBuildExport = useCallback(
    (mode: BuildExportMode) => {
      if (workspace.editorMode === "play") {
        addToast(
          "Stop the integrated preview first — the build package is prepared from the editing document, not the running preview.",
          "warning",
        );
        return;
      }
      buildExportController.open(mode);
    },
    [workspace.editorMode, addToast, buildExportController],
  );

  const handleBuildExportLocate = useCallback(
    (originPath: string) => {
      // TASK-692: closing the dialog is the controller's cancel();
      // the navigation below is unchanged and stays in this hook.
      buildExportController.cancel();
      const base = originPath.split("/").pop() ?? originPath;
      const stem = base.endsWith(".scene.json")
        ? base.slice(0, -".scene.json".length)
        : base;
      const hit = scenes.scenes.find((s) => s.name === stem || s.id === stem);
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
    [scenes.scenes, addToast, buildExportController],
  );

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

  // TASK-737: entity field rename / set-field / add-remove
  // component live in SceneEntityActionsController (wired above);
  // the bag below delegates to it.

  // ── Logic graph / recipe workflows ─────────────────────────────────────
  // TASK-28: routed through `requestMode` so a dirty asset/code
  // document blocks the switch instead of being bypassed.
  const handleAttachLogic = useCallback(
    async (_instanceId: string) => {
      requestMode("logic");
    },
    [requestMode],
  );

  // TASK-737: bound-logic resolution (TASK-156) lives in
  // SceneEntityActionsController.openBoundLogic; the guarded mode
  // switch it lands on stays in this hook.

  const handleCreateFromRecipe = useCallback(() => {
    requestMode("logic");
  }, [requestMode]);

  const handleInspectRuntimeLogic = useCallback(() => {
    requestMode("logic");
  }, [requestMode]);

  const handleSwitchToLogicMode = useCallback(() => {
    requestMode("logic");
  }, [requestMode]);

  // TASK-737: entity create/delete (TASK-472/496 verified
  // selection semantics) live in SceneEntityActionsController.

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
        offerSceneGuard(
          sceneSwitchIntent(
            ++sceneGuardSeqRef.current,
            id,
            current?.name ?? scenes.currentId ?? "Current scene",
          ),
        );
        await scene.refresh();
        return false;
      }
      const result = await sceneSwitch(id);
      if (result.dirtyPromptRequired) {
        offerSceneGuard(
          sceneSwitchIntent(
            ++sceneGuardSeqRef.current,
            id,
            result.sourceName ?? "Current scene",
          ),
        );
        await scene.refresh();
        return false;
      }
      await scene.refresh();
      return true;
    },
    [scene, scenes, offerSceneGuard],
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
      if (deferSceneTarget({ type: "scene-create", name, copyContent })) return;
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
    // TASK-720: claim the guard flight once per intent — a
    // double-click cannot save or navigate twice; Cancel during
    // the flight (gate settle) makes the claim below fail, so a
    // late save completion navigates nowhere.
    const gate = sceneGuardGateRef.current;
    if (!gate) return;
    const claimed = gate.beginSave();
    if (!claimed) return;
    syncSceneGuardBusy();
    const currentScene = scenes.scenes.find((s) => s.id === scenes.currentId);
    // TASK-138 (D137-B): save under the scene's own name (registry
    // entry name, falling back to its id) — never a stale doc name.
    // The backend stamps this name into the doc + registry entry.
    const saveName = currentScene?.name ?? scenes.currentId;
    // TASK-488: a provisional current scene has no persisted
    // destination for the raw save_scene path — its first save must
    // run the full reconcile (persist + register + reopen) and only
    // continue the switch when that succeeded (TASK-38 AC3: a failed
    // save must not switch away as if it had succeeded).
    // TASK-493 (R11-D) AC3: guardar-al-cambiar shares Ctrl+S's
    // first-name policy — provisional AND name-anchored currents
    // (neither id-verified) open the naming modal instead of saving
    // silently under the working title; the intent is transferred
    // whole (destination + payload) into handleSaveConfirm's gate
    // (Cancel there drops it). The guard dialog closes as the
    // modal opens; Cancel simply returns to editing the unsaved
    // scene.
    if (currentScene?.provisional || currentScene?.nameAnchored) {
      afterSaveGateRef.current?.open(
        afterSaveIntentFromSceneGuard(++afterSaveSeqRef.current, claimed),
      );
      clearSceneGuard();
      dialogs.setSaveModalOpen(true);
      return;
    } else if (saveName) {
      // TASK-504 (R12-A): the guard-save shares the receipt path —
      // no divergent raw `save_scene` confirmation. A refused save
      // (failure, or draft advanced during the write) surfaces its
      // typed cause via saveSceneByName and must not switch away
      // from the unsaved scene as if it had succeeded (TASK-38 AC3):
      // re-arm the same intent behind the still-open dialog.
      const saved = await saveSceneByName(saveName);
      if (!saved) {
        gate.failSave(claimed.intentId);
        syncSceneGuardBusy();
        return;
      }
    }
    const intent = gate.claimSaveContinuation(claimed.intentId);
    syncSceneGuardBusy();
    if (!intent) return;
    setPendingSceneGuardIntent(null);
    switch (intent.kind) {
      // TASK-538: Open Sample intent — the save just confirmed,
      // so open the example instead of switching scenes (the
      // provisional/name-anchored route returns above into the
      // naming modal; its confirm continues in
      // handleSaveConfirm).
      case "open-sample":
        await openSampleNow(intent.sampleId);
        return;
      // TASK-523: deferred validated-backup import — save
      // confirmed, continue through remaining guards to
      // confirmation/restore.
      case "import-backup":
        await projectBackupController.continueAfterGuards({
          backup: intent.backup,
          skipSceneCheck: true,
        });
        return;
      case "scene-switch":
        await sceneSwitchCommit(intent.sceneId);
        await scene.refresh();
        await scenes.refresh();
        return;
    }
  }, [
    scenes,
    scene,
    dialogs,
    addToast,
    saveSceneByName,
    openSampleNow,
    projectBackupController,
    syncSceneGuardBusy,
    clearSceneGuard,
  ]);

  const handleDiscardAndSwitch = useCallback(async () => {
    // TASK-720: discard shares the guard's single flight slot
    // with save — a second click during the flight is refused,
    // and Cancel during it blocks the continuation claim.
    const gate = sceneGuardGateRef.current;
    if (!gate) return;
    const claimed = gate.beginSave();
    if (!claimed) return;
    syncSceneGuardBusy();
    const failDiscard = (e: unknown) => {
      gate.failSave(claimed.intentId);
      syncSceneGuardBusy();
      addToast(`Discard failed: ${e}`, "error");
    };
    if (claimed.kind === "scene-switch") {
      try {
        // TASK-138 (D137-A): real Discard — the backend reverts
        // the current scene to its saved baseline before
        // switching. The old path (plain scene_switch_commit)
        // stored the dirty focus back into the registry, so
        // edits survived the "discard".
        await sceneDiscardAndSwitch(claimed.sceneId);
      } catch (e) {
        failDiscard(e);
        return;
      }
      // The revert+switch already landed in the backend; the
      // refreshes below only observe it. The claim still gates
      // clearing the dialog: a Cancel during the flight settled
      // the gate, so no new navigation decision is taken here.
      const intent = gate.claimSaveContinuation(claimed.intentId);
      syncSceneGuardBusy();
      if (intent) setPendingSceneGuardIntent(null);
      await scene.refresh();
      await scenes.refresh();
      return;
    }
    // TASK-538/TASK-523: Open Sample and backup-import intents —
    // Discard reverts a registered current scene to its saved
    // baseline first (a provisional document has no baseline to
    // revert to; the continuation simply replaces it). A failed
    // discard re-arms the same intent behind the still-open
    // dialog, like the switch path.
    const current = scenes.scenes.find((s) => s.id === scenes.currentId);
    if (scenes.currentId && !current?.provisional) {
      try {
        await sceneDiscardChanges(scenes.currentId);
      } catch (e) {
        failDiscard(e);
        return;
      }
    }
    const intent = gate.claimSaveContinuation(claimed.intentId);
    syncSceneGuardBusy();
    if (!intent) return;
    setPendingSceneGuardIntent(null);
    switch (intent.kind) {
      case "open-sample":
        await openSampleNow(intent.sampleId);
        return;
      case "import-backup":
        await projectBackupController.continueAfterGuards({
          backup: intent.backup,
          skipSceneCheck: true,
        });
        return;
      case "scene-switch":
        // Unreachable: the claimed intent above already took the
        // scene-switch branch (the claim returns that same intent).
        return;
    }
  }, [
    scenes,
    scene,
    addToast,
    openSampleNow,
    projectBackupController,
    syncSceneGuardBusy,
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
    // TASK-720: settling the gate drops the intent with any
    // payload (a deferred backup import's bytes die here —
    // nothing was written, nothing is queued) and blocks every
    // continuation claim from a flight still in progress.
    clearSceneGuard();
  }, [clearSceneGuard]);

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
        // TASK-757: a direct asset open is a Scene-origin visit;
        // only opening a level from World sets the World origin.
        workspace.setAssetOrigin(null);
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
        offerDocumentGuard("asset", { type: "asset", assetId });
        return;
      }
      // Leaving a dirty code document to open an asset defers
      // behind the code guard (continuation opens the asset).
      if (workspace.editorMode === "code" && code.dirty) {
        offerDocumentGuard("code", { type: "asset", assetId });
        return;
      }
      await assets.open(assetId);
      dialogs.setActiveAssetLogicalPath(entry.logical_path);
      // TASK-757: direct asset opens return to Scene unless a World
      // origin is explicitly attached (handleOpenWorldLevel).
      workspace.setAssetOrigin(null);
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
      offerDocumentGuard,
    ],
  );

  /**
   * TASK-757: open the exact level chosen in the World workspace.
   *
   * The World already resolved the clicked square's stable level_id
   * through the Rust core (open_level_from_world_wasm) and hands us
   * the level's asset_ref (logical path). We resolve that logical path
   * against the catalog the GUI reads — the same document identity
   * asset.open resolves by logical_path — then open the asset through
   * the existing Rust open_scene_asset boundary (which verifies the
   * body's asset_id matches the catalog entry and exposes its version).
   *
   * Failure semantics (AC2): a missing catalog entry or an unreadable
   * document throws an explained cause naming both the level and its
   * asset reference, before any mode switch, so the World workspace
   * stays mounted with its error banner instead of bouncing to Scene.
   * The World origin is recorded only after the document opened, so a
   * dirty guard cancelled by the user keeps the previous origin intact.
   */
  const handleOpenWorldLevel = useCallback(
    async (levelId: string, assetRef: string) => {
      if (guardDialogOpen) return;
      const catalogResult = await getEditorGateway().getSceneAssetCatalog();
      if (!catalogResult.ok) {
        throw new Error(
          `Cannot resolve asset reference "${assetRef}" for level "${levelId}": ${catalogResult.error}`,
        );
      }
      const entry = catalogResult.value.entries.find(
        (e) => e.logical_path === assetRef,
      );
      if (!entry) {
        throw new Error(
          `Level "${levelId}" references missing asset "${assetRef}" — no catalog entry in the project.`,
        );
      }
      const origin: AssetReturnOrigin = { mode: "world", levelId };
      if (assets.dirty && entry.asset_id !== assets.activeAssetId) {
        offerDocumentGuard("asset", {
          type: "asset",
          assetId: entry.asset_id,
          origin,
        });
        return;
      }
      if (workspace.editorMode === "code" && code.dirty) {
        offerDocumentGuard("code", {
          type: "asset",
          assetId: entry.asset_id,
          origin,
        });
        return;
      }
      if (entry.asset_id !== assets.activeAssetId) {
        try {
          await assets.open(entry.asset_id);
        } catch (e) {
          throw new Error(
            `Level "${levelId}" references asset "${assetRef}" that could not be opened: ${
              e instanceof Error ? e.message : String(e)
            }`,
          );
        }
      }
      dialogs.setActiveAssetLogicalPath(entry.logical_path);
      workspace.setAssetOrigin(origin);
      requestMode("asset-authoring");
    },
    [
      guardDialogOpen,
      assets,
      workspace,
      dialogs,
      code,
      offerDocumentGuard,
      requestMode,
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

  // TASK-757: Volver honours the recorded origin (World node) and
  // falls back to Scene for every ordinary asset open. A dirty guard
  // cancelled by the user leaves the origin untouched so a later
  // Volver still returns to the same World node.
  const leaveAssetToOrigin = useCallback(
    (origin: AssetReturnOrigin | null) => {
      workspace.setAssetOrigin(null);
      workspace.setEditorMode(origin?.mode === "world" ? "world" : "scene");
    },
    [workspace],
  );

  const handleBackToScene = useCallback(() => {
    if (assets.dirty) {
      offerDocumentGuard("asset", null);
    } else {
      assets.close();
      dialogs.setActiveAssetLogicalPath(null);
      leaveAssetToOrigin(workspace.assetOrigin);
    }
  }, [assets, dialogs, workspace, offerDocumentGuard, leaveAssetToOrigin]);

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
          workspace.setAssetOrigin(null);
          workspace.setEditorMode("scene");
          return;
        }
        // TASK-757: apply the target's origin now that the deferred
        // open actually lands; undefined = ordinary asset open.
        workspace.setAssetOrigin(target.origin ?? null);
        if (
          from === "code" &&
          assets.dirty &&
          target.assetId !== assets.activeAssetId
        ) {
          // Never open over a dirty slot silently: re-defer behind
          // the asset guard with the same intended target.
          offerDocumentGuard("asset", target);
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
          if (
            target.mode === "asset-authoring" &&
            workspace.assetOrigin?.mode === "world"
          ) {
            leaveAssetToOrigin(workspace.assetOrigin);
            return;
          }
          workspace.setEditorMode(fallbackAfterClose(target.mode));
        }
        return;
      }
      if (target?.type === "import-backup") {
        // TASK-523: the code/asset guard just resolved this import;
        // continue through any guard not yet visited (scene check
        // skipped only when the chain already resolved it — the
        // controller continuation carries the skip for `from`).
        void projectBackupController.continueAfterGuards({
          backup: target.backup,
          ...(from === "code"
            ? { skipCodeCheck: true }
            : { skipAssetCheck: true }),
        });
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
      // No deferred target: Volver honours the asset origin (World
      // node) and otherwise keeps the historical Back to Scene.
      leaveAssetToOrigin(workspace.assetOrigin);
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
      offerDocumentGuard,
      leaveAssetToOrigin,
    ],
  );

  // TASK-510/TASK-720: both document-leave dialogs resolve
  // through the one shared PendingIntentGate (declared with the
  // other gates above) — no parallel latch per channel. The
  // intent (channel + target + generation) is offered when the
  // guard opens; every continuation is claimed by intent id,
  // never trusted from the render closure captured before an
  // `await`. Cancel/Escape settle the gate synchronously, so a
  // save (or discard) completing afterwards claims no navigation;
  // a second Save/Discard during the flight cannot begin; a
  // failed flight re-arms the same intention (dialog, draft and
  // destination preserved) for retry. Save and discard share the
  // gate's single resolution flight slot, so cancelling during a
  // discard flight blocks its continuation too. React state only
  // mirrors `gate.busy` for the dialogs' busy rendering.
  const continueAfterGuardLeave = useCallback(
    (intent: DocumentGuardIntent) => {
      workspace.setPendingDocumentGuard(null);
      continueToTarget(intent.target, intent.channel);
    },
    [workspace, continueToTarget],
  );

  const handleAssetSaveAndLeave = useCallback(async () => {
    const gate = documentGuardGateRef.current;
    if (!gate) return;
    ensureDocumentGuardIntent("asset");
    const claimed = gate.beginSave();
    if (!claimed || claimed.channel !== "asset") {
      if (claimed) gate.failSave(claimed.intentId);
      return;
    }
    syncDocumentGuardBusy();
    try {
      await assets.save();
    } catch (e) {
      // TASK-28: a failed save must not continue to the target as
      // if it succeeded — stay on the dirty document, dialog
      // open, same intent re-armed for retry.
      gate.failSave(claimed.intentId);
      syncDocumentGuardBusy();
      addToast(`Save failed: ${e}`, "error");
      return;
    }
    const intent = gate.claimSaveContinuation(claimed.intentId);
    syncDocumentGuardBusy();
    // Cancelled (or superseded) during the flight: the write
    // landed, but no leave/navigation follows it.
    if (!intent) return;
    assets.close();
    dialogs.setActiveAssetLogicalPath(null);
    continueAfterGuardLeave(intent);
  }, [
    assets,
    dialogs,
    addToast,
    ensureDocumentGuardIntent,
    syncDocumentGuardBusy,
    continueAfterGuardLeave,
  ]);

  const handleAssetDiscardAndLeave = useCallback(() => {
    const gate = documentGuardGateRef.current;
    if (!gate) return;
    ensureDocumentGuardIntent("asset");
    // Pending-only claim: while a save flight owns the slot the
    // discard is refused and Cancel remains the way out.
    const claimed = gate.claimDiscard();
    if (!claimed || claimed.channel !== "asset") return;
    syncDocumentGuardBusy();
    assets.close();
    dialogs.setActiveAssetLogicalPath(null);
    continueAfterGuardLeave(claimed);
  }, [
    assets,
    dialogs,
    ensureDocumentGuardIntent,
    syncDocumentGuardBusy,
    continueAfterGuardLeave,
  ]);

  const handleAssetCancelBack = useCallback(() => {
    const target =
      documentGuardGateRef.current?.intent?.target ??
      workspace.pendingDocumentGuard?.target ??
      null;
    // TASK-720: settling the gate drops the intent with any
    // payload (a deferred import's bytes die here, TASK-523) and
    // blocks continuations from flights still in progress.
    clearDocumentGuard();
    // A cancelled jump-to-source aimed at code must not leave a
    // stale navigation target for the next time code opens.
    if (target?.type === "mode" && target.mode === "code") {
      workspace.setPendingNavigation(null);
    }
  }, [workspace, clearDocumentGuard]);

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
  // TASK-510/TASK-720: resolution is claimed through the shared
  // document gate; the continuation runs only for the intent id
  // captured at begin.
  const handleCodeSaveAndLeave = useCallback(async () => {
    const gate = documentGuardGateRef.current;
    if (!gate) return;
    ensureDocumentGuardIntent("code");
    const claimed = gate.beginSave();
    if (!claimed || claimed.channel !== "code") {
      if (claimed) gate.failSave(claimed.intentId);
      return;
    }
    syncDocumentGuardBusy();
    try {
      await code.save();
    } catch (e) {
      // Re-arm the same intention: dialog, draft and destination
      // stay untouched so the user can retry or cancel (TASK-469).
      gate.failSave(claimed.intentId);
      syncDocumentGuardBusy();
      addToast(`Save failed: ${e}`, "error");
      return;
    }
    const intent = gate.claimSaveContinuation(claimed.intentId);
    syncDocumentGuardBusy();
    if (!intent) return;
    // TASK-550: the save confirmed — say so briefly, naming the
    // file, instead of the audit's silent leave. The toast lives
    // at the root, so it survives the mode switch it precedes.
    addToast(codeSavedMessage(code.fileName ?? null), "success");
    continueAfterGuardLeave(intent);
  }, [
    code,
    addToast,
    ensureDocumentGuardIntent,
    syncDocumentGuardBusy,
    continueAfterGuardLeave,
  ]);

  const handleCodeDiscardAndLeave = useCallback(async () => {
    const gate = documentGuardGateRef.current;
    if (!gate) return;
    ensureDocumentGuardIntent("code");
    // Same single flight slot as save: a cancel during the
    // discard reload settles the gate and blocks the continuation.
    const claimed = gate.beginSave();
    if (!claimed || claimed.channel !== "code") {
      if (claimed) gate.failSave(claimed.intentId);
      return;
    }
    syncDocumentGuardBusy();
    try {
      await code.discard();
    } catch (e) {
      gate.failSave(claimed.intentId);
      syncDocumentGuardBusy();
      addToast(`Discard failed: ${e}`, "error");
      return;
    }
    const intent = gate.claimSaveContinuation(claimed.intentId);
    syncDocumentGuardBusy();
    if (!intent) return;
    // TASK-550: the discard confirmed — brief named confirmation
    // instead of the audit's silent leave (same root toast).
    addToast(codeDiscardedMessage(code.fileName ?? null), "success");
    continueAfterGuardLeave(intent);
  }, [
    code,
    addToast,
    ensureDocumentGuardIntent,
    syncDocumentGuardBusy,
    continueAfterGuardLeave,
  ]);

  const handleCodeCancelBack = useCallback(() => {
    // TASK-720: settling the gate first drops the intent with any
    // payload (a deferred import's bytes die here, TASK-523);
    // any save/discard flight still pending then finds its
    // continuation unclaimable when it completes (TASK-510).
    clearDocumentGuard();
    // TASK-781: the user stayed in code mode on purpose —
    // put keyboard focus back in the editor draft (cursor
    // and selection intact) instead of stranding it on the
    // control that opened the dialog.
    code.focusEditor?.();
  }, [clearDocumentGuard, code]);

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
        offerDocumentGuard("asset", { type: "close", mode });
        return;
      }
      if (mode === "code" && workspace.editorMode === "code" && code.dirty) {
        offerDocumentGuard("code", { type: "close", mode });
        return;
      }
      if (mode === "asset-authoring") {
        assets.close();
        dialogs.setActiveAssetLogicalPath(null);
      }
      const wasActive = workspace.editorMode === mode;
      workspace.removeDocumentTab(mode);
      if (wasActive) {
        if (
          mode === "asset-authoring" &&
          workspace.assetOrigin?.mode === "world"
        ) {
          leaveAssetToOrigin(workspace.assetOrigin);
          return;
        }
        workspace.setEditorMode(fallbackAfterClose(mode));
      }
    },
    [
      guardDialogOpen,
      assets,
      workspace,
      code,
      dialogs,
      fallbackAfterClose,
      offerDocumentGuard,
      leaveAssetToOrigin,
    ],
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

  // TASK-737: asset command dispatch (C-2) lives in
  // AssetEntityActionsController (wired above).

  // TASK-737: canvas drag-drop, floats, dock resize and panel
  // toggles live in PanelCompositionController (wired above).
  // Validation-center navigation stays here: it is guarded
  // navigation (TASK-28), not composition.

  const handleValidationCenterNavigate = useCallback(
    async (issue: import("../services/validation-center").ValidationIssue) => {
      // TASK-787: resolve the owning surface by reference first.
      // An issue whose resource does not resolve (`none`) opens
      // nothing — the view keeps its copiable diagnostic instead
      // of landing on an unrelated entity (previously the code
      // mode fallback).
      const target = resolveValidationIssueTarget(issue);
      switch (target.kind) {
        case "entity":
          workspace.setSelectedEntityId(target.entityId);
          return;
        case "rig":
          // TASK-787 AC1: a broken motion bond (clip track → missing
          // bone) opens the Rig Studio that owns the clip, idempotently.
          latestCtxRef.current.dialogs.setRigStudioOpen(true);
          return;
        case "asset":
          // TASK-28: through the guarded open-asset handler — the raw
          // `__openSceneAssetFromSearch` bridge replaced a dirty
          // asset in the slot with no prompt.
          try {
            await handleOpenAsset(target.assetId);
          } catch (e) {
            console.warn("[App] open asset failed:", e);
          }
          return;
        case "scene":
          // TASK-28: scene navigation defers behind a dirty
          // asset/code guard like a scene-tab activation, and goes
          // through switchSceneNow so the backend dirty-scene prompt
          // applies instead of a raw switch.
          if (guardDialogOpen) return;
          if (deferSceneTarget({ type: "scene", sceneId: target.sceneId })) {
            return;
          }
          try {
            const switched = await switchSceneNow(target.sceneId);
            if (switched) requestMode("scene");
          } catch (e) {
            console.warn("[App] scene switch failed:", e);
          }
          return;
        case "none":
          return;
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

  // TASK-737: tileset/studio toggles, AI submit/apply, viewport
  // and dock/fullscreen toggles live in PanelCompositionController.

  return {
    // TASK-782: placement entry used by the scene resource library; the
    // refusal explanation state rides the handlers bag to App's dialog.
    handlePlaceInstance: placeInstanceExplained,
    placementBlocked,
    handleDismissPlacementBlocked: dismissPlacementBlocked,
    handleDeleteEntity: sceneEntityController.deleteEntity,
    handleDeleteEntities: sceneEntityController.deleteEntities,
    handleCreateEntity: sceneEntityController.createEntity,
    handleRename: sceneEntityController.rename,
    handleReparent: sceneEntityController.reparent,
    handleSetField: sceneEntityController.setField,
    handleSetFieldOnMultiple: sceneEntityController.setFieldOnMultiple,
    handleAddComponent: sceneEntityController.addComponent,
    handleRemoveComponent: sceneEntityController.removeComponent,
    handleAttachLogic,
    handleOpenBoundLogic: sceneEntityController.openBoundLogic,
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
    handleLoad: lifecycleController.loadProject,
    handleNoSavedProjectSave,
    handleNoSavedProjectOpenSample,
    handleNoSavedProjectCancel,
    handleOpenSample,
    handleExportProjectBackup: projectBackupController.exportBackup,
    handleProjectBackupFileSelected: projectBackupController.handleFileSelected,
    projectBackupConfirmMessage,
    handleProjectBackupConfirm: projectBackupController.confirm,
    handleProjectBackupCancel: projectBackupController.cancel,
    handleTabClick,
    handleNewScene,
    handleDeleteScene,
    handleRenameScene,
    handleSaveAndSwitch,
    handleDiscardAndSwitch,
    handleSaveSceneInPlace,
    handleDiscardSceneInPlace,
    handleCancelSwitch,
    pendingSceneGuardIntent,
    sceneGuardBusy,
    handleOpenAsset,
    handleOpenWorldLevel,
    assetOrigin: workspace.assetOrigin,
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
    documentGuardBusy,
    handleCloseDocumentTab,
    handleAssetCommit: assetEntityController.commit,
    handleAssetAddComponent: assetEntityController.addComponent,
    handleAssetRemoveComponent: assetEntityController.removeComponent,
    handleAssetAddEntity: assetEntityController.addEntity,
    handleAssetRemoveEntity: assetEntityController.removeEntity,
    handleAssetUndo: assetEntityController.undo,
    handleAssetRedo: assetEntityController.redo,
    handleAssetSave: assetEntityController.save,
    handleOpenLogic,
    handleOpenCode,
    handleOpenWorldWorkspace,
    handleActivateDocumentTab,
    handleJumpToSource,
    handleTogglePlay,
    handleOpenPlayWindow: playWindowController.open,
    playWindowDialogState,
    handlePlayWindowConfirm: playWindowController.confirm,
    handlePlayWindowCancel: playWindowController.cancel,
    handlePlayWindowBack: playWindowController.back,
    handleOpenBuildExport,
    buildExportDialogState,
    handleBuildExportConfirm: buildExportController.confirm,
    handleBuildExportCancel: buildExportController.cancel,
    handleBuildExportCancelPhase: buildExportController.cancelPhase,
    handleBuildExportBack: buildExportController.back,
    handleBuildExportRetry: buildExportController.retry,
    handleBuildExportLocate,
    handleCanvasDragOver: panelController.canvasDragOver,
    handleCanvasDragLeave: panelController.canvasDragLeave,
    handleCanvasDrop: panelController.canvasDrop,
    handleFloatPanel: panelController.floatPanel,
    handleDockFloatingPanel: panelController.dockFloatingPanel,
    handleMovePanel: panelController.movePanel,
    handleResizeLeft: panelController.resizeLeft,
    handleResizeRight: panelController.resizeRight,
    handleResizeBottom: panelController.resizeBottom,
    handleResizeStatusBar: panelController.resizeStatusBar,
    handleResizeRightSplit: panelController.resizeRightSplit,
    handleToggleAI: panelController.toggleAI,
    handleContextToggle: panelController.contextToggle,
    handleToggleValidationCenter: panelController.toggleValidationCenter,
    handleValidationCenterNavigate,
    handleToggleTileset: panelController.toggleTileset,
    handleSelectTileset: panelController.selectTileset,
    handleToggleAutoLayer: panelController.toggleAutoLayer,
    handleToggleRigStudio: panelController.toggleRigStudio,
    handleToggleAtlasStudio: panelController.toggleAtlasStudio,
    handleToggleSpriteStudio: panelController.toggleSpriteStudio,
    handleToggleSoundStudio: panelController.toggleSoundStudio,
    handleTogglePhysicsStudio: panelController.togglePhysicsStudio,
    handleToggleIlluminationStudio: panelController.toggleIlluminationStudio,
    handleToggleLocalizationStudio: panelController.toggleLocalizationStudio,
    handleToggleScreenFlowStudio: panelController.toggleScreenFlowStudio,
    handleSubmitAI: panelController.submitAI,
    handleApplyProposal: panelController.applyProposal,
    handleResetViewport: panelController.resetViewport,
    handleFitViewport: panelController.fitViewport,
    handleToggleLeftDock: panelController.toggleLeftDock,
    handleToggleOutlineDock: panelController.toggleOutlineDock,
    handleTogglePropertiesDock: panelController.togglePropertiesDock,
    handleToggleBottomDock: panelController.toggleBottomDock,
    handleToggleFullscreen: panelController.toggleFullscreen,
  };
}
