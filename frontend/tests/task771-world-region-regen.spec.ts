import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task771-world-region-regen (TASK-771) — regenerate a reproducible
 * region and review its differences, from Mundo.
 *
 * Real GUI journey over the real WASM bridge and OPFS:
 *  - AC1: in World, select a level, save a generation manifest
 *    (seed 42, 40x24), choose the whole-world region, and compare a
 *    candidate regeneration (seed 43): IntGrid / tile / placement
 *    differences are shown with both canonical hashes. Discarding
 *    the preview clears it without modifying the level document —
 *    proven by the panel document fingerprint staying identical
 *    AND a posterior bridge re-read of the focused asset document
 *    (`world_studio` extension subtree deep-equal before/after).
 *  - AC2: the GUI candidate hash for the seed-43 manifest equals
 *    the Rust generator golden hash pinned in
 *    `golden_hashes_for_gui_witness` (editor-model world_studio
 *    tests), and repeating the same manifest after discard yields
 *    the same hash again. Adopting the reviewed seed lands the
 *    effective hash equal to the candidate hash (no overrides).
 *  - AC3 (GUI half): clearing the seed surfaces the typed
 *    missing-seed error from Rust; the Rust gate for unreviewed
 *    adoption over manual overrides lives in the editor-model
 *    tests (`new_seed_requires_reviewed_diff_...`).
 *
 * Config: playwright.task771.config.ts (port 53771).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const WORLD_NAME = "task771-world";
const A_REF = "task771/nivel-a";
const A_LEVEL_ID = "nivel-a";
// Golden canonical hashes from the Rust generator for the exact
// manifests driven below (editor-model `golden_hashes_for_gui_witness`).
const GOLDEN_SEED42 =
  "2d1f104e623ab7869d9eb6b96d50132338af6f944f79a21c5ee4134e5da5353b";
const GOLDEN_SEED43 =
  "21f69d99b24834c686666222e14bdf547084a7145bc8353bbfb73d5ce66e840a";

interface CatalogEntry {
  asset_id: string;
  logical_path: string;
  role: string;
  current_version?: number;
}

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__?.create_scene_asset ===
        "function" &&
      typeof (window as any).__editorTest__?.get_asset_document_json ===
        "function" &&
      typeof (window as any).__editorTest__?.getEditorMode === "function" &&
      typeof (window as any).__setEditorMode === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

async function openMenuDropdown(page: Page, menuTestId: string, label: string) {
  const trigger = page.locator(`[data-testid="${menuTestId}"] .menu-trigger`);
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

async function openWorldViaMenu(page: Page): Promise<void> {
  const dropdown = await openMenuDropdown(page, "menu-view", "View");
  const item = dropdown.locator('[data-testid="menu-world-workspace"]');
  await expect(item).toBeVisible();
  await item.click();
  await expect(page.locator(".world-workspace")).toBeVisible({
    timeout: 15_000,
  });
}

async function ensureAsset(
  page: Page,
  name: string,
  role: string,
): Promise<CatalogEntry> {
  let lastError: unknown = null;
  for (let attempt = 0; attempt < 4; attempt++) {
    try {
      await page.waitForFunction(
        () =>
          typeof (window as any).__editorTest__?.create_scene_asset ===
          "function",
        undefined,
        { timeout: 60_000 },
      );
      const created = await page.evaluate(
        async ({ name, role }) => {
          const raw = await (window as any).__editorTest__.create_scene_asset(
            name,
            role,
          );
          return typeof raw === "string" ? JSON.parse(raw) : raw;
        },
        { name, role },
      );
      if (created && created.asset_id) return created as CatalogEntry;
    } catch (e) {
      if (String(e).includes("Duplicate")) {
        const existing = await page.evaluate(async (logical) => {
          const t = (window as any).__editorTest__;
          const raw = await t.get_scene_asset_catalog_json();
          const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
          const entries = Array.isArray(parsed)
            ? parsed
            : (parsed?.entries ?? []);
          return (
            entries.find((entry: any) => entry.logical_path === logical) ?? null
          );
        }, name);
        if (existing?.asset_id) return existing as CatalogEntry;
      }
      lastError = e;
      await page.waitForTimeout(2_000);
    }
  }
  throw lastError ?? new Error(`could not create fixture asset ${name}`);
}

async function createWorldViaGui(page: Page, name: string): Promise<void> {
  const nameInput = page.locator('[data-testid="world-create-name"]');
  await expect(nameInput).toBeVisible({ timeout: 15_000 });
  await nameInput.fill(name);
  await page.locator('[data-testid="world-create-btn"]').click();
  await expect(page.locator(".world-workspace__toolbar-title")).toContainText(
    name,
    { timeout: 15_000 },
  );
  await expect(
    page.locator('[data-testid="world-dirty-indicator"]'),
  ).toContainText("Saved");
}

async function addLevelViaGui(
  page: Page,
  assetRef: string,
  levelId: string,
): Promise<void> {
  const select = page.locator('[data-testid="world-add-level-select"]');
  await expect(select.locator("option", { hasText: assetRef })).toHaveCount(1, {
    timeout: 15_000,
  });
  await select.selectOption(assetRef);
  await page.locator('[data-testid="world-add-level-btn"]').click();
  await expect(
    page.locator(`[data-testid="world-level-${levelId}"]`),
  ).toBeVisible({ timeout: 15_000 });
}

/** Posterior read: the saved `world_studio` subtree of the focused
 * level document, re-read through the bridge after each step. */
async function readSavedWorldStudio(page: Page): Promise<unknown> {
  return page.evaluate(async () => {
    const t = (window as any).__editorTest__;
    const raw = await t.get_asset_document_json();
    const doc = typeof raw === "string" ? JSON.parse(raw) : raw;
    return doc?.world_studio ?? null;
  });
}

async function fingerprintText(page: Page): Promise<string> {
  return (
    await page
      .locator('[data-testid="world-region-doc-fingerprint"]')
      .innerText()
  ).trim();
}

test.describe("TASK-771 reproducible region regeneration review", () => {
  test("AC1+AC2+AC3: save manifest, compare region, discard without mutating, repeat hash, adopt reviewed seed", async ({
    page,
  }) => {
    test.setTimeout(480_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await boot(page);
    const aAsset = await ensureAsset(page, A_REF, "level");
    expect(aAsset.asset_id).toBeTruthy();

    await openWorldViaMenu(page);
    await createWorldViaGui(page, WORLD_NAME);
    await addLevelViaGui(page, A_REF, A_LEVEL_ID);

    // Select the level in Mundo: the regeneration panel targets it.
    const square = page.locator(`[data-testid="world-level-${A_LEVEL_ID}"]`);
    await square.click();
    await expect(square).toHaveAttribute("data-selected", "true");
    await expect(
      page.locator('[data-testid="world-region-panel"]'),
    ).toBeVisible({ timeout: 15_000 });

    // Panel defaults already are the golden manifest (seed 42,
    // 40x24, whole-world region); pin them explicitly.
    await page.locator('[data-testid="world-region-seed"]').fill("42");
    await page.locator('[data-testid="world-region-width"]').fill("40");
    await page.locator('[data-testid="world-region-height"]').fill("24");
    await page.locator('[data-testid="world-region-x"]').fill("0");
    await page.locator('[data-testid="world-region-y"]').fill("0");
    await page.locator('[data-testid="world-region-w"]').fill("40");
    await page.locator('[data-testid="world-region-h"]').fill("24");

    // Save the manifest on the level document.
    await page.locator('[data-testid="world-region-save-btn"]').click();
    await expect(
      page.locator('[data-testid="world-region-doc-fingerprint"]'),
    ).not.toContainText("—", { timeout: 30_000 });
    const fingerprintAfterSave = await fingerprintText(page);

    // Posterior read: the document carries the saved manifest.
    const savedAfterSave = await readSavedWorldStudio(page);
    expect(savedAfterSave).toMatchObject({
      params: { seed: 42, width: 40, height: 24 },
    });

    // Compare region with candidate seed 43.
    await page.locator('[data-testid="world-region-seed"]').fill("43");
    await page.locator('[data-testid="world-region-preview-btn"]').click();
    await expect(page.locator('[data-testid="world-region-diff"]')).toBeVisible(
      { timeout: 60_000 },
    );
    await expect(
      page.locator('[data-testid="world-region-candidate-hash"]'),
    ).toContainText(GOLDEN_SEED43);
    await expect(
      page.locator('[data-testid="world-region-current-hash"]'),
    ).toContainText(GOLDEN_SEED42);
    await expect(
      page.locator('[data-testid="world-region-seed-changed"]'),
    ).toContainText("seed changed");
    const intGridCount = Number(
      (await page
        .locator('[data-testid="world-region-intgrid-count"]')
        .innerText()) ?? "0",
    );
    const tileCount = Number(
      (await page
        .locator('[data-testid="world-region-tile-count"]')
        .innerText()) ?? "0",
    );
    const placementText = (
      await page
        .locator('[data-testid="world-region-placement-count"]')
        .innerText()
    ).trim();
    expect(intGridCount).toBeGreaterThan(0);
    expect(tileCount).toBeGreaterThan(0);
    expect(placementText).toMatch(/^\+\d+\/\s*-\d+$/);
    expect(placementText).not.toBe("+0/-0");

    // Discard: preview clears, fingerprint unchanged, and the
    // posterior bridge re-read shows the document untouched.
    await page.locator('[data-testid="world-region-discard-btn"]').click();
    await expect(page.locator('[data-testid="world-region-diff"]')).toHaveCount(
      0,
    );
    expect(await fingerprintText(page)).toBe(fingerprintAfterSave);
    const savedAfterDiscard = await readSavedWorldStudio(page);
    expect(savedAfterDiscard).toEqual(savedAfterSave);

    // AC2 repeat: the same manifest again yields the same hash.
    await page.locator('[data-testid="world-region-preview-btn"]').click();
    await expect(
      page.locator('[data-testid="world-region-candidate-hash"]'),
    ).toContainText(GOLDEN_SEED43, { timeout: 60_000 });
    await page.locator('[data-testid="world-region-discard-btn"]').click();
    await expect(page.locator('[data-testid="world-region-diff"]')).toHaveCount(
      0,
    );
    expect(await readSavedWorldStudio(page)).toEqual(savedAfterSave);

    // AC3 GUI half: a missing seed surfaces the typed Rust error.
    await page.locator('[data-testid="world-region-seed"]').fill("");
    await page.locator('[data-testid="world-region-preview-btn"]').click();
    await expect(
      page.locator('[data-testid="world-region-error"]'),
    ).toContainText("missing seed", { timeout: 60_000 });
    expect(await readSavedWorldStudio(page)).toEqual(savedAfterSave);

    // Adopt the reviewed seed-43 preview: lands effectively at the
    // candidate hash and persists seed 43 in the document.
    await page.locator('[data-testid="world-region-seed"]').fill("43");
    await page.locator('[data-testid="world-region-preview-btn"]').click();
    await expect(
      page.locator('[data-testid="world-region-candidate-hash"]'),
    ).toContainText(GOLDEN_SEED43, { timeout: 60_000 });
    await page.locator('[data-testid="world-region-adopt-btn"]').click();
    await expect(
      page.locator('[data-testid="world-region-adopted-hash"]'),
    ).toContainText(GOLDEN_SEED43, { timeout: 60_000 });
    const savedAfterAdopt = await readSavedWorldStudio(page);
    expect(savedAfterAdopt).toMatchObject({ params: { seed: 43 } });

    expect(pageErrors).toEqual([]);
  });
});
