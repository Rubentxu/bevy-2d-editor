/**
 * TASK-447 — course scenario as a consumable regression (L9).
 *
 * AC1: the Add Component course action (mirrored by
 * tests/course/add-component.ts from the external course scenario
 * inspector-componentes.json; recorder graba_editor.mjs read-only,
 * no write authority confirmed over the course tree) executes on
 * the real editor with NO video and NO narration assets — video is
 * off in playwright.task447.config.ts — and verifies BOTH layers:
 * visual (component card + field row) and semantic (scene document
 * carries editor.Name with its materialized `name` field). The
 * positive test fails unless the effect is observed; the failure
 * lane proves a bare click over a broken dispatch reports
 * effectObserved=false (click is not effect).
 * AC2: reuses the existing Playwright runner, mock-ai-proxy fixture
 * and canonical-ui/waitForEditorReady helpers. Wired into the
 * domain cohort (playwright.domain.config.ts, run by the full
 * pipeline playwright-cohort stage) so the spec inventory covers
 * it; it is NOT part of the quick gate, which runs no Playwright.
 * Focal runs use playwright.task447.config.ts (own port 53147).
 * AC3: product artifacts only — the success screenshot lands in
 * test-results/course-task447/ (gitignored CI output). The course
 * tree is never written by this spec or its adapter.
 *
 * Run focally (own port 53147; shared :5173 untouched):
 *   ./node_modules/.bin/playwright test \
 *     tests/task447-course-add-component.spec.ts \
 *     --config=playwright.task447.config.ts
 */
import { test, expect } from "@playwright/test";
import { mkdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import {
  COURSE_FIELD,
  COURSE_FIELD_VALUE,
  COURSE_SCENARIO_ID,
  COURSE_TYPE_ID,
  bootEditor,
  breakDispatch,
  courseAddComponent,
  createSceneAndEntity,
  restoreDispatch,
} from "./course/add-component";

test.describe(
  "TASK-447 course Add Component regression",
  { tag: ["@domain"] },
  () => {
    // Characterization guard (Node-only): the adapter/spec carry no
    // recording or narration executable surface, and the adapter names
    // its external course source instead of vendoring it.
    test("adapter/executor carry no recording or narration surface", () => {
      const adapter = readFileSync(
        join(process.cwd(), "tests/course/add-component.ts"),
        "utf8",
      );
      const spec = readFileSync(
        join(process.cwd(), "tests/task447-course-add-component.spec.ts"),
        "utf8",
      );
      // Tokens built dynamically so this guard does not match itself.
      const forbidden = [
        "record" + "Video:",
        "speech" + "Synthesis",
        "Speech" + "SynthesisUtterance",
        "." + "webm",
      ];
      for (const source of [adapter, spec]) {
        for (const token of forbidden) {
          expect(source, `forbidden token present: ${token}`).not.toContain(
            token,
          );
        }
      }
      expect(adapter).toContain(COURSE_SCENARIO_ID);
      expect(adapter).toContain("effectObserved");
    });

    test("Add Component pick has visual + semantic effect in the document", async ({
      page,
    }) => {
      test.setTimeout(300_000);
      const pageErrors: string[] = [];
      page.on("pageerror", (e) => pageErrors.push(String(e)));

      await bootEditor(page);
      const entityId = await createSceneAndEntity(page);

      const report = await courseAddComponent(page, entityId);

      // TASK-460 single verdict: transition, card, field row,
      // semantic field+VALUE and absence of error must all hold in
      // this SAME report — no constituent may be read from a
      // separate observation or verdict.
      expect(report.clickedPick).toBe(true);
      expect(report.beforeTypes).not.toContain(COURSE_TYPE_ID);
      expect(report.afterTypes).toContain(COURSE_TYPE_ID);
      expect(
        report.transition,
        "transition: absent before, present after (same report)",
      ).toBe(true);
      expect(report.visual.card, "visual: component card rendered").toBe(true);
      expect(report.visual.fieldRow, "visual: field row rendered").toBe(true);
      expect(report.semantic.present, "semantic: type in document").toBe(true);
      expect(
        report.semantic.fieldPresent,
        `semantic: materialized field "${COURSE_FIELD}" in document`,
      ).toBe(true);
      expect(
        report.semantic.fieldValue,
        "semantic: materialized field VALUE equals the schema default",
      ).toBe(COURSE_FIELD_VALUE);
      expect(report.semantic.valueMatches).toBe(true);
      expect(report.errorToastText, "no error toast on success").toBeNull();
      expect(
        report.effectObserved,
        "single verdict (transition AND card AND field AND value AND no error)",
      ).toBe(true);

      // Visual product artifact (separated from course artifacts):
      // a still under the gitignored CI output dir, never in the
      // course tree and never a recording.
      const shotDir = join(process.cwd(), "test-results/course-task447");
      mkdirSync(shotDir, { recursive: true });
      await page.screenshot({
        path: join(shotDir, "add-component-after.png"),
      });

      expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
    });

    test("broken dispatch: same pick verifies NO effect and fails loudly", async ({
      page,
    }) => {
      test.setTimeout(300_000);
      await bootEditor(page);
      const entityId = await createSceneAndEntity(page);

      await breakDispatch(page);
      try {
        const report = await courseAddComponent(
          page,
          entityId,
          "editor.Visible",
        );

        // Click executed, effect absent: the single verdict must
        // say so (TASK-460: no transition, no field value, and the
        // error toast vetoes any partial-layer claim).
        expect(report.clickedPick).toBe(true);
        expect(report.effectObserved).toBe(false);
        expect(report.transition).toBe(false);
        expect(report.visual.card).toBe(false);
        expect(report.semantic.present).toBe(false);
        expect(report.semantic.fieldPresent).toBe(false);
        expect(report.semantic.fieldValue).toBeUndefined();
        expect(report.semantic.valueMatches).toBe(false);
        expect(report.afterTypes).toEqual(report.beforeTypes);
        expect(report.errorToastText).toContain(
          "Add component failed: kernel error: injected TASK-447 dispatch failure",
        );
      } finally {
        await restoreDispatch(page);
      }
    });

    test("late field: poll waits for the materialized field before the verdict", async ({
      page,
    }) => {
      test.setTimeout(300_000);
      await bootEditor(page);
      const entityId = await createSceneAndEntity(page);

      // TASK-460 late-field simulation at the adapter's snapshot
      // seam: hide editor.Name.name from get_scene_snapshot JSON
      // for the first ~2.5 s after the pick (the card/values may
      // appear meanwhile). The old adapter terminated the poll on
      // card+values-without-field; the verdict must instead keep
      // waiting and observe the field when it arrives.
      await page.evaluate((stripMs: number) => {
        const t = (window as any).__editorTest__;
        const orig = t.get_scene_snapshot;
        t.__task460OrigSnapshot = orig;
        t.__task460StrippedReads = 0;
        const until = Date.now() + stripMs;
        t.get_scene_snapshot = () => {
          const raw = orig();
          if (Date.now() >= until || typeof raw !== "string") return raw;
          try {
            const doc = JSON.parse(raw);
            let stripped = false;
            for (const e of doc.entities ?? []) {
              for (const c of e.components ?? []) {
                if (
                  c.type_id === "editor.Name" &&
                  c.values != null &&
                  "name" in c.values
                ) {
                  delete c.values.name;
                  stripped = true;
                }
              }
            }
            if (stripped) t.__task460StrippedReads += 1;
            return JSON.stringify(doc);
          } catch {
            return raw;
          }
        };
      }, 2_500);
      try {
        const report = await courseAddComponent(page, entityId);

        const strippedReads: number = await page.evaluate(
          () => (window as any).__editorTest__.__task460StrippedReads ?? 0,
        );
        expect(
          strippedReads,
          "simulation actually hid the field during polling",
        ).toBeGreaterThan(0);
        expect(report.transition).toBe(true);
        expect(
          report.semantic.fieldPresent,
          "late field eventually observed",
        ).toBe(true);
        expect(report.semantic.fieldValue).toBe(COURSE_FIELD_VALUE);
        expect(report.errorToastText).toBeNull();
        expect(
          report.effectObserved,
          "single verdict holds after the late field",
        ).toBe(true);
      } finally {
        await page.evaluate(() => {
          const t = (window as any).__editorTest__;
          if (t.__task460OrigSnapshot) {
            t.get_scene_snapshot = t.__task460OrigSnapshot;
          }
        });
      }
    });
  },
);
