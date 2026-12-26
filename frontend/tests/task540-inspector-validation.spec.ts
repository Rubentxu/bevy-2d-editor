/**
 * TASK-540 — Inspector field validation with inline feedback.
 *
 * Real-UI journey (bridge used only to seed the scene and to read
 * back the committed document; every edit under test is typed into
 * the real Inspector fields and committed with Tab):
 *  1. scale x = -2        -> rejected, prior value kept, inline msg
 *  2. color r = 5         -> clamped to 1, inline msg (declared max)
 *  3. translation x = abc -> prior value kept (never silent 0), msg
 *     (a number input cannot hold letters, so "abc" reads as an
 *     empty/invalid draft — the audited silent-0 path)
 *  4. entity name cleared -> reverts to current name with inline
 *     msg; inspector and hierarchy never diverge
 *  5. valid value 42      -> still commits normally after the above
 *
 * Screenshots go to $TASK540_OUT (default /tmp/task540-out).
 * Config: playwright.task540.config.ts (port 53140).
 */
import { expect, Page, test } from "@playwright/test";
import * as fs from "fs";
import * as path from "path";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { dismissOnboardingIfVisible } from "./helpers/canonical-ui";

const OUT = process.env.TASK540_OUT ?? "/tmp/task540-out";
const WASM_LOAD_TIMEOUT = 240_000;
const SEED_ID = "t540-hero";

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

async function typeIntoField(page: Page, selector: string, value: string): Promise<void> {
  const input = page.locator(selector).first();
  await input.click();
  await page.keyboard.press("Control+a");
  await page.keyboard.press("Backspace");
  if (value !== "") await page.keyboard.type(value);
}

test.describe("TASK-540 inspector validation inline", { tag: ["@full"] }, () => {
  test("negative scale rejected, color clamped, abc keeps prior, empty name reverts, valid commits", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await page.setViewportSize({ width: 1920, height: 1080 });
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForTimeout(1000);
    await dismissOnboardingIfVisible(page);

    // Setup only: seed one entity with Transform2D + Sprite2D color.
    await page.evaluate((entityId) => {
      (window as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: "task540-inspector-validation",
          name: "Task540 Validation",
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
                {
                  type_id: "editor.Sprite2D",
                  values: {
                    asset: "",
                    color: { r: 0.2, g: 0.4, b: 0.6, a: 1 },
                    anchor: "Center",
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
    await page.locator(`[data-testid="hierarchy-entity-${SEED_ID}"]`).click();
    await expect(page.locator('[data-testid="inspector-panel"]')).toBeVisible();
    await expect(page.locator('[data-testid="field-scale-x"]')).toBeVisible({
      timeout: 15_000,
    });
    await shot(page, "00-inspector-seeded");

    // 1. Negative scale: rejected, prior kept, inline message.
    await typeIntoField(page, '[data-testid="field-scale-x"]', "-2");
    await page.keyboard.press("Tab");
    await expect(page.locator('[data-testid="field-scale-error"]')).toBeVisible({
      timeout: 10_000,
    });
    await expect(page.locator('[data-testid="field-scale-error"]')).toContainText(
      "greater than 0",
    );
    await expect(page.locator('[data-testid="field-scale-x"]')).toHaveValue("1");
    // Accessible association: input points at the message.
    await expect(page.locator('[data-testid="field-scale-x"]')).toHaveAttribute(
      "aria-describedby",
      "field-scale-error-msg",
    );
    expect(
      await componentValue(page, SEED_ID, "editor.Transform2D", "scale"),
    ).toEqual({ x: 1, y: 1 });
    await shot(page, "01-negative-scale-rejected");

    // 2. Color r = 5: clamped to the declared max 1, inline message.
    await typeIntoField(page, '[data-testid="field-color-r"]', "5");
    await page.keyboard.press("Tab");
    await expect(page.locator('[data-testid="field-color-error"]')).toBeVisible({
      timeout: 10_000,
    });
    await expect(page.locator('[data-testid="field-color-error"]')).toContainText(
      "clamped to 1",
    );
    await expect(page.locator('[data-testid="field-color-r"]')).toHaveValue("1");
    await expect
      .poll(
        async () =>
          await componentValue(page, SEED_ID, "editor.Sprite2D", "color"),
        { timeout: 10_000 },
      )
      .toEqual({ r: 1, g: 0.4, b: 0.6, a: 1 });
    await shot(page, "02-color-clamped");

    // 3. Non-numeric translation x: prior kept (never silent 0), message.
    await typeIntoField(page, '[data-testid="field-translation-x"]', "abc");
    await page.keyboard.press("Tab");
    await expect(
      page.locator('[data-testid="field-translation-error"]'),
    ).toBeVisible({ timeout: 10_000 });
    await expect(
      page.locator('[data-testid="field-translation-error"]'),
    ).toContainText("must be a number");
    await expect(page.locator('[data-testid="field-translation-x"]')).toHaveValue(
      "10",
    );
    expect(
      await componentValue(page, SEED_ID, "editor.Transform2D", "translation"),
    ).toEqual({ x: 10, y: 0 });
    await shot(page, "03-abc-kept-prior");

    // 4. Empty entity name: reverts to current name with inline message.
    await typeIntoField(page, `[data-testid="entity-name-${SEED_ID}"]`, "");
    await page.keyboard.press("Tab");
    await expect(
      page.locator(`[data-testid="entity-name-error-${SEED_ID}"]`),
    ).toBeVisible({ timeout: 10_000 });
    await expect(
      page.locator(`[data-testid="entity-name-error-${SEED_ID}"]`),
    ).toContainText("must not be empty");
    await expect(page.locator(`[data-testid="entity-name-${SEED_ID}"]`)).toHaveValue(
      "SeedHero",
    );
    await expect(
      page.locator(`[data-testid="hierarchy-entity-${SEED_ID}"]`),
    ).toContainText("SeedHero");
    expect((await snapshotEntity(page, SEED_ID))?.name).toBe("SeedHero");
    await shot(page, "04-empty-name-reverted");

    // 5. Valid values still commit normally after the rejections above.
    await typeIntoField(page, '[data-testid="field-translation-x"]', "42");
    await page.keyboard.press("Tab");
    await expect
      .poll(
        async () =>
          await componentValue(page, SEED_ID, "editor.Transform2D", "translation"),
        { timeout: 10_000 },
      )
      .toEqual({ x: 42, y: 0 });
    await shot(page, "05-valid-value-commits");
  });
});
