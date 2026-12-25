/**
 * TASK-445 — verifiable, accessible reparenting probe (E-013).
 *
 * Real gesture characterization (verified in HierarchyPanel.tsx;
 * do not embellish):
 * - Mouse: HTML5 drag-and-drop on the WHOLE ROW. Every row renders
 *   with `draggable` and onDragStart/onDragOver/onDrop handlers;
 *   drop on a row reparents under that row, drop on the zone
 *   background reparents to the scene root. There is NO dedicated
 *   grab-handle element in this panel (the only "grab" cursor hits
 *   in src belong to the Dock panels, unrelated to hierarchy).
 *   The panel never writes a DataTransfer payload: the drag source
 *   is React `draggedId` state, so Playwright's real-mouse drag
 *   cannot synthesize this gesture reliably — the supported
 *   automation sequence is the dispatchEvent chain used by
 *   entity-drag-drop.spec.ts / task16 (dragstart → dragover →
 *   drop → dragend). Three failed mouse-drag attempts (course
 *   feedback E-013) therefore prove nothing about the product;
 *   this probe executes the supported gesture instead.
 * - Keyboard (TASK-30, pre-existing): Space grabs the focused
 *   row, arrows choose the new parent, Space drops, Shift+Space
 *   drops at the scene root, Escape cancels. Same onReparent
 *   intent as drag, same SceneApi envelope downstream.
 * - Context menu (TASK-445): right-click a parented row →
 *   "Move to scene root" — same reparent() path, no drag.
 * - Errors/cycles: the Rust processor rejects cycle-creating
 *   moves (WouldCreateCycle); useSceneHandlers.handleReparent
 *   surfaces `Reparent failed: …` as an error toast and the tree
 *   stays unchanged. No second API is introduced here.
 *
 * AC1: this probe (video off — see playwright.task445.config.ts)
 * executes the supported HTML5 gesture and verifies the semantic
 * parent/child result in the document snapshot.
 * AC2: keyboard grab/drop and the context-menu root move reparent
 * without dragging; the cycle attempt shows a visible error toast
 * and leaves the tree unchanged.
 * AC3: drag reparent + Undo restores the prior parent — the focal
 * reparent-and-undo proof against the real backend.
 *
 * Run (own port 53145; the shared :5173 dev server is untouched):
 *   ./node_modules/.bin/playwright test \
 *     tests/task445-reparent-probe.spec.ts \
 *     --config=playwright.task445.config.ts
 */
import { test, expect, type Page } from "@playwright/test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;
const P = "t445-p";
const C = "t445-c";
const Q = "t445-q";
const NAMES: Record<string, string> = {
  [P]: "T445 Parent",
  [C]: "T445 Child",
  [Q]: "T445 Other",
};

function row(page: Page, id: string) {
  return page.locator(`[data-testid="hierarchy-entity-${id}"]`);
}

async function loadScene(page: Page, sceneId: string): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.load_scene_json === "function" &&
      typeof (window as any).__editorTest__.dispatch_command === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.evaluate(
    ({ id, names }) =>
      (window as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: id,
          name: "TASK-445 probe",
          entities: [
            { id: "t445-p", name: names.p, parent: null, components: [] },
            { id: "t445-c", name: names.c, parent: "t445-p", components: [] },
            { id: "t445-q", name: names.q, parent: null, components: [] },
          ],
        }),
      ),
    { id: sceneId, names: { p: NAMES[P], c: NAMES[C], q: NAMES[Q] } },
  );
  await page.waitForTimeout(600);
  await expect(row(page, C)).toBeVisible({ timeout: 10_000 });
}

async function snapshotParent(
  page: Page,
  entityId: string,
): Promise<string | undefined> {
  return page.evaluate((id) => {
    const s = (window as any).__editorTest__.get_scene_snapshot?.();
    if (!s) return undefined;
    const entities = JSON.parse(s).entities;
    return entities.find((e: any) => e.id === id)?.parent;
  }, entityId);
}

async function expectParent(
  page: Page,
  entityId: string,
  expected: string | undefined,
): Promise<void> {
  await expect
    .poll(() => snapshotParent(page, entityId), { timeout: 10_000 })
    .toBe(expected);
}

/** Supported HTML5 gesture: dispatchEvent chain (see header). */
async function fireDragAndDrop(
  page: Page,
  sourceSelector: string,
  targetSelector: string,
): Promise<void> {
  await page.locator(sourceSelector).dispatchEvent("dragstart");
  await page.waitForFunction(
    (sel: string) =>
      document.querySelector(sel)?.classList.contains("dragging"),
    sourceSelector,
    { timeout: 5_000 },
  );
  await page.locator(targetSelector).dispatchEvent("dragover");
  await page.locator(targetSelector).dispatchEvent("drop");
  await page.locator(sourceSelector).dispatchEvent("dragend");
}

test.describe("TASK-445 reparenting probe", { tag: ["@domain"] }, () => {
  // ── Characterization guards (Node-only, no browser) ───────────────────
  // Pin the documented truth: whole-row HTML5 drag + Space grab/drop,
  // no grab-handle element, no DataTransfer payload invented by the
  // panel. If a future change adds a real handle, update the probe
  // header and these guards together.

  test("panel source matches the characterized gestures (no grab handle)", () => {
    const source = readFileSync(
      join(process.cwd(), "src/components/HierarchyPanel.tsx"),
      "utf8",
    );
    // Whole-row HTML5 drag source + drop targets.
    expect(source).toContain("draggable");
    expect(source).toContain("onDragStart");
    expect(source).toContain("onDrop");
    // Keyboard grab/drop state machine (TASK-30).
    expect(source).toContain("setGrabbedId");
    expect(source).toContain("hierarchy-grab-status");
    // TASK-445 additions: discoverability hint + menu root move.
    expect(source).toContain("hierarchy-reparent-hint");
    expect(source).toContain("hierarchy-context-move-root-btn");
    // No invented grab handle element (by testid), no DataTransfer
    // payload writes.
    expect(source).not.toContain('data-testid="grab-handle');
    expect(source).not.toContain("data-testid={`grab-handle");
    expect(source).not.toContain('data-testid="drag-handle');
    expect(source).not.toContain("setData(");
  });

  // ── AC1 + AC3: supported HTML5 gesture → semantic parent, then Undo ──

  test("whole-row HTML5 drag reparents in the document; Undo restores the parent", async ({
    page,
  }) => {
    await loadScene(page, "task445-drag");
    await expectParent(page, C, P);

    // Characterization in the live DOM: the row itself is the drag
    // source and no handle element exists inside the panel.
    await expect(row(page, C)).toHaveAttribute("draggable", "true");
    await expect(
      page.locator('[data-testid="hierarchy-panel"] [data-testid*="handle"]'),
    ).toHaveCount(0);
    await expect(
      page.locator('[data-testid="hierarchy-reparent-hint"]'),
    ).toContainText("Space grabs");

    await fireDragAndDrop(
      page,
      `[data-testid="hierarchy-entity-${C}"]`,
      `[data-testid="hierarchy-entity-${Q}"]`,
    );
    await expectParent(page, C, Q);
    await expect(row(page, C)).toHaveAttribute("aria-level", "2");

    // Undo reverts through the inverse recorded for the dispatched
    // ReparentEntity envelope.
    await page.evaluate(() => (window as any).__editorTest__.undo());
    await expectParent(page, C, P);
    await expect(row(page, C)).toHaveAttribute("aria-level", "2");
  });

  // ── AC2: keyboard route in the real app (no drag) ─────────────────────

  test("keyboard Space grab/drop reparents; Shift+Space drops at the root", async ({
    page,
  }) => {
    await loadScene(page, "task445-keyboard");
    await expectParent(page, C, P);

    await row(page, C).focus();
    await expect(row(page, C)).toBeFocused();
    await page.keyboard.press("Space");
    await expect(row(page, C)).toHaveClass(/keyboard-grabbed/);
    await expect(
      page.locator('[data-testid="hierarchy-grab-status"]'),
    ).toContainText(NAMES[C]);

    // Preorder rows: P, C, Q — one ArrowDown lands on Q.
    await page.keyboard.press("ArrowDown");
    await expect(row(page, Q)).toBeFocused();
    await page.keyboard.press("Space");
    await expectParent(page, C, Q);
    await expect(
      page.locator('[data-testid="hierarchy-grab-status"]'),
    ).toHaveCount(0);

    // Grab the child again and drop it at the scene root.
    await row(page, C).focus();
    await page.keyboard.press("Space");
    await page.keyboard.press("Shift+Space");
    await expectParent(page, C, undefined);
    await expect(row(page, C)).toHaveAttribute("aria-level", "1");
  });

  test("keyboard drop onto a descendant shows a visible error and keeps the tree", async ({
    page,
  }) => {
    await loadScene(page, "task445-cycle");
    await expectParent(page, C, P);

    await row(page, P).focus();
    await page.keyboard.press("Space"); // grab P
    await page.keyboard.press("ArrowDown"); // → C (descendant of P)
    await page.keyboard.press("Space"); // drop → would create a cycle

    const toast = page.locator('[data-testid="toast-error"]');
    await expect(toast).toBeVisible({ timeout: 10_000 });
    await expect(toast).toContainText("Reparent failed");

    await expectParent(page, P, undefined);
    await expectParent(page, C, P);
  });

  // ── AC2: context-menu route (no drag) ─────────────────────────────────

  test("context menu 'Move to scene root' reparents a parented row only", async ({
    page,
  }) => {
    await loadScene(page, "task445-menu");
    await expectParent(page, C, P);

    await row(page, C).click({ button: "right" });
    await expect(
      page.locator('[data-testid="hierarchy-context-menu"]'),
    ).toBeVisible({ timeout: 5_000 });
    const moveRoot = page.locator(
      '[data-testid="hierarchy-context-move-root-btn"]',
    );
    await expect(moveRoot).toBeVisible();
    await expect(moveRoot).toContainText("Move to scene root");
    await moveRoot.click();
    await expectParent(page, C, undefined);

    // A root row has no parent to move away from: no menu entry.
    await row(page, Q).click({ button: "right" });
    await expect(
      page.locator('[data-testid="hierarchy-context-menu"]'),
    ).toBeVisible({ timeout: 5_000 });
    await expect(moveRoot).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(
      page.locator('[data-testid="hierarchy-context-menu"]'),
    ).toHaveCount(0);
  });
});
