import { test, expect } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;

/**
 * TASK-157: drag entities on the Edit canvas (picking).
 *
 * Journey (all real GUI/mouse, no dispatch shortcuts for the behaviour
 * under test): create an entity with "+ Add Entity", add Transform2D
 * and Sprite2D from the Inspector add-component picker, then use
 * page.mouse on the Bevy canvas — a plain click selects without
 * moving, a drag moves the entity (Inspector + document update) and
 * a single undo restores the pre-drag position (one Batch commit).
 *
 * Screen<->world uses the mapping the probe verified against the
 * running editor: Bevy Camera2d centre origin, +y up, then the CSS
 * pan/zoom of `.canvas-transform`.
 */

async function snapshot(page: any) {
  const json = await page.evaluate(() => (window as any).get_scene_snapshot());
  return JSON.parse(json);
}

function translationOf(snap: any, id: string) {
  const e = snap.entities.find((x: any) => x.id === id);
  const c = e?.components?.find((c: any) =>
    String(c.type_id).endsWith("Transform2D")
  );
  return c?.values?.translation as { x: number; y: number } | undefined;
}

async function canvasGeometry(page: any) {
  return page.evaluate(() => {
    const container = document.querySelector(".canvas-container");
    const transformEl = document.querySelector(".canvas-transform");
    const r = container?.getBoundingClientRect();
    const style = transformEl?.getAttribute("style") ?? "";
    const m = /translate\((-?[\d.]+)px,\s*(-?[\d.]+)px\)\s*scale\((-?[\d.]+)\)/.exec(
      style
    );
    return {
      left: r?.left ?? 0,
      top: r?.top ?? 0,
      width: r?.width ?? 0,
      height: r?.height ?? 0,
      panX: m ? Number(m[1]) : 0,
      panY: m ? Number(m[2]) : 0,
      zoom: m ? Number(m[3]) : 1,
    };
  });
}

function worldToClient(
  g: { left: number; top: number; width: number; height: number; panX: number; panY: number; zoom: number },
  world: { x: number; y: number }
) {
  return {
    x: g.left + g.panX + (g.width / 2 + world.x) * g.zoom,
    y: g.top + g.panY + (g.height / 2 - world.y) * g.zoom,
  };
}

test.describe("TASK-157 canvas entity drag (picking)", () => {
  test("GUI-created entity: click selects without moving, drag moves, one undo restores", async ({
    page,
  }) => {
    await page.goto("/?skip-welcome=1&skip-onboarding=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForFunction(
      () =>
        typeof (window as any).load_scene_json === "function" &&
        typeof (window as any).get_scene_snapshot === "function" &&
        typeof (window as any).undo === "function",
      { timeout: WASM_LOAD_TIMEOUT }
    );

    // Start from an empty scene; the entity itself is created below
    // through the GUI button, not through the bridge.
    await page.evaluate(() =>
      (window as any).load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: "task157-drag",
          name: "Task157 Drag",
          entities: [],
        })
      )
    );
    await page.waitForTimeout(800);
    await page.screenshot({ path: "/tmp/ux-fix-157/before-create.png" });

    // 1) Create the entity through the GUI ("+ Add Entity").
    const addBtn = page
      .locator('[data-testid="add-entity-btn"], [data-testid="add-entity-btn-empty"]')
      .first();
    await expect(addBtn).toBeVisible({ timeout: 15_000 });
    await addBtn.click();

    await expect
      .poll(async () => (await snapshot(page)).entities.length, {
        timeout: 15_000,
        message: "GUI-created entity exists in the document",
      })
      .toBe(1);
    const created = (await snapshot(page)).entities[0];
    const entityId = created.id as string;
    expect(created.name).toMatch(/^Entity \d+$/);

    // The new entity is selected: Inspector drops the empty state.
    await expect(page.locator('[data-testid="field-translation-x"]')).toHaveCount(0);
    await expect(page.getByText("No entity selected")).toHaveCount(0, {
      timeout: 15_000,
    });

    // 2) Add Transform2D + Sprite2D through the Inspector picker (GUI).
    await page.locator(`[data-testid="add-component-btn-${entityId}"]`).click();
    await page.locator('[data-testid="add-schema-editor.Transform2D"]').click();
    await page.locator(`[data-testid="add-component-btn-${entityId}"]`).click();
    await page.locator('[data-testid="add-schema-editor.Sprite2D"]').click();

    const xInput = page.locator('[data-testid="field-translation-x"]');
    await expect(xInput).toBeVisible({ timeout: 15_000 });

    await expect
      .poll(async () => translationOf(await snapshot(page), entityId), {
        timeout: 15_000,
        message: "Transform2D defaults materialized after GUI add",
      })
      .toBeTruthy();
    const start = translationOf(await snapshot(page), entityId)!;
    console.log("TASK157 start translation", JSON.stringify(start));

    const geo = await canvasGeometry(page);
    console.log("TASK157 canvas geometry", JSON.stringify(geo));
    const centre = worldToClient(geo, start);

    // 3) Plain click on the entity (real mouse): selects, does not move.
    //    Deselect first (Esc) so the click itself must re-select it.
    await page.keyboard.press("Escape");
    await expect(page.getByText("No entity selected")).toBeVisible({
      timeout: 15_000,
    });
    await page.mouse.move(centre.x, centre.y);
    await page.mouse.down();
    await page.mouse.up();
    await expect(xInput).toBeVisible({ timeout: 15_000 });
    expect(translationOf(await snapshot(page), entityId)).toEqual(start);
    await page.screenshot({ path: "/tmp/ux-fix-157/before-drag-click.png" });

    // 4) Drag the entity +120 world x / +60 world y (mouse right 120px,
    //    up 60px at zoom 1; world +y is screen-up on the canvas).
    const dxPx = 120 * geo.zoom;
    const dyPx = -60 * geo.zoom;
    await page.mouse.move(centre.x, centre.y);
    await page.mouse.down();
    await page.mouse.move(centre.x + dxPx, centre.y + dyPx, { steps: 12 });
    await page.mouse.up();

    const expected = { x: start.x + 120, y: start.y + 60 };
    await expect
      .poll(async () => translationOf(await snapshot(page), entityId), {
        timeout: 15_000,
        message: "document Transform2D moved by the drag",
      })
      .toEqual(expected);
    console.log("TASK157 dragged translation", JSON.stringify(expected));

    // Inspector reflects the new position. Its Vec2 fields are
    // mount-time drafts (pre-existing ComponentEditor behaviour), so
    // deselect/reselect remounts them from the updated document.
    await page.keyboard.press("Escape");
    await page
      .locator(`[data-testid="hierarchy-entity-${entityId}"]`)
      .click();
    await expect(xInput).toBeVisible({ timeout: 15_000 });
    await expect
      .poll(async () => xInput.inputValue(), { timeout: 15_000 })
      .toBe(String(expected.x));
    const yInput = page.locator('[data-testid="field-translation-y"]');
    await expect
      .poll(async () => yInput.inputValue(), { timeout: 15_000 })
      .toBe(String(expected.y));

    await page.screenshot({ path: "/tmp/ux-fix-157/after-drag.png" });

    // 5) One undo restores the pre-drag position (single Batch commit):
    //    if x/y had landed as two entries, one undo would restore only y.
    await page.locator('[data-testid="undo-btn"]').dispatchEvent("click");
    await expect
      .poll(async () => translationOf(await snapshot(page), entityId), {
        timeout: 15_000,
        message: "single undo restores the pre-drag translation",
      })
      .toEqual(start);
    console.log("TASK157 after one undo", JSON.stringify(start));

    await page.screenshot({ path: "/tmp/ux-fix-157/after-undo.png" });
  });
});
