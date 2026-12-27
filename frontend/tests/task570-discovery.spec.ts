/**
 * TASK-570 — gameplay components discoverable in an empty project.
 *
 * Pure-attempt repetition of the TASK-557 catalog gap (G1/G5), acting
 * as a creator with visible GUI controls only: fresh profile, create
 * a scene and an entity, then find gameplay components by searching
 * the Add Component picker with plain words ("patrol", "player")
 * instead of knowing exact type ids. Asserts the kit schemas are
 * offered with their real defaults, that the picker names the
 * exact-name marker rule for schema-less roles (Pickup/Goal/Hazard),
 * and that the Logic Binding recipe picker offers the coin recipe
 * (coin_collision) alongside the other built-ins.
 *
 * `page.evaluate` / snapshot reads never write content: every write
 * goes through a visible control (button, search box, picker row).
 *
 * Config: playwright.task570.config.ts (port 53170, own vite).
 * Screenshots: os.tmpdir()/task570-shots/.
 *
 * @full — needs the WASM engine + OPFS, like task557.
 */

import { test, expect, type Page } from "@playwright/test";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import {
  snapshot as snapshotCanonical,
  dismissOnboardingIfVisible,
} from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const SHOTS = path.join(os.tmpdir(), "task570-shots");

function log570(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK570[${name}] ` + JSON.stringify(data));
}

async function shot(page: Page, name: string): Promise<void> {
  fs.mkdirSync(SHOTS, { recursive: true });
  await page.screenshot({ path: path.join(SHOTS, `${name}.png`) });
  log570("shot", { name: path.join(SHOTS, `${name}.png`) });
}

async function snapshot(page: Page): Promise<any> {
  return snapshotCanonical(page as any);
}

function compOf(snap: any, id: string, typeId: string): any {
  const entity = (snap?.entities ?? []).find((e: any) => e.id === id);
  return (entity?.components ?? []).find(
    (c: any) => c.type_id === typeId,
  );
}

async function createEntityViaGui(page: Page): Promise<string> {
  const before = new Set(
    ((await snapshot(page))?.entities ?? []).map((e: any) => e.id),
  );
  await page
    .locator(
      '[data-testid="add-entity-btn"], [data-testid="add-entity-btn-empty"]',
    )
    .first()
    .click();
  let newId = "";
  await expect
    .poll(
      async () => {
        const fresh = ((await snapshot(page))?.entities ?? []).filter(
          (e: any) => !before.has(e.id),
        );
        newId = fresh[0]?.id ?? "";
        return newId;
      },
      { timeout: 30_000, message: "GUI add-entity creates an entity" },
    )
    .not.toBe("");
  return newId;
}

async function selectEntity(page: Page, id: string): Promise<void> {
  await page.locator(`[data-testid="hierarchy-entity-${id}"]`).click();
  await expect(
    page.locator('[data-testid="field-translation-x"]'),
  ).toBeVisible({ timeout: 15_000 });
}

test("empty project: patrol/player found by search, coin recipe offered, marker rule named", async ({
  page,
}) => {
  test.setTimeout(600_000);
  const pageErrors: string[] = [];
  page.on("pageerror", (e) => pageErrors.push(String(e)));

  // ── Boot on an empty profile, create a scene by visible controls ──
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await dismissOnboardingIfVisible(page);
  expect(
    (await snapshot(page)).entities,
    "fresh profile starts empty",
  ).toHaveLength(0);

  await page.locator('[data-testid="scene-tab-new-btn"]').click();
  await page.locator('[data-testid="prompt-dialog-input"]').fill("Descubrimiento");
  await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
  await expect(
    page.locator('[data-testid="scene-tab-Descubrimiento"]'),
  ).toBeVisible({ timeout: 15_000 });

  const entityId = await createEntityViaGui(page);
  await selectEntity(page, entityId);
  log570("entity-created", { entityId });

  // ── Add Component: search 'patrol' finds game.EnemyPatrol ─────────
  await page.locator(`[data-testid="add-component-btn-${entityId}"]`).click();
  const search = page.locator(
    `[data-testid="add-component-search-${entityId}"]`,
  );
  await expect(search).toBeVisible({ timeout: 10_000 });

  const hint = page.locator(
    `[data-testid="add-component-marker-hint-${entityId}"]`,
  );
  await expect(hint).toBeVisible({ timeout: 10_000 });
  const hintText = await hint.innerText();
  log570("marker-hint", { hintText });
  for (const marker of ["Pickup", "Goal", "Hazard"]) {
    expect(hintText, `picker names the ${marker} marker rule`).toContain(
      marker,
    );
  }
  await shot(page, "01-picker-marker-hint");

  await search.fill("patrol");
  await page.waitForTimeout(600);
  await expect(
    page.locator(`[data-testid="add-schema-game.EnemyPatrol"]`),
    "search 'patrol' offers game.EnemyPatrol without knowing its id",
  ).toBeVisible({ timeout: 10_000 });
  await page.locator(`[data-testid="add-schema-game.EnemyPatrol"]`).click();
  await page.waitForTimeout(800);
  await selectEntity(page, entityId).catch(() => {});

  const afterPatrol = await snapshot(page);
  const patrol = compOf(afterPatrol, entityId, "game.EnemyPatrol");
  log570("patrol-added", { values: patrol?.values });
  expect(patrol, "game.EnemyPatrol attached via GUI").toBeTruthy();
  expect(patrol.values.speed, "patrol speed default from kit schema").toBe(60);
  expect(
    patrol.values.patrol_range,
    "patrol range default from kit schema",
  ).toBe(150);

  // ── Add Component: search 'player' finds game.PlayerController ────
  await page.locator(`[data-testid="add-component-btn-${entityId}"]`).click();
  await expect(search).toBeVisible({ timeout: 10_000 });
  await search.fill("player");
  await page.waitForTimeout(600);
  await expect(
    page.locator(`[data-testid="add-schema-game.PlayerController"]`),
    "search 'player' offers game.PlayerController",
  ).toBeVisible({ timeout: 10_000 });
  await page
    .locator(`[data-testid="add-schema-game.PlayerController"]`)
    .click();
  await page.waitForTimeout(800);
  await selectEntity(page, entityId).catch(() => {});

  const afterPlayer = await snapshot(page);
  const player = compOf(afterPlayer, entityId, "game.PlayerController");
  log570("player-added", { values: player?.values });
  expect(player, "game.PlayerController attached via GUI").toBeTruthy();
  expect(player.values.speed, "player speed default").toBe(200);
  expect(player.values.jump_force, "player jump_force default").toBe(400);
  await shot(page, "02-player-and-patrol-added");

  // ── 'coin' has no component schema: picker must say so via hint ───
  // Collectibles are name markers (hint above); the coin *recipe* is
  // the Logic Binding surface asserted below. Pin that honestly here.
  await page.locator(`[data-testid="add-component-btn-${entityId}"]`).click();
  await expect(search).toBeVisible({ timeout: 10_000 });
  await search.fill("coin");
  await page.waitForTimeout(600);
  const dropdownText = await page
    .locator(`[data-testid="add-component-dropdown-${entityId}"]`)
    .innerText()
    .catch(() => "");
  log570("coin-search", { dropdownText: dropdownText.slice(0, 300) });
  expect(dropdownText).toContain("No matches");
  await expect(hint).toBeVisible({ timeout: 10_000 });
  await page.keyboard.press("Escape");

  // ── Logic Binding picker offers the coin recipe ───────────────────
  const lbBtn = page.locator('[data-testid="lb-add-btn"]');
  await lbBtn.scrollIntoViewIfNeeded().catch(() => {});
  await lbBtn.click();
  await page.waitForTimeout(1200);
  const pickerButtons = await page
    .locator('[data-testid^="recipe-btn-"]')
    .evaluateAll((els) => els.map((e) => e.getAttribute("data-testid")))
    .catch(() => []);
  log570("logic-binding-picker-recipes", { pickerButtons });
  expect(
    pickerButtons,
    "coin recipe offered in the Logic Binding picker",
  ).toContain("recipe-btn-lga_recipe_coin");
  for (const expected of [
    "recipe-btn-lga_recipe_jump",
    "recipe-btn-lga_recipe_health",
    "recipe-btn-lga_recipe_proximity",
  ]) {
    expect(pickerButtons, `${expected} still offered`).toContain(expected);
  }
  await shot(page, "03-recipe-picker-coin");
  await expect(
    page.locator('[data-testid="recipe-btn-lga_recipe_coin"]'),
    "picker row names the coin_collision recipe path",
  ).toContainText("coin_collision");

  await page.locator('[data-testid="recipe-btn-lga_recipe_coin"]').click();
  await expect(page.locator('[data-testid="lb-list"]')).toBeVisible({
    timeout: 15_000,
  });
  const lbText = await page.locator('[data-testid="lb-list"]').innerText();
  log570("coin-binding-added", { lbText: lbText.slice(0, 200) });
  // Direct-mode entries display the graph asset id as the recipe name.
  expect(lbText).toContain("lga_recipe_coin");
  await shot(page, "04-coin-binding-added");

  expect(pageErrors, "no page errors during the pure attempt").toEqual([]);
  log570("done", { entityId });
});
