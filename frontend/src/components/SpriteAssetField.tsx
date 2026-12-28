import { useEffect, useRef, useState } from "react";
import { useAssetFiles } from "../hooks/useAssetFiles";
import { useDiagnosticList } from "../hooks/useDiagnostics";
import { DIAGNOSTICS_CAPABILITY } from "../services/diagnostics-observation";
import { importAssetFile, type AssetFile } from "../services/asset-files";
import { readAssetFileBytesShared } from "../services/asset-files-store";
import { focusEntityRow, useEscapeFocusRestore } from "./entityFocus";

/**
 * SpriteAssetField (TASK-65) — authoring control for
 * `editor.Sprite2D.asset`, rendered by ComponentCard in place of the
 * generic free-text editor for that one field.
 *
 * - A select lists the image assets already in `resources/`
 *   (`listAssetFiles` via `useAssetFiles`), so assigning no longer
 *   requires memorizing the exact id. Selecting commits immediately
 *   through the same `onCommit("asset", value)` channel as every
 *   other field (undo via `SetComponentField`).
 * - The free-text input stays as the fallback for typed ids; it
 *   keeps the previous commit-on-blur behaviour and `aria-label`
 *   (`asset`) of `StringEditor`.
 * - A thumbnail of the selected image is shown when the asset
 *   exists (bytes via the shared session OPFS read, TASK-722; blob URL
 *   revoked on change/unmount).
 * - An id that does not resolve gets a visible diagnostic line in
 *   the card: the Rust preview records the failure and exposes it
 *   through `get_sprite_image_diagnostics` (engine bridge), read
 *   through the shared diagnostics observation (TASK-721); while that
 *   entry has not landed yet, the loaded file list already proves the
 *   id is missing from `resources/`. The full diagnostics surface is
 *   TASK-68; this is only the card-local consumption.
 * - "Import image" writes a PNG into `resources/` through the
 *   existing `importAssetFile` service and selects it in one
 *   gesture; success/error are announced inline (`role=status` /
 *   `role=alert`), never console-only.
 */
export default function SpriteAssetField({
  value,
  onCommit,
  entityId,
}: {
  value: string;
  onCommit: (newValue: string) => void;
  entityId?: string;
}) {
  const {
    files,
    loading,
    stale,
    error: assetFilesError,
    refresh,
    revision,
  } = useAssetFiles();
  const [local, setLocal] = useState(value);
  const [importing, setImporting] = useState(false);
  const [importStatus, setImportStatus] = useState<string | null>(null);
  const [importError, setImportError] = useState<string | null>(null);
  const restoreFocus = useEscapeFocusRestore(entityId);
  const [thumbnailUrl, setThumbnailUrl] = useState<string | null>(null);
  const imageDiagnostics = useDiagnosticList(DIAGNOSTICS_CAPABILITY.images);
  const fileInputRef = useRef<HTMLInputElement>(null);

  // Keep the free-text mirror in sync when the value changes
  // elsewhere (selector pick, revert, multi-edit refresh).
  useEffect(() => {
    setLocal(value);
  }, [value]);

  const imageFiles: AssetFile[] = files.filter(
    (f) =>
      f.kind === "Texture" ||
      f.mime_type.startsWith("image/") ||
      /\.png$/i.test(f.id),
  );
  const valueInList = files.some((f) => f.id === value);

  // Thumbnail for the currently referenced asset, when it exists.
  useEffect(() => {
    let alive = true;
    let objectUrl: string | null = null;
    setThumbnailUrl(null);
    if (!value) return;
    const file = files.find((f) => f.id === value);
    if (!file) return;
    readAssetFileBytesShared(value)
      .then((bytes) => {
        if (!alive) return;
        const blob = new Blob([new Uint8Array(bytes)], {
          type: file.mime_type || "image/png",
        });
        objectUrl = URL.createObjectURL(blob);
        setThumbnailUrl(objectUrl);
      })
      .catch(() => {
        // Missing/unreadable asset: the diagnostic line below is
        // the visible explanation; no thumbnail is rendered.
      });
    return () => {
      alive = false;
      if (objectUrl) URL.revokeObjectURL(objectUrl);
    };
  }, [value, files, revision]);

  // TASK-721: derive this asset's bridge diagnostic from the shared
  // sprite-image observation instead of polling per component. On a failed
  // read the shared store keeps its last valid items stale, preserving the
  // previous message; the file-list check below still covers a fresh id.
  const bridgeHit = value
    ? imageDiagnostics.items.find(
        (d) => typeof d === "object" && d !== null && d.asset === value,
      )
    : undefined;
  const bridgeDiagnostic =
    value && bridgeHit ? String(bridgeHit.error ?? "asset not found") : null;

  // TASK-722: a stale/failed catalog is not proof the id is missing from
  // resources/; the catalog status line below carries that indication.
  const missingFromList = value !== "" && !loading && !stale && !valueInList;
  // TASK-366: readable main line (no storage path as headline); the
  // exact diagnostic sentence is preserved in the collapsed details
  // below so support/diagnostics keep the precise wording.
  const warning =
    value === ""
      ? null
      : `Image not found: "${value}" — showing a magenta placeholder. Import the image or pick one from the list.`;
  const warningExact =
    value === ""
      ? null
      : bridgeDiagnostic !== null
        ? `Image not found: "${value}" is not in resources/ - showing magenta fallback. ${bridgeDiagnostic}`
        : missingFromList
          ? `Image not found: "${value}" is not in resources/ - showing magenta fallback. Import the image or pick one from the list.`
          : null;
  const showWarning = warning !== null && warningExact !== null;

  const handleImportFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (fileInputRef.current) fileInputRef.current.value = "";
    if (!file) return;
    setImporting(true);
    setImportError(null);
    setImportStatus(null);
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      const mime =
        file.type ||
        (/\.png$/i.test(file.name) ? "image/png" : "application/octet-stream");
      const asset = await importAssetFile(file.name, mime, bytes);
      await refresh();
      setImportStatus(`Imported image "${asset.id}".`);
      onCommit(asset.id);
    } catch (err) {
      setImportError(
        `Image import failed: ${err instanceof Error ? err.message : String(err)}`,
      );
    } finally {
      setImporting(false);
    }
  };

  return (
    <div data-testid="sprite-asset-field">
      <div className="field" data-testid="field-asset">
        {/* TASK-366: legible label first; the bridge field name stays
            available in the tooltip (and the aria-label below). */}
        <span className="field-label" title="asset">
          Image
        </span>
        <select
          value={value}
          onChange={(e) => onCommit(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Escape") focusEntityRow(entityId);
          }}
          aria-label="Sprite image"
          data-testid="sprite-asset-picker"
        >
          <option value="">(no image)</option>
          {value !== "" && !valueInList && (
            <option value={value}>{value} (not imported)</option>
          )}
          {imageFiles.map((f) => (
            <option key={f.id} value={f.id}>
              {f.id}
            </option>
          ))}
        </select>
        {thumbnailUrl && (
          <img
            className="sprite-asset-thumbnail"
            src={thumbnailUrl}
            alt=""
            data-testid="sprite-asset-thumbnail"
          />
        )}
      </div>
      <div className="field">
        <span className="field-label" title="asset path">
          Image name
        </span>
        <input
          type="text"
          value={local}
          onChange={(e) => setLocal(e.target.value)}
          onBlur={() => onCommit(local)}
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              setLocal(value);
              restoreFocus();
            } else if (e.key === "Enter") {
              // TASK-154: Enter commits like blur (onBlur above).
              e.preventDefault();
              e.stopPropagation();
              (e.target as HTMLInputElement).blur();
            }
          }}
          aria-label="asset"
          data-testid="sprite-asset-text-input"
        />
      </div>
      <div className="field">
        <span className="field-label">image file</span>
        <button
          type="button"
          disabled={importing}
          onClick={() => fileInputRef.current?.click()}
          aria-label="Import image"
          data-testid="sprite-asset-import-btn"
        >
          Import image…
        </button>
        <input
          ref={fileInputRef}
          type="file"
          accept=".png,image/png"
          hidden
          aria-label="Import image file"
          data-testid="sprite-asset-import-input"
          onChange={(e) => void handleImportFile(e)}
        />
      </div>
      {importStatus && (
        <div role="status" data-testid="sprite-asset-import-status">
          {importStatus}
        </div>
      )}
      {importError && (
        <div role="alert" data-testid="sprite-asset-import-error">
          {importError}
        </div>
      )}
      {assetFilesError && (
        <div role="alert" data-testid="sprite-asset-files-error">
          Asset file list failed to refresh: {assetFilesError}
          {stale ? " (showing previous list)" : ""}{" "}
          <button
            type="button"
            data-testid="sprite-asset-files-retry"
            onClick={() => void refresh()}
          >
            Retry
          </button>
        </div>
      )}
      {!assetFilesError && stale && (
        <div role="status" data-testid="sprite-asset-files-stale">
          Asset file list is refreshing…
        </div>
      )}
      {showWarning && (
        <div
          className="material-preset-diagnostic sprite-asset-diagnostic"
          role="alert"
          data-testid="sprite-asset-diagnostic"
        >
          {warning}
          {/* TASK-366: exact diagnostic wording preserved, collapsed. */}
          <details data-testid="sprite-asset-diagnostic-details">
            <summary>Details</summary>
            <span>{warningExact}</span>
          </details>
        </div>
      )}
    </div>
  );
}
