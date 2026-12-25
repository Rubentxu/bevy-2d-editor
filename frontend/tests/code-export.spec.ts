import { test, expect, type Locator, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * E2E tests for code-export: Rust code generation via the ExportRustModal.
 *
 * Rescue notes (TASK-126): the original spec navigated to "/" (welcome
 * overlay intercepts the menu clicks) and waited on ad-hoc
 * waitForFunction typeof checks whose options object was passed as the
 * function argument, so the intended 30s timeout never applied and
 * each test burned the full 120s. It also clicked
 * `[data-testid="export-rs-btn"]` directly, but that testid lives on a
 * File-menu item that only exists while the dropdown is open. The
 * setup below uses the canonical pattern from wired specs:
 * `?skip-welcome=1` + waitForEditorReady + ensure-open menu poll.
 */

const WASM_LOAD_TIMEOUT = 120_000;

/** Open a top-level menu by its trigger and return the dropdown. */
async function openMenu(page: Page, label: string): Promise<Locator> {
  const trigger = page.locator(
    `[data-testid="menu-${label.toLowerCase()}"] .menu-trigger`,
  );
  await expect(trigger).toBeVisible({ timeout: 30_000 });
  const dropdown = page.locator(
    `[data-testid="menu-dropdown"][aria-label="${label} menu"]`,
  );
  // Ensure-open: the trigger is a toggle and hovering it schedules
  // an open after 200ms (MenuDropdown); a blind click can land
  // after that timer and toggle the menu closed on slow runners.
  // Click only while no dropdown is visible.
  await expect
    .poll(
      async () => {
        if (await dropdown.isVisible()) return true;
        await trigger.click({ timeout: 5_000 }).catch(() => undefined);
        return dropdown.isVisible();
      },
      { timeout: 30_000 },
    )
    .toBe(true);
  return dropdown;
}

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await expect
    .poll(
      () =>
        page.evaluate(
          () => typeof (window as any).__editorTest__.export_code === "function",
        ),
      { timeout: 30_000 },
    )
    .toBe(true);
}

/** Open the Export Rust modal through the real File menu route. */
async function openExportModal(page: Page): Promise<void> {
  const dropdown = await openMenu(page, "File");
  await dropdown.locator('[data-testid="export-rs-btn"]').click();
  await expect(page.locator('[data-testid="export-rs-modal"]')).toBeVisible({
    timeout: 10_000,
  });
}

test.describe("Code Export — ExportRustModal", { tag: ["@full"] }, () => {
  test("modal opens and shows Rust source with ScenePlugin", async ({ page }) => {
    const consoleLogs: string[] = [];
    // Collect only real error-type messages: a substring match on
    // "error" false-positives on the benign bevy_render b0006 WARN
    // line (its text embeds an errors URL).
    page.on("console", (msg) => {
      if (msg.type() === "error") consoleLogs.push(msg.text());
    });

    await boot(page);
    await openExportModal(page);

    // Source textarea should contain Rust code with ScenePlugin.
    const sourceLocator = page.locator('[data-testid="export-rs-source"]');
    await expect(sourceLocator).toBeVisible();
    const source = await sourceLocator.inputValue();
    expect(source).toContain("pub struct ScenePlugin");

    // No console errors should have occurred.
    // NOTE (TASK-126): currently red on this assertion only — product
    // emits error-type "useLogicGraph: refreshGraph failed: No logic
    // graph open" on its poll cadence regardless of this flow. Do not
    // cable until that logging is fixed; evidence in TASK-126 report.
    expect(consoleLogs).toEqual([]);
  });

  test("unsupported-subset warnings from export_code are shown in the modal (TASK-61)", async ({
    page,
  }) => {
    await boot(page);

    await expect
      .poll(
        () =>
          page.evaluate(
            () => typeof (window as any).__editorTest__.get_scene_snapshot === "function",
          ),
        { timeout: 30_000 },
      )
      .toBe(true);

    // Ask the bridge directly what the current scene export returns.
    const warnings: unknown[] = await page.evaluate(async () => {
      const w = window as any;
      const snapRaw = (w as any).__editorTest__.get_scene_snapshot();
      const snap = typeof snapRaw === "string" ? JSON.parse(snapRaw) : snapRaw;
      const result = await (w as any).__editorTest__.export_code(JSON.stringify(snap));
      const parsed = typeof result === "string" ? JSON.parse(result) : result;
      return parsed.warnings ?? [];
    });

    await openExportModal(page);
    await expect(page.locator('[data-testid="export-rs-source"]')).toBeVisible();

    if (warnings.length > 0) {
      const box = page.locator('[data-testid="export-rs-warnings"]');
      await expect(box).toBeVisible();
      await expect(page.locator('[data-testid="export-rs-warning"]')).toHaveCount(
        warnings.length
      );
    } else {
      await expect(page.locator('[data-testid="export-rs-warnings"]')).toHaveCount(0);
    }
  });

  test("generated source contains bevy prelude header", async ({ page }) => {
    await boot(page);
    await openExportModal(page);

    const sourceLocator = page.locator('[data-testid="export-rs-source"]');
    await expect(sourceLocator).toBeVisible({ timeout: 10_000 });
    const source = await sourceLocator.inputValue();

    expect(source).toContain("use bevy::prelude::*;");
  });
});
