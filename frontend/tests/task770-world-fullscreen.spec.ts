import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task770-world-fullscreen (TASK-770) — edit World topology at full
 * window.
 *
 * Real GUI journeys over the real WASM bridge and OPFS:
 *  - AC1: entering World collapses the entity docks (full left/right
 *    docks gone, canvas takes the center width) while the minimap,
 *    the four layout-policy buttons and directed link arrows stay
 *    visible. Two levels are added and connected through the GUI, a
 *    layout policy is applied, the world is saved, one level is
 *    opened by reference (double-click its square) and Volver
 *    restores the same node and framing (minimap viewport rect).
 *  - AC2 (UI half; the Rust service contrast lives in
 *    `test_serialized_topology_matches_rust_service_topology`): the
 *    arrow for a directed edit edge carries `data-edge="edit"` and
 *    `data-verified-playable="false"`, and the visible note states
 *    arrows are World edit edges — not verified playable
 *    transitions.
 *  - AC3: an unsaved topology change survives deleting its
 *    destination asset in another revision: re-validating surfaces
 *    the MissingLevelRef warning with its cause, the unsaved edit,
 *    dirty flag and link stay intact, Save still persists them,
 *    and cancelling the dirty Back exit keeps every change.
 *
 * Config: playwright.task770.config.ts (port 53770).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const WORLD_NAME = "task770-world";
const MISSING_WORLD_NAME = "task770-missing-world";
const A_REF = "task770/nivel-a";
const B_REF = "task770/nivel-b";
const A_LEVEL_ID = "nivel-a";
const B_LEVEL_ID = "nivel-b";
const DEST_A_REF = "task770/dest-a";
const DEST_B_REF = "task770/dest-b";
const DEST_A_LEVEL_ID = "dest-a";
const DEST_B_LEVEL_ID = "dest-b";

interface CatalogEntry {
  asset_id: string;
  logical_path: string;
  role: string;
  current_version?: number;
}

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__?.create_scene_asset ===
        "function" &&
      typeof (window as any).__editorTest__?.get_asset_document_json ===
        "function" &&
      typeof (window as any).__editorTest__?.getEditorMode === "function" &&
      typeof (window as any).__setEditorMode === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

async function openMenuDropdown(page: Page, menuTestId: string, label: string) {
  const trigger = page.locator(`[data-testid="${menuTestId}"] .menu-trigger`);
  const dropdown = page.locator(
    `[data-testid="menu-dropdown"][aria-label="${label} menu"]`,
  );
  await expect(trigger).toBeVisible({ timeout: 30_000 });
  await expect
    .poll(
      async () => {
        if (await dropdown.isVisible()) return true;
        await expect(trigger).toBeVisible();
        await trigger.click({ timeout: 5_000 }).catch(() => undefined);
        return dropdown.isVisible();
      },
      { timeout: 30_000 },
    )
    .toBe(true);
  return dropdown;
}

async function loadProjectViaMenu(page: Page): Promise<void> {
  const dropdown = await openMenuDropdown(page, "menu-file", "File");
  const loadBtn = dropdown.locator('[data-testid="load-btn"]');
  await expect(loadBtn).toBeVisible();
  await loadBtn.click();
  await page.waitForTimeout(1000);
}

async function openWorldViaMenu(page: Page): Promise<void> {
  const dropdown = await openMenuDropdown(page, "menu-view", "View");
  const item = dropdown.locator('[data-testid="menu-world-workspace"]');
  await expect(item).toBeVisible();
  await item.click();
  await expect(page.locator(".world-workspace")).toBeVisible({
    timeout: 15_000,
  });
}

async function ensureAsset(
  page: Page,
  name: string,
  role: string,
): Promise<CatalogEntry> {
  let lastError: unknown = null;
  for (let attempt = 0; attempt < 4; attempt++) {
    try {
      await page.waitForFunction(
        () =>
          typeof (window as any).__editorTest__?.create_scene_asset ===
          "function",
        undefined,
        { timeout: 60_000 },
      );
      const created = await page.evaluate(
        async ({ name, role }) => {
          const raw = await (window as any).__editorTest__.create_scene_asset(
            name,
            role,
          );
          return typeof raw === "string" ? JSON.parse(raw) : raw;
        },
        { name, role },
      );
      if (created && created.asset_id) return created as CatalogEntry;
    } catch (e) {
      if (String(e).includes("Duplicate")) {
        const existing = await page.evaluate(async (logical) => {
          const t = (window as any).__editorTest__;
          const raw = await t.get_scene_asset_catalog_json();
          const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
          const entries = Array.isArray(parsed)
            ? parsed
            : (parsed?.entries ?? []);
          return (
            entries.find((entry: any) => entry.logical_path === logical) ?? null
          );
        }, name);
        if (existing?.asset_id) return existing as CatalogEntry;
      }
      lastError = e;
      await page.waitForTimeout(2_000);
    }
  }
  throw lastError ?? new Error(`could not create fixture asset ${name}`);
}

async function createWorldViaGui(page: Page, name: string): Promise<void> {
  const nameInput = page.locator('[data-testid="world-create-name"]');
  await expect(nameInput).toBeVisible({ timeout: 15_000 });
  await nameInput.fill(name);
  await page.locator('[data-testid="world-create-btn"]').click();
  await expect(page.locator(".world-workspace__toolbar-title")).toContainText(
    name,
    { timeout: 15_000 },
  );
  await expect(
    page.locator('[data-testid="world-dirty-indicator"]'),
  ).toContainText("Saved");
}

async function addLevelViaGui(
  page: Page,
  assetRef: string,
  levelId: string,
): Promise<void> {
  const select = page.locator('[data-testid="world-add-level-select"]');
  await expect(select.locator("option", { hasText: assetRef })).toHaveCount(1, {
    timeout: 15_000,
  });
  await select.selectOption(assetRef);
  await page.locator('[data-testid="world-add-level-btn"]').click();
  await expect(
    page.locator(`[data-testid="world-level-${levelId}"]`),
  ).toBeVisible({ timeout: 15_000 });
}

async function connectViaGui(
  page: Page,
  from: string,
  to: string,
): Promise<void> {
  await page.locator('[data-testid="world-connect-from"]').selectOption(from);
  await page.locator('[data-testid="world-connect-to"]').selectOption(to);
  await page
    .locator('[data-testid="world-connect-direction"]')
    .selectOption("east");
  await page
    .locator('[data-testid="world-connect-kind"]')
    .selectOption("one_way");
  await page.locator('[data-testid="world-connect-btn"]').click();
  await expect(page.locator(".world-workspace__link-item")).toContainText(
    `${from} → ${to}`,
    { timeout: 15_000 },
  );
}

async function saveWorldViaGui(page: Page): Promise<void> {
  await page.locator('[data-testid="world-save-btn"]').click();
  await expect(
    page.locator('[data-testid="world-dirty-indicator"]'),
  ).toContainText("Saved", { timeout: 15_000 });
}

async function minimapViewportRect(
  page: Page,
): Promise<{ x: string; y: string; width: string; height: string }> {
  return page.evaluate(() => {
    const el = document.querySelector(
      '.world-workspace__minimap-svg rect[stroke="#a855f7"]',
    );
    if (!el) throw new Error("world minimap viewport rect not found");
    return {
      x: el.getAttribute("x") ?? "",
      y: el.getAttribute("y") ?? "",
      width: el.getAttribute("width") ?? "",
      height: el.getAttribute("height") ?? "",
    };
  });
}

async function editorMode(page: Page): Promise<string> {
  return page.evaluate(() => (window as any).__editorTest__.getEditorMode());
}

test.describe("TASK-770 full-window World topology editing", () => {
  test("AC1+AC2: docks collapse, minimap/policies/directed edge visible, save, open by reference, return with framing", async ({
    page,
  }) => {
    test.setTimeout(480_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await boot(page);

    // Scene mode keeps both entity docks (contrast for AC1).
    await expect(page.locator('[data-testid="dock-left"]')).toBeVisible({
      timeout: 30_000,
    });
    await expect(page.locator('[data-testid="dock-right"]')).toBeVisible();

    // Non-trivial shared framing (Scene and World share the viewport
    // store): zoom to 121% before entering World (TASK-757 pattern).
    const sceneCanvas = page.locator(".canvas-container");
    const canvasBox = await sceneCanvas.boundingBox();
    expect(canvasBox).not.toBeNull();
    await page.mouse.move(
      canvasBox!.x + canvasBox!.width * 0.7,
      canvasBox!.y + canvasBox!.height * 0.7,
    );
    await page.mouse.wheel(0, -120);
    await page.mouse.move(
      canvasBox!.x + canvasBox!.width * 0.55,
      canvasBox!.y + canvasBox!.height * 0.55,
    );
    await page.mouse.wheel(0, -120);
    await expect(
      page.locator('[data-testid="status-segment-zoom"]'),
    ).toContainText("121%");

    const aAsset = await ensureAsset(page, A_REF, "level");
    const bAsset = await ensureAsset(page, B_REF, "level");
    expect(aAsset.asset_id).not.toBe(bAsset.asset_id);

    await openWorldViaMenu(page);

    // AC1 full-window: full entity docks collapse to strips and the
    // World canvas takes (nearly) the whole center width.
    await expect(page.locator('[data-testid="dock-left"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="dock-right"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="dock-left-strip"]')).toBeVisible();
    const worldBox = await page.locator(".world-workspace").boundingBox();
    expect(worldBox).not.toBeNull();
    expect(worldBox!.width).toBeGreaterThan(1000);

    await createWorldViaGui(page, WORLD_NAME);
    await addLevelViaGui(page, A_REF, A_LEVEL_ID);
    await addLevelViaGui(page, B_REF, B_LEVEL_ID);
    await expect(page.locator(".world-workspace__level")).toHaveCount(2);

    // Directed edit edge A → B (east, one_way) through the GUI.
    await connectViaGui(page, A_LEVEL_ID, B_LEVEL_ID);
    const edge = page.locator(
      `[data-testid="world-link-link-${A_LEVEL_ID}-${B_LEVEL_ID}"]`,
    );
    // A horizontal SVG stroke has a zero-height box, which
    // Playwright counts as not visible; assert attachment plus a
    // real rendered width instead.
    await expect(edge).toBeAttached({ timeout: 15_000 });
    expect(
      await edge.evaluate((el) => el.getBoundingClientRect().width),
    ).toBeGreaterThan(0);
    await expect(edge).toHaveAttribute("data-edge", "edit");
    await expect(edge).toHaveAttribute("data-verified-playable", "false");
    // AC2 honest presentation: the note says edit edge, not a
    // verified playable transition.
    await expect(
      page.locator('[data-testid="world-link-edit-note"]'),
    ).toContainText("not verified playable transitions");

    // Layout policies visible; applying Grid sticks without errors.
    for (const policy of ["free", "grid", "horizontal", "vertical"]) {
      await expect(
        page.locator(`[data-testid="world-layout-${policy}"]`),
      ).toBeVisible();
    }
    await page.locator('[data-testid="world-layout-grid"]').click();
    await expect(
      page.locator('[data-testid="world-layout-grid"]'),
    ).toHaveAttribute("aria-pressed", "true");
    await expect(
      page.locator('[data-testid="world-workspace-error"]'),
    ).toHaveCount(0);

    // Minimap visible with one dot per level.
    await expect(page.locator('[data-testid="world-minimap"]')).toBeVisible();
    await expect(
      page.locator(".world-workspace__minimap-svg circle"),
    ).toHaveCount(2);

    await saveWorldViaGui(page);

    const bSquare = page.locator(`[data-testid="world-level-${B_LEVEL_ID}"]`);
    await bSquare.click();
    await expect(bSquare).toHaveAttribute("data-selected", "true");
    const rectBefore = await minimapViewportRect(page);

    // Open B by reference (double-click resolves its asset_ref).
    await bSquare.dblclick();
    await expect(
      page.locator('[data-testid="asset-authoring-view"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect.poll(() => editorMode(page)).toBe("asset-authoring");
    await expect(page.locator(".world-workspace")).toHaveCount(0);
    await expect(
      page.locator('[data-testid="authoring-asset-name"]'),
    ).toHaveText(B_REF);
    await expect(
      page.locator('[data-testid="asset-authoring-view"]'),
    ).toHaveAttribute("data-asset-id", bAsset.asset_id);

    // Clean Volver: no dirty-exit dialog, same node and framing.
    await page.locator('[data-testid="back-to-scene-btn"]').click();
    await expect(page.locator('[data-testid="confirm-dialog"]')).toHaveCount(0);
    await expect(page.locator(".world-workspace")).toBeVisible({
      timeout: 15_000,
    });
    await expect.poll(() => editorMode(page)).toBe("world");
    await expect(bSquare).toHaveAttribute("data-selected", "true");
    await expect(
      page.locator('[data-testid="world-dirty-indicator"]'),
    ).toContainText("Saved");
    await expect(
      page.locator('[data-testid="status-segment-zoom"]'),
    ).toContainText("121%");
    expect(await minimapViewportRect(page)).toEqual(rectBefore);
    await expect(edge).toBeAttached();

    expect(pageErrors).toEqual([]);
  });

  test("AC3: destination deleted elsewhere warns, unsaved changes preserved, cancelling dirty exit loses nothing", async ({
    page,
  }) => {
    test.setTimeout(480_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await boot(page);
    const destA = await ensureAsset(page, DEST_A_REF, "level");
    const destB = await ensureAsset(page, DEST_B_REF, "level");
    expect(destA.asset_id).not.toBe(destB.asset_id);

    await openWorldViaMenu(page);
    await createWorldViaGui(page, MISSING_WORLD_NAME);
    await addLevelViaGui(page, DEST_A_REF, DEST_A_LEVEL_ID);
    await addLevelViaGui(page, DEST_B_REF, DEST_B_LEVEL_ID);
    await connectViaGui(page, DEST_A_LEVEL_ID, DEST_B_LEVEL_ID);
    await saveWorldViaGui(page);

    // Unsaved edit: switch the layout policy (dirty, not yet saved).
    await page.locator('[data-testid="world-layout-horizontal"]').click();
    await expect(
      page.locator('[data-testid="world-dirty-indicator"]'),
    ).toContainText("Unsaved changes");
    await expect(
      page.locator('[data-testid="world-layout-horizontal"]'),
    ).toHaveAttribute("aria-pressed", "true");

    // Baseline: with both destinations present, re-validation
    // reports no MissingLevelRef (refs resolve via the Rust
    // service; an InvalidReciprocal warning may still be listed).
    await page.locator('[data-testid="world-refresh-topology-btn"]').click();
    await expect(
      page.locator('[data-testid="world-topology-issue-MissingLevelRef"]'),
    ).toHaveCount(0, { timeout: 15_000 });

    // Another revision deletes the destination asset (real bridge
    // delete; the action under test is the World re-validation).
    await page.evaluate(async (assetId) => {
      await (window as any).__editorTest__.delete_scene_asset(assetId);
    }, destB.asset_id);

    await page.locator('[data-testid="world-refresh-topology-btn"]').click();
    const issues = page.locator('[data-testid="world-topology-issues"]');
    await expect(issues).toBeVisible({ timeout: 15_000 });
    const missing = page.locator(
      '[data-testid="world-topology-issue-MissingLevelRef"]',
    );
    await expect(missing).toContainText(DEST_B_REF);
    await expect(missing).toContainText(DEST_B_LEVEL_ID);
    await expect(missing).toContainText("Error");
    // Only the deleted destination is flagged, not its sibling.
    await expect(
      page.locator('[data-testid="world-topology-issue-MissingLevelRef"]', {
        hasText: DEST_A_REF,
      }),
    ).toHaveCount(0);

    const destBSquare = page.locator(
      `[data-testid="world-level-${DEST_B_LEVEL_ID}"]`,
    );
    await expect
      .poll(async () =>
        destBSquare.evaluate((el) => el.className.includes("--error")),
      )
      .toBe(true);

    // Conservation: unsaved edit, dirty flag and link intact.
    await expect(
      page.locator('[data-testid="world-dirty-indicator"]'),
    ).toContainText("Unsaved changes");
    await expect(
      page.locator('[data-testid="world-layout-horizontal"]'),
    ).toHaveAttribute("aria-pressed", "true");
    await expect(page.locator(".world-workspace__level")).toHaveCount(2);
    await expect(page.locator(".world-workspace__link-item")).toContainText(
      `${DEST_A_LEVEL_ID} → ${DEST_B_LEVEL_ID}`,
    );

    // Cancelling the dirty exit stays in World; nothing is lost.
    await page.locator('[data-testid="world-back-btn"]').click();
    const dialog = page.locator('[data-testid="confirm-dialog"]');
    await expect(dialog).toBeVisible({ timeout: 10_000 });
    await expect(dialog).toContainText("Unsaved world changes");
    await page.locator('[data-testid="confirm-dialog-cancel-btn"]').click();
    await expect(dialog).toHaveCount(0);
    await expect.poll(() => editorMode(page)).toBe("world");
    await expect(
      page.locator('[data-testid="world-dirty-indicator"]'),
    ).toContainText("Unsaved changes");
    await expect(
      page.locator('[data-testid="world-layout-horizontal"]'),
    ).toHaveAttribute("aria-pressed", "true");
    await expect(page.locator(".world-workspace__level")).toHaveCount(2);

    // Save still persists the preserved edit despite the broken ref.
    await saveWorldViaGui(page);

    // After full reload + Load Project the saved world still shows
    // both levels, the persisted policy, the link and the warning.
    await boot(page);
    await loadProjectViaMenu(page);
    await openWorldViaMenu(page);
    await expect(page.locator(".world-workspace__toolbar-title")).toContainText(
      MISSING_WORLD_NAME,
      { timeout: 15_000 },
    );
    await expect(page.locator(".world-workspace__level")).toHaveCount(2, {
      timeout: 15_000,
    });
    await expect(
      page.locator('[data-testid="world-layout-horizontal"]'),
    ).toHaveAttribute("aria-pressed", "true");
    await expect(page.locator(".world-workspace__link-item")).toContainText(
      `${DEST_A_LEVEL_ID} → ${DEST_B_LEVEL_ID}`,
    );
    await expect(
      page.locator('[data-testid="world-topology-issue-MissingLevelRef"]'),
    ).toContainText(DEST_B_REF, { timeout: 15_000 });

    expect(pageErrors).toEqual([]);
  });
});
