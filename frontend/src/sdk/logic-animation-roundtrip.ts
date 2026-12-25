/**
 * Executable logic/animation proof for the TypeScript SDK
 * (TASK-193, AC1).
 *
 * A real TypeScript program that: creates a scene and entity,
 * authors a Logic Graph by composing typed builders over the
 * service operations (sensor.key_pressed -> actuator.apply_impulse,
 * sensor.animation_marker -> actuator.set_animation), binds it to
 * the entity, authors an animation clip with a marker, assigns it
 * to the entity's Sprite2D, exercises the discriminated error
 * paths, then undoes everything through the model-generated
 * inverses (logic) and previous-value payloads (animation) and
 * verifies the stored bytes return to their exact prior revisions.
 * No transitions exist in the model (declared exception): runtime
 * clip switching is the `actuator.set_animation` node composed
 * above.
 *
 * Run it (from the repo root; builds only the one CLI binary):
 *
 *   bld rust cargo build -p editor-application --bin editor-scene-cli
 *   OUT=$(mktemp -d)
 *   frontend/node_modules/.bin/tsc -p frontend/src/sdk/tsconfig.json \
 *     --noEmit false --outDir "$OUT" --rootDir frontend/src/sdk
 *   printf '{"type":"module"}\n' > "$OUT/package.json"
 *   node "$OUT/logic-animation-roundtrip.js"
 *
 * The CLI binary is located via $EDITOR_SCENE_CLI, else
 * $CARGO_TARGET_DIR/<profile>/editor-scene-cli, else
 * `<repo>/target/debug/editor-scene-cli` (then `release`). All
 * temp state lives in `mkdtemp` directories and is removed on exit.
 */

import { mkdtemp, rm, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import {
  actuatorNode,
  animationMarker,
  isSdkError,
  logicGraph,
  regularGridClip,
  sensorNode,
} from "./index.js";
import { createNodeCliTransport } from "./cli-transport.js";
import type { NodeCliTransport } from "./cli-transport.js";
import { EditorSdk } from "./client.js";
import type { LogicCommand } from "./types.js";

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

async function main(): Promise<void> {
  const cliPath = await locateCli();
  console.log(`editor-scene-cli: ${cliPath}`);

  const projectDir = await mkdtemp(join(tmpdir(), "editor-sdk-logic-anim-"));
  let transport: NodeCliTransport | undefined;
  try {
    transport = createNodeCliTransport({ cliPath });
    const sdk = new EditorSdk({ projectDir, transport });
    const scenePath = "scenes/main.scene.json";
    const graphPath = "logic/jump";

    // 1. Scene + hero with Sprite2D (assignment target), cape without.
    await sdk.createScene({ path: scenePath, sceneId: "main", name: "Main" });
    await sdk.createEntity({
      path: scenePath,
      id: "hero",
      name: "Hero",
      components: [
        { type_id: "editor.Transform2D", values: {} },
        { type_id: "editor.Sprite2D", values: { asset: "hero.png" } },
      ],
    });
    await sdk.createEntity({ path: scenePath, id: "cape", name: "Cape" });
    const baseline = await sdk.getScene(scenePath);

    // 2. Logic graph: create, catalog, compose the real chain.
    const created = await sdk.createLogicGraph(graphPath);
    check(
      created.version === 1 && created.node_count === 0,
      "createLogicGraph mints empty v1 body",
    );
    const emptyRevision = created.revision;

    const types = await sdk.listLogicNodeTypes();
    const impulse = types.node_types.find(
      (t) => t.node_type_id === "actuator.apply_impulse",
    );
    check(
      impulse?.role === "actuator" && impulse.inputs[0]?.port_id === "activate",
      "listLogicNodeTypes advertises actuator.apply_impulse ports",
    );

    const spec = logicGraph()
      .node(sensorNode("key", "sensor.key_pressed", { key: "Space" }))
      .node(
        actuatorNode("impulse", "actuator.apply_impulse", {
          direction: "up",
          force: 3,
        }),
      )
      .node(sensorNode("marker", "sensor.animation_marker", { marker: "step" }))
      .node(actuatorNode("setanim", "actuator.set_animation", { clip: "walk" }))
      .connect("key", "pressed", "impulse", "activate")
      .connect("marker", "fired", "setanim", "trigger")
      .build();

    const inverses: LogicCommand[] = [];
    for (const node of spec.nodes) {
      const added = await sdk.addLogicNode({
        logicalPath: graphPath,
        nodeId: node.nodeId,
        nodeTypeId: node.nodeTypeId,
        fieldValues: node.fieldValues,
      });
      inverses.push(added.inverse);
    }
    for (const edge of spec.edges) {
      const connected = await sdk.connectLogicPorts({
        logicalPath: graphPath,
        fromNode: edge.from_node,
        fromPort: edge.from_port,
        toNode: edge.to_node,
        toPort: edge.to_port,
      });
      inverses.push(connected.inverse);
    }
    const setField = await sdk.setLogicNodeField({
      logicalPath: graphPath,
      nodeId: "key",
      fieldPath: "key",
      value: "ArrowUp",
    });
    check(
      setField.old_value === "Space",
      "setLogicNodeField returns the old value",
    );
    inverses.push(setField.inverse);

    const opened = await sdk.openLogicGraph(graphPath);
    check(
      opened.graph.nodes.length === 4 && opened.graph.edges.length === 2,
      "openLogicGraph shows composed nodes and edges",
    );
    const validation = await sdk.validateLogicGraph(graphPath);
    check(validation.valid, "validateLogicGraph passes on the composed graph");

    // 3. Bind the graph to the hero entity.
    const bound = await sdk.bindLogicToEntity({
      path: scenePath,
      entityId: "hero",
      logicalPath: graphPath,
    });
    check(
      bound.component.type_id === "editor.LogicBinding" &&
        bound.component.values.asset_id === created.asset_id &&
        bound.component.values.version === 1 &&
        bound.previous_component === null,
      "bindLogicToEntity writes editor.LogicBinding with asset_id/version",
    );

    // 4. Animation clip + marker + assignment.
    const clip = regularGridClip({
      name: "walk",
      atlas: "hero.png",
      tileWidth: 64,
      tileHeight: 64,
      columns: 3,
      frameCount: 3,
      frameDurationMs: 200,
      loop: true,
    });
    check(
      clip.frames[1]?.x === 64 && clip.frames[2]?.x === 128,
      "regularGridClip tiles frames row-major like the model",
    );
    const upserted = await sdk.upsertAnimationClip({ path: scenePath, clip });
    check(
      upserted.previous_clip === null,
      "upsertAnimationClip creates the clip",
    );

    const assigned = await sdk.assignAnimationClip({
      path: scenePath,
      entityId: "hero",
      clipName: "walk",
    });
    check(
      assigned.previous_clip === null && assigned.clip === "walk",
      "assignAnimationClip binds Sprite2D.clip",
    );
    check(
      assigned.previous_clip_auto_play === null &&
        assigned.clip_auto_play === true,
      "assignAnimationClip writes clip_auto_play (CLI default true)",
    );

    const marked = await sdk.addAnimationMarker({
      path: scenePath,
      clipName: "walk",
      markerName: "step",
      elapsedMs: 250,
    });
    check(
      marked.clip.markers?.[0]?.name === "step",
      "addAnimationMarker stores the timed marker",
    );

    const sceneNow = await sdk.openScene(scenePath);
    const hero = sceneNow.scene.entities.find((e) => e.id === "hero");
    const sprite = hero?.components.find(
      (c) => c.type_id === "editor.Sprite2D",
    );
    const binding = hero?.components.find(
      (c) => c.type_id === "editor.LogicBinding",
    );
    check(
      sprite?.values.clip === "walk" &&
        sprite?.values.clip_auto_play === true &&
        binding?.values.asset_id === created.asset_id,
      "reopen shows Sprite2D clip assignment and logic binding persisted",
    );

    // 5. Discriminated error parity.
    check(
      (await errorKindOf(() =>
        sdk.addLogicNode({
          logicalPath: graphPath,
          nodeId: "bogus",
          nodeTypeId: "sensor.nope",
        }),
      )) === "invalid_input",
      "unknown node type raises kind=invalid_input",
    );
    check(
      (await errorKindOf(() =>
        sdk.addLogicNode({
          logicalPath: graphPath,
          nodeId: "key",
          nodeTypeId: "sensor.key_pressed",
        }),
      )) === "already_exists",
      "duplicate node raises kind=already_exists",
    );
    check(
      (await errorKindOf(() =>
        sdk.addLogicNode({
          logicalPath: "logic/missing",
          nodeId: "x",
          nodeTypeId: "sensor.always",
        }),
      )) === "not_found",
      "add node to missing graph raises kind=not_found",
    );
    check(
      (await errorKindOf(() =>
        sdk.connectLogicPorts({
          logicalPath: graphPath,
          fromNode: "ghost",
          fromPort: "pressed",
          toNode: "impulse",
          toPort: "activate",
        }),
      )) === "not_found",
      "connect from missing node raises kind=not_found",
    );
    check(
      (await errorKindOf(() =>
        sdk.assignAnimationClip({
          path: scenePath,
          entityId: "hero",
          clipName: "ghost-clip",
        }),
      )) === "not_found",
      "assign missing clip raises kind=not_found",
    );
    check(
      (await errorKindOf(() =>
        sdk.assignAnimationClip({
          path: scenePath,
          entityId: "cape",
          clipName: "walk",
        }),
      )) === "invalid_input",
      "assign to entity without Sprite2D raises kind=invalid_input",
    );
    check(
      (await errorKindOf(() =>
        sdk.addAnimationMarker({
          path: scenePath,
          clipName: "walk",
          markerName: "step",
          elapsedMs: 100,
        }),
      )) === "invalid_input",
      "duplicate marker raises kind=invalid_input",
    );
    check(
      (await errorKindOf(() =>
        sdk.addAnimationMarker({
          path: scenePath,
          clipName: "walk",
          markerName: "late",
          elapsedMs: 600,
        }),
      )) === "invalid_input",
      "marker outside clip cycle raises kind=invalid_input",
    );
    check(
      (await errorKindOf(() =>
        sdk.removeAnimationClip({ path: scenePath, name: "ghost-clip" }),
      )) === "not_found",
      "remove missing clip raises kind=not_found",
    );
    check(
      (await errorKindOf(() => sdk.createLogicGraph(graphPath))) ===
        "already_exists",
      "duplicate graph raises kind=already_exists",
    );

    // Failed operations wrote nothing: graph still validates clean.
    const stillValid = await sdk.validateLogicGraph(graphPath);
    check(
      stillValid.valid,
      "failed operations left the graph valid and untouched",
    );

    // TASK-419 cascade: deleting the clip unbinds the entity (clip +
    // clip_auto_play) and reports it, exactly like the GUI bridge.
    const removedWalk = await sdk.removeAnimationClip({
      path: scenePath,
      name: "walk",
    });
    check(
      removedWalk.linked_entities.length === 1 &&
        removedWalk.linked_entities[0] === "hero" &&
        removedWalk.previous_autoplays["hero"] === true,
      "removeAnimationClip cascades and reports linked entity + previous auto-play",
    );
    const afterDelete = await sdk.openScene(scenePath);
    const heroAfterDelete = afterDelete.scene.entities.find(
      (e) => e.id === "hero",
    );
    const spriteAfterDelete = heroAfterDelete?.components.find(
      (c) => c.type_id === "editor.Sprite2D",
    );
    check(
      spriteAfterDelete?.values.clip === undefined &&
        spriteAfterDelete?.values.clip_auto_play === undefined,
      "delete leaves no dangling clip or residual clip_auto_play",
    );
    // Restore via the undo payload (the removed clip + previous
    // auto-play) so the undo chain below still applies.
    await sdk.upsertAnimationClip({ path: scenePath, clip: removedWalk.clip });
    await sdk.assignAnimationClip({
      path: scenePath,
      entityId: "hero",
      clipName: "walk",
      autoPlay: removedWalk.previous_autoplays["hero"] ?? undefined,
    });

    // 6. Undo, animation first (previous-value payloads), then logic
    // (model inverses replayed in reverse). Scene must return to the
    // exact baseline revision; the graph to its empty-body revision.
    await sdk.removeAnimationMarker({
      path: scenePath,
      clipName: "walk",
      markerName: "step",
    });
    await sdk.assignAnimationClip({
      path: scenePath,
      entityId: "hero",
      clipName: null,
    });
    await sdk.removeAnimationClip({ path: scenePath, name: "walk" });
    const unbound = await sdk.unbindLogicFromEntity({
      path: scenePath,
      entityId: "hero",
    });
    check(
      unbound.removed_components.length === 1,
      "unbindLogicFromEntity removes the binding",
    );
    const sceneUndone = await sdk.getScene(scenePath);
    check(
      sceneUndone.revision === baseline.revision,
      "animation+bind undo restores the exact baseline scene revision",
    );
    const reopenedUndone = await sdk.openScene(scenePath);
    const heroUndone = reopenedUndone.scene.entities.find(
      (e) => e.id === "hero",
    );
    const spriteUndone = heroUndone?.components.find(
      (c) => c.type_id === "editor.Sprite2D",
    );
    check(
      spriteUndone?.values.clip === undefined &&
        spriteUndone?.values.clip_auto_play === undefined,
      "clearing an assignment leaves no residual clip_auto_play",
    );

    let lastRevision = "";
    for (const inverse of [...inverses].reverse()) {
      const applied = await sdk.applyLogicCommand({
        logicalPath: graphPath,
        command: inverse,
      });
      lastRevision = applied.revision;
    }
    check(
      lastRevision === emptyRevision,
      "logic inverse replay restores the exact empty-graph revision",
    );
    const graphUndone = await sdk.openLogicGraph(graphPath);
    check(
      graphUndone.graph.nodes.length === 0 &&
        graphUndone.graph.edges.length === 0,
      "undone graph reopens empty (nodes and edges gone)",
    );

    console.log("LOGIC ANIMATION ROUNDTRIP PASS");
  } finally {
    await transport?.dispose();
    await rm(projectDir, { recursive: true, force: true });
  }
}

main().catch((error: unknown) => {
  console.error(
    `LOGIC ANIMATION ROUNDTRIP FAIL: ${error instanceof Error ? error.message : String(error)}`,
  );
  process.exitCode = 1;
});
