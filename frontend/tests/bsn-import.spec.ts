import { test, expect, type Locator, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/** Open a top-level menu by its trigger and return the dropdown. */
async function openMenu(page: Page, label: string): Promise<Locator> {
  const trigger = page.locator(
    `[data-testid="menu-${label.toLowerCase()}"] .menu-trigger`,
  );
  await expect(trigger).toBeVisible({ timeout: 30_000 });
  // Scope by menu label: another menu's dropdown may still be
  // visible; accepting any dropdown would return the wrong menu.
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

test.describe("BSN File Import", { tag: ["@domain"] }, () => {
  test.beforeEach(async ({ page }) => {
    // The ProjectAssetBrowser panel is not mounted on first paint; it
    // opens through the Tools menu (task96/task117 pattern). The old
    // beforeEach waited for it right after goto("/") and always timed
    // out. `?skip-welcome=1` keeps the welcome overlay's pointer-event
    // block out of the menu clicks below.
    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: 120_000,
    });
    await waitForEditorReady(page, 120_000);
    const dropdown = await openMenu(page, "Tools");
    await dropdown
      .locator('[data-testid="menu-item-project-asset-browser"]')
      .click();
    await expect(
      page.locator('[data-testid="project-asset-browser"]'),
    ).toBeVisible({ timeout: 30_000 });
  });

  test("Import .bsn button is visible in ProjectAssetBrowser toolbar", async ({
    page,
  }) => {
    const importBtn = page.getByTestId("import-bsn-btn");
    await expect(importBtn).toBeVisible();
    await expect(importBtn).toHaveText("Import .bsn");
  });

  test("clicking Import .bsn opens file picker (accepts .bsn)", async ({
    page,
  }) => {
    const importBtn = page.getByTestId("import-bsn-btn");
    const fileInput = page.getByTestId("bsn-file-input");

    // The file input should be hidden but attached
    await expect(fileInput).toBeHidden();

    // Clicking the button should trigger the hidden file input
    const inputHandle = await fileInput.elementHandle();
    const fileInputPromise = page.waitForEvent("filechooser", {
      timeout: 5000,
    });
    await importBtn.click();
    const fileChooser = await fileInputPromise;
    // The chooser must be bound to this exact input element (the old
    // `elem()`/`element()` calls were not Playwright JS APIs).
    const chooserElement = await fileChooser.element();
    expect(chooserElement).not.toBeNull();
    const sameInput = await chooserElement!.evaluate(
      (el, other) => el === other,
      inputHandle,
    );
    expect(sameInput).toBe(true);
  });

  test("file input accepts only .bsn files", async ({ page }) => {
    const fileInput = page.getByTestId("bsn-file-input");
    await expect(fileInput).toHaveAttribute("accept", ".bsn");
  });
});
