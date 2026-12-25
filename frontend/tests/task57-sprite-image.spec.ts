import { test, expect, type Page } from "@playwright/test";
import { deflateSync } from "node:zlib";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task57-sprite-image (TASK-57, B20-02) — Sprite2D.asset real image in preview.
 *
 * Seeded scene (bridge-direct):
 *   - PNG 200×100 non-square with alpha: left half red, right half blue,
 *     bottom-left quadrant fully transparent. Imported via
 *     `import_asset_file` (bytes → OPFS `resources/t57-hero.png`).
 *   - Direct entity `t57-direct` with Sprite2D.asset = t57-hero.png.
 *   - Scene Asset `T57Actor` whose root entity carries the same Sprite2D,
 *     placed as a Scene Instance.
 *   - Entity `t57-ghost` with Sprite2D.asset = t57-ghost.png (never
 *     imported) → declared magenta fallback + diagnostic, no crash.
 *
 * Probes: element screenshot of the Bevy canvas decoded in-page
 * (ImageBitmap → getImageData). Asserts red/blue halves at the predicted
 * world positions (proves real image + non-square aspect), dark clear
 * color in the transparent quadrant (proves alpha), magenta at the ghost,
 * the same in Play mode, `get_sprite_image_diagnostics()` content, a
 * console warning for the ghost, and save → reload → load preserving
 * both the reference and the rendered image.
 *
 * Config: playwright.task57.config.ts (port 5217).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const HERO_NAME = "t57-hero.png";
const GHOST_NAME = "t57-ghost.png";
const IMG_W = 200;
const IMG_H = 100;

// World positions (world unit ≈ CSS px at Camera2d default scale 1).
const DIRECT_POS = { x: -170, y: 80 };
const INSTANCE_POS = { x: 170, y: 80 };
const GHOST_POS = { x: 0, y: -150 };

function log57(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK57[${name}] ` + JSON.stringify(data));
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
 *  bottom-left fully transparent. */
function makeHeroPngBase64(): string {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(IMG_W, 0);
  ihdr.writeUInt32BE(IMG_H, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // color type RGBA
  const raw = Buffer.alloc(IMG_H * (1 + IMG_W * 4));
  for (let y = 0; y < IMG_H; y++) {
    const rowStart = y * (1 + IMG_W * 4);
    raw[rowStart] = 0; // filter: none
    for (let x = 0; x < IMG_W; x++) {
      const i = rowStart + 1 + x * 4;
      if (y >= IMG_H / 2 && x < IMG_W / 2) {
        raw[i + 3] = 0; // transparent quadrant
      } else if (x < IMG_W / 2) {
        raw[i] = 255; // red
        raw[i + 3] = 255;
      } else {
        raw[i + 2] = 255; // blue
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
      typeof (window as any).__editorTest__.create_scene_asset === "function" &&
      typeof (window as any).__editorTest__.place_scene_instance === "function" &&
      typeof (window as any).__editorTest__.get_sprite_image_diagnostics === "function" &&
      typeof (window as any).__editorTest__.save_scene === "function" &&
      typeof (window as any).__editorTest__.load_scene === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
}

function spriteComponents(asset: string) {
  return [
    {
      type_id: "editor.Transform2D",
      values: {
        translation: { x: 0, y: 0 },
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

interface Rgb {
  r: number;
  g: number;
  b: number;
}

interface CanvasProbe {
  samples: Record<string, Rgb | null>;
  counts: { red: number; blue: number; magenta: number };
}

/** Screenshot the Bevy canvas and sample world points (origin = canvas
 *  center, +y up, 1 unit ≈ 1 CSS px). Also counts pure red/blue/magenta
 *  pixels over the whole canvas as a position-independent check. */
async function probeCanvas(
  page: Page,
  points: Record<string, { x: number; y: number }>,
): Promise<CanvasProbe> {
  const canvas = page.locator("canvas").first();
  const box = await canvas.boundingBox();
  expect(box, "bevy canvas has a bounding box").toBeTruthy();
  const shot = await canvas.screenshot();
  const result = await page.evaluate(
    async ({ b64, boxWidth, boxHeight, pts }) => {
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
      let red = 0;
      let blue = 0;
      let magenta = 0;
      for (let i = 0; i < data.length; i += 4) {
        const r = data[i];
        const g = data[i + 1];
        const b = data[i + 2];
        if (r > 200 && g < 80 && b < 80) red++;
        else if (b > 200 && r < 80 && g < 80) blue++;
        else if (r > 200 && g < 80 && b > 200) magenta++;
      }
      return { samples, counts: { red, blue, magenta } };
    },
    {
      b64: shot.toString("base64"),
      boxWidth: box!.width,
      boxHeight: box!.height,
      pts: points,
    },
  );
  return result as CanvasProbe;
}

function isRed(c: Rgb | null): boolean {
  return !!c && c.r > 200 && c.g < 80 && c.b < 80;
}
function isBlue(c: Rgb | null): boolean {
  return !!c && c.b > 200 && c.r < 80 && c.g < 80;
}
function isMagenta(c: Rgb | null): boolean {
  return !!c && c.r > 200 && c.g < 80 && c.b > 200;
}
function isDark(c: Rgb | null): boolean {
  return !!c && c.r < 80 && c.g < 80 && c.b < 80;
}

const HERO_POINTS = {
  directRed: { x: DIRECT_POS.x - 50, y: DIRECT_POS.y + 25 },
  directBlue: { x: DIRECT_POS.x + 50, y: DIRECT_POS.y + 25 },
  directTransparent: { x: DIRECT_POS.x - 50, y: DIRECT_POS.y - 25 },
  instanceRed: { x: INSTANCE_POS.x - 50, y: INSTANCE_POS.y + 25 },
  instanceBlue: { x: INSTANCE_POS.x + 50, y: INSTANCE_POS.y + 25 },
  ghostFallback: { x: GHOST_POS.x, y: GHOST_POS.y },
};

/** The full hero-visible predicate assertHeroVisible checks, for polling. */
function heroMatches(probe: CanvasProbe): boolean {
  return (
    isRed(probe.samples.directRed) &&
    isBlue(probe.samples.directBlue) &&
    isDark(probe.samples.directTransparent) &&
    isRed(probe.samples.instanceRed) &&
    isBlue(probe.samples.instanceBlue) &&
    probe.counts.red > 4000 &&
    probe.counts.blue > 4000
  );
}

/**
 * Poll the canvas probe until `predicate` holds. Scene/instance loads
 * and play-mode switches settle asynchronously in the engine, so a
 * single screenshot races the presented frame; the asserted pixel
 * criteria are unchanged, just observed until they really appear.
 */
async function waitForProbe(
  page: Page,
  points: Record<string, { x: number; y: number }>,
  predicate: (p: CanvasProbe) => boolean,
  label: string,
  timeoutMs = 30_000,
): Promise<CanvasProbe> {
  let last: CanvasProbe | undefined;
  try {
    await expect
      .poll(
        async () => {
          last = await probeCanvas(page, points);
          return predicate(last);
        },
        { timeout: timeoutMs, intervals: [300], message: label },
      )
      .toBe(true);
  } catch (e) {
    log57(`probe-timeout-${label}`, {
      samples: last?.samples,
      counts: last?.counts,
    });
    throw e;
  }
  return last!;
}

function assertHeroVisible(probe: CanvasProbe, phase: string): void {
  log57(phase, { samples: probe.samples, counts: probe.counts });
  expect(isRed(probe.samples.directRed), `${phase}: direct red half`).toBe(
    true,
  );
  expect(isBlue(probe.samples.directBlue), `${phase}: direct blue half`).toBe(
    true,
  );
  expect(
    isDark(probe.samples.directTransparent),
    `${phase}: direct transparent quadrant shows clear color`,
  ).toBe(true);
  expect(isRed(probe.samples.instanceRed), `${phase}: instance red half`).toBe(
    true,
  );
  expect(
    isBlue(probe.samples.instanceBlue),
    `${phase}: instance blue half`,
  ).toBe(true);
  // Position-independent totals: two 100×50 red + two 100×50 blue quadrants
  // (direct + instance) minus antialiasing edges must remain large.
  expect(probe.counts.red, `${phase}: red pixel count`).toBeGreaterThan(4000);
  expect(probe.counts.blue, `${phase}: blue pixel count`).toBeGreaterThan(4000);
}

test.describe("TASK-57 Sprite2D real image in preview", () => {
  test("direct + instanced PNG visible in edit/play; missing asset diagnosed; save/reload preserves", async ({
    page,
  }) => {
    test.setTimeout(300_000);

    const pageErrors: string[] = [];
    const spriteWarnings: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));
    page.on("console", (msg) => {
      const text = msg.text();
      if (text.includes("Sprite2D asset")) spriteWarnings.push(text);
    });

    await bootToEditor(page);

    // 1) Import the PNG bytes into the existing asset store (OPFS resources/).
    const importResult = await page.evaluate(async (b64: string) => {
      const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
      const r = await (window as any).__editorTest__.import_asset_file(
        "t57-hero.png",
        "image/png",
        bytes,
      );
      return typeof r === "string" ? JSON.parse(r) : r;
    }, makeHeroPngBase64());
    log57("import", { result: importResult });
    expect(importResult?.ok ?? true).toBeTruthy();

    // 2) Scene Asset whose root carries the same Sprite2D, body written to
    //    OPFS, then load_project() warms the body cache from catalog files.
    const created = await page.evaluate(async () => {
      const raw = await (window as any).__editorTest__.create_scene_asset("T57Actor", "actor");
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    });
    expect(created?.asset_id).toBeTruthy();
    expect(created?.logical_path).toBeTruthy();
    const assetDoc = {
      asset_id: created.asset_id,
      logical_path: created.logical_path,
      role: "actor",
      version: 1,
      entities: [
        {
          local_id: "root",
          local_path: "root",
          name: "T57ActorRoot",
          components: [
            { type_id: "editor.Name", values: { name: "T57ActorRoot" } },
            {
              type_id: "editor.Transform2D",
              values: {
                translation: { x: INSTANCE_POS.x, y: INSTANCE_POS.y },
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
              },
            },
          ],
        },
      ],
      metadata: {},
    };
    await page.evaluate(
      async ({ path, doc }: { path: string; doc: unknown }) => {
        await (window as any).opfs_save_file(path, JSON.stringify(doc));
      },
      {
        path: `assets/${created.logical_path}.asset.json`,
        doc: assetDoc,
      },
    );
    // Raw OPFS writes bypass the engine's in-memory mirror; rehydrate it
    // so load_project's body-cache warm sees the seeded asset body.
    // load_project awaits its asset-body-cache warm internally, so the
    // awaited evaluate below is the observable completion signal.
    await page.evaluate(async () => {
      await (window as any).__editorTest__.rehydrateProjectStore();
      await (window as any).__editorTest__.load_project();
    });

    // 3) Seed the scene: direct hero entity + ghost entity, then place the
    //    asset as an instance.
    await page.evaluate(
      (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      {
        version: "0.1",
        scene_id: "t57-scene",
        name: "t57-scene",
        entities: [
          {
            id: "t57-direct",
            name: "DirectHero",
            components: [
              { type_id: "editor.Name", values: { name: "DirectHero" } },
              {
                type_id: "editor.Transform2D",
                values: {
                  translation: { x: DIRECT_POS.x, y: DIRECT_POS.y },
                  rotation: 0,
                  scale: { x: 1, y: 1 },
                },
              },
              spriteComponents(HERO_NAME)[1],
            ],
          },
          {
            id: "t57-ghost",
            name: "GhostHero",
            components: [
              { type_id: "editor.Name", values: { name: "GhostHero" } },
              {
                type_id: "editor.Transform2D",
                values: {
                  translation: { x: GHOST_POS.x, y: GHOST_POS.y },
                  rotation: 0,
                  scale: { x: 1, y: 1 },
                },
              },
              spriteComponents(GHOST_NAME)[1],
            ],
          },
        ],
      },
    );
    await page.evaluate(async (id: string) => {
      await (window as any).__editorTest__.place_scene_instance(id);
    }, created.asset_id);

    // Diagnostics: ghost diagnosed, hero resolved; console warning emitted.
    // Poll one joint snapshot: ghost present, hero absent, warning out.
    let diagnostics: any[] = [];
    await expect
      .poll(
        async () => {
          diagnostics = await page.evaluate(async () => {
            const raw = await (window as any).__editorTest__.get_sprite_image_diagnostics();
            return typeof raw === "string" ? JSON.parse(raw) : raw;
          });
          return (
            diagnostics.some((d: any) => d.asset === GHOST_NAME) &&
            !diagnostics.some((d: any) => d.asset === HERO_NAME) &&
            spriteWarnings.some((w) => w.includes(GHOST_NAME))
          );
        },
        {
          timeout: 30_000,
          intervals: [300],
          message: "sprite image diagnostics settled",
        },
      )
      .toBe(true);
    log57("diagnostics-edit", { diagnostics, spriteWarnings });
    expect(Array.isArray(diagnostics)).toBe(true);
    expect(
      diagnostics.some((d: any) => d.asset === GHOST_NAME),
      "missing asset produces a diagnostic",
    ).toBe(true);
    expect(
      diagnostics.some((d: any) => d.asset === HERO_NAME),
      "resolved asset produces no diagnostic",
    ).toBe(false);
    expect(
      spriteWarnings.some((w) => w.includes(GHOST_NAME)),
      "missing asset warns on console",
    ).toBe(true);

    // 4) Edit mode: real image (direct + instanced), alpha, magenta fallback.
    const editProbe = await waitForProbe(
      page,
      HERO_POINTS,
      (p) =>
        heroMatches(p) &&
        isMagenta(p.samples.ghostFallback) &&
        p.counts.magenta > 4000,
      "edit-hero-rendered",
    );
    assertHeroVisible(editProbe, "edit");
    expect(
      isMagenta(editProbe.samples.ghostFallback),
      "edit: ghost shows magenta fallback",
    ).toBe(true);
    expect(
      editProbe.counts.magenta,
      "edit: magenta pixel count",
    ).toBeGreaterThan(4000);

    // 5) Play mode: same entities/images keep rendering.
    await page.evaluate(() => (window as any).__editorTest__.enter_play_mode());
    const playProbe = await waitForProbe(
      page,
      HERO_POINTS,
      (p) =>
        heroMatches(p) &&
        isMagenta(p.samples.ghostFallback) &&
        p.counts.magenta > 4000,
      "play-hero-rendered",
    );
    assertHeroVisible(playProbe, "play");
    expect(
      isMagenta(playProbe.samples.ghostFallback),
      "play: ghost still magenta fallback",
    ).toBe(true);
    await page.evaluate(() => (window as any).__editorTest__.exit_play_mode());

    // No crash anywhere so far.
    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);

    // 6) Save + full reload + load: reference and image preserved.
    await page.evaluate(async () => {
      await (window as any).__editorTest__.save_scene("t57-scene");
    });
    await page.reload();
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForFunction(
      () =>
        typeof (window as any).__editorTest__.load_scene === "function" &&
        typeof (window as any).__editorTest__.get_sprite_image_diagnostics === "function",
      { timeout: WASM_LOAD_TIMEOUT },
    );
    await page.evaluate(async () => {
      await (window as any).__editorTest__.load_project();
    });
    await page.evaluate(async () => {
      await (window as any).__editorTest__.load_scene("t57-scene");
    });
    await expect
      .poll(
        async () => {
          const snap = await page.evaluate(() => {
            const raw = (window as any).__editorTest__.get_scene_snapshot();
            return typeof raw === "string" ? JSON.parse(raw) : raw;
          });
          const ent = (snap?.entities ?? []).find(
            (e: any) => e.id === "t57-direct",
          );
          return (ent?.components ?? []).find(
            (c: any) => c.type_id === "editor.Sprite2D",
          )?.values?.asset;
        },
        {
          timeout: 30_000,
          intervals: [300],
          message: "direct sprite asset after reload",
        },
      )
      .toBe(HERO_NAME);

    const snapshot = await page.evaluate(() => {
      const raw = (window as any).__editorTest__.get_scene_snapshot();
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    });
    const direct = (snapshot?.entities ?? []).find(
      (e: any) => e.id === "t57-direct",
    );
    const directSprite = (direct?.components ?? []).find(
      (c: any) => c.type_id === "editor.Sprite2D",
    );
    log57("reload-snapshot", { directAsset: directSprite?.values?.asset });
    expect(directSprite?.values?.asset).toBe(HERO_NAME);

    const reloadProbe = await waitForProbe(
      page,
      HERO_POINTS,
      (p) => heroMatches(p),
      "reload-hero-rendered",
    );
    assertHeroVisible(reloadProbe, "reload");

    await expect
      .poll(
        async () => {
          const diags = await page.evaluate(async () => {
            const raw = await (window as any).__editorTest__.get_sprite_image_diagnostics();
            return typeof raw === "string" ? JSON.parse(raw) : raw;
          });
          return diags.some((d: any) => d.asset === GHOST_NAME);
        },
        {
          timeout: 30_000,
          intervals: [300],
          message: "ghost diagnosed after reload",
        },
      )
      .toBe(true);
    const diagnosticsAfter = await page.evaluate(async () => {
      const raw = await (window as any).__editorTest__.get_sprite_image_diagnostics();
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    });
    log57("diagnostics-reload", { diagnostics: diagnosticsAfter });
    expect(
      diagnosticsAfter.some((d: any) => d.asset === GHOST_NAME),
      "ghost still diagnosed after reload",
    ).toBe(true);
    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
