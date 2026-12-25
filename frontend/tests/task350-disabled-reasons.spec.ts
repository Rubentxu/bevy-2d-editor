/**
 * TASK-350 — every control disabled by document/session state names
 * its cause (title + visible reason), instead of sitting silently
 * grey. Focal cases from the UX audit:
 *
 *   - Tools > Logic Editor / Code Editor outside Scene mode
 *     (menus.ts `disabled: !sceneMode` with only the label as title).
 *   - Edit > Undo/Redo/Delete with nothing to undo/redo and no
 *     entity selected.
 *   - Rig Studio Apply rotation/translation/weight with no bone
 *     selected (and Apply weight with no skinned mesh on the rig).
 *
 * Mechanism per surface: menu items reuse the TASK-347 MenuItem
 * wiring (title sentence + trailing disabledReason referenced via
 * aria-describedby); panel buttons carry a title that states the
 * missing precondition and how to satisfy it (TASK-351 pattern).
 *
 * Literal title/aria values are logged as TASK350-PROBE lines.
 *
 * @domain — needs WASM engine + OPFS (same profile as TASK-347).
 * Run: `npx playwright test --config=playwright.task350.config.ts`
 */
import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;

const CUSTOM_SCENE = {
  version: "0.1",
  scene_id: "task350-rig-scene",
  name: "Task350 Rig Scene",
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

async function gotoEditor(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.evaluate(() => {
    document.querySelector('[data-testid="welcome-overlay"]')?.remove();
  });
}

async function probe(
  page: Page,
  testId: string,
  inMenu = false,
): Promise<{ disabled: boolean; title: string | null; describedBy: string | null; text: string }> {
  // Menu items share testids with toolbar copies (undo-btn/redo-btn),
  // so menu probes must stay inside the open dropdown.
  return page.evaluate(
    ([id, menu]) => {
      const root = menu
        ? document.querySelector('[data-testid="menu-dropdown"]')
        : document;
      const el = root?.querySelector(`[data-testid="${id}"]`);
      return {
        disabled: (el as HTMLButtonElement | null)?.disabled ?? false,
        title: el?.getAttribute("title") ?? null,
        describedBy: el?.getAttribute("aria-describedby") ?? null,
        text: (el?.textContent ?? "").trim(),
      };
    },
    [testId, inMenu] as const,
  );
}

function logProbe(label: string, value: unknown): void {
  console.log(`TASK350-PROBE ${label} ${JSON.stringify(value)}`);
}

test.describe("Disabled controls name their cause (TASK-350)", { tag: ["@domain"] }, () => {
  test("Logic/Code outside Scene and Edit items name their cause", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    await gotoEditor(page);

    // Edit menu in a fresh document: nothing to undo/redo, no entity
    // selected — each disabled item states why.
    const editMenu = await openMenu(page, "edit");
    const undo = editMenu.locator('[data-testid="undo-btn"]');
    const redo = editMenu.locator('[data-testid="redo-btn"]');
    const del = editMenu.locator('[data-testid="menu-item-delete-entity"]');
    await expect(undo).toBeDisabled();
    await expect(redo).toBeDisabled();
    await expect(del).toBeDisabled();
    await expect(undo).toHaveAttribute("title", /nothing to undo yet/);
    await expect(undo).toContainText("Nothing to undo");
    await expect(redo).toHaveAttribute("title", /nothing to redo yet/);
    await expect(redo).toContainText("Nothing to redo");
    await expect(del).toHaveAttribute("title", /select an entity first/);
    await expect(del).toContainText("No entity selected");
    logProbe("edit.undo", await probe(page, "undo-btn", true));
    logProbe("edit.redo", await probe(page, "redo-btn", true));
    logProbe("edit.delete", await probe(page, "menu-item-delete-entity", true));
    await page.keyboard.press("Escape");

    // Switch to Logic mode, then reopen Tools: Logic/Code are
    // scene-only, so both items are disabled naming Scene mode.
    const toolsMenu = await openMenu(page, "tools");
    await toolsMenu.locator('[data-testid="menu-item-logic-editor"]').click();
    await expect(
      page.getByTestId("mode-context-bar-mode"),
    ).toHaveText(/^Logic$/i, { timeout: 30_000 });

    const toolsMenu2 = await openMenu(page, "tools");
    for (const [testId, label] of [
      ["menu-item-logic-editor", "Logic Editor"],
      ["menu-item-code-editor", "Code Editor"],
    ] as const) {
      const item = toolsMenu2.locator(`[data-testid="${testId}"]`);
      await expect(item, `${label} disabled outside Scene`).toBeDisabled();
      await expect(item).toContainText("Scene mode only");
      await expect(item).toHaveAttribute(
        "title",
        new RegExp(
          `${label} — only available in Scene mode\\. Switch to Scene to open it\\.`,
        ),
      );
      await expect(item).toHaveAttribute(
        "aria-describedby",
        `${testId}-reason`,
      );
      await expect(page.locator(`#${testId}-reason`)).toBeVisible();
      logProbe(testId, await probe(page, testId, true));
    }
    await page.keyboard.press("Escape");
  });

  test("Rig Apply controls name their cause with no bone selected", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    await gotoEditor(page);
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

    // Create a biped rig. Creation auto-selects the root bone
    // (pelvis), so the no-bone disabled state is reached by
    // reopening the panel on the persisted rig below.
    await page
      .locator('[data-testid="rig-template-kind"]')
      .selectOption("biped");
    await page.locator('[data-testid="rig-template-size"]').fill("180");
    await page.locator('[data-testid="rig-create-template"]').click();
    await expect(
      page.locator('[data-testid="rig-bone-forearm_left"]'),
    ).toBeVisible({ timeout: 30_000 });
    const rotationAfterCreate = page.locator(
      '[data-testid="rig-rotation-apply"]',
    );
    await expect(rotationAfterCreate).toBeEnabled();
    await expect(rotationAfterCreate).toHaveAttribute(
      "title",
      "Apply rotation to pelvis",
    );
    logProbe(
      "rig-rotation-apply.after-create",
      await probe(page, "rig-rotation-apply"),
    );

    // Reopen the studio on the persisted rig: selectedBone resets
    // to null, so every Apply control is disabled — now naming why.
    await page.locator('[data-testid="rig-studio-close"]').click();
    await expect(panel).toHaveCount(0);
    const toolsMenu2 = await openMenu(page, "tools");
    await toolsMenu2.locator('[data-testid="menu-item-rig-studio"]').click();
    await expect(panel).toBeVisible({ timeout: 30_000 });
    await expect(
      page.locator('[data-testid="rig-bone-forearm_left"]'),
    ).toBeVisible({ timeout: 30_000 });

    for (const testId of [
      "rig-rotation-apply",
      "rig-translation-apply",
      "rig-weight-apply",
    ]) {
      const btn = page.locator(`[data-testid="${testId}"]`);
      await expect(btn, `${testId} disabled without bone`).toBeDisabled();
      await expect(btn).toHaveAttribute(
        "title",
        "Select a bone in the tree or viewport first",
      );
      logProbe(testId, await probe(page, testId));
    }

    // Selecting a bone unlocks rotation/translation and their titles
    // name the target; Apply weight then depends on the document:
    // disabled naming the missing skinned mesh, or enabled.
    await page.locator('[data-testid="rig-bone-forearm_left"]').click();
    const rotation = page.locator('[data-testid="rig-rotation-apply"]');
    await expect(rotation).toBeEnabled();
    await expect(rotation).toHaveAttribute(
      "title",
      "Apply rotation to forearm_left",
    );
    const translation = page.locator('[data-testid="rig-translation-apply"]');
    await expect(translation).toBeEnabled();
    await expect(translation).toHaveAttribute(
      "title",
      "Apply translation to forearm_left",
    );

    const hasSkinnedMesh = await page.evaluate(() => {
      const w = window as any;
      const raw = (w as any).__editorTest__.get_rig_studio();
      const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
      return parsed?.state?.skinned_mesh != null;
    });
    const weight = page.locator('[data-testid="rig-weight-apply"]');
    if (hasSkinnedMesh) {
      await expect(weight).toBeEnabled();
    } else {
      await expect(weight).toBeDisabled();
      await expect(weight).toHaveAttribute(
        "title",
        /no skinned mesh — skin a mesh to this rig first/,
      );
    }
    logProbe("rig-weight-apply.after-bone", {
      ...(await probe(page, "rig-weight-apply")),
      hasSkinnedMesh,
    });
    logProbe("rig-rotation-apply.after-bone", await probe(page, "rig-rotation-apply"));
  });
});
