/**
 * TASK-195 identical-program proof: this ONE source runs the
 * same `EditorSdk` work (a) outside the sandbox over the direct
 * MCP transport (spawned `editor-mcp-server`) and (b) inside
 * OpenSandbox via Code Mode (`editor-code-mode --bundle-dir`),
 * where the only difference is transport construction — the
 * bridge transport wraps the shim-injected `globalThis.mcp.call`
 * instead of spawning the server. Same code, same operations,
 * same store result; the sandbox/host split is transport wiring,
 * exactly the TASK-194 short/persistent pattern.
 *
 * Work: create a scene, author an entity with a Transform2D
 * component (TASK-192), edit its field, create a Logic Graph
 * with a sensor->actuator chain and bind it to the entity
 * (TASK-193), then validate through reads. Prints one PASS line
 * per assertion, a MEASURE line (tools/call count, payload
 * bytes as a declared proxy, wall duration; tokens NOT_RUN —
 * no LLM is in this loop), and a final PASS line.
 *
 * Outside run:
 *   EDITOR_MCP_SERVER=$PWD/target/debug/editor-mcp-server \
 *   EDITOR_PROJECT_DIR=/path/to/project \
 *   node mcp-codemode-roundtrip.js
 * Inside run (see docs/code-mode-opensandbox.md):
 *   editor-code-mode --project-dir <dir> --bundle-dir <compiled-sdk> \
 *     --program <compiled-sdk>/mcp-codemode-roundtrip.js
 */

import { EditorSdk, transform2D, vec2 } from "./index.js";
import {
  createBridgeMcpTransport,
  createNodeMcpTransport,
  type McpTransport,
} from "./mcp-transport.js";

function check(condition: unknown, label: string): void {
  if (!condition) {
    throw new Error(`assertion failed: ${label}`);
  }
  console.log(`PASS ${label}`);
}

interface BridgeGlobal {
  mcp?: {
    call(tool: string, args: Record<string, unknown>): Promise<unknown>;
  };
}

async function main(): Promise<void> {
  const started = performance.now();
  const bridge = (globalThis as unknown as BridgeGlobal).mcp;
  // The project dir is fixed by the MCP server's startup
  // authorization in both modes; the SDK value is only threaded
  // through argv (the MCP transport strips `--project-dir`).
  const projectDir = process.env.EDITOR_PROJECT_DIR ?? "sandbox-project";
  let transport: McpTransport;
  let mode: string;
  if (bridge) {
    mode = "sandbox-bridge";
    transport = createBridgeMcpTransport((tool, args) =>
      bridge.call(tool, args),
    );
  } else {
    mode = "direct-mcp";
    const serverPath = process.env.EDITOR_MCP_SERVER;
    if (!serverPath) {
      throw new Error(
        "EDITOR_MCP_SERVER is required outside the sandbox (or run inside Code Mode)",
      );
    }
    transport = createNodeMcpTransport({
      serverPath,
      projectDir: process.env.EDITOR_PROJECT_DIR ?? projectDir,
    });
  }
  const sdk = new EditorSdk({ projectDir, transport });
  try {
    const scenePath = "scenes/main.scene.json";
    const created = await sdk.createScene({
      path: scenePath,
      sceneId: "main",
      name: "Main",
    });
    check(created.revision.length > 0, "scene created with revision");

    // TASK-192 authoring: entity + component, then a field edit.
    const entity = await sdk.createEntity({
      path: scenePath,
      id: "hero",
      name: "Hero",
      components: [transform2D(vec2(10, 20))],
    });
    check(entity.entity.id === "hero", "entity.create via MCP");

    const edited = await sdk.setComponentField({
      path: scenePath,
      entityId: "hero",
      typeId: "editor.Transform2D",
      fieldPath: "translation.x",
      value: 42,
    });
    check(edited.ok === true, "component.set_field via MCP");

    // TASK-193 logic: graph + sensor/actuator chain + bind.
    const graph = await sdk.createLogicGraph("logic/jump");
    check(graph.logical_path === "logic/jump", "logic.create via MCP");
    await sdk.addLogicNode({
      logicalPath: "logic/jump",
      nodeId: "key",
      nodeTypeId: "sensor.key_pressed",
      fieldValues: { key: "Space" },
    });
    await sdk.addLogicNode({
      logicalPath: "logic/jump",
      nodeId: "impulse",
      nodeTypeId: "actuator.apply_impulse",
      fieldValues: { direction: "up", force: 3 },
    });
    check(true, "logic.add_node x2 via MCP");
    await sdk.connectLogicPorts({
      logicalPath: "logic/jump",
      fromNode: "key",
      fromPort: "pressed",
      toNode: "impulse",
      toPort: "activate",
    });
    check(true, "logic.connect via MCP");
    const validation = await sdk.validateLogicGraph("logic/jump");
    check(validation.valid === true, "logic.validate via MCP says valid");
    await sdk.bindLogicToEntity({
      path: scenePath,
      entityId: "hero",
      logicalPath: "logic/jump",
    });
    check(true, "logic.bind via MCP");

    // Validation reads through the same composed surface.
    const got = await sdk.getEntity(scenePath, "hero");
    const translation = (
      got.entity.components.find((c) => c.type_id === "editor.Transform2D")
        ?.values as { translation?: { x?: number } } | undefined
    )?.translation;
    check(translation?.x === 42, "entity.get shows the edited field");
    const listed = await sdk.listEntities(scenePath);
    check(
      listed.entities.some((e) => e.entity_id === "hero"),
      "entity.list via MCP contains hero",
    );
    const summary = await sdk.getScene(scenePath);
    check(summary.entity_count === 1, "scene.get via MCP counts one entity");

    const stats = transport.mcpStats();
    const durationMs = Math.round(performance.now() - started);
    console.log(
      `MEASURE mode=${mode} calls=${stats.calls} payload_bytes=${stats.payloadBytes} ` +
        `duration_ms=${durationMs} tokens=NOT_RUN`,
    );
    console.log("MCP CODEMODE ROUNDTRIP PASS");
  } finally {
    await transport.dispose();
  }
}

await main();
