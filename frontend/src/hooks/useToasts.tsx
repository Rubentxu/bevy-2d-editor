import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { recordSessionOutput } from "./useSessionOutput";

export type ToastSeverity = "success" | "warning" | "error" | "info";

export interface Toast {
  id: string;
  message: string;
  severity: ToastSeverity;
  /** Timestamp the toast was created — drives auto-dismiss. */
  createdAt: number;
}

export interface ToastContextValue {
  toasts: Toast[];
  addToast: (message: string, severity?: ToastSeverity) => string;
  dismissToast: (id: string) => void;
}

const ToastContext = createContext<ToastContextValue | null>(null);

const AUTO_DISMISS_MS = 5_000;
const MAX_VISIBLE = 3;

/**
 * Phase 5 — Toast provider + pub-sub context.
 *
 * Any component in the tree can call `useToasts()` and dispatch toasts
 * without prop-drilling. The `Toasts` view component subscribes to the
 * same context to render the queue.
 *
 * - Max 3 visible at once; FIFO eviction when a 4th arrives.
 * - Auto-dismiss after 5s. Manual dismiss via the × button on the row.
 */
export function ToastProvider({ children }: { children: React.ReactNode }) {
  const [toasts, setToasts] = useState<Toast[]>([]);
  const counter = useRef(0);

  const dismissToast = useCallback((id: string) => {
    setToasts((prev) => prev.filter((t) => t.id !== id));
  }, []);

  const addToast = useCallback(
    (message: string, severity: ToastSeverity = "info") => {
      counter.current += 1;
      const id = `toast_${counter.current}_${Date.now()}`;
      const toast: Toast = { id, message, severity, createdAt: Date.now() };
      // TASK-341: retain the same message in the session-output history
      // behind the Output tab, so a save/load outcome survives the
      // toast's 5s auto-dismiss instead of vanishing.
      recordSessionOutput(message, severity);
      setToasts((prev) => {
        const next = [...prev, toast];
        // Cap visible at MAX_VISIBLE — drop oldest first.
        if (next.length > MAX_VISIBLE) next.shift();
        return next;
      });
      return id;
    },
    [],
  );

  const value = useMemo<ToastContextValue>(
    () => ({ toasts, addToast, dismissToast }),
    [toasts, addToast, dismissToast],
  );

  // Auto-dismiss (TASK-340): schedule one timeout for the oldest
  // toast's expiry instead of a 500 ms interval — each toast is
  // removed exactly when it expires, and idle costs nothing.
  useEffect(() => {
    if (toasts.length === 0) return;
    const oldest = Math.min(...toasts.map((t) => t.createdAt));
    const delay = Math.max(0, oldest + AUTO_DISMISS_MS - Date.now());
    const timer = window.setTimeout(() => {
      const cutoff = Date.now() - AUTO_DISMISS_MS;
      setToasts((prev) => prev.filter((t) => t.createdAt > cutoff));
    }, delay);
    return () => window.clearTimeout(timer);
  }, [toasts]);

  return (
    <ToastContext.Provider value={value}>{children}</ToastContext.Provider>
  );
}

/**
 * Read the toast queue + actions. Throws if used outside a `<ToastProvider>`.
 */
export function useToasts(): ToastContextValue {
  const ctx = useContext(ToastContext);
  if (!ctx) {
    throw new Error("useToasts must be used inside a <ToastProvider>");
  }
  return ctx;
}

const NOOP_TOAST_CONTEXT: ToastContextValue = {
  toasts: [],
  addToast: () => "",
  dismissToast: () => {},
};

/**
 * Null-safe variant for components also mounted outside a
 * `<ToastProvider>` (test harnesses, isolated stories): toasts degrade
 * to no-ops instead of throwing. TASK-84: InspectorPanel calls this
 * because the task32 harness mounts it standalone.
 */
export function useToastsOptional(): ToastContextValue {
  const ctx = useContext(ToastContext);
  return ctx ?? NOOP_TOAST_CONTEXT;
}
