import { useEffect, useRef, useState } from "react";
import { exportToRust, type ExportWarning } from "../services/code-export";
import { getSceneSnapshot } from "../engine-bridge";
import { useDialogKeyboard } from "../hooks/useDialogKeyboard";

interface Props {
  onClose: () => void;
  /**
   * TASK-71: navigate to the entity a warning refers to (its
   * `entity_stable_id`). Wired by the container to the workspace
   * selection (`setSelectedEntityId`), the same mechanism the
   * hierarchy and inspector read. Optional so standalone mounts keep
   * rendering warnings as plain text.
   */
  onNavigateToEntity?: (entityStableId: string) => void;
}

export default function ExportRustModal({
  onClose,
  onNavigateToEntity,
}: Props) {
  const [source, setSource] = useState<string>("");
  const [warnings, setWarnings] = useState<ExportWarning[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  // TASK-70: visible outcome of the Copy action (success or failure reason).
  const [copyStatus, setCopyStatus] = useState<string | null>(null);
  // TASK-71: accessible-dialog pattern copied from SaveSceneModal —
  // `useDialogKeyboard` gives Escape-to-close (document-level, so it
  // works regardless of where focus is) plus a Tab focus trap while
  // the dialog is mounted.
  const { ref: overlayRef, onKeyDown: handleKeyDown } =
    useDialogKeyboard(onClose);
  const dialogRef = useRef<HTMLDivElement>(null);

  // Initial focus goes to the dialog itself (SaveSceneModal focuses
  // its input; the export dialog's first stop is the dialog frame,
  // and Tab then moves into the controls).
  useEffect(() => {
    dialogRef.current?.focus();
  }, []);

  useEffect(() => {
    async function doExport() {
      try {
        const snap = await getSceneSnapshot();
        const json = JSON.stringify(snap);
        const result = await exportToRust(json);
        setSource(result.source);
        setWarnings(result.warnings ?? []);
      } catch (e) {
        setError(String(e));
      } finally {
        setLoading(false);
      }
    }
    doExport();
  }, []);

  function handleDownload() {
    const blob = new Blob([source], { type: "text/rust" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = "scene.rs";
    a.click();
    URL.revokeObjectURL(url);
  }

  async function handleCopy() {
    try {
      await navigator.clipboard.writeText(source);
      setCopyStatus("Copied to clipboard.");
    } catch (e) {
      setCopyStatus(
        `Copy failed: ${e instanceof Error ? e.message : String(e)}`,
      );
    }
  }

  return (
    <div
      ref={overlayRef}
      className="modal-overlay"
      data-testid="export-rs-modal"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      onKeyDown={handleKeyDown}
    >
      <div
        ref={dialogRef}
        className="modal-content"
        role="dialog"
        aria-modal="true"
        aria-labelledby="export-rs-title"
        tabIndex={-1}
      >
        <h2 id="export-rs-title">Export Rust Code</h2>
        {loading && <p>Generating Rust code...</p>}
        {error && (
          <>
            <p className="error">{error}</p>
            <div className="modal-actions">
              <button onClick={onClose} data-testid="export-rs-close-btn">
                Close
              </button>
            </div>
          </>
        )}
        {!loading && !error && (
          <>
            {warnings.length > 0 && (
              <div className="export-warnings" data-testid="export-rs-warnings">
                <p>
                  {warnings.length}{" "}
                  {warnings.length === 1 ? "warning" : "warnings"}: parts of the
                  scene outside the supported export subset were not emitted.
                </p>
                <ul>
                  {warnings.map((w, i) => {
                    const label = `${
                      w.component_type_id ? `${w.component_type_id}: ` : ""
                    }${w.message}`;
                    const entityId = w.entity_stable_id;
                    return (
                      <li key={i} data-testid="export-rs-warning">
                        {entityId && onNavigateToEntity ? (
                          <button
                            type="button"
                            data-testid="export-rs-warning-navigate"
                            data-entity-stable-id={entityId}
                            onClick={() => {
                              onNavigateToEntity(entityId);
                              onClose();
                            }}
                          >
                            {label}
                          </button>
                        ) : (
                          label
                        )}
                      </li>
                    );
                  })}
                </ul>
              </div>
            )}
            <textarea
              readOnly
              value={source}
              data-testid="export-rs-source"
              className="export-source"
            />
            {copyStatus && (
              <p role="status" data-testid="export-rs-copy-status">
                {copyStatus}
              </p>
            )}
            <div className="modal-actions">
              <button
                onClick={handleDownload}
                data-testid="export-rs-download-btn"
              >
                Download scene.rs
              </button>
              <button onClick={handleCopy} data-testid="export-rs-copy-btn">
                Copy to Clipboard
              </button>
              <button onClick={onClose} data-testid="export-rs-close-btn">
                Close
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
