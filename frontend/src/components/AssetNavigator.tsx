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
 *  - Scenes      → expand inline list of scene names (useScenes)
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

type WindowBridges = {
  __setEditorMode?: (mode: string) => void;
  __executeCommand?: (commandId: string) => void;
};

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
                    {s.files && s.files.length > 0 ? (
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
  const { scenes } = useScenes();
  const { entries } = useSceneAssets();
  const { files } = useCodeFiles();
  const { files: assetFiles, refresh } = useAssetFiles();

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
  const handleImportImage = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (imageInputRef.current) imageInputRef.current.value = "";
    if (!file) return;
    setImportingImage(true);
    setImportImageError(null);
    setImportImageStatus(null);
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      const mime =
        file.type ||
        (/\.png$/i.test(file.name) ? "image/png" : "application/octet-stream");
      const asset = await importAssetFile(file.name, mime, bytes);
      await refresh();
      setImportImageStatus(
        `Imported image "${asset.id}" - assign it from a Sprite2D asset field.`,
      );
    } catch (err) {
      setImportImageError(
        `Image import failed: ${err instanceof Error ? err.message : String(err)}`,
      );
    } finally {
      setImportingImage(false);
    }
  };

  return (
    <div className="asset-navigator" data-testid="asset-navigator">
      <div className="import-image-control">
        <button
          type="button"
          className="import-image-btn"
          disabled={importingImage}
          onClick={() => imageInputRef.current?.click()}
          aria-label="Import image"
          title="Import a PNG image into resources/"
          data-testid="import-image-btn"
        >
          Import image…
        </button>
        <input
          ref={imageInputRef}
          type="file"
          accept=".png,image/png"
          hidden
          aria-label="Import image file"
          data-testid="import-image-input"
          onChange={(e) => void handleImportImage(e)}
        />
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
