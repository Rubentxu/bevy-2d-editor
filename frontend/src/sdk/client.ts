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
  CliInstanceResult,
  CliKitInstallResult,
  CliKitListResult,
  CliKitUninstallResult,
  CliListResult,
  CliOpenResult,
  CliSceneAssetListResult,
  CliSceneAssetOpenResult,
  CliSceneAssetResult,
  CliSceneSummary,
  CliSchemasListResult,
  CliSetFieldMultipleResult,
  CliSetFieldResult,
  ComponentInstance,
  SceneAssetRole,
  SceneDocument,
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

export class EditorSdk {
  readonly #projectDir: string;
  readonly #transport: CliTransport;

  constructor(options: EditorSdkOptions) {
    this.#projectDir = options.projectDir;
    this.#transport = options.transport;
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
      ["entity-get", "--project-dir", this.#projectDir, "--path", path, "--id", id],
      "entity-get",
    );
  }

  async listEntities(path: string): Promise<CliEntityListResult> {
    return this.#runJson<CliEntityListResult>(
      ["entity-list", "--project-dir", this.#projectDir, "--path", path],
      "entity-list",
    );
  }

  async reparentEntity(options: ReparentEntityOptions): Promise<CliEntityResult> {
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

  async addComponent(options: AddComponentOptions): Promise<CliComponentAddResult> {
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

  /** Component schemas attachable in this project (built-ins + user). */
  async listComponentSchemas(): Promise<CliSchemasListResult> {
    return this.#runJson<CliSchemasListResult>(
      ["schemas-list", "--project-dir", this.#projectDir],
      "schemas-list",
    );
  }

  async placeInstance(options: PlaceInstanceOptions): Promise<CliInstanceResult> {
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
    if (options.localPath !== undefined) args.push("--local-path", options.localPath);
    if (options.components !== undefined) {
      args.push("--components", JSON.stringify(options.components));
    }
    if (options.expectedRevision !== undefined) {
      args.push("--expected-revision", options.expectedRevision);
    }
    return this.#runJson<CliAssetAddEntityResult>(args, "asset-add-entity");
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
    const args = [command, "--project-dir", this.#projectDir, "--path", options.path];
    if (options.expectedRevision !== undefined) {
      args.push("--expected-revision", options.expectedRevision);
    }
    return args;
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
