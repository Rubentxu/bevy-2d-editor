interface Props {
  logicalPath: string;
  onSave: () => void;
  onDiscard: () => void;
  onCancel: () => void;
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
}: Props) {
  return (
    <div className="dialog-overlay" data-testid="code-unsaved-dialog">
      <div className="dialog">
        <h3>Unsaved Code Changes</h3>
        <p>
          Code file <strong>{logicalPath}</strong> has unsaved changes. Save
          before leaving the code editor?
        </p>
        <div className="dialog-actions">
          <button
            className="primary"
            data-testid="code-unsaved-save-btn"
            onClick={onSave}
          >
            Save and Leave
          </button>
          <button
            className="danger"
            data-testid="code-unsaved-discard-btn"
            onClick={onDiscard}
          >
            Discard and Leave
          </button>
          <button data-testid="code-unsaved-cancel-btn" onClick={onCancel}>
            Cancel
          </button>
        </div>
      </div>
    </div>
  );
}
