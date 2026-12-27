/**
 * `EditorSdk` — transport-agnostic client over the TASK-172 scene CLI
 * (TASK-174).
 *
 * The SDK speaks to the existing `editor-scene-cli` binary contract
 * (JSON envelope on stdout, structured error envelope + exit codes on
 * failure); no new server and no new persistence format. Any
 * transport that can run an argv array and materialize a JSON file
 * for `save --from` can back the client — `cli-transport.ts` provides
 * the Node.js spawn transport used outside the browser.
 *
 * Capability discovery goes through the TASK-171 inventory
 * (`capabilities` command): `availableOperations()` filters it so
 * authoring programs only call operations that have a working
 * adapter, per the inventory's own consumer guidance.
 */

import { SdkError, sdkErrorFromCliFailure } from "./errors.js";
import type {
  CapabilityEntry,
  CapabilityInventory,
  CliAssetAddEntityResult,
  CliAssetFileResult,
  CliComponentAddResult,
  CliComponentRemoveResult,
  CliEntityGetResult,
  CliEntityListResult,
  CliEntityResult,
  CliAnimAssignResult,
  CliAnimClipListResult,
  CliAnimClipRemoveResult,
  CliAnimClipRenameResult,
  CliAnimClipUpsertResult,
  CliAnimMarkerResult,
  CliInstanceResult,
  CliKitInstallResult,
  CliKitListResult,
  CliKitUninstallResult,
  CliGeneratorDescribeResult,
  CliGeneratorInstallResult,
  CliGeneratorListResult,
  CliGeneratorUninstallResult,
  CliListResult,
  CliLogicAddNodeResult,
  CliLogicBindResult,
  CliLogicCommandResult,
  CliLogicCreateResult,
  CliLogicDisconnectResult,
  CliLogicListResult,
  CliLogicNodeTypesResult,
  CliLogicOpenResult,
  CliLogicRemoveNodeResult,
  CliLogicSetNodeFieldResult,
  CliLogicUnbindResult,
  CliLogicValidateResult,
  CliOpenResult,
  CliSceneAssetListResult,
  CliSceneAssetOpenResult,
  CliSceneAssetResult,
  CliSceneSummary,
  CliSchemasListResult,
  CliSetFieldMultipleResult,
  CliSetFieldResult,
  AnimationClip,
  ComponentInstance,
  LogicCommand,
  RuntimeExportResult,
  RuntimeLaunchResult,
  RuntimeRunResult,
  RuntimeSnapshot,
  RuntimeStepResult,
  SceneAssetRole,
  SceneDocument,
  TickInputState,
  Vec2,
} from "./types.js";

/** Result of one CLI invocation, as reported by a transport. */
export interface CliRunResult {
  exitCode: number;
  stdout: string;
  stderr: string;
}

/**
 * Minimal surface a transport must provide. `run` executes the CLI
 * with the given arguments (the binary path itself is the
 * transport's concern). `writeSceneFile` materializes a scene
 * document as a readable JSON file for `save --from` and returns its
 * path.
 */
export interface CliTransport {
  run(args: string[]): Promise<CliRunResult>;
  writeSceneFile(document: SceneDocument): Promise<string>;
  /**
   * Stateful method channel (TASK-194): the persistent transport
   * forwards `runtime.*` calls to its long-lived server. Short
   * transports leave this undefined and the runtime operations fail
   * with a `transport` error — a runtime session cannot survive
   * spawn-per-operation.
   */
  request?(
    method: string,
    params: Record<string, unknown>,
    timeoutMs?: number,
  ): Promise<unknown>;
  /** Release transport resources (persistent server shutdown). */
  dispose?(): Promise<void>;
  /**
   * Check that the native binary behind this transport is version-
   * compatible with this SDK — exact `@bevy2d/editor-sdk` version
   * match (TASK-527). The Node transports (`cli-transport`,
   * `persistent-transport`, `mcp-transport`) implement it via a
   * `--version` probe or the MCP `initialize` handshake and throw
   * `incompatible_version` on mismatch; transports without a local
   * binary (e.g. the Code Mode bridge) leave it undefined. Node
   * transports also enforce it lazily before their first operation,
   * so calling this is an explicit early check, not a requirement.
   */
  validate?(): Promise<void>;
}

export interface EditorSdkOptions {
  /** Project directory passed to the CLI as `--project-dir`. */
  projectDir: string;
  transport: CliTransport;
}

export interface CreateSceneOptions {
  /** Logical store path, e.g. `scenes/main.scene.json`. */
  path: string;
  sceneId: string;
  name?: string;
}

export interface SaveSceneOptions {
  path: string;
  document: SceneDocument;
  /**
   * Optimistic-concurrency guard: when set, the CLI refuses the
   * write (revision_conflict) unless the stored scene still has this
   * SHA-256 revision (as reported by `createScene`/`openScene`).
   */
  expectedRevision?: string;
}

/** Shared options of the TASK-192 scene authoring operations. */
export interface AuthoringSceneOptions {
  /** Logical store path of the scene document. */
  path: string;
  /**
   * Optimistic-concurrency guard. When omitted, the service guards
   * the write with the revision it reads at operation start, so a
   * concurrent change is a `revision_conflict`, never an overwrite.
   */
  expectedRevision?: string;
}

export interface CreateEntityOptions extends AuthoringSceneOptions {
  id: string;
  name: string;
  /** Component instances to attach at creation (defaults materialize). */
  components?: ComponentInstance[];
}

export interface RenameEntityOptions extends AuthoringSceneOptions {
  id: string;
  newName: string;
}

export interface EntityIdOptions extends AuthoringSceneOptions {
  id: string;
}

export interface ReparentEntityOptions extends AuthoringSceneOptions {
  id: string;
  /** New parent entity id; `null` (or omitted) moves to the scene root. */
  newParentId?: string | null;
}

export interface AddComponentOptions extends AuthoringSceneOptions {
  entityId: string;
  typeId: string;
  /** Component field values; schema defaults fill absent keys. */
  values?: Record<string, unknown>;
}

export interface RemoveComponentOptions extends AuthoringSceneOptions {
  entityId: string;
  typeId: string;
}

export interface SetComponentFieldOptions extends AuthoringSceneOptions {
  entityId: string;
  typeId: string;
  /** Dotted field path, e.g. `translation.x` or `material_preset`. */
  fieldPath: string;
  value: unknown;
}

export interface SetComponentFieldMultipleOptions extends AuthoringSceneOptions {
  entityIds: string[];
  typeId: string;
  fieldPath: string;
  value: unknown;
}

export interface PlaceInstanceOptions extends AuthoringSceneOptions {
  /** Logical path of the Scene Asset to place. */
  assetRef: string;
  /** Optional placement translation (`editor.Transform2D` instance component). */
  translation?: Vec2;
}

export interface ImportAssetFileOptions {
  /** Existing file readable by the CLI process (local transports). */
  fromPath: string;
  /** In-project asset name, e.g. `hero.png`. */
  name: string;
  /** MIME type, e.g. `image/png` (texture types only, GUI parity). */
  mimeType: string;
}

export interface CreateSceneAssetOptions {
  /** Logical path, e.g. `characters/hero`. */
  logicalPath: string;
  /** GUI create roles: actor|fragment|screen|level|ui|effect. */
  role: Exclude<SceneAssetRole, "logic">;
}

export interface AddSceneAssetEntityOptions {
  logicalPath: string;
  localId: string;
  name: string;
  localPath?: string;
  components?: ComponentInstance[];
  /** Guard against the Scene Asset body's current revision. */
  expectedRevision?: string;
}

export interface CreateTileLayerOptions {
  logicalPath: string;
  layerId: string;
  name: string;
  tilesetId: string;
  gridWidth?: number;
  gridHeight?: number;
  expectedRevision?: string;
}

export interface PaintTileOptions {
  logicalPath: string;
  layerId: string;
  x: number;
  y: number;
  tilesetId: string;
  localIndex: number;
  expectedRevision?: string;
}

export interface EraseTileOptions {
  logicalPath: string;
  layerId: string;
  x: number;
  y: number;
  expectedRevision?: string;
}

export interface LogicGraphOptions {
  /** Logical path, e.g. `logic/jump` (body: `logic_graphs/<path>.logic.json`). */
  logicalPath: string;
  /** Guard against the Logic Graph body's current revision. */
  expectedRevision?: string;
}

export interface AddLogicNodeOptions extends LogicGraphOptions {
  nodeId: string;
  /** Built-in node type id, e.g. `sensor.key_pressed` (see `listLogicNodeTypes`). */
  nodeTypeId: string;
  /** Per-node field values read by the evaluator (default `{}`). */
  fieldValues?: unknown;
  /** Required for `rust-controller` nodes. */
  controllerId?: string;
}

export interface LogicNodeOptions extends LogicGraphOptions {
  nodeId: string;
}

export interface SetLogicNodeFieldOptions extends LogicGraphOptions {
  nodeId: string;
  /** Dotted field path inside `field_values`, e.g. `key`. */
  fieldPath: string;
  value: unknown;
}

export interface LogicConnectOptions extends LogicGraphOptions {
  fromNode: string;
  fromPort: string;
  toNode: string;
  toPort: string;
}

export interface BindLogicOptions extends AuthoringSceneOptions {
  entityId: string;
  /** Logical path of the Logic Graph body to bind. */
  logicalPath: string;
}

export interface AnimClipOptions extends AuthoringSceneOptions {
  clip: AnimationClip;
}

export interface AnimClipNameOptions extends AuthoringSceneOptions {
  name: string;
}

export interface AnimMarkerOptions extends AuthoringSceneOptions {
  clipName: string;
  markerName: string;
  /** Required on add; ignored on remove. */
  elapsedMs?: number;
}

export interface AssignAnimClipOptions extends AuthoringSceneOptions {
  entityId: string;
  /** Clip to assign to the entity's Sprite2D; `null`/omitted clears it. */
  clipName?: string | null;
  /**
   * Written as `clip_auto_play` together with the clip (TASK-419).
   * Omitted = the CLI default (`true`, the preview runtime's
   * absent-key default). Ignored on clear, which removes both keys.
   */
  autoPlay?: boolean;
}

export class EditorSdk {
  readonly #projectDir: string;
  readonly #transport: CliTransport;

  constructor(options: EditorSdkOptions) {
    this.#projectDir = options.projectDir;
    this.#transport = options.transport;
  }

  /**
   * Verify the transport's native binary is the exact release this
   * SDK belongs to (TASK-527); throws `incompatible_version` naming
   * both versions on mismatch. No-op when the transport has no
   * local binary to check. Node transports enforce the same gate
   * lazily before their first operation regardless of this call.
   */
  async validateCompatibility(): Promise<void> {
    await this.#transport.validate?.();
  }

  /** The TASK-171 capability inventory, verbatim from the CLI. */
  async capabilities(): Promise<CapabilityInventory> {
    const raw = await this.#runJson<CapabilityInventory>(
      ["capabilities"],
      "capabilities",
    );
    return raw;
  }

  /** Inventory entries with a working adapter today (`status: "available"`). */
  async availableOperations(): Promise<CapabilityEntry[]> {
    const inventory = await this.capabilities();
    return inventory.capabilities.filter((c) => c.status === "available");
  }

  async createScene(options: CreateSceneOptions): Promise<CliSceneSummary> {
    const args = [
      "create",
      "--project-dir",
      this.#projectDir,
      "--path",
      options.path,
      "--scene-id",
      options.sceneId,
    ];
    if (options.name !== undefined) args.push("--name", options.name);
    return this.#runJson<CliSceneSummary>(args, "create");
  }

  async saveScene(options: SaveSceneOptions): Promise<CliSceneSummary> {
    const from = await this.#transport.writeSceneFile(options.document);
    const args = [
      "save",
      "--project-dir",
      this.#projectDir,
      "--path",
      options.path,
      "--from",
      from,
    ];
    if (options.expectedRevision !== undefined) {
      args.push("--expected-revision", options.expectedRevision);
    }
    return this.#runJson<CliSceneSummary>(args, "save");
  }

  async openScene(path: string): Promise<CliOpenResult> {
    return this.#runJson<CliOpenResult>(
      ["open", "--project-dir", this.#projectDir, "--path", path],
      "open",
    );
  }

  async getScene(path: string): Promise<CliSceneSummary> {
    return this.#runJson<CliSceneSummary>(
      ["get", "--project-dir", this.#projectDir, "--path", path],
      "get",
    );
  }

  /**
   * Install a kit package from a directory (holding `kit.json`) or a
   * manifest file located inside the project directory (TASK-182).
   * Incompatible kits fail with kind `incompatible_kit`; a source
   * outside the project dir fails with `permission_denied`. Neither
   * failure installs anything.
   */
  async installKit(from: string): Promise<CliKitInstallResult> {
    return this.#runJson<CliKitInstallResult>(
      ["kit-install", "--project-dir", this.#projectDir, "--from", from],
      "kit-install",
    );
  }

  /** Kits installed in this project (TASK-182). */
  async listKits(): Promise<CliKitListResult> {
    return this.#runJson<CliKitListResult>(
      ["kit-list", "--project-dir", this.#projectDir],
      "kit-list",
    );
  }

  /** Uninstall a kit by id; project documents stay untouched (TASK-182). */
  async uninstallKit(id: string): Promise<CliKitUninstallResult> {
    return this.#runJson<CliKitUninstallResult>(
      ["kit-uninstall", "--project-dir", this.#projectDir, "--id", id],
      "kit-uninstall",
    );
  }

  /**
   * Install a procedural generator package from a directory inside
   * the project dir holding `generator.json` (TASK-215). Declared
   * permissions must be granted via the options or the install is
   * denied with `permission_denied` and nothing is installed.
   */
  async installGenerator(
    from: string,
    options: { grantNetwork?: boolean; grantWriteAssets?: boolean } = {},
  ): Promise<CliGeneratorInstallResult> {
    const args = [
      "generator-install",
      "--project-dir",
      this.#projectDir,
      "--from",
      from,
    ];
    if (options.grantNetwork) args.push("--grant-network");
    if (options.grantWriteAssets) args.push("--grant-write-assets");
    return this.#runJson<CliGeneratorInstallResult>(args, "generator-install");
  }

  /** Generators installed in this project (TASK-215 discovery). */
  async listGenerators(): Promise<CliGeneratorListResult> {
    return this.#runJson<CliGeneratorListResult>(
      ["generator-list", "--project-dir", this.#projectDir],
      "generator-list",
    );
  }

  /** One installed generator with its parameter schema (TASK-215). */
  async describeGenerator(id: string): Promise<CliGeneratorDescribeResult> {
    return this.#runJson<CliGeneratorDescribeResult>(
      ["generator-describe", "--project-dir", this.#projectDir, "--id", id],
      "generator-describe",
    );
  }

  /**
   * Uninstall a generator by id (TASK-215). Published candidates
   * remain intact; the generator stops being discoverable/executable.
   */
  async uninstallGenerator(id: string): Promise<CliGeneratorUninstallResult> {
    return this.#runJson<CliGeneratorUninstallResult>(
      ["generator-uninstall", "--project-dir", this.#projectDir, "--id", id],
      "generator-uninstall",
    );
  }

  // ── TASK-192 semantic authoring operations ──────────────────────
  // One typed operation per CLI command; the service owns the
  // document. `expectedRevision` is forwarded when supplied; when
  // omitted the service guards with the revision it reads.

  async createEntity(options: CreateEntityOptions): Promise<CliEntityResult> {
    const args = this.#authoringArgs("entity-create", options);
    args.push("--id", options.id, "--name", options.name);
    if (options.components !== undefined) {
      args.push("--components", JSON.stringify(options.components));
    }
    return this.#runJson<CliEntityResult>(args, "entity-create");
  }

  async renameEntity(options: RenameEntityOptions): Promise<CliEntityResult> {
    const args = this.#authoringArgs("entity-rename", options);
    args.push("--id", options.id, "--new-name", options.newName);
    return this.#runJson<CliEntityResult>(args, "entity-rename");
  }

  async deleteEntity(options: EntityIdOptions): Promise<CliEntityResult> {
    const args = this.#authoringArgs("entity-delete", options);
    args.push("--id", options.id);
    return this.#runJson<CliEntityResult>(args, "entity-delete");
  }

  async getEntity(path: string, id: string): Promise<CliEntityGetResult> {
    return this.#runJson<CliEntityGetResult>(
      [
        "entity-get",
        "--project-dir",
        this.#projectDir,
        "--path",
        path,
        "--id",
        id,
      ],
      "entity-get",
    );
  }

  async listEntities(path: string): Promise<CliEntityListResult> {
    return this.#runJson<CliEntityListResult>(
      ["entity-list", "--project-dir", this.#projectDir, "--path", path],
      "entity-list",
    );
  }

  async reparentEntity(
    options: ReparentEntityOptions,
  ): Promise<CliEntityResult> {
    const args = this.#authoringArgs("entity-reparent", options);
    args.push("--id", options.id);
    if (options.newParentId) args.push("--new-parent", options.newParentId);
    return this.#runJson<CliEntityResult>(args, "entity-reparent");
  }

  async renameScene(
    options: AuthoringSceneOptions & { name: string },
  ): Promise<CliSceneSummary> {
    const args = this.#authoringArgs("scene-rename", options);
    args.push("--name", options.name);
    return this.#runJson<CliSceneSummary>(args, "scene-rename");
  }

  async addComponent(
    options: AddComponentOptions,
  ): Promise<CliComponentAddResult> {
    const args = this.#authoringArgs("component-add", options);
    args.push("--entity-id", options.entityId, "--type-id", options.typeId);
    if (options.values !== undefined) {
      args.push("--values", JSON.stringify(options.values));
    }
    return this.#runJson<CliComponentAddResult>(args, "component-add");
  }

  async removeComponent(
    options: RemoveComponentOptions,
  ): Promise<CliComponentRemoveResult> {
    const args = this.#authoringArgs("component-remove", options);
    args.push("--entity-id", options.entityId, "--type-id", options.typeId);
    return this.#runJson<CliComponentRemoveResult>(args, "component-remove");
  }

  async setComponentField(
    options: SetComponentFieldOptions,
  ): Promise<CliSetFieldResult> {
    const args = this.#authoringArgs("component-set-field", options);
    args.push(
      "--entity-id",
      options.entityId,
      "--type-id",
      options.typeId,
      "--field-path",
      options.fieldPath,
      "--value",
      JSON.stringify(options.value),
    );
    return this.#runJson<CliSetFieldResult>(args, "component-set-field");
  }

  async setComponentFieldOnMultiple(
    options: SetComponentFieldMultipleOptions,
  ): Promise<CliSetFieldMultipleResult> {
    const args = this.#authoringArgs("component-set-field-multiple", options);
    args.push(
      "--entity-ids",
      options.entityIds.join(","),
      "--type-id",
      options.typeId,
      "--field-path",
      options.fieldPath,
      "--value",
      JSON.stringify(options.value),
    );
    return this.#runJson<CliSetFieldMultipleResult>(
      args,
      "component-set-field-multiple",
    );
  }

  /**
   * Component schemas attachable in this project (built-ins + user).
   *
   * TASK-570: the built-in set includes the gameplay-kit schemas
   * `game.PlayerController` (fields: speed, jump_force) and
   * `game.EnemyPatrol` (speed, patrol_range), so an empty project
   * discovers them here with the same ids the GUI Add Component
   * picker shows — no kit install or exact-id oracle needed.
   *
   * Match roles without a typed schema are still name markers in
   * the shared match runtime: name an entity exactly `Pickup`
   * (collectible), `Goal` (exit) or `Hazard…` (hazard, prefix rule)
   * — and `Enemy` for the patrol direction seed — or Play will not
   * treat it as that role (TASK-558 H1; the GUI picker states the
   * same rule inline).
   */
  async listComponentSchemas(): Promise<CliSchemasListResult> {
    return this.#runJson<CliSchemasListResult>(
      ["schemas-list", "--project-dir", this.#projectDir],
      "schemas-list",
    );
  }

  async placeInstance(
    options: PlaceInstanceOptions,
  ): Promise<CliInstanceResult> {
    const args = this.#authoringArgs("instance-place", options);
    args.push("--asset-ref", options.assetRef);
    if (options.translation !== undefined) {
      args.push("--translation", JSON.stringify(options.translation));
    }
    return this.#runJson<CliInstanceResult>(args, "instance-place");
  }

  async removeInstance(
    options: AuthoringSceneOptions & { instanceId: string },
  ): Promise<CliInstanceResult> {
    const args = this.#authoringArgs("instance-remove", options);
    args.push("--instance-id", options.instanceId);
    return this.#runJson<CliInstanceResult>(args, "instance-remove");
  }

  /**
   * Import a binary texture file into the project `resources/`
   * directory with its `.meta.json` sidecar (GUI `import_asset_file`
   * parity). `fromPath` must be readable by the CLI process.
   */
  async importAssetFile(
    options: ImportAssetFileOptions,
  ): Promise<CliAssetFileResult> {
    return this.#runJson<CliAssetFileResult>(
      [
        "asset-import",
        "--project-dir",
        this.#projectDir,
        "--from",
        options.fromPath,
        "--name",
        options.name,
        "--mime-type",
        options.mimeType,
      ],
      "asset-import",
    );
  }

  /** Create an empty Scene Asset body plus its catalog entry. */
  async createSceneAsset(
    options: CreateSceneAssetOptions,
  ): Promise<CliSceneAssetResult> {
    return this.#runJson<CliSceneAssetResult>(
      [
        "asset-create",
        "--project-dir",
        this.#projectDir,
        "--logical-path",
        options.logicalPath,
        "--role",
        options.role,
      ],
      "asset-create",
    );
  }

  /** Scene Assets stored in this project (derived from bodies). */
  async listSceneAssets(): Promise<CliSceneAssetListResult> {
    return this.#runJson<CliSceneAssetListResult>(
      ["asset-list", "--project-dir", this.#projectDir],
      "asset-list",
    );
  }

  /** Reopen a Scene Asset body by logical path. */
  async openSceneAsset(logicalPath: string): Promise<CliSceneAssetOpenResult> {
    return this.#runJson<CliSceneAssetOpenResult>(
      [
        "asset-open",
        "--project-dir",
        this.#projectDir,
        "--logical-path",
        logicalPath,
      ],
      "asset-open",
    );
  }

  /** Add one entity to a Scene Asset document. */
  async addSceneAssetEntity(
    options: AddSceneAssetEntityOptions,
  ): Promise<CliAssetAddEntityResult> {
    const args = [
      "asset-add-entity",
      "--project-dir",
      this.#projectDir,
      "--logical-path",
      options.logicalPath,
      "--local-id",
      options.localId,
      "--name",
      options.name,
    ];
    if (options.localPath !== undefined)
      args.push("--local-path", options.localPath);
    if (options.components !== undefined) {
      args.push("--components", JSON.stringify(options.components));
    }
    if (options.expectedRevision !== undefined) {
      args.push("--expected-revision", options.expectedRevision);
    }
    return this.#runJson<CliAssetAddEntityResult>(args, "asset-add-entity");
  }

  /** Create an empty TileLayer on a Scene Asset (TASK-564). */
  async createTileLayer(
    options: CreateTileLayerOptions,
  ): Promise<CliSceneAssetResult> {
    const args = [
      "asset-create-tile-layer",
      "--project-dir",
      this.#projectDir,
      "--logical-path",
      options.logicalPath,
      "--layer-id",
      options.layerId,
      "--name",
      options.name,
      "--tileset-id",
      options.tilesetId,
    ];
    if (options.gridWidth !== undefined) {
      args.push("--grid-width", String(options.gridWidth));
    }
    if (options.gridHeight !== undefined) {
      args.push("--grid-height", String(options.gridHeight));
    }
    if (options.expectedRevision !== undefined) {
      args.push("--expected-revision", options.expectedRevision);
    }
    return this.#runJson<CliSceneAssetResult>(args, "asset-create-tile-layer");
  }

  /** Paint one tile on a Scene Asset TileLayer. */
  async paintTile(options: PaintTileOptions): Promise<CliSceneAssetResult> {
    const args = [
      "asset-paint-tile",
      "--project-dir",
      this.#projectDir,
      "--logical-path",
      options.logicalPath,
      "--layer-id",
      options.layerId,
      "--x",
      String(options.x),
      "--y",
      String(options.y),
      "--tileset-id",
      options.tilesetId,
      "--local-index",
      String(options.localIndex),
    ];
    if (options.expectedRevision !== undefined) {
      args.push("--expected-revision", options.expectedRevision);
    }
    return this.#runJson<CliSceneAssetResult>(args, "asset-paint-tile");
  }

  /** Erase one tile from a Scene Asset TileLayer. */
  async eraseTile(options: EraseTileOptions): Promise<CliSceneAssetResult> {
    const args = [
      "asset-erase-tile",
      "--project-dir",
      this.#projectDir,
      "--logical-path",
      options.logicalPath,
      "--layer-id",
      options.layerId,
      "--x",
      String(options.x),
      "--y",
      String(options.y),
    ];
    if (options.expectedRevision !== undefined) {
      args.push("--expected-revision", options.expectedRevision);
    }
    return this.#runJson<CliSceneAssetResult>(args, "asset-erase-tile");
  }

  #authoringArgs(command: string, options: AuthoringSceneOptions): string[] {
    const args = [
      command,
      "--project-dir",
      this.#projectDir,
      "--path",
      options.path,
    ];
    if (options.expectedRevision !== undefined) {
      args.push("--expected-revision", options.expectedRevision);
    }
    return args;
  }

  // ── TASK-193 logic graph operations ─────────────────────────
  // Bodies live under `logic_graphs/`; mutations go through the
  // model's `LogicCommand` apply and return its mechanical inverse
  // (`inverse`) for undo replay via `applyLogicCommand`.

  async createLogicGraph(logicalPath: string): Promise<CliLogicCreateResult> {
    return this.#runJson<CliLogicCreateResult>(
      [
        "logic-create",
        "--project-dir",
        this.#projectDir,
        "--logical-path",
        logicalPath,
      ],
      "logic-create",
    );
  }

  async openLogicGraph(logicalPath: string): Promise<CliLogicOpenResult> {
    return this.#runJson<CliLogicOpenResult>(
      [
        "logic-open",
        "--project-dir",
        this.#projectDir,
        "--logical-path",
        logicalPath,
      ],
      "logic-open",
    );
  }

  async listLogicGraphs(): Promise<CliLogicListResult> {
    return this.#runJson<CliLogicListResult>(
      ["logic-list", "--project-dir", this.#projectDir],
      "logic-list",
    );
  }

  /** Authorable built-in node types with their port descriptors. */
  async listLogicNodeTypes(): Promise<CliLogicNodeTypesResult> {
    return this.#runJson<CliLogicNodeTypesResult>(
      ["logic-node-types", "--project-dir", this.#projectDir],
      "logic-node-types",
    );
  }

  async validateLogicGraph(
    logicalPath: string,
  ): Promise<CliLogicValidateResult> {
    return this.#runJson<CliLogicValidateResult>(
      [
        "logic-validate",
        "--project-dir",
        this.#projectDir,
        "--logical-path",
        logicalPath,
      ],
      "logic-validate",
    );
  }

  async addLogicNode(
    options: AddLogicNodeOptions,
  ): Promise<CliLogicAddNodeResult> {
    const args = this.#logicArgs("logic-add-node", options);
    args.push(
      "--node-id",
      options.nodeId,
      "--node-type-id",
      options.nodeTypeId,
    );
    if (options.fieldValues !== undefined) {
      args.push("--field-values", JSON.stringify(options.fieldValues));
    }
    if (options.controllerId !== undefined) {
      args.push("--controller-id", options.controllerId);
    }
    return this.#runJson<CliLogicAddNodeResult>(args, "logic-add-node");
  }

  async removeLogicNode(
    options: LogicNodeOptions,
  ): Promise<CliLogicRemoveNodeResult> {
    const args = this.#logicArgs("logic-remove-node", options);
    args.push("--node-id", options.nodeId);
    return this.#runJson<CliLogicRemoveNodeResult>(args, "logic-remove-node");
  }

  async setLogicNodeField(
    options: SetLogicNodeFieldOptions,
  ): Promise<CliLogicSetNodeFieldResult> {
    const args = this.#logicArgs("logic-set-node-field", options);
    args.push(
      "--node-id",
      options.nodeId,
      "--field-path",
      options.fieldPath,
      "--value",
      JSON.stringify(options.value),
    );
    return this.#runJson<CliLogicSetNodeFieldResult>(
      args,
      "logic-set-node-field",
    );
  }

  async connectLogicPorts(
    options: LogicConnectOptions,
  ): Promise<CliLogicCommandResult> {
    const args = this.#logicArgs("logic-connect", options);
    args.push(
      "--from-node",
      options.fromNode,
      "--from-port",
      options.fromPort,
      "--to-node",
      options.toNode,
      "--to-port",
      options.toPort,
    );
    return this.#runJson<CliLogicCommandResult>(args, "logic-connect");
  }

  async disconnectLogicPorts(
    options: LogicConnectOptions,
  ): Promise<CliLogicDisconnectResult> {
    const args = this.#logicArgs("logic-disconnect", options);
    args.push(
      "--from-node",
      options.fromNode,
      "--from-port",
      options.fromPort,
      "--to-node",
      options.toNode,
      "--to-port",
      options.toPort,
    );
    return this.#runJson<CliLogicDisconnectResult>(args, "logic-disconnect");
  }

  /**
   * Apply one raw model `LogicCommand` — the undo-replay path:
   * feed back the `inverse` returned by a mutating operation.
   */
  async applyLogicCommand(
    options: LogicGraphOptions & { command: LogicCommand },
  ): Promise<CliLogicCommandResult> {
    const args = this.#logicArgs("logic-apply", options);
    args.push("--command-json", JSON.stringify(options.command));
    return this.#runJson<CliLogicCommandResult>(args, "logic-apply");
  }

  /** Bind a Logic Graph body to a scene entity (`editor.LogicBinding`). */
  async bindLogicToEntity(
    options: BindLogicOptions,
  ): Promise<CliLogicBindResult> {
    const args = this.#authoringArgs("logic-bind", options);
    args.push(
      "--entity-id",
      options.entityId,
      "--logical-path",
      options.logicalPath,
    );
    return this.#runJson<CliLogicBindResult>(args, "logic-bind");
  }

  async unbindLogicFromEntity(
    options: AuthoringSceneOptions & { entityId: string },
  ): Promise<CliLogicUnbindResult> {
    const args = this.#authoringArgs("logic-unbind", options);
    args.push("--entity-id", options.entityId);
    return this.#runJson<CliLogicUnbindResult>(args, "logic-unbind");
  }

  // ── TASK-193 animation clip operations ──────────────────────
  // Clips are scene-level data (`extension_data.animation_clips`);
  // assignment writes the Sprite2D `clip` + `clip_auto_play` values
  // and delete unbinds every binding (TASK-419 shared document
  // semantics, mirroring the GUI bridge). Mutations return the
  // previous value (`previous_clip` / removed clip + linked
  // reports) as the undo payload. There is no clip-transition data
  // in the model: runtime switching is `actuator.set_animation`
  // (declared exception, see the inventory passport).

  async upsertAnimationClip(
    options: AnimClipOptions,
  ): Promise<CliAnimClipUpsertResult> {
    const args = this.#authoringArgs("anim-clip-upsert", options);
    args.push("--clip", JSON.stringify(options.clip));
    return this.#runJson<CliAnimClipUpsertResult>(args, "anim-clip-upsert");
  }

  async removeAnimationClip(
    options: AnimClipNameOptions,
  ): Promise<CliAnimClipRemoveResult> {
    const args = this.#authoringArgs("anim-clip-remove", options);
    args.push("--name", options.name);
    return this.#runJson<CliAnimClipRemoveResult>(args, "anim-clip-remove");
  }

  async renameAnimationClip(
    options: AuthoringSceneOptions & { oldName: string; newName: string },
  ): Promise<CliAnimClipRenameResult> {
    const args = this.#authoringArgs("anim-clip-rename", options);
    args.push("--old-name", options.oldName, "--new-name", options.newName);
    return this.#runJson<CliAnimClipRenameResult>(args, "anim-clip-rename");
  }

  async listAnimationClips(path: string): Promise<CliAnimClipListResult> {
    return this.#runJson<CliAnimClipListResult>(
      ["anim-clip-list", "--project-dir", this.#projectDir, "--path", path],
      "anim-clip-list",
    );
  }

  async addAnimationMarker(
    options: AnimMarkerOptions,
  ): Promise<CliAnimMarkerResult> {
    const args = this.#authoringArgs("anim-marker-add", options);
    args.push(
      "--clip-name",
      options.clipName,
      "--name",
      options.markerName,
      "--elapsed-ms",
      String(options.elapsedMs ?? 0),
    );
    return this.#runJson<CliAnimMarkerResult>(args, "anim-marker-add");
  }

  async removeAnimationMarker(
    options: AnimMarkerOptions,
  ): Promise<CliAnimMarkerResult> {
    const args = this.#authoringArgs("anim-marker-remove", options);
    args.push(
      "--clip-name",
      options.clipName,
      "--marker-name",
      options.markerName,
    );
    return this.#runJson<CliAnimMarkerResult>(args, "anim-marker-remove");
  }

  /**
   * Assign a clip to an entity's Sprite2D (`clipName`), or clear
   * the assignment (`clipName: null` removes both the `clip` and
   * `clip_auto_play` value keys). The clip must be defined.
   * Returns the previous assignment for undo.
   */
  async assignAnimationClip(
    options: AssignAnimClipOptions,
  ): Promise<CliAnimAssignResult> {
    const args = this.#authoringArgs("anim-assign", options);
    args.push("--entity-id", options.entityId);
    if (options.clipName) args.push("--clip-name", options.clipName);
    if (options.autoPlay !== undefined) {
      args.push("--auto-play", String(options.autoPlay));
    }
    return this.#runJson<CliAnimAssignResult>(args, "anim-assign");
  }

  #logicArgs(command: string, options: LogicGraphOptions): string[] {
    const args = [
      command,
      "--project-dir",
      this.#projectDir,
      "--logical-path",
      options.logicalPath,
    ];
    if (options.expectedRevision !== undefined) {
      args.push("--expected-revision", options.expectedRevision);
    }
    return args;
  }

  // ── TASK-194 programmable runtime session ───────────────────
  // Stateful operations over the shared gameplay runtime, served by
  // the persistent transport's server session. The short transport
  // cannot hold a session, so these fail with kind `transport`
  // there. Error codes reuse the shared CLI mapping.

  /** Shut the transport down (persistent server clean exit). */
  async close(): Promise<void> {
    await this.#transport.dispose?.();
  }

  /** Launch a stored scene in a real headless runtime session. */
  async launchRuntime(path: string): Promise<RuntimeLaunchResult> {
    return this.#request<RuntimeLaunchResult>("runtime.launch", { path });
  }

  /** Advance `ticks` ticks (default 1) with `input` held, if given. */
  async stepRuntime(
    sessionId: string,
    options: { ticks?: number; input?: TickInputState } = {},
  ): Promise<RuntimeStepResult> {
    return this.#request<RuntimeStepResult>("runtime.step", {
      session_id: sessionId,
      ticks: options.ticks ?? 1,
      ...(options.input !== undefined ? { input: options.input } : {}),
    });
  }

  /**
   * Advance `ticks` ticks as one cancellable run: `cancelRuntime`
   * for the same session stops it between ticks and this promise
   * resolves with `cancelled: true` and the executed count.
   */
  async runRuntime(
    sessionId: string,
    options: { ticks: number; input?: TickInputState; timeoutMs?: number },
  ): Promise<RuntimeRunResult> {
    return this.#request<RuntimeRunResult>(
      "runtime.run",
      {
        session_id: sessionId,
        ticks: options.ticks,
        ...(options.input !== undefined ? { input: options.input } : {}),
      },
      options.timeoutMs,
    );
  }

  /** Set the held input used by later step/run calls (no tick). */
  async setRuntimeInput(
    sessionId: string,
    input: TickInputState,
  ): Promise<TickInputState> {
    return this.#request<TickInputState>("runtime.input", {
      session_id: sessionId,
      input,
    });
  }

  /** Current snapshot of a runtime session (no tick). */
  async inspectRuntime(sessionId: string): Promise<RuntimeSnapshot> {
    return this.#request<RuntimeSnapshot>("runtime.inspect", {
      session_id: sessionId,
    });
  }

  /** Request cancellation of an in-flight `runRuntime` for the session. */
  async cancelRuntime(
    sessionId: string,
  ): Promise<{ session_id: string; cancel_requested: boolean }> {
    return this.#request("runtime.cancel", { session_id: sessionId });
  }

  /** End a runtime session and free its simulation state. */
  async closeRuntime(
    sessionId: string,
  ): Promise<{ session_id: string; closed: boolean }> {
    return this.#request("runtime.close", { session_id: sessionId });
  }

  /**
   * Export a stored scene to generated Rust source (the TASK-61
   * exporter) and verify the written artifact. `outputPath`
   * defaults to `<project>/export/<scene>.rs`.
   */
  async exportScene(
    path: string,
    options: { outputPath?: string } = {},
  ): Promise<RuntimeExportResult> {
    return this.#request<RuntimeExportResult>("runtime.export", {
      path,
      ...(options.outputPath !== undefined
        ? { output_path: options.outputPath }
        : {}),
    });
  }

  async #request<T>(
    method: string,
    params: Record<string, unknown>,
    timeoutMs?: number,
  ): Promise<T> {
    const request = this.#transport.request;
    if (!request) {
      throw new SdkError({
        kind: "transport",
        message: `'${method}' requires a persistent transport (runtime sessions are stateful)`,
        command: method,
      });
    }
    return (await request.call(
      this.#transport,
      method,
      params,
      timeoutMs,
    )) as T;
  }

  async listScenes(prefix = ""): Promise<CliListResult> {
    return this.#runJson<CliListResult>(
      ["list", "--project-dir", this.#projectDir, "--prefix", prefix],
      "list",
    );
  }

  async #runJson<T>(args: string[], command: string): Promise<T> {
    let result: CliRunResult;
    try {
      result = await this.#transport.run(args);
    } catch (error) {
      // A transport-raised SdkError already carries its discriminated
      // kind (e.g. `incompatible_version` from the TASK-527 version
      // gate, `transport` timeouts) — preserve it instead of
      // rewrapping every failure as a generic transport error.
      if (error instanceof SdkError) throw error;
      const detail = error instanceof Error ? error.message : String(error);
      throw new SdkError({
        kind: "transport",
        message: `transport failed to run '${command}': ${detail}`,
        command,
      });
    }
    if (result.exitCode !== 0) {
      throw new SdkError(
        sdkErrorFromCliFailure({
          exitCode: result.exitCode,
          stderr: result.stderr,
          command,
        }),
      );
    }
    try {
      return JSON.parse(result.stdout) as T;
    } catch {
      throw new SdkError({
        kind: "transport",
        message: `CLI '${command}' exited 0 but stdout was not JSON`,
        command,
        exitCode: result.exitCode,
      });
    }
  }
}
