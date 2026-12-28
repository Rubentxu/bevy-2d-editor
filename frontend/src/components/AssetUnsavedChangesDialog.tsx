import { useEffect, useRef } from "react";
import { useDialogKeyboard } from "../hooks/useDialogKeyboard";

interface Props {
  logicalPath: string;
  unsavedCount: number;
  onSave: () => void;
  onDiscard: () => void;
  onCancel: () => void;
  /**
   * TASK-720: a save flight for this dialog is in progress.
   * Save/Discard are disabled so the resolution can only be
   * claimed once, but Cancel (and Escape) stay live: cancelling
   * during the flight settles the dialog and blocks the
   * continuation. Mirrors `CodeUnsavedChangesDialog` (TASK-492).
   */
  busy?: boolean;
}

/**
 * AssetUnsavedChangesDialog: dirty-guard dialog for Scene Asset authoring.
 *
 * Per design D4 / spec S12:
 * - Title: "Unsaved Scene Asset Changes"
 * - Body: "Scene Asset **{logicalPath}** has {unsavedCount} unsaved edit(s). Save before leaving authoring mode?"
 * - Distinct testids from scene UnsavedChangesDialog (constraint C-3)
 */
export default function AssetUnsavedChangesDialog({
  logicalPath,
  unsavedCount,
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
      data-testid="asset-unsaved-dialog"
      onKeyDown={handleKeyDown}
    >
      <div
        className="dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="asset-unsaved-dialog-title"
        aria-busy={busy}
      >
        <h3 id="asset-unsaved-dialog-title">Unsaved Scene Asset Changes</h3>
        <p>
          Scene Asset <strong>{logicalPath}</strong> has {unsavedCount} unsaved
          edit(s). Save before leaving authoring mode?
        </p>
        {busy && (
          <p data-testid="asset-unsaved-busy" role="status">
            Saving…
          </p>
        )}
        <div className="dialog-actions">
          <button
            className="primary"
            data-testid="asset-unsaved-save-btn"
            onClick={onSave}
            disabled={busy}
          >
            Save and Leave
          </button>
          <button
            className="danger"
            data-testid="asset-unsaved-discard-btn"
            onClick={onDiscard}
            disabled={busy}
          >
            Discard and Leave
          </button>
          <button
            ref={cancelRef}
            data-testid="asset-unsaved-cancel-btn"
            onClick={onCancel}
          >
            Cancel
          </button>
        </div>
      </div>
    </div>
  );
}
