/**
 * ImportDialog — ADR-0041 implementation.
 *
 * Modal dialog for importing external source files (Aseprite, LDtk, Tiled).
 *
 * ## User flow
 *
 * 1. Select source file via the file picker (kept in a component ref)
 * 2. Choose destination (scene asset path)
 * 3. Click Import → calls `import_external_source_wasm`
 * 4. The import queues a real ChangeSet — it applies nothing. The dialog
 *    therefore shows a **queued (pending)** state with a link to the
 *    Change Workbench; only approval there applies the change. The same
 *    holds for Reimport (`reimport_external_source_wasm`): `queued` with
 *    `op_count`, `no-op` when unchanged, or an explicit `Unsupported:`
 *    rejection. This dialog never reports an import/reimport as applied.
 *
 * ## Conflict handling (ADR-0041 decision #3)
 *
 * Conflicts surface through the **Change Workbench** (existing panel),
 * NOT a separate modal. When the reimport diff carries editor-owned or
 * ownership conflicts, the queued state warns about them and the
 * "Review in Change Workbench" button switches to the panel.
 */

import { useCallback, useEffect, useRef, useState } from "react";
import {
  getExternalSource,
  importExternalSource,
  listImporters,
  reimportExternalSource,
  stageSourceFile,
  type ExternalSource,
  type ImporterDescriptor,
  type ReimportResult,
  SOURCE_KIND_LABELS,
} from "../services/importers";

interface Props {
  /** Whether the dialog is open. */
  isOpen: boolean;
  /** Callback to close the dialog. */
  onClose: () => void;
  /**
   * TASK-72: element that opened the dialog (the import trigger in
   * the container). Focus returns to it on close. Optional: when
   * absent, the element focused at open time is used.
   */
  openerRef?: React.RefObject<HTMLElement | null>;
  /**
   * Called after an import is actually applied. Import/reimport only
   * queue (TASK-49), so this dialog never fires it — approval in the
   * Change Workbench is the apply point.
   */
  onImported?: (resourceRef: string) => void;
  /** Called to switch to the Change Workbench panel. */
  onShowChangeWorkbench?: (changeSetId?: string) => void;
}

/**
 * State of the import operation.
 *
 * There is deliberately no "success/applied" phase: the backend queues
 * import and reimport ChangeSets for approval, so this dialog can only
 * honestly report `queued` (pending, with the workbench link), `noop`
 * (source unchanged), `unsupported`, or `error`.
 */
type ImportState =
  | { phase: "idle" }
  | { phase: "loading_importers" }
  | { phase: "ready"; importers: ImporterDescriptor[] }
  | { phase: "importing" }
  | {
      phase: "queued";
      changeSetId: string;
      opCount: number;
      /** Reimport diff summary, when the backend provided one. */
      diff?: ReimportResult["diff"];
      /** True when the diff carries editor-owned or ownership conflicts. */
      hasConflict: boolean;
    }
  | { phase: "noop"; sourceUri: string }
  | { phase: "unsupported"; message: string }
  | { phase: "error"; message: string };

/**
 * ImportDialog — modal for importing Aseprite, LDtk, and Tiled files.
 */
export default function ImportDialog({
  isOpen,
  onClose,
  openerRef,
  onShowChangeWorkbench,
}: Props) {
  // NOTE: `onImported` is intentionally not fired here. Import and
  // reimport only queue ChangeSets (TASK-49); a change is applied — and
  // the catalog should refresh — only when the queued set is approved
  // in the Change Workbench. The prop stays in the API for that future
  // approval-side wiring.
  const [state, setState] = useState<ImportState>({ phase: "idle" });
  const [selectedKind, setSelectedKind] = useState<string>("Aseprite");
  const [destinationPath, setDestinationPath] = useState<string>("");
  const [fileName, setFileName] = useState<string>("");
  // The selected File itself, owned by this component (no global DOM
  // lookup): set on pick, cleared on close.
  const fileRef = useRef<File | null>(null);
  const [existingSource, setExistingSource] = useState<ExternalSource | null>(
    null,
  );

  // Load available importers when dialog opens
  useEffect(() => {
    if (!isOpen) return;
    setState({ phase: "loading_importers" });

    listImporters()
      .then((result) => {
        if (!result.ok) {
          setState({ phase: "error", message: result.error });
          return;
        }
        setState({ phase: "ready", importers: result.value });
      })
      .catch((e) => {
        setState({
          phase: "error",
          message: e instanceof Error ? e.message : String(e),
        });
      });
  }, [isOpen]);

  // Reset on close
  useEffect(() => {
    if (!isOpen) {
      setState({ phase: "idle" });
      setDestinationPath("");
      setFileName("");
      setExistingSource(null);
      fileRef.current = null;
    }
  }, [isOpen]);

  const handleFileSelect = useCallback(
    async (e: React.ChangeEvent<HTMLInputElement>) => {
      const file = e.target.files?.[0];
      if (!file) return;

      fileRef.current = file;
      setFileName(file.name);

      // Check if this destination already has imported provenance (a
      // sidecar), so the UI can hint that Reimport is available. The
      // lookup key is the destination resource ref, which is what
      // `get_external_source_wasm` appends ".meta.json" to.
      const lookupRef = destinationPath || file.name;
      const result = await getExternalSource(lookupRef);
      if (result.ok && result.value !== null) {
        setExistingSource(result.value as ExternalSource);
        console.info(
          `[ImportDialog] ${lookupRef} was previously imported from ${result.value.source_uri}`,
        );
      } else {
        setExistingSource(null);
      }
    },
    [destinationPath],
  );

  const handleImport = useCallback(async () => {
    const file = fileRef.current;
    if (!destinationPath || !fileName || !file) return;

    setState({ phase: "importing" });

    const bytesB64 = await fileToBase64(file);
    if (!bytesB64) {
      setState({ phase: "error", message: "Selected file is empty" });
      return;
    }

    // Stage the source bytes at their URI so a later reimport can read
    // the (possibly changed) source back from the project store.
    const staged = await stageSourceFile(fileName, await file.text());
    if (!staged.ok) {
      setState({ phase: "error", message: staged.error });
      return;
    }

    const result = await importExternalSource(
      selectedKind,
      fileName,
      bytesB64,
      destinationPath,
    );

    if (!result.ok) {
      setState(
        result.error.startsWith("Unsupported")
          ? { phase: "unsupported", message: result.error }
          : { phase: "error", message: result.error },
      );
      return;
    }

    const importResult = result.value;
    console.info(`[ImportDialog] Import result:`, importResult);

    // The backend queued a real ChangeSet; nothing is applied yet. Show
    // the pending state with the Change Workbench link — never success.
    // `onImported` fires only once a change is actually applied, which
    // happens on approval in the Change Workbench, not here.
    const opCount = importResult.op_count ?? 0;
    if (opCount <= 0) {
      setState({
        phase: "error",
        message:
          "Import produced no operations; nothing was queued or applied.",
      });
      return;
    }
    setState({
      phase: "queued",
      changeSetId: importResult.change_set_id,
      opCount,
      hasConflict: false,
    });
  }, [selectedKind, fileName, destinationPath]);

  const handleReimport = useCallback(async () => {
    const file = fileRef.current;
    if (!fileName || !file) return;

    setState({ phase: "importing" });

    // The WASM reimport route re-reads the source bytes from the project
    // store by URI (TASK-49): stage the newly selected file there first,
    // then call the real reimport. Never fall back to a fresh import
    // with empty bytes.
    const staged = await stageSourceFile(fileName, await file.text(), {
      requireMirrorSync: true,
    });
    if (!staged.ok) {
      setState({ phase: "error", message: staged.error });
      return;
    }

    const result = await reimportExternalSource(fileName);

    if (!result.ok) {
      setState(
        result.error.startsWith("Unsupported")
          ? { phase: "unsupported", message: result.error }
          : { phase: "error", message: result.error },
      );
      return;
    }

    const reimport = result.value;
    if (reimport.status === "no-op") {
      setState({ phase: "noop", sourceUri: fileName });
      return;
    }

    // status === "queued": real ops wait in the Change Workbench and the
    // new sidecar stays stashed until approval commits it. Prior edits
    // are untouched. A diff with editor-owned/ownership conflicts warns
    // here but still routes to the same workbench.
    const diff = reimport.diff;
    setState({
      phase: "queued",
      changeSetId: reimport.change_set_id ?? "",
      opCount: reimport.op_count ?? 0,
      diff,
      hasConflict:
        (diff?.modified_editor ?? 0) > 0 ||
        (diff?.ownership_conflicts ?? 0) > 0,
    });
  }, [fileName]);

  const handleClose = useCallback(() => {
    if (state.phase === "importing") return; // Don't close while importing
    onClose();
  }, [state.phase, onClose]);

  // TASK-72: keyboard/focus contract. The dialog previously only
  // listened for Escape on its own div, which never received focus,
  // so Escape did nothing unless focus happened to be inside. Now:
  // on open, remember the opener (container-provided ref, else the
  // currently focused element) and move focus into the dialog; a
  // document-level capture listener closes on Escape from anywhere
  // (except while importing); on close, focus returns to the opener.
  const dialogRef = useRef<HTMLDivElement>(null);
  const rememberedOpenerRef = useRef<HTMLElement | null>(null);
  const wasOpenRef = useRef(false);

  useEffect(() => {
    if (isOpen && !wasOpenRef.current) {
      wasOpenRef.current = true;
      const active = document.activeElement;
      rememberedOpenerRef.current =
        openerRef?.current ??
        (active instanceof HTMLElement && active !== document.body
          ? active
          : null);
      dialogRef.current?.focus();
    } else if (!isOpen && wasOpenRef.current) {
      wasOpenRef.current = false;
      const opener = rememberedOpenerRef.current;
      rememberedOpenerRef.current = null;
      if (opener?.isConnected) opener.focus();
    }
  }, [isOpen, openerRef]);

  useEffect(() => {
    if (!isOpen || state.phase === "importing") return;
    const onDocumentKeyDown = (e: globalThis.KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.stopPropagation();
      handleClose();
    };
    document.addEventListener("keydown", onDocumentKeyDown, true);
    return () =>
      document.removeEventListener("keydown", onDocumentKeyDown, true);
  }, [isOpen, state.phase, handleClose]);

  if (!isOpen) return null;

  return (
    <div className="dialog-overlay" onClick={handleClose}>
      <div
        ref={dialogRef}
        className="dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="import-dialog-title"
        data-testid="import-dialog"
        tabIndex={-1}
        onClick={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          if (e.key === "Escape" && state.phase !== "importing") {
            handleClose();
          }
        }}
      >
        <h2 id="import-dialog-title">Import External Source</h2>

        {/* Phase: Loading */}
        {state.phase === "loading_importers" && (
          <p style={{ color: "#cbd5e0" }}>Loading importers...</p>
        )}

        {/* Phase: Ready */}
        {state.phase === "ready" && (
          <div className="import-dialog-body">
            {/* Source kind selector */}
            <div className="form-group">
              <label htmlFor="import-kind">Source Type</label>
              <select
                id="import-kind"
                value={selectedKind}
                onChange={(e) => setSelectedKind(e.target.value)}
              >
                <option value="Aseprite">{SOURCE_KIND_LABELS.Aseprite}</option>
                <option value="Ldtk">{SOURCE_KIND_LABELS.Ldtk}</option>
                <option value="Tiled">{SOURCE_KIND_LABELS.Tiled}</option>
              </select>
            </div>

            {/* File picker */}
            <div className="form-group">
              <label htmlFor="import-file">Source File</label>
              <input
                id="import-file"
                type="file"
                accept=".json,.ldtk"
                onChange={handleFileSelect}
              />
              {fileName && <span className="file-name">{fileName}</span>}
            </div>

            {/* Destination path */}
            <div className="form-group">
              <label htmlFor="import-destination">Destination Path</label>
              <input
                id="import-destination"
                type="text"
                placeholder="e.g. levels/world_1/level_1.json"
                value={destinationPath}
                onChange={(e) => setDestinationPath(e.target.value)}
              />
              <span className="hint">
                Where to store this asset in the project
              </span>
            </div>

            {existingSource && (
              <p className="hint" data-testid="import-existing-source">
                Previously imported from {existingSource.source_uri} — pick the
                updated file and choose Reimport to queue its changes.
              </p>
            )}

            {/* Import / Reimport buttons */}
            <div className="dialog-actions">
              <button type="button" onClick={handleClose}>
                Cancel
              </button>
              <button
                type="button"
                onClick={handleReimport}
                disabled={!fileName}
                data-testid="import-reimport-btn"
              >
                Reimport
              </button>
              <button
                type="button"
                className="primary"
                onClick={handleImport}
                disabled={!destinationPath || !fileName}
                data-testid="import-submit-btn"
              >
                Import
              </button>
            </div>
          </div>
        )}

        {/* Phase: Importing */}
        {state.phase === "importing" && (
          <div className="import-dialog-body">
            <p style={{ color: "#cbd5e0" }}>Importing...</p>
          </div>
        )}

        {/* Phase: Queued (pending — applied only on workbench approval) */}
        {state.phase === "queued" && (
          <div className="import-dialog-body" data-testid="import-queued">
            <p style={{ color: "#f6e05e" }}>
              Queued for review — not applied yet
            </p>
            <p style={{ color: "#cbd5e0", fontSize: 13 }}>
              {state.opCount} operation{state.opCount === 1 ? "" : "s"} pending
              approval in the Change Workbench. Nothing has been applied or
              persisted yet.
            </p>
            {state.hasConflict && (
              <p
                style={{ color: "#f6e05e", fontSize: 13 }}
                data-testid="import-conflict"
              >
                ⚠ Conflicts with editor-owned content detected — your prior
                edits are preserved until you approve.
              </p>
            )}
            {state.diff && (
              <div className="conflict-summary">
                <span>+{state.diff.added} added</span>
                <span>-{state.diff.removed} removed</span>
                <span>~{state.diff.modified_source} source-changed</span>
                <span className="conflict">
                  !{state.diff.modified_editor} editor-changed
                </span>
                {state.diff.ownership_conflicts > 0 && (
                  <span className="conflict">
                    ⚠ {state.diff.ownership_conflicts} conflicts
                  </span>
                )}
              </div>
            )}
            <div className="dialog-actions">
              <button type="button" onClick={handleClose}>
                Close
              </button>
              <button
                type="button"
                className="primary"
                data-testid="import-review-workbench-btn"
                onClick={() => {
                  onShowChangeWorkbench?.(state.changeSetId);
                  handleClose();
                }}
              >
                Review in Change Workbench
              </button>
            </div>
          </div>
        )}

        {/* Phase: No-op (source fingerprint unchanged) */}
        {state.phase === "noop" && (
          <div className="import-dialog-body" data-testid="import-noop">
            <p style={{ color: "#cbd5e0" }}>
              No changes — {state.sourceUri} is unchanged since the last import.
              Nothing was queued.
            </p>
            <div className="dialog-actions">
              <button type="button" className="primary" onClick={handleClose}>
                Done
              </button>
            </div>
          </div>
        )}

        {/* Phase: Unsupported (no real importer for this source) */}
        {state.phase === "unsupported" && (
          <div className="import-dialog-body" data-testid="import-unsupported">
            <p style={{ color: "#fc8181" }}>✕ {state.message}</p>
            <p style={{ color: "#cbd5e0", fontSize: 13 }}>
              This source cannot be imported or reimported right now. Nothing
              was queued or applied.
            </p>
            <div className="dialog-actions">
              <button type="button" onClick={handleClose}>
                Close
              </button>
            </div>
          </div>
        )}

        {/* Phase: Error */}
        {state.phase === "error" && (
          <div className="import-dialog-body">
            <p style={{ color: "#fc8181" }}>✕ {state.message}</p>
            <div className="dialog-actions">
              <button type="button" onClick={handleClose}>
                Close
              </button>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

/** Convert a File to a base64 string. */
function fileToBase64(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const result = reader.result as string;
      // Remove the data URL prefix (e.g., "data:application/octet-stream;base64,")
      const base64 = result.split(",")[1];
      resolve(base64 ?? "");
    };
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(file);
  });
}
