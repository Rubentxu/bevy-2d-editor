/**
 * rig-studio — TASK-218 (C12) real-GUI evidence for the Rigging &
 * Animation Studio.
 *
 * Drives the actual panel on the real editor (WASM engine via the
 * dev server): create a biped rig from a template, edit the IK
 * goal, edit a skin weight, generate+bake a walk cycle, edit a
 * curve key, undo/redo the key edit, and save — asserting at each
 * step that the Rust document (read back through the same
 * `rig_studio_*` bridge the panel uses, never React state) carries
 * the edit. The saved document is the same `SceneDocument` the
 * SDK reopens (`crates/editor-application/tests/rig_studio_roundtrip.rs`).
 *
 * @full — needs the WASM engine via the dev server.
 * Run: `bld e2e npx playwright test --config=playwright.full.config.ts tests/rig-studio.spec.ts --workers=1`
 */

import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;

const CUSTOM_SCENE = {
  version: "0.1",
  scene_id: "rig-scene",
  name: "Rig Scene",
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

function firstRotationKey(state: any): { bone: string; value: number } {
  const clip = (state.clips ?? []).find((c: any) => c.name === "walk");
  expect(clip, "walk clip exists in document state").toBeTruthy();
  for (const track of clip.tracks ?? []) {
    if (track.rotation?.length) {
      return { bone: track.bone, value: track.rotation[0].rotation_rad };
    }
  }
  throw new Error("walk clip has no rotation keys");
}

function keyValue(state: any, bone: string): number {
  const clip = (state.clips ?? []).find((c: any) => c.name === "walk");
  const track = (clip?.tracks ?? []).find((t: any) => t.bone === bone);
  return track.rotation[0].rotation_rad;
}

test.describe(
  "Rigging & Animation Studio (TASK-218)",
  { tag: ["@full"] },
  () => {
    test("create rig, edit IK/weights, generate motion, edit curve, undo/redo, save", async ({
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

      // Load a known scene so Save writes under a known name.
      await page.waitForFunction(
        () => typeof (window as any).__editorTest__.load_scene_json === "function",
        undefined,
        { timeout: WASM_LOAD_TIMEOUT },
      );
      await page.evaluate((scene) => {
        (window as any).__editorTest__.load_scene_json(JSON.stringify(scene));
      }, CUSTOM_SCENE);

      // Open the Studio through the real Tools menu.
      const toolsMenu = await openMenu(page, "tools");
      await toolsMenu.locator('[data-testid="menu-item-rig-studio"]').click();
      const panel = page.locator('[data-testid="rig-studio-panel"]');
      await expect(panel).toBeVisible({ timeout: 30_000 });
      await expect(
        page.locator('[data-testid="rig-studio-empty"]'),
      ).toBeVisible();

      // 1) Create a biped rig from a template (Rust C10 generation).
      await page
        .locator('[data-testid="rig-template-kind"]')
        .selectOption("biped");
      await page.locator('[data-testid="rig-template-size"]').fill("180");
      await page.locator('[data-testid="rig-create-template"]').click();
      await expect(
        page.locator('[data-testid="rig-bone-hand_left"]'),
      ).toBeVisible({
        timeout: 30_000,
      });
      await expect(page.locator('[data-testid="rig-viewport"]')).toBeVisible();
      await expect(page.locator('[data-testid="rig-metrics"]')).toContainText(
        "bones",
      );

      const stateAfterCreate = await readRigState(page);
      expect(
        stateAfterCreate,
        "rig persisted in document after create",
      ).toBeTruthy();
      expect(stateAfterCreate.skeleton.bones.length).toBeGreaterThan(10);
      expect(
        stateAfterCreate.skeleton.bones.some((b: any) => b.role === "hand"),
        "template roles visible in document skeleton",
      ).toBe(true);

      // 2) Edit the IK goal: hand must move under Rust FK.
      const fkBefore = await readFk(page);
      const handBefore = fkBefore.get("hand_left");
      expect(handBefore, "hand_left in FK output").toBeTruthy();
      const ikTarget = {
        x: handBefore!.x + 20,
        y: handBefore!.y - 15,
      };
      const ikX = page.locator('[data-testid="rig-ik-x"]');
      const ikY = page.locator('[data-testid="rig-ik-y"]');
      await ikX.scrollIntoViewIfNeeded();
      await ikX.fill(String(ikTarget.x));
      await ikY.fill(String(ikTarget.y));
      await page.locator('[data-testid="rig-ik-apply"]').click();
      await expect(page.locator('[data-testid="rig-ik-status"]')).toContainText(
        "IK",
        {
          timeout: 30_000,
        },
      );
      await expect
        .poll(
          async () => {
            const fk = await readFk(page);
            const hand = fk.get("hand_left");
            if (!hand || !handBefore) return false;
            return (
              Math.abs(hand.x - handBefore.x) > 1 ||
              Math.abs(hand.y - handBefore.y) > 1
            );
          },
          { timeout: 30_000 },
        )
        .toBe(true);
      const stateAfterIk = await readRigState(page);
      expect(
        Math.abs(stateAfterIk.ik_goals[0].target.x - ikTarget.x),
      ).toBeLessThan(0.001);

      // 3) Edit a skin weight on vertex 0 for its dominant bone.
      const dominant = [
        ...stateAfterIk.skinned_mesh.weights[0].influences,
      ].sort((a: any, b: any) => b.weight - a.weight)[0].bone as string;
      const dominantBefore =
        stateAfterIk.skinned_mesh.weights[0].influences.find(
          (i: any) => i.bone === dominant,
        ).weight as number;
      await page.locator(`[data-testid="rig-bone-${dominant}"]`).click();
      await expect(
        page.locator('[data-testid="rig-selected-bone"]'),
      ).toContainText(dominant);
      await page.locator('[data-testid="rig-weight-value"]').fill("3");
      const weightApply = page.locator('[data-testid="rig-weight-apply"]');
      await weightApply.scrollIntoViewIfNeeded();
      await weightApply.click();
      await expect(
        page.locator('[data-testid="rig-studio-status"]'),
      ).toContainText("renormalised", { timeout: 30_000 });
      const stateAfterWeight = await readRigState(page);
      const influencesAfter =
        stateAfterWeight.skinned_mesh.weights[0].influences;
      const sum = influencesAfter.reduce(
        (acc: number, i: any) => acc + i.weight,
        0,
      );
      expect(Math.abs(sum - 1)).toBeLessThan(1e-3);
      const dominantAfter = influencesAfter.find(
        (i: any) => i.bone === dominant,
      ).weight;
      expect(dominantAfter).toBeGreaterThan(dominantBefore);

      // 4) Generate walk motion (C11 baked to an editable clip) and play.
      const generate = page.locator('[data-testid="rig-generate-walk"]');
      await generate.scrollIntoViewIfNeeded();
      await generate.click();
      await expect(page.locator('[data-testid="rig-keyframes"]')).toContainText(
        "key 0",
        {
          timeout: 30_000,
        },
      );
      await expect(
        page.locator('[data-testid="rig-time-readout"]'),
      ).toBeVisible();
      await page.locator('[data-testid="rig-play"]').click();
      await page.waitForTimeout(350);
      await page.locator('[data-testid="rig-pause"]').click();

      // 5) Edit a curve key in the timeline (numeric "editar curva").
      const key = firstRotationKey(await readRigState(page));
      const edited = key.value + 0.5;
      const keyInput = page.locator(
        `[data-testid="rig-key-${key.bone}-0-value"]`,
      );
      await keyInput.scrollIntoViewIfNeeded();
      await keyInput.fill(String(edited));
      await page.locator(`[data-testid="rig-key-${key.bone}-0-apply"]`).click();
      await expect
        .poll(async () => keyValue(await readRigState(page), key.bone), {
          timeout: 30_000,
        })
        .toBeCloseTo(edited, 4);

      // 6) Undo/redo the key edit through the document command log.
      await page.locator('[data-testid="rig-undo"]').click();
      await expect
        .poll(async () => keyValue(await readRigState(page), key.bone), {
          timeout: 30_000,
        })
        .toBeCloseTo(key.value, 4);
      await page.locator('[data-testid="rig-redo"]').click();
      await expect
        .poll(async () => keyValue(await readRigState(page), key.bone), {
          timeout: 30_000,
        })
        .toBeCloseTo(edited, 4);

      // 7) Save; the scene snapshot (the document the SDK opens)
      // carries skeleton, IK goal, weights and the edited clip.
      const save = page.locator('[data-testid="rig-save"]');
      await save.scrollIntoViewIfNeeded();
      await save.click();
      await expect(
        page.locator('[data-testid="rig-studio-status"]'),
      ).toContainText("Saved scene", { timeout: 30_000 });
      const snapshot: any = await page.evaluate(() => {
        const raw = (window as any).__editorTest__.get_scene_snapshot();
        return typeof raw === "string" ? JSON.parse(raw) : raw;
      });
      expect(
        snapshot.rig_studio,
        "rig_studio persisted in scene snapshot",
      ).toBeTruthy();
      expect(snapshot.rig_studio.skeleton.bones.length).toBeGreaterThan(10);
      expect(
        snapshot.rig_studio.clips.some((c: any) => c.name === "walk"),
        "walk clip persisted",
      ).toBe(true);
      const savedKey = snapshot.rig_studio.clips
        .find((c: any) => c.name === "walk")
        .tracks.find((t: any) => t.bone === key.bone).rotation[0].rotation_rad;
      expect(savedKey).toBeCloseTo(edited, 4);

      expect(pageErrors, "no page errors during the rig studio flow").toEqual(
        [],
      );
    });
  },
);
