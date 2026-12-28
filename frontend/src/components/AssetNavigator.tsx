/**
 * AssetNavigator — collapsible tree of asset buckets in the left dock.
 *
 * TASK-69 honesty pass: every section row is a real button that either
 * opens its real collection surface or expands an inline list of the
 * collection's real items (from the same hooks/services that feed the
 * count). Counts always come from live state — never literals. Rows
 * whose collection has no real surface anywhere in the app (the old
 * "Built-in" Primitives/Samples placeholders, count hardcoded to 0)
 * were removed rather than kept as decoration.
 *
 * Row routing (existing production bridges, same idiom as SearchTab):
 *  - Scenes      → expand inline list of scene names (useScenes);
 *                  rows switch scenes via the `__switchScene` bridge
 *                  (TASK-537, same dirty guard as the scene tabs)
 *  - Scene Assets→ switch to asset-authoring mode (ProjectAssetBrowser)
 *  - Code        → switch to code mode (CodeEditor file list)
 *  - Tilesets    → toggle the TilesetPanel (palette command bridge);
 *                  count from listTilesets(), the panel's own service
 *  - Files       → expand inline list of asset file names (useAssetFiles)
 * When a bridge is unavailable (surface previews), navigation rows fall
 * back to expanding their inline item list so the row still opens the
 * real collection instead of doing nothing.
 */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useScenes } from "../hooks/useScenes";
import { useSceneAssets } from "../hooks/useSceneAssets";
import { SCENE_ASSET_RESOURCE_LABELS } from "../hooks/scene-assets-controller";
import { useCodeFiles } from "../hooks/useCodeFiles";
import { useAssetFiles } from "../hooks/useAssetFiles";
import { deleteAssetFile, importAssetFile } from "../services/asset-files";
import { listTilesets } from "../services/tilesets";

interface Section {
  key: string;
  label: string;
  icon: string;
  /** null = not loaded yet; the badge is omitted rather than showing a fake 0. */
  count: number | null;
  /** Real item labels shown when the row expands inline (or as fallback). */
  items: string[];
  /**
   * TASK-89: for the Files section, the imported asset files with their
   * registry ids so each row can offer a real delete action
   * (`deleteAssetFile` → bridge `delete_asset_file`, which removes the
   * binary and its metadata sidecar from OPFS).
   */
  files?: { id: string; name: string }[];
  /**
   * TASK-537: for the Scenes section, the real scenes with ids so
   * each row can switch to that scene (via `__switchScene`).
   */
  scenes?: { id: string; name: string }[];
  emptyLabel: string;
  /**
   * When set, activating the row navigates to that existing surface via
   * the production window bridges; the handler reports whether the
   * bridge was available. Absent = expand the inline item list.
   */
  navigate?: () => boolean;
}

function CountBadge({
  sectionKey,
  count,
}: {
  sectionKey: string;
  count: number;
}) {
  return (
    <span
      className="asset-navigator-count"
      data-testid={`asset-navigator-count-${sectionKey}`}
    >
      {count}
    </span>
  );
}

/**
 * TASK-155: per-file outcome of a batch import, in pick order. The
 * batch is one queue over the same `importAssetFile` service the
 * single-file flow (TASK-65) uses, so every entry goes through the
 * same decode-validation and bridge registration.
 */
type BatchImportEntry = {
  name: string;
  status: "pending" | "importing" | "imported" | "error";
  message?: string;
};

type WindowBridges = {
  __setEditorMode?: (mode: string) => void;
  __executeCommand?: (commandId: string) => void;
  /** TASK-537: scene switch, installed by useSceneHandlers. */
  __switchScene?: (sceneId: string) => void;
};

function switchSceneById(sceneId: string): boolean {
  const bridge = (window as unknown as WindowBridges).__switchScene;
  if (typeof bridge !== "function") return false;
  bridge(sceneId);
  return true;
}

function switchEditorMode(mode: "asset-authoring" | "code"): boolean {
  const bridge = (window as unknown as WindowBridges).__setEditorMode;
  if (typeof bridge !== "function") return false;
  bridge(mode);
  return true;
}

function toggleTilesetPanel(): boolean {
  // Same command the palette entry "Toggle Tileset" runs
  // (view.toggle-tileset in useAppCommandPalette), executed through the
  // production __executeCommand bridge installed by useSearchBridges.
  const execute = (window as unknown as WindowBridges).__executeCommand;
  if (typeof execute !== "function") return false;
  execute("view.toggle-tileset");
  return true;
}

interface FolderProps {
  label: string;
  icon: string;
  defaultOpen: boolean;
  sections: Section[];
  testId: string;
  /** TASK-89: delete flow for imported asset files (Files section rows). */
  confirmDeleteId?: string | null;
  deletingId?: string | null;
  onRequestDeleteFile?: (id: string) => void;
  onCancelDeleteFile?: () => void;
  onConfirmDeleteFile?: (id: string, name: string) => void;
}

function Folder({
  label,
  icon,
  defaultOpen,
  sections,
  testId,
  confirmDeleteId = null,
  deletingId = null,
  onRequestDeleteFile,
  onCancelDeleteFile,
  onConfirmDeleteFile,
}: FolderProps) {
  const [open, setOpen] = useState(defaultOpen);
  const [expandedKey, setExpandedKey] = useState<string | null>(null);
  return (
    <div className="asset-navigator-folder" data-testid={testId}>
      <button
        type="button"
        className="asset-navigator-folder-header"
        onClick={() => setOpen((v) => !v)}
        aria-expanded={open}
      >
        <span className="asset-navigator-caret">{open ? "▾" : "▸"}</span>
        <span className="asset-navigator-icon">{icon}</span>
        <span className="asset-navigator-label">{label}</span>
      </button>
      {open && (
        <ul className="asset-navigator-section-list">
          {sections.map((s) => {
            const expanded = expandedKey === s.key;
            return (
              <li key={s.key}>
                <button
                  type="button"
                  className="asset-navigator-folder-header asset-navigator-section-row"
                  data-testid={`asset-navigator-section-${s.key}`}
                  aria-label={`${s.label}${
                    s.count !== null
                      ? `, ${s.count} item${s.count === 1 ? "" : "s"}`
                      : ""
                  }`}
                  aria-expanded={s.navigate ? undefined : expanded}
                  onClick={() => {
                    // Navigation rows report whether the bridge handled
                    // the activation; unhandled rows expand inline so
                    // they always open the real collection.
                    if (s.navigate?.()) return;
                    setExpandedKey((cur) => (cur === s.key ? null : s.key));
                  }}
                >
                  {!s.navigate && (
                    <span className="asset-navigator-caret">
                      {expanded ? "▾" : "▸"}
                    </span>
                  )}
                  <span className="asset-navigator-icon">{s.icon}</span>
                  <span className="asset-navigator-label">{s.label}</span>
                  {s.count !== null && (
                    <CountBadge sectionKey={s.key} count={s.count} />
                  )}
                </button>
                {expanded && (
                  <ul
                    className="asset-navigator-section-list"
                    data-testid={`asset-navigator-items-${s.key}`}
                  >
                    {s.scenes && s.scenes.length > 0 ? (
                      s.scenes.map((scene) => (
                        <li key={scene.id}>
                          <button
                            type="button"
                            className="asset-navigator-scene-row"
                            data-testid={`asset-scene-row-${scene.id}`}
                            onClick={() => switchSceneById(scene.id)}
                          >
                            {scene.name}
                          </button>
                        </li>
                      ))
                    ) : s.files && s.files.length > 0 ? (
                      s.files.map((file) => (
                        <li
                          key={file.id}
                          data-testid={`asset-file-row-${file.name}`}
                        >
                          <span>{file.name}</span>{" "}
                          {confirmDeleteId === file.id ? (
                            <>
                              <button
                                type="button"
                                disabled={deletingId === file.id}
                                onClick={() =>
                                  onConfirmDeleteFile?.(file.id, file.name)
                                }
                                data-testid={`asset-file-delete-confirm-${file.name}`}
                              >
                                {deletingId === file.id
                                  ? "Deleting…"
                                  : "Confirm delete"}
                              </button>
                              <button
                                type="button"
                                disabled={deletingId === file.id}
                                onClick={() => onCancelDeleteFile?.()}
                                data-testid={`asset-file-delete-cancel-${file.name}`}
                              >
                                Cancel
                              </button>
                            </>
                          ) : (
                            <button
                              type="button"
                              aria-label={`Delete imported image ${file.name}`}
                              title={`Delete ${file.name} from resources/`}
                              onClick={() => onRequestDeleteFile?.(file.id)}
                              data-testid={`asset-file-delete-${file.name}`}
                            >
                              Delete
                            </button>
                          )}
                        </li>
                      ))
                    ) : s.items.length > 0 ? (
                      s.items.map((item, i) => (
                        <li key={`${item}-${i}`}>{item}</li>
                      ))
                    ) : (
                      <li>{s.emptyLabel}</li>
                    )}
                  </ul>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}

export default function AssetNavigator() {
  const {
    scenes,
    error: scenesError,
    stale: scenesStale,
    refresh: refreshScenes,
  } = useScenes();
  const {
    entries,
    errors: sceneAssetErrors,
    refreshCatalog,
    refreshLogState,
    refreshInstances,
  } = useSceneAssets();
  const { files } = useCodeFiles();
  const {
    files: assetFiles,
    stale: assetFilesStale,
    error: assetFilesError,
    refresh,
  } = useAssetFiles();

  // Tileset count/names from the same service the TilesetPanel uses, so
  // the badge can never disagree with the panel. null until the first
  // successful load (badge omitted, never a literal 0). Refreshed on
  // mount, on a slow interval (panel-side creates/deletes), and when the
  // Tilesets row is activated.
  const [tilesetNames, setTilesetNames] = useState<string[] | null>(null);
  const refreshTilesets = useCallback(async () => {
    try {
      const list = await listTilesets();
      setTilesetNames(list.map((t) => t.name));
    } catch {
      // Keep the previous value (or null = unknown). The TilesetPanel
      // surface itself reports load failures; the badge stays omitted
      // instead of inventing a count.
    }
  }, []);
  useEffect(() => {
    void refreshTilesets();
    const interval = setInterval(() => void refreshTilesets(), 5000);
    return () => clearInterval(interval);
  }, [refreshTilesets]);

  const projectSections = useMemo<Section[]>(
    () => [
      {
        key: "scenes",
        label: "Scenes",
        icon: "🎬",
        count: scenes.length,
        items: scenes.map((s) => s.name),
        scenes: scenes.map((s) => ({ id: s.id, name: s.name })),
        emptyLabel: "No scenes yet",
      },
      {
        key: "scene-assets",
        label: "Scene Assets",
        icon: "🎨",
        count: entries.length,
        items: entries.map((e) => e.logical_path),
        emptyLabel: "No scene assets yet",
        navigate: () => switchEditorMode("asset-authoring"),
      },
      {
        key: "code",
        label: "Code",
        icon: "📝",
        count: files.length,
        items: files.map((f) => f.name),
        emptyLabel: "No code files yet",
        navigate: () => switchEditorMode("code"),
      },
      {
        key: "tilesets",
        label: "Tilesets",
        icon: "🗺️",
        count: tilesetNames === null ? null : tilesetNames.length,
        items: tilesetNames ?? [],
        emptyLabel: "No tilesets yet",
        navigate: () => {
          void refreshTilesets();
          return toggleTilesetPanel();
        },
      },
      {
        key: "files",
        label: "Files",
        icon: "🖼️",
        count: assetFiles.length,
        items: assetFiles.map((f) => f.name),
        files: assetFiles.map((f) => ({ id: f.id, name: f.name })),
        emptyLabel: "No asset files yet",
      },
    ],
    [scenes, entries, files, assetFiles, tilesetNames, refreshTilesets],
  );

  const imageInputRef = useRef<HTMLInputElement>(null);
  const [importingImage, setImportingImage] = useState(false);
  const [importImageStatus, setImportImageStatus] = useState<string | null>(
    null,
  );
  const [importImageError, setImportImageError] = useState<string | null>(null);
  // TASK-155: batch progress + per-file results for the current pick.
  const [batchProgress, setBatchProgress] = useState<string | null>(null);
  const [batchResults, setBatchResults] = useState<BatchImportEntry[]>([]);

  // TASK-89: real delete for imported images. Two-step inline confirm
  // (Delete → Confirm delete / Cancel) so a misclick cannot destroy an
  // asset; the confirm calls deleteAssetFile (bridge delete_asset_file:
  // removes the binary + metadata sidecar from OPFS resources/).
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [deletingId, setDeletingId] = useState<string | null>(null);
  const [deleteStatus, setDeleteStatus] = useState<string | null>(null);
  const [deleteError, setDeleteError] = useState<string | null>(null);

  const handleConfirmDeleteFile = async (id: string, name: string) => {
    setDeletingId(id);
    setDeleteError(null);
    setDeleteStatus(null);
    try {
      await deleteAssetFile(id);
      await refresh();
      setConfirmDeleteId(null);
      setDeleteStatus(`Deleted image "${name}".`);
    } catch (err) {
      setDeleteError(
        `Delete failed for "${name}": ${err instanceof Error ? err.message : String(err)}`,
      );
    } finally {
      setDeletingId(null);
    }
  };

  // TASK-65: real "Import image" entry point. Writes the PNG into
  // resources/ through the existing importAssetFile service so the
  // asset is ready to assign from a Sprite2D asset field; the
  // outcome is announced inline (role=status / role=alert).
  //
  // TASK-155: the picker now accepts several files in one action
  // (`multiple`). They run as one sequential queue over that same
  // importAssetFile path — no second importer — with progress and a
  // per-file outcome list. A failure on one file is recorded for
  // that file and the queue continues with the rest, so a single
  // corrupt PNG cannot abort the batch. The single-file summaries
  // keep their exact TASK-65/TASK-85 wording.
  const handleImportImage = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const picked = Array.from(e.target.files ?? []);
    if (imageInputRef.current) imageInputRef.current.value = "";
    if (picked.length === 0) return;
    setImportingImage(true);
    setImportImageError(null);
    setImportImageStatus(null);
    setBatchResults(picked.map((f) => ({ name: f.name, status: "pending" })));
    const succeeded: string[] = [];
    const failures: { name: string; message: string }[] = [];
    try {
      for (let i = 0; i < picked.length; i++) {
        const file = picked[i];
        setBatchProgress(
          `Importing ${i + 1} of ${picked.length}: ${file.name}…`,
        );
        setBatchResults((prev) =>
          prev.map((entry, idx) =>
            idx === i ? { ...entry, status: "importing" as const } : entry,
          ),
        );
        try {
          const bytes = new Uint8Array(await file.arrayBuffer());
          const mime =
            file.type ||
            (/\.png$/i.test(file.name)
              ? "image/png"
              : "application/octet-stream");
          const asset = await importAssetFile(file.name, mime, bytes);
          succeeded.push(asset.id);
          setBatchResults((prev) =>
            prev.map((entry, idx) =>
              idx === i ? { ...entry, status: "imported" as const } : entry,
            ),
          );
        } catch (err) {
          const message = err instanceof Error ? err.message : String(err);
          failures.push({ name: file.name, message });
          setBatchResults((prev) =>
            prev.map((entry, idx) =>
              idx === i
                ? { ...entry, status: "error" as const, message }
                : entry,
            ),
          );
        }
      }
      // One refresh at the end of the queue so the Files tree and its
      // count badge reflect every file this action imported.
      await refresh();
      if (failures.length === 0 && succeeded.length === 1) {
        setImportImageStatus(
          `Imported image "${succeeded[0]}" - assign it from a Sprite2D asset field.`,
        );
      } else if (failures.length === 0) {
        setImportImageStatus(
          `Imported ${succeeded.length} images: ${succeeded.join(", ")} - assign them from Sprite2D asset fields.`,
        );
      } else if (succeeded.length === 0 && failures.length === 1) {
        setImportImageError(`Image import failed: ${failures[0].message}`);
      } else if (succeeded.length === 0) {
        setImportImageError(
          `Image import failed for ${failures.length} files: ${failures
            .map((f) => `${f.name}: ${f.message}`)
            .join("; ")}`,
        );
      } else {
        setImportImageStatus(
          `Imported ${succeeded.length} of ${picked.length} images: ${succeeded.join(", ")}.`,
        );
        setImportImageError(
          `Failed to import ${failures.length} image(s): ${failures
            .map((f) => `${f.name}: ${f.message}`)
            .join("; ")}`,
        );
      }
    } finally {
      setBatchProgress(null);
      setImportingImage(false);
    }
  };

  return (
    <div className="asset-navigator" data-testid="asset-navigator">
      {/* TASK-340: scene-list/catalog refresh failures are visible
          here with cause + retry — never silent stale data. */}
      {scenesError && (
        <span
          className="import-image-error"
          data-testid="scenes-refresh-error"
          role="alert"
        >
          Scene list failed to refresh: {scenesError}
          {scenesStale ? " (showing previous list)" : ""}{" "}
          <button
            type="button"
            data-testid="scenes-refresh-retry"
            onClick={() => void refreshScenes()}
          >
            Retry
          </button>
        </span>
      )}
      {/* TASK-722: shared asset-file catalog failure/staleness is
          visible with cause + retry; the kept previous list is labelled
          as such instead of passing for current. */}
      {assetFilesError && (
        <span
          className="import-image-error"
          data-testid="asset-files-refresh-error"
          role="alert"
        >
          Asset file list failed to refresh: {assetFilesError}
          {assetFilesStale ? " (showing previous list)" : ""}{" "}
          <button
            type="button"
            data-testid="asset-files-refresh-retry"
            onClick={() => void refresh()}
          >
            Retry
          </button>
        </span>
      )}
      {!assetFilesError && assetFilesStale && (
        <span
          className="import-image-status"
          data-testid="asset-files-stale"
          role="status"
        >
          Asset file list is refreshing…
        </span>
      )}
      {/* TASK-473: one labelled diagnostic per failed resource; each
          retry re-reads only that resource and the aviso clears only
          when that same resource recovers. Last good data stays. */}
      {sceneAssetErrors.catalog && (
        <span
          className="import-image-error"
          data-testid="scene-assets-refresh-error"
          role="alert"
        >
          {SCENE_ASSET_RESOURCE_LABELS.catalog} failed to refresh:{" "}
          {sceneAssetErrors.catalog}{" "}
          <button
            type="button"
            data-testid="scene-assets-refresh-retry"
            onClick={() => void refreshCatalog()}
          >
            Retry
          </button>
        </span>
      )}
      {sceneAssetErrors.logState && (
        <span
          className="import-image-error"
          data-testid="scene-assets-log-refresh-error"
          role="alert"
        >
          {SCENE_ASSET_RESOURCE_LABELS.logState} failed to refresh:{" "}
          {sceneAssetErrors.logState}{" "}
          <button
            type="button"
            data-testid="scene-assets-log-refresh-retry"
            onClick={() => void refreshLogState()}
          >
            Retry
          </button>
        </span>
      )}
      {sceneAssetErrors.instances && (
        <span
          className="import-image-error"
          data-testid="scene-assets-instances-refresh-error"
          role="alert"
        >
          {SCENE_ASSET_RESOURCE_LABELS.instances} failed to refresh:{" "}
          {sceneAssetErrors.instances}{" "}
          <button
            type="button"
            data-testid="scene-assets-instances-refresh-retry"
            onClick={() => void refreshInstances()}
          >
            Retry
          </button>
        </span>
      )}
      <div className="import-image-control">
        <button
          type="button"
          className="import-image-btn"
          disabled={importingImage}
          onClick={() => imageInputRef.current?.click()}
          aria-label="Import image"
          title="Import one or more PNG images into resources/"
          data-testid="import-image-btn"
        >
          Import image…
        </button>
        <input
          ref={imageInputRef}
          type="file"
          accept=".png,image/png"
          multiple
          hidden
          aria-label="Import image file"
          data-testid="import-image-input"
          onChange={(e) => void handleImportImage(e)}
        />
        {batchProgress && (
          <span
            className="import-image-status"
            data-testid="import-image-progress"
            role="status"
          >
            {batchProgress}
          </span>
        )}
        {batchResults.length > 0 && (
          <ul data-testid="import-image-batch-results">
            {batchResults.map((entry, i) => (
              <li
                key={`${entry.name}-${i}`}
                data-testid={`import-image-batch-result-${entry.name}`}
              >
                <span>{entry.name}: </span>
                {entry.status === "pending" && <span>Pending</span>}
                {entry.status === "importing" && <span>Importing…</span>}
                {entry.status === "imported" && <span>Imported</span>}
                {entry.status === "error" && (
                  <span>Failed: {entry.message}</span>
                )}
              </li>
            ))}
          </ul>
        )}
        {importImageStatus && (
          <span
            className="import-image-status"
            data-testid="import-image-status"
            role="status"
          >
            {importImageStatus}
          </span>
        )}
        {importImageError && (
          <span
            className="import-image-error"
            data-testid="import-image-error"
            role="alert"
          >
            {importImageError}
          </span>
        )}
        {deleteStatus && (
          <span
            className="import-image-status"
            data-testid="asset-file-delete-status"
            role="status"
          >
            {deleteStatus}
          </span>
        )}
        {deleteError && (
          <span
            className="import-image-error"
            data-testid="asset-file-delete-error"
            role="alert"
          >
            {deleteError}
          </span>
        )}
      </div>
      <Folder
        label="Project"
        icon="📁"
        defaultOpen
        sections={projectSections}
        testId="asset-navigator-folder-project"
        confirmDeleteId={confirmDeleteId}
        deletingId={deletingId}
        onRequestDeleteFile={(id) => {
          setDeleteStatus(null);
          setDeleteError(null);
          setConfirmDeleteId(id);
        }}
        onCancelDeleteFile={() => setConfirmDeleteId(null)}
        onConfirmDeleteFile={(id, name) =>
          void handleConfirmDeleteFile(id, name)
        }
      />
    </div>
  );
}
