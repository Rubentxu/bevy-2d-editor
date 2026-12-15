import { useEffect, useRef, useState } from "react";

/**
 * TASK-114: shared Escape-cancel focus restore for Inspector fields.
 * Mirrors the TASK-30 rename contract (cancel returns focus to the
 * hierarchy row) and the TASK-97 row-focus target: the row is the
 * observable invoker keyboard users tabbed from into the Inspector.
 * Returns false when the row is not mounted (virtualized window), so
 * callers keep focus in the field instead of dropping it on <body>.
 */
export function focusEntityRow(entityId: string | undefined): boolean {
  if (!entityId || typeof document === "undefined") return false;
  const el = document.querySelector<HTMLElement>(
    `[data-testid="hierarchy-entity-${entityId}"]`,
  );
  if (!el || !el.isConnected) return false;
  el.focus({ preventScroll: true });
  return true;
}

/**
 * Deferred variant for draft-holding fields: callers revert their
 * draft state first, then invoke the returned trigger. The effect
 * moves focus only after that revert has rendered, so the blur the
 * focus move causes sees the reverted value and cannot commit the
 * cancelled draft. The nonce also forces a render when Escape is
 * pressed on an untouched field (same-value state would bail out).
 */
export function useEscapeFocusRestore(
  entityId: string | undefined,
): () => void {
  const [nonce, setNonce] = useState(0);
  const handledRef = useRef(0);
  useEffect(() => {
    if (nonce === 0 || nonce === handledRef.current) return;
    handledRef.current = nonce;
    focusEntityRow(entityId);
  }, [nonce, entityId]);
  return () => setNonce((n) => n + 1);
}
