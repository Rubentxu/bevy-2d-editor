import { expect, type Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-88 — panel density at 1280x800 (walk2 findings F3/F4/F8).
 *
 * AC1 (F3): the bottom dock's Move/Float buttons rendered their text
 *   outside their boxes — `.bottom-dock-action` fixes `width: 28px`
 *   (measured pre-fix: Move box 28px vs 42px of text, Float 28px vs
 *   37px), so the labels spilled over each other and the −/× buttons.
 *   This test asserts real geometry: every dock Move/Float label's
 *   text rect fits inside its button box, no dock-control boxes
 *   intersect, and each control is hit-testable at its center.
 * AC2 (F4): the populated Hierarchy header (title + Add Entity +
 *   Logic from recipe + Logic State) needs ~401px of min-content inside a
 *   255px panel content box at the default 320px right dock, so a
 *   single row is physically impossible without truncating names.
 *   Pre-fix the buttons instead wrapped internally (heights 48-72px,
 *   header scrollWidth 279 > clientWidth 255, last button clipped
 *   past the panel edge — the "Log…/Stat…" of the screenshot). The
 *   fix wraps whole buttons to a second row, each single-line and
 *   complete. Bottom-dock tabs must stay fully visible alongside.
 * AC3 (F8): StatusBar derived its "Project" segment from
 *   `scenes[0].name` — a scene name, not a project. The gateway
 *   exposes no project name (only project_exists/load_project), so
 *   the segment duplicated the scene (or showed the first scene
 *   while Scene showed the current one). It is removed; the scene
 *   is named once, truthfully.
 *
 * Config: playwright.task88.config.ts (port 5273, viewport pinned
 * to 1280x800). Measurements are logged for the before/after record.
 */

const MOVE_FLOAT_SELECTOR =
  ".dock-header-move-button, .dock-header-float-toggle, " +
  '[data-testid="dock-bottom-move"], [data-testid="dock-bottom-float"]';

async function dismissWelcomeIfPresent(page: Page): Promise<void> {
  await page.waitForTimeout(500);
  const overlay = page.locator('[data-testid="welcome-overlay"]');
  if ((await overlay.count()) === 0) return;
  try {
    await overlay
      .locator('[data-testid="welcome-skip-btn"]')
      .click({ force: true, timeout: 5_000 });
    await expect(overlay).not.toBeVisible({ timeout: 5_000 });
  } catch {
    /* swallow */
  }
}

test.beforeEach(async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto("/?skip-welcome=1");
  await waitForEditorReady(page);
  await dismissWelcomeIfPresent(page);
  await page.waitForTimeout(800);
});

test("AC1: dock Move/Float labels fit their buttons and overlap nothing", async ({
  page,
}) => {
  const buttons = page.locator(MOVE_FLOAT_SELECTOR);
  await expect(buttons.first()).toBeVisible();
  const count = await buttons.count();
  expect(count).toBeGreaterThanOrEqual(8);

  const report = await page.evaluate((selector) => {
    const els = [...document.querySelectorAll<HTMLElement>(selector)];
    const boxes = els.map((el) => {
      const r = el.getBoundingClientRect();
      // Text rect: union of the button's text-node ranges (the glyphs a
      // user actually sees, even when they overflow the box).
      const range = document.createRange();
      let textRect: DOMRect | null = null;
      for (const node of el.childNodes) {
        if (node.nodeType !== Node.TEXT_NODE || !node.textContent?.trim())
          continue;
        range.selectNodeContents(node);
        const tr = range.getBoundingClientRect();
        if (!textRect) textRect = tr;
        else {
          const merged = new DOMRect(
            Math.min(textRect.x, tr.x),
            Math.min(textRect.y, tr.y),
            Math.max(textRect.right, tr.right) - Math.min(textRect.x, tr.x),
            Math.max(textRect.bottom, tr.bottom) - Math.min(textRect.y, tr.y),
          );
          textRect = merged;
        }
      }
      const cx = r.x + r.width / 2;
      const cy = r.y + r.height / 2;
      const hit = document.elementFromPoint(cx, cy);
      return {
        testid: el.getAttribute("data-testid"),
        text: (el.textContent ?? "").trim(),
        box: { x: r.x, y: r.y, w: r.width, h: r.height, right: r.right },
        scrollW: el.scrollWidth,
        clientW: el.clientWidth,
        textRect: textRect
          ? {
              x: textRect.x,
              y: textRect.y,
              w: textRect.width,
              right: textRect.right,
            }
          : null,
        centerHitIsSelf: hit === el || el.contains(hit),
        disabled: (el as HTMLButtonElement).disabled,
      };
    });
    const overlaps = (a: DOMRect, b: DOMRect) =>
      Math.max(0, Math.min(a.right, b.right) - Math.max(a.x, b.x)) *
      Math.max(0, Math.min(a.bottom, b.bottom) - Math.max(a.y, b.y));
    const rectOf = (b: (typeof boxes)[number]) =>
      new DOMRect(b.box.x, b.box.y, b.box.w, b.box.h);
    const textRectOf = (b: (typeof boxes)[number]) =>
      b.textRect
        ? new DOMRect(b.textRect.x, b.textRect.y, b.textRect.w, 20)
        : rectOf(b);
    const intersecting: string[] = [];
    for (let i = 0; i < boxes.length; i++) {
      for (let j = i + 1; j < boxes.length; j++) {
        if (overlaps(rectOf(boxes[i]), rectOf(boxes[j])) > 1)
          intersecting.push(`box:${boxes[i].testid}<>${boxes[j].testid}`);
        if (overlaps(textRectOf(boxes[i]), rectOf(boxes[j])) > 1)
          intersecting.push(`text:${boxes[i].testid}<>${boxes[j].testid}`);
        if (overlaps(textRectOf(boxes[j]), rectOf(boxes[i])) > 1)
          intersecting.push(`text:${boxes[j].testid}<>${boxes[i].testid}`);
      }
    }
    return { boxes, intersecting };
  }, MOVE_FLOAT_SELECTOR);

  console.log(
    "TASK88 AC1 measurements: " +
      JSON.stringify(
        report.boxes.map((b) => ({
          id: b.testid,
          boxW: Math.round(b.box.w),
          scrollW: b.scrollW,
          clientW: b.clientW,
          textW: b.textRect ? Math.round(b.textRect.w) : null,
          hit: b.centerHitIsSelf,
        })),
      ) +
      " intersections=" +
      JSON.stringify(report.intersecting),
  );

  for (const b of report.boxes) {
    // Label fits inside its own button: no glyph spill onto neighbours.
    expect(b.scrollW, `${b.testid} text overflow`).toBeLessThanOrEqual(
      b.clientW + 1,
    );
    expect(b.textRect, `${b.testid} has text`).not.toBeNull();
    // Glyphs stay inside the button box on both sides (padding is fine,
    // spill onto a neighbour is the F3 defect).
    expect(
      b.textRect?.x ?? 0,
      `${b.testid} text starts outside box`,
    ).toBeGreaterThanOrEqual(b.box.x - 1);
    expect(
      b.textRect?.right ?? 0,
      `${b.testid} text ends outside box`,
    ).toBeLessThanOrEqual(b.box.right + 1);
    // Control stays accessible: visible, enabled, hit at its center.
    expect(b.disabled, `${b.testid} disabled`).toBe(false);
    expect(b.centerHitIsSelf, `${b.testid} covered at center`).toBe(true);
  }
  expect(report.intersecting, "dock label/box intersections").toEqual([]);
});

test("AC2: Hierarchy header buttons complete and single-line; dock tabs fully visible", async ({
  page,
}) => {
  // Create one entity so the populated header (3 buttons) renders,
  // matching the w2-sprite-added screenshot state.
  await page.locator('[data-testid="add-entity-btn"]').click();
  await page.waitForTimeout(800);

  const data = await page.evaluate(() => {
    const panel = document.querySelector('[data-testid="hierarchy-panel"]');
    const panelRect = panel?.getBoundingClientRect() ?? null;
    const header = panel?.querySelector(".panel-header");
    const headerRect = header?.getBoundingClientRect() ?? null;
    const buttons = [
      ...(header?.querySelectorAll<HTMLElement>("button") ?? []),
    ].map((el) => {
      const r = el.getBoundingClientRect();
      return {
        testid: el.getAttribute("data-testid"),
        text: (el.textContent ?? "").trim(),
        x: r.x,
        y: r.y,
        w: r.width,
        h: r.height,
        right: r.right,
        scrollW: el.scrollWidth,
        clientW: el.clientWidth,
      };
    });
    const tabsBox = document
      .querySelector(".bottom-dock-tabs")
      ?.getBoundingClientRect();
    const tabs = [
      ...document.querySelectorAll<HTMLElement>(".bottom-dock-tab"),
    ].map((el) => {
      const r = el.getBoundingClientRect();
      return {
        testid: el.getAttribute("data-testid"),
        text: (el.textContent ?? "").trim(),
        x: r.x,
        right: r.right,
        w: r.width,
        scrollW: el.scrollWidth,
        clientW: el.clientWidth,
      };
    });
    return {
      panel: panelRect
        ? { x: panelRect.x, right: panelRect.right, w: panelRect.width }
        : null,
      header: headerRect
        ? {
            h: headerRect.height,
            scrollW: (header as HTMLElement).scrollWidth,
            clientW: (header as HTMLElement).clientWidth,
          }
        : null,
      buttons,
      tabsBox: tabsBox
        ? { x: tabsBox.x, right: tabsBox.right, w: tabsBox.width }
        : null,
      tabs,
    };
  });

  console.log("TASK88 AC2 measurements: " + JSON.stringify(data));

  expect(data.panel).not.toBeNull();
  expect(data.header).not.toBeNull();

  const expectedButtons: Record<string, string> = {
    "add-entity-btn": "Add Entity",
    "hierarchy-create-from-recipe-btn": "Logic from recipe",
    "hierarchy-inspect-runtime-btn": "Logic State",
  };
  expect(data.buttons.map((b) => b.testid).sort()).toEqual(
    Object.keys(expectedButtons).sort(),
  );
  for (const b of data.buttons) {
    // Complete name in the DOM and rendered on one line (no internal wrap).
    expect(b.text, `${b.testid} full label`).toContain(
      expectedButtons[b.testid ?? ""] ?? "",
    );
    expect(b.h, `${b.testid} height (single line)`).toBeLessThanOrEqual(32);
    expect(b.scrollW, `${b.testid} text overflow`).toBeLessThanOrEqual(
      b.clientW + 1,
    );
    // Fully inside the panel: nothing clipped at the right edge.
    expect(b.right, `${b.testid} clipped by panel`).toBeLessThanOrEqual(
      (data.panel?.right ?? 0) + 1,
    );
    expect(b.x).toBeGreaterThanOrEqual((data.panel?.x ?? 0) - 1);
    await expect(page.locator(`[data-testid="${b.testid}"]`)).toBeVisible();
  }
  // Header wraps whole buttons to at most two rows (min-content of
  // title + 3 buttons is ~401px > 255px content box; see header note).
  const rowYs = [...new Set(data.buttons.map((b) => Math.round(b.y / 10)))];
  expect(rowYs.length).toBeLessThanOrEqual(2);
  expect(data.header?.h ?? 999).toBeLessThanOrEqual(72);
  expect(data.header?.scrollW ?? 999).toBeLessThanOrEqual(
    (data.header?.clientW ?? 0) + 1,
  );

  // Bottom-dock tabs: names visible, fully inside the tab strip.
  expect(data.tabs.map((t) => t.testid)).toEqual([
    "bottom-dock-tab-console",
    "bottom-dock-tab-search",
    "bottom-dock-tab-output",
    "bottom-dock-tab-problems",
    "bottom-dock-tab-workbench",
  ]);
  for (const t of data.tabs) {
    expect(t.scrollW, `${t.testid} text overflow`).toBeLessThanOrEqual(
      t.clientW + 1,
    );
    expect(t.right, `${t.testid} clipped by tab strip`).toBeLessThanOrEqual(
      (data.tabsBox?.right ?? 0) + 1,
    );
    expect(
      t.w,
      `${t.testid} rendered width too small for its name`,
    ).toBeGreaterThanOrEqual(60);
    await expect(page.locator(`[data-testid="${t.testid}"]`)).toBeVisible();
  }
});

test("AC3: status bar does not duplicate one name as PROJECT and SCENE", async ({
  page,
}) => {
  // Put a named scene in the registry via the real "+ tab" UI path so
  // `useScenes` resolves a non-empty list — the state in which the
  // walked defect showed PROJECT and SCENE carrying the same name
  // (w2/w4 screenshots: "PROJECT Walk2 Assets / SCENE Walk2 Assets").
  await page.locator('[data-testid="scene-tab-new-btn"]').click();
  await page.waitForTimeout(1500);

  const bar = page.locator('[data-testid="status-bar"]');
  await expect(bar).toBeVisible();

  const scene = page.locator('[data-testid="status-segment-scene"]');
  await expect(scene).toBeVisible();
  const sceneText = (await scene.textContent()) ?? "";
  const sceneName = sceneText.replace("Scene", "").replace(/[●○]/g, "").trim();
  expect(sceneName.length).toBeGreaterThan(0);

  // The gateway exposes no project name (only project_exists /
  // load_project on the bridge; ProjectMetadata.name never crosses
  // to JS). The old segment fabricated one from `scenes[0].name`, so
  // any "Project" value it showed was a scene name wearing a second
  // label. Truthful UI therefore has no Project segment at all; the
  // scene is named exactly once.
  const project = page.locator('[data-testid="status-segment-project"]');
  const projectCount = await project.count();
  const projectText =
    projectCount > 0 ? ((await project.textContent()) ?? "") : "";

  const barText = (await bar.textContent()) ?? "";
  const occurrences = barText.split(sceneName).length - 1;
  console.log(
    `TASK88 AC3: scene="${sceneName}" projectSegments=${projectCount} projectText="${projectText}" occurrences=${occurrences} bar="${barText}"`,
  );
  expect(
    projectCount,
    "PROJECT segment must not present a scene name as a project",
  ).toBe(0);
  expect(occurrences, "scene name occurrences in status bar").toBe(1);
});
