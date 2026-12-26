/**
 * TASK-465 — real-app half of the shared reparent validation.
 *
 * The harness spec (task465-reparent-validation.spec.ts) pins the
 * pre-send gate per gesture (projected origin/destination and
 * self-drops: zero sends, inline reason, grab/focus kept). This
 * spec pins the Rust-owned half against the real backend on a
 * padre/hijo/sobrino scene (P > C > G, plus Q root):
 *  - descendant drops via drag and keyboard reach the processor,
 *    which rejects WouldCreateCycle: visible "Reparent failed"
 *    toast (informed cause), tree unchanged, focus kept (keyboard).
 *  - valid moves via drag, keyboard and menu each move the real
 *    entity in the backend document, preserving entity order.
 *  - AC3's undo-restoration half: TASK-484 re-verified the real
 *    wasm undo()/redo() on the current artifact — the historical
 *    `RuntimeError: unreachable` trap is GONE (post TASK-456 lazy
 *    Instant). The "keyboard valid move" test below now drives
 *    real undo (tree restored) and redo (move reapplied) through
 *    the bridge. The harness spec keeps its fast mirror stack as
 *    a pre-send gate characterization only; acceptance no longer
 *    depends on it.
 *
 * Run (own port 53165, shared :5173 untouched):
 *   ./node_modules/.bin/playwright test \
 *     tests/task465-reparent-real.spec.ts \
 *     --config=playwright.task465.config.ts
 */
import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;
const P = "t465-p";
const C = "t465-c";
const G = "t465-g";
const Q = "t465-q";

type Snap = { ids: string[]; parents: Record<string, string | null> };

const INITIAL: Snap = {
  ids: [P, C, G, Q],
  parents: { [P]: null, [C]: P, [G]: C, [Q]: null },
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
    (id) =>
      (window as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: id,
          name: "TASK-465 real probe",
          entities: [
            { id: "t465-p", name: "T465 Parent", parent: null, components: [] },
            {
              id: "t465-c",
              name: "T465 Child",
              parent: "t465-p",
              components: [],
            },
            {
              id: "t465-g",
              name: "T465 Grandchild",
              parent: "t465-c",
              components: [],
            },
            { id: "t465-q", name: "T465 Other", parent: null, components: [] },
          ],
        }),
      ),
    sceneId,
  );
  await page.waitForTimeout(600);
  await expect(row(page, G)).toBeVisible({ timeout: 10_000 });
  await expectSnap(page, INITIAL);
}

async function snap(page: Page): Promise<Snap | undefined> {
  return page.evaluate(() => {
    const s = (window as any).__editorTest__.get_scene_snapshot?.();
    if (!s) return undefined;
    const entities = JSON.parse(s).entities;
    const parents: Record<string, string | null> = {};
    for (const e of entities) parents[e.id] = e.parent ?? null;
    return { ids: entities.map((e: any) => e.id), parents };
  });
}

async function expectSnap(page: Page, expected: Snap): Promise<void> {
  await expect.poll(() => snap(page), { timeout: 10_000 }).toEqual(expected);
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

async function bridgeUndoRedo(page: Page, op: "undo" | "redo"): Promise<void> {
  const res = await page.evaluate((operation) => {
    try {
      (window as any).__editorTest__[operation]();
      return { ok: true as boolean, error: "" };
    } catch (err) {
      return {
        ok: false,
        error: `${(err as Error)?.name ?? "Error"}: ${(err as Error)?.message ?? String(err)}`,
      };
    }
  }, op);
  expect(res.ok, `${op} trapped: ${res.error}`).toBe(true);
}

async function expectCycleToast(page: Page): Promise<void> {
  const toast = page.locator('[data-testid="toast-error"]');
  await expect(toast).toBeVisible({ timeout: 10_000 });
  await expect(toast).toContainText("Reparent failed");
}

test.describe(
  "TASK-465 shared validation (real app)",
  { tag: ["@domain"] },
  () => {
    test("drag onto descendant: Rust rejects cycle, toast shows cause, tree unchanged", async ({
      page,
    }) => {
      await loadScene(page, "task465-drag-cycle");
      await fireDragAndDrop(page, P, G);
      await expectCycleToast(page);
      await expectSnap(page, INITIAL);
    });

    test("keyboard onto descendant: Rust rejects cycle, cause shown, focus+tree kept", async ({
      page,
    }) => {
      await loadScene(page, "task465-keyboard-cycle");
      await row(page, P).focus();
      await page.keyboard.press("Space"); // grab P
      await row(page, G).focus();
      await expect(row(page, G)).toBeFocused();
      await page.keyboard.press("Space"); // drop on grandchild

      await expectCycleToast(page);
      await expectSnap(page, INITIAL);
      await expect(row(page, G)).toBeFocused();
      await expect(
        page.locator('[data-testid="hierarchy-grab-status"]'),
      ).toHaveCount(0);
    });

    test("drag valid move reparents in the backend document", async ({
      page,
    }) => {
      await loadScene(page, "task465-drag-valid");
      await fireDragAndDrop(page, C, Q);
      await expectSnap(page, {
        ids: INITIAL.ids,
        parents: { [P]: null, [C]: Q, [G]: C, [Q]: null },
      });
    });

    test("keyboard valid move reparents; real undo restores, redo reapplies", async ({
      page,
    }) => {
      await loadScene(page, "task465-keyboard-valid");
      await row(page, C).focus();
      await page.keyboard.press("Space"); // grab C
      await row(page, Q).focus();
      await expect(row(page, Q)).toBeFocused();
      await page.keyboard.press("Space"); // drop on Q

      const moved: Snap = {
        ids: INITIAL.ids,
        parents: { [P]: null, [C]: Q, [G]: C, [Q]: null },
      };
      await expectSnap(page, moved);

      // TASK-484: real bridge undo/redo (trap gone on current WASM).
      await bridgeUndoRedo(page, "undo");
      await expectSnap(page, INITIAL);
      await bridgeUndoRedo(page, "redo");
      await expectSnap(page, moved);
    });

    test("menu move to root reparents in the backend document", async ({
      page,
    }) => {
      await loadScene(page, "task465-menu-valid");
      await row(page, C).click({ button: "right" });
      await expect(
        page.locator('[data-testid="hierarchy-context-menu"]'),
      ).toBeVisible({ timeout: 5_000 });
      await page
        .locator('[data-testid="hierarchy-context-move-root-btn"]')
        .click();

      await expectSnap(page, {
        ids: INITIAL.ids,
        parents: { [P]: null, [C]: null, [G]: C, [Q]: null },
      });
    });
  },
);
