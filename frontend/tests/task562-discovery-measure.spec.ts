/**
 * TASK-562 (LUMI-08) — measure the discovery friction that blocked
 * TASK-557 and verify its improvement with a fresh profile.
 *
 * Friction under measurement (chosen from LUMI-1 evidence): in an
 * empty project, a creator who needs a patrolling guardian or a
 * moving player cannot find the gameplay component in the Add
 * Component picker — pre-TASK-570 the catalog held only editor.*
 * schemas and searching "patrol" returned "No matches" (TASK-557
 * first blocker, G1). TASK-570 seeded game.* schemas and purposes.
 *
 * Method (blind, no oracle): each test is a fresh browser profile;
 * the creator need is stated without ids ("this guardian must
 * patrol" / "this actor must move and jump"). Search terms are
 * fixed newcomer words chosen before seeing results ("patrol",
 * "move") — exact type ids are never typed. Row selection happens
 * after reading the visible purpose text in the dropdown.
 *
 * Counting (identical definition for the before/after contrast in
 * examples/lumi/medicion-562.md):
 * - action = one discrete GUI input (click, fill, key press).
 * - setup = boot -> scene created -> entity created+selected.
 * - encounter = picker opened -> component verified attached via
 *   a read-only snapshot. attempts[] records every search term
 *   tried and the dropdown text it produced.
 * - followUp = actions the surface itself names after the encounter
 *   (e.g. renaming the guardian to exactly "Enemy" per the purpose
 *   text) — counted separately, never hidden inside the encounter.
 *
 * Writes go only through visible controls; snapshot reads never
 * write. Config: playwright.task562.config.ts (port 53162).
 * Screenshots: os.tmpdir()/task562-shots/.
 *
 * @full — needs the WASM engine + OPFS, like task570.
 */

import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import {
  snapshot as snapshotCanonical,
  dismissOnboardingIfVisible,
} from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;

function log562(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK562[${name}] ` + JSON.stringify(data));
}

class Meter {
  setupActions = 0;
  encounterActions = 0;
  followUpActions = 0;
  attempts: Array<{ term: string; dropdown: string; outcome: string }> = [];
  private t0 = Date.now();
  setupMs = 0;
  encounterMs = 0;

  act(bucket: "setup" | "encounter" | "followUp", label: string): void {
    if (bucket === "setup") this.setupActions++;
    else if (bucket === "encounter") this.encounterActions++;
    else this.followUpActions++;
    log562("action", {
      bucket,
      label,
      elapsedMs: Date.now() - this.t0,
      counts: {
        setup: this.setupActions,
        encounter: this.encounterActions,
        followUp: this.followUpActions,
      },
    });
  }

  markSetupDone(): void {
    this.setupMs = Date.now() - this.t0;
  }

  beginEncounter(): void {
    this.t0 = Date.now();
  }

  endEncounter(): void {
    this.encounterMs = Date.now() - this.t0;
  }

  report(extra: Record<string, unknown>): void {
    log562("measurement", {
      setupActions: this.setupActions,
      setupMs: this.setupMs,
      encounterActions: this.encounterActions,
      encounterMs: this.encounterMs,
      followUpActions: this.followUpActions,
      attempts: this.attempts,
      ...extra,
    });
  }
}

async function snapshot(page: Page): Promise<any> {
  return snapshotCanonical(page as any);
}

function compOf(snap: any, id: string, typeId: string): any {
  const entity = (snap?.entities ?? []).find((e: any) => e.id === id);
  return (entity?.components ?? []).find((c: any) => c.type_id === typeId);
}

async function bootCreateSelect(page: Page, meter: Meter): Promise<string> {
  const tBoot = Date.now();
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  const dismissed = await dismissOnboardingIfVisible(page);
  if (dismissed) meter.act("setup", "dismiss-onboarding");
  expect(
    (await snapshot(page)).entities,
    "fresh profile starts empty",
  ).toHaveLength(0);

  meter.act("setup", "click-new-scene");
  await page.locator('[data-testid="scene-tab-new-btn"]').click();
  meter.act("setup", "fill-scene-name");
  await page.locator('[data-testid="prompt-dialog-input"]').fill("Guardian");
  meter.act("setup", "confirm-scene");
  await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
  await expect(page.locator('[data-testid="scene-tab-Guardian"]')).toBeVisible({
    timeout: 15_000,
  });

  const before = new Set(
    ((await snapshot(page))?.entities ?? []).map((e: any) => e.id),
  );
  meter.act("setup", "click-add-entity");
  await page
    .locator('[data-testid="add-entity-btn"], [data-testid="add-entity-btn-empty"]')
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
  meter.act("setup", "select-entity");
  await page.locator(`[data-testid="hierarchy-entity-${newId}"]`).click();
  await expect(page.locator('[data-testid="field-translation-x"]')).toBeVisible({
    timeout: 15_000,
  });
  meter.markSetupDone();
  log562("setup-done", { entityId: newId, bootWallMs: Date.now() - tBoot });
  return newId;
}

async function searchPicker(
  page: Page,
  meter: Meter,
  entityId: string,
  term: string,
): Promise<string> {
  const search = page.locator(`[data-testid="add-component-search-${entityId}"]`);
  meter.act("encounter", `search:${term}`);
  await search.fill(term);
  await page.waitForTimeout(600);
  const text = await page
    .locator(`[data-testid="add-component-dropdown-${entityId}"]`)
    .innerText()
    .catch(() => "");
  return text;
}

test("patrol encounter: blind 'patrol' search attaches EnemyPatrol in a fresh profile", async ({
  page,
}) => {
  test.setTimeout(600_000);
  const pageErrors: string[] = [];
  page.on("pageerror", (e) => pageErrors.push(String(e)));
  const meter = new Meter();

  const entityId = await bootCreateSelect(page, meter);

  // ── Encounter: need = "this guardian must patrol" (no ids given) ──
  meter.beginEncounter();
  meter.act("encounter", "open-add-component");
  await page.locator(`[data-testid="add-component-btn-${entityId}"]`).click();
  await expect(
    page.locator(`[data-testid="add-component-search-${entityId}"]`),
  ).toBeVisible({ timeout: 10_000 });

  const dropdown = await searchPicker(page, meter, entityId, "patrol");
  await expect(
    page.locator('[data-testid="add-schema-game.EnemyPatrol"]'),
    "blind search 'patrol' offers a patrol component",
  ).toBeVisible({ timeout: 10_000 });
  meter.attempts.push({
    term: "patrol",
    dropdown: dropdown.replace(/\s+/g, " ").slice(0, 400),
    outcome: "game.EnemyPatrol row offered",
  });
  // The creator reads the row purpose before choosing (no oracle):
  // it must name the exact-name rule the runtime honours.
  expect(dropdown, "offered purpose names the Enemy rule").toContain("Enemy");
  log562("patrol-dropdown", { text: dropdown.replace(/\s+/g, " ").slice(0, 400) });

  meter.act("encounter", "click-patrol-row");
  await page.locator('[data-testid="add-schema-game.EnemyPatrol"]').click();
  await page.waitForTimeout(800);

  const after = await snapshot(page);
  const patrol = compOf(after, entityId, "game.EnemyPatrol");
  meter.endEncounter();
  expect(patrol, "patrol component attached via GUI only").toBeTruthy();
  expect(patrol.values.speed, "patrol speed default from kit schema").toBe(60);
  expect(patrol.values.patrol_range, "patrol range default").toBe(150);

  // ── Follow-up named by the surface itself: purpose says name the
  // entity exactly "Enemy" so Play starts the patrol. Renaming is a
  // visible GUI control driven by that visible text, not by oracle.
  const row = page.locator(`[data-testid="hierarchy-entity-${entityId}"]`);
  meter.act("followUp", "rename-dblclick");
  await row.locator(".name").dblclick();
  const input = page.locator('[data-testid="hierarchy-rename-input"]');
  await expect(input).toBeVisible({ timeout: 10_000 });
  meter.act("followUp", "rename-fill-Enemy");
  await input.fill("Enemy");
  meter.act("followUp", "rename-confirm-enter");
  await input.press("Enter");
  await expect(row).toContainText("Enemy", { timeout: 10_000 });

  const finalSnap = await snapshot(page);
  const renamed = (finalSnap?.entities ?? []).find((e: any) => e.id === entityId);
  expect(renamed?.name, "entity renamed to the surface-named Enemy").toBe("Enemy");
  expect(
    compOf(finalSnap, entityId, "game.EnemyPatrol"),
    "component survives the rename",
  ).toBeTruthy();
  expect(pageErrors, "no page errors during the pure attempt").toEqual([]);

  meter.report({
    encounter: "patrol",
    result: "attached-with-defaults+renamed-per-surface",
    defaults: patrol.values,
  });
});

test("movement encounter (independent fresh profile): blind 'move' search attaches PlayerController", async ({
  page,
}) => {
  test.setTimeout(600_000);
  const pageErrors: string[] = [];
  page.on("pageerror", (e) => pageErrors.push(String(e)));
  const meter = new Meter();

  const entityId = await bootCreateSelect(page, meter);

  // ── Encounter: need = "this actor must move and jump" ──
  meter.beginEncounter();
  meter.act("encounter", "open-add-component");
  await page.locator(`[data-testid="add-component-btn-${entityId}"]`).click();
  await expect(
    page.locator(`[data-testid="add-component-search-${entityId}"]`),
  ).toBeVisible({ timeout: 10_000 });

  const dropdown = await searchPicker(page, meter, entityId, "move");
  await expect(
    page.locator('[data-testid="add-schema-game.PlayerController"]'),
    "blind search 'move' offers a movement component",
  ).toBeVisible({ timeout: 10_000 });
  meter.attempts.push({
    term: "move",
    dropdown: dropdown.replace(/\s+/g, " ").slice(0, 400),
    outcome: "game.PlayerController row offered",
  });
  expect(dropdown, "offered purpose names Play movement").toContain("movement");
  log562("move-dropdown", { text: dropdown.replace(/\s+/g, " ").slice(0, 400) });

  meter.act("encounter", "click-player-row");
  await page.locator('[data-testid="add-schema-game.PlayerController"]').click();
  await page.waitForTimeout(800);

  const after = await snapshot(page);
  const player = compOf(after, entityId, "game.PlayerController");
  meter.endEncounter();
  expect(player, "movement component attached via GUI only").toBeTruthy();
  expect(player.values.speed, "player speed default").toBe(200);
  expect(player.values.jump_force, "player jump_force default").toBe(400);
  expect(pageErrors, "no page errors during the pure attempt").toEqual([]);

  meter.report({
    encounter: "movement",
    result: "attached-with-defaults",
    defaults: player.values,
  });
});
