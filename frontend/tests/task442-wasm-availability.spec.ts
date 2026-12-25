import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { snapshot, dismissOnboardingIfVisible } from "./helpers/canonical-ui";

/**
 * TASK-442 (E-014) — WASM availability vs failed mutation, through
 * the real GUI Add Component flow on the real WASM build:
 *
 * AC2 success: picking `editor.Name` in the Add Component dropdown
 *   verifies all three observable layers — the component CARD
 *   renders, its FIELD row renders, and the scene DOCUMENT carries
 *   the component with materialized values. No error toast.
 * AC2 mutation failure: with the dispatch binding made to throw
 *   its real failure shape (the TASK-329 spec seam patches the
 *   exact registry binding the gateway calls), the GUI pick shows
 *   the cause in an error toast, renders NO card, and the
 *   document stays unchanged. Failure never communicates success.
 * AC1 unavailable + recovery: with the scene-read bindings absent,
 *   the degraded revision poll surfaces the load failure (visible
 *   in the StatusBar scene segment) without uncaught page errors
 *   across multiple poll ticks; restoring the bindings and adding
 *   an entity through the GUI recovers — the document publishes
 *   and the surfaced failure clears.
 *
 * Config: playwright.task442.config.ts (own port 53142).
 */

const WASM_LOAD_TIMEOUT = 120_000;

function log442(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK442[${name}] ` + JSON.stringify(data));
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
      typeof (window as any).__setEditorMode === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await dismissOnboardingIfVisible(page);
}

/** Fill the open prompt dialog and confirm (task78 pattern). */
async function submitPromptStep(
  page: Page,
  title: string,
  value: string,
): Promise<void> {
  await expect
    .poll(
      async () =>
        page.evaluate(
          () => document.activeElement?.getAttribute("data-testid") ?? null,
        ),
      { timeout: 30_000 },
    )
    .toBe("prompt-dialog-input");
  const input = page.locator('[data-testid="prompt-dialog-input"]');
  const confirm = page.locator('[data-testid="prompt-dialog-confirm-btn"]');
  await expect
    .poll(
      async () => {
        const currentTitle = await page
          .evaluate(
            () =>
              document.querySelector("#prompt-dialog-title")?.textContent ?? "",
          )
          .catch(() => "");
        if (currentTitle !== title) return true;
        await input.fill(value);
        if ((await input.inputValue().catch(() => "")) !== value) return false;
        await confirm.click({ timeout: 2_000 }).catch(() => undefined);
        return false;
      },
      { timeout: 120_000 },
    )
    .toBe(true);
}

/** Named scene + one GUI-created entity, selected in the hierarchy. */
async function setupSceneAndEntity(page: Page): Promise<string> {
  await page.locator('[data-testid="scene-tab-new-btn"]').click();
  await submitPromptStep(page, "New Scene", "Task442 Main");
  await expect(
    page.locator('[data-testid="scene-tab-Task442 Main"]'),
  ).toBeVisible({ timeout: 10_000 });

  await page.locator('[data-testid="add-entity-btn"]').click();
  await page.waitForFunction(
    () => {
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      const doc = JSON.parse(
        (window as any).__editorTest__.get_scene_snapshot(),
      );
      return doc.entities.length === 1;
    },
    undefined,
    { timeout: 10_000 },
  );
  const entityId = (await snapshot(page)).entities[0].id;
  const row = page.locator(`[data-testid="hierarchy-entity-${entityId}"]`);
  await expect(row).toBeVisible({ timeout: 30_000 });
  await row.click({ timeout: 30_000 });
  log442("entity-created", { entityId });
  return entityId;
}

/** Document component values for one entity/type (read-only probe). */
async function componentValues(
  page: Page,
  entityId: string,
  typeId: string,
): Promise<Record<string, any> | undefined> {
  const snap = await snapshot(page);
  const ent = (snap.entities as any[]).find((e) => e.id === entityId);
  const comp = (ent?.components ?? []).find((c: any) => c.type_id === typeId);
  return comp?.values;
}

async function pickSchema(page: Page, entityId: string, typeId: string) {
  await page.locator(`[data-testid="add-component-btn-${entityId}"]`).click();
  await page.locator(`[data-testid="add-schema-${typeId}"]`).click();
}

test.describe("TASK-442 WASM availability and observable mutations", () => {
  test("AC2: Add Component success verifies card + field + document; failure shows cause and no success", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await boot(page);
    const entityId = await setupSceneAndEntity(page);

    // ── Success lane (real WASM mutation through the GUI) ───────
    await pickSchema(page, entityId, "editor.Name");

    // Card (tarjeta): the component card renders for the entity.
    await expect(
      page.locator('[data-testid="component-editor.Name"]'),
    ).toBeVisible({ timeout: 30_000 });
    // Field (campo): the Name string field row renders inside it
    // (row wrapper `field-row-name` + inner control `field-name`).
    const nameCard = page.locator('[data-testid="component-editor.Name"]');
    await expect(
      nameCard.locator('[data-testid="field-row-name"]'),
    ).toBeVisible({ timeout: 10_000 });
    await expect(
      nameCard.locator('[data-testid="field-name"]').first(),
    ).toBeVisible({ timeout: 10_000 });
    // Document: materialized values with the schema `name` field.
    await expect
      .poll(async () => componentValues(page, entityId, "editor.Name"), {
        timeout: 15_000,
        message: "editor.Name materialized in the scene document",
      })
      .toHaveProperty("name");
    await expect(page.locator('[data-testid="toast-error"]')).toHaveCount(0);
    log442("add-success-verified", {
      entityId,
      values: await componentValues(page, entityId, "editor.Name"),
    });

    // ── Mutation-failure lane ────────────────────────────────────
    // Patch the exact registry binding the gateway dispatches
    // through (TASK-329 seam) to throw the core's real failure
    // shape, then drive the same GUI pick for another schema.
    await page.evaluate(() => {
      const t = (window as any).__editorTest__;
      (t as any).__task442OrigDispatch = t.dispatch_command;
      t.dispatch_command = () => {
        throw new Error("kernel error: injected TASK-442 dispatch failure");
      };
    });
    try {
      await pickSchema(page, entityId, "editor.Visible");
      const toast = page.locator('[data-testid="toast-error"]');
      await expect(toast).toBeVisible({ timeout: 15_000 });
      await expect(toast).toContainText(
        "Add component failed: kernel error: injected TASK-442 dispatch failure",
      );
      // No success communicated: no card, document unchanged.
      await expect(
        page.locator('[data-testid="component-editor.Visible"]'),
      ).toHaveCount(0);
      expect(
        await componentValues(page, entityId, "editor.Visible"),
      ).toBeUndefined();
      log442("add-failure-verified", { entityId });
    } finally {
      await page.evaluate(() => {
        const t = (window as any).__editorTest__;
        t.dispatch_command = (t as any).__task442OrigDispatch;
      });
    }

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });

  test("AC1: scene-read bindings unavailable degrade without flooding, then recover", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await boot(page);
    const entityId = await setupSceneAndEntity(page);
    const errorsBeforeOutage = pageErrors.length;

    // Capability outage: the three scene-read bindings vanish
    // from the live registry (same TASK-329 seam as above).
    await page.evaluate(() => {
      const t = (window as any).__editorTest__;
      (t as any).__task442Saved = {
        get_scene_snapshot: t.get_scene_snapshot,
        get_scene_revision: t.get_scene_revision,
        get_scene_observation: t.get_scene_observation,
      };
      t.get_scene_snapshot = undefined;
      t.get_scene_revision = undefined;
      t.get_scene_observation = undefined;
    });

    // ≥2 degraded poll ticks (5 s cadence): the failure surfaces
    // in the StatusBar scene segment, app stays responsive, and
    // nothing escapes as an uncaught page error.
    const sceneTitle = () =>
      page
        .locator('[data-testid="status-segment-scene"]')
        .getAttribute("title")
        .catch(() => null);
    await expect
      .poll(async () => (await sceneTitle()) ?? "", {
        timeout: 30_000,
        message: "load failure surfaced during binding outage",
      })
      .toContain("Scene data failed to load");
    await page.waitForTimeout(11_000);
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible();
    await expect(
      page.locator(`[data-testid="hierarchy-entity-${entityId}"]`),
    ).toBeVisible();
    expect(
      pageErrors.slice(errorsBeforeOutage),
      `page errors during outage: ${pageErrors.slice(errorsBeforeOutage).join(" | ")}`,
    ).toEqual([]);
    log442("outage-degraded", { entityId });

    // Recovery: bindings return; a real GUI mutation publishes a
    // fresh document and clears the surfaced failure.
    await page.evaluate(() => {
      const t = (window as any).__editorTest__;
      const saved = (t as any).__task442Saved;
      t.get_scene_snapshot = saved.get_scene_snapshot;
      t.get_scene_revision = saved.get_scene_revision;
      t.get_scene_observation = saved.get_scene_observation;
    });
    await page.locator('[data-testid="add-entity-btn"]').click();
    await expect
      .poll(async () => (await snapshot(page)).entities.length, {
        timeout: 30_000,
        message: "second entity published after recovery",
      })
      .toBe(2);
    await expect
      .poll(async () => (await sceneTitle()) ?? "", {
        timeout: 15_000,
        message: "load failure cleared after recovery",
      })
      .not.toContain("Scene data failed to load");
    log442("outage-recovered", { entityId });

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
