/**
 * TASK-523 (DIST-04) — project backup export/import round-trip.
 *
 * Characterization this spec pins (measured before the fix: no
 * export/import existed at all — TASK-40 left a Python spike):
 *  - The project lives ONLY in OPFS of the current origin. A new
 *    origin/profile starts empty; unsaved scene edits (engine
 *    session) and the active code draft (editor refs) never reach
 *    OPFS until saved.
 *  - Export (File → Export Project Backup…) writes the whole OPFS
 *    tree as the deterministic TASK-40 zip + manifest; a dirty
 *    code draft is folded over its persisted source.
 *  - Import (File → Import Project Backup…) validates the whole
 *    set before writing, resolves dirty destination work through
 *    the TASK-538/TASK-28 guards, asks an explicit replacement
 *    confirmation when the destination holds a project, and only
 *    then restores + reloads.
 *
 * Test 1 walks the real route across TWO origins (53123 → 53124,
 * separate OPFS): two saved scenes + a binary resource + a dirty
 * code draft in A; export; B starts with an empty OPFS; import in
 * B; file set + per-file SHA-256, scene contents and the code
 * draft are verified bit-exact in B.
 *
 * Test 2 pins the failure lanes on a dirty destination: corrupt
 * and zip-slip backups are rejected without touching OPFS, and a
 * valid import over dirty work asks (Cancel preserves edit+dirty;
 * Discard → replacement confirmation → restore replaces).
 *
 * Run: ./node_modules/.bin/playwright test \
 *   tests/task523-project-backup.spec.ts \
 *   --config=playwright.task523.config.ts   (ports 53123/53124)
 */
import { expect, Page, test } from "@playwright/test";
import { createHash } from "node:crypto";
import { copyFileSync, mkdirSync, writeFileSync } from "node:fs";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { dismissOnboardingIfVisible } from "./helpers/canonical-ui";

const ORIGIN_A = "http://localhost:53123";
const ORIGIN_B = "http://localhost:53124";
const WASM_LOAD_TIMEOUT = 120_000;
const LOAD_TIMEOUT = 30_000;
const SCENE_A = "Backup523A";
const SCENE_B = "Backup523B";
const DRAFT_MARKER = "// DRAFT523_MARKER unsaved code draft";
const BINARY_BYTES = [0, 1, 2, 250, 251, 252, 10, 13, 42];
const ZIP_OUT_DIR = "/tmp/task523";
const ZIP_PATH = `${ZIP_OUT_DIR}/project-backup.zip`;

// ── shared GUI helpers (mirrors task538-open-sample-guard.spec.ts) ──

async function tabCount(page: Page): Promise<number> {
  return page
    .locator('[data-testid="scene-tabs"] .scene-tab:not(.scene-tab-new-btn)')
    .count();
}

async function hierarchyCount(page: Page): Promise<number> {
  return page.locator('[data-testid^="hierarchy-entity-"]').count();
}

async function expectHierarchy(page: Page, n: number): Promise<void> {
  await expect
    .poll(async () => hierarchyCount(page), { timeout: 20_000 })
    .toBe(n);
}

function activeDirtyDot(page: Page) {
  return page.locator(
    '[data-testid="scene-tabs"] .scene-tab.active .scene-tab-dirty-dot',
  );
}

async function snapshot(page: Page) {
  return page.evaluate(async () => {
    const w = window as any;
    const raw = w.__editorTest__.get_scene_snapshot();
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  });
}

async function openFreshEditor(page: Page, origin: string): Promise<void> {
  await page.setViewportSize({ width: 1600, height: 1000 });
  await page.goto(`${origin}/?skip-welcome=1`);
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForTimeout(1000);
  await dismissOnboardingIfVisible(page);
  await expect.poll(async () => tabCount(page), { timeout: 30_000 }).toBe(1);
}

async function createSceneViaPrompt(page: Page, name: string): Promise<void> {
  await page.locator('[data-testid="scene-tab-new-btn"]').click();
  await page.locator('[data-testid="prompt-dialog-input"]').fill(name);
  await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
  await expect(page.locator(`[data-testid="scene-tab-${name}"]`)).toBeVisible({
    timeout: 30_000,
  });
}

async function expectCurrentScene(page: Page, name: string): Promise<void> {
  await expect(
    page.locator('[data-testid="mode-context-bar-target"]'),
  ).toContainText(name, { timeout: 20_000 });
  await expect(page.locator(`[data-testid="scene-tab-${name}"]`)).toHaveClass(
    /active/,
    { timeout: 20_000 },
  );
}

/** Click a tab; resolve a possible unsaved guard by discarding. */
async function clickTabDiscardingIfGuarded(
  page: Page,
  name: string,
): Promise<void> {
  await page.locator(`[data-testid="scene-tab-${name}"]`).click();
  const dialog = page.locator('[data-testid="unsaved-dialog"]');
  const guarded = await dialog
    .waitFor({ state: "visible", timeout: 4_000 })
    .then(() => true)
    .catch(() => false);
  if (guarded) {
    await page.locator('[data-testid="unsaved-discard-btn"]').click();
  }
  await expectCurrentScene(page, name);
}

async function addEntity(page: Page): Promise<void> {
  await page.locator('[data-testid="add-entity-btn"]').first().click();
  await page.waitForTimeout(1200);
}

async function saveCurrentScene(page: Page, name: string): Promise<void> {
  await page.keyboard.press("Control+s");
  await expect(page.locator('[data-testid="toast-success"]')).toContainText(
    `Saved scene "${name}"`,
    { timeout: 20_000 },
  );
  await expect(activeDirtyDot(page)).toHaveCount(0);
}

/** Create + switch to a scene holding one entity, then save it clean. */
async function buildSavedScene(page: Page, name: string): Promise<void> {
  await createSceneViaPrompt(page, name);
  await clickTabDiscardingIfGuarded(page, name);
  await expectHierarchy(page, 0);
  await addEntity(page);
  await expectHierarchy(page, 1);
  await saveCurrentScene(page, name);
}

/**
 * path → sha256 hex for every OPFS *project* file (production
 * bridges). `dock-prefs.json` is editor UI state sharing the
 * namespace, not project data — backups exclude it, so snapshots
 * do too.
 */
async function opfsSnapshot(
  page: Page,
): Promise<Record<string, string>> {
  return page.evaluate(async () => {
    const w = window as any;
    const tree = await w.opfs_list_tree("");
    const paths: string[] = (tree.ok ? tree.value : []).filter(
      (p: string) => p !== "dock-prefs.json",
    );
    const out: Record<string, string> = {};
    for (const path of paths) {
      const loaded = await w.opfs_load_binary(path);
      const bytes: Uint8Array = loaded.ok ? loaded.value : new Uint8Array();
      const digest = await crypto.subtle.digest("SHA-256", bytes);
      out[path] = [...new Uint8Array(digest)]
        .map((b) => b.toString(16).padStart(2, "0"))
        .join("");
    }
    return out;
  });
}

async function openFileMenu(page: Page): Promise<void> {
  await page.locator('[data-testid="menu-file"] .menu-trigger').click();
  await expect(
    page.locator('[data-testid="export-project-backup-btn"]'),
  ).toBeVisible({ timeout: 15_000 });
}

async function openCodeEditor(page: Page): Promise<void> {
  const trigger = page.locator('[data-testid="menu-tools"] .menu-trigger');
  const dropdown = page.locator(
    '[data-testid="menu-dropdown"][aria-label="Tools menu"]',
  );
  await expect(trigger).toBeVisible({ timeout: 30_000 });
  await expect
    .poll(
      async () => {
        if (await dropdown.isVisible()) return true;
        await trigger.click({ timeout: 5_000 }).catch(() => undefined);
        return dropdown.isVisible();
      },
      { timeout: 30_000 },
    )
    .toBe(true);
  await dropdown.locator('[data-testid="menu-item-code-editor"]').click();
  // The code surface lazy-loads; a dev-server module fetch can fail
  // transiently (observed: "Failed to fetch dynamically imported
  // module .../CodeEditor.tsx" with a Reintentar affordance) — ride
  // the product's own retry instead of failing the journey on it.
  await expect
    .poll(
      async () => {
        if (await page.locator('[data-testid="code-editor"]').isVisible().catch(() => false)) {
          return true;
        }
        const retry = page.getByRole("button", { name: "Reintentar" });
        if (await retry.isVisible().catch(() => false)) {
          await retry.click().catch(() => undefined);
        }
        return false;
      },
      { timeout: 45_000 },
    )
    .toBe(true);
}

/**
 * Pick `zipPath` in the import file picker; resolves a possible
 * first-run dirty guard (fresh default scene stamp) by discarding
 * when `discardGuard` is set — callers asserting guard behavior
 * handle the dialog themselves and pass false.
 */
async function pickImportFile(
  page: Page,
  zipPath: string,
  discardGuard: boolean,
): Promise<void> {
  await openFileMenu(page);
  await page.locator('[data-testid="import-project-backup-btn"]').click();
  // Repo pattern for product file inputs (bsn/import-dialog specs):
  // drive the handler-created hidden input by testid.
  await page
    .locator('[data-testid="project-backup-file-input"]')
    .setInputFiles(zipPath);
  if (discardGuard) {
    const dialog = page.locator('[data-testid="unsaved-dialog"]');
    const guarded = await dialog
      .waitFor({ state: "visible", timeout: 4_000 })
      .then(() => true)
      .catch(() => false);
    if (guarded) {
      await page.locator('[data-testid="unsaved-discard-btn"]').click();
    }
  }
}

// ── node-side minimal STORE zip builder (independent fixture) ───────

function crc32(bytes: Uint8Array): number {
  let crc = 0xffffffff;
  for (let i = 0; i < bytes.length; i += 1) {
    let c = (crc ^ bytes[i]) & 0xff;
    for (let k = 0; k < 8; k += 1) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    crc = (c ^ (crc >>> 8)) >>> 0;
  }
  return (crc ^ 0xffffffff) >>> 0;
}

function buildZip(entries: Array<{ path: string; data: Buffer }>): Buffer {
  const chunks: Buffer[] = [];
  const central: Buffer[] = [];
  let offset = 0;
  const push = (c: Buffer): void => {
    chunks.push(c);
    offset += c.length;
  };
  for (const e of entries) {
    const name = Buffer.from(e.path, "utf8");
    const crc = crc32(e.data);
    const at = offset;
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt32LE(crc, 14);
    local.writeUInt32LE(e.data.length, 18);
    local.writeUInt32LE(e.data.length, 22);
    local.writeUInt16LE(name.length, 26);
    push(local);
    push(name);
    push(e.data);
    const cen = Buffer.alloc(46);
    cen.writeUInt32LE(0x02014b50, 0);
    cen.writeUInt32LE(crc, 16);
    cen.writeUInt32LE(e.data.length, 20);
    cen.writeUInt32LE(e.data.length, 24);
    cen.writeUInt16LE(name.length, 28);
    cen.writeUInt32LE(at, 42);
    central.push(cen, name);
  }
  const centralStart = offset;
  let centralSize = 0;
  for (const c of central) {
    push(c);
    centralSize += c.length;
  }
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(entries.length, 8);
  end.writeUInt16LE(entries.length, 10);
  end.writeUInt32LE(centralSize, 12);
  end.writeUInt32LE(centralStart, 16);
  push(end);
  return Buffer.concat(chunks);
}

/** A valid backup (external builder) carrying scene "Imported523". */
function buildValidBackupZip(): Buffer {
  const files = new Map<string, Buffer>([
    [
      "project.json",
      Buffer.from(
        JSON.stringify({
          version: "0.1",
          name: "imported523",
          scenes: ["Imported523"],
          schemas: [],
          active_scene: "Imported523",
          scene_assets: [],
          worlds: [],
          active_world: null,
        }),
        "utf8",
      ),
    ],
    [
      "scenes/Imported523.scene.json",
      Buffer.from(
        '{"version":"1","scene_id":"imported523","name":"Imported523","entities":[]}',
        "utf8",
      ),
    ],
  ]);
  const manifest = {
    format: "bevy2d-project-backup",
    version: 1,
    files: [...files.entries()]
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([path, data]) => ({
        path,
        bytes: data.length,
        sha256: createHash("sha256").update(data).digest("hex"),
      })),
    codeDraft: null,
    excluded: [],
  };
  return buildZip([
    ...[...files.entries()].map(([path, data]) => ({ path, data })),
    {
      path: "backup-manifest.json",
      data: Buffer.from(`${JSON.stringify(manifest, null, 2)}\n`, "utf8"),
    },
  ]);
}

// ── tests ────────────────────────────────────────────────────────────

test.describe("TASK-523 project backup", () => {
  test("export in origin A → import in clean origin B reproduces scenes, binary and code draft", async ({
    browser,
  }) => {
    test.setTimeout(900_000);
    mkdirSync(ZIP_OUT_DIR, { recursive: true });

    // ── Origin A: build the project ──
    const ctxA = await browser.newContext({ acceptDownloads: true });
    const pageA = await ctxA.newPage();
    pageA.setDefaultTimeout(30_000);
    await openFreshEditor(pageA, ORIGIN_A);
    await buildSavedScene(pageA, SCENE_A);
    await buildSavedScene(pageA, SCENE_B);

    // Binary asset through the production OPFS binary bridge.
    const binaryWrite = await pageA.evaluate(async (bytes: number[]) => {
      const w = window as any;
      return w.opfs_save_binary(
        "resources/backup523.bin",
        new Uint8Array(bytes),
      );
    }, BINARY_BYTES);
    expect(binaryWrite.ok).toBe(true);

    // Dirty code draft: create a source file, type, never save.
    await openCodeEditor(pageA);
    const created = await pageA.evaluate(async () => {
      const fn = (window as any).__editorTest__.create_source_file;
      const normalize = (v: any): any =>
        v instanceof Map
          ? Object.fromEntries([...v.entries()].map(([k, val]) => [k, normalize(val)]))
          : Array.isArray(v)
            ? v.map(normalize)
            : v;
      try {
        return normalize(await fn("backup523", "backup523.rs"));
      } catch (e: any) {
        return { ok: false, error: e?.message ?? String(e) };
      }
    });
    const parsedCreated =
      typeof created === "string" ? JSON.parse(created) : created;
    expect(parsedCreated?.ok, JSON.stringify(created)).toBe(true);
    await expect(pageA.getByText("backup523.rs")).toBeVisible({
      timeout: 10_000,
    });
    await pageA.getByText("backup523.rs").click();
    await pageA.locator(".cm-content").click();
    await pageA.keyboard.type(DRAFT_MARKER);
    await expect(pageA.getByText("unsaved", { exact: false }).first()).toBeVisible({
      timeout: 10_000,
    });

    const snapshotA = await opfsSnapshot(pageA);
    expect(Object.keys(snapshotA)).toContain("resources/backup523.bin");
    expect(Object.keys(snapshotA)).toContain("scenes/Backup523A.scene.json");
    expect(Object.keys(snapshotA)).toContain("scenes/Backup523B.scene.json");

    // ── Export ──
    await openFileMenu(pageA);
    const downloadPromise = pageA.waitForEvent("download", {
      timeout: 30_000,
    });
    await pageA.locator('[data-testid="export-project-backup-btn"]').click();
    const download = await downloadPromise;
    expect(download.suggestedFilename()).toBe("bevy2d-project-backup.zip");
    const downloadedPath = await download.path();
    expect(downloadedPath).toBeTruthy();
    copyFileSync(downloadedPath!, ZIP_PATH);
    await expect(pageA.locator('[data-testid="toast-success"]')).toContainText(
      "Exported project backup",
      { timeout: 20_000 },
    );
    await expect(pageA.locator('[data-testid="toast-success"]')).toContainText(
      "unsaved code draft (sources/backup523.rs)",
      { timeout: 20_000 },
    );
    await ctxA.close();

    // ── Origin B: clean OPFS, import ──
    const ctxB = await browser.newContext({ acceptDownloads: true });
    const pageB = await ctxB.newPage();
    pageB.setDefaultTimeout(30_000);
    await openFreshEditor(pageB, ORIGIN_B);
    // Clean origin: no project files at all — only the editor's own
    // dock-prefs.json UI state has been written by boot.
    const rawTreeB = await pageB.evaluate(async () => {
      const w = window as any;
      const tree = await w.opfs_list_tree("");
      return tree.ok ? tree.value : [`LIST FAILED: ${tree.error}`];
    });
    expect(rawTreeB).toEqual(["dock-prefs.json"]);
    const snapshotBefore = await opfsSnapshot(pageB);
    expect(Object.keys(snapshotBefore)).toEqual([]);

    await pickImportFile(pageB, ZIP_PATH, true);
    // Empty destination: no replacement confirmation.
    await expect(pageB.locator('[data-testid="confirm-dialog"]')).toHaveCount(0);
    await expect(pageB.locator('[data-testid="toast-success"]')).toContainText(
      "Imported project backup",
      { timeout: 30_000 },
    );
    await expect(pageB.locator('[data-testid="toast-success"]')).toContainText(
      "sources/backup523.rs",
      { timeout: 30_000 },
    );

    // Bit-exact reproduction: same file set, same SHA-256 per file.
    const snapshotB = await opfsSnapshot(pageB);
    expect(Object.keys(snapshotB).sort()).toEqual(
      Object.keys(snapshotA).sort(),
    );
    for (const [path, digest] of Object.entries(snapshotA)) {
      if (path === "sources/backup523.rs") continue; // draft folded in below
      expect(snapshotB[path], `hash mismatch for ${path}`).toBe(digest);
    }
    // The restored source is the DRAFT text, not the persisted empty file.
    const restoredSource = await pageB.evaluate(async () => {
      const w = window as any;
      const loaded = await w.opfs_load_binary("sources/backup523.rs");
      return loaded.ok
        ? new TextDecoder().decode(loaded.value)
        : `LOAD FAILED: ${loaded.error}`;
    });
    expect(restoredSource).toContain(DRAFT_MARKER);

    // Scenes restored with their entities.
    await expect(
      pageB.locator('[data-testid="scene-tab-Backup523A"]'),
    ).toBeVisible({ timeout: LOAD_TIMEOUT });
    await expect(
      pageB.locator('[data-testid="scene-tab-Backup523B"]'),
    ).toBeVisible({ timeout: LOAD_TIMEOUT });
    await clickTabDiscardingIfGuarded(pageB, SCENE_A);
    await expectHierarchy(pageB, 1);
    expect((await snapshot(pageB)).name).toBe(SCENE_A);

    // Code draft visible in the editor, clean (persisted == draft).
    await openCodeEditor(pageB);
    await expect(pageB.getByText("backup523.rs")).toBeVisible({
      timeout: 10_000,
    });
    await pageB.getByText("backup523.rs").click();
    await expect(pageB.locator(".cm-content")).toContainText(DRAFT_MARKER, {
      timeout: 15_000,
    });
    await ctxB.close();
  });

  test("corrupt/zip-slip imports write nothing; dirty import asks (Cancel keeps, Discard+confirm replaces)", async ({
    page,
  }) => {
    test.setTimeout(900_000);
    page.setDefaultTimeout(30_000);
    mkdirSync(ZIP_OUT_DIR, { recursive: true });
    const validPath = `${ZIP_OUT_DIR}/valid523.zip`;
    const corruptPath = `${ZIP_OUT_DIR}/corrupt523.zip`;
    const slipPath = `${ZIP_OUT_DIR}/slip523.zip`;
    const validZip = buildValidBackupZip();
    writeFileSync(validPath, validZip);
    const corrupted = Buffer.from(validZip);
    corrupted[Math.floor(corrupted.length / 2)] ^= 0xff;
    writeFileSync(corruptPath, corrupted);
    writeFileSync(
      slipPath,
      buildZip([
        { path: "../evil523.txt", data: Buffer.from("evil", "utf8") },
      ]),
    );

    await openFreshEditor(page, ORIGIN_A);
    await buildSavedScene(page, "Keep523");
    await addEntity(page);
    await expectHierarchy(page, 2);
    await expect(activeDirtyDot(page)).toBeVisible({ timeout: 20_000 });
    const before = await opfsSnapshot(page);
    const snapBefore = await snapshot(page);
    expect(snapBefore.entities).toHaveLength(2);

    // Corrupt backup: rejected, destination untouched.
    await pickImportFile(page, corruptPath, false);
    await expect(page.locator('[data-testid="toast-error"]')).toContainText(
      "Import project backup failed",
      { timeout: 20_000 },
    );
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toHaveCount(0);
    expect(await opfsSnapshot(page)).toEqual(before);
    await expectHierarchy(page, 2);
    await expect(activeDirtyDot(page)).toBeVisible({ timeout: 20_000 });

    // Zip-slip backup: rejected by the path guard, nothing written.
    await pickImportFile(page, slipPath, false);
    await expect(
      page
        .locator('[data-testid="toast-error"]')
        .filter({ hasText: "escapes the project root" }),
    ).toBeVisible({ timeout: 20_000 });
    expect(await opfsSnapshot(page)).toEqual(before);
    expect(Object.keys(await opfsSnapshot(page))).not.toContain("../evil523.txt");

    // Valid backup over dirty work: the TASK-538 guard asks; Cancel
    // preserves the edit, its dirty state and every OPFS byte.
    await pickImportFile(page, validPath, false);
    const guard = page.locator('[data-testid="unsaved-dialog"]');
    await expect(guard).toBeVisible({ timeout: 15_000 });
    await page.locator('[data-testid="unsaved-cancel-btn"]').click();
    await expect(guard).toBeHidden({ timeout: 15_000 });
    expect(await opfsSnapshot(page)).toEqual(before);
    await expectHierarchy(page, 2);
    await expect(activeDirtyDot(page)).toBeVisible({ timeout: 20_000 });

    // Discard → replacement confirmation → restore replaces.
    await pickImportFile(page, validPath, false);
    await expect(guard).toBeVisible({ timeout: 15_000 });
    await page.locator('[data-testid="unsaved-discard-btn"]').click();
    await expect(
      page.locator('[data-testid="confirm-dialog"]'),
    ).toBeVisible({ timeout: 15_000 });
    await page.locator('[data-testid="confirm-dialog-confirm-btn"]').click();
    await expect(page.locator('[data-testid="toast-success"]')).toContainText(
      "Imported project backup",
      { timeout: 30_000 },
    );
    await expect(
      page.locator('[data-testid="scene-tab-Imported523"]'),
    ).toBeVisible({ timeout: LOAD_TIMEOUT });
    const after = await opfsSnapshot(page);
    expect(Object.keys(after)).toContain("scenes/Imported523.scene.json");
    expect(Object.keys(after)).not.toContain("scenes/Keep523.scene.json");
    expect(after["project.json"]).toBeTruthy();

    // Persisted replacement is exact: `load_project` is additive by
    // design (the registry keeps previously loaded scenes in-session
    // — TASK-538 relies on switching back after Open Sample), so
    // the replaced scene's tab survives until a reload rebuilds the
    // registry from OPFS. After reload + Load Project, only the
    // backup's scene exists.
    await page.reload();
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.locator('[data-testid="menu-file"] .menu-trigger').click();
    await page
      .locator('[data-testid="menu-dropdown"] [data-testid="load-btn"]')
      .click();
    await expect(
      page.locator('[data-testid="scene-tab-Imported523"]'),
    ).toBeVisible({ timeout: LOAD_TIMEOUT });
    await expect(
      page.locator('[data-testid="scene-tab-Keep523"]'),
    ).toHaveCount(0);
  });
});
