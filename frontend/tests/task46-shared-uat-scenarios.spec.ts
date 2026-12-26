/**
 * TASK-46 — Shared UAT scenario UAT-SHARED-002: load the canonical sample,
 * play, edit, save, reopen (UI operations).
 *
 * Registry: docs/uat/scenarios.yaml (human steps ↔ asserts mapping and the
 * one-command repro). Companion journey UAT-SHARED-001 (create-from-empty)
 * lives in task41-canonical-game.spec.ts; this spec references it and
 * reuses its UI helpers (tests/helpers/canonical-ui.ts) instead of copying
 * them. Test data is the committed examples/platformer-minimal corpus,
 * mounted through the shared tests/helpers/sample-loader.ts
 * (mountSampleInOpfs) — the same 9 files the production sample loader
 * writes. No fixture is duplicated here.
 *
 * Setup vs journey: mounting OPFS files + load_project() hydration is
 * test-data setup (human equivalent: guided-tour sample load, then
 * File > Load Project; see scenarios.yaml). Everything after that —
 * play/stop, add + rename entity, File > Save Scene, reload + File >
 * Load Project — is driven through real UI controls, with
 * page.evaluate reads only for assertions/locators (TASK-41 pattern).
 *
 * Falsation hook (AC3): TASK46_FALSIFY=1 flips the after-reload name
 * expectation to a deliberately wrong value so one local command produces
 * a readable failure naming this scenario. Unset = normal pass.
 *
 * @full — needs the WASM engine + OPFS, like task41-canonical-game.
 */

import { test, expect } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { mountSampleInOpfs } from "./helpers/sample-loader";
import {
  snapshot,
  dismissOnboardingIfVisible,
  saveSceneViaUi,
  loadProjectViaUi,
} from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const EDITED_NAME = "SampleEdited";
// Falsation-lite: deliberately wrong expectation, opt-in via env only.
const EXPECTED_AFTER_RELOAD =
  process.env.TASK46_FALSIFY === "1" ? "DeliberatelyWrongName" : EDITED_NAME;

test.describe(
  "TASK-46 shared UAT scenarios (UI only after sample setup)",
  { tag: ["@full"] },
  () => {
    test("UAT-SHARED-002 load sample, play, edit, save, reload", async ({
      page,
    }) => {
      // Two WASM loads (initial + reload) exceed the cohort's 120s cap on
      // slow runners; this single flow is the deliverable, so give it room.
      test.setTimeout(300_000);

      // -- Setup: fresh editor, mount committed sample into OPFS, hydrate --
      await page.goto("/?skip-welcome=1");
      await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
      await expect(page.locator('[data-testid="topbar"]')).toBeVisible();
      await dismissOnboardingIfVisible(page);

      await mountSampleInOpfs(page);
      await page.reload();
      await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
      await dismissOnboardingIfVisible(page);
      await page.evaluate(() => {
        // eslint-disable-next-line @typescript-eslint/no-explicit-any
        (window as any).__editorTest__.load_project();
      });

      // -- Sample present: Scene mode in the mode bar + catalog/schemas ---
      // (Loaded scenes render no scene-tab-* tab — that testid only appears
      // for scenes created in-session, cf. UAT-SHARED-001. The mode bar is
      // the visible "scene Main active" evidence here.)
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
        "UAT-SHARED-002: sample must open in Scene mode after load",
      ).toContainText("Scene", { timeout: 15_000 });

      const sceneAssets = await page.evaluate(() => {
        // eslint-disable-next-line @typescript-eslint/no-explicit-any
        const raw = (window as any).__editorTest__.list_scene_assets();
        return (typeof raw === "string" ? JSON.parse(raw) : raw) as Array<{
          logical_path: string;
        }>;
      });
      expect(
        sceneAssets.map((a) => a.logical_path),
        "UAT-SHARED-002: sample catalog must list the 4 scene assets",
      ).toEqual(
        expect.arrayContaining([
          "characters/player",
          "characters/enemy",
          "environment/ground",
          "effects/pickup",
        ]),
      );

      const schemas = await page.evaluate(() => {
        // eslint-disable-next-line @typescript-eslint/no-explicit-any
        const raw = (window as any).__editorTest__.list_schemas();
        return (typeof raw === "string" ? JSON.parse(raw) : raw) as string[];
      });
      expect(
        schemas,
        "UAT-SHARED-002: sample schemas must be registered",
      ).toEqual(
        expect.arrayContaining(["game.PlayerController", "game.EnemyPatrol"]),
      );

      // Baseline ids before the UI edit (main scene ships instances only).
      const baselineIds = (await snapshot(page)).entities.map((e) => e.id);

      // -- Play via menubar, stop back to Scene (authoring state intact) ---
      await page.locator(".menubar-play-button").click();
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
        "UAT-SHARED-002: play button must enter Play mode",
      ).toContainText("Play", { timeout: 15_000 });
      // TASK-553: single menubar Stop.
      await page.locator('[data-testid="stop-btn"]').click();
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
        "UAT-SHARED-002: stop must return to Scene mode",
      ).toContainText("Scene", { timeout: 15_000 });

      // -- Edit via UI: add entity, rename inline --------------------------
      const addEntityBtn = page.locator('[data-testid="add-entity-btn"]');
      await expect(
        addEntityBtn,
        "UAT-SHARED-002: Add Entity must be available on the sample scene",
      ).toBeVisible({ timeout: 15_000 });
      await addEntityBtn.click();
      await page.waitForFunction(
        (expected: number) => {
          // eslint-disable-next-line @typescript-eslint/no-explicit-any
          const doc = JSON.parse((window as any).__editorTest__.get_scene_snapshot());
          return doc.entities.length === expected;
        },
        baselineIds.length + 1,
        { timeout: 10_000 },
      );

      const afterAdd = await snapshot(page);
      const added = afterAdd.entities.find((e) => !baselineIds.includes(e.id));
      expect(
        added?.id,
        "UAT-SHARED-002: UI add must create exactly one new entity",
      ).toBeTruthy();
      const addedId = added!.id;

      const row = page.locator(`[data-testid="hierarchy-entity-${addedId}"]`);
      await row.locator(".name").dblclick();
      const renameInput = page.locator(
        '[data-testid="hierarchy-rename-input"]',
      );
      await expect(renameInput).toBeVisible({ timeout: 10_000 });
      await renameInput.fill(EDITED_NAME);
      await renameInput.press("Enter");
      await expect(
        row,
        "UAT-SHARED-002: renamed entity must show in the Hierarchy",
      ).toContainText(EDITED_NAME);

      // Save-overwrite key read back for the save modal. save_scene is
      // keyed by scene_id ("main"), not by display name ("Main"): saving
      // under the display name creates a parallel scene whose reopen shows
      // an empty doc (probed; declared residual in scenarios.yaml).
      const sceneName = await page.evaluate(() => {
        // eslint-disable-next-line @typescript-eslint/no-explicit-any
        const doc = JSON.parse((window as any).__editorTest__.get_scene_snapshot());
        return typeof doc.scene_id === "string" && doc.scene_id
          ? doc.scene_id
          : "main";
      });

      // -- Save via File menu (success toast asserted by the helper) -------
      await saveSceneViaUi(page, sceneName);

      // -- Reopen: fresh page load + File > Load Project -------------------
      await page.reload();
      await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
      await loadProjectViaUi(page);

      const reopenedRow = page.locator(
        `[data-testid="hierarchy-entity-${addedId}"]`,
      );
      await expect(
        reopenedRow,
        "UAT-SHARED-002: edited entity must survive save + reload",
      ).toBeVisible({ timeout: 15_000 });
      await expect(
        reopenedRow,
        "UAT-SHARED-002: edited entity name must survive save + reload",
      ).toContainText(EXPECTED_AFTER_RELOAD);

      const reopened = await snapshot(page);
      expect(
        reopened.entities.map((e) => e.id),
        "UAT-SHARED-002: edited entity id must survive save + reload",
      ).toContain(addedId);

      // Sample corpus intact after the edit/save/reload cycle.
      const assetsAfter = await page.evaluate(() => {
        // eslint-disable-next-line @typescript-eslint/no-explicit-any
        const raw = (window as any).__editorTest__.list_scene_assets();
        return (typeof raw === "string" ? JSON.parse(raw) : raw) as Array<{
          logical_path: string;
        }>;
      });
      expect(
        assetsAfter.map((a) => a.logical_path),
        "UAT-SHARED-002: sample catalog must remain intact after reopen",
      ).toEqual(
        expect.arrayContaining([
          "characters/player",
          "characters/enemy",
          "environment/ground",
          "effects/pickup",
        ]),
      );
    });
  },
);
