/**
 * TASK-450: el boton Free del workspace de mundos serializaba el literal
 * PascalCase `Free` y el backend (enum Rust con rename_all = "snake_case")
 * lo rechazaba: "unknown variant `Free`; expected `free`, ...". La politica
 * por defecto ya era Free, asi que el fallo solo aparecia al re-aplicarla.
 *
 * Recorrido real: crear un mundo por el bridge WASM, abrir el World
 * Workspace y pulsar Free/Grid/H/V mirando el banner de error y la clase
 * `active` (que refleja el layout_policy devuelto por el backend).
 */
import { expect, Page, test } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

async function dismissWelcomeIfPresent(page: Page): Promise<void> {
  await page.waitForTimeout(500);
  const overlay = page.locator('[data-testid="welcome-overlay"]');
  const count = await overlay.count();
  if (count === 0) return;
  const skipBtn = overlay.locator('[data-testid="welcome-skip-btn"]');
  try {
    await skipBtn.click({ force: true, timeout: 5_000 });
    await expect(overlay).not.toBeVisible({ timeout: 5_000 });
  } catch {
    /* swallow */
  }
}

async function switchMode(page: Page, mode: string): Promise<void> {
  await page.evaluate((m) => {
    (window as any).__setEditorMode?.(m);
  }, mode);
  await page.waitForTimeout(300);
}

test.describe("TASK-450 world layout policy buttons", { tag: ["@domain"] }, () => {
  test("Free/Grid/H/V apply without error banner", async ({ page }) => {
    await page.goto("/?skip-welcome=1");
    await page.setViewportSize({ width: 1280, height: 800 });
    await waitForEditorReady(page);
    await dismissWelcomeIfPresent(page);

    await page.evaluate(async () => {
      await (window as any).__editorTest__.create_world_wasm("task450-layout");
    });
    await switchMode(page, "world");
    await page.waitForTimeout(500);

    // Orden del toolbar: Free, Grid, H, V.
    const layoutBtns = page.locator(".world-workspace__layout-btn");
    await expect(layoutBtns).toHaveCount(4);
    await expect(layoutBtns.nth(0)).toHaveText("Free");
    await expect(layoutBtns.nth(1)).toHaveText("Grid");
    await expect(layoutBtns.nth(2)).toHaveText("H");
    await expect(layoutBtns.nth(3)).toHaveText("V");

    const errorBanner = page.locator('[data-testid="world-workspace-error"]');

    // Free primero: la politica por defecto ya es Free; re-aplicarla era el
    // disparador E-019 del bug.
    await layoutBtns.nth(0).click();
    await expect(errorBanner).not.toBeVisible({ timeout: 10_000 });
    await expect(layoutBtns.nth(0)).toHaveClass(/active/);

    // Regresion: Grid/H/V siguen aplicando sin error.
    await layoutBtns.nth(1).click();
    await expect(errorBanner).not.toBeVisible({ timeout: 10_000 });
    await expect(layoutBtns.nth(1)).toHaveClass(/active/);

    await layoutBtns.nth(2).click();
    await expect(errorBanner).not.toBeVisible({ timeout: 10_000 });
    await expect(layoutBtns.nth(2)).toHaveClass(/active/);

    await layoutBtns.nth(3).click();
    await expect(errorBanner).not.toBeVisible({ timeout: 10_000 });
    await expect(layoutBtns.nth(3)).toHaveClass(/active/);

    // Y Free de nuevo tras cambiar de politica: vuelve a quedar activa.
    await layoutBtns.nth(0).click();
    await expect(errorBanner).not.toBeVisible({ timeout: 10_000 });
    await expect(layoutBtns.nth(0)).toHaveClass(/active/);
  });
});
