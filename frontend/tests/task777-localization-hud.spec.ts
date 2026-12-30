/**
 * TASK-777 — revisar traducciones y variables del HUD en contexto.
 *
 * Drives the real editor over the Rust/WASM engine (own vite port via
 * playwright.task777.config.ts):
 * - AC1: from Scene, the dedicated full-window Localización HUD opens
 *   with a searchable key tree, both languages in parallel, the HUD
 *   screen selector and the pseudolocalized HUD view. Rust layout
 *   numbers are labelled "Estimación Rust … estimate" and the canvas
 *   width "Medida real (canvas)". Volver + reopen preserves the
 *   selected key, the HUD screen and the edited translation.
 * - AC3 (GUI lane): hud.lives lost {lives} in es — the window flags
 *   the key in the tree, lists the missing variable, and clearing the
 *   {lives} param surfaces the key-naming resolve error for en while
 *   es still resolves.
 * - AC2/AC3 (batch lane): export the es PO slice through the bridge,
 *   reimport it unchanged (content + revision preserved), then import
 *   a changed slice and read the new value back in parallel.
 * The stale-revision refusal is proven headlessly in
 * crates/editor-semantic-cohort/tests/localization_service.rs (the
 * GUI panel always writes under the revision it just read).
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
}

async function openLocalizationHud(page: Page): Promise<void> {
  const toolsMenu = await openMenu(page, "tools");
  await toolsMenu
    .locator('[data-testid="menu-item-localization-studio"]')
    .click();
  await expect(page.locator('[data-testid="studio-window"]')).toBeVisible({
    timeout: 30_000,
  });
  await expect(page.locator('[data-testid="studio-window"]')).toHaveAttribute(
    "data-studio",
    "localization",
  );
  await expect(
    page.locator('[data-testid="localization-hud-panel"]'),
  ).toBeVisible();
}

test("TASK-777 AC1: dedicated window, parallel languages, pseudo HUD, estimate vs real, Volver preserves key and screen", async ({
  page,
}) => {
  await bootEditor(page);
  await openLocalizationHud(page);

  // Key tree + seeded lost-variable flag on hud.lives.
  await expect(page.locator('[data-testid="loc-key-hud.items"]')).toBeVisible();
  await expect(page.locator('[data-testid="loc-key-hud.lives"]')).toContainText(
    "revisa variables",
  );

  // Default selection: hud.items on the Inventario screen, both
  // languages resolved in parallel with fallback provenance.
  await expect(page.locator('[data-testid="loc-selected-key"]')).toHaveText(
    "hud.items",
  );
  await expect(page.locator('[data-testid="loc-screen-select"]')).toHaveValue(
    "inventory",
  );
  await expect(page.locator('[data-testid="loc-compare-text-en"]')).toHaveText(
    "You have 5 items",
  );
  await expect(page.locator('[data-testid="loc-compare-text-es"]')).toHaveText(
    "Tienes 5 objetos",
  );
  await expect(page.locator('[data-testid="loc-compare-en"]')).toContainText(
    "fuente: exacto",
  );

  // Pseudolocalized HUD view: wrapped pseudo text, Rust estimate
  // labelled as estimate, canvas width labelled as the real measure.
  const pseudoText = await page
    .locator('[data-testid="loc-pseudo-text-en"]')
    .textContent();
  expect(pseudoText?.trim().startsWith("[[")).toBe(true);
  await expect(
    page.locator('[data-testid="loc-pseudo-overflow-en"]'),
  ).toContainText("Estimación Rust");
  await expect(
    page.locator('[data-testid="loc-pseudo-overflow-en"]'),
  ).toContainText("estimate");
  await expect(
    page.locator('[data-testid="loc-real-measure-en"]'),
  ).toContainText("Medida real (canvas, fuente cargada)");
  await expect(
    page.locator('[data-testid="loc-real-measure-en"]'),
  ).toContainText("px");

  // Search narrows the tree by message text, then clearing restores it.
  await page.locator('[data-testid="loc-search"]').fill("puntuación");
  await expect(page.locator('[data-testid="loc-key-hud.score"]')).toBeVisible({
    timeout: 30_000,
  });
  await expect(page.locator('[data-testid="loc-key-hud.items"]')).toHaveCount(
    0,
  );
  await page.locator('[data-testid="loc-search"]').fill("");
  await expect(page.locator('[data-testid="loc-key-hud.items"]')).toBeVisible({
    timeout: 30_000,
  });

  // Lost variable: hud.lives flags {lives} in es; clearing the param
  // turns the en comparison into a key-naming error, es still resolves.
  await page.locator('[data-testid="loc-key-hud.lives"]').click();
  await expect(page.locator('[data-testid="loc-selected-key"]')).toHaveText(
    "hud.lives",
  );
  await expect(page.locator('[data-testid="loc-screen-select"]')).toHaveValue(
    "lives",
  );
  await expect(page.locator('[data-testid="loc-issues"]')).toContainText(
    "hud.lives",
  );
  await expect(page.locator('[data-testid="loc-issues"]')).toContainText(
    "{lives}",
  );
  await page.locator('[data-testid="loc-param-lives"]').fill("");
  await expect(
    page.locator('[data-testid="loc-compare-error-en"]'),
  ).toContainText("hud.lives");
  await expect(
    page.locator('[data-testid="loc-compare-error-en"]'),
  ).toContainText("lives");
  await expect(page.locator('[data-testid="loc-compare-text-es"]')).toHaveText(
    "Vidas",
  );
  await page.locator('[data-testid="loc-param-lives"]').fill("3");
  await expect(page.locator('[data-testid="loc-compare-text-en"]')).toHaveText(
    "Lives: 3",
  );

  // Edit hud.score in es under the revision guard; the parallel view
  // reads the new value back.
  await page.locator('[data-testid="loc-key-hud.score"]').click();
  await page.locator('[data-testid="loc-edit-es"]').fill("Marcador {score}");
  await page.locator('[data-testid="loc-apply-es"]').click();
  await expect(page.locator('[data-testid="loc-status"]')).toContainText(
    "Traducción aplicada",
  );
  await expect(page.locator('[data-testid="loc-compare-text-es"]')).toHaveText(
    "Marcador 1200",
  );

  // Volver + reopen: same key, same HUD screen, same edited value.
  await page.locator('[data-testid="studio-back"]').click();
  await expect(page.locator('[data-testid="editor-shell"]')).toBeVisible({
    timeout: 30_000,
  });
  await openLocalizationHud(page);
  await expect(page.locator('[data-testid="loc-selected-key"]')).toHaveText(
    "hud.score",
  );
  await expect(page.locator('[data-testid="loc-screen-select"]')).toHaveValue(
    "score",
  );
  await expect(page.locator('[data-testid="loc-compare-text-es"]')).toHaveText(
    "Marcador 1200",
  );
  await expect(
    page.locator('[data-testid="loc-pseudo-text-es"]'),
  ).toBeVisible();
});

test("TASK-777 AC2/AC3: PO export/import roundtrip, unchanged reimport preserves content and revision", async ({
  page,
}) => {
  await bootEditor(page);
  await openLocalizationHud(page);

  const revisionText = await page
    .locator('[data-testid="loc-revision"]')
    .textContent();
  const revisionBefore = /revisión (\d+)/.exec(revisionText ?? "")?.[1];
  expect(revisionBefore, `revision line: ${revisionText}`).toBeTruthy();

  // Export the es slice through the Rust adapter into the batch box.
  await page.locator('[data-testid="loc-export-batch"]').click();
  await expect(page.locator('[data-testid="loc-status"]')).toContainText(
    "exportado",
  );
  const batch = await page
    .locator('[data-testid="loc-batch-text"]')
    .inputValue();
  expect(batch).toContain('msgctxt "hud.items"');
  expect(batch).toContain("Tienes {count} objetos");

  // Reimport without changes: content and revision both preserved.
  await page.locator('[data-testid="loc-import-batch"]').click();
  await expect(page.locator('[data-testid="loc-status"]')).toContainText(
    "Reimportación sin cambios",
  );
  await expect(page.locator('[data-testid="loc-revision"]')).toContainText(
    `revisión ${revisionBefore}`,
  );

  // A changed slice lands once and reads back in the parallel view.
  await page
    .locator('[data-testid="loc-batch-text"]')
    .fill(batch.replace("Tienes {count} objetos", "Tienes {count} artículos"));
  await page.locator('[data-testid="loc-import-batch"]').click();
  await expect(page.locator('[data-testid="loc-status"]')).toContainText(
    "contenido actualizado",
  );
  await expect(page.locator('[data-testid="loc-compare-text-es"]')).toHaveText(
    "Tienes 5 artículos",
  );
});
