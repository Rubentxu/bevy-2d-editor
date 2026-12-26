/**
 * TASK-549 — Back (Volver) also in code mode.
 *
 * Audit 2 asymmetry: in Logic the ModeContextBar shows a working
 * 'Back'; in Code the button did not exist (count=0) — the only ways
 * out were DocumentTabs or closing the tab with X. The guarded
 * exit already existed (requestMode behind
 * handleActivateDocumentTab, deferring dirty code behind the
 * TASK-510 code-leave dialog), so this wires Code's Back to that
 * same request: no second exit mechanism, no bypass of the
 * unsaved-changes dialog.
 *
 * Journeys (entered through the visible Back, unlike TASK-510 which
 * enters via the scene document tab):
 *  - code dirty -> Back -> dialog -> Save and Leave lands in scene
 *    exactly once (one write, busy flight observable).
 *  - code dirty -> Back -> Save flight -> Cancel in flight: the
 *    write lands but the leave does not (TASK-510 gate intact).
 *  - code dirty -> Back -> Discard and Leave lands in scene.
 *  - code clean -> Back leaves straight to scene, no dialog.
 *  - regression: Logic Back still returns to scene.
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;
const FILE_NAME = "task549.rs";

async function bootstrap(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.evaluate(async () => {
    const w = window as any;
    try {
      await w.__editorTest__.load_project();
    } catch {
      w.__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: "default",
          name: "Default Scene",
          entities: [],
        }),
      );
      await w.__editorTest__.save_scene("default");
      await w.__editorTest__.load_project();
    }
  });
  await page.waitForTimeout(600);
}

async function mode(page: Page): Promise<string> {
  return page.evaluate(
    () => (window as any).__editorTest__?.getEditorMode?.() ?? "unknown",
  );
}

async function openCodeWithFile(page: Page): Promise<void> {
  await page.evaluate(() => (window as any).__setEditorMode?.("code"));
  await expect(page.locator('[data-testid="code-editor"]')).toBeVisible({
    timeout: 15_000,
  });
  await page.getByRole("button", { name: "+ New File" }).click();
  const input = page.locator('[data-testid="prompt-dialog-input"]');
  await expect(input).toBeVisible({ timeout: 10_000 });
  await input.fill(FILE_NAME);
  await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
  await expect(page.locator(".cm-editor")).toBeVisible({ timeout: 15_000 });
}

async function typeInEditor(page: Page, text: string): Promise<void> {
  await page.locator(".cm-content").click();
  await page.keyboard.type(text);
}

async function stubWritesDeferred(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as any;
    const t = w.__editorTest__;
    w.__t549OrigWrite = t.write_source_file;
    w.__t549Writes = [] as string[];
    w.__t549PendingWrites = [] as Array<{
      run: () => Promise<void>;
      fail: () => Promise<void>;
    }>;
    t.write_source_file = (id: string, content: string) =>
      new Promise<string>((resolve, reject) => {
        w.__t549Writes.push(content);
        w.__t549PendingWrites.push({
          run: async () => {
            const r = await w.__t549OrigWrite(id, content);
            resolve(r as string);
          },
          fail: async () => {
            reject(new Error("injected write failure TASK549"));
          },
        });
      });
  });
}

async function releaseNextWrite(page: Page): Promise<void> {
  await page.evaluate(async () => {
    const w = window as any;
    const next = (
      w.__t549PendingWrites as Array<{ run: () => Promise<void> }>
    ).shift();
    if (next) await next.run();
  });
}

async function writeCount(page: Page): Promise<number> {
  return page.evaluate(() => (window as any).__t549Writes?.length ?? 0);
}

async function restoreWrite(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as any;
    if (w.__t549OrigWrite) {
      w.__editorTest__.write_source_file = w.__t549OrigWrite;
    }
  });
}

const backBtn = (page: Page) =>
  page.locator('[data-testid="mode-context-bar-back-btn"]');
const unsavedDialog = (page: Page) =>
  page.locator('[data-testid="code-unsaved-dialog"]');
const saveBtn = (page: Page) =>
  page.locator('[data-testid="code-unsaved-save-btn"]');
const discardBtn = (page: Page) =>
  page.locator('[data-testid="code-unsaved-discard-btn"]');
const cancelBtn = (page: Page) =>
  page.locator('[data-testid="code-unsaved-cancel-btn"]');

/** The visible Back in code mode, clicked from a dirty draft. */
async function clickBackFromDirtyCode(page: Page): Promise<void> {
  await expect(page.getByText(/• unsaved/)).toBeVisible({ timeout: 10_000 });
  await expect(backBtn(page)).toBeVisible({ timeout: 10_000 });
  await expect(backBtn(page)).toHaveCount(1);
  await backBtn(page).click();
  await expect(unsavedDialog(page)).toBeVisible({ timeout: 10_000 });
}

test.describe("TASK-549 Back in code mode", { tag: ["@domain"] }, () => {
  test.beforeEach(async ({ page }) => {
    await bootstrap(page);
    await openCodeWithFile(page);
  });

  test.afterEach(async ({ page }) => {
    await restoreWrite(page).catch(() => undefined);
  });

  test("code dirty -> Back -> Save and Leave lands in scene exactly once", async ({
    page,
  }) => {
    await typeInEditor(page, "// task549 save-ok draft");
    await stubWritesDeferred(page);
    await clickBackFromDirtyCode(page);

    await saveBtn(page).click();
    await expect.poll(() => writeCount(page)).toBe(1);
    await expect(page.locator('[data-testid="code-unsaved-busy"]')).toBeVisible(
      { timeout: 10_000 },
    );
    await expect(saveBtn(page)).toBeDisabled();
    await expect(discardBtn(page)).toBeDisabled();
    await expect(cancelBtn(page)).toBeEnabled();
    expect(await mode(page)).toBe("code");

    await releaseNextWrite(page);
    await expect(unsavedDialog(page)).toBeHidden({ timeout: 10_000 });
    expect(await mode(page)).toBe("scene");
    expect(await writeCount(page)).toBe(1);
  });

  test("code dirty -> Back -> Cancel during the save flight does not leave", async ({
    page,
  }) => {
    await typeInEditor(page, "// task549 cancel-flight draft");
    await stubWritesDeferred(page);
    await clickBackFromDirtyCode(page);

    await saveBtn(page).click();
    await expect.poll(() => writeCount(page)).toBe(1);
    await expect(page.locator('[data-testid="code-unsaved-busy"]')).toBeVisible(
      { timeout: 10_000 },
    );
    await cancelBtn(page).click();
    await expect(unsavedDialog(page)).toBeHidden({ timeout: 10_000 });

    // The emitted write lands, but its continuation must not.
    await releaseNextWrite(page);
    await page.waitForTimeout(900);
    expect(await mode(page)).toBe("code");
    await expect(unsavedDialog(page)).toBeHidden();
    await expect(page.locator(".cm-content")).toContainText(
      "task549 cancel-flight draft",
    );
  });

  test("code dirty -> Back -> Discard and Leave lands in scene", async ({
    page,
  }) => {
    await typeInEditor(page, "// task549 discard draft");
    await clickBackFromDirtyCode(page);

    await discardBtn(page).click();
    await expect(unsavedDialog(page)).toBeHidden({ timeout: 10_000 });
    expect(await mode(page)).toBe("scene");
  });

  test("code clean -> Back leaves straight to scene with no dialog", async ({
    page,
  }) => {
    await typeInEditor(page, "// task549 clean draft");
    const barSave = page.locator('[data-testid="mode-context-bar-save-btn"]');
    await expect(barSave).toBeEnabled({ timeout: 10_000 });
    await barSave.click();
    await expect(
      page.locator('[data-testid="mode-context-bar-dirty"]'),
    ).toHaveAttribute("aria-label", "Saved", { timeout: 10_000 });

    await expect(backBtn(page)).toBeVisible({ timeout: 10_000 });
    await backBtn(page).click();

    expect(await mode(page)).toBe("scene");
    await expect(unsavedDialog(page)).toBeHidden({ timeout: 10_000 });
    await expect(
      page.locator('[data-testid="mode-context-bar-mode"]'),
    ).toContainText("Scene", { timeout: 10_000 });
  });

  test("regression: the Logic Back still returns to scene", async ({
    page,
  }) => {
    await page.evaluate(() => (window as any).__setEditorMode?.("logic"));
    await expect(
      page.locator('[data-testid="mode-context-bar-mode"]'),
    ).toContainText("Logic", { timeout: 10_000 });
    await expect(backBtn(page)).toBeVisible({ timeout: 10_000 });
    await backBtn(page).click();
    expect(await mode(page)).toBe("scene");
    await expect(
      page.locator('[data-testid="mode-context-bar-mode"]'),
    ).toContainText("Scene", { timeout: 10_000 });
  });
});
