/**
 * TASK-550 — action feedback: toasts never duplicate, and saving
 * or discarding code confirms briefly by file name.
 *
 * Audit 2 evidence (/tmp/ux-audit-2, shot 21): two failed Undos in
 * <1.5 s stacked two identical error toasts, and Ctrl+S /
 * Save-and-Leave / Discard-and-Leave resolved with zero toasts —
 * ambiguous silence.
 *
 * Since TASK-541 the Undo button is natively disabled while the
 * scene history is empty, so the audit's double-Undo journey is
 * no longer reachable; the dedupe journey below therefore uses
 * another repeatable real failure (double Load with the bridge
 * stubbed to reject, the ux-toasts.spec.ts pattern) and asserts
 * the Undo button really is disabled at empty history.
 *
 * Journeys:
 *  - double identical failure in <1.5 s = exactly 1 toast.
 *  - code dirty → Ctrl+S → saved in place, one success toast
 *    naming the file, dirty cleared everywhere it shows.
 *  - code dirty → leave → Save and Leave → Scene mode + the same
 *    named confirmation toast (root-lived, survives the switch).
 *  - code dirty → leave → Discard and Leave → named discard
 *    confirmation; the edit is gone on return.
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;
const FILE = "main550.rs";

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
  await page.evaluate(() => (window as any).__setEditorMode?.("code"));
  await expect(page.locator('[data-testid="code-editor"]')).toBeVisible({
    timeout: 15_000,
  });
}

async function createViaDialog(page: Page, name: string): Promise<void> {
  await page.getByRole("button", { name: "+ New File" }).click();
  const input = page.locator('[data-testid="prompt-dialog-input"]');
  await expect(input).toBeVisible({ timeout: 10_000 });
  await input.fill(name);
  await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
  await expect(page.locator(".cm-editor")).toBeVisible({ timeout: 15_000 });
}

async function typeInEditor(page: Page, text: string): Promise<void> {
  await page.locator(".cm-content").click();
  await page.keyboard.type(text);
}

const barDirty = (page: Page) =>
  page.locator('[data-testid="mode-context-bar-dirty"]');
const successToasts = (page: Page) =>
  page.locator('[data-testid="toast-success"]');

async function expectCodeClean(page: Page): Promise<void> {
  await expect(barDirty(page)).toContainText("○", { timeout: 10_000 });
  await expect(barDirty(page)).toHaveAttribute("aria-label", "Saved", {
    timeout: 10_000,
  });
}

async function leaveCodeToScene(page: Page): Promise<void> {
  await page.locator('[data-testid="task27-doc-tab-scene"]').click();
  await expect(
    page.locator('[data-testid="code-unsaved-dialog"]'),
  ).toBeVisible({ timeout: 10_000 });
}

test.describe(
  "TASK-550 toast dedupe + code save confirmations",
  { tag: ["@domain"] },
  () => {
    test.beforeEach(async ({ page }) => {
      await bootstrap(page);
    });

    test("double identical failure collapses into one toast (Undo disabled at empty history, so Load carries the repeat)", async ({
      page,
    }) => {
      // TASK-541: with no scene history Undo is natively disabled,
      // so the audit's second failed Undo can no longer happen.
      await page.evaluate(() => (window as any).__setEditorMode?.("scene"));
      await expect(page.locator('[data-testid="undo-btn"]')).toBeDisabled({
        timeout: 10_000,
      });

      await page.evaluate(() => {
        (window as any).__editorTest__.load_project = () =>
          Promise.reject(new Error("synthetic-load-failure"));
      });
      const loadBtn = page.locator('[data-testid="load-btn"]');
      await expect(loadBtn).toBeVisible({ timeout: 10_000 });
      await loadBtn.dispatchEvent("click");
      await loadBtn.dispatchEvent("click");

      const errors = page.locator('[data-testid="toast-error"]');
      await expect(errors).toHaveCount(1, { timeout: 10_000 });
      await expect(errors.first()).toContainText("Load project failed");
      // Give any late second toast its chance to appear.
      await page.waitForTimeout(800);
      await expect(errors).toHaveCount(1);
    });

    test("Ctrl+S on a dirty file saves in place and confirms with the file name, once", async ({
      page,
    }) => {
      await createViaDialog(page, FILE);
      await typeInEditor(page, "// edit550ctrls");
      await expect(barDirty(page)).toHaveAttribute(
        "aria-label",
        "Unsaved changes",
        { timeout: 10_000 },
      );

      await page.keyboard.press("Control+s");

      await expectCodeClean(page);
      await expect(successToasts(page)).toHaveCount(1, { timeout: 10_000 });
      await expect(successToasts(page).first()).toContainText(
        `Saved code file "${FILE}"`,
      );
    });

    test("Save and Leave confirms with the file name after landing in Scene mode", async ({
      page,
    }) => {
      await createViaDialog(page, FILE);
      await typeInEditor(page, "// edit550saveleave");

      await leaveCodeToScene(page);
      await page.locator('[data-testid="code-unsaved-save-btn"]').click();

      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Scene", { timeout: 10_000 });
      await expect(successToasts(page)).toHaveCount(1, { timeout: 10_000 });
      await expect(successToasts(page).first()).toContainText(
        `Saved code file "${FILE}"`,
      );
    });

    test("Discard and Leave confirms by name and the edit is gone on return", async ({
      page,
    }) => {
      await createViaDialog(page, FILE);
      await typeInEditor(page, "// discard-me-550");

      await leaveCodeToScene(page);
      await page.locator('[data-testid="code-unsaved-discard-btn"]').click();

      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Scene", { timeout: 10_000 });
      await expect(successToasts(page)).toHaveCount(1, { timeout: 10_000 });
      await expect(successToasts(page).first()).toContainText(
        `Discarded changes in "${FILE}"`,
      );

      // Back in code mode no file is auto-opened: reopen it from
      // the source list and check the discarded edit is absent.
      await page.locator('[data-testid="task27-doc-tab-code"]').click();
      await expect(page.locator('[data-testid="code-editor"]')).toBeVisible({
        timeout: 15_000,
      });
      await page
        .locator('[data-testid="code-editor"]')
        .getByText(FILE, { exact: true })
        .first()
        .click();
      await expect(page.locator(".cm-content")).toBeVisible({
        timeout: 15_000,
      });
      await expect(page.locator(".cm-content")).not.toContainText(
        "discard-me-550",
      );
    });
  },
);
