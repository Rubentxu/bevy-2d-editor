/**
 * CenterDock — Scene viewport area (Phase B, 3-region layout).
 *
 * Stacks SceneTabs on top and the canvas (the existing `.canvas-container`
 * markup from App.tsx) in the middle. Phase C will add BottomDock at the
 * bottom; for now we only render tabs + canvas + a simple bottom-dock toggle
 * placeholder.
 */

import type { ReactNode } from "react";
import SceneTabs from "../SceneTabs";
import type { SceneInfo } from "../../hooks/useScenes";

interface SceneTabsProps {
  scenes: SceneInfo[];
  currentId: string | null;
  currentSceneDirty?: boolean;
  onTabClick: (id: string) => void;
  /** TASK-539: second arg is the dialog's explicit copy choice. */
  onNewScene: (name: string, copyContent: boolean) => void;
  onDeleteScene: (id: string) => void;
  onRenameScene: (id: string, newName: string) => void;
  /** TASK-458: single-scene dirty guard resolutions (see SceneTabs). */
  onSaveSceneInPlace?: (id: string) => void | Promise<void>;
  onDiscardSceneInPlace?: (id: string) => void | Promise<void>;
}

interface Props {
  canvas: ReactNode;
  scenes: SceneInfo[];
  currentId: string | null;
  /** TASK-28: reliable current-scene dirty signal for the delete guard. */
  currentSceneDirty?: boolean;
  onTabClick: (id: string) => void;
  /** TASK-539: second arg is the dialog's explicit copy choice. */
  onNewScene: (name: string, copyContent: boolean) => void;
  onDeleteScene: (id: string) => void;
  onRenameScene: (id: string, newName: string) => void;
  /** TASK-458: single-scene dirty guard resolutions (see SceneTabs). */
  onSaveSceneInPlace?: (id: string) => void | Promise<void>;
  onDiscardSceneInPlace?: (id: string) => void | Promise<void>;
}

export default function CenterDock({
  canvas,
  scenes,
  currentId,
  currentSceneDirty,
  onTabClick,
  onNewScene,
  onDeleteScene,
  onRenameScene,
  onSaveSceneInPlace,
  onDiscardSceneInPlace,
}: Props) {
  const tabsProps: SceneTabsProps = {
    scenes,
    currentId,
    currentSceneDirty,
    onTabClick,
    onNewScene,
    onDeleteScene,
    onRenameScene,
    onSaveSceneInPlace,
    onDiscardSceneInPlace,
  };
  return (
    <div
      className="dock dock-center"
      data-testid="dock-center"
      data-panel-id="center"
    >
      <SceneTabs {...tabsProps} />
      <div className="dock-center-canvas">{canvas}</div>
    </div>
  );
}
