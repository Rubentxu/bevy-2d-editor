/**
 * TASK-154 — Enter in the Inspector commits the field value.
 *
 * Real-UI journey (bridge used only to seed the scene and to read
 * back the committed document; every edit under test is typed by
 * keyboard into the real Inspector fields):
 *  1. Select the seeded entity in the hierarchy.
 *  2. Type 42 into the Vec2 translation.x field; the document must
 *     still hold 10 BEFORE Enter, and must hold 42 AFTER Enter —
 *     with no blur/click-away in between. Play must NOT activate.
 *  3. Same Enter-commit contract on a plain number field
 *     (rotation) and on a plain text field (editor.Name.name).
 *  4. AC2: a brand-new entity created via "+ Add Entity" is
 *     locatable — its hierarchy row exists and the Inspector shows
 *     it ready to draw (TASK-358 creation template: Transform2D +
 *     Sprite2D), with no "No components" empty state.
 *
 * Screenshots go to $TASK154_OUT (default /tmp/ux-fix-154).
 * Config: playwright.task154.config.ts (port 53154).
 */
import { expect, Page, test } from "@playwright/test";
import * as fs from "fs";
import * as path from "path";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { dismissOnboardingIfVisible } from "./helpers/canonical-ui";

const OUT = process.env.TASK154_OUT ?? "/tmp/ux-fix-154";
// 240s: the dev WASM engine start under the shared `bld e2e` slice
// exceeded 120s in the first reproduction run (waitForEditorReady
// timeout, before any field was touched).
const WASM_LOAD_TIMEOUT = 240_000;
const SEED_ID = "t154-hero";

async function shot(page: Page, name: string): Promise<void> {
  fs.mkdirSync(OUT, { recursive: true });
  await page.screenshot({ path: path.join(OUT, `${name}.png`) });
}

async function snapshotEntity(page: Page, entityId: string): Promise<any> {
  return page.evaluate((id) => {
    const raw = (window as any).__editorTest__.get_scene_snapshot?.();
    const doc = typeof raw === "string" ? JSON.parse(raw) : raw;
    return (doc?.entities ?? []).find((e: any) => e.id === id) ?? null;
  }, entityId);
}

async function componentValue(
  page: Page,
  entityId: string,
  typeId: string,
  field: string,
): Promise<any> {
  const ent = await snapshotEntity(page, entityId);
  return ent?.components?.find((c: any) => c.type_id === typeId)?.values?.[
    field
  ];
}

async function expectPlayNotActive(page: Page): Promise<void> {
  const badge = (
    await page.locator('[data-testid="mode-context-bar-mode"]').innerText()
  ).trim();
  expect(badge).not.toBe("Play");
  await expect(page.locator('[data-testid="play-btn"]')).toBeVisible();
  await expect(page.locator('[data-testid="stop-btn"]')).toHaveCount(0);
  await expect(page.locator('[data-testid="game-overlay"]')).toHaveCount(0);
}

async function typeIntoField(
  page: Page,
  selector: string,
  value: string,
): Promise<void> {
  const input = page.locator(selector).first();
  await input.click();
  await page.keyboard.press("Control+a");
  await page.keyboard.type(value);
}

test.describe("TASK-154 inspector Enter commits the field", { tag: ["@full"] }, () => {
  test("Enter commits Vec2, number and text fields without activating Play; new entity is marked", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await page.setViewportSize({ width: 1920, height: 1080 });
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForTimeout(1000);
    await dismissOnboardingIfVisible(page);

    // Setup only: seed one entity carrying a Vec2 field, a plain
    // number field and a plain text field.
    await page.evaluate((entityId) => {
      (window as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: "task154-inspector-enter",
          name: "Task154 Enter",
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
    ).toBeVisible({ timeout: 15_000 });

    // Select the entity through the real hierarchy row.
    await page.locator(`[data-testid="hierarchy-entity-${SEED_ID}"]`).click();
    await expect(page.locator('[data-testid="inspector-panel"]')).toBeVisible();
    await expect(page.locator('[data-testid="field-translation-x"]')).toBeVisible({
      timeout: 15_000,
    });
    await shot(page, "00-inspector-seeded");

    // 1. Vec2 field: type 42, Enter must commit (no blur needed).
    await typeIntoField(page, '[data-testid="field-translation-x"]', "42");
    await expect(page.locator('[data-testid="field-translation-x"]')).toHaveValue(
      "42",
    );
    // Before Enter the committed document still holds the old value.
    expect(
      await componentValue(page, SEED_ID, "editor.Transform2D", "translation"),
    ).toEqual({ x: 10, y: 0 });
    await shot(page, "01-typed-42-before-enter");
    await page.keyboard.press("Enter");
    await expect
      .poll(
        async () =>
          await componentValue(page, SEED_ID, "editor.Transform2D", "translation"),
        { timeout: 10_000 },
      )
      .toEqual({ x: 42, y: 0 });
    await expectPlayNotActive(page);
    await shot(page, "02-after-enter-vec2-committed");

    // 2. Plain number field (rotation): Enter commits too.
    // Integer value: a decimal typed char-by-char hits a pre-existing
    // controlled-number-input quirk ("." is lost when the draft is
    // stored as Number), which is unrelated to the Enter contract.
    await typeIntoField(
      page,
      '[data-testid="component-editor.Transform2D"] [aria-label="rotation"]',
      "3",
    );
    expect(
      await componentValue(page, SEED_ID, "editor.Transform2D", "rotation"),
    ).toBe(0);
    await page.keyboard.press("Enter");
    await expect
      .poll(
        async () =>
          await componentValue(page, SEED_ID, "editor.Transform2D", "rotation"),
        { timeout: 10_000 },
      )
      .toBe(3);
    await expectPlayNotActive(page);
    await shot(page, "03-after-enter-rotation-committed");

    // 3. Plain text field (editor.Name.name): Enter commits too.
    await typeIntoField(
      page,
      '[data-testid="field-row-name"] input',
      "RenamedHero",
    );
    expect(
      await componentValue(page, SEED_ID, "editor.Name", "name"),
    ).toBe("SeedHero");
    await page.keyboard.press("Enter");
    await expect
      .poll(
        async () =>
          await componentValue(page, SEED_ID, "editor.Name", "name"),
        { timeout: 10_000 },
      )
      .toBe("RenamedHero");
    await expectPlayNotActive(page);
    await shot(page, "04-after-enter-text-committed");

    // 4. AC2 (TASK-358): a freshly created entity is locatable and
    // already carries Transform2D + Sprite2D — the Inspector shows
    // their cards instead of the "No components" empty state.
    await page.locator('[data-testid="add-entity-btn"]').first().click();
    await page.waitForTimeout(800);
    await expect(
      page.locator('[data-testid="entity-no-components"]'),
    ).toHaveCount(0, { timeout: 15_000 });
    await expect(
      page.locator('[data-testid="component-editor.Transform2D"]'),
    ).toBeVisible({ timeout: 15_000 });
    await expect(
      page.locator('[data-testid="component-editor.Sprite2D"]'),
    ).toBeVisible({ timeout: 15_000 });
    await shot(page, "05-new-entity-visible-template");
  });
});
