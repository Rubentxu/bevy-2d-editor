import { test, expect, type Page } from "@playwright/test";
import { deflateSync } from "node:zlib";
import { mkdirSync } from "node:fs";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task155-batch-import (TASK-155) — the AssetNavigator "Import
 * image" picker accepts several PNGs in one action (`multiple`) and
 * imports them as one queue through the existing GUI import path
 * (`importAssetFile` → bridge `import_asset_file`, the TASK-65
 * route; no second importer). Each file gets visible per-file
 * feedback, progress is announced while the queue runs, and a
 * corrupt file in the middle of the batch does not abort the valid
 * files after it.
 *
 * AC #1: one action imports >= 3 files and all of them land in the
 * browser (AssetNavigator Files tree + bridge listing) with
 * per-file feedback. AC #2: this spec green.
 * Config: playwright.task155.config.ts (port 53155).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const EVIDENCE_DIR = "/tmp/ux-fix-155";
const IMG_W = 64;
const IMG_H = 64;

const T0 = Date.now();
function log155(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(
    `TASK155[${((Date.now() - T0) / 1000).toFixed(1)}s:${name}] ` +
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

/** Solid-colour RGBA PNG (fixture builder mirrors task85/task65). */
function makeValidPng(r: number, g: number, b: number): Buffer {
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
      raw[i] = r;
      raw[i + 1] = g;
      raw[i + 2] = b;
      raw[i + 3] = 255;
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
    () => typeof (window as any).__editorTest__.list_asset_files === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1500);
}

async function listAssetIds(page: Page): Promise<string[]> {
  return page.evaluate(async () => {
    const raw = await (window as any).__editorTest__.list_asset_files();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    const value = parsed?.value ?? parsed;
    return (Array.isArray(value) ? value : []).map((f: any) => f.id as string);
  });
}

async function openImportControls(page: Page): Promise<void> {
  const importBtn = page.locator('[data-testid="import-image-btn"]').first();
  if (!(await importBtn.isVisible().catch(() => false))) {
    const strip = page.getByRole("button", { name: "Open Assets dock" });
    if (await strip.isVisible().catch(() => false)) await strip.click();
  }
  await expect(importBtn).toBeVisible({ timeout: 15_000 });
}

async function expandFilesTree(page: Page): Promise<void> {
  await page
    .locator('[data-testid="asset-navigator-section-files"]')
    .first()
    .click();
  await expect(
    page.locator('[data-testid="asset-navigator-items-files"]').first(),
  ).toBeVisible({ timeout: 15_000 });
}

async function screenshot(page: Page, name: string): Promise<void> {
  mkdirSync(EVIDENCE_DIR, { recursive: true });
  await page.screenshot({
    path: `${EVIDENCE_DIR}/${name}`,
    fullPage: true,
  });
  log155("screenshot", { path: `${EVIDENCE_DIR}/${name}` });
}

const BATCH_NAMES = ["t155-alpha.png", "t155-beta.png", "t155-gamma.png"];

test.describe("TASK-155 batch import from the assets browser", () => {
  test("one action imports 3 PNGs and all land in the Files tree with per-file feedback", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootToEditor(page);
    await openImportControls(page);

    // One picker action, three files, through the native input.
    await page
      .locator('[data-testid="import-image-input"]')
      .first()
      .setInputFiles([
        {
          name: BATCH_NAMES[0],
          mimeType: "image/png",
          buffer: makeValidPng(255, 0, 0),
        },
        {
          name: BATCH_NAMES[1],
          mimeType: "image/png",
          buffer: makeValidPng(0, 200, 0),
        },
        {
          name: BATCH_NAMES[2],
          mimeType: "image/png",
          buffer: makeValidPng(0, 0, 255),
        },
      ]);

    // Per-file feedback: every picked file reports its own outcome.
    for (const name of BATCH_NAMES) {
      const row = page.locator(
        `[data-testid="import-image-batch-result-${name}"]`,
      );
      await expect(row).toBeVisible({ timeout: 30_000 });
      await expect(row).toContainText("Imported");
    }
    const results = page.locator(
      '[data-testid="import-image-batch-results"]',
    );
    await expect(results.locator("li")).toHaveCount(3);

    const status = page.locator('[data-testid="import-image-status"]').first();
    await expect(status).toBeVisible({ timeout: 30_000 });
    for (const name of BATCH_NAMES) {
      await expect(status).toContainText(name);
    }
    await expect(
      page.locator('[data-testid="import-image-error"]'),
    ).toHaveCount(0);
    await expect(
      page.locator('[data-testid="import-image-progress"]'),
    ).toHaveCount(0);

    // All three are real assets in the bridge listing.
    await expect
      .poll(
        async () => {
          const ids = await listAssetIds(page);
          return BATCH_NAMES.every((n) => ids.includes(n));
        },
        { timeout: 30_000, message: "all 3 batch assets listed" },
      )
      .toBe(true);
    log155("batch-listed", { ids: await listAssetIds(page) });

    // And all three are rows in the navigator Files tree.
    await expandFilesTree(page);
    for (const name of BATCH_NAMES) {
      await expect(
        page.locator(`[data-testid="asset-file-row-${name}"]`),
      ).toBeVisible({ timeout: 15_000 });
    }
    const badge = page
      .locator('[data-testid="asset-navigator-count-files"]')
      .first();
    await expect(badge).toContainText("3");

    await screenshot(page, "batch-import-3png.png");
    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });

  test("one corrupt file in the middle of a batch does not abort the valid ones", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    const GOOD_A = "t155-good-a.png";
    const BAD = "t155-bad.png";
    const GOOD_B = "t155-good-b.png";

    await bootToEditor(page);
    await openImportControls(page);

    await page
      .locator('[data-testid="import-image-input"]')
      .first()
      .setInputFiles([
        {
          name: GOOD_A,
          mimeType: "image/png",
          buffer: makeValidPng(255, 180, 0),
        },
        {
          name: BAD,
          mimeType: "image/png",
          buffer: Buffer.from("TASK155-GARBAGE-BYTES-NOT-A-PNG-#####"),
        },
        {
          name: GOOD_B,
          mimeType: "image/png",
          buffer: makeValidPng(120, 0, 200),
        },
      ]);

    // Per-file feedback: valid files imported, corrupt one failed
    // with its decode cause, and the file after it still imported.
    const rowA = page.locator(
      `[data-testid="import-image-batch-result-${GOOD_A}"]`,
    );
    await expect(rowA).toBeVisible({ timeout: 30_000 });
    await expect(rowA).toContainText("Imported");

    const rowBad = page.locator(
      `[data-testid="import-image-batch-result-${BAD}"]`,
    );
    await expect(rowBad).toBeVisible({ timeout: 30_000 });
    await expect(rowBad).toContainText("Failed");
    await expect(rowBad).toContainText("decode");

    const rowB = page.locator(
      `[data-testid="import-image-batch-result-${GOOD_B}"]`,
    );
    await expect(rowB).toBeVisible({ timeout: 30_000 });
    await expect(rowB).toContainText("Imported");

    // Summary: partial success announced in both channels.
    const status = page.locator('[data-testid="import-image-status"]').first();
    await expect(status).toBeVisible({ timeout: 30_000 });
    await expect(status).toContainText(GOOD_A);
    await expect(status).toContainText(GOOD_B);
    const error = page.locator('[data-testid="import-image-error"]').first();
    await expect(error).toBeVisible({ timeout: 30_000 });
    await expect(error).toContainText(BAD);

    // Bridge listing: the two valid files are in, the corrupt one
    // left no phantom asset.
    await expect
      .poll(
        async () => {
          const ids = await listAssetIds(page);
          return ids.includes(GOOD_A) && ids.includes(GOOD_B);
        },
        { timeout: 30_000, message: "valid batch files listed" },
      )
      .toBe(true);
    expect(await listAssetIds(page)).not.toContain(BAD);
    log155("mixed-batch-listed", { ids: await listAssetIds(page) });

    // Files tree mirrors the same truth.
    await expandFilesTree(page);
    await expect(
      page.locator(`[data-testid="asset-file-row-${GOOD_A}"]`),
    ).toBeVisible({ timeout: 15_000 });
    await expect(
      page.locator(`[data-testid="asset-file-row-${GOOD_B}"]`),
    ).toBeVisible({ timeout: 15_000 });
    await expect(
      page.locator('[data-testid="asset-navigator-items-files"]'),
    ).not.toContainText(BAD);

    await screenshot(page, "batch-import-mixed.png");
    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
