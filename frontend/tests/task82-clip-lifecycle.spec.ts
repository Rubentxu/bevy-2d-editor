import { test, expect, type Page } from "@playwright/test";
import { deflateSync } from "node:zlib";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task82-clip-lifecycle (TASK-82) — clip lifecycle in the Inspector
 * Animation section, all through real user actions.
 *
 * Seeded atlas (bridge import): 192x128 PNG, 64x64 cells (TASK-66
 * generator). Entities t82-a and t82-b carry a Sprite2D.
 *
 * Flow: create clip "walk" via the section (4 frames x 400 ms, cycle
 * 1600 ms) -> add markers "step" (400 ms) and "beat" (1200 ms) ->
 * AC1 recreate "walk" with the same name/params: status reports the
 * preserved markers and both rows + bridge markers survive -> AC3
 * Play: live state shows playing frame/time and a fired marker ->
 * Pause: bridge frame/elapsed freeze exactly across a 900 ms wait and
 * the UI shows "paused" -> Resume: elapsed advances again -> Seek to
 * 1200 ms: frame 3 reported in status and UI -> Stop -> AC2 bind
 * "walk" on t82-b too, then Delete clip from t82-a's section: status
 * warns it was bound on t82-a and t82-b, the option leaves the select,
 * the bridge has no "walk", and the snapshot shows both Sprite2D
 * bindings cleared.
 *
 * Config: playwright.task82.config.ts (port 5266).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const ATLAS_NAME = "t82-atlas.png";
const IMG_W = 192;
const IMG_H = 128;
const CELL = 64;
const FRAME_MS = 400;
const CYCLE_MS = FRAME_MS * 4;

function log82(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK82[${name}] ` + JSON.stringify(data));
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
      typeof (window as any).__editorTest__.delete_animation_clip === "function" &&
      typeof (window as any).__editorTest__.set_sprite_animation_clip === "function" &&
      typeof (window as any).__editorTest__.start_animation_clip === "function" &&
      typeof (window as any).__editorTest__.stop_animation_clip === "function" &&
      typeof (window as any).__editorTest__.pause_animation_clip === "function" &&
      typeof (window as any).__editorTest__.resume_animation_clip === "function" &&
      typeof (window as any).__editorTest__.seek_animation_clip === "function" &&
      typeof (window as any).__editorTest__.get_animation_state === "function" &&
      typeof (window as any).__editorTest__.get_animation_clips === "function" &&
      typeof (window as any).__editorTest__.get_scene_snapshot === "function",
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

async function bridgeClips(page: Page): Promise<any[]> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_animation_clips();
    const clips = typeof raw === "string" ? JSON.parse(raw) : raw;
    return clips ?? [];
  });
}

async function bridgeMarkers(page: Page): Promise<any[]> {
  const clips = await bridgeClips(page);
  return clips.find((c: any) => c.name === "walk")?.markers ?? [];
}

async function animState(page: Page, entityId: string): Promise<any> {
  return page.evaluate((id: string) => {
    const raw = (window as any).__editorTest__.get_animation_state(id);
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  }, entityId);
}

async function selectEntity(page: Page, id: string): Promise<void> {
  await page.locator(`[data-testid="hierarchy-entity-${id}"]`).click();
  await page.waitForSelector('[data-testid="animation-clip-section"]', {
    timeout: 30_000,
  });
}

async function fillClipForm(page: Page): Promise<void> {
  await page.locator('[data-testid="clip-name-input"]').fill("walk");
  await page.locator('[data-testid="clip-tile-w-input"]').fill("64");
  await page.locator('[data-testid="clip-tile-h-input"]').fill("64");
  await page.locator('[data-testid="clip-columns-input"]').fill("3");
  await page.locator('[data-testid="clip-spacing-input"]').fill("0");
  await page.locator('[data-testid="clip-frame-count-input"]').fill("4");
  await page
    .locator('[data-testid="clip-duration-input"]')
    .fill(String(FRAME_MS));
  await page.locator('[data-testid="clip-loop-input"]').check();
}

async function addMarker(page: Page, name: string, ms: number): Promise<void> {
  await page.locator('[data-testid="clip-marker-name-input"]').fill(name);
  await page.locator('[data-testid="clip-marker-ms-input"]').fill(String(ms));
  await page.locator('[data-testid="clip-marker-add-btn"]').click();
  await expect(page.locator('[data-testid="clip-status"]')).toContainText(
    `Marker "${name}" added at ${ms} ms`,
    { timeout: 15_000 },
  );
}

test.describe("TASK-82 clip lifecycle", () => {
  test("recreate keeps markers, pause/seek/resume work, delete warns", async ({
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
        scene_id: "t82-scene",
        name: "t82-scene",
        entities: [
          {
            id: "t82-a",
            name: "ClipA",
            components: [
              { type_id: "editor.Name", values: { name: "ClipA" } },
              ...spriteComponents(ATLAS_NAME, -170, 80),
            ],
          },
          {
            id: "t82-b",
            name: "ClipB",
            components: [
              { type_id: "editor.Name", values: { name: "ClipB" } },
              ...spriteComponents(ATLAS_NAME, 170, 80),
            ],
          },
        ],
      },
    );
    await page.waitForTimeout(2500);

    // Create "walk" through the section, then author two markers.
    await selectEntity(page, "t82-a");
    await fillClipForm(page);
    await page.locator('[data-testid="clip-create-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Clip "walk" created and bound',
      { timeout: 15_000 },
    );
    await expect(
      page.locator('[data-testid="clip-marker-cycle-hint"]'),
    ).toContainText(`Cycle: ${CYCLE_MS} ms`, { timeout: 15_000 });
    await addMarker(page, "step", FRAME_MS);
    await addMarker(page, "beat", 1200);
    expect(await bridgeMarkers(page)).toEqual([
      { name: "step", elapsed_ms: FRAME_MS },
      { name: "beat", elapsed_ms: 1200 },
    ]);

    // AC1: recreate the same name — the status reports preservation and
    // both marker rows plus the bridge markers survive untouched.
    await fillClipForm(page);
    await page.locator('[data-testid="clip-create-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      "preserved 2 marker(s)",
      { timeout: 15_000 },
    );
    await expect(
      page.locator('[data-testid="clip-marker-row-step"]'),
    ).toContainText("step at 400 ms", { timeout: 15_000 });
    await expect(
      page.locator('[data-testid="clip-marker-row-beat"]'),
    ).toContainText("beat at 1200 ms", { timeout: 15_000 });
    expect(await bridgeMarkers(page)).toEqual([
      { name: "step", elapsed_ms: FRAME_MS },
      { name: "beat", elapsed_ms: 1200 },
    ]);
    log82("ac1-markers-preserved", { markers: await bridgeMarkers(page) });

    // AC3 Play: status confirms, a marker fires, and the visible state
    // shows playing with a frame, a time and the last marker.
    await page.locator('[data-testid="clip-play-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Clip "walk" playing',
      { timeout: 15_000 },
    );
    await expect
      .poll(
        async () => {
          const s = await animState(page, "t82-a");
          return (s?.marker_fires ?? 0) >= 1;
        },
        { timeout: 20_000, intervals: [150] },
      )
      .toBe(true);
    await expect(
      page.locator('[data-testid="clip-playback-state"]'),
    ).toContainText("playing", { timeout: 15_000 });
    await expect
      .poll(
        async () =>
          page.locator('[data-testid="clip-playback-state"]').innerText(),
        { timeout: 20_000, intervals: [200] },
      )
      .toMatch(
        /Frame: \d+ · Time: \d+ ms · playing · Last marker: (step|beat)/,
      );
    log82("ac3-playing", { state: await animState(page, "t82-a") });

    // AC3 Pause: the clock freezes — bridge frame/elapsed identical
    // across a 900 ms wait, and the UI reports "paused".
    await page.locator('[data-testid="clip-pause-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Clip "walk" paused at frame',
      { timeout: 15_000 },
    );
    const paused1 = await animState(page, "t82-a");
    expect(paused1.playing).toBe(false);
    expect(paused1.clip).toBe("walk");
    await page.waitForTimeout(900);
    const paused2 = await animState(page, "t82-a");
    expect(paused2.playing).toBe(false);
    expect(paused2.frame_index).toBe(paused1.frame_index);
    expect(paused2.elapsed_ms).toBe(paused1.elapsed_ms);
    await expect(
      page.locator('[data-testid="clip-playback-state"]'),
    ).toContainText("paused", { timeout: 15_000 });
    await expect(
      page.locator('[data-testid="clip-playback-state"]'),
    ).toContainText(`Frame: ${paused1.frame_index}`, { timeout: 15_000 });
    log82("ac3-paused-frozen", { paused1, paused2 });

    // AC3 Resume: elapsed advances again past the frozen value.
    await page.locator('[data-testid="clip-resume-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Clip "walk" resumed',
      { timeout: 15_000 },
    );
    await expect
      .poll(
        async () => {
          const s = await animState(page, "t82-a");
          return s?.elapsed_ms > paused1.elapsed_ms + 100 && s?.playing;
        },
        { timeout: 15_000, intervals: [150] },
      )
      .toBe(true);
    log82("ac3-resumed", { state: await animState(page, "t82-a") });

    // AC3 Seek: 1200 ms lands on frame 3 (1200 / 400), in status and UI.
    await page.locator('[data-testid="clip-seek-ms-input"]').fill("1200");
    await page.locator('[data-testid="clip-seek-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Clip "walk" seeked to 1200 ms (frame 3)',
      { timeout: 15_000 },
    );
    await expect(
      page.locator('[data-testid="clip-playback-state"]'),
    ).toContainText("Frame: 3", { timeout: 15_000 });
    log82("ac3-seeked", { state: await animState(page, "t82-a") });

    await page.locator('[data-testid="clip-pause-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      "paused",
      { timeout: 15_000 },
    );
    await page.locator('[data-testid="clip-stop-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Clip "walk" stopped',
      { timeout: 15_000 },
    );
    await expect(
      page.locator('[data-testid="clip-playback-state"]'),
    ).toContainText("No playback running", { timeout: 15_000 });

    // AC2: bind "walk" on t82-b as well, return to t82-a, and delete the
    // clip from its section. The status warns about both linked
    // entities, the option leaves the select, and no binding survives.
    await selectEntity(page, "t82-b");
    await page
      .locator('[data-testid="clip-assign-select"]')
      .selectOption("walk");
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Bound to "walk"',
      { timeout: 15_000 },
    );

    await selectEntity(page, "t82-a");
    await expect(page.locator('[data-testid="clip-delete-btn"]')).toBeEnabled({
      timeout: 15_000,
    });
    await page.locator('[data-testid="clip-delete-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Clip "walk" deleted. Warning: it was bound on',
      { timeout: 15_000 },
    );
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      "t82-a",
    );
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      "t82-b",
    );
    log82("ac2-delete-status", {
      status: await page.locator('[data-testid="clip-status"]').innerText(),
    });

    await expect(
      page.locator('[data-testid="clip-assign-select"] option[value="walk"]'),
    ).toHaveCount(0, { timeout: 15_000 });
    await expect(
      page.locator('[data-testid="clip-marker-no-clip"]'),
    ).toBeVisible({ timeout: 15_000 });
    await expect
      .poll(async () => bridgeClips(page), { timeout: 15_000 })
      .toEqual([]);
    await expect
      .poll(
        async () =>
          page.evaluate(() => {
            const raw = (window as any).__editorTest__.get_scene_snapshot();
            const snap = typeof raw === "string" ? JSON.parse(raw) : raw;
            const bindings: Record<string, unknown> = {};
            for (const e of snap?.entities ?? []) {
              const sprite = (e.components ?? []).find(
                (c: any) => c.type_id === "editor.Sprite2D",
              );
              bindings[e.id] = sprite?.values?.clip ?? null;
            }
            return bindings;
          }),
        { timeout: 15_000 },
      )
      .toEqual({ "t82-a": null, "t82-b": null });
    log82("ac2-bindings-cleared", { clips: await bridgeClips(page) });

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
