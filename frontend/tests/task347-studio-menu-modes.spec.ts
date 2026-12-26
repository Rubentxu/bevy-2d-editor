/**
 * TASK-347 — Rig/Atlas/Sprite Studio menu items must never be silent
 * no-ops outside Scene mode.
 *
 * The studios are scene-shell panels (AppShell gates them on
 * `editorMode === "scene"`), so outside Scene the Tools items are
 * disabled with the reason visible (trailing "Scene mode only"
 * text, aria-describedby, and a title stating the cause and how to
 * unlock it) — mirroring the adjacent Logic/Code items. In Scene
 * mode each item opens its panel exactly as before.
 *
 * Set TASK347_SHOT_DIR to also capture PNG evidence per mode.
 *
 * @domain — needs WASM engine + OPFS (same profile as menu-controls).
 */
import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;

const STUDIOS = [
  {
    name: "Rigging & Animation Studio",
    itemTestId: "menu-item-rig-studio",
    panelTestId: "rig-studio-panel",
    closeTestId: "rig-studio-close",
  },
  {
    name: "Atlas Studio",
    itemTestId: "menu-item-atlas-studio",
    panelTestId: "atlas-studio-panel",
    closeTestId: null,
  },
  {
    name: "Sprite Studio",
    itemTestId: "menu-item-sprite-studio",
    panelTestId: "sprite-studio-panel",
    closeTestId: "sprite-close",
  },
] as const;

async function shot(page: Page, name: string): Promise<void> {
  const dir = process.env.TASK347_SHOT_DIR;
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` });
}

async function gotoEditor(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.evaluate(() => {
    document.querySelector('[data-testid="welcome-overlay"]')?.remove();
  });
}

async function expectMode(page: Page, label: RegExp): Promise<void> {
  await expect(page.getByTestId("mode-context-bar-mode")).toHaveText(label, {
    timeout: 30_000,
  });
}

/**
 * Outside Scene: every studio item is disabled, shows the reason
 * visibly, carries it in title + aria-describedby, and no panel is
 * mounted (the click can no longer flip invisible state).
 */
async function expectStudiosDisabledWithReason(page: Page): Promise<void> {
  const toolsMenu = await openMenu(page, "tools");
  for (const studio of STUDIOS) {
    const item = toolsMenu.locator(
      `[data-testid="${studio.itemTestId}"]`,
    );
    await expect(item, `${studio.name} disabled`).toBeDisabled();
    await expect(item).toContainText("Scene mode only");
    await expect(item).toHaveAttribute(
      "title",
      /only available in Scene mode\. Switch to Scene to open it\./,
    );
    await expect(item).toHaveAttribute(
      "aria-describedby",
      `${studio.itemTestId}-reason`,
    );
    await expect(
      page.locator(`#${studio.itemTestId}-reason`),
    ).toBeVisible();
    await expect(
      page.locator(`[data-testid="${studio.panelTestId}"]`),
    ).toHaveCount(0);
  }
}

test.describe("Studio menu items per mode (TASK-347)", { tag: ["@domain"] }, () => {
  test("Scene: each studio item opens its panel as before", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    await gotoEditor(page);
    await expectMode(page, /^Scene$/i);

    for (const studio of STUDIOS) {
      const toolsMenu = await openMenu(page, "tools");
      const item = toolsMenu.locator(
        `[data-testid="${studio.itemTestId}"]`,
      );
      await expect(item, `${studio.name} enabled in Scene`).toBeEnabled();
      await expect(item).not.toContainText("Scene mode only");
      await item.click();

      const panel = page.locator(`[data-testid="${studio.panelTestId}"]`);
      await expect(panel, `${studio.name} panel opens`).toBeVisible({
        timeout: 30_000,
      });
      await shot(page, `scene-${studio.panelTestId}-open`);

      if (studio.closeTestId) {
        await page.getByTestId(studio.closeTestId).click();
      } else {
        await page
          .getByRole("button", { name: "Close Atlas Studio" })
          .click();
      }
      await expect(panel).toHaveCount(0);
    }
  });

  test("Logic: studio items disabled with visible reason", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    await gotoEditor(page);

    const toolsMenu = await openMenu(page, "tools");
    await toolsMenu.locator('[data-testid="menu-item-logic-editor"]').click();
    await expectMode(page, /^Logic$/i);

    await expectStudiosDisabledWithReason(page);
    await shot(page, "logic-tools-menu-studios-disabled");
  });

  test("Code: studio items disabled with visible reason", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    await gotoEditor(page);

    const toolsMenu = await openMenu(page, "tools");
    await toolsMenu.locator('[data-testid="menu-item-code-editor"]').click();
    await expectMode(page, /^Code$/i);

    await expectStudiosDisabledWithReason(page);
    await shot(page, "code-tools-menu-studios-disabled");
  });

  test("Play: studio items disabled with visible reason", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    await gotoEditor(page);

    // TASK-553: the single primary Play lives in the menubar.
    await page.getByTestId("play-btn").click();
    await expectMode(page, /^Play$/i);

    await expectStudiosDisabledWithReason(page);
    await shot(page, "play-tools-menu-studios-disabled");

    // Leave play cleanly.
    await page.keyboard.press("Escape");
    await page.getByTestId("stop-btn").click();
    await expectMode(page, /^Scene$/i);
  });
});
