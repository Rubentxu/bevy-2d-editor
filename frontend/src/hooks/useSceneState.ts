import { useCallback, useEffect, useRef, useState } from "react";
import {
  getEditorGateway,
  SCENE_CHANGED_EVENT,
} from "../services/EditorGateway";
import {
  SceneStateController,
  type EntityMutationApplication,
  type EntityMutationAuthorship,
  type EntityMutationIntent,
  type SceneDocument,
} from "./scene-state-controller";

export type {
  AtlasRect,
  AnimationMarker,
  AnimationClip,
  SceneDocument,
  DispatchResult,
} from "./scene-state-controller";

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
 * single `whenReady()` promise. All ordering/publish logic lives in
 * the framework-free `SceneStateController` (TASK-428); this hook
 * only wires React state, DOM listeners and the degraded poll.
 *
 * Refresh strategy (TASK-53, was a 500 ms full-snapshot poll):
 * - `dispatch()` applies the snapshot embedded in the dispatch
 *   result, attributed to the revision the gateway captured in the
 *   same turn; an unknown revision publishes explicitly
 *   unattributed so the next check refetches.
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
 * - Document and revision are always published from ONE
 *   observation (TASK-428): unstable mid-read mutations publish
 *   nothing instead of a mismatched pair.
 */
export function useSceneState() {
  const [scene, setScene] = useState<SceneDocument | null>(null);
  // TASK-340: load failures surface as typed state for the UI instead
  // of console-only errors — a failed snapshot fetch must never look
  // like a verified current scene.
  const [loadError, setLoadError] = useState<string | null>(null);
  const gateway = getEditorGateway();
  const controllerRef = useRef<SceneStateController | null>(null);
  if (controllerRef.current === null) {
    controllerRef.current = new SceneStateController(gateway, {
      onScene: (document) => setScene(document),
      onError: (message) => setLoadError(message),
    });
  }
  const controller = controllerRef.current;

  const refresh = useCallback(async () => {
    await controller.refresh();
  }, [controller]);

  const dispatch = useCallback(
    async (envelope: object) => controller.dispatch(envelope),
    [controller],
  );

  // TASK-729: the shared entity-mutation lane (same construction +
  // effect verification the WebMCP adapter consumes). GUI handlers
  // present the returned application; the controller lane still
  // publishes the dispatch snapshot exactly like `dispatch`.
  const dispatchEntityMutation = useCallback(
    (
      intent: EntityMutationIntent,
      authorship: EntityMutationAuthorship,
    ): Promise<EntityMutationApplication> =>
      controller.dispatchEntityMutation(intent, authorship),
    [controller],
  );

  useEffect(() => {
    controller.mount();
    void controller.fetchSnapshot();

    const onSceneChanged = () => {
      controller.onSceneChangedEvent();
    };
    const onFocus = () => {
      void controller.checkRevision();
    };
    const onVisibilityChange = () => {
      if (document.visibilityState === "visible") {
        void controller.checkRevision();
      }
    };
    const interval = setInterval(() => {
      if (document.visibilityState === "visible") {
        void controller.checkRevision();
      }
    }, REVISION_POLL_MS);

    window.addEventListener(SCENE_CHANGED_EVENT, onSceneChanged);
    window.addEventListener("focus", onFocus);
    document.addEventListener("visibilitychange", onVisibilityChange);
    return () => {
      controller.unmount();
      clearInterval(interval);
      window.removeEventListener(SCENE_CHANGED_EVENT, onSceneChanged);
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, [controller]);

  return { scene, refresh, dispatch, dispatchEntityMutation, loadError };
}
