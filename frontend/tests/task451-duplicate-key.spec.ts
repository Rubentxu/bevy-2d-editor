import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { dismissOnboardingIfVisible } from "./helpers/canonical-ui";

/**
 * TASK-451 — E-017: adding a Logic Binding from the inspector logged
 * React "Encountered two children with the same key, 'editor.Sprite2D'"
 * (twice). Root cause (probe-verified 2026-12-26): an entity document
 * can carry two editor.Sprite2D component instances; the inspector
 * renders one card per instance but keyed them by type_id alone, so
 * same-type duplicates collided. The Add Component schema list is NOT
 * duplicated (one editor.Sprite2D entry) — the duplicate lives in the
 * document/snapshot, so both rows are real and must both render, each
 * under a unique key.
 *
 * Witness through the real GUI on the real WASM bridge:
 * 1. Direct entity (Transform2D + one Sprite2D): add a Logic Binding
 *    from the inspector — no duplicate-key warning, one Sprite2D card,
 *    one LogicBinding card + binding entry.
 * 2. Direct entity whose document carries TWO editor.Sprite2D
 *    instances (snapshot-verified): both cards render, adding a Logic
 *    Binding produces no duplicate-key warning, and the document still
 *    holds both Sprite2D instances plus one LogicBinding.
 *
 * Config: playwright.task451.config.ts (own port 53151).
 */

const WASM_LOAD_TIMEOUT = 120_000;

function log451(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK451[${name}] ` + JSON.stringify(data));
}

interface ConsoleRecord {
  type: string;
  text: string;
}

async function boot(
  page: Page,
  consoleRecords: ConsoleRecord[],
): Promise<void> {
  page.on("console", (msg) => {
    consoleRecords.push({ type: msg.type(), text: msg.text() });
  });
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

function duplicateKeyWarnings(records: ConsoleRecord[]): string[] {
  return records
    .filter((r) => r.text.includes("same key"))
    .map((r) => `${r.type}: ${r.text}`);
}

async function snapshotComponents(
  page: Page,
  entityId: string,
): Promise<string[]> {
  return page.evaluate((id) => {
    const raw = (window as any).__editorTest__.get_scene_snapshot?.();
    const doc = typeof raw === "string" ? JSON.parse(raw) : raw;
    const entity = (doc?.entities ?? []).find((e: any) => e.id === id);
    return (entity?.components ?? []).map((c: any) => c.type_id);
  }, entityId);
}

async function loadEntity(
  page: Page,
  entityId: string,
  spriteValues: Array<Record<string, unknown>>,
): Promise<void> {
  await page.evaluate(
    ({ id, sprites }) =>
      (window as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "0.1",
          scene_id: `task451-${id}`,
          name: "TASK-451 Scene",
          entities: [
            {
              id,
              name: "Player451",
              parent: null,
              components: [
                { type_id: "editor.Transform2D", values: {} },
                ...sprites.map((values) => ({
                  type_id: "editor.Sprite2D",
                  values,
                })),
              ],
            },
          ],
        }),
      ),
    { id: entityId, sprites: spriteValues },
  );
  const row = page.locator(`[data-testid="hierarchy-entity-${entityId}"]`);
  await expect(row).toBeVisible({ timeout: 30_000 });
  await row.click();
  await expect(page.locator('[data-testid="lb-add-btn"]')).toBeVisible({
    timeout: 30_000,
  });
}

async function addLogicBindingViaInspector(page: Page): Promise<string> {
  await page.locator('[data-testid="lb-add-btn"]').click();
  await expect(page.locator('[data-testid="recipe-picker"]')).toBeVisible({
    timeout: 30_000,
  });
  const firstRecipe = page.locator('[data-testid^="recipe-btn-"]').first();
  await expect(firstRecipe).toBeVisible({ timeout: 30_000 });
  const recipeTestId = await firstRecipe.getAttribute("data-testid");
  await firstRecipe.click();
  await expect(page.locator('[data-testid="lb-entry-direct"]')).toBeVisible({
    timeout: 30_000,
  });
  return recipeTestId ?? "";
}

test.describe("TASK-451 duplicate key editor.Sprite2D on Logic Binding add", () => {
  test("single Sprite2D: adding a Logic Binding warns nothing", async ({
    page,
  }) => {
    const records: ConsoleRecord[] = [];
    await boot(page, records);
    const entityId = "task451-ent-single";
    await loadEntity(page, entityId, [{ asset: "" }]);

    expect(await snapshotComponents(page, entityId)).toEqual([
      "editor.Transform2D",
      "editor.Sprite2D",
    ]);
    const recipe = await addLogicBindingViaInspector(page);

    const after = {
      recipe,
      spriteCards: await page
        .locator('[data-testid="component-editor.Sprite2D"]')
        .count(),
      logicBindingCards: await page
        .locator('[data-testid="component-editor.LogicBinding"]')
        .count(),
      snapshot: await snapshotComponents(page, entityId),
      dupKey: duplicateKeyWarnings(records),
    };
    log451("single-after-bind", after);

    expect(after.dupKey).toEqual([]);
    expect(after.spriteCards).toBe(1);
    expect(after.logicBindingCards).toBe(1);
    expect(after.snapshot).toEqual([
      "editor.Transform2D",
      "editor.Sprite2D",
      "editor.LogicBinding",
    ]);
  });

  test("two Sprite2D instances in document: both rows render, bind warns nothing", async ({
    page,
  }) => {
    const records: ConsoleRecord[] = [];
    await boot(page, records);
    const entityId = "task451-ent-dup";
    await loadEntity(page, entityId, [{ asset: "" }, { asset: "second.png" }]);

    const before = {
      snapshot: await snapshotComponents(page, entityId),
      spriteCards: await page
        .locator('[data-testid="component-editor.Sprite2D"]')
        .count(),
      dupKeyAtSelect: duplicateKeyWarnings(records),
    };
    log451("dup-before-bind", before);
    expect(before.snapshot.filter((t) => t === "editor.Sprite2D")).toHaveLength(
      2,
    );
    expect(before.spriteCards).toBe(2);

    const recipe = await addLogicBindingViaInspector(page);

    const after = {
      recipe,
      spriteCards: await page
        .locator('[data-testid="component-editor.Sprite2D"]')
        .count(),
      spriteRemoveBtns: await page
        .locator('[data-testid="remove-editor.Sprite2D"]')
        .count(),
      logicBindingCards: await page
        .locator('[data-testid="component-editor.LogicBinding"]')
        .count(),
      snapshot: await snapshotComponents(page, entityId),
      dupKey: duplicateKeyWarnings(records),
    };
    log451("dup-after-bind", after);

    // Unique keys per instance: no React duplicate-key warning at
    // select time or after mounting the Logic Binding.
    expect(after.dupKey).toEqual([]);
    // Both real component instances keep their own functional row.
    expect(after.spriteCards).toBe(2);
    expect(after.spriteRemoveBtns).toBe(2);
    expect(after.logicBindingCards).toBe(1);
    expect(after.snapshot.filter((t) => t === "editor.Sprite2D")).toHaveLength(
      2,
    );
    expect(
      after.snapshot.filter((t) => t === "editor.LogicBinding"),
    ).toHaveLength(1);
  });
});
