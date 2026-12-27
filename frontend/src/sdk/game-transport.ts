/**
 * Node.js transport for `GameSdk` (TASK-587): spawns the
 * `editor-build-cli` binary per operation.
 *
 * Node-only by design — like `./cli-transport.js` it must be
 * imported explicitly and is never re-exported from `index.ts`.
 * Each `run` is awaited to completion; `play` returns as soon
 * as the game session is spawned (the CLI detaches the game
 * with stdio redirected, so this promise never waits on the
 * game's lifetime). `dispose()` is a no-op kept for symmetry
 * with the other Node transports: this transport holds no
 * child processes or temp files between calls.
 *
 * Version gate: before the first operation the transport
 * probes `<cliPath> --version` once and requires the exact SDK
 * version (`SDK_VERSION`), rejecting with
 * `incompatible_version` naming both versions and the binary
 * path. Pass `expectedVersion: null` to disable (mismatched
 * development builds only).
 */

import { spawn } from "node:child_process";

import type { CliRunResult } from "./client.js";
import type { GameCliTransport } from "./game.js";
import {
  SDK_VERSION,
  assertBinaryVersionCompatible,
  parseBinaryVersion,
} from "./errors.js";

export interface NodeGameCliTransportOptions {
  /** Absolute path of the built `editor-build-cli` binary. */
  cliPath: string;
  /**
   * Native binary version required, exact match (default:
   * {@link SDK_VERSION}). Pass `null` to disable the gate.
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

export interface NodeGameCliTransport extends GameCliTransport {
  dispose(): Promise<void>;
}

export function createNodeGameCliTransport(
  options: NodeGameCliTransportOptions,
): NodeGameCliTransport {
  const expectedVersion =
    options.expectedVersion === undefined
      ? SDK_VERSION
      : options.expectedVersion;
  let compatibility: Promise<void> | null = null;

  /** Version gate: probe once, cache the verdict (incl. rejection). */
  async function ensureCompatible(): Promise<void> {
    if (expectedVersion === null) return;
    compatibility ??= (async () => {
      const output = await probeBinaryVersion(options.cliPath);
      assertBinaryVersionCompatible({
        binaryName: "editor-build-cli",
        binaryPath: options.cliPath,
        actualVersion: parseBinaryVersion(output),
        detail: output.trim().slice(0, 200) || undefined,
        expectedVersion,
      });
    })();
    await compatibility;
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
    // No children or temp files are held between calls.
  }

  return { run, validate: ensureCompatible, dispose };
}
