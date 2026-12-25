import { test, expect, type Page } from "@playwright/test";
import { deflateSync } from "node:zlib";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { snapshot } from "./helpers/canonical-ui";

/**
 * task85-corrupt-png-import (TASK-85) — importing a corrupt/non-image
 * file through AssetNavigator > Import image must show a visible error
 * with the cause in the navigator itself and must not leave a phantom
 * usable asset behind. A valid PNG still imports end to end and stays
 * assignable from a Sprite2D asset field (TASK-65 regression).
 *
 * The WASM bridge (`import_asset_file`) only checks the declared MIME
 * string and stores bytes verbatim, returning ok:true for garbage
 * named `.png`; the frontend service now decode-validates image bytes
 * before registering anything.
 *
 * Config: playwright.task85.config.ts (port 5268).
 * PNG fixture builder mirrors task65-png-route.spec.ts.
 */

const WASM_LOAD_TIMEOUT = 120_000;
const CORRUPT_NAME = "t85-corrupt.png";
const VALID_NAME = "t85-valid.png";
const IMG_W = 200;
const IMG_H = 100;

const T0 = Date.now();
function log85(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(
    `TASK85[${((Date.now() - T0) / 1000).toFixed(1)}s:${name}] ` +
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

/** 200x100 RGBA PNG: left half red, right half blue. */
function makeValidPng(): Buffer {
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
      if (x < IMG_W / 2) {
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
      typeof (window as any).__editorTest__.get_scene_snapshot === "function",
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

test.describe("TASK-85 corrupt PNG import", () => {
  test("garbage bytes named .png show a visible error with cause and leave no phantom asset", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootToEditor(page);
    await openImportControls(page);

    await page
      .locator('[data-testid="import-image-input"]')
      .first()
      .setInputFiles({
        name: CORRUPT_NAME,
        mimeType: "image/png",
        buffer: Buffer.from("TASK85-GARBAGE-BYTES-NOT-A-PNG-#####"),
      });

    const error = page.locator('[data-testid="import-image-error"]').first();
    await expect(error).toBeVisible({ timeout: 15_000 });
    const errorText = (await error.textContent()) ?? "";
    log85("corrupt-error", { text: errorText });
    expect(errorText).toContain(CORRUPT_NAME);
    expect(errorText.toLowerCase()).toContain("decode");
    await expect(
      page.locator('[data-testid="import-image-status"]'),
    ).toHaveCount(0);

    // No phantom: not in the bridge listing, and not in the
    // navigator Files list when expanded.
    expect(await listAssetIds(page)).not.toContain(CORRUPT_NAME);
    await page
      .locator('[data-testid="asset-navigator-section-files"]')
      .first()
      .click();
    const items = page
      .locator('[data-testid="asset-navigator-items-files"]')
      .first();
    await expect(items).toBeVisible({ timeout: 15_000 });
    await expect(items).not.toContainText(CORRUPT_NAME);

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });

  test("valid PNG still imports and is assignable (TASK-65 regression)", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootToEditor(page);

    // Seed a hero entity whose Sprite2D.asset is empty (bridge-direct,
    // TASK-65/57 pattern); assignment below uses the real picker.
    await page.evaluate(
      (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      {
        version: "0.1",
        scene_id: "t85-scene",
        name: "t85-scene",
        entities: [
          {
            id: "t85-hero",
            name: "T85Hero",
            components: [
              { type_id: "editor.Name", values: { name: "T85Hero" } },
              {
                type_id: "editor.Transform2D",
                values: {
                  translation: { x: -170, y: 80 },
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
        ],
      },
    );
    await page.waitForTimeout(2500);

    await openImportControls(page);
    await page
      .locator('[data-testid="import-image-input"]')
      .first()
      .setInputFiles({
        name: VALID_NAME,
        mimeType: "image/png",
        buffer: makeValidPng(),
      });

    const status = page.locator('[data-testid="import-image-status"]').first();
    await expect(status).toBeVisible({ timeout: 15_000 });
    await expect(status).toContainText(VALID_NAME);
    await expect(
      page.locator('[data-testid="import-image-error"]'),
    ).toHaveCount(0);
    await expect
      .poll(async () => (await listAssetIds(page)).includes(VALID_NAME), {
        timeout: 15_000,
        message: "valid asset appears in list_asset_files",
      })
      .toBe(true);
    log85("valid-imported", { ids: await listAssetIds(page) });

    // Assignable: pick the imported id in the Sprite2D picker and
    // confirm it commits to the scene snapshot.
    const row = page.locator('[data-testid="hierarchy-entity-t85-hero"]');
    await expect(row).toBeVisible({ timeout: 30_000 });
    try {
      await row.click({ timeout: 30_000 });
    } catch {
      await row.click({ timeout: 30_000, force: true });
    }
    const picker = page.locator('[data-testid="sprite-asset-picker"]');
    await expect(picker).toBeVisible({ timeout: 30_000 });
    await picker.selectOption(VALID_NAME);
    await expect
      .poll(
        async () => {
          const snap = await snapshot(page);
          const ent = (snap.entities as any[]).find((e) => e.id === "t85-hero");
          const sprite = (ent?.components ?? []).find(
            (c: any) => c.type_id === "editor.Sprite2D",
          );
          return sprite?.values?.asset ?? "";
        },
        { timeout: 15_000, message: "picker commits Sprite2D.asset" },
      )
      .toBe(VALID_NAME);
    await expect(
      page.locator('[data-testid="sprite-asset-thumbnail"]'),
    ).toBeVisible({ timeout: 10_000 });

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
