import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-453 (E-018) — opening the official demo must leave Problems
 * without LogicBinding warnings:
 *
 *  1. The real GUI route (File -> "Open Demo-Plataformas Example",
 *     same as task148) loads the demo. The loaded snapshot really
 *     carries 3 `editor.LogicBinding` components (Player/Ground/Goal
 *     wiring from the QA evidence) — the assertion below is not
 *     vacuous.
 *  2. The WASM validation poll (`get_validation_issues_wasm`, the
 *     exact feed Problems renders) contains zero issues for
 *     `editor.LogicBinding` at any severity: the component is a
 *     registered builtin the exporter now accounts for, so it is
 *     not reported as unknown.
 *  3. The Problems panel itself shows no "Skipping unknown
 *     component" text.
 *
 * Config: playwright.task453.config.ts (own port 53153; the shared
 * dev server on :5173 is never reused). Needs a WASM build that
 * includes the TASK-453 exporter fix (`npm run build:wasm`).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const LOAD_TIMEOUT = 30_000;

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.get_scene_snapshot ===
        "function" &&
      typeof (window as any).__editorTest__.get_validation_issues_wasm ===
        "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

async function logicBindingCount(page: Page): Promise<number> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_scene_snapshot?.();
    const doc = typeof raw === "string" ? JSON.parse(raw) : raw;
    let n = 0;
    for (const e of doc?.entities ?? []) {
      for (const c of e.components ?? []) {
        if (c.type_id === "editor.LogicBinding") n += 1;
      }
    }
    return n;
  });
}

async function logicBindingIssues(page: Page): Promise<any[]> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_validation_issues_wasm();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    return (parsed as any[]).filter(
      (i) =>
        i.code === "editor.LogicBinding" ||
        String(i.message ?? "").includes("LogicBinding"),
    );
  });
}

test.describe("TASK-453 demo LogicBindings are not unknown components", () => {
  test.setTimeout(600_000);

  test("open demo: Problems has no LogicBinding warnings", async ({
    page,
  }) => {
    await boot(page);

    // Real GUI route to the official demo (task148).
    await page.locator('[data-testid="menu-file"] .menu-trigger').click();
    const menuItem = page.locator('[data-testid="open-demo-plataformas-btn"]');
    await expect(menuItem).toBeVisible({ timeout: LOAD_TIMEOUT });
    await menuItem.click();

    const panel = page.locator('[data-testid="hierarchy-panel"]');
    await expect(panel).toBeVisible({ timeout: LOAD_TIMEOUT });
    await expect(panel).toContainText("Player", { timeout: LOAD_TIMEOUT });

    // Non-vacuous: the loaded demo really has the 3 bindings of E-018.
    await expect
      .poll(() => logicBindingCount(page), {
        timeout: LOAD_TIMEOUT,
        message: "demo loaded with its 3 LogicBindings",
      })
      .toBe(3);

    // Validator poll: zero LogicBinding issues at any severity.
    await expect
      .poll(() => logicBindingIssues(page), {
        timeout: LOAD_TIMEOUT,
        message: "no LogicBinding issues in validation poll",
      })
      .toHaveLength(0);

    // Problems panel: no unknown-component noise for LogicBinding.
    await page.locator('[data-testid="bottom-dock-tab-problems"]').click();
    const problems = page.locator('[data-testid="bottom-tabpanel-problems"]');
    await expect(problems).toBeVisible({ timeout: LOAD_TIMEOUT });
    await expect(problems).not.toContainText("Skipping unknown component", {
      timeout: 5_000,
    });
    await expect(problems).not.toContainText("unknown component", {
      timeout: 5_000,
    });
  });
});
