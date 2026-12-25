import { test, expect, type Page } from "@playwright/test";
import { deflateSync } from "node:zlib";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task66-clip-markers (TASK-66) — clip marker editor in the Inspector
 * Animation section.
 *
 * Seeded atlas (bridge import): 192x128 PNG, 64x64 cells (same generator
 * as TASK-59). Entity t66-a carries a Sprite2D; t66-c has no Sprite2D and
 * must show the explanatory no-sprite note instead of silence (AC4).
 *
 * Flow (all marker authoring through the UI): create clip "walk" via the
 * section (4 frames x 200 ms, cycle 800 ms) -> unbind/rebind shows the
 * no-clip hint -> visible validation errors (empty name, time == cycle,
 * duplicate name) leave the bridge clip untouched -> add "step" at 200 ms
 * and "beat" at 600 ms -> edit step to 300 ms -> delete beat -> Play fires
 * "step" (observable via `get_animation_state` marker_fires/last_marker,
 * TASK-60 surface) -> save + reload + load preserves the marker in the
 * snapshot, the UI list, and post-reload emission.
 *
 * Config: playwright.task66.config.ts (port 5243).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const ATLAS_NAME = "t66-atlas.png";
const IMG_W = 192;
const IMG_H = 128;
const CELL = 64;
const FRAME_MS = 200;
const CYCLE_MS = FRAME_MS * 4;

const A_POS = { x: -170, y: 80 };

function log66(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK66[${name}] ` + JSON.stringify(data));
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
      typeof (window as any).__editorTest__.upsert_animation_clip === "function" &&
      typeof (window as any).__editorTest__.set_sprite_animation_clip === "function" &&
      typeof (window as any).__editorTest__.start_animation_clip === "function" &&
      typeof (window as any).__editorTest__.stop_animation_clip === "function" &&
      typeof (window as any).__editorTest__.get_animation_state === "function" &&
      typeof (window as any).__editorTest__.get_animation_clips === "function" &&
      typeof (window as any).__editorTest__.get_scene_snapshot === "function" &&
      typeof (window as any).__editorTest__.save_scene === "function" &&
      typeof (window as any).__editorTest__.load_scene === "function" &&
      typeof (window as any).__editorTest__.load_project === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1500);
}

function spriteComponents(asset: string, x: number, y: number) {
  return [
    {
      type_id: "editor.Transform2D",
      values: {
        translation: { x, y },
        rotation: 0,
        scale: { x: 1, y: 1 },
      },
    },
    {
      type_id: "editor.Sprite2D",
      values: {
        asset,
        color: { r: 1, g: 1, b: 1, a: 1 },
        anchor: "Center",
      },
    },
  ];
}

async function bridgeMarkers(page: Page): Promise<any[]> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_animation_clips();
    const clips = typeof raw === "string" ? JSON.parse(raw) : raw;
    const walk = (clips ?? []).find((c: any) => c.name === "walk");
    return walk?.markers ?? [];
  });
}

async function animState(page: Page, entityId: string): Promise<any> {
  return page.evaluate((id: string) => {
    const raw = (window as any).__editorTest__.get_animation_state(id);
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  }, entityId);
}

/** Poll TASK-60 playback state until the marker fired at least once. */
async function expectMarkerFired(page: Page, entityId: string): Promise<void> {
  await expect
    .poll(
      async () => {
        const s = await animState(page, entityId);
        return (s?.marker_fires ?? 0) >= 1 && s?.last_marker === "step";
      },
      { timeout: 20_000, intervals: [150] },
    )
    .toBe(true);
  log66("marker-fired", { state: await animState(page, entityId) });
}

async function selectEntity(page: Page, id: string): Promise<void> {
  // Callers await the section they expect (animation-clip-section or the
  // no-sprite note); locators auto-wait for the inspector re-render.
  await page.locator(`[data-testid="hierarchy-entity-${id}"]`).click();
}

test.describe("TASK-66 clip marker editor", () => {
  test("author markers via UI, play fires them, save+reload preserves", async ({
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

    await page.evaluate(
      (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      {
        version: "0.1",
        scene_id: "t66-scene",
        name: "t66-scene",
        entities: [
          {
            id: "t66-a",
            name: "MarkerA",
            components: [
              { type_id: "editor.Name", values: { name: "MarkerA" } },
              ...spriteComponents(ATLAS_NAME, A_POS.x, A_POS.y),
            ],
          },
          {
            id: "t66-c",
            name: "NoSprite",
            components: [
              { type_id: "editor.Name", values: { name: "NoSprite" } },
              {
                type_id: "editor.Transform2D",
                values: {
                  translation: { x: 0, y: -150 },
                  rotation: 0,
                  scale: { x: 1, y: 1 },
                },
              },
            ],
          },
        ],
      },
    );
    await page.waitForTimeout(2500);

    // Create the "walk" clip through the Inspector Animation section (AC1
    // setup): 64px tiles, 3 columns, 4 frames, 200 ms/frame, loop.
    // Cycle = 800 ms, so valid marker times are 0..799 ms.
    await selectEntity(page, "t66-a");
    await page.waitForSelector('[data-testid="animation-clip-section"]', {
      timeout: 30_000,
    });
    await page.locator('[data-testid="clip-name-input"]').fill("walk");
    await expect(page.locator('[data-testid="clip-name-input"]')).toHaveValue(
      "walk",
    );
    await page.locator('[data-testid="clip-tile-w-input"]').fill("64");
    await expect(page.locator('[data-testid="clip-tile-w-input"]')).toHaveValue(
      "64",
    );
    await page.locator('[data-testid="clip-tile-h-input"]').fill("64");
    await expect(page.locator('[data-testid="clip-tile-h-input"]')).toHaveValue(
      "64",
    );
    await page.locator('[data-testid="clip-columns-input"]').fill("3");
    await expect(
      page.locator('[data-testid="clip-columns-input"]'),
    ).toHaveValue("3");
    await page.locator('[data-testid="clip-spacing-input"]').fill("0");
    await expect(
      page.locator('[data-testid="clip-spacing-input"]'),
    ).toHaveValue("0");
    await page.locator('[data-testid="clip-frame-count-input"]').fill("4");
    await expect(
      page.locator('[data-testid="clip-frame-count-input"]'),
    ).toHaveValue("4");
    await page
      .locator('[data-testid="clip-duration-input"]')
      .fill(String(FRAME_MS));
    await expect(
      page.locator('[data-testid="clip-duration-input"]'),
    ).toHaveValue(String(FRAME_MS));
    await page.locator('[data-testid="clip-loop-input"]').check();
    await expect(page.locator('[data-testid="clip-loop-input"]')).toBeChecked();
    await page.locator('[data-testid="clip-create-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Clip "walk" created and bound',
      { timeout: 15_000 },
    );
    await expect(
      page.locator('[data-testid="clip-markers-empty"]'),
    ).toBeVisible({ timeout: 15_000 });
    await expect(
      page.locator('[data-testid="clip-marker-cycle-hint"]'),
    ).toContainText(`Cycle: ${CYCLE_MS} ms`, { timeout: 15_000 });
    expect(await bridgeMarkers(page)).toEqual([]);

    // Unbinding hides the marker form behind an explanatory hint;
    // rebinding restores it (empty list, inherited-scene default).
    await page.locator('[data-testid="clip-assign-select"]').selectOption("");
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      "Clip unbound",
      { timeout: 15_000 },
    );
    await expect(
      page.locator('[data-testid="clip-marker-no-clip"]'),
    ).toBeVisible({ timeout: 15_000 });
    await page
      .locator('[data-testid="clip-assign-select"]')
      .selectOption("walk");
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Bound to "walk"',
      { timeout: 15_000 },
    );
    await expect(
      page.locator('[data-testid="clip-markers-empty"]'),
    ).toBeVisible({ timeout: 15_000 });

    // AC3: visible validation errors, bridge clip untouched.
    await page.locator('[data-testid="clip-marker-name-input"]').fill("");
    await expect(
      page.locator('[data-testid="clip-marker-name-input"]'),
    ).toHaveValue("");
    await page.locator('[data-testid="clip-marker-ms-input"]').fill("200");
    await expect(
      page.locator('[data-testid="clip-marker-ms-input"]'),
    ).toHaveValue("200");
    await page.locator('[data-testid="clip-marker-add-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      "Marker name must not be empty.",
      { timeout: 15_000 },
    );
    expect(await bridgeMarkers(page)).toEqual([]);

    await page.locator('[data-testid="clip-marker-name-input"]').fill("late");
    await expect(
      page.locator('[data-testid="clip-marker-name-input"]'),
    ).toHaveValue("late");
    await page
      .locator('[data-testid="clip-marker-ms-input"]')
      .fill(String(CYCLE_MS));
    await expect(
      page.locator('[data-testid="clip-marker-ms-input"]'),
    ).toHaveValue(String(CYCLE_MS));
    await page.locator('[data-testid="clip-marker-add-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      "outside the clip cycle",
      { timeout: 15_000 },
    );
    expect(await bridgeMarkers(page)).toEqual([]);

    // AC1: create two markers through the UI and see them listed.
    await page.locator('[data-testid="clip-marker-name-input"]').fill("step");
    await expect(
      page.locator('[data-testid="clip-marker-name-input"]'),
    ).toHaveValue("step");
    await page.locator('[data-testid="clip-marker-ms-input"]').fill("200");
    await expect(
      page.locator('[data-testid="clip-marker-ms-input"]'),
    ).toHaveValue("200");
    await page.locator('[data-testid="clip-marker-add-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Marker "step" added at 200 ms',
      { timeout: 15_000 },
    );
    await expect(
      page.locator('[data-testid="clip-marker-row-step"]'),
    ).toContainText("step at 200 ms", { timeout: 15_000 });

    await page.locator('[data-testid="clip-marker-name-input"]').fill("step");
    await expect(
      page.locator('[data-testid="clip-marker-name-input"]'),
    ).toHaveValue("step");
    await page.locator('[data-testid="clip-marker-ms-input"]').fill("300");
    await expect(
      page.locator('[data-testid="clip-marker-ms-input"]'),
    ).toHaveValue("300");
    await page.locator('[data-testid="clip-marker-add-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'A marker named "step" already exists',
      { timeout: 15_000 },
    );
    expect(await bridgeMarkers(page)).toEqual([
      { name: "step", elapsed_ms: 200 },
    ]);

    await page.locator('[data-testid="clip-marker-name-input"]').fill("beat");
    await expect(
      page.locator('[data-testid="clip-marker-name-input"]'),
    ).toHaveValue("beat");
    await page.locator('[data-testid="clip-marker-ms-input"]').fill("600");
    await expect(
      page.locator('[data-testid="clip-marker-ms-input"]'),
    ).toHaveValue("600");
    await page.locator('[data-testid="clip-marker-add-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Marker "beat" added at 600 ms',
      { timeout: 15_000 },
    );
    await expect(
      page.locator('[data-testid="clip-marker-row-beat"]'),
    ).toContainText("beat at 600 ms", { timeout: 15_000 });
    log66("markers-after-add", { markers: await bridgeMarkers(page) });

    // Edit step time inline (200 -> 300 ms) and persist it.
    await page.locator('[data-testid="clip-marker-edit-ms-step"]').fill("300");
    await expect(
      page.locator('[data-testid="clip-marker-edit-ms-step"]'),
    ).toHaveValue("300");
    await page.locator('[data-testid="clip-marker-save-step"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Marker "step" saved at 300 ms',
      { timeout: 15_000 },
    );
    await expect
      .poll(async () => bridgeMarkers(page), { timeout: 15_000 })
      .toEqual([
        { name: "step", elapsed_ms: 300 },
        { name: "beat", elapsed_ms: 600 },
      ]);
    await expect(
      page.locator('[data-testid="clip-marker-text-step"]'),
    ).toContainText("step at 300 ms", { timeout: 15_000 });

    // Delete beat through the UI; only step remains, in list and bridge.
    await page.locator('[data-testid="clip-marker-delete-beat"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Marker "beat" deleted from clip "walk"',
      { timeout: 15_000 },
    );
    await expect(
      page.locator('[data-testid="clip-marker-row-beat"]'),
    ).toHaveCount(0, { timeout: 15_000 });
    await expect
      .poll(async () => bridgeMarkers(page), { timeout: 15_000 })
      .toEqual([{ name: "step", elapsed_ms: 300 }]);

    // AC2 (emission): the section Play button starts real playback; the
    // TASK-60 surface (`get_animation_state`) must observe the crossing.
    await page.locator('[data-testid="clip-play-btn"]').click();
    await expectMarkerFired(page, "t66-a");
    await page.locator('[data-testid="clip-stop-btn"]').click();
    await page.waitForTimeout(400);

    // AC2 (persistence): save + full reload + load preserves the marker
    // in the snapshot and in the UI list, and Play fires it again.
    await page.evaluate(async () => {
      await (window as any).__editorTest__.save_scene("t66-scene");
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
        typeof (window as any).__editorTest__.get_animation_state === "function",
      { timeout: WASM_LOAD_TIMEOUT },
    );
    await page.evaluate(async () => {
      await (window as any).__editorTest__.load_project();
    });
    await page.evaluate(async () => {
      await (window as any).__editorTest__.load_scene("t66-scene");
    });
    await page.waitForTimeout(2500);

    await expect
      .poll(
        async () =>
          page.evaluate(() => {
            const raw = (window as any).__editorTest__.get_scene_snapshot();
            const snap = typeof raw === "string" ? JSON.parse(raw) : raw;
            const walk = (snap?.animation_clips ?? []).find(
              (c: any) => c.name === "walk",
            );
            return walk?.markers ?? null;
          }),
        { timeout: 15_000 },
      )
      .toEqual([{ name: "step", elapsed_ms: 300 }]);
    log66("markers-after-reload", { markers: await bridgeMarkers(page) });

    await selectEntity(page, "t66-a");
    await page.waitForSelector('[data-testid="animation-clip-section"]', {
      timeout: 30_000,
    });
    await expect(
      page.locator('[data-testid="clip-marker-row-step"]'),
    ).toContainText("step at 300 ms", { timeout: 15_000 });
    await page.locator('[data-testid="clip-play-btn"]').click();
    await expectMarkerFired(page, "t66-a");
    await page.locator('[data-testid="clip-stop-btn"]').click();

    // AC4: an entity without Sprite2D gets an explanatory note, and the
    // authoring section itself stays absent.
    await selectEntity(page, "t66-c");
    await expect(
      page.locator('[data-testid="animation-clip-no-sprite-note"]'),
    ).toBeVisible({ timeout: 15_000 });
    await expect(
      page.locator('[data-testid="animation-clip-no-sprite-note"]'),
    ).toContainText("Sprite2D", { timeout: 15_000 });
    await expect(
      page.locator('[data-testid="animation-clip-section"]'),
    ).toHaveCount(0);

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
