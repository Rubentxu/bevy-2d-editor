/**
 * rig-instances — TASK-351 real-GUI evidence for rig instances.
 *
 * Drives the Rigging & Animation Studio panel on the real editor
 * (WASM engine via the dev server): create a biped rig, add a
 * second instance of its definition from the panel, rotate a bone
 * on that instance (selected or not), then re-select the default
 * instance and prove the sibling pose survived untouched. Every
 * assertion reads the persisted Rust document back through the
 * `rig_studio_*` bridge (`get_rig_studio` / `rig_studio_fk`),
 * never React state.
 *
 * @full — needs the WASM engine via the dev server.
 * Run: `npx playwright test --config=playwright.full.config.ts tests/rig-instances.spec.ts --workers=1`
 */

import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;

const CUSTOM_SCENE = {
  version: "0.1",
  scene_id: "rig-instances-scene",
  name: "Rig Instances Scene",
  entities: [
    {
      id: "rig-target",
      name: "Hero",
      components: [
        { type_id: "editor.Name", values: { name: "Hero" } },
        {
          type_id: "editor.Transform2D",
          values: {
            translation: { x: 0, y: 0 },
            rotation: 0,
            scale: { x: 1, y: 1 },
          },
        },
      ],
    },
  ],
};

/** Read the persisted rig state through the production bridge. */
async function readRigState(page: Page): Promise<any> {
  return page.evaluate(() => {
    const w = window as any;
    const raw = (w as any).__editorTest__.get_rig_studio();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    return parsed?.state ?? null;
  });
}

async function readFk(
  page: Page,
): Promise<Map<string, { x: number; y: number }>> {
  const bones: any[] = await page.evaluate(() => {
    const w = window as any;
    const raw = (w as any).__editorTest__.rig_studio_fk();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    return parsed?.fk?.bones ?? [];
  });
  return new Map(bones.map((b) => [b.id, { x: b.x, y: b.y }]));
}

function instanceById(state: any, id: string): any {
  return (state.instances ?? []).find((i: any) => i.id === id);
}

function instanceBoneRotation(state: any, id: string, bone: string) {
  return instanceById(state, id)?.pose?.overrides?.[bone]?.rotation_rad;
}

test.describe(
  "Rig instances in the Studio (TASK-351)",
  { tag: ["@full"] },
  () => {
    test("add instance, rotate its bone, re-select default instance untouched", async ({
      page,
    }) => {
      test.setTimeout(300_000);
      const pageErrors: string[] = [];
      page.on("pageerror", (error) => pageErrors.push(String(error)));

      await page.goto("/?skip-welcome=1");
      await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
        timeout: WASM_LOAD_TIMEOUT,
      });
      await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
      await page.evaluate(() => {
        document.querySelector('[data-testid="welcome-overlay"]')?.remove();
      });

      await page.waitForFunction(
        () => typeof (window as any).__editorTest__.load_scene_json === "function",
        undefined,
        { timeout: WASM_LOAD_TIMEOUT },
      );
      await page.evaluate((scene) => {
        (window as any).__editorTest__.load_scene_json(JSON.stringify(scene));
      }, CUSTOM_SCENE);

      const toolsMenu = await openMenu(page, "tools");
      await toolsMenu.locator('[data-testid="menu-item-rig-studio"]').click();
      const panel = page.locator('[data-testid="rig-studio-panel"]');
      await expect(panel).toBeVisible({ timeout: 30_000 });

      // Create a biped rig (ships one definition + default instance).
      await page
        .locator('[data-testid="rig-template-kind"]')
        .selectOption("biped");
      await page.locator('[data-testid="rig-template-size"]').fill("180");
      await page.locator('[data-testid="rig-create-template"]').click();
      await expect(
        page.locator('[data-testid="rig-bone-forearm_left"]'),
      ).toBeVisible({ timeout: 30_000 });

      const created = await readRigState(page);
      expect(created.definitions.length, "one definition registered").toBe(1);
      const definitionId = created.definitions[0].id as string;
      expect(created.instances.length, "one default instance").toBe(1);
      const defaultInstance = created.instances[0].id as string;
      expect(created.selected_instance).toBe(defaultInstance);
      await expect(
        page.locator('[data-testid="rig-selected-instance"]'),
      ).toContainText(defaultInstance);

      // Add a second instance of the same definition from the panel.
      await page.locator('[data-testid="rig-instance-new-id"]').fill("hero_b");
      await page.locator('[data-testid="rig-instance-add"]').click();
      await expect(
        page.locator('[data-testid="rig-studio-status"]'),
      ).toContainText('Instance "hero_b" added', { timeout: 30_000 });
      await expect(
        page.locator('[data-testid="rig-instance-hero_b"]'),
      ).toBeVisible();
      await expect(
        page.locator('[data-testid="rig-selected-instance"]'),
      ).toContainText("hero_b");
      await expect
        .poll(async () => (await readRigState(page)).instances.length, {
          timeout: 30_000,
        })
        .toBe(2);
      const afterAdd = await readRigState(page);
      expect(instanceById(afterAdd, "hero_b").definition_id).toBe(definitionId);
      expect(afterAdd.selected_instance).toBe("hero_b");

      // Rotate forearm_left on hero_b only; FK (hero_b selected) moves.
      await page.locator('[data-testid="rig-bone-forearm_left"]').click();
      await page
        .locator('[data-testid="rig-instance-target"]')
        .selectOption("hero_b");
      await page
        .locator('[data-testid="rig-instance-rotation-input"]')
        .fill("0.9");
      const handBefore = (await readFk(page)).get("hand_left");
      expect(handBefore, "hand_left in FK output").toBeTruthy();
      const apply = page.locator('[data-testid="rig-instance-rotation-apply"]');
      await apply.scrollIntoViewIfNeeded();
      await apply.click();
      await expect(
        page.locator('[data-testid="rig-studio-status"]'),
      ).toContainText("Instance rotation applied", { timeout: 30_000 });
      await expect
        .poll(
          async () =>
            instanceBoneRotation(
              await readRigState(page),
              "hero_b",
              "forearm_left",
            ),
          { timeout: 30_000 },
        )
        .toBeCloseTo(0.9, 4);
      await expect(
        page.locator('[data-testid="rig-instance-rotation-current"]'),
      ).toContainText("0.900");
      await expect
        .poll(
          async () => {
            const hand = (await readFk(page)).get("hand_left");
            if (!hand || !handBefore) return false;
            return (
              Math.abs(hand.x - handBefore.x) > 1 ||
              Math.abs(hand.y - handBefore.y) > 1
            );
          },
          { timeout: 30_000 },
        )
        .toBe(true);

      // Re-select the default instance: flat view follows it and
      // hero_b keeps its own pose (sibling isolation in Rust).
      await page
        .locator(`[data-testid="rig-instance-${defaultInstance}"]`)
        .click();
      await expect(
        page.locator('[data-testid="rig-selected-instance"]'),
      ).toContainText(defaultInstance, { timeout: 30_000 });
      const afterSelect = await readRigState(page);
      expect(afterSelect.selected_instance).toBe(defaultInstance);
      expect(
        afterSelect.pose?.overrides?.forearm_left?.rotation_rad,
        "flat view shows the default instance (no override)",
      ).toBeUndefined();
      expect(
        instanceBoneRotation(afterSelect, "hero_b", "forearm_left"),
        "hero_b pose survived the re-selection",
      ).toBeCloseTo(0.9, 4);
      expect(
        instanceBoneRotation(afterSelect, defaultInstance, "forearm_left"),
        "default instance pose untouched",
      ).toBeUndefined();

      expect(pageErrors, "no page errors during the instance flow").toEqual([]);
    });
  },
);
