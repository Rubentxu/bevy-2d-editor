import { useCallback, useEffect, useRef, type KeyboardEvent } from "react";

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
 * not double-fire; when focus IS inside, the overlay handler runs
 * first and stops the event before it reaches the document.
 */
export function useDialogKeyboard(onEscape: () => void) {
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const onDocumentKeyDown = (e: globalThis.KeyboardEvent) => {
      if (e.key !== "Escape" || !ref.current?.isConnected) return;
      e.stopPropagation();
      onEscape();
    };
    document.addEventListener("keydown", onDocumentKeyDown);
    return () => document.removeEventListener("keydown", onDocumentKeyDown);
  }, [onEscape]);

  const onKeyDown = useCallback(
    (e: KeyboardEvent<HTMLDivElement>) => {
      if (e.key === "Escape") {
        e.stopPropagation();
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
