import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task114-escape-focus (TASK-114) — Escape from an Inspector field
 * must restore focus to an observable invoker element, never BODY.
 *
 * Residue of TASK-97: after creating an entity by keyboard the
 * focus landed on the new hierarchy row, but pressing Escape while
 * editing in the Inspector still dropped focus to <body>, forcing
 * keyboard users to re-navigate from the top of the page.
 *
 * Probe history (before the fix, recorded 2026-12-15): the
 * always-mounted entity-name and Vec2 fields kept focus on Escape
 * (no handler, App-level Escape-clear is input-guarded), while the
 * inline multi-override editor unmounted its input on Escape and
 * stranded focus on BODY. This spec pins the post-fix contract for
 * every Inspector Escape path reachable end-to-end.
 *
 * Config: playwright.task114.config.ts (port 5291, 1280x800).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const SEED_ID = "t114-hero";

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.load_scene_json === "function" &&
      typeof (window as any).__editorTest__.get_scene_snapshot === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

async function seedHero(page: Page): Promise<void> {
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.load_scene_json === "function" &&
      typeof (window as any).__editorTest__.get_scene_snapshot === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.evaluate((entityId) => {
    (window as any).__editorTest__.load_scene_json(
      JSON.stringify({
        version: "0.1",
        scene_id: "task114-escape-focus",
        name: "Task114 Escape",
        entities: [
          {
            id: entityId,
            name: "SeedHero",
            components: [
              { type_id: "editor.Name", values: { name: "SeedHero" } },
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
  }, SEED_ID);
  await expect(
    page.locator(`[data-testid="hierarchy-entity-${SEED_ID}"]`),
  ).toBeVisible({ timeout: 10_000 });
}

type ActiveInfo = { tag: string; testId: string | null; value: string | null };

async function activeInfo(page: Page): Promise<ActiveInfo> {
  return page.evaluate(() => {
    const el = document.activeElement as HTMLInputElement | null;
    return {
      tag: el?.tagName ?? "NONE",
      testId: el?.getAttribute("data-testid") ?? null,
      value: typeof el?.value === "string" ? el.value : null,
    };
  });
}

async function entityName(page: Page, id: string): Promise<string | null> {
  return page.evaluate((entityId) => {
    const raw = (window as any).__editorTest__.get_scene_snapshot?.();
    const doc = typeof raw === "string" ? JSON.parse(raw) : raw;
    const ent = (doc?.entities ?? []).find((e: any) => e.id === entityId);
    return (ent?.name as string) ?? null;
  }, id);
}

/** Setup normalization only: park focus on <body> before the journey. */
async function parkFocusOnBody(page: Page): Promise<void> {
  await page.evaluate(() => {
    (document.activeElement as HTMLElement | null)?.blur?.();
  });
  await expect.poll(async () => (await activeInfo(page)).tag).toBe("BODY");
}

/**
 * Tab (keyboard only) until the wanted testid is focused. A single
 * BODY transit is the browser wrapping past the last tabbable
 * element back to the top of the page; focus is only "lost" if it
 * parks on BODY for consecutive tabs.
 */
async function tabUntil(
  page: Page,
  testId: string,
  maxTabs = 200,
): Promise<ActiveInfo> {
  let info = await activeInfo(page);
  let bodyStreak = 0;
  for (let i = 0; i < maxTabs && info.testId !== testId; i++) {
    await page.keyboard.press("Tab");
    info = await activeInfo(page);
    bodyStreak = info.tag === "BODY" ? bodyStreak + 1 : 0;
    expect(
      bodyStreak,
      `focus parked on BODY while tabbing to ${testId}`,
    ).toBeLessThanOrEqual(1);
  }
  expect(info.testId, `tabbing never reached ${testId}`).toBe(testId);
  return info;
}

test("entity-name field: Escape reverts the draft and returns focus to the hierarchy row", async ({
  page,
}) => {
  await boot(page);
  await seedHero(page);
  await parkFocusOnBody(page);

  // Select the seeded entity by keyboard: tab to its row, Enter selects.
  await tabUntil(page, `hierarchy-entity-${SEED_ID}`);
  await page.keyboard.press("Enter");
  await expect(
    page.locator(`[data-testid="entity-name-${SEED_ID}"]`),
  ).toBeVisible({ timeout: 10_000 });

  // Tab into the Inspector name field and dirty the draft.
  await tabUntil(page, `entity-name-${SEED_ID}`);
  await page.keyboard.press("Control+A");
  await page.keyboard.type("DraftName");

  // TASK-114 / AC1: Escape cancels the edit and focus returns to the
  // invoker hierarchy row — observable, never BODY.
  await page.keyboard.press("Escape");
  await expect
    .poll(async () => (await activeInfo(page)).testId, { timeout: 10_000 })
    .toBe(`hierarchy-entity-${SEED_ID}`);
  expect((await activeInfo(page)).tag).not.toBe("BODY");

  // The draft was discarded: the committed name and the field value
  // both still hold the original.
  expect(await entityName(page, SEED_ID)).toBe("SeedHero");
  await expect(
    page.locator(`[data-testid="entity-name-${SEED_ID}"]`),
  ).toHaveValue("SeedHero");

  // Focus is genuinely usable from the row: treeview navigation
  // reselects without a BODY transit.
  await page.keyboard.press("ArrowDown");
  expect((await activeInfo(page)).testId).toBe(`hierarchy-entity-${SEED_ID}`);
});

test("Vec2 component field: Escape reverts the draft and returns focus to the hierarchy row", async ({
  page,
}) => {
  await boot(page);
  await seedHero(page);
  await parkFocusOnBody(page);

  await tabUntil(page, `hierarchy-entity-${SEED_ID}`);
  await page.keyboard.press("Enter");
  await expect(
    page.locator(`[data-testid="entity-name-${SEED_ID}"]`),
  ).toBeVisible({ timeout: 10_000 });

  // Tab into the translation.x field and dirty the draft.
  await tabUntil(page, `field-translation-x`);
  await page.keyboard.press("Control+A");
  await page.keyboard.type("999");

  await page.keyboard.press("Escape");
  await expect
    .poll(async () => (await activeInfo(page)).testId, { timeout: 10_000 })
    .toBe(`hierarchy-entity-${SEED_ID}`);
  expect((await activeInfo(page)).tag).not.toBe("BODY");
  await expect(page.locator('[data-testid="field-translation-x"]')).toHaveValue(
    "10",
  );
});

test("multi-select mixed override: Escape closes the editor and returns focus to the Mixed pill", async ({
  page,
}) => {
  await boot(page);
  // Two entities sharing Transform2D with a divergent scalar field
  // (rotation) so the multi-inspector renders a Mixed pill whose
  // override input unmounts on Escape.
  await page.evaluate(() => {
    (window as any).__editorTest__.load_scene_json(
      JSON.stringify({
        version: "0.1",
        scene_id: "task114-multi-escape",
        name: "Task114 Multi",
        entities: [
          {
            id: "t114-a",
            name: "Alpha",
            components: [
              {
                type_id: "Transform2D",
                values: {
                  translation: { x: 10, y: 0 },
                  rotation: 0,
                  scale: { x: 1, y: 1 },
                },
              },
            ],
          },
          {
            id: "t114-b",
            name: "Bravo",
            components: [
              {
                type_id: "Transform2D",
                values: {
                  translation: { x: 10, y: 0 },
                  rotation: 5,
                  scale: { x: 1, y: 1 },
                },
              },
            ],
          },
        ],
      }),
    );
  });
  await expect(
    page.locator('[data-testid="hierarchy-entity-t114-a"]'),
  ).toBeVisible({
    timeout: 10_000,
  });
  await expect(
    page.locator('[data-testid="hierarchy-entity-t114-b"]'),
  ).toBeVisible({
    timeout: 10_000,
  });

  // Ctrl+click both rows (multi-select setup; the Escape journey
  // itself is keyboard-only from here).
  await page
    .locator('[data-testid="hierarchy-entity-t114-a"]')
    .click({ modifiers: ["ControlOrMeta"] });
  await page
    .locator('[data-testid="hierarchy-entity-t114-b"]')
    .click({ modifiers: ["ControlOrMeta"] });
  await expect(page.locator('[data-testid="inspector-multi"]')).toBeVisible({
    timeout: 10_000,
  });

  const pill = page.locator('[data-testid="mixed-pill-rotation"]');
  await expect(pill).toBeVisible({ timeout: 10_000 });
  await pill.click();

  const override = page.locator('[data-testid="multi-override-rotation"]');
  await expect(override).toBeVisible({ timeout: 10_000 });
  await expect
    .poll(async () => (await activeInfo(page)).testId, { timeout: 10_000 })
    .toBe("multi-override-rotation");
  await page.keyboard.type("42");

  // TASK-114 / AC1: Escape cancels the override edit; focus returns
  // to the pill that invoked the editor — never BODY.
  await page.keyboard.press("Escape");
  await expect
    .poll(async () => (await activeInfo(page)).testId, { timeout: 10_000 })
    .toBe("mixed-pill-rotation");
  expect((await activeInfo(page)).tag).not.toBe("BODY");
  await expect(
    page.locator(
      '[data-testid="inspector-multi"] [data-testid="field-row-rotation"]',
    ),
  ).toHaveAttribute("data-field-state", "mixed");

  // Escape cancelled: the typed draft never committed, so both
  // entities keep their divergent rotation values.
  const rotations = await page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_scene_snapshot?.();
    const doc = typeof raw === "string" ? JSON.parse(raw) : raw;
    return (doc?.entities ?? [])
      .filter((e: any) => e.id === "t114-a" || e.id === "t114-b")
      .map((e: any) => {
        const comp = (e.components ?? []).find(
          (c: any) => c.type_id === "Transform2D",
        );
        return comp?.values?.rotation ?? null;
      });
  });
  expect(rotations).toEqual([0, 5]);
});
