import { useEffect, useRef } from "react";
import { useDialogKeyboard } from "../hooks/useDialogKeyboard";

interface Props {
  logicalPath: string;
  onSave: () => void;
  onDiscard: () => void;
  onCancel: () => void;
  /**
   * TASK-492: a save is in flight for this dialog. Save/Discard
   * are disabled so the resolution can only be claimed once,
   * but Cancel (and Escape, via the keyboard contract) stay
   * live: cancelling during the flight settles the dialog and
   * blocks the continuation, without cancelling the write
   * already emitted to storage.
   */
  busy?: boolean;
}

/**
 * CodeUnsavedChangesDialog: TASK-28 dirty guard for the code editor.
 *
 * Mirrors AssetUnsavedChangesDialog (distinct testids, constraint
 * C-3): leaving code mode or closing the code tab with unsaved
 * edits defers the navigation behind this dialog instead of
 * silently dropping the in-memory CodeMirror content on unmount.
 */
export default function CodeUnsavedChangesDialog({
  logicalPath,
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
      data-testid="code-unsaved-dialog"
      onKeyDown={handleKeyDown}
    >
      <div
        className="dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="code-unsaved-dialog-title"
        aria-busy={busy}
      >
        <h3 id="code-unsaved-dialog-title">Unsaved Code Changes</h3>
        <p>
          Code file <strong>{logicalPath}</strong> has unsaved changes. Save
          before leaving the code editor?
        </p>
        {busy && (
          <p data-testid="code-unsaved-busy" role="status">
            Saving…
          </p>
        )}
        <div className="dialog-actions">
          <button
            className="primary"
            data-testid="code-unsaved-save-btn"
            onClick={onSave}
            disabled={busy}
          >
            Save and Leave
          </button>
          <button
            className="danger"
            data-testid="code-unsaved-discard-btn"
            onClick={onDiscard}
            disabled={busy}
          >
            Discard and Leave
          </button>
          <button
            ref={cancelRef}
            data-testid="code-unsaved-cancel-btn"
            onClick={onCancel}
          >
            Cancel
          </button>
        </div>
      </div>
    </div>
  );
}
