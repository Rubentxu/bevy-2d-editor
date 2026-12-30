import { callBridge, bridgeReady } from "./bridge-call";
/**
 * Thin wrappers around window.auto_layer_* WASM bindings (auto-layer-generation PR2).
 * All functions wait for the engine to be ready before invoking.
 *
 * NOTE: Uses "AutoLayer" terminology per the Bevy 2D Editor domain language.
 * No prefab/EntityTemplate/blueprint/archetype terms allowed.
 */

// ── AutoLayer Domain Types ────────────────────────────────────────────────────

/**
 * One cell in a 3x3 auto-tiling pattern.
 * - `filled`: matches any non-empty tile in the source layer
 * - `empty`: matches an empty cell in the source layer
 * - `any`: wildcard — matches regardless of source cell state
 */
export type PatternCell = "filled" | "empty" | "any";

/**
 * A 3x3 neighborhood pattern for auto-tiling.
 *
 * The center cell [1][1] is always ignored — it is the cell being evaluated,
 * not part of the pattern context.
 *
 * Layout (row-major):
 *   [0][0] [0][1] [0][2]
 *   [1][0] [1][1] [1][2]   ← center [1][1] is ignored during matching
 *   [2][0] [2][1] [2][2]
 */
export type Pattern3x3 = [
  [PatternCell, PatternCell, PatternCell],
  [PatternCell, PatternCell, PatternCell],
  [PatternCell, PatternCell, PatternCell],
];

/**
 * One auto-tiling rule.
 * Rules are evaluated in declaration order inside `regenerate()`. The first
 * rule whose pattern matches the 3x3 neighborhood wins — later rules are not
 * evaluated for that cell.
 */
export interface AutoRule {
  /** The 3x3 pattern to match against the source layer neighborhood. */
  pattern: Pattern3x3;
  /** Tiles to emit when this rule matches. */
  output: TileRefPayload[];
  /** Optional probability [0.0, 1.0]. If absent, the rule always fires. */
  chance?: number;
}

/**
 * A tile reference used in auto-layer rule output.
 * Mirrors the Rust `TileRef` from `tileset.rs`.
 */
export interface TileRefPayload {
  tileset_id: string;
  local_index: number;
}

/**
 * One cell whose regeneration result differs from the current cached grid
 * (TASK-769). `before` is the tile currently cached (`null` = absent);
 * `after` is the tile regeneration would write (`null` = removal);
 * `rule_index` is the winning rule when the cell is produced.
 */
export interface AutoLayerPreviewAffected {
  coord: { x: number; y: number };
  before: TileRefPayload | null;
  after: TileRefPayload | null;
  rule_index: number | null;
}

/**
 * Read-only preview of regenerating an AutoLayer (TASK-769), computed by
 * the Rust engine — the same cells `regenerateAutoLayer` would write.
 * `result` and `input` are sparse grids keyed by `"x,y"`;
 * `source_generation` is the revision token for the checked apply.
 */
export interface AutoLayerPreview {
  source_generation: number;
  result: Record<string, TileRefPayload>;
  input: Record<string, TileRefPayload>;
  grid_width: number;
  grid_height: number;
  affected: AutoLayerPreviewAffected[];
}

// ── Engine-ready guard ───────────────────────────────────────────────────────

async function waitForEngine(): Promise<void> {
  await bridgeReady();
}

// ── AutoLayer WASM wrappers ───────────────────────────────────────────────────

/**
 * Check whether an AutoLayer's cached tile grid is stale.
 *
 * An AutoLayer cache is stale when the source TileLayer has been modified
 * (paint/erase) since the cache was last built.
 *
 * @param assetRef  - Logical path of the scene asset (e.g. "levels/world1")
 * @param layerId   - The AutoLayer's stable id string
 * @returns `true` if the cached grid needs regeneration, `false` if up-to-date
 */
export async function isAutoLayerStale(
  assetRef: string,
  layerId: string,
): Promise<boolean> {
  await waitForEngine();
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  return await callBridge("is_auto_layer_stale_wasm", assetRef, layerId);
}

/**
 * Regenerate an AutoLayer's cached tile grid from its source TileLayer.
 *
 * This operation is recorded in the asset operation log so it can be undone
 * and redone via `undoAsset()` / `redoAsset()`.
 *
 * @param assetRef - Logical path of the scene asset
 * @param layerId  - The AutoLayer's stable id string
 * @returns The updated SceneAssetDocument JSON string
 */
export async function regenerateAutoLayer(
  assetRef: string,
  layerId: string,
): Promise<string> {
  await waitForEngine();
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  return await callBridge("regenerate_auto_layer_wasm", assetRef, layerId);
}

/**
 * Preview regenerating an AutoLayer without mutating anything (TASK-769).
 *
 * Read-only bridge call: the Rust engine computes the would-be cached
 * grid and the affected-cell diff. Cancelling a preview needs no bridge
 * call at all — nothing was written.
 *
 * @param assetRef - Logical path of the scene asset
 * @param layerId  - The AutoLayer's stable id string
 * @returns The parsed preview payload (result/input grids, affected
 *          cells and the source-generation revision token)
 */
export async function previewAutoLayer(
  assetRef: string,
  layerId: string,
): Promise<AutoLayerPreview> {
  await waitForEngine();
  const json = await callBridge("preview_auto_layer_wasm", assetRef, layerId);
  return JSON.parse(json as string) as AutoLayerPreview;
}

/**
 * Apply a previously computed preview (TASK-769, AC3).
 *
 * Routes through the checked regeneration export: when the source layer
 * generation moved since the preview, the bridge rejects with a
 * preview-conflict error and nothing is written. On success the
 * operation is recorded in the asset operation log (undoable), exactly
 * like `regenerateAutoLayer`.
 *
 * @param assetRef                  - Logical path of the scene asset
 * @param layerId                   - The AutoLayer's stable id string
 * @param expectedSourceGeneration  - Revision token from the preview
 * @returns The updated SceneAssetDocument JSON string
 */
export async function applyAutoLayerPreview(
  assetRef: string,
  layerId: string,
  expectedSourceGeneration: number,
): Promise<string> {
  await waitForEngine();
  return await callBridge(
    "regenerate_auto_layer_checked_wasm",
    assetRef,
    layerId,
    expectedSourceGeneration,
  );
}

/**
 * Add an AutoRule to an AutoLayer (direct mutation, bypasses operation log).
 *
 * @param assetRef - Logical path of the scene asset
 * @param layerId  - The AutoLayer's stable id string
 * @param rule     - The AutoRule to add
 * @returns The updated SceneAssetDocument JSON string
 */
export async function addAutoRule(
  assetRef: string,
  layerId: string,
  rule: AutoRule,
): Promise<string> {
  await waitForEngine();
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  return await callBridge(
    "add_auto_rule_wasm",
    assetRef,
    layerId,
    JSON.stringify(rule),
  );
}

/**
 * Replace an AutoRule in an AutoLayer at the given index (direct mutation).
 *
 * @param assetRef   - Logical path of the scene asset
 * @param layerId    - The AutoLayer's stable id string
 * @param ruleIndex  - Index of the rule to replace
 * @param rule       - The new AutoRule
 * @returns The updated SceneAssetDocument JSON string
 * @throws if ruleIndex is out of bounds
 */
export async function updateAutoRule(
  assetRef: string,
  layerId: string,
  ruleIndex: number,
  rule: AutoRule,
): Promise<string> {
  await waitForEngine();
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  return await callBridge(
    "update_auto_rule_wasm",
    assetRef,
    layerId,
    ruleIndex,
    JSON.stringify(rule),
  );
}

/**
 * Remove an AutoRule from an AutoLayer at the given index (direct mutation).
 *
 * @param assetRef   - Logical path of the scene asset
 * @param layerId    - The AutoLayer's stable id string
 * @param ruleIndex  - Index of the rule to remove
 * @returns The updated SceneAssetDocument JSON string
 * @throws if ruleIndex is out of bounds
 */
export async function removeAutoRule(
  assetRef: string,
  layerId: string,
  ruleIndex: number,
): Promise<string> {
  await waitForEngine();
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  return await callBridge(
    "remove_auto_rule_wasm",
    assetRef,
    layerId,
    ruleIndex,
  );
}
