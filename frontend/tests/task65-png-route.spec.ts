import { test, expect, type Page } from "@playwright/test";
import { deflateSync } from "node:zlib";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import {
  saveSceneViaUi,
  loadProjectViaUi,
  snapshot,
} from "./helpers/canonical-ui";

/**
 * task65-png-route (TASK-65) — complete PNG route through the real GUI:
 * import image -> assign with the selector -> see it in canvas ->
 * save + reload -> external source still opens its own dialog, and a
 * missing asset id shows a visible warning in the sprite card.
 *
 * Seeded scene (bridge-direct, TASK-57/63 pattern; authoring itself is
 * driven through real controls afterwards):
 *   - Entity `t65-hero` at (-170, 80) with Sprite2D.asset = "".
 *   - Entity `t65-ghost` at (0, -150) with Sprite2D.asset = t65-ghost.png
 *     (never imported) -> magenta fallback + card warning.
 *
 * PNG fixture: 200x100 RGBA, left half red, right half blue,
 * bottom-left quadrant transparent (same builder as task57).
 * Imported with `setInputFiles` on the product inputs - first the
 * AssetNavigator "Import image" input, later the ProjectAssetBrowser
 * "Import asset" input (whose .png branch must import for real while
 * .aseprite / .ldtk keep opening ImportDialog untouched).
 *
 * Canvas evidence: element screenshot of the Bevy canvas decoded
 * in-page (ImageBitmap -> getImageData), world points as in task57.
 *
 * Config: playwright.task65.config.ts (port 5226).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const HERO_NAME = "t65-hero.png";
const SECOND_NAME = "t65-second.png";
const GHOST_NAME = "t65-ghost.png";
const IMG_W = 200;
const IMG_H = 100;
const HERO_POS = { x: -170, y: 80 };
const GHOST_POS = { x: 0, y: -150 };

const T0 = Date.now();
function log65(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(
    `TASK65[${((Date.now() - T0) / 1000).toFixed(1)}s:${name}] ` +
      JSON.stringify(data),
  );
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

/** 200x100 RGBA PNG: top-left red, top-right blue, bottom-right blue,
 *  bottom-left fully transparent. */
function makeHeroPng(): Buffer {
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
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    pngChunk("IHDR", ihdr),
    pngChunk("IDAT", deflateSync(raw)),
    pngChunk("IEND", Buffer.alloc(0)),
  ]);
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
      typeof (window as any).__editorTest__.list_asset_files === "function" &&
      typeof (window as any).__editorTest__.get_sprite_image_diagnostics === "function" &&
      typeof (window as any).__editorTest__.get_scene_snapshot === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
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
 *  center, +y up, 1 unit ~ 1 CSS px), exactly as task57. */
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
  heroRed: { x: HERO_POS.x - 50, y: HERO_POS.y + 25 },
  heroBlue: { x: HERO_POS.x + 50, y: HERO_POS.y + 25 },
  heroTransparent: { x: HERO_POS.x - 50, y: HERO_POS.y - 25 },
  ghostFallback: { x: GHOST_POS.x, y: GHOST_POS.y },
};

/** The full hero-visible predicate assertHeroVisible checks, for polling. */
function heroMatches(probe: CanvasProbe): boolean {
  return (
    isRed(probe.samples.heroRed) &&
    isBlue(probe.samples.heroBlue) &&
    isDark(probe.samples.heroTransparent) &&
    probe.counts.red > 3000 &&
    probe.counts.blue > 3000
  );
}

/**
 * Poll the canvas probe until `predicate` holds. Asset assignment and
 * scene reloads settle asynchronously in the engine, so a single
 * screenshot races the presented frame; the asserted pixel criteria
 * are unchanged, just observed until they really appear.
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
    log65(`probe-timeout-${label}`, {
      samples: last?.samples,
      counts: last?.counts,
    });
    throw e;
  }
  return last!;
}

/** TASK-42 pattern: assert the element with this test id really holds focus. */
async function expectActive(page: Page, testId: string): Promise<void> {
  await expect
    .poll(() =>
      page.evaluate(
        () => document.activeElement?.getAttribute("data-testid") ?? null,
      ),
    )
    .toBe(testId);
}

function assertHeroVisible(probe: CanvasProbe, phase: string): void {
  log65(phase, { samples: probe.samples, counts: probe.counts });
  expect(isRed(probe.samples.heroRed), `${phase}: red half`).toBe(true);
  expect(isBlue(probe.samples.heroBlue), `${phase}: blue half`).toBe(true);
  expect(
    isDark(probe.samples.heroTransparent),
    `${phase}: transparent quadrant shows clear color`,
  ).toBe(true);
  expect(probe.counts.red, `${phase}: red pixel count`).toBeGreaterThan(3000);
  expect(probe.counts.blue, `${phase}: blue pixel count`).toBeGreaterThan(3000);
}

async function listAssetIds(page: Page): Promise<string[]> {
  return page.evaluate(async () => {
    const raw = await (window as any).__editorTest__.list_asset_files();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    const value = parsed?.value ?? parsed;
    return (Array.isArray(value) ? value : []).map((f: any) => f.id as string);
  });
}

async function spriteAssetOf(page: Page, entityId: string): Promise<string> {
  const snap = await snapshot(page);
  const ent = (snap.entities as any[]).find((e) => e.id === entityId);
  const sprite = (ent?.components ?? []).find(
    (c: any) => c.type_id === "editor.Sprite2D",
  );
  return sprite?.values?.asset ?? "";
}

async function selectEntityRow(page: Page, entityId: string): Promise<void> {
  const row = page.locator(`[data-testid="hierarchy-entity-${entityId}"]`);
  await expect(row).toBeVisible({ timeout: 30_000 });
  try {
    await row.click({ timeout: 30_000 });
  } catch {
    log65("hierarchy-force-click", { entityId });
    await row.click({ timeout: 30_000, force: true });
  }
}

test.describe("TASK-65 PNG route (import -> assign -> canvas -> save/reload)", () => {
  test("import via UI, assign with selector, pixels + persistence, external flow intact, missing-id warning", async ({
    page,
  }) => {
    test.setTimeout(300_000);

    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootToEditor(page);

    // 0) Seed the scene (bridge): hero without image + ghost with a
    //    never-imported asset. All authoring below goes through the
    //    real GUI controls.
    await page.evaluate(
      (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      {
        version: "0.1",
        scene_id: "t65-scene",
        name: "t65-scene",
        entities: [
          {
            id: "t65-hero",
            name: "T65Hero",
            components: [
              { type_id: "editor.Name", values: { name: "T65Hero" } },
              {
                type_id: "editor.Transform2D",
                values: {
                  translation: { x: HERO_POS.x, y: HERO_POS.y },
                  rotation: 0,
                  scale: { x: 1, y: 1 },
                },
              },
              {
                type_id: "editor.Sprite2D",
                values: {
                  asset: "",
                  color: { r: 1, g: 1, b: 1, a: 1 },
                  anchor: "Center",
                },
              },
            ],
          },
          {
            id: "t65-ghost",
            name: "T65Ghost",
            components: [
              { type_id: "editor.Name", values: { name: "T65Ghost" } },
              {
                type_id: "editor.Transform2D",
                values: {
                  translation: { x: GHOST_POS.x, y: GHOST_POS.y },
                  rotation: 0,
                  scale: { x: 1, y: 1 },
                },
              },
              {
                type_id: "editor.Sprite2D",
                values: {
                  asset: GHOST_NAME,
                  color: { r: 1, g: 1, b: 1, a: 1 },
                  anchor: "Center",
                },
              },
            ],
          },
        ],
      },
    );
    // 1) Import the PNG through the real AssetNavigator entry point.
    // Wait until the seeded scene's UI settled enough to show either
    // the import button itself or the strip button that opens its dock.
    const importBtn = page.locator('[data-testid="import-image-btn"]').first();
    const strip = page.getByRole("button", { name: "Open Assets dock" });
    await expect
      .poll(
        async () =>
          (await importBtn.isVisible().catch(() => false)) ||
          (await strip.isVisible().catch(() => false)),
        {
          timeout: 15_000,
          intervals: [300],
          message: "assets dock affordance rendered",
        },
      )
      .toBe(true);
    if (!(await importBtn.isVisible().catch(() => false))) {
      await strip.click();
    }
    await expect(importBtn).toBeVisible({ timeout: 15_000 });
    const beforeIds = await listAssetIds(page);
    log65("navigator-before-import", { ids: beforeIds });
    await page
      .locator('[data-testid="import-image-input"]')
      .first()
      .setInputFiles({
        name: HERO_NAME,
        mimeType: "image/png",
        buffer: makeHeroPng(),
      });
    const status = page.locator('[data-testid="import-image-status"]').first();
    await expect(status).toBeVisible({ timeout: 15_000 });
    await expect(status).toContainText(HERO_NAME);
    // The OPFS mirror behind list_asset_files can lag the import by
    // a beat; poll until the product listing reflects the new asset.
    await expect
      .poll(async () => (await listAssetIds(page)).includes(HERO_NAME), {
        timeout: 15_000,
        message: "imported asset appears in list_asset_files",
      })
      .toBe(true);
    log65("navigator-after-import", { ids: await listAssetIds(page) });
    await expect(
      page.locator('[data-testid="import-image-error"]'),
    ).toHaveCount(0);

    // 2) Assign with the selector (no memorized path): select the hero
    //    row, pick the imported id in sprite-asset-picker.
    await selectEntityRow(page, "t65-hero");
    const picker = page.locator('[data-testid="sprite-asset-picker"]');
    await expect(picker).toBeVisible({ timeout: 30_000 });
    await picker.selectOption(HERO_NAME);
    await expect
      .poll(async () => spriteAssetOf(page, "t65-hero"), {
        timeout: 15_000,
        message: "picker selection commits Sprite2D.asset",
      })
      .toBe(HERO_NAME);
    log65("assigned", { asset: await spriteAssetOf(page, "t65-hero") });
    // Free-text fallback mirrors the committed value.
    await expect(
      page.locator('[data-testid="sprite-asset-text-input"]'),
    ).toHaveValue(HERO_NAME);
    // No missing-asset warning for a resolved id. The visible
    // thumbnail is the positive signal that resolution completed, so
    // the absence assert after it is meaningful without a fixed wait.
    await expect(
      page.locator('[data-testid="sprite-asset-thumbnail"]'),
    ).toBeVisible({ timeout: 10_000 });
    await expect(
      page.locator('[data-testid="sprite-asset-diagnostic"]'),
    ).toHaveCount(0);

    // 3) Pixels: real image in canvas (red/blue/alpha), ghost magenta.
    const editProbe = await waitForProbe(
      page,
      HERO_POINTS,
      (p) => heroMatches(p) && isMagenta(p.samples.ghostFallback),
      "edit-hero-rendered",
    );
    assertHeroVisible(editProbe, "edit");
    expect(
      isMagenta(editProbe.samples.ghostFallback),
      "edit: ghost shows magenta fallback",
    ).toBe(true);

    // 4) Missing id: selecting the ghost shows the card warning.
    await selectEntityRow(page, "t65-ghost");
    const diagnostic = page.locator('[data-testid="sprite-asset-diagnostic"]');
    await expect(diagnostic).toBeVisible({ timeout: 30_000 });
    await expect(diagnostic).toContainText(GHOST_NAME);
    log65("ghost-warning", {
      text: (await diagnostic.textContent()) ?? "",
    });
    // The Rust diagnostic backs the line (bridge probe, task57 shape).
    const diags = await page.evaluate(async () => {
      const raw = await (window as any).__editorTest__.get_sprite_image_diagnostics();
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    });
    expect(
      diags.some((d: any) => d.asset === GHOST_NAME),
      "missing asset produces a bridge diagnostic",
    ).toBe(true);

    // 5) Save through the File menu, reload, Load Project: the
    //    reference and the rendered image survive.
    await selectEntityRow(page, "t65-hero");
    await saveSceneViaUi(page, "t65-scene");
    await page.reload();
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await loadProjectViaUi(page);
    await selectEntityRow(page, "t65-hero");
    const pickerAfter = page.locator('[data-testid="sprite-asset-picker"]');
    await expect(pickerAfter).toBeVisible({ timeout: 30_000 });
    await expect(pickerAfter).toHaveValue(HERO_NAME);
    expect(await spriteAssetOf(page, "t65-hero")).toBe(HERO_NAME);
    expect(await listAssetIds(page)).toContain(HERO_NAME);
    const reloadProbe = await waitForProbe(
      page,
      {
        heroRed: HERO_POINTS.heroRed,
        heroBlue: HERO_POINTS.heroBlue,
        heroTransparent: HERO_POINTS.heroTransparent,
      },
      (p) => heroMatches(p),
      "reload-hero-rendered",
    );
    assertHeroVisible(reloadProbe, "reload");

    // 6a) External source flow intact: .aseprite picked in the
    //     ProjectAssetBrowser still opens ImportDialog.
    await page.locator('button[aria-label="Open command palette"]').click();
    await page
      .locator('[data-testid="command-palette-input"]')
      .fill("Open Project Browser");
    await page
      .locator('[data-testid="command-palette-item-view.open-browser"]')
      .click();
    await expect(
      page.locator('[data-testid="project-asset-browser"]'),
    ).toBeVisible({ timeout: 15_000 });
    const assetInput = page.locator('[data-testid="asset-file-input"]');
    await assetInput.setInputFiles({
      name: "level.aseprite",
      mimeType: "application/octet-stream",
      buffer: Buffer.from("TASK65-ASEPRITE-FIXTURE"),
    });
    const dialog = page.locator('[data-testid="import-dialog"]');
    await expect(dialog).toBeVisible({ timeout: 15_000 });
    log65("external-dialog-open", { testid: "import-dialog" });
    // Pattern (d): real focus inside the modal dialog before typing —
    // the dialog focuses itself on open (tabIndex -1 root).
    await expectActive(page, "import-dialog");
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0, { timeout: 10_000 });

    // 6b) Same input, .png picked: imports for real (no external
    //     dialog), with the surface's visible success feedback.
    await assetInput.setInputFiles({
      name: SECOND_NAME,
      mimeType: "image/png",
      buffer: makeHeroPng(),
    });
    await expect(dialog).toHaveCount(0);
    const confirmDialog = page.locator('[data-testid="confirm-dialog"]');
    await expect(confirmDialog).toBeVisible({ timeout: 15_000 });
    await expect(confirmDialog).toContainText(SECOND_NAME);
    log65("png-second-import", {
      text: (await confirmDialog.textContent()) ?? "",
    });
    await page.locator('[data-testid="confirm-dialog-confirm-btn"]').click();
    await expect(confirmDialog).toHaveCount(0, { timeout: 10_000 });
    await expect
      .poll(async () => (await listAssetIds(page)).includes(SECOND_NAME), {
        timeout: 15_000,
        message: "second PNG appears in list_asset_files",
      })
      .toBe(true);

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
    log65("done", {});
  });
});
