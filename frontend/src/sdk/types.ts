/**
 * Wire types for the TypeScript authoring SDK (TASK-174).
 *
 * Source of truth — every type below is derived from, and must stay
 * aligned with, the Rust contract; do not redefine shapes here:
 * - Scene documents, entities, Vec2/Color/Anchor:
 *   `crates/editor-model/src/document.rs` (serde field names verbatim).
 * - Component instances: `crates/editor-model/src/component.rs`.
 * - Scene instances and overrides:
 *   `crates/editor-model/src/scene_instance.rs`.
 * - Scene asset documents: `crates/editor-model/src/scene_asset.rs`
 *   (roles are `serde(rename_all = "snake_case")`, relationship kind
 *   `Child` serializes as `"child"`, `Custom(s)` as `{custom: s}`).
 * - Capability inventory: `crates/editor-protocol/src/inventory.rs`
 *   and the golden `crates/editor-protocol/capabilities.json`
 *   (statuses are kebab-case).
 * - Logic graphs: `crates/editor-model/src/logic_graph.rs` (node
 *   ids/ports/types are transparent strings; roles are snake_case)
 *   and `logic_operation_log.rs` commands (`PascalCase` `type` tag).
 * - Animation clips: `crates/editor-model/src/animation_clip.rs`
 *   (wire key `loop`, markers omitted when empty).
 * - CLI envelopes and error codes: the output contract documented at
 *   the top of `crates/editor-application/src/bin/editor-scene-cli.rs`
 *   (TASK-172). The SDK consumes that contract through `EditorSdk`;
 *   it never invents a parallel persistence format.
 *
 * Serde behaviors reflected here:
 * - `Entity.local_id` and `Entity.parent` are skipped when empty/none,
 *   hence optional in TS.
 * - `SceneDocument.instances` is skipped when empty, hence optional.
 * - Unknown fields survive round-trips on the Rust side
 *   (`extension_data` flatten, ADR-0046 rule 2), hence the index
 *   signatures: extra fields are preserved, not rejected.
 */

export type JsonValue =
  string | number | boolean | null | JsonValue[] | { [key: string]: JsonValue };

/** Mirrors Rust `Vec2` (`editor-model/src/document.rs`). */
export interface Vec2 {
  x: number;
  y: number;
}

/** Mirrors Rust `Color` (RGBA, components in [0, 1]). */
export interface RgbaColor {
  r: number;
  g: number;
  b: number;
  a: number;
}

/** Mirrors Rust `Anchor` (`serde(rename_all = "PascalCase")`). */
export type Anchor =
  | "Center"
  | "TopLeft"
  | "TopRight"
  | "BottomLeft"
  | "BottomRight"
  | "TopCenter"
  | "BottomCenter"
  | "CenterLeft"
  | "CenterRight";

/**
 * Mirrors Rust `ComponentInstance`. `values` is the serde_json::Value
 * payload: field names and shapes are owned by the component schema.
 */
export interface ComponentInstance {
  type_id: string;
  values: Record<string, unknown>;
  [key: string]: unknown;
}

/** Mirrors Rust `Entity`. `parent` is a StableId when nested. */
export interface SceneEntity {
  id: string;
  local_id?: string;
  name: string;
  parent?: string;
  components: ComponentInstance[];
  [key: string]: unknown;
}

/** Mirrors Rust `ComponentOverrideStatus` (snake_case). */
export type ComponentOverrideStatus =
  "active" | "orphaned" | "stale" | "conflict";

/** Mirrors Rust `ComponentOverride`. */
export interface ComponentOverride {
  target_local_id: string;
  component_type_id: string;
  field_path: string[];
  value: unknown;
  status: ComponentOverrideStatus;
}

/**
 * Mirrors Rust `SceneInstance`: a placed use of a Scene Asset
 * (reference + owned instance components + overrides), not a clone.
 * `asset_ref` is the asset's logical path (`AssetReference` is a
 * transparent string on the wire).
 */
export interface SceneInstance {
  instance_id: string;
  asset_ref: string;
  asset_version_seen: number;
  id_map: Record<string, string>;
  instance_components?: ComponentInstance[];
  component_overrides?: ComponentOverride[];
  orphaned_component_overrides?: ComponentOverride[];
  [key: string]: unknown;
}

/** Mirrors Rust `SceneDocument`, the JSON the TASK-172 CLI stores. */
export interface SceneDocument {
  version: string;
  scene_id: string;
  name: string;
  entities: SceneEntity[];
  /** Placed Scene Instances keyed by instance StableId. */
  instances?: Record<string, SceneInstance>;
  [key: string]: unknown;
}

/** Mirrors Rust `SceneAssetRole` (snake_case). */
export type SceneAssetRole =
  "actor" | "fragment" | "screen" | "level" | "ui" | "effect" | "logic";

/** Mirrors Rust `SceneAssetEntity`. */
export interface SceneAssetEntity {
  local_id: string;
  local_path: string;
  name: string;
  components: ComponentInstance[];
  [key: string]: unknown;
}

/** Mirrors Rust `RelationshipKind` wire shapes. */
export type RelationshipKind = "child" | { custom: string };

/** Mirrors Rust `SceneAssetRelationship`. */
export interface SceneAssetRelationship {
  from_local_id: string;
  to_local_id: string;
  kind: RelationshipKind;
  field_path?: string[];
}

/** Mirrors Rust `ExposedProperty`. */
export interface ExposedProperty {
  name: string;
  target_local_id: string;
  field_path: string[];
  default_value: unknown;
}

/** Mirrors Rust `SceneAssetMetadata` (every field optional). */
export interface SceneAssetMetadata {
  tags?: string;
  created_at?: string;
  updated_at?: string;
  notes?: string;
  [key: string]: unknown;
}

/** Mirrors Rust `SceneAssetDocument`. */
export interface SceneAssetDocument {
  asset_id: string;
  logical_path: string;
  role: SceneAssetRole;
  version: number;
  entities: SceneAssetEntity[];
  relationships?: SceneAssetRelationship[];
  exposed_properties?: ExposedProperty[];
  metadata?: SceneAssetMetadata;
  [key: string]: unknown;
}

/** Mirrors Rust `CapabilityStatus` (kebab-case). */
export type CapabilityStatus = "available" | "ui-only" | "not-implemented";

/** Mirrors Rust `CapabilityEntry` (TASK-171 inventory). */
export interface CapabilityEntry {
  id: string;
  api: string;
  operation: string;
  status: CapabilityStatus;
  adapter: string;
}

/** Mirrors the TASK-171 inventory envelope (`INVENTORY_FILE`). */
export interface CapabilityInventory {
  version: number;
  capabilities: CapabilityEntry[];
}

/**
 * Success envelope shared by the TASK-172 CLI commands
 * (`create`/`save`/`open`/`get`).
 */
export interface CliSceneSummary {
  ok: true;
  command: string;
  path: string;
  /** SHA-256 hex digest of the stored bytes (`content_revision`). */
  revision: string;
  scene_id: string;
  name: string;
  version: string;
  entity_count: number;
  size_bytes: number;
}

/** Summary of one installed kit (TASK-182 `kit-list` / `kit-install`). */
export interface CliKitSummary {
  id: string;
  version: string;
  format_version: number;
  required_domain_version: string;
}

/** `kit-install` success envelope. */
export interface CliKitInstallResult extends CliKitSummary {
  ok: true;
  command: "kit-install";
}

/** `kit-list` success envelope. */
export interface CliKitListResult {
  ok: true;
  command: "kit-list";
  count: number;
  kits: CliKitSummary[];
}

/** `kit-uninstall` success envelope. */
export interface CliKitUninstallResult {
  ok: true;
  command: "kit-uninstall";
  id: string;
}

/** Declared budget of one generator run (TASK-215). */
export interface CliGeneratorBudget {
  timeout_ms: number;
  max_output_bytes: number;
}

/** Permissions a generator manifest declares (TASK-215). */
export interface CliGeneratorPermissions {
  network: boolean;
  write_assets: boolean;
}

/** Summary of one installed generator (TASK-215 `generator-list`). */
export interface CliGeneratorSummary {
  id: string;
  version: string;
  algorithm_version: number;
  class: "native" | "sandbox";
  entry: string;
  seed_sensitive: boolean;
  budget: CliGeneratorBudget;
  permissions: CliGeneratorPermissions;
}

/** `generator-list` success envelope. */
export interface CliGeneratorListResult {
  ok: true;
  command: "generator-list";
  count: number;
  generators: CliGeneratorSummary[];
}

/** `generator-describe` success envelope: summary plus schema. */
export interface CliGeneratorDescribeResult {
  ok: true;
  command: "generator-describe";
  generator: CliGeneratorSummary & {
    grants: CliGeneratorPermissions;
    parameters_schema: Record<string, unknown>;
  };
}

/** `generator-install` success envelope. */
export interface CliGeneratorInstallResult {
  ok: true;
  command: "generator-install";
  generator: CliGeneratorSummary;
}

/** `generator-uninstall` success envelope. */
export interface CliGeneratorUninstallResult {
  ok: true;
  command: "generator-uninstall";
  id: string;
  affected_derivative_ids: string[];
}

/** `open` success envelope: summary plus the full document. */
export interface CliOpenResult extends CliSceneSummary {
  command: "open";
  scene: SceneDocument;
}

/** `list` success envelope. */
export interface CliListResult {
  ok: true;
  command: "list";
  prefix: string;
  count: number;
  entries: Array<{ path: string; size_bytes: number; modified_ms: number }>;
}

/**
 * `entity-create`/`entity-rename`/`entity-delete`/`entity-reparent`
 * success envelope (TASK-192): scene summary plus the affected entity.
 */
export interface CliEntityResult extends CliSceneSummary {
  command: string;
  entity: SceneEntity;
}

/** `entity-get` success envelope (TASK-192). */
export interface CliEntityGetResult {
  ok: true;
  command: "entity-get";
  path: string;
  entity: SceneEntity;
}

/** One `entity-list` summary row (TASK-192). */
export interface CliEntitySummary {
  entity_id: string;
  name: string;
  parent: string | null;
  component_type_ids: string[];
}

/** `entity-list` success envelope (TASK-192). */
export interface CliEntityListResult {
  ok: true;
  command: "entity-list";
  path: string;
  count: number;
  entities: CliEntitySummary[];
}

/** `component-add` success envelope (TASK-192). */
export interface CliComponentAddResult extends CliSceneSummary {
  command: "component-add";
  component: ComponentInstance;
}

/** `component-remove` success envelope (TASK-192). `removed: false` mirrors the GUI no-op. */
export interface CliComponentRemoveResult extends CliSceneSummary {
  command: "component-remove";
  removed: boolean;
}

/** `component-set-field` success envelope (TASK-192). */
export interface CliSetFieldResult extends CliSceneSummary {
  command: "component-set-field";
  old_value: unknown;
}

/** `component-set-field-multiple` success envelope (TASK-192). */
export interface CliSetFieldMultipleResult extends CliSceneSummary {
  command: "component-set-field-multiple";
  updated_count: number;
}

/** Minimal component schema row (`schemas-list`, TASK-192). */
export interface ComponentSchemaSummary {
  type_id: string;
  display_name: string;
  [key: string]: unknown;
}

/** `schemas-list` success envelope (TASK-192). */
export interface CliSchemasListResult {
  ok: true;
  command: "schemas-list";
  count: number;
  schemas: ComponentSchemaSummary[];
}

/** `instance-place`/`instance-remove` success envelope (TASK-192). */
export interface CliInstanceResult extends CliSceneSummary {
  command: string;
  instance: SceneInstance;
}

/** `asset-import` success envelope (TASK-192), mirroring bridge `AssetFile`. */
export interface CliAssetFileInfo {
  id: string;
  path: string;
  name: string;
  kind: string;
  mime_type: string;
  size_bytes: number;
}

/** `asset-import` success envelope (TASK-192). */
export interface CliAssetFileResult extends CliAssetFileInfo {
  ok: true;
  command: "asset-import";
}

/** Identity fields shared by Scene Asset results (TASK-192). */
export interface CliSceneAssetInfo {
  asset_id: string;
  logical_path: string;
  path: string;
  revision: string;
  role: SceneAssetRole;
  version: number;
  entity_count: number;
  size_bytes: number;
}

/** `asset-create`/`asset-paint-tile`/`asset-erase-tile` envelope (TASK-192). */
export interface CliSceneAssetResult extends CliSceneAssetInfo {
  ok: true;
  command: string;
}

/** `asset-open` success envelope (TASK-192). */
export interface CliSceneAssetOpenResult extends CliSceneAssetInfo {
  ok: true;
  command: "asset-open";
  asset: SceneAssetDocument;
}

/** `asset-add-entity` success envelope (TASK-192). */
export interface CliAssetAddEntityResult extends CliSceneAssetInfo {
  ok: true;
  command: "asset-add-entity";
  entity: SceneAssetEntity;
}

/** One `asset-list` row (TASK-192). */
export interface CliSceneAssetCatalogRow {
  asset_id: string;
  logical_path: string;
  role: SceneAssetRole;
  current_version: number;
}

/** `asset-list` success envelope (TASK-192). */
export interface CliSceneAssetListResult {
  ok: true;
  command: "asset-list";
  count: number;
  assets: CliSceneAssetCatalogRow[];
}

/** Mirrors Rust `LogicNodeRole` (snake_case). */
export type LogicNodeRole = "sensor" | "controller" | "actuator";

/** Mirrors Rust `LogicNode` (`crates/editor-model/src/logic_graph.rs`). */
export interface LogicNode {
  node_id: string;
  role: LogicNodeRole;
  node_type_id: string;
  field_values: unknown;
  controller_id?: string;
  [key: string]: unknown;
}

/** Mirrors Rust `LogicEdge`. */
export interface LogicEdge {
  from_node: string;
  from_port: string;
  to_node: string;
  to_port: string;
}

/** Mirrors Rust `LogicGraphAsset`. */
export interface LogicGraphAsset {
  asset_id: string;
  logical_path: string;
  version: number;
  builtin?: boolean;
  nodes: LogicNode[];
  edges: LogicEdge[];
  [key: string]: unknown;
}

/**
 * Mirrors Rust `LogicCommand` (`logic_operation_log.rs`):
 * `{"type": "AddNode", ...}` tagged objects. Mutating logic
 * operations return the model's mechanical inverse in this shape;
 * applying inverses in reverse order via `logic-apply` is the
 * native undo replay.
 */
export type LogicCommand =
  | {
      type: "AddNode";
      node_id: string;
      role: LogicNodeRole;
      node_type_id: string;
      field_values?: unknown;
      controller_id?: string | null;
    }
  | { type: "RemoveNode"; node_id: string }
  | {
      type: "ConnectPorts";
      from_node: string;
      from_port: string;
      to_node: string;
      to_port: string;
    }
  | {
      type: "DisconnectPorts";
      from_node: string;
      from_port: string;
      to_node: string;
      to_port: string;
    }
  | {
      type: "SetNodeField";
      node_id: string;
      field_path: string[];
      value: unknown;
    }
  | { type: "Batch"; label: string; commands: LogicCommand[] };

/** Mirrors Rust `PortSpec` (value types are snake_case). */
export interface LogicPortSpec {
  port_id: string;
  value_type: "bool" | "float" | "vec2" | "entity_ref" | "action";
  display_name: string;
}

/** Mirrors Rust `NodeDescriptor`. */
export interface LogicNodeDescriptor {
  node_type_id: string;
  role: LogicNodeRole;
  display_name: string;
  category: string;
  inputs: LogicPortSpec[];
  outputs: LogicPortSpec[];
}

/** Mirrors Rust `LogicValidationIssue` (codes are kebab-case). */
export interface LogicValidationIssue {
  code: string;
  asset_id: string;
  message: string;
  affected_node_ids: string[];
}

/** Mirrors Rust `AtlasRect` (frame rectangle inside an atlas). */
export interface AtlasRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Mirrors Rust `AnimationMarker` (TASK-60 timed clip marker). */
export interface AnimationMarker {
  name: string;
  elapsed_ms: number;
}

/**
 * Mirrors Rust `AnimationClip`: wire key `loop` (not `loop_`).
 * `atlas` is omitted when empty; `markers` when there are none.
 */
export interface AnimationClip {
  name: string;
  atlas?: string;
  frames: AtlasRect[];
  frame_duration_ms: number;
  loop: boolean;
  markers?: AnimationMarker[];
  [key: string]: unknown;
}

/** Identity fields shared by Logic Graph results (TASK-193). */
export interface CliLogicGraphInfo {
  asset_id: string;
  logical_path: string;
  path: string;
  revision: string;
  version: number;
  builtin: boolean;
  node_count: number;
  edge_count: number;
  size_bytes: number;
}

/** `logic-create` success envelope (TASK-193). */
export interface CliLogicCreateResult extends CliLogicGraphInfo {
  ok: true;
  command: "logic-create";
}

/** `logic-open` success envelope (TASK-193). */
export interface CliLogicOpenResult extends CliLogicGraphInfo {
  ok: true;
  command: "logic-open";
  graph: LogicGraphAsset;
}

/** One `logic-list` row (TASK-193). */
export interface CliLogicCatalogRow {
  asset_id: string;
  logical_path: string;
  current_version: number;
  builtin: boolean;
}

/** `logic-list` success envelope (TASK-193). */
export interface CliLogicListResult {
  ok: true;
  command: "logic-list";
  count: number;
  graphs: CliLogicCatalogRow[];
}

/** `logic-node-types` success envelope (TASK-193). */
export interface CliLogicNodeTypesResult {
  ok: true;
  command: "logic-node-types";
  count: number;
  node_types: LogicNodeDescriptor[];
}

/** `logic-validate` success envelope (TASK-193). */
export interface CliLogicValidateResult {
  ok: true;
  command: "logic-validate";
  logical_path: string;
  valid: boolean;
  issues: LogicValidationIssue[];
}

/** `logic-add-node` success envelope (TASK-193), with inverse for undo replay. */
export interface CliLogicAddNodeResult extends CliLogicGraphInfo {
  ok: true;
  command: "logic-add-node";
  node: LogicNode;
  inverse: LogicCommand;
}

/** `logic-remove-node` success envelope (TASK-193). */
export interface CliLogicRemoveNodeResult extends CliLogicGraphInfo {
  ok: true;
  command: "logic-remove-node";
  removed_node: LogicNode;
  inverse: LogicCommand;
}

/** `logic-set-node-field` success envelope (TASK-193). */
export interface CliLogicSetNodeFieldResult extends CliLogicGraphInfo {
  ok: true;
  command: "logic-set-node-field";
  old_value: unknown;
  inverse: LogicCommand;
}

/** `logic-connect`/`logic-apply` success envelope (TASK-193). */
export interface CliLogicCommandResult extends CliLogicGraphInfo {
  ok: true;
  command: string;
  inverse: LogicCommand;
}

/** `logic-disconnect` success envelope (TASK-193). */
export interface CliLogicDisconnectResult extends CliLogicGraphInfo {
  ok: true;
  command: "logic-disconnect";
  removed: boolean;
  inverse: LogicCommand;
}

/** `logic-bind` success envelope (TASK-193): scene summary plus bind component. */
export interface CliLogicBindResult extends CliSceneSummary {
  command: "logic-bind";
  component: ComponentInstance;
  previous_component: ComponentInstance | null;
}

/** `logic-unbind` success envelope (TASK-193). */
export interface CliLogicUnbindResult extends CliSceneSummary {
  command: "logic-unbind";
  removed_components: ComponentInstance[];
}

/** `anim-clip-upsert` success envelope (TASK-193). */
export interface CliAnimClipUpsertResult extends CliSceneSummary {
  command: "anim-clip-upsert";
  clip: AnimationClip;
  previous_clip: AnimationClip | null;
}

/** `anim-clip-remove` success envelope (TASK-193; cascaded unlink TASK-419). */
export interface CliAnimClipRemoveResult extends CliSceneSummary {
  command: "anim-clip-remove";
  /** The removed clip definition (undo payload: re-upsert it). */
  clip: AnimationClip;
  /** Entities unbound from the clip in the same mutation. */
  linked_entities: string[];
  /** Scene instances unbound from the clip in the same mutation. */
  linked_instances: string[];
  /**
   * Per linked entity: `clip_auto_play` before deletion (`null` =
   * key absent). Undo payload with `clip`: re-assign each linked
   * entity the clip with this auto-play value.
   */
  previous_autoplays: Record<string, boolean | null>;
}

/** `anim-clip-rename` success envelope (TASK-193; bindings report TASK-412). */
export interface CliAnimClipRenameResult extends CliSceneSummary {
  command: "anim-clip-rename";
  renamed: boolean;
  /** Canonical (trimmed) clip name after the rename. */
  clip: string;
  /** Entities whose Sprite2D clip binding was updated. */
  linked_entities: string[];
  /** Scene instances whose Sprite2D clip bindings were updated. */
  linked_instances: string[];
}

/** `anim-clip-list` success envelope (TASK-193). */
export interface CliAnimClipListResult {
  ok: true;
  command: "anim-clip-list";
  path: string;
  count: number;
  clips: AnimationClip[];
}

/** `anim-marker-add`/`anim-marker-remove` success envelope (TASK-193). */
export interface CliAnimMarkerResult extends CliSceneSummary {
  command: string;
  clip: AnimationClip;
}

/** `anim-assign` success envelope (TASK-193; auto-play TASK-419). */
export interface CliAnimAssignResult extends CliSceneSummary {
  command: "anim-assign";
  previous_clip: string | null;
  /** `clip_auto_play` before the operation (`null` = key absent). */
  previous_clip_auto_play: boolean | null;
  clip: string | null;
  /** Auto-play written by the operation (`null` on clear). */
  clip_auto_play: boolean | null;
}

/**
 * Held keys for runtime ticks (TASK-194), mirroring Rust
 * `gameplay_runtime::TickInput`: `true` holds the key for the whole
 * tick; every unlisted key is released.
 */
export interface TickInputState {
  left?: boolean;
  right?: boolean;
  jump?: boolean;
}

/** One named entity in a runtime snapshot (TASK-194). */
export interface RuntimeEntitySnapshot {
  name: string;
  translation: [number, number, number];
  enemy_direction: number | null;
}

/** Simulation state of one launched runtime session (TASK-194). */
export interface RuntimeSnapshot {
  session_id: string;
  scene_path: string;
  tick_count: number;
  run_id: string;
  scene_revision: string;
  entities: RuntimeEntitySnapshot[];
}

/** `runtime.launch` result (TASK-194). */
export interface RuntimeLaunchResult {
  session_id: string;
  entity_count: number;
  snapshot: RuntimeSnapshot;
}

/** `runtime.step` result (TASK-194). */
export interface RuntimeStepResult {
  snapshot: RuntimeSnapshot;
}

/** `runtime.run` result (TASK-194): `cancelled` is true when a
 * `runtime.cancel` stopped the run before `ticks_requested`. */
export interface RuntimeRunResult {
  ticks_requested: number;
  ticks_executed: number;
  cancelled: boolean;
  snapshot: RuntimeSnapshot;
}

/** `runtime.export` result (TASK-194): the generated Rust source
 * file written to `output_path`, verified by re-reading its hash. */
export interface RuntimeExportResult {
  output_path: string;
  size_bytes: number;
  sha256: string;
  entity_count: number;
  warnings: string[];
}

/**
 * Failure envelope printed on stderr by the TASK-172 CLI:
 * `{"ok": false, "command": ..., "error": {"code", "message", ...}}`.
 * `expected_revision`/`actual_revision` appear on revision conflicts.
 */
export interface CliErrorEnvelope {
  ok: false;
  command: string;
  error: {
    code: string;
    message: string;
    expected_revision?: string;
    actual_revision?: string | null;
  };
}
