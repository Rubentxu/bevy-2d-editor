/**
 * Pure toast-feedback decisions (TASK-550).
 *
 * Two small policies that used to live ad hoc:
 *
 * 1. Dedupe window: MenuBar's engine-starting warning (TASK-443)
 *    collapsed repeats within 1.5 s through a component-local ref,
 *    while `ToastProvider.addToast` happily stacked identical
 *    toasts (audit 2, shot 21: two failed Undos = two identical
 *    rows). The collapse rule now lives here, next to the queue
 *    that applies it, so every producer inherits it: same message
 *    + same severity, still visible (younger than the 5 s
 *    auto-dismiss), and repeated within `TOAST_DEDUPE_WINDOW_MS`
 *    of the previous attempt collapses into the toast already on
 *    screen. The window is measured from the last attempt
 *    (`lastRepeatedAt`), never from creation, so expiry stays
 *    anchored to the first appearance — collapsing a repeat
 *    does not extend the toast's life.
 *
 * 2. Code save/discard confirmations: the Ctrl+S shortcut and
 *    the Save/Discard-and-Leave guard resolved silently (audit 2:
 *    0 toasts, ambiguous silence). These formatters are the single
 *    localizable wording for those routes; they name the file so
 *    the confirmation is attributable, and degrade to the bare
 *    phrase when no file name is known.
 */

export type ToastSeverityLike = "success" | "warning" | "error" | "info";

/** Minimal shape the dedupe decision reads — `Toast` satisfies it. */
export interface ToastLike {
  id: string;
  message: string;
  severity: ToastSeverityLike;
  /** First-appearance timestamp; anchors auto-dismiss expiry. */
  createdAt: number;
  /** Last collapsed repeat, when one has happened. */
  lastRepeatedAt?: number;
}

/** Collapse window between repeats (MenuBar TASK-443 precedent). */
export const TOAST_DEDUPE_WINDOW_MS = 1_500;

/** Auto-dismiss horizon; a toast at/past it is no longer collapsible. */
export const TOAST_AUTO_DISMISS_MS = 5_000;

/**
 * The visible toast an identical repeat collapses into, or null
 * when the repeat must become a new toast. Boundaries mirror the
 * TASK-443 guard (`now - last < 1_500` collapses): a repeat
 * exactly at the window edge is a new toast, and a toast exactly
 * at the auto-dismiss horizon has already expired.
 */
export function findCollapsedToast(
  toasts: readonly ToastLike[],
  message: string,
  severity: ToastSeverityLike,
  now: number,
): ToastLike | null {
  return (
    toasts.find(
      (toast) =>
        toast.message === message &&
        toast.severity === severity &&
        now - toast.createdAt < TOAST_AUTO_DISMISS_MS &&
        now - (toast.lastRepeatedAt ?? toast.createdAt) <
          TOAST_DEDUPE_WINDOW_MS,
    ) ?? null
  );
}

/** TASK-550: brief confirmation for a persisted code file. */
export function codeSavedMessage(fileName: string | null | undefined): string {
  const name = fileName?.trim();
  return name ? `Saved code file "${name}"` : "Saved code file";
}

/** TASK-550: brief confirmation for discarded code changes. */
export function codeDiscardedMessage(
  fileName: string | null | undefined,
): string {
  const name = fileName?.trim();
  return name ? `Discarded changes in "${name}"` : "Discarded code changes";
}
