/**
 * Executable authoring-operations proof for the TypeScript SDK
 * (TASK-192, AC1).
 *
 * A real TypeScript program that: creates a scene, then authors it
 * through single semantic operations only (create/add/rename/
 * reparent/set-field entities and components — never by sending the
 * whole document), imports a real binary asset file, creates a Scene
 * Asset, adds its entity, paints/erases a tile, places and removes an
 * instance, reopens everything and verifies persistence — plus the
 * discriminated error paths (`not_found`, `already_exists`,
 * `invalid_input`, `revision_conflict`).
 *
 * Run it (from the repo root; builds only the one CLI binary):
 *
 *   bld rust cargo build -p editor-application --bin editor-scene-cli
 *   OUT=$(mktemp -d)
 *   frontend/node_modules/.bin/tsc -p frontend/src/sdk/tsconfig.json \
 *     --noEmit false --outDir "$OUT" --rootDir frontend/src/sdk
 *   printf '{"type":"module"}\n' > "$OUT/package.json"
 *   node "$OUT/authoring-operations-roundtrip.js"
 *
 * The CLI binary is located via $EDITOR_SCENE_CLI, else
 * $CARGO_TARGET_DIR/<profile>/editor-scene-cli, else
 * `<repo>/target/debug/editor-scene-cli` (then `release`). All temp
 * state lives in `mkdtemp` directories and is removed on exit. The
 * TileLayer creation goes through the SDK `createTileLayer`
 * operation (TASK-564) — no direct file write prepares the layer.
 */

import { mkdtemp, readFile, rm, stat, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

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
    // cwd candidates suffice.
  }
  for (const candidate of candidates) {
    if (await pathExists(candidate)) return candidate;
  }
  return fail(
    "editor-scene-cli binary not found; build it with " +
      "`bld rust cargo build -p editor-application --bin editor-scene-cli` " +
      "or set EDITOR_SCENE_CLI",
  );
}

async function errorKindOf(run: () => Promise<unknown>): Promise<string> {
  try {
    await run();
  } catch (error) {
    if (isSdkError(error)) return error.kind;
    throw error;
  }
  return "(no error)";
}

// PNG signature plus payload bytes. The native service stores
// imported bytes verbatim (browser-only image-decode validation is
// a declared GUI-layer concern, TASK-192), so the fixture needs
// real file bytes on disk, not a decodable image.
const PNG_BYTES = new Uint8Array([
  0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49,
  0x48, 0x44, 0x52, 0x74, 0x61, 0x73, 0x6b, 0x31, 0x39, 0x32, 0x00,
]);

async function main(): Promise<void> {
  const cliPath = await locateCli();
  console.log(`editor-scene-cli: ${cliPath}`);

  const projectDir = await mkdtemp(join(tmpdir(), "editor-sdk-authoring-"));
  let transport: NodeCliTransport | undefined;
  try {
    transport = createNodeCliTransport({ cliPath });
    const sdk = new EditorSdk({ projectDir, transport });
    const scenePath = "scenes/main.scene.json";

    // 1. Scene + semantic entity/component authoring (no document sent).
    const created = await sdk.createScene({
      path: scenePath,
      sceneId: "main",
      name: "Main",
    });
    const hero = await sdk.createEntity({
      path: scenePath,
      id: "hero",
      name: "Hero",
      components: [{ type_id: "editor.Transform2D", values: {} }],
    });
    const transform = hero.entity.components.find(
      (c) => c.type_id === "editor.Transform2D",
    );
    const translation = transform?.values.translation as
      { x: number; y: number } | undefined;
    check(
      translation?.x === 0 && translation?.y === 0,
      "createEntity materializes Transform2D schema defaults",
    );

    const sprite = await sdk.addComponent({
      path: scenePath,
      entityId: "hero",
      typeId: "editor.Sprite2D",
      values: { asset: "hero.png" },
    });
    check(
      sprite.component.values.material_preset === "None" &&
        typeof sprite.component.values.material_intensity === "number",
      "addComponent materializes Sprite2D material-preset keys",
    );

    const setField = await sdk.setComponentField({
      path: scenePath,
      entityId: "hero",
      typeId: "editor.Transform2D",
      fieldPath: "translation.x",
      value: 42,
    });
    check(setField.old_value === 0, "setComponentField returns the old value");

    await sdk.createEntity({ path: scenePath, id: "cape", name: "Cape" });
    const reparented = await sdk.reparentEntity({
      path: scenePath,
      id: "cape",
      newParentId: "hero",
    });
    check(reparented.entity.parent === "hero", "reparentEntity nests cape");

    const renamed = await sdk.renameEntity({
      path: scenePath,
      id: "hero",
      newName: "HeroPrime",
    });
    check(
      renamed.entity.name === "HeroPrime" && renamed.entity.id === "hero",
      "renameEntity keeps the stable id",
    );

    const multi = await sdk.setComponentFieldOnMultiple({
      path: scenePath,
      entityIds: ["hero", "cape"],
      typeId: "editor.Transform2D",
      fieldPath: "translation.x",
      value: 7,
    });
    check(multi.updated_count === 1, "multi set-field updates owners only");

    // 2. Real binary import with sidecar.
    const pngPath = join(projectDir, "hero-src.png");
    await writeFile(pngPath, PNG_BYTES);
    const imported = await sdk.importAssetFile({
      fromPath: pngPath,
      name: "hero.png",
      mimeType: "image/png",
    });
    check(
      imported.ok &&
        imported.size_bytes === PNG_BYTES.length &&
        imported.kind === "Texture",
      "importAssetFile stores the binary texture",
    );
    const sidecar = JSON.parse(
      await readFile(
        join(projectDir, "resources", "hero.png.meta.json"),
        "utf8",
      ),
    ) as { mime_type: string; size_bytes: number };
    check(
      sidecar.mime_type === "image/png" &&
        sidecar.size_bytes === PNG_BYTES.length,
      "importAssetFile writes the meta sidecar",
    );

    // 3. Scene Asset: create, add entity, tile paint/erase, place instance.
    const asset = await sdk.createSceneAsset({
      logicalPath: "characters/hero",
      role: "actor",
    });
    check(
      asset.version === 1 && asset.entity_count === 0,
      "createSceneAsset mints v1 body",
    );

    await sdk.addSceneAssetEntity({
      logicalPath: "characters/hero",
      localId: "root",
      name: "HeroRoot",
      components: [{ type_id: "editor.Transform2D", values: {} }],
    });

    const level = await sdk.createSceneAsset({
      logicalPath: "levels/demo",
      role: "level",
    });
    check(level.ok, "createSceneAsset level body created");
    // TASK-564: create the TileLayer through the public SDK
    // operation (no JSON injection into the stored body).
    const levelBodyPath = join(
      projectDir,
      "assets",
      "levels",
      "demo.asset.json",
    );
    await sdk.createTileLayer({
      logicalPath: "levels/demo",
      layerId: "ground",
      name: "Ground",
      tilesetId: "tiles/main",
    });

    await sdk.paintTile({
      logicalPath: "levels/demo",
      layerId: "ground",
      x: 3,
      y: 4,
      tilesetId: "tiles/main",
      localIndex: 9,
    });
    await sdk.paintTile({
      logicalPath: "levels/demo",
      layerId: "ground",
      x: 4,
      y: 4,
      tilesetId: "tiles/main",
      localIndex: 7,
    });
    const paintedBody = JSON.parse(await readFile(levelBodyPath, "utf8")) as {
      layers: Array<{
        id: string;
        name: string;
        tileset_id: string;
        grid: Record<string, { local_index: number }>;
      }>;
    };
    check(
      paintedBody.layers[0]?.id === "ground" &&
        paintedBody.layers[0]?.name === "Ground" &&
        paintedBody.layers[0]?.tileset_id === "tiles/main" &&
        paintedBody.layers[0]?.grid["3,4"]?.local_index === 9 &&
        paintedBody.layers[0]?.grid["4,4"]?.local_index === 7,
      "createTileLayer + paintTile write layer identity and tiles into the asset body",
    );
    await sdk.eraseTile({
      logicalPath: "levels/demo",
      layerId: "ground",
      x: 3,
      y: 4,
    });
    // Reopen through the SDK: identity stable, erased cell gone,
    // neighbouring cell preserved.
    const reopenedLevel = await sdk.openSceneAsset("levels/demo");
    const reopenedLayers = (
      reopenedLevel as unknown as {
        asset: {
          layers: Array<{
            id: string;
            grid: Record<string, unknown>;
          }>;
        };
      }
    ).asset.layers;
    check(
      reopenedLayers[0]?.id === "ground" &&
        reopenedLayers[0]?.grid["3,4"] === undefined &&
        (reopenedLayers[0]?.grid["4,4"] as { local_index: number })?.local_index === 7,
      "eraseTile removes one cell and the neighbour survives reopen",
    );

    const placed = await sdk.placeInstance({
      path: scenePath,
      assetRef: "characters/hero",
      translation: { x: 5, y: 6 },
    });
    check(
      placed.instance.asset_ref === "characters/hero" &&
        placed.instance.id_map.root !== undefined &&
        placed.instance.instance_components?.[0]?.type_id ===
          "editor.Transform2D",
      "placeInstance mints instance + id_map + translation component",
    );

    // 4. Reopen and verify persistence of the semantic operations.
    const reopened = await sdk.openScene(scenePath);
    const heroAfter = reopened.scene.entities.find((e) => e.id === "hero");
    const transformAfter = heroAfter?.components.find(
      (c) => c.type_id === "editor.Transform2D",
    );
    check(
      heroAfter?.name === "HeroPrime" &&
        (transformAfter?.values.translation as { x: number })?.x === 7,
      "reopen shows renamed entity with multi-edited field (42 then 7)",
    );
    const instance = reopened.scene.instances?.[placed.instance.instance_id];
    check(
      instance?.asset_ref === "characters/hero",
      "placed instance persists in scene",
    );
    check(
      reopened.revision !== created.revision,
      "authoring ops advanced the revision",
    );

    await sdk.removeInstance({
      path: scenePath,
      instanceId: placed.instance.instance_id,
    });
    const afterRemove = await sdk.openScene(scenePath);
    check(
      afterRemove.scene.instances?.[placed.instance.instance_id] === undefined,
      "removeInstance deletes the placed instance",
    );

    const schemas = await sdk.listComponentSchemas();
    check(
      schemas.schemas.some((s) => s.type_id === "editor.Sprite2D"),
      "listComponentSchemas advertises built-ins",
    );
    // TASK-570: gameplay-kit schemas are advertised with the same ids
    // the GUI picker shows, in an empty project too.
    check(
      schemas.schemas.some((s) => s.type_id === "game.PlayerController"),
      "listComponentSchemas advertises game.PlayerController (TASK-570)",
    );
    check(
      schemas.schemas.some((s) => s.type_id === "game.EnemyPatrol"),
      "listComponentSchemas advertises game.EnemyPatrol (TASK-570)",
    );
    const listed = await sdk.listSceneAssets();
    check(
      listed.assets.some((a) => a.logical_path === "characters/hero"),
      "listSceneAssets derives catalog from bodies",
    );

    // 5. Discriminated error parity.
    check(
      (await errorKindOf(() => sdk.getEntity(scenePath, "nope"))) ===
        "not_found",
      "missing entity raises kind=not_found",
    );
    check(
      (await errorKindOf(() =>
        sdk.addComponent({
          path: scenePath,
          entityId: "hero",
          typeId: "editor.NoSuchThing",
        }),
      )) === "invalid_input",
      "unknown component raises kind=invalid_input",
    );
    check(
      (await errorKindOf(() =>
        sdk.setComponentField({
          path: scenePath,
          entityId: "ghost",
          typeId: "editor.Transform2D",
          fieldPath: "translation.x",
          value: 1,
        }),
      )) === "not_found",
      "set-field on missing entity raises kind=not_found",
    );
    check(
      (await errorKindOf(() =>
        sdk.createEntity({ path: scenePath, id: "hero", name: "Dupe" }),
      )) === "already_exists",
      "duplicate entity raises kind=already_exists",
    );
    check(
      (await errorKindOf(() =>
        sdk.placeInstance({ path: scenePath, assetRef: "no/such-asset" }),
      )) === "not_found",
      "placing a missing asset raises kind=not_found",
    );
    check(
      (await errorKindOf(() =>
        sdk.createEntity({
          path: scenePath,
          id: "stale-writer",
          name: "Stale",
          expectedRevision: created.revision,
        }),
      )) === "revision_conflict",
      "stale expectedRevision raises kind=revision_conflict",
    );
    check(
      (await errorKindOf(() =>
        sdk.importAssetFile({
          fromPath: pngPath,
          name: "notes.txt",
          mimeType: "text/plain",
        }),
      )) === "invalid_input",
      "unsupported MIME raises kind=invalid_input",
    );

    // Failed operations wrote nothing.
    const finalDoc = await sdk.openScene(scenePath);
    check(
      finalDoc.scene.entities.every((e) => e.id !== "stale-writer"),
      "conflicted operation left the stored scene untouched",
    );

    console.log("AUTHORING OPERATIONS ROUNDTRIP PASS");
  } finally {
    await transport?.dispose();
    await rm(projectDir, { recursive: true, force: true });
  }
}

main().catch((error: unknown) => {
  console.error(
    `AUTHORING OPERATIONS ROUNDTRIP FAIL: ${error instanceof Error ? error.message : String(error)}`,
  );
  process.exitCode = 1;
});
