/**
 * AppShell — the rendered shell of the editor workspace.
 *
 * Per the App.tsx decomposition plan, AppInner kept the imperative
 * state and the handler bag, but the JSX tree grew past 1300 lines and
 * was the largest single block of `<div>`/`<DockLayout>` plumbing left
 * in the file. AppShell lifts that JSX into a real React component so
 * AppInner can shrink back to a composition root.
 *
 * The component takes a single `AppShellProps` bag — every dependency
 * is explicit, no context, no store. AppInner keeps owning all state
 * and just passes the props down.
 */
import type { EditorMode } from "./MenuBar";
import type { PaletteCommand } from "./CommandPalette";
import type { ShortcutGroup as CheatSheetGroup } from "./CheatSheet";
import type {
  DockableRegion,
  FloatingPanelState,
  PanelId,
} from "../hooks/useDockPrefs";
import type { LogState } from "../hooks/useLogState";
import type { NavigationTarget } from "../types/navigation";
import AppHeader from "./AppHeader";
import CanvasEntityDrag, { type CanvasDragEntity } from "./CanvasEntityDrag";
import GameOverlay from "./GameOverlay";
import PlayPreviewBanner from "./PlayPreviewBanner";
import PlayWindowDialog from "./PlayWindowDialog";
import BuildExportDialog from "./BuildExportDialog";
import StatusBar from "./StatusBar";
import ViewportControls from "./ViewportControls";
import DockLayout from "./Dock/DockLayout";
import LeftDock from "./Dock/LeftDock";
import CenterDock from "./Dock/CenterDock";
import RightDock from "./Dock/RightDock";
import BottomDock from "./Dock/BottomDock";
import { FloatingPanel } from "./FloatingPanel/FloatingPanel";
import AssetNavigator from "./AssetNavigator";
import { TilesetPanel } from "./TilesetPanel";
import StudioWindow, {
  studioBackgroundReason,
  type StudioId,
} from "./StudioWindow";
import WorldWorkspace from "./WorldWorkspace";
import ExportRustModal from "./ExportRustModal";
import SaveSceneModal from "./SaveSceneModal";
import PromptDialog from "./PromptDialog";
import ConfirmDialog from "./ConfirmDialog";
import UnsavedChangesDialog from "./UnsavedChangesDialog";
import NoSavedProjectDialog from "./NoSavedProjectDialog";
import AssetUnsavedChangesDialog from "./AssetUnsavedChangesDialog";
import DocumentTabs from "./DocumentTabs";
import CodeUnsavedChangesDialog from "./CodeUnsavedChangesDialog";
import CommandPalette from "./CommandPalette";
import CheatSheet from "./CheatSheet";
import WelcomeOverlay from "./WelcomeOverlay";
import TutorialStepper from "./TutorialStepper";
import Toasts from "./Toasts";
import type { SceneHandlers } from "../hooks/useSceneHandlers";
import type { SceneGuardIntent } from "../hooks/scene-navigation-intent";
import type { PendingDocumentGuard } from "../hooks/useEditorWorkspaceController";
import type { EditorCommandDescriptor } from "../commands/editorCommands";
import type { SceneFeature } from "../features/scene/scene-feature";
import type { SceneInfo } from "../hooks/useScenes";
import type { ReactNode } from "react";
import { useEffect, useRef, useState } from "react";
import packageJson from "../../package.json";

/**
 * Imperative surface required by AppShell — every setter and getter
 * the JSX depends on. Keeping this flat (rather than passing the
 * whole `useSceneHandlers` return) makes the contract obvious.
 */
export interface AppShellProps {
  handlers: SceneHandlers;

  /**
   * TASK-26 scene feature slice — the small surface for the scene
   * rename use case. AppShell consumes rename from here instead of
   * the global handlers bag; everything else still arrives via
   * `handlers` above.
   */
  sceneFeature: SceneFeature;

  // Workspace / mode state
  editorMode: EditorMode;
  selectedEntityId: string | null;
  activeAssetLogicalPath: string | null;
  assetDirty: boolean;
  logState: LogState;
  assetLogState: LogState;
  activeLogicGraph: { logical_path: string } | null;
  scenes: SceneInfo[];
  currentId: string | null;

  // Workspace setters (the ones the JSX calls directly, not via handlers).
  // TASK-28: no raw setEditorMode here — every mode switch goes
  // through the guarded handlers (handleActivateDocumentTab etc.).
  setSaveModalOpen: (open: boolean) => void;
  setExportRustOpen: (open: boolean) => void;
  setSaveWorkspacePresetOpen: (open: boolean) => void;
  setAboutOpen: (open: boolean) => void;
  setCommandPaletteOpen: (open: boolean) => void;
  setCheatSheetOpen: (open: boolean) => void;
  setFocusedFloatingPanel: (id: PanelId | null) => void;
  setLeftCollapsed: (collapsed: boolean | ((prev: boolean) => boolean)) => void;
  setPendingNavigation: (target: NavigationTarget | null) => void;
  /** TASK-71: select an entity by stable id (export-warning navigation). */
  onSelectEntityByStableId?: (entityStableId: string) => void;

  // Dock + fullscreen API
  dock: {
    prefs: {
      left: { width: number; visible: boolean };
      right: {
        width: number;
        visible: boolean;
        topHeight: number;
        outlineVisible: boolean;
        propertiesVisible: boolean;
        outlineCollapsed: boolean;
        propertiesCollapsed: boolean;
      };
      bottom: { height: number; visible: boolean };
      statusBar: { height: number };
      floats: Partial<Record<PanelId, FloatingPanelState>>;
    };
    toggleLeft: () => void;
    toggleRight: () => void;
    toggleBottom: () => void;
    toggleOutline: () => void;
    toggleOutlineCollapsed: () => void;
    toggleProperties: () => void;
    togglePropertiesCollapsed: () => void;
    movePanel: (panelId: PanelId, target: DockableRegion) => void;
    setFloatRect: (panelId: PanelId, rect: FloatingPanelState) => void;
    setLeftWidth: (w: number) => void;
    setRightWidth: (w: number) => void;
    setBottomHeight: (h: number) => void;
    setStatusBarHeight: (h: number) => void;
    setRightTopHeight: (h: number) => void;
    reset: () => void;
    applyPreset: (presetId: string) => void;
  };
  fullscreen: { toggle: () => void };

  // Floating panels
  floatingPanelIds: Set<PanelId>;
  focusedFloatingPanel: PanelId | null;
  leftCollapsed: boolean;

  // Dialog open flags
  aiPanelOpen: boolean;
  validationCenterOpen: boolean;
  tilesetPanelOpen: boolean;
  autoLayerPanelOpen: boolean;
  /** TASK-218: Rigging & Animation Studio visibility + closer. */
  rigStudioOpen: boolean;
  setRigStudioOpen: (open: boolean) => void;
  /** TASK-220: Atlas Studio visibility + closer. */
  atlasStudioOpen: boolean;
  setAtlasStudioOpen: (open: boolean) => void;
  /** TASK-222: Sprite Studio visibility + closer. */
  spriteStudioOpen: boolean;
  setSpriteStudioOpen: (open: boolean) => void;
  /** TASK-776: Sound Studio (Sonido) visibility + closer. */
  soundStudioOpen: boolean;
  setSoundStudioOpen: (open: boolean) => void;
  /** TASK-772: Colisiones Studio visibility + closer. */
  physicsStudioOpen: boolean;
  setPhysicsStudioOpen: (open: boolean) => void;
  /** TASK-774: Illumination Studio visibility + closer. */
  illuminationStudioOpen: boolean;
  setIlluminationStudioOpen: (open: boolean) => void;
  /** TASK-777: HUD localization window visibility + closer. */
  localizationStudioOpen: boolean;
  setLocalizationStudioOpen: (open: boolean) => void;
  /** TASK-778: screen-flow studio visibility + closer. */
  screenFlowStudioOpen: boolean;
  setScreenFlowStudioOpen: (open: boolean) => void;
  exportRustOpen: boolean;
  saveModalOpen: boolean;
  /** TASK-542: Load-before-first-save empty-state dialog. */
  noSavedProjectOpen: boolean;
  saveWorkspacePresetOpen: boolean;
  aboutOpen: boolean;
  commandPaletteOpen: boolean;
  cheatSheetOpen: boolean;

  // TASK-720: pending-guard dialog state — the discriminated
  // scene-guard intent and the unified document guard, each with
  // its resolution-flight busy mirror.
  pendingSceneGuardIntent: SceneGuardIntent | null;
  sceneGuardBusy: boolean;
  pendingDocumentGuard: PendingDocumentGuard | null;
  documentGuardBusy: boolean;
  /** TASK-28: code dirty state for the code tab dot. */
  codeDirty: boolean;
  codeFileName: string | null;
  /** TASK-27 spike: open document tabs over the global mode. */
  documentTabs: EditorMode[];

  // Canvas state
  ready: boolean;
  initError: string | null;
  /** H0.05 AC#3: explicit recovery action when init fails. */
  onRetryInit: () => void;
  pan: { x: number; y: number };
  zoom: number;
  isDragOverCanvas: boolean;

  // TASK-157: canvas picking/drag surface (optional so other
  // AppShell constructions keep compiling; App passes all three).
  canvasEntities?: ReadonlyArray<CanvasDragEntity>;
  onCanvasSelectEntity?: (id: string | null) => void;
  onCanvasMoveEntity?: (
    entityId: string,
    typeId: string,
    x: number,
    y: number,
  ) => Promise<void>;

  // Memoised panel content (passed through from AppInner so the same
  // JSX instance is shared between docked and floating renders).
  outlinePanelContent: ReactNode;
  propertiesPanelContent: ReactNode;
  bottomPanelContent: ReactNode;

  // Command palette + cheat sheet data
  paletteCommands: PaletteCommand[];
  cheatSheetGroups: CheatSheetGroup[];
  /** TASK-45: shared semantic commands projected by the Edit menu. */
  editorCommands: EditorCommandDescriptor[];
}

export function AppShell(props: AppShellProps) {
  // tutorial-walkthrough cycle: tour state lives in AppShell so the
  // stepper can close itself via the onClose callback (which sets
  // tourOpen=false). Started by WelcomeOverlay's "Take the tour" CTA.
  const [tourOpen, setTourOpen] = useState(false);

  // TASK-72: persistent opener for ExportRustModal focus return.
  // The File menu item unmounts on select, so remember its menu
  // trigger (same selector MenuBar's focus helper uses) at open
  // time and hand it to the modal via openerRef.
  const exportOpenerRef = useRef<HTMLElement | null>(null);

  // TASK-586: persistent opener for BuildExportDialog focus
  // return (same File-trigger capture as Export Rust above; the
  // dialog mounts only after its async plan load, so the
  // mount-time capture alone would miss the trigger).
  const buildExportOpenerRef = useRef<HTMLElement | null>(null);

  // TASK-523: persistent hidden backup-picker input (repo pattern:
  // driven by testid in specs, immune to native-picker cancel
  // races that an ephemeral input suffers). The File menu clicks
  // it; selection lands in the handlers' validated-import route.
  const backupFileInputRef = useRef<HTMLInputElement | null>(null);

  const {
    handlers,
    sceneFeature,
    editorMode,
    selectedEntityId,
    activeAssetLogicalPath,
    assetDirty,
    logState,
    assetLogState,
    activeLogicGraph,
    scenes,
    currentId,
    setSaveModalOpen,
    setExportRustOpen,
    setSaveWorkspacePresetOpen,
    setAboutOpen,
    setCommandPaletteOpen,
    setCheatSheetOpen,
    setFocusedFloatingPanel,
    setLeftCollapsed,
    setPendingNavigation,
    onSelectEntityByStableId,
    dock,
    fullscreen,
    floatingPanelIds,
    focusedFloatingPanel,
    leftCollapsed,
    aiPanelOpen,
    validationCenterOpen,
    tilesetPanelOpen,
    autoLayerPanelOpen,
    rigStudioOpen,
    setRigStudioOpen,
    atlasStudioOpen,
    setAtlasStudioOpen,
    spriteStudioOpen,
    setSpriteStudioOpen,
    soundStudioOpen,
    setSoundStudioOpen,
    physicsStudioOpen,
    setPhysicsStudioOpen,
    illuminationStudioOpen,
    setIlluminationStudioOpen,
    localizationStudioOpen,
    setLocalizationStudioOpen,
    screenFlowStudioOpen,
    setScreenFlowStudioOpen,
    exportRustOpen,
    saveModalOpen,
    noSavedProjectOpen,
    saveWorkspacePresetOpen,
    aboutOpen,
    commandPaletteOpen,
    cheatSheetOpen,
    pendingSceneGuardIntent,
    sceneGuardBusy,
    pendingDocumentGuard,
    documentGuardBusy,
    codeDirty,
    codeFileName,
    documentTabs,
    ready,
    initError,
    onRetryInit,
    pan,
    zoom,
    isDragOverCanvas,
    canvasEntities,
    onCanvasSelectEntity,
    onCanvasMoveEntity,
    outlinePanelContent,
    propertiesPanelContent,
    bottomPanelContent,
    paletteCommands,
    cheatSheetGroups,
    editorCommands,
  } = props;

  const handleOpenExportRust = () => {
    exportOpenerRef.current =
      document.querySelector<HTMLElement>(
        '[data-testid="menu-file"] .menu-trigger',
      ) ??
      (document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null);
    setExportRustOpen(true);
  };

  // TASK-551: land focus on the entered mode's document tab after
  // every mode switch. The tab is persistent across modes and
  // named ("Scene" / "Logic" / "Code" / "Asset: …"), so keyboard
  // and screen-reader users get an announced, stable landing
  // point instead of <body> when the exiting surface (menu item,
  // Back button, editor chrome) unmounts — the dialogs already
  // restore focus this way (TASK-42); mode transitions did not.
  // TASK-147 guards: never steal focus from a modal dialog that
  // owns it, nor from a text field the user is typing in, and
  // never re-focus the element that already has focus. Play/world
  // have no document tab (play entry already focuses the canvas,
  // TASK-147) and keep their prior behavior.
  const prevEditorModeRef = useRef(editorMode);
  useEffect(() => {
    const prevMode = prevEditorModeRef.current;
    prevEditorModeRef.current = editorMode;
    if (prevMode === editorMode) return;
    if (typeof document === "undefined") return;
    if (
      editorMode !== "scene" &&
      editorMode !== "logic" &&
      editorMode !== "code" &&
      editorMode !== "asset-authoring"
    ) {
      return;
    }
    const modalOpen = document.querySelector(
      '[role="dialog"][aria-modal="true"]',
    );
    const active = document.activeElement as HTMLElement | null;
    const typing = active?.closest(
      'input,textarea,select,[contenteditable="true"]',
    );
    if (modalOpen || typing) return;
    const destination = document.querySelector<HTMLElement>(
      `[data-testid="task27-doc-tab-${editorMode}"]`,
    );
    if (destination && destination !== active) {
      destination.focus({ preventScroll: true });
    }
  }, [editorMode]);

  // TASK-758: one shared full-window studio route (Rigging / Atlas /
  // Sprite) instead of per-studio floating panels and per-studio
  // modes. At most one studio is active (App's single activeStudio
  // state drives these flags); the scene editor shell is hidden while
  // it is open so the studio never overlays the scene editor, and the
  // scene selection/camera state survive underneath untouched.
  const activeStudio: StudioId | null = rigStudioOpen
    ? "rig"
    : atlasStudioOpen
      ? "atlas"
      : spriteStudioOpen
        ? "sprite"
        : soundStudioOpen
          ? "sound"
          : physicsStudioOpen
            ? "physics"
            : illuminationStudioOpen
              ? "illumination"
              : localizationStudioOpen
                ? "localization"
                : screenFlowStudioOpen
                  ? "screenflow"
                  : null;
  const closeActiveStudio = () => {
    if (activeStudio === "rig") setRigStudioOpen(false);
    else if (activeStudio === "atlas") setAtlasStudioOpen(false);
    else if (activeStudio === "sprite") setSpriteStudioOpen(false);
    else if (activeStudio === "sound") setSoundStudioOpen(false);
    else if (activeStudio === "physics") setPhysicsStudioOpen(false);
    else if (activeStudio === "illumination") setIlluminationStudioOpen(false);
    else if (activeStudio === "localization") setLocalizationStudioOpen(false);
    else if (activeStudio === "screenflow") setScreenFlowStudioOpen(false);
  };
  // TASK-758: remember the invoking control before the studio commits
  // (captured during render while it is still focused) and restore
  // focus on return, falling back to the named Scene document tab when
  // the menu item unmounted with its menu.
  const studioOpenerRef = useRef<HTMLElement | null>(null);
  const prevStudioRef = useRef<StudioId | null>(null);
  if (activeStudio !== null && prevStudioRef.current === null) {
    const el = typeof document !== "undefined" ? document.activeElement : null;
    studioOpenerRef.current =
      el instanceof HTMLElement && el !== document.body ? el : null;
  }
  useEffect(() => {
    const prev = prevStudioRef.current;
    if (prev === activeStudio) return;
    prevStudioRef.current = activeStudio;
    if (
      activeStudio === null &&
      prev !== null &&
      typeof document !== "undefined"
    ) {
      const opener = studioOpenerRef.current;
      studioOpenerRef.current = null;
      const fallback = document.querySelector<HTMLElement>(
        '[data-testid="task27-doc-tab-scene"]',
      );
      const target =
        opener && opener.isConnected && opener.offsetParent !== null
          ? opener
          : fallback;
      target?.focus({ preventScroll: true });
    }
  }, [activeStudio]);

  // TASK-360: WelcomeOverlay is the single welcome surface; the former
  // OnboardingBanner strip was removed. The tour remains reachable
  // from Help → Welcome Tour below.
  // TASK-362: the DockLayout banner row now carries only the Play
  // preview label (below) — Play empties Outline/Properties and hides
  // the bottom dock, so the mode needs a persistent visible label.
  return (
    <div className="app">
      <div
        data-testid="editor-shell"
        style={{
          display: activeStudio ? "none" : "flex",
          flexDirection: "column",
          flex: 1,
          minHeight: 0,
          minWidth: 0,
        }}
      >
        <DockLayout
          banner={
            editorMode === "play" ? (
              <PlayPreviewBanner onStop={handlers.handleTogglePlay} />
            ) : undefined
          }
          onMovePanel={handlers.handleMovePanel}
          menu={
            <>
              <AppHeader
                editorMode={editorMode}
                onBackToScene={
                  editorMode === "asset-authoring"
                    ? handlers.handleBackToScene
                    : // TASK-74 (AC3): Logic mode gets the same visible
                      // way back as asset-authoring (guarded request to
                      // scene); previously the mode bar exposed no
                      // action in Logic, forcing bridge exits.
                      // TASK-549: code mode gets that same visible way
                      // back. It routes through the same guarded
                      // request (requestMode) Logic uses — never a
                      // second exit: clean code switches straight to
                      // scene, dirty code defers behind the TASK-510
                      // code-leave dialog (Save and Leave / Discard and
                      // Leave / Cancel, single-resolution gate).
                      editorMode === "logic" || editorMode === "code"
                      ? () => handlers.handleActivateDocumentTab("scene")
                      : undefined
                }
                onOpenLogic={
                  editorMode === "scene" ? handlers.handleOpenLogic : undefined
                }
                onOpenCode={
                  editorMode === "scene" ? handlers.handleOpenCode : undefined
                }
                onOpenWorldWorkspace={handlers.handleOpenWorldWorkspace}
                logState={editorMode === "scene" ? logState : assetLogState}
                onUndo={
                  editorMode === "scene"
                    ? handlers.handleUndo
                    : handlers.handleAssetUndo
                }
                onRedo={
                  editorMode === "scene"
                    ? handlers.handleRedo
                    : handlers.handleAssetRedo
                }
                onSave={
                  // TASK-74: only asset-authoring saves the Scene
                  // Asset; every other mode (scene, logic, play,
                  // world) saves the scene. Routing Logic here called
                  // the asset saver with nothing open, which threw
                  // "No asset open" (AssetNotOpenError) as an unhandled
                  // pageerror and the save modal never appeared.
                  // TASK-548: code mode saves the active code file in
                  // place (the visible Save the user sees while editing
                  // code — audit shot 12 had it open the Save Scene
                  // modal and leave the code unsaved). Same strict save
                  // as Ctrl+S / Save-and-Leave, minus the leave.
                  editorMode === "asset-authoring"
                    ? handlers.handleAssetSave
                    : editorMode === "code"
                      ? handlers.handleCodeSave
                      : handlers.handleSave
                }
                onSaveAs={() => setSaveModalOpen(true)}
                onLoad={handlers.handleLoad}
                onOpenSample={handlers.handleOpenSample}
                onExportProjectBackup={handlers.handleExportProjectBackup}
                onImportProjectBackup={() =>
                  backupFileInputRef.current?.click()
                }
                onExportRust={handleOpenExportRust}
                onNewScene={() =>
                  handlers.handleNewScene(`scene_${Date.now()}`)
                }
                onDeleteEntity={() => {
                  if (selectedEntityId)
                    void handlers.handleDeleteEntity(selectedEntityId);
                }}
                selectedEntityId={selectedEntityId}
                onToggleAI={handlers.handleToggleAI}
                aiPanelOpen={aiPanelOpen}
                onToggleValidationCenter={handlers.handleToggleValidationCenter}
                validationCenterOpen={validationCenterOpen}
                onToggleTileset={handlers.handleToggleTileset}
                tilesetPanelOpen={tilesetPanelOpen}
                onToggleAutoLayer={handlers.handleToggleAutoLayer}
                autoLayerPanelOpen={autoLayerPanelOpen}
                onToggleRigStudio={handlers.handleToggleRigStudio}
                onToggleAtlasStudio={handlers.handleToggleAtlasStudio}
                atlasStudioOpen={atlasStudioOpen}
                onToggleSpriteStudio={handlers.handleToggleSpriteStudio}
                spriteStudioOpen={spriteStudioOpen}
                onToggleSoundStudio={handlers.handleToggleSoundStudio}
                soundStudioOpen={soundStudioOpen}
                onTogglePhysicsStudio={handlers.handleTogglePhysicsStudio}
                physicsStudioOpen={physicsStudioOpen}
                onToggleIlluminationStudio={
                  handlers.handleToggleIlluminationStudio
                }
                illuminationStudioOpen={illuminationStudioOpen}
                onToggleLocalizationStudio={
                  handlers.handleToggleLocalizationStudio
                }
                localizationStudioOpen={localizationStudioOpen}
                onToggleScreenFlowStudio={handlers.handleToggleScreenFlowStudio}
                screenFlowStudioOpen={screenFlowStudioOpen}
                rigStudioOpen={rigStudioOpen}
                onTogglePlay={handlers.handleTogglePlay}
                onOpenPlayWindow={handlers.handleOpenPlayWindow}
                onOpenBuildExport={(mode) => {
                  buildExportOpenerRef.current =
                    document.querySelector<HTMLElement>(
                      '[data-testid="menu-file"] .menu-trigger',
                    ) ??
                    (document.activeElement instanceof HTMLElement
                      ? document.activeElement
                      : null);
                  handlers.handleOpenBuildExport(mode);
                }}
                onOpenSearch={() => setCommandPaletteOpen(true)}
                onOpenCheatSheet={() => setCheatSheetOpen(true)}
                onWelcomeTour={() => setTourOpen(true)}
                onAbout={handlers.handleAbout}
                onToggleLeftDock={dock.toggleLeft}
                onToggleOutlineDock={dock.toggleOutline}
                onTogglePropertiesDock={dock.toggleProperties}
                onToggleBottomDock={dock.toggleBottom}
                onToggleFullscreen={fullscreen.toggle}
                onResetLayout={dock.reset}
                onApplyPreset={dock.applyPreset}
                onSaveWorkspacePreset={() => {
                  setSaveWorkspacePresetOpen(true);
                }}
                editorCommands={editorCommands}
                // TASK-443: boot readiness wired from App's engine state;
                // MenuBar signals unavailable actions until it flips.
                engineReady={ready}
                // ModeContextBar props
                currentSceneName={
                  scenes.find((s) => s.id === currentId)?.name ?? null
                }
                activeAssetPath={activeAssetLogicalPath}
                assetDirty={assetDirty}
                sceneDirty={logState.dirty}
                activeLogicGraphId={activeLogicGraph?.logical_path ?? null}
                // TASK-547: bar reads the editor's lifted draft identity
                // (codeFileName/codeDirty from App ← CodeEditor
                // onDirtyChange ← useCodeFiles), not the navigation
                // intent — one source of truth for name + dirty.
                activeCodeFileName={codeFileName}
                codeDirty={codeDirty}
                isPlaying={editorMode === "play"}
                canUndo={logState.can_undo}
                canRedo={logState.can_redo}
                assetCanUndo={assetLogState.can_undo}
                assetCanRedo={assetLogState.can_redo}
              />
              <DocumentTabs
                tabs={documentTabs}
                activeMode={editorMode}
                assetDirty={assetDirty}
                sceneDirty={logState.dirty}
                codeDirty={codeDirty}
                assetLabel={activeAssetLogicalPath}
                onActivate={handlers.handleActivateDocumentTab}
                onClose={handlers.handleCloseDocumentTab}
              />
              {editorMode === "play" && (
                <GameOverlay onStop={handlers.handleTogglePlay} />
              )}
            </>
          }
          status={
            <StatusBar
              selectedEntityId={selectedEntityId}
              onExportRust={handleOpenExportRust}
            />
          }
          leftWidth={dock.prefs.left.width}
          rightWidth={dock.prefs.right.width}
          bottomHeight={dock.prefs.bottom.height}
          statusBarHeight={dock.prefs.statusBar.height}
          onResizeLeft={handlers.handleResizeLeft}
          onResizeRight={handlers.handleResizeRight}
          onResizeBottom={handlers.handleResizeBottom}
          onResizeStatusBar={handlers.handleResizeStatusBar}
          onResetLeft={() => dock.setLeftWidth(280)}
          onResetRight={() => dock.setRightWidth(320)}
          onResetBottom={() => dock.setBottomHeight(240)}
          onResetStatusBar={() => dock.setStatusBarHeight(24)}
          leftVisible={dock.prefs.left.visible && editorMode !== "world"}
          // TASK-770: World topology editing is full-window — the
          // entity docks collapse to strips (prefs untouched, Scene
          // restores them) so levels, links and broken references
          // get the whole center width.
          rightVisible={dock.prefs.right.visible && editorMode !== "world"}
          bottomVisible={dock.prefs.bottom.visible && editorMode === "scene"}
          // TASK-359: compact Tools tab re-shows the bottom dock when
          // hidden (scene only — the bottom dock renders only there).
          onToggleBottomDock={
            editorMode === "scene" ? dock.toggleBottom : undefined
          }
          selectedEntityId={selectedEntityId}
          // TASK-546: compact tab follows the mode (code/logic →
          // Hierarchy surface; back to scene → Scene tab).
          editorMode={editorMode}
          left={
            floatingPanelIds.has("assets") ? null : (
              <LeftDock
                visible={dock.prefs.left.visible && editorMode !== "world"}
                collapsed={leftCollapsed}
                onToggleCollapse={() => setLeftCollapsed((v) => !v)}
                onClose={dock.toggleLeft}
                onMove={(target) => dock.movePanel("assets", target)}
                onFloatToggle={() => handlers.handleFloatPanel("assets")}
                floating={false}
              />
            )
          }
          center={
            <CenterDock
              scenes={scenes}
              currentId={currentId}
              currentSceneDirty={logState.dirty}
              onTabClick={handlers.handleTabClick}
              onNewScene={handlers.handleNewScene}
              onDeleteScene={handlers.handleDeleteScene}
              onRenameScene={sceneFeature.renameScene}
              onSaveSceneInPlace={handlers.handleSaveSceneInPlace}
              onDiscardSceneInPlace={handlers.handleDiscardSceneInPlace}
              canvas={
                editorMode === "world" ? (
                  <WorldWorkspace
                    onOpenLevel={(levelId, assetRef) =>
                      // TASK-757: open the exact level resolved by the
                      // World (level identity -> asset_ref), through
                      // the guarded asset-open route. Failures throw
                      // back to the World error banner and keep Mundo.
                      handlers.handleOpenWorldLevel(levelId, assetRef)
                    }
                    onBackToScene={() =>
                      handlers.handleActivateDocumentTab("scene")
                    }
                  />
                ) : (
                  <div
                    className={`canvas-container${isDragOverCanvas ? " canvas-drop-active" : ""}`}
                    data-testid="canvas-drop-target"
                    onDragOver={handlers.handleCanvasDragOver}
                    onDragLeave={handlers.handleCanvasDragLeave}
                    onDrop={handlers.handleCanvasDrop}
                  >
                    {!ready && (
                      <div style={{ padding: 16 }}>
                        {initError ? (
                          <>
                            <div
                              style={{ color: "#c00" }}
                              data-testid="engine-init-error"
                            >
                              Error: {initError}
                            </div>
                            <button
                              data-testid="engine-retry-btn"
                              onClick={onRetryInit}
                              style={{ marginTop: 8 }}
                            >
                              Reintentar inicialización
                            </button>
                          </>
                        ) : (
                          <span
                            className="engine-loading"
                            data-testid="engine-loading"
                            role="status"
                          >
                            Loading WASM...
                          </span>
                        )}
                      </div>
                    )}
                    {/* TASK-364: the viewport (zoom) controls render
                        before the canvas in DOM order — still in the
                        canvas zone, visually absolute-positioned at
                        the corner — so Tab reaches them right after
                        the scene tabs and never lands on them as the
                        "next" stop after the (Tab-swallowing) canvas.
                        The canvas itself keeps tabIndex -1 (TASK-147:
                        programmatically focusable only). */}
                    <ViewportControls />
                    <div
                      className="canvas-transform"
                      style={{
                        transform: `translate(${pan.x}px, ${pan.y}px) scale(${zoom})`,
                      }}
                    >
                      {/* TASK-147: tabIndex -1 makes the canvas
                          programmatically focusable so Play entry can
                          move focus here (see handleTogglePlay). */}
                      <canvas id="bevy-canvas" tabIndex={-1} />
                    </div>
                    {isDragOverCanvas && (
                      <div
                        className="canvas-drop-outline"
                        data-testid="canvas-drop-outline"
                        aria-hidden="true"
                      />
                    )}
                    {canvasEntities &&
                      onCanvasSelectEntity &&
                      onCanvasMoveEntity && (
                        <CanvasEntityDrag
                          enabled={editorMode === "scene"}
                          entities={canvasEntities}
                          onSelectEntity={onCanvasSelectEntity}
                          onMoveEntity={onCanvasMoveEntity}
                        />
                      )}
                  </div>
                )
              }
            />
          }
          right={
            <RightDock
              visible={dock.prefs.right.visible && editorMode !== "world"}
              outlineVisible={dock.prefs.right.outlineVisible}
              propertiesVisible={dock.prefs.right.propertiesVisible}
              outlineCollapsed={dock.prefs.right.outlineCollapsed}
              propertiesCollapsed={dock.prefs.right.propertiesCollapsed}
              topHeightPct={dock.prefs.right.topHeight}
              editorMode={editorMode}
              outlineFloating={floatingPanelIds.has("outline")}
              propertiesFloating={floatingPanelIds.has("properties")}
              onFloatToggleOutline={() => handlers.handleFloatPanel("outline")}
              onFloatToggleProperties={() =>
                handlers.handleFloatPanel("properties")
              }
              outline={outlinePanelContent}
              properties={
                <>
                  {propertiesPanelContent}
                  {/* TASK-96 (AC3): the tileset/tile-painting surface
                    mounts in asset-authoring through the same toggle
                    as scene mode. Previously tilesetPanelOpen only
                    gated the scene-mode outline mount
                    (useAppModeController), so toggling it in
                    authoring flipped state with no visible panel.
                    Props left undefined: the panel owns its tileset
                    selection and self-hydrates the open asset doc
                    (see TilesetPanelProps). */}
                  {editorMode === "asset-authoring" && tilesetPanelOpen && (
                    <TilesetPanel
                      onSelectTileset={handlers.handleSelectTileset}
                      activeAssetLogicalPath={activeAssetLogicalPath}
                    />
                  )}
                </>
              }
              onToggleCollapseOutline={dock.toggleOutlineCollapsed}
              onToggleCollapseProperties={dock.togglePropertiesCollapsed}
              onCloseOutline={dock.toggleOutline}
              onCloseProperties={dock.toggleProperties}
              onResizeSplit={handlers.handleResizeRightSplit}
              onResetSplit={() => dock.setRightTopHeight(60)}
              onOpen={dock.toggleRight}
              onMove={(target) => dock.movePanel("outline", target)}
            />
          }
          bottom={
            floatingPanelIds.has("bottom") ? null : (
              <BottomDock
                visible={dock.prefs.bottom.visible && editorMode === "scene"}
                onToggle={dock.toggleBottom}
                onClose={dock.toggleBottom}
                onMove={(target) => dock.movePanel("bottom", target)}
                onFloatToggle={() => handlers.handleFloatPanel("bottom")}
                floating={false}
                onSourceNavigate={setPendingNavigation}
                onJumpToEntity={onSelectEntityByStableId}
                onOpenRigging={() => setRigStudioOpen(true)}
              />
            )
          }
        />
        {/* v0.82 P2 (ADR-0025) floating panels — render portals for any
         * panel id whose entry lives in `dock.prefs.floats`. Each portal
         * hosts a lightweight body that points the user back at the dock
         * region it lifted from; filling the floating portal with the
         * full docked content (Inspector / Hierarchy / AssetNavigator
         * / BottomDock tabs) is the next iteration. */}
        {Array.from(floatingPanelIds).map((panelId) => {
          const rect = dock.prefs.floats[panelId];
          if (!rect) return null;
          // Mode-aware floating panel titles — mirrors RightDock.getOutlineTitle/getPropertiesTitle
          // so floating portals show the same labels as their docked counterparts.
          const outlineFloatingTitle =
            editorMode === "asset-authoring"
              ? "Project Assets"
              : editorMode === "scene"
                ? "Outline"
                : "Outline"; // logic/code/play: outline body is empty
          const propertiesFloatingTitle =
            editorMode === "asset-authoring"
              ? "Authoring"
              : editorMode === "scene"
                ? "Properties"
                : "Properties"; // logic/code/play: properties body is empty
          const floatingTitles: Record<PanelId, string> = {
            assets: "Assets",
            outline: outlineFloatingTitle,
            properties: propertiesFloatingTitle,
            bottom: "Tools",
            "change-workbench": "Tools",
          };
          return (
            <FloatingPanel
              key={panelId}
              panelId={panelId}
              title={floatingTitles[panelId]}
              initialRect={rect}
              focused={focusedFloatingPanel === panelId}
              onFocus={() => setFocusedFloatingPanel(panelId)}
              onDock={() => handlers.handleDockFloatingPanel(panelId)}
              onPersistRect={(next) => dock.setFloatRect(panelId, next)}
            >
              {/* Phase B T2.1: render the actual dock body content, not a placeholder.
                The panel body matches what the docked version renders. */}
              <div data-testid={`floating-panel-${panelId}-body`}>
                {panelId === "assets" && <AssetNavigator />}
                {panelId === "outline" && outlinePanelContent}
                {panelId === "properties" && propertiesPanelContent}
                {panelId === "bottom" && bottomPanelContent}
              </div>
            </FloatingPanel>
          );
        })}
      </div>
      {activeStudio && (
        <StudioWindow
          key={activeStudio}
          studio={activeStudio}
          onClose={closeActiveStudio}
        />
      )}
      {exportRustOpen && (
        <ExportRustModal
          onClose={() => setExportRustOpen(false)}
          openerRef={exportOpenerRef}
          onNavigateToEntity={onSelectEntityByStableId}
        />
      )}
      {saveModalOpen && (
        <SaveSceneModal
          defaultName={
            scenes.find((s) => s.id === currentId)?.name ?? "level_01"
          }
          onSave={handlers.handleSaveConfirm}
          onCancel={handlers.handleSaveCancel}
        />
      )}
      {saveWorkspacePresetOpen && (
        <PromptDialog
          title="Save Workspace Preset"
          label="Preset name"
          placeholder="e.g. level-design"
          defaultValue=""
          onConfirm={handlers.handleSaveWorkspacePresetSubmit}
          onCancel={() => setSaveWorkspacePresetOpen(false)}
        />
      )}
      {aboutOpen && (
        <ConfirmDialog
          title="About"
          message={`Bevy 2D Editor v${packageJson.version}`}
          confirmLabel="OK"
          onConfirm={() => setAboutOpen(false)}
          onCancel={() => setAboutOpen(false)}
        />
      )}
      {pendingSceneGuardIntent !== null && (
        <UnsavedChangesDialog
          sourceName={pendingSceneGuardIntent.sourceName}
          busy={sceneGuardBusy}
          onSave={handlers.handleSaveAndSwitch}
          onDiscard={handlers.handleDiscardAndSwitch}
          onCancel={handlers.handleCancelSwitch}
        />
      )}
      {noSavedProjectOpen && (
        <NoSavedProjectDialog
          onSaveCurrent={handlers.handleNoSavedProjectSave}
          onOpenSample={handlers.handleNoSavedProjectOpenSample}
          onCancel={handlers.handleNoSavedProjectCancel}
        />
      )}
      {pendingDocumentGuard?.channel === "asset" && activeAssetLogicalPath && (
        <AssetUnsavedChangesDialog
          logicalPath={activeAssetLogicalPath}
          unsavedCount={assetLogState.size}
          busy={documentGuardBusy}
          onSave={handlers.handleAssetSaveAndLeave}
          onDiscard={handlers.handleAssetDiscardAndLeave}
          onCancel={handlers.handleAssetCancelBack}
        />
      )}
      {pendingDocumentGuard?.channel === "code" && (
        <CodeUnsavedChangesDialog
          logicalPath={codeFileName ?? "Code file"}
          onSave={handlers.handleCodeSaveAndLeave}
          onDiscard={handlers.handleCodeDiscardAndLeave}
          onCancel={handlers.handleCodeCancelBack}
          busy={documentGuardBusy}
        />
      )}
      <input
        ref={backupFileInputRef}
        type="file"
        accept=".zip,application/zip"
        data-testid="project-backup-file-input"
        style={{ display: "none" }}
        onChange={(e) => {
          const file = e.target.files?.[0] ?? null;
          // Reset so re-picking the same backup fires change again.
          e.target.value = "";
          if (file) void handlers.handleProjectBackupFileSelected(file);
        }}
      />
      {handlers.playWindowDialogState.kind !== "closed" && (
        <PlayWindowDialog
          state={handlers.playWindowDialogState}
          currentSceneName={
            scenes.find((s) => s.id === currentId)?.name ?? null
          }
          dirty={logState.dirty}
          origin={typeof window !== "undefined" ? window.location.origin : ""}
          onConfirm={(args) => void handlers.handlePlayWindowConfirm(args)}
          onCancel={handlers.handlePlayWindowCancel}
          onBack={handlers.handlePlayWindowBack}
        />
      )}
      {handlers.buildExportDialogState.kind !== "closed" && (
        <BuildExportDialog
          state={handlers.buildExportDialogState}
          origin={typeof window !== "undefined" ? window.location.origin : ""}
          openerRef={buildExportOpenerRef}
          onConfirm={(args) => void handlers.handleBuildExportConfirm(args)}
          onCancel={handlers.handleBuildExportCancel}
          onCancelPhase={handlers.handleBuildExportCancelPhase}
          onBack={() => void handlers.handleBuildExportBack()}
          onRetry={() => void handlers.handleBuildExportRetry()}
          onLocate={handlers.handleBuildExportLocate}
        />
      )}
      {handlers.projectBackupConfirmMessage !== null && (
        <ConfirmDialog
          title="Replace current project?"
          message={handlers.projectBackupConfirmMessage}
          confirmLabel="Replace project"
          cancelLabel="Cancel import"
          danger
          onConfirm={() => void handlers.handleProjectBackupConfirm()}
          onCancel={handlers.handleProjectBackupCancel}
        />
      )}
      {commandPaletteOpen && (
        <CommandPalette
          commands={paletteCommands}
          onClose={() => setCommandPaletteOpen(false)}
          onSourceNavigate={setPendingNavigation}
          // TASK-759 (AC1/AC2): behind a full-window studio every
          // Scene destination (commands and search results alike)
          // is unavailable with this requirement.
          backgroundReason={
            activeStudio ? studioBackgroundReason(activeStudio) : undefined
          }
        />
      )}
      {cheatSheetOpen && (
        <CheatSheet
          groups={cheatSheetGroups}
          onClose={() => setCheatSheetOpen(false)}
        />
      )}
      <WelcomeOverlay
        onTakeTour={() => setTourOpen(true)}
        onSkip={() => undefined}
        onOpenSample={handlers.handleOpenSample}
      />
      <TutorialStepper open={tourOpen} onClose={() => setTourOpen(false)} />
      <Toasts />
    </div>
  );
}
