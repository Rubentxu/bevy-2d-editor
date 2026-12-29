import { test, expect, type Page } from "@playwright/test";
import { deflateSync } from "node:zlib";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

/**
 * task767-sprite-clips (TASK-767) — edit Sprite2D clips in the Inspector
 * without mixing them with the skeleton (bone) tracks.
 *
 * Seeded atlas (bridge import): 192x128 PNG, 64x64 cells — row 0:
 * red | green | blue, row 1: yellow | magenta | cyan (TASK-59/66
 * generator). Entities t767-a / t767-b carry
 * Sprite2D.asset = t767-atlas.png. A regular-grid clip "walk"
 * (3 columns, 4 frames, 400 ms/frame, loop, marker step@200ms) is
 * upserted and bound to A through the bridge, then opened from A's
 * Inspector Animation section (AC1).
 *
 * - AC1: select A -> bound clip shows its frames (one row per atlas
 *   rect) and its markers; assign the clip to B from B's section;
 *   rename walk -> run from A's section (both bindings follow);
 *   select B and return to A with the selection and clip view intact.
 * - AC2: the same operations through editor-scene-cli
 *   (anim-clip-upsert / anim-assign / anim-marker-add /
 *   anim-clip-rename) on a temp project with the same two entities
 *   produce the identical clip definition and bindings; the GUI
 *   references survive save + reload + load.
 * - AC3: one marker firing per crossing per actor (seek fires none;
 *   a real crossing fires exactly once on A and once on B);
 *   stopping A shows ONE frame (the frame-0 poster), never the whole
 *   sheet, while B keeps playing; an out-of-cycle marker is rejected
 *   in the GUI and through the CLI without changing the stored clip.
 * - Separation (title): a bone clip named "walk" generated in the
 *   Rigging Studio (skeleton tracks) is a different store from the
 *   sprite clip "walk": the sprite assign select never offers the
 *   bone clip, and renaming the sprite clip (even onto the bone
 *   clip's name) leaves the rig state revision untouched. The same
 *   separation is proven CLI-side with rig-* / anim-* commands.
 *
 * Config: playwright.task767.config.ts (port 53767).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const REPO = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
  "..",
);
const SCENE_REL = "scenes/main.scene.json";
const ATLAS_NAME = "t767-atlas.png";
const IMG_W = 192;
const IMG_H = 128;
const CELL = 64;
const FRAME_MS = 400;
const CYCLE_MS = FRAME_MS * 4;
const MARKER_MS = 200;
const A_ID = "t767-a";
const B_ID = "t767-b";
const A_POS = { x: -170, y: 80 };
const B_POS = { x: 170, y: 80 };
const EXPECTED_FRAMES = [
  { x: 0, y: 0, w: 64, h: 64 },
  { x: 64, y: 0, w: 64, h: 64 },
  { x: 128, y: 0, w: 64, h: 64 },
  { x: 0, y: 64, w: 64, h: 64 },
];

function log767(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK767[${name}] ` + JSON.stringify(data));
}

const CRC_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    table[n] = c >>> 0;
  }
  return table;
})();

function crc32(buf: Buffer): number {
  let c = 0xffffffff;
  for (const b of buf) c = CRC_TABLE[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(type: string, data: Buffer): Buffer {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const body = Buffer.concat([Buffer.from(type, "ascii"), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(body));
  return Buffer.concat([len, body, crc]);
}

/** 192x128 RGBA PNG: row0 red|green|blue, row1 yellow|magenta|cyan cells. */
function makeAtlasPngBase64(): string {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(IMG_W, 0);
  ihdr.writeUInt32BE(IMG_H, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  const cells: Array<[number, number, number]> = [
    [255, 0, 0],
    [0, 255, 0],
    [0, 0, 255],
    [255, 255, 0],
    [255, 0, 255],
    [0, 255, 255],
  ];
  const raw = Buffer.alloc(IMG_H * (1 + IMG_W * 4));
  for (let y = 0; y < IMG_H; y++) {
    const rowStart = y * (1 + IMG_W * 4);
    raw[rowStart] = 0;
    const cellRow = Math.floor(y / CELL);
    for (let x = 0; x < IMG_W; x++) {
      const i = rowStart + 1 + x * 4;
      const [r, g, b] = cells[cellRow * 3 + Math.floor(x / CELL)];
      raw[i] = r;
      raw[i + 1] = g;
      raw[i + 2] = b;
      raw[i + 3] = 255;
    }
  }
  const png = Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    pngChunk("IHDR", ihdr),
    pngChunk("IDAT", deflateSync(raw)),
    pngChunk("IEND", Buffer.alloc(0)),
  ]);
  return png.toString("base64");
}

// ── Editor boot + bridge reads ───────────────────────────────────────────────

async function bootToEditor(page: Page): Promise<void> {
  for (let i = 0; i < 2; i++) {
    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  }
  await page.waitForFunction(
    () => {
      const t = (window as any).__editorTest__;
      return (
        typeof t?.load_scene_json === "function" &&
        typeof t?.import_asset_file === "function" &&
        typeof t?.upsert_animation_clip === "function" &&
        typeof t?.set_sprite_animation_clip === "function" &&
        typeof t?.rename_animation_clip === "function" &&
        typeof t?.start_animation_clip === "function" &&
        typeof t?.stop_animation_clip === "function" &&
        typeof t?.seek_animation_clip === "function" &&
        typeof t?.get_animation_state === "function" &&
        typeof t?.get_animation_clips === "function" &&
        typeof t?.get_scene_snapshot === "function" &&
        typeof t?.get_rig_studio === "function" &&
        typeof t?.save_scene === "function" &&
        typeof t?.load_scene === "function" &&
        typeof t?.load_project === "function"
      );
    },
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
}

function spriteComponents(asset: string, x: number, y: number) {
  return [
    {
      type_id: "editor.Transform2D",
      values: {
        translation: { x, y },
        rotation: 0,
        scale: { x: 1, y: 1 },
      },
    },
    {
      type_id: "editor.Sprite2D",
      values: {
        asset,
        color: { r: 1, g: 1, b: 1, a: 1 },
        anchor: "Center",
      },
    },
  ];
}

async function sceneSnapshot(page: Page): Promise<any> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_scene_snapshot();
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  });
}

async function spriteBinding(
  page: Page,
  entityId: string,
): Promise<{ clip: any; clip_auto_play: any }> {
  const snap = await sceneSnapshot(page);
  const ent = (snap?.entities ?? []).find((e: any) => e.id === entityId);
  const sprite = (ent?.components ?? []).find(
    (c: any) => c.type_id === "editor.Sprite2D",
  );
  return {
    clip: sprite?.values?.clip ?? null,
    clip_auto_play: sprite?.values?.clip_auto_play ?? null,
  };
}

async function clipDef(page: Page, name: string): Promise<any> {
  const snap = await sceneSnapshot(page);
  return (snap?.animation_clips ?? []).find((c: any) => c.name === name);
}

async function bridgeClips(page: Page): Promise<any[]> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_animation_clips();
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  });
}

async function animState(page: Page, entityId: string): Promise<any> {
  return page.evaluate((id: string) => {
    const raw = (window as any).__editorTest__.get_animation_state(id);
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  }, entityId);
}

/** Both actors' playback states in ONE evaluate round-trip. */
async function bothStates(page: Page): Promise<[any, any]> {
  return page.evaluate(
    ([a, b]: [string, string]) => {
      const read = (id: string) => {
        const raw = (window as any).__editorTest__.get_animation_state(id);
        return typeof raw === "string" ? JSON.parse(raw) : raw;
      };
      return [read(a), read(b)];
    },
    [A_ID, B_ID],
  );
}

async function readRig(page: Page): Promise<{ state: any; revision: any }> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_rig_studio();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    return {
      state: parsed?.state ?? null,
      revision: typeof parsed?.revision === "string" ? parsed.revision : null,
    };
  });
}

async function selectEntity(page: Page, id: string): Promise<void> {
  await page.locator(`[data-testid="hierarchy-entity-${id}"]`).click();
  await expect(
    page.locator(`[data-testid="hierarchy-entity-${id}"]`),
  ).toHaveAttribute("aria-selected", "true", { timeout: 15_000 });
  await expect(
    page.locator('[data-testid="animation-clip-section"]'),
  ).toBeVisible({ timeout: 15_000 });
}

async function fillAndVerify(
  page: Page,
  testId: string,
  value: string,
): Promise<void> {
  const loc = page.locator(`[data-testid="${testId}"]`);
  await loc.fill(value);
  await expect(loc).toHaveValue(value);
}

// ── Canvas colour probes (TASK-59 pattern) ───────────────────────────────────

interface Rgb {
  r: number;
  g: number;
  b: number;
}

async function probeCanvas(
  page: Page,
  points: Record<string, { x: number; y: number }>,
): Promise<Record<string, Rgb | null>> {
  const canvas = page.locator("canvas").first();
  const box = await canvas.boundingBox();
  expect(box, "bevy canvas has a bounding box").toBeTruthy();
  const shot = await canvas.screenshot();
  return page.evaluate(
    async ({ b64, boxWidth, boxHeight, pts }) => {
      const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
      const bitmap = await createImageBitmap(
        new Blob([bytes], { type: "image/png" }),
      );
      const c2d = document.createElement("canvas");
      c2d.width = bitmap.width;
      c2d.height = bitmap.height;
      const ctx = c2d.getContext("2d")!;
      ctx.drawImage(bitmap, 0, 0);
      const data = ctx.getImageData(0, 0, bitmap.width, bitmap.height).data;
      const scaleX = bitmap.width / boxWidth;
      const scaleY = bitmap.height / boxHeight;
      const px = (sx: number, sy: number) => {
        const ix = Math.round(sx * scaleX);
        const iy = Math.round(sy * scaleY);
        if (ix < 0 || iy < 0 || ix >= bitmap.width || iy >= bitmap.height)
          return null;
        const o = (iy * bitmap.width + ix) * 4;
        return { r: data[o], g: data[o + 1], b: data[o + 2] };
      };
      const samples: Record<
        string,
        { r: number; g: number; b: number } | null
      > = {};
      for (const [name, p] of Object.entries(pts)) {
        samples[name] = px(boxWidth / 2 + p.x, boxHeight / 2 - p.y);
      }
      return samples;
    },
    {
      b64: shot.toString("base64"),
      boxWidth: box!.width,
      boxHeight: box!.height,
      pts: points,
    },
  );
}

async function nextFrame(page: Page): Promise<void> {
  await page.evaluate(
    () =>
      new Promise<void>((resolve) => {
        requestAnimationFrame(() => requestAnimationFrame(() => resolve()));
      }),
  );
}

const isRed = (c: Rgb | null) => !!c && c.r > 200 && c.g < 80 && c.b < 80;
const isGreen = (c: Rgb | null) => !!c && c.g > 200 && c.r < 80 && c.b < 80;
const isBlue = (c: Rgb | null) => !!c && c.b > 200 && c.r < 80 && c.g < 80;

/** TASK-169 poster: frame-0 interior red, no strip pixels 64px sideways. */
async function expectClipPoster(
  page: Page,
  phase: string,
  pos: { x: number; y: number },
): Promise<void> {
  const probes = {
    center: { x: pos.x, y: pos.y },
    left: { x: pos.x - 64, y: pos.y },
    right: { x: pos.x + 64, y: pos.y },
  };
  const deadline = Date.now() + 20_000;
  let samples = await probeCanvas(page, probes);
  while (
    !(
      isRed(samples.center) &&
      !isRed(samples.left) &&
      !isBlue(samples.right)
    ) &&
    Date.now() < deadline
  ) {
    await nextFrame(page);
    samples = await probeCanvas(page, probes);
  }
  log767(phase, { poster: samples });
  expect(isRed(samples.center), `${phase}: frame-0 interior is red`).toBe(true);
  expect(isRed(samples.left), `${phase}: no strip left third at x-64`).toBe(
    false,
  );
  expect(isBlue(samples.right), `${phase}: no strip right third at x+64`).toBe(
    false,
  );
}

// ── editor-scene-cli (SDK surface, TASK-782 pattern) ─────────────────────────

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

function cliFail(argv: string[]): { status: number | null; error: any } {
  const r = spawnSync(resolveSceneCli(), argv, {
    encoding: "utf8",
    timeout: 60_000,
  });
  const env = parseEnvelope(r.stderr ?? "") ?? parseEnvelope(r.stdout ?? "");
  expect(r.status, "editor-scene-cli " + argv[0] + " must fail").not.toBe(0);
  expect(env?.ok, "editor-scene-cli " + argv[0] + " envelope ok:false").toBe(
    false,
  );
  return { status: r.status, error: env?.error ?? null };
}

test.describe("TASK-767 Sprite2D clips without skeleton tracks", () => {
  test("AC1-AC3 + CLI parity + save/reload + rig separation, two entities", async ({
    page,
  }) => {
    test.setTimeout(600_000);

    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootToEditor(page);

    // ── Seed: atlas import + two Sprite2D entities, no clips yet. ──
    await page.evaluate(
      async ({ b64, name }: { b64: string; name: string }) => {
        const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
        await (window as any).__editorTest__.import_asset_file(
          name,
          "image/png",
          bytes,
        );
      },
      { b64: makeAtlasPngBase64(), name: ATLAS_NAME },
    );
    await page.evaluate(
      (scene) =>
        (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      {
        version: "0.1",
        scene_id: "t767-scene",
        name: "t767-scene",
        entities: [
          {
            id: A_ID,
            name: "AnimA",
            components: [
              { type_id: "editor.Name", values: { name: "AnimA" } },
              ...spriteComponents(ATLAS_NAME, A_POS.x, A_POS.y),
            ],
          },
          {
            id: B_ID,
            name: "AnimB",
            components: [
              { type_id: "editor.Name", values: { name: "AnimB" } },
              ...spriteComponents(ATLAS_NAME, B_POS.x, B_POS.y),
            ],
          },
        ],
      },
    );
    await expect(
      page.locator(`[data-testid="hierarchy-entity-${A_ID}"]`),
    ).toBeVisible({ timeout: 30_000 });

    // Authored look before any binding: the whole strip on A.
    {
      const probes = {
        left: { x: A_POS.x - 64, y: A_POS.y + 32 },
        mid: { x: A_POS.x, y: A_POS.y + 32 },
        right: { x: A_POS.x + 64, y: A_POS.y + 32 },
      };
      const deadline = Date.now() + 20_000;
      let samples = await probeCanvas(page, probes);
      while (
        !(
          isRed(samples.left) &&
          isGreen(samples.mid) &&
          isBlue(samples.right)
        ) &&
        Date.now() < deadline
      ) {
        await nextFrame(page);
        samples = await probeCanvas(page, probes);
      }
      log767("authored-strip", { samples });
      expect(isRed(samples.left), "authored left third is red").toBe(true);
      expect(isGreen(samples.mid), "authored mid third is green").toBe(true);
      expect(isBlue(samples.right), "authored right third is blue").toBe(true);
    }

    // ── Seed the regular-atlas clip and bind it to A (bridge channel,
    //    the same upsert the Inspector create form uses). ──
    const seedClip = {
      name: "walk",
      atlas: ATLAS_NAME,
      frames: EXPECTED_FRAMES,
      frame_duration_ms: FRAME_MS,
      loop: true,
      markers: [{ name: "step", elapsed_ms: MARKER_MS }],
    };
    const seedResult = await page.evaluate(async (clip: any) => {
      const t = (window as any).__editorTest__;
      const upserted = t.upsert_animation_clip(JSON.stringify(clip));
      const bound = t.set_sprite_animation_clip("t767-a", "walk", true);
      const parse = (r: any) => (typeof r === "string" ? JSON.parse(r) : r);
      return { upserted: parse(upserted), bound: parse(bound) };
    }, seedClip);
    log767("seed-clip", { seedResult });
    expect(seedResult.upserted.ok).toBe(true);
    expect(seedResult.bound.ok).toBe(true);
    await expect
      .poll(async () => (await spriteBinding(page, A_ID)).clip, {
        timeout: 15_000,
      })
      .toBe("walk");
    expect((await spriteBinding(page, B_ID)).clip).toBeNull();

    // ── AC1: open the clip from A's Inspector section. ──
    await selectEntity(page, A_ID);
    await expect(
      page.locator('[data-testid="clip-assign-select"]'),
    ).toHaveValue("walk");
    await expect(
      page.locator('[data-testid="clip-frames-list"]'),
    ).toBeVisible();
    for (let i = 0; i < EXPECTED_FRAMES.length; i++) {
      const f = EXPECTED_FRAMES[i];
      await expect(
        page.locator(`[data-testid="clip-frame-row-${i}"]`),
      ).toContainText(`Frame ${i}: x=${f.x} y=${f.y} w=${f.w} h=${f.h}`);
    }
    await expect(
      page.locator('[data-testid="clip-marker-cycle-hint"]'),
    ).toContainText(`${CYCLE_MS} ms`);
    await expect(
      page.locator('[data-testid="clip-marker-row-step"]'),
    ).toBeVisible();
    await expect(
      page.locator('[data-testid="clip-marker-text-step"]'),
    ).toContainText("step at 200 ms");

    // B has a Sprite2D but no clip: no frames/markers surface, then a
    // GUI assign binds the same definition to B.
    await selectEntity(page, B_ID);
    await expect(
      page.locator('[data-testid="clip-assign-select"]'),
    ).toHaveValue("");
    await expect(page.locator('[data-testid="clip-frames-list"]')).toHaveCount(
      0,
    );
    await expect(
      page.locator('[data-testid="clip-marker-no-clip"]'),
    ).toBeVisible();
    await page
      .locator('[data-testid="clip-assign-select"]')
      .selectOption("walk");
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Bound to "walk"',
      { timeout: 15_000 },
    );
    await expect
      .poll(async () => (await spriteBinding(page, B_ID)).clip, {
        timeout: 15_000,
      })
      .toBe("walk");
    expect((await spriteBinding(page, B_ID)).clip_auto_play).toBe(true);

    // Return to A: selection intact, clip view intact.
    await selectEntity(page, A_ID);
    await expect(
      page.locator('[data-testid="clip-assign-select"]'),
    ).toHaveValue("walk");
    await expect(
      page.locator('[data-testid="clip-frame-row-3"]'),
    ).toContainText("Frame 3: x=0 y=64 w=64 h=64");
    await expect(
      page.locator('[data-testid="clip-marker-row-step"]'),
    ).toBeVisible();

    // ── AC1/AC2 (GUI side): rename walk -> run; both bindings follow. ──
    await fillAndVerify(page, "clip-rename-input", "run");
    await page.locator('[data-testid="clip-rename-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Clip "walk" renamed to "run"',
      { timeout: 15_000 },
    );
    const renameStatus = await page
      .locator('[data-testid="clip-status"]')
      .innerText();
    expect(renameStatus, "rename reports both linked entities").toContain(A_ID);
    expect(renameStatus, "rename reports both linked entities").toContain(B_ID);
    await expect
      .poll(async () => (await spriteBinding(page, A_ID)).clip, {
        timeout: 15_000,
      })
      .toBe("run");
    await expect
      .poll(async () => (await spriteBinding(page, B_ID)).clip, {
        timeout: 15_000,
      })
      .toBe("run");
    await expect(
      page.locator('[data-testid="clip-assign-select"]'),
    ).toHaveValue("run");
    await expect(
      page.locator('[data-testid="clip-frame-row-0"]'),
    ).toContainText("Frame 0: x=0 y=0 w=64 h=64");
    await expect(
      page.locator('[data-testid="clip-marker-row-step"]'),
    ).toBeVisible();
    const guiRunClip = await clipDef(page, "run");
    log767("gui-run-clip", { guiRunClip });
    expect(guiRunClip).toBeTruthy();
    expect(guiRunClip.frames).toEqual(EXPECTED_FRAMES);
    expect(guiRunClip.markers).toEqual([
      { name: "step", elapsed_ms: MARKER_MS },
    ]);

    // ── AC3 (invalid range, GUI): marker at the cycle boundary is a
    //    visible error and the stored clip does not change. ──
    const clipsBeforeInvalid = await bridgeClips(page);
    await fillAndVerify(page, "clip-marker-name-input", "late");
    await fillAndVerify(page, "clip-marker-ms-input", String(CYCLE_MS));
    await page.locator('[data-testid="clip-marker-add-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      "outside the clip cycle",
      { timeout: 15_000 },
    );
    expect(await bridgeClips(page)).toEqual(clipsBeforeInvalid);
    await expect(
      page.locator('[data-testid="clip-marker-row-late"]'),
    ).toHaveCount(0);
    await expect(
      page.locator('[data-testid="clip-marker-row-step"]'),
    ).toBeVisible();

    // ── AC3 (playback): seek fires no marker; one real crossing fires
    //    exactly once per actor; stop shows one frame on A only. ──
    await page.evaluate(() => {
      const t = (window as any).__editorTest__;
      t.seek_animation_clip("t767-a", 500);
      t.seek_animation_clip("t767-b", 500);
    });
    await expect
      .poll(async () => (await animState(page, A_ID))?.frame_index, {
        timeout: 15_000,
        intervals: [50],
      })
      .toBe(1);
    await expect
      .poll(async () => (await animState(page, B_ID))?.frame_index, {
        timeout: 15_000,
        intervals: [50],
      })
      .toBe(1);
    {
      const [sa, sb] = await bothStates(page);
      log767("after-seek", { sa, sb });
      expect(sa.marker_fires, "seek jump fires no marker on A").toBe(0);
      expect(sb.marker_fires, "seek jump fires no marker on B").toBe(0);
      expect(sa.last_marker).toBeNull();
      expect(sb.last_marker).toBeNull();
    }
    await page.evaluate(() => {
      const t = (window as any).__editorTest__;
      t.stop_animation_clip("t767-a");
      t.stop_animation_clip("t767-b");
      t.seek_animation_clip("t767-a", 0);
      t.seek_animation_clip("t767-b", 0);
    });
    await expect
      .poll(async () => (await animState(page, A_ID))?.frame_index, {
        timeout: 15_000,
        intervals: [50],
      })
      .toBe(0);
    // Play A through its GUI button, B through the bridge start.
    await page.locator('[data-testid="clip-play-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Clip "run" playing',
      { timeout: 15_000 },
    );
    await page.evaluate(() => {
      (window as any).__editorTest__.start_animation_clip("t767-b");
    });
    // Tight joint poll: the first round where BOTH actors have fired.
    // Starts are <300 ms apart and the second crossing is one full
    // cycle (1600 ms) later, so both must read exactly 1 here.
    let crossed: [any, any] | null = null;
    {
      const deadline = Date.now() + 20_000;
      while (Date.now() < deadline) {
        const both = await bothStates(page);
        if (
          (both[0]?.marker_fires ?? 0) >= 1 &&
          (both[1]?.marker_fires ?? 0) >= 1
        ) {
          crossed = both;
          break;
        }
        await page.waitForTimeout(30);
      }
    }
    log767("marker-crossed", { crossed });
    expect(crossed, "both actors crossed the step marker").not.toBeNull();
    const [crossA, crossB] = crossed!;
    expect(crossA.marker_fires, "exactly one firing for A").toBe(1);
    expect(crossB.marker_fires, "exactly one firing for B").toBe(1);
    expect(crossA.last_marker).toBe("step");
    expect(crossB.last_marker).toBe("step");
    expect(crossA.clip).toBe("run");
    expect(crossB.clip).toBe("run");

    // GUI Stop on A: one frame (poster), B keeps playing.
    await page.locator('[data-testid="clip-stop-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Clip "run" stopped',
      { timeout: 15_000 },
    );
    await expect
      .poll(async () => (await animState(page, A_ID))?.clip, {
        timeout: 15_000,
      })
      .toBeNull();
    expect((await animState(page, B_ID))?.playing).toBe(true);
    await expectClipPoster(page, "after-stop-A", A_POS);
    await page.evaluate(() => {
      (window as any).__editorTest__.stop_animation_clip("t767-b");
    });
    await expect
      .poll(async () => (await animState(page, B_ID))?.clip, {
        timeout: 15_000,
      })
      .toBeNull();
    await expectClipPoster(page, "after-stop-B", B_POS);
    expect(pageErrors, `page errors so far: ${pageErrors.join(" | ")}`).toEqual(
      [],
    );

    // ── AC2 (CLI side): anim-clip-upsert / anim-assign /
    //    anim-marker-add / anim-clip-rename on a temp project with the
    //    same two entities produce the identical definition. ──
    const cliDir = fs.mkdtempSync(path.join(os.tmpdir(), "t767-cli-"));
    cliOk([
      "create",
      "--project-dir",
      cliDir,
      "--path",
      SCENE_REL,
      "--scene-id",
      "t767-cli",
      "--name",
      "T767Cli",
    ]);
    for (const [id, name] of [
      [A_ID, "AnimA"],
      [B_ID, "AnimB"],
    ] as const) {
      cliOk([
        "entity-create",
        "--project-dir",
        cliDir,
        "--path",
        SCENE_REL,
        "--id",
        id,
        "--name",
        name,
        "--components",
        JSON.stringify([
          { type_id: "editor.Transform2D", values: {} },
          {
            type_id: "editor.Sprite2D",
            values: { asset: ATLAS_NAME },
          },
        ]),
      ]);
    }
    // Skeleton store on the CLI side too: bone clip "walk" first, so
    // the sprite rename below proves the stores do not mix.
    const rigCreated = cliOk([
      "rig-create",
      "--project-dir",
      cliDir,
      "--path",
      SCENE_REL,
      "--slug",
      "biped",
      "--size",
      "180",
      "--expected-revision",
      "",
    ]);
    const rigRev0: string =
      rigCreated.rig_revision ?? rigCreated.rig?.rig_revision;
    expect(rigRev0, "rig-create reports a rig revision").toBeTruthy();
    cliOk([
      "rig-generate-walk-clip",
      "--project-dir",
      cliDir,
      "--path",
      SCENE_REL,
      "--clip-name",
      "walk",
      "--expected-revision",
      rigRev0,
    ]);
    const rigCliBefore = cliOk([
      "rig-get",
      "--project-dir",
      cliDir,
      "--path",
      SCENE_REL,
    ]);
    expect(rigCliBefore.rig.clip_names).toEqual(["walk"]);
    const cliRigRevision: string = rigCliBefore.rig.rig_revision;

    cliOk([
      "anim-clip-upsert",
      "--project-dir",
      cliDir,
      "--path",
      SCENE_REL,
      "--clip",
      JSON.stringify({
        name: "walk",
        atlas: ATLAS_NAME,
        frames: EXPECTED_FRAMES,
        frame_duration_ms: FRAME_MS,
        loop: true,
      }),
    ]);
    for (const id of [A_ID, B_ID]) {
      const assigned = cliOk([
        "anim-assign",
        "--project-dir",
        cliDir,
        "--path",
        SCENE_REL,
        "--entity-id",
        id,
        "--clip-name",
        "walk",
        "--auto-play",
        "true",
      ]);
      expect(assigned.clip).toBe("walk");
      expect(assigned.clip_auto_play).toBe(true);
    }
    cliOk([
      "anim-marker-add",
      "--project-dir",
      cliDir,
      "--path",
      SCENE_REL,
      "--clip-name",
      "walk",
      "--name",
      "step",
      "--elapsed-ms",
      String(MARKER_MS),
    ]);
    // Invalid range through the CLI: typed failure, revision intact.
    const revBeforeBad = cliOk([
      "get",
      "--project-dir",
      cliDir,
      "--path",
      SCENE_REL,
    ]).revision;
    const badMarker = cliFail([
      "anim-marker-add",
      "--project-dir",
      cliDir,
      "--path",
      SCENE_REL,
      "--clip-name",
      "walk",
      "--name",
      "late",
      "--elapsed-ms",
      String(CYCLE_MS),
    ]);
    expect(badMarker.status).toBe(5);
    expect(badMarker.error?.code).toBe("invalid_input");
    expect(
      cliOk(["get", "--project-dir", cliDir, "--path", SCENE_REL]).revision,
      "invalid marker writes nothing (CLI)",
    ).toBe(revBeforeBad);

    const cliRenamed = cliOk([
      "anim-clip-rename",
      "--project-dir",
      cliDir,
      "--path",
      SCENE_REL,
      "--old-name",
      "walk",
      "--new-name",
      "run",
    ]);
    expect([...cliRenamed.linked_entities].sort()).toEqual([A_ID, B_ID]);

    const cliListed = cliOk([
      "anim-clip-list",
      "--project-dir",
      cliDir,
      "--path",
      SCENE_REL,
    ]);
    expect(cliListed.clips).toHaveLength(1);
    // GUI definition == CLI definition, field for field.
    expect(cliListed.clips[0]).toEqual(guiRunClip);
    const cliOpened = cliOk([
      "open",
      "--project-dir",
      cliDir,
      "--path",
      SCENE_REL,
    ]);
    for (const id of [A_ID, B_ID]) {
      const ent = cliOpened.scene.entities.find((e: any) => e.id === id);
      const sprite = ent.components.find(
        (c: any) => c.type_id === "editor.Sprite2D",
      );
      expect(sprite.values.clip, `${id} CLI binding`).toBe("run");
      expect(sprite.values.clip_auto_play).toBe(true);
    }
    // CLI separation: sprite rename run->walk->run never moved the rig.
    cliOk([
      "anim-clip-rename",
      "--project-dir",
      cliDir,
      "--path",
      SCENE_REL,
      "--old-name",
      "run",
      "--new-name",
      "walk",
    ]);
    cliOk([
      "anim-clip-rename",
      "--project-dir",
      cliDir,
      "--path",
      SCENE_REL,
      "--old-name",
      "walk",
      "--new-name",
      "run",
    ]);
    const rigCliAfter = cliOk([
      "rig-get",
      "--project-dir",
      cliDir,
      "--path",
      SCENE_REL,
    ]);
    expect(rigCliAfter.rig.clip_names).toEqual(["walk"]);
    expect(rigCliAfter.rig.rig_revision).toBe(cliRigRevision);
    log767("cli-parity", { cliClip: cliListed.clips[0] });

    // ── AC2 (persistence): GUI references survive save + reload. ──
    await page.evaluate(async () => {
      await (window as any).__editorTest__.save_scene("t767-scene");
    });
    await page.reload();
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.evaluate(() => {
      document.querySelector('[data-testid="welcome-overlay"]')?.remove();
    });
    await page.waitForFunction(
      () =>
        typeof (window as any).__editorTest__?.load_scene === "function" &&
        typeof (window as any).__editorTest__?.load_project === "function",
      undefined,
      { timeout: WASM_LOAD_TIMEOUT },
    );
    await page.evaluate(async () => {
      const w = window as any;
      try {
        await w.__editorTest__.load_project();
      } catch {
        // Fresh-profile fallback: load_scene below still reads OPFS.
      }
      await w.__editorTest__.load_scene("t767-scene");
    });
    await expect
      .poll(
        async () => {
          const a = await spriteBinding(page, A_ID);
          const b = await spriteBinding(page, B_ID);
          const clip = await clipDef(page, "run");
          return (
            a.clip === "run" &&
            b.clip === "run" &&
            a.clip_auto_play === true &&
            b.clip_auto_play === true &&
            !!clip
          );
        },
        { timeout: 30_000 },
      )
      .toBe(true);
    expect(await clipDef(page, "run")).toEqual(guiRunClip);
    await selectEntity(page, A_ID);
    await expect(
      page.locator('[data-testid="clip-assign-select"]'),
    ).toHaveValue("run");
    await expect(
      page.locator('[data-testid="clip-frame-row-1"]'),
    ).toContainText("Frame 1: x=64 y=0 w=64 h=64");
    await expect(
      page.locator('[data-testid="clip-marker-row-step"]'),
    ).toBeVisible();

    // ── Separation (GUI): bone clip "walk" in Rigging Studio is not a
    //    sprite clip; renaming the sprite clip onto that name and back
    //    never moves the rig revision. ──
    const toolsMenu = await openMenu(page, "tools");
    await toolsMenu.locator('[data-testid="menu-item-rig-studio"]').click();
    await expect(page.locator('[data-testid="studio-window"]')).toHaveAttribute(
      "data-studio",
      "rig",
      { timeout: 30_000 },
    );
    await page
      .locator('[data-testid="rig-template-kind"]')
      .selectOption("biped");
    await page.locator('[data-testid="rig-template-size"]').fill("180");
    await page.locator('[data-testid="rig-create-template"]').click();
    await expect(
      page.locator('[data-testid="rig-bone-hand_left"]'),
    ).toBeVisible({
      timeout: 30_000,
    });
    await page.locator('[data-testid="rig-generate-walk"]').click();
    await expect(
      page.locator('[data-testid="rig-studio-status"]'),
    ).toContainText('Walk cycle generated and baked to clip "walk"', {
      timeout: 30_000,
    });
    const rigGui = await readRig(page);
    const boneClipNames: string[] = (rigGui.state?.clips ?? []).map(
      (c: any) => c.name,
    );
    log767("rig-gui", { boneClipNames, revision: rigGui.revision });
    expect(boneClipNames).toEqual(["walk"]);
    expect(
      (rigGui.state?.clips ?? [])[0]?.tracks?.length ?? 0,
      "bone clip carries skeleton tracks (a different store)",
    ).toBeGreaterThan(0);
    const rigRevisionGui = rigGui.revision;
    await page.locator('[data-testid="studio-back"]').click();
    await expect(page.locator('[data-testid="studio-window"]')).toHaveCount(0);
    // Selection intact after the studio trip.
    await expect(
      page.locator(`[data-testid="hierarchy-entity-${A_ID}"]`),
    ).toHaveAttribute("aria-selected", "true", { timeout: 15_000 });

    await selectEntity(page, A_ID);
    const spriteOptions: string[] = await page
      .locator('[data-testid="clip-assign-select"] option')
      .evaluateAll((els) => els.map((el) => (el as HTMLOptionElement).value));
    log767("sprite-options", { spriteOptions });
    expect(
      spriteOptions,
      "sprite assign offers only sprite clips, never the bone clip",
    ).toEqual(["", "run"]);

    // Rename the sprite clip onto the bone clip's name and back: the
    // rig revision must not move either time.
    await fillAndVerify(page, "clip-rename-input", "walk");
    await page.locator('[data-testid="clip-rename-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'renamed to "walk"',
      { timeout: 15_000 },
    );
    await expect
      .poll(async () => (await spriteBinding(page, B_ID)).clip, {
        timeout: 15_000,
      })
      .toBe("walk");
    expect((await readRig(page)).revision).toBe(rigRevisionGui);
    expect(
      ((await readRig(page)).state?.clips ?? []).map((c: any) => c.name),
    ).toEqual(["walk"]);

    await fillAndVerify(page, "clip-rename-input", "run");
    await page.locator('[data-testid="clip-rename-btn"]').click();
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'renamed to "run"',
      { timeout: 15_000 },
    );
    await expect
      .poll(async () => (await spriteBinding(page, A_ID)).clip, {
        timeout: 15_000,
      })
      .toBe("run");
    expect((await readRig(page)).revision).toBe(rigRevisionGui);

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
