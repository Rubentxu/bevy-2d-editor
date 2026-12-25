import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task97-focus-after-create (TASK-97) — creating an entity must move
 * keyboard focus to the new entity, on both creation paths.
 *
 * Real user flow only: the scene is seeded through the bridge (test
 * setup), then every create/edit/play step is driven by keyboard
 * events (test 1) or a plain mouse click on the create button
 * (test 2). The bridge snapshot is used solely to cross-check the
 * observable document state.
 *
 * UX walkthrough cycle 3 (B1/F9): after pressing `n` the selection
 * moved to the new entity but `document.activeElement` stayed on
 * BODY, forcing keyboard users to tab from the top of the page to
 * reach the entity they just created. The mouse path had the same
 * hole: the new row appeared selected, but focus stayed on the
 * "+ Add Entity" button.
 *
 * Config: playwright.task97.config.ts (port 5281, 1280x800).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const SEED_ID = "t97-hero";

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
  // The wasm-pack vite plugin can trigger a full page reload while
  // the first build lands; re-await the bridge right before seeding.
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
        scene_id: "task97-focus-after-create",
        name: "Task97 Focus",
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

type ActiveInfo = { tag: string; testId: string | null };

async function activeInfo(page: Page): Promise<ActiveInfo> {
  return page.evaluate(() => {
    const el = document.activeElement as HTMLElement | null;
    return {
      tag: el?.tagName ?? "NONE",
      testId: el?.getAttribute("data-testid") ?? null,
    };
  });
}

async function entityIds(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_scene_snapshot?.();
    const doc = typeof raw === "string" ? JSON.parse(raw) : raw;
    return (doc?.entities ?? []).map((e: any) => e.id as string);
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
  maxTabs = 120,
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

test("keyboard journey: n creates, focus lands on the new row, Tab edits, Play/Stop keep focus", async ({
  page,
}) => {
  await boot(page);
  await seedHero(page);
  await parkFocusOnBody(page);

  const before = await activeInfo(page);
  expect(before.tag).toBe("BODY");

  const idsBefore = await entityIds(page);
  await page.keyboard.press("n");

  // The new entity appears (snapshot diff names it) and is selected.
  await expect
    .poll(async () => (await entityIds(page)).length, {
      timeout: 10_000,
    })
    .toBe(idsBefore.length + 1);
  const idsAfter = await entityIds(page);
  const newId = idsAfter.find((id) => !idsBefore.includes(id)) as string;
  const newRow = page.locator(`[data-testid="hierarchy-entity-${newId}"]`);
  await expect(newRow).toBeVisible({ timeout: 10_000 });
  await expect(newRow).toHaveAttribute("aria-selected", "true");

  // TASK-97 / AC1: focus must land on the new row, not stay on BODY.
  await expect
    .poll(async () => (await activeInfo(page)).testId, { timeout: 10_000 })
    .toBe(`hierarchy-entity-${newId}`);

  // Escape from the focused row clears the selection (App-level
  // handler) without dropping DOM focus to BODY, and treeview
  // arrow navigation reselects the row with focus intact.
  await page.keyboard.press("Escape");
  await expect(newRow).toHaveAttribute("aria-selected", "false");
  expect((await activeInfo(page)).testId).toBe(`hierarchy-entity-${newId}`);
  await page.keyboard.press("ArrowDown");
  await expect(newRow).toHaveAttribute("aria-selected", "true");
  expect((await activeInfo(page)).testId).toBe(`hierarchy-entity-${newId}`);

  // AC2: Tab from the new row reaches its Inspector name field and
  // the value can be edited by keyboard without losing focus.
  await tabUntil(page, `entity-name-${newId}`);
  const nameBefore = await entityName(page, newId);
  expect(nameBefore).toBeTruthy();
  await page.keyboard.press("Control+A");
  await page.keyboard.type("KeyboardCreated");
  // Tab commits on blur and carries focus to the next control.
  await page.keyboard.press("Tab");
  await expect
    .poll(async () => entityName(page, newId), { timeout: 10_000 })
    .toBe("KeyboardCreated");
  const afterEdit = await activeInfo(page);
  expect(afterEdit.tag).not.toBe("BODY");
  expect(afterEdit.testId).not.toBe(`entity-name-${newId}`);

  // Play/Stop by keyboard only: tab to the visible Play button,
  // Space toggles, and focus stays on the same button both ways.
  await tabUntil(page, "play-btn", 200);
  await page.keyboard.press(" ");
  // Two stop-btns exist in the DOM (known F8 duplicate); either
  // visible one proves Play mode, focus retention is asserted via
  // activeElement below.
  await expect(
    page.locator('[data-testid="stop-btn"]:visible').first(),
  ).toBeVisible({
    timeout: 10_000,
  });
  await expect
    .poll(async () => (await activeInfo(page)).testId, { timeout: 10_000 })
    .toBe("stop-btn");

  await page.keyboard.press(" ");
  await expect(
    page.locator('[data-testid="play-btn"]:visible').first(),
  ).toBeVisible({
    timeout: 10_000,
  });
  await expect
    .poll(async () => (await activeInfo(page)).testId, { timeout: 10_000 })
    .toBe("play-btn");

  // The created+renamed entity survives the whole journey.
  expect(await entityName(page, newId)).toBe("KeyboardCreated");
});

test("mouse create path: clicking + Add Entity also lands focus on the new row", async ({
  page,
}) => {
  await boot(page);
  await seedHero(page);

  const idsBefore = await entityIds(page);
  await page.locator('[data-testid="add-entity-btn"]').click();

  await expect
    .poll(async () => (await entityIds(page)).length, {
      timeout: 10_000,
    })
    .toBe(idsBefore.length + 1);
  const idsAfter = await entityIds(page);
  const newId = idsAfter.find((id) => !idsBefore.includes(id)) as string;
  const newRow = page.locator(`[data-testid="hierarchy-entity-${newId}"]`);
  await expect(newRow).toBeVisible({ timeout: 10_000 });
  await expect(newRow).toHaveAttribute("aria-selected", "true");

  // Same gesture as the `n` path: focus follows the new entity even
  // though the click left focus on the create button.
  await expect
    .poll(async () => (await activeInfo(page)).testId, { timeout: 10_000 })
    .toBe(`hierarchy-entity-${newId}`);
});
