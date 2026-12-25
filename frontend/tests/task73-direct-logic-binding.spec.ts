import { test, expect, type Page, type Locator } from "@playwright/test";
import { deflateSync } from "node:zlib";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task73-direct-logic-binding (TASK-73) — LogicBinding section on direct
 * (authored) entities.
 *
 * Seeded atlas (bridge import): 192x128 PNG, 64x64 cells (TASK-66/67
 * generator). Entity t73-a is a DIRECT entity with Sprite2D and NO
 * `editor.LogicBinding` component in the fixture: the binding must be
 * created through the Inspector "Logic Bindings" section. Entity t73-c
 * has no Sprite2D and must get the explanatory note instead (AC3).
 *
 * Flow (all authoring through the UI): Animation section creates clip
 * "walk" + marker "step" (TASK-66 machinery) -> Logic mode blank graph
 * with sensor.animation_marker -> actuator.set_animation authored by
 * keyboard/drag (TASK-67 machinery) -> back in Scene mode the Logic
 * Bindings section adds the binding (picker picks graph "default") ->
 * the scene snapshot carries the component with integer version 1 ->
 * Play crosses "step" and the actuator switches walk -> idle, observed
 * via `get_animation_state` -> save + reload persists the binding and
 * Play fires it again.
 *
 * Channel evidence (TASK-73 report): the instance section writes the
 * session binding registry (`bind_logic_graph_to_instance_wasm`), which
 * never reaches the scene document or preview spawn. Direct preview
 * spawn parses the `editor.LogicBinding` scene component (TASK-60), so
 * the direct section writes that component through the ordinary scene
 * commands (AddComponent with values / SetComponentField /
 * RemoveComponent) — the same channel ComponentCard uses for direct
 * components, persisted with the scene.
 *
 * Publication step (honest residual, TASK-67 precedent): graph edits
 * via `dispatch_logic_command` never sync into the in-memory evaluation
 * registry, so the spec performs that one bridge publication with the
 * UI-authored body read back via `get_logic_graph`. The binding itself
 * (the TASK-73 surface) is created and persisted purely via the GUI.
 *
 * Config: playwright.task73.config.ts (port 5249).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const ATLAS_NAME = "t73-atlas.png";
const IMG_W = 192;
const IMG_H = 128;
const CELL = 64;
const FRAME_MS = 200;
const CYCLE_MS = FRAME_MS * 3;
const MARKER_MS = 300;

const A_POS = { x: -170, y: 80 };
const C_POS = { x: 170, y: 80 };

function log73(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK73[${name}] ` + JSON.stringify(data));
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
  for (const b of buf) c = CRC_TABLE[(c ^ b) & 0xff] ^ (c >>> 1);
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
      typeof (window as any).__editorTest__.register_logic_graph_wasm === "function" &&
      typeof (window as any).__editorTest__.save_scene === "function" &&
      typeof (window as any).__editorTest__.load_scene === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
  // Observable settle instead of a fixed sleep: the bridge must stay
  // registered after the wait above (a late WASM reload can briefly
  // drop it on a cold server).
  await expect
    .poll(
      async () =>
        page.evaluate(
          () =>
            typeof (window as any).__editorTest__.import_asset_file === "function" &&
            typeof (window as any).__editorTest__.get_animation_state === "function",
        ),
      { timeout: 15_000 },
    )
    .toBe(true);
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

async function snapshotBinding(page: Page, entityId: string): Promise<any> {
  return page.evaluate((id: string) => {
    const raw = (window as any).__editorTest__.get_scene_snapshot();
    const snap = typeof raw === "string" ? JSON.parse(raw) : raw;
    const entity = (snap?.entities ?? []).find((e: any) => e.id === id);
    const comp = (entity?.components ?? []).find(
      (c: any) => c.type_id === "editor.LogicBinding",
    );
    return comp?.values ?? null;
  }, entityId);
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
  await handle.scrollIntoViewIfNeeded();
  // Observable settle: poll for a laid-out box instead of sleeping
  // after the scroll (React Flow may still be positioning nodes).
  await expect
    .poll(async () => (await handle.boundingBox()) !== null, {
      timeout: 15_000,
    })
    .toBe(true);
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
  log73("drag", { fromNode, fromHandle, toNode, toHandle, src, dst });
  await page.mouse.move(src.x, src.y);
  await page.mouse.down();
  await page.mouse.move(dst.x, dst.y, { steps: 25 });
  // Observable drag state instead of a fixed sleep: React Flow only
  // shows its connection preview while a drag is in progress, so
  // dropping before that renders can miss the target handle.
  await expect
    .poll(
      async () =>
        (await page.locator(".react-flow__connection-path").count()) > 0,
      { timeout: 5_000 },
    )
    .toBe(true);
  await page.mouse.up();
}

/** Re-affirm the walk binding, press the section Play, poll the switch. */
async function playUntilIdle(page: Page, entityId: string): Promise<any> {
  await page.locator('[data-testid="clip-assign-select"]').selectOption("walk");
  await expect(page.locator('[data-testid="clip-play-btn"]')).toBeEnabled({
    timeout: 15_000,
  });
  await page.locator('[data-testid="clip-play-btn"]').click();
  // Observable-state wait with a wide deadline: walk loops every
  // CYCLE_MS, so only the marker sensor -> set_animation actuator can
  // switch it to idle. No blind sleeps on the firing path.
  await expect
    .poll(async () => (await animState(page, entityId))?.clip, {
      timeout: 30_000,
      intervals: [200],
    })
    .toBe("idle");
  const fired = await animState(page, entityId);
  expect(fired.playing).toBe(true);
  await page.locator('[data-testid="clip-stop-btn"]').click();
  return fired;
}

test.describe("TASK-73 direct entity LogicBinding section", () => {
  test("bind by GUI, marker firing switches clip in Play, binding persists save/reload", async ({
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

    // Scene fixture (bridge setup): t73-a direct Sprite2D entity with NO
    // LogicBinding component; t73-c direct entity without Sprite2D.
    // "idle" clip seeded; "walk" + marker authored via UI below.
    await page.evaluate(
      (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      {
        version: "0.1",
        scene_id: "t73-scene",
        name: "t73-scene",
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
            id: "t73-a",
            name: "DirectBound",
            components: [
              { type_id: "editor.Name", values: { name: "DirectBound" } },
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
            ],
          },
          {
            id: "t73-c",
            name: "PlainC",
            components: [
              { type_id: "editor.Name", values: { name: "PlainC" } },
              {
                type_id: "editor.Transform2D",
                values: {
                  translation: { x: C_POS.x, y: C_POS.y },
                  rotation: 0,
                  scale: { x: 1, y: 1 },
                },
              },
            ],
          },
        ],
      },
    );
    // Observable load settle instead of a fixed sleep: the seeded
    // entities must be rendered before the no-binding assertion.
    await expect(
      page.locator('[data-testid="hierarchy-entity-t73-a"]'),
    ).toBeVisible({ timeout: 15_000 });
    expect(
      await snapshotBinding(page, "t73-a"),
      "fixture starts without any LogicBinding component",
    ).toBeNull();

    // AC1 (visibility): the direct Sprite2D entity already sees the
    // Logic Bindings section with its empty state and Add affordance.
    await selectEntity(page, "t73-a");
    await expect(page.locator('[data-testid="lb-empty"]')).toContainText(
      "No logic binding on this entity",
      { timeout: 15_000 },
    );
    await expect(page.locator('[data-testid="lb-add-btn"]')).toBeVisible();
    log73("section-visible-empty", { entity: "t73-a" });

    // Clip "walk" + marker "step" through the Inspector Animation
    // section (TASK-66 machinery): 3 frames x 200 ms, cycle 600 ms.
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
    log73("walk-marker-created", { cycle: CYCLE_MS, marker: MARKER_MS });

    // Logic mode: blank graph (creates graph asset "default"), then the
    // sensor/actuator pair by keyboard + real drag (TASK-67 machinery).
    await page.evaluate(() => (window as any).__setEditorMode?.("logic"));
    await page
      .locator('[data-testid="recipe-picker"]')
      .waitFor({ state: "visible", timeout: 30_000 });
    await page.locator('[data-testid="recipe-blank-btn"]').click();
    await page
      .locator('[data-testid="logic-palette-item-sensor.animation_marker"]')
      .waitFor({ state: "visible", timeout: 30_000 });

    const sensorPalette = page.locator(
      '[data-testid="logic-palette-item-sensor.animation_marker"]',
    );
    await sensorPalette.focus();
    await expect(sensorPalette).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(
      page.locator('[data-testid="logic-node-inspector-title"]'),
    ).toContainText("Animation Marker", { timeout: 15_000 });
    await expect(page.locator(".react-flow__node")).toHaveCount(1, {
      timeout: 15_000,
    });
    const markerInput = page.locator('[data-testid="logic-node-field-marker"]');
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

    await dragConnect(page, 0, "fired", 1, "trigger");
    await expect(page.locator(".react-flow__edge")).toHaveCount(1, {
      timeout: 15_000,
    });
    await expect(page.locator('[data-testid="logic-graph-error"]')).toHaveCount(
      0,
    );
    const authored = await bridgeGraph(page);
    const authoredJson = JSON.stringify(authored);
    expect(authored.asset_id).toBe("default");
    expect(authored.version).toBe(1);
    expect(authored.edges).toEqual([
      expect.objectContaining({ from_port: "fired", to_port: "trigger" }),
    ]);
    log73("graph-authored", {
      nodes: authored.nodes.map((n: any) => ({
        type: n.node_type_id,
        fields: n.field_values,
      })),
      edges: authored.edges,
    });

    // AC1 (create by GUI): back in Scene mode, the Logic Bindings
    // section on the direct entity opens its picker and assigns graph
    // "default". The write lands as the scene component preview spawn
    // parses (TASK-60), with integer version 1.
    await page.evaluate(() => (window as any).__setEditorMode?.("scene"));
    await selectEntity(page, "t73-a");
    await page
      .locator('[data-testid="lb-add-btn"]')
      .waitFor({ state: "visible", timeout: 30_000 });
    await page.locator('[data-testid="lb-add-btn"]').click();
    await page
      .locator('[data-testid="recipe-picker"]')
      .waitFor({ state: "visible", timeout: 30_000 });
    await page.locator('[data-testid="recipe-btn-default"]').click();

    await expect
      .poll(async () => snapshotBinding(page, "t73-a"), { timeout: 15_000 })
      .toEqual({ asset_id: "default", version: 1 });
    const boundValues = await snapshotBinding(page, "t73-a");
    expect(
      Number.isInteger(boundValues.version),
      "binding version persisted as an integer (evaluator parses as_u64)",
    ).toBe(true);
    await expect(
      page.locator('[data-testid="lb-recipe-name-direct"]'),
    ).toContainText("default", { timeout: 15_000 });
    await expect(page.locator('[data-testid="lb-empty"]')).toHaveCount(0);
    log73("binding-created-by-gui", { values: boundValues });

    // Publish the UI-authored graph body to the evaluation registry
    // (the one bridge step documented in the header, TASK-67
    // precedent: dispatch edits the active document but never syncs
    // it into the registry the evaluator reads).
    await page.evaluate(
      (json: string) =>
        (window as any).__editorTest__.register_logic_graph_wasm("default", 1, json),
      authoredJson,
    );

    // AC2: Play crosses "step"; the GUI-created binding evaluates and
    // the actuator switches walk -> idle (observable in UI state).
    await page.waitForSelector('[data-testid="animation-clip-section"]', {
      timeout: 30_000,
    });
    const fired = await playUntilIdle(page, "t73-a");
    log73("clip-switched", { state: fired });
    expect(fired.clip, "direct binding switched walk to idle").toBe("idle");

    // Persistence: save + full reload + load keeps the component in
    // the snapshot and in the section, and Play fires it again.
    await page.evaluate(async () => {
      await (window as any).__editorTest__.save_scene("t73-scene");
    });
    await page.reload();
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForFunction(
      () =>
        typeof (window as any).__editorTest__.load_scene === "function" &&
        typeof (window as any).__editorTest__.load_project === "function" &&
        typeof (window as any).__editorTest__.get_animation_state === "function" &&
        typeof (window as any).__editorTest__.register_logic_graph_wasm === "function",
      { timeout: WASM_LOAD_TIMEOUT },
    );
    await page.evaluate(async () => {
      await (window as any).__editorTest__.load_project();
    });
    await page.evaluate(async () => {
      await (window as any).__editorTest__.load_scene("t73-scene");
    });
    await expect
      .poll(async () => snapshotBinding(page, "t73-a"), { timeout: 15_000 })
      .toEqual({ asset_id: "default", version: 1 });
    log73("binding-after-reload", {
      values: await snapshotBinding(page, "t73-a"),
    });

    await selectEntity(page, "t73-a");
    await expect(
      page.locator('[data-testid="lb-recipe-name-direct"]'),
    ).toContainText("default", { timeout: 15_000 });
    await page.waitForSelector('[data-testid="animation-clip-section"]', {
      timeout: 30_000,
    });
    // The evaluation registry is session state: re-publish the same
    // UI-authored body (retained above), then the reloaded binding
    // must fire again in Play.
    await page.evaluate(
      (json: string) =>
        (window as any).__editorTest__.register_logic_graph_wasm("default", 1, json),
      authoredJson,
    );
    const firedAfterReload = await playUntilIdle(page, "t73-a");
    log73("clip-switched-after-reload", { state: firedAfterReload });
    expect(firedAfterReload.clip).toBe("idle");

    // AC3: a direct entity without Sprite2D gets the explanatory note
    // in text; the guided binding surface (Add button) stays absent.
    await selectEntity(page, "t73-c");
    await expect(
      page.locator('[data-testid="logic-binding-no-sprite-note"]'),
    ).toContainText("Sprite2D", { timeout: 15_000 });
    await expect(page.locator('[data-testid="lb-add-btn"]')).toHaveCount(0);

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
