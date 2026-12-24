import { test, expect } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-365 — cheat sheet generated from the real shortcut catalogs
 * (menus + command palette) and platform-correct modifier labels.
 *
 * Audit friction (44-help-cheat-sheet.png): the cheat sheet omitted
 * Ctrl+S, Ctrl+P and F6–F10 that the menus teach, and the menubar
 * palette button announced "Cmd+K" on Linux although the handler
 * opens the palette with Ctrl+K (the handler accepts Ctrl or Cmd on
 * every platform; only the visible label is platform-specific).
 *
 * No keyboard zoom shortcut exists (wheel/buttons/segment only,
 * TASK-364 note) — the sheet must not invent one.
 */

const MOD = process.platform === "darwin" ? "Cmd" : "Ctrl";
const OTHER_MOD = MOD === "Ctrl" ? "Cmd" : "Ctrl";

async function openCheatSheet(page: import("@playwright/test").Page) {
  await page.goto("/?skip-welcome=1");
  await waitForEditorReady(page);
  await page.click('[data-testid="menu-help"] .menu-trigger');
  await page.getByRole("menuitem", { name: /Cheat Sheet/ }).click();
  await expect(page.locator('[data-testid="cheat-sheet"]')).toBeVisible({
    timeout: 5_000,
  });
}

/** Joined kbd text per cheat-sheet row, e.g. "Ctrl+Shift+S". */
async function cheatRowKeys(page: import("@playwright/test").Page) {
  return page.evaluate(() => {
    const rows = Array.from(
      document.querySelectorAll('[data-testid^="cheat-sheet-row-"]'),
    );
    return rows.map((row) => {
      const label =
        row.querySelector(".cheat-sheet-row-label")?.textContent ?? "";
      const keys = Array.from(row.querySelectorAll("kbd"))
        .map((k) => k.textContent ?? "")
        .join("+");
      return { label: label.trim(), keys };
    });
  });
}

test.describe("TASK-365 cheat sheet catalog + platform modifier", () => {
  test("menubar palette button announces the platform modifier, not the other one", async ({
    page,
  }) => {
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page);

    const button = page.locator(".menubar-search-button");
    await expect(button).toContainText(`${MOD}+K`);
    await expect(button).not.toContainText(`${OTHER_MOD}+K`);
    await expect(button).toHaveAttribute(
      "title",
      new RegExp(`Search commands \\(${MOD}\\+K\\)`),
    );
  });

  test("Help > Cheat Sheet lists the catalog shortcuts: Ctrl+S, Ctrl+P, F6-F10, Escape", async ({
    page,
  }) => {
    await openCheatSheet(page);

    const rows = await cheatRowKeys(page);
    const keysList = rows.map((r) => r.keys);
    // Literal expectations from the menu/palette catalogs.
    for (const expected of [
      `${MOD}+K`,
      `${MOD}+S`,
      `${MOD}+Shift+S`,
      `${MOD}+P`,
      "F6",
      "F7",
      "F8",
      "Shift+F8",
      "F9",
      "F10",
      "Escape",
      "?",
    ]) {
      expect(keysList, `cheat sheet rows: ${JSON.stringify(rows)}`).toContain(
        expected,
      );
    }

    // No invented keyboard zoom: no Ctrl/Cmd+Plus / Ctrl+= / Ctrl+0 row.
    expect(
      keysList.filter((k) =>
        new RegExp(`^${MOD}\\+(\\+|=|0|-)`) .test(k),
      ),
    ).toEqual([]);
    // The truthful mouse zoom row stays (wheel zooms around cursor).
    expect(rows.some((r) => r.keys === "Wheel" && /zoom/i.test(r.label))).toBe(
      true,
    );

    // Escape closes the sheet (the row above is not decorative).
    await page.keyboard.press("Escape");
    await expect(page.locator('[data-testid="cheat-sheet"]')).toHaveCount(0, {
      timeout: 2_000,
    });
  });

  test("palette opens with Ctrl+K and with Meta(+K) regardless of the visible label", async ({
    page,
  }) => {
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page);
    await page.evaluate(() => {
      const active = document.activeElement as HTMLElement | null;
      if (active && typeof active.blur === "function") active.blur();
    });

    await page.keyboard.press("Control+k");
    await expect(page.locator('[data-testid="command-palette"]')).toBeVisible({
      timeout: 5_000,
    });
    await page.keyboard.press("Escape");
    await expect(
      page.locator('[data-testid="command-palette"]'),
    ).toHaveCount(0, { timeout: 2_000 });

    // Cmd+K on macOS is Meta+K; the handler accepts metaKey on every
    // platform (useKeyboardShortcuts modKey), so the real shortcut
    // works even where the label says Ctrl+K.
    await page.keyboard.press("Meta+k");
    await expect(page.locator('[data-testid="command-palette"]')).toBeVisible({
      timeout: 5_000,
    });
    await page.keyboard.press("Escape");
    await expect(
      page.locator('[data-testid="command-palette"]'),
    ).toHaveCount(0, { timeout: 2_000 });
  });

  test("Ctrl+P starts play and F10 opens the World Workspace (the keys are wired, not just listed)", async ({
    page,
  }) => {
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page);
    await page.evaluate(() => {
      const active = document.activeElement as HTMLElement | null;
      if (active && typeof active.blur === "function") active.blur();
    });

    // Ctrl+P: Run menu advertises it; the key must actually play.
    await page.keyboard.press("Control+p");
    await expect(page.locator('[data-testid="stop-btn"]')).toBeVisible({
      timeout: 15_000,
    });
    // Stop via the button (the shortcut hook is disabled in play
    // mode by design — see useAppShortcuts).
    await page.locator('[data-testid="stop-btn"]').click();
    await expect(page.locator('[data-testid="play-btn"]')).toBeVisible({
      timeout: 15_000,
    });

    // F10: View menu advertises World Workspace; the empty-state
    // create controls prove the mode switch happened.
    await page.keyboard.press("F10");
    await expect(
      page.locator('[data-testid="world-create-btn"]'),
    ).toBeVisible({ timeout: 15_000 });
  });
});
