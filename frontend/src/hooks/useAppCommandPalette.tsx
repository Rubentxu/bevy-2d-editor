/**
 * useAppCommandPalette — builds the Command Palette and Cheat Sheet catalogs
 * plus the cross-window command executor used by Global Search.
 *
 * The paletteCommands / serializablePaletteItems / executeCommandById /
 * cheatSheetGroups quartet used to be two useMemos + one useCallback in
 * AppInner (lines 1127–1471 of the pre-refactor App.tsx). They were lifted
 * into this hook so App.tsx stays under the ≤600 line composition-root
 * target.
 *
 * The hook is *behaviour-preserving*: every command calls the exact
 * handler the original code did, no stubs, no console-and-forget.
 */
import { useCallback, useMemo } from "react";
import type { PaletteCommand } from "../components/CommandPalette";
import type {
  ShortcutGroup as CheatSheetGroup,
  ShortcutEntry,
} from "../components/CheatSheet";
import type { EditorMode } from "../components/MenuBar";
import {
  buildEditorCommands,
  type EditorCommandDescriptor,
} from "../commands/editorCommands";
import {
  createMenuConfig,
  type MenuHandlers,
  type MenuItem,
} from "../data/menus";
import {
  formatShortcutForPlatform,
  primaryModifierLabel,
  splitShortcutForPlatform,
} from "../utils/platformShortcuts";
import type { SceneHandlers } from "./useSceneHandlers";

export interface CommandPaletteApi {
  paletteCommands: PaletteCommand[];
  serializablePaletteItems: {
    id: string;
    label: string;
    shortcut?: string;
    group: string;
  }[];
  executeCommandById: (commandId: string) => void;
  cheatSheetGroups: CheatSheetGroup[];
  /** TASK-45: migrated semantic commands shared by every surface. */
  editorCommands: EditorCommandDescriptor[];
}

export interface CommandPaletteInputs {
  editorMode: EditorMode;
  selectedEntityId: string | null;
  /** TASK-45: full selection, for the delete availability/batch policy. */
  selectedIds: Set<string>;
  /** TASK-45: scene log, for undo/redo availability in scene mode. */
  logState: { can_undo: boolean; can_redo: boolean };
  /** TASK-45: asset log, for undo/redo availability in other modes. */
  assetLogState: { can_undo: boolean; can_redo: boolean };
  handlers: SceneHandlers;
  setExportRustOpen: (open: boolean) => void;
  setCheatSheetOpen: (open: boolean) => void;
  setRenameRequestTick: (tick: number | ((t: number) => number)) => void;
  fitToContent: () => void;
  resetViewport: () => void;
}

/** TASK-45: cheat-sheet rows derived from a descriptor. */
function cheatEntries(cmd: EditorCommandDescriptor): ShortcutEntry[] {
  const shortcuts = [cmd.shortcut, ...(cmd.alternateShortcuts ?? [])].filter(
    (s): s is string => Boolean(s),
  );
  return shortcuts.map((s, i) => ({
    // TASK-365: project the canonical Ctrl form onto the platform
    // (Cmd on macOS) — the handler accepts either modifier.
    keys: splitShortcutForPlatform(s),
    label: i === 0 ? cmd.label : `${cmd.label} (alternate)`,
  }));
}

/**
 * TASK-365: cheat-sheet rows derived from the menu catalog. The
 * real menu config is built with no-op handlers (only labels and
 * shortcut strings are read; no onClick is ever invoked here) and
 * walked recursively, so the sheet teaches exactly what the menus
 * teach — Ctrl+S, Ctrl+P, F6–F10 included — instead of a parallel
 * hand list that drifts from them.
 */
function menuShortcutRows(
  editorMode: EditorMode,
  selectedEntityId: string | null,
  editorCommands: readonly EditorCommandDescriptor[],
): { group: string; label: string; shortcut: string }[] {
  const noop = () => {};
  const handlers: MenuHandlers = {
    handleNewScene: noop,
    handleSave: noop,
    handleSaveAs: noop,
    handleLoad: noop,
    handleOpenSample: noop,
    handleExportRust: noop,
    handleUndo: noop,
    handleRedo: noop,
    handleDeleteEntity: noop,
    handleToggleAI: noop,
    handleToggleValidationCenter: noop,
    handleToggleTileset: noop,
    handleToggleAutoLayer: noop,
    handleOpenLogic: noop,
    handleOpenCode: noop,
    handleTogglePlay: noop,
    handleOpenCheatSheet: noop,
    handleWelcomeTour: noop,
    handleAbout: noop,
    handleOpenWorldWorkspace: noop,
    setTheme: noop,
    selectedEntityId,
    editorMode,
    editorCommands,
  };
  const groupByMenu: Record<string, string> = {
    File: "File",
    Edit: "Editing",
    View: "View",
    Tools: "Tools",
    Run: "Play",
    Help: "General",
  };
  const rows: { group: string; label: string; shortcut: string }[] = [];
  const walk = (items: MenuItem[], group: string) => {
    for (const item of items) {
      if (item.shortcut && !item.separator) {
        // Legacy alternates arrive as one "A / B" display string.
        for (const part of item.shortcut.split(" / ")) {
          rows.push({ group, label: item.label, shortcut: part.trim() });
        }
      }
      if (item.submenu) walk(item.submenu, group);
    }
  };
  for (const [menuLabel, items] of Object.entries(createMenuConfig(handlers))) {
    walk(items, groupByMenu[menuLabel] ?? menuLabel);
  }
  return rows;
}

export function useAppCommandPalette({
  editorMode,
  selectedEntityId,
  selectedIds,
  logState,
  assetLogState,
  handlers,
  setExportRustOpen,
  setCheatSheetOpen,
  setRenameRequestTick,
  fitToContent,
  resetViewport,
}: CommandPaletteInputs): CommandPaletteApi {
  // TASK-45: the migrated semantic commands. Menu, palette,
  // shortcuts, cheat sheet and the hierarchy context menu all
  // project these descriptors; the rest of the palette keeps its
  // per-entry wiring until migrated one action at a time.
  const editorCommands = useMemo<EditorCommandDescriptor[]>(
    () =>
      buildEditorCommands({
        editorMode,
        selectedEntityId,
        selectedIds,
        logState,
        assetLogState,
        handlers,
      }),
    [
      editorMode,
      selectedEntityId,
      selectedIds,
      logState,
      assetLogState,
      handlers.handleUndo,
      handlers.handleRedo,
      handlers.handleAssetUndo,
      handlers.handleAssetRedo,
      handlers.handleDeleteEntity,
      handlers.handleDeleteEntities,
    ],
  );
  const [deleteCommand, undoCommand, redoCommand] = editorCommands;
  // ── Command palette catalog (Phase 3.2) ───────────────────────────────────
  // Static list of >15 commands wired to existing App handlers. Built
  // every render but only when one of the dependencies changes (the
  // handlers are useCallback-wrapped so identity is stable).
  const paletteCommands = useMemo<PaletteCommand[]>(
    () => [
      // File
      {
        id: "file.save",
        label: "Save Scene",
        // TASK-365: platform-projected display (Cmd+S on macOS).
        shortcut: formatShortcutForPlatform("Ctrl+S"),
        group: "File",
        action: handlers.handleSave,
      },
      {
        id: "file.load",
        label: "Load Project",
        group: "File",
        action: handlers.handleLoad,
      },
      {
        // TASK-148: registered repo examples via the sampleLoader.
        id: "file.open-demo-plataformas",
        label: "Open Demo-Plataformas Example",
        group: "File",
        action: () => handlers.handleOpenSample("demo-plataformas"),
      },
      {
        id: "file.open-platformer-minimal",
        label: "Open Platformer-Minimal Example",
        group: "File",
        action: () => handlers.handleOpenSample("platformer-minimal"),
      },
      {
        id: "file.export",
        label: "Export Rust",
        group: "File",
        action: () => setExportRustOpen(true),
      },
      {
        id: "file.new-scene",
        label: "New Scene",
        group: "File",
        action: () => handlers.handleNewScene(`scene_${Date.now()}`),
      },
      // Edit
      // TASK-45: migrated commands project the shared descriptor.
      {
        id: undoCommand.id,
        label: undoCommand.label,
        shortcut: undoCommand.shortcut
          ? formatShortcutForPlatform(undoCommand.shortcut)
          : undefined,
        group: undoCommand.group,
        action: () => undoCommand.run(),
      },
      {
        id: redoCommand.id,
        label: redoCommand.label,
        shortcut: redoCommand.shortcut
          ? formatShortcutForPlatform(redoCommand.shortcut)
          : undefined,
        group: redoCommand.group,
        action: () => redoCommand.run(),
      },
      {
        id: deleteCommand.id,
        label: deleteCommand.label,
        shortcut: deleteCommand.shortcut
          ? formatShortcutForPlatform(deleteCommand.shortcut)
          : undefined,
        group: deleteCommand.group,
        action: () => deleteCommand.run(),
      },
      {
        id: "edit.new-entity",
        label: "New Entity",
        shortcut: "N",
        group: "Edit",
        action: () => {
          if (editorMode === "scene") void handlers.handleCreateEntity();
        },
      },
      {
        id: "edit.rename",
        label: "Rename Selected",
        shortcut: "F2",
        group: "Edit",
        action: () => setRenameRequestTick((t) => t + 1),
      },
      // View
      {
        id: "view.toggle-ai",
        label: "Toggle AI Panel",
        group: "View",
        action: handlers.handleToggleAI,
      },
      {
        id: "view.toggle-validation",
        label: "Toggle Validation Center",
        group: "View",
        action: handlers.handleToggleValidationCenter,
      },
      {
        id: "view.toggle-tileset",
        label: "Toggle Tileset",
        group: "View",
        // TASK-95 (F6): not offered in the palette or Global Search.
        // The tileset painting surface mounts only in asset
        // authoring (TASK-96); promising a scene-mode toggle here
        // was an inert command. The catalog entry stays so the
        // __executeCommand seam keeps resolving the id.
        paletteHidden: true,
        action: handlers.handleToggleTileset,
      },
      {
        id: "view.toggle-autolayer",
        label: "Toggle Auto Layer",
        group: "View",
        action: handlers.handleToggleAutoLayer,
      },
      {
        id: "view.reset-viewport",
        label: "Reset Viewport",
        group: "View",
        action: () => resetViewport(),
      },
      {
        id: "view.fit-viewport",
        label: "Fit Viewport",
        shortcut: "F",
        group: "View",
        action: () => fitToContent(),
      },
      {
        id: "view.open-logic",
        label: "Open Logic Editor",
        group: "View",
        action: handlers.handleOpenLogic,
      },
      {
        id: "view.open-code",
        label: "Open Code Editor",
        group: "View",
        action: handlers.handleOpenCode,
      },
      {
        id: "view.open-browser",
        label: "Open Project Browser",
        group: "View",
        // TASK-28: guarded request, not a raw mode switch (a dirty
        // code document defers behind the code guard).
        action: () => handlers.handleActivateDocumentTab("asset-authoring"),
      },
      // Assets
      {
        id: "assets.create",
        label: "Create Scene Asset",
        group: "Assets",
        action: () =>
          handlers.handleAssetCreate(`asset_${Date.now()}`, "actor"),
      },
      // Play
      {
        id: "play.toggle",
        label: "Play / Stop",
        // TASK-365: the Run menu teaches Ctrl+P; the palette (and
        // through it the cheat sheet) now declares the same after
        // wiring the key in useKeyboardShortcuts.
        shortcut: formatShortcutForPlatform("Ctrl+P"),
        group: "Play",
        action: handlers.handleTogglePlay,
      },
      // Help
      {
        id: "help.cheatsheet",
        label: "Show Cheat Sheet",
        shortcut: "?",
        group: "Help",
        action: () => setCheatSheetOpen(true),
      },
    ],
    [
      editorMode,
      editorCommands,
      handlers.handleSave,
      handlers.handleLoad,
      handlers.handleOpenSample,
      handlers.handleNewScene,
      handlers.handleCreateEntity,
      handlers.handleToggleAI,
      handlers.handleToggleValidationCenter,
      handlers.handleToggleTileset,
      handlers.handleToggleAutoLayer,
      resetViewport,
      fitToContent,
      handlers.handleOpenLogic,
      handlers.handleOpenCode,
      handlers.handleAssetCreate,
      handlers.handleTogglePlay,
      setExportRustOpen,
      setRenameRequestTick,
      setCheatSheetOpen,
      handlers.handleActivateDocumentTab,
    ],
  );

  // ── Command palette executor for Global Search (CRITICAL ISSUE 2) ──────────
  // Expose command palette items as search results via window.
  // The serializable command metadata (id, label, shortcut, group) is returned;
  // the actual action is dispatched via __executeCommand(commandId).
  const serializablePaletteItems = useMemo(() => {
    // TASK-95: paletteHidden commands are not offered anywhere.
    return paletteCommands
      .filter((cmd) => !cmd.paletteHidden)
      .map((cmd) => ({
        id: cmd.id,
        label: cmd.label,
        shortcut: cmd.shortcut,
        group: cmd.group,
      }));
  }, [paletteCommands]);

  // Command executor: looks up command by id and invokes its action.
  const executeCommandById = useCallback(
    (commandId: string) => {
      const cmd = paletteCommands.find((c) => c.id === commandId);
      if (cmd) {
        cmd.action();
      }
    },
    [paletteCommands],
  );

  // ── Cheat sheet shortcuts (Phase 3.3, TASK-365) ──────────────────────────
  // Generated from the catalogs that already feed the other surfaces
  // — the palette list above and the menu catalog (`data/menus.ts`
  // via `menuShortcutRows`), plus the TASK-45 descriptor alternates
  // the palette does not carry. Rows dedupe by platform-projected
  // shortcut, so a shortcut taught by both menu and palette appears
  // once. Hand rows remain only where no catalog declares the key:
  // the palette opener itself (a menubar button, not a palette
  // command), Escape (dialog/menu close contract), and the mouse
  // viewport gestures. There is deliberately no keyboard zoom row:
  // no zoom shortcut exists (wheel/buttons/segment only, TASK-364).
  // TASK-152 still holds: no Play *movement* is promised — the Play
  // group below is only the menu's Ctrl+P play/stop toggle.
  const cheatSheetGroups = useMemo<CheatSheetGroup[]>(() => {
    const seen = new Set<string>();
    const byGroup = new Map<string, ShortcutEntry[]>();
    const push = (group: string, entry: ShortcutEntry) => {
      const key = entry.keys.join("+");
      if (seen.has(key)) return;
      seen.add(key);
      const entries = byGroup.get(group) ?? [];
      entries.push(entry);
      byGroup.set(group, entries);
    };

    // General hand rows (no catalog declares these as commands).
    push("General", {
      keys: [primaryModifierLabel(), "K"],
      label: "Open command palette",
    });
    push("General", { keys: ["?"], label: "Open cheat sheet" });
    push("General", { keys: ["Escape"], label: "Close dialog or menu" });

    // Editing: descriptor rows first (primary + alternates, in order).
    for (const entry of [
      ...cheatEntries(undoCommand),
      ...cheatEntries(redoCommand),
      ...cheatEntries(deleteCommand),
    ]) {
      push("Editing", entry);
    }

    // Palette catalog: every command that declares a shortcut.
    const paletteGroupTitle: Record<string, string> = {
      File: "File",
      Edit: "Editing",
      View: "View",
      Play: "Play",
      Help: "General",
    };
    for (const cmd of paletteCommands) {
      if (!cmd.shortcut) continue;
      push(paletteGroupTitle[cmd.group] ?? cmd.group, {
        keys: splitShortcutForPlatform(cmd.shortcut),
        label: cmd.label,
      });
    }

    // Menu catalog: whatever the menus teach that the palette does
    // not carry (F6–F10 dock/fullscreen keys, Ctrl+P, File keys…).
    for (const row of menuShortcutRows(
      editorMode,
      selectedEntityId,
      editorCommands,
    )) {
      push(row.group, {
        keys: splitShortcutForPlatform(row.shortcut),
        label: row.label,
      });
    }

    // Viewport mouse gestures — truthful rows, no invented keys.
    push("Viewport", { keys: ["Wheel"], label: "Zoom around cursor" });
    push("Viewport", { keys: ["Space", "+ Drag"], label: "Pan canvas" });

    const order = [
      "General",
      "File",
      "Editing",
      "View",
      "Tools",
      "Play",
      "Viewport",
    ];
    return order
      .filter((title) => byGroup.has(title))
      .map((title) => ({ title, entries: byGroup.get(title) ?? [] }));
  }, [paletteCommands, editorCommands, editorMode, selectedEntityId]);

  return {
    paletteCommands,
    serializablePaletteItems,
    executeCommandById,
    cheatSheetGroups,
    editorCommands,
  };
}
