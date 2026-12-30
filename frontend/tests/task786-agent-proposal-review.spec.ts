import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task786-agent-proposal-review (TASK-786) — review an agent proposal
 * and return to the modified object, end to end over the declarative
 * lane (bridge-submitted guarded ChangeSets; no AI provider is
 * called anywhere in this journey — the mock proxy in the focal
 * config only satisfies the webServer preset):
 *
 * 1. AC1: preview shows per-component diffs (translation.x 100 → 160,
 *    name Hero → HeroMoved) with the declared scope + route;
 *    "Jump to entity" selects e1 in the Inspector; rejecting leaves
 *    the initial state untouched.
 * 2. AC2: Approve all applies via change_set.apply, and the panel
 *    receipt confirms the effect against an independent read
 *    (capability, revisions, call cost declared) — the spec then
 *    re-reads the snapshot itself as the second independent witness.
 * 3. AC3: after the document moves between review and acceptance,
 *    the guarded proposal is expired: approval is refused typed,
 *    nothing is written, and the proposal stays pending.
 *
 * AC4 (scope/route declaration) is asserted in test 1's route line;
 * Code Mode cancellation / out-of-scope denial ride the existing
 * Rust harness (`crates/editor-application/tests/code_mode.rs`
 * always-run data-plan lane), not this browser spec.
 *
 * Config: playwright.task786.config.ts (port 53786).
 */

const WASM_LOAD_TIMEOUT = 120_000;

function log786(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK786[${name}] ` + JSON.stringify(data));
}

async function bootToEditor(page: Page, bridgeFns: string[]): Promise<void> {
  for (let i = 0; i < 2; i++) {
    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  }
  await page.waitForFunction(
    (fns: string[]) =>
      fns.every((n) => typeof (window as any).__editorTest__?.[n] === "function"),
    bridgeFns,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1500);
}

const SCENE = {
  version: "1",
  scene_id: "task786-scene",
  name: "Task786 Scene",
  entities: [
    {
      id: "e1",
      name: "Hero",
      components: [
        {
          type_id: "editor.Transform2D",
          values: { translation: { x: 100, y: 200 } },
        },
        { type_id: "editor.Name", values: { name: "Hero" } },
      ],
    },
  ],
};

async function loadScene(page: Page): Promise<void> {
  await page.evaluate(
    (scene) =>
      (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
    SCENE,
  );
  await page.waitForTimeout(500);
}

/** Model content-hash revision — the token `base_revision` guards on. */
async function currentHash(page: Page): Promise<string> {
  const hash = await page.evaluate(
    () => (window as any).__editorTest__.get_document_revision(),
  );
  expect(typeof hash, "document revision hash readable").toBe("string");
  expect(hash.length).toBeGreaterThan(0);
  return hash as string;
}

function moveOps(newName: string) {
  return [
    {
      type: "SetComponentField",
      entity_id: "e1",
      type_id: "editor.Transform2D",
      field_path: "translation.x",
      value: 160,
    },
    { type: "RenameEntity", entity_id: "e1", new_name: newName },
  ];
}

async function submitGuarded(
  page: Page,
  changeId: string,
  ops: unknown,
): Promise<void> {
  const hash = await currentHash(page);
  const submitted = await page.evaluate(
    ([id, opsJson, baseRevision]) =>
      (window as any).__editorTest__.submit_pending_change_set(
        JSON.stringify({
          id,
          origin: "Agent",
          actor: "agent:task786",
          rationale: "TASK-786 proposal review",
          ops: opsJson,
          submitted_at_ms: Date.now(),
          base_revision: baseRevision,
        }),
      ),
    [changeId, ops, hash] as const,
  );
  expect(submitted, "guarded change set submitted").toBeTruthy();
}

async function expandCard(page: Page, changeId: string) {
  await page.getByTestId("bottom-dock-tab-workbench").click();
  const card = page.locator(`[data-change-set-id="${changeId}"]`);
  await expect(card).toBeVisible({ timeout: 60_000 });
  const header = card.locator(".cw-card-header");
  if ((await header.getAttribute("aria-expanded")) !== "true") {
    await header.click();
  }
  return card;
}

async function heroState(page: Page): Promise<{ name: string; x: unknown }> {
  const snap = await page.evaluate(() =>
    (window as any).__editorTest__.get_scene_snapshot(),
  );
  const doc = typeof snap === "string" ? JSON.parse(snap) : snap;
  const hero = doc.entities.find((e: any) => e.id === "e1");
  expect(hero, "e1 present in snapshot").toBeTruthy();
  const transform = hero.components.find(
    (c: any) => c.type_id === "editor.Transform2D",
  );
  return { name: hero.name, x: transform?.values?.translation?.x };
}

const BRIDGE_FNS = [
  "load_scene_json",
  "submit_pending_change_set",
  "get_pending_change_sets",
  "get_pending_change_set_ops",
  "approve_change_set",
  "preview_pending_change_set",
  "get_scene_snapshot",
  "get_document_revision",
];

test.describe("TASK-786 agent proposal review", () => {
  test("AC1: preview diffs per component, jump selects the entity, reject writes nothing", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await bootToEditor(page, BRIDGE_FNS);
    await loadScene(page);

    const changeId = `t786ac1-${Date.now()}`;
    await submitGuarded(page, changeId, moveOps("HeroMoved"));
    const card = await expandCard(page, changeId);

    await card.getByTestId(`cw-preview-${changeId}`).click();
    const view = page.getByTestId(`cw-${changeId}-view`);
    await expect(view).toBeVisible({ timeout: 60_000 });
    await expect(view).toContainText("translation.x");
    await expect(view).toContainText("100");
    await expect(view).toContainText("160");
    await expect(view).toContainText("HeroMoved");
    const route = page.getByTestId(`cw-${changeId}-route`);
    await expect(route).toContainText("change_set.preview");
    await expect(route).toContainText("scene");
    log786("preview-route", { changeId, route: await route.textContent() });

    // Preview is discardable: nothing written yet.
    expect(await heroState(page)).toEqual({ name: "Hero", x: 100 });

    // Jump selects the object in the Inspector (pre-apply name).
    await page.getByTestId(`cw-${changeId}-jump-e1`).click();
    const nameInput = page.getByTestId("entity-name-e1");
    await expect(nameInput).toBeVisible({ timeout: 60_000 });
    await expect(nameInput).toHaveValue("Hero");

    // Reject keeps the initial state. (Class selector: the card
    // header is itself role=button and would strict-match by name.)
    await card.locator(".cw-btn--reject").click();
    await expect(
      page.locator(`[data-change-set-id="${changeId}"]`),
    ).toHaveCount(0, { timeout: 60_000 });
    expect(await heroState(page)).toEqual({ name: "Hero", x: 100 });
    log786("ac1-ok", { changeId });
  });

  test("AC2: approve applies and confirms against an independent read", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await bootToEditor(page, BRIDGE_FNS);
    await loadScene(page);

    const changeId = `t786ac2-${Date.now()}`;
    await submitGuarded(page, changeId, moveOps("HeroMoved"));
    const card = await expandCard(page, changeId);

    const approveAll = card.getByRole("button", { name: "Approve all" });
    await expect(approveAll).toBeEnabled({ timeout: 60_000 });
    await approveAll.click();

    const receipt = page.getByTestId("cw-verify-receipt");
    await expect(receipt).toBeVisible({ timeout: 60_000 });
    await expect(receipt).toContainText("Confirmed by independent read");
    await expect(receipt).toContainText("change_set.apply");
    await expect(receipt).toContainText("4 bridge calls");
    log786("ac2-receipt", { detail: await receipt.textContent() });

    await expect(
      page.locator(`[data-change-set-id="${changeId}"]`),
    ).toHaveCount(0, { timeout: 60_000 });
    // Second independent witness: the spec's own snapshot read.
    expect(await heroState(page)).toEqual({ name: "HeroMoved", x: 160 });
    log786("ac2-ok", { changeId });
  });

  test("AC3: expired proposal refuses without writing after the document moves", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await bootToEditor(page, BRIDGE_FNS);
    await loadScene(page);

    const changeId = `t786ac3-${Date.now()}`;
    await submitGuarded(page, changeId, [
      { type: "RenameEntity", entity_id: "e1", new_name: "ShouldNotLand" },
    ]);

    // The document moves between review and acceptance.
    await page.evaluate(
      (scene) =>
        (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      { ...SCENE, entities: [{ ...SCENE.entities[0], name: "SomeoneElse" }] },
    );
    await page.waitForTimeout(500);
    expect((await heroState(page)).name).toBe("SomeoneElse");

    const card = await expandCard(page, changeId);
    const approveAll = card.getByRole("button", { name: "Approve all" });
    await expect(approveAll).toBeEnabled({ timeout: 60_000 });
    await approveAll.click();

    // Refused typed + recoverable: expired cause visible, receipt
    // not-confirmed, proposal restored pending, nothing written.
    await expect(page.getByTestId("cw-verify-receipt")).toBeVisible({
      timeout: 60_000,
    });
    await expect(page.getByTestId("cw-verify-receipt")).toContainText(
      "Not confirmed",
    );
    await expect(page.locator(".cw-error").first()).toContainText("expired", {
      timeout: 60_000,
    });
    await expect(
      page.locator(`[data-change-set-id="${changeId}"]`),
    ).toBeVisible({ timeout: 60_000 });
    expect((await heroState(page)).name).toBe("SomeoneElse");
    log786("ac3-ok", { changeId });
  });
});
