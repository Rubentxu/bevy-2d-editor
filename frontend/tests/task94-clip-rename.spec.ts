import { test, expect, type Page } from "@playwright/test";
import { deflateSync } from "node:zlib";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task94-clip-rename (TASK-94) — renaming an existing animation clip
 * from the Inspector Animation section, all through real user actions.
 *
 * Seeded atlas (bridge import): 192x128 PNG, 64x64 cells (TASK-66
 * generator). Entities t94-a and t94-b carry a Sprite2D.
 *
 * Flow: create clip "walk" via the section (4 frames x 400 ms, cycle
 * 1600 ms) -> add markers "step" (400 ms) and "beat" (1200 ms) -> bind
 * "walk" on t94-b too -> AC1/AC2 rename "walk" to "run" from t94-a's
 * section: status reports the rename and both updated bindings, the
 * select shows "run" (no "walk"), marker rows survive, bridge clip
 * "run" keeps markers/frames/duration, snapshot bindings read "run"
 * on both entities -> AC3 create "idle", then rename "idle" to the
 * taken name "run": visible error, bridge still holds exactly
 * ["idle", "run"], binding untouched; same-name and empty-name
 * renames are visible no-op errors too -> save + full reload + load:
 * snapshot clips are "run" (markers intact) and "idle", and t94-b's
 * section shows "run" bound with its marker rows.
 *
 * Config: playwright.task94.config.ts (port 5278).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const ATLAS_NAME = "t94-atlas.png";
const IMG_W = 192;
const IMG_H = 128;
const CELL = 64;
const FRAME_MS = 400;

function log94(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK94[${name}] ` + JSON.stringify(data));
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
      typeof (window as any).__editorTest__.rename_animation_clip === "function" &&
      typeof (window as any).__editorTest__.delete_animation_clip === "function" &&
      typeof (window as any).__editorTest__.set_sprite_animation_clip === "function" &&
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

async function snapshotBindings(page: Page): Promise<Record<string, unknown>> {
  return page.evaluate(() => {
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
  });
}

async function selectEntity(page: Page, id: string): Promise<void> {
  await page.locator(`[data-testid="hierarchy-entity-${id}"]`).click();
  await page.waitForSelector('[data-testid="animation-clip-section"]', {
    timeout: 30_000,
  });
}

async function fillClipForm(page: Page, clipName: string): Promise<void> {
  const field = (testId: string) => page.locator(`[data-testid="${testId}"]`);
  await field("clip-name-input").fill(clipName);
  await expect(field("clip-name-input")).toHaveValue(clipName);
  await field("clip-tile-w-input").fill("64");
  await expect(field("clip-tile-w-input")).toHaveValue("64");
  await field("clip-tile-h-input").fill("64");
  await expect(field("clip-tile-h-input")).toHaveValue("64");
  await field("clip-columns-input").fill("3");
  await expect(field("clip-columns-input")).toHaveValue("3");
  await field("clip-spacing-input").fill("0");
  await expect(field("clip-spacing-input")).toHaveValue("0");
  await field("clip-frame-count-input").fill("4");
  await expect(field("clip-frame-count-input")).toHaveValue("4");
  await field("clip-duration-input").fill(String(FRAME_MS));
  await expect(field("clip-duration-input")).toHaveValue(String(FRAME_MS));
  await page.locator('[data-testid="clip-loop-input"]').check();
  await expect(page.locator('[data-testid="clip-loop-input"]')).toBeChecked();
}

async function addMarker(page: Page, name: string, ms: number): Promise<void> {
  await page.locator('[data-testid="clip-marker-name-input"]').fill(name);
  await expect(
    page.locator('[data-testid="clip-marker-name-input"]'),
  ).toHaveValue(name);
  await page.locator('[data-testid="clip-marker-ms-input"]').fill(String(ms));
  await expect(
    page.locator('[data-testid="clip-marker-ms-input"]'),
  ).toHaveValue(String(ms));
  await page.locator('[data-testid="clip-marker-add-btn"]').click();
  await expect(page.locator('[data-testid="clip-status"]')).toContainText(
    `Marker "${name}" added at ${ms} ms`,
    { timeout: 15_000 },
  );
}

/**
 * Fill the rename input, submit, and wait for the expected status.
 * A re-render after a previous status change can reset the
 * controlled input between fill and click on slow runners, which
 * submits the clip's current name instead of the intended one.
 * Retry the fill+submit until the expected status appears; wrong
 * submissions are visible no-op errors, so retrying is safe.
 */
async function submitRenameExpecting(
  page: Page,
  value: string,
  expectedStatus: string,
): Promise<void> {
  await expect
    .poll(
      async () => {
        const renameInput = page.locator('[data-testid="clip-rename-input"]');
        await renameInput.fill(value);
        const actual = await renameInput.inputValue().catch(() => "");
        if (actual !== value) return "";
        await page.locator('[data-testid="clip-rename-btn"]').click();
        return page
          .locator('[data-testid="clip-status"]')
          .innerText()
          .catch(() => "");
      },
      { timeout: 30_000 },
    )
    .toContain(expectedStatus);
}

async function clipNames(page: Page): Promise<string[]> {
  const clips = await bridgeClips(page);
  return clips.map((c: any) => c.name).sort();
}

test.describe("TASK-94 clip rename", () => {
  test("rename preserves markers/bindings, duplicate is a visible error, rename survives reload", async ({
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
        scene_id: "t94-scene",
        name: "t94-scene",
        entities: [
          {
            id: "t94-a",
            name: "ClipA",
            components: [
              { type_id: "editor.Name", values: { name: "ClipA" } },
              ...spriteComponents(ATLAS_NAME, -170, 80),
            ],
          },
          {
            id: "t94-b",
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

    // Create "walk" through the section, author two markers, and bind
    // "walk" on t94-b as well so the rename must update two bindings.
    await selectEntity(page, "t94-a");
    await fillClipForm(page, "walk");
    await page.locator('[data-testid="clip-create-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Clip "walk" created and bound',
      { timeout: 15_000 },
    );
    await addMarker(page, "step", FRAME_MS);
    await addMarker(page, "beat", 1200);

    await selectEntity(page, "t94-b");
    await page
      .locator('[data-testid="clip-assign-select"]')
      .selectOption("walk");
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Bound to "walk"',
      { timeout: 15_000 },
    );

    // AC1/AC2: rename "walk" -> "run" from t94-a's section. Bounded
    // retry gated on the bridge clip list: re-fill + re-submit only
    // while no clip named "run" exists yet, so a re-render reset of
    // the rename draft cannot silently submit the current name, and
    // a landed rename is never submitted twice.
    await selectEntity(page, "t94-a");
    await expect
      .poll(
        async () => {
          const clips = await bridgeClips(page);
          if (clips.some((c: any) => c.name === "run")) return true;
          const renameInput = page.locator('[data-testid="clip-rename-input"]');
          await renameInput.fill("run");
          if ((await renameInput.inputValue().catch(() => "")) !== "run")
            return false;
          await page
            .locator('[data-testid="clip-rename-btn"]')
            .click({ timeout: 2_000 })
            .catch(() => undefined);
          return false;
        },
        { timeout: 30_000 },
      )
      .toBe(true);
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Clip "walk" renamed to "run"',
      { timeout: 15_000 },
    );
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      "bindings updated on t94-a, t94-b",
    );
    log94("ac1-rename-status", {
      status: await page.locator('[data-testid="clip-status"]').innerText(),
    });

    await expect(
      page.locator('[data-testid="clip-assign-select"] option[value="run"]'),
    ).toHaveCount(1, { timeout: 15_000 });
    await expect(
      page.locator('[data-testid="clip-assign-select"] option[value="walk"]'),
    ).toHaveCount(0);
    await expect(page.locator('[data-testid="clip-rename-input"]')).toHaveValue(
      "run",
    );
    await expect(
      page.locator('[data-testid="clip-marker-row-step"]'),
    ).toContainText("step at 400 ms", { timeout: 15_000 });
    await expect(
      page.locator('[data-testid="clip-marker-row-beat"]'),
    ).toContainText("beat at 1200 ms");

    const renamedClips = await bridgeClips(page);
    expect(renamedClips.map((c: any) => c.name)).toEqual(["run"]);
    expect(renamedClips[0].markers).toEqual([
      { name: "step", elapsed_ms: FRAME_MS },
      { name: "beat", elapsed_ms: 1200 },
    ]);
    expect(renamedClips[0].frame_duration_ms).toBe(FRAME_MS);
    expect(renamedClips[0].frames).toHaveLength(4);
    expect(renamedClips[0].loop).toBe(true);
    await expect
      .poll(async () => snapshotBindings(page), { timeout: 15_000 })
      .toEqual({ "t94-a": "run", "t94-b": "run" });
    log94("ac2-bindings-updated", { clips: renamedClips });

    // AC3: a second clip "idle", then rename it onto the taken name
    // "run" — visible error, no silent duplicate, binding untouched.
    await fillClipForm(page, "idle");
    await page.locator('[data-testid="clip-create-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Clip "idle" created and bound',
      { timeout: 15_000 },
    );
    await submitRenameExpecting(
      page,
      "run",
      'Rename failed: a clip named "run" already exists.',
    );
    expect(await clipNames(page)).toEqual(["idle", "run"]);
    await expect(
      page.locator('[data-testid="clip-assign-select"]'),
    ).toHaveValue("idle");
    log94("ac3-duplicate-rejected", {
      status: await page.locator('[data-testid="clip-status"]').innerText(),
      names: await clipNames(page),
    });

    // Same-name and empty renames are visible no-op errors as well.
    await submitRenameExpecting(
      page,
      "idle",
      'Clip "idle" already has that name',
    );
    await submitRenameExpecting(page, "   ", "Clip name must not be empty.");
    expect(await clipNames(page)).toEqual(["idle", "run"]);

    // AC1 persistence: save + full reload + load keeps "run" (markers
    // intact) and "idle", with t94-b still bound to "run".
    await page.evaluate(async () => {
      await (window as any).__editorTest__.save_scene("t94-scene");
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
        typeof (window as any).__editorTest__.get_animation_clips === "function",
      { timeout: WASM_LOAD_TIMEOUT },
    );
    await page.evaluate(async () => {
      await (window as any).__editorTest__.load_project();
    });
    await page.evaluate(async () => {
      await (window as any).__editorTest__.load_scene("t94-scene");
    });
    await page.waitForTimeout(2500);

    await expect
      .poll(
        async () => {
          const clips = await bridgeClips(page);
          return clips.map((c: any) => c.name).sort();
        },
        { timeout: 15_000 },
      )
      .toEqual(["idle", "run"]);
    const reloadedRun = (await bridgeClips(page)).find(
      (c: any) => c.name === "run",
    );
    expect(reloadedRun?.markers).toEqual([
      { name: "step", elapsed_ms: FRAME_MS },
      { name: "beat", elapsed_ms: 1200 },
    ]);
    log94("ac1-after-reload", { run: reloadedRun });

    await selectEntity(page, "t94-b");
    await expect(
      page.locator('[data-testid="clip-assign-select"]'),
    ).toHaveValue("run", { timeout: 15_000 });
    await expect(
      page.locator('[data-testid="clip-marker-row-step"]'),
    ).toContainText("step at 400 ms", { timeout: 15_000 });
    await expect(
      page.locator('[data-testid="clip-marker-row-beat"]'),
    ).toContainText("beat at 1200 ms");
    await expect(page.locator('[data-testid="clip-rename-input"]')).toHaveValue(
      "run",
    );

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
