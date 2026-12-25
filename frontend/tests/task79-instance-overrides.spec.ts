/**
 * TASK-79 — Overrides de instancia con recorrido GUI completo.
 *
 * Real evidence (Playwright, WASM backend). The asset is seeded via
 * the bridge (fixture), but every instance action under test is a
 * user GUI action:
 * - AC1: placing an instance from the Project Asset Browser
 *   ("Place Instance" button + confirm dialog) makes its children
 *   appear as selectable rows in the Hierarchy and inspectable in
 *   the Inspector — with no entity seeded into doc.entities.
 * - AC2: editing a child field in the Inspector creates a real
 *   ComponentOverride (visible indicator + patch in
 *   get_scene_instances) that persists through save_scene + page
 *   reload + load_scene, with no manual seeding.
 * - AC3: the per-field Revert removes the override (Undo banner),
 *   editing again recreates it, and the Overrides zone Rebind
 *   button recovers an orphaned patch (asset entity removed ->
 *   patch orphaned -> entity restored -> Rebind upserts it back
 *   as an active override). The orphaning step applies resync's
 *   output shape to the live snapshot because no bridged path
 *   runs resync classification today (see the AC3 test body).
 */
import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;

async function activeTestId(page: Page): Promise<string | null> {
  return page.evaluate(
    () => document.activeElement?.getAttribute("data-testid") ?? null,
  );
}

async function expectActive(page: Page, testId: string): Promise<void> {
  await expect.poll(() => activeTestId(page)).toBe(testId);
}

async function gotoReady(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1&skip-onboarding=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.place_scene_instance === "function" &&
      typeof (window as any).__editorTest__.upsert_override_wasm === "function" &&
      typeof (window as any).__editorTest__.try_rebind_wasm === "function",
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

interface SeededAsset {
  assetId: string;
  assetRef: string;
}

/**
 * Seed a two-entity asset (root + nested child carrying an
 * editor.Transform2D). Fixture note: no GUI surface creates Child
 * relationships today (AssetCommand has no AddRelationship), and
 * root counting derives only from those edges, so the body is
 * seeded at the OPFS fixture layer (same seeding idiom TASK-31
 * uses for scene docs) and then saved through the real bridge to
 * warm the body cache placement reads. Placement, editing,
 * revert and rebind under test are GUI actions.
 */
async function seedAssetWithChild(
  page: Page,
  name: string,
): Promise<SeededAsset> {
  const created = await page.evaluate(async (assetName: string) => {
    const w = window as any;
    const raw = await (w as any).__editorTest__.create_scene_asset(assetName, "actor");
    const entry = typeof raw === "string" ? JSON.parse(raw) : raw;
    await (w as any).__editorTest__.open_scene_asset(entry.asset_id);
    const bodyRaw = await (w as any).__editorTest__.get_asset_document_json();
    const doc = typeof bodyRaw === "string" ? JSON.parse(bodyRaw) : bodyRaw;
    doc.entities = [
      {
        local_id: "root",
        local_path: "/root",
        name: "T79Root",
        components: [],
      },
      {
        local_id: "child",
        local_path: "/root/child",
        name: "T79Child",
        components: [
          {
            type_id: "editor.Transform2D",
            values: { translation: { x: 3, y: 4 }, rotation: 0, scale: 1 },
          },
        ],
      },
    ];
    doc.relationships = [
      { from_local_id: "root", to_local_id: "child", kind: "child" },
    ];
    const saveRes = await w.opfs_save_file(
      `assets/${entry.logical_path}.asset.json`,
      JSON.stringify(doc),
    );
    if (!saveRes?.ok) {
      throw new Error(`seed opfs write failed: ${JSON.stringify(saveRes)}`);
    }
    // Raw OPFS writes bypass the Rust-side mirror; rehydrate it (the
    // test bridge exists for exactly this, see engine-bridge).
    await w.__editorTest__?.rehydrateProjectStore?.();
    await (w as any).__editorTest__.open_scene_asset(entry.asset_id);
    await (w as any).__editorTest__.save_scene_asset();
    const checkRaw = await (w as any).__editorTest__.get_asset_document_json();
    const check =
      typeof checkRaw === "string" ? JSON.parse(checkRaw) : checkRaw;
    (w as any).__editorTest__.close_scene_asset();
    if (check?.entities?.length !== 2) {
      throw new Error(
        `seed diagnostic lp=${entry.logical_path} entities=${check?.entities?.length} rels=${JSON.stringify(check?.relationships)}`,
      );
    }
    return entry;
  }, name);
  return { assetId: created.asset_id, assetRef: created.logical_path };
}

/** Place the asset through the real GUI: Asset Browser button + dialog. */
async function placeViaGui(page: Page, assetId: string): Promise<void> {
  await page.evaluate(() =>
    (window as any).__setEditorMode?.("asset-authoring"),
  );
  const row = page.locator(`[data-testid="asset-row-${assetId}"]`);
  await expect(row).toBeVisible({ timeout: 30_000 });
  await row.locator('[data-testid="asset-place-btn"]').click();
  const promptInput = page.locator('[data-testid="prompt-dialog-input"]');
  await expect(promptInput).toBeVisible({ timeout: 15_000 });
  await expectActive(page, "prompt-dialog-input");
  // PromptDialog disables OK while the input is empty; a translation
  // is also the realistic placement input a user would type.
  await promptInput.fill("{x: 10, y: 20}");
  await expect(promptInput).toHaveValue("{x: 10, y: 20}");
  await page
    .locator('[data-testid="prompt-dialog-confirm-btn"]')
    .click({ timeout: 15_000 });
  await page.evaluate(() => (window as any).__setEditorMode?.("scene"));
}

/** Normalize get_scene_instances (Record or array shape) to a Record. */
async function getInstances(page: Page): Promise<Record<string, any>> {
  const raw = await page.evaluate(() => (window as any).__editorTest__.get_scene_instances());
  const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
  if (Array.isArray(parsed)) {
    const out: Record<string, any> = {};
    for (const inst of parsed) out[inst.instance_id] = inst;
    return out;
  }
  return parsed ?? {};
}

function onlyInstance(instances: Record<string, any>): any {
  const values = Object.values(instances);
  expect(values).toHaveLength(1);
  return values[0];
}

/** Placement lands asynchronously (dialog closes before dispatch ends). */
async function waitOnlyInstance(page: Page): Promise<any> {
  let instance: any;
  await expect(async () => {
    const values = Object.values(await getInstances(page));
    expect(values).toHaveLength(1);
    instance = values[0];
  }).toPass({ timeout: 20_000 });
  return instance;
}

async function expectPatch(
  page: Page,
  predicate: (patch: any) => boolean,
  message: string,
): Promise<void> {
  await expect(async () => {
    const inst = onlyInstance(await getInstances(page));
    expect((inst.component_overrides ?? []).some(predicate), message).toBe(
      true,
    );
  }).toPass({ timeout: 20_000 });
}

test.describe(
  "TASK-79 instance overrides GUI journey",
  { tag: ["@domain"] },
  () => {
    test("AC1+AC2: GUI placement expands children; editing creates a persisted override", async ({
      page,
    }) => {
      test.setTimeout(600_000);
      await gotoReady(page);
      await loadEmptyScene(page, "task79-ac12");
      const seeded = await seedAssetWithChild(page, "Task79Main");

      // AC1: place by GUI; children become selectable hierarchy rows.
      await placeViaGui(page, seeded.assetId);
      const instance = await waitOnlyInstance(page);
      const childStableId = instance.id_map?.child as string;
      expect(childStableId, "id_map carries the child stable id").toBeTruthy();

      const childRow = page.locator(
        `[data-testid="hierarchy-entity-${childStableId}"]`,
      );
      await expect(childRow).toBeVisible({ timeout: 30_000 });
      await expect(childRow).toContainText("T79Child");

      // AC1: the child is inspectable in the Inspector.
      await childRow.click();
      await expect(
        page.locator('[data-testid="field-row-translation"]'),
      ).toBeVisible({
        timeout: 15_000,
      });
      await expect(
        page.locator('[data-testid="field-translation-x"]'),
      ).toHaveValue("3");

      // AC2: editing the child field creates a real override.
      await page.locator('[data-testid="field-translation-x"]').fill("42");
      await page.locator('[data-testid="field-translation-x"]').blur();

      await expectPatch(
        page,
        (p) =>
          p.target_local_id === "child" &&
          p.component_type_id === "editor.Transform2D" &&
          p.field_path?.[0] === "translation" &&
          p.value?.x === 42,
        "active override patch for child translation.x=42",
      );
      const indicator = page.locator(
        '[data-testid="override-indicator-translation"]',
      );
      await expect(indicator).toBeAttached({ timeout: 15_000 });
      await expect(indicator).toHaveAttribute("title", /active/);

      // AC2: persistence through save + full page reload + scene load,
      // with no manual seeding of entities or overrides.
      await page.evaluate(async () => {
        await (window as any).__editorTest__.save_scene("task79-ac12");
      });
      await page.reload();
      await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
        timeout: WASM_LOAD_TIMEOUT,
      });
      await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
      await page.evaluate(async () => {
        const w = window as any;
        try {
          await (w as any).__editorTest__.load_project();
        } catch {
          // Fresh-profile fallback: load_scene below still reads OPFS.
        }
        w.__setEditorMode?.("scene");
        await (w as any).__editorTest__.load_scene("task79-ac12");
      });
      await page.waitForTimeout(500);

      const childRowAfterReload = page.locator(
        `[data-testid="hierarchy-entity-${childStableId}"]`,
      );
      await expect(childRowAfterReload).toBeVisible({ timeout: 30_000 });
      await childRowAfterReload.click();
      await expect(
        page.locator('[data-testid="override-indicator-translation"]'),
      ).toBeAttached({ timeout: 15_000 });
      await expect(
        page.locator('[data-testid="field-translation-x"]'),
      ).toHaveValue("42");
    });

    test("AC3: revert the override from the GUI and recreate it by editing again", async ({
      page,
    }) => {
      test.setTimeout(600_000);
      await gotoReady(page);
      await loadEmptyScene(page, "task79-ac3-revert");
      const seeded = await seedAssetWithChild(page, "Task79Revert");
      await placeViaGui(page, seeded.assetId);

      const instance = await waitOnlyInstance(page);
      const childStableId = instance.id_map?.child as string;
      const childRow = page.locator(
        `[data-testid="hierarchy-entity-${childStableId}"]`,
      );
      await expect(childRow).toBeVisible({ timeout: 30_000 });
      await childRow.click();
      await expect(
        page.locator('[data-testid="field-row-translation"]'),
      ).toBeVisible({
        timeout: 15_000,
      });

      // Create the override by editing, then revert it via the GUI.
      await page.locator('[data-testid="field-translation-x"]').fill("42");
      await page.locator('[data-testid="field-translation-x"]').blur();
      await expect(
        page.locator('[data-testid="revert-override-translation"]'),
      ).toBeVisible({ timeout: 20_000 });
      await page.locator('[data-testid="revert-override-translation"]').click();
      await expect(
        page.locator('[data-testid="override-reverted-banner"]'),
      ).toBeVisible({
        timeout: 15_000,
      });
      await expect(async () => {
        const inst = onlyInstance(await getInstances(page));
        expect(inst.component_overrides ?? []).toHaveLength(0);
      }).toPass({ timeout: 20_000 });

      // Recreate it from the GUI by editing the field again.
      await page.locator('[data-testid="field-translation-x"]').fill("7");
      await page.locator('[data-testid="field-translation-x"]').blur();
      await expectPatch(
        page,
        (p) =>
          p.target_local_id === "child" &&
          p.field_path?.[0] === "translation" &&
          p.value?.x === 7,
        "recreated override patch translation.x=7",
      );
    });

    test("AC3: Rebind button recovers an orphaned override after the asset entity returns", async ({
      page,
    }) => {
      test.setTimeout(600_000);
      await gotoReady(page);
      await loadEmptyScene(page, "task79-ac3-rebind");
      const seeded = await seedAssetWithChild(page, "Task79Rebind");
      await placeViaGui(page, seeded.assetId);

      const instance = await waitOnlyInstance(page);
      const childStableId = instance.id_map?.child as string;
      const childRow = page.locator(
        `[data-testid="hierarchy-entity-${childStableId}"]`,
      );
      await expect(childRow).toBeVisible({ timeout: 30_000 });
      await childRow.click();
      await expect(
        page.locator('[data-testid="field-row-translation"]'),
      ).toBeVisible({
        timeout: 15_000,
      });
      await page.locator('[data-testid="field-translation-x"]').fill("42");
      await page.locator('[data-testid="field-translation-x"]').blur();
      await expectPatch(
        page,
        (p) => p.target_local_id === "child" && p.value?.x === 42,
        "initial active override translation.x=42",
      );

      // Fixture (bridge): remove the child entity from the asset and
      // save (version bump). Resync would now orphan the patch, but
      // no bridged production path runs resync classification today
      // (window.__editorTest__.load_scene goes through load_scene_by_name, which
      // does not resync; the resyncing load_scene is not bridged) —
      // a pre-existing backend gap outside this task's whitelist.
      // The test therefore applies resync's exact output shape to
      // the live snapshot (patch moved to the orphaned list) and
      // reloads it; the Rebind itself below is a real GUI action.
      await page.evaluate(async (assetId: string) => {
        const w = window as any;
        await (w as any).__editorTest__.open_scene_asset(assetId);
        (w as any).__editorTest__.dispatch_asset_command(
          JSON.stringify({ type: "RemoveEntity", local_id: "child" }),
        );
        await (w as any).__editorTest__.save_scene_asset();
        (w as any).__editorTest__.close_scene_asset();
      }, seeded.assetId);
      const orphanedSceneJson = await page.evaluate(() => {
        const w = window as any;
        const raw = (w as any).__editorTest__.get_scene_snapshot();
        const doc = typeof raw === "string" ? JSON.parse(raw) : raw;
        const inst = Object.values(doc.instances ?? {})[0] as any;
        inst.orphaned_component_overrides = (inst.component_overrides ??
          []) as any[];
        inst.component_overrides = [];
        doc.entities = [];
        return JSON.stringify(doc);
      });
      await page.evaluate(
        (json: string) => (window as any).__editorTest__.load_scene_json(json),
        orphanedSceneJson,
      );
      await expect(async () => {
        const inst = onlyInstance(await getInstances(page));
        expect(inst.orphaned_component_overrides?.length ?? 0).toBeGreaterThan(
          0,
        );
      }).toPass({ timeout: 20_000 });

      // Fixture (bridge): restore the child entity with the same local
      // id and component, then save (another version bump).
      await page.evaluate(async (assetId: string) => {
        const w = window as any;
        await (w as any).__editorTest__.open_scene_asset(assetId);
        (w as any).__editorTest__.dispatch_asset_command(
          JSON.stringify({
            type: "AddEntity",
            local_id: "child",
            name: "T79Child",
            local_path: "/root/child",
            components: [],
          }),
        );
        (w as any).__editorTest__.dispatch_asset_command(
          JSON.stringify({
            type: "AddComponent",
            local_id: "child",
            type_id: "editor.Transform2D",
            values: { translation: { x: 3, y: 4 }, rotation: 0, scale: 1 },
          }),
        );
        await (w as any).__editorTest__.save_scene_asset();
        (w as any).__editorTest__.close_scene_asset();
      }, seeded.assetId);

      // GUI: select the restored child, open the Overrides zone and
      // click Rebind on the orphaned patch.
      await page.evaluate(() => (window as any).__setEditorMode?.("scene"));
      const childRowAgain = page.locator(
        `[data-testid="hierarchy-entity-${childStableId}"]`,
      );
      await expect(childRowAgain).toBeVisible({ timeout: 30_000 });
      await childRowAgain.click();
      await page
        .locator(
          '[data-testid="inspector-section-overrides"] .inspector-section-header',
        )
        .click();
      await expect(
        page.locator('[data-testid="override-rebind-list"]'),
      ).toBeVisible({
        timeout: 20_000,
      });
      await page.locator('[data-testid="rebind-override-0"]').click();
      await expect(
        page.locator('[data-testid="override-rebind-notice"]'),
      ).toContainText("Rebound", { timeout: 15_000 });
      await expectPatch(
        page,
        (p) =>
          p.target_local_id === "child" &&
          p.component_type_id === "editor.Transform2D" &&
          p.field_path?.[0] === "translation" &&
          p.value?.x === 42 &&
          (p.status === undefined || p.status === "active"),
        "rebound active override translation.x=42",
      );
    });
  },
);
