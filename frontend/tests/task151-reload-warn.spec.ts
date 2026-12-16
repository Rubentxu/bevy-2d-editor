/**
 * TASK-151 — warn before reload with unsaved changes (F-01).
 *
 * Real-GUI journey (no bridge mutations for the behaviour under
 * test; page.reload() is the real browser reload action):
 *  1. Create scene + add an entity via UI → dirty (status ●).
 *  2. page.reload() → native beforeunload dialog fires; dismiss
 *     (Stay) → navigation cancelled, unsaved work intact.
 *  3. page.reload() again → accept (Leave) → page reloads.
 *  4. Create + add + Save via File ▸ Save modal → clean; reload
 *     proceeds with NO beforeunload dialog.
 *  5. Bypass: sessionStorage "bevy2d:allow-unload" = "1" lets a
 *     dirty reload proceed without the dialog. This is the
 *     documented mechanism for specs that reload legitimately
 *     (set it in page.evaluate setup before reloading); it is
 *     test setup only, never the behaviour under test.
 *
 * Screenshots go to $TASK151_OUT (default /tmp/ux-fix-151). The
 * native beforeunload prompt is browser chrome and cannot appear
 * in a page screenshot; its firing is asserted via the Playwright
 * dialog event (type "beforeunload") logged below.
 */
import { expect, Page, test } from "@playwright/test";
import * as fs from "fs";
import * as path from "path";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import {
  dismissOnboardingIfVisible,
  saveSceneViaUi,
} from "./helpers/canonical-ui";

const OUT = process.env.TASK151_OUT ?? "/tmp/ux-fix-151";
const WASM_LOAD_TIMEOUT = 120_000;

async function shot(page: Page, name: string): Promise<void> {
  fs.mkdirSync(OUT, { recursive: true });
  await page.screenshot({ path: path.join(OUT, `${name}.png`) });
}

async function expectSceneDirty(page: Page, dirty: boolean): Promise<void> {
  await expect
    .poll(
      async () =>
        page
          .locator('[data-testid="status-bar-dirty"]')
          .getAttribute("data-state")
          .catch(() => null),
      { timeout: 20_000 },
    )
    .toBe(dirty ? "dirty" : "saved");
  const modebar = (
    await page
      .locator('[data-testid="mode-context-bar-dirty"]')
      .first()
      .innerText()
      .catch(() => "?")
  ).trim();
  expect(modebar).toBe(dirty ? "●" : "○");
}

async function createSceneViaPrompt(page: Page, name: string): Promise<void> {
  await page.locator('[data-testid="scene-tab-new-btn"]').click();
  await page.locator('[data-testid="prompt-dialog-input"]').fill(name);
  await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
  await expect(page.locator(`[data-testid="scene-tab-${name}"]`)).toBeVisible({
    timeout: 30_000,
  });
}

async function addEntityViaUi(page: Page): Promise<void> {
  await page.locator('[data-testid="add-entity-btn"]').first().click();
  await page.waitForTimeout(800);
}

test.describe("TASK-151 reload warn", { tag: ["@full"] }, () => {
  test("dirty reload asks confirmation; clean and bypass reloads proceed", async ({
    page,
  }) => {
    test.setTimeout(900_000);
    await page.setViewportSize({ width: 1920, height: 1080 });

    const dialogs: { type: string; message: string }[] = [];
    let dialogMode: "accept" | "dismiss" = "dismiss";
    page.on("dialog", async (dialog) => {
      dialogs.push({ type: dialog.type(), message: dialog.message() });
      console.log(
        `TASK151-DIALOG type=${dialog.type()} message=${JSON.stringify(dialog.message())} mode=${dialogMode}`,
      );
      if (dialogMode === "accept") {
        await dialog.accept();
      } else {
        await dialog.dismiss();
      }
    });

    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForTimeout(1000);
    await dismissOnboardingIfVisible(page);

    // 1. Dirty via real GUI edits.
    await createSceneViaPrompt(page, "Task151A");
    await addEntityViaUi(page);
    await expectSceneDirty(page, true);
    await shot(page, "01-dirty-before-reload");

    // 2. AC1 dismiss: beforeunload fires, navigation cancelled.
    dialogMode = "dismiss";
    const cancelledReload = page.reload().catch(() => undefined);
    await expect
      .poll(() => dialogs.length, { timeout: 20_000 })
      .toBe(1);
    expect(dialogs[0].type).toBe("beforeunload");
    await Promise.race([cancelledReload, page.waitForTimeout(5_000)]);
    await expectSceneDirty(page, true);
    await shot(page, "02-after-dismiss-still-here");

    // 3. AC1 accept: reload proceeds.
    dialogMode = "accept";
    await page.reload();
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForTimeout(1000);
    await dismissOnboardingIfVisible(page);
    console.log(`TASK151-ACCEPT-RELOADED dialogs=${dialogs.length}`);

    // 4. AC2 saved-clean: reload proceeds with no dialog.
    await createSceneViaPrompt(page, "Task151B");
    await addEntityViaUi(page);
    await saveSceneViaUi(page, "Task151B");
    await expectSceneDirty(page, false);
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
    await shot(page, "03-clean-reload-proceeded");

    // 5. Bypass: dirty reload proceeds when the documented
    // sessionStorage flag is set (spec-setup mechanism).
    await createSceneViaPrompt(page, "Task151C");
    await addEntityViaUi(page);
    await expectSceneDirty(page, true);
    await page.evaluate(() =>
      window.sessionStorage.setItem("bevy2d:allow-unload", "1"),
    );
    const beforeBypass = dialogs.length;
    dialogMode = "dismiss";
    await page.reload();
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    expect(
      dialogs.length,
      "bypassed dirty reload must not fire beforeunload",
    ).toBe(beforeBypass);
    await shot(page, "04-bypass-reload-proceeded");
    console.log(
      `TASK151-DONE dialogs=${JSON.stringify(dialogs)}`,
    );
  });
});
