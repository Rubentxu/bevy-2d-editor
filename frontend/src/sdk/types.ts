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
