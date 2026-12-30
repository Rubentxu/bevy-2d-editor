import type { ReactNode } from "react";
import {
  findEditorCommand,
  type EditorCommandDescriptor,
} from "../commands/editorCommands";
import type { SampleId } from "../services/sampleLoader";

export interface MenuItem {
  label: string;
  shortcut?: string;
  disabled?: boolean;
  onClick?: () => void;
  submenu?: MenuItem[];
  testId?: string;
  separator?: boolean;
  /**
   * TASK-347: tooltip text overriding the default label(+shortcut)
   * title — used to state why an item is disabled. TASK-350 extends
   * the same mechanism to every disabled item in this catalog.
   */
  title?: string;
  /**
   * TASK-347: short reason rendered at the item's trailing edge (and
   * wired via aria-describedby) when the item is disabled, so the
   * cause is visible without hovering.
   */
  disabledReason?: string;
}

export interface MenuHandlers {
  handleNewScene: () => void;
  handleSave: () => void;
  handleSaveAs: () => void;
  handleLoad: () => void;
  /** TASK-148: open a registered repo example project from the GUI. */
  handleOpenSample: (id: SampleId) => void;
  /**
   * TASK-523: project backup zip export/import. Optional so
   * surface previews/tests keep compiling; unwired surfaces show
   * the items honestly disabled instead of dead.
   */
  handleExportProjectBackup?: () => void;
  handleImportProjectBackup?: () => void;
  handleExportRust: () => void;
  handleUndo: () => void;
  handleRedo: () => void;
  handleDeleteEntity: () => void;
  handleToggleAI: () => void;
  handleToggleValidationCenter: () => void;
  handleToggleTileset: () => void;
  handleToggleAutoLayer: () => void;
  /** TASK-218: optional so surface previews/tests keep compiling. */
  handleToggleRigStudio?: () => void;
  /** TASK-220: optional so surface previews/tests keep compiling. */
  handleToggleAtlasStudio?: () => void;
  /** TASK-222: optional so surface previews/tests keep compiling. */
  handleToggleSpriteStudio?: () => void;
  /** TASK-776: full-window Sound Studio (Sonido). */
  handleToggleSoundStudio?: () => void;
  /** TASK-772: full-window Colisiones Studio. */
  handleTogglePhysicsStudio?: () => void;
  /** TASK-774: full-window Illumination Studio. */
  handleToggleIlluminationStudio?: () => void;
  /** TASK-777: dedicated HUD localization window. */
  handleToggleLocalizationStudio?: () => void;
  /** TASK-778: full-window screen-flow (menu/pause) studio. */
  handleToggleScreenFlowStudio?: () => void;
  handleOpenLogic: () => void;
  handleOpenCode: () => void;
  handleTogglePlay: () => void;
  /**
   * TASK-581: native-window handoff (Run menu). Optional so
   * surface previews/tests keep compiling; unwired surfaces show
   * the items honestly disabled instead of dead. Also disabled
   * while the integrated preview runs (Stop first).
   */
  handleOpenPlayWindow?: (mode: "current-scene" | "project-start") => void;
  /**
   * TASK-586: Build Game / Export Game dialog (File menu).
   * Optional so surface previews/tests keep compiling; unwired
   * surfaces show the items honestly disabled instead of dead.
   * Also disabled while the integrated preview runs (Stop first).
   */
  handleOpenBuildExport?: (mode: "build" | "export") => void;
  handleOpenCheatSheet: () => void;
  handleWelcomeTour: () => void;
  handleAbout: () => void;
  // Phase E — dock toggles + reset layout wired by App.tsx
  handleToggleLeftDock?: () => void;
  handleToggleOutlineDock?: () => void;
  handleTogglePropertiesDock?: () => void;
  handleToggleBottomDock?: () => void;
  handleToggleFullscreen?: () => void;
  handleResetLayout?: () => void;
  // v0.81 Tier 1b — workspace presets. Both handlers are optional so the
  // menu still works in surface-level previews (tests, snapshots).
  handleApplyPreset?: (presetId: string) => void;
  handleSaveWorkspacePreset?: () => void;
  handleOpenWorldWorkspace: () => void;
  setTheme: (theme: "dark" | "light") => void;
  selectedEntityId: string | null;
  editorMode: "scene" | "asset-authoring" | "logic" | "code" | "play" | "world";
  /**
   * TASK-45: shared semantic commands. When supplied, the Edit
   * Undo/Redo/Delete items project the descriptors (label,
   * shortcut, availability, invocation) instead of the legacy
   * handler fields above. Absent = legacy wiring (previews/tests).
   */
  editorCommands?: readonly EditorCommandDescriptor[];
}

const separator = (): MenuItem => ({ label: "", separator: true });

/**
 * TASK-69: real navigation for the two Tools entries that previously
 * rendered disabled although their surfaces work via other routes.
 * Both reuse the production `__setEditorMode` bridge (the same
 * cross-surface routing SearchTab uses; App routes it through the
 * dirty-document guard), so no new route is invented.
 */
function switchEditorMode(mode: "scene" | "asset-authoring"): void {
  if (typeof window === "undefined") return;
  const bridge = (
    window as unknown as { __setEditorMode?: (m: string) => void }
  ).__setEditorMode;
  if (typeof bridge === "function") bridge(mode);
}

/** ProjectAssetBrowser mounts in asset-authoring mode (outline dock). */
function openProjectAssetBrowser(): void {
  switchEditorMode("asset-authoring");
}

/**
 * SchemaAuthoringPanel's real surface is the InspectorPanel
 * "+ New Schema" button (.new-schema-btn, AI Actions zone), which
 * mounts the panel. Land in scene mode first, then expand that zone
 * and activate the button; retries cover the mode-switch render.
 * The button only exists with an entity selected (InspectorPanel
 * renders its empty CTA otherwise), so with no selection the user
 * lands in scene mode facing that CTA — the closest existing surface.
 */
function openSchemaAuthoring(): void {
  switchEditorMode("scene");
  if (typeof window === "undefined" || typeof document === "undefined") {
    return;
  }
  let attempts = 0;
  const tryOpen = () => {
    attempts += 1;
    const button = document.querySelector<HTMLElement>(".new-schema-btn");
    if (button) {
      button.click();
      return;
    }
    if (attempts >= 30) return;
    const header = document.querySelector<HTMLElement>(
      '[data-testid="inspector-section-ai-actions"] .inspector-section-header',
    );
    if (header && header.getAttribute("aria-expanded") !== "true") {
      header.click();
    }
    window.setTimeout(tryOpen, 100);
  };
  window.setTimeout(tryOpen, 100);
}

export function createMenuConfig(
  handlers: MenuHandlers,
): Record<string, MenuItem[]> {
  const sceneMode = handlers.editorMode === "scene";
  // TASK-350: a toggle whose handler this surface does not wire is
  // honestly disabled with the cause named (title + trailing reason),
  // never a bare grey item.
  const handlerMissing = (
    present: unknown,
    label: string,
  ): Pick<MenuItem, "title" | "disabledReason"> =>
    present
      ? {}
      : {
          title: `${label} — not available in this view.`,
          disabledReason: "Unavailable",
        };
  // TASK-347: the three studios are scene-shell panels (AppShell
  // gates them on editorMode === "scene"), so outside Scene the
  // items are honestly disabled with the reason visible instead of
  // flipping invisible state on click. Mirrors the Logic/Code items
  // below; a missing handler (surface previews) is likewise disabled
  // rather than a silent `() => {}` fallback.
  const studioMenuItem = (
    label: string,
    handler: (() => void) | undefined,
    testId: string,
    shortcut?: string,
  ): MenuItem => ({
    label,
    shortcut,
    onClick: handler,
    disabled: !handler || !sceneMode,
    title: !handler
      ? `${label} — not available in this view.`
      : !sceneMode
        ? `${label} — only available in Scene mode. Switch to Scene to open it.`
        : undefined,
    disabledReason: !handler
      ? "Unavailable"
      : !sceneMode
        ? "Scene mode only"
        : undefined,
    testId,
  });
  // TASK-45: migrated Edit commands, when the catalog is wired.
  const undoCommand = handlers.editorCommands
    ? findEditorCommand(handlers.editorCommands, "edit.undo")
    : undefined;
  const redoCommand = handlers.editorCommands
    ? findEditorCommand(handlers.editorCommands, "edit.redo")
    : undefined;
  const deleteCommand = handlers.editorCommands
    ? findEditorCommand(handlers.editorCommands, "edit.delete")
    : undefined;
  const undoAvailable = undoCommand?.isAvailable();
  const redoAvailable = redoCommand?.isAvailable();
  const deleteAvailable = deleteCommand?.isAvailable();
  // TASK-446: migrated File/View actions project the same catalog
  // (label + shortcut + run) the palette, cheat sheet and keyboard
  // use, so the announced chord is always the wired chord.
  const newSceneCommand = handlers.editorCommands
    ? findEditorCommand(handlers.editorCommands, "file.new-scene")
    : undefined;
  const loadCommand = handlers.editorCommands
    ? findEditorCommand(handlers.editorCommands, "file.load")
    : undefined;
  const exportCommand = handlers.editorCommands
    ? findEditorCommand(handlers.editorCommands, "file.export")
    : undefined;
  const aiCommand = handlers.editorCommands
    ? findEditorCommand(handlers.editorCommands, "view.toggle-ai")
    : undefined;

  return {
    File: [
      newSceneCommand
        ? {
            label: newSceneCommand.label,
            shortcut: newSceneCommand.shortcut,
            // TASK-464: availability projects the catalog (engine
            // readiness) — same declaration the keyboard consults.
            disabled: !newSceneCommand.isAvailable(),
            title: newSceneCommand.isAvailable()
              ? undefined
              : `${newSceneCommand.label} — engine is still starting.`,
            disabledReason: newSceneCommand.isAvailable()
              ? undefined
              : "Engine starting",
            onClick: () => newSceneCommand.run(),
          }
        : {
            label: "New Scene",
            shortcut: "Ctrl+N",
            onClick: handlers.handleNewScene,
          },
      {
        label: "Save Scene",
        shortcut: "Ctrl+S",
        onClick: handlers.handleSave,
        testId: "save-btn",
      },
      {
        label: "Save Scene As…",
        shortcut: "Ctrl+Shift+S",
        onClick: handlers.handleSaveAs,
      },
      loadCommand
        ? {
            label: loadCommand.label,
            shortcut: loadCommand.shortcut,
            disabled: !loadCommand.isAvailable(),
            title: loadCommand.isAvailable()
              ? undefined
              : `${loadCommand.label} — engine is still starting.`,
            disabledReason: loadCommand.isAvailable()
              ? undefined
              : "Engine starting",
            onClick: () => loadCommand.run(),
            testId: "load-btn",
          }
        : {
            label: "Load Project",
            shortcut: "Ctrl+O",
            onClick: handlers.handleLoad,
            testId: "load-btn",
          },
      {
        // TASK-148: registered repo examples, opened through the same
        // sampleLoader mechanism as the Welcome Tour sample.
        label: "Open Demo-Plataformas Example",
        onClick: () => handlers.handleOpenSample("demo-plataformas"),
        testId: "open-demo-plataformas-btn",
      },
      {
        label: "Open Platformer-Minimal Example",
        onClick: () => handlers.handleOpenSample("platformer-minimal"),
        testId: "open-platformer-minimal-btn",
      },
      {
        // TASK-523: portable backup of the whole OPFS project (the
        // TASK-40 ADOPT zip), distinct from Export Rust (one scene's
        // generated code). Import validates before writing and
        // resolves dirty destination work through the guards.
        label: "Export Project Backup…",
        onClick: handlers.handleExportProjectBackup,
        disabled: !handlers.handleExportProjectBackup,
        ...handlerMissing(
          handlers.handleExportProjectBackup,
          "Export Project Backup",
        ),
        testId: "export-project-backup-btn",
      },
      {
        label: "Import Project Backup…",
        onClick: handlers.handleImportProjectBackup,
        disabled: !handlers.handleImportProjectBackup,
        ...handlerMissing(
          handlers.handleImportProjectBackup,
          "Import Project Backup",
        ),
        testId: "import-project-backup-btn",
      },
      {
        // TASK-83: lands on the World Workspace, whose empty state (or
        // toolbar) offers world creation — previously the workspace
        // entry was a dead end with no way to create a world.
        label: "New World…",
        onClick: handlers.handleOpenWorldWorkspace,
        testId: "menu-new-world",
      },
      separator(),
      // TASK-446: label/shortcut project the catalog; onClick stays
      // the AppShell handler, which captures the focus-return target
      // before opening the modal (the descriptor run is the plain
      // palette/keyboard open).
      {
        label: exportCommand ? exportCommand.label : "Export Rust…",
        shortcut: exportCommand ? exportCommand.shortcut : "Ctrl+E",
        // TASK-464: disabled projects the catalog availability;
        // the click route stays AppShell's focus-capturing handler.
        disabled: exportCommand ? !exportCommand.isAvailable() : undefined,
        title:
          exportCommand && !exportCommand.isAvailable()
            ? `${exportCommand.label} — engine is still starting.`
            : undefined,
        disabledReason:
          exportCommand && !exportCommand.isAvailable()
            ? "Engine starting"
            : undefined,
        onClick: handlers.handleExportRust,
        testId: "export-rs-btn",
      },
      // TASK-586: Build/Export Game prepare one precise revision
      // as a downloadable package plus the exact native commands
      // (editor-build-cli build/export). The page executes
      // nothing; the dialog says so. No shortcut: Ctrl+E stays
      // Export Rust above. Disabled in the running preview (the
      // package is prepared from the editing document).
      {
        label: "Build Game…",
        disabled:
          !handlers.handleOpenBuildExport || handlers.editorMode === "play",
        title:
          handlers.editorMode === "play"
            ? "Build Game — stop the integrated preview first; the package is prepared from the editing document"
            : undefined,
        disabledReason:
          handlers.editorMode === "play" ? "Stop preview first" : undefined,
        onClick: () => handlers.handleOpenBuildExport?.("build"),
        testId: "menu-item-build-game",
      },
      {
        label: "Export Game…",
        disabled:
          !handlers.handleOpenBuildExport || handlers.editorMode === "play",
        title:
          handlers.editorMode === "play"
            ? "Export Game — stop the integrated preview first; the package is prepared from the editing document"
            : undefined,
        disabledReason:
          handlers.editorMode === "play" ? "Stop preview first" : undefined,
        onClick: () => handlers.handleOpenBuildExport?.("export"),
        testId: "menu-item-export-game",
      },
      // TASK-91: "Quit (browser)" removed. A browser tab has no real
      // quit action to offer, so the item used to sit permanently
      // disabled with no explanation. Honest absence beats dead
      // decoration (TASK-89 precedent).
    ],
    Edit: [
      // TASK-45: Undo/Redo project the shared descriptors when wired
      // (availability = active log can_undo/can_redo, so the items
      // are honestly disabled with nothing to undo/redo).
      undoCommand
        ? {
            label: undoCommand.label,
            shortcut: undoCommand.shortcut,
            disabled: !undoAvailable,
            title: undoAvailable
              ? undefined
              : `${undoCommand.label} — nothing to undo yet. Make an edit first.`,
            disabledReason: undoAvailable ? undefined : "Nothing to undo",
            onClick: () => undoCommand.run(),
            testId: "undo-btn",
          }
        : {
            label: "Undo",
            shortcut: "Ctrl+Z",
            onClick: handlers.handleUndo,
            testId: "undo-btn",
          },
      redoCommand
        ? {
            label: redoCommand.label,
            shortcut: redoCommand.shortcut,
            disabled: !redoAvailable,
            title: redoAvailable
              ? undefined
              : `${redoCommand.label} — nothing to redo yet. Make an edit first.`,
            disabledReason: redoAvailable ? undefined : "Nothing to redo",
            onClick: () => redoCommand.run(),
            testId: "redo-btn",
          }
        : {
            label: "Redo",
            shortcut: "Ctrl+Y / Ctrl+Shift+Z",
            onClick: handlers.handleRedo,
            testId: "redo-btn",
          },
      // TASK-89: Cut/Copy/Paste/Duplicate/Find removed. There is no
      // entity clipboard, duplicate-entity, or find backend anywhere in
      // the editor (verified by inventory 2026-12-13), so the items used
      // to sit permanently disabled with no explanation. Honest absence
      // beats dead decoration; re-add them when a real route exists.
      separator(),
      deleteCommand
        ? {
            label: deleteCommand.label,
            shortcut: deleteCommand.shortcut,
            disabled: !deleteAvailable,
            title: deleteAvailable
              ? undefined
              : `${deleteCommand.label} — select an entity first.`,
            disabledReason: deleteAvailable ? undefined : "No entity selected",
            onClick: () => deleteCommand.run(),
            testId: "menu-item-delete-entity",
          }
        : {
            label: "Delete",
            shortcut: "Del",
            disabled: !handlers.selectedEntityId,
            title: handlers.selectedEntityId
              ? undefined
              : "Delete — select an entity first.",
            disabledReason: handlers.selectedEntityId
              ? undefined
              : "No entity selected",
            onClick: handlers.handleDeleteEntity,
            testId: "menu-item-delete-entity",
          },
    ],
    View: [
      {
        label: "Toggle Assets",
        shortcut: "F6",
        onClick: handlers.handleToggleLeftDock,
        disabled: !handlers.handleToggleLeftDock,
        ...handlerMissing(handlers.handleToggleLeftDock, "Toggle Assets"),
        testId: "menu-toggle-assets",
      },
      {
        label: "Toggle Outline",
        shortcut: "F8",
        onClick: handlers.handleToggleOutlineDock,
        disabled: !handlers.handleToggleOutlineDock,
        ...handlerMissing(handlers.handleToggleOutlineDock, "Toggle Outline"),
        testId: "menu-toggle-outline",
      },
      {
        label: "Toggle Properties",
        shortcut: "Shift+F8",
        onClick: handlers.handleTogglePropertiesDock,
        disabled: !handlers.handleTogglePropertiesDock,
        ...handlerMissing(
          handlers.handleTogglePropertiesDock,
          "Toggle Properties",
        ),
        testId: "menu-toggle-properties",
      },
      {
        // TASK-91: wired to the real bottom-dock toggle — the same
        // dock.toggleBottom() the F7 shortcut already drives
        // (useKeyboardShortcuts), so the menu item and the key agree.
        label: "Toggle Tools",
        shortcut: "F7",
        onClick: handlers.handleToggleBottomDock,
        disabled: !handlers.handleToggleBottomDock,
        ...handlerMissing(handlers.handleToggleBottomDock, "Toggle Tools"),
        testId: "menu-toggle-tools",
      },
      separator(),
      {
        label: "Fullscreen Viewport",
        shortcut: "F9",
        onClick: handlers.handleToggleFullscreen,
        disabled: !handlers.handleToggleFullscreen,
        ...handlerMissing(handlers.handleToggleFullscreen, "Fullscreen"),
        testId: "menu-fullscreen",
      },
      separator(),
      {
        label: "Reset Layout",
        onClick: handlers.handleResetLayout,
        disabled: !handlers.handleResetLayout,
        ...handlerMissing(handlers.handleResetLayout, "Reset Layout"),
        testId: "menu-reset-layout",
      },
      separator(),
      // ── World Workspace (ADR-0037 Slice 3 T3.8) ───────────────────────
      {
        label: "World Workspace",
        shortcut: "F10",
        onClick: handlers.handleOpenWorldWorkspace,
        testId: "menu-world-workspace",
      },
      // ── Workspace presets (v0.81 Tier 1b) ──────────────────────────────
      // Built-in layouts target common game genres (2D Platformer, Top-Down
      // RPG, FPS) plus a Minimal layout for full-screen preview.
      // `handleApplyPreset` / `handleSaveWorkspacePreset` are wired by
      // App.tsx → useDockResize so the layout actually shifts; the menu
      // itself just dispatch the click.
      {
        label: "Workspace",
        submenu: [
          {
            label: "Default",
            onClick: () => handlers.handleApplyPreset?.("default"),
            testId: "menu-preset-default",
          },
          {
            label: "2D Platformer",
            onClick: () => handlers.handleApplyPreset?.("2d-platformer"),
            testId: "menu-preset-2d-platformer",
          },
          {
            label: "Top-Down RPG",
            onClick: () => handlers.handleApplyPreset?.("top-down-rpg"),
            testId: "menu-preset-top-down-rpg",
          },
          {
            label: "FPS",
            onClick: () => handlers.handleApplyPreset?.("fps"),
            testId: "menu-preset-fps",
          },
          {
            label: "Minimal",
            onClick: () => handlers.handleApplyPreset?.("minimal"),
            testId: "menu-preset-minimal",
          },
          { label: "", separator: true },
          {
            label: "Save Current as Preset…",
            onClick: handlers.handleSaveWorkspacePreset,
            disabled: !handlers.handleSaveWorkspacePreset,
            ...handlerMissing(
              handlers.handleSaveWorkspacePreset,
              "Save Current as Preset",
            ),
            testId: "menu-preset-save",
          },
        ],
        testId: "menu-view-workspace",
      },
      {
        label: "Theme",
        submenu: [
          { label: "Dark", onClick: () => handlers.setTheme("dark") },
          { label: "Light", onClick: () => handlers.setTheme("light") },
        ],
      },
    ],
    Tools: [
      aiCommand
        ? {
            label: aiCommand.label,
            shortcut: aiCommand.shortcut,
            disabled: !aiCommand.isAvailable(),
            title: aiCommand.isAvailable()
              ? undefined
              : `${aiCommand.label} — engine is still starting.`,
            disabledReason: aiCommand.isAvailable()
              ? undefined
              : "Engine starting",
            onClick: () => aiCommand.run(),
          }
        : {
            label: "AI Assistant",
            shortcut: "Ctrl+Shift+A",
            onClick: handlers.handleToggleAI,
          },
      {
        label: "Validation Center",
        onClick: handlers.handleToggleValidationCenter,
      },
      {
        label: "Schema Authoring",
        onClick: openSchemaAuthoring,
        testId: "menu-item-schema-authoring",
      },
      {
        label: "Tileset Panel",
        onClick: handlers.handleToggleTileset,
        testId: "menu-item-tileset-panel",
      },
      {
        label: "Auto Layer Panel",
        onClick: handlers.handleToggleAutoLayer,
      },
      studioMenuItem(
        "Rigging & Animation Studio",
        handlers.handleToggleRigStudio,
        "menu-item-rig-studio",
        // TASK-758: advertised keyboard entry into the full-window Rig
        // studio from Scene (consumed by useKeyboardShortcuts; the
        // cheat sheet reads the same menu catalog).
        "Ctrl+Shift+G",
      ),
      studioMenuItem(
        "Atlas Studio",
        handlers.handleToggleAtlasStudio,
        "menu-item-atlas-studio",
      ),
      studioMenuItem(
        "Sprite Studio",
        handlers.handleToggleSpriteStudio,
        "menu-item-sprite-studio",
      ),
      studioMenuItem(
        "Sonido Studio",
        handlers.handleToggleSoundStudio,
        "menu-item-sound-studio",
      ),
      studioMenuItem(
        "Colisiones Studio",
        handlers.handleTogglePhysicsStudio,
        "menu-item-physics-studio",
      ),
      studioMenuItem(
        "Iluminación Studio",
        handlers.handleToggleIlluminationStudio,
        "menu-item-illumination-studio",
      ),
      studioMenuItem(
        "Localización HUD",
        handlers.handleToggleLocalizationStudio,
        "menu-item-localization-studio",
      ),
      studioMenuItem(
        "Flujo de menú y pausa",
        handlers.handleToggleScreenFlowStudio,
        "menu-item-screen-flow-studio",
      ),
      separator(),
      {
        label: "Logic Editor",
        disabled: !sceneMode,
        title: sceneMode
          ? undefined
          : "Logic Editor — only available in Scene mode. Switch to Scene to open it.",
        disabledReason: sceneMode ? undefined : "Scene mode only",
        onClick: handlers.handleOpenLogic,
        testId: "menu-item-logic-editor",
      },
      {
        label: "Code Editor",
        disabled: !sceneMode,
        title: sceneMode
          ? undefined
          : "Code Editor — only available in Scene mode. Switch to Scene to open it.",
        disabledReason: sceneMode ? undefined : "Scene mode only",
        onClick: handlers.handleOpenCode,
        testId: "menu-item-code-editor",
      },
      separator(),
      {
        label: "Project Asset Browser",
        onClick: openProjectAssetBrowser,
        testId: "menu-item-project-asset-browser",
      },
    ],
    Run: [
      {
        label: handlers.editorMode === "play" ? "Stop" : "Play",
        shortcut: "Ctrl+P",
        onClick: handlers.handleTogglePlay,
        testId: handlers.editorMode === "play" ? "stop-btn" : "play-btn",
      },
      // TASK-581: native window via explicit package + CLI. The
      // page launches nothing; the dialog downloads the package
      // and shows the exact `play-window` command. Disabled in
      // the running preview (the package is prepared from the
      // editing document, so Stop first) and on unwired surfaces.
      {
        label: "Play in Native Window — Current Scene",
        disabled:
          !handlers.handleOpenPlayWindow || handlers.editorMode === "play",
        title:
          handlers.editorMode === "play"
            ? "Play in Native Window — stop the integrated preview first; the package is prepared from the editing document"
            : undefined,
        disabledReason:
          handlers.editorMode === "play" ? "Stop preview first" : undefined,
        onClick: () => handlers.handleOpenPlayWindow?.("current-scene"),
        testId: "menu-item-play-window-current-scene",
      },
      {
        label: "Play in Native Window — Project from Start",
        disabled:
          !handlers.handleOpenPlayWindow || handlers.editorMode === "play",
        title:
          handlers.editorMode === "play"
            ? "Play in Native Window — stop the integrated preview first; the package is prepared from the editing document"
            : undefined,
        disabledReason:
          handlers.editorMode === "play" ? "Stop preview first" : undefined,
        onClick: () => handlers.handleOpenPlayWindow?.("project-start"),
        testId: "menu-item-play-window-project-start",
      },
      // TASK-91: Pause/Step removed. There is no global preview
      // pause/step in the bridge — only enter/exit play mode
      // (EditorGateway/engine-bridge) plus per-entity animation-clip
      // pause/resume/seek, which already lives in the Inspector clip
      // section. Without a real session-level route the items only
      // ever sat disabled, so honest absence wins (TASK-89 precedent).
    ],
    Help: [
      {
        label: "Cheat Sheet",
        shortcut: "?",
        onClick: handlers.handleOpenCheatSheet,
      },
      { label: "About", onClick: handlers.handleAbout },
      { label: "Welcome Tour", onClick: handlers.handleWelcomeTour },
    ],
  };
}

/**
 * TASK-443: how a menu came to be open. The opening cause arbitrates
 * focus: click/keyboard opens move focus into the menu; a hover switch
 * between menus never steals or moves keyboard focus.
 */
export type MenuOpenCause = "click" | "hover" | "keyboard" | "keyboard-last";

export interface MenuDropdownProps {
  label: string;
  items?: MenuItem[];
  children?: ReactNode;
  open: boolean;
  onOpen: (cause: MenuOpenCause) => void;
  onClose: () => void;
  testId: string;
  /** Bounding rect of the trigger button, used to position the portaled dropdown with position:fixed. */
  anchorRect?: DOMRect;
  /** TASK-443: true while any menu in the bar is open. Hover only ever
   * switches between menus (immediately, no timer); it never opens a
   * menu from the closed bar state. */
  anyMenuOpen?: boolean;
  /** TASK-443: cause of the current opening (see MenuOpenCause). */
  openCause?: MenuOpenCause;
  /** TASK-443: ArrowLeft/ArrowRight while open switches menus. */
  onNavigateMenu?: (direction: 1 | -1) => void;
  /** TASK-443: engine not ready yet. The trigger stays focusable and
   * signalled (aria-disabled) and activation reports the attempt via
   * onUnavailableAttempt instead of opening or dropping the click. */
  unavailable?: boolean;
  unavailableReason?: string;
  onUnavailableAttempt?: () => void;
}
