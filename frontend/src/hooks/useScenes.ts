import { useEffect, useState, useCallback, useRef } from "react";
import { listScenesExtended, getCurrentSceneId } from "../services/scenes";
import { SCENE_CHANGED_EVENT } from "../services/EditorGateway";
import { callBridgeSync } from "../services/bridge-call";

export interface SceneInfo {
  id: string;
  name: string;
  is_dirty: boolean;
  is_active: boolean;
  /**
   * TASK-488 (R10-H): identity discriminant. `true` only for the
   * synthetic tab synthesized in `refresh` for the OPEN working
   * document when the backend registry holds no entry for it yet
   * (pre-first-save). Absent on every registry entry. A provisional
   * entry has no persisted destination: save/rename/delete/switch
   * handlers must not treat its id/name as a registered scene
   * identity (explicit resolution instead — naming modal on first
   * save, refusal with cause on rename/delete/discard).
   */
  provisional?: boolean;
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
 * TASK-454 (E-011): read the active working document's identity
 * (name + scene_id) straight from the engine snapshot. Same
 * guarded synchronous-read pattern as the Ctrl+S fallback in
 * useSceneHandlers; any failure (binding missing, no document)
 * yields null and the caller keeps the registry list untouched.
 */
function readActiveSceneIdentity(): { name?: string; sceneId?: string } | null {
  try {
    const raw = callBridgeSync("get_scene_snapshot");
    const doc = typeof raw === "string" ? JSON.parse(raw) : (raw as unknown);
    if (doc === null || typeof doc !== "object" || Array.isArray(doc)) {
      return null;
    }
    const name = (doc as { name?: unknown }).name;
    const sceneId = (doc as { scene_id?: unknown }).scene_id;
    return {
      name: typeof name === "string" && name.length > 0 ? name : undefined,
      sceneId:
        typeof sceneId === "string" && sceneId.length > 0 ? sceneId : undefined,
    };
  } catch {
    return null;
  }
}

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

  // TASK-488 (R10-H) / AC3: coalesced reads, same pattern as
  // SceneStateController.fetchSnapshot — overlapping triggers
  // (event + focus + poll + handler refresh) never run concurrent
  // fetches whose responses could land out of order; calls arriving
  // mid-flight collapse into exactly one follow-up read, so the
  // published list is always the LAST triggered observation.
  const inFlightRef = useRef(false);
  const pendingRef = useRef(false);

  const refresh = useCallback(async () => {
    if (inFlightRef.current) {
      pendingRef.current = true;
      return;
    }
    inFlightRef.current = true;
    try {
      do {
        pendingRef.current = false;
        try {
          const [sceneList, id] = await Promise.all([
            listScenesExtended(),
            getCurrentSceneId(),
          ]);
          // TASK-454 (E-011): anchor the tab list to the OPEN documents,
          // not only to the backend registry. The active working scene
          // may have no registry entry yet (fresh editor, pre-first-save
          // "Untitled") or the registry current may point at the doc's
          // internal scene_id after a plain load_project — in both cases
          // the raw list renders ZERO tabs for the scene the user is
          // looking at ("solo se ve la escena activa" in the breadcrumb).
          // Reconcile against the snapshot identity: match by name when
          // the registry holds the scene under its persisted name,
          // otherwise surface the active scene as its own tab so
          // navigation and dirty state stay visible for it. The
          // synthetic entry's id equals the effective current id, so
          // tab activation on it is the existing no-op path.
          let effectiveList: SceneInfo[] = sceneList;
          let effectiveId = id;
          const hasCurrent = id !== null && sceneList.some((s) => s.id === id);
          if (!hasCurrent) {
            const identity = readActiveSceneIdentity();
            if (identity?.name) {
              const byName = sceneList.find((s) => s.name === identity.name);
              if (byName) {
                effectiveId = byName.id;
              } else {
                const sid = id ?? identity.sceneId ?? identity.name;
                effectiveList = [
                  ...sceneList,
                  {
                    id: sid,
                    name: identity.name,
                    is_dirty: false,
                    is_active: true,
                    provisional: true,
                  },
                ];
                effectiveId = sid;
              }
            } else if (id !== null) {
              effectiveList = [
                ...sceneList,
                {
                  id,
                  name: id,
                  is_dirty: false,
                  is_active: true,
                  provisional: true,
                },
              ];
            }
          }
          // Equality guards: identical payloads keep the previous
          // references so idle polls/events never re-render consumers.
          setScenes((prev) =>
            JSON.stringify(prev) === JSON.stringify(effectiveList)
              ? prev
              : effectiveList,
          );
          setCurrentId((prev) => (prev === effectiveId ? prev : effectiveId));
          setError(null);
          setStale(false);
        } catch (e) {
          const msg = e instanceof Error ? e.message : String(e);
          setError(msg);
          setStale(true);
        }
      } while (pendingRef.current);
    } finally {
      inFlightRef.current = false;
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
