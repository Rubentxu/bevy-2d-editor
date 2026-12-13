import { useEffect, useState } from "react";
import { exportToRust, type ExportWarning } from "../services/code-export";
import { getSceneSnapshot } from "../engine-bridge";

interface Props {
  onClose: () => void;
}

export default function ExportRustModal({ onClose }: Props) {
  const [source, setSource] = useState<string>("");
  const [warnings, setWarnings] = useState<ExportWarning[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  // TASK-70: visible outcome of the Copy action (success or failure reason).
  const [copyStatus, setCopyStatus] = useState<string | null>(null);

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
    <div className="modal-overlay" data-testid="export-rs-modal">
      <div className="modal-content">
        <h2>Export Rust Code</h2>
        {loading && <p>Generating Rust code...</p>}
        {error && <p className="error">{error}</p>}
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
                  {warnings.map((w, i) => (
                    <li key={i} data-testid="export-rs-warning">
                      {w.component_type_id ? `${w.component_type_id}: ` : ""}
                      {w.message}
                    </li>
                  ))}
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
              <button onClick={onClose}>Close</button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
