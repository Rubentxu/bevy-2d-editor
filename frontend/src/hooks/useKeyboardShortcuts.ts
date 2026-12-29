import { useEffect } from "react";

interface UseKeyboardShortcutsOptions {
  enabled?: boolean;
  onUndo: () => void;
  onRedo: () => void;
  logState: {
    can_undo: boolean;
    can_redo: boolean;
  };
  selectedEntityId: string | null;
  onDeleteEntity: (id: string) => void;
  // v0.82 P2 (ADR-0025): optional multi-delete sink. When supplied and
  // more than one entity is selected, Delete/Backspace routes here
  // instead of `onDeleteEntity(selectedEntityId)` so the OperationLog
  // captures a single Batch entry.
  onDeleteEntities?: (ids: string[]) => void;
  selectedIds?: Set<string>;
  onCreateEntity?: () => void;
  // Phase 3 — additional shortcuts (Ctrl+K, ?, F2, F). Handlers are
  // optional so the hook stays compatible with phases that haven't
  // mounted CommandPalette / CheatSheet yet.
  onOpenCommandPalette?: () => void;
  onOpenCheatSheet?: () => void;
  // TASK-357: Ctrl/Cmd+S (Save) and Ctrl/Cmd+Shift+S (Save As…),
  // advertised by the File menu. Wired by useAppShortcuts; absent
  // in code mode where CodeEditor owns Ctrl+S for the file.
  onSave?: () => void;
  onSaveAs?: () => void;
  // TASK-365: Ctrl/Cmd+P (Play/Stop, Run menu) and F10 (World
  // Workspace, View menu) — both advertised by the menus and the
  // cheat sheet but previously unconsumed by any handler.
  onTogglePlay?: () => void;
  onOpenWorldWorkspace?: () => void;
  onRenameSelected?: () => void;
  onFitViewport?: () => void;
  onToggleBottomDock?: () => void;
  // Phase E — F-keys for dock toggles + fullscreen viewport.
  onToggleLeftDock?: () => void;
  onToggleRightDock?: () => void;
  onToggleOutlineDock?: () => void;
  onTogglePropertiesDock?: () => void;
  onToggleFullscreen?: () => void;
  // TASK-446: Ctrl+N / Ctrl+E, Ctrl+O, Ctrl+Shift+A — chords the
  // menus announced but no handler consumed. Wired from the catalog
  // descriptors by useAppShortcuts; checked before the typing guard
  // like Ctrl+K/Ctrl+S (advertised global chords).
  onNewScene?: () => void;
  onExportRust?: () => void;
  onLoad?: () => void;
  onToggleAI?: () => void;
  // TASK-758: advertised chord into the full-window Rig studio
  // (Tools menu shortcut "Ctrl+Shift+G"; Scene only via the caller).
  onOpenRigStudio?: () => void;
}

/**
 * React hook for keyboard shortcuts.
 *
 * Phase 3 additions:
 *  - Ctrl/Cmd+K  → onOpenCommandPalette
 *  - Ctrl/Cmd+P  → onTogglePlay (TASK-365; starts play — the hook
 *    is disabled in play mode, so stopping stays on the button)
 *  - F10         → onOpenWorldWorkspace (TASK-365)
 *  - ?           → onOpenCheatSheet (Shift+/ on most layouts)
 *  - F2          → onRenameSelected (only if an entity is selected)
 *  - F           → onFitViewport
 *  - Ctrl/Cmd+N  → onNewScene, Ctrl/Cmd+E → onExportRust,
 *    Ctrl/Cmd+O  → onLoad, Ctrl/Cmd+Shift+A → onToggleAI (TASK-446)
 *
 * Modifier keys: Ctrl+Z, Ctrl+Y, Ctrl+Shift+Z (existing)
 * Bare keys: Delete, Backspace (delete selected); N (new entity, existing)
 *
 * Focus guard: shortcuts that are not advertised global chords
 * skip while the user is typing in an input/textarea/
 * contenteditable (rename input, palette search, etc.), so text
 * editing keeps its characters, Delete/Backspace and the classic
 * Ctrl+A/C/V/X. The advertised global chords above (Ctrl+K/S/P/
 * N/E/O, Ctrl+Shift+A) run before that guard by design.
 *
 * TASK-464 modifier policy: a chord fires only on its exact
 * declared modifier set — extra modifiers disqualify. Alt in
 * particular (Ctrl+Alt, incl. AltGr layouts) stays free for
 * OS/layout input unless a catalog descriptor explicitly
 * declares an Alt chord (none does today), so Ctrl+Alt+N never
 * triggers the Ctrl+N action. Ctrl or Cmd both count as the
 * primary modifier.
 */
export function useKeyboardShortcuts({
  enabled = true,
  onUndo,
  onRedo,
  logState,
  selectedEntityId,
  onDeleteEntity,
  onDeleteEntities,
  selectedIds,
  onCreateEntity,
  onOpenCommandPalette,
  onOpenCheatSheet,
  onSave,
  onSaveAs,
  onTogglePlay,
  onOpenWorldWorkspace,
  onRenameSelected,
  onFitViewport,
  onToggleBottomDock,
  onToggleLeftDock,
  onToggleRightDock,
  onToggleOutlineDock,
  onTogglePropertiesDock,
  onToggleFullscreen,
  onNewScene,
  onExportRust,
  onLoad,
  onToggleAI,
  onOpenRigStudio,
}: UseKeyboardShortcutsOptions) {
  useEffect(() => {
    if (!enabled) return;

    function handler(e: KeyboardEvent) {
      const target = e.target as HTMLElement;
      const modKey = e.metaKey || e.ctrlKey;
      // TASK-464: exact-modifier policy — Alt never matches a
      // declared chord (none declares Alt), so Ctrl+Alt (incl.
      // AltGr) is left to the OS/layout instead of firing the
      // Ctrl-only action underneath it.
      const hasAlt = e.altKey;

      // TASK-130 (F9): Ctrl/Cmd+K is the advertised global shortcut
      // for the command palette, so it must work from text inputs
      // too (e.g. focus in the Global Search input) — otherwise the
      // menu/cheat-sheet promise does not hold in that context. It
      // is checked BEFORE the typing guard below; every other
      // shortcut keeps skipping while the user is typing.
      if (
        modKey &&
        !hasAlt &&
        !e.shiftKey &&
        e.key.toLowerCase() === "k" &&
        onOpenCommandPalette
      ) {
        e.preventDefault();
        onOpenCommandPalette();
        return;
      }

      // TASK-357: Ctrl/Cmd+S / Ctrl/Cmd+Shift+S — like Ctrl+K, the
      // advertised save shortcuts must work from text inputs too
      // (renaming an entity, then Ctrl+S, must save — not silently
      // do nothing while the Dirty indicator stays on).
      if (
        modKey &&
        !hasAlt &&
        e.key.toLowerCase() === "s" &&
        (onSave || onSaveAs)
      ) {
        e.preventDefault();
        if (e.shiftKey) {
          onSaveAs?.();
        } else {
          onSave?.();
        }
        return;
      }

      // TASK-365: Ctrl/Cmd+P — advertised by the Run menu (and,
      // since TASK-365, the cheat sheet) but previously dead. Like
      // Ctrl+K/Ctrl+S it works from text inputs and blocks the
      // browser print dialog. Shift-modified chords are left alone.
      if (
        modKey &&
        !hasAlt &&
        !e.shiftKey &&
        e.key.toLowerCase() === "p" &&
        onTogglePlay
      ) {
        e.preventDefault();
        onTogglePlay();
        return;
      }

      // TASK-446: Ctrl+N (New Scene), Ctrl+E (Export Rust),
      // Ctrl+O (Load Project), Ctrl+Shift+A (AI Assistant) — all
      // advertised by the menus/cheat sheet but previously dead.
      // Like Ctrl+K/Ctrl+S they run before the typing guard.
      if (
        modKey &&
        !hasAlt &&
        !e.shiftKey &&
        e.key.toLowerCase() === "n" &&
        onNewScene
      ) {
        e.preventDefault();
        onNewScene();
        return;
      }
      if (
        modKey &&
        !hasAlt &&
        !e.shiftKey &&
        e.key.toLowerCase() === "e" &&
        onExportRust
      ) {
        e.preventDefault();
        onExportRust();
        return;
      }
      if (
        modKey &&
        !hasAlt &&
        !e.shiftKey &&
        e.key.toLowerCase() === "o" &&
        onLoad
      ) {
        e.preventDefault();
        onLoad();
        return;
      }
      if (
        modKey &&
        !hasAlt &&
        e.shiftKey &&
        e.key.toLowerCase() === "a" &&
        onToggleAI
      ) {
        e.preventDefault();
        onToggleAI();
        return;
      }
      // TASK-758: Ctrl/Cmd+Shift+G opens (or toggles) the full-window
      // Rigging & Animation Studio; advertised by the Tools menu and
      // the cheat sheet derived from it. Runs before the typing guard
      // like the other advertised global chords.
      if (
        modKey &&
        !hasAlt &&
        e.shiftKey &&
        e.key.toLowerCase() === "g" &&
        onOpenRigStudio
      ) {
        e.preventDefault();
        onOpenRigStudio();
        return;
      }

      // Skip if user is typing in an input field
      if (target.closest('input,textarea,[contenteditable="true"]')) return;

      if (modKey && !hasAlt) {
        // Modifier keys: Ctrl+Z, Ctrl+Y, Ctrl+Shift+Z, Ctrl+K
        if (e.key.toLowerCase() === "z" && !e.shiftKey) {
          e.preventDefault();
          if (logState.can_undo) {
            onUndo();
          }
        } else if (
          e.key.toLowerCase() === "y" ||
          (e.key.toLowerCase() === "z" && e.shiftKey)
        ) {
          e.preventDefault();
          if (logState.can_redo) {
            onRedo();
          }
        }
        // Ctrl/Cmd+K is handled above, before the typing guard.
      } else if (!hasAlt) {
        // Bare keys
        if (!e.shiftKey && (e.key === "Delete" || e.key === "Backspace")) {
          e.preventDefault();
          // v0.82 P2 (ADR-0025): when the multi-select sink is wired
          // and more than one id is selected, dispatch a single
          // batch delete. Fall back to the legacy single-id path when
          // there's only one (or zero, in which case we still leave
          // the single-id routing intact for back-compat tests).
          if (onDeleteEntities && selectedIds && selectedIds.size > 1) {
            onDeleteEntities(Array.from(selectedIds));
          } else if (selectedEntityId) {
            onDeleteEntity(selectedEntityId);
          }
        } else if (
          !e.shiftKey &&
          (e.key === "n" || e.key === "N") &&
          onCreateEntity
        ) {
          e.preventDefault();
          onCreateEntity();
        } else if (e.key === "?" && onOpenCheatSheet) {
          // `?` is Shift+/ on US layouts — keep as e.key match
          e.preventDefault();
          onOpenCheatSheet();
        } else if (e.key === "F2" && !e.shiftKey && onRenameSelected) {
          e.preventDefault();
          if (selectedEntityId) {
            onRenameSelected();
          }
        } else if (e.key === "F6" && !e.shiftKey && onToggleLeftDock) {
          // F6 — toggle Assets (left) dock
          e.preventDefault();
          onToggleLeftDock();
        } else if (e.key === "F7" && !e.shiftKey && onToggleBottomDock) {
          e.preventDefault();
          onToggleBottomDock();
        } else if (e.key === "F8" && e.shiftKey && onTogglePropertiesDock) {
          // Shift+F8 — toggle Properties (bottom half of right dock)
          e.preventDefault();
          onTogglePropertiesDock();
        } else if (e.key === "F8" && !e.shiftKey && onToggleOutlineDock) {
          // F8 — toggle Outline (top half of right dock)
          e.preventDefault();
          onToggleOutlineDock();
        } else if (e.key === "F10" && !e.shiftKey && onOpenWorldWorkspace) {
          // F10 — open World Workspace (View menu)
          e.preventDefault();
          onOpenWorldWorkspace();
        } else if (e.key === "F9" && !e.shiftKey && onToggleFullscreen) {
          // F9 — toggle fullscreen viewport (hide non-center docks)
          e.preventDefault();
          onToggleFullscreen();
        } else if (
          !e.shiftKey &&
          (e.key === "f" || e.key === "F") &&
          onFitViewport
        ) {
          e.preventDefault();
          onFitViewport();
        }
      }
    }

    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [
    enabled,
    onUndo,
    onRedo,
    logState.can_undo,
    logState.can_redo,
    selectedEntityId,
    onDeleteEntity,
    onDeleteEntities,
    selectedIds,
    onCreateEntity,
    onOpenCommandPalette,
    onOpenCheatSheet,
    onSave,
    onSaveAs,
    onTogglePlay,
    onOpenWorldWorkspace,
    onRenameSelected,
    onFitViewport,
    onToggleBottomDock,
    onToggleLeftDock,
    onToggleRightDock,
    onToggleOutlineDock,
    onTogglePropertiesDock,
    onToggleFullscreen,
    onNewScene,
    onExportRust,
    onLoad,
    onToggleAI,
    onOpenRigStudio,
  ]);
}
