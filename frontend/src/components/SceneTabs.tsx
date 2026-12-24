import { useState, useRef, useEffect } from "react";
import { SceneInfo } from "../hooks/useScenes";
import PromptDialog from "./PromptDialog";
import ConfirmDialog from "./ConfirmDialog";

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
  onNewScene: (name: string) => void;
  onDeleteScene: (id: string) => void;
  onRenameScene: (id: string, newName: string) => void;
}

export default function SceneTabs({
  scenes,
  currentId,
  currentSceneDirty = false,
  onTabClick,
  onNewScene,
  onDeleteScene,
  onRenameScene,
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

  const handleNewSceneSubmit = (name: string) => {
    setNewSceneDialogOpen(false);
    onNewScene(name);
  };

  return (
    <div className="scene-tabs" data-testid="scene-tabs">
      {scenes.map((scene) => (
        <div
          key={scene.id}
          className={`scene-tab${scene.id === currentId ? " active" : ""}`}
          data-testid={`scene-tab-${scene.id}`}
          onClick={() => onTabClick(scene.id)}
          onContextMenu={(e) => {
            e.preventDefault();
            setContextMenu({ id: scene.id, x: e.clientX, y: e.clientY });
          }}
          onDoubleClick={() => {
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
              {(scene.id === currentId
                ? currentSceneDirty
                : scene.is_dirty) && (
                <span
                  className="scene-tab-dirty-dot"
                  data-testid={`scene-tab-${scene.id}-dot`}
                />
              )}
            </>
          )}
        </div>
      ))}

      {/* "+" new scene button */}
      <button
        className="scene-tab-new-btn"
        data-testid="scene-tab-new-btn"
        onClick={handleNewScene}
        title="Create new scene"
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
          {scenes.length > 1 && (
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

      {/* T3.2 — in-app dialog replacing window.prompt */}
      {newSceneDialogOpen && (
        <PromptDialog
          title="New Scene"
          label="Scene name"
          placeholder="New Scene"
          defaultValue="New Scene"
          onConfirm={handleNewSceneSubmit}
          onCancel={() => setNewSceneDialogOpen(false)}
        />
      )}
    </div>
  );
}
