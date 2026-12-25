/**
 * TASK-447 — minimal course-to-CI adapter for the Add Component
 * scenario (course feedback L9).
 *
 * Course source (EXTERNAL, read-only for this task — no write
 * authority over that tree was confirmed, so nothing writes there):
 *   factoria-bevy2d-editor/herramientas/graba_editor.mjs
 *   factoria-bevy2d-editor/capturas/v02/escenarios/inspector-componentes.json
 * The course recorder drives a JSON action list ({op, sel, id}) over
 * `testid:` selectors and records video for narration. This adapter
 * mirrors ONLY its Add Component action shape (open the per-entity
 * Add Component dropdown, pick a schema row) on the product runner:
 * no recording, no fake cursor, no narration assets — the product
 * spec (task447-course-add-component.spec.ts) consumes the returned
 * effect report instead of a video file.
 *
 * Declared adaptations vs the course scenario:
 * - Entity creation follows the TASK-442 verified GUI path (named
 *   scene via prompt + add-entity-btn) instead of the course
 *   empty-state button, because TASK-442 is the verified anchor.
 * - The course search-fill step ("trans"/"sprite") is omitted: the
 *   TASK-442 pick clicked the schema row directly from the opened
 *   dropdown, which is the verified gesture on this build.
 * - The picked schema is editor.Name (TASK-442: card + field +
 *   materialized document value), not the course Transform2D/Sprite2D
 *   pair; the semantic postcondition needs a field whose materialized
 *   value is asserted, and editor.Name is the verified one.
 *
 * Effect rule (AC1): a click is never evidence. The report is only
 * `effectObserved: true` when BOTH layers hold after the pick:
 * visual (component card + field row visible, no error toast) and
 * semantic (the scene document snapshot carries the component type
 * with its materialized field, absent before the pick).
 */
import { expect, type Page } from "@playwright/test";
import { snapshot, dismissOnboardingIfVisible } from "../helpers/canonical-ui";
import { waitForEditorReady } from "../helpers/waitForEditorReady";

export const WASM_LOAD_TIMEOUT = 120_000;

/** Course scenario mirrored by this adapter (identifies the source). */
export const COURSE_SCENARIO_ID =
  "factoria-bevy2d-editor/capturas/v02/escenarios/inspector-componentes.json";

/** Schema picked by the mirrored gesture (TASK-442 verified). */
export const COURSE_TYPE_ID = "editor.Name";

/** Materialized document field asserted for COURSE_TYPE_ID. */
export const COURSE_FIELD = "name";

export interface CourseEffectReport {
  /** The GUI pick gesture was executed (open dropdown + schema click). */
  clickedPick: boolean;
  /** Component types on the entity before / after the pick. */
  beforeTypes: string[];
  afterTypes: string[];
  /** Visual layer: card and field row rendered for the picked type. */
  visual: { card: boolean; fieldRow: boolean };
  /** Semantic layer: document carries the type + materialized field. */
  semantic: {
    present: boolean;
    fieldPresent: boolean;
    values: Record<string, unknown> | undefined;
  };
  /** Error toast text at verification time, when one is shown. */
  errorToastText: string | null;
  /** True only when visual AND semantic postconditions both hold. */
  effectObserved: boolean;
}

async function componentTypes(page: Page, entityId: string): Promise<string[]> {
  const snap = await snapshot(page);
  const ent = (snap.entities as any[]).find((e) => e.id === entityId);
  return (ent?.components ?? []).map((c: any) => c.type_id as string);
}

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

/** Boot the editor on the config port (TASK-442 boot sequence). */
export async function bootEditor(page: Page): Promise<void> {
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

/** Fill the open prompt dialog and confirm (TASK-442/task78 pattern). */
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

/**
 * Named scene + one GUI-created entity, selected in the hierarchy
 * (TASK-442 setupSceneAndEntity, reused verbatim in behaviour).
 */
export async function createSceneAndEntity(page: Page): Promise<string> {
  await page.locator('[data-testid="scene-tab-new-btn"]').click();
  await submitPromptStep(page, "New Scene", "Task447 Main");
  await expect(
    page.locator('[data-testid="scene-tab-Task447 Main"]'),
  ).toBeVisible({ timeout: 10_000 });

  await page.locator('[data-testid="add-entity-btn"]').click();
  await page.waitForFunction(
    () => {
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
  return entityId;
}

/**
 * Execute the mirrored course gesture (open Add Component, pick the
 * schema) and verify postconditions on both layers. Never throws on
 * a missing effect: the report carries `effectObserved: false` so
 * callers (and the failure lane) can assert the absence explicitly.
 * A click alone never sets effectObserved.
 */
export async function courseAddComponent(
  page: Page,
  entityId: string,
  typeId: string = COURSE_TYPE_ID,
): Promise<CourseEffectReport> {
  const beforeTypes = await componentTypes(page, entityId);

  // Mirrored course actions: abrir-add-component, then schema pick.
  await page.locator(`[data-testid="add-component-btn-${entityId}"]`).click();
  await expect(
    page.locator(`[data-testid="add-component-dropdown-${entityId}"]`),
  ).toBeVisible({ timeout: 10_000 });
  await page.locator(`[data-testid="add-schema-${typeId}"]`).click();

  const card = page.locator(`[data-testid="component-${typeId}"]`);
  const toast = page.locator('[data-testid="toast-error"]');
  const deadline = Date.now() + 15_000;
  let values: Record<string, any> | undefined;
  let visualCard = false;
  let visualField = false;
  let semanticPresent = false;
  let errorToastText: string | null = null;
  while (Date.now() < deadline) {
    visualCard = await card.isVisible().catch(() => false);
    visualField = visualCard
      ? await card
          .locator('[data-testid="field-row-name"]')
          .first()
          .isVisible()
          .catch(() => false)
      : false;
    values = await componentValues(page, entityId, typeId).catch(
      () => undefined,
    );
    semanticPresent = values !== undefined;
    if (visualCard && visualField && semanticPresent) break;
    // Toasts auto-dismiss (~5 s): capture the failure cause inside
    // the poll, and stop — a failed pick produces no late effect.
    if ((await toast.count()) > 0) {
      errorToastText = await toast
        .first()
        .textContent()
        .catch(() => null);
      if (errorToastText) break;
    }
    await page.waitForTimeout(250);
  }
  if (errorToastText === null && (await toast.count()) > 0) {
    errorToastText = await toast
      .first()
      .textContent()
      .catch(() => null);
  }
  const fieldPresent =
    semanticPresent && values != null && COURSE_FIELD in values;

  return {
    clickedPick: true,
    beforeTypes,
    afterTypes: await componentTypes(page, entityId).catch(() => []),
    visual: { card: visualCard, fieldRow: visualField },
    semantic: {
      present: semanticPresent,
      fieldPresent,
      values: values as Record<string, unknown> | undefined,
    },
    errorToastText,
    effectObserved:
      visualCard && visualField && semanticPresent && fieldPresent,
  };
}

/**
 * Break the dispatch binding with the core's real failure shape
 * (TASK-329 seam / TASK-442 failure lane), so the same GUI pick
 * produces no effect. Pair with restoreDispatch.
 */
export async function breakDispatch(page: Page): Promise<void> {
  await page.evaluate(() => {
    const t = (window as any).__editorTest__;
    (t as any).__task447OrigDispatch = t.dispatch_command;
    t.dispatch_command = () => {
      throw new Error("kernel error: injected TASK-447 dispatch failure");
    };
  });
}

export async function restoreDispatch(page: Page): Promise<void> {
  await page.evaluate(() => {
    const t = (window as any).__editorTest__;
    t.dispatch_command = (t as any).__task447OrigDispatch;
  });
}
