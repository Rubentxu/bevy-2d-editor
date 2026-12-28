import { useEffect, useRef } from "react";
import { useDialogKeyboard } from "../hooks/useDialogKeyboard";

interface Props {
  sourceName: string;
  onSave: () => void;
  onDiscard: () => void;
  onCancel: () => void;
  /**
   * TASK-720: a save/discard flight for this dialog is in
   * progress. Save/Discard are disabled so the resolution can
   * only be claimed once, but Cancel (and Escape) stay live:
   * cancelling during the flight settles the dialog and blocks
   * the continuation, without cancelling the write already
   * emitted. Mirrors `CodeUnsavedChangesDialog` (TASK-492).
   */
  busy?: boolean;
}

export default function UnsavedChangesDialog({
  sourceName,
  onSave,
  onDiscard,
  onCancel,
  busy = false,
}: Props) {
  // TASK-118: modal keyboard contract via useDialogKeyboard
  // (Escape cancels, Tab/Shift+Tab trapped, focus restored to the
  // opener on close). Initial focus goes to Cancel, the safe
  // default, mirroring ConfirmDialog.
  const { ref: overlayRef, onKeyDown: handleKeyDown } =
    useDialogKeyboard(onCancel);
  const cancelRef = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    cancelRef.current?.focus();
  }, []);

  return (
    <div
      ref={overlayRef}
      className="dialog-overlay"
      data-testid="unsaved-dialog"
      onKeyDown={handleKeyDown}
    >
      <div
        className="dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="unsaved-dialog-title"
        aria-busy={busy}
      >
        <h3 id="unsaved-dialog-title">Unsaved Changes</h3>
        <p>
          Scene <strong>{sourceName}</strong> has unsaved changes.
        </p>
        {busy && (
          <p data-testid="unsaved-busy" role="status">
            Saving…
          </p>
        )}
        <div className="dialog-actions">
          <button
            className="primary"
            data-testid="unsaved-save-btn"
            onClick={onSave}
            disabled={busy}
          >
            Save
          </button>
          <button
            className="danger"
            data-testid="unsaved-discard-btn"
            onClick={onDiscard}
            disabled={busy}
          >
            Discard
          </button>
          <button
            ref={cancelRef}
            data-testid="unsaved-cancel-btn"
            onClick={onCancel}
          >
            Cancel
          </button>
        </div>
      </div>
    </div>
  );
}
