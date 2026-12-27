import { test, expect, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { inflateSync } from "node:zlib";
import { fileURLToPath } from "node:url";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task556-lumi-import (TASK-556, LUMI-02) — import and regenerate
 * Lumi's art without losing its references.
 *
 * Fixture: `examples/lumi/arte/` — externally generated 256×32 RGBA
 * atlas (8 cells of 32×32: reposo, paso, salto, semilla, enemigo,
 * tierra, puerta, plataforma), reproducible generator `generar.py`
 * (Python stdlib only; the editor does not generate this art).
 *
 * AC1 (Node-only test): seed 4201 regenerated twice is identical in
 * RGBA (the canonical identity; PNG container bytes depend on zlib),
 * and seed 4202 differs only inside cell 5 (tierra).
 *
 * AC2/AC3 (browser test, public surfaces only — no OPFS seeding):
 * entities are created with the Hierarchy "+ Add Entity" button,
 * positioned/scaled through Inspector fields, `lumi.png` is imported
 * through the Sprite2D "Import image…" file control, the protagonist
 * is framed with a regular-grid animation clip created in the
 * Inspector Animation section, and a second entity picks the same
 * asset from the sprite picker to show the whole sheet. Probes reuse
 * the TASK-57 canvas-screenshot technique (alpha corner, head/belly
 * pixels, tierra pixel that changes between seeds) in edit, Play and
 * after save → reload → load. Cancellation: Escape reverts an
 * uncommitted asset-name edit, a corrupt PNG is rejected before
 * anything is stored, and cancelling the save dialog leaves the
 * scene intact. Replacement re-imports the 4202 regeneration under
 * the same file name: references survive, only tierra pixels change.
 *
 * Config: playwright.task556.config.ts (port 53166).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const ASSET_NAME = "lumi.png";

function arteDir(): string {
  const specDir = path.dirname(fileURLToPath(import.meta.url));
  const candidates = [
    path.resolve(specDir, "../../examples/lumi/arte"),
    path.resolve(process.cwd(), "../examples/lumi/arte"),
  ];
  for (const c of candidates) {
    if (fs.existsSync(path.join(c, "generar.py"))) return c;
  }
  throw new Error(`LUMI arte dir not found; tried ${candidates.join(", ")}`);
}

const ARTE = arteDir();
const SHOTS = path.join(os.tmpdir(), "task556-shots");

function log556(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK556[${name}] ` + JSON.stringify(data));
}

function sha256(buf: Buffer | Uint8Array): string {
  return createHash("sha256").update(buf).digest("hex");
}

/** Decode a PNG produced by generar.py (filter-0 scanlines only). */
function decodePngRgba(buf: Buffer): { w: number; h: number; rgba: Buffer } {
  let pos = 8;
  let w = 0;
  let h = 0;
  const idat: Buffer[] = [];
  while (pos < buf.length) {
    const len = buf.readUInt32BE(pos);
    const tag = buf.toString("ascii", pos + 4, pos + 8);
    const data = buf.subarray(pos + 8, pos + 8 + len);
    if (tag === "IHDR") {
      w = data.readUInt32BE(0);
      h = data.readUInt32BE(4);
    } else if (tag === "IDAT") {
      idat.push(data);
    }
    pos += 8 + len + 4;
  }
  const raw = inflateSync(Buffer.concat(idat));
  const stride = w * 4 + 1;
  const rgba = Buffer.alloc(w * h * 4);
  for (let y = 0; y < h; y++) {
    const filter = raw[y * stride];
    if (filter !== 0) {
      throw new Error(`unexpected PNG filter ${filter} at row ${y}`);
    }
    raw.copy(rgba, y * w * 4, y * stride + 1, (y + 1) * stride);
  }
  return { w, h, rgba };
}

function px(
  img: { w: number; rgba: Buffer },
  x: number,
  y: number,
): [number, number, number, number] {
  const i = (y * img.w + x) * 4;
  return [img.rgba[i], img.rgba[i + 1], img.rgba[i + 2], img.rgba[i + 3]];
}

function diffCells(
  a: { w: number; h: number; rgba: Buffer },
  b: { w: number; h: number; rgba: Buffer },
): number[] {
  const cells = new Set<number>();
  for (let y = 0; y < a.h; y++) {
    for (let x = 0; x < a.w; x++) {
      const pa = px(a, x, y);
      const pb = px(b, x, y);
      if (pa.some((v, i) => v !== pb[i])) cells.add(Math.floor(x / 32));
    }
  }
  return [...cells].sort((m, n) => m - n);
}

interface Regen {
  dir4201a: string;
  dir4201b: string;
  dir4202: string;
}

function regenerateAll(): Regen {
  const base = fs.mkdtempSync(path.join(os.tmpdir(), "t556-regen-"));
  const gen = (seed: number, sub: string): string => {
    const out = path.join(base, sub);
    execFileSync(
      "python3",
      [path.join(ARTE, "generar.py"), "--seed", String(seed), "--out", out],
      {
        stdio: "pipe",
      },
    );
    return out;
  };
  return {
    dir4201a: gen(4201, "a1"),
    dir4201b: gen(4201, "a2"),
    dir4202: gen(4202, "b"),
  };
}

describeRegenTests();

function describeRegenTests(): void {
  test.describe("TASK-556 AC1 regeneration (external generator)", () => {
    test("4201 twice identical in RGBA; 4202 changes only cell 5 (tierra)", async () => {
      const regen = regenerateAll();
      const a1png = fs.readFileSync(path.join(regen.dir4201a, "lumi.png"));
      const a2png = fs.readFileSync(path.join(regen.dir4201b, "lumi.png"));
      const bpng = fs.readFileSync(path.join(regen.dir4202, "lumi.png"));
      const committedPng = fs.readFileSync(path.join(ARTE, "lumi.png"));
      const receta = JSON.parse(
        fs.readFileSync(path.join(ARTE, "receta.json"), "utf8"),
      ) as { version: number; seed: number; sha256_rgba: string };

      const a1 = decodePngRgba(a1png);
      const a2 = decodePngRgba(a2png);
      const b = decodePngRgba(bpng);
      const committed = decodePngRgba(committedPng);

      log556("regen-hashes", {
        png4201a: sha256(a1png),
        png4201b: sha256(a2png),
        png4202: sha256(bpng),
        pngCommitted: sha256(committedPng),
        rgba4201: sha256(a1.rgba),
        rgba4202: sha256(b.rgba),
        recetaRgba: receta.sha256_rgba,
      });

      // Same environment: PNG bytes identical across both 4201 runs.
      expect(sha256(a1png)).toBe(sha256(a2png));
      // Canonical identity: RGBA identical and equal to the recipe.
      expect(sha256(a1.rgba)).toBe(sha256(a2.rgba));
      expect(sha256(a1.rgba)).toBe(receta.sha256_rgba);
      expect(sha256(committed.rgba)).toBe(receta.sha256_rgba);
      expect(receta.version).toBe(1);
      expect(receta.seed).toBe(4201);
      // 4202: different atlas, diff confined to cell 5 (tierra).
      expect(sha256(b.rgba)).not.toBe(sha256(a1.rgba));
      expect(diffCells(a1, b)).toEqual([5]);
      // Probe pixel used by the browser test: sheet (182,15).
      expect(px(a1, 182, 15)).toEqual([227, 119, 69, 255]);
      expect(px(b, 182, 15)).toEqual([33, 29, 55, 255]);
      // Protagonist pixels are seed-invariant.
      expect(px(b, 15, 5)).toEqual(px(a1, 15, 5));
      expect(px(b, 16, 20)).toEqual(px(a1, 16, 20));
    });
  });
}

// ── Browser (GUI public surface) ─────────────────────────────────────

interface Rgb {
  r: number;
  g: number;
  b: number;
}

async function waitReady(page: Page): Promise<void> {
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.get_scene_snapshot === "function" &&
      typeof (window as any).__editorTest__.get_sprite_image_diagnostics ===
        "function" &&
      typeof (window as any).__editorTest__.load_project === "function" &&
      typeof (window as any).__editorTest__.load_scene === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
}

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await waitReady(page);
}

async function snapshot(page: Page): Promise<any> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_scene_snapshot();
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  });
}

function entityOf(snap: any, id: string): any {
  return (snap?.entities ?? []).find((e: any) => e.id === id);
}

function spriteValues(snap: any, id: string): any {
  return (entityOf(snap, id)?.components ?? []).find(
    (c: any) => c.type_id === "editor.Sprite2D",
  )?.values;
}

function transformValues(snap: any, id: string): any {
  return (entityOf(snap, id)?.components ?? []).find(
    (c: any) => c.type_id === "editor.Transform2D",
  )?.values;
}

async function diagnostics(page: Page): Promise<any[]> {
  return page.evaluate(async () => {
    const raw = await (
      window as any
    ).__editorTest__.get_sprite_image_diagnostics();
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  });
}

async function shot(page: Page, name: string): Promise<void> {
  fs.mkdirSync(SHOTS, { recursive: true });
  await page.screenshot({ path: path.join(SHOTS, `${name}.png`) });
}

async function createEntityViaGui(page: Page): Promise<string> {
  const before = new Set(
    ((await snapshot(page))?.entities ?? []).map((e: any) => e.id),
  );
  await page
    .locator(
      '[data-testid="add-entity-btn"], [data-testid="add-entity-btn-empty"]',
    )
    .first()
    .click();
  let newId = "";
  await expect
    .poll(
      async () => {
        const snap = await snapshot(page);
        const fresh = (snap?.entities ?? []).filter(
          (e: any) => !before.has(e.id),
        );
        newId = fresh[0]?.id ?? "";
        return newId;
      },
      { timeout: 30_000, message: "GUI add-entity creates an entity" },
    )
    .not.toBe("");
  return newId;
}

async function selectEntity(page: Page, id: string): Promise<void> {
  await page.locator(`[data-testid="hierarchy-entity-${id}"]`).click();
  await expect(page.locator('[data-testid="field-translation-x"]')).toBeVisible(
    {
      timeout: 15_000,
    },
  );
}

async function typeFieldEnter(
  page: Page,
  testid: string,
  value: string,
): Promise<void> {
  const input = page.locator(`[data-testid="${testid}"]`).first();
  await input.click();
  await page.keyboard.press("Control+a");
  await page.keyboard.type(value);
  await page.keyboard.press("Enter");
}

async function setTransformField(
  page: Page,
  id: string,
  field: "translation" | "scale",
  axis: "x" | "y",
  value: number,
): Promise<void> {
  await typeFieldEnter(page, `field-${field}-${axis}`, String(value));
  await expect
    .poll(
      async () => transformValues(await snapshot(page), id)?.[field]?.[axis],
      {
        timeout: 15_000,
        message: `${field}.${axis} committed via Inspector`,
      },
    )
    .toBe(value);
}

/** Sample world points (origin = canvas center, +y up, 1 unit ≈ 1 CSS px). */
async function probeCanvas(
  page: Page,
  points: Record<string, { x: number; y: number }>,
): Promise<Record<string, Rgb | null>> {
  const canvas = page.locator("canvas").first();
  const box = await canvas.boundingBox();
  expect(box, "bevy canvas has a bounding box").toBeTruthy();
  const shotBuf = await canvas.screenshot();
  return page.evaluate(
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
      const pxAt = (sx: number, sy: number) => {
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
        samples[name] = pxAt(boxWidth / 2 + p.x, boxHeight / 2 - p.y);
      }
      return samples;
    },
    {
      b64: shotBuf.toString("base64"),
      boxWidth: box!.width,
      boxHeight: box!.height,
      pts: points,
    },
  );
}

async function waitProbe(
  page: Page,
  points: Record<string, { x: number; y: number }>,
  predicate: (s: Record<string, Rgb | null>) => boolean,
  label: string,
  timeoutMs = 45_000,
): Promise<Record<string, Rgb | null>> {
  let last: Record<string, Rgb | null> = {};
  try {
    await expect
      .poll(
        async () => {
          last = await probeCanvas(page, points);
          return predicate(last);
        },
        { timeout: timeoutMs, intervals: [400], message: label },
      )
      .toBe(true);
  } catch (e) {
    log556(`probe-timeout-${label}`, { samples: last });
    throw e;
  }
  return last;
}

const isHeadGreen = (c: Rgb | null) =>
  !!c && c.g > 170 && c.r >= 50 && c.r <= 180 && c.b >= 90 && c.b <= 215;
const isBelly = (c: Rgb | null) =>
  !!c && c.r > 170 && c.g > 190 && c.b > 80 && c.b < 200;
const isClear = (c: Rgb | null) => !!c && c.r < 90 && c.g < 90 && c.b < 115;
// 4201 tierra probe texel is (227,119,69); the preview sampler blends
// edges, so accept the orange family (still far from the 4202 dark
// variant (33,29,55)).
const isTierraOrange = (c: Rgb | null) =>
  !!c && c.r > 150 && c.r > c.g + 40 && c.g > 60 && c.b < 130;
const isTierraDark = (c: Rgb | null) =>
  !!c && c.r < 95 && c.g < 95 && c.b < 130 && !isTierraOrange(c);

// Lumi: clip poster (cell 0) at scale 4 → 128×128 px around (-170, 60).
// Sheet: whole atlas at scale 2 → 512×64 px around (60, -140).
const POINTS = {
  head: { x: -172, y: 102 },
  belly: { x: -170, y: 42 },
  corner: { x: -228, y: 118 },
  outside: { x: -90, y: 60 },
  tierra: { x: 169, y: -139 },
  sheetHead: { x: -165, y: -119 },
};

const lumiVisible = (s: Record<string, Rgb | null>) =>
  isHeadGreen(s.head) && isBelly(s.belly) && isClear(s.corner);
const lumiFramed = (s: Record<string, Rgb | null>) =>
  lumiVisible(s) && !isHeadGreen(s.outside) && !isBelly(s.outside);

async function fillAndVerify(
  page: Page,
  testId: string,
  value: string,
): Promise<void> {
  const loc = page.locator(`[data-testid="${testId}"]`);
  await loc.fill(value);
  await expect(loc).toHaveValue(value);
}

test.describe("TASK-556 LUMI import via GUI public surface", () => {
  test("import, frame protagonist, edit/Play/reopen, cancel and replace keep references", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    const regen = regenerateAll();
    const lumi4201 = path.join(ARTE, "lumi.png");
    const lumi4202 = path.join(regen.dir4202, "lumi.png");
    log556("fixtures", {
      lumi4201: sha256(fs.readFileSync(lumi4201)),
      lumi4202: sha256(fs.readFileSync(lumi4202)),
    });

    await boot(page);

    // 1) Create Lumi through the real Hierarchy button; position and
    //    scale through Inspector Vec2 fields (Enter commits).
    const lumiId = await createEntityViaGui(page);
    await selectEntity(page, lumiId);
    await setTransformField(page, lumiId, "translation", "x", -170);
    await setTransformField(page, lumiId, "translation", "y", 60);
    await setTransformField(page, lumiId, "scale", "x", 4);
    await setTransformField(page, lumiId, "scale", "y", 4);

    // 2) Import lumi.png through the Sprite2D "Import image…" file
    //    control (real GUI control; no OPFS/bridge seeding).
    const spriteCard = page.locator(
      '[data-testid="component-editor.Sprite2D"]',
    );
    await spriteCard
      .locator('[data-testid="sprite-asset-import-input"]')
      .setInputFiles(lumi4201);
    await expect(
      spriteCard.locator('[data-testid="sprite-asset-import-status"]'),
    ).toContainText(ASSET_NAME, { timeout: 30_000 });
    await expect
      .poll(async () => spriteValues(await snapshot(page), lumiId)?.asset, {
        timeout: 15_000,
        message: "GUI import commits Sprite2D.asset",
      })
      .toBe(ASSET_NAME);
    await expect
      .poll(
        async () =>
          !(await diagnostics(page)).some((d: any) => d.asset === ASSET_NAME),
        {
          timeout: 30_000,
          message: "imported asset resolves without diagnostic",
        },
      )
      .toBe(true);
    log556("after-import", { lumiId, asset: ASSET_NAME });

    // 3) Frame the protagonist: regular-grid clip over the atlas,
    //    created in the Inspector Animation section (32px cells,
    //    8 columns, frames reposo/paso/salto). Huge frame duration
    //    keeps the poster on frame 0 for the whole probe session.
    await page.waitForSelector('[data-testid="animation-clip-section"]', {
      timeout: 30_000,
    });
    const clipStatus = page.locator('[data-testid="clip-status"]');
    let clipBound = false;
    for (let attempt = 0; attempt < 3 && !clipBound; attempt++) {
      await fillAndVerify(page, "clip-name-input", "reposo");
      await fillAndVerify(page, "clip-tile-w-input", "32");
      await fillAndVerify(page, "clip-tile-h-input", "32");
      await fillAndVerify(page, "clip-columns-input", "8");
      await fillAndVerify(page, "clip-spacing-input", "0");
      await fillAndVerify(page, "clip-frame-count-input", "3");
      await fillAndVerify(page, "clip-duration-input", "3600000");
      const loop = page.locator('[data-testid="clip-loop-input"]');
      if (await loop.isChecked()) await loop.uncheck();
      await expect(loop).not.toBeChecked();
      await page.locator('[data-testid="clip-create-btn"]').click();
      try {
        await expect(clipStatus).toContainText(
          'Clip "reposo" created and bound',
          {
            timeout: 15_000,
          },
        );
        clipBound = true;
      } catch {
        log556("clip-create-retry", { attempt });
      }
    }
    expect(clipBound, "clip created via Inspector within retries").toBe(true);
    await expect
      .poll(
        async () => {
          const snap = await snapshot(page);
          const clip = (snap?.animation_clips ?? []).find(
            (c: any) => c.name === "reposo",
          );
          return {
            bound: spriteValues(snap, lumiId)?.clip,
            atlas: clip?.atlas,
            frames: clip?.frames,
          };
        },
        { timeout: 15_000, message: "clip bound with atlas frames" },
      )
      .toMatchObject({
        bound: "reposo",
        atlas: ASSET_NAME,
        frames: [
          { x: 0, y: 0, w: 32, h: 32 },
          { x: 32, y: 0, w: 32, h: 32 },
          { x: 64, y: 0, w: 32, h: 32 },
        ],
      });

    // 4) Second entity shows the whole sheet (no clip), picking the
    //    already-imported asset from the sprite picker (GUI select).
    const sheetId = await createEntityViaGui(page);
    await selectEntity(page, sheetId);
    await setTransformField(page, sheetId, "translation", "x", 60);
    await setTransformField(page, sheetId, "translation", "y", -140);
    await setTransformField(page, sheetId, "scale", "x", 2);
    await setTransformField(page, sheetId, "scale", "y", 2);
    await page
      .locator(
        '[data-testid="component-editor.Sprite2D"] [data-testid="sprite-asset-picker"]',
      )
      .selectOption(ASSET_NAME);
    await expect
      .poll(async () => spriteValues(await snapshot(page), sheetId)?.asset, {
        timeout: 15_000,
        message: "picker selection commits Sprite2D.asset",
      })
      .toBe(ASSET_NAME);
    log556("sheet-entity", { sheetId });

    // 5) Edit mode: protagonist framed (alpha corner = clear color,
    //    no sheet leakage outside the poster), tierra orange (4201).
    const editSamples = await waitProbe(
      page,
      POINTS,
      (s) =>
        lumiFramed(s) && isTierraOrange(s.tierra) && isHeadGreen(s.sheetHead),
      "edit-lumi-4201",
    );
    log556("edit", { samples: editSamples });
    await shot(page, "01-edit-4201");

    // 6) Play mode via the real Play button; same rendering.
    await page.locator('[data-testid="play-btn"]').click();
    const playSamples = await waitProbe(
      page,
      POINTS,
      (s) => lumiFramed(s) && isTierraOrange(s.tierra),
      "play-lumi-4201",
    );
    log556("play", { samples: playSamples });
    await shot(page, "02-play-4201");
    await page.locator('[data-testid="stop-btn"]').click();
    await expect(page.locator('[data-testid="play-btn"]')).toBeVisible({
      timeout: 15_000,
    });

    // 7a) Cancellation: an uncommitted asset-name edit reverts on
    //     Escape; nothing is committed and no bogus diagnostic lands.
    await selectEntity(page, lumiId);
    const nameInput = page.locator(
      '[data-testid="component-editor.Sprite2D"] [data-testid="sprite-asset-text-input"]',
    );
    await nameInput.fill("bogus556.png");
    await nameInput.press("Escape");
    await expect(nameInput).toHaveValue(ASSET_NAME, { timeout: 10_000 });
    expect(spriteValues(await snapshot(page), lumiId)?.asset).toBe(ASSET_NAME);
    await page.waitForTimeout(1500);
    expect(
      (await diagnostics(page)).some((d: any) => d.asset === "bogus556.png"),
      "Escape-cancelled edit never reaches the document/diagnostics",
    ).toBe(false);
    log556("cancel-escape", { asset: ASSET_NAME });

    // 7b) Cancellation by rejection: a corrupt PNG named lumi.png is
    //     refused before storing; the valid asset and rendering stay.
    await page
      .locator(
        '[data-testid="component-editor.Sprite2D"] [data-testid="sprite-asset-import-input"]',
      )
      .setInputFiles({
        name: ASSET_NAME,
        mimeType: "image/png",
        buffer: Buffer.from("TASK556-NOT-A-PNG"),
      });
    await expect(
      page.locator(
        '[data-testid="component-editor.Sprite2D"] [data-testid="sprite-asset-import-error"]',
      ),
    ).toContainText("Invalid image", { timeout: 15_000 });
    const afterCorrupt = await waitProbe(
      page,
      POINTS,
      (s) => lumiVisible(s) && isTierraOrange(s.tierra),
      "after-corrupt-import-still-4201",
    );
    log556("cancel-corrupt", { samples: afterCorrupt });
    expect(spriteValues(await snapshot(page), lumiId)?.asset).toBe(ASSET_NAME);
    expect(
      (await diagnostics(page)).some((d: any) => d.asset === ASSET_NAME),
      "valid asset survived the rejected import",
    ).toBe(false);

    // 8) Replacement: re-import the 4202 regeneration under the same
    //    name through the same GUI control. References survive; only
    //    tierra pixels change; protagonist and other cells unchanged.
    await page
      .locator(
        '[data-testid="component-editor.Sprite2D"] [data-testid="sprite-asset-import-input"]',
      )
      .setInputFiles(lumi4202);
    await expect(
      spriteCard.locator('[data-testid="sprite-asset-import-status"]'),
    ).toContainText(ASSET_NAME, { timeout: 30_000 });
    const replaced = await waitProbe(
      page,
      POINTS,
      (s) =>
        lumiFramed(s) && isTierraDark(s.tierra) && isHeadGreen(s.sheetHead),
      "replaced-4202-tierra-only",
    );
    log556("replaced", { samples: replaced });
    await shot(page, "03-edit-4202-replaced");
    const snapAfterReplace = await snapshot(page);
    expect(spriteValues(snapAfterReplace, lumiId)?.asset).toBe(ASSET_NAME);
    expect(spriteValues(snapAfterReplace, lumiId)?.clip).toBe("reposo");
    expect(spriteValues(snapAfterReplace, sheetId)?.asset).toBe(ASSET_NAME);

    // 9) Save through the GUI (cancel the dialog first: no half
    //    state), then confirm; reload the page and reopen the scene.
    const preSave = await snapshot(page);
    const candidates = [
      ...new Set(
        [preSave?.scene_id, "t556-scene", preSave?.name].filter(Boolean),
      ),
    ] as string[];
    const saveModal = page.locator('[data-testid="save-scene-modal"]');
    const modalVisible = async () =>
      saveModal
        .waitFor({ state: "visible", timeout: 4000 })
        .then(() => true)
        .catch(() => false);
    await page.locator('[data-testid="save-btn"]').click();
    if (await modalVisible()) {
      await page
        .locator('[data-testid="save-scene-name-input"]')
        .fill("t556-scene");
      await page.locator('[data-testid="save-scene-cancel-btn"]').click();
      await expect(saveModal).toBeHidden({ timeout: 10_000 });
      await waitProbe(page, POINTS, (s) => lumiVisible(s), "after-save-cancel");
      log556("cancel-save-dialog", { modalCancelled: true });
      await page.locator('[data-testid="save-btn"]').click();
      if (await modalVisible()) {
        await page
          .locator('[data-testid="save-scene-name-input"]')
          .fill("t556-scene");
        await page.locator('[data-testid="save-scene-confirm-btn"]').click();
        await expect(saveModal).toBeHidden({ timeout: 15_000 });
      }
    } else {
      log556("cancel-save-dialog", { modalCancelled: false, directSave: true });
    }

    // Let the async persist settle before reloading (observed flake:
    // an immediate reload can race the save flush).
    await page.waitForTimeout(1500);
    await page.reload();
    await waitReady(page);
    await page.evaluate(async () => {
      await (window as any).__editorTest__.load_project();
    });
    let reopened = false;
    for (const candidate of candidates) {
      try {
        await page.evaluate(async (id: string) => {
          await (window as any).__editorTest__.load_scene(id);
        }, candidate);
      } catch {
        log556("load-scene-candidate-failed", { candidate });
      }
      try {
        await expect
          .poll(
            async () => {
              const snap = await snapshot(page);
              return spriteValues(snap, lumiId)?.asset;
            },
            { timeout: 15000, intervals: [400] },
          )
          .toBe(ASSET_NAME);
        reopened = true;
        break;
      } catch {
        // Try the next candidate id.
      }
    }
    log556("reopen", { candidates, reopened });
    expect(reopened, "scene reopens after reload with Lumi reference").toBe(
      true,
    );

    const reloadSamples = await waitProbe(
      page,
      POINTS,
      (s) =>
        lumiFramed(s) && isTierraDark(s.tierra) && isHeadGreen(s.sheetHead),
      "reopen-lumi-4202",
    );
    log556("reopen-probe", { samples: reloadSamples });
    await shot(page, "04-reopen-4202");
    const snapFinal = await snapshot(page);
    expect(spriteValues(snapFinal, lumiId)?.clip).toBe("reposo");
    expect(
      (await diagnostics(page)).some((d: any) => d.asset === ASSET_NAME),
      "no diagnostic for lumi.png after reopen",
    ).toBe(false);
    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
