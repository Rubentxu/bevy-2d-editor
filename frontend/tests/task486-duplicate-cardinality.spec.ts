import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { dismissOnboardingIfVisible } from "./helpers/canonical-ui";

/**
 * TASK-486 — component cardinality in the inspector.
 *
 * Policy (fixed in the Rust processor, TASK-486 AC2): components are
 * singleton per type_id on an entity. A legacy document carrying two
 * editor.Sprite2D copies loads untouched, but the inspector must:
 * 1. diagnose the duplicates (no silent deletion),
 * 2. block edits on the duplicated type (a type-only order cannot
 *    say which copy a commit targets — before the policy it rewrote
 *    the first copy no matter which card committed),
 * 3. reject adding another copy of a present type,
 * 4. let explicit per-copy removal reconcile — each remove deletes
 *    the first remaining copy — after which editing the remaining
 *    card targets that exact instance (card -> field -> destination).
 *
 * Config: playwright.task486.config.ts (own port 53186).
 */

const WASM_LOAD_TIMEOUT = 120_000;

function log486(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK486[${name}] ` + JSON.stringify(data));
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
  try {
    await dismissOnboardingIfVisible(page);
  } catch {
    /* onboarding absent or already dismissed */
  }
}

async function snapshotSprites(
  page: Page,
  entityId: string,
): Promise<string[]> {
  return page.evaluate((id) => {
    const raw = (window as any).__editorTest__.get_scene_snapshot?.();
    const doc = typeof raw === "string" ? JSON.parse(raw) : raw;
    const entity = (doc?.entities ?? []).find((e: any) => e.id === id);
    return (entity?.components ?? [])
      .filter((c: any) => c.type_id === "editor.Sprite2D")
      .map((c: any) => c.values?.asset ?? null);
  }, entityId);
}

async function loadDupEntity(page: Page, entityId: string): Promise<void> {
  await page.evaluate(
    (id) =>
      (window as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: `task486-${id}`,
          name: "TASK-486 Scene",
          entities: [
            {
              id,
              name: "Player486",
              parent: null,
              components: [
                { type_id: "editor.Transform2D", values: {} },
                { type_id: "editor.Sprite2D", values: { asset: "first.png" } },
                {
                  type_id: "editor.Sprite2D",
                  values: { asset: "second.png" },
                },
              ],
            },
          ],
        }),
      ),
    entityId,
  );
  const row = page.locator(`[data-testid="hierarchy-entity-${entityId}"]`);
  await expect(row).toBeVisible({ timeout: 30_000 });
  await row.click();
  await expect(
    page.locator('[data-testid="component-editor.Sprite2D"]').first(),
  ).toBeVisible({ timeout: 30_000 });
}

test.describe("TASK-486 duplicate cardinality in the inspector", () => {
  test("legacy duplicates: diagnosed, edit blocked, explicit removal reconciles, remaining card edits its own instance", async ({
    page,
  }) => {
    await boot(page);
    const entityId = "task486-ent-dup";
    await loadDupEntity(page, entityId);

    const before = await snapshotSprites(page, entityId);
    log486("before", { sprites: before });
    expect(before).toEqual(["first.png", "second.png"]);
    await expect(
      page.locator('[data-testid="component-editor.Sprite2D"]'),
    ).toHaveCount(2);

    // 1. Diagnostic: duplicates named, nothing deleted automatically.
    const diagnostic = page.locator(
      '[data-testid="duplicate-components-diagnostic"]',
    );
    await expect(diagnostic).toBeVisible();
    await expect(diagnostic).toContainText("editor.Sprite2D ×2");
    await expect(diagnostic).toContainText("singleton per type");

    // 2. Editing the SECOND card's asset field is blocked: the
    // destination is ambiguous, so no copy changes and the cause is
    // shown as a toast. (Pre-policy this rewrote first.png.)
    const secondCard = page
      .locator('[data-testid="component-editor.Sprite2D"]')
      .nth(1);
    const secondAssetInput = secondCard.locator(
      '[data-testid="sprite-asset-text-input"]',
    );
    await secondAssetInput.fill("edited.png");
    await secondAssetInput.press("Enter");
    await expect(page.locator('[data-testid="toast-error"]')).toContainText(
      "Cannot edit editor.Sprite2D",
    );
    const afterBlockedEdit = await snapshotSprites(page, entityId);
    log486("after-blocked-edit", { sprites: afterBlockedEdit });
    expect(afterBlockedEdit).toEqual(["first.png", "second.png"]);

    // 3. Explicit reconciliation: remove deletes the first copy.
    await page
      .locator('[data-testid="remove-editor.Sprite2D"]')
      .first()
      .click();
    await expect(
      page.locator('[data-testid="component-editor.Sprite2D"]'),
    ).toHaveCount(1);
    await expect(diagnostic).toHaveCount(0);
    const afterRemove = await snapshotSprites(page, entityId);
    log486("after-remove", { sprites: afterRemove });
    expect(afterRemove).toEqual(["second.png"]);

    // 4. Adding another copy of the present type is refused with a
    // visible cause; the document keeps the single copy.
    await page.locator(`[data-testid="add-component-btn-${entityId}"]`).click();
    const addSprite = page.locator(
      '[data-testid="add-schema-editor.Sprite2D"]',
    );
    await expect(addSprite).toBeVisible({ timeout: 30_000 });
    await addSprite.click();
    await expect(
      page
        .locator('[data-testid="toast-error"]')
        .filter({ hasText: "already has one" }),
    ).toBeVisible();
    expect(await snapshotSprites(page, entityId)).toEqual(["second.png"]);

    // 5. Card -> field -> destination: editing the remaining card's
    // asset lands on the remaining (only) instance.
    const remainingInput = page
      .locator('[data-testid="component-editor.Sprite2D"]')
      .first()
      .locator('[data-testid="sprite-asset-text-input"]');
    await remainingInput.fill("reconciled.png");
    await remainingInput.press("Enter");
    await expect
      .poll(() => snapshotSprites(page, entityId))
      .toEqual(["reconciled.png"]);
    log486("after-reconciled-edit", {
      sprites: await snapshotSprites(page, entityId),
    });
  });
});
