/**
 * TASK-544 — accessible names on icon-only buttons + Escape closes
 * the tour and the welcome overlay (audit /tmp/ux-audit-1, shots
 * 69-tour-after-escape and 53-tab-focus; k6.txt tab sequence).
 *
 * Audit: every visible button in the traversed surfaces (default
 * editor, welcome overlay, guided tour) must carry an accessible
 * name that is not a bare glyph — text-only names made of symbols
 * ("↻", "↗", "×", "+", "✕") rely on the glyph/title and are what
 * this task removes. Buttons inside inert/aria-hidden legacy
 * containers are skipped (not reachable).
 *
 * Escape: the tour (TutorialStepper) and the welcome overlay close
 * through the shared useDialogKeyboard contract, returning focus
 * to a connected element outside the closed overlay.
 *
 * Tagged @accessibility so it runs in the accessibility cohort.
 */

import { test, expect, Page } from "@playwright/test";

const TIMEOUT = 30_000;

/** Visible buttons whose accessible name is empty or glyph-only. */
async function iconOnlyUnnamed(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const glyphOnly = /^[^\p{L}\p{N}]+$/u;
    const out: string[] = [];
    for (const btn of Array.from(document.querySelectorAll("button"))) {
      const el = btn as HTMLButtonElement;
      if (el.disabled) continue;
      const rect = el.getBoundingClientRect();
      if (rect.width === 0 || rect.height === 0) continue;
      const style = getComputedStyle(el);
      if (style.display === "none" || style.visibility === "hidden") continue;
      if (el.closest('[aria-hidden="true"]')) continue;
      if ((el as unknown as { inert?: boolean }).inert) continue;
      let ancestor: HTMLElement | null = el;
      let inertAncestor = false;
      while (ancestor) {
        if ((ancestor as unknown as { inert?: boolean }).inert) {
          inertAncestor = true;
          break;
        }
        ancestor = ancestor.parentElement;
      }
      if (inertAncestor) continue;
      const name = (
        el.getAttribute("aria-label") ??
        el.getAttribute("aria-labelledby") ??
        el.textContent ??
        ""
      )
        .trim()
        .replace(/\s+/g, " ");
      if (!name || glyphOnly.test(name)) {
        out.push(
          `${el.getAttribute("data-testid") ?? el.className ?? "?"} :: ${JSON.stringify(name)}`,
        );
      }
    }
    return out;
  });
}

async function activeElementDescription(page: Page): Promise<string> {
  return page.evaluate(() => {
    const el = document.activeElement as HTMLElement | null;
    if (!el) return "null";
    const testId = el.getAttribute("data-testid");
    return `${el.tagName.toLowerCase()}${testId ? `#${testId}` : ""}`;
  });
}

async function openWelcome(page: Page): Promise<void> {
  await page.context().clearCookies();
  await page.goto("/");
  await page
    .locator('[data-testid="welcome-overlay"]')
    .first()
    .waitFor({ state: "visible", timeout: TIMEOUT });
}

test.describe("TASK-544 icon-only accessible names + Escape overlays", {
  tag: ["@accessibility"],
}, () => {
  test("default editor surface: no visible icon-only button without an accessible name", async ({
    page,
  }) => {
    await page.goto("/?skip-welcome=1");
    // Create an entity (creation template: Transform2D + Sprite2D,
    // TASK-358) so the Inspector renders its component cards — the
    // Jump-to-Source / Remove glyph buttons under audit live there.
    await page.locator('[data-testid="add-entity-btn"]').first().click();
    await expect(
      page.locator('[data-testid="component-editor.Transform2D"]'),
    ).toBeVisible({ timeout: TIMEOUT });

    const unnamed = await iconOnlyUnnamed(page);
    console.log("TASK544 default-surface unnamed:", JSON.stringify(unnamed));
    expect(unnamed).toEqual([]);

    // Instance-distinguishing names on the repeated ComponentCard buttons.
    const removeLabels = await page
      .locator('[data-testid^="remove-"]')
      .evaluateAll((els) =>
        els.map((el) => el.getAttribute("aria-label")),
      );
    console.log("TASK544 remove labels:", JSON.stringify(removeLabels));
    for (const label of removeLabels) {
      expect(label).toMatch(/^Remove .+ component$/);
    }
    expect(new Set(removeLabels).size).toBe(removeLabels.length);

    await expect(
      page.locator('[data-testid="scene-tab-new-btn"]'),
    ).toHaveAttribute("aria-label", "Create new scene");
  });

  test("welcome overlay: Escape closes it and focus lands outside the overlay", async ({
    page,
  }) => {
    await openWelcome(page);

    const unnamed = await iconOnlyUnnamed(page);
    console.log("TASK544 welcome unnamed:", JSON.stringify(unnamed));
    expect(unnamed).toEqual([]);

    await page.keyboard.press("Escape");
    await expect(
      page.locator('[data-testid="welcome-overlay"]'),
    ).toBeHidden({ timeout: TIMEOUT });

    const active = await activeElementDescription(page);
    console.log("TASK544 welcome-after-escape activeElement:", active);
    // Focus must not be stranded on the unmounted close button.
    expect(active).not.toContain("welcome-close-btn");
    expect(active).not.toContain("welcome-skip-btn");
    expect(active).not.toContain("welcome-tour-btn");
  });

  test("tour: Escape closes the stepper and focus returns outside the tour", async ({
    page,
  }) => {
    await openWelcome(page);
    await page.locator('[data-testid="welcome-tour-btn"]').click();
    await page
      .locator('[data-testid="tour-stepper"]')
      .first()
      .waitFor({ state: "visible", timeout: TIMEOUT });

    const unnamed = await iconOnlyUnnamed(page);
    console.log("TASK544 tour unnamed:", JSON.stringify(unnamed));
    expect(unnamed).toEqual([]);

    const before = await activeElementDescription(page);
    console.log("TASK544 tour-before-escape activeElement:", before);

    await page.keyboard.press("Escape");
    await expect(
      page.locator('[data-testid="tour-stepper"]'),
    ).toBeHidden({ timeout: TIMEOUT });

    const after = await activeElementDescription(page);
    console.log("TASK544 tour-after-escape activeElement:", after);
    // The tour unmounted: focus cannot remain inside it. It must sit
    // on a sensible connected element (the opener restored by
    // useDialogKeyboard, or the step target the tour itself focused).
    expect(after).not.toContain("tour-");
    expect(after).not.toBe("null");
  });
});
