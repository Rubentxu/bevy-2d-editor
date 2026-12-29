import { useState, useCallback, useRef, useEffect } from "react";
import {
  SceneAssetCatalogEntry,
  exportAssetToBsn,
} from "../services/scene-assets";
import {
  listSceneComponentSchemas,
  placeSceneComponentInstance,
  StaleSceneComponentBindingError,
} from "../services/scene-components";
import { importBsnAssetFromFile } from "../services/bsnImport";
import { importAssetFile } from "../services/asset-files";
import type { LogicGraphCatalogEntry } from "../services/logic-graphs";
import ThumbnailCell from "./ThumbnailCell";
import PromptDialog from "./PromptDialog";
import ConfirmDialog from "./ConfirmDialog";
import ImportDialog from "./ImportDialog";
import { bridge, callBridge, callBridgeSync } from "../services/bridge-call";
import { useToasts } from "../hooks/useToasts";
import { recordSessionOutput } from "../hooks/useSessionOutput";

// TASK-70: surface asset-operation failures visibly (shared toast queue)
// instead of console-only catches. WASM rejections arrive as JsValue
// strings, so normalize any thrown value to its message text.
function operationErrorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

interface Props {
  /**
   * TASK-782: which surface hosts this browser. `authoring` (default) is
   * the file/authoring explorer in asset-authoring mode; `scene` is the
   * read-only resource library shown in Scene, limited to locating,
   * placing and opening a resource definition.
   */
  surface?: "authoring" | "scene";
  entries: SceneAssetCatalogEntry[];
  logicGraphEntries?: LogicGraphCatalogEntry[];
  onCreate: (name: string, role: string) => Promise<void>;
  onRename: (assetId: string, newPath: string) => Promise<void>;
  onDuplicate: (assetId: string) => Promise<void>;
  onDelete: (assetId: string) => Promise<void>;
  onOpen: (assetId: string) => void;
  /** TASK-782: open the read-only definition window (no authoring switch). */
  onOpenDefinition?: (assetId: string) => void;
  onOpenLogicGraph?: (assetId: string) => void;
  onPlaceInstance: (
    assetId: string,
    translation?: { x: number; y: number },
  ) => Promise<void>;
}

const ROLES = [
  "actor",
  "level",
  "ui",
  "fragment",
  "screen",
  "effect",
  "logic",
] as const;
type Role = (typeof ROLES)[number];

export default function ProjectAssetBrowser({
  surface = "authoring",
  entries,
  logicGraphEntries = [],
  onCreate,
  onRename,
  onDuplicate,
  onDelete,
  onOpen,
  onOpenDefinition,
  onOpenLogicGraph,
  onPlaceInstance,
}: Props) {
  const [roleFilter, setRoleFilter] = useState<string>("all");
  // TASK-782: text search so a resource can be located by name or role
  // from the scene library (and the authoring browser) before placing it
  // or opening its definition.
  const [searchQuery, setSearchQuery] = useState<string>("");
  const [renamingId, setRenamingId] = useState<string | null>(null);
  const [renameValue, setRenameValue] = useState("");
  const [placingAssetId, setPlacingAssetId] = useState<string | null>(null);
  const [exportingAssetId, setExportingAssetId] = useState<string | null>(null);

  // T3.2 — dialog state (replaces window.prompt/confirm/alert)
  const [createDialogOpen, setCreateDialogOpen] = useState(false);
  const [deleteConfirmId, setDeleteConfirmId] = useState<string | null>(null);
  const [deleteConfirmName, setDeleteConfirmName] = useState("");
  const [importDialogOpen, setImportDialogOpen] = useState(false);
  // TASK-141 (D137-J): the file picked here is handed to the import
  // dialog (`initialFile`) instead of being discarded on open.
  const [pendingImportFile, setPendingImportFile] = useState<File | null>(null);
  const [importDefaultName, setImportDefaultName] = useState("");
  const [placeDialogAssetId, setPlaceDialogAssetId] = useState<string | null>(
    null,
  );

  const { addToast } = useToasts();
  // TASK-782: the scene library offers only locating/placing/definition;
  // authoring actions stay on the asset-authoring explorer.
  const isAuthoringSurface = surface === "authoring";

  const bsnFileInputRef = useRef<HTMLInputElement>(null);
  const assetFileInputRef = useRef<HTMLInputElement>(null);
  // TASK-72: opener element for ImportDialog focus return on close.
  const importAssetBtnRef = useRef<HTMLButtonElement>(null);

  // Hito 7 (scene-component-authoring-ux PR2): for each asset row, surface
  // "Place Instance (SceneComponent)" when a registered SceneComponent schema
  // references this asset's id via `bound_scene_asset_ref`. The lookup is
  // on-demand — it runs once on mount and re-runs whenever `entries` changes
  // (parent re-render), so newly-saved schemas are picked up via the
  // existing useSceneAssets refresh path. When the bound id no longer
  // resolves (stale), the click handler raises a typed error instead of a
  // silent success.
  const [bindingsByAsset, setBindingsByAsset] = useState<
    Record<string, string>
  >({});

  const refreshBindings = useCallback(async () => {
    if (typeof bridge()?.["list_scene_component_schemas"] !== "function") {
      return;
    }
    try {
      const schemas = await listSceneComponentSchemas();
      const next: Record<string, string> = {};
      for (const s of schemas) {
        const ref = s.bound_scene_asset_ref;
        if (typeof ref === "string" && ref.length > 0) {
          // Keep the first schema binding if multiple schemas share the same
          // asset (rare — schemas should be 1:1 with bound assets). The
          // click handler resolves and rejects stale refs at place time.
          next[ref] = s.type_id;
        }
      }
      setBindingsByAsset(next);
    } catch (e) {
      // list_scene_component_schemas may not be available in some contexts;
      // tolerate and fall back to no bindings rather than crashing the browser.
      console.warn("[ProjectAssetBrowser] refreshBindings failed:", e);
    }
  }, []);

  // On-demand refresh: mount + whenever the parent refreshes the catalog
  // (`entries` identity changes). Avoids the 500ms setInterval PR2 used
  // before — the bindings stay in sync because `entries` is the parent
  // refresh trigger.
  useEffect(() => {
    refreshBindings();
  }, [refreshBindings, entries]);

  const isLogicFilter = roleFilter === "logic";
  const roleFilteredEntries = isLogicFilter
    ? []
    : roleFilter === "all"
      ? entries
      : entries.filter((e) => e.role === roleFilter);
  const normalizedQuery = searchQuery.trim().toLowerCase();
  const filteredEntries =
    normalizedQuery.length === 0
      ? roleFilteredEntries
      : roleFilteredEntries.filter(
          (e) =>
            e.logical_path.toLowerCase().includes(normalizedQuery) ||
            e.role.toLowerCase().includes(normalizedQuery) ||
            e.asset_id.toLowerCase().includes(normalizedQuery),
        );

  const handleRoleChange = useCallback(
    (e: React.ChangeEvent<HTMLSelectElement>) => {
      setRoleFilter(e.target.value);
    },
    [],
  );

  // T3.2 — two-step asset creation: name dialog → role dialog
  const [pendingCreateName, setPendingCreateName] = useState("");

  const handleCreateNameSubmit = useCallback((name: string) => {
    setPendingCreateName(name);
  }, []);

  const handleCreateRoleSubmit = useCallback(
    async (role: string) => {
      const finalRole = ROLES.includes(role as Role) ? role : "actor";
      await onCreate(pendingCreateName, finalRole);
      setPendingCreateName("");
    },
    [pendingCreateName, onCreate],
  );

  const handleCreateRoleCancel = useCallback(() => {
    setPendingCreateName("");
  }, []);

  const handleCreate = useCallback(() => {
    setPendingCreateName("__name_step__");
  }, []);

  // When pendingCreateName === "__name_step__", show name dialog
  // When pendingCreateName is a valid name (non-empty, not "__name_step__"), show role dialog
  const showCreateNameDialog = pendingCreateName === "__name_step__";
  const showCreateRoleDialog =
    pendingCreateName !== "" && pendingCreateName !== "__name_step__";

  const handleRenameStart = useCallback((entry: SceneAssetCatalogEntry) => {
    setRenamingId(entry.asset_id);
    setRenameValue(entry.logical_path);
  }, []);

  const handleRenameConfirm = useCallback(
    async (assetId: string) => {
      if (!renameValue.trim()) {
        setRenamingId(null);
        return;
      }
      try {
        await onRename(assetId, renameValue.trim());
      } catch (e) {
        console.error("Rename failed:", e);
        addToast(`Rename failed: ${operationErrorText(e)}`, "error");
      }
      setRenamingId(null);
      setRenameValue("");
    },
    [renameValue, onRename, addToast],
  );

  const handleRenameCancel = useCallback(() => {
    setRenamingId(null);
    setRenameValue("");
  }, []);

  const handleDuplicate = useCallback(
    async (assetId: string) => {
      try {
        await onDuplicate(assetId);
      } catch (e) {
        console.error("Duplicate failed:", e);
        addToast(`Duplicate failed: ${operationErrorText(e)}`, "error");
      }
    },
    [onDuplicate, addToast],
  );

  const handleDelete = useCallback(
    async (assetId: string) => {
      const entry = entries.find((e) => e.asset_id === assetId);
      if (!entry) return;
      setDeleteConfirmId(assetId);
      setDeleteConfirmName(entry.logical_path);
    },
    [entries],
  );

  const handleDeleteConfirm = useCallback(async () => {
    if (!deleteConfirmId) return;
    try {
      await onDelete(deleteConfirmId);
    } catch (e) {
      console.error("Delete failed:", e);
      addToast(`Delete failed: ${operationErrorText(e)}`, "error");
    } finally {
      setDeleteConfirmId(null);
      setDeleteConfirmName("");
    }
  }, [deleteConfirmId, onDelete, addToast]);

  const handleDeleteCancel = useCallback(() => {
    setDeleteConfirmId(null);
    setDeleteConfirmName("");
  }, []);

  // T3.2 — export alert state (replaces window.alert)
  const [exportAlert, setExportAlert] = useState<string | null>(null);

  const handleExportBsn = useCallback(async (assetId: string) => {
    setExportingAssetId(assetId);
    try {
      const bsnText = await exportAssetToBsn(assetId);
      const blob = new Blob([bsnText], { type: "text/plain" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `${assetId}.bsn`;
      document.body.appendChild(a);
      a.click();
      document.body.removeChild(a);
      URL.revokeObjectURL(url);
      // TASK-341: retain the outcome in the Output tab history.
      recordSessionOutput(`Exported "${assetId}.bsn"`, "success");
    } catch (e) {
      console.error("[ProjectAssetBrowser] Export .bsn failed:", e);
      setExportAlert(`Export failed: ${e}`);
      recordSessionOutput(`Export failed: ${e}`, "error");
    } finally {
      setExportingAssetId(null);
    }
  }, []);

  // T3.2 — import dialog state (replaces window.prompt + window.alert)
  const [importFile, setImportFile] = useState<File | null>(null);
  const [importAlert, setImportAlert] = useState<string | null>(null);

  const handleImportBsn = useCallback(
    async (e: React.ChangeEvent<HTMLInputElement>) => {
      const file = e.target.files?.[0];
      if (!file) return;
      // Strip .bsn extension if present for use as default name
      const defaultName = file.name.replace(/\.bsn$/i, "");
      setImportFile(file);
      setImportDefaultName(defaultName);
    },
    [],
  );

  const handleImportNameSubmit = useCallback(
    async (name: string) => {
      if (!importFile) return;
      try {
        await importBsnAssetFromFile(name.trim(), importFile);
        if ((window as any).refreshAssetCatalog) {
          (window as any).refreshAssetCatalog();
        }
        setImportAlert(
          `Imported "${name}" successfully. You can open it from the asset list.`,
        );
        recordSessionOutput(
          `Imported "${name}" successfully. You can open it from the asset list.`,
          "success",
        );
      } catch (err) {
        console.error("[ProjectAssetBrowser] Import .bsn failed:", err);
        setImportAlert(`Import failed: ${err}`);
        recordSessionOutput(`Import failed: ${err}`, "error");
      } finally {
        setImportFile(null);
        setImportDefaultName("");
        if (bsnFileInputRef.current) {
          bsnFileInputRef.current.value = "";
        }
      }
    },
    [importFile],
  );

  const handleImportCancel = useCallback(() => {
    setImportFile(null);
    setImportDefaultName("");
    if (bsnFileInputRef.current) {
      bsnFileInputRef.current.value = "";
    }
  }, []);

  // CP-5 — keyboard-accessible asset import trigger.
  // The file picker is the *entry point* for the asset import flow
  // (Aseprite / LDtk / Tiled / generic JSON). On file pick, we open the
  // <ImportDialog /> which handles importers, destination, conflicts,
  // and ChangeWorkbench routing. TASK-141 (D137-J): the picked File
  // itself is handed to the dialog via `initialFile` — previously it
  // was discarded here and the dialog opened with "No file chosen",
  // forcing a second pick. The dialog reads the bytes from that File
  // and calls the typed bridge (`importExternalSource`).
  const handleImportAssetFile = useCallback(
    async (e: React.ChangeEvent<HTMLInputElement>) => {
      const file = e.target.files?.[0];
      if (!file) return;
      // Reset the input so picking the same file again re-triggers onChange.
      const resetInput = () => {
        if (assetFileInputRef.current) {
          assetFileInputRef.current.value = "";
        }
      };
      // TASK-65: a .png picked here is a binary image for
      // resources/, not an external source. Import it for real
      // through the asset-files service and announce the outcome
      // with the same ConfirmDialog alert family this surface
      // already uses for .bsn imports. Every other picked file
      // keeps the existing external-source flow (ImportDialog
      // with its queued/noop/unsupported/error phases) untouched.
      if (/\.png$/i.test(file.name)) {
        try {
          const bytes = new Uint8Array(await file.arrayBuffer());
          const mime =
            file.type ||
            (/\.png$/i.test(file.name)
              ? "image/png"
              : "application/octet-stream");
          const asset = await importAssetFile(file.name, mime, bytes);
          window.dispatchEvent(
            new CustomEvent("bevy-2d-editor:asset-imported", {
              detail: { resourceRef: asset.id },
            }),
          );
          setImportAlert(
            `Imported image "${asset.id}" into resources/. Assign it from a Sprite2D asset field.`,
          );
          recordSessionOutput(
            `Imported image "${asset.id}" into resources/. Assign it from a Sprite2D asset field.`,
            "success",
          );
        } catch (err) {
          setImportAlert(
            `Import failed: ${err instanceof Error ? err.message : String(err)}`,
          );
          recordSessionOutput(
            `Import failed: ${err instanceof Error ? err.message : String(err)}`,
            "error",
          );
        } finally {
          resetInput();
        }
        return;
      }
      // eslint-disable-next-line no-console
      console.info(
        `[ProjectAssetBrowser] Asset import triggered from keyboard: name=${file.name}`,
      );
      // TASK-141 (D137-J): transfer the picked file to the dialog.
      setPendingImportFile(file);
      setImportDialogOpen(true);
      resetInput();
    },
    [],
  );

  // Callback for the dialog's onImported hook — refresh the asset catalog
  // so the new entry appears immediately. Today the catalog is refreshed
  // by a separate fetch in `useSceneAssets`; we just bump a local refresh
  // tick by reloading via the existing `refresh()` flow. We don't have
  // direct access to the refresh fn here (it's owned by the parent), so
  // we dispatch a custom event the parent hook can listen for. This is
  // intentionally minimal — the dialog's `onImported` is the integration
  // point; if the parent doesn't listen, the user can manually refresh.
  const handleImportDialogImported = useCallback((resourceRef: string) => {
    // eslint-disable-next-line no-console
    console.info(
      `[ProjectAssetBrowser] Import dialog completed: resource=${resourceRef}`,
    );
    window.dispatchEvent(
      new CustomEvent("bevy-2d-editor:asset-imported", {
        detail: { resourceRef },
      }),
    );
  }, []);

  // Callback for the dialog's onShowChangeWorkbench hook — switch the
  // bottom dock to the Workbench tab via the test bridge. The bridge
  // is exposed by <BottomDock /> (mirrors the __setEditorMode pattern
  // in useEditorWorkspaceController).
  //
  // TASK-142 (D137-G): the bottom dock only renders in scene mode
  // (AppShell/DockLayout gate it on `editorMode === "scene"` and do not
  // mount it otherwise), and this dialog lives in asset-authoring —
  // setting the tab alone closed the dialog onto nothing, and the
  // `__setActiveBottomTab` bridge does not even exist yet at click time.
  // Switch to scene mode through the same guarded bridge the document
  // tabs use (an unsaved asset still gets its guard dialog), then apply
  // the Workbench tab once BottomDock mounts and registers its setter.
  const handleShowChangeWorkbench = useCallback((_changeSetId?: string) => {
    type Setter = (tab: string) => void;
    const w = window as unknown as {
      __setActiveBottomTab?: Setter;
      __setEditorMode?: (mode: string) => void;
    };
    const applyTab = (): boolean => {
      if (typeof w.__setActiveBottomTab === "function") {
        w.__setActiveBottomTab("workbench");
        return true;
      }
      return false;
    };
    if (applyTab()) {
      w.__setEditorMode?.("scene");
      return;
    }
    w.__setEditorMode?.("scene");
    const deadline = Date.now() + 3_000;
    const retry = (): void => {
      if (applyTab()) return;
      if (Date.now() < deadline) {
        window.setTimeout(retry, 50);
      } else {
        // eslint-disable-next-line no-console
        console.warn(
          "[ProjectAssetBrowser] window.__setActiveBottomTab not available; cannot route conflict to Change Workbench.",
        );
      }
    };
    window.setTimeout(retry, 50);
  }, []);

  const handlePlaceInstance = useCallback(async (assetId: string) => {
    setPlaceDialogAssetId(assetId);
  }, []);

  const parseTranslation = (
    s: string,
  ): { x: number; y: number } | undefined => {
    if (!s || !s.trim()) return undefined;
    try {
      return JSON.parse(s);
    } catch {
      const match = s.match(/x\s*:\s*([-\d.]+)\s*,\s*y\s*:\s*([-\d.]+)/i);
      if (match) {
        return { x: parseFloat(match[1]), y: parseFloat(match[2]) };
      }
    }
    return undefined;
  };

  const handlePlaceDialogSubmit = useCallback(
    async (translationStr: string) => {
      if (!placeDialogAssetId) return;
      const translation = parseTranslation(translationStr);
      setPlaceDialogAssetId(null);
      setPlacingAssetId(placeDialogAssetId);
      try {
        await onPlaceInstance(placeDialogAssetId, translation);
      } catch (e) {
        console.error("Place instance failed:", e);
        addToast(`Place instance failed: ${operationErrorText(e)}`, "error");
      } finally {
        setPlacingAssetId(null);
      }
    },
    [placeDialogAssetId, onPlaceInstance, addToast],
  );

  const handlePlaceDialogCancel = useCallback(() => {
    setPlaceDialogAssetId(null);
  }, []);

  // T3.2 — place scene component dialog state (replaces window.alert + window.prompt)
  const [
    placeSceneComponentDialogAssetId,
    setPlaceSceneComponentDialogAssetId,
  ] = useState<string | null>(null);
  const [placeSceneComponentAlert, setPlaceSceneComponentAlert] = useState<
    string | null
  >(null);

  const handlePlaceSceneComponentInstance = useCallback(
    async (assetId: string) => {
      const typeId = bindingsByAsset[assetId];
      if (!typeId) {
        setPlaceSceneComponentAlert(
          "No SceneComponent schema is currently bound to this asset. Save a SceneComponent schema first.",
        );
        return;
      }
      setPlaceSceneComponentDialogAssetId(assetId);
    },
    [bindingsByAsset],
  );

  const handlePlaceSceneComponentDialogSubmit = useCallback(
    async (translationStr: string) => {
      const assetId = placeSceneComponentDialogAssetId;
      if (!assetId) return;
      const typeId = bindingsByAsset[assetId];
      const translation = parseTranslation(translationStr);
      setPlaceSceneComponentDialogAssetId(null);
      setPlacingAssetId(assetId);
      try {
        await placeSceneComponentInstance(typeId, translation);
      } catch (e) {
        if (e instanceof StaleSceneComponentBindingError) {
          setPlaceSceneComponentAlert(e.message);
        } else {
          setPlaceSceneComponentAlert(
            `Place Instance failed: ${e instanceof Error ? e.message : String(e)}`,
          );
        }
      } finally {
        setPlacingAssetId(null);
      }
    },
    [placeSceneComponentDialogAssetId, bindingsByAsset],
  );

  const handlePlaceSceneComponentDialogCancel = useCallback(() => {
    setPlaceSceneComponentDialogAssetId(null);
  }, []);

  return (
    <div className="project-asset-browser" data-testid="project-asset-browser">
      <div className="browser-header">
        <h2>Project Assets</h2>
        {/* TASK-143 (D137-K): actions grouped on their own row with
            real gaps instead of sharing the title line inline. */}
        {isAuthoringSurface && (
          <div className="browser-actions">
            <button
              onClick={handleCreate}
              data-testid="create-asset-btn"
              className="primary"
            >
              + Create Scene Asset
            </button>
            <button
              onClick={() => bsnFileInputRef.current?.click()}
              data-testid="import-bsn-btn"
              className="secondary"
              title="Import a .bsn file"
            >
              Import .bsn
            </button>
            <button
              ref={importAssetBtnRef}
              onClick={() => assetFileInputRef.current?.click()}
              data-testid="import-asset-btn"
              className="secondary"
              aria-label="Import asset"
              title="Import an asset file (PNG image, Aseprite, LDtk, Tiled, JSON)"
            >
              Import asset
            </button>
          </div>
        )}
        <input
          ref={bsnFileInputRef}
          type="file"
          accept=".bsn"
          style={{ display: "none" }}
          onChange={handleImportBsn}
          data-testid="bsn-file-input"
        />
        <input
          ref={assetFileInputRef}
          type="file"
          accept=".aseprite,.ase,.ldtk,.tmj,.tmx,.json,.png"
          style={{ display: "none" }}
          onChange={handleImportAssetFile}
          data-testid="asset-file-input"
        />
      </div>

      <div className="browser-filters">
        <label>
          Buscar:
          <input
            type="text"
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            data-testid="asset-search-input"
            placeholder="Nombre o rol del recurso"
            aria-label="Buscar recursos"
          />
        </label>
        <label>
          Filter by role:
          <select
            value={roleFilter}
            onChange={handleRoleChange}
            data-testid="role-filter-select"
          >
            <option value="all">All</option>
            {ROLES.map((role) => (
              <option key={role} value={role}>
                {role.charAt(0).toUpperCase() + role.slice(1)}
              </option>
            ))}
          </select>
        </label>
      </div>

      <div className="browser-content">
        {isLogicFilter ? (
          logicGraphEntries.length === 0 ? (
            <div className="empty-state" data-testid="asset-browser-empty">
              <p>No Logic Graphs yet — create one from the Logic Editor.</p>
            </div>
          ) : (
            <table className="asset-table" data-testid="asset-table">
              <thead>
                <tr>
                  <th>Name</th>
                  <th>Role</th>
                  <th>Actions</th>
                </tr>
              </thead>
              <tbody>
                {logicGraphEntries.map((entry) => (
                  <tr
                    key={entry.asset_id}
                    data-testid={`logic-graph-row-${entry.asset_id}`}
                  >
                    <td className="asset-name">
                      <span data-testid="asset-name">{entry.logical_path}</span>
                    </td>
                    <td>
                      <span
                        className="role-badge"
                        data-testid="asset-role-badge"
                      >
                        {entry.builtin ? "builtin" : "logic"}
                      </span>
                    </td>
                    <td className="actions">
                      <button
                        onClick={() => onOpenLogicGraph?.(entry.asset_id)}
                        data-testid="logic-graph-open-btn"
                        title="Open for editing"
                      >
                        Open
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )
        ) : filteredEntries.length === 0 ? (
          <div className="empty-state" data-testid="asset-browser-empty">
            <p>
              {normalizedQuery.length > 0
                ? `No Scene Assets match "${searchQuery.trim()}".`
                : roleFilter === "all"
                  ? "No Scene Assets yet — click + to create your first one"
                  : `No Scene Assets with role "${roleFilter}".`}
            </p>
          </div>
        ) : (
          <table className="asset-table" data-testid="asset-table">
            <thead>
              <tr>
                <th>Preview</th>
                <th>Name</th>
                <th>Role</th>
                <th>Version</th>
                <th>Actions</th>
              </tr>
            </thead>
            <tbody>
              {filteredEntries.map((entry) => (
                <tr
                  key={entry.asset_id}
                  data-testid={`asset-row-${entry.asset_id}`}
                  draggable={true}
                  onDragStart={(e) => {
                    if (e.dataTransfer) {
                      e.dataTransfer.setData(
                        "application/x-bevy-asset-id",
                        entry.asset_id,
                      );
                      e.dataTransfer.setData("text/plain", entry.logical_path);
                      e.dataTransfer.effectAllowed = "copy";
                    }
                  }}
                >
                  <td className="asset-preview">
                    <ThumbnailCell
                      assetId={entry.asset_id}
                      resourcePath={entry.preview_resource ?? null}
                    />
                  </td>
                  <td className="asset-name">
                    {renamingId === entry.asset_id ? (
                      <input
                        type="text"
                        value={renameValue}
                        onChange={(e) => setRenameValue(e.target.value)}
                        onBlur={() => handleRenameConfirm(entry.asset_id)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter")
                            handleRenameConfirm(entry.asset_id);
                          if (e.key === "Escape") handleRenameCancel();
                        }}
                        autoFocus
                        data-testid="rename-input"
                      />
                    ) : (
                      <span data-testid="asset-name">{entry.logical_path}</span>
                    )}
                  </td>
                  <td>
                    <span className="role-badge" data-testid="asset-role-badge">
                      {entry.role}
                    </span>
                  </td>
                  <td className="version">
                    <span data-testid="asset-version">
                      v{entry.current_version}
                    </span>
                  </td>
                  <td className="actions">
                    {isAuthoringSurface && (
                      <button
                        onClick={() => onOpen(entry.asset_id)}
                        data-testid="asset-open-btn"
                        title="Open for editing"
                      >
                        Open
                      </button>
                    )}
                    <button
                      onClick={() => handlePlaceInstance(entry.asset_id)}
                      data-testid="asset-place-btn"
                      disabled={placingAssetId === entry.asset_id}
                      title="Place instance in scene"
                    >
                      {placingAssetId === entry.asset_id
                        ? "Placing..."
                        : "Place Instance"}
                    </button>
                    {/* TASK-782: opening the definition never leaves the
                        scene and never touches the focused asset slot. */}
                    {onOpenDefinition && (
                      <button
                        onClick={() => onOpenDefinition(entry.asset_id)}
                        data-testid="asset-definition-btn"
                        title="Abrir la definición del recurso en una ventana"
                      >
                        Definición
                      </button>
                    )}
                    {/* Hito 7 (PR2 / S5, S7): when a SceneComponent schema binds
                        this asset, surface a separate entry point that
                        resolves through `placeSceneComponentInstance`. The
                        stale-ref check lives in the service, so we always
                        enable the button when a binding is known — if the
                        reference becomes stale before the click, the typed
                        error is surfaced as an alert. */}
                    {bindingsByAsset[entry.asset_id] && (
                      <button
                        onClick={() =>
                          handlePlaceSceneComponentInstance(entry.asset_id)
                        }
                        data-testid="asset-place-scene-component-btn"
                        disabled={placingAssetId === entry.asset_id}
                        title={
                          "Place instance via bound SceneComponent schema (" +
                          bindingsByAsset[entry.asset_id] +
                          ")"
                        }
                        className="primary"
                      >
                        {placingAssetId === entry.asset_id
                          ? "Placing..."
                          : "Place (SceneComponent)"}
                      </button>
                    )}
                    {isAuthoringSurface && (
                      <>
                        <button
                          onClick={() => handleRenameStart(entry)}
                          data-testid="asset-rename-btn"
                          disabled={renamingId !== null}
                          title="Rename asset"
                        >
                          Rename
                        </button>
                        <button
                          onClick={() => handleDuplicate(entry.asset_id)}
                          data-testid="asset-duplicate-btn"
                          title="Duplicate asset"
                        >
                          Duplicate
                        </button>
                        <button
                          onClick={() => handleDelete(entry.asset_id)}
                          data-testid="asset-delete-btn"
                          className="danger"
                          title="Delete asset"
                        >
                          Delete
                        </button>
                        <button
                          onClick={() => handleExportBsn(entry.asset_id)}
                          data-testid="asset-export-bsn-btn"
                          disabled={exportingAssetId === entry.asset_id}
                          title="Export as .bsn file"
                        >
                          {exportingAssetId === entry.asset_id
                            ? "Exporting…"
                            : "Export .bsn"}
                        </button>
                      </>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>

      {/* T3.2 — In-app dialogs replacing window.prompt/alert/confirm */}

      {/* Create — Step 1: asset name */}
      {showCreateNameDialog && (
        <PromptDialog
          title="Create Scene Asset"
          label="Asset name"
          placeholder="e.g. coin_actor"
          defaultValue=""
          onConfirm={handleCreateNameSubmit}
          onCancel={handleCreateRoleCancel}
          validator={(v) =>
            /^[a-zA-Z0-9_\-/]+$/.test(v)
              ? null
              : "Use only letters, numbers, _ , - , /"
          }
        />
      )}

      {/* Create — Step 2: role */}
      {showCreateRoleDialog && (
        <PromptDialog
          title="Scene Asset Role"
          label={`Role for "${pendingCreateName}" (valid: ${ROLES.join(", ")})`}
          placeholder="actor"
          defaultValue="actor"
          onConfirm={handleCreateRoleSubmit}
          onCancel={handleCreateRoleCancel}
        />
      )}

      {/* Delete confirmation */}
      {deleteConfirmId && (
        <ConfirmDialog
          title="Delete Scene Asset"
          message={`Delete "${deleteConfirmName}"? This cannot be undone.`}
          confirmLabel="Delete"
          onConfirm={handleDeleteConfirm}
          onCancel={handleDeleteCancel}
          danger
        />
      )}

      {/* Import name dialog */}
      {importFile && (
        <PromptDialog
          title="Import Asset"
          label="Asset name"
          placeholder={importDefaultName}
          defaultValue={importDefaultName}
          onConfirm={handleImportNameSubmit}
          onCancel={handleImportCancel}
        />
      )}

      {/* Place instance translation dialog */}
      {placeDialogAssetId && (
        <PromptDialog
          title="Place Instance"
          label="Translation (optional, e.g. {x:100, y:200} or leave empty)"
          placeholder=""
          defaultValue=""
          onConfirm={handlePlaceDialogSubmit}
          onCancel={handlePlaceDialogCancel}
        />
      )}

      {/* Place SceneComponent translation dialog */}
      {placeSceneComponentDialogAssetId && (
        <PromptDialog
          title="Place SceneComponent Instance"
          label="Translation (optional, e.g. {x:100, y:200} or leave empty)"
          placeholder=""
          defaultValue=""
          onConfirm={handlePlaceSceneComponentDialogSubmit}
          onCancel={handlePlaceSceneComponentDialogCancel}
        />
      )}

      {/* Export error alert */}
      {exportAlert && (
        <ConfirmDialog
          title="Export Failed"
          message={exportAlert}
          confirmLabel="OK"
          onConfirm={() => setExportAlert(null)}
          onCancel={() => setExportAlert(null)}
        />
      )}

      {/* Import result alert */}
      {importAlert && (
        <ConfirmDialog
          title={
            importAlert.startsWith("Import failed")
              ? "Import Failed"
              : "Import Successful"
          }
          message={importAlert}
          confirmLabel="OK"
          onConfirm={() => setImportAlert(null)}
          onCancel={() => setImportAlert(null)}
        />
      )}

      {/* SceneComponent place error alert */}
      {placeSceneComponentAlert && (
        <ConfirmDialog
          title="Cannot Place"
          message={placeSceneComponentAlert}
          confirmLabel="OK"
          onConfirm={() => setPlaceSceneComponentAlert(null)}
          onCancel={() => setPlaceSceneComponentAlert(null)}
        />
      )}

      {/* import-dialog-wiring cycle: full <ImportDialog /> for the
          Aseprite / LDtk / Tiled asset import flow. Opens when the
          user picks a file via the `import-asset-btn` trigger; closes
          on success / conflict / error / Escape / click-outside. */}
      <ImportDialog
        isOpen={importDialogOpen}
        onClose={() => {
          setImportDialogOpen(false);
          setPendingImportFile(null);
        }}
        openerRef={importAssetBtnRef}
        initialFile={pendingImportFile}
        onImported={handleImportDialogImported}
        onShowChangeWorkbench={handleShowChangeWorkbench}
      />
    </div>
  );
}
