/**
 * TASK-762 — seleccionar y corregir una clave de rotación
 * desde la pista.
 *
 * Drives the real editor over the Rust/WASM engine (own vite
 * port via playwright.task762.config.ts):
 * - AC1: chest rotation key 3 is selected by identity from
 *   the tracks window with the keyboard (focus key 2, then
 *   ArrowRight; ArrowUp nudges the draft), fixing its exact
 *   time/value from the typed projection; moving the 10 ms
 *   scrub cursor does not retarget the selection. The pelvis
 *   translation lane offers no rotation editing (no button,
 *   no input inside the row).
 * - AC2: applying 0.37 rad persists in the document clip
 *   (read back through get_rig_studio) with neighbour keys,
 *   key times and the translation lane untouched; panel
 *   Undo/Redo round-trip exactly that key.
 * - AC3 (GUI lane): unloading the clip expires the selection
 *   — the editor disappears and the persisted clip is
 *   byte-identical afterwards. The domain/service lanes
 *   (fractional times, concurrent clip switch, invalid
 *   index, stale revision) live in the Rust tests
 *   task762_* (editor-model rig_studio + editor-application
 *   task762_rig_key_edit).
 */
import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;

const CUSTOM_SCENE = {
  version: "0.1",
  scene_id: "task762-scene",
  name: "Task762 Scene",
  entities: [
    {
      id: "rig-target",
      name: "Hero",
      components: [
        { type_id: "editor.Name", values: { name: "Hero" } },
        {
          type_id: "editor.Transform2D",
          values: {
            translation: { x: 12, y: -8 },
            rotation: 0,
            scale: { x: 1, y: 1 },
          },
        },
      ],
    },
  ],
};

async function bootEditor(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.evaluate(() => {
    document.querySelector('[data-testid="welcome-overlay"]')?.remove();
  });
  await page.waitForFunction(
    () => typeof (window as any).__editorTest__?.load_scene_json === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
}

async function loadCustomScene(page: Page): Promise<void> {
  await page.evaluate((scene) => {
    (window as any).__editorTest__.load_scene_json(JSON.stringify(scene));
  }, CUSTOM_SCENE);
  await expect(
    page.locator('[data-testid="hierarchy-entity-rig-target"]'),
  ).toBeVisible({ timeout: 30_000 });
}

async function openStudioFromMenu(page: Page): Promise<void> {
  const toolsMenu = await openMenu(page, "tools");
  await toolsMenu.locator('[data-testid="menu-item-rig-studio"]').click();
  await expect(page.locator('[data-testid="studio-window"]')).toBeVisible({
    timeout: 30_000,
  });
}

async function createBiped180(page: Page): Promise<void> {
  await page.locator('[data-testid="rig-template-kind"]').selectOption("biped");
  await page.locator('[data-testid="rig-template-size"]').fill("180");
  await page.locator('[data-testid="rig-create-template"]').click();
  await expect(page.locator('[data-testid="rig-bone-hand_left"]')).toBeVisible({
    timeout: 30_000,
  });
}

async function readRig(page: Page): Promise<{ state: any }> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_rig_studio();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    return { state: parsed?.state ?? null };
  });
}

interface ChestLane {
  times: number[];
  values: number[];
}

async function chestLane(page: Page): Promise<ChestLane> {
  const { state } = await readRig(page);
  const clip = state.clips.find((c: any) => c.name === "walk");
  const track = clip.tracks.find((t: any) => t.bone === "chest");
  return {
    times: track.rotation.map((k: any) => k.time_ms),
    values: track.rotation.map((k: any) => k.rotation_rad),
  };
}

async function pelvisTranslation(page: Page): Promise<any> {
  const { state } = await readRig(page);
  const clip = state.clips.find((c: any) => c.name === "walk");
  const track = clip.tracks.find((t: any) => t.bone === "pelvis");
  return track.translation ?? null;
}

async function scrubTo(page: Page, tMs: number): Promise<void> {
  await page.evaluate((t) => {
    const el = document.querySelector(
      '[data-testid="rig-scrub"]',
    ) as HTMLInputElement | null;
    if (!el) throw new Error("rig-scrub not found");
    const setter = Object.getOwnPropertyDescriptor(
      window.HTMLInputElement.prototype,
      "value",
    )?.set;
    if (!setter) throw new Error("range value setter unavailable");
    setter.call(el, String(t));
    el.dispatchEvent(new Event("input", { bubbles: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  }, tMs);
}

test.describe("TASK-762 select and correct a rotation key from the track", () => {
  test("AC1+AC2+AC3: keyboard-select chest key 3, apply 0.37 rad, undo/redo bounded, translation lane has no rotation editor, expired selection writes nothing", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    await loadCustomScene(page);
    await openStudioFromMenu(page);
    await createBiped180(page);
    await page.locator('[data-testid="rig-generate-walk"]').click();
    await expect(
      page.locator('[data-testid="rig-studio-status"]'),
    ).toContainText('Walk cycle generated and baked to clip "walk"', {
      timeout: 30_000,
    });
    await page
      .getByRole("button", { name: "Open animation tracks window" })
      .click();
    await expect(
      page.locator('[data-testid="rig-animation-window"]'),
    ).toBeVisible({ timeout: 30_000 });

    // AC1: the translation lane offers no rotation editing —
    // no button and no input inside the pelvis row; its key
    // markers stay plain spans.
    const pelvisRow = page.locator(
      '[data-testid="rig-track-pelvis-translation"]',
    );
    await expect(pelvisRow).toHaveAttribute("data-query-only", "true");
    await expect(
      pelvisRow.locator("button[data-testid^='rig-track-key-']"),
    ).toHaveCount(0);
    await expect(pelvisRow.locator("input")).toHaveCount(0);
    const pelvisKey0 = page.locator(
      '[data-testid="rig-track-key-pelvis-translation-0"]',
    );
    await expect(pelvisKey0).toBeVisible();
    expect(
      await pelvisKey0.evaluate((el) => el.tagName),
      "translation key marker is not a control",
    ).toBe("SPAN");

    // Baseline persisted lane before any edit.
    const before = await chestLane(page);
    expect(before.values.length).toBeGreaterThan(4);
    const pelvisBefore = await pelvisTranslation(page);
    const key3Time = before.times[3];
    const key3Value = before.values[3];

    // AC1: keyboard selection — focus chest key 2 (a real
    // button, Tab-reachable), ArrowRight moves to key 3 and
    // fixes its identity (exact projection time/value).
    const key2 = page.locator('[data-testid="rig-track-key-chest-rotation-2"]');
    const key3 = page.locator('[data-testid="rig-track-key-chest-rotation-3"]');
    await expect(key3).toHaveCount(1);
    expect(
      await key3.evaluate((el) => el.tagName),
      "rotation key marker is a focusable button",
    ).toBe("BUTTON");
    await key2.focus();
    await page.keyboard.press("ArrowRight");
    await expect(key3).toBeFocused();
    await expect(key3).toHaveAttribute("aria-pressed", "true");
    await expect(
      page.locator('[data-testid="rig-selected-bone"]'),
    ).toContainText("chest");
    await expect(
      page.locator('[data-testid="rig-selected-key-identity"]'),
    ).toContainText(
      `chest key 3 @ ${key3Time.toFixed(3)}ms = ${key3Value.toFixed(3)} rad (clip walk)`,
    );

    // The 10 ms scrub cursor moving must not retarget the
    // chosen key: identity stays chest#3 at its exact time.
    await scrubTo(page, 400);
    await expect(
      page.locator('[data-testid="rig-selected-key-identity"]'),
    ).toContainText(`chest key 3 @ ${key3Time.toFixed(3)}ms`);

    // AC1: ArrowUp operates the selected key (draft +0.05).
    await key3.focus();
    await page.keyboard.press("ArrowUp");
    const nudged = Number(
      await page.locator('[data-testid="rig-selected-key-value"]').inputValue(),
    );
    expect(nudged, "ArrowUp nudged the draft by the 0.05 step").toBeCloseTo(
      key3Value + 0.05,
      6,
    );

    // AC2: apply 0.37 rad through the editor's Apply control
    // (keyboard: focus + Enter), then read the persisted clip.
    await page.locator('[data-testid="rig-selected-key-value"]').fill("0.37");
    await page.locator('[data-testid="rig-selected-key-apply"]').focus();
    await page.keyboard.press("Enter");
    await expect(
      page.locator('[data-testid="rig-studio-status"]'),
    ).toContainText("Rotation key chest#3 set to 0.37 rad", {
      timeout: 30_000,
    });
    await expect
      .poll(async () => (await chestLane(page)).values[3], {
        timeout: 30_000,
      })
      .toBeCloseTo(0.37, 6);
    const edited = await chestLane(page);
    expect(edited.times, "key times unchanged by the edit").toEqual(
      before.times,
    );
    expect(edited.values[2], "key 2 untouched").toBe(before.values[2]);
    expect(edited.values[4], "key 4 untouched").toBe(before.values[4]);
    expect(
      await pelvisTranslation(page),
      "pelvis translation lane untouched",
    ).toEqual(pelvisBefore);
    await expect(
      page.locator('[data-testid="rig-selected-key-identity"]'),
    ).toContainText("= 0.370 rad");

    // AC2: Undo returns key 3 to its authored value, Redo
    // restores 0.37; neighbours never move.
    await page.locator('[data-testid="rig-undo"]').click();
    await expect
      .poll(async () => (await chestLane(page)).values[3], {
        timeout: 30_000,
      })
      .toBeCloseTo(key3Value, 6);
    await page.locator('[data-testid="rig-redo"]').click();
    await expect
      .poll(async () => (await chestLane(page)).values[3], {
        timeout: 30_000,
      })
      .toBeCloseTo(0.37, 6);
    const redone = await chestLane(page);
    expect(redone.values[2]).toBe(before.values[2]);
    expect(redone.values[4]).toBe(before.values[4]);

    // AC3 (GUI): unloading the clip expires the selection —
    // the editor disappears and the persisted clip is
    // byte-identical afterwards (nothing written anywhere).
    const clipBeforeExpiry = (await readRig(page)).state.clips.find(
      (c: any) => c.name === "walk",
    );
    await key3.focus();
    await expect(
      page.locator('[data-testid="rig-selected-key-editor"]'),
    ).toBeVisible();
    await page.locator('[data-testid="rig-clip-select"]').selectOption("");
    await expect(
      page.locator('[data-testid="rig-selected-key-editor"]'),
    ).toBeHidden({ timeout: 30_000 });
    const clipAfterExpiry = (await readRig(page)).state.clips.find(
      (c: any) => c.name === "walk",
    );
    expect(
      clipAfterExpiry,
      "expired selection wrote nothing to the persisted clip",
    ).toEqual(clipBeforeExpiry);

    expect(pageErrors, "no page errors in the AC1/AC2/AC3 journey").toEqual([]);
  });
});
