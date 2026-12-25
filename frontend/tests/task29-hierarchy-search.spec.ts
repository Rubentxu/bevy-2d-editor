import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-29 — hierarchy search keeps ancestors (browser proof).
 *
 * Before TASK-29 the panel search filtered rows by name only, so
 * searching a grandchild dropped its ancestors and the match lost
 * its tree context. Now the match renders together with its
 * ancestors at their true indentation depths, and selecting the
 * match behaves exactly as before.
 *
 * Run:
 *   npx playwright test tests/task29-hierarchy-search.spec.ts \
 *     --config=playwright.domain.config.ts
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

async function rowPaddingLeft(page: Page, entityId: string): Promise<string> {
  return page
    .locator(`[data-testid="hierarchy-entity-${entityId}"]`)
    .evaluate((el) => (el as HTMLElement).style.paddingLeft);
}

const TREE_SCENE = {
  version: "0.1",
  scene_id: "task29-tree",
  name: "Task29 Tree",
  entities: [
    {
      id: "t29-root",
      name: "Alpha Root",
      parent: null,
      components: [{ type_id: "Transform2D", values: {} }],
    },
    {
      id: "t29-mid",
      name: "Alpha Mid",
      parent: "t29-root",
      components: [{ type_id: "Transform2D", values: {} }],
    },
    {
      id: "t29-leaf",
      name: "Needle Leaf",
      parent: "t29-mid",
      components: [{ type_id: "Sprite2D", values: {} }],
    },
    {
      id: "t29-sibling",
      name: "Alpha Sibling",
      parent: "t29-root",
      components: [{ type_id: "Transform2D", values: {} }],
    },
    {
      id: "t29-other",
      name: "Other Root",
      parent: null,
      components: [{ type_id: "Transform2D", values: {} }],
    },
  ],
};

test.describe("TASK-29 hierarchy search", { tag: ["@domain"] }, () => {
  test.beforeEach(async ({ page }) => {
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page);
    await dismissWelcomeIfPresent(page);
  });

  test("searching a grandchild keeps ancestors indented and selectable", async ({
    page,
  }) => {
    await loadJsonScene(page, TREE_SCENE);
    for (const id of [
      "t29-root",
      "t29-mid",
      "t29-leaf",
      "t29-sibling",
      "t29-other",
    ]) {
      await expect(
        page.locator(`[data-testid="hierarchy-entity-${id}"]`),
      ).toBeVisible({ timeout: 10_000 });
    }

    // Baseline indentation from the indexed depths: 8 / 24 / 40 px.
    expect(await rowPaddingLeft(page, "t29-root")).toBe("8px");
    expect(await rowPaddingLeft(page, "t29-mid")).toBe("24px");
    expect(await rowPaddingLeft(page, "t29-leaf")).toBe("40px");

    const search = page.locator('[data-testid="hierarchy-search"]');
    await search.fill("needle");

    // Ancestors of the match stay visible with the same indentation;
    // non-matching branches are hidden.
    await expect(
      page.locator('[data-testid="hierarchy-entity-t29-root"]'),
    ).toBeVisible();
    await expect(
      page.locator('[data-testid="hierarchy-entity-t29-mid"]'),
    ).toBeVisible();
    await expect(
      page.locator('[data-testid="hierarchy-entity-t29-leaf"]'),
    ).toBeVisible();
    await expect(
      page.locator('[data-testid="hierarchy-entity-t29-sibling"]'),
    ).toHaveCount(0);
    await expect(
      page.locator('[data-testid="hierarchy-entity-t29-other"]'),
    ).toHaveCount(0);
    expect(await rowPaddingLeft(page, "t29-root")).toBe("8px");
    expect(await rowPaddingLeft(page, "t29-mid")).toBe("24px");
    expect(await rowPaddingLeft(page, "t29-leaf")).toBe("40px");

    // Selection behavior preserved: clicking the match selects it.
    await page.locator('[data-testid="hierarchy-entity-t29-leaf"]').click();
    await expect(
      page.locator('[data-testid="hierarchy-entity-t29-leaf"]'),
    ).toHaveClass(/selected/);

    // Clearing the search restores every row.
    await search.fill("");
    await expect(
      page.locator('[data-testid="hierarchy-entity-t29-sibling"]'),
    ).toBeVisible();
    await expect(
      page.locator('[data-testid="hierarchy-entity-t29-other"]'),
    ).toBeVisible();
  });

  test("malformed parents do not hang the panel and surface a warning", async ({
    page,
  }) => {
    await loadJsonScene(page, {
      version: "0.1",
      scene_id: "task29-malformed",
      name: "Task29 Malformed",
      entities: [
        {
          id: "t29-orphan",
          name: "Orphan Entity",
          parent: "t29-ghost",
          components: [{ type_id: "Transform2D", values: {} }],
        },
        {
          id: "t29-child",
          name: "Child Of Orphan",
          parent: "t29-orphan",
          components: [{ type_id: "Transform2D", values: {} }],
        },
      ],
    });

    // Rows render (bounded wait = termination proof at UI level).
    await expect(
      page.locator('[data-testid="hierarchy-entity-t29-orphan"]'),
    ).toBeVisible({ timeout: 10_000 });
    await expect(
      page.locator('[data-testid="hierarchy-entity-t29-child"]'),
    ).toBeVisible({ timeout: 10_000 });

    // The warning banner must agree with what the engine snapshot
    // actually retained: visible iff a parent id dangles.
    const snapshot = await page.evaluate(() => {
      const raw = (window as any).__editorTest__.get_scene_snapshot();
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    });
    const retained = (snapshot?.entities ?? []) as Array<{
      id: string;
      parent?: string | null;
    }>;
    const knownIds = new Set(retained.map((e) => e.id));
    const hasDanglingParent = retained.some(
      (e) => e.parent != null && !knownIds.has(e.parent),
    );
    const banner = page.locator('[data-testid="hierarchy-tree-warning"]');
    if (hasDanglingParent) {
      await expect(banner).toBeVisible({ timeout: 10_000 });
      await expect(banner).toContainText(/missing parent/i);
    } else {
      // Engine normalized the fixture away: panel agrees (no banner).
      await expect(banner).toHaveCount(0);
    }
  });
});
