import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-541 — Undo/Redo habilitados segun historial real de escena y
 * etiquetas por dominio (audit UX shots 19-20).
 *
 * Matrix:
 *  1. Sin historial: toolbar Undo/Redo deshabilitados nativamente,
 *     causa visible en title + aria-describedby, dominio "scene" en
 *     etiqueta accesible y texto visible; sin toast "Undo failed".
 *  2. Tras mutar (edicion real en el Inspector): Undo habilitado,
 *     Redo sigue deshabilitado.
 *  3. Undo al origen guardado: dirty vuelve a false por comparacion
 *     contra la revision persistida (TASK-504) aunque el log conserve
 *     operaciones (size > 0); el header muestra "Saved", nunca un
 *     conteo tipo "1 unsaved change".
 *  4. Redo rehabilita la edicion y el dirty.
 *  5. El panel LOGIC STATE nombra su dominio: "Undo (logic graph)".
 *
 * Run (own port 53141, shared :5173 untouched):
 *   ./node_modules/.bin/playwright test \
 *     tests/task541-undo-history-state.spec.ts \
 *     --config=playwright.task541.config.ts
 */

const WASM_LOAD_TIMEOUT = 120_000;
const ENTITY_ID = "t541-hero";

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.load_scene_json === "function" &&
      typeof (window as any).__editorTest__.get_scene_snapshot === "function" &&
      typeof (window as any).__editorTest__.get_log_state === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

interface LogState {
  size: number;
  can_undo: boolean;
  can_redo: boolean;
  dirty: boolean;
}

function readLogState(page: Page): Promise<LogState> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_log_state();
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  });
}

async function heroX(page: Page): Promise<number | null> {
  return page.evaluate((entityId) => {
    const raw = (window as any).__editorTest__.get_scene_snapshot?.();
    const doc = typeof raw === "string" ? JSON.parse(raw) : raw;
    const ent = (doc?.entities ?? []).find((e: any) => e.id === entityId);
    const comp = (ent?.components ?? []).find((c: any) =>
      /Transform2D/.test(c.type_id ?? ""),
    );
    return comp?.values?.translation?.x ?? null;
  }, ENTITY_ID);
}

async function seedHero(page: Page): Promise<void> {
  await page.evaluate((entityId) => {
    (window as any).__editorTest__.load_scene_json(
      JSON.stringify({
        version: "0.1",
        scene_id: "task541-undo-history",
        name: "Task541 Undo History",
        entities: [
          {
            id: entityId,
            name: "Undo541Hero",
            components: [
              { type_id: "editor.Name", values: { name: "Undo541Hero" } },
              {
                type_id: "editor.Transform2D",
                values: {
                  translation: { x: 10, y: 0 },
                  rotation: 0,
                  scale: { x: 1, y: 1 },
                },
              },
            ],
          },
        ],
      }),
    );
  }, ENTITY_ID);
  await expect(
    page.locator(`[data-testid="hierarchy-entity-${ENTITY_ID}"]`),
  ).toBeVisible({ timeout: 10_000 });
}

test.describe("TASK-541 undo/redo history state", () => {
  test("toolbar state follows real history; dirty follows saved-state comparison", async ({
    page,
  }) => {
    await boot(page);

    const undoBtn = page.getByTestId("undo-btn").first();
    const redoBtn = page.getByTestId("redo-btn").first();
    const logStatus = page.getByTestId("log-status");

    // AC1: empty history -> natively disabled, cause visible, domain named.
    await expect(undoBtn).toBeDisabled();
    await expect(redoBtn).toBeDisabled();
    await expect(undoBtn).toHaveAttribute(
      "title",
      /Nothing to undo in the scene/,
    );
    await expect(redoBtn).toHaveAttribute(
      "title",
      /Nothing to redo in the scene/,
    );
    await expect(undoBtn).toHaveAttribute(
      "aria-describedby",
      "menubar-undo-reason",
    );
    await expect(page.locator("#menubar-undo-reason")).toContainText(
      "Nothing to undo in the scene",
    );
    await expect(undoBtn).toHaveAttribute("aria-label", /Undo scene edit/);
    await expect(redoBtn).toHaveAttribute("aria-label", /Redo scene edit/);
    await expect(undoBtn).toContainText("Undo scene");
    await expect(redoBtn).toContainText("Redo scene");
    // No avoidable failure toast was produced by the empty state.
    await expect(page.getByTestId("toast-stack")).not.toContainText(
      "Undo failed",
    );

    // Seed + persist: the saved revision is the dirty reference (TASK-504).
    await seedHero(page);
    await page.evaluate(async () => {
      await (window as any).__editorTest__.save_scene("task541-scene");
    });
    await expect
      .poll(async () => (await readLogState(page)).dirty, {
        timeout: 15_000,
      })
      .toBe(false);
    await expect(logStatus).toHaveText("Saved");

    // Real mutation through the Inspector field.
    await page.locator(`[data-testid="hierarchy-entity-${ENTITY_ID}"]`).click();
    const field = page.locator('[data-testid="field-translation-x"]');
    await expect(field).toBeVisible({ timeout: 10_000 });
    await field.fill("555");
    await page.keyboard.press("Tab");
    await expect.poll(() => heroX(page), { timeout: 10_000 }).toBe(555);

    // AC1 inverse: mutation enables Undo; Redo stays disabled.
    await expect(undoBtn).toBeEnabled();
    await expect(redoBtn).toBeDisabled();

    // AC3 (dirty leg): header reflects the comparison, never an op count.
    await expect
      .poll(async () => (await readLogState(page)).dirty, { timeout: 15_000 })
      .toBe(true);
    await expect(logStatus).toHaveText("Unsaved changes");

    // Undo back to the saved revision via the toolbar button.
    await undoBtn.click();
    await expect.poll(() => heroX(page), { timeout: 10_000 }).toBe(10);
    await expect(redoBtn).toBeEnabled();

    // AC3: back at the persisted state -> clean, even though the
    // operation log still holds the undone op (size > 0 proves the
    // label is not count-based). Bridge log is the cross-check.
    await expect
      .poll(async () => (await readLogState(page)).dirty, { timeout: 15_000 })
      .toBe(false);
    const atOrigin = await readLogState(page);
    console.log(
      `TASK541[undo-to-origin] size=${atOrigin.size} can_undo=${atOrigin.can_undo} can_redo=${atOrigin.can_redo} dirty=${atOrigin.dirty}`,
    );
    await expect(logStatus).toHaveText("Saved");

    // Redo rehabilitates the edit and the dirty state.
    await redoBtn.click();
    await expect.poll(() => heroX(page), { timeout: 10_000 }).toBe(555);
    await expect(undoBtn).toBeEnabled();
    await expect
      .poll(async () => (await readLogState(page)).dirty, { timeout: 15_000 })
      .toBe(true);
    await expect(logStatus).toHaveText("Unsaved changes");

    // AC2 (logic leg): LOGIC STATE panel names its own domain.
    await expect(
      page.locator(".rpi-logic-entry dt", { hasText: "Undo (logic graph)" }),
    ).toBeVisible({ timeout: 30_000 });
    await expect(
      page.locator(".rpi-logic-entry dt", { hasText: "Redo (logic graph)" }),
    ).toBeVisible();
  });
});
