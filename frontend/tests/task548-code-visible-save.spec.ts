/**
 * TASK-548 — the VISIBLE Save in code mode saves the code file you
 * are editing (audit shot 12: with main.rs dirty, the menubar Save
 * opened the Save Scene modal and the code stayed unsaved, no toast).
 *
 * Routing before: AppShell onSave sent every mode except
 * asset-authoring to the scene save (modal). Ctrl+S (editor-owned)
 * and Save-and-Leave (dirty guard) already saved code through the
 * strict useCodeFiles save (TASK-469 content confirmation, TASK-518
 * derived dirty). The menubar/ModeContextBar Save now routes, in
 * code mode only, to that same strict save in place — scene and
 * asset semantics unchanged.
 *
 * Journeys:
 *  - code dirty → menubar Save → file saved, editor + bar + tab clean
 *    together, still in code mode, no Save Scene modal, success toast.
 *  - code dirty → ModeContextBar Save → same clean state.
 *  - the menubar save really persisted: reload, reopen, text present.
 *  - code mode with no file open → menubar Save names the cause
 *    (error toast), never the scene modal.
 *  - regression: scene mode menubar Save still opens Save Scene.
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;
const FILE = "main548.rs";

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

const barTarget = (page: Page) =>
  page.locator('[data-testid="mode-context-bar-target"]');
const barDirty = (page: Page) =>
  page.locator('[data-testid="mode-context-bar-dirty"]');
const tabDirty = (page: Page) =>
  page.locator('[data-testid="task27-doc-tab-code-dirty"]');
const menubarSave = (page: Page) =>
  page.locator('.menubar-actions [data-testid="save-btn"]');
const sceneModal = (page: Page) =>
  page.locator('[data-testid="save-scene-modal"]');

async function expectAllClean(page: Page): Promise<void> {
  await expect(page.getByText(/• unsaved/)).toBeHidden({ timeout: 10_000 });
  await expect(barDirty(page)).toContainText("○", { timeout: 10_000 });
  await expect(barDirty(page)).toHaveAttribute("aria-label", "Saved", {
    timeout: 10_000,
  });
  await expect(tabDirty(page)).toBeHidden({ timeout: 10_000 });
  await expect(sceneModal(page)).toBeHidden({ timeout: 10_000 });
}

async function expectAllDirty(page: Page): Promise<void> {
  await expect(page.getByText(`${FILE} • unsaved`)).toBeVisible({
    timeout: 10_000,
  });
  await expect(barDirty(page)).toContainText("●", { timeout: 10_000 });
  await expect(barDirty(page)).toHaveAttribute(
    "aria-label",
    "Unsaved changes",
    { timeout: 10_000 },
  );
  await expect(tabDirty(page)).toBeVisible({ timeout: 10_000 });
}

test.describe(
  "TASK-548 visible Save in code mode",
  { tag: ["@domain"] },
  () => {
    test.beforeEach(async ({ page }) => {
      await bootstrap(page);
    });

    test("menubar Save in dirty code mode saves the active file in place and cleans editor, bar and tab together", async ({
      page,
    }) => {
      await createViaDialog(page, FILE);
      await typeInEditor(page, "// edit548menubar");
      await expectAllDirty(page);

      await menubarSave(page).click();

      await expectAllClean(page);
      await expect(barTarget(page)).toContainText(FILE, { timeout: 10_000 });
      // Still editing code — the save must not leave the mode.
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Code", { timeout: 10_000 });
      await expect(page.locator('[data-testid="code-editor"]')).toBeVisible({
        timeout: 10_000,
      });
      await expect(page.locator(".cm-content")).toContainText(
        "// edit548menubar",
        { timeout: 10_000 },
      );
      await expect(page.locator('[data-testid="toast-success"]')).toContainText(
        "Saved code file",
        { timeout: 10_000 },
      );
    });

    test("ModeContextBar Save in dirty code mode saves the active file and cleans every surface", async ({
      page,
    }) => {
      await createViaDialog(page, FILE);
      await typeInEditor(page, "// edit548bar");
      await expectAllDirty(page);

      const barSave = page.locator('[data-testid="mode-context-bar-save-btn"]');
      await expect(barSave).toBeVisible({ timeout: 10_000 });
      await expect(barSave).toBeEnabled();
      await barSave.click();

      await expectAllClean(page);
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Code", { timeout: 10_000 });
    });

    test("the menubar save persisted the text: after reload the file reopens clean with the edit", async ({
      page,
    }) => {
      await createViaDialog(page, FILE);
      await typeInEditor(page, "// edit548persisted");
      await expectAllDirty(page);

      await menubarSave(page).click();
      await expectAllClean(page);

      await page.reload();
      await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
        timeout: WASM_LOAD_TIMEOUT,
      });
      await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
      await page.evaluate(() => (window as any).__setEditorMode?.("code"));
      await expect(page.locator('[data-testid="code-editor"]')).toBeVisible({
        timeout: 15_000,
      });
      // The persisted file is offered by the list; opening it must show
      // the saved text clean — proof the write reached storage, not
      // just the in-memory draft flag.
      await page.locator(`span[title="${FILE}"]`).first().click();
      await expect(page.locator(".cm-content")).toContainText(
        "// edit548persisted",
        { timeout: 15_000 },
      );
      await expect(page.getByText(/• unsaved/)).toBeHidden({ timeout: 10_000 });
      await expect(barDirty(page)).toHaveAttribute("aria-label", "Saved", {
        timeout: 10_000,
      });
    });

    test("code mode with no file open: menubar Save names the cause instead of opening the scene modal", async ({
      page,
    }) => {
      await expect(barTarget(page)).toContainText("No file open", {
        timeout: 10_000,
      });

      await menubarSave(page).click();

      await expect(sceneModal(page)).toBeHidden({ timeout: 10_000 });
      await expect(page.locator('[data-testid="toast-error"]')).toContainText(
        "No matching source file",
        { timeout: 10_000 },
      );
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Code", { timeout: 10_000 });
    });

    test("regression: scene-mode menubar Save still opens the Save Scene modal", async ({
      page,
    }) => {
      await page.evaluate(() => (window as any).__setEditorMode?.("scene"));
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Scene", { timeout: 10_000 });

      await menubarSave(page).click();

      await expect(sceneModal(page)).toBeVisible({ timeout: 10_000 });
      await page.locator('[data-testid="save-scene-cancel-btn"]').click();
      await expect(sceneModal(page)).toBeHidden({ timeout: 10_000 });
    });
  },
);
