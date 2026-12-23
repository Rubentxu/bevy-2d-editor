/**
 * Executable authoring proof for the TypeScript SDK (TASK-174, AC1).
 *
 * A real TypeScript program that: discovers capabilities from the
 * TASK-171 inventory, creates a scene, authors entities (with
 * components) plus a placed Scene Asset instance through the
 * builders, saves it through the TASK-172 CLI with an optimistic
 * revision guard, reopens it, and verifies the content — including
 * the discriminated error paths (`not_found`, `revision_conflict`).
 *
 * Run it (from the repo root; builds only the one CLI binary, no
 * test suites):
 *
 *   bld rust cargo build -p editor-application --bin editor-scene-cli
 *   OUT=$(mktemp -d)
 *   frontend/node_modules/.bin/tsc -p frontend/src/sdk/tsconfig.json \
 *     --noEmit false --outDir "$OUT" --rootDir frontend/src/sdk
 *   printf '{"type":"module"}\n' > "$OUT/package.json"
 *   node "$OUT/authoring-roundtrip.js"
 *
 * The CLI binary is located via $EDITOR_SCENE_CLI, else
 * $CARGO_TARGET_DIR/<profile>/editor-scene-cli, else
 * `<repo>/target/debug/editor-scene-cli` (then `release`), resolved
 * from the current directory or its parent. All temp state lives in
 * `mkdtemp` directories and is removed on exit.
 */

import { mkdtemp, rm, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import {
  childRelationship,
  entity,
  placeInstance,
  scene,
  sceneAsset,
  sprite2D,
  transform2D,
  vec2,
} from "./builders.js";
import { createNodeCliTransport } from "./cli-transport.js";
import type { NodeCliTransport } from "./cli-transport.js";
import { EditorSdk } from "./client.js";
import { isSdkError } from "./errors.js";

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
  // Compiled output lives in a temp dir; the repo root is found by
  // walking up from this file's source location when available, and
  // from the cwd otherwise (the documented invocation runs from the
  // repo root or from `frontend/`).
  const candidates: string[] = [];
  const addRoot = (root: string) => {
    candidates.push(join(root, "target", "debug", "editor-scene-cli"));
    candidates.push(join(root, "target", "release", "editor-scene-cli"));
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
    "editor-scene-cli binary not found; build it with " +
      "`bld rust cargo build -p editor-application --bin editor-scene-cli` " +
      "or set EDITOR_SCENE_CLI",
  );
}

async function main(): Promise<void> {
  const cliPath = await locateCli();
  console.log(`editor-scene-cli: ${cliPath}`);

  const projectDir = await mkdtemp(join(tmpdir(), "editor-sdk-project-"));
  let transport: NodeCliTransport | undefined;
  try {
    transport = createNodeCliTransport({ cliPath });
    const sdk = new EditorSdk({ projectDir, transport });

    // 1. Capability discovery comes from the TASK-171 inventory.
    const inventory = await sdk.capabilities();
    check(inventory.version === 1, "capabilities version is 1");
    const available = await sdk.availableOperations();
    check(
      available.some(
        (c) => c.id === "scene.create" && c.adapter === "editor-application",
      ),
      "inventory advertises scene.create via editor-application",
    );

    // 2. Author a Scene Asset (in-process builder) and a scene batch
    //    with entities, components, and one placed asset instance.
    const heroAsset = sceneAsset("hero", "actors/hero", "actor")
      .assetEntity({
        localId: "root",
        name: "Hero",
        components: [transform2D(vec2(0, 0)), sprite2D({ anchor: "Center" })],
      })
      .assetEntity({ localId: "cape", localPath: "root/cape", name: "Cape" })
      .relationship(childRelationship("root", "cape"))
      .build();
    check(
      heroAsset.role === "actor" && heroAsset.entities.length === 2,
      "sceneAsset builder emits a 2-entity actor asset",
    );

    const scenePath = "scenes/main.scene.json";
    const created = await sdk.createScene({
      path: scenePath,
      sceneId: "main",
      name: "Main",
    });
    check(
      created.ok && created.entity_count === 0,
      "createScene made an empty scene",
    );

    const document = scene("main", "Main")
      .entity(
        entity("player", "Player")
          .component(transform2D(vec2(100, 200)))
          .component(
            sprite2D({ color: { r: 1, g: 0, b: 0, a: 1 }, anchor: "Center" }),
          ),
      )
      .entity(entity("player_cape", "Cape").parent("player"))
      .instance(
        placeInstance({
          instanceId: "hero_1",
          assetRef: heroAsset.logical_path,
          assetVersionSeen: heroAsset.version,
          instanceComponents: [transform2D(vec2(40, 80))],
        }),
      )
      .build();

    // 3. Save the whole batch in one call, guarded by the revision.
    const saved = await sdk.saveScene({
      path: scenePath,
      document,
      expectedRevision: created.revision,
    });
    check(saved.entity_count === 2, "saveScene stored 2 entities");

    // 4. Reopen and verify content survived the CLI store round-trip.
    const reopened = await sdk.openScene(scenePath);
    const doc = reopened.scene;
    check(
      reopened.revision === saved.revision,
      "reopen reports the saved revision",
    );
    check(
      doc.scene_id === "main" && doc.name === "Main",
      "scene id/name round-trip",
    );
    const player = doc.entities.find((e) => e.id === "player");
    check(player !== undefined, "player entity present after reopen");
    const transform = player?.components.find(
      (c) => c.type_id === "editor.Transform2D",
    );
    const translation = transform?.values.translation as
      { x: number; y: number } | undefined;
    check(
      translation?.x === 100 && translation?.y === 200,
      "Transform2D translation round-trips through the CLI store",
    );
    const cape = doc.entities.find((e) => e.id === "player_cape");
    check(cape?.parent === "player", "entity hierarchy round-trips");
    const instance = doc.instances?.hero_1;
    check(
      instance?.asset_ref === "actors/hero" &&
        instance.asset_version_seen === 1,
      "placed asset instance round-trips",
    );
    const metadata = await sdk.getScene(scenePath);
    check(metadata.entity_count === 2, "getScene entity_count matches");

    // 5. Discriminated error paths.
    let notFoundKind: string | undefined;
    try {
      await sdk.openScene("scenes/missing.scene.json");
    } catch (error) {
      if (isSdkError(error)) notFoundKind = error.kind;
    }
    check(notFoundKind === "not_found", "missing scene raises kind=not_found");

    let conflictKind: string | undefined;
    try {
      await sdk.saveScene({
        path: scenePath,
        document,
        expectedRevision: created.revision, // stale: already saved once
      });
    } catch (error) {
      conflictKind = isSdkError(error) ? error.kind : undefined;
      if (isSdkError(error) && error.info.kind === "revision_conflict") {
        check(
          error.info.actualRevision === saved.revision,
          "revision_conflict carries the actual stored revision",
        );
      }
    }
    check(
      conflictKind === "revision_conflict",
      "stale save raises kind=revision_conflict",
    );

    console.log("ROUNDTRIP PASS");
  } finally {
    await transport?.dispose();
    await rm(projectDir, { recursive: true, force: true });
  }
}

main().catch((error: unknown) => {
  console.error(
    `ROUNDTRIP FAIL: ${error instanceof Error ? error.message : String(error)}`,
  );
  process.exitCode = 1;
});
