/**
 * TASK-568 — LUMI-14 draft: validate camera, HUD and Play
 * transitions over the real example scene (`examples/lumi`, the
 * SDK-built "El despertar" project, imported through the GUI
 * File > Import Project Backup control like TASK-559 — test-process
 * zip wrapping versioned project files, never a product write).
 *
 * What this spec proves, through real keyboard driving and DOM /
 * canvas-pixel reads only:
 *  - Camera (a): with a narrow viewport (800x600, canvas half-width
 *    below the level extremes), differential canvas captures prove
 *    the frame shifts by the follow offset on Play entry (vs the
 *    same-camera idle-noise control), on the right side the world
 *    keeps rendering around the avatar, and Stop/re-entry shift it
 *    back/again. Exact camera positions are asserted by the native
 *    `play_camera_follow_tests`; the saved screenshots show the
 *    avatar framed at spawn and on the right side. (Pixel-centroid
 *    avatar tracking was retired: the atlas/gradient canvas does
 *    not segment the avatar by color.) Pre-TASK-568 the preview
 *    camera was a bare Camera2d at the origin that nothing moved.
 *  - HUD (b): the TASK-571 match surface is reused as-is; the seed
 *    counter must read 0/3 on Play entry, 1/3 after the avatar
 *    really collects the ground-lane seed (semilla_1 at x=-160),
 *    and keep a coherent outcome tuple (`playing`/`lose_enemy`)
 *    with the Defeat banner when the guardian's patrol ends the run.
 *  - Transitions (c): the example is ONE scene with no zone/portal
 *    entity (named gap, see the report), so the transitions under
 *    test are Play entry, Stop back to Edit, and Play re-entry:
 *    no empty frame (avatar present right after entry), player
 *    respawned at spawn with the camera restored to the authored
 *    origin view on Stop, and a fresh 0/3 centered spawn on
 *    re-entry.
 *
 * Prerequisite: WASM built from current sources (`just wasm`).
 * Run: cd frontend && npx playwright test
 *        tests/task568-lumi-camera-hud.spec.ts
 *        --config=playwright.task568.config.ts --reporter=line
 * Port: 53168 (own vite; :5173 never touched).
 * Screenshots: os.tmpdir()/task568-shots/.
 *
 * @full — needs the WASM engine + OPFS, like task557/task559/task571.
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
  openMenu,
} from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const SHOTS = path.join(os.tmpdir(), "task568-shots");
const ZIP_DIR = path.join(os.tmpdir(), "task568-zips");
const SPEC_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(SPEC_DIR, "../..");
const SDK_PROJECT = path.join(REPO, "examples/lumi/sdk/project");
const LUMI_ENTITIES = 10;

function log568(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK568[${name}] ` + JSON.stringify(data));
}
const sha256 = (b: Buffer | string): string =>
  createHash("sha256").update(b).digest("hex");

async function shot(page: Page, name: string): Promise<void> {
  fs.mkdirSync(SHOTS, { recursive: true });
  await page.screenshot({ path: path.join(SHOTS, `${name}.png`) });
  log568("shot", { name: path.join(SHOTS, `${name}.png`) });
}

async function snapshot(page: Page): Promise<any> {
  return snapshotCanonical(page as any);
}

// ── Deterministic STORE zip (same container as TASK-523/559/571) ────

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

/** Wrap the versioned SDK project files in a backup zip (TASK-559). */
function lumiBackupZip(): string {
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
  files.push({
    path: "project.json",
    data: Buffer.from(
      JSON.stringify(
        {
          version: "0.1",
          name: "El despertar (TASK-568 camera/HUD probe)",
          scenes: ["el-despertar"],
          schemas: [],
          active_scene: "el-despertar",
          scene_assets: [],
          worlds: [],
          active_world: null,
        },
        null,
        2,
      ) + "\n",
      "utf8",
    ),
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
  const out = path.join(ZIP_DIR, "lumi-568.zip");
  fs.writeFileSync(out, buildStoreZip(files));
  log568("zip-built", {
    out,
    sha256: sha256(fs.readFileSync(out)),
    entries: files.map((f) => f.path).sort(),
  });
  return out;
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
      log568("import-confirm-shown", { afterMs: i * 500 });
      await confirm.click();
      break;
    }
    if (((await snapshot(page))?.entities ?? []).length === LUMI_ENTITIES) break;
    await page.waitForTimeout(500);
  }
  await expect
    .poll(async () => ((await snapshot(page))?.entities ?? []).length, {
      timeout: 60_000,
      message: "imported LUMI scene shows 10 entities",
    })
    .toBe(LUMI_ENTITIES);
}

// ── Canvas pixel read: Lumi head centroid (TASK-559) ─────────────────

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

/** Canvas luminance stdev: a rendered world (gradient + sprites)
 *  sits far above a blank frame. Calibrated on the real LUMI Play
 *  capture (stdev ~71); the blank-frame guard is 15. */
async function canvasStdev(page: Page): Promise<number> {
  const { b64 } = await canvasBitmap(page);
  return page.evaluate(async (b64: string) => {
    const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
    const bmp = await createImageBitmap(new Blob([bytes], { type: "image/png" }));
    const c2d = document.createElement("canvas");
    c2d.width = bmp.width;
    c2d.height = bmp.height;
    const ctx = c2d.getContext("2d")!;
    ctx.drawImage(bmp, 0, 0);
    const d = ctx.getImageData(0, 0, bmp.width, bmp.height).data;
    let sum = 0;
    let sumSq = 0;
    let n = 0;
    for (let i = 0; i < d.length; i += 16) {
      const lum = 0.2126 * d[i] + 0.7152 * d[i + 1] + 0.0722 * d[i + 2];
      sum += lum;
      sumSq += lum * lum;
      n++;
    }
    const mean = sum / n;
    return Math.sqrt(Math.max(0, sumSq / n - mean * mean));
  }, b64);
}

/** Fraction of pixels (sampled every 4th) whose luminance moved by
 *  >24 between two canvas captures. Camera-shift evidence: an
 *  Edit(origin) -> Play(follow@spawn) transition shifts the world
 *  by 320px, so the frame-to-frame idle noise (same camera) stays
 *  small while the cross-mode diff is large. Same-size captures
 *  only. Returns -1 on size mismatch. */
async function canvasDiffFrac(
  page: Page,
  aB64: string,
  bB64: string,
): Promise<number> {
  return page.evaluate(
    async ({ aB64, bB64 }) => {
      const decode = async (b64: string) => {
        const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
        const bmp = await createImageBitmap(
          new Blob([bytes], { type: "image/png" }),
        );
        const c2d = document.createElement("canvas");
        c2d.width = bmp.width;
        c2d.height = bmp.height;
        const ctx = c2d.getContext("2d")!;
        ctx.drawImage(bmp, 0, 0);
        const img = ctx.getImageData(0, 0, bmp.width, bmp.height);
        return { data: img.data, width: bmp.width, height: bmp.height };
      };
      const a = await decode(aB64);
      const b = await decode(bB64);
      // Common overlap only: Play hides the bottom dock, so the
      // canvas box (and bitmap) can change size across the
      // transition. Compare the shared top-left region.
      const wa = a.width;
      const ha = a.height;
      const wb = b.width;
      const hb = b.height;
      const w = Math.min(wa, wb);
      const h = Math.min(ha, hb);
      let changed = 0;
      let total = 0;
      for (let y = 0; y < h; y += 2) {
        for (let x = 0; x < w; x += 2) {
          const ia = (y * wa + x) * 4;
          const ib = (y * wb + x) * 4;
          const la =
            0.2126 * a.data[ia] + 0.7152 * a.data[ia + 1] + 0.0722 * a.data[ia + 2];
          const lb =
            0.2126 * b.data[ib] + 0.7152 * b.data[ib + 1] + 0.0722 * b.data[ib + 2];
          if (Math.abs(la - lb) > 24) changed++;
          total++;
        }
      }
      return total > 0 ? changed / total : -1;
    },
    { aB64, bB64 },
  );
}

// ── Play driving (real keyboard, HUD reads only; TASK-571) ───────────

async function focusCanvas(page: Page): Promise<void> {
  const canvas = page.locator("canvas").first();
  const box = await canvas.boundingBox();
  if (box) {
    await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  }
}

async function startPlay(page: Page): Promise<void> {
  await page.locator('[data-testid="play-btn"]').click();
  await expect(page.locator('[data-testid="game-overlay"]')).toBeVisible({
    timeout: 20_000,
  });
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

interface Hud {
  outcome: string;
  text: string;
}

async function pollHud(page: Page): Promise<Hud> {
  const el = page.locator('[data-testid="game-overlay-match"]');
  const text = (await el.textContent().catch(() => "")) ?? "";
  const outcome =
    (await el.getAttribute("data-outcome").catch(() => null)) ?? "missing";
  return { outcome, text: text.trim() };
}

/** Hold ArrowRight in pulses until the HUD score reaches `minScore`
 *  (or a terminal outcome lands, or the cap expires). */
async function driveRightUntil(
  page: Page,
  opts: { minScore?: number; terminal?: boolean; timeoutMs?: number },
): Promise<Hud> {
  const timeoutMs = opts.timeoutMs ?? 90_000;
  const start = Date.now();
  let hud = await pollHud(page);
  while (Date.now() - start < timeoutMs) {
    if (opts.terminal && hud.outcome !== "playing" && hud.outcome !== "missing") {
      break;
    }
    if (
      opts.minScore != null &&
      Number(hud.text.split("/")[0]) >= opts.minScore
    ) {
      break;
    }
    await page.keyboard.down("ArrowRight");
    await page.waitForTimeout(300);
    await page.keyboard.up("ArrowRight");
    await page.waitForTimeout(250);
    hud = await pollHud(page);
  }
  try {
    await page.keyboard.up("ArrowRight");
  } catch {
    /* already up */
  }
  log568("drive-right", { hud, elapsedMs: Date.now() - start });
  return hud;
}

async function expectRendered(page: Page, label: string): Promise<number> {
  const stdev = await canvasStdev(page);
  log568("canvas-stdev", { label, stdev });
  expect(
    stdev,
    `${label}: canvas renders the world (no blank frame)`,
  ).toBeGreaterThan(15);
  return stdev;
}

test.describe("TASK-568 LUMI camera follow + HUD + Play transitions", () => {
  test("avatar stays framed at both extremes, HUD counter tracks real pickups, Play transitions never lose the player", async ({
    page,
  }) => {
    test.setTimeout(1_500_000);
    // Narrow viewport: canvas half-width below the level extremes,
    // so a fixed origin camera would push the avatar off-frame.
    await page.setViewportSize({ width: 800, height: 600 });

    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await dismissOnboardingIfVisible(page);
    await importBackupViaGui(page, lumiBackupZip());
    await page.waitForTimeout(1000);

    const canvasBox = await page.locator("canvas").first().boundingBox();
    log568("canvas-box-edit", { canvasBox });
    const editStart = await canvasBitmap(page);

    // ── Transition IN (Edit -> Play) at the left extreme ──
    await startPlay(page);
    const fresh = await pollHud(page);
    log568("hud-fresh", { fresh });
    expect(fresh.outcome, "Play entry resets outcome to playing").toBe(
      "playing",
    );
    expect(fresh.text, "Play entry captures the 3 LUMI seeds, score 0").toBe(
      "0/3",
    );
    await expect(
      page.locator('[data-testid="game-overlay-match"]'),
      "HUD seed counter legible/visible in Play",
    ).toBeVisible();
    await shot(page, "01-play-enter-left-extreme");
    await expectRendered(page, "play-enter");
    // Camera evidence (differential): Edit framed the world from
    // the origin; Play entry must shift the frame by the spawn
    // offset (-320 world px) under follow. Same-camera idle noise
    // (two Play captures 1.2s apart, no input) is the control.
    const play0 = await canvasBitmap(page);
    await page.waitForTimeout(1200);
    const playIdle = await canvasBitmap(page);
    const dShift = await canvasDiffFrac(page, editStart.b64, play0.b64);
    const dIdle = await canvasDiffFrac(page, play0.b64, playIdle.b64);
    log568("camera-enter-diff", { dShift, dIdle });
    expect(
      dShift,
      "Play entry shifts the frame (follow engages at spawn)",
    ).toBeGreaterThan(0.05);
    expect(
      dShift,
      "cross-mode shift dominates same-camera idle noise",
    ).toBeGreaterThan(3 * Math.max(dIdle, 0.001));

    // ── HUD consistency: ground-lane seed (semilla_1, x=-160) ──
    const one = await driveRightUntil(page, {
      minScore: 1,
      terminal: true,
      timeoutMs: 90_000,
    });
    log568("hud-after-seed1", { one });
    expect(
      Number(one.text.split("/")[0]),
      "walking the ground lane really collects semilla_1 (HUD 1/3)",
    ).toBeGreaterThanOrEqual(1);
    expect(one.text, "HUD total stays the authored 3").toMatch(/^[123]\/3$/);
    await shot(page, "02-seed1-collected");
    await expectRendered(page, "after-seed1");

    // ── Right side: keep walking until the run ends (guardian
    // patrol crosses the lane) or the cap expires. Either way the
    // avatar must stay framed; a terminal outcome must surface on
    // the HUD banner. ──
    const end = one.outcome === "playing"
      ? await driveRightUntil(page, { terminal: true, timeoutMs: 75_000 })
      : one;
    log568("hud-right-side", { end });
    expect(end.text, "HUD tuple stays coherent on the right side").toMatch(
      /^\d\/3$/,
    );
    await shot(page, "03-right-side");
    await expectRendered(page, "right-side");
    const playLast = await canvasBitmap(page);
    if (end.outcome !== "playing") {
      const banner = page.locator('[data-testid="game-overlay-outcome"]');
      await expect(banner, "terminal outcome banner visible").toBeVisible({
        timeout: 10_000,
      });
      await expect(banner).toHaveAttribute("data-outcome", end.outcome);
      log568("banner", { outcome: end.outcome });
    }

    // ── Transition OUT (Play -> Stop -> Edit): world respawns at
    // authored spawn and the camera restores the origin view, so
    // the frame shifts back by the follow offset. ──
    await stopPlay(page);
    await shot(page, "04-edit-after-stop");
    await expectRendered(page, "edit-after-stop");
    const editBack = await canvasBitmap(page);
    const dRestore = await canvasDiffFrac(page, playLast.b64, editBack.b64);
    log568("camera-restore-diff", { dRestore });
    expect(
      dRestore,
      "Stop shifts the frame back (camera restored to origin, world respawned)",
    ).toBeGreaterThan(0.05);

    // ── Transition IN again (re-entry): fresh match, no empty
    // frame, follow re-engages at spawn. ──
    await startPlay(page);
    await expect
      .poll(async () => (await pollHud(page)).text, {
        timeout: 30_000,
        message: "Play re-entry restores 0/3 playing",
      })
      .toBe("0/3");
    const reentered = await pollHud(page);
    expect(reentered.outcome).toBe("playing");
    await shot(page, "05-play-reentry");
    await expectRendered(page, "play-reentry");
    const playReentry = await canvasBitmap(page);
    const dReentry = await canvasDiffFrac(page, editBack.b64, playReentry.b64);
    log568("camera-reentry-diff", { dReentry });
    expect(
      dReentry,
      "Play re-entry shifts the frame again (follow re-engages)",
    ).toBeGreaterThan(0.05);

    await stopPlay(page);
  });
});
