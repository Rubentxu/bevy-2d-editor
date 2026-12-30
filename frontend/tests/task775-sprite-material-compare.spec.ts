import { test, expect, type Page } from "@playwright/test";
import { deflateSync } from "node:zlib";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task775-sprite-material-compare (TASK-775) — Scene vs Player sprite
 * material comparison from the Inspector.
 *
 * Seeded scene (bridge-direct):
 *   - `t775-flash` at (-260, 90): hero PNG; preset set from the GUI,
 *     parameters fixed by GUI and by the Rust components route
 *     (`dispatch_command` SetComponentField), pixels flashed.
 *   - `t775-dissolve` at (260, 90): Dissolve preset; GUI threshold
 *     edit drops the colored-pixel count.
 *   - `t775-noimage` at (0, -170): Flash with no asset.
 *   - `t775-missing` at (260, -170): Dissolve, asset never imported.
 *
 * AC1: the comparison opens from the Inspector at ONE shared frame
 * instant for Scene and Player, and closing it recovers the
 * selection (inspector still on the entity, focus back on the
 * opener). AC2: parameters are fixed through the GUI and through
 * the Rust components route; the panel shows the serialized
 * resource + parameters both destinations resolve. AC3: the flash
 * result is accredited at two instants (0 ms and 250 ms) by canvas
 * pixel probe; a missing texture names the resource and the
 * affected destinations (Scene and Player) in the panel and in the
 * typed Rust diagnostic; no arbitrary shader editor is offered.
 *
 * Config: playwright.task775.config.ts (port 53775).
 * Screenshot: $TMPDIR/task775/task775-compare.png
 */

const WASM_LOAD_TIMEOUT = 120_000;
const HERO_NAME = "t775-hero.png";
const MISSING_NAME = "t775-missing.png";
const IMG_W = 200;
const IMG_H = 100;
const FLASH_POS = { x: -260, y: 90 };
const DISSOLVE_POS = { x: 260, y: 90 };
const OUT_DIR = join(process.env.TMPDIR ?? "/tmp", "task775");
const SCREENSHOT_PATH = join(OUT_DIR, "task775-compare.png");

function log775(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK775[${name}] ` + JSON.stringify(data));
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

/** 200x100 RGBA PNG: top-left red, right half blue, bottom-left clear. */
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
      typeof (window as any).__editorTest__.dispatch_command === "function" &&
      typeof (window as any).__editorTest__.get_sprite_material_diagnostics ===
        "function" &&
      typeof (window as any).__editorTest__.get_scene_snapshot === "function",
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
  dissolveColored: number;
}

const POINTS = {
  flashRedHalf: { x: FLASH_POS.x - 50, y: FLASH_POS.y + 25 },
};

async function probeCanvas(page: Page): Promise<CanvasProbe> {
  const canvas = page.locator("canvas").first();
  const box = await canvas.boundingBox();
  expect(box, "bevy canvas has a bounding box").toBeTruthy();
  const shot = await canvas.screenshot();
  return page.evaluate(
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
      const isColored = (r: number, g: number, b: number) =>
        (r > 150 && g < 130 && b < 130) ||
        (b > 150 && r < 130 && g < 130) ||
        (r > 180 && g > 80 && g < 210 && b < 110);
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
      pts: POINTS,
      rect: {
        x0: DISSOLVE_POS.x - 100,
        x1: DISSOLVE_POS.x + 100,
        y0: DISSOLVE_POS.y - 50,
        y1: DISSOLVE_POS.y + 50,
      },
    },
  );
}

function isPureRed(c: Rgb | null): boolean {
  return !!c && c.r > 200 && c.g < 80 && c.b < 80;
}

function isFlashed(c: Rgb | null): boolean {
  return !!c && c.r > 200 && c.g > 160 && c.b > 160;
}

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
          last = await probeCanvas(page);
          return predicate(last);
        },
        { timeout: timeoutMs, intervals: [300], message: label },
      )
      .toBe(true);
  } catch (e) {
    log775(`probe-timeout-${label}`, {
      samples: last?.samples,
      dissolveColored: last?.dissolveColored,
    });
    throw e;
  }
  return last!;
}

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
  ).toBeVisible({ timeout: 30_000 });
}

test.describe("TASK-775 sprite material Scene/Player comparison", () => {
  test("compare Flash/Dissolve at one instant, recover selection, two-time accreditation, missing texture", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    mkdirSync(OUT_DIR, { recursive: true });

    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootToEditor(page);

    const importResult = await page.evaluate(async (b64: string) => {
      const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
      const r = await (window as any).__editorTest__.import_asset_file(
        "t775-hero.png",
        "image/png",
        bytes,
      );
      return typeof r === "string" ? JSON.parse(r) : r;
    }, makeHeroPngBase64());
    expect(importResult?.ok ?? true).toBeTruthy();

    await page.evaluate(
      (scene) =>
        (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      {
        version: "0.1",
        scene_id: "t775-scene",
        name: "t775-scene",
        entities: [
          spriteEntity("t775-flash", "FlashHero", FLASH_POS),
          spriteEntity("t775-dissolve", "DissolveHero", DISSOLVE_POS),
          spriteEntity(
            "t775-noimage",
            "NoImageHero",
            { x: 0, y: -170 },
            {
              asset: "",
              material_preset: "Flash",
            },
          ),
          spriteEntity(
            "t775-missing",
            "MissingHero",
            { x: 260, y: -170 },
            {
              asset: MISSING_NAME,
              material_preset: "Dissolve",
            },
          ),
        ],
      },
    );

    await waitForSpriteValues(
      page,
      "t775-flash",
      (v) =>
        v.material_preset === "None" &&
        Math.abs((v.material_intensity ?? -1) - 0.85) < 1e-4,
      "flash normalized defaults",
    );
    const baseline = await waitForProbe(
      page,
      (p) => isPureRed(p.samples.flashRedHalf) && p.dissolveColored > 8000,
      "baseline-rendered",
    );
    const baselineColored = baseline.dissolveColored;
    log775("baseline", {
      samples: baseline.samples,
      baselineColored,
    });

    // AC2 GUI route: preset + intensity fixed from the Inspector.
    await selectEntity(page, "t775-flash");
    await page
      .locator('[data-testid="material-preset-select"]')
      .selectOption("Flash");
    await waitForSpriteValues(
      page,
      "t775-flash",
      (v) => v.material_preset === "Flash",
      "flash preset committed via GUI",
    );
    await page.locator('[data-testid="material-intensity-input"]').fill("0.6");
    await page.locator('[data-testid="material-intensity-input"]').press("Tab");
    await waitForSpriteValues(
      page,
      "t775-flash",
      (v) => Math.abs((v.material_intensity ?? -1) - 0.6) < 1e-4,
      "intensity 0.6 committed via GUI",
    );

    // AC2 Rust components route: same field through SetComponentField.
    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_command(
        JSON.stringify({
          command: {
            type: "SetComponentField",
            entity_id: "t775-flash",
            type_id: "editor.Sprite2D",
            field_path: "material_intensity",
            value: 0,
          },
          metadata: { authorship: "test", timestamp: 0 },
        }),
      );
    });
    await waitForSpriteValues(
      page,
      "t775-flash",
      (v) => Math.abs((v.material_intensity ?? -1) - 0) < 1e-4,
      "intensity 0 committed via Rust route",
    );
    const unflashed = await waitForProbe(
      page,
      (p) => isPureRed(p.samples.flashRedHalf),
      "rust-route-intensity-0-rendered",
    );
    expect(isPureRed(unflashed.samples.flashRedHalf)).toBe(true);

    // GUI back to 0.85: the accredited flash (first instant, t=0).
    await page.locator('[data-testid="material-intensity-input"]').fill("0.85");
    await page.locator('[data-testid="material-intensity-input"]').press("Tab");
    await waitForSpriteValues(
      page,
      "t775-flash",
      (v) => Math.abs((v.material_intensity ?? -1) - 0.85) < 1e-4,
      "intensity 0.85 committed via GUI",
    );
    const flashed0 = await waitForProbe(
      page,
      (p) => isFlashed(p.samples.flashRedHalf),
      "flash-at-t0",
    );
    log775("flash-t0", { samples: flashed0.samples });
    expect(isFlashed(flashed0.samples.flashRedHalf)).toBe(true);

    // AC1/AC2: open the comparison at the same instant for both
    // destinations; serialized resource + params identical.
    await page.locator('[data-testid="material-compare-open"]').click();
    await expect(
      page.locator('[data-testid="material-compare-panel"]'),
    ).toBeVisible({ timeout: 10_000 });
    const sceneParams0 = await page
      .locator('[data-testid="material-compare-scene-params"]')
      .innerText();
    const playerParams0 = await page
      .locator('[data-testid="material-compare-player-params"]')
      .innerText();
    log775("compare-t0", { sceneParams0, playerParams0 });
    expect(sceneParams0).toContain('"preset":"Flash"');
    expect(sceneParams0).toContain('"shader":"shaders/sprite_flash.wesl"');
    await expect(
      page.locator('[data-testid="material-compare-scene"]'),
    ).toContainText(HERO_NAME);
    await expect(
      page.locator('[data-testid="material-compare-player"]'),
    ).toContainText(HERO_NAME);
    expect(playerParams0).toBe(sceneParams0);
    await expect(
      page.locator('[data-testid="material-compare-match"]'),
    ).toContainText("Serialized match at 0 ms");
    await expect(
      page.locator('[data-testid="material-compare-note"]'),
    ).toContainText("shader code is not editable");
    expect(
      await page
        .locator('[data-testid="material-compare-panel"] textarea')
        .count(),
    ).toBe(0);

    // Second instant: fix time to 250 ms for BOTH destinations, then
    // accredit the same visual result again (AC3 two times).
    await page.locator('[data-testid="material-compare-time"]').fill("250");
    await expect(
      page.locator('[data-testid="material-compare-match"]'),
    ).toContainText("Serialized match at 250 ms");
    await expect(
      page.locator('[data-testid="material-compare-scene"]'),
    ).toContainText("t=250 ms");
    await expect(
      page.locator('[data-testid="material-compare-player"]'),
    ).toContainText("t=250 ms");
    const flashed250 = await waitForProbe(
      page,
      (p) => isFlashed(p.samples.flashRedHalf),
      "flash-at-t250",
    );
    expect(isFlashed(flashed250.samples.flashRedHalf)).toBe(true);
    log775("flash-t250", { samples: flashed250.samples });
    await page.screenshot({ path: SCREENSHOT_PATH });

    // AC1 close: selection recovered, focus back on the opener.
    await page.locator('[data-testid="material-compare-close"]').click();
    await expect(
      page.locator('[data-testid="material-compare-panel"]'),
    ).toBeHidden({ timeout: 10_000 });
    await expect(
      page.locator('[data-testid="material-preset-select"]'),
    ).toHaveValue("Flash");
    const focusedTestId = await page.evaluate(() => {
      const el = document.activeElement as HTMLElement | null;
      return el?.getAttribute("data-testid") ?? "";
    });
    expect(focusedTestId).toBe("material-compare-open");

    // Dissolve: GUI preset + threshold route + comparison at a fixed
    // instant.
    await selectEntity(page, "t775-dissolve");
    await page
      .locator('[data-testid="material-preset-select"]')
      .selectOption("Dissolve");
    await waitForSpriteValues(
      page,
      "t775-dissolve",
      (v) => v.material_preset === "Dissolve",
      "dissolve preset committed via GUI",
    );
    const dissolved = await waitForProbe(
      page,
      (p) =>
        p.dissolveColored < baselineColored * 0.8 &&
        p.dissolveColored > baselineColored * 0.2,
      "dissolve-seeded-rendered",
    );
    log775("dissolved-seeded", { colored: dissolved.dissolveColored });
    await page.locator('[data-testid="material-threshold-input"]').fill("0.95");
    await page.locator('[data-testid="material-threshold-input"]').press("Tab");
    await waitForSpriteValues(
      page,
      "t775-dissolve",
      (v) => Math.abs((v.material_threshold ?? -1) - 0.95) < 1e-4,
      "threshold 0.95 committed via GUI",
    );
    await waitForProbe(
      page,
      (p) => p.dissolveColored < baselineColored * 0.3,
      "dissolve-095-rendered",
    );
    await page.locator('[data-testid="material-compare-open"]').click();
    await page.locator('[data-testid="material-compare-time"]').fill("400");
    await expect(
      page.locator('[data-testid="material-compare-match"]'),
    ).toContainText("Serialized match at 400 ms");
    await expect(
      page.locator('[data-testid="material-compare-player-params"]'),
    ).toContainText('"shader":"shaders/sprite_dissolve.wesl"');
    await expect(
      page.locator('[data-testid="material-compare-player-params"]'),
    ).toContainText('"params":[0.95');
    await page.locator('[data-testid="material-compare-close"]').click();
    await expect(
      page.locator('[data-testid="material-preset-select"]'),
    ).toHaveValue("Dissolve");

    // AC3 missing texture: panel names resource + destinations, and
    // the typed Rust diagnostic carries resource/destination.
    await selectEntity(page, "t775-noimage");
    await page.locator('[data-testid="material-compare-open"]').click();
    await expect(
      page.locator('[data-testid="material-compare-missing-texture"]'),
    ).toBeVisible({ timeout: 10_000 });
    await expect(
      page.locator('[data-testid="material-compare-missing-texture"]'),
    ).toContainText("(none assigned)");
    await expect(
      page.locator('[data-testid="material-compare-missing-texture"]'),
    ).toContainText("Scene and Player");
    await page.locator('[data-testid="material-compare-close"]').click();

    await selectEntity(page, "t775-missing");
    await page.locator('[data-testid="material-compare-open"]').click();
    await expect(
      page.locator('[data-testid="material-compare-missing-texture"]'),
    ).toContainText(MISSING_NAME, { timeout: 10_000 });
    await expect(
      page.locator('[data-testid="material-compare-missing-texture"]'),
    ).toContainText("Scene and Player");
    await page.locator('[data-testid="material-compare-close"]').click();
    await expect
      .poll(
        async () =>
          page.evaluate(async () => {
            const raw = await (
              window as any
            ).__editorTest__.get_sprite_material_diagnostics();
            const diags = typeof raw === "string" ? JSON.parse(raw) : raw;
            return (diags ?? []).some(
              (d: any) =>
                d.entity?.includes("t775-missing") &&
                d.resource === "t775-missing.png" &&
                d.destination === "scene",
            );
          }),
        {
          timeout: 20_000,
          intervals: [300],
          message: "typed missing-texture diagnostic (resource+destination)",
        },
      )
      .toBe(true);

    // Player destination in the running editor: Play keeps the effect.
    await selectEntity(page, "t775-flash");
    await page.evaluate(() => (window as any).__editorTest__.enter_play_mode());
    const playProbe = await waitForProbe(
      page,
      (p) =>
        isFlashed(p.samples.flashRedHalf) &&
        p.dissolveColored < baselineColored * 0.8,
      "play-rendered",
    );
    expect(isFlashed(playProbe.samples.flashRedHalf)).toBe(true);
    expect(playProbe.dissolveColored).toBeLessThan(baselineColored * 0.8);
    await page.evaluate(() => (window as any).__editorTest__.exit_play_mode());
    await waitForProbe(
      page,
      (p) => isFlashed(p.samples.flashRedHalf),
      "edit-after-exit-rendered",
    );

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
