import {
  callBridge,
  bridgeReady,
  type BridgeArgs,
  type BridgeAwaitedReturn,
  type BridgeCallableName,
} from "./bridge-call";
import { createAssetApi, type AssetApi } from "./asset-api";
const raw = async <K extends BridgeCallableName>(
  name: K,
  ...args: BridgeArgs<K>
): Promise<BridgeAwaitedReturn<K>> => callBridge(name, ...args);
/**
 * Thin wrappers around window.scene_asset_* WASM bindings.
 * All functions wait for the engine to be ready before invoking.
 *
 * NOTE: Uses "Scene Asset" terminology per spec S21.
 * NO prefab/EntityTemplate/blueprint/archetype terms allowed.
 */

export interface SceneAssetCatalogEntry {
  asset_id: string;
  logical_path: string;
  role: string;
  current_version: number;
  /**
   * Optional OPFS `resources/<path>` reference for the inline 64×64
   * preview rendered by the Asset Browser. `null` when the asset has
   * no associated preview texture; absent in older catalog JSON
   * (back-compat — both decode to `null`/`undefined`).
   *
   * ADR-0026: opt-in field. No authoring UI exists yet to set it;
   * every newly-created asset defaults to null.
   */
  preview_resource?: string | null;
}

export interface AssetLogState {
  size: number;
  can_undo: boolean;
  can_redo: boolean;
  cursor: number;
  dirty: boolean;
}

// ── Scene Asset Document Types ─────────────────────────────────────────────────

export interface ComponentInstance {
  type_id: string;
  values: Record<string, unknown>;
}

export interface SceneAssetEntity {
  local_id: string;
  local_path: string;
  name: string;
  components: ComponentInstance[];
}

export type RelationshipKind = "Child" | { custom: string };

export interface SceneAssetRelationship {
  from_local_id: string;
  to_local_id: string;
  kind: RelationshipKind;
  field_path?: string[];
}

export interface ExposedProperty {
  name: string;
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  value: any;
}

export interface SceneAssetMetadata {
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  [key: string]: any;
}

export interface SceneAssetDocument {
  asset_id: string;
  logical_path: string;
  role: string;
  version: number;
  entities: SceneAssetEntity[];
  relationships: SceneAssetRelationship[];
  exposed_properties: ExposedProperty[];
  metadata: SceneAssetMetadata;
  /** Level Layers (only meaningful when role === "level"). */
  layers?: LevelLayerPayload[];
}

export type LevelLayerPayload =
  | SceneInstanceLayerPayload
  | TileLayerPayload
  | AutoLayerPayload
  | IntGridLayerPayload;

/** A placed-Scene-Instance layer inside a Level Scene Asset. */
export interface SceneInstanceLayerPayload {
  kind: "scene_instance";
  id: string;
  name: string;
  layer_kind: SceneInstanceLayerKind;
  order: number;
  instances: SceneInstance[];
}

/** A manually-painted tile layer inside a Level Scene Asset. */
export interface TileLayerPayload {
  kind: "tile";
  id: string;
  name: string;
  order: number;
  tileset_id: string;
  grid: Record<string, { tileset_id: string; local_index: number }>;
  /** Paint generation counter (Rust `TileLayer.generation`). */
  generation?: number;
  /** Width of the tile grid in cells. Optional for backwards compat with
   * layers serialized before the field existed; defaults to 50. */
  grid_width?: number;
  /** Height of the tile grid in cells. Optional for backwards compat;
   * defaults to 50. */
  grid_height?: number;
}

/** An auto-generated tile layer driven by 3x3 pattern rules. */
export interface AutoLayerPayload {
  kind: "auto";
  id: string;
  name: string;
  order: number;
  source_layer_id: string;
  tileset_id: string;
  rules: AutoRulePayload[];
  cached: Record<string, { tileset_id: string; local_index: number }>;
  source_generation: number;
}

/** One auto-tiling rule. */
export interface AutoRulePayload {
  pattern: Pattern3x3Payload;
  output: TileRefPayload[];
  chance?: number;
}

/** A 3x3 neighborhood pattern for auto-tiling. */
export type Pattern3x3Payload = [
  [PatternCell, PatternCell, PatternCell],
  [PatternCell, PatternCell, PatternCell],
  [PatternCell, PatternCell, PatternCell],
];

/** One cell in a 3x3 auto-tiling pattern. */
export type PatternCell = "filled" | "empty" | "any";

/** A semantic IntGrid layer inside a Level Scene Asset (TASK-117). */
export interface IntGridLayerPayload {
  kind: "int_grid";
  id: string;
  name: string;
  order: number;
  /** Internally-tagged schema discriminator (Rust `IntGridSchemaKind`). */
  schema_kind: IntGridSchemaKindPayload;
  /** Sparse cells keyed by `"x,y"` (Rust `IntGridCoord` serde shape). */
  values: Record<string, IntGridCellPayload>;
  generation: number;
  /** Optional external-source identifier (Rust `identifier`). */
  identifier?: string;
  /** Width of the grid in cells. Optional for backwards compat; defaults to 50. */
  grid_width?: number;
  /** Height of the grid in cells. Optional for backwards compat; defaults to 50. */
  grid_height?: number;
}

/** One IntGrid cell: an integer value with an optional string identifier. */
export interface IntGridCellPayload {
  x: number;
  y: number;
  value: number;
  identifier?: string;
}

/** IntGrid schema discriminator as serialized by Rust (`tag = "kind"`). */
export type IntGridSchemaKindPayload =
  { kind: "values" } | { kind: "tile_ref" };

/** A tile reference used in auto-layer rule output. */
export interface TileRefPayload {
  tileset_id: string;
  local_index: number;
}

// ── Runtime Preview Inspector types (runtime-preview-inspector) ───────────

/**
 * Live preview metrics. Updated by Bevy's emit_events and rebuild_preview_world
 * systems. Read by the JS-side inspector via WASM bridge.
 */
export interface PreviewMetrics {
  fps: number;
  frame_time_ms: number;
  rebuild_count: number;
  /** v2: runtime-facing warnings demoted from errors (optional). */
  warnings?: string[];
  /** v2: human-readable cause of the last preview rebuild (optional). */
  last_rebuild_cause?: string;
  /** TASK-571: shared-runtime match outcome wire name (optional). */
  match_outcome?: string;
  /** TASK-571: pickups collected in the current Play session (optional). */
  match_score?: number;
  /** TASK-571: pickups captured by the Play-enter reset (optional). */
  match_total_pickups?: number;
}

/**
 * One entry in the preview entity mapping list. StableId-only on the editor
 * side; no Bevy Entity ID is exposed to JS.
 */
export interface PreviewMappingEntry {
  stable_id: string;
  local_id: string;
  asset_ref: string;
  component_count: number;
}

/**
 * Per-instance provenance detail. Returned by getPreviewProvenance.
 */
export interface PreviewProvenance {
  stable_id: string;
  local_id: string;
  asset_ref: string;
  components: string[];
  is_from_instance: boolean;
  /** §6 causality edges (TASK-356: single causality home in
   * RuntimePreviewInspector). Optional for payloads stored before
   * the field existed. */
  causality_edges?: CausalityEdge[];
}

/** §6 typed provenance link (mirrors editor-model CausalityEdge). */
export interface CausalityEdge {
  edge_kind: "definition" | "instance" | "override" | "logic" | "source";
  target_stable_id: string;
}

async function waitForEngine(): Promise<void> {
  await bridgeReady();
}

/**
 * Default AssetApi backend for the list → open → save flow (TASK-18).
 * The legacy exports below delegate to it; everything else in this
 * module keeps its direct bridge path (inventoried in the TASK-18
 * fake spec header).
 */
const assetApi: AssetApi = createAssetApi({
  ready: waitForEngine,
  // Dynamic-name seam: see logic-graphs.ts — the cast is confined
  // to this adapter boundary (TASK-427 residual).
  call: (name, ...args) =>
    (callBridge as (name: string, ...args: unknown[]) => Promise<unknown>)(
      name,
      ...args,
    ),
});

/**
 * Create a new Scene Asset.
 * @param name - Human-facing name (will be normalized to logical_path)
 * @param role - Asset role (e.g., "actor", "level", "ui")
 * @returns JSON string of SceneAssetCatalogEntry
 */
export async function createSceneAsset(
  name: string,
  role: string,
): Promise<string> {
  await waitForEngine();
  return await raw("create_scene_asset", name, role);
}

/**
 * Rename a Scene Asset (moves the file and updates catalog).
 * @param assetId - The asset's stable ID
 * @param newPath - New logical path (e.g., "characters/player")
 * @returns JSON string of updated SceneAssetCatalogEntry
 */
export async function renameSceneAsset(
  assetId: string,
  newPath: string,
): Promise<string> {
  await waitForEngine();
  return await raw("rename_scene_asset", assetId, newPath);
}

/**
 * Duplicate a Scene Asset.
 * NOTE: This is 1-arity (assetId only) per constraint C-1.
 * No suggested_name parameter - the backend generates a unique name.
 * @param assetId - The source asset's stable ID
 * @returns JSON string of new SceneAssetCatalogEntry
 */
export async function duplicateSceneAsset(assetId: string): Promise<string> {
  await waitForEngine();
  return await raw("duplicate_scene_asset", assetId);
}

/**
 * Delete a Scene Asset (removes file and catalog entry).
 * @param assetId - The asset's stable ID
 */
export async function deleteSceneAsset(assetId: string): Promise<void> {
  await waitForEngine();
  await raw("delete_scene_asset", assetId);
}

/**
 * List Scene Assets, optionally filtered by role.
 * @param roleFilter - Optional role to filter by (e.g., "actor").
 *                      Pass undefined/null for all assets.
 * @returns JSON array of SceneAssetCatalogEntry
 */
export async function listSceneAssets(
  roleFilter?: string,
): Promise<SceneAssetCatalogEntry[]> {
  return assetApi.list(roleFilter);
}

/**
 * Open a Scene Asset for editing (loads body into SCENE_ASSET_DOC).
 * @param assetId - The asset's stable ID
 * @returns JSON string of the asset's document body
 */
export async function openSceneAsset(assetId: string): Promise<string> {
  // Delegates to AssetApi (TASK-18): the document is parsed behind the
  // typed seam (missing id / corrupt body throw typed errors) and
  // re-serialized here to keep the legacy Promise<string> signature.
  const doc = await assetApi.open(assetId);
  return JSON.stringify(doc);
}

/**
 * Close the currently open Scene Asset (drops SCENE_ASSET_DOC, resets log).
 * No file write occurs.
 */
export async function closeSceneAsset(): Promise<void> {
  await raw("close_scene_asset");
}

/**
 * Get the current Scene Asset document JSON.
 * @returns JSON string of the active document
 * @throws if no asset is open
 */
export async function getAssetDocumentJson(): Promise<string> {
  await waitForEngine();
  return await raw("get_asset_document_json");
}

/**
 * Get the Scene Asset catalog as JSON.
 * @returns JSON array of all SceneAssetCatalogEntry
 */
export async function getSceneAssetCatalogJson(): Promise<
  SceneAssetCatalogEntry[]
> {
  await waitForEngine();
  const result = await raw("get_scene_asset_catalog_json");
  return typeof result === "string" ? JSON.parse(result) : result;
}

/**
 * Dispatch an AssetCommand to the active Scene Asset document.
 * @param cmdJson - JSON string of AssetCommand envelope
 * @returns JSON string of AssetCommandResult (inverse + snapshot)
 */
export async function dispatchAssetCommand(cmdJson: string): Promise<string> {
  await waitForEngine();
  return await raw("dispatch_asset_command", cmdJson);
}

/**
 * Undo the last asset command.
 * @returns JSON string of the inverse command
 */
export async function undoAsset(): Promise<string> {
  await waitForEngine();
  return await raw("undo_asset");
}

/**
 * Redo the next asset command.
 * @returns JSON string (empty on success)
 */
export async function redoAsset(): Promise<string> {
  await waitForEngine();
  return await raw("redo_asset");
}

/**
 * Get the current asset operation log state.
 * @returns AssetLogState object with size, can_undo, can_redo, cursor, dirty
 */
export async function getAssetLogState(): Promise<AssetLogState> {
  await waitForEngine();
  const result = await raw("get_asset_log_state");
  return typeof result === "string" ? JSON.parse(result) : result;
}

/**
 * Save the current Scene Asset (body-first, then catalog update).
 * @returns JSON string of the saved path
 */
export async function saveSceneAsset(): Promise<string> {
  return assetApi.save();
}

// ── Scene Instance Types (PR3) ────────────────────────────────────────────────

/**
 * Component override health per ADR-0005 §Overrides, §Versioning and ADR-0009.
 */
export type ComponentOverrideStatus =
  "active" | "orphaned" | "stale" | "conflict";

/**
 * A single non-destructive component field patch on a placed Scene Instance.
 */
export interface ComponentOverride {
  target_local_id: string;
  component_type_id: string;
  field_path: string[];
  value: unknown;
  status: ComponentOverrideStatus;
}

/**
 * A placed use of a Scene Asset: reference + instance components + overrides,
 * NOT a deep clone.
 * Per ADR-0005 §Overrides, §Versioning; ADR-0009; level-design-layers-research.
 */
export interface SceneInstance {
  instance_id: string;
  asset_ref: string;
  asset_version_seen: number;
  id_map: Record<string, string>;
  /** Components owned by this placed occurrence (placement-time data). */
  instance_components: ComponentInstance[];
  component_overrides: ComponentOverride[];
  orphaned_component_overrides: ComponentOverride[];
}

/**
 * Soft-typed Scene Instance Layer category (level-design-layers-research).
 */
export type SceneInstanceLayerKind =
  "actors" | "props" | "spawns" | "triggers" | "collision" | "custom";

/**
 * Read-side summary of a Scene Instance Layer (instances vector is omitted
 * for list-affordance UI; full payload lives on the asset document).
 */
export interface SceneInstanceLayerSummary {
  id: string;
  name: string;
  kind: SceneInstanceLayerKind;
  order: number;
  instances_count: number;
}

/**
 * Result of a scene instance command (place/remove/replace).
 */
export interface SceneInstanceCommandResult {
  inverse: object;
  snapshot: object;
}

// ── Scene Instance Operations (PR3) ──────────────────────────────────────────

/**
 * Place a Scene Asset as a new Scene Instance in the active scene.
 *
 * @param assetId - The asset's stable ID from the catalog
 * @param translationJson - Optional translation as {x: number, y: number}
 * @returns SceneInstanceCommandResult JSON
 */
export async function placeSceneInstance(
  assetId: string,
  translationJson?: { x: number; y: number },
): Promise<SceneInstanceCommandResult> {
  await waitForEngine();
  const result = await raw(
    "place_scene_instance",
    assetId,
    translationJson ? JSON.stringify(translationJson) : null,
  );
  return typeof result === "string" ? JSON.parse(result) : result;
}

/**
 * Remove a Scene Instance from the active scene.
 *
 * @param instanceId - The instance's stable ID
 * @returns SceneInstanceCommandResult JSON
 */
export async function removeSceneInstance(
  instanceId: string,
): Promise<SceneInstanceCommandResult> {
  await waitForEngine();
  const result = await raw("remove_scene_instance", instanceId);
  return typeof result === "string" ? JSON.parse(result) : result;
}

/**
 * Replace the asset of an existing Scene Instance.
 *
 * @param instanceId - The instance's stable ID
 * @param newAssetId - The new asset's stable ID
 * @returns SceneInstanceCommandResult JSON
 */
export async function replaceSceneInstanceAsset(
  instanceId: string,
  newAssetId: string,
): Promise<SceneInstanceCommandResult> {
  await waitForEngine();
  const result = await raw(
    "replace_scene_instance_asset",
    instanceId,
    newAssetId,
  );
  return typeof result === "string" ? JSON.parse(result) : result;
}

/**
 * Get all Scene Instances from the active scene.
 *
 * @returns Map of instance_id → SceneInstance
 */
export async function getSceneInstances(): Promise<
  Record<string, SceneInstance>
> {
  await waitForEngine();
  const result = await raw("get_scene_instances");
  return typeof result === "string" ? JSON.parse(result) : result;
}

// ── Resource definition read-model (TASK-782) ───────────────────────────────

/** Resolution status decided by the Rust domain for a resource definition. */
export type SceneAssetDefinitionStatus =
  "available" | "missing_asset" | "incompatible_role" | "missing_body";

/** Actions the domain allows for a definition status (the UI only labels them). */
export type SceneAssetDefinitionAction =
  | "open_definition"
  | "place_instance"
  | "reassign_asset"
  | "remove_instance"
  | "browse_resources";

/**
 * Read-only definition view for a resource, opened from a Scene Instance or
 * from the scene library. Never mutates the focused asset slot nor the scene.
 */
export interface SceneAssetDefinitionView {
  status: SceneAssetDefinitionStatus;
  asset_ref: string;
  asset_id: string | null;
  logical_path: string;
  role: string | null;
  version: number | null;
  entity_count: number;
  definition: SceneAssetDocument | null;
  allowed_actions: SceneAssetDefinitionAction[];
  reason: string;
}

/**
 * Read the definition read-model for a resource (asset id or logical path).
 * A missing or incompatible resource resolves to a typed status view, so
 * callers keep the scene and explain the allowed action instead of failing.
 */
export async function getSceneAssetDefinition(
  assetRef: string,
): Promise<SceneAssetDefinitionView> {
  await waitForEngine();
  const result = await raw("scene_asset_definition_wasm", assetRef);
  return typeof result === "string" ? JSON.parse(result) : result;
}

/**
 * Read `instance_components` for a given placed `instance_id`.
 * Returns `null` if no instance with that id is loaded.
 */
export async function getInstanceComponents(
  instanceId: string,
): Promise<ComponentInstance[] | null> {
  await waitForEngine();
  const result = await raw("get_instance_components_wasm", instanceId);
  if (result === null || result === undefined) return null;
  return typeof result === "string" ? JSON.parse(result) : result;
}

// ── Override / Resync WASM wrappers ──────────────────────────────────────────

/**
 * Per-field override status index entry.
 * Mirrors Rust `FieldOverrideEntry` from `scene_instance_overrides.rs`.
 */
export interface FieldOverrideEntry {
  local_id: string;
  component_type_id: string;
  field_path: string[];
  status: ComponentOverrideStatus;
}

/**
 * Issue found during override validation.
 * Codes: missing_entity, missing_component, duplicate_field, missing_field, type_conflict.
 */
export interface OverrideIssue {
  code: string;
  patch: ComponentOverride;
  message: string;
}

/**
 * Summary of a resync operation — counts of what happened to overrides.
 */
export interface ResyncReport {
  active: number;
  orphaned: number;
  stale: number;
  conflict: number;
  rebound: number;
}

/**
 * Resolved scene: asset entities with overrides merged in (read-only).
 */
export interface ResolvedEntity {
  local_id: string;
  local_path: string;
  name: string;
  components: ComponentInstance[];
}

export interface ResolvedScene {
  entities: Record<string, ResolvedEntity>;
  id_map: Record<string, string>;
  minted_stable_ids: string[];
  unresolved: ComponentOverride[];
}

/**
 * Validate a SceneInstance's overrides against an asset.
 * @returns Array of OverrideIssue objects (empty if all overrides are valid).
 */
export async function validateOverrides(
  instance: SceneInstance,
  asset: SceneAssetDocument,
): Promise<OverrideIssue[]> {
  await waitForEngine();
  const result = await raw(
    "validate_overrides_wasm",
    JSON.stringify(instance),
    JSON.stringify(asset),
  );
  return typeof result === "string" ? JSON.parse(result) : result;
}

/**
 * Compute effective values: read-only merge of asset + active overrides.
 * @returns ResolvedScene with merged component values.
 */
export async function effectiveValues(
  instance: SceneInstance,
  asset: SceneAssetDocument,
): Promise<ResolvedScene> {
  await waitForEngine();
  const result = await raw(
    "effective_values_wasm",
    JSON.stringify(instance),
    JSON.stringify(asset),
  );
  return typeof result === "string" ? JSON.parse(result) : result;
}

/**
 * Try to rebind an orphaned patch to a new asset.
 * @returns LocalId string if match found, null otherwise.
 */
export async function tryRebind(
  orphanedPatch: ComponentOverride,
  asset: SceneAssetDocument,
): Promise<string | null> {
  await waitForEngine();
  const result = await raw(
    "try_rebind_wasm",
    JSON.stringify(orphanedPatch),
    JSON.stringify(asset),
  );
  const parsed = typeof result === "string" ? JSON.parse(result) : result;
  return parsed === null ? null : parsed;
}

/**
 * Drain accumulated resync reports from the last scene load / replace operation.
 * @returns Array of [instance_id, ResyncReport] tuples.
 */
export async function getResyncReports(): Promise<
  Array<[string, ResyncReport]>
> {
  await waitForEngine();
  const result = await raw("get_resync_reports");
  return typeof result === "string" ? JSON.parse(result) : result;
}

/**
 * Get per-field override status index for a SceneInstance.
 * @param instance - The SceneInstance to index
 * @returns Array of FieldOverrideEntry objects describing each override's status.
 */
export async function overrideFieldStatus(
  instance: SceneInstance,
): Promise<FieldOverrideEntry[]> {
  await waitForEngine();
  const result = await raw(
    "override_field_status_wasm",
    JSON.stringify(instance),
  );
  return typeof result === "string" ? JSON.parse(result) : result;
}

/**
 * Upsert a component override on a Scene Instance.
 * Dispatches `Command::UpsertOverride` through the shared OperationLog.
 *
 * @returns CommandResult JSON (inverse + snapshot).
 */
export async function upsertOverride(
  instanceId: string,
  localId: string,
  typeId: string,
  fieldPath: string[],
  value: unknown,
): Promise<string> {
  await waitForEngine();
  const result = await raw(
    "upsert_override_wasm",
    instanceId,
    localId,
    typeId,
    JSON.stringify(fieldPath),
    JSON.stringify(value),
  );
  return typeof result === "string" ? result : String(result);
}

/**
 * Revert a component override on a Scene Instance.
 * Dispatches `Command::RevertOverride` through the shared OperationLog.
 *
 * @returns CommandResult JSON (inverse + snapshot).
 */
export async function revertOverride(
  instanceId: string,
  localId: string,
  typeId: string,
  fieldPath: string[],
): Promise<string> {
  await waitForEngine();
  const result = await raw(
    "revert_override_wasm",
    instanceId,
    localId,
    typeId,
    JSON.stringify(fieldPath),
  );
  return typeof result === "string" ? result : String(result);
}

// ── Scene Instance Layer WASM wrappers (scene-instance-layer) ─────────────

/**
 * List Scene Instance Layers of a Scene Asset document.
 * @returns Array of layer summaries (id, name, kind, order, instances_count).
 */
export async function listSceneInstanceLayers(
  assetJson: string,
): Promise<SceneInstanceLayerSummary[]> {
  await waitForEngine();
  const result = await raw("list_scene_instance_layers_wasm", assetJson);
  return typeof result === "string" ? JSON.parse(result) : result;
}

/**
 * Create a Scene Instance Layer in the asset document. Returns the updated
 * asset JSON string (caller is responsible for merging it back into editor state).
 * @throws on unknown kind
 */
export async function createSceneInstanceLayer(
  assetJson: string,
  name: string,
  kind: SceneInstanceLayerKind,
): Promise<string> {
  await waitForEngine();
  const result = await raw(
    "create_scene_instance_layer_wasm",
    assetJson,
    name,
    kind,
  );
  if (typeof result === "string") return result;
  // Some WASM error paths return JsValue objects; coerce to string.
  return String(result);
}

/**
 * Delete a Scene Instance Layer by id. Returns the updated asset JSON string.
 * Unknown id is a no-op (the returned asset JSON is unchanged).
 */
export async function deleteSceneInstanceLayer(
  assetJson: string,
  layerId: string,
): Promise<string> {
  await waitForEngine();
  const result = await raw(
    "delete_scene_instance_layer_wasm",
    assetJson,
    layerId,
  );
  return typeof result === "string" ? result : String(result);
}

/**
 * Replace the in-memory Scene Asset document in the backend with the given
 * JSON. Returns no value on success.
 *
 * Used after `createSceneInstanceLayer` or `deleteSceneInstanceLayer` to
 * commit layer mutations back to the backend so the next
 * `saveSceneAsset()` persists them.
 */
export async function setAssetDocumentJson(assetJson: string): Promise<void> {
  await waitForEngine();
  await raw("set_asset_document_wasm", assetJson);
}

// ── Runtime Preview Inspector wrappers (runtime-preview-inspector) ────────

/**
 * Read live preview metrics: fps, frame time in ms, total rebuild count.
 */
export async function getPreviewMetrics(): Promise<PreviewMetrics> {
  await waitForEngine();
  const result = await raw("get_preview_metrics_wasm");
  return typeof result === "string" ? JSON.parse(result) : result;
}

/**
 * Read the preview entity mapping list. StableId-only on the editor side.
 */
export async function getPreviewMapping(): Promise<PreviewMappingEntry[]> {
  await waitForEngine();
  const result = await raw("get_preview_mapping_wasm");
  return typeof result === "string" ? JSON.parse(result) : result;
}

/**
 * Read per-instance provenance detail. Returns `null` if the `stable_id`
 * is not currently projected.
 */
export async function getPreviewProvenance(
  stableId: string,
): Promise<PreviewProvenance | null> {
  await waitForEngine();
  const result = await raw("get_preview_provenance_wasm", stableId);
  if (result === null || result === undefined) return null;
  return typeof result === "string" ? JSON.parse(result) : result;
}

/**
 * TASK-788: per-tick Play inspection snapshot published by the
 * preview world at frame end. All state fields are transient
 * runtime data; `transient`/`persistent` name the split — the
 * authored document, selection, zoom and history are editor-side
 * and a tick never mutates them.
 */
export interface PlayTickInspection {
  attempt: number;
  phase: string;
  paused: boolean;
  tick: number;
  actor: {
    name: string;
    x: number;
    y: number;
    vx: number | null;
    vy: number | null;
    grounded: boolean | null;
    /** TASK-789: authored gravity (world units/s²), synced with
     * `tick` in the same snapshot; null without a profile. */
    gravity?: number | null;
  } | null;
  camera: { x: number; y: number } | null;
  input: {
    left: boolean;
    right: boolean;
    jump: boolean;
    jump_edge_pending: boolean;
  };
  resources: {
    score: number;
    total_pickups: number;
    outcome: string;
    inventory: Record<string, number>;
  };
  transient: string[];
  persistent: string[];
}

/** TASK-788: read the latest per-tick Play inspection snapshot. */
export async function getPlayTickInspection(): Promise<PlayTickInspection | null> {
  await waitForEngine();
  const result = await raw("get_play_tick_inspection_wasm");
  if (result === null || result === undefined || result === "null") return null;
  const parsed = typeof result === "string" ? JSON.parse(result) : result;
  return parsed && typeof parsed === "object" ? parsed : null;
}

/** TASK-788: queue pause/resume for the live attempt (next frame). */
export async function setPlayPaused(paused: boolean): Promise<void> {
  await waitForEngine();
  await raw("set_play_paused_wasm", paused);
}

/** TASK-788: queue exactly one simulation tick while paused. */
export async function stepPlayOnce(): Promise<void> {
  await waitForEngine();
  await raw("request_play_step_wasm");
}

/** TASK-788 AC3: pending runtime deltas (apply-back candidates). */
export async function getRuntimeDeltas(): Promise<unknown[]> {
  await waitForEngine();
  const result = await raw("get_runtime_deltas_wasm");
  if (result === null || result === undefined) return [];
  const parsed = typeof result === "string" ? JSON.parse(result) : result;
  return Array.isArray(parsed) ? parsed : [];
}

/**
 * TASK-788 AC3: cancel the apply-back — drop every pending
 * runtime delta without applying. Returns how many were dropped.
 */
export async function discardRuntimeDeltas(): Promise<number> {
  await waitForEngine();
  const result = await raw("discard_runtime_deltas_wasm");
  const n = typeof result === "string" ? parseInt(result, 10) : Number(result);
  return Number.isFinite(n) ? n : 0;
}

// ── BSN file export (bsn-file-export-research) ──────────────────────────────

/**
 * Export a `SceneAsset` by `asset_id` to `.bsn` text via the editor's
 * `EditorCoreBsnExporter`. Does NOT change the currently-open document.
 * The output is raw `.bsn` syntax suitable for hand-off to a Bevy runtime.
 *
 * @param assetId The `asset_id` of the SceneAsset to export
 * @returns The `.bsn` text as a string
 * @throws if the asset is not found or export fails
 */
export async function exportAssetToBsn(assetId: string): Promise<string> {
  await waitForEngine();
  const result = await await raw("export_asset_to_bsn_wasm", assetId);
  if (typeof result === "string") return result;
  // Safety: coerce any error value to string.
  return String(result);
}

// ── Instance Child ID Parsing ────────────────────────────────────────────────

/**
 * Parse a stable ID like "inst_i001_player" into its instance_id and local_id components.
 * Returns null if the stable ID does not match the scene instance child pattern.
 *
 * TASK-31 AC1: instance ids are minted WITH the "inst_" prefix
 * (`inst_{now:x}` in place_scene_instance) and child stable ids are
 * `{instance_id}_{local_id}`. The returned instance_id therefore keeps
 * the prefix so it matches the instances-map key; previously the bare
 * segment was returned and every `instances[instance_id]` lookup in the
 * Inspector/Hierarchy missed.
 */
export function parseInstanceChild(
  stableId: string,
): { instance_id: string; local_id: string } | null {
  const match = stableId.match(/^inst_([^_]+)_(.*)$/);
  if (!match) return null;
  return { instance_id: `inst_${match[1]}`, local_id: match[2] };
}

// ── Typed wrappers for WASM bridge calls ─────────────────────────────────────

/**
 * Fetch and parse the asset document for a given Scene Instance.
 * Returns the parsed SceneAssetDocument or null if not found.
 */
export async function fetchAssetForInstance(
  instance: SceneInstance,
): Promise<SceneAssetDocument | null> {
  const entries = await listSceneAssets();
  const entry = entries.find(
    (e) =>
      e.logical_path === instance.asset_ref ||
      e.asset_id === instance.asset_ref,
  );
  if (!entry) return null;
  await openSceneAsset(entry.asset_id);
  try {
    const assetJson = await getAssetDocumentJson();
    return typeof assetJson === "string" ? JSON.parse(assetJson) : assetJson;
  } finally {
    // Always close the scene asset handle — even if getAssetDocumentJson throws —
    // to avoid leaking the open resource (COUP-R5-01).
    closeSceneAsset();
  }
}
