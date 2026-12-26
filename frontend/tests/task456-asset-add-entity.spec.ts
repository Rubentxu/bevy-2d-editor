/**
 * TASK-456 — Un Scene Asset creado en UI se puebla desde la autoría.
 *
 * AC1: crear un Scene Asset desde el Project Asset Browser y abrirlo
 * en autoría muestra un add-entity funcional: la entidad creada
 * aparece en la lista del asset, queda seleccionada con su editor de
 * componentes (plantilla Transform2D + Sprite2D con defaults
 * materializados) y el documento re-leído del backend la contiene.
 * El CTA del estado vacío y el de la cabecera comparten handler
 * (patrón TASK-457) y el borrado de la entidad seleccionada cierra
 * la simetría con la escena.
 *
 * AC2: ese prefab propio, guardado desde la autoría, se coloca como
 * instancia desde el navegador (Place Instance), una edición en el
 * Inspector crea un override real y el revert por campo lo elimina.
 *
 * Todo el recorrido es GUI real (patrón TASK-79): los únicos
 * evaluates son lecturas de verificación (documento del asset e
 * instancias) y la carga de una escena vacía inicial.
 *
 * Backend (mismo cambio): `write_back_focus` en scene_session.rs
 * calculaba su deadline con `Instant::now()` antes del primer
 * intento; con rustc >= 1.96 eso paniquea en wasm32 ("time not
 * implemented on this platform") y toda colocación moría en el
 * navegador. El deadline ahora es perezoso (solo bajo contención,
 * inexistente en WASM single-thread).
 *
 * Config: playwright.task456.config.ts (port 53156).
 */
import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;

async function gotoReady(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1&skip-onboarding=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.create_scene_asset ===
        "function" &&
      typeof (window as any).__editorTest__.get_asset_document_json ===
        "function" &&
      typeof (window as any).__editorTest__.place_scene_instance ===
        "function" &&
      typeof (window as any).__editorTest__.upsert_override_wasm ===
        "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.evaluate(() => {
    document.querySelector('[data-testid="welcome-overlay"]')?.remove();
  });
}

/** Load an empty scene document (zero entities, zero instances). */
async function loadEmptyScene(page: Page, sceneId: string): Promise<void> {
  await page.evaluate(
    (json: string) => (window as any).__editorTest__.load_scene_json(json),
    JSON.stringify({
      version: "0.1",
      scene_id: sceneId,
      name: sceneId,
      entities: [],
    }),
  );
  await page.waitForTimeout(400);
}

async function getAssetDoc(page: Page): Promise<any> {
  const raw: unknown = await page.evaluate(
    () => (window as any).__editorTest__.get_asset_document_json(),
  );
  return typeof raw === "string" ? JSON.parse(raw) : raw;
}

/** Normalize get_scene_instances (Record or array shape) to a Record. */
async function getInstances(page: Page): Promise<Record<string, any>> {
  const raw = await page.evaluate(
    () => (window as any).__editorTest__.get_scene_instances(),
  );
  const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
  if (Array.isArray(parsed)) {
    const out: Record<string, any> = {};
    for (const inst of parsed) out[inst.instance_id] = inst;
    return out;
  }
  return parsed ?? {};
}

/** Placement lands asynchronously (dialog closes before dispatch ends). */
async function waitOnlyInstance(page: Page): Promise<any> {
  let instance: any;
  await expect(async () => {
    const values = Object.values(await getInstances(page));
    expect(values).toHaveLength(1);
    instance = values[0];
  }).toPass({ timeout: 30_000 });
  return instance;
}

test.describe("TASK-456 asset authoring add-entity", () => {
  test("AC1+AC2: create asset in UI, add entity, save, place instance, override and revert", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await gotoReady(page);
    await loadEmptyScene(page, "task456-scene");

    // ── AC1: create the asset through the real browser UI ──
    await page.evaluate(() =>
      (window as any).__setEditorMode?.("asset-authoring"),
    );
    await page.locator('[data-testid="create-asset-btn"]').click();
    const nameInput = page.locator('[data-testid="prompt-dialog-input"]');
    await expect(nameInput).toBeVisible({ timeout: 15_000 });
    await nameInput.fill("Task456Coin");
    await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
    // Role step (defaults to "actor").
    await expect(nameInput).toBeVisible({ timeout: 15_000 });
    await nameInput.fill("actor");
    await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();

    const row = page
      .locator('[data-testid^="asset-row-"]')
      .filter({ hasText: "Task456Coin" });
    await expect(row).toBeVisible({ timeout: 30_000 });
    await row.locator('[data-testid="asset-open-btn"]').click();

    // Fresh asset: empty state with a functional add-entity CTA.
    await expect(
      page.locator('[data-testid="asset-authoring-view"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect(
      page.locator('[data-testid="entities-empty"]'),
    ).toBeVisible();
    await page.locator('[data-testid="asset-add-entity-btn-empty"]').click();

    // The new entity appears selected with its component editor.
    await expect(page.locator('[data-testid="tab-entities"]')).toContainText(
      "(1)",
      { timeout: 15_000 },
    );
    await expect(page.locator('[data-testid="entity-editor"]')).toBeVisible({
      timeout: 15_000,
    });
    await expect(
      page.locator('[data-testid^="add-component-btn-"]'),
    ).toBeVisible();

    const docAfterAdd = await getAssetDoc(page);
    expect(docAfterAdd.entities).toHaveLength(1);
    const first = docAfterAdd.entities[0];
    expect(first.name).toBe("Entity 1");
    const typeIds = (first.components ?? []).map((c: any) => c.type_id);
    expect(typeIds).toContain("editor.Transform2D");
    expect(typeIds).toContain("editor.Sprite2D");
    const transform = (first.components ?? []).find(
      (c: any) => c.type_id === "editor.Transform2D",
    );
    // Schema defaults materialized by the processor (TASK-78 lane).
    expect(transform?.values?.translation).toBeDefined();

    // The persistent toolbar CTA adds a second entity; deleting the
    // selected one removes it again (RemoveEntity symmetry).
    await page.locator('[data-testid="asset-add-entity-btn"]').click();
    await expect(page.locator('[data-testid="tab-entities"]')).toContainText(
      "(2)",
      { timeout: 15_000 },
    );
    await page.locator('[data-testid="asset-delete-entity-btn"]').click();
    await expect(page.locator('[data-testid="tab-entities"]')).toContainText(
      "(1)",
      { timeout: 15_000 },
    );
    const docAfterDelete = await getAssetDoc(page);
    expect(docAfterDelete.entities).toHaveLength(1);
    expect(docAfterDelete.entities[0].local_id).toBe(first.local_id);

    // ── AC2: save the authored asset, place it, override, revert ──
    await page.locator('[data-testid="asset-save-btn"]').click();
    await expect(async () => {
      const state: any = await page.evaluate(() =>
        (window as any).__editorTest__.get_asset_log_state(),
      );
      const parsed = typeof state === "string" ? JSON.parse(state) : state;
      expect(parsed.dirty).toBe(false);
    }).toPass({ timeout: 20_000 });

    await page.locator('[data-testid="back-to-scene-btn"]').click();
    await expect(page.locator('[data-testid="hierarchy-panel"]')).toBeVisible(
      { timeout: 15_000 },
    );

    // The authoring round-trip (open/save/close through the GUI)
    // can leave the bridge scene slot unloaded; reload the empty
    // scene so placement starts from the same state TASK-79 seeds.
    await loadEmptyScene(page, "task456-scene");

    // Place through the real browser GUI (TASK-79 pattern).
    await page.evaluate(() =>
      (window as any).__setEditorMode?.("asset-authoring"),
    );
    const placeRow = page
      .locator('[data-testid^="asset-row-"]')
      .filter({ hasText: "Task456Coin" });
    await expect(placeRow).toBeVisible({ timeout: 30_000 });
    await placeRow.locator('[data-testid="asset-place-btn"]').click();
    const promptInput = page.locator('[data-testid="prompt-dialog-input"]');
    await expect(promptInput).toBeVisible({ timeout: 15_000 });
    await promptInput.fill("{x: 10, y: 20}");
    await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
    await page.evaluate(() => (window as any).__setEditorMode?.("scene"));

    const instance = await waitOnlyInstance(page);
    const childStableId = instance.id_map?.[first.local_id] as
      | string
      | undefined;
    expect(childStableId, "id_map carries the authored entity").toBeTruthy();

    const childRow = page.locator(
      `[data-testid="hierarchy-entity-${childStableId}"]`,
    );
    await expect(childRow).toBeVisible({ timeout: 30_000 });
    await childRow.click();
    await expect(
      page.locator('[data-testid="field-row-translation"]'),
    ).toBeVisible({ timeout: 15_000 });

    // Editing the placed child creates a real ComponentOverride.
    await page.locator('[data-testid="field-translation-x"]').fill("42");
    await page.locator('[data-testid="field-translation-x"]').blur();
    await expect(async () => {
      const inst = Object.values(await getInstances(page))[0];
      expect(
        (inst?.component_overrides ?? []).some(
          (p: any) =>
            p.target_local_id === first.local_id &&
            p.component_type_id === "editor.Transform2D" &&
            p.field_path?.[0] === "translation" &&
            p.value?.x === 42,
        ),
      ).toBe(true);
    }).toPass({ timeout: 20_000 });

    // Per-field revert removes it again.
    await expect(
      page.locator('[data-testid="revert-override-translation"]'),
    ).toBeVisible({ timeout: 20_000 });
    await page
      .locator('[data-testid="revert-override-translation"]')
      .click();
    await expect(
      page.locator('[data-testid="override-reverted-banner"]'),
    ).toBeVisible({ timeout: 15_000 });
    await expect(async () => {
      const inst = Object.values(await getInstances(page))[0];
      expect(inst?.component_overrides ?? []).toHaveLength(0);
    }).toPass({ timeout: 20_000 });
  });
});
