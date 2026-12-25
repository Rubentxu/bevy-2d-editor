/**
 * TASK-45 — semantic command catalog for scene edit actions.
 * TASK-446 — extended with the File/View actions whose chords the
 * menus announced but no keyboard handler consumed (New Scene
 * Ctrl+N, Load Project Ctrl+O, Export Rust Ctrl+E, AI Assistant
 * Ctrl+Shift+A) plus edit.new-entity, so menu, palette, cheat sheet
 * and keyboard project one label + shortcut declaration each.
 *
 * One descriptor per migrated action declares, in a single place:
 * the stable id, the user-visible label, the keyboard shortcut
 * (display form, plus accepted alternates), the availability
 * policy and the typed use-case invocation.
 *
 * Surfaces project the descriptor instead of re-declaring it:
 * - menu      (`data/menus.ts`): label + shortcut + disabled
 * - palette   (`useAppCommandPalette`): id + label + shortcut + run
 * - shortcut  (`useAppShortcuts`): run (key matching stays in
 *   `useKeyboardShortcuts`, which is a key router, not a registry)
 * - context   (`HierarchyPanel` right-click menu): label + run(target)
 * - cheat sheet: entries derived from label + shortcuts
 *
 * This is deliberately NOT a generic command engine: there is no
 * registry, no dynamic registration and no dispatch by string.
 * `buildEditorCommands` returns the concrete, closed list of
 * migrated commands built from the current editor dependencies.
 * Non-migrated palette/menu entries keep their existing wiring
 * until they are migrated one action at a time.
 *
 * TASK-28 note: no mode-switch command lives here. Document
 * navigation keeps going through the guarded
 * `handleActivateDocumentTab` / `requestMode` use cases, never
 * through a catalog shortcut to a raw mode setter.
 */
import type { EditorMode } from "../components/MenuBar";
import type { SceneHandlers } from "../hooks/useSceneHandlers";

export type EditorCommandId =
  | "edit.delete"
  | "edit.undo"
  | "edit.redo"
  | "edit.new-entity"
  | "file.new-scene"
  | "file.load"
  | "file.export"
  | "view.toggle-ai";

export interface EditorCommandDescriptor {
  /** Stable id, shared by palette, global search and tests. */
  readonly id: EditorCommandId;
  /** Single source of truth for the user-visible label. */
  readonly label: string;
  readonly group: "Edit" | "File" | "View";
  /** Primary shortcut, display form (e.g. "Ctrl+Z", "Del"). */
  readonly shortcut?: string;
  /** Other accepted bindings (e.g. Ctrl+Y for redo), display form. */
  readonly alternateShortcuts?: readonly string[];
  /**
   * Availability policy for selection/history driven surfaces
   * (menu disabled state, shortcut guard). The palette lists every
   * command regardless and relies on `run` no-oping when the
   * command is unavailable, matching its previous behaviour.
   */
  isAvailable: () => boolean;
  /**
   * The typed use case. `targetEntityId` is only meaningful for
   * `edit.delete` when invoked from a context surface: a target
   * outside the current selection deletes just that entity; a
   * target inside a multi-selection deletes the whole selection.
   * Without a target, the current selection is deleted (batch
   * when more than one entity is selected, ADR-0025).
   */
  run: (targetEntityId?: string) => void;
}

interface LogAvailability {
  can_undo: boolean;
  can_redo: boolean;
}

export interface EditorCommandDeps {
  editorMode: EditorMode;
  selectedEntityId: string | null;
  selectedIds: Set<string>;
  /** Scene operation log (undo/redo availability in scene mode). */
  logState: LogAvailability;
  /** Asset operation log (undo/redo availability in other modes). */
  assetLogState: LogAvailability;
  handlers: Pick<
    SceneHandlers,
    | "handleUndo"
    | "handleRedo"
    | "handleAssetUndo"
    | "handleAssetRedo"
    | "handleDeleteEntity"
    | "handleDeleteEntities"
    | "handleNewScene"
    | "handleLoad"
    | "handleToggleAI"
    | "handleCreateEntity"
  >;
  /** TASK-446: opens the Export Rust modal (palette/keyboard route). */
  onExportRust: () => void;
}

/**
 * Build the closed list of migrated descriptors from the current
 * editor state. Availability and invocation close over the deps,
 * so callers memoise this like any other derived catalog.
 */
export function buildEditorCommands(
  deps: EditorCommandDeps,
): EditorCommandDescriptor[] {
  const { editorMode, selectedEntityId, selectedIds, handlers } = deps;
  // Same mode branch the palette, menu and shortcuts used before
  // TASK-45: scene log in scene mode, asset log everywhere else.
  const sceneMode = editorMode === "scene";
  const activeLog = sceneMode ? deps.logState : deps.assetLogState;

  const runDelete = (targetEntityId?: string): void => {
    if (targetEntityId && !selectedIds.has(targetEntityId)) {
      void handlers.handleDeleteEntity(targetEntityId);
      return;
    }
    if (selectedIds.size > 1) {
      void handlers.handleDeleteEntities([...selectedIds]);
      return;
    }
    if (selectedEntityId) {
      void handlers.handleDeleteEntity(selectedEntityId);
    }
  };

  return [
    {
      id: "edit.delete",
      label: "Delete Selection",
      group: "Edit",
      shortcut: "Del",
      alternateShortcuts: ["Backspace"],
      isAvailable: () => selectedEntityId !== null || selectedIds.size > 0,
      run: runDelete,
    },
    {
      id: "edit.undo",
      label: "Undo",
      group: "Edit",
      shortcut: "Ctrl+Z",
      isAvailable: () => activeLog.can_undo,
      run: () => {
        if (!activeLog.can_undo) return;
        if (sceneMode) void handlers.handleUndo();
        else void handlers.handleAssetUndo();
      },
    },
    {
      id: "edit.redo",
      label: "Redo",
      group: "Edit",
      shortcut: "Ctrl+Shift+Z",
      alternateShortcuts: ["Ctrl+Y"],
      isAvailable: () => activeLog.can_redo,
      run: () => {
        if (!activeLog.can_redo) return;
        if (sceneMode) void handlers.handleRedo();
        else void handlers.handleAssetRedo();
      },
    },
    // TASK-446: one term for entity creation — the Hierarchy buttons
    // read "+ Add Entity (N)", so the catalog label is "Add Entity".
    {
      id: "edit.new-entity",
      label: "Add Entity",
      group: "Edit",
      shortcut: "N",
      isAvailable: () => sceneMode,
      run: () => {
        if (sceneMode) void handlers.handleCreateEntity();
      },
    },
    {
      id: "file.new-scene",
      label: "New Scene",
      group: "File",
      shortcut: "Ctrl+N",
      isAvailable: () => true,
      run: () => {
        void handlers.handleNewScene(`scene_${Date.now()}`);
      },
    },
    {
      id: "file.load",
      label: "Load Project",
      group: "File",
      shortcut: "Ctrl+O",
      isAvailable: () => true,
      run: () => {
        void handlers.handleLoad();
      },
    },
    {
      id: "file.export",
      label: "Export Rust…",
      group: "File",
      shortcut: "Ctrl+E",
      isAvailable: () => true,
      run: () => deps.onExportRust(),
    },
    {
      id: "view.toggle-ai",
      label: "AI Assistant",
      group: "View",
      shortcut: "Ctrl+Shift+A",
      isAvailable: () => true,
      run: () => handlers.handleToggleAI(),
    },
  ];
}

export function findEditorCommand(
  commands: readonly EditorCommandDescriptor[],
  id: EditorCommandId,
): EditorCommandDescriptor | undefined {
  return commands.find((c) => c.id === id);
}
