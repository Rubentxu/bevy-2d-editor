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
  CliKitInstallResult,
  CliKitListResult,
  CliKitUninstallResult,
  CliListResult,
  CliOpenResult,
  CliSceneSummary,
  SceneDocument,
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
      [
        "kit-install",
        "--project-dir",
        this.#projectDir,
        "--from",
        from,
      ],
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
      [
        "kit-uninstall",
        "--project-dir",
        this.#projectDir,
        "--id",
        id,
      ],
      "kit-uninstall",
    );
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
