import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task343-problems-validation-link (TASK-343) — ProblemsTab must never
 * show the clean message after a failed validation load, and each
 * problem must link to its own Validation Center detail.
 *
 * Paths covered against the real GUI:
 * - Clean: WASM sources forced empty (post-boot `defineProperty` stubs,
 *   the scene-component-authoring.spec.ts pattern — an init-script stub
 *   would be clobbered by engine-bridge) -> "No problems found." only
 *   after a successful load.
 * - One-shot link: a schema-registry issue (JS-side queue) lists in
 *   Problems; clicking it opens the Validation Center detail for that
 *   same issue. The center's own fetch cannot re-read the drained
 *   registry, so the detail comes from the focus-event snapshot.
 * - Re-fetchable link: a ghost Sprite2D asset produces
 *   `sprite_image_not_found` in both panels from the same bridge
 *   getters; clicking the problem selects that exact row in the center.
 * - Failure: `get_validation_issues_wasm` replaced (after boot) with a
 *   throwing stub — the gateway bridge is a live `window` view
 *   (`readBridge()`), so the substitution reaches `callBridge`. The
 *   Problems panel must show the error + Retry and never the clean
 *   message; the Validation Center shows its error too; restoring the
 *   real binding and retrying clears the error state.
 *
 * Config: playwright.task343.config.ts (port 53143).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const FORCED_ERROR = "TASK-343 forced validation failure";
const SEEDED_CODE = "task343_seeded_issue";
const SEEDED_MESSAGE = "TASK-343 seeded validation issue for Problems link";
const GHOST_ASSET = "t343-ghost.png";
const GHOST_ISSUE_ID = `sprite-image-${GHOST_ASSET}`;

const T0 = Date.now();
function log343(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(
    `TASK343[${((Date.now() - T0) / 1000).toFixed(1)}s:${name}] ` +
      JSON.stringify(data),
  );
}

async function bootToEditor(page: Page): Promise<void> {
  for (let i = 0; i < 2; i++) {
    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  }
  await page.waitForFunction(
    () =>
      typeof (window as any).get_validation_issues_wasm === "function" &&
      typeof (window as any).__registerSchemaIssue === "function" &&
      typeof (window as any).__openValidationCenter === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1500);
}

async function openProblemsTab(page: Page) {
  const tab = page.locator('[data-testid="bottom-dock-tab-problems"]');
  await expect(tab).toBeVisible({ timeout: 30_000 });
  await tab.click({ timeout: 30_000 });
  const panel = page.locator('[data-testid="bottom-tabpanel-problems"]');
  await expect(panel).toBeVisible({ timeout: 30_000 });
  return panel;
}

/** Replace a window bridge binding after boot (live gateway view). */
async function replaceBridge(
  page: Page,
  name: string,
  body: string,
): Promise<void> {
  await page.evaluate(
    ([bridgeName, bridgeBody]) => {
      const w = window as any;
      Object.defineProperty(w, bridgeName, {
        configurable: true,
        value: new Function(bridgeBody),
      });
    },
    [name, body],
  );
}

async function forceEmptyValidationSources(page: Page): Promise<void> {
  for (const name of [
    "get_validation_issues_wasm",
    "get_sprite_image_diagnostics",
    "get_sprite_material_diagnostics",
    "get_texture_profile_diagnostics",
    "get_resync_reports",
    "list_scenes_extended",
  ]) {
    await replaceBridge(page, name, 'return "[]";');
  }
}

test.describe("TASK-343 ProblemsTab honesty + Validation Center link", () => {
  test("clean only after successful load; seeded issue lists and links to its detail", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootToEditor(page);
    await forceEmptyValidationSources(page);

    // Clean path: successful (stubbed-empty) load -> clean message.
    const panel = await openProblemsTab(page);
    await expect(panel).toContainText("No problems found.", {
      timeout: 30_000,
    });
    await expect(panel).toHaveCount(1);
    log343("clean-shown", { text: (await panel.textContent()) ?? "" });

    // Seed a one-shot schema-registry issue; remounting the panel
    // (tab switch) re-runs the base fetch that drains the registry.
    await page.evaluate(
      ([code, message]) => {
        (window as any).__registerSchemaIssue({
          severity: "error",
          category: "schema",
          domain: "code",
          code,
          message,
        });
      },
      [SEEDED_CODE, SEEDED_MESSAGE],
    );
    await page.locator('[data-testid="bottom-dock-tab-console"]').click();
    await page.waitForTimeout(300);
    await tabClickProblems(page);

    await expect(panel).toContainText(SEEDED_CODE, { timeout: 30_000 });
    await expect(panel).toContainText(SEEDED_MESSAGE);
    await expect(panel).not.toContainText("No problems found.");
    log343("seeded-listed", { text: (await panel.textContent()) ?? "" });

    // Link: the seeded problem opens its Validation Center detail.
    const link = panel.locator(`button[data-testid^="problems-issue-"]`, {
      hasText: SEEDED_MESSAGE,
    });
    await expect(link).toBeVisible();
    await link.click();
    const vc = page.locator('[data-testid="validation-center"]');
    await expect(vc).toBeVisible({ timeout: 15_000 });
    const detail = page.locator('[data-testid="vc-detail"]');
    await expect(detail).toBeVisible({ timeout: 15_000 });
    await expect(detail).toContainText(SEEDED_MESSAGE);
    await expect(page.locator(".vc-detail__code")).toHaveText(SEEDED_CODE);
    log343("seeded-detail", { text: (await detail.textContent()) ?? "" });

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });

  test("ghost sprite problem links by id to the selected Validation Center row", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootToEditor(page);

    await page.evaluate(
      (scene) => (window as any).load_scene_json(JSON.stringify(scene)),
      {
        version: "0.1",
        scene_id: "t343-scene",
        name: "t343-scene",
        entities: [
          {
            id: "t343-ghost",
            name: "Ghost343",
            components: [
              { type_id: "editor.Name", values: { name: "Ghost343" } },
              {
                type_id: "editor.Transform2D",
                values: {
                  translation: { x: 0, y: 0 },
                  rotation: 0,
                  scale: { x: 1, y: 1 },
                },
              },
              {
                type_id: "editor.Sprite2D",
                values: {
                  asset: GHOST_ASSET,
                  color: { r: 1, g: 1, b: 1, a: 1 },
                  anchor: "Center",
                },
              },
            ],
          },
        ],
      },
    );
    await page.waitForTimeout(2500);

    const panel = await openProblemsTab(page);
    await expect(panel).toContainText("sprite_image_not_found", {
      timeout: 30_000,
    });
    await expect(panel).toContainText(GHOST_ASSET);

    const link = page.locator(
      `[data-testid="problems-issue-${GHOST_ISSUE_ID}"]`,
    );
    await expect(link).toBeVisible({ timeout: 30_000 });
    await link.click();

    const vc = page.locator('[data-testid="validation-center"]');
    await expect(vc).toBeVisible({ timeout: 15_000 });
    const row = page.locator(`[data-testid="vc-issue-${GHOST_ISSUE_ID}"]`);
    await expect(row).toBeVisible({ timeout: 15_000 });
    await expect(row).toHaveClass(/vc-issue--selected/);
    const detail = page.locator('[data-testid="vc-detail"]');
    await expect(detail).toBeVisible({ timeout: 15_000 });
    await expect(detail).toContainText(GHOST_ASSET);
    await expect(page.locator(".vc-detail__code")).toHaveText(
      "sprite_image_not_found",
    );
    log343("ghost-detail", { text: (await detail.textContent()) ?? "" });

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });

  test("forced validation failure shows error + retry, never clean; retry recovers", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootToEditor(page);

    // Capture the real binding, then replace it with a throwing stub.
    const original = await page.evaluate(() => {
      const w = window as any;
      const real = w.get_validation_issues_wasm;
      w.__task343RealValidation = real;
      return typeof real;
    });
    expect(original).toBe("function");
    await replaceBridge(
      page,
      "get_validation_issues_wasm",
      `throw new Error(${JSON.stringify(FORCED_ERROR)});`,
    );

    const panel = await openProblemsTab(page);
    const errorBox = page.locator('[data-testid="problems-error"]');
    await expect(errorBox).toBeVisible({ timeout: 30_000 });
    await expect(errorBox).toContainText(FORCED_ERROR);
    await expect(panel).not.toContainText("No problems found.");
    const retryBtn = page.locator('[data-testid="problems-retry-btn"]');
    await expect(retryBtn).toBeVisible();
    await expect(retryBtn).toBeEnabled();
    log343("failure-shown", { text: (await errorBox.textContent()) ?? "" });

    // Retry while still failing: error must persist (not flip to clean).
    await retryBtn.click();
    await expect(errorBox).toBeVisible({ timeout: 30_000 });
    await expect(errorBox).toContainText(FORCED_ERROR);
    await expect(retryBtn).toBeEnabled({ timeout: 30_000 });
    await expect(panel).not.toContainText("No problems found.");

    // The Validation Center surfaces the same failure in its error slot.
    await page.evaluate(() => (window as any).__openValidationCenter());
    const vcError = page.locator('[data-testid="vc-error"]');
    await expect(vcError).toBeVisible({ timeout: 30_000 });
    await expect(vcError).toContainText(FORCED_ERROR);
    log343("vc-failure-shown", {
      text: (await vcError.textContent()) ?? "",
    });
    await page.locator('[data-testid="vc-close-btn"]').click();
    await page.waitForTimeout(300);

    // Restore the real binding; Retry must clear the error state.
    await page.evaluate(() => {
      const w = window as any;
      Object.defineProperty(w, "get_validation_issues_wasm", {
        configurable: true,
        value: w.__task343RealValidation,
      });
    });
    await retryBtn.click();
    await expect(errorBox).toHaveCount(0, { timeout: 30_000 });
    await expect(retryBtn).toHaveCount(0);
    log343("recovered", { text: (await panel.textContent()) ?? "" });

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});

async function tabClickProblems(page: Page): Promise<void> {
  const tab = page.locator('[data-testid="bottom-dock-tab-problems"]');
  await tab.click({ timeout: 30_000 });
  await expect(
    page.locator('[data-testid="bottom-tabpanel-problems"]'),
  ).toBeVisible({ timeout: 30_000 });
}
