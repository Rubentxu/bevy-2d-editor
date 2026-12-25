/**
 * Executable persistent-transport + runtime proof (TASK-194).
 *
 * One real TypeScript program that: authors a scene through the
 * persistent transport with the unchanged `EditorSdk`, launches it
 * in a real headless runtime session, steps/inspects it, cancels a
 * long run (proving the session stops and stays responsive),
 * exports the compiled scene source, and checks error parity with
 * the short transport (plus its `transport` rejection of runtime
 * operations). The server process is shut down cleanly via
 * `dispose()`; all temp state is removed on exit.
 *
 * Run it (from the repo root; builds only the two binaries):
 *
 *   bld rust cargo build -p editor-application \
 *     --bin editor-scene-cli --bin editor-sdk-server
 *   OUT=$(mktemp -d)
 *   frontend/node_modules/.bin/tsc -p frontend/src/sdk/tsconfig.json \
 *     --noEmit false --outDir "$OUT" --rootDir frontend/src/sdk
 *   printf '{"type":"module"}\n' > "$OUT/package.json"
 *   EDITOR_SCENE_CLI=<fresh editor-scene-cli> \
 *   EDITOR_SDK_SERVER=<fresh editor-sdk-server> \
 *   node "$OUT/persistent-roundtrip.js"
 *
 * Binaries are located via $EDITOR_SCENE_CLI / $EDITOR_SDK_SERVER,
 * else $CARGO_TARGET_DIR/<profile>/, else `<repo>/target/<profile>/`.
 */

import { mkdtemp, rm, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { component, transform2D, vec2 } from "./builders.js";
import { createNodeCliTransport } from "./cli-transport.js";
import { EditorSdk } from "./client.js";
import { isSdkError } from "./errors.js";
import { createNodePersistentTransport } from "./persistent-transport.js";

function fail(message: string): never {
  throw new Error(message);
}

function check(condition: boolean, label: string): void {
  if (!condition) fail(`ASSERT FAILED: ${label}`);
  console.log(`PASS ${label}`);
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
    // import.meta.url unavailable under some loaders; cwd candidates suffice.
  }
  for (const candidate of candidates) {
    if (await pathExists(candidate)) return candidate;
  }
  fail(
    `${binaryName} binary not found; build it with ` +
      "`bld rust cargo build -p editor-application` " +
      `or set ${envName}`,
  );
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

async function main(): Promise<void> {
  const cliPath = await locateBinary("EDITOR_SCENE_CLI", "editor-scene-cli");
  const serverPath = await locateBinary(
    "EDITOR_SDK_SERVER",
    "editor-sdk-server",
  );

  const root = await mkdtemp(join(tmpdir(), "editor-sdk194-"));
  const projectDir = join(root, "project");
  let persistentSdk: EditorSdk | null = null;
  let shortSdk: EditorSdk | null = null;
  try {
    // ── Authoring through the persistent transport (unchanged SDK) ──
    const persistentTransport = createNodePersistentTransport({
      serverPath,
      projectDir,
      timeoutMs: 60_000,
    });
    persistentSdk = new EditorSdk({
      projectDir,
      transport: persistentTransport,
    });

    const scenePath = "scenes/main.scene.json";
    await persistentSdk.createScene({ path: scenePath, sceneId: "main" });
    await persistentSdk.createEntity({
      path: scenePath,
      id: "player",
      name: "Player",
      components: [
        component("editor.Name", { name: "Player" }),
        transform2D(vec2(0, 0)),
        component("game.PlayerController", { speed: 200 }),
      ],
    });
    const fetched = await persistentSdk.getEntity(scenePath, "player");
    check(
      fetched.entity.name === "Player",
      "entity-create + entity-get via persistent transport",
    );

    // ── Runtime session: launch, step, input, inspect ──
    const launched = await persistentSdk.launchRuntime(scenePath);
    check(
      launched.entity_count === 1,
      "runtime.launch spawns the scene entities",
    );
    const sessionId = launched.session_id;

    const stepped = await persistentSdk.stepRuntime(sessionId, {
      ticks: 3,
      input: { right: true },
    });
    const player = stepped.snapshot.entities.find((e) => e.name === "Player");
    check(stepped.snapshot.tick_count === 3, "runtime.step advances 3 ticks");
    check(
      player !== undefined && Math.abs(player.translation[0] - 60) < 0.5,
      `player moved right 3 ticks (x≈60, got ${player?.translation[0]})`,
    );

    await persistentSdk.setRuntimeInput(sessionId, { left: true });
    const inspected = await persistentSdk.inspectRuntime(sessionId);
    check(
      inspected.tick_count === 3,
      "runtime.input does not tick; inspect agrees",
    );

    // ── Cancellable long run ──
    const runPromise = persistentSdk.runRuntime(sessionId, {
      ticks: 5_000_000,
      input: { right: true },
      timeoutMs: 120_000,
    });
    await sleep(250);
    await persistentSdk.cancelRuntime(sessionId).catch(() => undefined);
    const run = await runPromise;
    check(run.cancelled === true, "runtime.run reports cancellation");
    check(
      run.ticks_executed > 0 && run.ticks_executed < 5_000_000,
      `run stopped early (executed ${run.ticks_executed} of 5000000)`,
    );
    const after = await persistentSdk.inspectRuntime(sessionId);
    check(
      after.tick_count === 3 + run.ticks_executed,
      "session stays responsive after cancel; tick count matches",
    );

    // ── Export compiled scene source, verify artifact ──
    const exported = await persistentSdk.exportScene(scenePath, {
      outputPath: join(projectDir, "export", "scene.rs"),
    });
    check(exported.entity_count === 1, "runtime.export covers the scene");
    check(
      /^[0-9a-f]{64}$/.test(exported.sha256) && exported.size_bytes > 0,
      `runtime.export wrote a hash-verified artifact (${exported.size_bytes} bytes)`,
    );
    const artifact = (await stat(exported.output_path)) as { size: number };
    check(
      artifact.size === exported.size_bytes,
      "export artifact size matches the report",
    );

    await persistentSdk.closeRuntime(sessionId);
    await persistentSdk.close();
    persistentSdk = null;
    check(true, "persistent server shut down cleanly (dispose)");

    // ── Error parity with the short transport ──
    const shortTransport = createNodeCliTransport({ cliPath });
    shortSdk = new EditorSdk({ projectDir, transport: shortTransport });

    let persistentKind = "";
    let shortKind = "";
    const parityTransport = createNodePersistentTransport({
      serverPath,
      projectDir,
    });
    try {
      await new EditorSdk({
        projectDir,
        transport: parityTransport,
      }).getScene("scenes/missing.scene.json");
    } catch (error) {
      if (isSdkError(error)) persistentKind = error.kind;
    }
    await parityTransport.dispose();
    try {
      await shortSdk.getScene("scenes/missing.scene.json");
    } catch (error) {
      if (isSdkError(error)) shortKind = error.kind;
    }
    check(
      persistentKind === "not_found" && shortKind === "not_found",
      `error parity: both transports report not_found (got ${persistentKind}/${shortKind})`,
    );

    // Runtime operations need the persistent transport.
    let runtimeKind = "";
    try {
      await shortSdk.launchRuntime(scenePath);
    } catch (error) {
      if (isSdkError(error)) runtimeKind = error.kind;
    }
    check(
      runtimeKind === "transport",
      "short transport rejects runtime ops with kind=transport",
    );

    await shortTransport.dispose();
    shortSdk = null;
    console.log("ALL PASS persistent-roundtrip (TASK-194)");
  } finally {
    await persistentSdk?.close().catch(() => undefined);
    await shortSdk?.close().catch(() => undefined);
    await rm(root, { recursive: true, force: true });
  }
}

main().catch((error) => {
  console.error(
    error instanceof Error ? (error.stack ?? error.message) : String(error),
  );
  process.exit(1);
});
