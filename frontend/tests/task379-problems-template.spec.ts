import { test, expect, type Page } from "@playwright/test";
import * as fs from "fs";
import * as os from "os";
import * as path from "path";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task379-problems-template (TASK-379) — the first entity must not
 * be born with a permanent Problems warning:
 *
 *  1. Add Entity (TASK-358 template: Transform2D + Sprite2D with
 *     empty asset) leaves ZERO warning-severity issues in the
 *     WASM validation poll. The empty asset is the supported
 *     color-only sprite state, so it surfaces as one Info advisory
 *     whose message declares the color-only decision — visible in
 *     the Problems panel's Info group, with no Warnings group.
 *     (The dock badge keeps counting every listed issue, Info
 *     included, per the TASK-341 badge==listed invariant; the
 *     criterion here is zero *warnings* on the happy path.)
 *  2. Assigning a real image (imported 1x1 PNG) removes the
 *     advisory entirely; clearing the asset again brings the
 *     color-only advisory back. The rule is reclassified, not
 *     silenced (a genuinely broken sprite — missing color — still
 *     warns; pinned by the Rust focal tests).
 *
 * Screenshots go to $TASK379_OUT (default <tmpdir>/ux-fix-379).
 * Config: playwright.task379.config.ts (port 53179).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const OUT = process.env.TASK379_OUT ?? path.join(os.tmpdir(), "ux-fix-379");

async function shot(page: Page, name: string): Promise<void> {
  fs.mkdirSync(OUT, { recursive: true });
  await page.screenshot({ path: path.join(OUT, `${name}.png`) });
}

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.get_scene_snapshot === "function" &&
      typeof (window as any).__editorTest__.get_validation_issues_wasm === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

async function snapshotEntities(page: Page): Promise<any[]> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_scene_snapshot?.();
    const doc = typeof raw === "string" ? JSON.parse(raw) : raw;
    return doc?.entities ?? [];
  });
}

interface WasmIssue {
  severity: string;
  code: string;
  message: string;
}

/** Sprite2D export issues straight from the WASM validation poll. */
async function spriteIssues(page: Page): Promise<WasmIssue[]> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_validation_issues_wasm();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    return (parsed as any[]).filter(
      (i) => i.code === "editor.Sprite2D" && i.category === "export",
    );
  });
}

async function openProblems(page: Page) {
  await page.locator('[data-testid="bottom-dock-tab-problems"]').click();
  const panel = page.locator('[data-testid="bottom-tabpanel-problems"]');
  await expect(panel).toBeVisible({ timeout: 30_000 });
  return panel;
}

/** Severity group headings currently rendered ("Errors"/"Warnings"/"Info"). */
async function problemGroups(page: Page): Promise<string[]> {
  return page.evaluate(() =>
    Array.from(
      document.querySelectorAll("#bottom-tabpanel-problems .problems-group h3"),
    ).map((h) => (h.textContent ?? "").trim()),
  );
}

test.describe("TASK-379 first entity is born without a Problems warning", () => {
  test.setTimeout(600_000);

  test("Add Entity: no warning (Info advisory only); cleared asset: advisory returns", async ({
    page,
  }) => {
    await boot(page);
    await expect
      .poll(() => snapshotEntities(page).then((e) => e.length), {
        timeout: 15_000,
      })
      .toBe(0);

    // 1) One click creates the template entity (empty sprite asset).
    const addBtn = page
      .locator(
        '[data-testid="add-entity-btn"], [data-testid="add-entity-btn-empty"]',
      )
      .first();
    await expect(addBtn).toBeVisible({ timeout: 15_000 });
    await addBtn.click();
    await expect
      .poll(async () => (await snapshotEntities(page)).length, {
        timeout: 15_000,
        message: "one entity created by the CTA",
      })
      .toBe(1);
    const sprite = (await snapshotEntities(page))[0].components.find(
      (c: any) => c.type_id === "editor.Sprite2D",
    );
    expect(sprite.values.asset).toBe("");

    // WASM poll: exactly one Sprite2D issue, severity info, zero warnings.
    await expect
      .poll(async () => spriteIssues(page), {
        timeout: 30_000,
        message: "color-only advisory reaches the validation poll",
      })
      .toHaveLength(1);
    const born = await spriteIssues(page);
    expect(born[0].severity).toBe("info");
    expect(born[0].message).toContain("color-only");

    // Inspector card honestly says no image is assigned (TASK-78).
    await expect(
      page.locator('[data-testid="sprite-no-image"]'),
    ).toBeVisible({ timeout: 15_000 });

    // Problems panel: Info advisory listed, no Warnings group at all.
    const panel = await openProblems(page);
    await expect(panel).toContainText("color-only", { timeout: 30_000 });
    await expect
      .poll(() => problemGroups(page), {
        timeout: 30_000,
        message: "severity groups settle",
      })
      .not.toEqual(expect.arrayContaining([expect.stringContaining("Warnings")]));
    await shot(page, "01-template-no-warning");

    // 2a) Import a real image: the asset resolves and the advisory
    // disappears from the WASM poll entirely.
    const assetInput = page.locator(
      '[data-testid="sprite-asset-text-input"]',
    );
    await expect(assetInput).toBeVisible({ timeout: 15_000 });
    const png1x1 = Buffer.from(
      "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4////fwAJ+wP9KobjigAAAABJRU5ErkJggg==",
      "base64",
    );
    await page.locator('[data-testid="sprite-asset-import-input"]').setInputFiles({
      name: "dot379.png",
      mimeType: "image/png",
      buffer: png1x1,
    });
    await expect
      .poll(async () => spriteIssues(page), {
        timeout: 30_000,
        message: "advisory gone once a real image is assigned",
      })
      .toHaveLength(0);
    await shot(page, "02-image-assigned-clean");

    // 2b) Clear the asset: the color-only advisory returns.
    await assetInput.fill("");
    await assetInput.press("Enter");
    await expect
      .poll(async () => spriteIssues(page), {
        timeout: 30_000,
        message: "advisory returns after clearing the asset",
      })
      .toHaveLength(1);
    // Base WASM issues refresh on panel mount: cycle tabs to remount.
    await page.locator('[data-testid="bottom-dock-tab-console"]').click();
    await page.locator('[data-testid="bottom-dock-tab-problems"]').click();
    await expect(panel).toContainText("color-only", { timeout: 30_000 });
    await expect
      .poll(() => problemGroups(page), {
        timeout: 30_000,
        message: "no Warnings group after clearing",
      })
      .not.toEqual(expect.arrayContaining([expect.stringContaining("Warnings")]));
    await expect
      .poll(() => problemGroups(page), {
        timeout: 30_000,
        message: "no Errors group after clearing a resolving image",
      })
      .not.toEqual(expect.arrayContaining([expect.stringContaining("Errors")]));

    const cleared = await spriteIssues(page);
    expect(cleared).toHaveLength(1);
    expect(cleared[0].severity).toBe("info");
    await shot(page, "03-cleared-advisory-returns");
  });
});
