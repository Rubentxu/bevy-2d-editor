import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-545 — hierarchy search with no matches shows an empty state.
 *
 * Before TASK-545, searching without coincidences (UX audit
 * /tmp/ux-audit-1 shot 13: 2 entities + Search 'zzzz-no-match')
 * left the panel blank under the reparent hint with no message,
 * while the statusbar kept counting '2 entities' (the total).
 *
 * Defined behavior (real app, this spec):
 *  1. No match -> the panel itself reads
 *     'Ninguna entidad coincide con <texto>' (with the searched
 *     text) and offers 'Limpiar búsqueda', which restores the
 *     full list. The statusbar keeps counting the total.
 *  2. Match -> filtered list unchanged, no empty message.
 *  3. Empty scene without a search -> the TASK-543 example CTA
 *     stays intact (distinct state, never replaced) — even if a
 *     query is typed there, no search-empty message appears.
 *
 * Run:
 *   ./node_modules/.bin/playwright test \
 *     tests/task545-hierarchy-search-empty.spec.ts \
 *     --config=playwright.task545.config.ts   (port 53187)
 */

async function dismissWelcomeIfPresent(page: Page): Promise<void> {
  await page.waitForTimeout(500);
  const overlay = page.locator('[data-testid="welcome-overlay"]');
  if ((await overlay.count()) === 0) return;
  const skipBtn = overlay.locator('[data-testid="welcome-skip-btn"]');
  try {
    await skipBtn.click({ force: true, timeout: 5_000 });
    await expect(overlay).not.toBeVisible({ timeout: 5_000 });
  } catch {
    /* overlay may have unmounted itself; safe to continue */
  }
}

async function loadJsonScene(page: Page, scene: unknown): Promise<void> {
  await page.evaluate((json) => {
    (window as any).__editorTest__.load_scene_json(json);
  }, JSON.stringify(scene));
}

const TWO_ENTITY_SCENE = {
  version: "0.1",
  scene_id: "task545-two",
  name: "Task545 Two",
  entities: [
    {
      id: "t545-alpha",
      name: "Alpha Root",
      parent: null,
      components: [{ type_id: "Transform2D", values: {} }],
    },
    {
      id: "t545-beta",
      name: "Beta Root",
      parent: null,
      components: [{ type_id: "Transform2D", values: {} }],
    },
  ],
};

test.describe("TASK-545 hierarchy search empty state", () => {
  test.beforeEach(async ({ page }) => {
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page);
    await dismissWelcomeIfPresent(page);
  });

  test("no match -> message with the query + clear restores the list", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    await loadJsonScene(page, TWO_ENTITY_SCENE);
    await expect(
      page.locator('[data-testid="hierarchy-entity-t545-alpha"]'),
    ).toBeVisible({ timeout: 10_000 });
    await expect(
      page.locator('[data-testid="hierarchy-entity-t545-beta"]'),
    ).toBeVisible({ timeout: 10_000 });

    const search = page.locator('[data-testid="hierarchy-search"]');
    await search.fill("zzzz-no-match");

    const empty = page.locator('[data-testid="hierarchy-search-empty"]');
    await expect(empty).toBeVisible({ timeout: 10_000 });
    await expect(empty).toContainText(
      "Ninguna entidad coincide con zzzz-no-match",
    );
    await expect(
      page.locator('[data-testid^="hierarchy-entity-"]'),
    ).toHaveCount(0);
    // The statusbar still counts the total (not the visible rows).
    await expect(
      page.locator('[data-testid="status-segment-entities"]'),
    ).toContainText("2 entities");

    // Clearing through the offered action restores the full list.
    await page.locator('[data-testid="hierarchy-search-clear-btn"]').click();
    await expect(search).toHaveValue("");
    await expect(empty).toHaveCount(0);
    await expect(
      page.locator('[data-testid="hierarchy-entity-t545-alpha"]'),
    ).toBeVisible({ timeout: 10_000 });
    await expect(
      page.locator('[data-testid="hierarchy-entity-t545-beta"]'),
    ).toBeVisible({ timeout: 10_000 });
  });

  test("match -> filtered list intact, no empty message", async ({ page }) => {
    test.setTimeout(300_000);
    await loadJsonScene(page, TWO_ENTITY_SCENE);
    await expect(
      page.locator('[data-testid="hierarchy-entity-t545-beta"]'),
    ).toBeVisible({ timeout: 10_000 });

    await page.locator('[data-testid="hierarchy-search"]').fill("alpha");

    await expect(
      page.locator('[data-testid="hierarchy-entity-t545-alpha"]'),
    ).toBeVisible({ timeout: 10_000 });
    await expect(
      page.locator('[data-testid="hierarchy-entity-t545-beta"]'),
    ).toHaveCount(0);
    await expect(
      page.locator('[data-testid="hierarchy-search-empty"]'),
    ).toHaveCount(0);
  });

  test("empty scene without search -> TASK-543 example CTA intact", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    await loadJsonScene(page, {
      version: "0.1",
      scene_id: "task545-empty",
      name: "Task545 Empty",
      entities: [],
    });

    const cta = page.locator('[data-testid="hierarchy-empty-cta"]');
    await expect(cta).toBeVisible({ timeout: 10_000 });
    await expect(cta).toContainText("No entities yet");
    await expect(
      page.locator('[data-testid="hierarchy-empty-open-example-btn"]'),
    ).toBeVisible({ timeout: 10_000 });
    await expect(
      page.locator('[data-testid="hierarchy-search-empty"]'),
    ).toHaveCount(0);

    // Typing a query in the truly empty scene does not swap states:
    // the example CTA remains, and no search-empty message appears.
    await page.locator('[data-testid="hierarchy-search"]').fill("zzzz");
    await expect(cta).toBeVisible({ timeout: 10_000 });
    await expect(
      page.locator('[data-testid="hierarchy-search-empty"]'),
    ).toHaveCount(0);
  });
});
