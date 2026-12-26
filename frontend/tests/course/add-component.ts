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
 *
 * TASK-460 single verdict: `effectObserved` is ONE conjunction over
 * the same report — transition (type absent before, present after),
 * card, field row, semantic field WITH its materialized value, and
 * absence of error toast (an error vetoes even when every other
 * layer holds). The poll does not terminate on card+values alone:
 * it waits until the field itself (with value) is observed, an
 * error toast appears, or the deadline passes — a late-arriving
 * field still counts, a click without effect never does.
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

/**
 * Materialized value of COURSE_FIELD for the mirrored pick: the GUI
 * dispatches values={} and the core inserts the schema default —
 * editor.Name.name defaults to "" (canonical registry seed,
 * crates/editor-application/src/registry/user_schemas.rs). The
 * verdict asserts this value, not mere field presence (TASK-460).
 */
export const COURSE_FIELD_VALUE = "";

export interface CourseEffectReport {
  /** The GUI pick gesture was executed (open dropdown + schema click). */
  clickedPick: boolean;
  /** Component types on the entity before / after the pick. */
  beforeTypes: string[];
  afterTypes: string[];
  /** TASK-460: picked type absent before AND present after, derived
   * from this same report's before/after type lists. */
  transition: boolean;
  /** Visual layer: card and field row rendered for the picked type. */
  visual: { card: boolean; fieldRow: boolean };
  /** Semantic layer: document carries the type + materialized field. */
  semantic: {
    present: boolean;
    fieldPresent: boolean;
    /** Materialized value of COURSE_FIELD in the final document
     * observation (`undefined` when the field is absent). */
    fieldValue: unknown;
    /** Field value equals the schema-materialized expectation. */
    valueMatches: boolean;
    values: Record<string, unknown> | undefined;
  };
  /** Error toast text at verification time, when one is shown. */
  errorToastText: string | null;
  /** TASK-460 single verdict: transition AND card AND field row AND
   * semantic field+value AND no error toast, all in this report. */
  effectObserved: boolean;
}

/** Inputs of the TASK-460 single-verdict conjunction. */
export interface CourseEffectInputs {
  clickedPick: boolean;
  transition: boolean;
  card: boolean;
  fieldRow: boolean;
  semanticPresent: boolean;
  fieldPresent: boolean;
  valueMatches: boolean;
  errorToastText: string | null;
}

/**
 * TASK-460 verdict: every layer of the SAME report must hold,
 * including absence of error. An error toast vetoes the verdict
 * even when card/field/semantic all hold; a bare click (no
 * transition) never suffices.
 */
export function courseEffectObserved(i: CourseEffectInputs): boolean {
  return (
    i.clickedPick &&
    i.transition &&
    i.card &&
    i.fieldRow &&
    i.semanticPresent &&
    i.fieldPresent &&
    i.valueMatches &&
    i.errorToastText === null
  );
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
  const fieldVisibleIn = (v: Record<string, any> | undefined): boolean =>
    v != null && COURSE_FIELD in v;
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
    // TASK-460: do not terminate before the FIELD (with value) is
    // observed — card + values-without-field keeps polling, so a
    // late-arriving materialized field still reaches the verdict.
    if (visualCard && visualField && fieldVisibleIn(values)) break;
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

  // Final coherent capture (TASK-460): ONE snapshot observation
  // derives afterTypes + semantic values/field/value together, so
  // transition and semantic layers describe the same document
  // state; the visual layer is re-read at the same final moment.
  let afterTypes: string[] = [];
  let finalValues: Record<string, any> | undefined = values;
  try {
    const snap = await snapshot(page);
    const ent = (snap.entities as any[]).find((e) => e.id === entityId);
    const comps: any[] = ent?.components ?? [];
    afterTypes = comps.map((c) => c.type_id as string);
    finalValues = comps.find((c) => c.type_id === typeId)?.values;
  } catch {
    afterTypes = [];
    finalValues = undefined;
  }
  semanticPresent = finalValues !== undefined;
  visualCard = await card.isVisible().catch(() => false);
  visualField = visualCard
    ? await card
        .locator('[data-testid="field-row-name"]')
        .first()
        .isVisible()
        .catch(() => false)
    : false;
  if (errorToastText === null && (await toast.count()) > 0) {
    errorToastText = await toast
      .first()
      .textContent()
      .catch(() => null);
  }

  const fieldPresent = semanticPresent && fieldVisibleIn(finalValues);
  const fieldValue = fieldPresent
    ? (finalValues as Record<string, any>)[COURSE_FIELD]
    : undefined;
  // The mirrored pick sends values={}; for the course schema the
  // materialized value must equal the schema default. Other types
  // assert a present materialized value (field defined).
  const valueMatches =
    fieldPresent &&
    (typeId === COURSE_TYPE_ID
      ? fieldValue === COURSE_FIELD_VALUE
      : fieldValue !== undefined);
  const transition =
    !beforeTypes.includes(typeId) && afterTypes.includes(typeId);

  return {
    clickedPick: true,
    beforeTypes,
    afterTypes,
    transition,
    visual: { card: visualCard, fieldRow: visualField },
    semantic: {
      present: semanticPresent,
      fieldPresent,
      fieldValue,
      valueMatches,
      values: finalValues as Record<string, unknown> | undefined,
    },
    errorToastText,
    effectObserved: courseEffectObserved({
      clickedPick: true,
      transition,
      card: visualCard,
      fieldRow: visualField,
      semanticPresent,
      fieldPresent,
      valueMatches,
      errorToastText,
    }),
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
