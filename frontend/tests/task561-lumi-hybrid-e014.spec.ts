/**
 * TASK-561 [LUMI-07, refine] — Hybrid E-014 evidence over a real
 * Lumi scene.
 *
 * Closes the honest residue of TASK-508 AC3 (Done, AC3 unmarked):
 * that task proved dispatch-result shape + confirmed effect in
 * Node simulation (219 assertions) and declared the real-browser
 * hybrid witness NOT_RUN because no Chrome 151 binary exists on
 * this machine. This spec is the successor evidence pass. It does
 * NOT reopen any Done task (508/196/385/407/447/498/499).
 *
 * E-014 risk: a component add can appear to succeed without
 * modifying the project. Every lane here therefore requires the
 * EFFECT to be observed (TASK-460 single-verdict rule: transition
 * + card + field row + materialized value + no error toast, all
 * from the same report) — a bare GUI click is never evidence.
 *
 * Main lane (runs everywhere, no Chrome 151 needed) — GUI -> CLI:
 * 1. The versioned GUI-authored Lumi scene
 *    (examples/lumi/gui/project) is wrapped by the TEST PROCESS
 *    into a project-backup zip (declared assist, TASK-559 pattern:
 *    same files + manifest + minimal project.json; no product code
 *    writes them) and imported through the visible File > Import
 *    Project Backup control. NO scene injection anywhere in this
 *    lane: `page.evaluate` only READS (canonical snapshot helper);
 *    all content changes go through real controls.
 * 2. GUI: select entity "Lumi", add editor.Visible via the real
 *    inspector picker (search + schema row), observe card + field
 *    row + materialized `visible:true` in the document.
 * 3. GUI: uncheck the `visible` checkbox in the inspector; undo
 *    (Ctrl+Z) restores true; redo (Ctrl+Y) reapplies false — each
 *    step confirmed in the document snapshot, not assumed.
 * 4. GUI: File > Save Scene (in-place, under the imported scene's
 *    project name "el-despertar"), reload the page,
 *    File > Load Project, and re-observe editor.Visible=false on
 *    Lumi after reopen. No WebMCP tool is credited with saving:
 *    WebMCP declares no scene.save in this revision (asserted in
 *    the WebMCP lane when it can run).
 * 5. Cross-surface read: the GUI persists to OPFS, not to disk, so
 *    (declared bridge, TASK-559 precedent) the test process writes
 *    the post-reopen snapshot read to a temp project dir and the
 *    Rust `editor-scene-cli entity-get` surface reads THAT file:
 *    the component and its edited value must be observed there.
 *
 * Degraded lane (AC3, GUI side): with the dispatch binding broken
 * (TASK-447 breakDispatch seam), the same GUI pick must report
 * effectObserved=false and surface the error toast — an invalid /
 * degraded response never counts as success. The WebMCP-side
 * invalid-response contract is TASK-508's Node suite
 * (webmcp-adapter.test.ts); it is referenced here, not duplicated.
 *
 * WebMCP lane (AC1/AC2 WebMCP halves): mirrors
 * webmcp-real-session.spec.ts (TASK-196/385) — Chrome 151 binary
 * via $CHROME_151_PATH or the pinned chromium-1234 path, CDP
 * WebMCP.enable/toolsAdded/invokeTool as the agent-facing
 * surface. When no 151 binary exists the lane declares an
 * environmental NOT_RUN (annotation + skip reason) that
 * DISTINGUISHES an incompatible/absent browser from a product
 * failure: it never substitutes another chromium build (probed
 * 160/161 lack `navigator.modelContext` under the 151 flags) and
 * never reports pass. Unlock: install Chrome for Testing
 * 151.0.7922.34 at the pinned path or set CHROME_151_PATH.
 * When the binary exists the lane runs the full bidirectional
 * pass with NO injection: import the Lumi zip via GUI, discover
 * tools over CDP, component.add via WebMCP (effect observed in
 * the GUI card), edit in the GUI inspector, read the value back
 * via WebMCP entity.get, undo via WebMCP scene.undo (effect
 * observed in the GUI), and assert no scene.save tool exists.
 *
 * Run focally (own port 53161; shared :5173 untouched):
 *   cd frontend && npx playwright test \
 *     tests/task561-lumi-hybrid-e014.spec.ts \
 *     --config=playwright.task561.config.ts --workers=1
 * The CLI lane needs editor-scene-cli built (`bld rust cargo build
 * --bin editor-scene-cli`) or $EDITOR_SCENE_CLI set.
 *
 * @full-equivalent — needs the WASM engine via the dev server.
 */
import { test, expect, chromium, type Page, type TestInfo } from "@playwright/test";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import {
  snapshot as snapshotCanonical,
  dismissOnboardingIfVisible,
  saveSceneViaUi,
  loadProjectViaUi,
  openMenu,
} from "./helpers/canonical-ui";
import { breakDispatch, restoreDispatch } from "./course/add-component";

const WASM_LOAD_TIMEOUT = 120_000;
const SPEC_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(SPEC_DIR, "../..");
const GUI_PROJECT = path.join(REPO, "examples/lumi/gui/project");
const BRIDGE_DIR = path.join(os.tmpdir(), "task561-cli-bridge");
const ZIP_DIR = path.join(os.tmpdir(), "task561-zips");
const SHOTS = path.join(os.tmpdir(), "task561-shots");
const TYPE_ID = "editor.Visible";
const FIELD = "visible";

function log561(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK561[${name}] ` + JSON.stringify(data));
}
const sha256 = (b: Buffer | string): string =>
  createHash("sha256").update(b).digest("hex");

async function shot(page: Page, name: string): Promise<void> {
  fs.mkdirSync(SHOTS, { recursive: true });
  await page.screenshot({ path: path.join(SHOTS, `${name}.png`) });
  log561("shot", { name: path.join(SHOTS, `${name}.png`) });
}

// ── Snapshot reads (canonical helper; reads only, never writes) ─────

async function snapshot(page: Page): Promise<any> {
  return snapshotCanonical(page as any);
}
function entityOf(snap: any, id: string): any {
  return (snap?.entities ?? []).find((e: any) => e.id === id);
}
function compOf(snap: any, id: string, typeId: string): any {
  return (entityOf(snap, id)?.components ?? []).find(
    (c: any) => c.type_id === typeId,
  );
}
function nameOf(snap: any, id: string): string {
  return compOf(snap, id, "editor.Name")?.values?.name ?? entityOf(snap, id)?.name ?? "";
}
function lumiIdOf(snap: any): string {
  const hit = (snap?.entities ?? []).find((e: any) => nameOf(snap, e.id) === "Lumi");
  return hit?.id ?? "";
}
async function visibleValue(page: Page, id: string): Promise<unknown> {
  return compOf(await snapshot(page), id, TYPE_ID)?.values?.[FIELD];
}

// ── Deterministic STORE zip (TASK-559/523 container, verbatim shape) ─

const CRC_TABLE = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c >>> 0;
  }
  return t;
})();
function crc32(data: Buffer): number {
  let c = 0xffffffff;
  for (const b of data) c = CRC_TABLE[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function buildStoreZip(files: Array<{ path: string; data: Buffer }>): Buffer {
  const sorted = [...files].sort((a, b) => (a.path < b.path ? -1 : 1));
  const body: Buffer[] = [];
  const central: Buffer[] = [];
  let offset = 0;
  for (const f of sorted) {
    const name = Buffer.from(f.path, "utf8");
    const crc = crc32(f.data);
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt16LE(0x0800, 6);
    local.writeUInt16LE(0, 8);
    local.writeUInt16LE(0, 10);
    local.writeUInt16LE(0x21, 12);
    local.writeUInt32LE(crc, 14);
    local.writeUInt32LE(f.data.length, 18);
    local.writeUInt32LE(f.data.length, 22);
    local.writeUInt16LE(name.length, 26);
    body.push(local, name, f.data);
    const cen = Buffer.alloc(46);
    cen.writeUInt32LE(0x02014b50, 0);
    cen.writeUInt16LE(20, 4);
    cen.writeUInt16LE(20, 6);
    cen.writeUInt16LE(0x0800, 8);
    cen.writeUInt16LE(0, 10);
    cen.writeUInt16LE(0, 12);
    cen.writeUInt16LE(0x21, 14);
    cen.writeUInt32LE(crc, 16);
    cen.writeUInt32LE(f.data.length, 20);
    cen.writeUInt32LE(f.data.length, 24);
    cen.writeUInt16LE(name.length, 28);
    cen.writeUInt32LE(offset, 42);
    central.push(cen, name);
    offset += local.length + name.length + f.data.length;
  }
  const cenSize = central.reduce((n, b) => n + b.length, 0);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(sorted.length, 8);
  end.writeUInt16LE(sorted.length, 10);
  end.writeUInt32LE(cenSize, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...body, ...central, end]);
}

/**
 * Wrap the versioned GUI Lumi project in a backup zip (declared
 * assist, TASK-559 attempt-2 shape): the GUI project holds scene +
 * resources but no project.json, which the visible backup import
 * requires. The example tree itself is never written.
 */
function lumiBackupZip(): string {
  fs.mkdirSync(ZIP_DIR, { recursive: true });
  const rels = [
    "resources/lumi.png",
    "resources/lumi.png.meta.json",
    "scenes/el-despertar.scene.json",
  ];
  const files = rels.map((rel) => ({
    path: rel,
    data: fs.readFileSync(path.join(GUI_PROJECT, rel)),
  }));
  const projectJson = {
    version: "0.1",
    name: "El despertar (TASK-561 hybrid probe)",
    scenes: ["el-despertar"],
    schemas: [],
    active_scene: "el-despertar",
    scene_assets: [],
    worlds: [],
    active_world: null,
  };
  files.push({
    path: "project.json",
    data: Buffer.from(JSON.stringify(projectJson, null, 2) + "\n", "utf8"),
  });
  const manifest = {
    format: "bevy2d-project-backup",
    version: 1,
    files: files.map((f) => ({
      path: f.path,
      bytes: f.data.length,
      sha256: sha256(f.data),
    })),
    codeDraft: null,
    excluded: [],
  };
  files.push({
    path: "backup-manifest.json",
    data: Buffer.from(JSON.stringify(manifest, null, 2) + "\n", "utf8"),
  });
  const out = path.join(ZIP_DIR, "lumi-gui-project.zip");
  fs.writeFileSync(out, buildStoreZip(files));
  log561("zip-built", {
    out,
    sha256: sha256(fs.readFileSync(out)),
    entries: files.map((f) => f.path).sort(),
    source: GUI_PROJECT,
  });
  return out;
}

// ── Visible-GUI helpers (TASK-559 gestures; reads stay read-only) ────

async function bootEditor(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await dismissOnboardingIfVisible(page);
}

async function importBackupViaGui(page: Page, zipPath: string): Promise<void> {
  const dropdown = await openMenu(page, "file");
  const chooserPromise = page.waitForEvent("filechooser", { timeout: 15_000 });
  await dropdown.locator('[data-testid="import-project-backup-btn"]').click();
  const chooser = await chooserPromise;
  await chooser.setFiles(zipPath);
}

/** Import the Lumi zip through the visible control; resolve Lumi's id. */
async function importLumiViaGui(page: Page): Promise<string> {
  const zipPath = lumiBackupZip();
  await importBackupViaGui(page, zipPath);
  // A dirty-destination confirm may appear; poll like TASK-559.
  const confirmBtn = page.locator('[data-testid="confirm-dialog-confirm-btn"]');
  for (let i = 0; i < 16; i++) {
    if (await confirmBtn.isVisible().catch(() => false)) {
      log561("import-confirm-shown", { afterMs: i * 500 });
      await confirmBtn.click();
      break;
    }
    if (((await snapshot(page)).entities ?? []).length === 10) break;
    await page.waitForTimeout(500);
  }
  await expect
    .poll(async () => ((await snapshot(page)).entities ?? []).length, {
      timeout: 60_000,
      message: "visible import opens the Lumi scene (10 entities)",
    })
    .toBe(10);
  const id = lumiIdOf(await snapshot(page));
  expect(id, "entity Lumi present after import").not.toBe("");
  log561("lumi-imported", { lumiId: id });
  return id;
}

async function selectEntity(page: Page, id: string): Promise<void> {
  await page.locator(`[data-testid="hierarchy-entity-${id}"]`).click();
  await expect(page.locator('[data-testid="field-translation-x"]')).toBeVisible({
    timeout: 15_000,
  });
}

/**
 * E-014 single-verdict report for the GUI add of editor.Visible
 * (TASK-460 rule): the pick gesture runs through real controls;
 * `effectObserved` is true only when transition + card + field row
 * + materialized `visible` value + no error toast all hold in the
 * same report. Never throws on a missing effect.
 */
interface AddEffectReport {
  clickedPick: boolean;
  beforeTypes: string[];
  afterTypes: string[];
  transition: boolean;
  visual: { card: boolean; fieldRow: boolean };
  semantic: { present: boolean; fieldValue: unknown };
  errorToastText: string | null;
  effectObserved: boolean;
}

async function addVisibleViaGui(page: Page, entityId: string): Promise<AddEffectReport> {
  const beforeTypes = ((entityOf(await snapshot(page), entityId)?.components ?? []) as any[])
    .map((c: any) => c.type_id as string);

  await selectEntity(page, entityId);
  await page.locator(`[data-testid="add-component-btn-${entityId}"]`).click();
  const search = page.locator(`[data-testid="add-component-search-${entityId}"]`);
  await expect(search).toBeVisible({ timeout: 10_000 });
  await search.fill("Visible");
  await page.waitForTimeout(600);
  await page.locator(`[data-testid="add-schema-${TYPE_ID}"]`).click();

  const card = page.locator(`[data-testid="component-${TYPE_ID}"]`).first();
  const toast = page.locator('[data-testid="toast-error"]');
  const deadline = Date.now() + 15_000;
  let errorToastText: string | null = null;
  let fieldValue: unknown;
  let visualCard = false;
  let visualField = false;
  while (Date.now() < deadline) {
    visualCard = await card.isVisible().catch(() => false);
    visualField = visualCard
      ? await card.locator('[data-testid="field-row-visible"]').first().isVisible().catch(() => false)
      : false;
    fieldValue = await visibleValue(page, entityId).catch(() => undefined);
    if (visualCard && visualField && fieldValue === true) break;
    if ((await toast.count()) > 0) {
      errorToastText = await toast.first().textContent().catch(() => null);
      if (errorToastText) break;
    }
    await page.waitForTimeout(250);
  }

  // Final coherent capture: one snapshot derives afterTypes + value.
  const finalSnap = await snapshot(page).catch(() => null);
  const afterTypes = ((entityOf(finalSnap, entityId)?.components ?? []) as any[]).map(
    (c: any) => c.type_id as string,
  );
  fieldValue = compOf(finalSnap, entityId, TYPE_ID)?.values?.[FIELD];
  visualCard = await card.isVisible().catch(() => false);
  visualField = visualCard
    ? await card.locator('[data-testid="field-row-visible"]').first().isVisible().catch(() => false)
    : false;
  if (errorToastText === null && (await toast.count()) > 0) {
    errorToastText = await toast.first().textContent().catch(() => null);
  }
  const transition = !beforeTypes.includes(TYPE_ID) && afterTypes.includes(TYPE_ID);
  return {
    clickedPick: true,
    beforeTypes,
    afterTypes,
    transition,
    visual: { card: visualCard, fieldRow: visualField },
    semantic: { present: compOf(finalSnap, entityId, TYPE_ID) !== undefined, fieldValue },
    errorToastText,
    effectObserved:
      transition &&
      visualCard &&
      visualField &&
      fieldValue === true &&
      errorToastText === null,
  };
}

function visibleCheckbox(page: Page) {
  return page
    .locator(`[data-testid="component-${TYPE_ID}"]`)
    .first()
    .locator('[data-testid="field-visible"] input[type="checkbox"]');
}

/** Set the inspector `visible` checkbox through a real click; poll the document. */
async function setVisibleViaGui(page: Page, entityId: string, value: boolean): Promise<void> {
  await selectEntity(page, entityId);
  const box = visibleCheckbox(page);
  await expect(box).toBeVisible({ timeout: 15_000 });
  if ((await box.isChecked()) !== value) await box.click();
  await expect
    .poll(async () => visibleValue(page, entityId), {
      timeout: 15_000,
      message: `inspector checkbox commits visible=${value} to the document`,
    })
    .toBe(value);
  await expect(box).toBeChecked({ checked: value, timeout: 10_000 });
}

// ── CLI cross-surface bridge (declared; TASK-559 precedent) ──────────

function resolveSceneCli(): string {
  const candidates = [
    process.env.EDITOR_SCENE_CLI,
    path.join(REPO, "target/debug/editor-scene-cli"),
    path.join(REPO, "target/release/editor-scene-cli"),
  ].filter((p): p is string => !!p);
  for (const p of candidates) if (fs.existsSync(p)) return p;
  throw new Error(
    "editor-scene-cli binary not found; build with " +
      "`bld rust cargo build --bin editor-scene-cli` or set EDITOR_SCENE_CLI",
  );
}

function runCliJson(argv: string[]): any {
  const bin = resolveSceneCli();
  const r = spawnSync(bin, argv, { encoding: "utf8", timeout: 60_000 });
  let parsed: any = null;
  for (const line of (r.stdout ?? "").split("\n")) {
    try {
      const j = JSON.parse(line);
      if (j && typeof j === "object" && "ok" in j) parsed = j;
    } catch { /* keep looking */ }
  }
  log561("cli", { argv, exit: r.status, ok: parsed?.ok ?? null });
  expect(r.status, `editor-scene-cli ${argv[0]} exit 0 (stderr: ${(r.stderr ?? "").slice(0, 300)})`).toBe(0);
  expect(parsed?.ok, `editor-scene-cli ${argv[0]} envelope ok:true`).toBe(true);
  return parsed;
}

/**
 * Persist the GUI session's post-reopen snapshot read to a temp
 * project (the GUI saves to OPFS, not disk — declared bridge) and
 * read it back through the Rust CLI surface.
 */
function cliReadLumiVisible(doc: any, lumiId: string): unknown {
  const scenesDir = path.join(BRIDGE_DIR, "scenes");
  fs.mkdirSync(scenesDir, { recursive: true });
  const sceneRel = "scenes/el-despertar.scene.json";
  fs.writeFileSync(path.join(BRIDGE_DIR, sceneRel), JSON.stringify(doc, null, 2) + "\n");
  const meta = runCliJson(["get", "--project-dir", BRIDGE_DIR, "--path", sceneRel]);
  expect(meta.entity_count, "CLI get sees the bridged scene's 10 entities").toBe(10);
  const got = runCliJson([
    "entity-get", "--project-dir", BRIDGE_DIR, "--path", sceneRel, "--id", lumiId,
  ]);
  const comp = ((got.entity?.components ?? []) as any[]).find((c: any) => c.type_id === TYPE_ID);
  log561("cli-entity-get", { lumiId, visibleComp: comp ?? null });
  return comp?.values?.[FIELD];
}

// ── Tests ─────────────────────────────────────────────────────────────

test.describe("TASK-561 LUMI-07 hybrid E-014 evidence", () => {
  test("GUI add+edit+undo/redo+save+reopen on Lumi, effect read back via editor-scene-cli", async ({ page }) => {
    test.setTimeout(900_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    expect((await snapshot(page)).entities, "fresh profile starts empty").toHaveLength(0);

    const lumiId = await importLumiViaGui(page);
    const beforeSnap = await snapshot(page);
    expect(
      compOf(beforeSnap, lumiId, TYPE_ID),
      "editor.Visible absent on Lumi before the GUI add (transition baseline)",
    ).toBeUndefined();
    await shot(page, "01-lumi-imported");

    // E-014 core: the GUI pick must produce the OBSERVED effect.
    const report = await addVisibleViaGui(page, lumiId);
    log561("add-report", report as any);
    expect(report.clickedPick).toBe(true);
    expect(report.transition, "type absent before, present after (same report)").toBe(true);
    expect(report.visual.card, "component card rendered").toBe(true);
    expect(report.visual.fieldRow, "field row rendered").toBe(true);
    expect(report.semantic.fieldValue, "materialized default visible=true").toBe(true);
    expect(report.errorToastText, "no error toast on success").toBeNull();
    expect(report.effectObserved, "E-014 single verdict").toBe(true);
    await shot(page, "02-visible-added");

    // GUI edit, then shared-history undo/redo — each step observed.
    await setVisibleViaGui(page, lumiId, false);
    await page.locator(`[data-testid="hierarchy-entity-${lumiId}"]`).click();
    await page.keyboard.press("Control+z");
    await expect
      .poll(async () => visibleValue(page, lumiId), {
        timeout: 15_000,
        message: "GUI undo restores visible=true in the document",
      })
      .toBe(true);
    await page.keyboard.press("Control+y");
    await expect
      .poll(async () => visibleValue(page, lumiId), {
        timeout: 15_000,
        message: "GUI redo reapplies visible=false in the document",
      })
      .toBe(false);
    log561("undo-redo", { afterUndo: true, afterRedo: false });
    await shot(page, "03-edited-undone-redone");

    // Save in the GUI (only the GUI saves; no WebMCP scene.save exists).
    // Name choice matters (observed run 2026-12-27): the backup import
    // registers the scene as "el-despertar" (project.json
    // active_scene). Saving under a fresh display name writes a
    // SECOND scene file and leaves active_scene pointing at the
    // imported document, so load_project would reopen the pre-edit
    // import. Saving under the scene's own project name is the
    // in-place save: same OPFS path, active scene = edited document.
    await saveSceneViaUi(page, "el-despertar");
    expect(
      await visibleValue(page, lumiId),
      "save does not mutate the in-session effect (visible=false)",
    ).toBe(false);

    // Reopen the same OPFS project and re-observe the effect.
    await page.reload();
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await loadProjectViaUi(page);
    await expect
      .poll(async () => ((await snapshot(page)).entities ?? []).length, {
        timeout: 30_000,
        message: "reopened project restores all 10 entities",
      })
      .toBe(10);
    const reopened = await snapshot(page);
    log561("reopened-lumi", {
      lumiId: lumiIdOf(reopened),
      types: ((entityOf(reopened, lumiIdOf(reopened))?.components ?? []) as any[]).map(
        (c: any) => c.type_id,
      ),
    });
    expect(lumiIdOf(reopened), "Lumi survives reopen with the same id").toBe(lumiId);
    expect(
      compOf(reopened, lumiId, TYPE_ID)?.values?.[FIELD],
      "editor.Visible=false persists across GUI save/reopen",
    ).toBe(false);
    await selectEntity(page, lumiId);
    await expect(visibleCheckbox(page)).toBeVisible({ timeout: 15_000 });
    await expect(visibleCheckbox(page)).not.toBeChecked();
    await shot(page, "04-reopened");

    // Second surface: the Rust CLI reads the same scene document.
    const cliValue = cliReadLumiVisible(reopened, lumiId);
    expect(
      cliValue,
      "editor-scene-cli entity-get observes editor.Visible=false on Lumi",
    ).toBe(false);
    log561("verdict-hybrid", { lumiId, cliVisible: cliValue, pageErrors: pageErrors.length });
    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });

  test("broken dispatch: the same GUI pick reports no effect (degraded never reads as success)", async ({ page }) => {
    test.setTimeout(900_000);
    await bootEditor(page);
    const lumiId = await importLumiViaGui(page);

    await breakDispatch(page);
    try {
      const report = await addVisibleViaGui(page, lumiId);
      log561("broken-report", report as any);
      expect(report.clickedPick).toBe(true);
      expect(report.effectObserved, "click without effect is not success (E-014)").toBe(false);
      expect(report.transition).toBe(false);
      expect(report.semantic.present).toBe(false);
      expect(report.errorToastText).toContain(
        "Add component failed: kernel error: injected TASK-447 dispatch failure",
      );
    } finally {
      await restoreDispatch(page);
    }
  });
});

// ── WebMCP lane (TASK-196/385 pattern; NOT_RUN without Chrome 151) ────

const CHROME_151_PINNED = path.join(
  os.homedir(),
  ".cache/ms-playwright/chromium-1234/chrome-linux64/chrome",
);
const WEBMCP_FLAGS = [
  "--enable-features=WebMCP,DevToolsWebMCPSupport",
  "--enable-webmcp-testing",
];
const INVOKE_TIMEOUT = 30_000;

/**
 * Resolve the Chrome 151 binary (TASK-385): $CHROME_151_PATH
 * override, then the pinned chromium-1234 path. No substitution
 * with other Playwright chromium builds (160/161 probed 2026-12-25
 * expose no `navigator.modelContext` under the 151 flags).
 */
function resolveChromium151(): string | null {
  const pinned = [process.env.CHROME_151_PATH, CHROME_151_PINNED].filter(
    (p): p is string => !!p,
  );
  for (const p of pinned) if (fs.existsSync(p)) return p;
  return null;
}

/** Environmental NOT_RUN verdict when no Chrome 151 binary exists. */
function resolveChromium151OrSkip(testInfo: TestInfo): string | null {
  const resolved = resolveChromium151();
  if (resolved) return resolved;
  const reason =
    "NOT_RUN: Chrome 151 binary not found (looked at $CHROME_151_PATH=" +
    `${process.env.CHROME_151_PATH ?? "<unset>"} and pinned path ${CHROME_151_PINNED}; ` +
    "no substitution with other chromium builds — probed 160/161 lack the " +
    "WebMCP surface under the 151 flags). Unlock: install Chrome for Testing " +
    "151.0.7922.34 at the pinned path or set CHROME_151_PATH to its binary, " +
    "then rerun: cd frontend && npx playwright test " +
    "tests/task561-lumi-hybrid-e014.spec.ts --config=playwright.task561.config.ts --workers=1";
  testInfo.annotations.push({ type: "NOT_RUN", description: reason });
  log561("webmcp-not-run", { reason });
  test.skip(true, reason);
  return null;
}

type WebMcpClient = Awaited<
  ReturnType<Awaited<ReturnType<typeof chromium.launch>>["newContext"]>["newCDPSession"]
>;

function invokeTool(
  client: WebMcpClient,
  frameId: string,
  toolName: string,
  input: Record<string, unknown>,
): Promise<Record<string, unknown>> {
  return new Promise((resolve, reject) => {
    let settled = false;
    const timer = setTimeout(() => {
      settled = true;
      reject(new Error(`invokeTool ${toolName} timed out`));
    }, INVOKE_TIMEOUT);
    let invocationId: string | undefined;
    const onResponded = (event: {
      invocationId?: string;
      status?: string;
      output?: { content?: Array<{ type: string; text: string }> };
    }) => {
      if (settled) return;
      if (invocationId !== undefined && event.invocationId !== invocationId) return;
      settled = true;
      clearTimeout(timer);
      if (event.status !== "Completed") {
        reject(new Error(
          `invokeTool ${toolName} status=${event.status ?? "?"} output=${JSON.stringify(event.output)}`,
        ));
        return;
      }
      const text = (event.output?.content ?? [])
        .filter((part) => part.type === "text")
        .map((part) => part.text)
        .join("");
      try {
        resolve(JSON.parse(text) as Record<string, unknown>);
      } catch {
        reject(new Error(`invokeTool ${toolName} non-JSON output: ${text}`));
      }
    };
    client.on("WebMCP.toolResponded" as never, onResponded as never);
    client
      .send("WebMCP.invokeTool" as never, { toolName, input, frameId } as never)
      .then((result: unknown) => {
        invocationId = (result as { invocationId: string }).invocationId;
      })
      .catch((error: unknown) => {
        settled = true;
        clearTimeout(timer);
        reject(error instanceof Error ? error : new Error(String(error)));
      });
  });
}

test.describe("TASK-561 WebMCP real-browser segment (Chrome 151)", () => {
  test("GUI-started Lumi scene <-> WebMCP: add, GUI edit read back, undo; no scene.save", async ({}, testInfo) => {
    test.setTimeout(900_000);
    const chromePath = resolveChromium151OrSkip(testInfo);
    if (!chromePath) return;

    const browser = await chromium.launch({
      executablePath: chromePath,
      headless: true,
      args: WEBMCP_FLAGS,
    });
    try {
      const context = await browser.newContext();
      const page = await context.newPage();
      const pageErrors: string[] = [];
      page.on("pageerror", (e) => pageErrors.push(String(e)));

      const client = (await context.newCDPSession(page)) as unknown as WebMcpClient;
      const discovered = new Map<string, { name: string; frameId?: string }>();
      let frameId = "";
      (client as unknown as {
        on: (event: string, handler: (e: { tools: Array<{ name: string; frameId?: string }> }) => void) => void;
      }).on("WebMCP.toolsAdded", (event) => {
        for (const tool of event.tools) {
          discovered.set(tool.name, tool);
          if (tool.frameId) frameId = tool.frameId;
        }
      });
      await client.send("WebMCP.enable" as never, {} as never);

      await bootEditor(page);

      const hasModelContext = await page.evaluate(
        () =>
          typeof (navigator as unknown as { modelContext?: { registerTool?: unknown } })
            .modelContext?.registerTool === "function",
      );
      expect(hasModelContext, "navigator.modelContext.registerTool present").toBe(true);

      // Scene starts from the visible GUI import — no injection.
      const lumiId = await importLumiViaGui(page);

      await expect
        .poll(() => discovered.size, { timeout: 30_000 })
        .toBeGreaterThan(0);
      const names = [...discovered.keys()];
      log561("webmcp-discovered", { names: names.sort() });
      for (const required of ["component.add", "component.set_field", "entity.get", "scene.undo"]) {
        expect(names, `tool ${required} discovered`).toContain(required);
      }
      expect(names, "WebMCP declares no scene.save tool in this revision").not.toContain("scene.save");
      expect(frameId, "toolsAdded carries a frameId for invocation").not.toBe("");

      // WebMCP adds the component; the effect must appear in the GUI.
      const added = await invokeTool(client, frameId, "component.add", {
        entity_id: lumiId,
        type_id: TYPE_ID,
        values: { [FIELD]: true },
      });
      expect(added.ok, `component.add payload: ${JSON.stringify(added)}`).toBe(true);
      await selectEntity(page, lumiId);
      await expect(visibleCheckbox(page)).toBeVisible({ timeout: 15_000 });
      await expect(visibleCheckbox(page)).toBeChecked();
      expect(
        await visibleValue(page, lumiId),
        "GUI document observes the WebMCP add (entity + card + field)",
      ).toBe(true);

      // GUI edits the field; WebMCP reads the new value back.
      await setVisibleViaGui(page, lumiId, false);
      const got = await invokeTool(client, frameId, "entity.get", { entity_id: lumiId });
      expect(got.ok, `entity.get payload: ${JSON.stringify(got)}`).toBe(true);
      const webmcpComp = ((got.entity as any)?.components ?? []).find(
        (c: any) => c.type_id === TYPE_ID,
      );
      expect(
        webmcpComp?.values?.[FIELD],
        "WebMCP entity.get observes the GUI edit visible=false",
      ).toBe(false);

      // WebMCP undo unwinds the shared GUI history.
      const undone = await invokeTool(client, frameId, "scene.undo", {});
      expect(undone.ok, `scene.undo payload: ${JSON.stringify(undone)}`).toBe(true);
      await expect
        .poll(async () => visibleValue(page, lumiId), {
          timeout: 15_000,
          message: "WebMCP undo restores visible=true in the GUI document",
        })
        .toBe(true);

      log561("verdict-webmcp", { lumiId, pageErrors: pageErrors.length });
      expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
      await context.close();
    } finally {
      await browser.close();
    }
  });
});
