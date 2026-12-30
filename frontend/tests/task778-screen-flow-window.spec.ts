/**
 * TASK-778 — probar y editar el flujo de menú y pausa en su propia ventana.
 *
 * Drives the real editor over Rust/WASM (own vite port via
 * playwright.task778.config.ts) on the shared StudioWindow route:
 * - AC1: select playing/pause/settings nodes in the graph, modify
 *   one valid transition (settings Escape: Pop→pause becomes
 *   PopToRoot→playing), and prove the edit drives keyboard
 *   navigation in the preview (Escape / ArrowDown / Enter).
 * - AC2: the edited ScreenFlowConfig saves through the same Rust
 *   contract the agent consumes; closing and reopening the window
 *   conserves screen order and transition destinations. The
 *   lossless serde roundtrip is proven natively in
 *   screen_flow_session::tests.
 * - AC3: a broken link (destination "fantasma") names its origin
 *   edge (settings/escape), blocks the save (saved config
 *   untouched), and reopen-from-saved discards it; the default
 *   pause → settings → back → resume journey over the keyboard
 *   preserves the root level and restores the pause selection.
 */
import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;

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
    () =>
      typeof (window as any).__editorTest__?.screen_flow_get === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
}

async function openScreenFlowStudio(page: Page): Promise<void> {
  const toolsMenu = await openMenu(page, "tools");
  await toolsMenu
    .locator('[data-testid="menu-item-screen-flow-studio"]')
    .click();
  await expect(page.locator('[data-testid="studio-window"]')).toBeVisible({
    timeout: 30_000,
  });
  await expect(page.locator('[data-testid="studio-window"]')).toHaveAttribute(
    "data-studio",
    "screenflow",
  );
  await expect(page.locator('[data-testid="studio-title"]')).toContainText(
    "Menú y pausa",
  );
  await expect(page.locator('[data-testid="screen-flow-panel"]')).toBeVisible({
    timeout: 30_000,
  });
  await expect(page.locator('[data-testid="editor-shell"]')).toBeHidden();
}

async function readFlowState(page: Page): Promise<any> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.screen_flow_get();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    return parsed?.state ?? null;
  });
}

async function focusPreview(page: Page): Promise<void> {
  await page.locator('[data-testid="screen-flow-preview"]').click();
  await expect
    .poll(
      async () =>
        page.evaluate(
          () =>
            document.activeElement?.getAttribute("data-testid") ??
            null,
        ),
      { timeout: 10_000 },
    )
    .toBe("screen-flow-preview");
}

const preview = (page: Page) =>
  page.locator('[data-testid="screen-flow-preview"]');

test.describe("TASK-778 flujo de menú y pausa a ventana completa", () => {
  test("AC1+AC2: select nodes, modify a valid transition, save, reopen conserves order/destination, keyboard preview follows the edit", async ({
    page,
  }) => {
    test.setTimeout(240_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));
    await bootEditor(page);
    await openScreenFlowStudio(page);

    // Graph order is the config order.
    const nodeOrder = await page.evaluate(() =>
      Array.from(
        document.querySelectorAll('[data-testid^="screen-flow-node-"]'),
      ).map((el) => el.getAttribute("data-testid")),
    );
    expect(nodeOrder).toEqual([
      "screen-flow-node-playing",
      "screen-flow-node-pause",
      "screen-flow-node-settings",
    ]);

    // AC1: every screen is selectable in the graph.
    for (const id of ["pause", "settings", "playing"]) {
      await page.locator(`[data-testid="screen-flow-node-${id}"]`).click();
      await expect(
        page.locator(`[data-testid="screen-flow-node-${id}"]`),
      ).toHaveAttribute("data-selected", "true");
      await expect
        .poll(async () => (await readFlowState(page))?.selected ?? null, {
          timeout: 10_000,
        })
        .toBe(id);
    }

    // AC1: modify one valid transition — settings Escape Pop→pause
    // becomes PopToRoot→playing (resume straight from settings).
    const edge = page.locator(
      '[data-testid="screen-flow-edge-settings-escape"]',
    );
    await expect(edge).toHaveAttribute("data-to", "pause");
    await expect(edge).toHaveAttribute("data-kind", "pop");
    await edge.click();
    await expect(page.locator('[data-testid="screen-flow-edit-from"]')).toHaveValue(
      "settings",
    );
    await expect(
      page.locator('[data-testid="screen-flow-edit-event"]'),
    ).toHaveValue("escape");
    await expect(page.locator('[data-testid="screen-flow-edit-to"]')).toHaveValue(
      "pause",
    );
    await page
      .locator('[data-testid="screen-flow-edit-kind"]')
      .selectOption("pop_to_root");
    await page.locator('[data-testid="screen-flow-edit-to"]').fill("playing");
    await page.locator('[data-testid="screen-flow-apply-transition"]').click();
    await expect(page.locator('[data-testid="screen-flow-validation"]')).toHaveAttribute(
      "data-valid",
      "true",
    );
    await expect(page.locator('[data-testid="screen-flow-validation"]')).toHaveAttribute(
      "data-dirty",
      "true",
    );
    const draft = await readFlowState(page);
    expect(
      draft.config.transitions.find(
        (t: any) => t.from === "settings" && t.event === "escape",
      ),
    ).toEqual({ from: "settings", event: "escape", to: "playing", kind: "pop_to_root" });

    // AC2: save through the Rust contract.
    await page.locator('[data-testid="screen-flow-save"]').click();
    await expect(
      page.locator('[data-testid="screen-flow-save-outcome"]'),
    ).toHaveAttribute("data-outcome", "saved");
    await expect(page.locator('[data-testid="screen-flow-validation"]')).toHaveAttribute(
      "data-dirty",
      "false",
    );

    // Close and reopen the window: order and destination conserved.
    await page.locator('[data-testid="studio-back"]').click();
    await expect(page.locator('[data-testid="studio-window"]')).toBeHidden();
    await expect(page.locator('[data-testid="editor-shell"]')).toBeVisible();
    await openScreenFlowStudio(page);
    await expect(edge).toHaveAttribute("data-to", "playing");
    await expect(edge).toHaveAttribute("data-kind", "pop_to_root");
    const reopened = await readFlowState(page);
    expect(reopened.saved_config).toEqual(reopened.config);
    expect(
      reopened.saved_config.screens.map((s: any) => s.id),
    ).toEqual(["playing", "pause", "settings"]);

    // AC1: keyboard preview follows the modified transition.
    await focusPreview(page);
    await page.keyboard.press("Escape");
    await expect(preview(page)).toHaveAttribute("data-stack", "playing/pause");
    await expect(preview(page)).toHaveAttribute("data-phase", "Paused");
    await expect(preview(page)).toHaveAttribute("data-focused", "resume");
    await page.keyboard.press("ArrowDown");
    await expect(preview(page)).toHaveAttribute("data-focused", "settings");
    await page.keyboard.press("Enter");
    await expect(preview(page)).toHaveAttribute(
      "data-stack",
      "playing/pause/settings",
    );
    await expect(preview(page)).toHaveAttribute("data-phase", "Settings");
    // Modified transition: Escape in settings resumes straight to
    // the root level (default Pop would land back on pause).
    await page.keyboard.press("Escape");
    await expect(preview(page)).toHaveAttribute("data-stack", "playing");
    await expect(preview(page)).toHaveAttribute("data-phase", "Playing");
    await expect(preview(page)).toHaveAttribute("data-depth", "1");
    expect(pageErrors, "no page errors in the AC1+AC2 journey").toEqual([]);
  });

  test("AC3: default pause→settings→back→resume preserves level and selection; broken link names its origin and blocks the save", async ({
    page,
  }) => {
    test.setTimeout(240_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));
    await bootEditor(page);
    await openScreenFlowStudio(page);

    // Default journey over real keyboard: pause over the level,
    // settings over pause, back restores the pause selection,
    // resume returns to the root level.
    await focusPreview(page);
    await page.keyboard.press("Escape");
    await expect(preview(page)).toHaveAttribute("data-stack", "playing/pause");
    await page.keyboard.press("ArrowDown");
    await expect(preview(page)).toHaveAttribute("data-focused", "settings");
    await page.keyboard.press("Enter");
    await expect(preview(page)).toHaveAttribute(
      "data-stack",
      "playing/pause/settings",
    );
    await page.keyboard.press("Escape");
    await expect(preview(page)).toHaveAttribute("data-stack", "playing/pause");
    await expect(preview(page)).toHaveAttribute(
      "data-focused",
      "settings",
      "pause selection restored after returning from settings",
    );
    await page.keyboard.press("ArrowUp");
    await expect(preview(page)).toHaveAttribute("data-focused", "resume");
    await page.keyboard.press("Enter");
    await expect(preview(page)).toHaveAttribute("data-stack", "playing");
    await expect(preview(page)).toHaveAttribute("data-phase", "Playing");

    // Broken link: retarget settings Escape to a missing screen.
    const edge = page.locator(
      '[data-testid="screen-flow-edge-settings-escape"]',
    );
    await edge.click();
    await page.locator('[data-testid="screen-flow-edit-to"]').fill("fantasma");
    await page.locator('[data-testid="screen-flow-apply-transition"]').click();
    await expect(page.locator('[data-testid="screen-flow-validation"]')).toHaveAttribute(
      "data-valid",
      "false",
    );
    const validationError = page.locator(
      '[data-testid="screen-flow-validation-error"]',
    );
    await expect(validationError).toHaveAttribute("data-kind", "unknown_screen");
    await expect(validationError).toHaveAttribute("data-origin", /settings/);
    await expect(validationError).toContainText("fantasma");
    await expect(validationError).toContainText("settings");

    // The write is blocked and the saved config is untouched; the
    // broken draft left the preview stack alone.
    await page.locator('[data-testid="screen-flow-save"]').click();
    await expect(
      page.locator('[data-testid="screen-flow-save-outcome"]'),
    ).toHaveAttribute("data-outcome", "blocked");
    const blocked = await readFlowState(page);
    expect(blocked.valid).toBe(false);
    expect(
      blocked.saved_config.transitions.find(
        (t: any) => t.from === "settings" && t.event === "escape",
      ),
    ).toEqual({ from: "settings", event: "escape", to: "pause", kind: "pop" });
    expect(blocked.preview.stack).toEqual(["playing"]);

    // Reopen-from-saved discards the broken draft.
    await page.locator('[data-testid="screen-flow-reopen"]').click();
    await expect(page.locator('[data-testid="screen-flow-validation"]')).toHaveAttribute(
      "data-valid",
      "true",
    );
    await expect(edge).toHaveAttribute("data-to", "pause");
    await expect(edge).toHaveAttribute("data-kind", "pop");
    const restored = await readFlowState(page);
    expect(restored.dirty).toBe(false);
    expect(restored.config).toEqual(restored.saved_config);
    expect(pageErrors, "no page errors in the AC3 journey").toEqual([]);
  });
});
