/**
 * TASK-547 — ModeContextBar in code mode names the active file and
 * mirrors its real dirty state (audit shot 11: the bar said
 * "No file open" / "Saved" while the editor said "main.rs • unsaved").
 *
 * The bar now consumes the same lifted draft identity as the editor
 * and the document tab: useCodeFiles dirty → CodeEditor
 * onDirtyChange → App codeDirty/codeFileName → AppShell → bar.
 *
 * Journey: open a file (clean → bar names it + Saved), edit (bar
 * ● Unsaved changes, editor "• unsaved"), Ctrl+S (both Saved).
 * Regression: scene-mode dirty in the bar is untouched.
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;
const FILE = "main547.rs";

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

const barTarget = (page: Page) =>
  page.locator('[data-testid="mode-context-bar-target"]');
const barDirty = (page: Page) =>
  page.locator('[data-testid="mode-context-bar-dirty"]');

test.describe("TASK-547 code-mode context bar", { tag: ["@domain"] }, () => {
  test.beforeEach(async ({ page }) => {
    await bootstrap(page);
  });

  test("no file open: bar says 'No file open' and hides the dirty indicator", async ({
    page,
  }) => {
    await expect(barTarget(page)).toContainText("No file open", {
      timeout: 10_000,
    });
    await expect(barDirty(page)).toBeHidden({ timeout: 10_000 });
  });

  test("active file: bar names it clean, then ● unsaved on edit, then Saved on save — matching the editor", async ({
    page,
  }) => {
    await createViaDialog(page, FILE);
    await expect(page.locator(".cm-content")).toBeEmpty({ timeout: 10_000 });

    // Clean open: bar names the file and agrees with the editor (no
    // "• unsaved" marker) on Saved.
    await expect(barTarget(page)).toContainText(FILE, { timeout: 10_000 });
    await expect(barDirty(page)).toContainText("○", { timeout: 10_000 });
    await expect(barDirty(page)).toHaveAttribute("aria-label", "Saved");
    await expect(page.getByText(`${FILE} • unsaved`)).toBeHidden({
      timeout: 10_000,
    });

    // Edit: editor says unsaved; bar must say the same, same file.
    await page.locator(".cm-content").click();
    await page.keyboard.type("// edit547");
    await expect(page.getByText(`${FILE} • unsaved`)).toBeVisible({
      timeout: 10_000,
    });
    await expect(barTarget(page)).toContainText(FILE, { timeout: 10_000 });
    await expect(barDirty(page)).toContainText("●", { timeout: 10_000 });
    await expect(barDirty(page)).toHaveAttribute(
      "aria-label",
      "Unsaved changes",
    );

    // Save (Ctrl+S, the editor's own save path): editor marker gone
    // and bar back to Saved — all three surfaces agree.
    await page.keyboard.press("Control+s");
    await expect(page.getByText(/• unsaved/)).toBeHidden({ timeout: 10_000 });
    await expect(barDirty(page)).toContainText("○", { timeout: 10_000 });
    await expect(barDirty(page)).toHaveAttribute("aria-label", "Saved");
    await expect(barTarget(page)).toContainText(FILE, { timeout: 10_000 });
  });

  test("regression: scene-mode bar dirty still tracks the scene log", async ({
    page,
  }) => {
    await page.evaluate(() => (window as any).__setEditorMode?.("scene"));
    await expect(
      page.locator('[data-testid="mode-context-bar-mode"]'),
    ).toContainText("Scene", { timeout: 10_000 });
    const before = (await barDirty(page).innerText()).trim();
    await page.evaluate(async () => {
      const w = window as any;
      await w.__editorTest__.dispatch_command(
        JSON.stringify({
          command: {
            type: "CreateEntity",
            id: "task547_ent",
            name: "Task547Ent",
            components: [],
          },
          metadata: { authorship: "test", timestamp: Date.now() },
        }),
      );
    });
    await expect(barDirty(page)).toContainText("●", { timeout: 10_000 });
    expect(before === "●" || before === "○").toBe(true);
  });
});
