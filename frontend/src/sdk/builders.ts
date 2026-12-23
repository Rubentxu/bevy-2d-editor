/**
 * Composable authoring builders (TASK-174) — the SDK "DSL".
 *
 * There is deliberately no new parser and no new language: authoring
 * programs compose these typed builders, group mutations in one
 * batch, then persist the result with a single `EditorSdk.saveScene`
 * call (see `client.ts`). Builders produce exactly the wire DTOs in
 * `types.ts` (derived from `editor-model`), so anything built here is
 * accepted by the TASK-172 CLI unchanged.
 *
 * Batch semantics: a `SceneBuilder` accumulates entities and placed
 * instances and emits one `SceneDocument` via `build()`. Validation
 * that needs the whole batch (duplicate entity/instance ids) runs at
 * build time and throws a discriminated `SdkError` (`invalid_input`).
 */

import { invalidInput } from "./errors.js";
import type {
  Anchor,
  ComponentInstance,
  ComponentOverride,
  ExposedProperty,
  RgbaColor,
  SceneAssetDocument,
  SceneAssetEntity,
  SceneAssetRelationship,
  SceneAssetRole,
  SceneDocument,
  SceneEntity,
  SceneInstance,
  Vec2,
} from "./types.js";

/** Document version written by default; mirrors Rust `SceneDocument::default`. */
export const DEFAULT_SCENE_VERSION = "0.1";

/** Builtin component type ids used by the editor (namespaced, per TASK-15..19). */
export const TRANSFORM_2D_TYPE_ID = "editor.Transform2D";
export const SPRITE_2D_TYPE_ID = "editor.Sprite2D";

/** Convenience constructor for a `Vec2` translation. */
export function vec2(x: number, y: number): Vec2 {
  return { x, y };
}

/** Generic component constructor; field shapes stay schema-owned. */
export function component(
  typeId: string,
  values: Record<string, unknown>,
): ComponentInstance {
  if (typeId.trim() === "") {
    throw invalidInput("component type_id must not be empty");
  }
  return { type_id: typeId, values };
}

/** `editor.Transform2D` with a single `translation` field. */
export function transform2D(translation: Vec2): ComponentInstance {
  return component(TRANSFORM_2D_TYPE_ID, { translation });
}

export interface Sprite2DOptions {
  color?: RgbaColor;
  anchor?: Anchor;
}

/** `editor.Sprite2D` with optional `color` / `anchor` fields. */
export function sprite2D(options: Sprite2DOptions = {}): ComponentInstance {
  const values: Record<string, unknown> = {};
  if (options.color !== undefined) values.color = options.color;
  if (options.anchor !== undefined) values.anchor = options.anchor;
  return component(SPRITE_2D_TYPE_ID, values);
}

/**
 * Fluent entity builder. `build()` emits the wire `SceneEntity`;
 * `local_id` defaults to the StableId mirroring the Rust/test
 * convention, and is omitted from JSON by the store when empty.
 */
export class EntityBuilder {
  readonly #id: string;
  readonly #name: string;
  #localId: string | undefined;
  #parent: string | undefined;
  readonly #components: ComponentInstance[] = [];

  constructor(id: string, name: string) {
    if (id.trim() === "") {
      throw invalidInput("entity id must not be empty");
    }
    if (name.trim() === "") {
      throw invalidInput("entity name must not be empty");
    }
    this.#id = id;
    this.#name = name;
  }

  localId(localId: string): this {
    this.#localId = localId;
    return this;
  }

  /** Nest under `parentId` (a StableId); omit for scene root. */
  parent(parentId: string): this {
    this.#parent = parentId;
    return this;
  }

  component(instance: ComponentInstance): this {
    this.#components.push(instance);
    return this;
  }

  components(instances: ComponentInstance[]): this {
    this.#components.push(...instances);
    return this;
  }

  build(): SceneEntity {
    const entity: SceneEntity = {
      id: this.#id,
      name: this.#name,
      components: [...this.#components],
    };
    const localId = this.#localId ?? this.#id;
    if (localId !== "") entity.local_id = localId;
    if (this.#parent !== undefined) entity.parent = this.#parent;
    return entity;
  }
}

/** Start an entity: `entity("hero", "Hero").component(...).build()`. */
export function entity(id: string, name: string): EntityBuilder {
  return new EntityBuilder(id, name);
}

export interface PlaceInstanceSpec {
  instanceId: string;
  /** Logical path of the Scene Asset being placed (its `asset_ref`). */
  assetRef: string;
  assetVersionSeen?: number;
  idMap?: Record<string, string>;
  instanceComponents?: ComponentInstance[];
  componentOverrides?: ComponentOverride[];
  orphanedComponentOverrides?: ComponentOverride[];
}

/** Build one placed Scene Instance (wire `SceneInstance`). */
export function placeInstance(spec: PlaceInstanceSpec): SceneInstance {
  if (spec.instanceId.trim() === "") {
    throw invalidInput("placeInstance instanceId must not be empty");
  }
  if (spec.assetRef.trim() === "") {
    throw invalidInput("placeInstance assetRef must not be empty");
  }
  const instance: SceneInstance = {
    instance_id: spec.instanceId,
    asset_ref: spec.assetRef,
    asset_version_seen: spec.assetVersionSeen ?? 1,
    id_map: spec.idMap ?? {},
  };
  if (spec.instanceComponents && spec.instanceComponents.length > 0) {
    instance.instance_components = spec.instanceComponents;
  }
  if (spec.componentOverrides && spec.componentOverrides.length > 0) {
    instance.component_overrides = spec.componentOverrides;
  }
  if (
    spec.orphanedComponentOverrides &&
    spec.orphanedComponentOverrides.length > 0
  ) {
    instance.orphaned_component_overrides = spec.orphanedComponentOverrides;
  }
  return instance;
}

export interface AddInstanceSpec extends Omit<PlaceInstanceSpec, "instanceId"> {
  /** Optional; `SceneBuilder` mints `inst_1`, `inst_2`, … when omitted. */
  instanceId?: string;
}

/**
 * Grouped scene authoring: accumulate entities and placed instances,
 * then emit one document. One `build()` + one `saveScene` persists
 * the whole batch through the CLI store.
 */
export class SceneBuilder {
  readonly #sceneId: string;
  readonly #name: string;
  readonly #version: string;
  readonly #entities: SceneEntity[] = [];
  readonly #instances = new Map<string, SceneInstance>();
  #instanceCounter = 0;

  constructor(sceneId: string, name?: string, version = DEFAULT_SCENE_VERSION) {
    if (sceneId.trim() === "") {
      throw invalidInput("scene id must not be empty");
    }
    this.#sceneId = sceneId;
    this.#name = name ?? sceneId;
    this.#version = version;
  }

  entity(builder: EntityBuilder): this;
  entity(dto: SceneEntity): this;
  entity(input: EntityBuilder | SceneEntity): this {
    this.#entities.push(input instanceof EntityBuilder ? input.build() : input);
    return this;
  }

  instance(instance: SceneInstance): this;
  instance(spec: AddInstanceSpec): this;
  instance(input: SceneInstance | AddInstanceSpec): this {
    const placed = "instance_id" in input ? input : this.#mintInstance(input);
    if (this.#instances.has(placed.instance_id)) {
      throw invalidInput(
        `duplicate instance id in scene batch: ${placed.instance_id}`,
      );
    }
    this.#instances.set(placed.instance_id, placed);
    return this;
  }

  #mintInstance(spec: AddInstanceSpec): SceneInstance {
    this.#instanceCounter += 1;
    return placeInstance({
      ...spec,
      instanceId: spec.instanceId ?? `inst_${this.#instanceCounter}`,
    });
  }

  build(): SceneDocument {
    const seen = new Set<string>();
    for (const e of this.#entities) {
      if (seen.has(e.id)) {
        throw invalidInput(`duplicate entity id in scene batch: ${e.id}`);
      }
      seen.add(e.id);
    }
    const doc: SceneDocument = {
      version: this.#version,
      scene_id: this.#sceneId,
      name: this.#name,
      entities: this.#entities.map((e) => ({ ...e })),
    };
    if (this.#instances.size > 0) {
      doc.instances = Object.fromEntries(this.#instances);
    }
    return doc;
  }
}

/** Start a scene batch: `scene("main", "Main").entity(...).instance(...).build()`. */
export function scene(
  sceneId: string,
  name?: string,
  version?: string,
): SceneBuilder {
  return new SceneBuilder(sceneId, name, version);
}

export interface SceneAssetEntitySpec {
  localId: string;
  localPath?: string;
  name: string;
  components?: ComponentInstance[];
}

/**
 * Scene Asset authoring builder. Emits a wire `SceneAssetDocument`;
 * persisting asset documents into a project store is the host
 * application's job (the TASK-172 CLI persists scene documents —
 * see README limits). Placing the asset into a scene is done with
 * `placeInstance({assetRef: <logicalPath>})`.
 */
export class SceneAssetBuilder {
  readonly #assetId: string;
  readonly #logicalPath: string;
  readonly #role: SceneAssetRole;
  readonly #entities: SceneAssetEntity[] = [];
  readonly #relationships: SceneAssetRelationship[] = [];
  readonly #exposed: ExposedProperty[] = [];

  constructor(assetId: string, logicalPath: string, role: SceneAssetRole) {
    if (assetId.trim() === "") {
      throw invalidInput("asset id must not be empty");
    }
    if (logicalPath.trim() === "") {
      throw invalidInput("asset logicalPath must not be empty");
    }
    this.#assetId = assetId;
    this.#logicalPath = logicalPath;
    this.#role = role;
  }

  assetEntity(spec: SceneAssetEntitySpec): this {
    this.#entities.push({
      local_id: spec.localId,
      local_path: spec.localPath ?? spec.localId,
      name: spec.name,
      components: spec.components ?? [],
    });
    return this;
  }

  relationship(relationship: SceneAssetRelationship): this {
    this.#relationships.push(relationship);
    return this;
  }

  expose(property: ExposedProperty): this {
    this.#exposed.push(property);
    return this;
  }

  build(): SceneAssetDocument {
    const seen = new Set<string>();
    for (const e of this.#entities) {
      if (seen.has(e.local_id)) {
        throw invalidInput(`duplicate asset entity local_id: ${e.local_id}`);
      }
      seen.add(e.local_id);
    }
    const doc: SceneAssetDocument = {
      asset_id: this.#assetId,
      logical_path: this.#logicalPath,
      role: this.#role,
      version: 1,
      entities: this.#entities.map((e) => ({ ...e })),
    };
    if (this.#relationships.length > 0)
      doc.relationships = [...this.#relationships];
    if (this.#exposed.length > 0) doc.exposed_properties = [...this.#exposed];
    return doc;
  }
}

/** Start a Scene Asset: `sceneAsset("hero", "actors/hero", "actor")…`. */
export function sceneAsset(
  assetId: string,
  logicalPath: string,
  role: SceneAssetRole,
): SceneAssetBuilder {
  return new SceneAssetBuilder(assetId, logicalPath, role);
}

/** Convenience: a `child` relationship between two asset-local ids. */
export function childRelationship(
  fromLocalId: string,
  toLocalId: string,
): SceneAssetRelationship {
  return { from_local_id: fromLocalId, to_local_id: toLocalId, kind: "child" };
}
