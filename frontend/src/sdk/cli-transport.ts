/**
 * Node.js transport for `EditorSdk` (TASK-174): spawns the TASK-172
 * `editor-scene-cli` binary per operation.
 *
 * Node-only by design — this module imports `node:child_process` and
 * `node:fs/promises`, so it is NOT re-exported from `index.ts` and
 * browser code must never import it. Node authoring programs import
 * it explicitly:
 *
 *   import { createNodeCliTransport } from "./cli-transport.js";
 *
 * Each `run` is a short-lived child process awaited to completion;
 * `dispose()` removes the temporary scene files written for
 * `save --from`. Nothing is left running.
 *
 * Version gate (TASK-527): before the first operation the transport
 * probes `<cliPath> --version` once and requires the exact SDK
 * version (`SDK_VERSION`); a mismatch rejects with
 * `incompatible_version` naming both versions and the binary path,
 * instead of failing ambiguously mid-protocol. Pass
 * `expectedVersion: null` to disable (mismatched dev builds only).
 */

import { spawn } from "node:child_process";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

import type { CliRunResult, CliTransport } from "./client.js";
import {
  SDK_VERSION,
  assertBinaryVersionCompatible,
  parseBinaryVersion,
} from "./errors.js";
import type { SceneDocument } from "./types.js";

export interface NodeCliTransportOptions {
  /** Absolute path of the built `editor-scene-cli` binary. */
  cliPath: string;
  /** Parent directory for temp scene files (default: OS tmpdir). */
  tmpDir?: string;
  /**
   * Native binary version required, exact match (default:
   * {@link SDK_VERSION}). Pass `null` to disable the TASK-527
   * version gate (mismatched development builds only).
   */
  expectedVersion?: string | null;
}

/** Bounded `--version` probe: a non-CLI binary must not hang the gate. */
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

export interface NodeCliTransport extends CliTransport {
  /** Removes temp scene files/dirs created through this transport. */
  dispose(): Promise<void>;
}

export function createNodeCliTransport(
  options: NodeCliTransportOptions,
): NodeCliTransport {
  const tempDirs: string[] = [];
  const expectedVersion =
    options.expectedVersion === undefined
      ? SDK_VERSION
      : options.expectedVersion;
  let compatibility: Promise<void> | null = null;

  /** TASK-527 gate: probe once, cache the verdict (incl. rejection). */
  async function ensureCompatible(): Promise<void> {
    if (expectedVersion === null) return;
    compatibility ??= (async () => {
      const output = await probeBinaryVersion(options.cliPath);
      assertBinaryVersionCompatible({
        binaryName: "editor-scene-cli",
        binaryPath: options.cliPath,
        actualVersion: parseBinaryVersion(output),
        detail: output.trim().slice(0, 200) || undefined,
        expectedVersion,
      });
    })();
    await compatibility;
  }

  async function writeSceneFile(document: SceneDocument): Promise<string> {
    const dir = await mkdtemp(join(options.tmpDir ?? tmpdir(), "editor-sdk-"));
    tempDirs.push(dir);
    const filePath = join(dir, "scene.json");
    await writeFile(filePath, JSON.stringify(document, null, 2));
    return filePath;
  }

  async function run(args: string[]): Promise<CliRunResult> {
    await ensureCompatible();
    return new Promise<CliRunResult>((resolvePromise) => {
      const child = spawn(options.cliPath, args);
      let stdout = "";
      let stderr = "";
      child.stdout?.on("data", (chunk) => {
        stdout += String(chunk);
      });
      child.stderr?.on("data", (chunk) => {
        stderr += String(chunk);
      });
      child.on("error", (error) => {
        resolvePromise({
          exitCode: -1,
          stdout,
          stderr: stderr || error.message,
        });
      });
      child.on("close", (code) => {
        resolvePromise({ exitCode: code ?? -1, stdout, stderr });
      });
    });
  }

  async function dispose(): Promise<void> {
    for (const dir of tempDirs.splice(0)) {
      await rm(dir, { recursive: true, force: true });
    }
  }

  return { run, writeSceneFile, validate: ensureCompatible, dispose };
}
