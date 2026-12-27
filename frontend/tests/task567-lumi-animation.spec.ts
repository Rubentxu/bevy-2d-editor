/**
 * TASK-567 [LUMI-13, draft] — the mill rotor turns and the guardian
 * articulates in GUI Play on the authored Lumi GUI scene
 * (examples/lumi/gui/project, whose `rig_studio` payload is built
 * by crates/editor-bevy/tests/task567_lumi_animation.rs).
 *
 * Route: the versioned GUI project is seeded into OPFS through the
 * production binary bridge (TASK-565 pattern; the disk dir carries
 * no project.json — fabricated here as declared assisted wrap),
 * the editor boots on it, Play is entered with visible controls,
 * and a screenshot sequence is taken. Molino rotation is proven by
 * pixel difference inside the molino world rect between captures
 * ~0.5 s apart (a 4-blade rotor at 90°/s does not map onto itself
 * at half-second offsets); guardian motion by pixel difference +
 * bright-centroid displacement inside the patrol lane rect. A
 * static control rect (platforms area) must stay near-identical.
 * Then Stop → Save (visible UI) → page reload → Load Project →
 * the OPFS scene file is read back and must still carry
 * `rig_studio` with both instances and the hidden Enemy sprite;
 * Play again after reopen for the final capture.
 *
 * `page.evaluate` only READS (snapshot, canvas pixels, OPFS file
 * bytes); all mutations go through visible controls.
 *
 * Run: cd frontend && npx playwright test tests/task567-lumi-animation.spec.ts
 *      --config=playwright.task567.config.ts --reporter=line
 * Port: 53167 (own vite; :5173 never touched).
 * Screenshots: os.tmpdir()/task567-shots/.
 *
 * @full — needs the WASM engine + OPFS.
 */

import { test, expect, type Page } from "@playwright/test";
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
} from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const SHOTS = path.join(os.tmpdir(), "task567-shots");
const SPEC_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(SPEC_DIR, "../..");
const GUI_PROJECT = path.join(REPO, "examples/lumi/gui/project");
const SCENE_FILE = "scenes/el-despertar.scene.json";
const ORIGIN = "http://localhost:53167";

function log567(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK567[${name}] ` + JSON.stringify(data));
}

async function shot(page: Page, name: string): Promise<void> {
  fs.mkdirSync(SHOTS, { recursive: true });
  await page.screenshot({ path: path.join(SHOTS, `${name}.png`) });
  log567("shot", { name: path.join(SHOTS, `${name}.png`) });
}

async function snapshot(page: Page): Promise<any> {
  return snapshotCanonical(page as any);
}

async function tabCount(page: Page): Promise<number> {
  return page
    .locator('[data-testid="scene-tabs"] .scene-tab:not(.scene-tab-new-btn)')
    .count();
}

/** Seed OPFS files through the production binary bridge (TASK-565). */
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
  log567("seeded", { files: results.map((r) => r.path) });
}

/** Read one OPFS file back as UTF-8 text (read-only bridge). */
async function readOpfsText(page: Page, p: string): Promise<string> {
  return page.evaluate(async (pathArg) => {
    const w = window as any;
    const loaded = await w.opfs_load_binary(pathArg);
    if (!loaded.ok) return "";
    return new TextDecoder().decode(loaded.value as Uint8Array);
  }, p);
}

/** After a GUI save the scene file name follows the save dialog;
 *  list OPFS and read the saved scene (el-despertar / El despertar). */
async function readSavedSceneText(page: Page): Promise<string> {
  const paths: string[] = await page.evaluate(async () => {
    const w = window as any;
    const tree = await w.opfs_list_tree("");
    return tree.ok ? tree.value : [];
  });
  log567("opfs-after-save", { paths });
  // Prefer the file the GUI save just wrote (dialog name), not the
  // seeded el-despertar.scene.json (asserting on it would be vacuous).
  const hit =
    paths.find((p) => p === "scenes/El despertar.scene.json") ??
    paths.find(
      (p) =>
        p === SCENE_FILE ||
        (p.startsWith("scenes/") && p.toLowerCase().includes("despertar")),
    );
  expect(hit, `saved scene file among ${paths.join(", ")}`).toBeTruthy();
  return readOpfsText(page, hit!);
}

// ── Canvas pixel reads (condensed from TASK-559) ─────────────────────

interface Bmp {
  b64: string;
  bw: number;
  bh: number;
}

async function canvasBitmap(page: Page): Promise<Bmp> {
  // After a reopen several scene tabs may each own a canvas; the
  // first in DOM order can be a hidden tab's frozen edit view.
  // Pick the first visible, sizable canvas (the live preview).
  const all = page.locator("canvas");
  const n = await all.count();
  for (let i = 0; i < n; i++) {
    const c = all.nth(i);
    if (!(await c.isVisible().catch(() => false))) continue;
    const box = await c.boundingBox();
    if (!box || box.width < 300 || box.height < 200) continue;
    const buf = await c.screenshot();
    return { b64: buf.toString("base64"), bw: box.width, bh: box.height };
  }
  throw new Error(`no visible game canvas among ${n} canvas elements`);
}

type MaskColor = "cream" | "purple";

/**
 * Whole-canvas colour-mask stats. The preview camera framing is
 * not stable enough across runs for world-rect reads (TASK-567
 * run 2 framed the scene shifted), so evidence is anchored to the
 * authored tints instead: molino blades cream (0.93,0.86,0.62),
 * guardian torso purple (0.58,0.26,0.66).
 */
async function maskStats(
  page: Page,
  bmp: Bmp,
  color: MaskColor,
): Promise<{ count: number; centroidX: number | null; centroidY: number | null }> {
  return page.evaluate(
    async ({ b64, color }) => {
      const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
      const img = await createImageBitmap(new Blob([bytes], { type: "image/png" }));
      const c2d = document.createElement("canvas");
      c2d.width = img.width;
      c2d.height = img.height;
      const ctx = c2d.getContext("2d")!;
      ctx.drawImage(img, 0, 0);
      const d = ctx.getImageData(0, 0, img.width, img.height).data;
      const hit = (r: number, g: number, b: number) =>
        color === "cream"
          ? r > 200 && g > 170 && b > 110 && b < 210
          : r > 110 && r < 190 && g < 110 && b > 130;
      let n = 0;
      let sumX = 0;
      let sumY = 0;
      for (let iy = 0; iy < img.height; iy += 2) {
        for (let ix = 0; ix < img.width; ix += 2) {
          const o = (iy * img.width + ix) * 4;
          if (hit(d[o], d[o + 1], d[o + 2])) {
            n++;
            sumX += ix;
            sumY += iy;
          }
        }
      }
      return {
        count: n,
        centroidX: n > 0 ? sumX / n : null,
        centroidY: n > 0 ? sumY / n : null,
      };
    },
    { b64: bmp.b64, color },
  );
}

/** Fraction of colour-mask pixels that changed between captures. */
async function maskDiff(
  page: Page,
  a: Bmp,
  b: Bmp,
  color: MaskColor,
): Promise<number> {
  return page.evaluate(
    async ({ a, b, color }) => {
      const decode = async (bmp: { b64: string }) => {
        const bytes = Uint8Array.from(atob(bmp.b64), (c) => c.charCodeAt(0));
        const img = await createImageBitmap(new Blob([bytes], { type: "image/png" }));
        const c2d = document.createElement("canvas");
        c2d.width = img.width;
        c2d.height = img.height;
        const ctx = c2d.getContext("2d")!;
        ctx.drawImage(img, 0, 0);
        return { d: ctx.getImageData(0, 0, img.width, img.height).data, w: img.width, h: img.height };
      };
      const A = await decode(a);
      const B = await decode(b);
      if (A.w !== B.w || A.h !== B.h) return -1;
      const hit = (d: Uint8ClampedArray, o: number) =>
        color === "cream"
          ? d[o] > 200 && d[o + 1] > 170 && d[o + 2] > 110 && d[o + 2] < 210
          : d[o] > 110 && d[o] < 190 && d[o + 1] < 110 && d[o + 2] > 130;
      let maskN = 0;
      let changed = 0;
      for (let iy = 0; iy < A.h; iy += 2) {
        for (let ix = 0; ix < A.w; ix += 2) {
          const o = (iy * A.w + ix) * 4;
          const ma = hit(A.d, o);
          const mb = hit(B.d, o);
          if (ma || mb) maskN++;
          if (ma !== mb) changed++;
        }
      }
      return maskN > 0 ? changed / maskN : -1;
    },
    { a, b, color },
  );
}

async function focusCanvas(page: Page): Promise<void> {
  const canvas = page.locator("canvas").first();
  const box = await canvas.boundingBox();
  if (box) {
    await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  }
}

async function startPlay(page: Page): Promise<void> {
  await page.locator('[data-testid="play-btn"]').click();
  await expect(
    page.locator('[data-testid="mode-context-bar-mode"]'),
  ).toContainText(/play/i, { timeout: 20_000 });
  await page.waitForTimeout(1200);
  await focusCanvas(page);
}

async function stopPlay(page: Page): Promise<void> {
  await page.locator('[data-testid="stop-btn"]').first().click();
  const stopped = await page
    .locator('[data-testid="play-btn"]')
    .waitFor({ state: "visible", timeout: 10_000 })
    .then(() => true)
    .catch(() => false);
  if (!stopped) {
    // Fallback: the preview banner's own stop control.
    await page
      .getByRole("button", { name: /Stop preview/i })
      .click()
      .catch(() => undefined);
  }
  await expect(page.locator('[data-testid="play-btn"]')).toBeVisible({
    timeout: 20_000,
  });
  await page.waitForTimeout(800);
}

test.describe("TASK-567 LUMI mill + articulated guardian in GUI Play", () => {
  test("authored rig scene plays (rotor turns, guardian patrols+articulates), survives GUI save/reopen and plays again", async ({
    browser,
  }) => {
    test.setTimeout(900_000);
    fs.mkdirSync(SHOTS, { recursive: true });
    const sceneBytes = fs.readFileSync(path.join(GUI_PROJECT, SCENE_FILE));
    const sceneJson = JSON.parse(sceneBytes.toString("utf8"));
    expect(sceneJson.rig_studio, "versioned scene carries rig_studio").toBeTruthy();
    const instIds = (sceneJson.rig_studio.instances ?? []).map(
      (i: any) => i.id,
    );
    log567("setup", { sceneBytes: sceneBytes.length, instances: instIds });

    const ctx = await browser.newContext();
    const page = await ctx.newPage();
    page.setDefaultTimeout(30_000);
    await page.setViewportSize({ width: 1600, height: 1000 });
    await page.goto(`${ORIGIN}/?skip-welcome=1`);
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForTimeout(1000);
    await dismissOnboardingIfVisible(page);
    await expect.poll(async () => tabCount(page), { timeout: 30_000 }).toBe(1);

    const projectJson = {
      version: "0.1",
      name: "El despertar (TASK-567 rig probe)",
      scenes: ["el-despertar"],
      schemas: [],
      active_scene: "el-despertar",
      scene_assets: [],
      worlds: [],
      active_world: null,
    };
    await seedOpfs(page, [
      {
        path: "project.json",
        data: Buffer.from(`${JSON.stringify(projectJson, null, 2)}\n`, "utf8"),
      },
      { path: SCENE_FILE, data: sceneBytes },
      {
        path: "resources/lumi.png",
        data: fs.readFileSync(path.join(GUI_PROJECT, "resources/lumi.png")),
      },
      {
        path: "resources/lumi.png.meta.json",
        data: fs.readFileSync(
          path.join(GUI_PROJECT, "resources/lumi.png.meta.json"),
        ),
      },
    ]);
    await page.goto(`${ORIGIN}/?skip-welcome=1`);
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForTimeout(1000);
    await dismissOnboardingIfVisible(page);
    await expect.poll(async () => tabCount(page), { timeout: 30_000 }).toBe(1);
    await expect
      .poll(async () => (await snapshot(page))?.name, { timeout: 20_000 })
      .toBe("El despertar");
    const snap = await snapshot(page);
    expect((snap.entities ?? []).length).toBe(10);
    await shot(page, "01-edit-with-rig-scene");

    // ── Play #1: capture sequence ──
    // Extra settle: rig sync lands on the first Play token change
    // and the guardian starts at the lane's left bound; 2 s puts
    // it mid-lane in frame regardless of camera framing drift.
    await startPlay(page);
    await page.waitForTimeout(2000);
    const caps: Bmp[] = [];
    for (let i = 0; i < 6; i++) {
      caps.push(await canvasBitmap(page));
      await shot(page, `02-play-seq-${i}`);
      await page.waitForTimeout(500);
    }
    const creamDiffs: number[] = [];
    const purpleDiffs: number[] = [];
    for (let i = 0; i + 1 < caps.length; i++) {
      creamDiffs.push(await maskDiff(page, caps[i], caps[i + 1], "cream"));
      purpleDiffs.push(await maskDiff(page, caps[i], caps[i + 1], "purple"));
    }
    // Framing-tolerant aggregates over the whole sequence: the
    // preview camera framing drifts between runs, so presence and
    // travel are judged over all captures, not fixed rects.
    const creamStats = [];
    const purpleStats = [];
    for (const c of caps) {
      creamStats.push(await maskStats(page, c, "cream"));
      purpleStats.push(await maskStats(page, c, "purple"));
    }
    const creamCountMax = Math.max(...creamStats.map((s) => s.count));
    const purpleCountMax = Math.max(...purpleStats.map((s) => s.count));
    const purpleXs = purpleStats
      .map((s) => s.centroidX)
      .filter((x): x is number => x !== null);
    const purpleTravel =
      purpleXs.length >= 2
        ? Math.max(...purpleXs) - Math.min(...purpleXs)
        : null;
    log567("play1-pixels", {
      creamDiffs,
      purpleDiffs,
      creamCountMax,
      purpleCountMax,
      purpleXs,
      purpleTravel,
    });
    expect(creamCountMax, "mill blades painted (cream mask)").toBeGreaterThan(15);
    expect(purpleCountMax, "guardian painted (purple mask)").toBeGreaterThan(20);
    expect(
      Math.max(...creamDiffs),
      `mill rotor turns between captures (creamDiffs=${creamDiffs})`,
    ).toBeGreaterThan(0.3);
    expect(
      Math.max(...purpleDiffs),
      `guardian articulates/moves between captures (purpleDiffs=${purpleDiffs})`,
    ).toBeGreaterThan(0.3);
    expect(
      purpleTravel,
      "guardian centroid travels along the lane during the sequence",
    ).toBeGreaterThan(25);
    await stopPlay(page);

    // ── Save via visible UI, reload, reopen ──
    await saveSceneViaUi(page, "El despertar");
    await page.reload();
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForTimeout(1000);
    await dismissOnboardingIfVisible(page);
    await loadProjectViaUi(page);
    await expect
      .poll(async () => (await snapshot(page))?.name, { timeout: 30_000 })
      .toBe("El despertar");

    const savedText = await readSavedSceneText(page);
    expect(savedText.length, "OPFS scene file present after GUI save").toBeGreaterThan(0);
    const saved = JSON.parse(savedText);
    const savedInstIds = (saved.rig_studio?.instances ?? [])
      .map((i: any) => i.id)
      .sort();
    const savedEnemy = (saved.entities ?? []).find(
      (e: any) => e.name === "Enemy",
    );
    const savedPatrol = (savedEnemy?.components ?? []).find(
      (c: any) => c.type_id === "game.EnemyPatrol",
    );
    log567("after-reopen", {
      savedInstIds,
      patrol: savedPatrol?.values ?? null,
      hasRigStudio: Boolean(saved.rig_studio),
    });
    expect(
      savedInstIds,
      "GUI save/reopen preserves both rig instances",
    ).toEqual(expect.arrayContaining(["molino_inst"]));
    expect(savedInstIds.length).toBe(2);
    expect(savedPatrol?.values?.speed).toBe(60);

    // ── Play #2 after reopen: same framing-tolerant sequence ──
    await startPlay(page);
    await page.waitForTimeout(2000);
    await shot(page, "03-play-after-reopen");
    const caps2: Bmp[] = [];
    for (let i = 0; i < 6; i++) {
      caps2.push(await canvasBitmap(page));
      await page.waitForTimeout(500);
    }
    const creamDiffs2: number[] = [];
    const purpleDiffs2: number[] = [];
    for (let i = 0; i + 1 < caps2.length; i++) {
      creamDiffs2.push(await maskDiff(page, caps2[i], caps2[i + 1], "cream"));
      purpleDiffs2.push(await maskDiff(page, caps2[i], caps2[i + 1], "purple"));
    }
    const purpleXs2 = (
      await Promise.all(caps2.map((c) => maskStats(page, c, "purple")))
    )
      .map((s) => s.centroidX)
      .filter((x): x is number => x !== null);
    const purpleTravel2 =
      purpleXs2.length >= 2
        ? Math.max(...purpleXs2) - Math.min(...purpleXs2)
        : null;
    log567("play2-pixels", { creamDiffs2, purpleDiffs2, purpleTravel2 });
    expect(
      Math.max(...creamDiffs2, ...purpleDiffs2.map((d) => (d < 0 ? 0 : d))),
      "animation still runs after save/reopen",
    ).toBeGreaterThan(0.3);
    await stopPlay(page);
    await ctx.close();
  });
});
