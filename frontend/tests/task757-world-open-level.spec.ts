import { test, expect, type Page } from "@playwright/test";
import { spawnSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task757-world-open-level (TASK-757) — open the exact World level and
 * return to the same node.
 *
 * Real GUI journey over the real WASM bridge and OPFS:
 *  - AC1: two levels whose visible name is the same ("bosque-b") live
 *    in the world with different identities (level_id bosque-b /
 *    bosque-b-2, asset_ref sur/bosque-b / norte/bosque-b). Double-clicking
 *    the chosen square opens its own document by identity (name,
 *    asset_id, role and the level's asset ref agree), and Volver
 *    (Back to World) restores the same World node (selection) and the
 *    same framing (shared viewport pan/zoom, read back from the
 *    minimap viewport rectangle).
 *  - AC2: the CLI asset-open on a verbatim copy of the OPFS project
 *    (project.json + assets/<logical>.asset.json) resolves the same
 *    document, asset identity and revision as the GUI open: the CLI
 *    revision (SHA-256 of the stored body bytes) equals the hash of
 *    the body OPFS holds, the CLI asset document deep-equals the
 *    document the GUI displays, and open_scene_asset(assetId) returns
 *    the same document. A lost asset reference names the level and the
 *    missing asset ref in the World error banner and keeps World
 *    mounted (no bounce to Scene / asset mode).
 *  - AC3: after a full reload + File > Load Project, reopening the
 *    same World level still shows the persisted name, identity (asset_id
 *    and level_id) and role; cancelling the dirty asset guard keeps the
 *    World origin so a later Discard and Leave still returns to the
 *    same World node and framing. The reloaded document has none of the
 *    discarded edits.
 *
 * Config: playwright.task757.config.ts (port 53757).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const REPO = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
  "..",
);
const WORLD_NAME = "task757-world";
const WORLD_MISSING_NAME = "task757-missing";
const SUR_REF = "sur/bosque-b";
const NORTE_REF = "norte/bosque-b";
const SUR_LEVEL_ID = "bosque-b";
const NORTE_LEVEL_ID = "bosque-b-2";
const MISSING_REF = "perdido/nivel-x";
const MISSING_LEVEL_ID = "nivel-x";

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

/**
 * Ensure-open poll scoped by the menu aria-label: the trigger is a
 * toggle and hovering it schedules an open after 200ms, so a blind
 * click can toggle the menu closed on slow runners (TASK-83 pattern).
 */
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

/**
 * Seed fixture scene assets through the bridge (retries the cold vite
 * wasm-pack race from TASK-83; duplicate-path errors resolve against
 * the live catalog so a retry stays idempotent).
 */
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

async function getAssetDoc(page: Page): Promise<any> {
  const raw: unknown = await page.evaluate(() =>
    (window as any).__editorTest__.get_asset_document_json(),
  );
  return typeof raw === "string" ? JSON.parse(raw) : raw;
}

async function readOpfsText(page: Page, opfsPath: string): Promise<string> {
  return page.evaluate(async (p) => {
    const res = await (window as any).opfs_load_file(p);
    if (typeof res === "string") return res;
    if (res && typeof res === "object" && "ok" in res) {
      if (!res.ok) throw new Error(`opfs_load_file(${p}) failed: ${res.error}`);
      return res.value as string;
    }
    throw new Error(`opfs_load_file(${p}) returned unexpected shape`);
  }, opfsPath);
}

function resolveSceneCli(): string {
  const candidates = [
    process.env.EDITOR_SCENE_CLI,
    process.env.CARGO_TARGET_DIR
      ? path.join(process.env.CARGO_TARGET_DIR, "debug/editor-scene-cli")
      : undefined,
    path.join(REPO, "target/debug/editor-scene-cli"),
    path.join(REPO, "target/release/editor-scene-cli"),
  ].filter((p): p is string => !!p);
  const found = candidates.find((p) => fs.existsSync(p));
  if (!found) {
    throw new Error(
      "editor-scene-cli binary not found; set EDITOR_SCENE_CLI or CARGO_TARGET_DIR",
    );
  }
  return found;
}

function parseEnvelope(text: string): any {
  for (const line of text.split("\n")) {
    const trimmed = line.trim();
    if (!trimmed.startsWith("{")) continue;
    try {
      const parsed = JSON.parse(trimmed);
      if (parsed && typeof parsed === "object" && "ok" in parsed) return parsed;
    } catch {
      // keep scanning lines (warnings may precede the JSON envelope)
    }
  }
  return null;
}

function cliOk(argv: string[]): any {
  const r = spawnSync(resolveSceneCli(), argv, {
    encoding: "utf8",
    timeout: 60_000,
  });
  const env = parseEnvelope(r.stdout ?? "");
  expect(
    r.status,
    `editor-scene-cli ${argv[0]} exit 0 (stderr: ${(r.stderr ?? "").slice(0, 300)})`,
  ).toBe(0);
  expect(env?.ok, `editor-scene-cli ${argv[0]} envelope ok:true`).toBe(true);
  return env;
}

test.describe("TASK-757 open exact World level and return to the same node", () => {
  test("AC1+AC2+AC3: identity pick, Volver restores node+framing, CLI/GUI parity, dirty Cancel keeps origin, reload persists", async ({
    page,
  }) => {
    test.setTimeout(480_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await boot(page);

    // Seed a non-trivial framing before entering World: Scene and World
    // share the module-level useCanvasViewport store (pan + zoom).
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

    // Two level assets whose basename (visible World square name) is
    // the same "bosque-b" but live at different logical paths.
    const surAsset = await ensureAsset(page, SUR_REF, "level");
    const norteAsset = await ensureAsset(page, NORTE_REF, "level");
    expect(surAsset.logical_path).toBe(SUR_REF);
    expect(norteAsset.logical_path).toBe(NORTE_REF);
    expect(norteAsset.asset_id).not.toBe(surAsset.asset_id);
    expect(norteAsset.role).toBe("level");

    await openWorldViaMenu(page);
    await createWorldViaGui(page, WORLD_NAME);

    // Add both levels through the GUI: the second derives level_id
    // "bosque-b-2" from the same basename.
    await addLevelViaGui(page, SUR_REF, SUR_LEVEL_ID);
    await addLevelViaGui(page, NORTE_REF, NORTE_LEVEL_ID);

    const surSquare = page.locator(
      `[data-testid="world-level-${SUR_LEVEL_ID}"]`,
    );
    const norteSquare = page.locator(
      `[data-testid="world-level-${NORTE_LEVEL_ID}"]`,
    );
    await expect(surSquare).toBeVisible();
    await expect(norteSquare).toBeVisible();

    // AC1 precondition: two levels share the exact same visible name.
    await expect(surSquare.locator(".world-workspace__level-name")).toHaveText(
      "bosque-b",
    );
    await expect(
      norteSquare.locator(".world-workspace__level-name"),
    ).toHaveText("bosque-b");
    await expect(surSquare).toHaveAttribute("data-asset-ref", SUR_REF);
    await expect(norteSquare).toHaveAttribute("data-asset-ref", NORTE_REF);
    await expect(page.locator(".world-workspace__level")).toHaveCount(2);

    await saveWorldViaGui(page);

    // The non-default scene framing (121% + pan) is shared with World;
    // the minimap viewport rect records it before opening.
    await expect(
      page.locator('[data-testid="status-segment-zoom"]'),
    ).toContainText("121%");

    // Select the chosen node (norte/bosque-b, level_id bosque-b-2).
    await norteSquare.click();
    await expect(norteSquare).toHaveAttribute("data-selected", "true");
    await expect(surSquare).toHaveAttribute("data-selected", "false");
    const rectBefore = await minimapViewportRect(page);

    // Open the chosen level by identity (double-click the square).
    await norteSquare.dblclick();
    await expect(
      page.locator('[data-testid="asset-authoring-view"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect.poll(() => editorMode(page)).toBe("asset-authoring");
    await expect(page.locator(".world-workspace")).toHaveCount(0);

    // Opened the chosen identity, not the identically named sibling.
    const authoring = page.locator('[data-testid="asset-authoring-view"]');
    await expect(
      page.locator('[data-testid="authoring-asset-name"]'),
    ).toHaveText(NORTE_REF);
    await expect(
      page.locator('[data-testid="authoring-asset-role"]'),
    ).toHaveText("level");
    await expect(
      page.locator('[data-testid="authoring-asset-version"]'),
    ).toHaveText("v1");
    await expect(authoring).toHaveAttribute(
      "data-asset-id",
      norteAsset.asset_id,
    );
    await expect(authoring).toHaveAttribute("data-asset-role", "level");
    const backBtn = page.locator('[data-testid="back-to-scene-btn"]');
    await expect(backBtn).toHaveText("Back to World");
    await expect(backBtn).toHaveAttribute("title", "Back to World");

    // ── AC2: asset.open (CLI) and the GUI resolve the same document
    // and revision. The stored OPFS body is the shared source; the
    // CLI revision is its SHA-256 hex digest (content_revision).
    const guiDoc = await getAssetDoc(page);
    expect(guiDoc.asset_id).toBe(norteAsset.asset_id);
    expect(guiDoc.logical_path).toBe(NORTE_REF);
    expect(guiDoc.role).toBe("level");
    expect(guiDoc.version).toBe(1);

    const opfsBody = await readOpfsText(page, `assets/${NORTE_REF}.asset.json`);
    const opfsProject = await readOpfsText(page, "project.json");
    const bodyHash = crypto
      .createHash("sha256")
      .update(Buffer.from(opfsBody, "utf8"))
      .digest("hex");
    expect(guiDoc).toEqual(JSON.parse(opfsBody));

    const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "task757-cli-"));
    try {
      const assetFile = path.join(tmpDir, "assets", `${NORTE_REF}.asset.json`);
      fs.mkdirSync(path.dirname(assetFile), { recursive: true });
      fs.writeFileSync(path.join(tmpDir, "project.json"), opfsProject);
      fs.writeFileSync(assetFile, opfsBody);

      const env = cliOk([
        "asset-open",
        "--project-dir",
        tmpDir,
        "--logical-path",
        NORTE_REF,
      ]);
      expect(env.command).toBe("asset-open");
      expect(env.logical_path).toBe(NORTE_REF);
      expect(env.asset_id).toBe(norteAsset.asset_id);
      expect(env.role).toBe("level");
      expect(env.version).toBe(1);
      expect(env.revision).toBe(bodyHash);
      expect(env.asset).toEqual(guiDoc);
    } finally {
      fs.rmSync(tmpDir, { recursive: true, force: true });
    }

    // ── AC3: dirty edit + Cancel keeps the World origin intact; a
    // later Discard and Leave still returns to the same World node.
    await page.locator('[data-testid="asset-add-entity-btn-empty"]').click();
    await expect(page.locator('[data-testid="tab-entities"]')).toContainText(
      "(1)",
      { timeout: 15_000 },
    );
    await expect(page.locator('[data-testid="asset-save-btn"]')).toBeEnabled();

    await backBtn.click();
    const dialog = page.locator('[data-testid="asset-unsaved-dialog"]');
    await expect(dialog).toBeVisible({ timeout: 10_000 });
    await expect(dialog).toContainText(NORTE_REF);
    await page.locator('[data-testid="asset-unsaved-cancel-btn"]').click();
    await expect(dialog).toHaveCount(0);
    await expect.poll(() => editorMode(page)).toBe("asset-authoring");
    await expect(
      page.locator('[data-testid="authoring-asset-name"]'),
    ).toHaveText(NORTE_REF);
    await expect(page.locator('[data-testid="asset-save-btn"]')).toBeEnabled();
    await expect(backBtn).toHaveText("Back to World");

    await backBtn.click();
    await expect(dialog).toBeVisible({ timeout: 10_000 });
    await page.locator('[data-testid="asset-unsaved-discard-btn"]').click();

    // Volver returns to the same World node and framing.
    await expect(page.locator(".world-workspace")).toBeVisible({
      timeout: 15_000,
    });
    await expect.poll(() => editorMode(page)).toBe("world");
    await expect(page.locator(".world-workspace__toolbar-title")).toContainText(
      WORLD_NAME,
    );
    await expect(
      page.locator(`[data-testid="world-level-${NORTE_LEVEL_ID}"]`),
    ).toHaveAttribute("data-selected", "true");
    await expect(
      page.locator(`[data-testid="world-level-${SUR_LEVEL_ID}"]`),
    ).toHaveAttribute("data-selected", "false");
    await expect(page.locator(".world-workspace__level")).toHaveCount(2);
    await expect(
      page.locator('[data-testid="world-dirty-indicator"]'),
    ).toContainText("Saved");
    await expect(
      page.locator('[data-testid="status-segment-zoom"]'),
    ).toContainText("121%");
    expect(await minimapViewportRect(page)).toEqual(rectBefore);

    // ── AC3: full reload + File > Load Project keeps name, identity
    // and role of the persisted level document.
    await boot(page);
    await loadProjectViaMenu(page);
    await openWorldViaMenu(page);
    await expect(page.locator(".world-workspace__toolbar-title")).toContainText(
      WORLD_NAME,
      { timeout: 15_000 },
    );
    await expect(page.locator(".world-workspace__level")).toHaveCount(2, {
      timeout: 15_000,
    });
    const reloadedNorte = page.locator(
      `[data-testid="world-level-${NORTE_LEVEL_ID}"]`,
    );
    const reloadedSur = page.locator(
      `[data-testid="world-level-${SUR_LEVEL_ID}"]`,
    );
    await expect(
      reloadedNorte.locator(".world-workspace__level-name"),
    ).toHaveText("bosque-b");
    await expect(
      reloadedSur.locator(".world-workspace__level-name"),
    ).toHaveText("bosque-b");
    await expect(reloadedNorte).toHaveAttribute("data-asset-ref", NORTE_REF);
    await expect(reloadedSur).toHaveAttribute("data-asset-ref", SUR_REF);

    await reloadedNorte.dblclick();
    await expect(
      page.locator('[data-testid="asset-authoring-view"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect(
      page.locator('[data-testid="authoring-asset-name"]'),
    ).toHaveText(NORTE_REF);
    await expect(
      page.locator('[data-testid="authoring-asset-role"]'),
    ).toHaveText("level");
    await expect(
      page.locator('[data-testid="authoring-asset-version"]'),
    ).toHaveText("v1");
    await expect(
      page.locator('[data-testid="asset-authoring-view"]'),
    ).toHaveAttribute("data-asset-id", norteAsset.asset_id);
    await expect(page.locator('[data-testid="back-to-scene-btn"]')).toHaveText(
      "Back to World",
    );
    // The discarded entity did not persist.
    const reloadedDoc = await getAssetDoc(page);
    expect(reloadedDoc.asset_id).toBe(norteAsset.asset_id);
    expect(reloadedDoc.entities ?? []).toHaveLength(0);

    // Clean Volver returns to World without a guard, then the sibling
    // square (same visible name) opens its own document by identity.
    await page.locator('[data-testid="back-to-scene-btn"]').click();
    await expect(page.locator(".world-workspace")).toBeVisible({
      timeout: 15_000,
    });
    await expect.poll(() => editorMode(page)).toBe("world");
    await page
      .locator(`[data-testid="world-level-${SUR_LEVEL_ID}"]`)
      .dblclick();
    await expect(
      page.locator('[data-testid="asset-authoring-view"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect(
      page.locator('[data-testid="authoring-asset-name"]'),
    ).toHaveText(SUR_REF);
    await expect(
      page.locator('[data-testid="authoring-asset-role"]'),
    ).toHaveText("level");
    await expect(
      page.locator('[data-testid="asset-authoring-view"]'),
    ).toHaveAttribute("data-asset-id", surAsset.asset_id);

    expect(pageErrors).toEqual([]);
  });

  test("AC2: a lost asset reference explains the failure and keeps World", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    await boot(page);

    const missingAsset = await ensureAsset(page, MISSING_REF, "level");
    await openWorldViaMenu(page);
    await createWorldViaGui(page, WORLD_MISSING_NAME);
    await addLevelViaGui(page, MISSING_REF, MISSING_LEVEL_ID);
    await saveWorldViaGui(page);

    // Fixture: the referenced asset disappears from the project (real
    // bridge delete; the action under test is the level double-click).
    await page.evaluate(async (assetId) => {
      await (window as any).__editorTest__.delete_scene_asset(assetId);
    }, missingAsset.asset_id);

    await page
      .locator(`[data-testid="world-level-${MISSING_LEVEL_ID}"]`)
      .dblclick();

    const banner = page.locator('[data-testid="world-workspace-error"]');
    await expect(banner).toBeVisible({ timeout: 15_000 });
    await expect(banner).toContainText(MISSING_LEVEL_ID);
    await expect(banner).toContainText(MISSING_REF);
    await expect(banner).toContainText("missing asset");

    // World stays mounted: no mode switch, no asset authoring, no Scene.
    await expect.poll(() => editorMode(page)).toBe("world");
    await expect(page.locator(".world-workspace")).toBeVisible();
    await expect(
      page.locator('[data-testid="asset-authoring-view"]'),
    ).toHaveCount(0);
    await expect(page.locator(".canvas-container")).toHaveCount(0);
  });
});
