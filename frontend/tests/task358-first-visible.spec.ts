import { test, expect, type Page } from "@playwright/test";
import * as fs from "fs";
import * as path from "path";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task358-first-visible (TASK-358) — the first success must be
 * visible in one click:
 *
 *  1. Hierarchy "+ Add Entity" (data-testid add-entity-btn) creates
 *     an entity that is already drawn on the canvas: the creation
 *     template carries editor.Transform2D + editor.Sprite2D with
 *     the exact defaults the bridge materializes on a manual
 *     Add Component (origin transform, white Center sprite). No
 *     "No components yet" empty state, no picker steps. Proved
 *     through the real mouse path: deselect (Escape), then a plain
 *     click at the entity's canvas position (world 0,0) re-selects
 *     it — the pick only lands on a drawn, pickable entity.
 *  2. The Add Component menu describes every builtin in one
 *     user-language line, lists what draws/moves first (Sprite2D,
 *     Transform2D), and keeps the full catalog present.
 *
 * Screenshots go to $TASK358_OUT (default /tmp/ux-fix-358).
 * Config: playwright.task358.config.ts (port 53158).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const OUT = process.env.TASK358_OUT ?? "/tmp/ux-fix-358";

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
      typeof (window as any).__editorTest__.load_scene_json === "function",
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

// TASK-157 geometry helpers (verified against the running editor):
// Bevy Camera2d centre origin, +y up, then CSS pan/zoom.
async function canvasGeometry(page: Page) {
  return page.evaluate(() => {
    const container = document.querySelector(".canvas-container");
    const transformEl = document.querySelector(".canvas-transform");
    const r = container?.getBoundingClientRect();
    const style = transformEl?.getAttribute("style") ?? "";
    const m =
      /translate\((-?[\d.]+)px,\s*(-?[\d.]+)px\)\s*scale\((-?[\d.]+)\)/.exec(
        style,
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
  g: {
    left: number;
    top: number;
    width: number;
    height: number;
    panX: number;
    panY: number;
    zoom: number;
  },
  world: { x: number; y: number },
) {
  return {
    x: g.left + g.panX + (g.width / 2 + world.x) * g.zoom,
    y: g.top + g.panY + (g.height / 2 - world.y) * g.zoom,
  };
}

const BUILTIN_DESCRIPTIONS: Record<string, string> = {
  "editor.Sprite2D":
    "Draws the entity on the canvas as an image — a white quad until you assign one.",
  "editor.Transform2D": "Moves, rotates and scales the entity on the canvas.",
  "editor.Name": "Sets the entity's display name.",
  "editor.Visible": "Shows or hides the entity in the editor.",
  "editor.Locked": "Marks the entity as locked so it isn't changed by accident.",
  "editor.LogicBinding":
    "Connects the entity to a logic graph that drives its behaviour.",
};

test.describe("TASK-358 first entity is visible in one click", () => {
  test.beforeEach(async ({ page }) => {
    await boot(page);
  });

  test("Add Entity draws immediately: template defaults, no empty state, canvas pick re-selects", async ({
    page,
  }) => {
    // Clean editor: no entities yet.
    await expect.poll(() => snapshotEntities(page).then((e) => e.length), {
      timeout: 15_000,
    }).toBe(0);

    // The CTA itself (Hierarchy button; -empty variant on first run).
    const addBtn = page
      .locator('[data-testid="add-entity-btn"], [data-testid="add-entity-btn-empty"]')
      .first();
    await expect(addBtn).toBeVisible({ timeout: 15_000 });
    await addBtn.click();

    await expect
      .poll(async () => (await snapshotEntities(page)).length, {
        timeout: 15_000,
        message: "one entity created by the CTA",
      })
      .toBe(1);
    const created = (await snapshotEntities(page))[0];
    const entityId = created.id as string;
    expect(entityId).toBeTruthy();

    // Template = the manual Add Component path's bridge defaults:
    // Transform2D at the origin, white Center Sprite2D.
    const typeIds = created.components.map((c: any) => c.type_id);
    expect(typeIds).toContain("editor.Transform2D");
    expect(typeIds).toContain("editor.Sprite2D");
    const transform = created.components.find(
      (c: any) => c.type_id === "editor.Transform2D",
    );
    expect(transform.values.translation).toEqual({ x: 0, y: 0 });
    const sprite = created.components.find(
      (c: any) => c.type_id === "editor.Sprite2D",
    );
    expect(sprite.values.color).toEqual({ r: 1, g: 1, b: 1, a: 1 });
    expect(sprite.values.anchor).toBe("Center");

    // Inspector: creation selects the entity and shows both cards;
    // the "No components yet — not drawn" state never appears.
    await expect(
      page.locator('[data-testid="entity-no-components"]'),
    ).toHaveCount(0);
    await expect(
      page.locator('[data-testid="component-editor.Transform2D"]'),
    ).toBeVisible({ timeout: 15_000 });
    await expect(
      page.locator('[data-testid="component-editor.Sprite2D"]'),
    ).toBeVisible({ timeout: 15_000 });
    await expect(page.getByText("No entity selected")).toHaveCount(0);

    await shot(page, "01-created-visible");

    // Visible on the canvas without extra steps: deselect, then a
    // plain mouse click at the entity's position (world 0,0) must
    // pick and re-select it (real input path, TASK-157 pattern).
    await page.keyboard.press("Escape");
    await expect(page.getByText("No entity selected")).toBeVisible({
      timeout: 15_000,
    });
    const geo = await canvasGeometry(page);
    const centre = worldToClient(geo, { x: 0, y: 0 });
    await page.mouse.move(centre.x, centre.y);
    await page.mouse.down();
    await page.mouse.up();
    const row = page.locator(`[data-testid="hierarchy-entity-${entityId}"]`);
    await expect(row).toHaveAttribute("aria-selected", "true", {
      timeout: 15_000,
    });
    await expect(
      page.locator('[data-testid="component-editor.Sprite2D"]'),
    ).toBeVisible({ timeout: 15_000 });
  });

  test("Add Component menu: draw/move first, one-line description per builtin, full catalog present", async ({
    page,
  }) => {
    const addBtn = page
      .locator('[data-testid="add-entity-btn"], [data-testid="add-entity-btn-empty"]')
      .first();
    await expect(addBtn).toBeVisible({ timeout: 15_000 });
    await addBtn.click();
    await expect
      .poll(async () => (await snapshotEntities(page)).length, {
        timeout: 15_000,
      })
      .toBe(1);
    const entityId = (await snapshotEntities(page))[0].id as string;

    await page
      .locator(`[data-testid="add-component-btn-${entityId}"]`)
      .click();
    await expect(
      page.locator(`[data-testid="add-component-dropdown-${entityId}"]`),
    ).toBeVisible({ timeout: 15_000 });

    // Order: Sprite2D (draws) then Transform2D (moves) first; the
    // remaining catalog follows (nothing filtered out).
    const readOrder = () =>
      page.evaluate(() => {
        const items = Array.from(
          document.querySelectorAll<HTMLElement>('[data-testid^="add-schema-"]'),
        ).filter((el) => {
          const id = el.getAttribute("data-testid") ?? "";
          return !id.startsWith("add-schema-desc-");
        });
        return items.map((el) => el.getAttribute("data-testid"));
      });
    await expect
      .poll(readOrder, { timeout: 15_000, message: "menu order settles" })
      .toEqual(
        expect.arrayContaining([
          "add-schema-editor.Sprite2D",
          "add-schema-editor.Transform2D",
        ]),
      );
    const order = await readOrder();
    expect(order[0]).toBe("add-schema-editor.Sprite2D");
    expect(order[1]).toBe("add-schema-editor.Transform2D");
    for (const typeId of Object.keys(BUILTIN_DESCRIPTIONS)) {
      expect(order).toContain(`add-schema-${typeId}`);
    }

    // Every builtin carries its one-line user-language description.
    for (const [typeId, description] of Object.entries(BUILTIN_DESCRIPTIONS)) {
      const desc = page.locator(
        `[data-testid="add-schema-desc-${typeId}"]`,
      );
      await expect(desc).toBeVisible({ timeout: 15_000 });
      await expect(desc).toHaveText(description);
    }

    await shot(page, "02-add-component-menu");
  });
});
