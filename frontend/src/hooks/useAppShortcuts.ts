/**
 * useAppShortcuts — wires the keyboard shortcut bus to the editor's
 * mode-aware handlers.
 *
 * The useKeyboardShortcuts call used to be a 25-line inline block in
 * AppInner that re-derived which handler each shortcut should call
 * based on the current editor mode. This hook keeps the same
 * derivation logic inside App.tsx's composition root but factors the
 * noise out.
 */
import { useKeyboardShortcuts } from "./useKeyboardShortcuts";
import {
  findEditorCommand,
  type EditorCommandDescriptor,
} from "../commands/editorCommands";
import type { EditorMode } from "../components/MenuBar";
import type { SceneHandlers } from "./useSceneHandlers";

export interface AppShortcutsInputs {
  editorMode: EditorMode;
  handlers: SceneHandlers;
  selectedIds: Set<string>;
  selectedEntityId: string | null;
  logState: {
    dirty?: boolean;
    size: number;
    can_undo: boolean;
    can_redo: boolean;
    cursor: number;
  };
  assetLogState: {
    dirty?: boolean;
    size: number;
    can_undo: boolean;
    can_redo: boolean;
    cursor: number;
  };
  setCommandPaletteOpen: (open: boolean) => void;
  setCheatSheetOpen: (open: boolean) => void;
  setRenameRequestTick: (tick: number | ((t: number) => number)) => void;
  fitToContent: () => void;
  dock: {
    toggleBottom: () => void;
    toggleLeft: () => void;
    toggleOutline: () => void;
    toggleProperties: () => void;
  };
  fullscreen: { toggle: () => void };
  /**
   * TASK-45: shared semantic commands. When supplied, undo/redo/
   * delete shortcuts invoke the descriptors (same use case, same
   * availability policy as menu/palette) instead of re-deriving
   * the mode branch here. Key matching stays in
   * `useKeyboardShortcuts`. Absent = legacy per-handler wiring.
   */
  editorCommands?: readonly EditorCommandDescriptor[];
}

export function useAppShortcuts({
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
}: AppShortcutsInputs): void {
  // TASK-45: descriptor lookups (undefined when not wired, e.g.
  // standalone renders). The keyboard router still owns key
  // matching and its logState guard; the descriptor `run` applies
  // the same availability policy a second time, harmlessly.
  const undoCommand = editorCommands
    ? findEditorCommand(editorCommands, "edit.undo")
    : undefined;
  const redoCommand = editorCommands
    ? findEditorCommand(editorCommands, "edit.redo")
    : undefined;
  const deleteCommand = editorCommands
    ? findEditorCommand(editorCommands, "edit.delete")
    : undefined;
  // TASK-446: File/View chords wired through the same descriptors
  // the menus announce (legacy handler fallback when unwired). Export
  // has no SceneHandlers entry — the catalog run is its only route.
  const newSceneCommand = editorCommands
    ? findEditorCommand(editorCommands, "file.new-scene")
    : undefined;
  const loadCommand = editorCommands
    ? findEditorCommand(editorCommands, "file.load")
    : undefined;
  const exportCommand = editorCommands
    ? findEditorCommand(editorCommands, "file.export")
    : undefined;
  const aiCommand = editorCommands
    ? findEditorCommand(editorCommands, "view.toggle-ai")
    : undefined;
  const newEntityCommand = editorCommands
    ? findEditorCommand(editorCommands, "edit.new-entity")
    : undefined;
  useKeyboardShortcuts({
    enabled: editorMode !== "play",
    onUndo:
      undoCommand?.run ??
      (editorMode === "scene" ? handlers.handleUndo : handlers.handleAssetUndo),
    onRedo:
      redoCommand?.run ??
      (editorMode === "scene" ? handlers.handleRedo : handlers.handleAssetRedo),
    // v0.82 P2 (ADR-0025): route Delete/Backspace through the multi-
    // delete sink when more than one id is selected. The hook keeps
    // a single-id fallback for the legacy single-select flow.
    // TASK-45: with a descriptor wired, both sinks delegate to its
    // `run(target)` — the batch-vs-single policy lives there.
    onDeleteEntities: deleteCommand
      ? (ids) => deleteCommand.run(ids[0])
      : editorMode === "scene" && selectedIds.size > 1
        ? (ids) => void handlers.handleDeleteEntities(ids)
        : undefined,
    selectedIds,
    logState: editorMode === "scene" ? logState : assetLogState,
    selectedEntityId,
    onDeleteEntity: deleteCommand
      ? (id) => deleteCommand.run(id)
      : handlers.handleDeleteEntity,
    onCreateEntity: newEntityCommand
      ? () => newEntityCommand.run()
      : editorMode === "scene"
        ? handlers.handleCreateEntity
        : undefined,
    // TASK-446: Ctrl+N / Ctrl+E / Ctrl+O / Ctrl+Shift+A (File menu,
    // Tools menu). Same runs the catalog hands to menu and palette.
    onNewScene:
      newSceneCommand?.run ??
      (() => void handlers.handleNewScene(`scene_${Date.now()}`)),
    onLoad: loadCommand?.run ?? (() => void handlers.handleLoad()),
    onExportRust: exportCommand?.run,
    onToggleAI: aiCommand?.run ?? handlers.handleToggleAI,
    // TASK-357: Ctrl+S / Ctrl+Shift+S (advertised by the File menu
    // but previously unconsumed — silently dead). Mode routing
    // mirrors MenuBar's onSave in AppShell, except the scene path
    // uses the shortcut handler (direct save under the known scene
    // name, modal only when no registered scene is open). In code
    // mode CodeEditor owns Ctrl+S for the code file, so no wiring.
    onSave:
      editorMode === "code"
        ? undefined
        : editorMode === "asset-authoring"
          ? () => void handlers.handleAssetSave()
          : () => void handlers.handleSaveShortcut(),
    onSaveAs:
      editorMode === "code" || editorMode === "asset-authoring"
        ? undefined
        : handlers.handleSaveAs,
    // TASK-365: Ctrl+P (Run menu) and F10 (View menu) were
    // advertised but unconsumed. Play toggling goes through the
    // same handler as the menubar button; F10 through the guarded
    // world-workspace route. In play mode this hook is disabled
    // (above), so Ctrl+P starts play but does not stop it.
    onTogglePlay: handlers.handleTogglePlay,
    onOpenWorldWorkspace: handlers.handleOpenWorldWorkspace,
    onOpenCommandPalette: () => setCommandPaletteOpen(true),
    onOpenCheatSheet: () => setCheatSheetOpen(true),
    onRenameSelected: () => setRenameRequestTick((t) => t + 1),
    onFitViewport: () => fitToContent(),
    onToggleBottomDock: dock.toggleBottom,
    onToggleLeftDock: dock.toggleLeft,
    onToggleOutlineDock: dock.toggleOutline,
    onTogglePropertiesDock: dock.toggleProperties,
    onToggleFullscreen: fullscreen.toggle,
  });
}
