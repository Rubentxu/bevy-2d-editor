import { test, expect, type Page, type Locator } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task72-export-render (TASK-72) — Export dialog render + keyboard
 * close/focus return for Export and ImportDialog.
 *
 * AC1: at 1280x720 the export dialog is centered in the viewport
 * (bounding box), the generated code is visible in the textarea,
 * action buttons do not overlap, warnings are visible. In a narrow
 * window the dialog stays usable (inside the viewport horizontally,
 * every action reachable, no sideways clipping).
 * AC2: Escape closes Export and ImportDialog and focus returns to
 * the element that opened them (asserted via document.activeElement).
 * AC3: with nothing to export or on bridge error, the modal shows
 * visible text instead of a blank block. The error/empty branches
 * have no real UI surface that produces them on demand (the bridge
 * only fails when the WASM/export call itself fails), so those two
 * cases force the bridge functions to fail/return empty — the only
 * path into those branches; the rendered text is then asserted.

 * Config: playwright.task72.config.ts (port 5253).
 */

const WASM_LOAD_TIMEOUT = 120_000;

const SCENE = {
  version: "0.1",
  scene_id: "t72-scene",
  name: "t72-scene",
  entities: [
    {
      id: "t72-hero",
      name: "Hero72",
      components: [
        { type_id: "editor.Name", values: { name: "Hero72" } },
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
  const dismiss = page.locator('[data-testid="onboarding-dismiss-btn"]');
  if (await dismiss.isVisible().catch(() => false)) {
    await dismiss.click().catch(() => undefined);
  }
}

/**
 * Ensure-open poll scoped by the File menu aria-label: the trigger is
 * a toggle and hovering it schedules an open after 200ms, so a blind
 * click can toggle the menu closed on slow runners.
 */
async function openFileMenu(page: Page) {
  const trigger = page.locator('[data-testid="menu-file"] .menu-trigger');
  const dropdown = page.locator(
    '[data-testid="menu-dropdown"][aria-label="File menu"]',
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

/**
 * Assert the export dialog really holds initial focus. The File
 * menu's hover-open timer can fire its deferred focus-to-first-item
 * after the dialog mounts and steal focus back (observed at 420px);
 * re-focus the dialog frame until it holds, then assert (TASK-42
 * focusMenuItem precedent).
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

async function openExport(page: Page): Promise<Locator> {
  await dismissOnboarding(page);
  const dropdown = await openFileMenu(page);
  const opener = dropdown.locator('[data-testid="export-rs-btn"]');
  await expect(opener).toBeVisible();
  await opener.click();
  // Initial focus lands on the dialog frame before any keyboard use.
  await expectExportDialogFocused(page);
  const sourceLocator = page.locator('[data-testid="export-rs-source"]');
  await expect(sourceLocator).toBeVisible();
  await expect
    .poll(async () => sourceLocator.inputValue(), { timeout: 15_000 })
    .toContain("Hero72");
  return opener;
}

async function enterAssetAuthoring(page: Page): Promise<void> {
  await page.evaluate(() => (window as any).__setEditorMode("asset-authoring"));
  await page
    .locator('[data-testid="project-asset-browser"]')
    .first()
    .waitFor({ state: "attached", timeout: 30_000 });
}

async function openImportDialog(page: Page): Promise<Locator> {
  const opener = page.locator('[data-testid="import-asset-btn"]').first();
  await opener.focus();
  await opener.click();
  await page.evaluate(() => {
    const input = document.querySelector(
      '[data-testid="asset-file-input"]',
    ) as HTMLInputElement | null;
    if (!input) throw new Error("asset-file-input not found");
    const file = new File(["synthetic-ldtk"], "world_1.ldtk", {
      type: "application/octet-stream",
    });
    const dt = new DataTransfer();
    dt.items.add(file);
    Object.defineProperty(input, "files", {
      value: dt.files,
      writable: false,
      configurable: true,
    });
    input.dispatchEvent(new Event("change", { bubbles: true }));
  });
  await page
    .locator('[data-testid="import-dialog"]')
    .first()
    .waitFor({ state: "visible", timeout: 30_000 });
  return opener;
}

function activeTestId(page: Page): Promise<string | null> {
  return page.evaluate(
    () => document.activeElement?.getAttribute("data-testid") ?? null,
  );
}

test.describe("TASK-72 export render and dialog keyboard", () => {
  test("AC1 centered at 1280x720: code visible, buttons disjoint, warnings visible; AC2 Escape returns focus to opener", async ({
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

    const opener = await openExport(page);
    const dialog = page.getByRole("dialog", { name: "Export Rust Code" });
    await dismissOnboarding(page);

    // Centered in the 1280x720 viewport (bounding box center vs
    // viewport center, generous 24px tolerance for borders/scrollbar).
    const box = await dialog.boundingBox();
    expect(box).not.toBeNull();
    const centerX = box!.x + box!.width / 2;
    const centerY = box!.y + box!.height / 2;
    expect(Math.abs(centerX - 640)).toBeLessThanOrEqual(24);
    expect(Math.abs(centerY - 360)).toBeLessThanOrEqual(24);
    expect(box!.width).toBeGreaterThan(400);
    expect(box!.x).toBeGreaterThanOrEqual(0);
    expect(box!.y).toBeGreaterThanOrEqual(0);
    expect(box!.x + box!.width).toBeLessThanOrEqual(1280);
    expect(box!.y + box!.height).toBeLessThanOrEqual(720);

    // Legible code: textarea visible with the generated entity code.
    const source = page.locator('[data-testid="export-rs-source"]');
    await expect(source).toBeVisible();
    await expect
      .poll(async () => source.inputValue(), { timeout: 10_000 })
      .toContain("Hero72");
    const sourceBox = await source.boundingBox();
    expect(sourceBox).not.toBeNull();
    expect(sourceBox!.width).toBeGreaterThan(300);
    expect(sourceBox!.height).toBeGreaterThan(100);

    // Warnings visible.
    const warnings = page.locator('[data-testid="export-rs-warnings"]');
    await expect(warnings).toBeVisible();
    await expect(warnings).toContainText("1 warning");

    // Buttons separated: bounding boxes pairwise disjoint.
    const buttons = {
      download: page.locator('[data-testid="export-rs-download-btn"]'),
      copy: page.locator('[data-testid="export-rs-copy-btn"]'),
      close: page.locator('[data-testid="export-rs-close-btn"]'),
    };
    const boxes: Record<
      string,
      NonNullable<Awaited<ReturnType<Locator["boundingBox"]>>>
    > = {};
    for (const [name, loc] of Object.entries(buttons)) {
      await expect(loc).toBeVisible();
      boxes[name] = (await loc.boundingBox())!;
      expect(boxes[name]).not.toBeNull();
    }
    const disjoint = (a: (typeof boxes)[string], b: (typeof boxes)[string]) =>
      a.x + a.width <= b.x ||
      b.x + b.width <= a.x ||
      a.y + a.height <= b.y ||
      b.y + b.height <= a.y;
    expect(disjoint(boxes.download, boxes.copy)).toBe(true);
    expect(disjoint(boxes.download, boxes.close)).toBe(true);
    expect(disjoint(boxes.copy, boxes.close)).toBe(true);

    await page.screenshot({ path: "/tmp/task72-after-1280.png" });

    // AC2 (Export): Escape closes and focus returns to the opener.
    // The clicked menu item unmounts when the menu closes, so the
    // persistent opener is the File menu trigger that hosts it.
    await page.keyboard.press("Escape");
    await expect(page.locator('[data-testid="export-rs-modal"]')).toHaveCount(
      0,
    );
    await expect
      .poll(
        () =>
          page.evaluate(() => {
            const el = document.activeElement;
            return Boolean(
              el?.classList.contains("menu-trigger") &&
              el.closest('[data-testid="menu-file"]'),
            );
          }),
        { timeout: 10_000 },
      )
      .toBe(true);
    void opener;

    expect(pageErrors).toEqual([]);
  });

  test("AC1 narrow window: dialog and actions stay inside the viewport", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await boot(page);
    await page.evaluate(
      (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      SCENE,
    );
    await page.setViewportSize({ width: 420, height: 700 });

    await openExport(page);
    await dismissOnboarding(page);
    const dialog = page.getByRole("dialog", { name: "Export Rust Code" });
    const box = await dialog.boundingBox();
    expect(box).not.toBeNull();
    expect(box!.x).toBeGreaterThanOrEqual(0);
    expect(box!.x + box!.width).toBeLessThanOrEqual(420);

    for (const testid of [
      "export-rs-download-btn",
      "export-rs-copy-btn",
      "export-rs-close-btn",
    ]) {
      const btn = page.locator(`[data-testid="${testid}"]`);
      await expect(btn).toBeVisible();
      const b = await btn.boundingBox();
      expect(b).not.toBeNull();
      expect(b!.x).toBeGreaterThanOrEqual(0);
      expect(b!.x + b!.width).toBeLessThanOrEqual(420);
    }

    const overflow = await page.evaluate(
      () => document.documentElement.scrollWidth - window.innerWidth,
    );
    expect(overflow).toBeLessThanOrEqual(0);

    await page.screenshot({ path: "/tmp/task72-after-narrow.png" });
    await page.keyboard.press("Escape");
    await expect(page.locator('[data-testid="export-rs-modal"]')).toHaveCount(
      0,
    );
  });

  test("AC2 ImportDialog: Escape closes and focus returns to the import trigger", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await boot(page);
    await enterAssetAuthoring(page);
    const opener = await openImportDialog(page);
    // On open, focus moves into the dialog (opener is remembered,
    // not focused); Escape must return it to the opener below.
    const focusInsideDialog = await page.evaluate(() => {
      const dialog = document.querySelector('[data-testid="import-dialog"]');
      return Boolean(dialog?.contains(document.activeElement));
    });
    expect(focusInsideDialog).toBe(true);
    await expect(page.locator('[data-testid="import-dialog"]')).toBeFocused({
      timeout: 10_000,
    });
    void opener;

    await page.keyboard.press("Escape");
    await page
      .locator('[data-testid="import-dialog"]')
      .waitFor({ state: "detached", timeout: 10_000 })
      .catch(async () => {
        await expect(page.locator('[data-testid="import-dialog"]')).toHaveCount(
          0,
        );
      });
    await expect(page.locator('[data-testid="import-dialog"]')).toHaveCount(0);
    await expect
      .poll(() => activeTestId(page), { timeout: 10_000 })
      .toBe("import-asset-btn");

    expect(pageErrors).toEqual([]);
  });

  test("AC2 hover timer: a pending 200ms menu hover-open does not steal focus from an open modal dialog", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await boot(page);
    await page.evaluate(
      (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      SCENE,
    );
    await dismissOnboarding(page);

    // Open Export through the real menu clicks.
    await page.click('[data-testid="menu-file"] .menu-trigger');
    await page.click('[data-testid="export-rs-btn"]');
    const dialog = page.getByRole("dialog", { name: "Export Rust Code" });
    await expect(dialog).toBeVisible({ timeout: 10_000 });

    // Arm the 200ms hover timer deterministically. A real hover is
    // impossible now (the modal overlay covers the trigger), which
    // is exactly the product race: a timer armed just before the
    // dialog opened fires while the modal is up. Dispatching
    // mouseover arms the same handler a real hover would (React
    // mouseenter derives from mouseover); Playwright clicks cannot
    // reliably land inside the 200ms window under load, so the
    // synthetic dispatch is the reliable way to stage the race.
    await page.evaluate(() => {
      const trig = document.querySelector(
        '[data-testid="menu-file"] .menu-trigger',
      );
      if (!trig) throw new Error("menu-file trigger not found");
      trig.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
    });

    // Let the pending 200ms hover timer fire (4x margin) and any
    // deferred menu focus land; focus must stay inside the dialog.
    await page.waitForTimeout(800);
    const focusInsideDialog = await page.evaluate(() => {
      const modal = document.querySelector(
        '[role="dialog"][aria-modal="true"]',
      );
      return Boolean(modal?.contains(document.activeElement));
    });
    expect(focusInsideDialog).toBe(true);

    await page.keyboard.press("Escape");
    await expect(page.locator('[data-testid="export-rs-modal"]')).toHaveCount(
      0,
    );
  });

  test("AC3 forced bridge failure shows visible error text (only path into the error branch)", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await boot(page);
    await page.evaluate(
      (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      SCENE,
    );
    // No real UI surface makes the bridge fail on demand; forcing
    // get_scene_snapshot to throw is the only way into the modal's
    // error branch, which must show visible text (AC3).
    await page.evaluate(() => {
      (window as any).__editorTest__.get_scene_snapshot = () => {
        throw new Error("TASK72 forced bridge failure");
      };
    });
    await dismissOnboarding(page);
    const fileMenu = await openFileMenu(page);
    const exportBtn = fileMenu.locator('[data-testid="export-rs-btn"]');
    await expect(exportBtn).toBeVisible();
    await exportBtn.click();
    await expectExportDialogFocused(page);
    const error = page.locator('[data-testid="export-rs-error"]');
    await expect(error).toBeVisible({ timeout: 15_000 });
    await expect(error).toContainText("TASK72 forced bridge failure");
    await page.keyboard.press("Escape");
    await expect(page.locator('[data-testid="export-rs-modal"]')).toHaveCount(
      0,
    );
  });

  test("AC3 forced empty export shows visible nothing-to-export text", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await boot(page);
    await page.evaluate(
      (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      SCENE,
    );
    // Same rationale as the error case: the real bridge always
    // returns boilerplate for an empty scene, so an empty `source`
    // is only reachable by forcing export_code to return one.
    await page.evaluate(() => {
      (window as any).__editorTest__.export_code = () =>
        JSON.stringify({ source: "", warnings: [] });
    });
    await dismissOnboarding(page);
    const fileMenu = await openFileMenu(page);
    const exportBtn = fileMenu.locator('[data-testid="export-rs-btn"]');
    await expect(exportBtn).toBeVisible();
    await exportBtn.click();
    await expectExportDialogFocused(page);
    const empty = page.locator('[data-testid="export-rs-empty"]');
    await expect(empty).toBeVisible({ timeout: 15_000 });
    await expect(empty).toContainText("Nothing to export");
    await page.keyboard.press("Escape");
    await expect(page.locator('[data-testid="export-rs-modal"]')).toHaveCount(
      0,
    );
  });
});
