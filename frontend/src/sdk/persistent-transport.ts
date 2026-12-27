/**
 * Persistent Node.js transport for `EditorSdk` (TASK-194): one
 * long-lived `editor-sdk-server` process speaking newline-delimited
 * JSON over stdio, instead of spawning `editor-scene-cli` per
 * operation.
 *
 * Node-only by design (imports `node:child_process`), like
 * `cli-transport.ts`: not re-exported from `index.ts`; browser code
 * must never import it. Authoring programs pick the transport at
 * construction time — the same `EditorSdk` code runs unchanged:
 *
 *   import { createNodePersistentTransport } from "./persistent-transport.js";
 *   const transport = createNodePersistentTransport({ serverPath });
 *   const sdk = new EditorSdk({ projectDir, transport });
 *   ...
 *   await transport.dispose(); // clean server shutdown
 *
 * Wire contract (server: `crates/editor-application/src/bin/editor-sdk-server.rs`):
 * - CLI parity requests `{"id", "args": [...]}` execute the exact
 *   `editor-scene-cli` dispatch in-process; the reply carries the
 *   same `exit_code`/`stdout`/`stderr` the short transport would
 *   report, so `EditorSdk` error mapping is identical.
 * - Method requests `{"id", "method", "params"}` drive the stateful
 *   runtime session (`runtime.launch`/`step`/`run`/`input`/
 *   `inspect`/`cancel`/`export`/`close`); failures reply with a
 *   structured `error` using the shared codes.
 *
 * Every request has a read timeout (`timeoutMs`, default 30 s) so a
 * hung server fails the operation instead of hanging the caller;
 * `dispose()` asks the server to close, waits briefly, then kills
 * it — no orphan processes.
 *
 * Version gate (TASK-527): before the server is first spawned the
 * transport probes `<serverPath> --version` once and requires the
 * exact SDK version; a mismatch rejects with
 * `incompatible_version` naming both versions and the binary path,
 * and no long-lived server is started. `expectedVersion: null`
 * disables (mismatched dev builds only).
 */

import { spawn, type SpawnResult } from "node:child_process";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

import type { CliRunResult, CliTransport } from "./client.js";
import {
  SDK_VERSION,
  SdkError,
  assertBinaryVersionCompatible,
  parseBinaryVersion,
  sdkErrorFromCliFailure,
} from "./errors.js";
import type { SceneDocument } from "./types.js";

export interface NodePersistentTransportOptions {
  /** Absolute path of the built `editor-sdk-server` binary. */
  serverPath: string;
  /** Session root passed to the server as `--project-dir`. */
  projectDir?: string;
  /** Parent directory for temp scene files (default: OS tmpdir). */
  tmpDir?: string;
  /** Per-request read timeout in ms (default: 30000). */
  timeoutMs?: number;
  /**
   * Server binary version required, exact match (default:
   * {@link SDK_VERSION}). Pass `null` to disable the TASK-527
   * version gate (mismatched development builds only).
   */
  expectedVersion?: string | null;
}

/** Bounded `--version` probe: a non-server binary must not hang the gate. */
const VERSION_PROBE_TIMEOUT_MS = 10_000;

function probeBinaryVersion(binaryPath: string): Promise<string> {
  return new Promise((resolvePromise) => {
    let output = "";
    let settled = false;
    const finish = (): void => {
      if (!settled) {
        settled = true;
        resolvePromise(output);
      }
    };
    const child = spawn(binaryPath, ["--version"]);
    const timer = setTimeout(() => {
      child.kill("SIGKILL");
      finish();
    }, VERSION_PROBE_TIMEOUT_MS);
    child.stdout?.on("data", (chunk) => {
      output += String(chunk);
    });
    child.stderr?.on("data", (chunk) => {
      output += String(chunk);
    });
    child.on("error", (error) => {
      output += error.message;
      clearTimeout(timer);
      finish();
    });
    child.on("close", () => {
      clearTimeout(timer);
      finish();
    });
  });
}

export interface NodePersistentTransport extends CliTransport {
  /** Cleanly shuts the server down (no orphan); safe to call twice. */
  dispose(): Promise<void>;
}

interface PendingRequest {
  resolve(value: Record<string, unknown>): void;
  reject(error: Error): void;
  timer: ReturnType<typeof setTimeout>;
  method: string;
}

const CODE_TO_EXIT: Record<string, number> = {
  not_found: 3,
  already_exists: 4,
  revision_conflict: 4,
  invalid_input: 5,
  incompatible_kit: 5,
  permission_denied: 5,
  store_error: 6,
};

export function createNodePersistentTransport(
  options: NodePersistentTransportOptions,
): NodePersistentTransport {
  const timeoutMs = options.timeoutMs ?? 30_000;
  const expectedVersion =
    options.expectedVersion === undefined
      ? SDK_VERSION
      : options.expectedVersion;
  let compatibility: Promise<void> | null = null;

  /** TASK-527 gate: probe once before spawning, cache the verdict. */
  async function ensureCompatible(): Promise<void> {
    if (expectedVersion === null) return;
    compatibility ??= (async () => {
      const output = await probeBinaryVersion(options.serverPath);
      assertBinaryVersionCompatible({
        binaryName: "editor-sdk-server",
        binaryPath: options.serverPath,
        actualVersion: parseBinaryVersion(output),
        detail: output.trim().slice(0, 200) || undefined,
        expectedVersion,
      });
    })();
    await compatibility;
  }

  const tempDirs: string[] = [];
  let child: SpawnResult | null = null;
  let childAlive = false;
  let buffer = "";
  let nextId = 1;
  let disposed = false;
  const pending = new Map<number, PendingRequest>();

  function ensureChild(): SpawnResult {
    if (child && childAlive) return child;
    if (disposed) {
      throw new SdkError({
        kind: "transport",
        message: "persistent transport has been disposed",
      });
    }
    const args = options.projectDir
      ? ["--project-dir", options.projectDir]
      : [];
    const proc = spawn(options.serverPath, args, {
      stdio: ["pipe", "pipe", "pipe"],
    });
    child = proc;
    childAlive = true;
    proc.stdout?.on("data", (chunk) => {
      buffer += String(chunk);
      let newline = buffer.indexOf("\n");
      while (newline >= 0) {
        const line = buffer.slice(0, newline);
        buffer = buffer.slice(newline + 1);
        if (line.trim().length > 0) handleLine(line);
        newline = buffer.indexOf("\n");
      }
    });
    proc.stderr?.on("data", () => {
      // Server diagnostics stay off the protocol channel; drained so
      // a chatty server cannot block on a full pipe.
    });
    proc.on("error", (error) => failAll(error));
    proc.on("close", (code) => {
      childAlive = false;
      if (child === proc) child = null;
      failAll(new Error(`editor-sdk-server exited (code ${code})`));
    });
    return proc;
  }

  function failAll(error: Error): void {
    for (const [id, request] of pending) {
      clearTimeout(request.timer);
      pending.delete(id);
      request.reject(
        new SdkError({
          kind: "transport",
          message: `persistent request '${request.method}' failed: ${error.message}`,
          command: request.method,
        }),
      );
    }
  }

  function handleLine(line: string): void {
    let parsed: Record<string, unknown>;
    try {
      parsed = JSON.parse(line) as Record<string, unknown>;
    } catch {
      return; // Not a protocol line; ignore rather than wedge.
    }
    const id = typeof parsed.id === "number" ? parsed.id : -1;
    const request = pending.get(id);
    if (!request) return;
    pending.delete(id);
    clearTimeout(request.timer);
    request.resolve(parsed);
  }

  async function send(
    payload: Record<string, unknown>,
    method: string,
    requestTimeoutMs?: number,
  ): Promise<Record<string, unknown>> {
    await ensureCompatible();
    const proc = ensureChild();
    const id = nextId++;
    const timeout = requestTimeoutMs ?? timeoutMs;
    return new Promise<Record<string, unknown>>(
      (resolvePromise, rejectPromise) => {
        const timer = setTimeout(() => {
          pending.delete(id);
          rejectPromise(
            new SdkError({
              kind: "transport",
              message: `persistent request '${method}' timed out after ${timeout} ms`,
              command: method,
            }),
          );
        }, timeout);
        pending.set(id, {
          resolve: resolvePromise,
          reject: rejectPromise,
          timer,
          method,
        });
        proc.stdin?.write(
          `${JSON.stringify({ id, ...payload })}\n`,
          (error) => {
            if (error) {
              pending.delete(id);
              clearTimeout(timer);
              rejectPromise(
                new SdkError({
                  kind: "transport",
                  message: `persistent request '${method}' could not be written: ${error.message}`,
                  command: method,
                }),
              );
            }
          },
        );
      },
    );
  }

  async function run(args: string[]): Promise<CliRunResult> {
    const response = await send({ args }, args[0] ?? "run");
    if (response.ok === true) {
      return {
        exitCode:
          typeof response.exit_code === "number" ? response.exit_code : -1,
        stdout: typeof response.stdout === "string" ? response.stdout : "",
        stderr: typeof response.stderr === "string" ? response.stderr : "",
      };
    }
    // Protocol-level failure: shape it as a CLI failure so the
    // client's existing error mapping applies unchanged.
    const error = (response.error ?? {}) as { code?: string; message?: string };
    const code = error.code ?? "transport";
    return {
      exitCode: CODE_TO_EXIT[code] ?? -1,
      stdout: "",
      stderr: JSON.stringify({
        ok: false,
        command: args[0] ?? "run",
        error: { code, message: error.message ?? "persistent transport error" },
      }),
    };
  }

  async function request(
    method: string,
    params: Record<string, unknown>,
    requestTimeoutMs?: number,
  ): Promise<unknown> {
    const response = await send({ method, params }, method, requestTimeoutMs);
    if (response.ok === true) return response.result;
    const error = (response.error ?? {}) as { code?: string; message?: string };
    const code = error.code ?? "transport";
    throw new SdkError(
      sdkErrorFromCliFailure({
        exitCode: CODE_TO_EXIT[code] ?? -1,
        stderr: JSON.stringify({
          ok: false,
          command: method,
          error: {
            code,
            message: error.message ?? "persistent request failed",
          },
        }),
        command: method,
      }),
    );
  }

  async function writeSceneFile(document: SceneDocument): Promise<string> {
    const dir = await mkdtemp(join(options.tmpDir ?? tmpdir(), "editor-sdk-"));
    tempDirs.push(dir);
    const filePath = join(dir, "scene.json");
    await writeFile(filePath, JSON.stringify(document, null, 2));
    return filePath;
  }

  async function dispose(): Promise<void> {
    disposed = true;
    const proc = child;
    child = null;
    const wasAlive = childAlive;
    childAlive = false;
    if (proc && wasAlive) {
      const exited = new Promise<void>((resolvePromise) => {
        proc.once("close", () => resolvePromise());
      });
      try {
        proc.stdin?.write(
          `${JSON.stringify({ id: nextId++, method: "session.close", params: {} })}\n`,
        );
      } catch {
        // Fall through to the kill below.
      }
      const graceful = await Promise.race([
        exited.then(() => true),
        new Promise<boolean>((resolvePromise) =>
          setTimeout(() => resolvePromise(false), 2000),
        ),
      ]);
      if (!graceful) {
        proc.kill("SIGKILL");
        await exited;
      }
    }
    failAll(new Error("persistent transport disposed"));
    for (const dir of tempDirs.splice(0)) {
      await rm(dir, { recursive: true, force: true });
    }
  }

  return { run, writeSceneFile, request, validate: ensureCompatible, dispose };
}
