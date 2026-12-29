import { callBridge, bridgeReady } from "./bridge-call";
/**
 * Thin wrappers around window.paint_tile / window.erase_tile WASM bindings
 * and tileset CRUD operations.
 *
 * NOTE: Uses "Tileset" terminology per level-design-tools spec.
 */

export interface TilesetMetadata {
  id: string;
  name: string;
  image_ref: string;
  tile_width: number;
  tile_height: number;
  columns: number;
  spacing: number;
  created_at: string;
}

async function waitForEngine(): Promise<void> {
  await bridgeReady();
}

/**
 * List all available tilesets.
 * @returns JSON array of TilesetMetadata
 */
export async function listTilesets(): Promise<TilesetMetadata[]> {
  await waitForEngine();
  const result = await callBridge("list_tilesets");
  return typeof result === "string" ? JSON.parse(result) : result;
}

/**
 * Load a tileset by ID.
 * @returns Parsed tileset JSON
 */
export async function loadTileset(id: string): Promise<any> {
  await waitForEngine();
  const result = await callBridge("load_tileset", id);
  return typeof result === "string" ? JSON.parse(result) : result;
}

/**
 * Save a tileset (create or update).
 * @param tileset - The tileset object to save
 * @returns JSON string of saved TilesetAsset
 */
export async function saveTileset(tileset: any): Promise<string> {
  await waitForEngine();
  const result = await callBridge("save_tileset", JSON.stringify(tileset));
  return typeof result === "string" ? result : String(result);
}

/**
 * Delete a tileset by ID.
 */
export async function deleteTileset(id: string): Promise<void> {
  await waitForEngine();
  await callBridge("delete_tileset", id);
}

/**
 * Mint a filesystem-safe tileset ID from a display name. The ID becomes
 * the persisted file stem (`tilesets/<id>.tileset.json`), so it must not
 * carry path separators or other unsafe characters from the name.
 */
function mintTilesetId(name: string): string {
  const slug = name
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
  const base = slug || "tileset";
  return `${base}-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

/**
 * Create a new tileset and persist it.
 *
 * Rust `save_tileset` deserializes the contractual `TilesetAsset` shape
 * (`{metadata: {id, name, image_ref, tile_width, tile_height, columns,
 * spacing, created_at}, tile_data?}`) and rejects an empty
 * `metadata.id`; a flat object without `metadata` never parses.
 *
 * @returns The new tileset ID (the `metadata.id` sent to Rust, which
 *   `save_tileset` uses verbatim as the persisted file stem)
 */
export async function createTileset(
  name: string,
  imageRef: string,
  tileWidth: number,
  tileHeight: number,
  columns: number,
  spacing: number = 0,
): Promise<string> {
  const id = mintTilesetId(name);
  const tileset = {
    metadata: {
      id,
      name,
      image_ref: imageRef,
      tile_width: tileWidth,
      tile_height: tileHeight,
      columns,
      spacing,
      created_at: new Date().toISOString(),
    },
  };
  // Rust returns the persisted path (`tilesets/<id>.tileset.json`), not
  // JSON, so the minted ID above is the value to hand back.
  await saveTileset(tileset);
  return id;
}

/**
 * Create an empty tile layer on the given asset reference.
 *
 * TASK-768: browser route for the public `asset.create_tile_layer`
 * contract. Routes through the AssetCommand log on the focused asset so
 * the layer is appended without replacing the rest of the document
 * (imported layers survive) and creation is undoable.
 *
 * @param assetRef  - The asset's logical path (must be the focused asset)
 * @param layerId   - Unique layer id
 * @param name      - Human-readable layer name
 * @param tilesetId - Tileset assigned to the layer
 * @param gridWidth - Grid width in cells (0 = model default 50)
 * @param gridHeight - Grid height in cells (0 = model default 50)
 */
export async function createTileLayer(
  assetRef: string,
  layerId: string,
  name: string,
  tilesetId: string,
  gridWidth: number = 50,
  gridHeight: number = 50,
): Promise<void> {
  await waitForEngine();
  await callBridge(
    "create_tile_layer",
    assetRef,
    layerId,
    name,
    tilesetId,
    gridWidth,
    gridHeight,
  );
}

/**
 * Paint a tile at the given grid coordinate.
 *
 * @param assetRef  - The asset's logical path
 * @param layerId   - The target layer ID
 * @param x         - Grid X coordinate
 * @param y         - Grid Y coordinate
 * @param tilesetId - Source tileset ID
 * @param localIndex - Index of the tile within the tileset
 */
export async function paintTile(
  assetRef: string,
  layerId: string,
  x: number,
  y: number,
  tilesetId: string,
  localIndex: number,
): Promise<void> {
  await waitForEngine();
  await await callBridge(
    "paint_tile",
    assetRef,
    layerId,
    x,
    y,
    tilesetId,
    localIndex,
  );
}

/**
 * Erase the tile at the given grid coordinate.
 *
 * @param assetRef - The asset's logical path
 * @param layerId  - The target layer ID
 * @param x        - Grid X coordinate
 * @param y        - Grid Y coordinate
 */
export async function eraseTile(
  assetRef: string,
  layerId: string,
  x: number,
  y: number,
): Promise<void> {
  await waitForEngine();
  await await callBridge("erase_tile", assetRef, layerId, x, y);
}
