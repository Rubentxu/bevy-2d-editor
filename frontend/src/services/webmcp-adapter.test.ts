/**
 * Headless node proof for the WebMCP graphic-session adapter
 * (TASK-180, AC1). No browser, no dev server, no Playwright.
 *
 * What is real here: the adapter (`webmcp-adapter.ts`) and the
 * `EditorGateway` dispatcher (`createEditorGateway`) — mutations go
 * through the exact code path the GUI uses. What is simulated, and
 * declared as such:
 *   - the WebMCP client: a fake `modelContext` capturing
 *     `registerTool` descriptors and invoking `execute` like a
 *     compatible browser agent would. A real WebMCP client in a
 *     compatible browser is NOT_RUN (no such browser in this
 *     environment); this is not presented as a real-browser result.
 *   - the WASM session store behind the bridge: an in-memory fake
 *     implementing the `dispatch_command` / `get_scene_snapshot` /
 *     `undo` bridge seam with Rust-like semantics (apply + inverse
 *     on a shared operation log). The real Rust/WASM core is
 *     exercised by the existing Playwright suites, not here.
 *
 * Run (from the repo root; compiles only this module graph to a
 * temp CJS dir, writes nothing into the repo):
 *   OUT=$(mktemp -d)
 *   frontend/node_modules/.bin/tsc \
 *     frontend/src/services/webmcp-adapter.test.ts \
 *     --outDir "$OUT" --module commonjs --target es2022 \
 *     --moduleResolution node10 --strict --skipLibCheck --esModuleInterop
 *   node "$OUT/services/webmcp-adapter.test.js"
 */

import { createEditorGateway, type WindowWithBridge } from "./EditorGateway";
import {
  createWebMcpAdapter,
  detectModelContext,
  type ModelContextLike,
  type WebMcpToolDescriptor,
} from "./webmcp-adapter";

// ── tiny assertion helpers (no node test runner in this repo) ─────────────

let assertions = 0;

function check(condition: boolean, label: string): void {
  assertions += 1;
  if (!condition) throw new Error(`assertion failed: ${label}`);
  console.log(`ok ${assertions} - ${label}`);
}

function eq(actual: unknown, expected: unknown, label: string): void {
  assertions += 1;
  const a = JSON.stringify(actual);
  const e = JSON.stringify(expected);
  if (a !== e) {
    throw new Error(`assertion failed: ${label} (got ${a}, want ${e})`);
  }
  console.log(`ok ${assertions} - ${label}`);
}

// ── fake modelContext: the simulated compatible WebMCP client ─────────────

class FakeModelContext implements ModelContextLike {
  readonly tools = new Map<string, WebMcpToolDescriptor>();
  abortCount = 0;

  registerTool = (tool: WebMcpToolDescriptor): { abort: () => void } => {
    if (this.tools.has(tool.name)) {
      throw new Error(`duplicate tool registration: ${tool.name}`);
    }
    if (typeof tool.execute !== "function") {
      throw new Error(`tool ${tool.name} has no execute`);
    }
    this.tools.set(tool.name, tool);
    return {
      abort: () => {
        this.abortCount += 1;
        this.tools.delete(tool.name);
      },
    };
  };

  async executeTool(
    name: string,
    args: Record<string, unknown> = {},
  ): Promise<Record<string, unknown>> {
    const tool = this.tools.get(name);
    if (!tool) throw new Error(`tool not registered: ${name}`);
    const result = await tool.execute(args);
    const text = result.content
      .filter((part) => part.type === "text")
      .map((part) => part.text)
      .join("");
    return JSON.parse(text) as Record<string, unknown>;
  }
}

// ── fake session bridge: in-memory store behind the real gateway ──────────

interface FakeEntity {
  id: string;
  name: string;
  components: Array<{ type_id: string; values: Record<string, unknown> }>;
}

interface FakeInverse {
  type: "RenameEntity" | "SetComponentField";
  entity_id: string;
  new_name?: string;
  type_id?: string;
  field_path?: string;
  value?: unknown;
}

function makeFakeBridge() {
  const doc = {
    version: "1",
    scene_id: "scene-1",
    name: "Main",
    entities: [
      {
        id: "e1",
        name: "Player",
        components: [
          { type_id: "Transform2D", values: { translation: { x: 0, y: 0 } } },
        ],
      },
    ] as FakeEntity[],
  };
  const log: FakeInverse[] = [];
  let revisionCounter = 0;
  let dispatchCalls = 0;

  const findEntity = (id: string): FakeEntity => {
    const entity = doc.entities.find((candidate) => candidate.id === id);
    if (!entity) throw `EntityNotFound: ${id}`;
    return entity;
  };

  const setDotted = (
    values: Record<string, unknown>,
    path: string,
    value: unknown,
  ): unknown => {
    const parts = path.split(".");
    let cursor: Record<string, unknown> = values;
    for (const part of parts.slice(0, -1)) {
      cursor = cursor[part] as Record<string, unknown>;
    }
    const last = parts[parts.length - 1];
    const previous = cursor[last];
    cursor[last] = value;
    return previous;
  };

  const getDotted = (
    values: Record<string, unknown>,
    path: string,
  ): unknown => {
    let cursor: unknown = values;
    for (const part of path.split(".")) {
      cursor = (cursor as Record<string, unknown>)[part];
    }
    return cursor;
  };

  const applyInverse = (inverse: FakeInverse): void => {
    const entity = findEntity(inverse.entity_id);
    if (inverse.type === "RenameEntity") {
      entity.name = inverse.new_name ?? entity.name;
    } else {
      const component = entity.components.find(
        (candidate) => candidate.type_id === inverse.type_id,
      );
      if (!component) throw `ComponentNotFound: ${inverse.type_id}`;
      setDotted(component.values, inverse.field_path ?? "", inverse.value);
    }
  };

  const bridge: WindowWithBridge = {
    get_scene_snapshot: () => JSON.stringify(doc),
    get_scene_revision: () => `${revisionCounter}:${doc.scene_id}`,
    dispatch_command: (json: string) => {
      dispatchCalls += 1;
      const envelope = JSON.parse(json) as {
        command: Record<string, unknown>;
        metadata: { authorship: string; timestamp: number };
      };
      if (envelope.metadata?.authorship !== "agent:webmcp") {
        throw "unexpected authorship on webmcp dispatch";
      }
      const command = envelope.command;
      let inverse: FakeInverse;
      if (command.type === "RenameEntity") {
        const entity = findEntity(command.entity_id as string);
        inverse = {
          type: "RenameEntity",
          entity_id: entity.id,
          new_name: entity.name,
        };
        entity.name = command.new_name as string;
      } else if (command.type === "SetComponentField") {
        const entity = findEntity(command.entity_id as string);
        const component = entity.components.find(
          (candidate) => candidate.type_id === command.type_id,
        );
        if (!component) throw `ComponentNotFound: ${command.type_id}`;
        const previous = setDotted(
          component.values,
          command.field_path as string,
          command.value,
        );
        inverse = {
          type: "SetComponentField",
          entity_id: entity.id,
          type_id: component.type_id,
          field_path: command.field_path as string,
          value: previous,
        };
      } else {
        throw `unsupported fake command: ${String(command.type)}`;
      }
      log.push(inverse);
      revisionCounter += 1;
      return JSON.stringify({ inverse, snapshot: doc });
    },
    undo: () => {
      const inverse = log.pop();
      if (!inverse) return "{}";
      applyInverse(inverse);
      revisionCounter += 1;
      return "{}";
    },
  };

  return {
    bridge,
    doc,
    get dispatchCalls() {
      return dispatchCalls;
    },
  };
}

function makeEmptyBridge(): WindowWithBridge {
  return {
    get_scene_snapshot: () => "",
    get_scene_revision: () => "",
    dispatch_command: () => {
      throw "no document";
    },
    undo: () => "{}",
  };
}

// ── proof ───────────────────────────────────────────────────────────────────

async function main(): Promise<void> {
  const session = makeFakeBridge();
  const gateway = createEditorGateway(session.bridge);

  // Detection: absent/malformed modelContext is unsupported, never throws.
  eq(detectModelContext(null), null, "detect: null navigator unsupported");
  eq(detectModelContext({}), null, "detect: no modelContext unsupported");
  eq(
    detectModelContext({ modelContext: {} }),
    null,
    "detect: modelContext without registerTool unsupported",
  );
  check(
    detectModelContext({ modelContext: { registerTool: () => undefined } }) !==
      null,
    "detect: registerTool function supported",
  );

  // Unsupported adapter: isSupported false, zero registrations, no throw.
  const unsupportedCtx = new FakeModelContext();
  const unsupported = createWebMcpAdapter({
    gateway,
    modelContext: null,
  });
  eq(unsupported.isSupported(), false, "unsupported: isSupported() false");
  eq(unsupported.register(), false, "unsupported: register() returns false");
  eq(unsupportedCtx.tools.size, 0, "unsupported: zero registrations made");

  // Supported adapter over the real gateway + simulated client.
  const client = new FakeModelContext();
  const adapter = createWebMcpAdapter({
    gateway,
    modelContext: client,
    getSelection: () => ({
      selectedEntityId: "e1",
      selectedEntityIds: ["e1"],
    }),
    now: () => 1700000000000,
  });
  eq(adapter.isSupported(), true, "supported: isSupported() true");
  eq(adapter.register(), true, "supported: register() true");
  eq(
    [...client.tools.keys()].sort(),
    [
      "describe",
      "discover",
      "inspect",
      "scene.get",
      "scene.rename_entity",
      "scene.set_component_field",
      "scene.undo",
    ],
    "supported: exactly the TASK-176-parity session tools registered",
  );
  eq(adapter.register(), true, "supported: second register() idempotent");
  eq(client.tools.size, 7, "supported: still 7 tools after re-register");

  // discover / describe parity (TASK-176 shapes and codes).
  const discovered = await client.executeTool("discover", {});
  eq(discovered.ok, true, "discover: ok");
  eq(discovered.total, 7, "discover: total 7 session tools");
  check(
    (discovered.items as Array<Record<string, unknown>>).some(
      (item) => item.operation === "scene.rename_entity",
    ),
    "discover: lists scene.rename_entity",
  );
  const discoverBad = await client.executeTool("discover", { limit: 0 });
  eq(
    (discoverBad.error as Record<string, unknown>).code,
    "invalid_input",
    "discover limit=0: invalid_input (TASK-176 code)",
  );
  const described = await client.executeTool("describe", {
    id: "scene.rename_entity",
  });
  eq(described.ok, true, "describe by bare tool name: ok");
  eq(
    described.id,
    "editor-webmcp.scene.rename_entity",
    "describe: inventory id",
  );
  const describeMissing = await client.executeTool("describe", {
    id: "editor-webmcp.nope",
  });
  eq(
    (describeMissing.error as Record<string, unknown>).code,
    "not_found",
    "describe unknown id: not_found (TASK-176 code)",
  );

  // inspect / scene.get over the open session document + selection.
  const inspected = await client.executeTool("inspect", {});
  eq(inspected.ok, true, "inspect: ok");
  eq(inspected.scene_id, "scene-1", "inspect: open scene id");
  eq(inspected.entity_count, 1, "inspect: entity_count 1");
  eq(
    (inspected.entities as Array<Record<string, unknown>>)[0].name,
    "Player",
    "inspect: first entity page shows Player",
  );
  eq(
    (inspected.selection as Record<string, unknown>).selected_entity_id,
    "e1",
    "inspect: selection context carries selected entity",
  );
  const inspectedPaged = await client.executeTool("inspect", {
    limit: 1,
    offset: 1,
  });
  eq(
    (inspectedPaged.entities as unknown[]).length,
    0,
    "inspect offset past end: empty bounded page (no whole-doc dump)",
  );
  const got = await client.executeTool("scene.get", {});
  eq(got.ok, true, "scene.get: ok");
  eq(got.name, "Main", "scene.get: open document name");

  // Mutation through the tool lands on the session document itself.
  const renamed = await client.executeTool("scene.rename_entity", {
    entity_id: "e1",
    new_name: "Hero",
  });
  eq(renamed.ok, true, "scene.rename_entity: ok");
  eq(session.dispatchCalls, 1, "rename went through gateway dispatcher once");
  const afterRename = await gateway.getSceneSnapshot();
  if (!afterRename.ok) {
    throw new Error("session snapshot unreadable after tool rename");
  }
  check(true, "session snapshot readable after tool rename");
  eq(
    (afterRename.value as { entities: Array<{ name: string }> }).entities[0]
      .name,
    "Hero",
    "session document shows tool rename (visible change, same store)",
  );

  // Undo through the tool unwinds the same shared history.
  const undone = await client.executeTool("scene.undo", {});
  eq(undone.ok, true, "scene.undo: ok");
  const afterUndo = await gateway.getSceneSnapshot();
  if (!afterUndo.ok) {
    throw new Error("session snapshot unreadable after tool undo");
  }
  eq(
    (afterUndo.value as { entities: Array<{ name: string }> }).entities[0].name,
    "Player",
    "undo restores pre-tool name in the session document",
  );

  // Second mutation kind + structured dispatcher errors.
  const setField = await client.executeTool("scene.set_component_field", {
    entity_id: "e1",
    type_id: "Transform2D",
    field_path: "translation.x",
    value: 42,
  });
  eq(setField.ok, true, "scene.set_component_field: ok");
  eq(
    session.doc.entities[0].components[0].values.translation,
    { x: 42, y: 0 },
    "set_component_field applied to session document",
  );
  const renameMissing = await client.executeTool("scene.rename_entity", {
    entity_id: "e1",
  });
  eq(
    (renameMissing.error as Record<string, unknown>).code,
    "invalid_input",
    "rename without new_name: invalid_input",
  );
  const renameGhost = await client.executeTool("scene.rename_entity", {
    entity_id: "ghost",
    new_name: "X",
  });
  eq(
    (renameGhost.error as Record<string, unknown>).code,
    "not_found",
    "rename unknown entity: not_found (dispatcher rejection mapped)",
  );
  const undoneField = await client.executeTool("scene.undo", {});
  eq(undoneField.ok, true, "scene.undo after set-field: ok");
  eq(
    session.doc.entities[0].components[0].values.translation,
    { x: 0, y: 0 },
    "undo restores pre-tool field value",
  );

  // No open document: structured not_found, GUI session untouched.
  const emptyGateway = createEditorGateway(makeEmptyBridge());
  const emptyClient = new FakeModelContext();
  const emptyAdapter = createWebMcpAdapter({
    gateway: emptyGateway,
    modelContext: emptyClient,
  });
  eq(emptyAdapter.register(), true, "empty session: registration still works");
  const emptyInspect = await emptyClient.executeTool("inspect", {});
  eq(emptyInspect.ok, false, "empty session inspect: not ok");
  eq(
    (emptyInspect.error as Record<string, unknown>).code,
    "not_found",
    "empty session inspect: not_found",
  );

  // dispose aborts browser-held registrations.
  adapter.dispose();
  eq(client.abortCount, 7, "dispose: aborted all 7 registrations");
  eq(client.tools.size, 0, "dispose: client tool registry empty");

  console.log(`WEBMCP NODE PROOF: PASS (${assertions} assertions)`);
}

main().catch((error: unknown) => {
  console.error(
    "WEBMCP NODE PROOF: FAIL",
    error instanceof Error ? error.message : String(error),
  );
  throw error;
});
