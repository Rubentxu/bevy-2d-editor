/**
 * TASK-89 — honest UI: no dead StatusBar/Edit items, real AI proxy
 * field, real imported-image delete, 2026 tour without false routes.
 *
 * Demonstrated through the real UI:
 *  1. StatusBar: the Build segment opens the real Export Rust modal;
 *     Rebuild WASM / Open Build Output do not exist; the Scene segment
 *     no longer opens a menu whose items closed without doing anything.
 *  2. Edit menu: Cut/Copy/Paste/Duplicate/Find are gone (no backend);
 *     Undo/Redo/Delete remain.
 *  3. AI panel: the proxy URL field shows the stored default; a submit
 *     against the dead default fails; after applying the mock-proxy
 *     URL through the field, the next submit succeeds (the change took
 *     effect on the following request via ai-settings.setProxyUrl →
 *     getProxyUrl, with no test override installed).
 *  4. Asset Navigator: an imported PNG can be deleted with inline
 *     confirmation; it disappears from the Files list and from the
 *     `list_asset_files` registry.
 *  5. Welcome/Tour: cards and steps describe the 2026 routes
 *     (import-assign PNG, clip + marker, export with warnings) and no
 *     longer attribute the Project Asset Browser to the left dock.
 */
import { Buffer } from "node:buffer";
import { deflateSync } from "node:zlib";
import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 180_000;
const DELETE_NAME = "t89-delete.png";

function pngChunk(type: string, data: Buffer): Buffer {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length, 0);
  const body = Buffer.concat([Buffer.from(type, "ascii"), data]);
  const crcTable = new Int32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    crcTable[n] = c;
  }
  let crc = 0xffffffff;
  for (const byte of body) crc = crcTable[(crc ^ byte) & 0xff] ^ (crc >>> 8);
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE((crc ^ 0xffffffff) >>> 0, 0);
  return Buffer.concat([len, body, crcBuf]);
}

function onePxPng(): Buffer {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(1, 0);
  ihdr.writeUInt32BE(1, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  const raw = Buffer.from([0, 255, 0, 0, 255]);
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    pngChunk("IHDR", ihdr),
    pngChunk("IDAT", deflateSync(raw)),
    pngChunk("IEND", Buffer.alloc(0)),
  ]);
}

/**
 * Ensure-open poll scoped by the menu aria-label: the trigger is a
 * toggle and hovering it schedules an open after 200ms, so a blind
 * click can toggle the menu closed on slow runners.
 */
async function openMenuDropdown(page: Page, label: string) {
  const trigger = page.locator(
    `[data-testid="menu-${label.toLowerCase()}"] .menu-trigger`,
  );
  const dropdown = page.locator(
    `[data-testid="menu-dropdown"][aria-label="${label} menu"]`,
  );
  await expect(trigger).toBeVisible({ timeout: 30_000 });
  await expect
    .poll(
      async () => {
        if (await dropdown.isVisible()) return true;
        await expect(trigger).toBeVisible();
        await trigger.click({ timeout: 5_000 }).catch(() => undefined);
        return dropdown.isVisible();
      },
      { timeout: 30_000 },
    )
    .toBe(true);
  return dropdown;
}

async function bootToEditor(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
}

test.describe("TASK-89 honest UI", { tag: ["@domain"] }, () => {
  test("StatusBar: Build opens Export Rust; dead items and scene menu are gone", async ({
    page,
  }) => {
    await bootToEditor(page);

    const build = page.locator('[data-testid="status-segment-build"]');
    await expect(build).toBeVisible();
    await expect(build).toContainText("Export Rust");

    // Removed dead actions must not exist anywhere in the bar.
    await expect(
      page.locator('[data-testid="status-build-rebuild"]'),
    ).toHaveCount(0);
    await expect(
      page.locator('[data-testid="status-build-open-output"]'),
    ).toHaveCount(0);
    await expect(
      page.locator('[data-testid="status-build-dropdown"]'),
    ).toHaveCount(0);

    // Scene segment is informational now: clicking opens no dead menu.
    await page.locator('[data-testid="status-segment-scene"]').click();
    await expect(
      page.locator('[data-testid="status-scene-dropdown"]'),
    ).toHaveCount(0);

    // The Build segment click reaches the real Export Rust modal.
    await build.click();
    await expect(page.locator('[data-testid="export-rs-modal"]')).toBeVisible({
      timeout: 30_000,
    });
    await page.locator('[data-testid="export-rs-close-btn"]').click();
    await expect(page.locator('[data-testid="export-rs-modal"]')).toBeHidden({
      timeout: 30_000,
    });
  });

  test("Edit menu: backend-less items are gone, real commands remain", async ({
    page,
  }) => {
    await bootToEditor(page);
    await openMenuDropdown(page, "Edit");

    for (const name of ["Cut", "Copy", "Paste", "Duplicate", "Find"]) {
      await expect(page.getByRole("menuitem", { name })).toHaveCount(0);
    }
    await expect(page.getByRole("menuitem", { name: /Undo/ })).toBeVisible();
    await expect(page.getByRole("menuitem", { name: /Redo/ })).toBeVisible();
    await expect(page.getByRole("menuitem", { name: "Delete" })).toBeVisible();
    await page.keyboard.press("Escape");
  });

  test("AI panel: proxy URL field applies to the next request", async ({
    page,
  }) => {
    await bootToEditor(page);
    // The OPFS setting must be the only source: no test override.
    await page.evaluate(() => {
      delete (window as unknown as { __aiProxyUrlOverride?: unknown })
        .__aiProxyUrlOverride;
    });
    // Open the panel through the real Tools menu route.
    const toolsMenu = await openMenuDropdown(page, "Tools");
    const aiItem = toolsMenu.getByRole("menuitem", { name: "AI Assistant" });
    await expect(aiItem).toBeVisible();
    await aiItem.click();
    await expect(page.locator(".ai-assistant-panel")).toBeVisible({
      timeout: 30_000,
    });

    const proxyInput = page.locator('[data-testid="ai-proxy-url-input"]');
    await expect(proxyInput).toBeVisible({ timeout: 30_000 });
    await expect(proxyInput).toHaveValue("http://localhost:11435");

    const prompt = page.locator(".ai-prompt-input");
    await prompt.fill("create sprite");

    // Default proxy port has no server in this cohort: the request
    // fails visibly instead of silently succeeding.
    await page.locator(".ai-submit-btn").click();
    await expect(page.locator(".ai-error")).toBeVisible({
      timeout: 60_000,
    });

    // Correct the proxy through the GUI field and apply.
    await proxyInput.fill("http://localhost:11436");
    await page.locator('[data-testid="ai-proxy-url-apply"]').click();
    await expect(
      page.locator('[data-testid="ai-proxy-url-status"]'),
    ).toBeVisible({ timeout: 30_000 });

    // The very next request uses the new URL and returns a proposal
    // from the mock proxy.
    await page.locator(".ai-submit-btn").click();
    await expect(page.locator(".ai-proposals-stack")).toBeVisible({
      timeout: 60_000,
    });
    await expect(page.locator(".proposal-card").first()).toBeVisible();

    // The setting persists (OPFS) across a reload of the panel.
    await page.reload();
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    const toolsMenuAfterReload = await openMenuDropdown(page, "Tools");
    const aiItemAfterReload = toolsMenuAfterReload.getByRole("menuitem", {
      name: "AI Assistant",
    });
    await expect(aiItemAfterReload).toBeVisible();
    await aiItemAfterReload.click();
    await expect(
      page.locator('[data-testid="ai-proxy-url-input"]'),
    ).toHaveValue("http://localhost:11436", { timeout: 30_000 });
  });

  test("imported image rows have a real delete with confirmation", async ({
    page,
  }) => {
    await bootToEditor(page);

    await page
      .locator('[data-testid="import-image-input"]')
      .first()
      .setInputFiles({
        name: DELETE_NAME,
        mimeType: "image/png",
        buffer: onePxPng(),
      });
    await expect(
      page.locator('[data-testid="import-image-status"]').first(),
    ).toContainText(DELETE_NAME, { timeout: 30_000 });

    // Expand the Files section and open the row's delete confirm.
    await page
      .locator('[data-testid="asset-navigator-section-files"]')
      .first()
      .click();
    const row = page.locator(`[data-testid="asset-file-row-${DELETE_NAME}"]`);
    await expect(row).toBeVisible({ timeout: 30_000 });
    await page
      .locator(`[data-testid="asset-file-delete-${DELETE_NAME}"]`)
      .click();
    await expect(
      page.locator(`[data-testid="asset-file-delete-confirm-${DELETE_NAME}"]`),
    ).toBeVisible({ timeout: 30_000 });

    // Cancel keeps the asset; confirm removes it for real.
    await page
      .locator(`[data-testid="asset-file-delete-cancel-${DELETE_NAME}"]`)
      .click();
    await expect(row).toBeVisible();
    await page
      .locator(`[data-testid="asset-file-delete-${DELETE_NAME}"]`)
      .click();
    await page
      .locator(`[data-testid="asset-file-delete-confirm-${DELETE_NAME}"]`)
      .click();
    await expect(
      page.locator('[data-testid="asset-file-delete-status"]'),
    ).toContainText(DELETE_NAME, { timeout: 30_000 });
    await expect(row).toHaveCount(0);

    // Registry check: list_asset_files no longer contains the image.
    const stillThere = await page.evaluate(async (name) => {
      const raw = await (
        window as unknown as {
          list_asset_files: () => Promise<string>;
        }
      ).list_asset_files();
      const parsed = JSON.parse(raw) as {
        ok: boolean;
        value?: { name: string }[];
      };
      return (parsed.value ?? []).some((f) => f.name === name);
    }, DELETE_NAME);
    expect(stillThere).toBe(false);
  });

  test("Welcome and tour describe the 2026 routes without false paths", async ({
    page,
  }) => {
    await page.goto("/");
    const overlay = page.locator('[data-testid="welcome-overlay"]');
    await expect(overlay).toBeVisible({ timeout: WASM_LOAD_TIMEOUT });

    await expect(
      page.locator('[data-testid="welcome-card-inspect-assets"]'),
    ).toContainText("Import & Assign PNG");
    await expect(
      page.locator('[data-testid="welcome-card-compose-logic"]'),
    ).toContainText("Clip + Marker");
    await expect(
      page.locator('[data-testid="welcome-card-wire-components"]'),
    ).toContainText("Export Rust");
    // The false attribution is gone from the overlay text.
    await expect(overlay).not.toContainText(
      "Project Asset Browser (left dock)",
    );

    await page.locator('[data-testid="welcome-tour-btn"]').click();
    const counter = page.locator('[data-testid="tour-step-counter"]');
    const caption = page.locator('[data-testid="tour-step-caption"]');
    await expect(counter).toContainText("Step 1 of 5: Import & Assign PNG");
    await expect(caption).toContainText("Sprite2D");

    await page.locator('[data-testid="tour-next-btn"]').click();
    await expect(counter).toContainText("Step 2 of 5: Build Levels");
    await page.locator('[data-testid="tour-next-btn"]').click();
    await expect(counter).toContainText("Step 3 of 5: Animate: Clip + Marker");
    await expect(caption).toContainText("timed markers");

    await page.locator('[data-testid="tour-next-btn"]').click();
    await expect(counter).toContainText(
      "Step 4 of 5: Export Rust with Warnings",
    );
    await expect(caption).toContainText("warnings");

    await page.locator('[data-testid="tour-next-btn"]').click();
    await expect(counter).toContainText("Step 5 of 5: Play & Test");
    await page.locator('[data-testid="tour-finish-btn"]').click();
    await expect(page.locator('[data-testid="tour-stepper"]')).toBeHidden({
      timeout: 30_000,
    });
  });
});
