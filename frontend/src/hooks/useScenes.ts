import { useEffect, useState, useCallback } from "react";
import { listScenesExtended, getCurrentSceneId } from "../services/scenes";
import { SCENE_CHANGED_EVENT } from "../services/EditorGateway";

export interface SceneInfo {
  id: string;
  name: string;
  is_dirty: boolean;
  is_active: boolean;
}

const DEFAULT_SCENES: SceneInfo[] = [];

/**
 * Degraded safety-net poll (TASK-340; same precedent as useSceneState's
 * REVISION_POLL_MS). Primary freshness is event-driven: the engine
 * bridge emits `SCENE_CHANGED_EVENT` after scene-mutating WASM calls
 * (load/dispatch/undo/redo, scene registry ops, save), the scene
 * handlers call the returned `refresh()` after their own mutations,
 * and focus/visibility re-checks recover anything missed. This 5 s
 * scalar poll only bounds staleness for Rust-internal registry
 * changes that emit no JS event, and — thanks to the equality guards
 * in `refresh` — costs no re-render while the list is unchanged.
 */
const DEGRADED_POLL_MS = 5000;

/**
 * React hook for multi-scene state.
 *
 * Returns `{ scenes, currentId, refresh, error, stale }`. A failed
 * refresh never masquerades as current data (TASK-340): `error`
 * carries the cause for visible UI and `stale` marks any retained
 * previous list as not-verified until a refresh succeeds again.
 */
export function useScenes() {
  const [scenes, setScenes] = useState<SceneInfo[]>(DEFAULT_SCENES);
  const [currentId, setCurrentId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [stale, setStale] = useState(false);

  const refresh = useCallback(async () => {
    try {
      const [sceneList, id] = await Promise.all([
        listScenesExtended(),
        getCurrentSceneId(),
      ]);
      // Equality guards: identical payloads keep the previous
      // references so idle polls/events never re-render consumers.
      setScenes((prev) =>
        JSON.stringify(prev) === JSON.stringify(sceneList) ? prev : sceneList,
      );
      setCurrentId((prev) => (prev === id ? prev : id));
      setError(null);
      setStale(false);
    } catch (e) {
      const msg = e instanceof Error ? e.message : String(e);
      setError(msg);
      setStale(true);
    }
  }, []);

  useEffect(() => {
    void refresh();
    const onSceneChanged = () => void refresh();
    const onFocus = () => void refresh();
    const onVisibilityChange = () => {
      if (document.visibilityState === "visible") void refresh();
    };
    const interval = setInterval(() => {
      if (document.visibilityState === "visible") void refresh();
    }, DEGRADED_POLL_MS);
    window.addEventListener(SCENE_CHANGED_EVENT, onSceneChanged);
    window.addEventListener("focus", onFocus);
    document.addEventListener("visibilitychange", onVisibilityChange);
    return () => {
      clearInterval(interval);
      window.removeEventListener(SCENE_CHANGED_EVENT, onSceneChanged);
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, [refresh]);

  return { scenes, currentId, refresh, error, stale };
}
