/**
 * 100-operation transport comparison (TASK-194, AC1).
 *
 * The SAME batch of 100 SDK operations runs through both transports
 * against equivalent fresh projects:
 *
 *   ops  1–40   createEntity e0..e39        (mutations)
 *   ops 41–70   getEntity e0..e29           (reads)
 *   ops 71–90   setComponentField e0..e19   (mutations, translation.x)
 *   ops 91–100  getScene                    (reads)
 *
 * Method: each transport gets one uncounted warmup operation (binary
 * cache-warm), then the timed batch runs back to back on the same
 * machine. The short transport's per-operation process spawn is
 * inside its measured time; the persistent transport's one-time
 * server start is inside its first operation. Per-operation results
 * are compared deep-equal (not merely "no error"); the batch wall
 * times are reported. Byte counts are never presented as tokens.
 *
 * Run like persistent-roundtrip.ts (see its header); this program
 * is `transport-benchmark.js` in the compiled output.
 */

import { mkdtemp, rm, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { component, transform2D, vec2 } from "./builders.js";
import { createNodeCliTransport } from "./cli-transport.js";
import { EditorSdk } from "./client.js";
import { createNodePersistentTransport } from "./persistent-transport.js";

function fail(message: string): never {
  throw new Error(message);
}

async function pathExists(path: string): Promise<boolean> {
  try {
    await stat(path);
    return true;
  } catch {
    return false;
  }
}

async function locateBinary(
  envName: string,
  binaryName: string,
): Promise<string> {
  const fromEnv = process.env[envName];
  if (fromEnv) return resolve(fromEnv);
  const cargoTargetDir = process.env.CARGO_TARGET_DIR;
  if (cargoTargetDir) {
    for (const profile of ["debug", "release"]) {
      const candidate = join(cargoTargetDir, profile, binaryName);
      if (await pathExists(candidate)) return candidate;
    }
  }
  const candidates: string[] = [];
  const addRoot = (root: string) => {
    candidates.push(join(root, "target", "debug", binaryName));
    candidates.push(join(root, "target", "release", binaryName));
  };
  addRoot(process.cwd());
  addRoot(dirname(process.cwd()));
  try {
    addRoot(
      resolve(dirname(fileURLToPath(import.meta.url)), "..", "..", "..", ".."),
    );
  } catch {
    // cwd candidates suffice under some loaders.
  }
  for (const candidate of candidates) {
    if (await pathExists(candidate)) return candidate;
  }
  fail(`${binaryName} not found; build it or set ${envName}`);
}

const SCENE = "scenes/bench.scene.json";

/** The declared 100-operation batch; returns stringified results. */
async function runBatch(sdk: EditorSdk): Promise<string[]> {
  const results: string[] = [];
  for (let i = 0; i < 40; i++) {
    const entity = await sdk.createEntity({
      path: SCENE,
      id: `e${i}`,
      name: `Entity${i}`,
      components: [
        component("editor.Name", { name: `Entity${i}` }),
        transform2D(vec2(i, 0)),
      ],
    });
    results.push(JSON.stringify(entity));
  }
  for (let i = 0; i < 30; i++) {
    results.push(JSON.stringify(await sdk.getEntity(SCENE, `e${i}`)));
  }
  for (let i = 0; i < 20; i++) {
    const updated = await sdk.setComponentField({
      path: SCENE,
      entityId: `e${i}`,
      typeId: "editor.Transform2D",
      fieldPath: "translation.x",
      value: i * 10,
    });
    results.push(JSON.stringify(updated));
  }
  for (let i = 0; i < 10; i++) {
    results.push(JSON.stringify(await sdk.getScene(SCENE)));
  }
  return results;
}

async function measure(
  label: string,
  makeSdk: (projectDir: string) => {
    sdk: EditorSdk;
    close: () => Promise<void>;
  },
): Promise<{ results: string[]; elapsedMs: number }> {
  const root = await mkdtemp(join(tmpdir(), "editor-bench194-"));
  const projectDir = join(root, "project");
  const { sdk, close } = makeSdk(projectDir);
  try {
    await sdk.createScene({ path: SCENE, sceneId: "bench" });
    await sdk.getScene(SCENE); // uncounted warmup (binaries/processes warm)
    const start = performance.now();
    const results = await runBatch(sdk);
    const elapsedMs = performance.now() - start;
    console.log(
      `${label}: ${results.length} ops in ${elapsedMs.toFixed(1)} ms`,
    );
    return { results, elapsedMs };
  } finally {
    await close();
    await rm(root, { recursive: true, force: true });
  }
}

async function main(): Promise<void> {
  const cliPath = await locateBinary("EDITOR_SCENE_CLI", "editor-scene-cli");
  const serverPath = await locateBinary(
    "EDITOR_SDK_SERVER",
    "editor-sdk-server",
  );

  const short = await measure("short (spawn per op)", (projectDir) => {
    const transport = createNodeCliTransport({ cliPath });
    return {
      sdk: new EditorSdk({ projectDir, transport }),
      close: () => transport.dispose(),
    };
  });

  const persistent = await measure("persistent (one server)", (projectDir) => {
    const transport = createNodePersistentTransport({
      serverPath,
      projectDir,
      timeoutMs: 120_000,
    });
    return {
      sdk: new EditorSdk({ projectDir, transport }),
      close: () => transport.dispose(),
    };
  });

  if (short.results.length !== 100 || persistent.results.length !== 100) {
    fail(
      `expected 100 results per transport, got ${short.results.length}/${persistent.results.length}`,
    );
  }
  let identical = 0;
  for (let i = 0; i < 100; i++) {
    if (short.results[i] === persistent.results[i]) identical++;
  }
  console.log(
    `identical results: ${identical}/100` +
      ` | short ${short.elapsedMs.toFixed(1)} ms` +
      ` | persistent ${persistent.elapsedMs.toFixed(1)} ms`,
  );
  if (identical !== 100) {
    for (let i = 0; i < 100; i++) {
      if (short.results[i] !== persistent.results[i]) {
        fail(
          `op ${i + 1} differs:\n short:      ${short.results[i]}\n persistent: ${persistent.results[i]}`,
        );
      }
    }
  }
  console.log("ALL PASS transport-benchmark (TASK-194): 100/100 identical");
}

main().catch((error) => {
  console.error(
    error instanceof Error ? (error.stack ?? error.message) : String(error),
  );
  process.exit(1);
});
