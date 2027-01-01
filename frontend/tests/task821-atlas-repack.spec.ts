/**
 * TASK-821 — Studio E2-02: reempaquetar el atlas conservando
 * referencias de clips (GUI web witness over the Rust/WASM
 * engine, same revision as the Rust service tests in
 * `crates/editor-application/tests/atlas_repack_821.rs`).
 *
 * - AC1/AC2 (web leg): pivot X of the hero piece moves +2 px
 *   (16→18) in its draft field and the guarded padding changes
 *   2→5; Preview shows trim/page/pivot impact, traced uses and
 *   the affected `correr` clip BEFORE anything is published;
 *   Confirm publishes plan + sources and remaps the clip frame
 *   rects by piece identity while duration/marker survive.
 * - AC4 (web leg): preview, then another client edits the clip
 *   marker through the bridge; Confirm refuses with a visible
 *   conflict, the atlas fingerprint stays at the seed and the
 *   other client's edit stands.
 * - Undo leg: the panel Undo restores the seed atlas plan
 *   fingerprint. Clip frame rects are NOT restored by the web
 *   command log (no clip command exists yet) — the
 *   single-transaction undo covering references is proven at
 *   service level in Rust (AC3); the native Bevy window leg
 *   (drag/keyboard/focus/scale, visible scene texture) stays
 *   NOT_RUN: the live window is not injectable here.
 *
 * The seed plan is produced by the native CLI packer
 * (`editor-scene-cli atlas-pack`, padding 2, no trim) — the
 * same reference the TASK-764 spec pins (hero (2,2,32,24),
 * tile (38,2,16,24)) — never by TypeScript packer math.
 */
import { expect, test, type Page } from "@playwright/test";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { PNG } from "pngjs";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const REPO = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
  "..",
);

function writeSolidPng(
  file: string,
  w: number,
  h: number,
  rgb: [number, number, number],
): void {
  const png = new PNG({ width: w, height: h });
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const i = (w * y + x) << 2;
      png.data[i] = rgb[0];
      png.data[i + 1] = rgb[1];
      png.data[i + 2] = rgb[2];
      png.data[i + 3] = 255;
    }
  }
  fs.writeFileSync(file, PNG.sync.write(png));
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

/** Native seed plan: hero 32x24 + tile 16x24, padding 2, no trim. */
function seedPlan(): any {
  const cliDir = fs.mkdtempSync(path.join(os.tmpdir(), "t821-cli-"));
  const inputDir = path.join(cliDir, "in");
  const outputDir = path.join(cliDir, "out");
  fs.mkdirSync(inputDir, { recursive: true });
  writeSolidPng(path.join(inputDir, "hero.png"), 32, 24, [220, 60, 60]);
  writeSolidPng(path.join(inputDir, "tile.png"), 16, 24, [60, 120, 220]);
  const r = spawnSync(
    resolveSceneCli(),
    [
      "atlas-pack",
      "--input-dir",
      inputDir,
      "--output-dir",
      outputDir,
      "--padding",
      "2",
      "--algorithm",
      "maxrects",
      "--no-trim",
    ],
    { encoding: "utf8", timeout: 60_000 },
  );
  expect(
    r.status,
    `atlas-pack exit 0 (stderr: ${(r.stderr ?? "").slice(0, 300)})`,
  ).toBe(0);
  return JSON.parse(fs.readFileSync(path.join(outputDir, "plan.json"), "utf8"));
}

function rectOf(frame: any): [number, number, number, number] {
  return [
    frame.atlas_rect.x,
    frame.atlas_rect.y,
    frame.atlas_rect.w,
    frame.atlas_rect.h,
  ];
}

function seedScene(plan: any): any {
  const sources = plan.frames
    .filter((f: any) => f.canonical_id === f.id)
    .map((f: any) => ({
      id: f.id,
      source_size: f.source_size,
      trim_offset: f.trim_offset,
      trim_size: f.trim_size,
      pivot: f.pivot,
      // Verbatim from the CLI plan frame: without it the seeded
      // state fingerprints as stale and Undo's inverse (which
      // re-validates the restored state) refuses to apply.
      content_hash: f.content_hash ?? "",
    }));
  const heroRect = plan.frames.find((f: any) => f.id === "hero");
  const tileRect = plan.frames.find((f: any) => f.id === "tile");
  return {
    version: "0.1",
    scene_id: "task821-atlas-scene",
    name: "Task821 Atlas Scene",
    entities: [
      {
        id: "atlas-target",
        name: "Hero",
        components: [
          { type_id: "editor.Name", values: { name: "Hero" } },
          {
            type_id: "editor.Transform2D",
            values: {
              translation: { x: 0, y: 0 },
              rotation: 0,
              scale: { x: 1, y: 1 },
            },
          },
          {
            type_id: "editor.Sprite2D",
            values: { asset: "hero-sheet.png" },
          },
        ],
      },
    ],
    atlas_studio: {
      sources,
      options: plan.options,
      plan,
    },
    animation_clips: [
      {
        name: "correr",
        atlas: "hero-sheet.png",
        frames: [heroRect.atlas_rect, tileRect.atlas_rect],
        frame_duration_ms: 50,
        loop: true,
        markers: [{ name: "paso", elapsed_ms: 0 }],
      },
    ],
  };
}

async function bootEditor(page: Page, scene: any): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.evaluate(() => {
    document.querySelector('[data-testid="welcome-overlay"]')?.remove();
  });
  await page.waitForFunction(
    () => typeof (window as any).__editorTest__?.load_scene_json === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.evaluate((s) => {
    (window as any).__editorTest__.load_scene_json(JSON.stringify(s));
  }, scene);
  await expect(
    page.locator('[data-testid="hierarchy-entity-atlas-target"]'),
  ).toBeVisible({ timeout: 30_000 });
}

async function openAtlasWindow(page: Page): Promise<void> {
  const toolsMenu = await openMenu(page, "tools");
  await toolsMenu.locator('[data-testid="menu-item-atlas-studio"]').click();
  await expect(page.locator('[data-testid="studio-window"]')).toBeVisible({
    timeout: 30_000,
  });
  await expect(
    page.locator('[data-testid="atlas-studio-panel"]'),
  ).toBeVisible();
}

async function readAtlas(page: Page): Promise<any> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_atlas_studio();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    return parsed?.state ?? null;
  });
}

async function readClips(page: Page): Promise<any[]> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_animation_clips();
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  });
}

test("AC1/AC2: preview impact, confirm remaps clip frames, undo restores the seed plan", async ({
  page,
}) => {
  test.setTimeout(300_000);
  const plan = seedPlan();
  const seedFingerprint = plan.fingerprint as string;
  const seedHeroRect = rectOf(plan.frames.find((f: any) => f.id === "hero"));
  await bootEditor(page, seedScene(plan));
  await openAtlasWindow(page);

  await expect(page.locator('[data-testid="atlas-source-hero"]')).toBeVisible({
    timeout: 30_000,
  });
  await expect(page.locator('[data-testid="atlas-source-tile"]')).toBeVisible();

  // AC2 web leg: pivot X +2 px (16 -> 18) by keyboard, padding 2 -> 5.
  const pivotX = page.locator('[data-testid="atlas-pivot-x-hero"]');
  await expect(pivotX).toHaveValue("16");
  await pivotX.fill("18");
  await pivotX.press("Tab");
  await page.locator('[data-testid="atlas-guard-padding"]').selectOption("5");

  // AC1: impact before confirming — nothing published yet.
  await page.locator('[data-testid="atlas-repack-preview"]').click();
  const impact = page.locator('[data-testid="atlas-repack-impact"]');
  await expect(impact).toBeVisible({ timeout: 30_000 });
  const heroLine = page.locator('[data-testid="atlas-repack-piece-hero"]');
  await expect(heroLine).toContainText("16,12");
  await expect(heroLine).toContainText("18,12");
  await expect(heroLine).toContainText("pivote");
  await expect(impact).toContainText("uses");
  await expect(
    page.locator('[data-testid="atlas-repack-clip-correr"]'),
  ).toBeVisible();
  await expect(
    page.locator('[data-testid="atlas-repack-confirm"]'),
  ).toBeEnabled();
  // Preview purity at GUI level: stored plan is still the seed.
  expect((await readAtlas(page))?.plan?.fingerprint).toBe(seedFingerprint);

  // Confirm: plan + sources publish, clip frames follow identity.
  await page.locator('[data-testid="atlas-repack-confirm"]').click();
  await expect(page.locator('[data-testid="atlas-status"]')).toContainText(
    "Guarded repack published",
    { timeout: 30_000 },
  );
  await expect
    .poll(async () => (await readAtlas(page))?.plan?.fingerprint, {
      timeout: 30_000,
    })
    .not.toBe(seedFingerprint);
  const state = await readAtlas(page);
  const heroSource = state.sources.find((s: any) => s.id === "hero");
  expect(heroSource.pivot.x).toBeCloseTo(18 / 32, 6);
  const heroFrame = state.plan.frames.find((f: any) => f.id === "hero");
  const tileFrame = state.plan.frames.find((f: any) => f.id === "tile");
  const clips = await readClips(page);
  const correr = clips.find((c: any) => c.name === "correr");
  expect(correr, "correr clip survives").toBeTruthy();
  expect([
    correr.frames[0].x,
    correr.frames[0].y,
    correr.frames[0].w,
    correr.frames[0].h,
  ]).toEqual(rectOf(heroFrame));
  expect([
    correr.frames[1].x,
    correr.frames[1].y,
    correr.frames[1].w,
    correr.frames[1].h,
  ]).toEqual(rectOf(tileFrame));
  expect(rectOf(heroFrame)).not.toEqual(seedHeroRect);
  expect(correr.frame_duration_ms).toBe(50);
  expect(correr.markers).toEqual([{ name: "paso", elapsed_ms: 0 }]);

  // Panel Undo restores the seed atlas plan (atlas side of AC3;
  // clip-reference undo is proven in the Rust service tests).
  await page.locator('[data-testid="atlas-undo"]').click();
  await expect
    .poll(async () => (await readAtlas(page))?.plan?.fingerprint, {
      timeout: 30_000,
    })
    .toBe(seedFingerprint);
});

test("AC4: clip edited between preview and confirm refuses and keeps both sides", async ({
  page,
}) => {
  test.setTimeout(300_000);
  const plan = seedPlan();
  const seedFingerprint = plan.fingerprint as string;
  await bootEditor(page, seedScene(plan));
  await openAtlasWindow(page);
  await expect(page.locator('[data-testid="atlas-source-hero"]')).toBeVisible({
    timeout: 30_000,
  });

  await page.locator('[data-testid="atlas-repack-preview"]').click();
  await expect(page.locator('[data-testid="atlas-repack-impact"]')).toBeVisible(
    { timeout: 30_000 },
  );
  await expect(
    page.locator('[data-testid="atlas-repack-confirm"]'),
  ).toBeEnabled();

  // Another client edits the clip through the bridge.
  await page.evaluate(() => {
    const clips = JSON.parse(
      (window as any).__editorTest__.get_animation_clips(),
    );
    const correr = clips.find((c: any) => c.name === "correr");
    correr.markers[0].elapsed_ms = 25;
    (window as any).__editorTest__.upsert_animation_clip(
      JSON.stringify(correr),
    );
  });

  await page.locator('[data-testid="atlas-repack-confirm"]').click();
  await expect(
    page.locator('[data-testid="atlas-repack-error"]'),
  ).toContainText("clips changed since preview", { timeout: 30_000 });
  // Nothing applied: seed plan stands, other client's edit stands.
  expect((await readAtlas(page))?.plan?.fingerprint).toBe(seedFingerprint);
  const clips = await readClips(page);
  expect(
    clips.find((c: any) => c.name === "correr")?.markers?.[0]?.elapsed_ms,
  ).toBe(25);
});
