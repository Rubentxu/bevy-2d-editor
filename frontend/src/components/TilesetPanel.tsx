import React, { useState, useEffect, useCallback } from "react";
import {
  listTilesets,
  createTileset,
  deleteTileset,
  paintTile,
  eraseTile,
  createTileLayer,
  type TilesetMetadata,
} from "../services/tilesets";
import {
  getAssetDocumentJson,
  saveSceneAsset,
  setAssetDocumentJson,
  type LevelLayerPayload,
  type SceneAssetDocument,
  type TileLayerPayload,
} from "../services/scene-assets";
import { TileCanvas } from "./TileCanvas";
import { useToastsOptional } from "../hooks/useToasts";

// TASK-84 (TASK-70 pattern): surface tileset failures visibly via the
// shared toast queue instead of console-only catches. WASM rejections
// arrive as JsValue strings, so normalize any thrown value to its text.
function operationErrorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

// Default grid dimensions for the paint surface, used as a fallback when
// a TileLayer payload doesn't include grid_width/grid_height (legacy
// layers serialized before the fields existed, or layers created via
// the Rust `TileLayer::new()` constructor).
const DEFAULT_GRID_WIDTH = 50;
const DEFAULT_GRID_HEIGHT = 50;

interface TilesetPanelProps {
  onSelectTileset: (tileset: TilesetMetadata) => void;
  /**
   * TASK-96: optional so the panel can mount uncontrolled in
   * asset-authoring (AppShell), where the composition root does not
   * thread the scene-mode selection state. `undefined` = uncontrolled
   * (internal state); a provided value (including null) stays
   * controlled exactly as before.
   */
  selectedTilesetId?: string | null;
  /**
   * TASK-96: optional for the same authoring mount. `undefined` =
   * self-hydrate the open asset document from the bridge; a provided
   * document (including null) seeds the panel as before. Either way
   * the panel refetches after its own mutations because the parent
   * document state does not poll (useSceneAssets refreshes the
   * catalog/log only), so paint/create results would otherwise be
   * invisible until the asset is reopened.
   */
  assetDoc?: SceneAssetDocument | null;
  activeAssetLogicalPath: string | null;
  /**
   * TASK-768: bumped by the full-window Map studio after it performs
   * undo/redo/save, so the panel's bridge-fetched document mirror
   * refreshes immediately instead of waiting for the 1.5 s poll.
   */
  refreshToken?: number;
  /**
   * TASK-768: "studio" arranges the surface as sidebar + canvas area
   * inside the full-window Map studio; "panel" keeps the dock column.
   */
  variant?: "panel" | "studio";
}

export const TilesetPanel: React.FC<TilesetPanelProps> = ({
  onSelectTileset,
  selectedTilesetId: selectedTilesetIdProp,
  assetDoc: assetDocProp,
  activeAssetLogicalPath,
  refreshToken = 0,
  variant = "panel",
}) => {
  const { addToast } = useToastsOptional();
  const [tilesets, setTilesets] = useState<TilesetMetadata[]>([]);
  // TASK-96: uncontrolled tileset selection (authoring mount).
  const [internalSelectedTilesetId, setInternalSelectedTilesetId] = useState<
    string | null
  >(null);
  const selectedTilesetId =
    selectedTilesetIdProp === undefined
      ? internalSelectedTilesetId
      : selectedTilesetIdProp;
  const selectTileset = useCallback(
    (tileset: TilesetMetadata) => {
      if (selectedTilesetIdProp === undefined) {
        setInternalSelectedTilesetId(tileset.id);
      }
      onSelectTileset(tileset);
    },
    [onSelectTileset, selectedTilesetIdProp],
  );
  const [showCreate, setShowCreate] = useState(false);
  const [newTileset, setNewTileset] = useState({
    name: "",
    imageRef: "",
    tileWidth: 16,
    tileHeight: 16,
    columns: 16,
    spacing: 0,
  });
  // TASK-96: bridge-fetched document mirror (see assetDoc docstring).
  const [localDoc, setLocalDoc] = useState<SceneAssetDocument | null>(null);
  const assetDoc = localDoc ?? assetDocProp ?? null;
  const [selectedTileLayerId, setSelectedTileLayerId] = useState<string | null>(
    null,
  );
  const [paintMode, setPaintMode] = useState<"paint" | "erase">("paint");
  // TASK-96: default tile 0 so painting works without first typing an
  // index (previously a silent no-op while the input was empty).
  const [selectedTileIndex, setSelectedTileIndex] = useState<number | null>(0);
  // TASK-96: tile-layer creation form + explicit cell controls; the
  // cell controls give paint/erase a deterministic UI route for any
  // tileset. TASK-116: the canvas click path no longer depends on
  // the tileset image decoding — TileCanvas is sized and mapped
  // from the layer grid geometry.
  const [newLayerName, setNewLayerName] = useState("");
  // TASK-117: level-layer kind selector on the TASK-96 creation form.
  // The document model already carries `auto` and `int_grid` layers
  // (editor-model `LevelLayer`) and the TASK-96 document-mutation
  // route needs no backend change, so the same form creates all
  // three kinds. `tile` stays the default so the TASK-96/98 flows
  // (which never touch this selector) are unchanged.
  const [newLayerKind, setNewLayerKind] = useState<
    "tile" | "auto" | "int_grid"
  >("tile");
  const [newLayerTilesetId, setNewLayerTilesetId] = useState<string>("");
  // TASK-117: source tile layer for an `auto` layer (required by the
  // Rust `AutoLayer.source_layer_id` shape).
  const [newLayerSourceId, setNewLayerSourceId] = useState<string>("");
  const [cellX, setCellX] = useState("0");
  const [cellY, setCellY] = useState("0");
  const [creatingLayer, setCreatingLayer] = useState(false);
  // TASK-768: hovered cell (canvas mousemove) and last painted/erased
  // cell, surfaced as visible coordinates in the studio summary.
  const [hoverCell, setHoverCell] = useState<{ x: number; y: number } | null>(
    null,
  );
  const [lastCell, setLastCell] = useState<{
    x: number;
    y: number;
    action: "paint" | "erase";
  } | null>(null);

  const refreshDoc =
    useCallback(async (): Promise<SceneAssetDocument | null> => {
      try {
        const json = await getAssetDocumentJson();
        const doc = JSON.parse(json) as SceneAssetDocument;
        setLocalDoc(doc);
        return doc;
      } catch {
        // No asset open in the backend slot (scene mode with nothing
        // loaded): keep the prop seed / null instead of erroring.
        return null;
      }
    }, []);

  // Hydrate + keep the document mirror fresh while mounted. The 1.5 s
  // poll mirrors useSceneAssets' catalog poll and covers asset
  // switches made from the ProjectAssetBrowser while this panel is
  // already mounted in the authoring dock.
  useEffect(() => {
    void refreshDoc();
    const interval = setInterval(() => {
      void refreshDoc();
    }, 1500);
    return () => clearInterval(interval);
  }, [
    refreshDoc,
    activeAssetLogicalPath,
    assetDocProp?.logical_path,
    refreshToken,
  ]);

  // Derive TileLayers from assetDoc
  const tileLayers: TileLayerPayload[] =
    (assetDoc?.layers?.filter(
      (l) => l.kind === "tile",
    ) as TileLayerPayload[]) ?? [];

  // Selected TileLayer and Tileset
  const selectedTileLayer =
    tileLayers.find((l) => l.id === selectedTileLayerId) ?? null;
  const selectedTileset =
    tilesets.find((ts) => ts.id === selectedTilesetId) ?? null;

  useEffect(() => {
    listTilesets()
      .then(setTilesets)
      .catch((e) => {
        addToast(`Failed to load tilesets: ${operationErrorText(e)}`, "error");
      });
  }, [addToast]);

  // Reset layer selection when asset changes
  useEffect(() => {
    setSelectedTileLayerId(null);
    setSelectedTileIndex(0);
  }, [assetDoc?.logical_path]);

  // Default the new-layer tileset to the selected tileset (or the
  // first listed one) whenever the form selection is empty/stale.
  useEffect(() => {
    if (
      newLayerTilesetId &&
      tilesets.some((ts) => ts.id === newLayerTilesetId)
    ) {
      return;
    }
    const fallback = selectedTilesetId ?? tilesets[0]?.id ?? "";
    if (fallback !== newLayerTilesetId) setNewLayerTilesetId(fallback);
  }, [tilesets, selectedTilesetId, newLayerTilesetId]);

  // TASK-117: default the auto-layer source to the first tile layer
  // whenever the form selection is empty/stale (mirrors the tileset
  // default above).
  useEffect(() => {
    if (newLayerSourceId && tileLayers.some((l) => l.id === newLayerSourceId)) {
      return;
    }
    const fallback = tileLayers[0]?.id ?? "";
    if (fallback !== newLayerSourceId) setNewLayerSourceId(fallback);
  }, [tileLayers, newLayerSourceId]);

  const selectTileLayer = useCallback(
    (layerId: string | null) => {
      setSelectedTileLayerId(layerId);
      if (!layerId) return;
      const layer = tileLayers.find((l) => l.id === layerId);
      const ts = layer
        ? tilesets.find((t) => t.id === layer.tileset_id)
        : undefined;
      if (ts) selectTileset(ts);
    },
    [tileLayers, tilesets, selectTileset],
  );

  const handleCreate = async () => {
    try {
      const id = await createTileset(
        newTileset.name,
        newTileset.imageRef,
        newTileset.tileWidth,
        newTileset.tileHeight,
        newTileset.columns,
        newTileset.spacing,
      );
      const updated = await listTilesets();
      setTilesets(updated);
      setShowCreate(false);
      // TASK-96: select the just-created tileset so layer creation
      // and painting have an assignment without an extra click.
      const created = updated.find((ts) => ts.id === id);
      if (created) selectTileset(created);
    } catch (e) {
      addToast(`Failed to create tileset: ${operationErrorText(e)}`, "error");
    }
  };

  // TASK-96 (AC1) + TASK-117: create a level layer (tile, auto or
  // int_grid) in the open level asset. There is no backend "create
  // tile layer" command — the existing scene-instance-layer contract
  // rejects kinds other than
  // actors/props/spawns/triggers/collision/custom
  // (crates/editor-bevy/src/wasm_layer.rs). The established
  // layer-mutation pattern (AssetAuthoringView LayersPanel) is: build
  // the updated document JSON, commit it with set_asset_document_wasm,
  // then save to persist. Each payload below matches the Rust serde
  // shape (internally-tagged `kind`; TileLayer/AutoLayer/IntGridLayer
  // fields in editor-model) and the TS payload contracts. Saving also
  // syncs the backend body cache keyed by logical_path, which
  // paint_tile/erase_tile read — without it the new layer would not
  // be paintable until a later manual save. TASK-117 needs no
  // backend change: the model already round-trips `auto`/`int_grid`
  // and the TASK-98 list API already returns them, so this form only
  // gains the kind selector (plus the auto source, which the Rust
  // AutoLayer shape requires).
  const handleCreateLevelLayer = useCallback(async () => {
    const name = newLayerName.trim();
    if (!name || !assetDoc || creatingLayer) return;
    const kindLabel =
      newLayerKind === "auto"
        ? "Auto"
        : newLayerKind === "int_grid"
          ? "IntGrid"
          : "Tile";
    if (assetDoc.role !== "level") {
      addToast(
        "Level layers can only be created in a level asset. Open a level scene asset first.",
        "error",
      );
      return;
    }
    const tilesetId = newLayerTilesetId || selectedTilesetId || "";
    if (newLayerKind !== "int_grid" && !tilesetId) {
      addToast(
        `Create or select a tileset before creating a ${kindLabel.toLowerCase()} layer.`,
        "error",
      );
      return;
    }
    if (newLayerKind === "auto" && !newLayerSourceId) {
      addToast(
        "Create a tile layer first — an auto layer pattern-matches against a source tile layer.",
        "error",
      );
      return;
    }
    setCreatingLayer(true);
    try {
      // Read the document fresh from the backend slot instead of the
      // assetDoc prop: between two rapid creations the prop can still
      //lag the previous setAssetDocumentJson + save, and building the
      // next document on that stale snapshot silently drops the layer
      // created just before (observed: 2 of 3 layers after reload).
      const freshDoc = (await refreshDoc()) ?? assetDoc;
      const layers = freshDoc.layers ?? [];
      const order =
        layers.reduce((max, l) => Math.max(max, l.order ?? 0), -1) + 1;
      const unique = `${Date.now().toString(36)}_${Math.random()
        .toString(36)
        .slice(2, 10)}`;
      const newLayer: LevelLayerPayload =
        newLayerKind === "auto"
          ? {
              kind: "auto",
              id: `auto_${unique}`,
              name,
              order,
              source_layer_id: newLayerSourceId,
              tileset_id: tilesetId,
              rules: [],
              cached: {},
              source_generation: 0,
            }
          : newLayerKind === "int_grid"
            ? {
                kind: "int_grid",
                id: `intgrid_${unique}`,
                name,
                order,
                schema_kind: { kind: "values" },
                values: {},
                generation: 0,
                grid_width: DEFAULT_GRID_WIDTH,
                grid_height: DEFAULT_GRID_HEIGHT,
              }
            : {
                kind: "tile",
                id: `tile_${unique}`,
                name,
                tileset_id: tilesetId,
                grid: {},
                order,
                generation: 0,
                grid_width: DEFAULT_GRID_WIDTH,
                grid_height: DEFAULT_GRID_HEIGHT,
              };
      if (newLayer.kind === "tile") {
        // TASK-768: use the public `asset.create_tile_layer` contract
        // (AssetCommand log on the focused asset) instead of rewriting
        // the document JSON, so pre-existing/imported layers survive
        // untouched and creation is undoable. Persisting here keeps the
        // legacy TASK-96/117 behaviour (layer creation saved itself so a
        // reload kept the layer without a separate Save click).
        await createTileLayer(
          freshDoc.logical_path,
          newLayer.id,
          name,
          tilesetId,
          DEFAULT_GRID_WIDTH,
          DEFAULT_GRID_HEIGHT,
        );
        await saveSceneAsset();
        await refreshDoc();
        setNewLayerName("");
        setSelectedTileLayerId(newLayer.id);
        const ts = tilesets.find((t) => t.id === tilesetId);
        if (ts) selectTileset(ts);
        addToast(`Tile layer "${name}" created`, "success");
        return;
      }
      const updatedDoc = {
        ...freshDoc,
        layers: [...layers, newLayer],
      };
      await setAssetDocumentJson(JSON.stringify(updatedDoc));
      await saveSceneAsset();
      setLocalDoc(updatedDoc as SceneAssetDocument);
      setNewLayerName("");
      setSelectedTileLayerId(null);
      const ts = tilesets.find((t) => t.id === tilesetId);
      if (ts) selectTileset(ts);
      addToast(`${kindLabel} layer "${name}" created`, "success");
    } catch (e) {
      addToast(
        `Failed to create ${kindLabel.toLowerCase()} layer: ${operationErrorText(e)}`,
        "error",
      );
    } finally {
      setCreatingLayer(false);
    }
  }, [
    addToast,
    assetDoc,
    creatingLayer,
    newLayerKind,
    newLayerName,
    newLayerSourceId,
    newLayerTilesetId,
    selectedTilesetId,
    selectTileset,
    tilesets,
  ]);

  // TASK-115: paint/erase now record in the backend asset operation
  // log, so the asset goes dirty, the authoring Save button enables,
  // and menu Undo/Redo revert/reapply the paint. The panel must NOT
  // force-save after painting: saving clears the log (and its undo
  // history), which is what broke undo before. Refreshing the local
  // document mirror is enough to show the painted cell; persistence
  // happens when the user saves explicitly.
  const persistPaintResult = useCallback(async () => {
    await refreshDoc();
  }, [refreshDoc]);

  const handlePaint = useCallback(
    async (x: number, y: number) => {
      const doc = assetDoc;
      if (!doc || !selectedTileLayerId) return;
      const assetRef = doc.logical_path;
      try {
        if (paintMode === "paint") {
          if (!selectedTilesetId || selectedTileIndex === null) return;
          await paintTile(
            assetRef,
            selectedTileLayerId,
            x,
            y,
            selectedTilesetId,
            selectedTileIndex,
          );
        } else {
          await eraseTile(assetRef, selectedTileLayerId, x, y);
        }
        await persistPaintResult();
        setLastCell({ x, y, action: paintMode });
      } catch (e) {
        addToast(`Paint failed: ${operationErrorText(e)}`, "error");
      }
    },
    [
      assetDoc,
      selectedTileLayerId,
      selectedTilesetId,
      selectedTileIndex,
      paintMode,
      addToast,
      persistPaintResult,
    ],
  );

  // TASK-96: explicit cell controls call the same paint/erase route
  // as canvas clicks, forcing the operation the button names (the
  // Paint/Erase mode toggle governs canvas clicks).
  const paintCell = useCallback(() => {
    const x = parseInt(cellX, 10);
    const y = parseInt(cellY, 10);
    if (!Number.isFinite(x) || !Number.isFinite(y)) return;
    if (!assetDoc || !selectedTileLayerId) return;
    if (!selectedTilesetId || selectedTileIndex === null) return;
    setPaintMode("paint");
    void paintTile(
      assetDoc.logical_path,
      selectedTileLayerId,
      x,
      y,
      selectedTilesetId,
      selectedTileIndex,
    )
      .then(async () => {
        await persistPaintResult();
        setLastCell({ x, y, action: "paint" });
      })
      .catch((e) =>
        addToast(`Paint failed: ${operationErrorText(e)}`, "error"),
      );
  }, [
    addToast,
    assetDoc,
    cellX,
    cellY,
    persistPaintResult,
    selectedTileLayerId,
    selectedTilesetId,
    selectedTileIndex,
  ]);

  const eraseCell = useCallback(() => {
    const x = parseInt(cellX, 10);
    const y = parseInt(cellY, 10);
    if (!Number.isFinite(x) || !Number.isFinite(y)) return;
    if (!assetDoc || !selectedTileLayerId) return;
    setPaintMode("erase");
    void eraseTile(assetDoc.logical_path, selectedTileLayerId, x, y)
      .then(async () => {
        await persistPaintResult();
        setLastCell({ x, y, action: "erase" });
      })
      .catch((e) =>
        addToast(`Erase failed: ${operationErrorText(e)}`, "error"),
      );
  }, [
    addToast,
    assetDoc,
    cellX,
    cellY,
    persistPaintResult,
    selectedTileLayerId,
  ]);

  // Show tile canvas when both a tile layer and tileset are selected
  const showTileCanvas = !!selectedTileLayer && !!selectedTileset;

  // TASK-96: painted cells of the selected layer, normalized to
  // "x,y" labels regardless of the wire key spelling.
  const paintedCells: Array<{ x: number; y: number; tile: number }> = [];
  if (selectedTileLayer) {
    for (const [key, ref] of Object.entries(selectedTileLayer.grid ?? {})) {
      const nums = key.match(/-?\d+/g);
      if (!nums || nums.length < 2) continue;
      paintedCells.push({
        x: parseInt(nums[0], 10),
        y: parseInt(nums[1], 10),
        tile: ref.local_index,
      });
    }
    paintedCells.sort((a, b) => a.x - b.x || a.y - b.y);
  }

  const allLayers = assetDoc?.layers ?? [];
  const studio = variant === "studio";
  const currentCell =
    hoverCell ?? (lastCell ? { x: lastCell.x, y: lastCell.y } : null);

  return (
    <div
      className={studio ? "tileset-panel tileset-studio" : "tileset-panel"}
      data-testid="tileset-panel"
      data-variant={variant}
    >
      <div className="tileset-sidebar">
        <h3>Tilesets</h3>
        <button onClick={() => setShowCreate(!showCreate)}>
          + New Tileset
        </button>

        {showCreate && (
          <div className="create-form">
            <input
              placeholder="Name"
              value={newTileset.name}
              onChange={(e) =>
                setNewTileset({ ...newTileset, name: e.target.value })
              }
            />
            <input
              placeholder="Image path (e.g. assets/tilesets/grass.png)"
              value={newTileset.imageRef}
              onChange={(e) =>
                setNewTileset({ ...newTileset, imageRef: e.target.value })
              }
            />
            <div className="grid-dims">
              <input
                type="number"
                placeholder="Tile W"
                value={newTileset.tileWidth}
                onChange={(e) =>
                  setNewTileset({ ...newTileset, tileWidth: +e.target.value })
                }
              />
              <input
                type="number"
                placeholder="Tile H"
                value={newTileset.tileHeight}
                onChange={(e) =>
                  setNewTileset({ ...newTileset, tileHeight: +e.target.value })
                }
              />
              <input
                type="number"
                placeholder="Columns"
                value={newTileset.columns}
                onChange={(e) =>
                  setNewTileset({ ...newTileset, columns: +e.target.value })
                }
              />
              <input
                type="number"
                placeholder="Spacing"
                value={newTileset.spacing}
                onChange={(e) =>
                  setNewTileset({ ...newTileset, spacing: +e.target.value })
                }
              />
            </div>
            <button onClick={handleCreate}>Create</button>
          </div>
        )}

        <ul>
          {tilesets.map((ts) => (
            <li
              key={ts.id}
              className={ts.id === selectedTilesetId ? "selected" : ""}
              onClick={() => selectTileset(ts)}
            >
              {ts.name}
              <button
                aria-label={`Delete tileset ${ts.name}`}
                onClick={(e) => {
                  e.stopPropagation();
                  deleteTileset(ts.id)
                    .then(() =>
                      setTilesets((prev) => prev.filter((t) => t.id !== ts.id)),
                    )
                    .catch((err) => {
                      addToast(
                        `Failed to delete tileset "${ts.name}": ${operationErrorText(err)}`,
                        "error",
                      );
                    });
                }}
              >
                ×
              </button>
            </li>
          ))}
        </ul>

        {/* TASK-96 (AC1) + TASK-117: level-layer creation (tile / auto /
          int_grid via the kind selector) + all-layers listing. Shown
          whenever a level asset document is the panel's doc; without
          an open level the form explains what is missing. */}
        <div className="tile-layer-section">
          <h4>Tile, Auto &amp; IntGrid Layers</h4>
          {assetDoc && assetDoc.role === "level" ? (
            <div className="tile-layer-create">
              <input
                type="text"
                placeholder={
                  newLayerKind === "auto"
                    ? "New auto layer name"
                    : newLayerKind === "int_grid"
                      ? "New IntGrid layer name"
                      : "New tile layer name"
                }
                value={newLayerName}
                onChange={(e) => setNewLayerName(e.target.value)}
                data-testid="tile-layer-name"
              />
              <select
                value={newLayerKind}
                onChange={(e) =>
                  setNewLayerKind(
                    e.target.value as "tile" | "auto" | "int_grid",
                  )
                }
                data-testid="tile-layer-kind"
                aria-label="Kind for new layer"
              >
                <option value="tile">Tile</option>
                <option value="auto">Auto</option>
                <option value="int_grid">IntGrid</option>
              </select>
              {newLayerKind !== "int_grid" && (
                <select
                  value={newLayerTilesetId}
                  onChange={(e) => setNewLayerTilesetId(e.target.value)}
                  data-testid="tile-layer-tileset"
                  aria-label="Tileset for new layer"
                >
                  <option value="" disabled>
                    — tileset —
                  </option>
                  {tilesets.map((ts) => (
                    <option key={ts.id} value={ts.id}>
                      {ts.name}
                    </option>
                  ))}
                </select>
              )}
              {newLayerKind === "auto" && (
                <select
                  value={newLayerSourceId}
                  onChange={(e) => setNewLayerSourceId(e.target.value)}
                  data-testid="tile-layer-source"
                  aria-label="Source tile layer for new auto layer"
                >
                  <option value="" disabled>
                    — source tile layer —
                  </option>
                  {tileLayers.map((layer) => (
                    <option key={layer.id} value={layer.id}>
                      {layer.name}
                    </option>
                  ))}
                </select>
              )}
              <button
                onClick={() => void handleCreateLevelLayer()}
                disabled={
                  !newLayerName.trim() ||
                  (newLayerKind !== "int_grid" &&
                    !(newLayerTilesetId || selectedTilesetId)) ||
                  (newLayerKind === "auto" && !newLayerSourceId) ||
                  creatingLayer
                }
                title={
                  !newLayerName.trim()
                    ? "Name the layer first"
                    : newLayerKind !== "int_grid" &&
                        !(newLayerTilesetId || selectedTilesetId)
                      ? "Select a tileset first"
                      : newLayerKind === "auto" && !newLayerSourceId
                        ? "Select a source layer for the auto layer first"
                        : creatingLayer
                          ? "Creating layer…"
                          : undefined
                }
                data-testid="tile-layer-create-btn"
              >
                {newLayerKind === "auto"
                  ? "Create Auto Layer"
                  : newLayerKind === "int_grid"
                    ? "Create IntGrid Layer"
                    : "Create Tile Layer"}
              </button>
              {newLayerKind === "auto" && tileLayers.length === 0 && (
                <p
                  className="tile-layer-hint"
                  data-testid="tile-layer-source-hint"
                >
                  Create a tile layer first: an auto layer pattern-matches
                  against a source tile layer.
                </p>
              )}
            </div>
          ) : (
            <p className="tile-layer-hint" data-testid="tile-layer-no-level">
              Open a level scene asset to create level layers.
            </p>
          )}

          {allLayers.length > 0 && (
            <ul
              className="tileset-layers-list"
              data-testid="tileset-layers-list"
            >
              {allLayers.map((layer) => (
                <li
                  key={layer.id}
                  className={
                    layer.id === selectedTileLayerId
                      ? "tileset-layer-row selected"
                      : "tileset-layer-row"
                  }
                  data-testid={`tileset-layer-row-${layer.id}`}
                  onClick={() =>
                    layer.kind === "tile"
                      ? selectTileLayer(layer.id)
                      : undefined
                  }
                >
                  <span className="tileset-layer-name">{layer.name}</span>
                  <span className="tileset-layer-kind">{layer.kind}</span>
                </li>
              ))}
            </ul>
          )}
        </div>

        {/* Tile Layer picker — only in asset-authoring with level assets */}
        {tileLayers.length > 0 && (
          <div className="tile-layer-picker">
            <h4>Tile Layer</h4>
            <select
              value={selectedTileLayerId ?? ""}
              onChange={(e) => selectTileLayer(e.target.value || null)}
              data-testid="tile-layer-picker"
            >
              <option value="">— select layer —</option>
              {tileLayers.map((layer) => (
                <option key={layer.id} value={layer.id}>
                  {layer.name}
                </option>
              ))}
            </select>
          </div>
        )}
      </div>
      <div className="tileset-canvas-area">
        {/* TASK-768: persistent readout of the active selection and the
            hovered/last-painted cell so painting never loses context. */}
        <div
          className="tileset-selection-summary"
          data-testid="tileset-selection-summary"
        >
          <span className="tileset-selection-item">
            Tileset:{" "}
            <strong data-testid="tileset-selected-name">
              {selectedTileset?.name ?? "—"}
            </strong>
          </span>
          <span className="tileset-selection-item">
            Layer:{" "}
            <strong data-testid="tileset-selected-layer">
              {selectedTileLayer?.name ?? "—"}
            </strong>
          </span>
          <span className="tileset-selection-item">
            Tile:{" "}
            <strong data-testid="tileset-selected-tile">
              {selectedTileIndex !== null ? `#${selectedTileIndex}` : "—"}
            </strong>
          </span>
          <span className="tileset-selection-item">
            Cell:{" "}
            <strong data-testid="tile-coordinates">
              {currentCell
                ? `X ${currentCell.x} · Y ${currentCell.y}`
                : "X — · Y —"}
            </strong>
          </span>
        </div>
        {/* Tile Canvas — shown when layer + tileset are both selected */}
        {showTileCanvas && (
          <>
            <div className="tile-canvas-toolbar">
              <button
                className={paintMode === "paint" ? "active" : ""}
                onClick={() => setPaintMode("paint")}
                data-testid="tile-mode-paint"
              >
                Paint
              </button>
              <button
                className={paintMode === "erase" ? "active" : ""}
                onClick={() => setPaintMode("erase")}
                data-testid="tile-mode-erase"
              >
                Erase
              </button>
              <span className="tile-canvas-toolbar-label">Pick tile:</span>
              <input
                type="number"
                min={0}
                value={selectedTileIndex ?? ""}
                onChange={(e) =>
                  setSelectedTileIndex(
                    e.target.value ? parseInt(e.target.value) : null,
                  )
                }
                placeholder="index"
                style={{ width: 50 }}
                data-testid="tile-index-input"
              />
            </div>
            {/* TASK-96 (AC2): explicit cell paint/erase controls — the
              same paintTile/eraseTile route as canvas clicks, without
              depending on the tileset image decoding first. */}
            <div className="tile-cell-controls">
              <label>
                X
                <input
                  type="number"
                  value={cellX}
                  onChange={(e) => setCellX(e.target.value)}
                  data-testid="tile-cell-x"
                  style={{ width: 56 }}
                />
              </label>
              <label>
                Y
                <input
                  type="number"
                  value={cellY}
                  onChange={(e) => setCellY(e.target.value)}
                  data-testid="tile-cell-y"
                  style={{ width: 56 }}
                />
              </label>
              <button
                onClick={paintCell}
                disabled={
                  !selectedTileLayerId ||
                  !selectedTilesetId ||
                  selectedTileIndex === null
                }
                title={
                  !selectedTileLayerId
                    ? "Select a tile layer first"
                    : !selectedTilesetId
                      ? "Select a tileset first"
                      : selectedTileIndex === null
                        ? "Pick a tile first"
                        : undefined
                }
                data-testid="tile-paint-cell-btn"
              >
                Paint cell
              </button>
              <button
                onClick={eraseCell}
                disabled={!selectedTileLayerId}
                title={
                  !selectedTileLayerId ? "Select a tile layer first" : undefined
                }
                data-testid="tile-erase-cell-btn"
              >
                Erase cell
              </button>
            </div>
            {paintedCells.length > 0 && (
              <ul className="painted-cells" data-testid="painted-cells">
                {paintedCells.map((cell) => (
                  <li
                    key={`${cell.x},${cell.y}`}
                    data-testid={`painted-cell-${cell.x}-${cell.y}`}
                  >
                    {cell.x},{cell.y} → tile #{cell.tile}
                  </li>
                ))}
              </ul>
            )}
            <TileCanvas
              layerId={selectedTileLayer!.id}
              assetRef={assetDoc?.logical_path ?? activeAssetLogicalPath ?? ""}
              tilesetImage={selectedTileset!.image_ref}
              tileWidth={selectedTileset!.tile_width}
              tileHeight={selectedTileset!.tile_height}
              columns={selectedTileset!.columns}
              spacing={selectedTileset!.spacing}
              gridWidth={selectedTileLayer!.grid_width ?? DEFAULT_GRID_WIDTH}
              gridHeight={selectedTileLayer!.grid_height ?? DEFAULT_GRID_HEIGHT}
              mode={paintMode}
              selectedTile={
                selectedTileIndex !== null
                  ? {
                      tilesetId: selectedTilesetId!,
                      localIndex: selectedTileIndex,
                    }
                  : null
              }
              onPaint={handlePaint}
              onHoverCell={setHoverCell}
              paintedCells={paintedCells}
            />
          </>
        )}

        {selectedTileLayer && !selectedTileset && (
          <p className="tile-layer-hint">
            Select a tileset to paint on &quot;{selectedTileLayer.name}&quot;
          </p>
        )}
      </div>
    </div>
  );
};
