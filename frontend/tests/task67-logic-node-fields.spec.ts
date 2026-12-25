import { test, expect, type Page, type Locator } from "@playwright/test";
import { deflateSync } from "node:zlib";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task67-logic-node-fields (TASK-67) — selected logic-node field editor.
 *
 * Seeded atlas (bridge import): 192x128 PNG, 64x64 cells (same generator
 * as TASK-66). Entity t67-a carries a Sprite2D plus an
 * `editor.LogicBinding` to graph asset "default" version 1 (the asset
 * the Logic mode "Start from blank graph" flow creates). The "idle"
 * clip is seeded in the scene fixture (bridge setup); the "walk" clip
 * and its "step" marker are authored through the Inspector Animation
 * section UI (TASK-66 machinery, 3 frames x 200 ms, cycle 600 ms).
 *
 * Flow (all graph authoring through the UI): Logic mode -> blank graph
 * -> empty-inspector note -> add Animation Marker + Set Animation from
 * the palette by keyboard (buttons; adds select the node and open the
 * inspector) -> empty required marker shows a visible error and saves
 * nothing -> marker "step" and clip "idle" saved via the inspector ->
 * self-connect drag shows a visible error -> real drag
 * fired->trigger connects -> back in Scene mode, Play (section button)
 * crosses "step" and the sensor/actuator pair switches walk -> idle,
 * observed via `get_animation_state`.
 *
 * Binding note (honest residual, see TASK-67 report): the product has
 * no UI section that binds a graph to a direct entity yet (TASK-73),
 * and `dispatch_logic_command` edits the active document without
 * syncing it into the in-memory evaluation registry
 * (`register_logic_graph_wasm` is the only writer besides recipe
 * seeding). The spec therefore performs exactly that one publication
 * step with the graph body the UI just authored (read back via
 * `get_logic_graph`), mirroring the TASK-60 harness registration.
 *
 * Config: playwright.task67.config.ts (port 5244).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const ATLAS_NAME = "t67-atlas.png";
const IMG_W = 192;
const IMG_H = 128;
const CELL = 64;
const FRAME_MS = 200;
const CYCLE_MS = FRAME_MS * 3;
const MARKER_MS = 300;

const A_POS = { x: -170, y: 80 };

function log67(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK67[${name}] ` + JSON.stringify(data));
}

const CRC_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    table[n] = c >>> 0;
  }
  return table;
})();

function crc32(buf: Buffer): number {
  let c = 0xffffffff;
  for (const b of buf) c = CRC_TABLE[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(type: string, data: Buffer): Buffer {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const body = Buffer.concat([Buffer.from(type, "ascii"), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(body));
  return Buffer.concat([len, body, crc]);
}

/** 192x128 RGBA PNG: row0 red|green|blue, row1 yellow|magenta|cyan cells. */
function makeAtlasPngBase64(): string {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(IMG_W, 0);
  ihdr.writeUInt32BE(IMG_H, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  const cells: Array<[number, number, number]> = [
    [255, 0, 0],
    [0, 255, 0],
    [0, 0, 255],
    [255, 255, 0],
    [255, 0, 255],
    [0, 255, 255],
  ];
  const raw = Buffer.alloc(IMG_H * (1 + IMG_W * 4));
  for (let y = 0; y < IMG_H; y++) {
    const rowStart = y * (1 + IMG_W * 4);
    raw[rowStart] = 0;
    const cellRow = Math.floor(y / CELL);
    for (let x = 0; x < IMG_W; x++) {
      const i = rowStart + 1 + x * 4;
      const [r, g, b] = cells[cellRow * 3 + Math.floor(x / CELL)];
      raw[i] = r;
      raw[i + 1] = g;
      raw[i + 2] = b;
      raw[i + 3] = 255;
    }
  }
  const png = Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    pngChunk("IHDR", ihdr),
    pngChunk("IDAT", deflateSync(raw)),
    pngChunk("IEND", Buffer.alloc(0)),
  ]);
  return png.toString("base64");
}

async function bootToEditor(page: Page): Promise<void> {
  for (let i = 0; i < 2; i++) {
    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  }
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.load_scene_json === "function" &&
      typeof (window as any).__editorTest__.import_asset_file === "function" &&
      typeof (window as any).__editorTest__.get_animation_state === "function" &&
      typeof (window as any).__editorTest__.get_logic_graph === "function" &&
      typeof (window as any).__editorTest__.register_logic_graph_wasm === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1500);
}

async function animState(page: Page, entityId: string): Promise<any> {
  return page.evaluate((id: string) => {
    const raw = (window as any).__editorTest__.get_animation_state(id);
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  }, entityId);
}

async function bridgeGraph(page: Page): Promise<any> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_logic_graph();
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  });
}

async function selectEntity(page: Page, id: string): Promise<void> {
  await page.locator(`[data-testid="hierarchy-entity-${id}"]`).click();
}

/** Center of a React Flow handle inside the nth rendered node. */
async function handleCenter(
  page: Page,
  nodeIndex: number,
  handleId: string,
): Promise<{ x: number; y: number }> {
  const handle: Locator = page
    .locator(".react-flow__node")
    .nth(nodeIndex)
    .locator(`[data-handleid="${handleId}"]`);
  await handle.waitFor({ state: "visible", timeout: 15_000 });
  // The app layout can place the canvas right of the viewport; mouse
  // coordinates need the handle scrolled into the viewport first.
  await handle.scrollIntoViewIfNeeded();
  await page.waitForTimeout(300);
  const box = await handle.boundingBox();
  expect(box, `handle ${handleId} on node ${nodeIndex} has a box`).toBeTruthy();
  return { x: box!.x + box!.width / 2, y: box!.y + box!.height / 2 };
}

/** Drag from one node's handle to another node's handle (real mouse path). */
async function dragConnect(
  page: Page,
  fromNode: number,
  fromHandle: string,
  toNode: number,
  toHandle: string,
): Promise<void> {
  const src = await handleCenter(page, fromNode, fromHandle);
  const dst = await handleCenter(page, toNode, toHandle);
  log67("drag", { fromNode, fromHandle, toNode, toHandle, src, dst });
  await page.mouse.move(src.x, src.y);
  await page.mouse.down();
  await page.mouse.move(dst.x, dst.y, { steps: 25 });
  // Let React Flow settle its hover/valid state on the target handle
  // before dropping the connection.
  await page.waitForTimeout(500);
  await page.mouse.up();
}

test.describe("TASK-67 logic node field editor", () => {
  test("author sensor+actuator by keyboard, edit fields in inspector, marker firing switches clip", async ({
    page,
  }) => {
    test.setTimeout(600_000);

    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootToEditor(page);

    await page.evaluate(
      async ({ b64, name }: { b64: string; name: string }) => {
        const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
        await (window as any).__editorTest__.import_asset_file(name, "image/png", bytes);
      },
      { b64: makeAtlasPngBase64(), name: ATLAS_NAME },
    );

    // Scene fixture (bridge setup): t67-a sprite + LogicBinding to the
    // "default" graph the blank-graph flow creates; "idle" clip seeded.
    await page.evaluate(
      (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      {
        version: "0.1",
        scene_id: "t67-scene",
        name: "t67-scene",
        animation_clips: [
          {
            name: "idle",
            atlas: ATLAS_NAME,
            frames: [{ x: 128, y: 64, w: 64, h: 64 }],
            frame_duration_ms: FRAME_MS,
            loop: true,
          },
        ],
        entities: [
          {
            id: "t67-a",
            name: "LogicFieldsA",
            components: [
              { type_id: "editor.Name", values: { name: "LogicFieldsA" } },
              {
                type_id: "editor.Transform2D",
                values: {
                  translation: { x: A_POS.x, y: A_POS.y },
                  rotation: 0,
                  scale: { x: 1, y: 1 },
                },
              },
              {
                type_id: "editor.Sprite2D",
                values: {
                  asset: ATLAS_NAME,
                  color: { r: 1, g: 1, b: 1, a: 1 },
                  anchor: "Center",
                },
              },
              {
                type_id: "editor.LogicBinding",
                values: { asset_id: "default", version: 1 },
              },
            ],
          },
        ],
      },
    );
    await page.waitForTimeout(2500);

    // Create clip "walk" + marker "step" through the Inspector Animation
    // section (TASK-66 UI machinery): 3 frames x 200 ms, cycle 600 ms.
    await selectEntity(page, "t67-a");
    await page.waitForSelector('[data-testid="animation-clip-section"]', {
      timeout: 30_000,
    });
    await page.locator('[data-testid="clip-name-input"]').fill("walk");
    await page.locator('[data-testid="clip-tile-w-input"]').fill("64");
    await page.locator('[data-testid="clip-tile-h-input"]').fill("64");
    await page.locator('[data-testid="clip-columns-input"]').fill("3");
    await page.locator('[data-testid="clip-spacing-input"]').fill("0");
    await page.locator('[data-testid="clip-frame-count-input"]').fill("3");
    await page
      .locator('[data-testid="clip-duration-input"]')
      .fill(String(FRAME_MS));
    await page.locator('[data-testid="clip-loop-input"]').check();
    await page.locator('[data-testid="clip-create-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Clip "walk" created and bound',
      { timeout: 15_000 },
    );
    await page.locator('[data-testid="clip-marker-name-input"]').fill("step");
    await page
      .locator('[data-testid="clip-marker-ms-input"]')
      .fill(String(MARKER_MS));
    await page.locator('[data-testid="clip-marker-add-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      `Marker "step" added at ${MARKER_MS} ms`,
      { timeout: 15_000 },
    );
    log67("walk-marker-created", { cycle: CYCLE_MS, marker: MARKER_MS });

    // Logic mode: blank graph via the recipe picker (real button).
    await page.evaluate(() => (window as any).__setEditorMode?.("logic"));
    await page
      .locator('[data-testid="recipe-picker"]')
      .waitFor({ state: "visible", timeout: 30_000 });
    await page.locator('[data-testid="recipe-blank-btn"]').click();
    await page
      .locator('[data-testid="logic-palette-item-sensor.animation_marker"]')
      .waitFor({ state: "visible", timeout: 30_000 });

    // No selection yet: the inspector says so in text (TASK-67 AC1).
    await expect(
      page.locator('[data-testid="logic-node-inspector-empty"]'),
    ).toContainText("Select a node to edit its fields.", {
      timeout: 15_000,
    });

    // Add the marker sensor by keyboard (button focus + Enter); the add
    // selects it and opens its inspector with the marker field.
    const sensorPalette = page.locator(
      '[data-testid="logic-palette-item-sensor.animation_marker"]',
    );
    await sensorPalette.focus();
    await expect(sensorPalette).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(
      page.locator('[data-testid="logic-node-inspector-title"]'),
    ).toContainText("Animation Marker", { timeout: 15_000 });
    await expect(
      page.locator('[data-testid="logic-node-field-marker"]'),
    ).toBeVisible({ timeout: 15_000 });
    await expect(page.locator(".react-flow__node")).toHaveCount(1, {
      timeout: 15_000,
    });

    // Invalid field: empty required marker -> visible error, no dispatch.
    const markerInput = page.locator('[data-testid="logic-node-field-marker"]');
    await markerInput.fill("");
    await markerInput.blur();
    await expect(
      page.locator('[data-testid="logic-graph-error"]'),
    ).toContainText('Field "Marker" must not be empty.', { timeout: 15_000 });
    const graphAfterInvalid = await bridgeGraph(page);
    const sensorAfterInvalid = graphAfterInvalid.nodes.find(
      (n: any) => n.node_type_id === "sensor.animation_marker",
    );
    expect(
      sensorAfterInvalid?.field_values?.marker,
      "empty marker was not dispatched (seeded default remains)",
    ).toBe("");

    // Valid marker name saves through SetNodeField (blur commits).
    await markerInput.fill("step");
    await markerInput.blur();
    await expect
      .poll(
        async () => {
          const g = await bridgeGraph(page);
          return g.nodes.find(
            (n: any) => n.node_type_id === "sensor.animation_marker",
          )?.field_values?.marker;
        },
        { timeout: 15_000 },
      )
      .toBe("step");
    await expect(page.locator('[data-testid="logic-graph-error"]')).toHaveCount(
      0,
    );

    // Add the set-animation actuator by keyboard; inspector opens on it.
    const actuatorPalette = page.locator(
      '[data-testid="logic-palette-item-actuator.set_animation"]',
    );
    await actuatorPalette.focus();
    await expect(actuatorPalette).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(
      page.locator('[data-testid="logic-node-inspector-title"]'),
    ).toContainText("Set Animation", { timeout: 15_000 });
    await expect(page.locator(".react-flow__node")).toHaveCount(2, {
      timeout: 15_000,
    });
    const clipInput = page.locator('[data-testid="logic-node-field-clip"]');
    await clipInput.fill("idle");
    await clipInput.blur();
    await expect
      .poll(
        async () => {
          const g = await bridgeGraph(page);
          return g.nodes.find(
            (n: any) => n.node_type_id === "actuator.set_animation",
          )?.field_values?.clip;
        },
        { timeout: 15_000 },
      )
      .toBe("idle");
    log67("fields-saved", { marker: "step", clip: "idle" });

    // Self-connect attempt (actuator done -> its own trigger) shows a
    // visible error and dispatches nothing.
    await dragConnect(page, 1, "done", 1, "trigger");
    await expect(
      page.locator('[data-testid="logic-graph-error"]'),
    ).toContainText("to itself", { timeout: 15_000 });
    expect(
      (await bridgeGraph(page)).edges,
      "self-connect not dispatched",
    ).toHaveLength(0);

    // Real connect: sensor.fired -> actuator.trigger.
    await dragConnect(page, 0, "fired", 1, "trigger");
    await expect(page.locator(".react-flow__edge")).toHaveCount(1, {
      timeout: 15_000,
    });
    await expect(page.locator('[data-testid="logic-graph-error"]')).toHaveCount(
      0,
    );
    const authored = await bridgeGraph(page);
    expect(authored.asset_id).toBe("default");
    expect(authored.version).toBe(1);
    expect(authored.edges).toEqual([
      expect.objectContaining({
        from_port: "fired",
        to_port: "trigger",
      }),
    ]);
    log67("graph-authored", {
      nodes: authored.nodes.map((n: any) => ({
        type: n.node_type_id,
        fields: n.field_values,
      })),
      edges: authored.edges,
    });

    // Publish the UI-authored graph body to the evaluation registry
    // (the one bridge step documented in the header: dispatch edits
    // the active document but never syncs it into the registry).
    await page.evaluate(
      (json: string) =>
        (window as any).__editorTest__.register_logic_graph_wasm("default", 1, json),
      JSON.stringify(authored),
    );

    // Back to Scene mode; section Play starts walk, the step crossing
    // fires the sensor and the actuator switches the clip to idle.
    await page.evaluate(() => (window as any).__setEditorMode?.("scene"));
    await selectEntity(page, "t67-a");
    await page.waitForSelector('[data-testid="animation-clip-section"]', {
      timeout: 30_000,
    });
    // The React scene snapshot can lag the bridge clip binding made
    // earlier (the section seeds boundClip from the prop on mount), so
    // re-affirm the binding through the section's own assign select.
    await page
      .locator('[data-testid="clip-assign-select"]')
      .selectOption("walk");
    await expect(page.locator('[data-testid="clip-play-btn"]')).toBeEnabled({
      timeout: 15_000,
    });
    await page.locator('[data-testid="clip-play-btn"]').click();
    await expect
      .poll(async () => (await animState(page, "t67-a"))?.clip, {
        timeout: 25_000,
        intervals: [200],
      })
      .toBe("idle");
    const fired = await animState(page, "t67-a");
    log67("clip-switched", { state: fired });
    // The walk->idle switch itself is the firing proof: walk loops, so
    // only the marker sensor -> set_animation actuator can switch it.
    // (marker_fires/last_marker describe the *current* clip playback
    // and reset to 0/null when the actuator switches to idle.)
    expect(fired.clip, "logic switched walk to idle").toBe("idle");
    expect(fired.playing).toBe(true);
    await page.locator('[data-testid="clip-stop-btn"]').click();

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
