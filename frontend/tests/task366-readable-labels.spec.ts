import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-366 — readable labels on the first screen.
 *
 * Hierarchy rows lead with a legible label (usable entity name, then
 * the editor.Name component, then a generated `Entity N`); the raw
 * `ent_…` id is visible text only as an attenuated disambiguator
 * behind a duplicated label, and otherwise lives in the title
 * tooltip. The Runtime Preview rebuild line and the Sprite2D asset
 * diagnostic lead with readable sentences, keeping the exact
 * bridge wording in collapsed details.
 *
 * Run:
 *   npx playwright test --config=playwright.task366.config.ts
 */

async function loadJsonScene(page: Page, scene: unknown): Promise<void> {
  await page.evaluate((json) => {
    (window as any).__editorTest__.load_scene_json(json);
  }, JSON.stringify(scene));
}

async function rowInnerText(page: Page, entityId: string): Promise<string> {
  return page
    .locator(`[data-testid="hierarchy-entity-${entityId}"]`)
    .evaluate((el) => (el as HTMLElement).innerText);
}

const LABEL_SCENE = {
  version: "0.1",
  scene_id: "task366-labels",
  name: "Task366 Labels",
  entities: [
    {
      id: "ent_1111111111111_a1",
      name: "Hero",
      parent: null,
      components: [{ type_id: "editor.Transform2D", values: {} }],
    },
    {
      id: "ent_2222222222222_b2",
      name: "",
      parent: null,
      components: [{ type_id: "editor.Name", values: { name: "Sidekick" } }],
    },
    {
      id: "ent_3333333333333_c3",
      name: "",
      parent: null,
      components: [],
    },
    {
      id: "ent_4444444444444_d4",
      name: "ent_4444444444444_d4",
      parent: null,
      components: [],
    },
    {
      id: "ent_5555555555555_e5",
      name: "Twin",
      parent: null,
      components: [],
    },
    {
      id: "ent_6666666666666_f6",
      name: "Twin",
      parent: null,
      components: [],
    },
    {
      id: "ent_7777777777777_g7",
      name: "Ghost Sprite",
      parent: null,
      components: [
        {
          type_id: "editor.Sprite2D",
          values: { asset: "ghost-task366.png" },
        },
      ],
    },
  ],
};

test.describe("TASK-366 readable labels", { tag: ["@domain"] }, () => {
  test.beforeEach(async ({ page }) => {
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page);
  });

  test("hierarchy rows lead with legible labels, raw id only secondary", async ({
    page,
  }) => {
    await loadJsonScene(page, LABEL_SCENE);

    const cases: Array<[string, string]> = [
      ["ent_1111111111111_a1", "Hero"],
      ["ent_2222222222222_b2", "Sidekick"],
      ["ent_3333333333333_c3", "Entity 1"],
      ["ent_4444444444444_d4", "Entity 2"],
      ["ent_5555555555555_e5", "Twin"],
      ["ent_6666666666666_f6", "Twin"],
      ["ent_7777777777777_g7", "Ghost Sprite"],
    ];
    for (const [id, label] of cases) {
      const row = page.locator(`[data-testid="hierarchy-entity-${id}"]`);
      await expect(row).toBeVisible({ timeout: 10_000 });
      await expect(row.locator(".name")).toHaveText(label);
      // The raw id is preserved as secondary detail (tooltip).
      await expect(row.locator(".name")).toHaveAttribute(
        "title",
        `${label} (${id})`,
      );
    }

    // Unique labels: no visible id text anywhere in the row.
    for (const [id] of cases.slice(0, 4)) {
      const row = page.locator(`[data-testid="hierarchy-entity-${id}"]`);
      await expect(row.locator(".id")).toHaveCount(0);
      expect(await rowInnerText(page, id)).not.toContain(id);
    }

    // Duplicated label: id visible only attenuated behind the name.
    for (const id of ["ent_5555555555555_e5", "ent_6666666666666_f6"]) {
      const row = page.locator(`[data-testid="hierarchy-entity-${id}"]`);
      await expect(row.locator(".id")).toHaveText(id);
      await expect(row.locator(".name")).toHaveText("Twin");
    }

    await page.screenshot({ path: "/tmp/task366-labels.png" });
  });

  test("created entity gets a legible label and a legible inspector field", async ({
    page,
  }) => {
    await page.locator('[data-testid="add-entity-btn"]').first().click();

    // TASK-358 template: the new row is named `Entity N` (not ent_…).
    await expect(
      page.locator('[data-testid^="hierarchy-entity-ent_"] .name'),
    ).toHaveText(/^Entity \d+$/, { timeout: 10_000 });
    const visibleRows = page.locator('[data-testid^="hierarchy-entity-ent_"]');
    const rowText = await visibleRows.first().evaluate(
      (el) => (el as HTMLElement).innerText,
    );
    expect(rowText).not.toContain("ent_");
    expect(rowText).toMatch(/^[^ ]+ *\n?Entity \d+/);

    // Identity zone: raw id only as secondary tooltip detail.
    const idChip = page.locator('[data-testid^="entity-id-display-ent_"]');
    await expect(idChip).toHaveText("ID");
    expect(await idChip.getAttribute("title")).toContain("ent_");

    // Initial inspector for the new entity: legible field labels.
    const spriteField = page.locator('[data-testid="sprite-asset-field"]');
    await expect(spriteField).toBeVisible({ timeout: 10_000 });
    await expect(spriteField).toContainText("Image");
    await expect(spriteField).not.toContainText("asset path");

    await page.screenshot({ path: "/tmp/task366-created.png" });
  });

  test("first screen rebuild line is readable, exact kind in details", async ({
    page,
  }) => {
    const rebuild = page.locator('[data-testid="rpi-rebuild-cause"]');
    await expect(rebuild).toContainText("Last rebuilt", { timeout: 15_000 });
    const visibleText = await rebuild.evaluate(
      (el) => (el as HTMLElement).innerText,
    );
    expect(visibleText).toContain("Last rebuilt");
    expect(visibleText).not.toContain("user_edit");
    expect(visibleText).not.toContain("Last rebuild:");

    await page
      .locator('[data-testid="rpi-rebuild-diagnostic"] summary')
      .click();
    await expect(
      page.locator('[data-testid="rpi-rebuild-diagnostic"]'),
    ).toContainText("Last rebuild: user_edit");
  });

  test("missing sprite image: readable warning, exact text in details", async ({
    page,
  }) => {
    await loadJsonScene(page, LABEL_SCENE);
    const row = page.locator(
      '[data-testid="hierarchy-entity-ent_7777777777777_g7"]',
    );
    await expect(row).toBeVisible({ timeout: 10_000 });
    await row.click();

    const diagnostic = page.locator(
      '[data-testid="sprite-asset-diagnostic"]',
    );
    await expect(diagnostic).toBeVisible({ timeout: 15_000 });
    await expect(diagnostic).toContainText("ghost-task366.png");
    const visibleText = await diagnostic.evaluate(
      (el) => (el as HTMLElement).innerText,
    );
    expect(visibleText).toContain("magenta placeholder");
    expect(visibleText).not.toContain("resources/");

    await page
      .locator('[data-testid="sprite-asset-diagnostic-details"] summary')
      .click();
    await expect(
      page.locator('[data-testid="sprite-asset-diagnostic-details"]'),
    ).toContainText("is not in resources/ - showing magenta fallback");

    await page.screenshot({ path: "/tmp/task366-missing-image.png" });
  });
});
