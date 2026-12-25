import { useEffect, useState } from "react";
import { getLogState, isEngineReady } from "../engine-bridge";
import { SCENE_CHANGED_EVENT } from "../services/EditorGateway";

export interface LogState {
  size: number;
  can_undo: boolean;
  can_redo: boolean;
  cursor: number;
  /**
   * TASK-138: single unsaved-changes truth from the backend
   * (`get_log_state.dirty` = never-saved or doc differs from the
   * saved baseline). The operation log survives a save, so
   * `size > 0` must NOT be used as the dirty predicate.
   */
  dirty: boolean;
  /**
   * TASK-340: cause of the last failed read, or null after a
   * successful one. Failures land here (typed state the UI can
   * show) instead of console-only — and the retained counters
   * stay marked unverified until a read succeeds again.
   * Optional because AppShell shares this shape with the asset log
   * state, which has no read-error channel of its own.
   */
  error?: string | null;
}

const DEFAULT_LOG_STATE: LogState = {
  size: 0,
  can_undo: false,
  can_redo: false,
  cursor: -1,
  dirty: false,
  error: null,
};

/**
 * Degraded safety-net poll (TASK-340): dispatch/undo/redo/load/save
 * all emit `SCENE_CHANGED_EVENT` from the bridge wrappers, so the
 * log state refreshes on that event (plus focus/visibility
 * re-checks). This 5 s poll only bounds staleness for Rust-internal
 * log moves with no JS event (e.g. ChangeWorkbench approval), and
 * the equality guard in `update` keeps it render-free while idle.
 */
const DEGRADED_POLL_MS = 5000;

function sameLogState(a: LogState, b: LogState): boolean {
  return (
    a.size === b.size &&
    a.can_undo === b.can_undo &&
    a.can_redo === b.can_redo &&
    a.cursor === b.cursor &&
    a.dirty === b.dirty &&
    a.error === b.error
  );
}

/**
 * React hook for operation log state (can_undo, can_redo, size).
 * Event-driven refresh (TASK-340, was a 500 ms poll). UI components
 * use this to enable/disable undo/redo buttons and show dirty state.
 */
export function useLogState(): LogState {
  const [state, setState] = useState<LogState>(DEFAULT_LOG_STATE);

  useEffect(() => {
    let alive = true;
    const update = async () => {
      try {
        // Wait for engine to be ready (TASK-28 repair: the previous
        // loop slept 50x100ms unconditionally on EVERY poll — no
        // readiness check — so the first real value landed ~5s
        // after mount and dirty/undo UI lagged seconds behind the
        // backend log, defeating dirty signals downstream).
        let attempts = 0;
        while (alive && !isEngineReady() && attempts < 50) {
          await new Promise((r) => setTimeout(r, 100));
          attempts += 1;
        }
        if (!alive) return;
        const s = await getLogState();
        if (!alive) return;
        const next: LogState = { ...s, error: null };
        setState((prev) => (sameLogState(prev, next) ? prev : next));
      } catch (e) {
        if (!alive) return;
        const msg = e instanceof Error ? e.message : String(e);
        setState((prev) =>
          prev.error === msg ? prev : { ...prev, error: msg },
        );
      }
    };
    void update();
    const onSceneChanged = () => void update();
    const onFocus = () => void update();
    const onVisibilityChange = () => {
      if (document.visibilityState === "visible") void update();
    };
    const interval = setInterval(() => {
      if (document.visibilityState === "visible") void update();
    }, DEGRADED_POLL_MS);
    window.addEventListener(SCENE_CHANGED_EVENT, onSceneChanged);
    window.addEventListener("focus", onFocus);
    document.addEventListener("visibilitychange", onVisibilityChange);
    return () => {
      alive = false;
      clearInterval(interval);
      window.removeEventListener(SCENE_CHANGED_EVENT, onSceneChanged);
      window.removeEventListener("focus", onFocus);
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, []);

  return state;
}
