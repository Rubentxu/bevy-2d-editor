/**
 * TASK-782 — abrir la definición de un recurso desde una instancia y regresar.
 *
 * Real evidence over the Rust/WASM engine (own vite port via
 * playwright.task782.config.ts; the shared :5173 dev server is never
 * touched):
 * - AC1: from Escena the scene resource library locates a resource by
 *   text search, hides authoring actions, places one instance by
 *   keyboard (Place button + Enter in the translation dialog) and a
 *   second one by dragging the resource row onto the canvas. The
 *   read-only definition window opens over the scene with a header
 *   that distinguishes role, definition (path / version / asset id /
 *   entity count) and override (owning instance + count, or "sin
 *   instancia" from the library); "Volver a Escena" and Escape return
 *   to the untouched scene without opening the focused asset slot.
 * - AC2: the GUI definition and instance are contrasted with the SDK
 *   surface (editor-scene-cli asset-open / instance-place / open +
 *   component reads) for identity and references; after save + reload
 *   + load_project + load_scene the instances keep their identity and
 *   references, and a local override on the first instance plus its
 *   revert never change the second instance.
 * - AC3: a missing resource and an incompatible role (role "logic")
 *   keep the scene intact and explain the permitted action from the
 *   Rust definition read-model (status + allowed actions); the
 *   library keyboard placement of the incompatible resource surfaces
 *   the same explanation instead of mutating the scene.
 */
import { expect, test, type Page } from "@playwright/test";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;
const REPO = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
  "..",
);
const SCENE_REL = "scenes/main.scene.json";
const PARITY_LOGICAL = "actors/task782_parity";

// ── CLI (SDK surface) ────────────────────────────────────────────────────────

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
      if (parsed && typeof parsed === "object" && "ok" in parsed) {
        return parsed;
      }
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
    "editor-scene-cli " +
      argv[0] +
      " exit 0 (stderr: " +
      (r.stderr ?? "").slice(0, 300) +
      ")",
  ).toBe(0);
  expect(env?.ok, "editor-scene-cli " + argv[0] + " envelope ok:true").toBe(
    true,
  );
  return env;
}

// ── Editor boot + bridge ─────────────────────────────────────────────────────

async function waitForBridge(page: Page): Promise<void> {
  await page.waitForFunction(
    () => {
      const t = (window as any).__editorTest__;
      return (
        !!t &&
        typeof t.load_scene_json === "function" &&
        typeof t.load_scene === "function" &&
        typeof t.save_scene === "function" &&
        typeof t.load_project === "function" &&
        typeof t.get_scene_instances === "function" &&
        typeof t.get_scene_snapshot === "function" &&
        typeof t.place_scene_instance === "function" &&
        typeof t.remove_scene_instance === "function" &&
        typeof t.replace_scene_instance_asset === "function" &&
        typeof t.create_scene_asset === "function" &&
        typeof t.open_scene_asset === "function" &&
        typeof t.save_scene_asset === "function" &&
        typeof t.close_scene_asset === "function" &&
        typeof t.get_asset_document_json === "function" &&
        typeof t.dispatch_asset_command === "function" &&
        typeof t.rehydrateProjectStore === "function" &&
        typeof t.get_scene_asset_catalog_json === "function" &&
        typeof t.scene_asset_definition_wasm === "function" &&
        typeof (window as any).opfs_save_file === "function" &&
        typeof (window as any).opfs_load_file === "function"
      );
    },
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
}

async function bootEditor(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1&skip-onboarding=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.evaluate(() => {
    document.querySelector('[data-testid="welcome-overlay"]')?.remove();
  });
  await waitForBridge(page);
}

async function getInstances(page: Page): Promise<Record<string, any>> {
  const raw: unknown = await page.evaluate(() =>
    (window as any).__editorTest__.get_scene_instances(),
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

async function getSceneSnapshot(page: Page): Promise<any> {
  const raw = await page.evaluate(() =>
    (window as any).__editorTest__.get_scene_snapshot(),
  );
  return typeof raw === "string" ? JSON.parse(raw) : raw;
}

async function getCatalogEntry(
  page: Page,
  logicalPath: string,
): Promise<any | null> {
  return page.evaluate((lp: string) => {
    const raw =
      (window as any).__editorTest__.get_scene_asset_catalog_json?.() ?? "[]";
    const arr = typeof raw === "string" ? JSON.parse(raw) : raw;
    return Array.isArray(arr)
      ? (arr.find((e: any) => e.logical_path === lp) ?? null)
      : null;
  }, logicalPath);
}

async function readDefinitionModel(page: Page, assetRef: string): Promise<any> {
  return page.evaluate(async (ref: string) => {
    const raw = await (
      window as any
    ).__editorTest__.scene_asset_definition_wasm(ref);
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  }, assetRef);
}

async function refreshGui(page: Page): Promise<void> {
  await page.evaluate(() => {
    window.dispatchEvent(new CustomEvent("bevy-scene-changed"));
    window.dispatchEvent(new Event("focus"));
  });
  await page.waitForTimeout(300);
}

interface SeededAsset {
  assetId: string;
  logicalPath: string;
}

/**
 * Seed a two-entity asset (root + nested child carrying an
 * editor.Transform2D). The relationship cannot be created from the GUI
 * (AssetCommand has no AddRelationship), so the body is written at the
 * OPFS fixture layer and then saved through the real bridge to warm the
 * body cache placement reads (TASK-79 idiom).
 */
async function seedTwoEntityAsset(
  page: Page,
  name: string,
): Promise<SeededAsset> {
  const created = await page.evaluate(async (assetName: string) => {
    const w = window as any;
    const raw = await w.__editorTest__.create_scene_asset(assetName, "actor");
    const entry = typeof raw === "string" ? JSON.parse(raw) : raw;
    await w.__editorTest__.open_scene_asset(entry.asset_id);
    const bodyRaw = await w.__editorTest__.get_asset_document_json();
    const doc = typeof bodyRaw === "string" ? JSON.parse(bodyRaw) : bodyRaw;
    doc.entities = [
      {
        local_id: "root",
        local_path: "/root",
        name: "T782Root",
        components: [],
      },
      {
        local_id: "child",
        local_path: "/root/child",
        name: "T782Child",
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
      "assets/" + entry.logical_path + ".asset.json",
      JSON.stringify(doc),
    );
    if (!saveRes?.ok) {
      throw new Error("seed opfs write failed: " + JSON.stringify(saveRes));
    }
    await w.__editorTest__?.rehydrateProjectStore?.();
    await w.__editorTest__.open_scene_asset(entry.asset_id);
    await w.__editorTest__.save_scene_asset();
    const checkRaw = await w.__editorTest__.get_asset_document_json();
    const check =
      typeof checkRaw === "string" ? JSON.parse(checkRaw) : checkRaw;
    w.__editorTest__.close_scene_asset();
    if (check?.entities?.length !== 2) {
      throw new Error(
        "seed diagnostic: entities=" +
          check?.entities?.length +
          " rels=" +
          JSON.stringify(check?.relationships),
      );
    }
    return entry;
  }, name);
  return { assetId: created.asset_id, logicalPath: created.logical_path };
}

/** Seed a single-root uniform asset (root with Transform2D) through the bridge. */
async function seedSingleRootAsset(
  page: Page,
  name: string,
): Promise<SeededAsset> {
  const created = await page.evaluate(async (assetName: string) => {
    const w = window as any;
    const raw = await w.__editorTest__.create_scene_asset(assetName, "actor");
    const entry = typeof raw === "string" ? JSON.parse(raw) : raw;
    await w.__editorTest__.open_scene_asset(entry.asset_id);
    await w.__editorTest__.dispatch_asset_command(
      JSON.stringify({
        type: "AddEntity",
        local_id: "root",
        name: "T782ParityRoot",
        local_path: "/root",
        components: [
          {
            type_id: "editor.Transform2D",
            values: {
              translation: { x: 3, y: 4 },
              rotation: 0,
              scale: { x: 1, y: 1 },
            },
          },
        ],
      }),
    );
    await w.__editorTest__.save_scene_asset();
    const checkRaw = await w.__editorTest__.get_asset_document_json();
    const check =
      typeof checkRaw === "string" ? JSON.parse(checkRaw) : checkRaw;
    w.__editorTest__.close_scene_asset();
    if (check?.entities?.length !== 1) {
      throw new Error(
        "seed single-root failed: entities=" + check?.entities?.length,
      );
    }
    return entry;
  }, name);
  return { assetId: created.asset_id, logicalPath: created.logical_path };
}

/**
 * Fixture: rewrite an existing composable asset into a role "logic"
 * catalog entry (the project catalog stores the role; public create
 * paths only mint composable roles). The Rust catalog is rebuilt from
 * project.json through the real load_project path.
 */
async function makeAssetLogicRole(
  page: Page,
  assetId: string,
  logicalPath: string,
): Promise<void> {
  await page.evaluate(
    async ({ id, lp }: { id: string; lp: string }) => {
      const w = window as any;
      const projRes = await w.opfs_load_file("project.json");
      if (!projRes?.ok) {
        throw new Error("project.json read failed: " + JSON.stringify(projRes));
      }
      const proj = JSON.parse(projRes.value);
      const entry = (proj.scene_assets ?? []).find(
        (e: any) => e.asset_id === id || e.logical_path === lp,
      );
      if (!entry) {
        throw new Error("catalog entry not found for " + id + "/" + lp);
      }
      entry.role = "logic";
      const saveProj = await w.opfs_save_file(
        "project.json",
        JSON.stringify(proj),
      );
      if (!saveProj?.ok) {
        throw new Error(
          "project.json write failed: " + JSON.stringify(saveProj),
        );
      }
      const bodyPath = "assets/" + entry.logical_path + ".asset.json";
      const bodyRes = await w.opfs_load_file(bodyPath);
      if (bodyRes?.ok) {
        const body = JSON.parse(bodyRes.value);
        body.role = "logic";
        await w.opfs_save_file(bodyPath, JSON.stringify(body));
      }
      await w.__editorTest__?.rehydrateProjectStore?.();
      await w.__editorTest__?.load_project?.();
    },
    { id: assetId, lp: logicalPath },
  );
  await refreshGui(page);
}

async function loadScene(
  page: Page,
  sceneId: string,
  entities: any[] = [],
  instances: Record<string, any> = {},
): Promise<void> {
  await page.evaluate(
    (json: string) => (window as any).__editorTest__.load_scene_json(json),
    JSON.stringify({
      version: "0.1",
      scene_id: sceneId,
      name: sceneId,
      entities,
      instances,
    }),
  );
  await page.waitForTimeout(400);
}

const ANCHOR_ENTITY = {
  id: "anchor",
  name: "Anchor",
  components: [
    {
      type_id: "editor.Transform2D",
      values: {
        translation: { x: 0, y: 0 },
        rotation: 0,
        scale: { x: 1, y: 1 },
      },
    },
  ],
};

// ── GUI driving ──────────────────────────────────────────────────────────────

function libraryLocator(page: Page) {
  return page.locator('[data-testid="scene-resource-library"]');
}

function byTestId(page: Page, testId: string) {
  return page.locator('[data-testid="' + testId + '"]');
}

async function openSceneLibrary(page: Page): Promise<void> {
  const lib = libraryLocator(page);
  if (!(await lib.isVisible().catch(() => false))) {
    await page.locator('[data-testid="hierarchy-resources-toggle"]').click();
  }
  await expect(lib).toBeVisible({ timeout: 15_000 });
}

async function searchLibrary(page: Page, text: string): Promise<void> {
  const search = libraryLocator(page).locator(
    '[data-testid="asset-search-input"]',
  );
  await search.fill(text);
}

async function waitInstanceCount(page: Page, count: number): Promise<void> {
  await expect
    .poll(async () => Object.keys(await getInstances(page)).length, {
      timeout: 30_000,
    })
    .toBe(count);
}

/** Place via the library row Place button driven entirely by keyboard. */
async function placeFromLibraryByKeyboard(
  page: Page,
  assetId: string,
  translationText: string,
): Promise<void> {
  const placeBtn = libraryLocator(page).locator(
    '[data-testid="asset-row-' + assetId + '"] [data-testid="asset-place-btn"]',
  );
  await expect(placeBtn).toBeVisible({ timeout: 30_000 });
  await placeBtn.focus();
  await expect(placeBtn).toBeFocused();
  await page.keyboard.press("Enter");
  const input = page.locator('[data-testid="prompt-dialog-input"]');
  await expect(input).toBeVisible({ timeout: 15_000 });
  await expect(input).toBeFocused();
  await input.fill(translationText);
  await page.keyboard.press("Enter");
  await expect(page.locator('[data-testid="prompt-dialog"]')).toHaveCount(0, {
    timeout: 15_000,
  });
}

/** Place via the library row Place button + confirm click. */
async function placeFromLibraryByClick(
  page: Page,
  assetId: string,
  translationText: string,
): Promise<void> {
  const placeBtn = libraryLocator(page).locator(
    '[data-testid="asset-row-' + assetId + '"] [data-testid="asset-place-btn"]',
  );
  await expect(placeBtn).toBeVisible({ timeout: 30_000 });
  await placeBtn.click();
  const input = page.locator('[data-testid="prompt-dialog-input"]');
  await expect(input).toBeVisible({ timeout: 15_000 });
  await input.fill(translationText);
  await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
  await expect(page.locator('[data-testid="prompt-dialog"]')).toHaveCount(0, {
    timeout: 15_000,
  });
}

/** Drag a resource row from the scene library and drop it on the canvas. */
async function dragAssetRowToCanvas(
  page: Page,
  assetId: string,
): Promise<void> {
  const outcome = await page.evaluate((id: string) => {
    const row = document.querySelector('[data-testid="asset-row-' + id + '"]');
    const canvas = document.querySelector('[data-testid="canvas-drop-target"]');
    if (!row || !canvas) {
      return "missing row=" + !!row + " canvas=" + !!canvas;
    }
    const rect = canvas.getBoundingClientRect();
    const dt = new DataTransfer();
    row.dispatchEvent(
      new DragEvent("dragstart", {
        bubbles: true,
        cancelable: true,
        dataTransfer: dt,
      }),
    );
    const payload = dt.getData("application/x-bevy-asset-id");
    if (payload !== id) return "dragstart payload mismatch: " + payload;
    const clientX = rect.left + rect.width / 2;
    const clientY = rect.top + rect.height / 2;
    const over = new DragEvent("dragover", {
      bubbles: true,
      cancelable: true,
      dataTransfer: dt,
      clientX,
      clientY,
    });
    canvas.dispatchEvent(over);
    if (!over.defaultPrevented) return "dragover not accepted";
    canvas.dispatchEvent(
      new DragEvent("drop", {
        bubbles: true,
        cancelable: true,
        dataTransfer: dt,
        clientX,
        clientY,
      }),
    );
    return "ok";
  }, assetId);
  expect(outcome).toBe("ok");
}

function definitionWindow(page: Page) {
  return byTestId(page, "asset-definition-window");
}

// ── AC1 ──────────────────────────────────────────────────────────────────────

test.describe("TASK-782 resource definition from Escena", () => {
  test("AC1: search + drag place two instances; the definition opens in its own window and returns to Escena", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    const hero = await seedTwoEntityAsset(page, "actors/task782_hero");
    const other = await seedSingleRootAsset(page, "actors/task782_other");
    await refreshGui(page);
    await loadScene(page, "task782-ac1", [ANCHOR_ENTITY]);
    await openSceneLibrary(page);

    const lib = libraryLocator(page);
    // The Scene surface hides authoring actions and keeps locate/place/definition.
    await expect(
      lib.locator('[data-testid="project-asset-browser"]'),
    ).toBeVisible();
    await expect(lib.locator('[data-testid="create-asset-btn"]')).toHaveCount(
      0,
    );
    await expect(lib.locator('[data-testid="import-bsn-btn"]')).toHaveCount(0);
    await expect(lib.locator('[data-testid="asset-delete-btn"]')).toHaveCount(
      0,
    );
    await expect(lib.locator('[data-testid="asset-open-btn"]')).toHaveCount(0);

    // Locate by text search; non-matching resources are filtered out.
    await searchLibrary(page, "task782_hero");
    await expect(byTestId(page, "asset-row-" + hero.assetId)).toBeVisible({
      timeout: 30_000,
    });
    await expect(byTestId(page, "asset-row-" + other.assetId)).toHaveCount(0);
    await searchLibrary(page, "no_such_resource_782");
    await expect(
      lib.locator('[data-testid="asset-browser-empty"]'),
    ).toContainText("no_such_resource_782");
    await searchLibrary(page, "task782_hero");
    await expect(byTestId(page, "asset-row-" + hero.assetId)).toBeVisible();

    // Instance #1: keyboard placement (Place button + Enter in the dialog).
    await placeFromLibraryByKeyboard(page, hero.assetId, "{x: 40, y: 60}");
    await waitInstanceCount(page, 1);

    // Instance #2: drag the resource row and drop it on the canvas.
    await dragAssetRowToCanvas(page, hero.assetId);
    await waitInstanceCount(page, 2);

    const instances = await getInstances(page);
    const entries = Object.values(instances);
    expect(entries).toHaveLength(2);
    for (const inst of entries) {
      expect(inst.asset_ref).toBe(hero.logicalPath);
    }
    const first = entries.find(
      (i: any) =>
        i.instance_components?.[0]?.values?.translation?.x === 40 &&
        i.instance_components?.[0]?.values?.translation?.y === 60,
    );
    expect(
      first,
      "keyboard placement keeps the typed translation",
    ).toBeTruthy();
    const second = entries.find(
      (i: any) => i.instance_id !== first.instance_id,
    );
    expect(second, "drag placement created a distinct instance").toBeTruthy();
    expect(second.asset_ref).toBe(hero.logicalPath);
    expect(second.instance_components?.[0]?.values?.translation).toBeTruthy();

    // Open the definition from the instance hierarchy row.
    const rootId = first.id_map?.root as string;
    const childId = first.id_map?.child as string;
    expect(rootId).toBe(first.instance_id + "_root");
    expect(childId).toBe(first.instance_id + "_child");
    const defBtn = page.locator(
      '[data-testid="hierarchy-open-definition-btn-' + rootId + '"]',
    );
    await expect(defBtn).toBeVisible({ timeout: 30_000 });
    await defBtn.click();

    const win = definitionWindow(page);
    await expect(win).toBeVisible({ timeout: 15_000 });
    await expect(byTestId(page, "definition-status")).toHaveAttribute(
      "data-status",
      "available",
      { timeout: 30_000 },
    );
    const entry = await getCatalogEntry(page, hero.logicalPath);
    expect(entry?.asset_id).toBe(hero.assetId);

    // Header distinguishes role, definition and override.
    await expect(byTestId(page, "definition-header-role")).toContainText(
      "Rol:",
    );
    await expect(byTestId(page, "definition-role-value")).toHaveText("actor");
    await expect(byTestId(page, "definition-header-definition")).toContainText(
      "Definición:",
    );
    await expect(byTestId(page, "definition-path-value")).toHaveText(
      hero.logicalPath,
    );
    await expect(byTestId(page, "definition-version-value")).toContainText(
      "v" + entry.current_version,
    );
    await expect(byTestId(page, "definition-asset-id-value")).toContainText(
      hero.assetId,
    );
    await expect(byTestId(page, "definition-entity-count-value")).toContainText(
      "2 entidad",
    );
    await expect(byTestId(page, "definition-header-override")).toContainText(
      "Override:",
    );
    await expect(byTestId(page, "definition-override-value")).toHaveText(
      first.instance_id + " · 0 override(s)",
    );

    // The definition body lists the definition entities and components.
    await expect(byTestId(page, "definition-entity-root")).toContainText(
      "T782Root",
    );
    await expect(byTestId(page, "definition-entity-child")).toContainText(
      "T782Child",
    );
    await expect(byTestId(page, "definition-entity-path-child")).toContainText(
      "/root/child",
    );
    await expect(
      byTestId(page, "definition-entity-components-child"),
    ).toContainText("editor.Transform2D");

    // The scene stays intact underneath and the asset slot is never opened.
    expect(Object.keys(await getInstances(page))).toHaveLength(2);
    await expect(byTestId(page, "asset-authoring-view")).toHaveCount(0);

    // "Volver a Escena" returns to the same scene.
    await byTestId(page, "asset-definition-back").click();
    await expect(win).toHaveCount(0);
    expect(Object.keys(await getInstances(page))).toHaveLength(2);
    await expect(byTestId(page, "hierarchy-entity-" + rootId)).toBeVisible();
    await expect(libraryLocator(page)).toBeVisible();

    // From the library the definition opens with no override owner.
    await searchLibrary(page, "task782_hero");
    await lib
      .locator(
        '[data-testid="asset-row-' +
          hero.assetId +
          '"] [data-testid="asset-definition-btn"]',
      )
      .click();
    await expect(win).toBeVisible({ timeout: 15_000 });
    await expect(byTestId(page, "definition-status")).toHaveAttribute(
      "data-status",
      "available",
      { timeout: 30_000 },
    );
    await expect(byTestId(page, "definition-role-value")).toHaveText("actor");
    await expect(byTestId(page, "definition-path-value")).toHaveText(
      hero.logicalPath,
    );
    await expect(byTestId(page, "definition-override-value")).toHaveText(
      "sin instancia",
    );

    // Escape also returns to Escena.
    await page.keyboard.press("Escape");
    await expect(win).toHaveCount(0);
    expect(Object.keys(await getInstances(page))).toHaveLength(2);
    expect(pageErrors, "no page errors in the AC1 journey").toEqual([]);
  });

  // ── AC2 ────────────────────────────────────────────────────────────────────

  test("AC2: asset-open/instance-place/components contrast identity and references; reopen keeps them and a local edit+revert never touches the second instance", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);

    // ── CLI/SDK side: same logical resource built through the CLI. ──
    const cliDir = fs.mkdtempSync(path.join(os.tmpdir(), "t782-cli-"));
    cliOk([
      "create",
      "--project-dir",
      cliDir,
      "--path",
      SCENE_REL,
      "--scene-id",
      "task782-cli",
      "--name",
      "Task782Cli",
    ]);
    const createdAsset = cliOk([
      "asset-create",
      "--project-dir",
      cliDir,
      "--logical-path",
      PARITY_LOGICAL,
      "--role",
      "actor",
    ]);
    expect(createdAsset.logical_path).toBe(PARITY_LOGICAL);
    cliOk([
      "asset-add-entity",
      "--project-dir",
      cliDir,
      "--logical-path",
      PARITY_LOGICAL,
      "--local-id",
      "root",
      "--name",
      "T782ParityRoot",
      "--local-path",
      "/root",
      "--components",
      JSON.stringify([
        {
          type_id: "editor.Transform2D",
          values: {
            translation: { x: 3, y: 4 },
            rotation: 0,
            scale: { x: 1, y: 1 },
          },
        },
      ]),
    ]);
    const cliOpened = cliOk([
      "asset-open",
      "--project-dir",
      cliDir,
      "--logical-path",
      PARITY_LOGICAL,
    ]);
    expect(cliOpened.asset_id).toBe(createdAsset.asset_id);
    expect(cliOpened.logical_path).toBe(PARITY_LOGICAL);
    expect(cliOpened.role).toBe("actor");
    expect(cliOpened.entity_count).toBe(1);
    expect(cliOpened.asset.entities).toHaveLength(1);
    expect(cliOpened.asset.entities[0].local_id).toBe("root");
    expect(cliOpened.asset.entities[0].components[0].type_id).toBe(
      "editor.Transform2D",
    );
    expect(
      cliOpened.asset.entities[0].components[0].values.translation,
    ).toEqual({ x: 3, y: 4 });
    const cliPlaced = cliOk([
      "instance-place",
      "--project-dir",
      cliDir,
      "--path",
      SCENE_REL,
      "--asset-ref",
      PARITY_LOGICAL,
      "--translation",
      JSON.stringify({ x: 10, y: 20 }),
    ]);
    const cliInstance = cliPlaced.instance;
    expect(cliInstance.instance_id).toMatch(/^inst_[0-9a-f]+$/);
    expect(cliInstance.asset_ref).toBe("actors/task782_parity");
    expect(cliInstance.id_map.root).toBe(cliInstance.instance_id + "_root");
    expect(Object.keys(cliInstance.id_map)).toEqual(["root"]);
    expect(cliInstance.instance_components).toHaveLength(1);
    expect(cliInstance.instance_components[0].type_id).toBe(
      "editor.Transform2D",
    );
    expect(cliInstance.instance_components[0].values.translation).toEqual({
      x: 10,
      y: 20,
    });
    // Reopen through the open command: identity and references persist.
    const cliReopened = cliOk([
      "open",
      "--project-dir",
      cliDir,
      "--path",
      SCENE_REL,
    ]);
    expect(cliReopened.scene.instances[cliInstance.instance_id]).toEqual(
      cliInstance,
    );
    const cliOpenedAgain = cliOk([
      "asset-open",
      "--project-dir",
      cliDir,
      "--logical-path",
      PARITY_LOGICAL,
    ]);
    expect(cliOpenedAgain.asset_id).toBe(cliOpened.asset_id);
    expect(cliOpenedAgain.version).toBe(cliOpened.version);
    expect(cliOpenedAgain.revision).toBe(cliOpened.revision);

    // ── GUI side: same logical resource and instance through Escena. ──
    const parity = await seedSingleRootAsset(page, PARITY_LOGICAL);
    const hero = await seedTwoEntityAsset(page, "actors/task782_hero");
    await refreshGui(page);
    await loadScene(page, "task782-ac2", [ANCHOR_ENTITY]);
    await openSceneLibrary(page);

    await searchLibrary(page, "task782_parity");
    await placeFromLibraryByClick(page, parity.assetId, "{x: 10, y: 20}");
    await waitInstanceCount(page, 1);
    await searchLibrary(page, "task782_hero");
    await placeFromLibraryByClick(page, hero.assetId, "{x: 10, y: 20}");
    await waitInstanceCount(page, 2);
    await placeFromLibraryByClick(page, hero.assetId, "{x: 30, y: 40}");
    await waitInstanceCount(page, 3);

    const instances = await getInstances(page);
    const all = Object.values(instances);
    const parityInst = all.find((i: any) => i.asset_ref === PARITY_LOGICAL);
    const heroInsts = all
      .filter((i: any) => i.asset_ref === hero.logicalPath)
      .sort((a: any, b: any) => a.instance_id.localeCompare(b.instance_id));
    expect(parityInst, "parity instance placed").toBeTruthy();
    expect(heroInsts).toHaveLength(2);
    const hero1 = heroInsts[0];
    const hero2 = heroInsts[1];

    // GUI identity/references vs the CLI instance for the same logical resource.
    expect(parityInst.instance_id).toMatch(/^inst_[0-9a-f]+$/);
    expect(parityInst.asset_ref).toBe(cliInstance.asset_ref);
    expect(Object.keys(parityInst.id_map)).toEqual(
      Object.keys(cliInstance.id_map),
    );
    expect(parityInst.id_map.root).toBe(parityInst.instance_id + "_root");
    expect(parityInst.instance_components[0].type_id).toBe(
      cliInstance.instance_components[0].type_id,
    );
    expect(parityInst.instance_components[0].values.translation).toEqual(
      cliInstance.instance_components[0].values.translation,
    );

    // GUI definition window vs asset-open: role, logical path, entity count;
    // the read-model carries the same entity/component the CLI reads back.
    await searchLibrary(page, "task782_parity");
    await libraryLocator(page)
      .locator(
        '[data-testid="asset-row-' +
          parity.assetId +
          '"] [data-testid="asset-definition-btn"]',
      )
      .click();
    const win = definitionWindow(page);
    await expect(win).toBeVisible({ timeout: 15_000 });
    await expect(byTestId(page, "definition-status")).toHaveAttribute(
      "data-status",
      "available",
      { timeout: 30_000 },
    );
    await expect(byTestId(page, "definition-role-value")).toHaveText(
      cliOpened.role,
    );
    await expect(byTestId(page, "definition-path-value")).toHaveText(
      cliOpened.logical_path,
    );
    await expect(byTestId(page, "definition-entity-count-value")).toContainText(
      String(cliOpened.entity_count) + " entidad",
    );
    await expect(
      byTestId(page, "definition-entity-components-root"),
    ).toContainText("editor.Transform2D");
    const parityEntry = await getCatalogEntry(page, PARITY_LOGICAL);
    expect(parityEntry?.asset_id).toBe(parity.assetId);
    await expect(byTestId(page, "definition-version-value")).toContainText(
      "v" + parityEntry.current_version,
    );
    await expect(byTestId(page, "definition-asset-id-value")).toContainText(
      parity.assetId,
    );
    expect(parityInst.asset_version_seen).toBe(parityEntry.current_version);

    const model = await readDefinitionModel(page, PARITY_LOGICAL);
    expect(model.status).toBe("available");
    expect(model.asset_id).toBe(parity.assetId);
    expect(model.role).toBe(cliOpened.role);
    expect(model.entity_count).toBe(cliOpened.entity_count);
    expect(model.definition.entities[0].local_id).toBe(
      cliOpened.asset.entities[0].local_id,
    );
    expect(model.definition.entities[0].components[0].type_id).toBe(
      cliOpened.asset.entities[0].components[0].type_id,
    );
    expect(
      model.definition.entities[0].components[0].values.translation,
    ).toEqual(cliOpened.asset.entities[0].components[0].values.translation);
    await page.keyboard.press("Escape");
    await expect(win).toHaveCount(0);

    // ── Reopen: save + full page reload + load_project + load_scene. ──
    await page.evaluate(async (sid: string) => {
      await (window as any).__editorTest__.save_scene(sid);
    }, "task782-ac2");
    const beforeReload = await getInstances(page);
    await page.reload();
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.evaluate(() => {
      document.querySelector('[data-testid="welcome-overlay"]')?.remove();
    });
    await waitForBridge(page);
    await page.evaluate(async (sid: string) => {
      const w = window as any;
      try {
        await w.__editorTest__.load_project();
      } catch {
        // Fresh-profile fallback: load_scene below still reads OPFS.
      }
      w.__setEditorMode?.("scene");
      await w.__editorTest__.load_scene(sid);
    }, "task782-ac2");
    await waitInstanceCount(page, 3);
    const afterReload = await getInstances(page);
    expect(
      afterReload,
      "instances keep identity and references after reopen",
    ).toEqual(beforeReload);

    const heroEntry = await getCatalogEntry(page, hero.logicalPath);
    expect(heroEntry?.asset_id).toBe(hero.assetId);

    // Definition after reopen: identity from the rebuilt catalog matches.
    await page
      .locator(
        '[data-testid="instance-open-definition-btn-' +
          hero1.instance_id +
          '"]',
      )
      .click();
    await expect(win).toBeVisible({ timeout: 15_000 });
    await expect(byTestId(page, "definition-status")).toHaveAttribute(
      "data-status",
      "available",
      { timeout: 30_000 },
    );
    await expect(byTestId(page, "definition-role-value")).toHaveText("actor");
    await expect(byTestId(page, "definition-path-value")).toHaveText(
      hero.logicalPath,
    );
    await expect(byTestId(page, "definition-version-value")).toContainText(
      "v" + heroEntry.current_version,
    );
    await expect(byTestId(page, "definition-asset-id-value")).toContainText(
      hero.assetId,
    );
    await expect(byTestId(page, "definition-entity-count-value")).toContainText(
      "2 entidad",
    );
    await expect(byTestId(page, "definition-override-value")).toHaveText(
      hero1.instance_id + " · 0 override(s)",
    );
    await expect(byTestId(page, "definition-entity-root")).toContainText(
      "T782Root",
    );
    await expect(byTestId(page, "definition-entity-child")).toContainText(
      "T782Child",
    );
    const heroModel = await readDefinitionModel(page, hero.logicalPath);
    expect(heroModel.status).toBe("available");
    expect(heroModel.asset_id).toBe(hero.assetId);
    expect(heroModel.version).toBe(heroEntry.current_version);
    expect(heroModel.entity_count).toBe(2);
    expect(heroModel.role).toBe("actor");
    await page.keyboard.press("Escape");
    await expect(win).toHaveCount(0);

    // ── Local edit on instance 1 + revert never change instance 2. ──
    const hero2Before = JSON.parse(
      JSON.stringify(afterReload[hero2.instance_id]),
    );
    const child1Row = page.locator(
      '[data-testid="hierarchy-entity-' + hero1.id_map.child + '"]',
    );
    await expect(child1Row).toBeVisible({ timeout: 30_000 });
    await expect(child1Row).toContainText("T782Child");
    await child1Row.click();
    const tx = byTestId(page, "field-translation-x");
    await expect(tx).toHaveValue("3", { timeout: 15_000 });
    await tx.fill("42");
    await tx.blur();

    await expect
      .poll(
        async () => {
          const inst = (await getInstances(page))[hero1.instance_id];
          return (inst?.component_overrides ?? []).some(
            (p: any) =>
              p.target_local_id === "child" &&
              p.component_type_id === "editor.Transform2D" &&
              p.field_path?.[0] === "translation" &&
              p.value?.x === 42,
          );
        },
        { timeout: 20_000 },
      )
      .toBe(true);
    await expect(byTestId(page, "override-indicator-translation")).toBeAttached(
      {
        timeout: 15_000,
      },
    );
    const duringEdit = await getInstances(page);
    expect(duringEdit[hero2.instance_id]).toEqual(hero2Before);
    expect(
      duringEdit[hero2.instance_id].component_overrides ?? [],
    ).toHaveLength(0);

    await byTestId(page, "revert-override-translation").click();
    await expect(byTestId(page, "override-reverted-banner")).toBeVisible({
      timeout: 15_000,
    });
    await expect
      .poll(
        async () => {
          const inst = (await getInstances(page))[hero1.instance_id];
          return (inst?.component_overrides ?? []).length;
        },
        { timeout: 20_000 },
      )
      .toBe(0);
    const afterRevert = await getInstances(page);
    expect(afterRevert[hero2.instance_id]).toEqual(hero2Before);
    expect(afterRevert[hero1.instance_id].asset_ref).toBe(hero.logicalPath);
    expect(afterRevert[hero1.instance_id].id_map).toEqual(hero1.id_map);
    await expect(
      page.locator(
        '[data-testid="hierarchy-entity-' + hero2.id_map.child + '"]',
      ),
    ).toContainText("T782Child");
    expect(pageErrors, "no page errors in the AC2 journey").toEqual([]);
  });

  // ── AC3 ────────────────────────────────────────────────────────────────────

  test("AC3: missing resource and incompatible role keep the scene and explain the allowed action; same placement by keyboard", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    const composable = await seedSingleRootAsset(
      page,
      "actors/task782_composable",
    );
    const rules = await seedSingleRootAsset(page, "actors/task782_rules");
    await refreshGui(page);
    await makeAssetLogicRole(page, rules.assetId, rules.logicalPath);

    const MISSING_REF = "actors/task782_missing";
    const missingInstance = (id: string, t: { x: number; y: number }) => ({
      instance_id: id,
      asset_ref: MISSING_REF,
      asset_version_seen: 1,
      id_map: {},
      instance_components: [
        { type_id: "editor.Transform2D", values: { translation: t } },
      ],
      component_overrides: [],
      orphaned_component_overrides: [],
    });
    await loadScene(page, "task782-ac3", [ANCHOR_ENTITY], {
      inst_deadbeef0001: missingInstance("inst_deadbeef0001", {
        x: 7,
        y: 9,
      }),
      inst_deadbeef0002: missingInstance("inst_deadbeef0002", {
        x: 11,
        y: 13,
      }),
    });
    await expect(byTestId(page, "instance-row-inst_deadbeef0001")).toBeVisible({
      timeout: 30_000,
    });
    expect(Object.keys(await getInstances(page)).sort()).toEqual([
      "inst_deadbeef0001",
      "inst_deadbeef0002",
    ]);
    expect((await getSceneSnapshot(page)).entities).toHaveLength(1);

    const win = definitionWindow(page);
    const blocked = byTestId(page, "definition-blocked");

    // ── Missing resource: blocked status, allowed actions, scene kept. ──
    await byTestId(
      page,
      "instance-open-definition-btn-inst_deadbeef0001",
    ).click();
    await expect(win).toBeVisible({ timeout: 15_000 });
    await expect(blocked).toHaveAttribute("data-status", "missing_asset", {
      timeout: 30_000,
    });
    await expect(blocked).toHaveAttribute(
      "data-allowed-actions",
      "reassign_asset,remove_instance,browse_resources",
    );
    await expect(byTestId(page, "definition-blocked-title")).toHaveText(
      "Recurso ausente",
    );
    await expect(byTestId(page, "definition-blocked-message")).toContainText(
      "no está en el catálogo",
    );
    await expect(byTestId(page, "definition-blocked-message")).toContainText(
      "La escena se mantiene sin cambios",
    );
    await expect(byTestId(page, "definition-blocked-reason")).toContainText(
      "not in the project catalog",
    );
    await expect(byTestId(page, "definition-action-browse")).toBeVisible();
    await expect(byTestId(page, "definition-action-remove")).toBeVisible();
    const reassignSelect = byTestId(page, "definition-reassign-select");
    await expect(reassignSelect).toBeVisible();
    const optionValues = await reassignSelect
      .locator("option")
      .evaluateAll((opts) => opts.map((o) => (o as HTMLOptionElement).value));
    expect(optionValues).toContain(composable.assetId);
    expect(optionValues).not.toContain(rules.assetId);
    // Scene untouched while the blocked definition is open.
    expect(Object.keys(await getInstances(page)).sort()).toEqual([
      "inst_deadbeef0001",
      "inst_deadbeef0002",
    ]);
    expect((await getSceneSnapshot(page)).entities).toHaveLength(1);

    // Allowed action: remove the broken instance that owns the window
    // (instance 1); instance 2 stays untouched in the scene.
    await byTestId(page, "definition-action-remove").click();
    await expect(win).toHaveCount(0, { timeout: 15_000 });
    await expect
      .poll(async () => Object.keys(await getInstances(page)).sort(), {
        timeout: 20_000,
      })
      .toEqual(["inst_deadbeef0002"]);
    expect((await getSceneSnapshot(page)).entities).toHaveLength(1);

    // Allowed action: browse another resource routes to the scene library.
    await byTestId(
      page,
      "instance-open-definition-btn-inst_deadbeef0002",
    ).click();
    await expect(win).toBeVisible({ timeout: 15_000 });
    await expect(byTestId(page, "definition-action-browse")).toBeVisible({
      timeout: 30_000,
    });
    await byTestId(page, "definition-action-browse").click();
    await expect(win).toHaveCount(0);
    await expect(libraryLocator(page)).toBeVisible({ timeout: 15_000 });
    expect(Object.keys(await getInstances(page))).toEqual([
      "inst_deadbeef0002",
    ]);
    expect((await getSceneSnapshot(page)).entities).toHaveLength(1);

    // Allowed action: reassign the broken instance to a composable resource.
    await byTestId(
      page,
      "instance-open-definition-btn-inst_deadbeef0002",
    ).click();
    await expect(win).toBeVisible({ timeout: 15_000 });
    await expect(byTestId(page, "definition-reassign-select")).toBeVisible({
      timeout: 30_000,
    });
    await byTestId(page, "definition-reassign-select").selectOption(
      composable.assetId,
    );
    await byTestId(page, "definition-action-reassign").click();
    await expect(byTestId(page, "definition-status")).toHaveAttribute(
      "data-status",
      "available",
      { timeout: 30_000 },
    );
    await expect(byTestId(page, "definition-role-value")).toHaveText("actor");
    await expect(byTestId(page, "definition-path-value")).toHaveText(
      composable.logicalPath,
    );
    await expect(byTestId(page, "definition-override-value")).toHaveText(
      "inst_deadbeef0002 · 0 override(s)",
    );
    const composableEntry = await getCatalogEntry(page, composable.logicalPath);
    await expect
      .poll(
        async () => (await getInstances(page)).inst_deadbeef0002?.asset_ref,
        { timeout: 20_000 },
      )
      .toBe(composable.logicalPath);
    expect(
      (await getInstances(page)).inst_deadbeef0002.asset_version_seen,
    ).toBe(composableEntry.current_version);
    expect((await getSceneSnapshot(page)).entities).toHaveLength(1);
    await byTestId(page, "asset-definition-back").click();
    await expect(win).toHaveCount(0);

    // ── Incompatible role: same keyboard placement explains the refusal. ──
    await openSceneLibrary(page);
    await searchLibrary(page, "task782_rules");
    const rulesRow = libraryLocator(page).locator(
      '[data-testid="asset-row-' + rules.assetId + '"]',
    );
    await expect(rulesRow).toBeVisible({ timeout: 30_000 });
    await expect(
      rulesRow.locator('[data-testid="asset-role-badge"]'),
    ).toHaveText("logic");
    await placeFromLibraryByKeyboard(page, rules.assetId, "{x: 5, y: 6}");
    const refusal = byTestId(page, "confirm-dialog");
    await expect(refusal).toBeVisible({ timeout: 30_000 });
    await expect(refusal).toContainText("No se puede colocar");
    await expect(refusal).toContainText(
      "El rol «logic» no se puede colocar como instancia en la escena.",
    );
    await expect(refusal).toContainText("La escena se mantiene sin cambios.");
    await expect(refusal).toContainText(
      "Acción permitida: elegir otro recurso en la biblioteca.",
    );
    await byTestId(page, "confirm-dialog-confirm-btn").click();
    await expect(refusal).toHaveCount(0);
    expect(Object.keys(await getInstances(page))).toEqual([
      "inst_deadbeef0002",
    ]);
    expect((await getSceneSnapshot(page)).entities).toHaveLength(1);

    // Opening the incompatible resource definition explains the same status.
    await rulesRow.locator('[data-testid="asset-definition-btn"]').click();
    await expect(win).toBeVisible({ timeout: 15_000 });
    await expect(blocked).toHaveAttribute("data-status", "incompatible_role", {
      timeout: 30_000,
    });
    await expect(blocked).toHaveAttribute(
      "data-allowed-actions",
      "browse_resources",
    );
    await expect(byTestId(page, "definition-blocked-title")).toHaveText(
      "Rol incompatible",
    );
    await expect(byTestId(page, "definition-blocked-message")).toContainText(
      "El rol «logic» no se puede colocar como instancia en la escena.",
    );
    await expect(byTestId(page, "definition-blocked-message")).toContainText(
      "La escena se mantiene sin cambios",
    );
    await expect(byTestId(page, "definition-blocked-reason")).toContainText(
      "Role 'logic' cannot be placed as a scene instance",
    );
    await expect(byTestId(page, "definition-role-value")).toHaveText("logic");
    await expect(byTestId(page, "definition-path-value")).toHaveText(
      rules.logicalPath,
    );
    await expect(byTestId(page, "definition-override-value")).toHaveText(
      "sin instancia",
    );
    await expect(byTestId(page, "definition-action-browse")).toBeVisible();
    await expect(byTestId(page, "definition-action-reassign")).toHaveCount(0);
    await expect(byTestId(page, "definition-action-remove")).toHaveCount(0);
    // Scene still untouched.
    expect(Object.keys(await getInstances(page))).toEqual([
      "inst_deadbeef0002",
    ]);
    expect((await getSceneSnapshot(page)).entities).toHaveLength(1);

    await byTestId(page, "asset-definition-back").click();
    await expect(win).toHaveCount(0);
    expect(Object.keys(await getInstances(page))).toEqual([
      "inst_deadbeef0002",
    ]);
    expect(pageErrors, "no page errors in the AC3 journey").toEqual([]);
  });
});
