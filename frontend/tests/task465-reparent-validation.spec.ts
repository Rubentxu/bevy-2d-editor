/**
 * TASK-465 — shared reparent-destination validation across gestures.
 *
 * Audit pinned in the harness header (task465-harness.tsx): before
 * this task, Space grab/drop (dropGrabbed, HierarchyPanel ~802)
 * called onReparent DIRECTLY, bypassing the projected-row gate that
 * drag/menu had in reparent() (~999). A keyboard drop from or onto a
 * synthetic projected row therefore SENT an intent the other
 * gestures suppressed. The fix routes all three gestures through
 * one gate (reparentDestValid/requestReparent): projected origin or
 * destination and self-drops are rejected pre-send with an inline
 * reason; descendant (cycle) destinations are real rows, pass the
 * gate, and stay Rust-owned (WouldCreateCycle seam error here,
 * real toast in task465-reparent-real.spec.ts).
 *
 * Scene padre/hijo/sobrino: p465 > c465 > g465, plus q465 root and
 * synthetic projected rows inst_h1_root > inst_h1_child.
 *
 * Run (own port 53165):
 *   ./node_modules/.bin/playwright test \
 *     tests/task465-reparent-validation.spec.ts \
 *     --config=playwright.task465.config.ts
 */
import { test, expect, type Page } from "@playwright/test";

const P = "p465";
const C = "c465";
const G = "g465";
const Q = "q465";
const SYNTH_CHILD = "inst_h1_child";

const INITIAL_SNAPSHOT = [
  { id: P, parent: null },
  { id: C, parent: P },
  { id: G, parent: C },
  { id: Q, parent: null },
];

function row(page: Page, id: string) {
  return page.locator(`[data-testid="hierarchy-entity-${id}"]`);
}

async function gotoHarness(page: Page): Promise<void> {
  await page.goto("/tests/task465-harness.html");
  await expect(page.locator('[data-testid="hierarchy-panel"]')).toBeVisible();
  await expect(row(page, G)).toBeVisible();
  // Synthetic projected rows materialize async via the bridge stub.
  await expect(row(page, SYNTH_CHILD)).toBeVisible({ timeout: 10_000 });
}

async function focusRow(page: Page, id: string): Promise<void> {
  await row(page, id).focus();
  await expect(row(page, id)).toBeFocused();
}

async function activeTestId(page: Page): Promise<string | null> {
  return page.evaluate(() =>
    document.activeElement?.getAttribute("data-testid"),
  );
}

async function expectFocused(page: Page, id: string): Promise<void> {
  await expect.poll(() => activeTestId(page)).toBe(`hierarchy-entity-${id}`);
}

async function sends(page: Page): Promise<Array<[string, string | null]>> {
  return page.evaluate(() => (window as any).__task465.reparentLog);
}

async function seamErrors(page: Page): Promise<string[]> {
  return page.evaluate(() => (window as any).__task465.errors);
}

async function snapshot(
  page: Page,
): Promise<Array<{ id: string; parent: string | null }>> {
  return page.evaluate(() => (window as any).__task465.snapshot());
}

async function expectSnapshot(
  page: Page,
  expected: Array<{ id: string; parent: string | null }>,
): Promise<void> {
  await expect
    .poll(() => snapshot(page), { timeout: 10_000 })
    .toEqual(expected);
}

async function fireDragAndDrop(
  page: Page,
  sourceId: string,
  targetId: string,
): Promise<void> {
  await row(page, sourceId).dispatchEvent("dragstart");
  await page.waitForFunction(
    (sel: string) =>
      document.querySelector(sel)?.classList.contains("dragging"),
    `[data-testid="hierarchy-entity-${sourceId}"]`,
    { timeout: 5_000 },
  );
  await row(page, targetId).dispatchEvent("dragover");
  await row(page, targetId).dispatchEvent("drop");
  await row(page, sourceId).dispatchEvent("dragend");
}

async function expectRejection(page: Page, text: string): Promise<void> {
  const alert = page.locator('[data-testid="hierarchy-reparent-rejected"]');
  await expect(alert).toBeVisible({ timeout: 5_000 });
  await expect(alert).toContainText(text);
}

test.describe(
  "TASK-465 shared reparent validation (harness)",
  { tag: ["@domain"] },
  () => {
    // ── Space/keyboard gesture ──────────────────────────────────────────

    test("keyboard: projected destination rejected with zero sends, grab+focus kept", async ({
      page,
    }) => {
      await gotoHarness(page);
      await focusRow(page, C);
      await page.keyboard.press("Space"); // grab C
      await expect(
        page.locator('[data-testid="hierarchy-grab-status"]'),
      ).toBeVisible();

      await focusRow(page, SYNTH_CHILD);
      await page.keyboard.press("Space"); // drop onto projected row

      expect(await sends(page)).toEqual([]);
      await expectRejection(page, "Synthetic Child");
      await expectRejection(page, "read-only");
      // AC2 local path: grab and DOM focus survive the rejection.
      await expect(
        page.locator('[data-testid="hierarchy-grab-status"]'),
      ).toBeVisible();
      await expect(row(page, C)).toHaveClass(/keyboard-grabbed/);
      await expectFocused(page, SYNTH_CHILD);
      await expectSnapshot(page, INITIAL_SNAPSHOT);

      // The kept grab still works: drop on a real row sends once.
      await focusRow(page, Q);
      await page.keyboard.press("Space");
      expect(await sends(page)).toEqual([[C, Q]]);
      await page.keyboard.press("Escape");
    });

    test("keyboard: projected origin rejected with zero sends", async ({
      page,
    }) => {
      await gotoHarness(page);
      await focusRow(page, SYNTH_CHILD);
      await page.keyboard.press("Space"); // grab projected row
      await focusRow(page, Q);
      await page.keyboard.press("Space"); // drop on a real row

      expect(await sends(page)).toEqual([]);
      await expectRejection(page, "Synthetic Child");
      await expectSnapshot(page, INITIAL_SNAPSHOT);
      await page.keyboard.press("Escape");
      await expect(
        page.locator('[data-testid="hierarchy-reparent-rejected"]'),
      ).toHaveCount(0);
    });

    test("keyboard: descendant drop sends, seam rejects cycle with cause, tree+focus kept", async ({
      page,
    }) => {
      await gotoHarness(page);
      await focusRow(page, P);
      await page.keyboard.press("Space"); // grab parent
      await focusRow(page, G); // grandchild = descendant
      await page.keyboard.press("Space");

      // Real destination row: gate passes, Rust seam is the authority.
      expect(await sends(page)).toEqual([[P, G]]);
      expect(await seamErrors(page)).toEqual([
        `Reparent failed: WouldCreateCycle: ${P}`,
      ]);
      await expectSnapshot(page, INITIAL_SNAPSHOT);
      await expect(
        page.locator('[data-testid="hierarchy-grab-status"]'),
      ).toHaveCount(0);
      await expectFocused(page, G);
    });

    test("keyboard: valid drop moves; undo restores parent and order", async ({
      page,
    }) => {
      await gotoHarness(page);
      await expectSnapshot(page, INITIAL_SNAPSHOT);

      await focusRow(page, C);
      await page.keyboard.press("Space");
      await focusRow(page, Q);
      await page.keyboard.press("Space");

      expect(await sends(page)).toEqual([[C, Q]]);
      await expectSnapshot(page, [
        { id: P, parent: null },
        { id: C, parent: Q },
        { id: G, parent: C },
        { id: Q, parent: null },
      ]);

      await page.evaluate(() => (window as any).__task465.undo());
      await expectSnapshot(page, INITIAL_SNAPSHOT);
    });

    // ── HTML5 drag gesture ──────────────────────────────────────────────

    test("drag: projected destination rejected with zero sends", async ({
      page,
    }) => {
      await gotoHarness(page);
      await fireDragAndDrop(page, C, SYNTH_CHILD);

      expect(await sends(page)).toEqual([]);
      await expectRejection(page, "Synthetic Child");
      await expectSnapshot(page, INITIAL_SNAPSHOT);
    });

    test("drag: projected origin rejected with zero sends", async ({
      page,
    }) => {
      await gotoHarness(page);
      await fireDragAndDrop(page, SYNTH_CHILD, Q);

      expect(await sends(page)).toEqual([]);
      await expectRejection(page, "Synthetic Child");
      await expectSnapshot(page, INITIAL_SNAPSHOT);
    });

    test("drag: self-drop rejected with zero sends", async ({ page }) => {
      await gotoHarness(page);
      await fireDragAndDrop(page, C, C);

      expect(await sends(page)).toEqual([]);
      await expectRejection(page, "under itself");
      await expectSnapshot(page, INITIAL_SNAPSHOT);
    });

    test("drag: descendant drop sends, seam rejects cycle with cause, tree unchanged", async ({
      page,
    }) => {
      await gotoHarness(page);
      await fireDragAndDrop(page, P, G);

      expect(await sends(page)).toEqual([[P, G]]);
      expect(await seamErrors(page)).toEqual([
        `Reparent failed: WouldCreateCycle: ${P}`,
      ]);
      await expectSnapshot(page, INITIAL_SNAPSHOT);
    });

    test("drag: valid drop moves; undo restores parent and order", async ({
      page,
    }) => {
      await gotoHarness(page);
      await fireDragAndDrop(page, C, Q);

      expect(await sends(page)).toEqual([[C, Q]]);
      await expectSnapshot(page, [
        { id: P, parent: null },
        { id: C, parent: Q },
        { id: G, parent: C },
        { id: Q, parent: null },
      ]);

      await page.evaluate(() => (window as any).__task465.undo());
      await expectSnapshot(page, INITIAL_SNAPSHOT);
    });

    // ── Context-menu gesture ────────────────────────────────────────────
    // The menu only ever targets the scene root (null), which cannot
    // create a cycle and is validated by the same gate; projected
    // targets never get the entry (scene-only lookup).

    test("menu: projected row gets no move-to-root entry", async ({ page }) => {
      await gotoHarness(page);
      await row(page, SYNTH_CHILD).click({ button: "right" });
      await expect(
        page.locator('[data-testid="hierarchy-context-menu"]'),
      ).toBeVisible({ timeout: 5_000 });
      await expect(
        page.locator('[data-testid="hierarchy-context-move-root-btn"]'),
      ).toHaveCount(0);
      expect(await sends(page)).toEqual([]);
      await page.keyboard.press("Escape");
    });

    test("menu: move to root sends; undo restores parent and order", async ({
      page,
    }) => {
      await gotoHarness(page);
      await expectSnapshot(page, INITIAL_SNAPSHOT);

      await row(page, C).click({ button: "right" });
      await expect(
        page.locator('[data-testid="hierarchy-context-menu"]'),
      ).toBeVisible({ timeout: 5_000 });
      await page
        .locator('[data-testid="hierarchy-context-move-root-btn"]')
        .click();

      expect(await sends(page)).toEqual([[C, null]]);
      await expectSnapshot(page, [
        { id: P, parent: null },
        { id: C, parent: null },
        { id: G, parent: C },
        { id: Q, parent: null },
      ]);

      await page.evaluate(() => (window as any).__task465.undo());
      await expectSnapshot(page, INITIAL_SNAPSHOT);
    });
  },
);
