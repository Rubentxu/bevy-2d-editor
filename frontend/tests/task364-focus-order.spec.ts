import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task364-focus-order (TASK-364) — keyboard focus order by visible
 * zones and a visible focus outline on every stop.
 *
 * Before the fix (recorded in the UX audit, phase4-tab.json): the
 * first Tab after load landed on `viewport-zoom-in` — the engine
 * flips the canvas to tabindex=0 and focuses it at startup, so
 * sequential navigation resumed right after the canvas, on the zoom
 * controls — then jumped to the bottom dock, then to the side
 * panels. The right-dock `Move ▾` buttons also removed the outline
 * (`outline: none` on :focus-visible) while every other control
 * shows the global solid 2px outline.
 *
 * After the fix the Tab run starts at the menus/toolbar and follows
 * reading order: menus → Assets → right dock (Hierarchy, then
 * Inspector — one swap unit) → canvas zone (scene tabs, zoom
 * controls; the canvas itself is tabindex=-1 and skipped) → bottom
 * dock → status bar. The zoom controls stay Tab-reachable inside
 * the canvas zone.
 *
 * Config: playwright.task364.config.ts (port 53164).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const ENTITY_ID = "t364-hero";

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForTimeout(1500);
  // Setup normalization only: dismiss the onboarding banner if the
  // seeded profile still shows it, so its button cannot become an
  // unexpected Tab stop before the menus.
  const dismiss = page.getByRole("button", { name: /^Dismiss$/ });
  if ((await dismiss.count()) > 0 && (await dismiss.first().isVisible())) {
    await dismiss.first().click();
    await page.waitForTimeout(400);
  }
}

async function seedHero(page: Page): Promise<void> {
  await page.evaluate((entityId) => {
    (window as any).__editorTest__.load_scene_json(
      JSON.stringify({
        version: "0.1",
        scene_id: "task364-focus-order",
        name: "Task364 Focus Order",
        entities: [
          {
            id: entityId,
            name: "FocusHero",
            components: [
              { type_id: "editor.Name", values: { name: "FocusHero" } },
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

interface TabStop {
  tag: string;
  tid: string | null;
  txt: string;
  outline: string;
}

/** Press Tab (real keyboard events) and record every landed stop. */
async function recordTabRun(
  page: Page,
  stopWhen: (s: TabStop) => boolean,
  max = 90,
): Promise<TabStop[]> {
  const seq: TabStop[] = [];
  for (let i = 0; i < max; i++) {
    await page.keyboard.press("Tab");
    await page.waitForTimeout(110);
    const stop = await page.evaluate(() => {
      const el = document.activeElement as HTMLElement | null;
      if (!el || el === document.body) {
        return { tag: "BODY", tid: null, txt: "", outline: "" };
      }
      const cs = getComputedStyle(el);
      return {
        tag: el.tagName,
        tid: el.getAttribute("data-testid"),
        txt: (el.innerText || el.value || "")
          .trim()
          .replace(/\s+/g, " ")
          .slice(0, 40),
        outline: `${cs.outlineStyle}/${cs.outlineWidth}`,
      };
    });
    seq.push(stop);
    if (stopWhen(stop)) break;
  }
  return seq;
}

function indexOfTid(seq: TabStop[], tid: string): number {
  return seq.findIndex((s) => s.tid === tid);
}

test.beforeEach(async ({ page }) => {
  await boot(page);
  await seedHero(page);
});

test("engine startup hands focus back to body and restores canvas tabindex=-1", async ({
  page,
}) => {
  const state = await page.evaluate(() => {
    const canvas = document.getElementById("bevy-canvas");
    return {
      canvasTabIndex: canvas?.getAttribute("tabindex") ?? null,
      activeTag: document.activeElement?.tagName ?? null,
    };
  });
  expect(state.canvasTabIndex).toBe("-1");
  expect(state.activeTag).toBe("BODY");
});

test("Tab from body follows zones: menus → hierarchy → canvas zoom → dock", async ({
  page,
}) => {
  await page.evaluate(() => {
    (document.activeElement as HTMLElement | null)?.blur?.();
  });
  const seq = await recordTabRun(
    page,
    (s) => s.tid === "status-segment-build",
    90,
  );

  // The canvas is never a Tab stop (tabindex=-1, skipped in sequence).
  expect(seq.some((s) => s.tag === "CANVAS")).toBe(false);

  // First stop is the principal menu bar — not the zoom controls.
  expect(seq[0].txt).toBe("File");

  const iUndo = indexOfTid(seq, "undo-btn");
  const iHierarchySearch = indexOfTid(seq, "hierarchy-search");
  const iPropertiesMove = indexOfTid(
    seq,
    "dock-right-properties-header-move",
  );
  const iZoomIn = indexOfTid(seq, "viewport-zoom-in");
  const iBottomConsole = indexOfTid(seq, "bottom-dock-tab-console");
  const iStatusZoom = indexOfTid(seq, "status-segment-zoom");

  expect(iUndo).toBeGreaterThan(0);
  expect(iHierarchySearch).toBeGreaterThan(iUndo);
  // Right dock (Hierarchy + Inspector unit) precedes the canvas zone.
  expect(iPropertiesMove).toBeGreaterThan(iHierarchySearch);
  // Zoom stays reachable inside the canvas zone, after the panels…
  expect(iZoomIn).toBeGreaterThan(iPropertiesMove);
  // …and before the bottom dock (no more zoom → dock → panels jump).
  expect(iBottomConsole).toBeGreaterThan(iZoomIn);
  expect(iStatusZoom).toBeGreaterThan(iBottomConsole);

  // Every recorded Move button and the status segment show the
  // solid 2px focus outline while Tab-landed (keyboard modality).
  for (const tid of [
    "dock-left-header-move",
    "dock-right-outline-header-move",
    "dock-right-properties-header-move",
    "status-segment-zoom",
    "viewport-zoom-in",
  ]) {
    const stop = seq.find((s) => s.tid === tid);
    expect(stop, `${tid} was tabbed to`).toBeTruthy();
    expect(stop!.outline, `${tid} outline`).toBe("solid/2px");
  }
});

test("Move menu items and main-menu items show a solid 2px outline", async ({
  page,
}) => {
  const outlineOfActive = () =>
    page.evaluate(() => {
      const el = document.activeElement as HTMLElement | null;
      if (!el) return "";
      const cs = getComputedStyle(el);
      return {
        tid: el.getAttribute("data-testid"),
        outline: `${cs.outlineStyle}/${cs.outlineWidth}`,
      };
    });

  // Bottom-dock Move menu item (keyboard Tab into the open menu).
  await page.locator('[data-testid="dock-bottom-move"]').click();
  await page.keyboard.press("Tab");
  await page.waitForTimeout(200);
  const bottomItem = await outlineOfActive();
  expect(bottomItem.tid).toBe("dock-bottom-move-left");
  expect(bottomItem.outline).toBe("solid/2px");
  await page.keyboard.press("Escape");

  // Right-dock (Outline) Move menu item.
  await page.locator('[data-testid="dock-right-outline-header-move"]').click();
  await page.keyboard.press("Tab");
  await page.waitForTimeout(200);
  const dockItem = await outlineOfActive();
  expect(dockItem.tid).toBe("dock-right-outline-header-move-left");
  expect(dockItem.outline).toBe("solid/2px");
  await page.keyboard.press("Escape");

  // Main menu item: Tab (wrapping through the whole order if
  // needed) until File is focused, Enter opens and focuses the
  // first item; ArrowDown keeps keyboard modality on the item.
  let onFile = false;
  for (let i = 0; i < 90 && !onFile; i++) {
    await page.keyboard.press("Tab");
    await page.waitForTimeout(80);
    onFile = await page.evaluate(() => {
      const el = document.activeElement as HTMLElement | null;
      return (el?.innerText || "").trim() === "File";
    });
  }
  expect(onFile).toBe(true);
  await page.keyboard.press("Enter");
  await page.waitForTimeout(400);
  await page.keyboard.press("ArrowDown");
  await page.waitForTimeout(200);
  const menuItem = await page.evaluate(() => {
    const el = document.activeElement as HTMLElement | null;
    if (!el) return { role: null, cls: "", outline: "" };
    const cs = getComputedStyle(el);
    return {
      role: el.getAttribute("role"),
      cls: el.className,
      outline: `${cs.outlineStyle}/${cs.outlineWidth}`,
    };
  });
  expect(menuItem.role).toBe("menuitem");
  expect(menuItem.cls).toContain("menu-item");
  expect(menuItem.outline).toBe("solid/2px");
  await page.keyboard.press("Escape");
});

test("zoom controls remain operable from the canvas zone", async ({
  page,
}) => {
  await expect(
    page.locator('[data-testid="status-segment-zoom"]'),
  ).toContainText("100%");
  await page.locator('[data-testid="viewport-zoom-in"]').click();
  await expect(
    page.locator('[data-testid="status-segment-zoom"]'),
  ).toContainText("110%");
});
