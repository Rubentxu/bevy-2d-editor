/**
 * `GameSdk` — typed game operations over `editor-build-cli`
 * (TASK-587).
 *
 * This is the TypeScript face of the same dispatcher the CLI
 * exposes (`plan`, `play`, `stop`, `build`, `status`, `cancel`,
 * `export`, `verify`): every method binds the explicit project
 * directory from the constructor and returns the CLI's stable
 * envelope verbatim (`{ok, operation, phase, identity, error,
 * next_action, progress}` plus operation fields, wire snake_case
 * like the rest of the SDK). `identity.revision` is the
 * `game.plan` fingerprint and `identity.build_id` the SHA-256
 * of `BUILD-INFO.json` — the same identities the CLI reports for
 * the same project at the same revision, so a build produced
 * via this SDK verifies via the CLI and vice versa.
 *
 * Transport-agnostic like `EditorSdk`: the Node spawn transport
 * lives in `./game-transport.js` (explicit subpath import, never
 * re-exported from `index.ts`, keeping the browser bundle
 * Node-free). Failures throw `SdkError` with the discriminated
 * game kinds from `errors.ts`, carrying `phase`, `nextAction`
 * and `identity` from the envelope.
 *
 * Not here by design: `runtime.launch` stays the headless
 * simulation session (TASK-194, via `EditorSdk` runtime methods)
 * and `play-scene` stays the regression binary. `playGame`
 * plays a BUILT folder (`--build-dir`) as a tracked session
 * that `gameStatus`/`stopGame`/`cancelGame` manage; the CLI
 * `build --run` foreground mode is deliberately not exposed —
 * use `playGame`.
 */

import type { CliRunResult } from "./client.js";
import { SdkError, invalidInput, sdkErrorFromCliFailure } from "./errors.js";

/** Minimal surface a game transport must provide. */
export interface GameCliTransport {
  run(args: string[]): Promise<CliRunResult>;
  /** TASK-527-style version gate (Node transports implement it). */
  validate?(): Promise<void>;
  /** Release transport resources, when any. */
  dispose?(): Promise<void>;
}

export interface GameSdkOptions {
  /** Explicit project directory every operation binds to. */
  projectDir: string;
  transport: GameCliTransport;
}

/** Shared ops-dir forwarding (play sessions + build lock). */
export interface GameOpsOptions {
  /**
   * Session/lock directory forwarded as `--ops-dir`. Omit to use
   * the CLI default (`$BEVY2D_GAME_OPS_DIR`, then
   * `$XDG_RUNTIME_DIR/bevy2d-game-ops`, then a temp dir).
   */
  opsDir?: string;
}

export type GameOperation =
  | "plan"
  | "play"
  | "stop"
  | "build"
  | "status"
  | "cancel"
  | "export"
  | "verify";

/** Stable envelope phases emitted by `editor-build-cli`. */
export type GamePhase =
  | "planned"
  | "blocked"
  | "building"
  | "built"
  | "running"
  | "exited"
  | "stopped"
  | "cancelled"
  | "not_running"
  | "exported"
  | "verified"
  | "conflict"
  | "failed";

/** Identity block shared by every game operation response. */
export interface GameIdentity {
  /** Explicit project directory, as passed to the CLI. */
  project_dir?: string;
  /** `game.plan` fingerprint (the revision both surfaces share). */
  revision?: string;
  plan_fingerprint?: string;
  fingerprint?: string;
  /** SHA-256 of `BUILD-INFO.json` for built/exported/verified. */
  build_id?: string;
  /** Play session / operation id, when one exists. */
  operation_id?: string;
  /** OS pid of a running play session. */
  pid?: number;
  executable?: string;
  build_dir?: string;
  out_dir?: string;
  tar?: string;
  expected_revision?: string;
  [key: string]: unknown;
}

/** Progress block; nulls where the operation has no such measure. */
export interface GameProgress {
  percent: number | null;
  completed_files: number | null;
  total_files: number | null;
  elapsed_secs: number | null;
}

/** Stable success envelope every game operation returns. */
export interface GameOperationEnvelope {
  ok: true;
  command: string;
  operation: GameOperation;
  phase: GamePhase;
  identity: GameIdentity;
  error: null;
  next_action: string;
  progress: GameProgress;
}

export interface GamePlanOptions {
  profile?: string;
  target?: string;
  /** Host path of the precompiled player template. */
  template?: string;
  startScene?: string;
  /** Optimistic-concurrency guard against the plan fingerprint. */
  expectedRevision?: string;
}

export interface GamePlanResult extends GameOperationEnvelope {
  fingerprint: string;
  blocked: boolean;
  summary: unknown;
  plan: unknown;
}

export interface GameBuildOptions extends GameOpsOptions {
  /** Output folder for the playable build (outside the project). */
  outDir: string;
  template?: string;
  profile?: string;
  target?: string;
  startScene?: string;
  expectedTemplateDigest?: string;
  /** Refuse (kind `revision_conflict`) unless the plan still matches. */
  expectedRevision?: string;
  /** Advisory JSON progress file the CLI rewrites as it works. */
  progressFile?: string;
}

export interface GameBuildResult extends GameOperationEnvelope {
  out_dir: string;
  executable: string;
  start_scene: string;
  plan_fingerprint: string;
  profile: string;
  target: string;
  project_name: string | null;
  template: unknown;
  files: unknown[];
  total_bytes: number;
  build_info_sha256: string;
  ran: boolean;
  run_exit_code: number | null;
}

export interface GamePlayOptions extends GameOpsOptions {
  /** Existing TASK-580 built folder to play. */
  buildDir: string;
  /** Plan fingerprint or build id the build must match. */
  expectedRevision?: string;
}

export interface GamePlayResult extends GameOperationEnvelope {
  /** True when an identical live session was returned instead of spawning. */
  idempotent: boolean;
}

export interface GameStatusOptions extends GameOpsOptions {
  operationId?: string;
}

export type GameStatusResult = GameOperationEnvelope;

export interface GameStopOptions extends GameOpsOptions {
  /** Omit to stop the latest play session of this project. */
  operationId?: string;
}

export interface GameStopResult extends GameOperationEnvelope {
  idempotent: boolean;
}

export interface GameCancelOptions extends GameOpsOptions {
  /** Required: cancel names exactly one operation. */
  operationId: string;
}

export type GameCancelResult = GameStopResult;

export interface GameExportOptions {
  buildDir: string;
  out: string;
  /** Immutable build id or plan fingerprint the build must match. */
  id?: string;
  force?: boolean;
}

export interface GameExportResult extends GameOperationEnvelope {
  status: string;
  build_id: string;
  plan_fingerprint: string;
  tar: string;
  tar_bytes: number;
  tar_sha256: string;
  sidecar: string;
  executable: string;
  target: string;
  icon: string | null;
  files: number;
}

export interface GameVerifyOptions {
  tar: string;
}

export interface GameVerifyResult extends GameOperationEnvelope {
  status: string;
  package_status: unknown;
  build_id: string;
  plan_fingerprint: string;
  target: string;
  executable: string;
  host: { os: string; arch: string };
  graphics: { DISPLAY: boolean; WAYLAND_DISPLAY: boolean };
  files_verified: number;
  icon: string | null;
  note: string;
}

export class GameSdk {
  readonly #projectDir: string;
  readonly #transport: GameCliTransport;

  constructor(options: GameSdkOptions) {
    if (!options.projectDir) {
      throw invalidInput("GameSdk requires an explicit projectDir");
    }
    this.#projectDir = options.projectDir;
    this.#transport = options.transport;
  }

  /** Verify the transport's `editor-build-cli` matches this SDK release. */
  async validateCompatibility(): Promise<void> {
    await this.#transport.validate?.();
  }

  /** Dry-run distribution plan (`editor-build-cli plan`). */
  async planGame(options: GamePlanOptions = {}): Promise<GamePlanResult> {
    const args = ["plan", "--project-dir", this.#projectDir];
    if (options.profile !== undefined) args.push("--profile", options.profile);
    if (options.target !== undefined) args.push("--target", options.target);
    if (options.template !== undefined) args.push("--template", options.template);
    if (options.startScene !== undefined) args.push("--start-scene", options.startScene);
    if (options.expectedRevision !== undefined) {
      args.push("--expected-revision", options.expectedRevision);
    }
    return this.#runGame<GamePlanResult>(args, "plan");
  }

  /** Assemble the playable folder (`editor-build-cli build`). */
  async buildGame(options: GameBuildOptions): Promise<GameBuildResult> {
    const args = [
      "build",
      "--project-dir",
      this.#projectDir,
      "--out",
      options.outDir,
    ];
    if (options.template !== undefined) args.push("--template", options.template);
    if (options.profile !== undefined) args.push("--profile", options.profile);
    if (options.target !== undefined) args.push("--target", options.target);
    if (options.startScene !== undefined) args.push("--start-scene", options.startScene);
    if (options.expectedTemplateDigest !== undefined) {
      args.push("--expected-template-digest", options.expectedTemplateDigest);
    }
    if (options.expectedRevision !== undefined) {
      args.push("--expected-revision", options.expectedRevision);
    }
    if (options.progressFile !== undefined) {
      args.push("--progress-file", options.progressFile);
    }
    if (options.opsDir !== undefined) args.push("--ops-dir", options.opsDir);
    return this.#runGame<GameBuildResult>(args, "build");
  }

  /** Play a built folder as a tracked session (`editor-build-cli play`). */
  async playGame(options: GamePlayOptions): Promise<GamePlayResult> {
    const args = [
      "play",
      "--project-dir",
      this.#projectDir,
      "--build-dir",
      options.buildDir,
    ];
    if (options.expectedRevision !== undefined) {
      args.push("--expected-revision", options.expectedRevision);
    }
    if (options.opsDir !== undefined) args.push("--ops-dir", options.opsDir);
    return this.#runGame<GamePlayResult>(args, "play");
  }

  /** End the latest play session of this project (or a named one). */
  async stopGame(options: GameStopOptions = {}): Promise<GameStopResult> {
    const args = ["stop", "--project-dir", this.#projectDir];
    if (options.operationId !== undefined) {
      args.push("--operation-id", options.operationId);
    }
    if (options.opsDir !== undefined) args.push("--ops-dir", options.opsDir);
    return this.#runGame<GameStopResult>(args, "stop");
  }

  /** Report the play session state without signalling anything. */
  async gameStatus(options: GameStatusOptions = {}): Promise<GameStatusResult> {
    const args = ["status", "--project-dir", this.#projectDir];
    if (options.operationId !== undefined) {
      args.push("--operation-id", options.operationId);
    }
    if (options.opsDir !== undefined) args.push("--ops-dir", options.opsDir);
    return this.#runGame<GameStatusResult>(args, "status");
  }

  /** Abort one named operation; kills only that operation's process. */
  async cancelGame(options: GameCancelOptions): Promise<GameCancelResult> {
    if (!options.operationId) {
      throw invalidInput("cancelGame requires an operationId");
    }
    const args = [
      "cancel",
      "--project-dir",
      this.#projectDir,
      "--operation-id",
      options.operationId,
    ];
    if (options.opsDir !== undefined) args.push("--ops-dir", options.opsDir);
    return this.#runGame<GameCancelResult>(args, "cancel");
  }

  /** Pack an existing build folder into a portable tar.gz. */
  async exportGame(options: GameExportOptions): Promise<GameExportResult> {
    const args = [
      "export",
      "--build-dir",
      options.buildDir,
      "--out",
      options.out,
    ];
    if (options.id !== undefined) args.push("--id", options.id);
    if (options.force) args.push("--force");
    return this.#runGame<GameExportResult>(args, "export");
  }

  /** Consumer-side integrity/compatibility pre-flight of a package. */
  async verifyGame(options: GameVerifyOptions): Promise<GameVerifyResult> {
    const args = ["verify", "--tar", options.tar];
    return this.#runGame<GameVerifyResult>(args, "verify");
  }

  async #runGame<T>(args: string[], operation: GameOperation): Promise<T> {
    let result: CliRunResult;
    try {
      result = await this.#transport.run(args);
    } catch (error) {
      if (error instanceof SdkError) throw error;
      const detail = error instanceof Error ? error.message : String(error);
      throw new SdkError({
        kind: "transport",
        message: `transport failed to run '${operation}': ${detail}`,
        command: operation,
      });
    }
    if (result.exitCode !== 0) {
      // A blocked plan is a successful response with exit 1 on
      // this CLI (mirrors editor-game-plan-cli): stdout still
      // carries the full typed envelope.
      if (operation === "plan") {
        try {
          const parsed = JSON.parse(result.stdout) as { ok?: unknown };
          if (parsed.ok === true) return parsed as T;
        } catch {
          // Fall through to the typed error below.
        }
      }
      throw new SdkError(
        sdkErrorFromCliFailure({ exitCode: result.exitCode, stderr: result.stderr, command: operation }),
      );
    }
    try {
      return JSON.parse(result.stdout) as T;
    } catch {
      throw new SdkError({
        kind: "transport",
        message: `CLI '${operation}' exited 0 but stdout was not JSON`,
        command: operation,
        exitCode: result.exitCode,
      });
    }
  }
}
