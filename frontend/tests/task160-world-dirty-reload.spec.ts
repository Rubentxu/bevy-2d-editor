/**
 * TASK-160 — beforeunload guard also fires with World-only dirtiness
 * (residual of TASK-151).
 *
 * Real-GUI journey `page.reload()` is the real browser reload; the
 * dirtying itself goes through the GUI (only the fixture scene asset
 * is seeded through the bridge, TASK-83 precedent):
 *  1. View ▸ World Workspace → create world via GUI → "Saved".
 *  2. Add Level via GUI → world-dirty-indicator "Unsaved changes"
 *     while the scene status stays saved (World is the ONLY dirty
 *     surface — the isolation TASK-151 could not cover).
 *  3. page.reload() → native beforeunload dialog fires; dismiss
 *     (Stay) → navigation cancelled, unsaved World work intact.
 *  4. Save via GUI → "Saved"; page.reload() proceeds with NO
 *     beforeunload dialog (AC2).
 *  5. After the clean reload, File ▸ Load Project rehydrates the
 *     catalogs from OPFS (TASK-83 lesson) and reopening the world
 *     shows the saved level persisted.
 *
 * Screenshots go to $TASK160_OUT (default /tmp/ux-fix-160). The
 * native beforeunload prompt is browser chrome and cannot appear
 * in a page screenshot; its firing is asserted via the Playwright
 * dialog event (type "beforeunload") logged below.
 */
import { expect, Page, test } from "@playwright/test";
import * as fs from "fs";
import * as path from "path";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { dismissOnboardingIfVisible } from "./helpers/canonical-ui";

const OUT = process.env.TASK160_OUT ?? "/tmp/ux-fix-160";
const WASM_LOAD_TIMEOUT = 120_000;
const WORLD_NAME = "task160-world";
const ASSET_REF = "task160-level-a";

async function shot(page: Page, name: string): Promise<void> {
  fs.mkdirSync(OUT, { recursive: true });
  await page.screenshot({ path: path.join(OUT, `${name}.png`) });
}

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.create_scene_asset === "function" &&
      typeof (window as any).__setEditorMode === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
  await dismissOnboardingIfVisible(page);
}

/**
 * Ensure-open poll scoped by the menu aria-label: the trigger is a
 * toggle and hovering it schedules an open after 200ms, so a blind
 * click can toggle the menu closed on slow runners (TASK-83 helper).
 */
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

/**
 * Hydrate the project from OPFS through the real File > Load Project
 * menu. Required after a page reload: the engine boots with empty
 * in-memory catalogs and `load_project` is the app's only OPFS
 * hydration path (TASK-83 helper).
 */
async function loadProjectViaMenu(page: Page): Promise<void> {
  const dropdown = await openMenuDropdown(page, "menu-file", "File");
  const loadBtn = dropdown.locator('[data-testid="load-btn"]');
  await expect(loadBtn).toBeVisible();
  await loadBtn.click();
  await page.waitForTimeout(1000);
}

/**
 * Seed the fixture scene asset the GUI can add as a level. Retries
 * because the first page load can race the vite wasm-pack build
 * (TASK-83 helper). Duplicate-path errors tolerated.
 */
async function seedLevelAsset(page: Page): Promise<void> {
  let lastError: unknown = null;
  for (let attempt = 0; attempt < 4; attempt++) {
    try {
      await page.waitForFunction(
        () => typeof (window as any).__editorTest__.create_scene_asset === "function",
        undefined,
        { timeout: 60_000 },
      );
      await page.evaluate(async (name) => {
        try {
          await (window as any).__editorTest__.create_scene_asset(name, "level");
        } catch (e) {
          if (!String(e).includes("Duplicate")) throw e;
        }
      }, ASSET_REF);
      return;
    } catch (e) {
      lastError = e;
      await page.waitForTimeout(2_000);
    }
  }
  throw lastError;
}

async function addLevelViaGui(page: Page, assetRef: string): Promise<void> {
  const select = page.locator('[data-testid="world-add-level-select"]');
  await expect(select.locator("option", { hasText: assetRef })).toHaveCount(1, {
    timeout: 15_000,
  });
  await select.selectOption(assetRef);
  await page.locator('[data-testid="world-add-level-btn"]').click();
}

async function expectWorldDirty(page: Page, dirty: boolean): Promise<void> {
  await expect(
    page.locator('[data-testid="world-dirty-indicator"]'),
  ).toContainText(dirty ? "Unsaved changes" : "Saved", { timeout: 15_000 });
}

/**
 * Isolation guard: the scene op-log must read saved, so the World
 * surface is the only dirty source when the reload below asks.
 */
async function expectSceneClean(page: Page): Promise<void> {
  await expect
    .poll(
      async () =>
        page
          .locator('[data-testid="status-bar-dirty"]')
          .getAttribute("data-state")
          .catch(() => null),
      { timeout: 20_000 },
    )
    .toBe("saved");
}

test.describe("TASK-160 world dirty reload warn", { tag: ["@full"] }, () => {
  test("world-only dirty reload asks confirmation; saved reload proceeds", async ({
    page,
  }) => {
    test.setTimeout(900_000);
    await page.setViewportSize({ width: 1920, height: 1080 });

    const dialogs: { type: string; message: string }[] = [];
    let dialogMode: "accept" | "dismiss" = "dismiss";
    page.on("dialog", async (dialog) => {
      dialogs.push({ type: dialog.type(), message: dialog.message() });
      console.log(
        `TASK160-DIALOG type=${dialog.type()} message=${JSON.stringify(dialog.message())} mode=${dialogMode}`,
      );
      if (dialogMode === "accept") {
        await dialog.accept();
      } else {
        await dialog.dismiss();
      }
    });

    await boot(page);
    await seedLevelAsset(page);

    // 1. Create the world through the real GUI; it starts clean.
    await openWorldViaMenu(page);
    await expect(
      page.locator('[data-testid="world-create-name"]'),
    ).toBeVisible({ timeout: 15_000 });
    await page.locator('[data-testid="world-create-name"]').fill(WORLD_NAME);
    await page.locator('[data-testid="world-create-btn"]').click();
    await expect(
      page.locator(".world-workspace__toolbar-title"),
    ).toContainText(WORLD_NAME, { timeout: 15_000 });
    await expectWorldDirty(page, false);

    // 2. Dirty ONLY the World surface, through the real GUI.
    await addLevelViaGui(page, ASSET_REF);
    await expect(page.locator(".world-workspace__level")).toHaveCount(1, {
      timeout: 15_000,
    });
    await expectWorldDirty(page, true);
    await expectSceneClean(page);
    await shot(page, "01-world-dirty-before-reload");

    // 3. AC1 dismiss: beforeunload fires, navigation cancelled,
    // unsaved World work intact.
    dialogMode = "dismiss";
    const cancelledReload = page.reload().catch(() => undefined);
    await expect.poll(() => dialogs.length, { timeout: 20_000 }).toBe(1);
    expect(dialogs[0].type).toBe("beforeunload");
    await Promise.race([cancelledReload, page.waitForTimeout(5_000)]);
    await expectWorldDirty(page, true);
    await expect(page.locator(".world-workspace__level")).toHaveCount(1);
    await shot(page, "02-after-dismiss-still-here");

    // 4. AC2 saved-clean: Save via GUI, then reload proceeds with
    // NO beforeunload dialog.
    await page.locator('[data-testid="world-save-btn"]').click();
    await expectWorldDirty(page, false);
    await expect(page.locator('[data-testid="world-save-btn"]')).toBeDisabled();
    await shot(page, "03-world-saved");
    const beforeClean = dialogs.length;
    dialogMode = "dismiss";
    await page.reload();
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForTimeout(1000);
    await dismissOnboardingIfVisible(page);
    expect(
      dialogs.length,
      "clean reload must not fire beforeunload",
    ).toBe(beforeClean);
    console.log(`TASK160-CLEAN-RELOADED dialogs=${dialogs.length}`);

    // 5. The saved world persists across the reload (Load Project
    // rehydrates the catalogs from OPFS first).
    await loadProjectViaMenu(page);
    await openWorldViaMenu(page);
    await expect(
      page.locator(".world-workspace__toolbar-title"),
    ).toContainText(WORLD_NAME, { timeout: 15_000 });
    await expect(page.locator(".world-workspace__level")).toHaveCount(1, {
      timeout: 15_000,
    });
    await expectWorldDirty(page, false);
    await shot(page, "04-after-clean-reload-world-persisted");
    console.log(`TASK160-DONE dialogs=${JSON.stringify(dialogs)}`);
  });
});
