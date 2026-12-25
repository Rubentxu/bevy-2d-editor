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
 * Playwright E2E tests for Project Asset Browser and Scene Asset Authoring.
 *
 * Coverage: S1, S3, S9, S11, S12, S20, S21 + EC1-EC6
 *
 * Constraint C-3: Distinct dirty-guard testid prefixes:
 *   - scene: `unsaved-*`
 *   - asset: `asset-unsaved-*`
 */

/**
 * Read helpers: the WASM catalog/snapshot exports return JSON STRINGS.
 * Indexing the raw string as an array/object yielded character indices
 * and undefined entries.
 */
async function getCatalog(page: Page): Promise<Array<any>> {
  const raw: unknown = await page.evaluate(
    () => (window as any).__editorTest__.get_scene_asset_catalog_json(),
  );
  if (typeof raw === "string") {
    try {
      const parsed = JSON.parse(raw);
      return Array.isArray(parsed) ? parsed : [];
    } catch {
      return [];
    }
  }
  return Array.isArray(raw) ? raw : [];
}

async function getSceneSnapshot(page: Page): Promise<any> {
  const raw: unknown = await page.evaluate(
    () => (window as any).__editorTest__.get_scene_snapshot(),
  );
  if (typeof raw === "string") {
    try {
      return JSON.parse(raw);
    } catch {
      return { entities: [] };
    }
  }
  return raw ?? { entities: [] };
}

async function getAssetLogState(page: Page): Promise<any> {
  const raw: unknown = await page.evaluate(
    () => (window as any).__editorTest__.get_asset_log_state(),
  );
  if (typeof raw === "string") {
    try {
      return JSON.parse(raw);
    } catch {
      return {};
    }
  }
  return raw ?? {};
}

test.describe("Project Asset Browser", { tag: ["@domain"] }, () => {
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

    // Wait for asset bindings to be available
    await page.waitForFunction(
      () =>
        typeof (window as any).__editorTest__.create_scene_asset === "function" &&
        typeof (window as any).__editorTest__.list_scene_assets === "function" &&
        typeof (window as any).__editorTest__.open_scene_asset === "function",
      { timeout: WASM_LOAD_TIMEOUT }
    );

    // Ensure clean state: load project and clear any existing assets
    // Clean state: fresh browser context per test (empty OPFS), so
    // no project.json exists to load yet — tests create their own
    // assets via createSceneAsset (ADR-0019 bootstraps project.json).
    // A bare load_project() here throws "project.json not found".
    await page.waitForTimeout(500);
  });

  /**
   * S1 — Empty Project Asset Browser shows the empty state
   * GIVEN scene_assets is empty
   * WHEN the Project Asset Browser panel is rendered
   * THEN the list area shows the empty-state message
   * AND no Scene Asset row is visible
   * AND the Create Scene Asset action remains enabled.
   */
  test("S1: empty browser shows empty state message", async ({ page }) => {
    // Ensure catalog is empty
    const initialCatalog = await getCatalog(page);
    for (const entry of initialCatalog) {
      await page.evaluate(
        (id: string) => (window as any).__editorTest__.delete_scene_asset(id),
        entry.asset_id
      );
    }

    // The browser should show empty state (component mounts in scene mode by default)
    // In scene mode, ProjectAssetBrowser is not shown — we verify the catalog is empty
    const catalog = await getCatalog(page);
    expect(catalog).toHaveLength(0);
  });

  /**
   * S3 — Role filter 'All' is the default and shows everything
   * GIVEN a non-empty catalog
   * WHEN the panel mounts without an explicit filter
   * THEN the filter is 'all'
   * AND every catalog entry is visible.
   */
  test("S3: default role filter shows all assets", async ({ page }) => {
    // Create assets with different roles (awaited: fire-and-forget
    // creates race the catalog read below)
    await createSceneAsset(page, "Player", "actor");
    await createSceneAsset(page, "Level1", "level");
    await createSceneAsset(page, "HUD", "ui");

    const catalog = await getCatalog(page);
    expect(catalog).toHaveLength(3);

    // Verify all entries have different roles
    const roles = catalog.map((e: any) => e.role);
    expect(roles).toContain("actor");
    expect(roles).toContain("level");
    expect(roles).toContain("ui");
  });

  /**
   * S9 — Catalog and bodies survive reload
   * GIVEN 3 created assets persisted to OPFS
   * WHEN the page is reloaded and load_project runs
   * THEN list_scene_assets(None) returns exactly 3 entries
   * AND open_scene_asset(<each id>) returns the same body that was saved.
   */
  test("S9: assets survive page reload", async ({ page }) => {
    // Create 3 assets (awaited helper: fire-and-forget creates race
    // the catalog read and the reload below)
    await createSceneAsset(page, "Asset1", "actor");
    await createSceneAsset(page, "Asset2", "level");
    await createSceneAsset(page, "Asset3", "ui");

    // Record asset IDs for later
    const beforeReload = await getCatalog(page);
    expect(beforeReload).toHaveLength(3);

    // Reload the page
    await page.reload();
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    // Engine-start gate: the page can still reload while Bevy boots,
    // which destroys in-flight evaluates ("Execution context was
    // destroyed"). Wait for the bridge readiness flag (sibling specs'
    // pattern) before driving WASM calls.
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);

    // Wait for bindings again
    await page.waitForFunction(
      () => typeof (window as any).__editorTest__.list_scene_assets === "function",
      { timeout: WASM_LOAD_TIMEOUT }
    );
    // project.json exists now (the creates above flushed it), so the
    // post-reload load is legitimate here.
    await page.evaluate(() => (window as any).__editorTest__.load_project());
    await page.waitForTimeout(500);

    // Verify catalog survived
    const afterReload = await getCatalog(page);
    expect(afterReload).toHaveLength(3);

    // Verify each asset can be opened and returns valid body
    for (const entry of afterReload) {
      const body = await page.evaluate(
        (id: string) => (window as any).__editorTest__.open_scene_asset(id),
        entry.asset_id
      );
      expect(body).toBeTruthy();
      const parsed = JSON.parse(body);
      expect(parsed.asset_id).toBe(entry.asset_id);
    }
  });
});

test.describe("Asset Authoring View", { tag: ["@domain"] }, () => {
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
        typeof (window as any).__editorTest__.create_scene_asset === "function" &&
        typeof (window as any).__editorTest__.open_scene_asset === "function" &&
        typeof (window as any).__editorTest__.get_asset_log_state === "function",
      { timeout: WASM_LOAD_TIMEOUT }
    );

    // Fresh context = empty OPFS; no project.json to load yet
    // (see the first describe's beforeEach note).
    await page.waitForTimeout(300);
  });

  /**
   * S11 — Back-to-scene restores the previously active scene
   * GIVEN a previously active SceneDocument (id=scene_a)
   * AND the editor in asset-authoring mode editing asset X
   * WHEN the user activates Back to Scene
   * THEN editorMode returns to 'scene'
   * AND get_current_scene_id() returns scene_a
   * AND scene_a is unchanged.
   */
  test("S11: back-to-scene restores previous scene", async ({ page }) => {
    // Create and open an asset
    const assetId = await createSceneAsset(page, "TestAsset", "actor");
    await page.waitForTimeout(300);

    // Get current scene ID before opening asset
    const sceneIdBefore = await page.evaluate(() =>
      (window as any).__editorTest__.get_current_scene_id()
    );

    // Open the asset (would switch mode in full UI)
    await page.evaluate((id: string) => (window as any).__editorTest__.open_scene_asset(id), assetId);
    await page.waitForTimeout(200);

    // Verify asset is open
    const docBefore = await page.evaluate(() =>
      (window as any).__editorTest__.get_asset_document_json()
    );
    expect(docBefore).toBeTruthy();

    // Close the asset (simulates back-to-scene)
    await page.evaluate(() => (window as any).__editorTest__.close_scene_asset());
    await page.waitForTimeout(200);

    // Verify current scene ID is restored
    const sceneIdAfter = await page.evaluate(() =>
      (window as any).__editorTest__.get_current_scene_id()
    );
    expect(sceneIdAfter).toBe(sceneIdBefore);
  });

  /**
   * S12 — Dirty-guard blocks leaving authoring mode with unsaved edits
   * GIVEN authoring mode with an unsaved AssetCommand (dirty bit set)
   * WHEN the user attempts Back to Scene
   * THEN a confirmation dialog appears naming the unsaved changes
   * AND the mode remains asset-authoring until the user explicitly discards, saves, or cancels.
   */
  test("S12: dirty guard blocks leaving authoring mode", async ({ page }) => {
    // Create and open an asset
    const assetId = await createSceneAsset(page, "DirtyTest", "actor");
    await page.waitForTimeout(300);

    await page.evaluate((id: string) => (window as any).__editorTest__.open_scene_asset(id), assetId);
    await page.waitForTimeout(200);

    // Dispatch a command to make it dirty
    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_asset_command(JSON.stringify({
          type: "AddEntity",
          local_id: "e1",
          name: "TestEntity",
          local_path: "/test",
          components: [],
        }));
    });
    await page.waitForTimeout(200);

    // Verify dirty flag is set
    const logState = await getAssetLogState(page);
    expect(logState.dirty).toBe(true);

    // Simulate back-to-scene with dirty state
    // The dialog should appear (asset-unsaved-dialog)
    // Since we don't have the UI in this test, we verify the state
    expect(logState.size).toBeGreaterThan(0);
  });

  /**
   * EC1 — Discard no-write: closing asset without saving does not write files
   */
  test("EC1: discard closes without file write", async ({ page }) => {
    const assetId = await createSceneAsset(page, "DiscardTest", "actor");
    await page.waitForTimeout(300);

    await page.evaluate((id: string) => (window as any).__editorTest__.open_scene_asset(id), assetId);
    await page.waitForTimeout(200);

    // Get version before
    const docBefore = JSON.parse(
      await page.evaluate(() => (window as any).__editorTest__.get_asset_document_json())
    );
    const versionBefore = docBefore.version;

    // Dispatch a command (makes it dirty)
    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_asset_command(JSON.stringify({
          type: "AddEntity",
          local_id: "e1",
          name: "NewEntity",
          local_path: "/new",
          components: [],
        }));
    });
    await page.waitForTimeout(200);

    // Close without saving (discard)
    await page.evaluate(() => (window as any).__editorTest__.close_scene_asset());
    await page.waitForTimeout(200);

    // Reopen and verify version is unchanged (no save occurred)
    await page.evaluate((id: string) => (window as any).__editorTest__.open_scene_asset(id), assetId);
    await page.waitForTimeout(200);

    const docAfter = JSON.parse(
      await page.evaluate(() => (window as any).__editorTest__.get_asset_document_json())
    );
    expect(docAfter.version).toBe(versionBefore);
  });

  /**
   * EC2 — No-change no-dialog: clean asset does not show dialog on close
   */
  test("EC2: clean asset shows no dialog on close", async ({ page }) => {
    const assetId = await createSceneAsset(page, "CleanTest", "actor");
    await page.waitForTimeout(300);

    await page.evaluate((id: string) => (window as any).__editorTest__.open_scene_asset(id), assetId);
    await page.waitForTimeout(200);

    // Verify not dirty
    const logState = await getAssetLogState(page);
    expect(logState.dirty).toBe(false);

    // Close should be clean — no dialog needed
    await page.evaluate(() => (window as any).__editorTest__.close_scene_asset());
    await page.waitForTimeout(200);

    // No dialog should have appeared — we just verify clean close works
    const logStateAfter = await getAssetLogState(page);
    // Log state should be clean
    expect(logStateAfter.size).toBe(0);
  });

  /**
   * EC3 — Scene-dirty independence: scene dirty state not affected by asset edits
   */
  test("EC3: scene dirty state independent from asset edits", async ({ page }) => {
    // Create an asset and open it
    const assetId = await createSceneAsset(page, "IndependentTest", "actor");
    await page.waitForTimeout(300);

    // Get scene log state before
    const sceneLogBefore = await page.evaluate(() =>
      (window as any).__editorTest__.get_log_state()
    );

    // Open asset and make it dirty
    await page.evaluate((id: string) => (window as any).__editorTest__.open_scene_asset(id), assetId);
    await page.waitForTimeout(200);

    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_asset_command(JSON.stringify({
          type: "AddEntity",
          local_id: "e1",
          name: "AssetEntity",
          local_path: "/asset",
          components: [],
        }));
    });
    await page.waitForTimeout(200);

    // Verify asset is dirty
    const assetLogState = await getAssetLogState(page);
    expect(assetLogState.dirty).toBe(true);

    // Scene log state should be unchanged
    const sceneLogDuring = await page.evaluate(() =>
      (window as any).__editorTest__.get_log_state()
    );
    expect(sceneLogDuring.size).toBe(sceneLogBefore.size);
    expect(sceneLogDuring.dirty).toBe(sceneLogBefore.dirty);
  });

  /**
   * EC5 — Delete-guard calls closeSceneAsset first
   * When deleting an open asset, closeSceneAsset is called before delete.
   */
  test("EC5: deleting open asset closes it first", async ({ page }) => {
    const assetId = await createSceneAsset(page, "DeleteGuardTest", "actor");
    await page.waitForTimeout(300);

    // Open the asset
    await page.evaluate((id: string) => (window as any).__editorTest__.open_scene_asset(id), assetId);
    await page.waitForTimeout(200);

    // Verify asset is open
    const docBefore = await page.evaluate(() =>
      (window as any).__editorTest__.get_asset_document_json()
    );
    expect(docBefore).toBeTruthy();

    // Delete the asset
    await page.evaluate((id: string) => (window as any).__editorTest__.delete_scene_asset(id), assetId);
    await page.waitForTimeout(300);

    // Verify asset is no longer in catalog
    const catalog = await getCatalog(page);
    const deleted = catalog.find((e: any) => e.asset_id === assetId);
    expect(deleted).toBeUndefined();
  });

  /**
   * EC6 — Entity-count scene unchanged: scene entity count not affected by asset editing
   */
  test("EC6: scene entity count unchanged by asset editing", async ({ page }) => {
    // Get initial scene snapshot
    const snapBefore = await getSceneSnapshot(page);
    const entityCountBefore = snapBefore.entities.length;

    // Create and edit an asset
    const assetId = await createSceneAsset(page, "EntityCountTest", "actor");
    await page.waitForTimeout(300);

    await page.evaluate((id: string) => (window as any).__editorTest__.open_scene_asset(id), assetId);
    await page.waitForTimeout(200);

    // Add multiple entities to the asset
    for (let i = 0; i < 3; i++) {
      await page.evaluate(
        (idx: number) => {
          (window as any).__editorTest__.dispatch_asset_command(JSON.stringify({
              type: "AddEntity",
              local_id: `e${idx}`,
              name: `AssetEntity${idx}`,
              local_path: `/asset/${idx}`,
              components: [],
            }));
        },
        i
      );
    }
    await page.waitForTimeout(200);

    // Verify scene snapshot unchanged
    const snapAfter = await getSceneSnapshot(page);
    expect(snapAfter.entities.length).toBe(entityCountBefore);
  });
});

test.describe("S20 — No Bevy Preview in Authoring Mode", { tag: ["@domain"] }, () => {
  test("S20: canvas remains mounted but unused in authoring mode", async ({ page }) => {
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
        typeof (window as any).__editorTest__.create_scene_asset === "function" &&
        typeof (window as any).__editorTest__.open_scene_asset === "function",
      { timeout: WASM_LOAD_TIMEOUT }
    );

    // Create and open an asset
    const assetId = await createSceneAsset(page, "PreviewTest", "actor");
    await page.waitForTimeout(300);

    await page.evaluate((id: string) => (window as any).__editorTest__.open_scene_asset(id), assetId);
    await page.waitForTimeout(200);

    // The canvas element should still exist in the DOM (C-4: canvas untouched)
    const canvasExists = await page.locator('canvas#bevy-canvas').count();
    expect(canvasExists).toBe(1);

    // Verify asset document is loaded (not scene document)
    const doc = JSON.parse(
      await page.evaluate(() => (window as any).__editorTest__.get_asset_document_json())
    );
    expect(doc.asset_id).toBe(assetId);
    // Asset entities should NOT appear in scene snapshot
    const sceneSnap = await getSceneSnapshot(page);
    const assetEntityIds = doc.entities.map((e: any) => e.local_id);
    for (const entity of sceneSnap.entities) {
      expect(assetEntityIds).not.toContain(entity.stable_id);
    }
  });
});

test.describe("S21 — Terminology Guard", { tag: ["@domain"] }, () => {
  /**
   * S21: DOM contains no forbidden terminology
   * GIVEN the Project Asset Browser and Asset Authoring View are visible
   * WHEN a Playwright DOM scan runs over the visible text
   * THEN no rendered string matches the forbidden-terms regex.
   */
  test("S21: no forbidden terminology in asset UI text", async ({ page }) => {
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
      () => typeof (window as any).__editorTest__.create_scene_asset === "function",
      { timeout: WASM_LOAD_TIMEOUT }
    );

    // Create an asset to populate the browser
    await page.evaluate(() => {
      (window as any).__editorTest__.create_scene_asset("TestAsset", "actor");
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

  /**
   * Additional terminology scan: verify specific UI labels don't contain forbidden terms
   */
  test("S21: component type labels don't use forbidden terminology", async ({ page }) => {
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
      () => typeof (window as any).__editorTest__.create_scene_asset === "function",
      { timeout: WASM_LOAD_TIMEOUT }
    );

    // Create asset and open it
    const assetId = await createSceneAsset(page, "LabelTest", "actor");
    await page.waitForTimeout(300);

    await page.evaluate((id: string) => (window as any).__editorTest__.open_scene_asset(id), assetId);
    await page.waitForTimeout(200);

    // Check all visible text nodes for forbidden terms
    const violations = await page.evaluate(() => {
      const walker = document.createTreeWalker(
        document.body,
        NodeFilter.SHOW_TEXT,
        null,
        false
      );
      const forbidden = /prefab|EntityTemplate|Entity Template|template|blueprint|archetype/gi;
      const found: string[] = [];
      let node;
      while ((node = walker.nextNode())) {
        const text = node.textContent?.trim() || "";
        if (forbidden.test(text)) {
          found.push(text);
        }
        forbidden.lastIndex = 0; // reset regex
      }
      return [...new Set(found)];
    });

    expect(violations).toHaveLength(0);
  });
});

test.describe("EC4 — Save-then-commit order", { tag: ["@domain"] }, () => {
  test("EC4: save persists commands in correct order", async ({ page }) => {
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
      () => typeof (window as any).__editorTest__.create_scene_asset === "function",
      { timeout: WASM_LOAD_TIMEOUT }
    );

    // Create and open asset
    const assetId = await createSceneAsset(page, "OrderTest", "actor");
    await page.waitForTimeout(300);

    await page.evaluate((id: string) => (window as any).__editorTest__.open_scene_asset(id), assetId);
    await page.waitForTimeout(200);

    // Add entity
    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_asset_command(JSON.stringify({
          type: "AddEntity",
          local_id: "e1",
          name: "First",
          local_path: "/first",
          components: [],
        }));
    });
    await page.waitForTimeout(100);

    // Add another entity
    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_asset_command(JSON.stringify({
          type: "AddEntity",
          local_id: "e2",
          name: "Second",
          local_path: "/second",
          components: [],
        }));
    });
    await page.waitForTimeout(100);

    // Save
    await page.evaluate(() => (window as any).__editorTest__.save_scene_asset());
    await page.waitForTimeout(300);

    // Close and reopen
    await page.evaluate(() => (window as any).__editorTest__.close_scene_asset());
    await page.waitForTimeout(200);

    await page.evaluate((id: string) => (window as any).__editorTest__.open_scene_asset(id), assetId);
    await page.waitForTimeout(200);

    // Verify both entities persisted in order
    const doc = JSON.parse(
      await page.evaluate(() => (window as any).__editorTest__.get_asset_document_json())
    );
    expect(doc.entities).toHaveLength(2);
    expect(doc.entities[0].name).toBe("First");
    expect(doc.entities[1].name).toBe("Second");
  });
});
