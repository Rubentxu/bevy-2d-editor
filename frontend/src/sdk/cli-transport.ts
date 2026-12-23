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
 */

import { spawn } from "node:child_process";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

import type { CliRunResult, CliTransport } from "./client.js";
import type { SceneDocument } from "./types.js";

export interface NodeCliTransportOptions {
  /** Absolute path of the built `editor-scene-cli` binary. */
  cliPath: string;
  /** Parent directory for temp scene files (default: OS tmpdir). */
  tmpDir?: string;
}

export interface NodeCliTransport extends CliTransport {
  /** Removes temp scene files/dirs created through this transport. */
  dispose(): Promise<void>;
}

export function createNodeCliTransport(
  options: NodeCliTransportOptions,
): NodeCliTransport {
  const tempDirs: string[] = [];

  async function writeSceneFile(document: SceneDocument): Promise<string> {
    const dir = await mkdtemp(join(options.tmpDir ?? tmpdir(), "editor-sdk-"));
    tempDirs.push(dir);
    const filePath = join(dir, "scene.json");
    await writeFile(filePath, JSON.stringify(document, null, 2));
    return filePath;
  }

  async function run(args: string[]): Promise<CliRunResult> {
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

  return { run, writeSceneFile, dispose };
}
