import { useMemo, useState, useRef } from "react";
import { useTheme } from "../hooks/useTheme";
import type { LogState } from "../hooks/useLogState";
import { createMenuConfig } from "../data/menus";
import type { SampleId } from "../services/sampleLoader";
import type { EditorCommandDescriptor } from "../commands/editorCommands";
import MenuDropdown from "./Menu/MenuDropdown";
import type { MenuOpenCause } from "../data/menus";
import { useToastsOptional } from "../hooks/useToasts";
import {
  formatShortcutForPlatform,
  primaryModifierLabel,
} from "../utils/platformShortcuts";

export type EditorMode =
  "scene" | "asset-authoring" | "logic" | "code" | "play" | "world";

export interface MenuBarProps {
  editorMode?: EditorMode;
  onBackToScene?: () => void;
  onOpenLogic?: () => void;
  onOpenCode?: () => void;
  logState: LogState;
  onUndo: () => void;
  onRedo: () => void;
  onSave: () => void;
  onSaveAs?: () => void;
  onLoad: () => void;
  /** TASK-148: open a registered repo example project from the GUI. */
  onOpenSample?: (id: SampleId) => void;
  /** TASK-523: project backup zip export/import (File menu). */
  onExportProjectBackup?: () => void;
  onImportProjectBackup?: () => void;
  onExportRust: () => void;
  onNewScene: () => void;
  onDeleteEntity: () => void;
  selectedEntityId?: string | null;
  onToggleAI: () => void;
  aiPanelOpen: boolean;
  onToggleValidationCenter: () => void;
  validationCenterOpen: boolean;
  onToggleTileset: () => void;
  tilesetPanelOpen: boolean;
  onToggleAutoLayer: () => void;
  autoLayerPanelOpen: boolean;
  /** TASK-218: optional toggle for the Rigging & Animation Studio. */
  onToggleRigStudio?: () => void;
  rigStudioOpen?: boolean;
  /** TASK-220: optional toggle for the Atlas Studio. */
  onToggleAtlasStudio?: () => void;
  atlasStudioOpen?: boolean;
  /** TASK-222: optional toggle for the Sprite Studio. */
  onToggleSpriteStudio?: () => void;
  spriteStudioOpen?: boolean;
  /** TASK-776: optional toggle for the Sound Studio (Sonido). */
  onToggleSoundStudio?: () => void;
  soundStudioOpen?: boolean;
  /** TASK-772: optional toggle for the Colisiones Studio. */
  onTogglePhysicsStudio?: () => void;
  physicsStudioOpen?: boolean;
  /** TASK-774: optional toggle for the Illumination Studio. */
  onToggleIlluminationStudio?: () => void;
  illuminationStudioOpen?: boolean;
  /** TASK-777: optional toggle for the HUD localization window. */
  onToggleLocalizationStudio?: () => void;
  localizationStudioOpen?: boolean;
  /** TASK-778: optional toggle for the screen-flow studio. */
  onToggleScreenFlowStudio?: () => void;
  screenFlowStudioOpen?: boolean;
  onTogglePlay?: () => void;
  /** TASK-581: native-window handoff opener (Run menu). */
  onOpenPlayWindow?: (mode: "current-scene" | "project-start") => void;
  /** TASK-586: Build/Export Game opener (File menu). */
  onOpenBuildExport?: (mode: "build" | "export") => void;
  onOpenWorldWorkspace?: () => void;
  onOpenSearch?: () => void;
  onOpenCheatSheet?: () => void;
  onWelcomeTour: () => void;
  onAbout?: () => void;
  // Phase E — View menu dock toggles + reset layout + fullscreen.
  onToggleLeftDock?: () => void;
  onToggleOutlineDock?: () => void;
  onTogglePropertiesDock?: () => void;
  onToggleBottomDock?: () => void;
  onToggleFullscreen?: () => void;
  onResetLayout?: () => void;
  // v0.81 Tier 1b — Workspace preset menu wiring.
  onApplyPreset?: (presetId: string) => void;
  onSaveWorkspacePreset?: () => void;
  /** TASK-45: shared semantic commands projected by the Edit menu. */
  editorCommands?: readonly EditorCommandDescriptor[];
  /**
   * TASK-443: engine readiness, separated from interaction. While
   * false (boot or failed init) engine-bound actions stay focusable
   * but signalled (aria-disabled + boot status) and attempts report
   * via toast instead of calling handlers that would fail or drop
   * the click silently. Defaults to true for previews/tests that
   * mount the bar outside the engine lifecycle.
   */
  engineReady?: boolean;
}

export default function MenuBar({
  editorMode = "scene",
  onBackToScene,
  onOpenLogic,
  onOpenCode,
  logState,
  onUndo,
  onRedo,
  onSave,
  onSaveAs,
  onLoad,
  onOpenSample,
  onExportProjectBackup,
  onImportProjectBackup,
  onExportRust,
  onNewScene,
  onDeleteEntity,
  selectedEntityId = null,
  onToggleAI,
  aiPanelOpen,
  onToggleValidationCenter,
  validationCenterOpen,
  onToggleTileset,
  tilesetPanelOpen,
  onToggleAutoLayer,
  autoLayerPanelOpen,
  onToggleRigStudio,
  onToggleAtlasStudio,
  onToggleSpriteStudio,
  onToggleSoundStudio,
  onTogglePhysicsStudio,
  onToggleIlluminationStudio,
  onToggleLocalizationStudio,
  onToggleScreenFlowStudio,
  onTogglePlay,
  onOpenPlayWindow,
  onOpenBuildExport,
  onOpenWorldWorkspace,
  onOpenSearch,
  onOpenCheatSheet,
  onWelcomeTour,
  onAbout,
  onToggleLeftDock,
  onToggleOutlineDock,
  onTogglePropertiesDock,
  onToggleBottomDock,
  onToggleFullscreen,
  onResetLayout,
  onApplyPreset,
  onSaveWorkspacePreset,
  editorCommands,
  engineReady = true,
}: MenuBarProps) {
  const [openMenu, setOpenMenu] = useState<string | null>(null);
  const [openCause, setOpenCause] = useState<MenuOpenCause>("click");
  const { addToast } = useToastsOptional();
  const lastUnavailableToastRef = useRef(0);

  /** TASK-443: observable feedback for a pre-ready attempt — never a
   * silent lost click. Repeated attempts within 1.5 s collapse into
   * the one already on screen (toasts auto-dismiss after 5 s). */
  const reportUnavailable = (action: string) => {
    const now = Date.now();
    if (now - lastUnavailableToastRef.current < 1_500) return;
    lastUnavailableToastRef.current = now;
    addToast(
      `Engine is still starting — “${action}” is unavailable until it loads.`,
      "warning",
    );
  };

  /** Run an engine-bound action only when ready; otherwise signal. */
  const guardAction =
    (label: string, action: (() => void) | undefined) => () => {
      if (!engineReady) {
        reportUnavailable(label);
        return;
      }
      action?.();
    };
  const unavailableTitle = engineReady ? undefined : "Engine is still starting";
  /** Captures the trigger button's DOMRect when each dropdown opens so the portaled menu can position itself with position:fixed. */
  const [anchorRectMap, setAnchorRectMap] = useState<Record<string, DOMRect>>(
    {},
  );

  /** Called before opening a menu — captures the trigger's bounding rect synchronously so the portal positions correctly. */
  const captureAnchorRect = (label: string) => {
    const trigger = document.querySelector<HTMLButtonElement>(
      `[data-testid="menu-${label.toLowerCase()}"] .menu-trigger`,
    );
    if (trigger) {
      setAnchorRectMap((prev) => ({
        ...prev,
        [label]: trigger.getBoundingClientRect(),
      }));
    }
  };
  const { theme, setTheme, toggleTheme } = useTheme();
  // TASK-365: visible modifier follows the platform (Cmd on macOS,
  // Ctrl on Linux/Windows); the handler accepts either everywhere.
  const modLabel = primaryModifierLabel();
  // TASK-355: same unsaved-state phrase as StatusBar/ModeContextBar.
  // TASK-541: the phrase derives ONLY from the backend dirty truth
  // (`get_log_state.dirty` = focused document differs from the saved
  // baseline, TASK-138/504) — never from the operation-log size,
  // which survives undo/save and misreported "1 unsaved change"
  // after undoing back to the saved state.
  const dirtyLabel = logState.dirty ? "Unsaved changes" : "Saved";
  const dirtyVisible = dirtyLabel;
  // TASK-541: scene-history availability from the kernel operation
  // log (`logState.can_undo/can_redo`, refreshed on every scene
  // change). Empty history disables the toolbar buttons natively
  // with the cause in title/aria-describedby instead of letting
  // the click reach the bridge and toast an avoidable failure.
  // The engine-not-ready cause (TASK-443) keeps precedence and its
  // aria-disabled + toast pattern.
  const historyDomain =
    editorMode === "asset-authoring" ? "scene asset" : "scene";
  const undoUnavailableCause = !engineReady
    ? "Engine is still starting"
    : !logState.can_undo
      ? `Nothing to undo in the ${historyDomain} yet — make an edit first`
      : undefined;
  const redoUnavailableCause = !engineReady
    ? "Engine is still starting"
    : !logState.can_redo
      ? `Nothing to redo in the ${historyDomain} yet — make an edit first`
      : undefined;

  const menus = useMemo(
    () =>
      createMenuConfig({
        handleNewScene: onNewScene,
        handleSave: onSave,
        handleSaveAs: onSaveAs ?? onSave,
        handleLoad: onLoad,
        handleOpenSample: onOpenSample ?? (() => {}),
        handleExportProjectBackup: onExportProjectBackup,
        handleImportProjectBackup: onImportProjectBackup,
        handleExportRust: onExportRust,
        handleUndo: onUndo,
        handleRedo: onRedo,
        handleDeleteEntity: onDeleteEntity,
        handleToggleAI: onToggleAI,
        handleToggleValidationCenter: onToggleValidationCenter,
        handleToggleTileset: onToggleTileset,
        handleToggleAutoLayer: onToggleAutoLayer,
        handleToggleRigStudio: onToggleRigStudio,
        handleToggleAtlasStudio: onToggleAtlasStudio,
        handleToggleSpriteStudio: onToggleSpriteStudio,
        handleToggleSoundStudio: onToggleSoundStudio,
        handleTogglePhysicsStudio: onTogglePhysicsStudio,
        handleToggleIlluminationStudio: onToggleIlluminationStudio,
        handleToggleLocalizationStudio: onToggleLocalizationStudio,
        handleToggleScreenFlowStudio: onToggleScreenFlowStudio,
        handleOpenLogic: onOpenLogic ?? (() => {}),
        handleOpenCode: onOpenCode ?? (() => {}),
        handleOpenWorldWorkspace: onOpenWorldWorkspace ?? (() => {}),
        handleTogglePlay: onTogglePlay ?? (() => {}),
        handleOpenPlayWindow: onOpenPlayWindow,
        handleOpenBuildExport: onOpenBuildExport,
        handleOpenCheatSheet: onOpenCheatSheet ?? (() => {}),
        handleWelcomeTour: onWelcomeTour,
        // TASK-349: AppShell always passes onAbout (handleAbout opens
        // the About dialog), so the former native-alert fallback was
        // unreachable in production; degrade to a no-op like the
        // other optional handlers above.
        handleAbout: onAbout ?? (() => {}),
        handleToggleLeftDock: onToggleLeftDock,
        handleToggleOutlineDock: onToggleOutlineDock,
        handleTogglePropertiesDock: onTogglePropertiesDock,
        handleToggleBottomDock: onToggleBottomDock,
        handleToggleFullscreen: onToggleFullscreen,
        handleResetLayout: onResetLayout,
        handleApplyPreset: onApplyPreset,
        handleSaveWorkspacePreset: onSaveWorkspacePreset,
        setTheme,
        selectedEntityId,
        editorMode,
        editorCommands,
      }),
    [
      editorMode,
      onDeleteEntity,
      onExportRust,
      onExportProjectBackup,
      onImportProjectBackup,
      onLoad,
      onNewScene,
      onOpenCheatSheet,
      onOpenCode,
      onOpenLogic,
      onOpenWorldWorkspace,
      onRedo,
      onSave,
      onSaveAs,
      onToggleAI,
      onToggleAutoLayer,
      onToggleRigStudio,
      onToggleAtlasStudio,
      onToggleSpriteStudio,
      onToggleSoundStudio,
      onTogglePhysicsStudio,
      onToggleIlluminationStudio,
      onToggleLocalizationStudio,
      onToggleScreenFlowStudio,
      onTogglePlay,
      onOpenPlayWindow,
      onOpenBuildExport,
      onToggleTileset,
      onToggleValidationCenter,
      onUndo,
      onWelcomeTour,
      onToggleLeftDock,
      onToggleOutlineDock,
      onTogglePropertiesDock,
      onToggleBottomDock,
      onToggleFullscreen,
      onResetLayout,
      onApplyPreset,
      onAbout,
      onSaveWorkspacePreset,
      selectedEntityId,
      setTheme,
      editorCommands,
    ],
  );

  return (
    <nav
      className="menubar"
      data-testid="menubar"
      aria-label="Application menu"
      aria-busy={!engineReady || undefined}
      data-engine-ready={engineReady}
    >
      {/* TASK-93 (F2): no project name here. The gateway exposes none
          (project_exists/load_project only), so the old brand fabricated
          one from scenes[0].name — another scene while a different one
          was open. Same removal as StatusBar in TASK-88: the open scene
          is named once, truthfully, in the StatusBar. */}
      <div className="menubar-brand">
        🎮
        <h1 className="visually-hidden">Bevy 2D Editor</h1>
      </div>
      <div className="menubar-menus" data-testid="topbar">
        <div
          className="menubar-legacy-actions"
          aria-label="Quick actions"
          aria-hidden="true"
          inert
        >
          <div data-testid="toolbar-group-mode">
            <button
              type="button"
              onClick={() => {
                if (!onOpenLogic || !onOpenCode) return;
                onOpenLogic();
                window.setTimeout(onOpenCode, 0);
              }}
              disabled={!onOpenLogic || !onOpenCode}
            >
              Logic Code
            </button>
          </div>
          {/* TASK-359: Undo/Redo/Save/Load used to live only here, in
              the offscreen 1×1 legacy container below, so the primary
              actions were invisible and unclickable at every width.
              They now render as real buttons in .menubar-actions. */}
          <div data-testid="toolbar-group-tools">
            <button
              type="button"
              data-testid="topbar-refresh"
              title="Force hot-reload"
              aria-label="Force hot-reload"
              onClick={() => window.location.reload()}
            >
              ↻
            </button>
            <button type="button" onClick={onToggleAI}>
              AI
            </button>
          </div>
          {/* TASK-93 (F8): no legacy Run copy here — it duplicated
              play-btn/stop-btn in the DOM. The single visible control
              lives in .menubar-actions below. */}
        </div>
        {Object.entries(menus).map(([label, items]) => (
          <MenuDropdown
            key={label}
            label={label}
            items={items}
            open={openMenu === label}
            onOpen={(cause) => {
              captureAnchorRect(label);
              setOpenCause(cause);
              setOpenMenu(label);
            }}
            onClose={() => setOpenMenu(null)}
            testId={`menu-${label.toLowerCase()}`}
            anchorRect={anchorRectMap[label]}
            anyMenuOpen={openMenu !== null}
            openCause={openCause}
            onNavigateMenu={(direction) => {
              const labels = Object.keys(menus);
              const current = labels.indexOf(label);
              if (current < 0) return;
              const next =
                labels[(current + direction + labels.length) % labels.length];
              captureAnchorRect(next);
              setOpenCause("keyboard");
              setOpenMenu(next);
            }}
            unavailable={!engineReady}
            unavailableReason="Engine is still starting"
            onUnavailableAttempt={() => reportUnavailable(label)}
          />
        ))}
      </div>
      <div className="menubar-actions">
        {/* TASK-359: primary edit actions, always visible and clickable
            at every width (previously offscreen 1×1 legacy copies). */}
        <div
          className="menubar-toolbar-group"
          data-testid="toolbar-group-edit"
          aria-label="Quick actions"
        >
          {/* TASK-541: each button names its domain (scene history
              here vs the logic-graph history in the logic editor /
              LOGIC STATE panel) in visible text, tooltip and
              accessible name; the empty-history cause rides
              title + aria-describedby on a visually-hidden reason. */}
          <button
            type="button"
            className="menubar-toolbar-btn"
            data-testid="undo-btn"
            disabled={engineReady && !logState.can_undo}
            title={
              undoUnavailableCause ??
              `Undo ${historyDomain} edit (${formatShortcutForPlatform("Ctrl+Z")})`
            }
            aria-label={`Undo ${historyDomain} edit (${formatShortcutForPlatform("Ctrl+Z")})`}
            aria-disabled={!engineReady || undefined}
            aria-describedby={
              engineReady && !logState.can_undo
                ? "menubar-undo-reason"
                : undefined
            }
            onClick={guardAction("Undo", onUndo)}
          >
            Undo {historyDomain}
          </button>
          {engineReady && !logState.can_undo && (
            <span
              id="menubar-undo-reason"
              className="visually-hidden"
              role="note"
            >
              {undoUnavailableCause}
            </span>
          )}
          <button
            type="button"
            className="menubar-toolbar-btn"
            data-testid="redo-btn"
            disabled={engineReady && !logState.can_redo}
            title={
              redoUnavailableCause ??
              `Redo ${historyDomain} edit (${formatShortcutForPlatform("Ctrl+Shift+Z")})`
            }
            aria-label={`Redo ${historyDomain} edit (${formatShortcutForPlatform("Ctrl+Shift+Z")})`}
            aria-disabled={!engineReady || undefined}
            aria-describedby={
              engineReady && !logState.can_redo
                ? "menubar-redo-reason"
                : undefined
            }
            onClick={guardAction("Redo", onRedo)}
          >
            Redo {historyDomain}
          </button>
          {engineReady && !logState.can_redo && (
            <span
              id="menubar-redo-reason"
              className="visually-hidden"
              role="note"
            >
              {redoUnavailableCause}
            </span>
          )}
          <button
            type="button"
            className="menubar-toolbar-btn"
            data-testid="save-btn"
            title={
              unavailableTitle ??
              // TASK-548: in code mode this Save persists the active
              // code file in place (AppShell routing), so the tooltip
              // and accessible name must not promise a scene save.
              (editorMode === "code"
                ? `Save file (${formatShortcutForPlatform("Ctrl+S")})`
                : `Save Scene (${formatShortcutForPlatform("Ctrl+S")})`)
            }
            aria-label={
              editorMode === "code"
                ? `Save file (${formatShortcutForPlatform("Ctrl+S")})`
                : `Save Scene (${formatShortcutForPlatform("Ctrl+S")})`
            }
            aria-disabled={!engineReady || undefined}
            onClick={guardAction("Save", onSave)}
          >
            Save
          </button>
          <button
            type="button"
            className="menubar-toolbar-btn"
            data-testid="load-btn"
            title={
              unavailableTitle ??
              `Load Project (${formatShortcutForPlatform("Ctrl+O")})`
            }
            aria-label={`Load Project (${formatShortcutForPlatform("Ctrl+O")})`}
            aria-disabled={!engineReady || undefined}
            onClick={guardAction("Load", onLoad)}
          >
            Load
          </button>
        </div>
        <button
          type="button"
          className="menubar-icon-button theme-toggle-btn"
          onClick={toggleTheme}
          aria-label={
            theme === "dark" ? "Switch to light theme" : "Switch to dark theme"
          }
          title={
            theme === "dark" ? "Switch to light theme" : "Switch to dark theme"
          }
          data-testid="theme-toggle-btn"
        >
          {theme === "dark" ? "☀️" : "🌙"}
        </button>
        <button
          type="button"
          className="menubar-search-button"
          onClick={guardAction("Search", onOpenSearch)}
          aria-label="Open command palette"
          aria-disabled={!engineReady || undefined}
          title={unavailableTitle ?? `Search commands (${modLabel}+K)`}
          data-testid="menubar-search-btn"
        >
          🔍 <span>{modLabel}+K</span>
        </button>
        <button
          type="button"
          className={`menubar-play-button${editorMode === "play" ? " active" : ""}`}
          onClick={guardAction("Play", onTogglePlay)}
          aria-disabled={!engineReady || undefined}
          title={unavailableTitle}
          data-testid={editorMode === "play" ? "stop-btn" : "play-btn"}
        >
          {editorMode === "play" ? "■ Stop" : "▶ Play"}
        </button>
        {!engineReady && (
          <span
            className="menubar-status"
            data-testid="engine-boot-status"
            role="status"
          >
            Engine starting…
          </span>
        )}
        <span
          className="menubar-status"
          data-testid="log-status"
          title={dirtyLabel}
          aria-label={dirtyLabel}
        >
          {dirtyVisible}
        </span>
      </div>
    </nav>
  );
}
