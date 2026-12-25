import { test, expect, type Page } from "@playwright/test";
import { deflateSync } from "node:zlib";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task58-sprite-material (TASK-58, B20-03) — Flash/Dissolve sprite presets.
 *
 * Seeded scene (bridge-direct, no material keys on the two hero entities —
 * the legacy shape; load normalization must materialize defaults):
 *   - `t58-flash` at (-260, 90): hero PNG sprite, preset applied from the
 *     Inspector; pixel probe must show the red half mixed toward white.
 *   - `t58-dissolve` at (260, 90): hero PNG sprite; colored-pixel count in
 *     its rect must drop with the preset and again as threshold rises.
 *   - `t58-noimage` at (0, -170): Flash preset with no asset → explicit
 *     material diagnostic + Inspector hint.
 *   - `t58-unsupported` at (260, -170): preset "Sparkle", hero image →
 *     explicit unsupported-preset diagnostic + Inspector alert.
 *
 * Also covers: Inspector parameter edit, Undo reverting both a parameter
 * edit and staying consistent in the snapshot, the same rendering in Play
 * mode, and save → reload → load preserving preset + parameters + the
 * original asset reference.
 *
 * Config: playwright.task58.config.ts (port 5218).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const HERO_NAME = "t58-hero.png";
const IMG_W = 200;
const IMG_H = 100;

const FLASH_POS = { x: -260, y: 90 };
const DISSOLVE_POS = { x: 260, y: 90 };
const NOIMAGE_POS = { x: 0, y: -170 };
const UNSUPPORTED_POS = { x: 260, y: -170 };

function log58(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK58[${name}] ` + JSON.stringify(data));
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

/** 200×100 RGBA PNG: top-left red, top-right blue, bottom-right blue,
 *  bottom-left fully transparent (same fixture family as TASK-57). */
function makeHeroPngBase64(): string {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(IMG_W, 0);
  ihdr.writeUInt32BE(IMG_H, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  const raw = Buffer.alloc(IMG_H * (1 + IMG_W * 4));
  for (let y = 0; y < IMG_H; y++) {
    const rowStart = y * (1 + IMG_W * 4);
    raw[rowStart] = 0;
    for (let x = 0; x < IMG_W; x++) {
      const i = rowStart + 1 + x * 4;
      if (y >= IMG_H / 2 && x < IMG_W / 2) {
        raw[i + 3] = 0;
      } else if (x < IMG_W / 2) {
        raw[i] = 255;
        raw[i + 3] = 255;
      } else {
        raw[i + 2] = 255;
        raw[i + 3] = 255;
      }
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
      typeof (window as any).__editorTest__.get_sprite_material_diagnostics === "function" &&
      typeof (window as any).__editorTest__.get_scene_snapshot === "function" &&
      typeof (window as any).__editorTest__.undo === "function" &&
      typeof (window as any).__editorTest__.save_scene === "function" &&
      typeof (window as any).__editorTest__.load_scene === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
}

function spriteEntity(
  id: string,
  name: string,
  pos: { x: number; y: number },
  extraValues: Record<string, unknown> = {},
) {
  return {
    id,
    name,
    components: [
      { type_id: "editor.Name", values: { name } },
      {
        type_id: "editor.Transform2D",
        values: {
          translation: { x: pos.x, y: pos.y },
          rotation: 0,
          scale: { x: 1, y: 1 },
        },
      },
      {
        type_id: "editor.Sprite2D",
        values: {
          asset: HERO_NAME,
          color: { r: 1, g: 1, b: 1, a: 1 },
          anchor: "Center",
          ...extraValues,
        },
      },
    ],
  };
}

interface Rgb {
  r: number;
  g: number;
  b: number;
}

interface CanvasProbe {
  samples: Record<string, Rgb | null>;
  /** Colored pixels (red/blue/edge-orange/flashed-white) inside the
   *  dissolve sprite rect, in world units. */
  dissolveColored: number;
}

async function probeCanvas(
  page: Page,
  points: Record<string, { x: number; y: number }>,
): Promise<CanvasProbe> {
  const canvas = page.locator("canvas").first();
  const box = await canvas.boundingBox();
  expect(box, "bevy canvas has a bounding box").toBeTruthy();
  const shot = await canvas.screenshot();
  const result = await page.evaluate(
    async ({ b64, boxWidth, boxHeight, pts, rect }) => {
      const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
      const bitmap = await createImageBitmap(
        new Blob([bytes], { type: "image/png" }),
      );
      const c2d = document.createElement("canvas");
      c2d.width = bitmap.width;
      c2d.height = bitmap.height;
      const ctx = c2d.getContext("2d")!;
      ctx.drawImage(bitmap, 0, 0);
      const data = ctx.getImageData(0, 0, bitmap.width, bitmap.height).data;
      const scaleX = bitmap.width / boxWidth;
      const scaleY = bitmap.height / boxHeight;
      const px = (sx: number, sy: number) => {
        const ix = Math.round(sx * scaleX);
        const iy = Math.round(sy * scaleY);
        if (ix < 0 || iy < 0 || ix >= bitmap.width || iy >= bitmap.height)
          return null;
        const o = (iy * bitmap.width + ix) * 4;
        return { r: data[o], g: data[o + 1], b: data[o + 2] };
      };
      const samples: Record<
        string,
        { r: number; g: number; b: number } | null
      > = {};
      for (const [name, p] of Object.entries(pts)) {
        samples[name] = px(boxWidth / 2 + p.x, boxHeight / 2 - p.y);
      }
      // Colored-pixel count inside the dissolve rect (world units, +y up).
      const isColored = (r: number, g: number, b: number) =>
        (r > 150 && g < 130 && b < 130) || // red
        (b > 150 && r < 130 && g < 130) || // blue
        (r > 180 && g > 80 && g < 210 && b < 110); // orange edge
      let dissolveColored = 0;
      const x0 = Math.round((boxWidth / 2 + rect.x0) * scaleX);
      const x1 = Math.round((boxWidth / 2 + rect.x1) * scaleX);
      const yTop = Math.round((boxHeight / 2 - rect.y1) * scaleY);
      const yBot = Math.round((boxHeight / 2 - rect.y0) * scaleY);
      for (
        let iy = Math.max(0, yTop);
        iy < Math.min(bitmap.height, yBot);
        iy++
      ) {
        for (let ix = Math.max(0, x0); ix < Math.min(bitmap.width, x1); ix++) {
          const o = (iy * bitmap.width + ix) * 4;
          if (isColored(data[o], data[o + 1], data[o + 2])) dissolveColored++;
        }
      }
      return { samples, dissolveColored };
    },
    {
      b64: shot.toString("base64"),
      boxWidth: box!.width,
      boxHeight: box!.height,
      pts: points,
      rect: {
        x0: DISSOLVE_POS.x - 100,
        x1: DISSOLVE_POS.x + 100,
        y0: DISSOLVE_POS.y - 50,
        y1: DISSOLVE_POS.y + 50,
      },
    },
  );
  return result as CanvasProbe;
}

function isPureRed(c: Rgb | null): boolean {
  return !!c && c.r > 200 && c.g < 80 && c.b < 80;
}
function isFlashed(c: Rgb | null): boolean {
  // Red mixed 85% toward white: (255, ~210+, ~210+).
  return !!c && c.r > 200 && c.g > 160 && c.b > 160;
}

const POINTS = {
  flashRedHalf: { x: FLASH_POS.x - 50, y: FLASH_POS.y + 25 },
  dissolveRedHalf: { x: DISSOLVE_POS.x - 50, y: DISSOLVE_POS.y + 25 },
};

async function snapshotSprite(page: Page, entityId: string): Promise<any> {
  const snapshot = await page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_scene_snapshot();
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  });
  const entity = (snapshot?.entities ?? []).find((e: any) => e.id === entityId);
  return (entity?.components ?? []).find(
    (c: any) => c.type_id === "editor.Sprite2D",
  );
}

async function materialDiagnostics(page: Page): Promise<any[]> {
  return page.evaluate(async () => {
    const raw = await (window as any).__editorTest__.get_sprite_material_diagnostics();
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  });
}

/**
 * Poll the canvas probe until `predicate` holds. Document commits land
 * before the renderer presents them, so a single screenshot races the
 * frame; the asserted pixel criteria are unchanged, just observed
 * until they really appear.
 */
async function waitForProbe(
  page: Page,
  predicate: (p: CanvasProbe) => boolean,
  label: string,
  timeoutMs = 20_000,
): Promise<CanvasProbe> {
  let last: CanvasProbe | undefined;
  try {
    await expect
      .poll(
        async () => {
          last = await probeCanvas(page, POINTS);
          return predicate(last);
        },
        { timeout: timeoutMs, intervals: [300], message: label },
      )
      .toBe(true);
  } catch (e) {
    log58(`probe-timeout-${label}`, {
      samples: last?.samples,
      dissolveColored: last?.dissolveColored,
    });
    throw e;
  }
  return last!;
}

/** Poll a sprite's document values until `predicate` holds. */
async function waitForSpriteValues(
  page: Page,
  entityId: string,
  predicate: (v: any) => boolean,
  label: string,
): Promise<any> {
  let last: any;
  await expect
    .poll(
      async () => {
        last = (await snapshotSprite(page, entityId))?.values;
        return !!last && predicate(last);
      },
      { timeout: 20_000, intervals: [200], message: label },
    )
    .toBe(true);
  return last;
}

async function selectEntity(page: Page, id: string): Promise<void> {
  await page.locator(`[data-testid="hierarchy-entity-${id}"]`).click({
    timeout: 30_000,
  });
  await expect(
    page.locator('[data-testid="material-preset-select"]'),
  ).toBeVisible({
    timeout: 30_000,
  });
}

test.describe("TASK-58 sprite material presets (Flash/Dissolve)", () => {
  test("presets render in edit/play, edit from Inspector, undo, diagnose, persist", async ({
    page,
  }) => {
    test.setTimeout(300_000);

    const pageErrors: string[] = [];
    const materialWarnings: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));
    page.on("console", (msg) => {
      const text = msg.text();
      if (text.includes("material preset")) materialWarnings.push(text);
    });

    await bootToEditor(page);

    // 1) Import the hero PNG into the asset store (OPFS resources/).
    const importResult = await page.evaluate(async (b64: string) => {
      const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
      const r = await (window as any).__editorTest__.import_asset_file(
        "t58-hero.png",
        "image/png",
        bytes,
      );
      return typeof r === "string" ? JSON.parse(r) : r;
    }, makeHeroPngBase64());
    log58("import", { ok: importResult?.ok ?? true });
    expect(importResult?.ok ?? true).toBeTruthy();

    // 2) Seed the scene. Hero entities carry NO material keys (legacy
    //    shape); noimage/unsupported carry their preset strings.
    await page.evaluate(
      (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      {
        version: "0.1",
        scene_id: "t58-scene",
        name: "t58-scene",
        entities: [
          spriteEntity("t58-flash", "FlashHero", FLASH_POS),
          spriteEntity("t58-dissolve", "DissolveHero", DISSOLVE_POS),
          spriteEntity("t58-noimage", "NoImageHero", NOIMAGE_POS, {
            asset: "",
            material_preset: "Flash",
          }),
          spriteEntity("t58-unsupported", "UnsupportedHero", UNSUPPORTED_POS, {
            material_preset: "Sparkle",
          }),
        ],
      },
    );
    // Load normalization materialized the default keys on the document.
    const flashValues0 = await waitForSpriteValues(
      page,
      "t58-flash",
      (v) =>
        v.material_preset === "None" &&
        Math.abs((v.material_intensity ?? -1) - 0.85) < 1e-4,
      "flash normalized defaults",
    );
    log58("normalized", { flashValues0 });
    expect(flashValues0?.material_preset).toBe("None");
    expect(flashValues0?.material_intensity).toBeCloseTo(0.85, 5);

    // 3) Baseline: pure red halves, full dissolve rect colored.
    const baseline = await waitForProbe(
      page,
      (p) =>
        isPureRed(p.samples.flashRedHalf) &&
        isPureRed(p.samples.dissolveRedHalf) &&
        p.dissolveColored > 8000,
      "baseline-rendered",
    );
    log58("baseline", {
      samples: baseline.samples,
      dissolveColored: baseline.dissolveColored,
    });
    expect(
      isPureRed(baseline.samples.flashRedHalf),
      "baseline flash pure red",
    ).toBe(true);
    expect(
      isPureRed(baseline.samples.dissolveRedHalf),
      "baseline dissolve pure red",
    ).toBe(true);
    const baselineColored = baseline.dissolveColored;
    expect(baselineColored, "baseline colored count").toBeGreaterThan(8000);

    // Diagnostics already explicit for noimage + unsupported.
    await expect
      .poll(
        async () => {
          const diags = await materialDiagnostics(page);
          return (
            diags.some(
              (d: any) =>
                d.entity?.includes("t58-noimage") && d.preset === "Flash",
            ) &&
            diags.some(
              (d: any) =>
                d.entity?.includes("t58-unsupported") && d.preset === "Sparkle",
            ) &&
            materialWarnings.some((w) => w.includes("Sparkle"))
          );
        },
        {
          timeout: 20_000,
          intervals: [300],
          message: "baseline material diagnostics emitted",
        },
      )
      .toBe(true);
    const diags0 = await materialDiagnostics(page);
    log58("diagnostics-baseline", { diags0, materialWarnings });
    expect(
      diags0.some(
        (d: any) => d.entity?.includes("t58-noimage") && d.preset === "Flash",
      ),
      "noimage Flash diagnostic",
    ).toBe(true);
    expect(
      diags0.some(
        (d: any) =>
          d.entity?.includes("t58-unsupported") && d.preset === "Sparkle",
      ),
      "unsupported Sparkle diagnostic",
    ).toBe(true);
    expect(
      materialWarnings.some((w) => w.includes("Sparkle")),
      "unsupported preset warns on console",
    ).toBe(true);

    // 4) AC2/AC1 — apply Flash from the Inspector on the flash entity.
    await selectEntity(page, "t58-flash");
    await page
      .locator('[data-testid="material-preset-select"]')
      .selectOption("Flash");
    await expect(
      page.locator('[data-testid="material-preset-select"]'),
    ).toHaveValue("Flash");
    await waitForSpriteValues(
      page,
      "t58-flash",
      (v) => v.material_preset === "Flash",
      "flash preset committed",
    );
    const flashed = await waitForProbe(
      page,
      (p) => isFlashed(p.samples.flashRedHalf),
      "flash-rendered",
    );
    log58("flashed", { samples: flashed.samples });
    expect(
      isFlashed(flashed.samples.flashRedHalf),
      "Flash mixes red toward white",
    ).toBe(true);
    expect(
      (await snapshotSprite(page, "t58-flash"))?.values?.material_preset,
    ).toBe("Flash");

    // Edit intensity to 0 from the Inspector: pure red returns.
    await page.locator('[data-testid="material-intensity-input"]').fill("0");
    await expect(
      page.locator('[data-testid="material-intensity-input"]'),
    ).toHaveValue("0");
    await page.locator('[data-testid="material-intensity-input"]').press("Tab");
    await waitForSpriteValues(
      page,
      "t58-flash",
      (v) => Math.abs((v.material_intensity ?? -1) - 0) < 1e-4,
      "intensity 0 committed",
    );
    const unflashed = await waitForProbe(
      page,
      (p) => isPureRed(p.samples.flashRedHalf),
      "intensity-0-rendered",
    );
    log58("intensity-0", { samples: unflashed.samples });
    expect(
      isPureRed(unflashed.samples.flashRedHalf),
      "intensity 0 restores pure red",
    ).toBe(true);
    expect(
      (await snapshotSprite(page, "t58-flash"))?.values?.material_intensity,
    ).toBeCloseTo(0, 5);

    // Undo reverts the parameter edit (separate history entry per commit).
    await page.evaluate(() => (window as any).__editorTest__.undo());
    const afterUndoValues = await waitForSpriteValues(
      page,
      "t58-flash",
      (v) => Math.abs((v.material_intensity ?? -1) - 0.85) < 1e-4,
      "undo restored intensity",
    );
    log58("after-undo-intensity", { afterUndoValues });
    expect(afterUndoValues?.material_intensity).toBeCloseTo(0.85, 5);
    const reflashed = await waitForProbe(
      page,
      (p) => isFlashed(p.samples.flashRedHalf),
      "undo-flash-rendered",
    );
    expect(
      isFlashed(reflashed.samples.flashRedHalf),
      "undo restores flash",
    ).toBe(true);

    // 5) Dissolve from the Inspector: partial discard at default threshold.
    await selectEntity(page, "t58-dissolve");
    await page
      .locator('[data-testid="material-preset-select"]')
      .selectOption("Dissolve");
    await expect(
      page.locator('[data-testid="material-preset-select"]'),
    ).toHaveValue("Dissolve");
    await waitForSpriteValues(
      page,
      "t58-dissolve",
      (v) => v.material_preset === "Dissolve",
      "dissolve preset committed",
    );
    const dissolved = await waitForProbe(
      page,
      (p) =>
        p.dissolveColored < baselineColored * 0.8 &&
        p.dissolveColored > baselineColored * 0.2,
      "dissolve-rendered",
    );
    log58("dissolved", { colored: dissolved.dissolveColored, baselineColored });
    expect(
      dissolved.dissolveColored,
      "dissolve discards a substantial share",
    ).toBeLessThan(baselineColored * 0.8);
    expect(
      dissolved.dissolveColored,
      "dissolve at 0.5 keeps a substantial share",
    ).toBeGreaterThan(baselineColored * 0.2);

    // Raise threshold to 0.95: almost everything discarded.
    await page.locator('[data-testid="material-threshold-input"]').fill("0.95");
    await expect(
      page.locator('[data-testid="material-threshold-input"]'),
    ).toHaveValue("0.95");
    await page.locator('[data-testid="material-threshold-input"]').press("Tab");
    await waitForSpriteValues(
      page,
      "t58-dissolve",
      (v) => Math.abs((v.material_threshold ?? -1) - 0.95) < 1e-4,
      "threshold 0.95 committed",
    );
    const dissolved95 = await waitForProbe(
      page,
      (p) => p.dissolveColored < baselineColored * 0.3,
      "dissolve-095-rendered",
    );
    log58("dissolved-095", { colored: dissolved95.dissolveColored });
    expect(
      dissolved95.dissolveColored,
      "threshold 0.95 discards almost all colored pixels",
    ).toBeLessThan(baselineColored * 0.3);
    expect(
      (await snapshotSprite(page, "t58-dissolve"))?.values?.material_threshold,
    ).toBeCloseTo(0.95, 5);

    // Undo brings the threshold (and the pixels) back.
    await page.evaluate(() => (window as any).__editorTest__.undo());
    await waitForSpriteValues(
      page,
      "t58-dissolve",
      (v) => Math.abs((v.material_threshold ?? -1) - 0.5) < 1e-4,
      "undo restored threshold",
    );
    expect(
      (await snapshotSprite(page, "t58-dissolve"))?.values?.material_threshold,
    ).toBeCloseTo(0.5, 5);
    const dissolvedBack = await waitForProbe(
      page,
      (p) => p.dissolveColored > dissolved95.dissolveColored + 500,
      "undo-dissolve-rendered",
    );
    expect(
      dissolvedBack.dissolveColored,
      "undo restores the mid-threshold dissolve",
    ).toBeGreaterThan(dissolved95.dissolveColored + 500);

    // 6) Inspector diagnostics for noimage + unsupported entities.
    await selectEntity(page, "t58-noimage");
    await expect(
      page.locator('[data-testid="material-preset-no-image"]'),
    ).toBeVisible({ timeout: 10_000 });
    await selectEntity(page, "t58-unsupported");
    await expect(
      page.locator('[data-testid="material-preset-diagnostic"]'),
    ).toBeVisible({ timeout: 10_000 });

    // 7) Play mode: presets keep rendering.
    await page.evaluate(() => (window as any).__editorTest__.enter_play_mode());
    const playProbe = await waitForProbe(
      page,
      (p) =>
        isFlashed(p.samples.flashRedHalf) &&
        p.dissolveColored < baselineColored * 0.8,
      "play-rendered",
    );
    log58("play", {
      samples: playProbe.samples,
      dissolveColored: playProbe.dissolveColored,
    });
    expect(
      isFlashed(playProbe.samples.flashRedHalf),
      "play: flash still applies",
    ).toBe(true);
    expect(
      playProbe.dissolveColored,
      "play: dissolve still discards",
    ).toBeLessThan(baselineColored * 0.8);
    await page.evaluate(() => (window as any).__editorTest__.exit_play_mode());
    // A presented edit frame after exit proves the exit settled before
    // the save below (the same probe the reload phase re-observes).
    await waitForProbe(
      page,
      (p) =>
        isFlashed(p.samples.flashRedHalf) &&
        p.dissolveColored < baselineColored * 0.8,
      "edit-after-exit-rendered",
    );

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);

    // 8) AC3 — save + full reload + load preserves preset, params, asset ref.
    await page.evaluate(async () => {
      await (window as any).__editorTest__.save_scene("t58-scene");
    });
    await page.reload();
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForFunction(
      () =>
        typeof (window as any).__editorTest__.load_scene === "function" &&
        typeof (window as any).__editorTest__.get_sprite_material_diagnostics === "function",
      { timeout: WASM_LOAD_TIMEOUT },
    );
    await page.evaluate(async () => {
      await (window as any).__editorTest__.load_project();
    });
    await page.evaluate(async () => {
      await (window as any).__editorTest__.load_scene("t58-scene");
    });
    await waitForSpriteValues(
      page,
      "t58-flash",
      (v) =>
        v.material_preset === "Flash" &&
        Math.abs((v.material_intensity ?? -1) - 0.85) < 1e-4 &&
        v.asset === HERO_NAME,
      "flash preserved after reload",
    );
    await waitForSpriteValues(
      page,
      "t58-dissolve",
      (v) =>
        v.material_preset === "Dissolve" &&
        Math.abs((v.material_threshold ?? -1) - 0.5) < 1e-4 &&
        v.asset === HERO_NAME,
      "dissolve preserved after reload",
    );

    const flashAfter = (await snapshotSprite(page, "t58-flash"))?.values;
    const dissolveAfter = (await snapshotSprite(page, "t58-dissolve"))?.values;
    log58("reload-snapshot", { flashAfter, dissolveAfter });
    expect(flashAfter?.material_preset).toBe("Flash");
    expect(flashAfter?.material_intensity).toBeCloseTo(0.85, 5);
    expect(flashAfter?.asset).toBe(HERO_NAME);
    expect(dissolveAfter?.material_preset).toBe("Dissolve");
    expect(dissolveAfter?.material_threshold).toBeCloseTo(0.5, 5);
    expect(dissolveAfter?.asset).toBe(HERO_NAME);

    const reloadProbe = await waitForProbe(
      page,
      (p) =>
        isFlashed(p.samples.flashRedHalf) &&
        p.dissolveColored < baselineColored * 0.8,
      "reload-rendered",
    );
    log58("reload-probe", {
      samples: reloadProbe.samples,
      dissolveColored: reloadProbe.dissolveColored,
    });
    expect(
      isFlashed(reloadProbe.samples.flashRedHalf),
      "reload: flash preserved",
    ).toBe(true);
    expect(
      reloadProbe.dissolveColored,
      "reload: dissolve preserved",
    ).toBeLessThan(baselineColored * 0.8);

    await expect
      .poll(
        async () =>
          (await materialDiagnostics(page)).some((d: any) =>
            d.entity?.includes("t58-noimage"),
          ),
        {
          timeout: 20_000,
          intervals: [300],
          message: "noimage diagnostic after reload",
        },
      )
      .toBe(true);
    const diagsAfter = await materialDiagnostics(page);
    expect(
      diagsAfter.some((d: any) => d.entity?.includes("t58-noimage")),
      "reload: noimage diagnostic still explicit",
    ).toBe(true);
    expect(
      pageErrors,
      `page errors after reload: ${pageErrors.join(" | ")}`,
    ).toEqual([]);
  });
});
