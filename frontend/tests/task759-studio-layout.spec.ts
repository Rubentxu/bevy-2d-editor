/**
 * TASK-759 — recuperar distribución y foco por estudio sin perder la escena.
 *
 * Drives the real editor over the Rust/WASM engine (own vite port via
 * playwright.task759.config.ts):
 * - AC1: folding/swapping Rigging panes survives Volver + re-entry
 *   with Rigging's own disposition; resetting it leaves the Scene
 *   dock disposition (widths + persisted panel regions) untouched.
 *   Ctrl+K inside the studio shows Scene destinations as
 *   unavailable with their requirement instead of dispatching them.
 * - AC2: layout/focus/palette operations inside the studio never
 *   alter the Rust scene snapshot (entity identity) or the rig
 *   revision; background chords and the __executeCommand seam
 *   resolved from the older Scene session refuse to mutate.
 * - AC3: keyboard reachability + visible focus in both themes and
 *   at 200% (800x450); Escape defers to the top confirm dialog and
 *   restores focus inside the studio; single keyboard activation
 *   dispatches exactly once (fold toggle, palette Add Entity).
 */
import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;

const CUSTOM_SCENE = {
  version: "0.1",
  scene_id: "task759-scene",
  name: "Task759 Scene",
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

async function selectHero(page: Page): Promise<void> {
  await page.locator('[data-testid="hierarchy-entity-rig-target"]').click();
  await expect(
    page.locator('[data-testid="hierarchy-entity-rig-target"]'),
  ).toHaveAttribute("aria-selected", "true");
}

async function openRiggingFromMenu(page: Page): Promise<void> {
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

/**
 * AC2 invariance key: scene identity + entity identity set from the
 * Rust snapshot (serialization-order independent). Layout/focus/
 * palette operations must never change it.
 */
async function sceneKey(page: Page): Promise<string> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_scene_snapshot();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    const entities = (parsed?.entities ?? []).map(
      (e: any) => `${e.id}:${e.name ?? ""}`,
    );
    entities.sort();
    return `${parsed?.scene_id ?? ""}|${entities.join(",")}`;
  });
}

async function rigRevision(page: Page): Promise<string | null> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_rig_studio();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    return typeof parsed?.revision === "string" ? parsed.revision : null;
  });
}

async function activeTestId(page: Page): Promise<string | null> {
  return page.evaluate(() => {
    const el = document.activeElement as HTMLElement | null;
    return el?.getAttribute?.("data-testid") ?? null;
  });
}

async function focusByTab(page: Page, testId: string): Promise<void> {
  for (let i = 0; i < 60; i++) {
    if ((await activeTestId(page)) === testId) return;
    await page.keyboard.press("Tab");
  }
  expect(await activeTestId(page), `Tab reaches ${testId}`).toBe(testId);
}

async function entityCount(page: Page): Promise<number> {
  return page.evaluate(
    () =>
      document.querySelectorAll('[data-testid^="hierarchy-entity-"]').length,
  );
}

test.describe("TASK-759 per-studio layout and focus recovery", () => {
  test("AC1+AC2: Rigging disposition survives Volver/re-entry; resetting it never touches Scene", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    await loadCustomScene(page);
    await selectHero(page);

    // Scene disposition baseline (before the studio trip).
    const sceneKeyBefore = await sceneKey(page);
    const dockLsBefore = await page.evaluate(() =>
      localStorage.getItem("bevy-2d-editor:dock-panel-regions"),
    );
    const leftWidthBefore = (
      await page.locator('[data-testid="dock-region-left"]').boundingBox()
    )?.width;
    expect(leftWidthBefore).toBeTruthy();

    await openRiggingFromMenu(page);
    await expect(page.locator('[data-testid="studio-window"]')).toHaveAttribute(
      "data-layout-scope",
      "rig",
    );
    await createBiped180(page);
    const sceneKeyInStudio = await sceneKey(page);
    const rigRevBefore = await rigRevision(page);

    // Fold the inspector and swap sides: Rigging's own disposition.
    await page.locator('[data-testid="rig-layout-toggle-inspector"]').click();
    await expect(page.locator('[data-testid="rig-inspector"]')).toBeHidden();
    await page.locator('[data-testid="rig-layout-swap"]').click();
    await page.locator('[data-testid="rig-layout-toggle-inspector"]').click();
    await expect(page.locator('[data-testid="rig-inspector"]')).toBeVisible();
    const treeBox = await page
      .locator('[data-testid="rig-tree-pane"]')
      .boundingBox();
    const inspBox = await page
      .locator('[data-testid="rig-inspector"]')
      .boundingBox();
    expect(treeBox && inspBox).toBeTruthy();
    expect(
      inspBox!.x + inspBox!.width <= treeBox!.x + 1,
      "inspector swapped to the left of the tree",
    ).toBe(true);

    // AC2: disposition changes are presentation-only.
    expect(await sceneKey(page), "scene identity unchanged by layout").toBe(
      sceneKeyInStudio,
    );
    expect(await rigRevision(page), "rig revision unchanged by layout").toBe(
      rigRevBefore,
    );

    // Volver: Scene disposition and selection intact.
    await page.locator('[data-testid="studio-back"]').click();
    await expect(page.locator('[data-testid="studio-window"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="dock-layout"]')).toHaveAttribute(
      "data-layout-scope",
      "scene",
    );
    await expect(
      page.locator('[data-testid="hierarchy-entity-rig-target"]'),
    ).toHaveAttribute("aria-selected", "true");
    expect(
      await page.evaluate(() =>
        localStorage.getItem("bevy-2d-editor:dock-panel-regions"),
      ),
      "Scene panel regions untouched by the studio trip",
    ).toBe(dockLsBefore);
    const leftWidthAfterTrip = (
      await page.locator('[data-testid="dock-region-left"]').boundingBox()
    )?.width;
    expect(leftWidthAfterTrip).toBeCloseTo(leftWidthBefore!, 0);

    // Re-entry recovers Rigging's own disposition.
    await openRiggingFromMenu(page);
    await expect(page.locator('[data-testid="rig-metrics"]')).toContainText(
      "17 bones",
    );
    const inspBox2 = await page
      .locator('[data-testid="rig-inspector"]')
      .boundingBox();
    const treeBox2 = await page
      .locator('[data-testid="rig-tree-pane"]')
      .boundingBox();
    expect(inspBox2 && treeBox2).toBeTruthy();
    expect(
      inspBox2!.x + inspBox2!.width <= treeBox2!.x + 1,
      "swapped disposition recovered on re-entry",
    ).toBe(true);

    // Resetting Rigging restores its defaults — and only its.
    await page.locator('[data-testid="rig-layout-reset"]').click();
    const treeBox3 = await page
      .locator('[data-testid="rig-tree-pane"]')
      .boundingBox();
    const inspBox3 = await page
      .locator('[data-testid="rig-inspector"]')
      .boundingBox();
    expect(treeBox3 && inspBox3).toBeTruthy();
    expect(
      treeBox3!.x + treeBox3!.width <= inspBox3!.x + 1,
      "reset restores tree-left/inspector-right",
    ).toBe(true);
    expect(await sceneKey(page), "scene identity unchanged by reset").toBe(
      sceneKeyInStudio,
    );

    await page.locator('[data-testid="studio-back"]').click();
    await expect(page.locator('[data-testid="studio-window"]')).toHaveCount(0);
    expect(
      await page.evaluate(() =>
        localStorage.getItem("bevy-2d-editor:dock-panel-regions"),
      ),
      "Scene panel regions untouched by Rigging reset",
    ).toBe(dockLsBefore);
    expect(sceneKeyBefore).toContain("task759-scene");

    // No double dispatch (Scene): one palette Enter adds exactly
    // one entity.
    const countBefore = await entityCount(page);
    await page.keyboard.press("Control+k");
    await expect(page.locator('[data-testid="command-palette"]')).toBeVisible({
      timeout: 10_000,
    });
    await page
      .locator('[data-testid="command-palette-input"]')
      .fill("Add Entity");
    await page.keyboard.press("Enter");
    await expect(page.locator('[data-testid="command-palette"]')).toHaveCount(
      0,
      { timeout: 10_000 },
    );
    await expect
      .poll(() => entityCount(page), { timeout: 15_000 })
      .toBe(countBefore + 1);
    expect(pageErrors, "no page errors in the AC1 journey").toEqual([]);
  });

  test("AC1+AC2: palette, background chords and stale seam inside the studio never mutate the scene", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    await loadCustomScene(page);
    await selectHero(page);

    await page.keyboard.press("Control+Shift+G");
    await expect(page.locator('[data-testid="studio-window"]')).toHaveAttribute(
      "data-studio",
      "rig",
      { timeout: 30_000 },
    );
    await createBiped180(page);
    await page.locator('[data-testid="rig-bone-hand_left"]').click();
    const keyInStudio = await sceneKey(page);
    const revInStudio = await rigRevision(page);

    // Background chords (bare + advertised) must not dispatch.
    for (const chord of ["n", "Delete", "Control+z", "Control+n"]) {
      await page.keyboard.press(chord);
      expect(
        await sceneKey(page),
        `scene unchanged after background chord ${chord}`,
      ).toBe(keyInStudio);
    }

    // Stale-session seam: resolving edit.delete now (studio active)
    // must refuse instead of deleting the background selection.
    await page.evaluate(() => {
      (window as any).__executeCommand?.("edit.delete");
    });
    expect(await sceneKey(page), "scene unchanged after stale seam").toBe(
      keyInStudio,
    );

    // Ctrl+K above the studio: destinations explain requirements.
    await page.keyboard.press("Control+k");
    await expect(page.locator('[data-testid="command-palette"]')).toBeVisible({
      timeout: 10_000,
    });
    await expect(page.locator('[data-testid="studio-window"]')).toBeVisible();
    await page.locator('[data-testid="command-palette-input"]').fill("delete");
    const deleteRow = page.locator(
      '[data-testid="command-palette-item-edit.delete"]',
    );
    await expect(deleteRow).toBeVisible({ timeout: 10_000 });
    await expect(deleteRow).toHaveAttribute("aria-disabled", "true");
    await expect(deleteRow).toContainText("Unavailable");
    await expect(deleteRow).toContainText("Close Rigging");

    // Inert by click and by Enter: palette stays, scene untouched.
    // Playwright's own click refuses aria-disabled controls as
    // disabled (actionability), so dispatch the DOM click directly
    // to prove the row's activation path itself is inert.
    await deleteRow.evaluate((el) => (el as HTMLElement).click());
    await expect(page.locator('[data-testid="command-palette"]')).toBeVisible();
    await page.keyboard.press("Enter");
    await expect(page.locator('[data-testid="command-palette"]')).toBeVisible();
    expect(await sceneKey(page), "scene unchanged through palette").toBe(
      keyInStudio,
    );
    expect(await rigRevision(page), "rig unchanged through palette").toBe(
      revInStudio,
    );

    // Escape closes the palette and restores the studio invoker.
    await page.keyboard.press("Escape");
    await expect(page.locator('[data-testid="command-palette"]')).toHaveCount(
      0,
      { timeout: 10_000 },
    );
    await expect
      .poll(() => activeTestId(page), { timeout: 10_000 })
      .toBe("rig-bone-hand_left");

    // The background entity also survives the whole studio session.
    await page.locator('[data-testid="studio-back"]').click();
    await expect(page.locator('[data-testid="studio-window"]')).toHaveCount(0);
    await expect(
      page.locator('[data-testid="hierarchy-entity-rig-target"]'),
    ).toBeVisible();
    await expect(
      page.locator('[data-testid="hierarchy-entity-rig-target"]'),
    ).toHaveAttribute("aria-selected", "true");
    expect(await sceneKey(page)).toBe(keyInStudio);
    expect(pageErrors, "no page errors in the AC2 journey").toEqual([]);
  });

  test("AC3: keyboard/focus in both themes at 200%; Escape defers to the top dialog; single dispatch", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    await loadCustomScene(page);
    await openRiggingFromMenu(page);
    await createBiped180(page);

    // Keyboard reachability + visible focus (dark theme, default).
    await focusByTab(page, "rig-bone-hand_left");
    const outlineDark = await page
      .locator('[data-testid="rig-bone-hand_left"]')
      .evaluate((el) => {
        const cs = getComputedStyle(el);
        return { style: cs.outlineStyle, width: cs.outlineWidth };
      });
    expect(
      outlineDark.style !== "none" && outlineDark.width !== "0px",
      `visible focus outline in dark theme: ${JSON.stringify(outlineDark)}`,
    ).toBe(true);
    // Screen-reader tree access: labelled list of toggle buttons.
    await expect(page.locator('[data-testid="rig-bone-tree"]')).toHaveAttribute(
      "aria-label",
      "Rig bones",
    );
    await page.keyboard.press("Enter");
    await expect(
      page.locator('[data-testid="rig-bone-hand_left"]'),
    ).toHaveAttribute("aria-pressed", "true");

    // Escape respects the top dialog: first Escape opens the dirty
    // guard, second cancels only the dialog; draft + focus survive.
    await page.locator('[data-testid="rig-rotation-input"]').fill("0.75");
    await expect(
      page.locator('[data-testid="studio-draft-dirty"]'),
    ).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.locator('[data-testid="confirm-dialog"]')).toBeVisible({
      timeout: 10_000,
    });
    await expect(page.locator('[data-testid="studio-window"]')).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.locator('[data-testid="confirm-dialog"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="studio-window"]')).toBeVisible();
    await expect(
      page.locator('[data-testid="rig-rotation-input"]'),
    ).toHaveValue("0.75");
    const focusInside = await page.evaluate(() => {
      const studio = document.querySelector('[data-testid="studio-window"]');
      return !!studio && studio.contains(document.activeElement);
    });
    expect(focusInside, "focus restored inside studio after Escape").toBe(true);

    // Single dispatch: one Space press folds, the next unfolds.
    await page.locator('[data-testid="rig-layout-toggle-inspector"]').focus();
    await page.keyboard.press(" ");
    await expect(page.locator('[data-testid="rig-inspector"]')).toBeHidden();
    await page.keyboard.press(" ");
    await expect(page.locator('[data-testid="rig-inspector"]')).toBeVisible();

    // Light theme: same keyboard path, visible focus.
    await page.evaluate(() => {
      document.documentElement.setAttribute("data-theme", "light");
      localStorage.setItem("bevy-2d-editor:theme", "light");
    });
    await expect(
      page.locator('[data-testid="rig-bone-hand_left"]'),
    ).toBeVisible();
    await focusByTab(page, "rig-bone-hand_left");
    const outlineLight = await page
      .locator('[data-testid="rig-bone-hand_left"]')
      .evaluate((el) => {
        const cs = getComputedStyle(el);
        return { style: cs.outlineStyle, width: cs.outlineWidth };
      });
    expect(
      outlineLight.style !== "none" && outlineLight.width !== "0px",
      `visible focus outline in light theme: ${JSON.stringify(outlineLight)}`,
    ).toBe(true);

    // 200% zoom proxy: halved viewport keeps studio controls
    // reachable and operable.
    await page.setViewportSize({ width: 800, height: 450 });
    await expect(page.locator('[data-testid="studio-window"]')).toBeVisible();
    const bone = page.locator('[data-testid="rig-bone-hand_left"]');
    await bone.scrollIntoViewIfNeeded();
    await expect(bone).toBeVisible();
    await page.locator('[data-testid="rig-layout-toggle-tree"]').click();
    await expect(page.locator('[data-testid="rig-tree-pane"]')).toBeHidden();
    await page.locator('[data-testid="rig-layout-toggle-tree"]').click();
    await expect(page.locator('[data-testid="rig-tree-pane"]')).toBeVisible();

    // Leave discarding the draft (guard still owns the exit).
    await page.locator('[data-testid="studio-back"]').click();
    await expect(page.locator('[data-testid="confirm-dialog"]')).toBeVisible({
      timeout: 10_000,
    });
    await page.locator('[data-testid="confirm-dialog-confirm-btn"]').click();
    await expect(page.locator('[data-testid="studio-window"]')).toHaveCount(0);
    expect(pageErrors, "no page errors in the AC3 journey").toEqual([]);
  });
});
