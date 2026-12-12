import { useCallback, useRef, type KeyboardEvent } from "react";

/**
 * Shared keyboard contract for modal dialogs (TASK-42): Escape
 * cancels from anywhere inside the dialog, and Tab/Shift+Tab cycle
 * within it so focus never escapes to the background app while
 * aria-modal="true" is announced. Attach `ref` + `onKeyDown` to the
 * overlay element; events from every descendant bubble to it.
 */
export function useDialogKeyboard(onEscape: () => void) {
  const ref = useRef<HTMLDivElement>(null);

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
