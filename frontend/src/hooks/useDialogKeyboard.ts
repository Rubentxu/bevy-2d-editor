import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  type KeyboardEvent,
  type RefObject,
} from "react";

/**
 * Shared keyboard contract for modal dialogs (TASK-42): Escape
 * cancels while the dialog is mounted, and Tab/Shift+Tab cycle
 * within it so focus never escapes to the background app while
 * aria-modal="true" is announced. Attach `ref` + `onKeyDown` to the
 * overlay element; events from every descendant bubble to it.
 *
 * Escape is ALSO listened for at document level: the overlay handler
 * only fires when focus is inside the dialog, but initial focus is
 * applied by a passive effect that may not have run yet when the
 * user presses Escape (TASK-42 F9 CI failure — keydown targeted
 * <body> and the modal stayed open). The document listener stops
 * propagation so global Escape shortcuts (App selection-clear) do
 * not double-fire.
 *
 * Two details make that listener race-free (F9 still flaked ~50%
 * in CI after the bubble-phase document listener was added):
 * registration uses a layout effect, so the listener exists
 * synchronously at DOM commit — before paint and before any
 * observer can see the dialog — instead of whenever the scheduler
 * flushes passive effects under load; and it listens in the
 * capture phase, so no bubble-phase handler between the target
 * and the document (e.g. a still-mounted palette's Escape) can
 * swallow the key before it arrives. When focus IS inside, the
 * capture listener fires first and stops the event, so the
 * overlay handler below remains only as a safety net.
 */
export interface DialogKeyboardOptions {
  /**
   * TASK-72 (additive, optional): persistent opener element supplied
   * by the container (e.g. the File menu trigger, whose menu item
   * unmounts on select). When present and still connected at close,
   * focus returns to it in preference to the element captured at
   * mount. Existing callers pass nothing and keep prior behavior.
   */
  openerRef?: RefObject<HTMLElement | null>;
}

export function useDialogKeyboard(
  onEscape: () => void,
  options?: DialogKeyboardOptions,
) {
  const ref = useRef<HTMLDivElement>(null);
  const optionsRef = useRef(options);
  useEffect(() => {
    optionsRef.current = options;
  }, [options]);
  // TASK-72 (additive): remember the element focused when the dialog
  // mounted (the opener) and return focus to it on unmount, so closing
  // with Escape/Close does not drop focus on <body>. Guarded: only
  // restores when the opener is still connected and focus was inside
  // the dialog (or already lost to <body>); dialogs that manage their
  // own focus target (ImportDialog, always-mounted) do not rely on
  // this and see no behavior change beyond the unmount restore.
  const openerRef = useRef<Element | null>(null);
  // TASK-90: set when a close was initiated by Escape (either path
  // below). An Escape close must return focus to the opener even if
  // focus had moved outside the dialog by then (see cleanup).
  const escapeCloseRef = useRef(false);

  // Capture/restore lives in its own mount-only effect: `onEscape`
  // identity changes on parent re-renders, and restoring focus from
  // the listener effect's cleanup would fire mid-session.
  useLayoutEffect(() => {
    openerRef.current = document.activeElement;
    return () => {
      const supplied = optionsRef.current?.openerRef?.current;
      const opener =
        supplied instanceof HTMLElement && supplied.isConnected
          ? supplied
          : openerRef.current;
      const active = document.activeElement;
      const focusInsideOrLost =
        active === document.body ||
        (ref.current?.contains(active) ?? false) ||
        active === ref.current;
      if (
        opener instanceof HTMLElement &&
        opener.isConnected &&
        opener !== ref.current &&
        // TASK-90: an Escape-initiated close always restores. The
        // inside-or-body guard alone skipped the restore whenever
        // focus sat outside the dialog at close time (e.g. a click
        // that moved focus before its commit flushed under load),
        // stranding focus there — or on <body> once that element
        // unmounted — instead of returning it to the opener.
        (escapeCloseRef.current || focusInsideOrLost)
      ) {
        opener.focus();
        // Backstop for the same race one frame later: if that focus
        // was lost again during the deletion commit or the passive
        // flush that follows it (deferred under load), re-assert it
        // once the commit has settled. Never steal focus back when a
        // modal dialog is already mounted: a close followed by an
        // immediate reopen (TASK-42 F3) would otherwise yank focus
        // out of the new dialog's input into the opener.
        requestAnimationFrame(() => {
          if (!opener.isConnected || document.activeElement === opener) {
            return;
          }
          if (document.querySelector('[role="dialog"][aria-modal="true"]')) {
            return;
          }
          opener.focus();
        });
      }
    };
  }, []);

  useLayoutEffect(() => {
    const onDocumentKeyDown = (e: globalThis.KeyboardEvent) => {
      if (e.key !== "Escape" || !ref.current?.isConnected) return;
      e.stopPropagation();
      escapeCloseRef.current = true;
      onEscape();
    };
    document.addEventListener("keydown", onDocumentKeyDown, true);
    return () =>
      document.removeEventListener("keydown", onDocumentKeyDown, true);
  }, [onEscape]);

  const onKeyDown = useCallback(
    (e: KeyboardEvent<HTMLDivElement>) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        escapeCloseRef.current = true;
        onEscape();
        return;
      }
      if (e.key !== "Tab" || !ref.current) return;
      const focusable = Array.from(
        ref.current.querySelectorAll<HTMLElement>(
          'button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])',
        ),
      );
      if (focusable.length === 0) return;
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      const active = document.activeElement;
      if (e.shiftKey && active === first) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && active === last) {
        e.preventDefault();
        first.focus();
      }
    },
    [onEscape],
  );

  return { ref, onKeyDown };
}
