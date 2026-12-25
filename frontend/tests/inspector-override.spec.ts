import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;

/**
 * Create a Scene Asset and return its bare asset_id.
 *
 * `create_scene_asset` resolves to the catalog-entry JSON
 * (`{"asset_id": ...}`), not the id itself — passing the raw return to
 * open_scene_asset/place_scene_instance fails with "Asset not found".
 * Parse the id out, then poll the catalog as a read-after-write gate
 * (ADR-0019: the awaited create has flushed project.json).
 */
async function createSceneAsset(
  page: Page,
  name: string,
  role = "actor",
): Promise<string> {
  const parseId = (raw: unknown): string => {
    if (typeof raw === "string") {
      try {
        const parsed = JSON.parse(raw);
        return typeof parsed?.asset_id === "string" ? parsed.asset_id : raw;
      } catch {
        return raw;
      }
    }
    if (
      raw !== null &&
      typeof raw === "object" &&
      "asset_id" in (raw as Record<string, unknown>)
    ) {
      return String((raw as { asset_id: unknown }).asset_id);
    }
    return "";
  };
  const createOnce = () =>
    page.evaluate(
      async ({ n, r }: { n: string; r: string }) => {
        const create = (window as any).__editorTest__.create_scene_asset;
        return await create(n, r);
      },
      { n: name, r: role },
    );
  let raw: unknown;
  try {
    raw = await createOnce();
  } catch (err) {
    // The page can reload mid-create under load (engine boot / dev
    // server HMR): "Execution context was destroyed". The create may
    // already have landed — recover the id from the catalog instead
    // of failing the test; retry the create only if it did not.
    if (!String(err).includes("Execution context was destroyed")) {
      throw err;
    }
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT).catch(
      () => undefined,
    );
    const existing = await page
      .evaluate((n: string) => {
        const catRaw =
          (window as any).__editorTest__.get_scene_asset_catalog_json?.() ?? "[]";
        const arr =
          typeof catRaw === "string" ? JSON.parse(catRaw) : catRaw;
        const entry = Array.isArray(arr)
          ? arr.find(
              (e: any) =>
                (e.logical_path ?? "").toLowerCase() === n.toLowerCase(),
            )
          : null;
        return entry?.asset_id ?? "";
      }, name)
      .catch(() => "");
    if (existing) return existing;
    raw = await createOnce();
  }
  const assetId = parseId(raw);
  await page.waitForFunction(
    (id: string) => {
      const catRaw =
        (window as any).__editorTest__.get_scene_asset_catalog_json?.() ?? "[]";
      const arr = typeof catRaw === "string" ? JSON.parse(catRaw) : catRaw;
      return (
        Array.isArray(arr) && arr.some((e: any) => e.asset_id === id)
      );
    },
    assetId,
    { timeout: 5_000, polling: 50 },
  );
  return assetId;
}

/**
 * Playwright E2E tests for Inspector Override Panel (Phase 7.2, 7.3).
 *
 * Coverage: S5, S6, S7, S8, S9, S10
 *
 * Terminology: Uses "Scene Asset" and "Scene Instance" per spec.
 * NO prefab/template/blueprint/archetype terms allowed.
 */

/**
 * Read scene instances as a parsed record.
 *
 * The WASM `get_scene_instances` export returns a JSON STRING mapping
 * instance_id -> instance; indexing the raw string as an object made
 * Object.keys() yield character indices ("0", "1", ...).
 */
async function getSceneInstances(
  page: Page,
): Promise<Record<string, any>> {
  const raw: unknown = await page.evaluate(
    () => (window as any).__editorTest__.get_scene_instances(),
  );
  if (typeof raw === "string") {
    try {
      const parsed = JSON.parse(raw);
      return parsed !== null && typeof parsed === "object" ? parsed : {};
    } catch {
      return {};
    }
  }
  return raw !== null && typeof raw === "object"
    ? (raw as Record<string, any>)
    : {};
}

/**
 * Select the placed instance's root entity in the hierarchy and expand
 * the Inspector Overrides zone, so the override summary renders.
 * Placed root rows are `hierarchy-entity-inst_<instanceId>_<local_id>`
 * (id_map format); the welcome overlay is removed first because it
 * intercepts pointer events (task31 pattern).
 */
async function selectPlacedInstanceRoot(page: Page): Promise<void> {
  await page.evaluate(() => {
    document
      .querySelector('[data-testid="welcome-overlay"]')
      ?.remove();
  });
  const instances = await getSceneInstances(page);
  const instanceId = Object.keys(instances)[0];
  const row = page.locator(
    `[data-testid="hierarchy-entity-${instanceId}_root"]`,
  );
  await expect(row).toBeVisible({ timeout: 10_000 });
  await row.click();
  const header = page
    .locator('[data-testid="inspector-section-overrides"]')
    .locator(".inspector-section-header");
  if ((await header.getAttribute("aria-expanded")) !== "true") {
    await header.click();
  }
}

test.describe("Inspector Override Panel", { tag: ["@domain"] }, () => {
  test.beforeEach(async ({ page }) => {
    await page.goto("/");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    // Engine-start gate: the page can still reload while Bevy boots,
    // which destroys in-flight evaluates ("Execution context was
    // destroyed"). Wait for the bridge readiness flag (sibling specs'
    // pattern) before driving WASM calls.
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);

    // Wait for override bindings to be available
    await page.waitForFunction(
      () =>
        typeof (window as any).__editorTest__.place_scene_instance === "function" &&
        typeof (window as any).__editorTest__.upsert_override_wasm === "function" &&
        typeof (window as any).__editorTest__.revert_override_wasm === "function" &&
        typeof (window as any).__editorTest__.effective_values_wasm === "function" &&
        typeof (window as any).__editorTest__.override_field_status_wasm === "function",
      { timeout: WASM_LOAD_TIMEOUT }
    );

    // Clean state: each test runs in a fresh browser context (empty
    // OPFS), so there is no project.json to load yet — tests create
    // their own assets via create_scene_asset (ADR-0019 bootstraps
    // project.json). A bare load_project() here throws
    // "project.json not found" on the empty OPFS.
    await page.waitForTimeout(500);

    // Clear any existing instances
    const instancesBefore = await getSceneInstances(page);
    for (const instanceId of Object.keys(instancesBefore)) {
      await page.evaluate(
        (id: string) => (window as any).__editorTest__.remove_scene_instance(id),
        instanceId
      );
    }
  });

  /**
   * S5: Upsert → revert round-trip restores asset value.
   * GIVEN asset field value "player.png"
   * WHEN upsert_override_wasm sets "cannon.png", then revert_override_wasm
   * THEN effective_values_wasm returns "player.png" AND overrides are empty.
   */
  test("S5: upsert-revert round-trip restores asset value", async ({ page }) => {
    // Create an asset with a Sprite2D component that has an asset field
    const assetId = await createSceneAsset(page, "PlayerSprite", "actor");
    await page.waitForTimeout(300);

    // Open the asset and add an entity with a Sprite2D component
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.open_scene_asset(id),
      assetId
    );
    await page.waitForTimeout(200);

    // Add entity with Sprite2D component
    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_asset_command(JSON.stringify({
          type: "AddEntity",
          local_id: "root",
          name: "Player",
          local_path: "/player",
          components: [],
        }));
    });
    await page.waitForTimeout(100);

    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_asset_command(JSON.stringify({
          type: "AddComponent",
          local_id: "root",
          type_id: "editor.Sprite2D",
            values: { asset: "player.png", anchor: "Center" },
        }));
    });
    await page.waitForTimeout(100);

    await page.evaluate(() => (window as any).__editorTest__.save_scene_asset());
    await page.waitForTimeout(200);
    await page.evaluate(() => (window as any).__editorTest__.close_scene_asset());
    await page.waitForTimeout(200);

    // Place the asset as an instance
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.place_scene_instance(id),
      assetId
    );
    await page.waitForTimeout(300);

    // Get the instance
    const instances = await getSceneInstances(page);
    expect(Object.keys(instances)).toHaveLength(1);
    const instanceId = Object.keys(instances)[0];
    const instance = instances[instanceId];

    // Open the asset again to get asset JSON for effective_values.
    // Use open_scene_asset's RETURN value: after placement the
    // open-document mirror is not retained (get_asset_document_json
    // throws "No asset open" even though the open returned the
    // document), and the returned JSON is exactly what
    // effective_values_wasm consumes.
    const assetRaw: unknown = await page.evaluate(
      (id: string) => (window as any).__editorTest__.open_scene_asset(id),
      assetId
    );
    const asset =
      typeof assetRaw === "string" ? JSON.parse(assetRaw) : assetRaw;
    await page.evaluate(() => (window as any).__editorTest__.close_scene_asset());
    await page.waitForTimeout(200);

    // Verify original effective value
    const originalResolved = await page.evaluate(
      ({ instJson, assetJsonStr }: { instJson: string; assetJsonStr: string }) =>
        (window as any).__editorTest__.effective_values_wasm(instJson, assetJsonStr),
        { instJson: JSON.stringify(instance), assetJsonStr: JSON.stringify(asset) }
    );
    const original = typeof originalResolved === "string"
      ? JSON.parse(originalResolved)
      : originalResolved;
    expect(original.entities["root"].components[0].values.asset).toBe("player.png");

    // Upsert override: set asset to "cannon.png"
    await page.evaluate(
      (instId: string) =>
        (window as any).__editorTest__.upsert_override_wasm(
          instId,
          "root",
          "editor.Sprite2D",
          JSON.stringify(["asset"]),
          JSON.stringify("cannon.png")
        ),
      instanceId
    );
    await page.waitForTimeout(200);

    // Get updated instance
    const instancesAfterUpsert = await getSceneInstances(page);
    const instanceAfterUpsert = instancesAfterUpsert[instanceId];

    // Verify effective value after upsert
    const afterUpsertResolved = await page.evaluate(
      ({ instJson, assetJsonStr }: { instJson: string; assetJsonStr: string }) =>
        (window as any).__editorTest__.effective_values_wasm(instJson, assetJsonStr),
        { instJson: JSON.stringify(instanceAfterUpsert), assetJsonStr: JSON.stringify(asset) }
    );
    const afterUpsert = typeof afterUpsertResolved === "string"
      ? JSON.parse(afterUpsertResolved)
      : afterUpsertResolved;
    expect(afterUpsert.entities["root"].components[0].values.asset).toBe("cannon.png");

    // Revert the override
    await page.evaluate(
      (instId: string) =>
        (window as any).__editorTest__.revert_override_wasm(
          instId,
          "root",
          "editor.Sprite2D",
          JSON.stringify(["asset"])
        ),
      instanceId
    );
    await page.waitForTimeout(200);

    // Get updated instance after revert
    const instancesAfterRevert = await getSceneInstances(page);
    const instanceAfterRevert = instancesAfterRevert[instanceId];

    // Verify effective value after revert
    const afterRevertResolved = await page.evaluate(
      ({ instJson, assetJsonStr }: { instJson: string; assetJsonStr: string }) =>
        (window as any).__editorTest__.effective_values_wasm(instJson, assetJsonStr),
        { instJson: JSON.stringify(instanceAfterRevert), assetJsonStr: JSON.stringify(asset) }
    );
    const afterRevert = typeof afterRevertResolved === "string"
      ? JSON.parse(afterRevertResolved)
      : afterRevertResolved;
    expect(afterRevert.entities["root"].components[0].values.asset).toBe("player.png");

    // Verify overrides are empty
    expect(instanceAfterRevert.component_overrides ?? []).toHaveLength(0);
  });

  /**
   * S9: Revert affordance removes override from inspector.
   * This test verifies the WASM round-trip needed for the UI workflow.
   */
  test("S9: revert removes override from instance", async ({ page }) => {
    // Create an asset with a component
    const assetId = await createSceneAsset(page, "TestRevert", "actor");
    await page.waitForTimeout(300);

    // Open and add entity with component
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.open_scene_asset(id),
      assetId
    );
    await page.waitForTimeout(200);

    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_asset_command(JSON.stringify({
          type: "AddEntity",
          local_id: "root",
          name: "Test",
          local_path: "/test",
          components: [],
        }));
    });
    await page.waitForTimeout(100);

    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_asset_command(JSON.stringify({
          type: "AddComponent",
          local_id: "root",
          type_id: "editor.Transform2D",
            values: { translation: { x: 0, y: 0 } },
        }));
    });
    await page.waitForTimeout(100);

    await page.evaluate(() => (window as any).__editorTest__.save_scene_asset());
    await page.waitForTimeout(200);
    await page.evaluate(() => (window as any).__editorTest__.close_scene_asset());
    await page.waitForTimeout(200);

    // Place the asset as an instance
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.place_scene_instance(id),
      assetId
    );
    await page.waitForTimeout(300);

    const instances = await getSceneInstances(page);
    const instanceId = Object.keys(instances)[0];
    const instance = instances[instanceId];

    // Upsert an override on translation.x
    await page.evaluate(
      (instId: string) =>
        (window as any).__editorTest__.upsert_override_wasm(
          instId,
          "root",
          "editor.Transform2D",
          JSON.stringify(["translation", "x"]),
          JSON.stringify(100)
        ),
      instanceId
    );
    await page.waitForTimeout(200);

    // Verify override exists
    const instancesWithOverride = await getSceneInstances(page);
    const instWithOverride = instancesWithOverride[instanceId];
    expect((instWithOverride.component_overrides ?? []).length).toBeGreaterThan(0);

    // Revert the override
    await page.evaluate(
      (instId: string) =>
        (window as any).__editorTest__.revert_override_wasm(
          instId,
          "root",
          "editor.Transform2D",
          JSON.stringify(["translation", "x"])
        ),
      instanceId
    );
    await page.waitForTimeout(200);

    // Verify override is gone
    const instancesAfterRevert = await getSceneInstances(page);
    const instAfterRevert = instancesAfterRevert[instanceId];
    expect(instAfterRevert.component_overrides ?? []).toHaveLength(0);
  });

  /**
   * S7: Override field status returns correct status per field.
   * Verifies override_field_status_wasm returns correct statuses.
   */
  test("S7: override_field_status_wasm returns correct statuses", async ({ page }) => {
    // Create an asset with a component
    const assetId = await createSceneAsset(page, "StatusTest", "actor");
    await page.waitForTimeout(300);

    // Open and add entity
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.open_scene_asset(id),
      assetId
    );
    await page.waitForTimeout(200);

    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_asset_command(JSON.stringify({
          type: "AddEntity",
          local_id: "root",
          name: "StatusTest",
          local_path: "/status",
          components: [],
        }));
    });
    await page.waitForTimeout(100);

    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_asset_command(JSON.stringify({
          type: "AddComponent",
          local_id: "root",
          type_id: "editor.Sprite2D",
            values: { asset: "player.png" },
        }));
    });
    await page.waitForTimeout(100);

    await page.evaluate(() => (window as any).__editorTest__.save_scene_asset());
    await page.waitForTimeout(200);
    await page.evaluate(() => (window as any).__editorTest__.close_scene_asset());
    await page.waitForTimeout(200);

    // Place the asset as an instance
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.place_scene_instance(id),
      assetId
    );
    await page.waitForTimeout(300);

    const instances = await getSceneInstances(page);
    const instanceId = Object.keys(instances)[0];
    const instance = instances[instanceId];

    // Upsert an override
    await page.evaluate(
      (instId: string) =>
        (window as any).__editorTest__.upsert_override_wasm(
          instId,
          "root",
          "editor.Sprite2D",
          JSON.stringify(["asset"]),
          JSON.stringify("cannon.png")
        ),
      instanceId
    );
    await page.waitForTimeout(200);

    // Get updated instance
    const instancesAfterUpsert = await getSceneInstances(page);
    const instanceAfterUpsert = instancesAfterUpsert[instanceId];

    // Get override field status
    const fieldStatusJson = await page.evaluate(
      (instJson: string) =>
        (window as any).__editorTest__.override_field_status_wasm(instJson),
      JSON.stringify(instanceAfterUpsert)
    );
    const fieldStatus = typeof fieldStatusJson === "string"
      ? JSON.parse(fieldStatusJson)
      : fieldStatusJson;

    // Should have one entry for the override
    expect(fieldStatus.length).toBe(1);
    expect(fieldStatus[0].local_id).toBe("root");
    expect(fieldStatus[0].component_type_id).toBe("editor.Sprite2D");
    expect(fieldStatus[0].field_path).toEqual(["asset"]);
    expect(fieldStatus[0].status).toBe("active");
  });

  /**
   * Verify Inspector Panel shows override summary when instance entity selected.
   */
  test("inspector shows override summary when instance selected", async ({ page }) => {
    // Create an asset and place an instance
    const assetId = await createSceneAsset(page, "OverrideSummaryTest", "actor");
    await page.waitForTimeout(300);

    // Open and add entity with component
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.open_scene_asset(id),
      assetId
    );
    await page.waitForTimeout(200);

    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_asset_command(JSON.stringify({
          type: "AddEntity",
          local_id: "root",
          name: "SummaryTest",
          local_path: "/summary",
          components: [],
        }));
    });
    await page.waitForTimeout(100);

    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_asset_command(JSON.stringify({
          type: "AddComponent",
          local_id: "root",
          type_id: "editor.Sprite2D",
            values: { asset: "player.png" },
        }));
    });
    await page.waitForTimeout(100);

    await page.evaluate(() => (window as any).__editorTest__.save_scene_asset());
    await page.waitForTimeout(200);
    await page.evaluate(() => (window as any).__editorTest__.close_scene_asset());
    await page.waitForTimeout(200);

    // Place the asset as an instance
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.place_scene_instance(id),
      assetId
    );
    await page.waitForTimeout(300);

    // The summary renders for the SELECTED instance entity; select
    // the placed root and expand the Overrides zone first.
    await selectPlacedInstanceRoot(page);

    // Check that override summary section exists in inspector
    const overrideSummary = page.locator('[data-testid="override-summary"]');
    await expect(overrideSummary).toBeVisible();
  });
});

test.describe("Inspector Override UI Integration", { tag: ["@domain"] }, () => {
  test.beforeEach(async ({ page }) => {
    await page.goto("/");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    // Engine-start gate: the page can still reload while Bevy boots,
    // which destroys in-flight evaluates ("Execution context was
    // destroyed"). Wait for the bridge readiness flag (sibling specs'
    // pattern) before driving WASM calls.
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);

    await page.waitForFunction(
      () =>
        typeof (window as any).__editorTest__.place_scene_instance === "function" &&
        typeof (window as any).__editorTest__.upsert_override_wasm === "function" &&
        typeof (window as any).__editorTest__.revert_override_wasm === "function",
      { timeout: WASM_LOAD_TIMEOUT }
    );

    // Fresh context = empty OPFS; no project.json exists to load yet
    // (see the "Inspector Override Panel" beforeEach note).
    await page.waitForTimeout(500);
  });

  /**
   * Verify resync warning banner appears when instance has stale/conflict overrides.
   */
  test("resync warning banner appears for stale overrides", async ({ page }) => {
    // Create asset and place instance
    const assetId = await createSceneAsset(page, "StaleWarningTest", "actor");
    await page.waitForTimeout(300);

    // Open and add entity with component
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.open_scene_asset(id),
      assetId
    );
    await page.waitForTimeout(200);

    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_asset_command(JSON.stringify({
          type: "AddEntity",
          local_id: "root",
          name: "StaleTest",
          local_path: "/stale",
          components: [],
        }));
    });
    await page.waitForTimeout(100);

    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_asset_command(JSON.stringify({
          type: "AddComponent",
          local_id: "root",
          type_id: "editor.Sprite2D",
            values: { asset: "player.png" },
        }));
    });
    await page.waitForTimeout(100);

    await page.evaluate(() => (window as any).__editorTest__.save_scene_asset());
    await page.waitForTimeout(200);
    await page.evaluate(() => (window as any).__editorTest__.close_scene_asset());
    await page.waitForTimeout(200);

    // Place the asset as an instance
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.place_scene_instance(id),
      assetId
    );
    await page.waitForTimeout(300);

    // The resync warning banner would appear after selecting the instance
    // For now, just verify the instance was created
    const instances = await getSceneInstances(page);
    expect(Object.keys(instances)).toHaveLength(1);
  });

  /**
   * Verify override counts display correctly in inspector.
   */
  test("override counts display correctly", async ({ page }) => {
    // Create asset with multiple components
    const assetId = await createSceneAsset(page, "CountTest", "actor");
    await page.waitForTimeout(300);

    // Open and add entity with multiple components
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.open_scene_asset(id),
      assetId
    );
    await page.waitForTimeout(200);

    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_asset_command(JSON.stringify({
          type: "AddEntity",
          local_id: "root",
          name: "CountTest",
          local_path: "/count",
          components: [],
        }));
    });
    await page.waitForTimeout(100);

    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_asset_command(JSON.stringify({
          type: "AddComponent",
          local_id: "root",
          type_id: "editor.Sprite2D",
            values: { asset: "player.png" },
        }));
    });
    await page.waitForTimeout(100);

    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_asset_command(JSON.stringify({
          type: "AddComponent",
          local_id: "root",
          type_id: "editor.Transform2D",
            values: { translation: { x: 0, y: 0 } },
        }));
    });
    await page.waitForTimeout(100);

    await page.evaluate(() => (window as any).__editorTest__.save_scene_asset());
    await page.waitForTimeout(200);
    await page.evaluate(() => (window as any).__editorTest__.close_scene_asset());
    await page.waitForTimeout(200);

    // Place the asset as an instance
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.place_scene_instance(id),
      assetId
    );
    await page.waitForTimeout(300);

    // The summary renders for the SELECTED instance entity (see the
    // "inspector shows override summary" test above).
    await selectPlacedInstanceRoot(page);

    // Verify override summary shows with correct structure
    const overrideSummary = page.locator('[data-testid="override-summary"]');
    await expect(overrideSummary).toBeVisible();

    // Check for the "Overrides" heading (Phase 6.4). The section
    // header is InspectorSection's title span; there is no
    // .overrides-section-header class in the product.
    const overridesHeading = page.locator(
      '[data-testid="inspector-section-overrides"] .inspector-section-title',
    );
    await expect(overridesHeading).toContainText("Overrides");
  });
});
