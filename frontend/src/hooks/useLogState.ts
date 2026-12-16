import { useEffect, useState } from "react";
import { getLogState, isEngineReady } from "../engine-bridge";
import { callBridge, callBridgeSync } from "../services/bridge-call";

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
}

const DEFAULT_LOG_STATE: LogState = {
  size: 0,
  can_undo: false,
  can_redo: false,
  cursor: -1,
  dirty: false,
};

/**
 * React hook for operation log state (can_undo, can_redo, size).
 * Polls every 500ms. UI components use this to enable/disable undo/redo buttons.
 */
export function useLogState(): LogState {
  const [state, setState] = useState<LogState>(DEFAULT_LOG_STATE);

  useEffect(() => {
    const update = async () => {
      try {
        // Wait for engine to be ready (TASK-28 repair: the previous
        // loop slept 50x100ms unconditionally on EVERY poll — no
        // readiness check — so the first real value landed ~5s
        // after mount and dirty/undo UI lagged seconds behind the
        // backend log, defeating dirty signals downstream).
        let attempts = 0;
        while (!isEngineReady() && attempts < 50) {
          await new Promise((r) => setTimeout(r, 100));
          attempts += 1;
        }
        const s = await getLogState();
        setState(s);
      } catch (e) {
        console.error("useLogState failed:", e);
      }
    };
    update();
    const interval = setInterval(update, 500);
    return () => clearInterval(interval);
  }, []);

  return state;
}
