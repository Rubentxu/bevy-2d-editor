import { test, expect, Page } from "@playwright/test";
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
 * Playwright E2E tests for Scene Instance Placement.
 *
 * Coverage: S1, S2, S3, S4, S5, S6, S11, S12, S15, S16, S17 + E5, E8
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
 * Give a freshly created Scene Asset one entity and save it, so it can
 * be placed. `place_scene_instance` rejects zero-entity assets by
 * design (see S12); the seed save bumps the asset to version 2.
 */
async function seedAssetWithEntity(
  page: Page,
  assetId: string,
  components: Array<{ type_id: string; values: unknown }> = [],
): Promise<void> {
  await page.evaluate(
    (id: string) => (window as any).__editorTest__.open_scene_asset(id),
    assetId,
  );
  await page.waitForTimeout(200);
  await page.evaluate(
    (cmd: string) => (window as any).__editorTest__.dispatch_asset_command(cmd),
    JSON.stringify({
      type: "AddEntity",
      local_id: "root",
      name: "Root",
      local_path: "/root",
      components,
    }),
  );
  await page.waitForTimeout(100);
  await page.evaluate(() => (window as any).__editorTest__.save_scene_asset());
  await page.waitForTimeout(200);
  await page.evaluate(() => (window as any).__editorTest__.close_scene_asset());
  await page.waitForTimeout(200);
}

test.describe("Scene Instance Placement", { tag: ["@domain"] }, () => {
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

    // Wait for instance bindings to be available
    await page.waitForFunction(
      () =>
        typeof (window as any).__editorTest__.place_scene_instance === "function" &&
        typeof (window as any).__editorTest__.remove_scene_instance === "function" &&
        typeof (window as any).__editorTest__.get_scene_instances === "function" &&
        typeof (window as any).__editorTest__.replace_scene_instance_asset === "function",
      { timeout: WASM_LOAD_TIMEOUT }
    );

    // Clean state: fresh browser context per test (empty OPFS), so
    // no project.json exists to load yet — tests create their own
    // assets via createSceneAsset (ADR-0019 bootstraps project.json).
    // A bare load_project() here throws "project.json not found".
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
   * S1 — Place a Scene Asset creates a new Scene Instance
   * GIVEN a Scene Asset exists in the catalog
   * WHEN the user places the asset in the scene
   * THEN a new Scene Instance appears in get_scene_instances().
   */
  test("S1: place asset creates new instance", async ({ page }) => {
    // Create a Scene Asset first
    const assetId = await createSceneAsset(page, "TestAsset", "actor");
    await page.waitForTimeout(300);
    await seedAssetWithEntity(page, assetId);

    // Place the asset as an instance
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.place_scene_instance(id),
      assetId
    );
    await page.waitForTimeout(300);

    // Verify instance was created
    const instances = await getSceneInstances(page);
    expect(Object.keys(instances)).toHaveLength(1);

    const instance = Object.values(instances)[0] as any;
    expect(instance.asset_ref).toContain("testasset");
    // Version 2: the entity seed above saves the asset once (v1 -> v2).
    expect(instance.asset_version_seen).toBe(2);
  });

  /**
   * S2 — Placement mints id_map entries with namespaced format inst_<iid>_<lid>
   * GIVEN a Scene Asset with an entity
   * WHEN the asset is placed as an instance
   * THEN the id_map contains entries with inst_<iid>_<lid> format.
   */
  test("S2: id_map uses inst_<iid>_<lid> format", async ({ page }) => {
    // Create asset with entity
    const assetId = await createSceneAsset(page, "Player", "actor");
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
          local_id: "e1",
          name: "PlayerEntity",
          local_path: "/player",
          components: [],
        }));
    });
    await page.waitForTimeout(200);
    await page.evaluate(() => (window as any).__editorTest__.save_scene_asset());
    await page.waitForTimeout(200);
    await page.evaluate(() => (window as any).__editorTest__.close_scene_asset());
    await page.waitForTimeout(200);

    // Place the asset
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.place_scene_instance(id),
      assetId
    );
    await page.waitForTimeout(300);

    // Verify id_map format
    const instances = await getSceneInstances(page);
    const instance = Object.values(instances)[0] as any;

    // id_map keys are local_ids, values are stable_ids with inst_ prefix
    for (const [localId, stableId] of Object.entries(instance.id_map)) {
      expect(stableId).toMatch(/^inst_[a-f0-9]+_e1$/);
    }
  });

  /**
   * S3 — Remove Instance removes the instance from the scene
   * GIVEN a Scene Instance exists
   * WHEN remove_scene_instance is called
   * THEN the instance is no longer in get_scene_instances().
   */
  test("S3: remove instance removes it from scene", async ({ page }) => {
    // Create and place asset
    const assetId = await createSceneAsset(page, "Removable", "actor");
    await page.waitForTimeout(300);
    await seedAssetWithEntity(page, assetId);

    await page.evaluate(
      (id: string) => (window as any).__editorTest__.place_scene_instance(id),
      assetId
    );
    await page.waitForTimeout(300);

    // Get instance ID
    const instancesBefore = await getSceneInstances(page);
    const instanceId = Object.keys(instancesBefore)[0];

    // Remove the instance
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.remove_scene_instance(id),
      instanceId
    );
    await page.waitForTimeout(300);

    // Verify instance is gone
    const instancesAfter = await getSceneInstances(page);
    expect(Object.keys(instancesAfter)).toHaveLength(0);
  });

  /**
   * S4 — Replace Instance Asset swaps the underlying asset
   * GIVEN a Scene Instance pointing to Asset A
   * WHEN replace_scene_instance_asset is called with Asset B
   * THEN the instance now points to Asset B.
   */
  test("S4: replace instance asset changes reference", async ({ page }) => {
    // Create two assets
    const assetA = await createSceneAsset(page, "AssetA", "actor");
    const assetB = await createSceneAsset(page, "AssetB", "actor");
    await page.waitForTimeout(300);
    await seedAssetWithEntity(page, assetA);
    await seedAssetWithEntity(page, assetB);

    // Place asset A
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.place_scene_instance(id),
      assetA
    );
    await page.waitForTimeout(300);

    // Get instance ID
    const instancesBefore = await getSceneInstances(page);
    const instanceId = Object.keys(instancesBefore)[0];
    const instanceBefore = instancesBefore[instanceId] as any;
    expect(instanceBefore.asset_ref).toContain("asseta");

    // Replace with asset B
    await page.evaluate(
      ({ instanceId, newAssetId }: { instanceId: string; newAssetId: string }) =>
        (window as any).__editorTest__.replace_scene_instance_asset(instanceId, newAssetId),
      { instanceId, newAssetId: assetB }
    );
    await page.waitForTimeout(300);

    // Verify instance now points to B
    const instancesAfter = await getSceneInstances(page);
    const instanceAfter = instancesAfter[instanceId] as any;
    expect(instanceAfter.asset_ref).toContain("assetb");
  });

  /**
   * S5 — Multi-root asset placement is rejected
   * GIVEN a Scene Asset with multiple root entities
   * WHEN place_scene_instance is called
   * THEN an error is returned (not empty instances array).
   */
  test("S5: multi-root asset rejected", async ({ page }) => {
    // Create multi-root asset by adding two entities without parent relationship
    const assetId = await createSceneAsset(page, "MultiRoot", "actor");
    await page.waitForTimeout(300);

    await page.evaluate(
      (id: string) => (window as any).__editorTest__.open_scene_asset(id),
      assetId
    );
    await page.waitForTimeout(200);

    // Add two entities (no parent = two roots)
    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_asset_command(JSON.stringify({
          type: "AddEntity",
          local_id: "root1",
          name: "Root1",
          local_path: "/root1",
          components: [],
        }));
    });
    await page.waitForTimeout(100);

    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_asset_command(JSON.stringify({
          type: "AddEntity",
          local_id: "root2",
          name: "Root2",
          local_path: "/root2",
          components: [],
        }));
    });
    await page.waitForTimeout(200);
    await page.evaluate(() => (window as any).__editorTest__.save_scene_asset());
    await page.waitForTimeout(200);
    await page.evaluate(() => (window as any).__editorTest__.close_scene_asset());
    await page.waitForTimeout(200);

    // Try to place multi-root asset - should error
    let errorMessage = "";
    try {
      await page.evaluate(
        (id: string) => (window as any).__editorTest__.place_scene_instance(id),
        assetId
      );
    } catch (e: any) {
      errorMessage = e.message;
    }

    expect(errorMessage).toMatch(/multiple roots/i);
  });

  /**
   * S6 — Save/load preserves instances
   * GIVEN a scene with instances
   * WHEN the scene is saved and reloaded
   * THEN the instances are preserved.
   */
  test("S6: save/load preserves instances", async ({ page }) => {
    // Create asset and place instance
    const assetId = await createSceneAsset(page, "Persistable", "actor");
    await page.waitForTimeout(300);
    await seedAssetWithEntity(page, assetId);

    await page.evaluate(
      (id: string) => (window as any).__editorTest__.place_scene_instance(id),
      assetId
    );
    await page.waitForTimeout(300);

    // Save scene
    await page.evaluate(() => (window as any).__editorTest__.save_scene("TestScene"));
    await page.waitForTimeout(300);

    // Clear instances by placing and removing something else
    const instancesBefore = await getSceneInstances(page);
    const instanceId = Object.keys(instancesBefore)[0];
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.remove_scene_instance(id),
      instanceId
    );
    await page.waitForTimeout(300);

    // Verify cleared
    const instancesCleared = await getSceneInstances(page);
    expect(Object.keys(instancesCleared)).toHaveLength(0);

    // Load the saved scene
    await page.evaluate(() => (window as any).__editorTest__.load_scene("TestScene"));
    await page.waitForTimeout(500);

    // Verify instance restored
    const instancesRestored = await getSceneInstances(page);
    expect(Object.keys(instancesRestored)).toHaveLength(1);

    const restored = Object.values(instancesRestored)[0] as any;
    expect(restored.asset_ref).toContain("persistable");
  });

  /**
   * S11 — Place with translation override
   * GIVEN a Scene Asset
   * WHEN place_scene_instance is called with translation
   * THEN the instance has an override for Transform2D.translation.
   */
  test("S11: place with translation creates override", async ({ page }) => {
    const assetId = await createSceneAsset(page, "Translatable", "actor");
    await page.waitForTimeout(300);
    // The translation override targets Transform2D.translation, so the
    // seeded root carries a Transform2D component.
    await seedAssetWithEntity(page, assetId, [
      {
        type_id: "editor.Transform2D",
        values: { translation: { x: 0, y: 0 } },
      },
    ]);

    // Place with translation
    await page.evaluate(
      (id: string) =>
        (window as any).__editorTest__.place_scene_instance(id, JSON.stringify({ x: 100, y: 200 })),
      assetId
    );
    await page.waitForTimeout(300);

    const instances = await getSceneInstances(page);
    const instance = Object.values(instances)[0] as any;

    // Placement translation is occurrence-owned data, NOT a
    // ComponentOverride: place_scene_instance stores it in
    // instance_components (lib.rs Step 6) and leaves
    // component_overrides empty by design.
    expect(instance.component_overrides ?? []).toHaveLength(0);
    const placed = (instance.instance_components ?? []).filter(
      (c: any) => c.type_id === "editor.Transform2D",
    );
    expect(placed).toHaveLength(1);
    expect(placed[0].values.translation).toEqual({ x: 100, y: 200 });
  });

  /**
   * S12 — Empty asset placement is rejected
   * GIVEN a Scene Asset with no entities
   * WHEN place_scene_instance is called
   * THEN an error is returned.
   */
  test("S12: empty asset rejected", async ({ page }) => {
    // Create empty asset (no entities)
    const assetId = await createSceneAsset(page, "EmptyAsset", "actor");
    await page.waitForTimeout(300);

    // Try to place empty asset - should error
    let errorMessage = "";
    try {
      await page.evaluate(
        (id: string) => (window as any).__editorTest__.place_scene_instance(id),
        assetId
      );
    } catch (e: any) {
      errorMessage = e.message;
    }

    expect(errorMessage).toMatch(/empty/i);
  });

  /**
   * E5 — Two instances are distinct (different id_map namespaces)
   * GIVEN a Scene Asset
   * WHEN two instances are placed
   * THEN each has its own distinct id_map namespace.
   */
  test("E5: two instances have distinct id_maps", async ({ page }) => {
    const assetId = await createSceneAsset(page, "SharedAsset", "actor");
    await page.waitForTimeout(300);
    await seedAssetWithEntity(page, assetId);

    // Place two instances
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.place_scene_instance(id),
      assetId
    );
    await page.waitForTimeout(200);
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.place_scene_instance(id),
      assetId
    );
    await page.waitForTimeout(300);

    const instances = await getSceneInstances(page);
    expect(Object.keys(instances)).toHaveLength(2);

    const instanceIds = Object.keys(instances);
    const idMaps = Object.values(instances).map((i: any) => i.id_map);

    // Each id_map should have different stable_id values (different instance namespaces)
    const stableIds0 = Object.values(idMaps[0]);
    const stableIds1 = Object.values(idMaps[1]);

    // The stable IDs should be different because they have different instance IDs
    expect(stableIds0[0]).not.toEqual(stableIds1[0]);

    // Each stable ID should start with its own instance ID prefix
    expect(stableIds0[0]).toMatch(new RegExp(`^${instanceIds[0]}_`));
    expect(stableIds1[0]).toMatch(new RegExp(`^${instanceIds[1]}_`));
  });

  /**
   * E8 — Instances are isolated from each other
   * GIVEN a scene with multiple instances
   * WHEN one instance is modified
   * THEN other instances are not affected.
   */
  test("E8: instances are isolated", async ({ page }) => {
    const assetA = await createSceneAsset(page, "AssetA", "actor");
    const assetB = await createSceneAsset(page, "AssetB", "actor");
    await page.waitForTimeout(300);
    await seedAssetWithEntity(page, assetA);
    await seedAssetWithEntity(page, assetB);

    // Place both
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.place_scene_instance(id),
      assetA
    );
    await page.waitForTimeout(200);
    await page.evaluate(
      (id: string) => (window as any).__editorTest__.place_scene_instance(id),
      assetB
    );
    await page.waitForTimeout(300);

    const instances = await getSceneInstances(page);
    const instanceA = Object.values(instances).find(
      (i: any) => i.asset_ref.includes("asseta")
    ) as any;
    const instanceB = Object.values(instances).find(
      (i: any) => i.asset_ref.includes("assetb")
    ) as any;

    // Replace asset A with asset B
    await page.evaluate(
      ({ instanceId, newAssetId }: { instanceId: string; newAssetId: string }) =>
        (window as any).__editorTest__.replace_scene_instance_asset(instanceId, newAssetId),
      { instanceId: instanceA.instance_id, newAssetId: assetB }
    );
    await page.waitForTimeout(300);

    // Verify A changed but B did not
    const instancesAfter = await getSceneInstances(page);
    const updatedA = instancesAfter[instanceA.instance_id] as any;
    const unchangedB = instancesAfter[instanceB.instance_id] as any;

    // A now points to B
    expect(updatedA.asset_ref).toContain("assetb");

    // B still points to B
    expect(unchangedB.asset_ref).toContain("assetb");
  });
});

test.describe("Scene Instance UI Integration", () => {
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
        typeof (window as any).__editorTest__.remove_scene_instance === "function" &&
        typeof (window as any).__editorTest__.get_scene_instances === "function",
      { timeout: WASM_LOAD_TIMEOUT }
    );

    await page.waitForTimeout(500);
  });

  /**
   * Verify Inspector Panel shows instance list when instances exist.
   */
  test("inspector shows instance list when instances exist", async ({ page }) => {
    // Create asset and place instance
    const assetId = await createSceneAsset(page, "InspectorTest", "actor");
    await page.waitForTimeout(300);

    await page.evaluate(
      (id: string) => (window as any).__editorTest__.place_scene_instance(id),
      assetId
    );
    await page.waitForTimeout(300);

    // Check that instance list exists in inspector
    const instanceList = page.locator('[data-testid="instance-list"]');
    await expect(instanceList).toBeVisible();

    // Should show at least one instance row
    const instanceRows = page.locator(".instance-row");
    await expect(instanceRows).toHaveCount(1);
  });

  /**
   * Verify Place Instance button appears in Project Asset Browser.
   */
  test("place instance button appears in asset browser", async ({ page }) => {
    // Create an asset
    const assetId = await createSceneAsset(page, "ButtonTest", "actor");
    await page.waitForTimeout(300);

    // The place instance button should be visible in the asset browser
    // (Asset browser is shown in asset-authoring mode)
    const placeBtn = page.locator('[data-testid="asset-place-btn"]').first();
    await expect(placeBtn).toBeVisible();
    await expect(placeBtn).toContainText("Place Instance");
  });

  /**
   * Verify hierarchy badge for instance child entities.
   */
  test("hierarchy shows instance badge for inst_ prefixed entities", async ({ page }) => {
    // Create asset and place instance
    const assetId = await createSceneAsset(page, "BadgeTest", "actor");
    await page.waitForTimeout(300);

    await page.evaluate(
      (id: string) => (window as any).__editorTest__.place_scene_instance(id),
      assetId
    );
    await page.waitForTimeout(300);

    // After placing a scene instance (setup above), badge should exist
    const instanceBadge = page.locator(".scene-instance-badge").first();
    await page.waitForTimeout(300);

    await page.evaluate(
      (id: string) => (window as any).__editorTest__.place_scene_instance(id),
      assetId
    );
    await page.waitForTimeout(300);

    // After placing instance, badge should be visible (> 0)
    const badgeCount = await page.locator(".scene-instance-badge").count();
    expect(badgeCount).toBeGreaterThan(0);
  });
});

test.describe("S21 — Terminology Guard (Scene Instances)", () => {
  test("no forbidden terminology in instance UI text", async ({ page }) => {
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
      () => typeof (window as any).__editorTest__.place_scene_instance === "function",
      { timeout: WASM_LOAD_TIMEOUT }
    );

    // Create an asset to populate the UI
    await page.evaluate(() => {
      (window as any).__editorTest__.create_scene_asset("TermTest", "actor");
    });
    await page.waitForTimeout(300);

    // Scan DOM for forbidden terms
    const forbiddenTerms = await page.evaluate(() => {
      const forbidden = /prefab|EntityTemplate|Entity Template|template|blueprint|archetype/gi;
      const bodyText = document.body.innerText;
      const matches = bodyText.match(forbidden);
      return matches ? [...new Set(matches)] : [];
    });

    expect(forbiddenTerms).toHaveLength(0);
  });
});
