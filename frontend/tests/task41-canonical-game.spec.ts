/**
 * TASK-41 — Canonical 2D game from an empty project, UI only.
 *
 * Observable: a newcomer finishes a small platformer without hand-editing
 * JSON/BSN. Unlike baseline-cycle corpus 2 / e2e-game-creation, this spec
 * NEVER mounts `examples/platformer-minimal` or any fixture: it starts
 * from an empty project (`?skip-welcome=1`, sibling pattern) and drives
 * real controls only. `page.evaluate` reads state (scene snapshot,
 * catalog, active logic graph) for assertions/locators; it never creates
 * content.
 *
 * UI-path characterization (probed on 8388cb7 + product fixes below):
 * - Scene: EXISTS — `scene-tab-new-btn` + prompt dialog.
 * - Actors: EXISTS — `add-entity-btn`, inline rename
 *   (`hierarchy-rename-input`), Sprite2D via the Inspector
 *   Add Component dropdown (`add-schema-editor.Sprite2D`).
 * - Layer: PARTIAL — creating a Scene Instance Layer exists only inside
 *   a level Scene Asset (command palette "Open Project Browser" ->
 *   create level asset -> Open -> Layers tab -> `layers-create-btn`).
 *   Assigning a main-scene entity to a layer has NO UI. Persisting the
 *   layer across reload is BLOCKED today: the mutation replaces only
 *   the in-memory backend doc (`set_asset_document_wasm` resets the
 *   asset log), so Save stays disabled and Back-to-Scene drops it.
 *   This spec asserts layer creation visibility only; layer-after-reload
 *   is NOT_RUN (see step comments).
 * - Logic: EXISTS after fix — Tools > Logic Editor -> pick the built-in
 *   `lga_recipe_jump` recipe. Before the fix this threw
 *   `entry not found: logic_graphs/recipes/platformer_jump.logic.json`
 *   because built-in bodies are embedded, not OPFS files.
 * - Play: EXISTS — menubar play button / mode-context-bar play+stop.
 * - Save: EXISTS — File > Save Scene + modal; success toast added by
 *   the TASK-41 fix (previously only a console.log).
 * - Reopen: EXISTS — fresh page load + File > Load Project restores
 *   entity ids, names and Sprite2D components; editing and re-saving
 *   keep working.
 *
 * Product fixes this E2E drove (RED -> GREEN, reported separately):
 * 1. AssetAuthoringView crashed opening a fresh asset: Rust omits empty
 *    `relationships` when serializing, the view read `.length` blindly.
 * 2. LayersPanel never refreshed after create/delete (parent document
 *    prop does not change on that path): created layers were invisible.
 * 3. `open_logic_graph_asset` (wasm) loaded every body from OPFS, but
 *    built-in recipes have no OPFS file: serve them from the embedded
 *    recipe registry.
 * 4. Scene save showed no visible confirmation: success toast.
 *
 * @full — needs the WASM engine + OPFS, like ui-entity-creation.
 */

import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;

interface SnapEntity {
  id: string;
  name: string;
  components: Array<{ type_id: string }>;
}

async function snapshot(page: Page): Promise<{ entities: SnapEntity[] }> {
  return page.evaluate(() => {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    const raw = (window as any).get_scene_snapshot?.();
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  });
}

async function dismissOnboardingIfVisible(page: Page): Promise<void> {
  const btn = page.locator('[data-testid="onboarding-dismiss-btn"]');
  if ((await btn.count()) > 0 && (await btn.isVisible().catch(() => false))) {
    await btn.click();
  }
}

/** Open a top-level menu and return its portaled dropdown. */
async function openMenu(page: Page, label: string) {
  await page.locator(`[data-testid="menu-${label}"] .menu-trigger`).click();
  return page.locator('[data-testid="menu-dropdown"]');
}

/** File > Save Scene... -> fill the modal name -> confirm -> success toast. */
async function saveSceneViaUi(page: Page, name: string): Promise<void> {
  const dropdown = await openMenu(page, "file");
  await dropdown.locator('[data-testid="save-btn"]').click();
  const input = page.locator('[data-testid="save-scene-name-input"]');
  await expect(input).toBeVisible({ timeout: 10_000 });
  await input.fill(name);
  await page.locator('[data-testid="save-scene-confirm-btn"]').click();
  await expect(page.locator('[data-testid="save-scene-modal"]')).toHaveCount(0);
  // Visible save confirmation (TASK-41 fix 4). Toasts auto-dismiss in 5s,
  // so assert immediately after confirming.
  await expect(page.locator('[data-testid="toast-success"]')).toBeVisible({
    timeout: 10_000,
  });
  await expect(page.locator('[data-testid="toast-success"]')).toContainText(
    `Saved scene "${name}"`,
  );
}

/** File > Load Project — the real reopen control after a page reload. */
async function loadProjectViaUi(page: Page): Promise<void> {
  const dropdown = await openMenu(page, "file");
  await dropdown.locator('[data-testid="load-btn"]').click();
}

test.describe(
  "TASK-41 canonical game from empty project (UI only)",
  { tag: ["@full"] },
  () => {
    test("newcomer creates scene, actors, layer, sprites, logic; plays, saves, reopens", async ({
      page,
    }) => {
      // The full newcomer journey + reload exceeds the cohort's 120s cap on
      // slow runners; this single flow is the deliverable, so give it room.
      test.setTimeout(300_000);

      // -- Start from an empty project (AC3: no fixture mounted) ----------
      await page.goto("/?skip-welcome=1");
      await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
      await expect(page.locator('[data-testid="topbar"]')).toBeVisible();
      await dismissOnboardingIfVisible(page);
      expect(
        (await snapshot(page)).entities,
        "fresh project starts empty",
      ).toHaveLength(0);

      // -- AC1: create scene via the + tab button + prompt dialog ----------
      await page.locator('[data-testid="scene-tab-new-btn"]').click();
      await page
        .locator('[data-testid="prompt-dialog-input"]')
        .fill("Task41 Main");
      await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
      await expect(
        page.locator('[data-testid="scene-tab-Task41 Main"]'),
      ).toBeVisible();

      // -- AC1: two actors via + Add Entity, renamed inline ----------------
      const addEntityBtn = page.locator('[data-testid="add-entity-btn"]');
      await addEntityBtn.click();
      await page.waitForFunction(
        () => {
          // eslint-disable-next-line @typescript-eslint/no-explicit-any
          const doc = JSON.parse((window as any).get_scene_snapshot());
          return doc.entities.length === 1;
        },
        undefined,
        { timeout: 10_000 },
      );
      await addEntityBtn.click();
      await page.waitForFunction(
        () => {
          // eslint-disable-next-line @typescript-eslint/no-explicit-any
          const doc = JSON.parse((window as any).get_scene_snapshot());
          return doc.entities.length === 2;
        },
        undefined,
        { timeout: 10_000 },
      );

      const created = await snapshot(page);
      const [playerId, enemyId] = created.entities.map((e) => e.id);
      expect(playerId).toBeTruthy();
      expect(enemyId).toBeTruthy();
      expect(enemyId).not.toBe(playerId);

      const actorNames = ["Player", "Enemy"];
      const actorIds = [playerId, enemyId];
      for (let i = 0; i < 2; i++) {
        const row = page.locator(
          `[data-testid="hierarchy-entity-${actorIds[i]}"]`,
        );
        await row.locator(".name").dblclick();
        const renameInput = page.locator(
          '[data-testid="hierarchy-rename-input"]',
        );
        await expect(renameInput).toBeVisible({ timeout: 10_000 });
        await renameInput.fill(actorNames[i]);
        await renameInput.press("Enter");
        await expect(row).toContainText(actorNames[i]);
      }

      // -- AC1: Sprite2D on both actors via Inspector Add Component -------
      for (let i = 0; i < 2; i++) {
        await page
          .locator(`[data-testid="hierarchy-entity-${actorIds[i]}"]`)
          .click();
        await page
          .locator(`[data-testid="add-component-btn-${actorIds[i]}"]`)
          .click();
        const spriteItem = page.locator(
          '[data-testid="add-schema-editor.Sprite2D"]',
        );
        await expect(spriteItem).toBeVisible({ timeout: 10_000 });
        await spriteItem.click();
        await expect(
          page.locator('[data-testid="component-editor.Sprite2D"]'),
        ).toBeVisible();
      }
      const withSprites = await snapshot(page);
      for (const entity of withSprites.entities) {
        expect(entity.components.map((c) => c.type_id)).toContain(
          "editor.Sprite2D",
        );
      }

      // -- AC1: layer — create a level Scene Asset via the command palette
      //    (Project Browser only renders in asset-authoring mode), open it,
      //    create a Scene Instance Layer from its Layers tab.
      await page.locator('button[aria-label="Open command palette"]').click();
      await page
        .locator('[data-testid="command-palette-input"]')
        .fill("Open Project Browser");
      await page
        .locator('[data-testid="command-palette-item-view.open-browser"]')
        .click();
      await expect(
        page.locator('[data-testid="project-asset-browser"]'),
      ).toBeVisible({
        timeout: 10_000,
      });

      await page.locator('[data-testid="create-asset-btn"]').click();
      await page
        .locator('[data-testid="prompt-dialog-input"]')
        .fill("task41_level");
      await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
      await page.locator('[data-testid="prompt-dialog-input"]').fill("level");
      await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();

      // Locator-only read: the row testid carries the backend-minted asset
      // id. Poll first (sibling seedOneAsset pattern): the create call is
      // async and lands after the prompt confirms.
      await page.waitForFunction(
        () => {
          // eslint-disable-next-line @typescript-eslint/no-explicit-any
          const catalog = JSON.parse(
            (window as any).get_scene_asset_catalog_json(),
          );
          return (
            Array.isArray(catalog) &&
            catalog.some(
              (e: { logical_path: string }) =>
                e.logical_path === "task41_level",
            )
          );
        },
        undefined,
        { timeout: 15_000 },
      );
      const assetId: string = await page.evaluate(() => {
        // eslint-disable-next-line @typescript-eslint/no-explicit-any
        const catalog = JSON.parse(
          (window as any).get_scene_asset_catalog_json(),
        );
        return catalog.find(
          (e: { logical_path: string }) => e.logical_path === "task41_level",
        )?.asset_id;
      });
      expect(
        assetId,
        "level asset created via UI must be catalogued",
      ).toBeTruthy();

      const assetRow = page.locator(`[data-testid="asset-row-${assetId}"]`);
      await expect(assetRow).toBeVisible();
      await assetRow.locator('[data-testid="asset-open-btn"]').click();
      await expect(
        page.locator('[data-testid="asset-authoring-view"]'),
      ).toBeVisible({
        timeout: 10_000,
      });

      await page.locator('[data-testid="tab-layers"]').click();
      await page.locator('[data-testid="layers-new-name"]').fill("Gameplay");
      await page.locator('[data-testid="layers-create-btn"]').click();
      const layerName = page.locator('[data-testid^="layer-name-"]');
      await expect(layerName).toBeVisible({ timeout: 10_000 });
      await expect(layerName.first()).toContainText("Gameplay");

      await page.locator('[data-testid="back-to-scene-btn"]').click();
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Scene");

      // -- AC1: basic logic — Tools > Logic Editor, pick built-in jump recipe
      const toolsMenu = await openMenu(page, "tools");
      await toolsMenu.locator('[data-testid="menu-item-logic-editor"]').click();
      await expect(page.locator('[data-testid="recipe-picker"]')).toBeVisible({
        timeout: 10_000,
      });
      await page.locator('[data-testid="recipe-btn-lga_recipe_jump"]').click();

      const logicEditor = page.locator('[data-testid="logic-graph-editor"]');
      await expect(
        logicEditor.locator(".react-flow__node").first(),
      ).toBeVisible({
        timeout: 15_000,
      });
      expect(
        await logicEditor.locator(".react-flow__node").count(),
      ).toBeGreaterThanOrEqual(3);
      // Secondary read: the wired graph (sensor -> gate -> actuator) opened.
      const graphJson: string = await page.evaluate(async () => {
        // eslint-disable-next-line @typescript-eslint/no-explicit-any
        return String(await (window as any).get_logic_graph());
      });
      expect(graphJson).toContain("sensor.key_pressed");
      expect(graphJson).toContain("actuator.apply_impulse");

      // -- AC1: play (preview runs, then stop back to scene) ---------------
      await page.locator(".menubar-play-button").click();
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Play");
      await page.locator('[data-testid="mode-context-bar-stop-btn"]').click();
      await expect(
        page.locator('[data-testid="mode-context-bar-mode"]'),
      ).toContainText("Scene");
      await expect(
        page.locator(`[data-testid="hierarchy-entity-${playerId}"]`),
      ).toBeVisible();

      // -- AC1: save via File menu ------------------------------------------
      await saveSceneViaUi(page, "Task41 Main");

      // -- AC2: close/reopen — fresh page load on the same OPFS profile,
      //    then the real Load Project control. Ids, names and sprite
      //    references must survive; editing + re-saving must keep working.
      await page.reload();
      await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
      await loadProjectViaUi(page);

      for (let i = 0; i < 2; i++) {
        const row = page.locator(
          `[data-testid="hierarchy-entity-${actorIds[i]}"]`,
        );
        await expect(
          row,
          `actor ${actorIds[i]} must survive reopen`,
        ).toBeVisible({
          timeout: 15_000,
        });
        await expect(row).toContainText(actorNames[i]);
      }
      const reopened = await snapshot(page);
      expect(reopened.entities.map((e) => e.id).sort()).toEqual(
        [...actorIds].sort(),
      );
      for (const entity of reopened.entities) {
        expect(entity.components.map((c) => c.type_id)).toContain(
          "editor.Sprite2D",
        );
      }

      // Continue editing after reopen: add a third actor and save again.
      await page.locator('[data-testid="add-entity-btn"]').click();
      await page.waitForFunction(
        (expected: number) => {
          // eslint-disable-next-line @typescript-eslint/no-explicit-any
          const doc = JSON.parse((window as any).get_scene_snapshot());
          return doc.entities.length === expected;
        },
        3,
        { timeout: 10_000 },
      );
      await saveSceneViaUi(page, "Task41 Main");
      expect((await snapshot(page)).entities).toHaveLength(3);

      // The level asset reference survives reopen (catalog row visible).
      // NOT_RUN by design: the Gameplay *layer* inside it does not survive
      // a page reload today — layer mutations never reach OPFS because
      // Save stays disabled after create (see characterization above).
      await page.locator('button[aria-label="Open command palette"]').click();
      await page
        .locator('[data-testid="command-palette-input"]')
        .fill("Open Project Browser");
      await page
        .locator('[data-testid="command-palette-item-view.open-browser"]')
        .click();
      await expect(
        page.locator(`[data-testid="asset-row-${assetId}"]`),
      ).toBeVisible({
        timeout: 15_000,
      });
      await expect(
        page.locator(`[data-testid="asset-row-${assetId}"]`),
      ).toContainText("task41_level");
    });
  },
);
