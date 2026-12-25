import { useCallback, useEffect, useRef, useState } from "react";
import {
  getEditorGateway,
  SCENE_CHANGED_EVENT,
} from "../services/EditorGateway";

/** One atlas frame rectangle (TASK-59), top-left origin in pixels. */
export interface AtlasRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** A timed marker inside a clip (TASK-60): playback crossing `elapsed_ms`
 * fires it to logic (`sensor.animation_marker`). */
export interface AnimationMarker {
  name: string;
  elapsed_ms: number;
}

/** Named animation clip over a regular atlas (TASK-59). */
export interface AnimationClip {
  name: string;
  atlas?: string;
  frames: AtlasRect[];
  frame_duration_ms: number;
  loop: boolean;
  /** Timed markers (TASK-60/66); absent or empty in inherited scenes. */
  markers?: AnimationMarker[];
}

export interface SceneDocument {
  version: string;
  scene_id: string;
  name: string;
  entities: Array<{
    id: string;
    name: string;
    parent?: string;
    components: Array<{ type_id: string; values: any }>;
  }>;
  /** Scene-level animation clips (optional `animation_clips` key). */
  animation_clips?: AnimationClip[];
  /** TASK-218: persisted Rig Studio state (optional `rig_studio` key). */
  rig_studio?: Record<string, unknown> | null;
}

export interface DispatchResult {
  inverse?: any;
  snapshot?: SceneDocument;
  error?: string;
}

/**
 * Degraded revision poll interval (TASK-53). The bridge wrappers emit
 * `SCENE_CHANGED_EVENT` after JS-side mutations, so this poll is only
 * a recovery net for Rust-internal changes that emit no JS event
 * (e.g. ChangeWorkbench approval). It reads the cheap scalar
 * revision token (~20 bytes), never the full snapshot, and is
 * skipped while the document is hidden.
 */
const REVISION_POLL_MS = 5000;

/**
 * React hook for scene state management. Routes through the typed
 * `EditorGateway` so the window-globals dance is hidden behind a
 * single `whenReady()` promise.
 *
 * Refresh strategy (TASK-53, was a 500 ms full-snapshot poll):
 * - `dispatch()` applies the snapshot embedded in the dispatch
 *   result and syncs the revision token.
 * - External bridge mutations (`load_scene_json`, `undo`, …) emit
 *   `SCENE_CHANGED_EVENT` from the engine-bridge wrappers; the hook
 *   then refetches only if the revision token actually moved.
 * - `focus` / `visibilitychange` re-check the token, recovering any
 *   missed event (the token is document state, not an event stream).
 * - A degraded 5 s scalar poll bounds staleness for Rust-internal
 *   mutations with no JS event.
 * - Explicit `refresh()` always fetches a fresh snapshot (callers
 *   invoke it after undo/load handlers).
 * - If the revision binding is unavailable (`null`), every check
 *   degrades to an unconditional snapshot fetch — never stale.
 */
export function useSceneState() {
  const [scene, setScene] = useState<SceneDocument | null>(null);
  // TASK-340: load failures surface as typed state for the UI instead
  // of console-only errors — a failed snapshot fetch must never look
  // like a verified current scene.
  const [loadError, setLoadError] = useState<string | null>(null);
  const gateway = getEditorGateway();
  const lastRevisionRef = useRef<string | null>(null);
  const fetchInFlightRef = useRef(false);
  const fetchPendingRef = useRef(false);

  const fetchSnapshot = useCallback(async () => {
    if (fetchInFlightRef.current) {
      fetchPendingRef.current = true;
      return;
    }
    fetchInFlightRef.current = true;
    try {
      do {
        fetchPendingRef.current = false;
        for (let attempt = 0; attempt < 3; attempt++) {
          const revBefore = await gateway.getSceneRevision();
          const result = await gateway.getSceneSnapshot();
          const revAfter = await gateway.getSceneRevision();
          if (result.ok) {
            setScene((result.value as SceneDocument | null) ?? null);
            lastRevisionRef.current = revAfter;
            setLoadError(null);
          } else {
            setLoadError(
              typeof result.error === "string"
                ? result.error
                : "Scene snapshot load failed",
            );
          }
          if (
            revBefore === null ||
            revAfter === null ||
            revAfter === revBefore
          ) {
            break;
          }
        }
      } while (fetchPendingRef.current);
    } catch (e) {
      setLoadError(e instanceof Error ? e.message : String(e));
    } finally {
      fetchInFlightRef.current = false;
    }
  }, [gateway]);

  /** Explicit refresh: always fetches a fresh snapshot. */
  const refresh = useCallback(async () => {
    await fetchSnapshot();
  }, [fetchSnapshot]);

  /** Fetch the snapshot only when the revision token moved. */
  const checkRevision = useCallback(async () => {
    try {
      const rev = await gateway.getSceneRevision();
      if (
        rev === null ||
        lastRevisionRef.current === null ||
        rev !== lastRevisionRef.current
      ) {
        await fetchSnapshot();
      }
    } catch (e) {
      setLoadError(e instanceof Error ? e.message : String(e));
    }
  }, [gateway, fetchSnapshot]);

  const dispatch = useCallback(
    async (envelope: object): Promise<DispatchResult> => {
      try {
        const parsed = await gateway.dispatchCommand(envelope);
        if (parsed.snapshot) {
          setScene(parsed.snapshot as SceneDocument);
          const rev = await gateway.getSceneRevision();
          if (rev !== null) {
            lastRevisionRef.current = rev;
          }
        }
        return {
          inverse: parsed.inverse,
          snapshot: parsed.snapshot as SceneDocument | undefined,
          error: parsed.error,
        };
      } catch (e) {
        // Typed channel: callers consume `error` (TASK-340 — no
        // console-only failures on scene routes).
        return { error: String(e) };
      }
    },
    [gateway],
  );

  useEffect(() => {
    void fetchSnapshot();

    const onSceneChanged = () => {
      // Defer to a macrotask: when the mutation came through this
      // hook's `dispatch()`, the emit fires synchronously inside the
      // bridge call, before `dispatch()` syncs the revision from the
      // result snapshot. Deferring lets that sync land first so the
      // check below sees an unchanged token and skips a duplicate
      // full-snapshot fetch. Bridge-direct mutations (no hook
      // dispatch) still refetch on the next macrotask.
      setTimeout(() => {
        void checkRevision();
      }, 0);
    };
    const onFocus = () => {
      void checkRevision();
    };
    const onVisibilityChange = () => {
      if (document.visibilityState === "visible") {
        void checkRevision();
      }
    };
    const interval = setInterval(() => {
      if (document.visibilityState === "visible") {
        void checkRevision();
      }
    }, REVISION_POLL_MS);

    window.addEventListener(SCENE_CHANGED_EVENT, onSceneChanged);
    window.addEventListener("focus", onFocus);
    document.addEventListener("visibilitychange", onVisibilityChange);
    return () => {
      clearInterval(interval);
      window.removeEventListener(SCENE_CHANGED_EVENT, onSceneChanged);
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, [fetchSnapshot, checkRevision]);

  return { scene, refresh, dispatch, loadError };
}
