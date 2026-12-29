/**
 * TASK-809 — gravity campaign platforms visible without distorting
 * their collisions.
 *
 * Reproduces the reported defect with the real project store in a
 * clean copy: the gravedad project files are copied to a fresh temp
 * directory (byte hashes compared against the source), wrapped as a
 * project backup and imported through the File menu into the real
 * OPFS store. After opening nivel-1 and pressing Fit, canvas pixels
 * are classified by the authored colours and their bounding boxes are
 * compared with the authored world bounds (visual = 100x reference
 * quad * transform scale, physical = explicit PlatformCollider).
 *
 * Pre-fix (RED, measured 2026-12-29): the green ground covered
 * 98.4% of the canvas as one 679x372 block, playerBandPixels=0 and no
 * platform was distinguishable. Post-fix: four separated green bodies
 * (ground 800x40 + three platforms) and the player is visible.
 *
 * Run: cd frontend && npx playwright test tests/task809-gravedad-scale.spec.ts
 *        --config=playwright.task809.config.ts --reporter=line
 */

import { test, expect, type Page } from "@playwright/test";
import { createHash } from "node:crypto";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import { PNG } from "pngjs";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import {
  snapshot as snapshotCanonical,
  dismissOnboardingIfVisible,
  openMenu,
} from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const SPEC_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(SPEC_DIR, "../..");
const PROJECT = path.join(REPO, "examples/lumi/campana/gravedad/project");
const NAMED_ENTITIES = 10;

function log809(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK809[${name}] ` + JSON.stringify(data));
}

const sha256 = (b: Buffer | string): string =>
  createHash("sha256").update(b).digest("hex");

// Deterministic STORE zip (same container as TASK-523/559/568/571).
const CRC_TABLE = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c;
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

function copyDir(src: string, dst: string): void {
  fs.mkdirSync(dst, { recursive: true });
  for (const entry of fs.readdirSync(src, { withFileTypes: true })) {
    const s = path.join(src, entry.name);
    const d = path.join(dst, entry.name);
    if (entry.isDirectory()) copyDir(s, d);
    else fs.copyFileSync(s, d);
  }
}

function walkFiles(root: string, base = root): string[] {
  const out: string[] = [];
  for (const entry of fs.readdirSync(root, { withFileTypes: true })) {
    const p = path.join(root, entry.name);
    if (entry.isDirectory()) out.push(...walkFiles(p, base));
    else out.push(path.relative(base, p).split(path.sep).join("/"));
  }
  return out.sort();
}

/** Clean copy of the gravity project (the source is never mutated). */
function cleanProjectCopy(tag: string): {
  root: string;
  zip: string;
  hashes: Record<string, string>;
} {
  const work = fs.mkdtempSync(path.join(os.tmpdir(), `task809-${tag}-`));
  const root = path.join(work, "project");
  copyDir(PROJECT, root);
  const rels = walkFiles(root);
  const sourceRels = walkFiles(PROJECT);
  expect(rels).toEqual(sourceRels);
  const hashes: Record<string, string> = {};
  const files: Array<{ path: string; data: Buffer }> = [];
  for (const rel of rels) {
    const data = fs.readFileSync(path.join(root, rel));
    const sourceData = fs.readFileSync(path.join(PROJECT, rel));
    expect(sha256(data), `clean copy byte-identical: ${rel}`).toBe(
      sha256(sourceData),
    );
    hashes[rel] = sha256(data);
    files.push({ path: rel, data });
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
  const zip = path.join(work, "gravedad-809.zip");
  fs.writeFileSync(zip, buildStoreZip(files));
  log809("clean-copy", {
    root,
    zip,
    files: rels.length,
    zip_sha256: sha256(fs.readFileSync(zip)),
  });
  return { root, zip, hashes };
}

async function snapshot(page: Page): Promise<any> {
  return snapshotCanonical(page as any);
}

async function importBackupViaGui(page: Page, zipPath: string): Promise<void> {
  const dropdown = await openMenu(page, "file");
  const chooserPromise = page.waitForEvent("filechooser", { timeout: 15_000 });
  await dropdown.locator('[data-testid="import-project-backup-btn"]').click();
  const chooser = await chooserPromise;
  await chooser.setFiles(zipPath);
  const confirm = page.locator('[data-testid="confirm-dialog-confirm-btn"]');
  for (let i = 0; i < 16; i++) {
    if (await confirm.isVisible().catch(() => false)) {
      await confirm.click();
      break;
    }
    if (((await snapshot(page))?.entities ?? []).length === NAMED_ENTITIES)
      break;
    await page.waitForTimeout(500);
  }
  await expect
    .poll(async () => ((await snapshot(page))?.entities ?? []).length, {
      timeout: 60_000,
      message: "imported gravedad nivel-1 shows 10 entities",
    })
    .toBe(NAMED_ENTITIES);
}

async function fitViewport(page: Page): Promise<void> {
  await page.evaluate(() => {
    (
      document.querySelector(
        '[data-testid="status-segment-zoom"]',
      ) as HTMLElement | null
    )?.click();
  });
  await page.waitForTimeout(200);
  await page.evaluate(() => {
    (
      document.querySelector(
        '[data-testid="status-zoom-fit"]',
      ) as HTMLElement | null
    )?.click();
  });
  await page.waitForTimeout(600);
}

interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
  area: number;
}

/** Connected components over a boolean mask (4-neighbour). */
function components(
  mask: Uint8Array,
  width: number,
  height: number,
  minArea: number,
): Rect[] {
  const seen = new Uint8Array(width * height);
  const out: Rect[] = [];
  const stack: number[] = [];
  for (let start = 0; start < mask.length; start++) {
    if (!mask[start] || seen[start]) continue;
    seen[start] = 1;
    stack.push(start);
    let minX = width;
    let maxX = -1;
    let minY = height;
    let maxY = -1;
    let area = 0;
    while (stack.length > 0) {
      const idx = stack.pop()!;
      const x = idx % width;
      const y = (idx / width) | 0;
      area++;
      if (x < minX) minX = x;
      if (x > maxX) maxX = x;
      if (y < minY) minY = y;
      if (y > maxY) maxY = y;
      if (x > 0 && mask[idx - 1] && !seen[idx - 1]) {
        seen[idx - 1] = 1;
        stack.push(idx - 1);
      }
      if (x + 1 < width && mask[idx + 1] && !seen[idx + 1]) {
        seen[idx + 1] = 1;
        stack.push(idx + 1);
      }
      if (y > 0 && mask[idx - width] && !seen[idx - width]) {
        seen[idx - width] = 1;
        stack.push(idx - width);
      }
      if (y + 1 < height && mask[idx + width] && !seen[idx + width]) {
        seen[idx + width] = 1;
        stack.push(idx + width);
      }
    }
    if (area >= minArea)
      out.push({
        x: minX,
        y: minY,
        w: maxX - minX + 1,
        h: maxY - minY + 1,
        area,
      });
  }
  return out;
}

interface CanvasAnalysis {
  png: PNG;
  width: number;
  height: number;
  greenComponents: Rect[];
  greenFraction: number;
  foregroundPixels: number;
}

async function analyzeCanvas(page: Page): Promise<CanvasAnalysis> {
  const canvas = page.locator("#bevy-canvas");
  const box = await canvas.boundingBox();
  expect(box, "bevy canvas has a bounding box").toBeTruthy();
  const shot = await canvas.screenshot();
  fs.writeFileSync(path.join(os.tmpdir(), "task809-canvas.png"), shot);
  const png = PNG.sync.read(shot);
  const { width, height, data } = png;
  const bg = [data[0], data[1], data[2]];
  const green = new Uint8Array(width * height);
  let greenCount = 0;
  let foreground = 0;
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const i = (y * width + x) * 4;
      const r = data[i];
      const g = data[i + 1];
      const b = data[i + 2];
      if (g > 90 && g > r + 30 && g > b + 30) {
        green[y * width + x] = 1;
        greenCount++;
      }
      const d = Math.abs(r - bg[0]) + Math.abs(g - bg[1]) + Math.abs(b - bg[2]);
      if (d > 40) foreground++;
    }
  }
  const comps = components(green, width, height, 1000).sort(
    (a, b) => b.area - a.area,
  );
  const analysis: CanvasAnalysis = {
    png,
    width,
    height,
    greenComponents: comps,
    greenFraction: greenCount / (width * height),
    foregroundPixels: foreground,
  };
  log809("canvas", {
    box,
    width,
    height,
    zoom: await page
      .locator('[data-testid="status-segment-zoom"]')
      .textContent()
      .catch(() => null),
    components: comps,
    greenFraction: analysis.greenFraction,
    foregroundPixels: foreground,
  });
  return analysis;
}

test("gravedad nivel-1 frames player, ground and platforms as distinguishable bodies", async ({
  page,
}) => {
  test.setTimeout(600_000);
  await page.setViewportSize({ width: 1920, height: 1080 });
  const copy = cleanProjectCopy("level1");

  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await dismissOnboardingIfVisible(page);
  await importBackupViaGui(page, copy.zip);
  await page.waitForTimeout(1000);
  await fitViewport(page);

  const analysis = await analyzeCanvas(page);
  const greens = analysis.greenComponents;
  // Post-fix: ground (800x40) + three platforms (160x24, 180x24,
  // 140x24) are four separated green bodies; the pre-fix ground
  // (100x scale = 80000x4000) filled the whole viewport instead.
  expect(greens.length, "ground + three platforms are visually separate").toBe(
    4,
  );
  expect(
    analysis.greenFraction,
    "ground does not fill the viewport",
  ).toBeLessThan(0.1);

  const ground = greens[0];
  const s = ground.w / 800;
  const bbox = (c: Rect) => ({
    left: (c.x - analysis.width / 2) / s,
    right: (c.x + c.w - analysis.width / 2) / s,
    top: (analysis.height / 2 - c.y) / s,
    bottom: (analysis.height / 2 - (c.y + c.h)) / s,
  });
  const near = (actual: number, expected: number, tol = 4) =>
    expect(
      Math.abs(actual - expected),
      `${actual} ≈ ${expected}`,
    ).toBeLessThanOrEqual(tol);

  const gb = bbox(ground);
  log809("ground-world-bounds", { scale: s, ...gb });
  near(gb.left, -400);
  near(gb.right, 400);
  near(gb.top, -260);
  near(gb.bottom, -300);

  const platforms = greens
    .slice(1)
    .map(bbox)
    .sort((a, b) => a.left - b.left);
  log809("platforms-world-bounds", { platforms });
  const expected = [
    { left: -260, right: -100, top: -190, bottom: -214 },
    { left: -30, right: 150, top: -150, bottom: -174 },
    { left: 170, right: 310, top: -200, bottom: -224 },
  ];
  expect(platforms.length).toBe(3);
  for (let i = 0; i < expected.length; i++) {
    const p = platforms[i];
    const e = expected[i];
    near(p.left, e.left);
    near(p.right, e.right);
    near(p.top, e.top);
    near(p.bottom, e.bottom);
  }

  // Player (lumi.png, scale 1 -> natural 256x32 at (-360,-240)) is
  // drawn above the ground strip: count foreground pixels in its
  // expected screen box.
  const px = (wx: number) => analysis.width / 2 + wx * s;
  const py = (wy: number) => analysis.height / 2 - wy * s;
  const box = {
    x0: Math.round(px(-360 - 128)),
    x1: Math.round(px(-360 + 128)),
    y0: Math.round(py(-240 + 16)),
    y1: Math.round(py(-240 - 16)),
  };
  const { width, height, data } = analysis.png;
  const bg = [data[0], data[1], data[2]];
  let playerPixels = 0;
  for (let y = Math.max(0, box.y0); y <= Math.min(height - 1, box.y1); y++) {
    for (let x = Math.max(0, box.x0); x <= Math.min(width - 1, box.x1); x++) {
      const i = (y * width + x) * 4;
      const d =
        Math.abs(data[i] - bg[0]) +
        Math.abs(data[i + 1] - bg[1]) +
        Math.abs(data[i + 2] - bg[2]);
      if (d > 40) playerPixels++;
    }
  }
  log809("player-pixels", { box, playerPixels });
  expect(
    playerPixels,
    "player sprite is visible in its authored box",
  ).toBeGreaterThan(500);
});
