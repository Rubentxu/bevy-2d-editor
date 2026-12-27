/**
 * TASK-565 [LUMI-11] — restore the playable LUMI level (with its
 * art and draft) in ANOTHER profile/origin and play it again.
 *
 * Refinement over TASK-523 (Done; deterministic project-backup ZIP
 * + guards), reusing its route and the TASK-537 multi-scene shape
 * without reopening 523. Characterization measured first (code +
 * this spec's probes), i.e. what survives an origin/profile change
 * for this concrete project today:
 *  - SURVIVES via the backup ZIP: every persisted OPFS project
 *    file — saved scenes, binary resources (+ sidecars), saved
 *    sources, project.json. Restored bit-exact (per-file SHA-256).
 *  - SURVIVES folded: a dirty CODE draft (live editor text wins
 *    over its persisted source in the zip; the restore reproduces
 *    the draft, not the last save) — TASK-523 lane.
 *  - DOES NOT SURVIVE (named, not silent): unsaved SCENE edits
 *    live only in the editor session; export includes the last
 *    saved scene file and names the exclusion in toast+manifest
 *    (probe below: dirty scene in A, restore replays saved bytes).
 *  - NEVER project data: `dock-prefs.json` (editor UI state) is
 *    excluded from backups and snapshots alike.
 *  - The MCP/disk project directory is a DIFFERENT store: GUI
 *    backup import requires project.json inside the zip and reads
 *    nothing from disk (versioned SDK dir has none — hole H10,
 *    TASK-558/559); restore writes OPFS only. This spec hashes
 *    the versioned disk project before/after to prove it.
 *
 * Test 1 (round-trip + play): origin A (53175) holds the versioned
 * SDK «El despertar» scene byte-exact + lumi.png/sidecar seeded
 * into OPFS through the production binary bridge (the versioned
 * dir itself carries no project.json — fabricated here exactly as
 * TASK-559's declared assisted wrap) + a second saved scene
 * (Jardin565, TASK-537 shape) + dirty code draft; export via the
 * File menu; origin B (53177) starts with a clean profile (only
 * dock-prefs.json), imports via the File menu, and the restored
 * file set/hashes/references are contrasted. The restored project
 * is then PLAYED to terminal states: files materialized from B's
 * OPFS are run through the product `play-scene` binary (WIN 3/3
 * exit 0, guardian LOSE exit 1, RESTART→WIN), and GUI Play is
 * entered on the restored scene with HUD reads logged.
 *
 * Test 2 (destination edges, origin A): on a dirty destination a
 * corrupt backup writes nothing; cancelling the unsaved-changes
 * guard preserves edits+OPFS; cancelling the replacement
 * confirmation preserves persisted bytes; the confirmation itself
 * recommends exporting a backup first; and a forced no-quota
 * `storage.estimate` (TASK-523 lane) refuses the restore before
 * any write. TASK-523 AC4's mid-write store-failure atomicity is
 * not exercised (no rollback exists — see report), only named.
 *
 * Run: ./node_modules/.bin/playwright test \
 *   tests/task565-lumi-restore.spec.ts \
 *   --config=playwright.task565.config.ts   (ports 53175/53177)
 */
import { expect, Page, test } from "@playwright/test";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { dismissOnboardingIfVisible } from "./helpers/canonical-ui";

const ORIGIN_A = "http://localhost:53175";
const ORIGIN_B = "http://localhost:53177";
const WASM_LOAD_TIMEOUT = 120_000;
const LOAD_TIMEOUT = 30_000;
const SPEC_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(SPEC_DIR, "../..");
const SDK_PROJECT = path.join(REPO, "examples/lumi/sdk/project");
const ARTE_PNG = path.join(REPO, "examples/lumi/arte/lumi.png");
const OUT_DIR = path.join(os.tmpdir(), "task565");
const ZIP_PATH = path.join(OUT_DIR, "project-backup565.zip");
const RESTORED_B = path.join(OUT_DIR, "restored-b");
const LUMI_SCENE_NAME = "El despertar";
const SCENE_FILE = "scenes/el-despertar.scene.json";
const SECOND_SCENE = "Jardin565";
const SECOND_FILE = "scenes/Jardin565.scene.json";
const DRAFT_FILE = "sources/lumi565.rs";
const DRAFT_MARKER = "// DRAFT565_MARKER unsaved code draft";
const EXPECTED_SCENE_SHA =
  "f6fb7f7788791d367b5bd46c52717bfb42d60d87b066d9518452b273737cd9a9";

function log565(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK565[${name}] ` + JSON.stringify(data));
}

function sha256Hex(data: Buffer | Uint8Array): string {
  return createHash("sha256").update(data).digest("hex");
}

function playSceneBin(): string {
  if (process.env.PLAY_SCENE) return path.resolve(process.env.PLAY_SCENE);
  for (const p of ["debug", "release"]) {
    const c = path.join(REPO, "target", p, "play-scene");
    if (fs.existsSync(c)) return c;
  }
  throw new Error("play-scene binary not found; build it first");
}

// ── shared GUI helpers (mirrors task523/task537 patterns) ───────────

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

/** path → sha256 hex for every OPFS *project* file (TASK-523 shape;
 *  dock-prefs.json is editor UI state, excluded by backups too). */
async function opfsSnapshot(page: Page): Promise<Record<string, string>> {
  return page.evaluate(async () => {
    const w = window as any;
    const tree = await w.opfs_list_tree("");
    const paths: string[] = (tree.ok ? tree.value : []).filter(
      (p: string) => p !== "dock-prefs.json",
    );
    const out: Record<string, string> = {};
    for (const p of paths) {
      const loaded = await w.opfs_load_binary(p);
      const bytes: Uint8Array = loaded.ok ? loaded.value : new Uint8Array();
      const digest = await crypto.subtle.digest("SHA-256", bytes);
      out[p] = [...new Uint8Array(digest)]
        .map((b) => b.toString(16).padStart(2, "0"))
        .join("");
    }
    return out;
  });
}

/** Dump every OPFS project file as base64 (for materializing B). */
async function opfsDump(page: Page): Promise<Record<string, string>> {
  return page.evaluate(async () => {
    const w = window as any;
    const tree = await w.opfs_list_tree("");
    const paths: string[] = (tree.ok ? tree.value : []).filter(
      (p: string) => p !== "dock-prefs.json",
    );
    const out: Record<string, string> = {};
    for (const p of paths) {
      const loaded = await w.opfs_load_binary(p);
      if (!loaded.ok) continue;
      let bin = "";
      const bytes = loaded.value as Uint8Array;
      for (let i = 0; i < bytes.length; i += 0x8000) {
        bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
      }
      out[p] = btoa(bin);
    }
    return out;
  });
}

/** Seed OPFS files through the production binary bridge. */
async function seedOpfs(
  page: Page,
  files: Array<{ path: string; data: Buffer }>,
): Promise<void> {
  const payload = files.map((f) => ({
    path: f.path,
    b64: f.data.toString("base64"),
  }));
  const results = await page.evaluate(async (items) => {
    const w = window as any;
    const out: Array<Record<string, unknown>> = [];
    for (const it of items) {
      const bin = atob(it.b64);
      const bytes = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i += 1) bytes[i] = bin.charCodeAt(i);
      const r = await w.opfs_save_binary(it.path, bytes);
      out.push({ path: it.path, ok: r.ok, error: r.error ?? null });
    }
    return out;
  }, payload);
  for (const r of results) {
    expect(r.ok, `seed ${r.path}: ${JSON.stringify(r)}`).toBe(true);
  }
  log565("seeded", { files: results.map((r) => r.path) });
}

async function expectCurrentSceneName(page: Page, name: string): Promise<void> {
  await expect
    .poll(async () => (await snapshot(page))?.name, { timeout: 20_000 })
    .toBe(name);
}

/** Click a scene tab by its visible name text; resolve a possible
 *  unsaved guard by discarding (TASK-523/537 pattern). */
async function clickTabByText(page: Page, name: string): Promise<void> {
  await page.evaluate((target) => {
    const tabs = Array.from(
      document.querySelectorAll(
        '[data-testid="scene-tabs"] .scene-tab:not(.scene-tab-new-btn)',
      ),
    );
    const hit = tabs.find(
      (el) => el.textContent?.trim() === target,
    ) ?? tabs.find((el) => el.textContent?.includes(target));
    (hit as HTMLElement | undefined)?.click();
  }, name);
  const dialog = page.locator('[data-testid="unsaved-dialog"]');
  const guarded = await dialog
    .waitFor({ state: "visible", timeout: 4_000 })
    .then(() => true)
    .catch(() => false);
  if (guarded) {
    await page.locator('[data-testid="unsaved-discard-btn"]').click();
  }
  await expectCurrentSceneName(page, name);
}

async function addEntity(page: Page): Promise<void> {
  await page.locator('[data-testid="add-entity-btn"]').first().click();
  await page.waitForTimeout(1200);
}

async function openFileMenu(page: Page): Promise<void> {
  await page.locator('[data-testid="menu-file"] .menu-trigger').click();
  await expect(
    page.locator('[data-testid="export-project-backup-btn"]'),
  ).toBeVisible({ timeout: 15_000 });
}

async function pickImportFile(
  page: Page,
  zipPath: string,
  discardGuard: boolean,
): Promise<void> {
  await openFileMenu(page);
  await page.locator('[data-testid="import-project-backup-btn"]').click();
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

// ── GUI scene builder for test 2 (TASK-523 helpers, renamed) ────────

async function createSceneViaPrompt(page: Page, name: string): Promise<void> {
  await page.locator('[data-testid="scene-tab-new-btn"]').click();
  await page.locator('[data-testid="prompt-dialog-input"]').fill(name);
  await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
  await expect(page.locator(`[data-testid="scene-tab-${name}"]`)).toBeVisible({
    timeout: 30_000,
  });
}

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
  await expectCurrentSceneName(page, name);
}

async function saveCurrentScene(page: Page, name: string): Promise<void> {
  await page.keyboard.press("Control+s");
  await expect(page.locator('[data-testid="toast-success"]')).toContainText(
    `Saved scene "${name}"`,
    { timeout: 20_000 },
  );
  await expect(activeDirtyDot(page)).toHaveCount(0);
}

async function buildSavedScene(page: Page, name: string): Promise<void> {
  await createSceneViaPrompt(page, name);
  await clickTabDiscardingIfGuarded(page, name);
  await expectHierarchy(page, 0);
  await addEntity(page);
  await expectHierarchy(page, 1);
  await saveCurrentScene(page, name);
}

// ── node-side minimal STORE zip builder (TASK-523 fixture shape) ───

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

function buildValidBackupZip(): Buffer {
  const files = new Map<string, Buffer>([
    [
      "project.json",
      Buffer.from(
        JSON.stringify({
          version: "0.1",
          name: "imported565",
          scenes: ["Imported565"],
          schemas: [],
          active_scene: "Imported565",
          scene_assets: [],
          worlds: [],
          active_world: null,
        }),
        "utf8",
      ),
    ],
    [
      "scenes/Imported565.scene.json",
      Buffer.from(
        '{"version":"1","scene_id":"imported565","name":"Imported565","entities":[]}',
        "utf8",
      ),
    ],
  ]);
  const manifest = {
    format: "bevy2d-project-backup",
    version: 1,
    files: [...files.entries()]
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([p, data]) => ({
        path: p,
        bytes: data.length,
        sha256: sha256Hex(data),
      })),
    codeDraft: null,
    excluded: [],
  };
  return buildZip([
    ...[...files.entries()].map(([p, data]) => ({ path: p, data })),
    {
      path: "backup-manifest.json",
      data: Buffer.from(`${JSON.stringify(manifest, null, 2)}\n`, "utf8"),
    },
  ]);
}

// ── play-scene terminal runs + disk-store witness ───────────────────

const R = (n: number) => Array.from({ length: n }, () => "R").join(",");

function playRestored(label: string, tokens: string, expectExit: number, expectOutcome: string): void {
  const bin = playSceneBin();
  const scene = path.join(RESTORED_B, SCENE_FILE);
  const r = spawnSync(bin, ["--scene", scene, "--inputs", tokens], {
    encoding: "utf8",
  });
  const lines = `${r.stdout ?? ""}\n${r.stderr ?? ""}`
    .split("\n")
    .filter((l) => l.trim());
  const result = lines.find((l) => l.startsWith("RESULT")) ?? "(no RESULT line)";
  log565(`play-scene.${label}`, { bin, scene, exit: r.status, result, lines });
  expect(r.status, `${label} exit=${expectExit} got ${r.status}`).toBe(expectExit);
  expect(result).toContain(`outcome=${expectOutcome}`);
}

/** Hashes of the versioned MCP/disk project files (the OTHER store). */
function diskProjectWitness(): Record<string, string> {
  const rels = [
    SCENE_FILE,
    "resources/lumi.png",
    "resources/lumi.png.meta.json",
  ];
  const out: Record<string, string> = {};
  for (const rel of rels) {
    out[rel] = sha256Hex(fs.readFileSync(path.join(SDK_PROJECT, rel)));
  }
  return out;
}

test.describe("TASK-565 LUMI restore in another profile + play again", () => {
  test("export LUMI (2 scenes, PNG, draft) in A → import clean B → hashes/refs equal → played to terminal win/lose", async ({
    browser,
  }) => {
    test.setTimeout(900_000);
    fs.mkdirSync(OUT_DIR, { recursive: true });
    const diskBefore = diskProjectWitness();
    const versionedScene = fs.readFileSync(path.join(SDK_PROJECT, SCENE_FILE));
    const artePng = fs.readFileSync(ARTE_PNG);
    expect(sha256Hex(versionedScene), "versioned scene hash pin").toBe(
      EXPECTED_SCENE_SHA,
    );
    log565("setup", {
      diskBefore,
      artePngSha: sha256Hex(artePng),
      playScene: playSceneBin(),
    });

    // ── Origin A: seed the playable project into OPFS ──
    const ctxA = await browser.newContext({ acceptDownloads: true });
    const pageA = await ctxA.newPage();
    pageA.setDefaultTimeout(30_000);
    await openFreshEditor(pageA, ORIGIN_A);
    const projectJson = {
      version: "0.1",
      name: "El despertar (TASK-565 restore probe)",
      scenes: ["el-despertar", SECOND_SCENE],
      schemas: [],
      active_scene: "el-despertar",
      scene_assets: [],
      worlds: [],
      active_world: null,
    };
    await seedOpfs(pageA, [
      {
        path: "project.json",
        data: Buffer.from(`${JSON.stringify(projectJson, null, 2)}\n`, "utf8"),
      },
      { path: SCENE_FILE, data: versionedScene },
      {
        path: SECOND_FILE,
        data: Buffer.from(
          '{"version":"1","scene_id":"jardin565","name":"Jardin565","entities":[]}',
          "utf8",
        ),
      },
      {
        path: "resources/lumi.png",
        data: fs.readFileSync(path.join(SDK_PROJECT, "resources/lumi.png")),
      },
      {
        path: "resources/lumi.png.meta.json",
        data: fs.readFileSync(
          path.join(SDK_PROJECT, "resources/lumi.png.meta.json"),
        ),
      },
    ]);
    // Reload: boot load_project reads OPFS (both scenes as tabs).
    await pageA.goto(`${ORIGIN_A}/?skip-welcome=1`);
    await waitForEditorReady(pageA, WASM_LOAD_TIMEOUT);
    await pageA.waitForTimeout(1000);
    await dismissOnboardingIfVisible(pageA);
    await expect.poll(async () => tabCount(pageA), { timeout: 30_000 }).toBe(2);
    await expectCurrentSceneName(pageA, LUMI_SCENE_NAME);
    await expectHierarchy(pageA, 10);
    log565("A-seeded-boots", {
      snapshotEntities: ((await snapshot(pageA)).entities ?? []).length,
    });

    // Characterization probe: an UNSAVED scene edit lives only in
    // the session — OPFS (what export reads) still holds 10.
    await addEntity(pageA);
    await expectHierarchy(pageA, 11);
    await expect(activeDirtyDot(pageA)).toBeVisible({ timeout: 20_000 });
    const snapshotA = await opfsSnapshot(pageA);
    expect(snapshotA[SCENE_FILE]).toBe(EXPECTED_SCENE_SHA);
    expect(Object.keys(snapshotA).sort()).toEqual(
      [
        "project.json",
        "resources/lumi.png",
        "resources/lumi.png.meta.json",
        SCENE_FILE,
        SECOND_FILE,
      ].sort(),
    );

    // Dirty code draft: create a source, type, never save (523 lane).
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
        return normalize(await fn("lumi565", "lumi565.rs"));
      } catch (e: any) {
        return { ok: false, error: e?.message ?? String(e) };
      }
    });
    const parsedCreated =
      typeof created === "string" ? JSON.parse(created) : created;
    expect(parsedCreated?.ok, JSON.stringify(created)).toBe(true);
    await expect(pageA.getByText("lumi565.rs")).toBeVisible({
      timeout: 10_000,
    });
    await pageA.getByText("lumi565.rs").click();
    await pageA.locator(".cm-content").click();
    await pageA.keyboard.type(DRAFT_MARKER);
    await expect(
      pageA.getByText("unsaved", { exact: false }).first(),
    ).toBeVisible({ timeout: 10_000 });

    // ── Export from A (File menu) ──
    await openFileMenu(pageA);
    const downloadPromise = pageA.waitForEvent("download", {
      timeout: 30_000,
    });
    await pageA.locator('[data-testid="export-project-backup-btn"]').click();
    const download = await downloadPromise;
    expect(download.suggestedFilename()).toBe("bevy2d-project-backup.zip");
    const downloadedPath = await download.path();
    expect(downloadedPath).toBeTruthy();
    fs.copyFileSync(downloadedPath!, ZIP_PATH);
    // Unsaved scene edit is NAMED as excluded; draft folded in;
    // copy recommendation rides the same toast (TASK-523 AC4 lane).
    await expect(pageA.locator('[data-testid="toast-warning"]')).toContainText(
      "Excluded:",
      { timeout: 20_000 },
    );
    await expect(pageA.locator('[data-testid="toast-success"], [data-testid="toast-warning"]')).toContainText(
      "unsaved code draft (sources/lumi565.rs)",
      { timeout: 20_000 },
    );
    await expect(pageA.locator('[data-testid="toast-success"], [data-testid="toast-warning"]')).toContainText(
      "Keep the zip outside the browser",
      { timeout: 20_000 },
    );
    log565("exported", {
      zip: ZIP_PATH,
      zipSha: sha256Hex(fs.readFileSync(ZIP_PATH)),
      toast: await pageA
        .locator('[data-testid="toast-success"], [data-testid="toast-warning"]')
        .first()
        .textContent(),
    });
    await ctxA.close();

    // ── Origin B: clean profile, import ──
    const ctxB = await browser.newContext({ acceptDownloads: true });
    const pageB = await ctxB.newPage();
    pageB.setDefaultTimeout(30_000);
    await openFreshEditor(pageB, ORIGIN_B);
    const rawTreeB = await pageB.evaluate(async () => {
      const w = window as any;
      const tree = await w.opfs_list_tree("");
      return tree.ok ? tree.value : [`LIST FAILED: ${tree.error}`];
    });
    expect(rawTreeB).toEqual(["dock-prefs.json"]);
    expect(Object.keys(await opfsSnapshot(pageB))).toEqual([]);

    await pickImportFile(pageB, ZIP_PATH, true);
    await expect(pageB.locator('[data-testid="confirm-dialog"]')).toHaveCount(0);
    await expect(pageB.locator('[data-testid="toast-success"]')).toContainText(
      "Imported project backup",
      { timeout: 30_000 },
    );
    await expect(pageB.locator('[data-testid="toast-success"]')).toContainText(
      "sources/lumi565.rs",
      { timeout: 30_000 },
    );
    log565("imported-B", {
      toast: await pageB.locator('[data-testid="toast-success"]').first().textContent(),
    });

    // Bit-exact for every persisted A file; B adds only the folded
    // draft source (created in A after snapshotA, by the bridge).
    const snapshotB = await opfsSnapshot(pageB);
    for (const [p, digest] of Object.entries(snapshotA)) {
      expect(snapshotB[p], `hash mismatch for ${p}`).toBe(digest);
    }
    expect(snapshotB["resources/lumi.png"]).toBe(sha256Hex(artePng));
    const restoredSource = await pageB.evaluate(async () => {
      const w = window as any;
      const loaded = await w.opfs_load_binary("sources/lumi565.rs");
      return loaded.ok
        ? new TextDecoder().decode(loaded.value)
        : `LOAD FAILED: ${loaded.error}`;
    });
    expect(restoredSource).toContain(DRAFT_MARKER);
    log565("B-compare", { snapshotA, snapshotB, draftRestored: true });

    // References survive: restored scene doc keeps ids, names,
    // sprite asset + atlas clips; second scene intact.
    const dumpB = await opfsDump(pageB);
    const restoredScene = JSON.parse(
      Buffer.from(dumpB[SCENE_FILE], "base64").toString("utf8"),
    );
    const ids = (restoredScene.entities ?? []).map((e: any) => e.id).sort();
    const clips = new Set<string>();
    let allSpriteAssetLumi = true;
    for (const e of restoredScene.entities ?? []) {
      for (const c of e.components ?? []) {
        if (c.type_id === "editor.Sprite2D") {
          if (c.values?.asset !== "lumi.png") allSpriteAssetLumi = false;
          if (c.values?.clip) clips.add(c.values.clip);
        }
      }
    }
    log565("B-refs", {
      scene_id: restoredScene.scene_id,
      name: restoredScene.name,
      ids,
      clips: [...clips].sort(),
      allSpriteAssetLumi,
    });
    expect(restoredScene.scene_id).toBe("el-despertar");
    expect(ids).toEqual(
      [
        "guardian",
        "lumi",
        "plataforma_1",
        "plataforma_2",
        "plataforma_3",
        "puerta",
        "semilla_1",
        "semilla_2",
        "semilla_3",
        "suelo",
      ].sort(),
    );
    expect(allSpriteAssetLumi).toBe(true);
    for (const clip of ["reposo", "tierra", "plataforma", "semilla", "enemigo", "puerta"]) {
      expect([...clips]).toContain(clip);
    }
    const second = JSON.parse(
      Buffer.from(dumpB[SECOND_FILE], "base64").toString("utf8"),
    );
    expect(second.name).toBe(SECOND_SCENE);
    expect(second.entities).toEqual([]);

    // Both restored scenes are switchable in B's GUI (537 shape);
    // the unsaved A edit (11th entity) is NOT in the restore.
    await expect
      .poll(async () => tabCount(pageB), { timeout: LOAD_TIMEOUT })
      .toBe(2);
    await clickTabByText(pageB, SECOND_SCENE);
    await expectHierarchy(pageB, 0);
    await clickTabByText(pageB, LUMI_SCENE_NAME);
    await expectHierarchy(pageB, 10);
    expect((await snapshot(pageB)).entities).toHaveLength(10);

    // GUI Play on the restored scene: enters Play, HUD readable.
    // Terminal proof runs headless below (deterministic tokens);
    // GUI driving to a terminal outcome on this geometry needs
    // timed jumps — HUD outcome is logged, not over-claimed.
    await pageB.locator('[data-testid="play-btn"]').click();
    await expect(pageB.locator('[data-testid="game-overlay"]')).toBeVisible({
      timeout: 20_000,
    });
    await pageB.waitForTimeout(1200);
    const hud0 = await pageB
      .locator('[data-testid="game-overlay-match"]')
      .getAttribute("data-outcome")
      .catch(() => null);
    for (let i = 0; i < 10; i += 1) {
      await pageB.keyboard.down("ArrowRight");
      await pageB.waitForTimeout(300);
      await pageB.keyboard.up("ArrowRight");
      await pageB.waitForTimeout(200);
    }
    const hudText =
      (await pageB
        .locator('[data-testid="game-overlay-match"]')
        .textContent()
        .catch(() => "")) ?? "";
    const hud1 = await pageB
      .locator('[data-testid="game-overlay-match"]')
      .getAttribute("data-outcome")
      .catch(() => null);
    log565("B-gui-play", { hud0, hud1, hudText: hudText.trim() });
    expect(hud0).toBe("playing");
    await pageB.locator('[data-testid="stop-btn"]').first().click();
    await expect(pageB.locator('[data-testid="play-btn"]')).toBeVisible({
      timeout: 20_000,
    });

    // ── Materialize B's OPFS and PLAY it to terminal states ──
    fs.rmSync(RESTORED_B, { recursive: true, force: true });
    for (const [rel, b64] of Object.entries(dumpB)) {
      const dest = path.join(RESTORED_B, rel);
      fs.mkdirSync(path.dirname(dest), { recursive: true });
      fs.writeFileSync(dest, Buffer.from(b64, "base64"));
    }
    expect(
      sha256Hex(fs.readFileSync(path.join(RESTORED_B, SCENE_FILE))),
    ).toBe(EXPECTED_SCENE_SHA);
    const WIN = `${R(12)},RJ,${R(18)}`;
    playRestored("win", WIN, 0, "win");
    playRestored("lose-enemy", R(45), 1, "lose_enemy");
    playRestored("restart-then-win", `${R(45)},RESTART,${WIN}`, 0, "win");

    // The disk/MCP store was never the restore target.
    const diskAfter = diskProjectWitness();
    expect(diskAfter).toEqual(diskBefore);
    log565("disk-store-untouched", { diskBefore, diskAfter });
    await ctxB.close();
  });

  test("dirty destination: corrupt writes nothing, guard Cancel and confirm Cancel preserve, quota refuses before writing", async ({
    page,
  }) => {
    test.setTimeout(900_000);
    page.setDefaultTimeout(30_000);
    fs.mkdirSync(OUT_DIR, { recursive: true });
    const validPath = path.join(OUT_DIR, "valid565.zip");
    const corruptPath = path.join(OUT_DIR, "corrupt565.zip");
    const validZip = buildValidBackupZip();
    fs.writeFileSync(validPath, validZip);
    const corrupted = Buffer.from(validZip);
    corrupted[Math.floor(corrupted.length / 2)] ^= 0xff;
    fs.writeFileSync(corruptPath, corrupted);

    await openFreshEditor(page, ORIGIN_A);
    await buildSavedScene(page, "Keep565");
    await addEntity(page);
    await expectHierarchy(page, 2);
    await expect(activeDirtyDot(page)).toBeVisible({ timeout: 20_000 });
    const before = await opfsSnapshot(page);
    log565("edges-setup", { before });

    // Corrupt backup: rejected, destination untouched (AC2).
    await pickImportFile(page, corruptPath, false);
    await expect(page.locator('[data-testid="toast-error"]')).toContainText(
      "Import project backup failed",
      { timeout: 20_000 },
    );
    await expect(page.locator('[data-testid="unsaved-dialog"]')).toHaveCount(0);
    expect(await opfsSnapshot(page)).toEqual(before);
    await expectHierarchy(page, 2);
    await expect(activeDirtyDot(page)).toBeVisible({ timeout: 20_000 });

    // Valid backup over dirty work: guard Cancel preserves the
    // edit, its dirty state and every OPFS byte (AC2).
    await pickImportFile(page, validPath, false);
    const guard = page.locator('[data-testid="unsaved-dialog"]');
    await expect(guard).toBeVisible({ timeout: 15_000 });
    await page.locator('[data-testid="unsaved-cancel-btn"]').click();
    await expect(guard).toBeHidden({ timeout: 15_000 });
    expect(await opfsSnapshot(page)).toEqual(before);
    await expectHierarchy(page, 2);
    await expect(activeDirtyDot(page)).toBeVisible({ timeout: 20_000 });
    log565("edges-guard-cancel-preserved", { before });

    // Discard (guard semantics: session edit reverts) → replacement
    // confirmation recommends a backup first → Cancel there keeps
    // every persisted byte (AC2 + copy recommendation).
    await pickImportFile(page, validPath, false);
    await expect(guard).toBeVisible({ timeout: 15_000 });
    await page.locator('[data-testid="unsaved-discard-btn"]').click();
    const confirm = page.locator('[data-testid="confirm-dialog"]');
    await expect(confirm).toBeVisible({ timeout: 15_000 });
    await expect(confirm).toContainText("Export a backup of it first");
    log565("edges-confirm-text", {
      text: (await confirm.textContent())?.trim(),
    });
    await page.locator('[data-testid="confirm-dialog-cancel-btn"]').click();
    await expect(confirm).toBeHidden({ timeout: 15_000 });
    expect(await opfsSnapshot(page)).toEqual(before);

    // Quota lane (TASK-523 AC4 surface): a forced tiny quota makes
    // ensureStorageQuota refuse BEFORE any write; persisted bytes
    // stay identical. (`storage.estimate` stubbed in-page; the
    // product check/toast path is the real one.)
    await page.evaluate(() => {
      const w = window as any;
      w.__origEstimate = navigator.storage.estimate.bind(navigator.storage);
      Object.defineProperty(navigator.storage, "estimate", {
        configurable: true,
        value: async () => ({ usage: 0, quota: 1 }),
      });
    });
    try {
      await pickImportFile(page, validPath, false);
      await expect(
        page.locator('[data-testid="confirm-dialog-confirm-btn"]'),
      ).toBeVisible({ timeout: 15_000 });
      await page
        .locator('[data-testid="confirm-dialog-confirm-btn"]')
        .click();
      await expect(page.locator('[data-testid="toast-error"]')).toContainText(
        "Not enough browser storage",
        { timeout: 20_000 },
      );
      log565("edges-quota-refused", {
        toast: await page
          .locator('[data-testid="toast-error"]')
          .first()
          .textContent(),
      });
      expect(await opfsSnapshot(page)).toEqual(before);
    } finally {
      await page.evaluate(() => {
        const w = window as any;
        if (w.__origEstimate) {
          Object.defineProperty(navigator.storage, "estimate", {
            configurable: true,
            value: w.__origEstimate,
          });
        }
      });
    }
    expect(await opfsSnapshot(page)).toEqual(before);
    log565("edges-done", { before });
  });
});
