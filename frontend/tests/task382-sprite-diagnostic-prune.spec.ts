import { test, expect, type Page } from "@playwright/test";
import * as fs from "fs";
import * as os from "os";
import * as path from "path";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task382-sprite-diagnostic-prune (TASK-382) — a phantom
 * `sprite_image_not_found` must not outlive its asset reference:
 *
 *  1. A sprite referencing a missing asset records the diagnostic
 *     (bridge getter + Problems panel) — referenced-and-missing warns.
 *  2. Clearing the asset (TASK-379 color-only state) prunes the
 *     diagnostic from the bridge and from Problems, while the WASM
 *     validation keeps exactly the Info color-only advisory.
 *  3. Re-referencing the missing asset brings the diagnostic back;
 *     substituting the imported hero image prunes it again.
 *
 * Screenshots go to $TASK382_OUT (default <tmpdir>/ux-fix-382).
 * Config: playwright.task382.config.ts (port 53182).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const OUT = process.env.TASK382_OUT ?? path.join(os.tmpdir(), "ux-fix-382");
const GHOST = "t382-ghost.png";
const HERO = "t382-hero.png";
const PNG_1X1_B64 =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4////fwAJ+wP9KobjigAAAABJRU5ErkJggg==";

async function shot(page: Page, name: string): Promise<void> {
  fs.mkdirSync(OUT, { recursive: true });
  await page.screenshot({ path: path.join(OUT, `${name}.png`) });
}

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.load_scene_json === "function" &&
      typeof (window as any).__editorTest__.import_asset_file === "function" &&
      typeof (window as any).__editorTest__.get_sprite_image_diagnostics === "function" &&
      typeof (window as any).__editorTest__.get_validation_issues_wasm === "function" &&
      typeof (window as any).__editorTest__.get_scene_snapshot === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

interface SpriteDiag {
  asset: string;
  error: string;
}

async function imageDiagnostics(page: Page): Promise<SpriteDiag[]> {
  return page.evaluate(async () => {
    const raw = await (window as any).__editorTest__.get_sprite_image_diagnostics();
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  });
}

interface WasmIssue {
  severity: string;
  code: string;
  category: string;
  message: string;
}

/** Sprite2D export issues straight from the WASM validation poll. */
async function spriteExportIssues(page: Page): Promise<WasmIssue[]> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_validation_issues_wasm();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    return (parsed as any[]).filter(
      (i) => i.code === "editor.Sprite2D" && i.category === "export",
    );
  });
}

async function openProblems(page: Page) {
  await page.locator('[data-testid="bottom-dock-tab-problems"]').click();
  const panel = page.locator('[data-testid="bottom-tabpanel-problems"]');
  await expect(panel).toBeVisible({ timeout: 30_000 });
  return panel;
}

async function panelText(page: Page): Promise<string> {
  const text = await page
    .locator('[data-testid="bottom-tabpanel-problems"]')
    .textContent();
  return text ?? "";
}

async function selectEntity(page: Page): Promise<void> {
  const row = page.locator('[data-testid="hierarchy-entity-t382-ent"]');
  await expect(row).toBeVisible({ timeout: 30_000 });
  try {
    await row.click({ timeout: 30_000 });
  } catch {
    await row.click({ timeout: 30_000, force: true });
  }
  await expect(
    page.locator('[data-testid="sprite-asset-text-input"]'),
  ).toBeVisible({ timeout: 30_000 });
}

test.describe("TASK-382 sprite_image_not_found pruned with its reference", () => {
  test.setTimeout(600_000);

  test("missing asset warns; cleared/substituted asset prunes the phantom", async ({
    page,
  }) => {
    await boot(page);

    // Import the hero bytes (substitution target below).
    await page.evaluate(
      async ({ b64, name }: { b64: string; name: string }) => {
        const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
        await (window as any).__editorTest__.import_asset_file(name, "image/png", bytes);
      },
      { b64: PNG_1X1_B64, name: HERO },
    );

    // Seed one sprite referencing a never-imported asset.
    await page.evaluate(
      (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      {
        version: "0.1",
        scene_id: "t382-scene",
        name: "t382-scene",
        entities: [
          {
            id: "t382-ent",
            name: "T382 Ent",
            components: [
              { type_id: "editor.Name", values: { name: "T382 Ent" } },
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
                  asset: GHOST,
                  color: { r: 1, g: 1, b: 1, a: 1 },
                  anchor: "Center",
                },
              },
            ],
          },
        ],
      },
    );

    // 1) Referenced-and-missing warns at the bridge and in Problems.
    await expect
      .poll(
        async () =>
          (await imageDiagnostics(page)).filter((d) => d.asset === GHOST),
        { timeout: 60_000, message: "ghost asset records a diagnostic" },
      ).toHaveLength(1);
    const panel = await openProblems(page);
    await expect(panel).toContainText("sprite_image_not_found", {
      timeout: 60_000,
    });
    await expect(panel).toContainText(GHOST);
    await shot(page, "01-ghost-warns");

    await selectEntity(page);
    const assetInput = page.locator(
      '[data-testid="sprite-asset-text-input"]',
    );

    // 2) Clear the asset: bridge diagnostic pruned, Problems clean of
    // sprite_image_not_found, TASK-379 Info advisory preserved.
    await assetInput.fill("");
    await assetInput.press("Enter");
    await expect
      .poll(
        async () =>
          (await imageDiagnostics(page)).filter((d) => d.asset === GHOST),
        { timeout: 60_000, message: "cleared asset prunes the diagnostic" },
      ).toHaveLength(0);
    await expect
      .poll(async () => (await panelText(page)).includes("sprite_image_not_found"), {
        timeout: 60_000,
        message: "Problems drops sprite_image_not_found after clearing",
      })
      .toBe(false);
    await expect
      .poll(async () => spriteExportIssues(page), {
        timeout: 30_000,
        message: "color-only advisory present after clearing",
      }).toHaveLength(1);
    const cleared = await spriteExportIssues(page);
    expect(cleared[0].severity).toBe("info");
    expect(cleared[0].message).toContain("color-only");
    await shot(page, "02-cleared-pruned");

    // 3a) Re-reference the ghost: the warning legitimately returns.
    await assetInput.fill(GHOST);
    await assetInput.press("Enter");
    await expect
      .poll(
        async () =>
          (await imageDiagnostics(page)).filter((d) => d.asset === GHOST),
        { timeout: 60_000, message: "re-referenced ghost warns again" },
      ).toHaveLength(1);

    // 3b) Substitute the imported hero: phantom pruned again.
    await assetInput.fill(HERO);
    await assetInput.press("Enter");
    await expect
      .poll(
        async () =>
          (await imageDiagnostics(page)).filter((d) => d.asset === GHOST),
        { timeout: 60_000, message: "substituted asset prunes the diagnostic" },
      ).toHaveLength(0);
    await expect
      .poll(async () => (await panelText(page)).includes("sprite_image_not_found"), {
        timeout: 60_000,
        message: "Problems drops sprite_image_not_found after substitution",
      })
      .toBe(false);
    await shot(page, "03-substituted-pruned");
  });
});
