/**
 * TASK-474 focal coverage — unified mixed-field projection.
 *
 * Scene: ms-a {translation:{10,0}, rotation:0, scale:1},
 *        ms-b {translation:{20,5}, rotation:0}          (no scale key)
 *        ms-c {Sprite2D}                                (no shared type)
 *
 * AC1: selecting A+B vs B+A yields the same header and the same field
 *      states; `scale` (absent on ms-b) renders unavailable + disabled,
 *      never as an editable null.
 * AC3: editing only translation.x dispatches ONE
 *      SetComponentFieldOnMultiple (field_path "translation.x",
 *      document-order entity_ids), preserves each entity's y, and a
 *      single Undo restores both original translations.
 */
import { waitForEditorReady } from "./helpers/waitForEditorReady";

import { expect, test, type Page } from "@playwright/test";

async function dismissWelcomeIfPresent(page: Page): Promise<void> {
  await page.waitForTimeout(500);
  const overlay = page.locator('[data-testid="welcome-overlay"]');
  if ((await overlay.count()) === 0) return;
  const skipBtn = overlay.locator('[data-testid="welcome-skip-btn"]');
  try {
    await skipBtn.click({ force: true, timeout: 5_000 });
    await expect(overlay).not.toBeVisible({ timeout: 5_000 });
  } catch {
    /* swallow */
  }
}

async function loadScene(page: Page): Promise<void> {
  await page.evaluate(() =>
    (window as any).__editorTest__.load_scene_json(
      JSON.stringify({
        version: "0.1",
        scene_id: "task474-multiselect",
        name: "TASK-474 Multi-Select",
        entities: [
          {
            id: "ms-a",
            name: "Alpha",
            parent: null,
            components: [
              {
                type_id: "Transform2D",
                values: {
                  translation: { x: 10, y: 0 },
                  rotation: 0,
                  scale: 1,
                },
              },
            ],
          },
          {
            id: "ms-b",
            name: "Bravo",
            parent: null,
            components: [
              {
                type_id: "Transform2D",
                values: { translation: { x: 20, y: 5 }, rotation: 0 },
              },
            ],
          },
          {
            id: "ms-c",
            name: "Charlie",
            parent: null,
            components: [{ type_id: "Sprite2D", values: { image: "a.png" } }],
          },
        ],
      }),
    ),
  );
  await dismissWelcomeIfPresent(page);
  for (const id of ["ms-a", "ms-b", "ms-c"]) {
    await expect(
      page.locator(`[data-testid="hierarchy-entity-${id}"]`),
    ).toBeVisible({ timeout: 10_000 });
  }
}

async function selectAB(page: Page, first: "ms-a" | "ms-b"): Promise<void> {
  const second = first === "ms-a" ? "ms-b" : "ms-a";
  await page.locator(`[data-testid="hierarchy-entity-${first}"]`).click();
  await page
    .locator(`[data-testid="hierarchy-entity-${second}"]`)
    .click({ modifiers: ["ControlOrMeta"] });
  await expect(page.locator('[data-testid="inspector-multi"]')).toBeVisible();
}

async function fieldStates(page: Page): Promise<Record<string, string>> {
  return page.evaluate(() => {
    const out: Record<string, string> = {};
    for (const row of document.querySelectorAll(
      '[data-testid="inspector-multi"] .field-row.multi[data-testid^="field-row-"]',
    )) {
      const name = (row.getAttribute("data-testid") ?? "").replace(
        "field-row-",
        "",
      );
      out[name] = row.getAttribute("data-field-state") ?? "";
    }
    return out;
  });
}

function translationOf(page: Page, entityId: string) {
  return page.evaluate((id) => {
    const raw = (window as any).__editorTest__.get_scene_snapshot?.();
    const doc = typeof raw === "string" ? JSON.parse(raw) : raw;
    const ent = (doc?.entities ?? []).find((e: any) => e.id === id);
    const comp = (ent?.components ?? []).find(
      (c: any) => c.type_id === "Transform2D",
    );
    return comp?.values?.translation ?? null;
  }, entityId);
}

test.describe("TASK-474 unified multi-select projection", () => {
  test.beforeEach(async ({ page }) => {
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page);
    await loadScene(page);
  });

  test("AB and BA produce the same header and field states; absent scale is unavailable, not null", async ({
    page,
  }) => {
    await selectAB(page, "ms-a");
    const headerAB = await page.locator(".inspector-multi-title").textContent();
    const statesAB = await fieldStates(page);

    // Reset to a single selection, then select in the opposite order.
    await page.locator('[data-testid="hierarchy-entity-ms-b"]').click();
    await page
      .locator('[data-testid="hierarchy-entity-ms-a"]')
      .click({ modifiers: ["ControlOrMeta"] });
    await expect(page.locator('[data-testid="inspector-multi"]')).toBeVisible();
    const headerBA = await page.locator(".inspector-multi-title").textContent();
    const statesBA = await fieldStates(page);

    expect(headerBA).toBe(headerAB);
    expect(statesBA).toEqual(statesAB);
    expect(headerAB).toContain("2 entities · 2 share Transform2D");
    expect(headerAB).toContain("1 unavailable field");
    expect(statesAB["scale"]).toBe("unavailable");
    expect(statesAB["translation"]).toBe("mixed");
    expect(statesAB["rotation"]).toBe("homogeneous");

    const pill = page.locator('[data-testid="unavailable-pill-scale"]');
    await expect(pill).toBeVisible();
    await expect(pill).toBeDisabled();
  });

  test("editing one axis dispatches once, preserves the other axis, and one Undo restores both", async ({
    page,
  }) => {
    await selectAB(page, "ms-a");

    const dispatched: string[] = [];
    await page.exposeFunction("__capture474", (payload: string) => {
      dispatched.push(payload);
    });
    await page.evaluate(() => {
      const original = (window as any).__editorTest__.dispatch_command;
      (window as any).__editorTest__.dispatch_command = (payload: string) => {
        // eslint-disable-next-line @typescript-eslint/no-floating-promises
        (window as any).__capture474(payload);
        return original.call(window, payload);
      };
    });

    const axisRow = page.locator(
      '[data-testid="inspector-multi"] [data-testid="field-row-translation"]',
    );
    await expect(axisRow).toHaveAttribute("data-field-state", "mixed");
    const input = page.locator(
      '[data-testid="inspector-multi"] [data-testid="multi-field-translation-x"]',
    );
    await expect(input).toBeVisible();
    await input.fill("99");
    await input.blur();

    await expect
      .poll(() => translationOf(page, "ms-a"), { timeout: 10_000 })
      .toEqual({ x: 99, y: 0 });
    await expect(translationOf(page, "ms-b")).resolves.toEqual({ x: 99, y: 5 });

    const matches = dispatched.filter((raw) => {
      try {
        return JSON.parse(raw)?.command?.type === "SetComponentFieldOnMultiple";
      } catch {
        return false;
      }
    });
    expect(matches.length).toBe(1);
    const cmd = JSON.parse(matches[0]).command;
    expect(cmd.field_path).toBe("translation.x");
    expect(cmd.type_id).toBe("Transform2D");
    expect(cmd.entity_ids).toEqual(["ms-a", "ms-b"]);

    // One Undo restores each entity's original translation.
    await page.evaluate(() => (window as any).__editorTest__.undo());
    await expect
      .poll(() => translationOf(page, "ms-a"), { timeout: 10_000 })
      .toEqual({ x: 10, y: 0 });
    await expect(translationOf(page, "ms-b")).resolves.toEqual({ x: 20, y: 5 });
  });
});
