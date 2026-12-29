import { useState, useRef, useEffect } from "react";
import { SceneInfo } from "../hooks/useScenes";
import PromptDialog from "./PromptDialog";
import ConfirmDialog from "./ConfirmDialog";
import UnsavedChangesDialog from "./UnsavedChangesDialog";

interface Props {
  scenes: SceneInfo[];
  currentId: string | null;
  /**
   * TASK-138: single dirty truth for the CURRENT scene
   * (`logState.dirty`, the backend saved-baseline signal — the
   * same one the mode bar uses). The current tab's dot comes from
   * here; other tabs use their baseline-derived `is_dirty`. The
   * delete guard asks when either signal says dirty.
   */
  currentSceneDirty?: boolean;
  onTabClick: (id: string) => void;
  /**
   * TASK-539: `copyContent` is true only when the user ticked the
   * dialog's copy option; the default (unticked) creates an
   * empty scene.
   */
  onNewScene: (name: string, copyContent: boolean) => void;
  onDeleteScene: (id: string) => void;
  onRenameScene: (id: string, newName: string) => void;
  /**
   * TASK-458 (E-006): in-place resolutions for the single-scene
   * dirty guard. Optional: without them the last-scene Delete
   * stays disabled (TASK-444 policy) even when dirty.
   */
  onSaveSceneInPlace?: (id: string) => void | Promise<void>;
  onDiscardSceneInPlace?: (id: string) => void | Promise<void>;
}

export default function SceneTabs({
  scenes,
  currentId,
  currentSceneDirty = false,
  onTabClick,
  onNewScene,
  onDeleteScene,
  onRenameScene,
  onSaveSceneInPlace,
  onDiscardSceneInPlace,
}: Props) {
  const [contextMenu, setContextMenu] = useState<{
    id: string;
    x: number;
    y: number;
  } | null>(null);
  const [renamingId, setRenamingId] = useState<string | null>(null);
  const [renameValue, setRenameValue] = useState("");
  const renameInputRef = useRef<HTMLInputElement>(null);

  // T3.2 — new scene dialog state (replaces window.prompt)
  const [newSceneDialogOpen, setNewSceneDialogOpen] = useState(false);

  // TASK-28 — dirty scene delete guard: deleting a dirty scene via
  // the context menu used to discard its unsaved edits silently.
  // Clean scenes still delete in one action; dirty ones ask first.
  const [deleteDirtyCandidate, setDeleteDirtyCandidate] =
    useState<SceneInfo | null>(null);

  // TASK-458 (E-006): single dirty scene — the last scene can never
  // be deleted (LAST_SCENE), so its Delete action opens the same
  // UnsavedChangesDialog guard used for tab switches instead of
  // staying silently disabled: Save persists, Discard reverts to
  // the saved baseline in place, Cancel keeps editing. The scene
  // stays open in every resolution — zero scenes stays unreachable.
  const [lastSceneDirtyCandidate, setLastSceneDirtyCandidate] =
    useState<SceneInfo | null>(null);

  // Close context menu on outside click
  useEffect(() => {
    if (contextMenu === null) return;
    const handler = () => setContextMenu(null);
    document.addEventListener("click", handler);
    return () => document.removeEventListener("click", handler);
  }, [contextMenu]);

  // Focus rename input when entering rename mode
  useEffect(() => {
    if (renamingId !== null && renameInputRef.current) {
      renameInputRef.current.focus();
      renameInputRef.current.select();
    }
  }, [renamingId]);

  const commitRename = () => {
    if (renamingId === null) return;
    const trimmed = renameValue.trim();
    if (trimmed) {
      onRenameScene(renamingId, trimmed);
    }
    setRenamingId(null);
  };

  const handleNewScene = () => {
    setNewSceneDialogOpen(true);
  };

  const handleNewSceneSubmit = (name: string, copyContent: boolean) => {
    setNewSceneDialogOpen(false);
    onNewScene(name, copyContent);
  };

  return (
    <div
      className="scene-tabs"
      data-testid="scene-tabs"
      role="tablist"
      aria-label="Scenes"
    >
      {scenes.map((scene) => {
        const isActive = scene.id === currentId;
        const isDirty = isActive ? currentSceneDirty : scene.is_dirty;
        return (
          <div
            key={scene.id}
            className={`scene-tab${isActive ? " active" : ""}`}
            data-testid={`scene-tab-${scene.id}`}
            role="tab"
            aria-selected={isActive}
            // TASK-444: tabs are keyboard-reachable (Tab focus, Enter/
            // Space activation, ContextMenu key for the context menu —
            // Shift+F10 is NOT used: F10 is the app's global World
            // Workspace shortcut) and the dirty state rides in the
            // accessible name — the coloured dot alone is not
            // perceivable by assistive tech.
            tabIndex={0}
            aria-label={isDirty ? `${scene.name}, unsaved changes` : scene.name}
            onClick={() => onTabClick(scene.id)}
            onKeyDown={(e) => {
              // The rename input owns the keyboard while renaming.
              if (renamingId === scene.id) return;
              if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                onTabClick(scene.id);
              } else if (e.key === "ContextMenu") {
                e.preventDefault();
                const rect = e.currentTarget.getBoundingClientRect();
                setContextMenu({ id: scene.id, x: rect.left, y: rect.bottom });
              }
            }}
            onContextMenu={(e) => {
              e.preventDefault();
              setContextMenu({ id: scene.id, x: e.clientX, y: e.clientY });
            }}
            onDoubleClick={() => {
              // TASK-488: a provisional tab has no registered
              // identity to rename — naming happens at first save.
              if (scene.provisional) return;
              setRenamingId(scene.id);
              setRenameValue(scene.name);
            }}
          >
            {renamingId === scene.id ? (
              <input
                ref={renameInputRef}
                className="scene-tab-rename-input"
                value={renameValue}
                onChange={(e) => setRenameValue(e.target.value)}
                onBlur={commitRename}
                onKeyDown={(e) => {
                  if (e.key === "Enter") commitRename();
                  else if (e.key === "Escape") setRenamingId(null);
                }}
                onClick={(e) => e.stopPropagation()}
              />
            ) : (
              <>
                <span className="scene-tab-name">{scene.name}</span>
                {isDirty && (
                  <span
                    className="scene-tab-dirty-dot"
                    data-testid={`scene-tab-${scene.id}-dot`}
                    aria-hidden="true"
                  />
                )}
              </>
            )}
          </div>
        );
      })}

      {/* "+" new scene button */}
      <button
        className="scene-tab-new-btn"
        data-testid="scene-tab-new-btn"
        onClick={handleNewScene}
        title="Create new scene"
        aria-label="Create new scene"
      >
        +
      </button>

      {/* Context menu */}
      {contextMenu !== null && (
        <div
          className="scene-tab-context-menu"
          style={{ top: contextMenu.y, left: contextMenu.x }}
          onClick={(e) => e.stopPropagation()}
        >
          <button
            disabled={
              scenes.find((s) => s.id === contextMenu.id)?.provisional ?? false
            }
            title={
              scenes.find((s) => s.id === contextMenu.id)?.provisional
                ? "Save the scene first to rename it"
                : undefined
            }
            onClick={() => {
              const scene = scenes.find((s) => s.id === contextMenu.id);
              if (scene) {
                setRenamingId(scene.id);
                setRenameValue(scene.name);
              }
              setContextMenu(null);
            }}
          >
            Rename
          </button>
          {/* TASK-444 — single-scene delete policy (explicit): the
              last remaining scene can never be deleted. The backend
              registry enforces it (LAST_SCENE in
              crates/editor-bevy/src/scenes.rs `delete`), and the UI
              mirrors it here by rendering Delete disabled with its
              reason instead of hiding the action — the policy is
              discoverable and testable, and zero scenes stays
              unreachable from the UI. */}
          {scenes.length > 1 ? (
            <button
              className="danger"
              data-testid="scene-tab-delete-btn"
              onClick={() => {
                const scene = scenes.find((s) => s.id === contextMenu.id);
                setContextMenu(null);
                const dirty =
                  scene?.is_dirty === true ||
                  (scene !== undefined &&
                    scene.id === currentId &&
                    currentSceneDirty);
                if (dirty && scene) {
                  setDeleteDirtyCandidate(scene);
                } else {
                  onDeleteScene(contextMenu.id);
                }
              }}
            >
              Delete
            </button>
          ) : scenes[0] &&
            onSaveSceneInPlace &&
            onDiscardSceneInPlace &&
            (scenes[0].is_dirty === true ||
              (scenes[0].id === currentId && currentSceneDirty)) ? (
            <button
              className="danger"
              data-testid="scene-tab-delete-btn"
              title="Last remaining scene: cannot delete it, but unsaved changes must be resolved first"
              onClick={() => {
                setLastSceneDirtyCandidate(scenes[0]);
                setContextMenu(null);
              }}
            >
              Delete (last scene)
            </button>
          ) : (
            <button
              className="danger"
              data-testid="scene-tab-delete-btn"
              disabled
              title="Cannot delete the last remaining scene"
            >
              Delete (last scene)
            </button>
          )}
        </div>
      )}

      {/* TASK-28 — dirty scene delete confirmation */}
      {deleteDirtyCandidate && (
        <div data-testid="scene-delete-dirty-confirm">
          <ConfirmDialog
            title="Delete Scene with Unsaved Changes?"
            message={`Scene "${deleteDirtyCandidate.name}" has unsaved changes. Deleting it will discard those changes. Delete anyway?`}
            confirmLabel="Delete"
            danger
            onConfirm={() => {
              const id = deleteDirtyCandidate.id;
              setDeleteDirtyCandidate(null);
              onDeleteScene(id);
            }}
            onCancel={() => setDeleteDirtyCandidate(null)}
          />
        </div>
      )}

      {/* TASK-458 — single-scene dirty guard: the same
          UnsavedChangesDialog as the tab-switch guard (TASK-444),
          resolved in place because there is no scene to switch to
          and the last scene cannot be deleted. */}
      {lastSceneDirtyCandidate &&
        onSaveSceneInPlace &&
        onDiscardSceneInPlace && (
          <div data-testid="scene-last-delete-dirty-confirm">
            <UnsavedChangesDialog
              sourceName={lastSceneDirtyCandidate.name}
              onSave={() => {
                const id = lastSceneDirtyCandidate.id;
                setLastSceneDirtyCandidate(null);
                void onSaveSceneInPlace(id);
              }}
              onDiscard={() => {
                const id = lastSceneDirtyCandidate.id;
                setLastSceneDirtyCandidate(null);
                void onDiscardSceneInPlace(id);
              }}
              onCancel={() => setLastSceneDirtyCandidate(null)}
            />
          </div>
        )}

      {/* T3.2 — in-app dialog replacing window.prompt */}
      {newSceneDialogOpen && (
        <PromptDialog
          title="New Scene"
          label="Scene name"
          placeholder="New Scene"
          defaultValue="New Scene"
          description="The new scene will become the active tab so you can start editing it right away."
          checkboxLabel="Copy the current scene's contents into the new scene (leave off to start with an empty scene)"
          onConfirm={handleNewSceneSubmit}
          onCancel={() => setNewSceneDialogOpen(false)}
        />
      )}
    </div>
  );
}
