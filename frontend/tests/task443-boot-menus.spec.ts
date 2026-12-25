/**
 * TASK-443 — deterministic boot signalling + menu arbitration.
 *
 * Contract under test:
 *  1. During boot (engine not ready) engine-bound shell actions are
 *     signalled (aria-disabled + visible boot status); activating one
 *     reports the attempt (toast) and never calls the handler, opens
 *     a menu, or drops the click silently.
 *  2. Menu opening is timer-free: hover only switches an already-open
 *     bar (immediately, no focus steal); click/keyboard open and move
 *     focus; Escape closes and refocuses the trigger; ArrowLeft/Right
 *     switch menus; ArrowDown/ArrowUp on a closed trigger open it.
 *  3. Boot phases are measured (engine-bridge `bootPhaseMs`): the
 *     synchronous instantiate/`start_engine` cost is reported, never
 *     hidden behind an async-boot promise.
 *
 * The boot window is widened deterministically by delaying the WASM
 * response (route intercept), the same delay method as the
 * characterization probe.
 *
 * @domain — needs the real WASM engine.
 */
import { test, expect, type Page } from "@playwright/test";

const READY_TIMEOUT = 120_000;

async function waitReady(page: Page): Promise<void> {
  await page.waitForFunction(
    () => (window as any).__bevyEngineStarted === true,
    undefined,
    { timeout: READY_TIMEOUT },
  );
}

const trigger = (page: Page, label: string) =>
  page.locator(`[data-testid="menu-${label}"] .menu-trigger`);
const dropdown = (page: Page, label?: string) =>
  label
    ? page.locator(`[data-testid="menu-dropdown"][aria-label="${label} menu"]`)
    : page.locator('[data-testid="menu-dropdown"]');

test.describe("TASK-443 boot signalling", { tag: ["@domain"] }, () => {
  test("pre-ready actions are signalled, attempts reported, nothing executed", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    // Widen the boot window deterministically: hold the WASM payload
    // behind a gate the test releases explicitly — a timed delay
    // races slow-runner click dispatch, a gate cannot expire.
    let releaseWasm: () => void = () => {};
    const wasmGate = new Promise<void>((resolve) => {
      releaseWasm = resolve;
    });
    await page.route("**/editor_application_bg.wasm", async (route) => {
      await wasmGate;
      await route.continue();
    });

    await page.goto("/?skip-welcome=1", { waitUntil: "commit" });
    await expect(page.getByTestId("menubar")).toBeVisible({
      timeout: 30_000,
    });
    // Still booting at this point (WASM held): readiness is separated
    // from the already-rendered, interactive-looking shell.
    await expect(page.getByTestId("engine-boot-status")).toBeVisible();

    // Attempt 1 (toolbar Undo) goes first, while the held window is
    // widest: reported, not executed, not silent. force:true because
    // Playwright's actionability treats aria-disabled as not-enabled
    // and would wait out the whole boot before dispatching; force
    // still sends real mouse events at the element's point, which is
    // exactly what a user's click does (aria-disabled buttons remain
    // clickable and our handler reports the attempt).
    await page.getByTestId("undo-btn").click({ force: true });
    await expect(page.getByTestId("toast-warning")).toBeVisible({
      timeout: 5_000,
    });
    await expect(page.getByTestId("toast-warning")).toContainText(
      /still starting/,
    );
    await expect(pageErrors).toEqual([]);

    await expect(page.getByTestId("engine-boot-status")).toContainText(
      /Engine starting/,
    );
    await expect(page.getByTestId("menubar")).toHaveAttribute(
      "data-engine-ready",
      "false",
    );
    for (const id of ["undo-btn", "save-btn"]) {
      await expect(page.getByTestId(id)).toHaveAttribute(
        "aria-disabled",
        "true",
      );
    }
    await expect(trigger(page, "file")).toHaveAttribute(
      "aria-disabled",
      "true",
    );
    await expect(page.getByTestId("play-btn")).toHaveAttribute(
      "aria-disabled",
      "true",
    );

    // Attempt 2 (File trigger): menu must NOT open during boot.
    await trigger(page, "file").click({ force: true });
    await expect(dropdown(page)).toHaveCount(0);
    await expect(trigger(page, "file")).toHaveAttribute(
      "aria-expanded",
      "false",
    );

    // Attempt 3 (keyboard on the trigger): same reported outcome.
    await page.waitForTimeout(1_600); // clear the toast throttle
    await trigger(page, "file").focus();
    await page.keyboard.press("Enter");
    await expect(dropdown(page)).toHaveCount(0);
    await expect(page.getByTestId("toast-warning").first()).toContainText(
      /still starting|unavailable/,
    );
    await expect(pageErrors).toEqual([]);

    // Engine becomes ready: signalling clears and actions work.
    releaseWasm();
    await waitReady(page);
    await expect(page.getByTestId("engine-boot-status")).toHaveCount(0);
    await expect(page.getByTestId("menubar")).toHaveAttribute(
      "data-engine-ready",
      "true",
    );
    await expect(page.getByTestId("undo-btn")).not.toHaveAttribute(
      "aria-disabled",
      "true",
    );
    await trigger(page, "file").click();
    await expect(dropdown(page, "File")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(dropdown(page)).toHaveCount(0);
    await expect(pageErrors).toEqual([]);
  });

  test("boot phases are measured and reported", async ({ page }) => {
    test.setTimeout(300_000);
    await page.goto("/?skip-welcome=1");
    await waitReady(page);
    const phases = await page.evaluate(
      () => (window as any).__editorTest__?.bootPhaseMs?.() ?? null,
    );
    // eslint-disable-next-line no-console
    console.log(`BOOTPHASES ${JSON.stringify(phases)}`);
    expect(phases).not.toBeNull();
    for (const key of [
      "wasmLoadInstantiate",
      "initProjectStore",
      "startEngineSync",
      "restoreProject",
      "total",
    ]) {
      expect(typeof phases[key]).toBe("number");
      expect(phases[key]).toBeGreaterThanOrEqual(0);
    }
    expect(phases.total).toBeGreaterThanOrEqual(phases.startEngineSync);
  });
});

test.describe("TASK-443 menu arbitration", { tag: ["@domain"] }, () => {
  test.beforeEach(async ({ page }) => {
    await page.goto("/?skip-welcome=1");
    await waitReady(page);
  });

  test("hover from closed bar opens nothing and steals no focus", async ({
    page,
  }) => {
    await page.hover('[data-testid="menu-help"] .menu-trigger');
    await page.waitForTimeout(700);
    await expect(dropdown(page)).toHaveCount(0);
    const activeTag = await page.evaluate(
      () => document.activeElement?.tagName ?? null,
    );
    expect(activeTag).toBe("BODY");
  });

  test("click opens and focuses first item; hover switches immediately without focus loss", async ({
    page,
  }) => {
    await trigger(page, "file").click();
    await expect(dropdown(page, "File")).toBeVisible();
    await expect(
      dropdown(page).getByRole("menuitem", { name: /New Scene/ }),
    ).toBeFocused();

    // Hover switch: immediate (no 200 ms timer), focus lands on the
    // hovered trigger rather than being lost to <body>.
    await page.hover('[data-testid="menu-edit"] .menu-trigger');
    await expect(dropdown(page, "Edit")).toBeVisible({ timeout: 2_000 });
    await expect(trigger(page, "edit")).toBeFocused();

    // Escape closes and returns focus to the trigger.
    await page.keyboard.press("Escape");
    await expect(dropdown(page)).toHaveCount(0);
    await expect(trigger(page, "edit")).toBeFocused();
  });

  test("keyboard: ArrowDown opens closed menu, arrows/Home/End navigate, Left/Right switch menus", async ({
    page,
  }) => {
    await trigger(page, "file").focus();
    await page.keyboard.press("ArrowDown");
    await expect(dropdown(page, "File")).toBeVisible();
    await expect(
      dropdown(page).getByRole("menuitem", { name: /New Scene/ }),
    ).toBeFocused();

    await page.keyboard.press("End");
    await expect(
      dropdown(page).getByRole("menuitem", { name: /Export Rust/ }),
    ).toBeFocused();
    await page.keyboard.press("Home");
    await expect(
      dropdown(page).getByRole("menuitem", { name: /New Scene/ }),
    ).toBeFocused();

    // ArrowRight switches menus and focuses the destination's first
    // enabled item. Edit has none enabled on a fresh scene (Undo/Redo/
    // Delete all honestly disabled), so step through to View, whose
    // first item (Toggle Assets) is enabled.
    await page.keyboard.press("ArrowRight");
    await expect(dropdown(page, "Edit")).toBeVisible();
    // No enabled item to take focus: it lands on Edit's trigger, from
    // where the next ArrowRight continues the switch.
    await expect(trigger(page, "edit")).toBeFocused();
    await page.keyboard.press("ArrowRight");
    await expect(dropdown(page, "View")).toBeVisible();
    await expect(
      dropdown(page).getByRole("menuitem", { name: /Toggle Assets/ }),
    ).toBeFocused();

    // ArrowLeft twice switches back through Edit to File.
    await page.keyboard.press("ArrowLeft");
    await expect(dropdown(page, "Edit")).toBeVisible();
    await expect(trigger(page, "edit")).toBeFocused();
    await page.keyboard.press("ArrowLeft");
    await expect(dropdown(page, "File")).toBeVisible();
    await expect(
      dropdown(page).getByRole("menuitem", { name: /New Scene/ }),
    ).toBeFocused();

    await page.keyboard.press("Escape");
    await expect(dropdown(page)).toHaveCount(0);
    await expect(trigger(page, "file")).toBeFocused();
  });

  test("click-close is final: no timer reopens the menu", async ({ page }) => {
    await trigger(page, "file").click();
    await expect(dropdown(page, "File")).toBeVisible();
    await trigger(page, "file").click();
    await expect(dropdown(page)).toHaveCount(0);
    // Wander off and back over the trigger; wait past any legacy
    // hover delay. With no competing timer the menu stays closed.
    await page.mouse.move(10, 10);
    await page.mouse.move(60, 12);
    await page.waitForTimeout(700);
    await expect(dropdown(page)).toHaveCount(0);
  });

  test("item activation closes the menu", async ({ page }) => {
    await trigger(page, "file").click();
    await expect(dropdown(page, "File")).toBeVisible();
    await dropdown(page)
      .getByRole("menuitem", { name: /New Scene/ })
      .click();
    await expect(dropdown(page)).toHaveCount(0);
  });
});
