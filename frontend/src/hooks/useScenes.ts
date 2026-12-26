import { useEffect, useState, useCallback, useRef } from "react";
import { listScenesExtended, getCurrentSceneId } from "../services/scenes";
import { SCENE_CHANGED_EVENT } from "../services/EditorGateway";
import { callBridgeSync } from "../services/bridge-call";
import {
  reconcileSceneList,
  type SceneIdentityKind,
} from "./scene-list-reconciliation";

export interface SceneInfo {
  id: string;
  name: string;
  is_dirty: boolean;
  is_active: boolean;
  /**
   * TASK-493 (R11-D): display-only anchor for the post-`load_project`
   * state (registry current still points at the open doc's internal
   * scene_id; exactly one registered entry carries the snapshot
   * name). Unlike a plain registered entry this is NOT an
   * id-verified identity: first-save/direct-save routes must treat
   * it like a provisional tab (naming modal), never infer the
   * persisted destination from the title match.
   */
  nameAnchored?: boolean;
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
 * One coherent scene-list observation (TASK-493): the published
 * tab list, its current id and HOW that current was anchored
 * (`registered` by backend id, `provisional`, `nameAnchored`, or
 * `none`), plus the failure state. `refresh()` resolves with the
 * observation it actually published, so callers that await it
 * (first-save confirmation) never act on a pre-trigger snapshot.
 */
export interface SceneListObservation {
  scenes: SceneInfo[];
  currentId: string | null;
  currentKind: SceneIdentityKind;
  error: string | null;
  stale: boolean;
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
  // TASK-493 (R11-D) AC1: a mid-flight caller no longer returns
  // early — it awaits the shared flight (including its trailing
  // read) and resolves with the observation actually published,
  // so `await refresh()` after a save observes the registered
  // identity instead of a pre-save snapshot.
  const flightRef = useRef<Promise<SceneListObservation> | null>(null);
  const pendingRef = useRef(false);
  // Last published observation, mirrored synchronously so the
  // flight can return it and continuity (TASK-493) can key on the
  // previously published provisional id.
  const publishedRef = useRef<SceneListObservation>({
    scenes: DEFAULT_SCENES,
    currentId: null,
    currentKind: "none",
    error: null,
    stale: false,
  });

  const refresh = useCallback(async (): Promise<SceneListObservation> => {
    if (flightRef.current) {
      pendingRef.current = true;
      return flightRef.current;
    }
    const flight = (async (): Promise<SceneListObservation> => {
      try {
        do {
          pendingRef.current = false;
          try {
            const [sceneList, id] = await Promise.all([
              listScenesExtended(),
              getCurrentSceneId(),
            ]);
            const identity = readActiveSceneIdentity();
            // TASK-454 (E-011) + TASK-493: anchor the tab list to
            // the OPEN document, discriminated by identity kind —
            // registered by backend id, provisional pre-first-save,
            // or the narrow post-load_project display anchor. Title
            // equality alone never adopts the open doc into a
            // registered entry (see scene-list-reconciliation).
            const previous = publishedRef.current;
            const reconciled = reconcileSceneList({
              registered: sceneList,
              registryCurrentId: id,
              snapshot: identity,
              previousProvisionalId:
                previous.currentKind === "provisional"
                  ? previous.currentId
                  : null,
            });
            // Equality guard: identical payloads keep the previous
            // reference so idle polls/events never re-render.
            const nextScenes =
              JSON.stringify(previous.scenes) ===
              JSON.stringify(reconciled.scenes)
                ? previous.scenes
                : (reconciled.scenes as SceneInfo[]);
            const observation: SceneListObservation = {
              scenes: nextScenes,
              currentId: reconciled.currentId,
              currentKind: reconciled.currentKind,
              error: null,
              stale: false,
            };
            publishedRef.current = observation;
            setScenes(nextScenes);
            setCurrentId((prev) =>
              prev === observation.currentId ? prev : observation.currentId,
            );
            setError(null);
            setStale(false);
          } catch (e) {
            const msg = e instanceof Error ? e.message : String(e);
            const observation: SceneListObservation = {
              ...publishedRef.current,
              error: msg,
              stale: true,
            };
            publishedRef.current = observation;
            setError(msg);
            setStale(true);
          }
        } while (pendingRef.current);
        return publishedRef.current;
      } finally {
        flightRef.current = null;
      }
    })();
    flightRef.current = flight;
    return flight;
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
