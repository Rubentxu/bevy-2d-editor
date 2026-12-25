import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task71-export-dialog (TASK-71) — accessible export dialog and
 * warning-to-entity navigation.
 *
 * AC1: the export modal is an accessible dialog like SaveSceneModal
 * (`role="dialog"`, `aria-modal`, accessible name from the heading,
 * Escape closes, Close carries `export-rs-close-btn`).
 * AC2: a warning carrying `entity_stable_id` is clickable — click
 * closes the modal and selects that entity (hierarchy row selected,
 * inspector shows its name), via the workspace selection setter the
 * container wires into the modal.
 * AC3: the warning counter is visible before (above) Download.
 *
 * Real flow mirrors TASK-76: seed Hero71 (Name + Transform2D) with an
 * unsupported `mystery.Bar` component through `load_scene_json`, then
 * open the real export modal via File → Export Rust….
 *
 * Config: playwright.task71.config.ts (port 5252).
 */

const WASM_LOAD_TIMEOUT = 120_000;

const SCENE = {
  version: "0.1",
  scene_id: "t71-scene",
  name: "t71-scene",
  entities: [
    {
      id: "t71-hero",
      name: "Hero71",
      components: [
        { type_id: "editor.Name", values: { name: "Hero71" } },
        {
          type_id: "editor.Transform2D",
          values: {
            translation: { x: 12, y: 34 },
            rotation: 0,
            scale: { x: 1, y: 1 },
          },
        },
        { type_id: "mystery.Bar", values: { baz: 1 } },
      ],
    },
    {
      id: "t71-sidekick",
      name: "Sidekick71",
      components: [{ type_id: "editor.Name", values: { name: "Sidekick71" } }],
    },
  ],
};

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.load_scene_json === "function" &&
      typeof (window as any).__editorTest__.export_code === "function" &&
      typeof (window as any).__editorTest__.get_scene_snapshot === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

async function dismissOnboarding(page: Page): Promise<void> {
  // The onboarding banner overlays the lower viewport and intercepts
  // pointer events over the export modal's warning buttons.
  const dismiss = page.locator('[data-testid="onboarding-dismiss-btn"]');
  if (await dismiss.isVisible().catch(() => false)) {
    await dismiss.click().catch(() => undefined);
  }
}

/**
 * Assert the export dialog really holds initial focus. The File
 * menu's hover-open timer can fire its deferred focus-to-first-item
 * after the dialog mounts and steal focus back; re-focus the dialog
 * frame until it holds, then assert (TASK-42 focusMenuItem precedent).
 */
async function expectExportDialogFocused(page: Page): Promise<void> {
  const dialog = page.getByRole("dialog", { name: "Export Rust Code" });
  await expect(dialog).toBeVisible({ timeout: 10_000 });
  await expect
    .poll(
      async () => {
        await dialog.focus();
        return dialog.evaluate((el) => document.activeElement === el);
      },
      { timeout: 10_000 },
    )
    .toBe(true);
  await expect(dialog).toBeFocused({ timeout: 10_000 });
}

async function openExport(page: Page): Promise<void> {
  // TASK-72: dismiss before opening — once the (now centered,
  // fullscreen-overlay) modal is up, the banner sits under the
  // overlay and its Dismiss button is unreachable (click retries
  // for minutes). Dismissing here keeps every later call a no-op.
  await dismissOnboarding(page);
  const exportBtn = page.locator('[data-testid="export-rs-btn"]');
  // Ensure the File menu is open: the trigger is a toggle and
  // hovering it schedules an open after 200ms (MenuDropdown), so a
  // blind click can toggle it closed on slow runners — leaving the
  // export item unreachable until the 600s test timeout. Click the
  // trigger only while the item is not visible.
  await expect
    .poll(
      async () => {
        if (await exportBtn.isVisible()) return true;
        await page
          .locator('[data-testid="menu-file"] .menu-trigger')
          .click({ timeout: 5_000 })
          .catch(() => undefined);
        return exportBtn.isVisible();
      },
      { timeout: 30_000 },
    )
    .toBe(true);
  await exportBtn.click({ timeout: 15_000 });
  await expect(page.locator('[data-testid="export-rs-modal"]')).toBeVisible({
    timeout: 10_000,
  });
  // Initial focus lands on the dialog frame before any keyboard use.
  await expectExportDialogFocused(page);
  const sourceLocator = page.locator('[data-testid="export-rs-source"]');
  await expect(sourceLocator).toBeVisible();
  await expect
    .poll(async () => sourceLocator.inputValue(), { timeout: 15_000 })
    .toContain("Hero71");
}

test.describe("TASK-71 export dialog accessibility and navigation", () => {
  test("dialog semantics, warning counter, warning click selects the entity, Escape and Close close", async ({
    page,
  }) => {
    test.setTimeout(600_000);

    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await boot(page);

    await page.evaluate(
      (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      SCENE,
    );

    // ── AC1: accessible dialog ──────────────────────────────────────
    await openExport(page);
    const dialog = page.getByRole("dialog", { name: "Export Rust Code" });
    await expect(dialog).toBeVisible();
    await expect(dialog).toHaveAttribute("aria-modal", "true");
    await expect(dialog).toHaveAttribute("aria-labelledby", "export-rs-title");

    // ── AC3: counter visible before Download ────────────────────────
    const warningsBox = page.locator('[data-testid="export-rs-warnings"]');
    await expect(warningsBox).toBeVisible();
    await expect(warningsBox).toContainText("1 warning");
    const downloadBtn = page.locator('[data-testid="export-rs-download-btn"]');
    await expect(downloadBtn).toBeVisible();
    const counterBeforeDownload = await page.evaluate(() => {
      const w = document.querySelector('[data-testid="export-rs-warnings"]');
      const d = document.querySelector(
        '[data-testid="export-rs-download-btn"]',
      );
      if (!w || !d) return false;
      return Boolean(
        w.compareDocumentPosition(d) & Node.DOCUMENT_POSITION_FOLLOWING,
      );
    });
    expect(counterBeforeDownload).toBe(true);

    // ── AC2: click the warning → modal closes, entity selected ─────
    const navigateBtn = page.locator(
      '[data-testid="export-rs-warning-navigate"][data-entity-stable-id="t71-hero"]',
    );
    await expect(navigateBtn).toBeVisible();
    await expect(navigateBtn).toContainText("mystery.Bar");
    await dismissOnboarding(page);
    await navigateBtn.click({ timeout: 15_000 });

    await expect(page.locator('[data-testid="export-rs-modal"]')).toHaveCount(
      0,
    );
    await expect(
      page.locator('[data-testid="hierarchy-entity-t71-hero"]'),
    ).toBeVisible({ timeout: 15_000 });
    await expect(
      page.locator('[data-testid="hierarchy-entity-t71-hero"]'),
    ).toHaveAttribute("aria-selected", "true", { timeout: 15_000 });
    await expect(
      page.locator('[data-testid="entity-name-t71-hero"]'),
    ).toHaveValue("Hero71", { timeout: 15_000 });

    // ── AC1: reopen and Escape closes ───────────────────────────────
    await openExport(page);
    await expect(
      page.getByRole("dialog", { name: "Export Rust Code" }),
    ).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.locator('[data-testid="export-rs-modal"]')).toHaveCount(
      0,
    );

    // ── AC1: reopen and Close (with testid) closes ──────────────────
    await openExport(page);
    const closeBtn = page.locator('[data-testid="export-rs-close-btn"]');
    await expect(closeBtn).toBeVisible();
    await closeBtn.click();
    await expect(page.locator('[data-testid="export-rs-modal"]')).toHaveCount(
      0,
    );

    expect(pageErrors).toEqual([]);
  });
});
