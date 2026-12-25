import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task345-workbench-ops-guard (TASK-345) — the ChangeWorkbench must
 * never approve a ChangeSet whose operations were not loaded and
 * rendered:
 * 1. Happy path: a pending ChangeSet seeded through the real submit
 *    bridge expands to real op labels and "Approve all" applies it.
 * 2. Failure path: `get_pending_change_set_ops` is forced to hang then
 *    reject (window bridge stub — `readBridge()` returns `window`, so
 *    the assignment is the honest live seam, same pattern as TASK-84).
 *    While pending and after failure: no op rows, error visible with a
 *    retry button, Approve all / Apply selected / Select all disabled.
 *    Restoring the bridge and clicking retry reloads the ops, enables
 *    approval, and the set applies.
 *
 * Config: playwright.task345.config.ts (port 53145).
 */

const WASM_LOAD_TIMEOUT = 120_000;

function log345(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK345[${name}] ` + JSON.stringify(data));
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
  scene_id: "task345-scene",
  name: "Task345 Scene",
  entities: [
    {
      id: "e1",
      name: "Alpha",
      components: [{ type_id: "editor.Name", values: { name: "Alpha" } }],
    },
  ],
};

async function loadScene(page: Page): Promise<void> {
  await page.evaluate(
    (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
    SCENE,
  );
  await page.waitForTimeout(500);
}

function twoOps() {
  return [
    {
      type: "CreateEntity",
      id: "e3",
      name: "CreatedEntity",
      components: [
        { type_id: "editor.Name", values: { name: "CreatedEntity" } },
      ],
    },
    {
      type: "RenameEntity",
      entity_id: "e1",
      new_name: "RenamedE1",
    },
  ];
}

async function submitChangeSet(page: Page, changeId: string): Promise<void> {
  const submitted = await page.evaluate(
    ([id, ops]) =>
      (window as any).__editorTest__.submit_pending_change_set(
        JSON.stringify({
          id,
          origin: "Human",
          actor: "user",
          rationale: "TASK-345 ops guard",
          ops,
          submitted_at_ms: Date.now(),
        }),
      ),
    [changeId, twoOps()] as const,
  );
  expect(submitted, "change set submitted").toBeTruthy();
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

const BRIDGE_FNS = [
  "load_scene_json",
  "submit_pending_change_set",
  "get_pending_change_sets",
  "get_pending_change_set_ops",
  "approve_change_set",
  "get_scene_snapshot",
];

test.describe("TASK-345 workbench ops guard", () => {
  test("happy path: loaded ops render and Approve all applies the set", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await bootToEditor(page, BRIDGE_FNS);
    await loadScene(page);

    const changeId = `t345happy-${Date.now()}`;
    await submitChangeSet(page, changeId);
    const card = await expandCard(page, changeId);

    await expect(card.getByText(/CreateEntity/).first()).toBeVisible({
      timeout: 60_000,
    });
    await expect(card.getByText(/RenameEntity/).first()).toBeVisible({
      timeout: 60_000,
    });
    const labels = await card.locator(".cw-op-label").allTextContents();
    log345("happy-labels", { changeId, labels });
    expect(labels.some((l) => l.includes("CreatedEntity"))).toBe(true);
    expect(labels.some((l) => l.includes("RenamedE1"))).toBe(true);
    expect(labels).not.toContain("Op 1");
    expect(labels).not.toContain("Op 2");

    const approveAll = card.getByRole("button", { name: "Approve all" });
    await expect(approveAll).toBeEnabled({ timeout: 60_000 });
    await approveAll.click();
    await expect(
      page.locator(`[data-change-set-id="${changeId}"]`),
    ).toHaveCount(0, { timeout: 60_000 });

    const snap = await page.evaluate(() =>
      (window as any).__editorTest__.get_scene_snapshot(),
    );
    expect(JSON.stringify(snap)).toContain("RenamedE1");
    log345("happy-approved", { changeId });
  });

  test("failed ops load: no rows, apply actions disabled, retry recovers", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await bootToEditor(page, BRIDGE_FNS);
    await loadScene(page);

    const changeId = `t345fail-${Date.now()}`;
    await submitChangeSet(page, changeId);

    // Force the load to hang, then reject. Declared seam: the panel
    // reads `window.__editorTest__.get_pending_change_set_ops` through the gateway
    // bridge (the live window object), so this stub is what the
    // production code calls.
    await page.evaluate(() => {
      const w = window as any;
      w.__t345OrigOps = (w as any).__editorTest__.get_pending_change_set_ops;
      (w as any).__editorTest__.get_pending_change_set_ops = () =>
        new Promise((_resolve, reject) => {
          w.__t345RejectOps = (msg: string) => reject(new Error(msg));
        });
    });

    const card = await expandCard(page, changeId);
    const approveAll = card.getByRole("button", { name: "Approve all" });
    const applySelected = card.getByRole("button", {
      name: /Apply selected/,
    });
    const selectAll = card.getByRole("button", { name: "Select all" });

    // While the load is pending: loading state, no rows, no apply.
    await expect(page.getByTestId(`cw-ops-loading-${changeId}`)).toBeVisible({
      timeout: 60_000,
    });
    await expect(approveAll).toBeDisabled();
    await expect(applySelected).toBeDisabled();
    await expect(selectAll).toBeDisabled();
    await expect(card.locator(".cw-op-label")).toHaveCount(0);
    log345("pending-disabled-ok", { changeId });

    // Fail the load: error visible, retry offered, still no apply.
    await page.evaluate(() =>
      (window as any).__t345RejectOps("TASK345 stub: ops unavailable"),
    );
    const errorBox = page.getByTestId(`cw-ops-error-${changeId}`);
    await expect(errorBox).toBeVisible({ timeout: 60_000 });
    await expect(errorBox).toContainText("TASK345 stub: ops unavailable");
    await expect(approveAll).toBeDisabled();
    await expect(applySelected).toBeDisabled();
    await expect(selectAll).toBeDisabled();
    await expect(card.locator(".cw-op-label")).toHaveCount(0);
    log345("failed-disabled-ok", { changeId });

    // Restore the real bridge and retry: ops load, approval enables.
    await page.evaluate(() => {
      const w = window as any;
      (w as any).__editorTest__.get_pending_change_set_ops = w.__t345OrigOps;
    });
    await page.getByTestId(`cw-ops-retry-${changeId}`).click();
    await expect(card.getByText(/CreateEntity/).first()).toBeVisible({
      timeout: 60_000,
    });
    await expect(errorBox).toHaveCount(0);
    await expect(approveAll).toBeEnabled({ timeout: 60_000 });
    // Apply selected stays disabled at 0 selected by design; selecting
    // one loaded op enables it.
    await expect(applySelected).toBeDisabled();
    await card.locator(".cw-op-row").first().locator("input").check();
    await expect(applySelected).toBeEnabled({ timeout: 60_000 });
    log345("retry-recovered-ok", { changeId });

    await approveAll.click();
    await expect(
      page.locator(`[data-change-set-id="${changeId}"]`),
    ).toHaveCount(0, { timeout: 60_000 });
    log345("retry-approved-ok", { changeId });
  });
});
