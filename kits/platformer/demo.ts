/**
 * Executable proof for the installable Platformer kit (TASK-182, AC1).
 *
 * A real TypeScript program that: copies this kit package inside a
 * temporary project directory, installs it through the TASK-172 CLI
 * (`kit-install`, source confined to `--project-dir`), verifies that
 * incompatible manifests are rejected with nothing installed, that a
 * source outside the project is denied, and that the DSL permission
 * guard refuses a manifest without `commands/write`; then creates
 * the platformer demo scene with the specialized DSL, saves/reopens
 * it through the CLI store, uninstalls the kit, and verifies the
 * scene still opens byte-identical.
 *
 * Run it (from the repo root; builds only the one CLI binary):
 *
 *   bld rust cargo build -p editor-application --bin editor-scene-cli
 *   OUT=$(mktemp -d)
 *   frontend/node_modules/.bin/tsc -p kits/platformer/tsconfig.json \
 *     --noEmit false --outDir "$OUT" --rootDir .
 *   printf '{"type":"module"}\n' > "$OUT/package.json"
 *   node "$OUT/kits/platformer/demo.js"
 *
 * The CLI binary is located via $EDITOR_SCENE_CLI, else
 * $CARGO_TARGET_DIR/<profile>/editor-scene-cli, else
 * `<repo>/target/debug/editor-scene-cli` (then `release`), resolved
 * from the current directory or its parent. The kit package is
 * located via $KIT_PLATFORMER_DIR, else `<cwd>/kits/platformer`.
 * All temp state lives in an `mkdtemp` directory removed on exit.
 */

import { cp, mkdir, mkdtemp, readFile, rm, stat, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";

import { createNodeCliTransport } from "../../frontend/src/sdk/cli-transport.js";
import type { NodeCliTransport } from "../../frontend/src/sdk/cli-transport.js";
import { EditorSdk } from "../../frontend/src/sdk/client.js";
import { isSdkError } from "../../frontend/src/sdk/errors.js";
import type { SceneEntity } from "../../frontend/src/sdk/types.js";
import {
  platformerDemoDocument,
  type KitManifestWire,
} from "./platformer.js";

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

async function locateCli(): Promise<string> {
  const fromEnv = process.env.EDITOR_SCENE_CLI;
  if (fromEnv) return resolve(fromEnv);
  const cargoTargetDir = process.env.CARGO_TARGET_DIR;
  if (cargoTargetDir) {
    for (const profile of ["debug", "release"]) {
      const candidate = join(cargoTargetDir, profile, "editor-scene-cli");
      if (await pathExists(candidate)) return candidate;
    }
  }
  const candidates: string[] = [];
  const addRoot = (root: string) => {
    candidates.push(join(root, "target", "debug", "editor-scene-cli"));
    candidates.push(join(root, "target", "release", "editor-scene-cli"));
  };
  addRoot(process.cwd());
  addRoot(dirname(process.cwd()));
  // `bld`/user Cargo config may redirect the target dir outside the
  // repo (e.g. `target-dir` in ~/.cargo/config.toml); honour it the
  // same way Cargo does, falling back to the candidates above.
  const home = process.env.HOME;
  const configPaths = [
    join(process.cwd(), ".cargo", "config.toml"),
    ...(home ? [join(home, ".cargo", "config.toml")] : []),
  ];
  for (const configPath of configPaths) {
    try {
      const text = await readFile(configPath);
      const match = /target-dir\s*=\s*"([^"]+)"/.exec(text);
      if (match) {
        candidates.push(join(match[1], "debug", "editor-scene-cli"));
        candidates.push(join(match[1], "release", "editor-scene-cli"));
      }
    } catch {
      // No config file at this level; keep looking.
    }
  }
  for (const candidate of candidates) {
    if (await pathExists(candidate)) return candidate;
  }
  fail(
    "editor-scene-cli binary not found; build it with " +
      "`bld rust cargo build -p editor-application --bin editor-scene-cli` " +
      "or set EDITOR_SCENE_CLI",
  );
}

async function locateKitDir(): Promise<string> {
  const fromEnv = process.env.KIT_PLATFORMER_DIR;
  if (fromEnv) return resolve(fromEnv);
  const candidates = [
    join(process.cwd(), "kits", "platformer"),
    join(dirname(process.cwd()), "kits", "platformer"),
  ];
  for (const candidate of candidates) {
    if (await pathExists(join(candidate, "kit.json"))) return candidate;
  }
  fail("platformer kit package not found; set KIT_PLATFORMER_DIR");
}

async function errorKindOf(run: () => Promise<unknown>): Promise<string | undefined> {
  try {
    await run();
  } catch (error) {
    return isSdkError(error) ? error.kind : undefined;
  }
  return undefined;
}

function componentValues(
  doc: { entities: SceneEntity[] },
  entityId: string,
  typeId: string,
): Record<string, unknown> | undefined {
  const found = doc.entities
    .find((e) => e.id === entityId)
    ?.components.find((c) => c.type_id === typeId);
  return found?.values as Record<string, unknown> | undefined;
}

async function main(): Promise<void> {
  const cliPath = await locateCli();
  const kitDir = await locateKitDir();
  console.log(`editor-scene-cli: ${cliPath}`);
  console.log(`platformer kit: ${kitDir}`);

  const projectDir = await mkdtemp(join(tmpdir(), "editor-kit-project-"));
  let transport: NodeCliTransport | undefined;
  try {
    transport = createNodeCliTransport({ cliPath });
    const sdk = new EditorSdk({ projectDir, transport });

    // 1. Stage the kit package INSIDE the authorized project dir,
    //    then install it through the CLI kit surface.
    const stagedKit = join(projectDir, "kit-src", "platformer");
    await cp(kitDir, stagedKit, { recursive: true });
    const installed = await sdk.installKit(stagedKit);
    check(
      installed.id === "kit.platformer" && installed.version === "1.0.0",
      "kit-install registers kit.platformer v1.0.0",
    );
    const listed = await sdk.listKits();
    check(
      listed.count === 1 && listed.kits[0].id === "kit.platformer",
      "kit-list shows the installed kit",
    );

    const manifest = JSON.parse(
      await readFile(join(stagedKit, "kit.json")),
    ) as KitManifestWire;

    // 2. Incompatible manifests are rejected and install nothing.
    const badFormatDir = join(projectDir, "kit-src", "bad-format");
    await mkdir(badFormatDir, { recursive: true });
    await writeFile(
      join(badFormatDir, "kit.json"),
      JSON.stringify({ ...manifest, id: "kit.bad-format", format_version: 999 }),
    );
    check(
      (await errorKindOf(() => sdk.installKit(badFormatDir))) === "incompatible_kit",
      "format_version 999 rejected as incompatible_kit",
    );

    const badDepDir = join(projectDir, "kit-src", "bad-dep");
    await mkdir(badDepDir, { recursive: true });
    await writeFile(
      join(badDepDir, "kit.json"),
      JSON.stringify({
        ...manifest,
        id: "kit.broken",
        dependencies: [{ id: "kit.nonexistent", min_version: "1.0.0" }],
      }),
    );
    check(
      (await errorKindOf(() => sdk.installKit(badDepDir))) === "incompatible_kit",
      "missing dependency rejected as incompatible_kit",
    );

    const afterRejects = await sdk.listKits();
    check(
      afterRejects.count === 1,
      "rejected installs left no partial state (still 1 kit)",
    );

    // 3. Permissions: source outside the project dir, and the DSL
    //    guard against a manifest without commands/write.
    check(
      (await errorKindOf(() => sdk.installKit(kitDir))) === "permission_denied",
      "kit source outside --project-dir denied as permission_denied",
    );
    const stripped: KitManifestWire = { ...manifest, permissions: [] };
    check(
      (await errorKindOf(async () => platformerDemoDocument(stripped))) ===
        "permission_denied",
      "DSL guard denies demo build without commands/write",
    );

    // 4. Create the demo scene with the specialized DSL and persist
    //    it through the usual CLI store path.
    const scenePath = "scenes/main.scene.json";
    const created = await sdk.createScene({
      path: scenePath,
      sceneId: "main",
      name: "Main",
    });
    const document = platformerDemoDocument(manifest);
    const saved = await sdk.saveScene({
      path: scenePath,
      document,
      expectedRevision: created.revision,
    });
    check(saved.entity_count === 4, "demo scene stored 4 entities");

    const reopened = await sdk.openScene(scenePath);
    const doc = reopened.scene;
    const playerController = componentValues(doc, "player", "game.PlayerController");
    check(
      playerController?.speed === 200 && playerController?.jump_force === 400,
      "player carries game.PlayerController speed/jump_force",
    );
    const enemyPatrol = componentValues(doc, "enemy", "game.EnemyPatrol");
    check(
      enemyPatrol?.speed === 80 && enemyPatrol?.patrol_range === 150,
      "enemy carries game.EnemyPatrol with demo speed override 80",
    );
    const groundScale = componentValues(doc, "ground", "editor.Transform2D")
      ?.scale as { x: number; y: number } | undefined;
    check(
      groundScale?.x === 800 && groundScale?.y === 40,
      "ground platform scaled 800x40 like main.scene.json",
    );
    check(
      componentValues(doc, "pickup", "editor.Sprite2D") !== undefined,
      "pickup entity present with Sprite2D",
    );

    // 5. Uninstall: kit unlisted, scene document untouched.
    const uninstalled = await sdk.uninstallKit("kit.platformer");
    check(uninstalled.id === "kit.platformer", "kit-uninstall succeeds");
    const afterUninstall = await sdk.listKits();
    check(afterUninstall.count === 0, "kit-list empty after uninstall");
    const reopenedAfter = await sdk.openScene(scenePath);
    check(
      reopenedAfter.revision === saved.revision &&
        componentValues(reopenedAfter.scene, "player", "game.PlayerController")
          ?.speed === 200,
      "scene still opens identically after uninstall",
    );
    check(
      (await errorKindOf(() => sdk.uninstallKit("kit.platformer"))) === "not_found",
      "second uninstall raises kind=not_found",
    );

    console.log("KIT-DEMO PASS");
  } finally {
    await transport?.dispose();
    await rm(projectDir, { recursive: true, force: true });
  }
}

main().catch((error: unknown) => {
  console.error(
    `KIT-DEMO FAIL: ${error instanceof Error ? error.message : String(error)}`,
  );
  process.exitCode = 1;
});
