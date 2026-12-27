/**
 * TASK-559 [LUMI-05] — Play and export exactly the scene created in
 * each route.
 *
 * Route A (SDK -> GUI): the versioned SDK project
 * (examples/lumi/sdk/project, TASK-558) is offered to the GUI through
 * the only visible whole-project intake, File > Import Project
 * Backup... (TASK-523). Attempt 1 uses the directory exactly as
 * versioned (no project.json — SDK hole H10): the import must refuse
 * it. Attempt 2 is a DECLARED assisted file preparation (the test
 * process wraps the same files plus a manifest and a minimal
 * project.json into a backup zip; no product code writes them) and
 * then drives the same visible import control. If the scene opens,
 * it is Played on the real canvas and exported through File >
 * Export Rust... (the GUI BSN-codegen route).
 *
 * Route B (GUI -> CLI): the assisted repetition of TASK-557 is
 * re-executed here as a declared assisted route (pure attempt is
 * probed and logged, then the same oracle assists as 557: exact
 * game.* schema ids/fields and exact marker names). The scene is
 * built/Played/saved/reopened with visible controls only;
 * `page.evaluate` only READS (snapshot, canvas pixels, DOM text).
 * The post-reopen snapshot is written to
 * examples/lumi/gui/project/scenes/el-despertar.scene.json so the
 * Rust cross tests (play-scene / BSN / replay) can play and export
 * exactly this document. The GUI Export Rust download is written to
 * examples/lumi/gui/export/el-despertar.scene.rs.
 *
 * Run: cd frontend && npx playwright test tests/task559-lumi-cross.spec.ts
 *      --config=playwright.task559.config.ts --reporter=line
 * Port: 53159 (own vite; :5173 never touched).
 * Screenshots: os.tmpdir()/task559-shots/.
 *
 * @full — needs the WASM engine + OPFS, like task557.
 */

import { test, expect, type Page } from "@playwright/test";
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

const WASM_LOAD_TIMEOUT = 120_000;
const SHOTS = path.join(os.tmpdir(), "task559-shots");
const SPEC_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(SPEC_DIR, "../..");
const SDK_PROJECT = path.join(REPO, "examples/lumi/sdk/project");
const ARTE_PNG = path.join(REPO, "examples/lumi/arte/lumi.png");
const GUI_SCENE_OUT = path.join(
  REPO,
  "examples/lumi/gui/project/scenes/el-despertar.scene.json",
);
const GUI_RS_OUT = path.join(
  REPO,
  "examples/lumi/gui/export/el-despertar.scene.rs",
);
const ZIP_DIR = path.join(os.tmpdir(), "task559-zips");

function log559(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK559[${name}] ` + JSON.stringify(data));
}
const sha256 = (b: Buffer | string): string =>
  createHash("sha256").update(b).digest("hex");

async function shot(page: Page, name: string): Promise<void> {
  fs.mkdirSync(SHOTS, { recursive: true });
  await page.screenshot({ path: path.join(SHOTS, `${name}.png`) });
  log559("shot", { name: path.join(SHOTS, `${name}.png`) });
}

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
  return (
    compOf(snap, id, "editor.Name")?.values?.name ??
    entityOf(snap, id)?.name ??
    ""
  );
}
async function visibleText(page: Page): Promise<string> {
  return page
    .evaluate(() => {
      const el = document.body as HTMLElement;
      return (el.innerText ?? "").replace(/\s+/g, " ").slice(0, 6000);
    })
    .catch(() => "");
}

// ── Deterministic STORE zip for the backup-import probe ──────────────
// Same container the product writer emits (TASK-523): local headers,
// CRC-32, no compression, sorted entries, fixed DOS date. Building
// the zip is test-process file preparation (declared assist), never
// a product write: the GUI import control validates it as-is.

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
    local.writeUInt16LE(0x0800, 6); // UTF-8 flag, like the product writer
    local.writeUInt16LE(0, 8); // STORE
    local.writeUInt16LE(0, 10); // fixed DOS time
    local.writeUInt16LE(0x21, 12); // fixed DOS date (1980-01-01)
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

function sdkBackupZip(withProjectJson: boolean): string {
  fs.mkdirSync(ZIP_DIR, { recursive: true });
  const rels = [
    "resources/lumi.png",
    "resources/lumi.png.meta.json",
    "scenes/el-despertar.scene.json",
  ];
  const files = rels.map((rel) => ({
    path: rel,
    data: fs.readFileSync(path.join(SDK_PROJECT, rel)),
  }));
  if (withProjectJson) {
    const projectJson = {
      version: "0.1",
      name: "El despertar (TASK-559 import probe)",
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
  }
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
  const out = path.join(
    ZIP_DIR,
    withProjectJson ? "sdk-with-project-json.zip" : "sdk-as-versioned.zip",
  );
  fs.writeFileSync(out, buildStoreZip(files));
  log559("zip-built", {
    out,
    withProjectJson,
    sha256: sha256(fs.readFileSync(out)),
    entries: files.map((f) => f.path).sort(),
  });
  return out;
}

// ── Canvas pixel reads (condensed from TASK-557) ─────────────────────

interface Pt {
  x: number;
  y: number;
}

async function canvasBitmap(page: Page): Promise<{
  b64: string;
  bw: number;
  bh: number;
}> {
  const canvas = page.locator("canvas").first();
  const box = await canvas.boundingBox();
  expect(box, "bevy canvas has a bounding box").toBeTruthy();
  const buf = await canvas.screenshot();
  return { b64: buf.toString("base64"), bw: box!.width, bh: box!.height };
}

/** Centroid of Lumi-head-green pixels (whole canvas), in world coords. */
async function findLumiHead(page: Page): Promise<Pt | null> {
  const { b64, bw, bh } = await canvasBitmap(page);
  return page.evaluate(
    async ({ b64, bw, bh }) => {
      const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
      const bmp = await createImageBitmap(new Blob([bytes], { type: "image/png" }));
      const c2d = document.createElement("canvas");
      c2d.width = bmp.width;
      c2d.height = bmp.height;
      const ctx = c2d.getContext("2d")!;
      ctx.drawImage(bmp, 0, 0);
      const d = ctx.getImageData(0, 0, bmp.width, bmp.height).data;
      const sx = bmp.width / bw;
      const sy = bmp.height / bh;
      let n = 0;
      let sumX = 0;
      let sumY = 0;
      for (let iy = 0; iy < bmp.height; iy += 2) {
        for (let ix = 0; ix < bmp.width; ix += 2) {
          const o = (iy * bmp.width + ix) * 4;
          const r = d[o];
          const g = d[o + 1];
          const b = d[o + 2];
          if (g > 185 && r >= 40 && r <= 160 && b >= 110 && b <= 220) {
            n++;
            sumX += ix / sx;
            sumY += iy / sy;
          }
        }
      }
      if (n < 8) return null;
      return { x: sumX / n - bw / 2, y: bh / 2 - sumY / n };
    },
    { b64, bw, bh },
  );
}

/** Bright-pixel count + centroid inside a world rect (presence/motion). */
async function rectPresence(
  page: Page,
  rect: { x0: number; y0: number; x1: number; y1: number },
): Promise<{ count: number; centroidX: number | null }> {
  const { b64, bw, bh } = await canvasBitmap(page);
  return page.evaluate(
    async ({ b64, bw, bh, rect }) => {
      const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
      const bmp = await createImageBitmap(new Blob([bytes], { type: "image/png" }));
      const c2d = document.createElement("canvas");
      c2d.width = bmp.width;
      c2d.height = bmp.height;
      const ctx = c2d.getContext("2d")!;
      ctx.drawImage(bmp, 0, 0);
      const d = ctx.getImageData(0, 0, bmp.width, bmp.height).data;
      const sx = bmp.width / bw;
      const sy = bmp.height / bh;
      const px0 = Math.round((bw / 2 + rect.x0) * sx);
      const px1 = Math.round((bw / 2 + rect.x1) * sx);
      const py0 = Math.round((bh / 2 - rect.y1) * sy);
      const py1 = Math.round((bh / 2 - rect.y0) * sy);
      let n = 0;
      let sumX = 0;
      for (let iy = Math.max(0, py0); iy < Math.min(bmp.height, py1); iy += 2) {
        for (let ix = Math.max(0, px0); ix < Math.min(bmp.width, px1); ix += 2) {
          const o = (iy * bmp.width + ix) * 4;
          const r = d[o];
          const g = d[o + 1];
          const b = d[o + 2];
          if (r > 95 || g > 95 || b > 120) {
            n++;
            sumX += ix / sx - bw / 2;
          }
        }
      }
      return { count: n, centroidX: n > 0 ? sumX / n : null };
    },
    { b64, bw, bh, rect },
  );
}

async function focusCanvas(page: Page): Promise<void> {
  const canvas = page.locator("canvas").first();
  const box = await canvas.boundingBox();
  if (box) {
    await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  }
}

/** Pulse a direction key until head x settles within ±tol of target. */
async function driveToX(
  page: Page,
  targetX: number,
  deadlineMs = 45_000,
  tol = 40,
): Promise<Pt | null> {
  const start = Date.now();
  let head: Pt | null = null;
  while (Date.now() - start < deadlineMs) {
    head = await findLumiHead(page).catch(() => null);
    if (!head) {
      await page.waitForTimeout(500);
      continue;
    }
    if (Math.abs(head.x - targetX) <= tol) {
      await page.waitForTimeout(900);
      const again = await findLumiHead(page).catch(() => null);
      if (again && Math.abs(again.x - targetX) <= tol * 1.6) return again;
      head = again ?? head;
      continue;
    }
    const key = head.x < targetX ? "ArrowRight" : "ArrowLeft";
    await page.keyboard.down(key);
    await page.waitForTimeout(250);
    await page.keyboard.up(key);
    await page.waitForTimeout(200);
  }
  return head;
}

async function startPlay(page: Page): Promise<void> {
  await page.locator('[data-testid="play-btn"]').click();
  await expect(page.locator('[data-testid="mode-context-bar-mode"]')).toContainText(
    /play/i,
    { timeout: 20_000 },
  );
  await page.waitForTimeout(1200);
  await focusCanvas(page);
}

async function stopPlay(page: Page): Promise<void> {
  await page.locator('[data-testid="stop-btn"]').first().click();
  await expect(page.locator('[data-testid="play-btn"]')).toBeVisible({
    timeout: 20_000,
  });
  await page.waitForTimeout(800);
}

// ── GUI creation helpers (condensed from TASK-557; visible controls only) ──

async function createEntityViaGui(page: Page): Promise<string> {
  const before = new Set(
    ((await snapshot(page))?.entities ?? []).map((e: any) => e.id),
  );
  await page
    .locator('[data-testid="add-entity-btn"], [data-testid="add-entity-btn-empty"]')
    .first()
    .click();
  let newId = "";
  await expect
    .poll(
      async () => {
        const fresh = ((await snapshot(page))?.entities ?? []).filter(
          (e: any) => !before.has(e.id),
        );
        newId = fresh[0]?.id ?? "";
        return newId;
      },
      { timeout: 30_000, message: "GUI add-entity creates an entity" },
    )
    .not.toBe("");
  return newId;
}

async function selectEntity(page: Page, id: string): Promise<void> {
  await page.locator(`[data-testid="hierarchy-entity-${id}"]`).click();
  await expect(page.locator('[data-testid="field-translation-x"]')).toBeVisible({
    timeout: 15_000,
  });
}

async function renameViaGui(page: Page, id: string, name: string): Promise<void> {
  const row = page.locator(`[data-testid="hierarchy-entity-${id}"]`);
  await row.scrollIntoViewIfNeeded().catch(() => {});
  await row.locator(".name").dblclick();
  const input = page.locator('[data-testid="hierarchy-rename-input"]');
  await expect(input).toBeVisible({ timeout: 10_000 });
  await input.fill(name);
  await input.press("Enter");
  await expect(row).toContainText(name, { timeout: 10_000 });
}

async function typeFieldEnter(
  page: Page,
  testid: string,
  value: string,
): Promise<void> {
  const input = page.locator(`[data-testid="${testid}"]`).first();
  await input.click();
  await page.keyboard.press("Control+a");
  await page.keyboard.type(value);
  await page.keyboard.press("Enter");
}

async function setTransformField(
  page: Page,
  id: string,
  field: "translation" | "scale",
  axis: "x" | "y",
  value: number,
): Promise<void> {
  await typeFieldEnter(page, `field-${field}-${axis}`, String(value));
  await expect
    .poll(
      async () =>
        compOf(await snapshot(page), id, "editor.Transform2D")?.values?.[field]?.[
          axis
        ],
      { timeout: 15_000, message: `${field}.${axis} committed via Inspector` },
    )
    .toBe(value);
}

async function setColorField(
  page: Page,
  id: string,
  channel: "r" | "g" | "b",
  value: number,
): Promise<boolean> {
  try {
    await typeFieldEnter(page, `field-color-${channel}`, String(value));
    await expect
      .poll(
        async () =>
          Math.abs(
            (compOf(await snapshot(page), id, "editor.Sprite2D")?.values?.color?.[
              channel
            ] ?? -1) - value,
          ),
        { timeout: 8_000, message: `color.${channel} committed` },
      )
      .toBeLessThan(0.03);
    return true;
  } catch {
    log559("color-field-failed", { id, channel, value });
    return false;
  }
}

async function createClipViaGui(
  page: Page,
  clipName: string,
  columns: number,
  frameCount: number,
): Promise<void> {
  await page.waitForSelector('[data-testid="animation-clip-section"]', {
    timeout: 30_000,
  });
  const clipStatus = page.locator('[data-testid="clip-status"]');
  const fill = async (testId: string, value: string) => {
    const loc = page.locator(`[data-testid="${testId}"]`);
    await loc.fill(value);
    await expect(loc).toHaveValue(value);
  };
  let bound = false;
  for (let attempt = 0; attempt < 3 && !bound; attempt++) {
    await fill("clip-name-input", clipName);
    await fill("clip-tile-w-input", "32");
    await fill("clip-tile-h-input", "32");
    await fill("clip-columns-input", String(columns));
    await fill("clip-spacing-input", "0");
    await fill("clip-frame-count-input", String(frameCount));
    await fill("clip-duration-input", "3600000");
    const loop = page.locator('[data-testid="clip-loop-input"]');
    if (await loop.isChecked()) await loop.uncheck();
    await page.locator('[data-testid="clip-create-btn"]').click();
    try {
      await expect(clipStatus).toContainText(`Clip "${clipName}" created and bound`, {
        timeout: 15_000,
      });
      bound = true;
    } catch {
      log559("clip-create-retry", { clipName, attempt });
    }
  }
  expect(bound, `clip ${clipName} created via Inspector`).toBe(true);
}

async function openAddComponent(page: Page, entityId: string): Promise<void> {
  await page.locator(`[data-testid="add-component-btn-${entityId}"]`).click();
  await expect(
    page.locator(`[data-testid="add-component-search-${entityId}"]`),
  ).toBeVisible({ timeout: 10_000 });
}

async function addComponentSearchText(
  page: Page,
  entityId: string,
  term: string,
): Promise<string> {
  const search = page.locator(`[data-testid="add-component-search-${entityId}"]`);
  await search.fill(term);
  await page.waitForTimeout(600);
  return page
    .locator(`[data-testid^="add-component-dropdown-"]`)
    .first()
    .innerText()
    .catch(() => "");
}

async function addComponentViaGui(
  page: Page,
  entityId: string,
  typeId: string,
  searchTerm: string,
): Promise<void> {
  await selectEntity(page, entityId);
  await openAddComponent(page, entityId);
  const text = await addComponentSearchText(page, entityId, searchTerm);
  log559("add-component-search", { entityId, searchTerm, text: text.slice(0, 160) });
  await page.locator(`[data-testid="add-schema-${typeId}"]`).click();
  await page.waitForTimeout(800);
  const card = page.locator(`[data-testid="component-${typeId}"]`).first();
  if ((await card.count()) === 0) {
    await selectEntity(page, entityId);
  }
  await card.scrollIntoViewIfNeeded().catch(() => {});
  await expect(card).toBeVisible({ timeout: 15_000 });
}

async function createSchemaViaGui(
  page: Page,
  typeId: string,
  displayName: string,
  fields: Array<{ name: string; def: number }>,
): Promise<void> {
  const header = page.locator(
    '[data-testid="inspector-section-ai-actions"] .inspector-section-header',
  );
  if ((await header.getAttribute("aria-expanded").catch(() => null)) !== "true") {
    await header.click();
    await page.waitForTimeout(400);
  }
  const newBtn = page.locator(".new-schema-btn");
  await expect(newBtn).toBeVisible({ timeout: 10_000 });
  await newBtn.click();
  const panel = page.locator(".schema-authoring-panel");
  await expect(panel).toBeVisible({ timeout: 10_000 });
  await panel.locator('input[placeholder="game.MyComponent"]').fill(typeId);
  await panel.locator('input[placeholder="My Component"]').fill(displayName);
  for (const field of fields) {
    await panel.locator(".add-field-btn").click();
    await page.waitForTimeout(300);
    await panel.locator("input.schema-field-name").last().fill(field.name);
    await panel.locator("select.schema-field-type").last().selectOption("F32");
    await page.waitForTimeout(300);
    await panel
      .locator(".schema-default-value input[type='number']")
      .last()
      .fill(String(field.def));
  }
  await panel.locator('[data-testid="schema-save-btn"]').click();
  await expect(panel).toHaveCount(0, { timeout: 20_000 });
  log559("schema-created", { typeId, fields });
}

// ── Shared: GUI Export Rust capture (visible File menu route) ────────

async function exportRustViaGui(page: Page): Promise<string> {
  const dropdown = await openMenu(page, "file");
  await dropdown.locator('[data-testid="export-rs-btn"]').click();
  const modal = page.locator('[data-testid="export-rs-modal"]');
  await expect(modal).toBeVisible({ timeout: 20_000 });
  const source = await page
    .locator('[data-testid="export-rs-source"]')
    .inputValue({ timeout: 30_000 })
    .catch(() => "");
  const modalText = (await visibleText(page)).slice(0, 1500);
  log559("export-rust", {
    chars: source.length,
    sha256: sha256(source),
    warningsExcerpt: modalText.slice(0, 600),
  });
  await page.locator('[data-testid="export-rs-close-btn"]').click();
  await expect(modal).toHaveCount(0, { timeout: 10_000 });
  return source;
}

async function importBackupViaGui(page: Page, zipPath: string): Promise<void> {
  const dropdown = await openMenu(page, "file");
  const chooserPromise = page.waitForEvent("filechooser", { timeout: 15_000 });
  await dropdown.locator('[data-testid="import-project-backup-btn"]').click();
  const chooser = await chooserPromise;
  await chooser.setFiles(zipPath);
}

// TASK-557 LEVEL table (verbatim): GUI-authored layout of El despertar.
interface LevelItem {
  key: string;
  name: string;
  x: number;
  y: number;
  sx: number;
  sy: number;
  color: [number, number, number] | null;
}
const LEVEL: LevelItem[] = [
  { key: "lumi", name: "Lumi", x: -300, y: -138, sx: 2, sy: 2, color: null },
  { key: "suelo", name: "Suelo", x: 0, y: -190, sx: 6.8, sy: 0.4, color: [0.55, 0.35, 0.18] },
  { key: "p1", name: "Plataforma1", x: -200, y: -102, sx: 1.7, sy: 0.24, color: [0.35, 0.45, 0.65] },
  { key: "p2", name: "Plataforma2", x: -40, y: -22, sx: 1.7, sy: 0.24, color: [0.45, 0.5, 0.35] },
  { key: "p3", name: "Plataforma3", x: 130, y: 48, sx: 1.7, sy: 0.24, color: [0.4, 0.45, 0.55] },
  { key: "s1", name: "Semilla1", x: -200, y: -58, sx: 0.32, sy: 0.32, color: [1, 0.85, 0.15] },
  { key: "s2", name: "Semilla2", x: -40, y: 22, sx: 0.32, sy: 0.32, color: [1, 0.55, 0.2] },
  { key: "s3", name: "Semilla3", x: 130, y: 92, sx: 0.32, sy: 0.32, color: [0.95, 0.35, 0.8] },
  { key: "guardian", name: "Guardian", x: 200, y: -138, sx: 0.64, sy: 0.64, color: [1, 0.4, 0.4] },
  { key: "puerta", name: "Puerta", x: 315, y: -122, sx: 0.64, sy: 1.28, color: [0.45, 0.65, 1] },
];

test.describe("TASK-559 LUMI-05 cross-route play/export", () => {
  test("A: SDK scene through the visible GUI import, Play and Export Rust", async ({
    page,
  }) => {
    test.setTimeout(1_500_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));
    const sdkSceneSha = sha256(fs.readFileSync(path.join(SDK_PROJECT, "scenes/el-despertar.scene.json")));
    log559("sdk-scene", { sha256: sdkSceneSha });
    const zipRaw = sdkBackupZip(false);
    const zipAssisted = sdkBackupZip(true);

    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await dismissOnboardingIfVisible(page);
    expect((await snapshot(page)).entities, "fresh profile starts empty").toHaveLength(0);

    // Attempt 1: the SDK directory exactly as versioned (no project.json).
    await importBackupViaGui(page, zipRaw);
    await page.waitForTimeout(3000);
    const refusal = await visibleText(page);
    await shot(page, "01-sdk-import-as-versioned");
    log559("sdk-import-raw", {
      refusedNoProjectJson: /no project\.json/i.test(refusal),
      excerpt: refusal.slice(0, 600),
      entities: ((await snapshot(page)).entities ?? []).length,
    });
    expect(
      /no project\.json; refusing to import/i.test(refusal),
      "GUI refuses the SDK directory as versioned (H10: no project.json)",
    ).toBe(true);
    expect(
      ((await snapshot(page)).entities ?? []).length,
      "refused import writes nothing",
    ).toBe(0);

    // Attempt 2 (declared assist): same files + manifest + minimal
    // project.json prepared by the test process; the GUI import
    // control does the validation/restore/load.
    log559("assist", {
      what: "test-process zip wraps SDK files + backup-manifest.json + minimal project.json (version/scenes/active_scene)",
      gap: "H10: no public route writes project.json for a CLI/SDK-authored directory",
    });
    await importBackupViaGui(page, zipAssisted);
    // A dirty-destination confirm may appear; the profile is empty,
    // so confirm only if the dialog is actually shown. Poll: the
    // dialog races the import completion.
    const confirmBtn = page.locator('[data-testid="confirm-dialog-confirm-btn"]');
    for (let i = 0; i < 16; i++) {
      if (await confirmBtn.isVisible().catch(() => false)) {
        log559("import-confirm-shown", { afterMs: i * 500 });
        await confirmBtn.click();
        break;
      }
      if (((await snapshot(page)).entities ?? []).length === 10) break;
      await page.waitForTimeout(500);
    }
    await expect
      .poll(async () => ((await snapshot(page)).entities ?? []).length, {
        timeout: 60_000,
        message: "assisted import opens the SDK scene (10 entities)",
      })
      .toBe(10);
    const opened = await snapshot(page);
    const openedNames = (opened.entities ?? []).map((e: any) => nameOf(opened, e.id)).sort();
    const openedRows = (opened.entities ?? []).map((e: any) => ({
      id: e.id,
      name: nameOf(opened, e.id),
      translation: compOf(opened, e.id, "editor.Transform2D")?.values?.translation,
      scale: compOf(opened, e.id, "editor.Transform2D")?.values?.scale,
      asset: compOf(opened, e.id, "editor.Sprite2D")?.values?.asset,
      clip: compOf(opened, e.id, "editor.Sprite2D")?.values?.clip,
      playerController: compOf(opened, e.id, "game.PlayerController")?.values,
      enemyPatrol: compOf(opened, e.id, "game.EnemyPatrol")?.values,
    }));
    log559("sdk-opened-in-gui", { openedNames, openedRows });
    expect(openedNames).toEqual(
      ["Enemy", "Goal", "Ground", "Pickup", "Pickup", "Pickup", "PlatformA", "PlatformB", "PlatformC", "Player"].sort(),
    );
    await shot(page, "02-sdk-opened-edit");

    // Play the opened scene on the real canvas.
    await startPlay(page);
    await page.waitForTimeout(2000);
    await shot(page, "03-sdk-play-start");
    const bandAll = { x0: -450, y0: -160, x1: 450, y1: 200 };
    const before = await rectPresence(page, bandAll);
    await page.keyboard.down("ArrowRight");
    await page.waitForTimeout(2500);
    await page.keyboard.up("ArrowRight");
    await page.waitForTimeout(1000);
    const afterWalk = await rectPresence(page, bandAll);
    const headWalk = await findLumiHead(page).catch(() => null);
    log559("sdk-play-walk", { before, afterWalk, headWalk });
    await page.keyboard.down("Space");
    await page.waitForTimeout(200);
    await page.keyboard.up("Space");
    await page.waitForTimeout(2500);
    const headJump = await findLumiHead(page).catch(() => null);
    await shot(page, "04-sdk-play-jump");
    log559("sdk-play-jump", { headWalk, headJump });
    const playText = await visibleText(page);
    const winSurface = /you win|victoria|has ganado|level complete|match won|you won/i.test(playText);
    const loseSurface = /game over|you lose|derrota|perdist|has perdido/i.test(playText);
    log559("sdk-play-surfaces", { winSurface, loseSurface });
    await stopPlay(page);

    // Export the opened scene from the GUI (Export Rust...).
    const rust = await exportRustViaGui(page);
    log559("sdk-export-rust", { chars: rust.length, sha256: sha256(rust) });
    expect(rust.length, "GUI Export Rust produces source for the SDK scene").toBeGreaterThan(0);
    expect(rust).toContain("Player");
    log559("verdictA", { pageErrors: pageErrors.length });
  });

  test("B: GUI-built scene (assisted repetition of 557) Play, save, reopen, capture, export", async ({
    page,
  }) => {
    test.setTimeout(1_500_000);
    const gaps: string[] = [];
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await dismissOnboardingIfVisible(page);
    expect((await snapshot(page)).entities, "fresh profile starts empty").toHaveLength(0);

    // Build the level with visible controls (TASK-557 LEVEL table).
    const ids: Record<string, string> = {};
    for (const item of LEVEL) {
      const id = await createEntityViaGui(page);
      ids[item.key] = id;
      await renameViaGui(page, id, item.name);
    }
    for (const item of LEVEL) {
      const id = ids[item.key];
      await selectEntity(page, id);
      await setTransformField(page, id, "translation", "x", item.x);
      await setTransformField(page, id, "translation", "y", item.y);
      await setTransformField(page, id, "scale", "x", item.sx);
      await setTransformField(page, id, "scale", "y", item.sy);
      if (item.color) {
        await setColorField(page, id, "r", item.color[0]);
        await setColorField(page, id, "g", item.color[1]);
        await setColorField(page, id, "b", item.color[2]);
      }
    }
    log559("built-entities", { ids });
    await selectEntity(page, ids.lumi);
    await page
      .locator('[data-testid="component-editor.Sprite2D"] [data-testid="sprite-asset-import-input"]')
      .setInputFiles(ARTE_PNG);
    await expect(
      page.locator('[data-testid="component-editor.Sprite2D"] [data-testid="sprite-asset-import-status"]'),
    ).toContainText("lumi.png", { timeout: 30_000 });
    await createClipViaGui(page, "reposo", 8, 1);
    await shot(page, "05-gui-built-edit");

    // PURE probe (logged, not branched on): does the catalog now
    // discover gameplay components in an empty-built project?
    await selectEntity(page, ids.lumi);
    await openAddComponent(page, ids.lumi);
    const pureSearch = await addComponentSearchText(page, ids.lumi, "patrol");
    log559("pure-catalog-probe", { search: "patrol", text: pureSearch.slice(0, 300) });
    await page.keyboard.press("Escape");
    await page.waitForTimeout(400);

    // ASSISTED repetition (declared; same assists as TASK-557):
    // oracle schema ids/fields + exact marker names.
    log559("assist", {
      what: "create schemas game.PlayerController{speed,jump_force} + game.EnemyPatrol{speed,patrol_range} via AI Actions > + New Schema; rename to Pickup/Enemy/Goal",
      gap: "557 G1/G2/G7: gameplay undiscoverable in pure GUI; marker names are exact-name oracle knowledge",
    });
    await selectEntity(page, ids.lumi);
    await createSchemaViaGui(page, "game.PlayerController", "Player Controller", [
      { name: "speed", def: 220 },
      { name: "jump_force", def: 400 },
    ]);
    await selectEntity(page, ids.guardian);
    await createSchemaViaGui(page, "game.EnemyPatrol", "Enemy Patrol", [
      { name: "speed", def: 60 },
      { name: "patrol_range", def: 110 },
    ]);
    await addComponentViaGui(page, ids.lumi, "game.PlayerController", "PlayerController");
    await renameViaGui(page, ids.guardian, "Enemy");
    await renameViaGui(page, ids.s1, "Pickup");
    await renameViaGui(page, ids.s2, "Pickup");
    await renameViaGui(page, ids.s3, "Pickup");
    await renameViaGui(page, ids.puerta, "Goal");
    await addComponentViaGui(page, ids.guardian, "game.EnemyPatrol", "EnemyPatrol");
    await shot(page, "06-gui-assisted-build");
    const builtSnap = await snapshot(page);
    log559("gui-built-snapshot", {
      entities: (builtSnap.entities ?? []).map((e: any) => ({
        id: e.id,
        name: nameOf(builtSnap, e.id),
        translation: compOf(builtSnap, e.id, "editor.Transform2D")?.values?.translation,
        scale: compOf(builtSnap, e.id, "editor.Transform2D")?.values?.scale,
        color: compOf(builtSnap, e.id, "editor.Sprite2D")?.values?.color,
        asset: compOf(builtSnap, e.id, "editor.Sprite2D")?.values?.asset,
        clip: compOf(builtSnap, e.id, "editor.Sprite2D")?.values?.clip,
        playerController: compOf(builtSnap, e.id, "game.PlayerController")?.values,
        enemyPatrol: compOf(builtSnap, e.id, "game.EnemyPatrol")?.values,
      })),
      animationClips: builtSnap.animation_clips,
      sceneId: builtSnap.scene_id,
      sceneName: builtSnap.name,
    });

    // Play assisted (bounded, recorded outcomes like 557).
    await startPlay(page);
    await page.waitForTimeout(2000);
    const enemyBand = { x0: 60, y0: -165, x1: 340, y1: -105 };
    const patrolFirst = await rectPresence(page, enemyBand);
    let patrolMoved = false;
    const patrolStart = Date.now();
    let patrolLast = patrolFirst;
    while (Date.now() - patrolStart < 45_000) {
      await page.waitForTimeout(3000);
      patrolLast = await rectPresence(page, enemyBand);
      if (
        patrolFirst.centroidX !== null &&
        patrolLast.centroidX !== null &&
        Math.abs(patrolLast.centroidX - patrolFirst.centroidX) >= 15
      ) {
        patrolMoved = true;
        break;
      }
    }
    log559("gui-patrol", { patrolFirst, patrolLast, patrolMoved });
    expect(patrolMoved, "guardian patrols in Play").toBe(true);
    const headAtSpawn = await findLumiHead(page).catch(() => null);
    const walked = await driveToX(page, -100, 60_000, 50);
    log559("gui-play-drive", { headAtSpawn, walked });
    await shot(page, "07-gui-play-assisted");
    const playText = await visibleText(page);
    const winSurface = /you win|victoria|has ganado|level complete|match won|you won/i.test(playText);
    const loseSurface = /game over|you lose|derrota|perdist|has perdido/i.test(playText);
    log559("gui-play-surfaces", { winSurface, loseSurface });
    expect(winSurface, "GAP-PIN: no visible win surface in GUI Play").toBe(false);
    expect(loseSurface, "GAP-PIN: no visible lose surface in GUI Play").toBe(false);
    gaps.push(
      "GUI Play shows no win/lose surface (557 G3): match outcome has no visible HUD/banner in the preview",
    );
    const playEndHead = await findLumiHead(page).catch(() => null);
    await stopPlay(page);

    // Restart probe: plain Stop -> Play must respawn at (-300,-138).
    await startPlay(page);
    await page.waitForTimeout(2500);
    const restartHead = await findLumiHead(page).catch(() => null);
    log559("gui-restart-probe", { playEndHead, restartHead, spawnX: -300 });
    gaps.push(
      "GUI Stop->Play restart: see gui-restart-probe (557: resumes at play-end, does not respawn)",
    );
    await stopPlay(page);

    // Save, export from GUI, reload, reopen, capture the document.
    await saveSceneViaUi(page, "El despertar");
    const rust = await exportRustViaGui(page);
    fs.mkdirSync(path.dirname(GUI_RS_OUT), { recursive: true });
    fs.writeFileSync(GUI_RS_OUT, rust);
    log559("gui-export-rust-written", {
      path: GUI_RS_OUT,
      chars: rust.length,
      sha256: sha256(rust),
    });
    expect(rust.length, "GUI Export Rust produces source for the GUI scene").toBeGreaterThan(0);

    const preReloadIds = ((await snapshot(page)).entities ?? []).map((e: any) => e.id).sort();
    await page.reload();
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await loadProjectViaUi(page);
    await expect
      .poll(async () => ((await snapshot(page)).entities ?? []).length, {
        timeout: 30_000,
        message: "reopened scene restores all 10 entities",
      })
      .toBe(10);
    const reopened = await snapshot(page);
    expect(
      (reopened.entities ?? []).map((e: any) => e.id).sort(),
      "entity ids identical after reopen (same project)",
    ).toEqual(preReloadIds);
    const reopenedNames = (reopened.entities ?? []).map((e: any) => nameOf(reopened, e.id)).sort();
    log559("gui-reopened", { reopenedNames });
    expect(reopenedNames).toEqual(
      ["Enemy", "Goal", "Lumi", "Pickup", "Pickup", "Pickup", "Plataforma1", "Plataforma2", "Plataforma3", "Suelo"].sort(),
    );
    expect(
      compOf(reopened, ids.lumi, "game.PlayerController"),
      "PlayerController survives save/reopen",
    ).toBeTruthy();
    expect(
      compOf(reopened, ids.guardian, "game.EnemyPatrol"),
      "EnemyPatrol survives save/reopen",
    ).toBeTruthy();

    // Capture the exact GUI-authored document for the CLI/BSN/replay
    // cross tests. The read is the established snapshot read; the
    // test process persists it (the GUI saves to OPFS, not to disk).
    fs.mkdirSync(path.dirname(GUI_SCENE_OUT), { recursive: true });
    const captured = JSON.stringify(reopened, null, 2) + "\n";
    fs.writeFileSync(GUI_SCENE_OUT, captured);
    log559("gui-scene-captured", {
      path: GUI_SCENE_OUT,
      sha256: sha256(captured),
      sceneId: reopened.scene_id,
      sceneName: reopened.name,
    });
    await shot(page, "08-gui-reopened");
    log559("verdictB", { gaps, pageErrors: pageErrors.length });
  });
});




