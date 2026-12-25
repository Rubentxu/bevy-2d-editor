import { test, expect, type Page } from "@playwright/test";
import { deflateSync } from "node:zlib";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task59-animation-clips (TASK-59, B20-04) — clips over a regular atlas.
 *
 * Seeded atlas (bridge import): 192×128 PNG, 64×64 cells:
 *   row 0: red | green | blue     row 1: yellow | (unused) | (unused)
 * Entities t59-a / t59-b carry Sprite2D.asset = t59-atlas.png (authored look
 * = the whole strip). The "walk" clip (3 columns × 2 rows, 4 frames,
 * 600 ms/frame, loop) is created through the Inspector Animation section on
 * entity A and assigned to B from the same section's select.
 *
 * Probes: canvas element screenshots decoded in-page (like TASK-57) for the
 * visible frame color at each entity, plus `get_animation_state` for the
 * playback clock. Covers: UI creation (AC1), advance/loop/stop (AC2), two
 * entities sharing one definition independently (AC3), non-loop hold,
 * Play-mode auto-play + exit, and save → reload → load preserving clips
 * and bindings (AC4). Every binding created here is `clip_auto_play=true`
 * (Inspector default; "once" bound explicitly), so per TASK-169 an
 * explicit Stop or a Play exit shows the clip's frame-0 poster — never
 * the authored strip (asserted only before any binding exists).
 *
 * Config: playwright.task59.config.ts (port 5241).
 */

const WASM_LOAD_TIMEOUT = 120_000;
const ATLAS_NAME = "t59-atlas.png";
const IMG_W = 192;
const IMG_H = 128;
const CELL = 64;
const FRAME_MS = 4000;

const A_POS = { x: -170, y: 80 };
const B_POS = { x: 170, y: 80 };

function log59(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK59[${name}] ` + JSON.stringify(data));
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

/** 192×128 RGBA PNG: row0 red|green|blue, row1 yellow|magenta|cyan cells. */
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

async function bootToEditor(page: Page): Promise<void> {
  for (let i = 0; i < 2; i++) {
    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  }
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.load_scene_json === "function" &&
      typeof (window as any).__editorTest__.import_asset_file === "function" &&
      typeof (window as any).__editorTest__.upsert_animation_clip === "function" &&
      typeof (window as any).__editorTest__.set_sprite_animation_clip === "function" &&
      typeof (window as any).__editorTest__.start_animation_clip === "function" &&
      typeof (window as any).__editorTest__.stop_animation_clip === "function" &&
      typeof (window as any).__editorTest__.seek_animation_clip === "function" &&
      typeof (window as any).__editorTest__.get_animation_state === "function" &&
      typeof (window as any).__editorTest__.get_animation_clips === "function" &&
      typeof (window as any).__editorTest__.enter_play_mode === "function" &&
      typeof (window as any).__editorTest__.save_scene === "function" &&
      typeof (window as any).__editorTest__.load_scene === "function",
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

interface Rgb {
  r: number;
  g: number;
  b: number;
}

/** Sample world points (origin = canvas center, +y up, 1 unit ≈ 1 CSS px). */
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

/**
 * Pace a poll loop on presented frames instead of a fixed sleep: the
 * next iteration only runs after the renderer has actually presented
 * (double rAF), so the loop observes fresh canvas/state each pass.
 */
async function nextFrame(page: Page): Promise<void> {
  await page.evaluate(
    () =>
      new Promise<void>((resolve) => {
        requestAnimationFrame(() => requestAnimationFrame(() => resolve()));
      }),
  );
}

/** Fill a form field and verify the controlled value really landed. */
async function fillAndVerify(
  page: Page,
  testId: string,
  value: string,
): Promise<void> {
  const loc = page.locator(`[data-testid="${testId}"]`);
  await loc.fill(value);
  await expect(loc).toHaveValue(value);
}

async function sceneSnapshot(page: Page): Promise<any> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_scene_snapshot();
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  });
}

async function spriteClip(page: Page, entityId: string): Promise<any> {
  const snap = await sceneSnapshot(page);
  const ent = (snap?.entities ?? []).find((e: any) => e.id === entityId);
  return (ent?.components ?? []).find(
    (c: any) => c.type_id === "editor.Sprite2D",
  )?.values?.clip;
}

const isRed = (c: Rgb | null) => !!c && c.r > 200 && c.g < 80 && c.b < 80;
const isGreen = (c: Rgb | null) => !!c && c.g > 200 && c.r < 80 && c.b < 80;
const isBlue = (c: Rgb | null) => !!c && c.b > 200 && c.r < 80 && c.g < 80;
const isYellow = (c: Rgb | null) => !!c && c.r > 200 && c.g > 200 && c.b < 80;

async function expectColor(
  page: Page,
  label: string,
  point: { x: number; y: number },
  pred: (c: Rgb | null) => boolean,
): Promise<void> {
  let last: Record<string, Rgb | null> = {};
  const deadline = Date.now() + 12_000;
  while (Date.now() < deadline) {
    last = await probeCanvas(page, { [label]: point });
    if (pred(last[label])) return;
    await nextFrame(page);
  }
  log59("expectColor-timeout", { label, sample: last[label] });
  expect(
    pred(last[label]),
    `${label} color: ${JSON.stringify(last[label])}`,
  ).toBe(true);
}

async function animState(page: Page, entityId: string): Promise<any> {
  return page.evaluate((id: string) => {
    const raw = (window as any).__editorTest__.get_animation_state(id);
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  }, entityId);
}

async function seekAnim(
  page: Page,
  entityId: string,
  elapsedMs: number,
): Promise<void> {
  await page.evaluate(
    ({ id, ms }: { id: string; ms: number }) =>
      (window as any).__editorTest__.seek_animation_clip(id, ms),
    { id: entityId, ms: elapsedMs },
  );
}

async function waitFrame(
  page: Page,
  entityId: string,
  frame: number,
): Promise<any> {
  const deadline = Date.now() + 20_000;
  let state: any = null;
  while (Date.now() < deadline) {
    state = await animState(page, entityId);
    if (state?.frame_index === frame) return state;
    await nextFrame(page);
  }
  expect(
    state?.frame_index,
    `${entityId} reached frame ${frame}: ${JSON.stringify(state)}`,
  ).toBe(frame);
  return state;
}

const centerA = { x: A_POS.x, y: A_POS.y };
const centerB = { x: B_POS.x, y: B_POS.y };
// Authored (full strip) probes run along the strip's top row (y + 32).
const authoredA = {
  left: { x: A_POS.x - 64, y: A_POS.y + 32 },
  mid: { x: A_POS.x, y: A_POS.y + 32 },
  right: { x: A_POS.x + 64, y: A_POS.y + 32 },
};

async function expectAuthoredStrip(page: Page, phase: string): Promise<void> {
  // Poll until a presented frame actually shows the authored strip:
  // scene load / stop / play-exit settle asynchronously in the engine.
  const deadline = Date.now() + 20_000;
  let samples = await probeCanvas(page, authoredA);
  while (
    !(isRed(samples.left) && isGreen(samples.mid) && isBlue(samples.right)) &&
    Date.now() < deadline
  ) {
    await nextFrame(page);
    samples = await probeCanvas(page, authoredA);
  }
  log59(phase, { authoredA: samples });
  expect(isRed(samples.left), `${phase}: authored left third is red`).toBe(
    true,
  );
  expect(isGreen(samples.mid), `${phase}: authored mid third is green`).toBe(
    true,
  );
  expect(isBlue(samples.right), `${phase}: authored right third is blue`).toBe(
    true,
  );
}

/**
 * TASK-169: a bound `clip_auto_play=true` entity with no live playback
 * (after explicit Stop or Play exit) shows its clip's frame 0 as a static
 * poster — never the authored strip. Frame 0 here is the red cell, so
 * the poster reads: centre red, and the strip's left/right thirds (64px
 * out, outside the 64px poster) no longer red/blue. Mirrors the task150
 * poster pattern (frame-0 interior + absence of sheet pixels).
 */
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
  log59(phase, { poster: samples });
  expect(isRed(samples.center), `${phase}: frame-0 interior is red`).toBe(true);
  expect(isRed(samples.left), `${phase}: no strip left third at x-64`).toBe(
    false,
  );
  expect(isBlue(samples.right), `${phase}: no strip right third at x+64`).toBe(
    false,
  );
}

test.describe("TASK-59 animation clips over a regular atlas", () => {
  test("create via Inspector, playback/loop/stop, independence, non-loop hold, play-mode poster-on-exit, save+reload", async ({
    page,
  }) => {
    test.setTimeout(600_000);

    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootToEditor(page);

    // 1) Import the seeded atlas and load the fixture scene (no clips yet).
    await page.evaluate(
      async ({ b64, name }: { b64: string; name: string }) => {
        const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
        await (window as any).__editorTest__.import_asset_file(name, "image/png", bytes);
      },
      { b64: makeAtlasPngBase64(), name: ATLAS_NAME },
    );

    await page.evaluate(
      (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      {
        version: "0.1",
        scene_id: "t59-scene",
        name: "t59-scene",
        entities: [
          {
            id: "t59-a",
            name: "AnimA",
            components: [
              { type_id: "editor.Name", values: { name: "AnimA" } },
              ...spriteComponents(ATLAS_NAME, A_POS.x, A_POS.y),
            ],
          },
          {
            id: "t59-b",
            name: "AnimB",
            components: [
              { type_id: "editor.Name", values: { name: "AnimB" } },
              ...spriteComponents(ATLAS_NAME, B_POS.x, B_POS.y),
            ],
          },
        ],
      },
    );
    await expectAuthoredStrip(page, "authored-before-create");

    // 2) AC1: create the "walk" clip through the Inspector Animation section
    //    on entity A (regular grid: 64px tiles, 3 columns, 4 frames).
    await page.locator('[data-testid="hierarchy-entity-t59-a"]').click();
    await page.waitForSelector('[data-testid="animation-clip-section"]', {
      timeout: 30_000,
    });
    // Bounded fill+submit+status retry (TASK-94 pattern): a re-render
    // after a status change can reset a controlled input between fill
    // and click on slow runners, submitting wrong values. Each attempt
    // verifies every field value before submitting and only succeeds
    // when the created status is actually observed.
    const clipStatus = page.locator('[data-testid="clip-status"]');
    let clipCreated = false;
    for (let attempt = 0; attempt < 3 && !clipCreated; attempt++) {
      await fillAndVerify(page, "clip-name-input", "walk");
      await fillAndVerify(page, "clip-tile-w-input", "64");
      await fillAndVerify(page, "clip-tile-h-input", "64");
      await fillAndVerify(page, "clip-columns-input", "3");
      await fillAndVerify(page, "clip-spacing-input", "0");
      await fillAndVerify(page, "clip-frame-count-input", "4");
      await fillAndVerify(page, "clip-duration-input", String(FRAME_MS));
      await page.locator('[data-testid="clip-loop-input"]').check();
      await expect(
        page.locator('[data-testid="clip-loop-input"]'),
      ).toBeChecked();
      await page.locator('[data-testid="clip-create-btn"]').click();
      try {
        await expect(clipStatus).toContainText(
          'Clip "walk" created and bound',
          { timeout: 15_000 },
        );
        clipCreated = true;
      } catch {
        log59("clip-create-retry", { attempt });
      }
    }
    expect(clipCreated, "clip created within bounded fill+submit retries").toBe(
      true,
    );
    await expect(clipStatus).toContainText('Clip "walk" created and bound');

    // Binding + definition landed in the document.
    await expect
      .poll(async () => {
        const snap = await page.evaluate(() => {
          const raw = (window as any).__editorTest__.get_scene_snapshot();
          return typeof raw === "string" ? JSON.parse(raw) : raw;
        });
        const a = (snap?.entities ?? []).find((e: any) => e.id === "t59-a");
        const sprite = (a?.components ?? []).find(
          (c: any) => c.type_id === "editor.Sprite2D",
        );
        return { clip: sprite?.values?.clip, clips: snap?.animation_clips };
      })
      .toMatchObject({ clip: "walk" });
    const clipsAfterCreate = await page.evaluate(async () => {
      const raw = await (window as any).__editorTest__.get_animation_clips();
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    });
    log59("clips-after-create", { clips: clipsAfterCreate });
    expect(clipsAfterCreate).toHaveLength(1);
    expect(clipsAfterCreate[0].name).toBe("walk");
    expect(clipsAfterCreate[0].atlas).toBe(ATLAS_NAME);
    expect(clipsAfterCreate[0].frame_duration_ms).toBe(FRAME_MS);
    expect(clipsAfterCreate[0].loop).toBe(true);
    expect(clipsAfterCreate[0].frames).toEqual([
      { x: 0, y: 0, w: 64, h: 64 },
      { x: 64, y: 0, w: 64, h: 64 },
      { x: 128, y: 0, w: 64, h: 64 },
      { x: 0, y: 64, w: 64, h: 64 },
    ]);

    // Assign the same clip to entity B from its Inspector section.
    await page.locator('[data-testid="hierarchy-entity-t59-b"]').click();
    await page.waitForSelector('[data-testid="animation-clip-section"]', {
      timeout: 30_000,
    });
    await expect(
      page.locator('[data-testid="clip-assign-select"] option[value="walk"]'),
    ).toHaveCount(1, { timeout: 15_000 });
    await page
      .locator('[data-testid="clip-assign-select"]')
      .selectOption("walk");
    await expect(page.locator('[data-testid="clip-status"]')).toContainText(
      'Bound to "walk"',
      { timeout: 15_000 },
    );
    // The binding must land in the document, not just the status line.
    await expect
      .poll(async () => spriteClip(page, "t59-b"), { timeout: 15_000 })
      .toBe("walk");

    // 3) AC2: seek through frames 0..3 (frame 3 proves the second row).
    await page.evaluate(() => (window as any).__editorTest__.seek_animation_clip("t59-a", 0));
    await waitFrame(page, "t59-a", 0);
    await expectColor(page, "A@f0", centerA, isRed);

    await seekAnim(page, "t59-a", FRAME_MS);
    await waitFrame(page, "t59-a", 1);
    await expectColor(page, "A@f1", centerA, isGreen);

    await seekAnim(page, "t59-a", FRAME_MS * 2);
    await waitFrame(page, "t59-a", 2);
    await expectColor(page, "A@f2", centerA, isBlue);

    await seekAnim(page, "t59-a", FRAME_MS * 3);
    await waitFrame(page, "t59-a", 3);
    await expectColor(page, "A@f3-row1", centerA, isYellow);

    // Loop: seek near the end of the cycle, then let real time wrap it.
    await seekAnim(page, "t59-a", FRAME_MS * 4 - 150);
    await waitFrame(page, "t59-a", 0);
    await expectColor(page, "A@loop-wrap", centerA, isRed);

    // Real-time advance from a fresh start.
    await page.evaluate(() => (window as any).__editorTest__.start_animation_clip("t59-a"));
    await waitFrame(page, "t59-a", 2);
    await expectColor(page, "A@realtime-f2", centerA, isBlue);

    // 4) AC3: same definition, independent clocks.
    await seekAnim(page, "t59-a", 0);
    await seekAnim(page, "t59-b", FRAME_MS);
    await waitFrame(page, "t59-a", 0);
    await waitFrame(page, "t59-b", 1);
    log59("independence-states", {
      a: await animState(page, "t59-a"),
      b: await animState(page, "t59-b"),
    });
    // Same-instant assertion: poll until one screenshot shows A on frame 0
    // (red) while B is on frame 1 (green). Polling absorbs headless frame
    // pacing; the two clocks are offset by exactly one frame duration.
    let both: Record<string, Rgb | null> = {};
    const bothDeadline = Date.now() + 30_000;
    while (Date.now() < bothDeadline) {
      both = await probeCanvas(page, { a: centerA, b: centerB });
      if (isRed(both.a) && isGreen(both.b)) break;
      await nextFrame(page);
    }
    log59("independence", { both });
    expect(isRed(both.a), "A shows frame 0 (red)").toBe(true);
    expect(isGreen(both.b), "B shows frame 1 (green) at the same instant").toBe(
      true,
    );

    // Stopping A (clip_auto_play=true) drops playback and shows the
    // frame-0 poster (TASK-169), never the authored strip; B keeps
    // playing its frame.
    await page.evaluate(() => (window as any).__editorTest__.stop_animation_clip("t59-a"));
    await expect
      .poll(async () => (await animState(page, "t59-a"))?.clip, {
        timeout: 15_000,
      })
      .toBeNull();
    await expectClipPoster(page, "after-stop-A", A_POS);
    // B is mid-cycle on the looping "walk" clip (4 frames x FRAME_MS), so a
    // fixed-deadline color check can miss the green frame entirely when it
    // starts just after green ended (next green is a full cycle later). Poll
    // past one full cycle instead — seeing green within the deadline proves
    // B kept playing after A stopped, regardless of phase.
    let bSample: Rgb | null = null;
    let bSeenGreen = false;
    const bDeadline = Date.now() + FRAME_MS * 5;
    while (Date.now() < bDeadline) {
      bSample = (await probeCanvas(page, { b: centerB })).b;
      if (isGreen(bSample)) {
        bSeenGreen = true;
        break;
      }
      await nextFrame(page);
    }
    log59("still-playing-B", { seenGreen: bSeenGreen, sample: bSample });
    expect(bSeenGreen, "B still playing (green seen) after A stopped").toBe(
      true,
    );
    const stateA = await animState(page, "t59-a");
    expect(stateA.clip, "A has no live playback after stop").toBeNull();

    // 5) Non-looping clip holds its last frame instead of wrapping.
    const onceResult = await page.evaluate(async () => {
      const clip = {
        name: "once",
        atlas: "t59-atlas.png",
        frames: [
          { x: 0, y: 0, w: 64, h: 64 },
          { x: 64, y: 0, w: 64, h: 64 },
          { x: 128, y: 0, w: 64, h: 64 },
        ],
        frame_duration_ms: 600,
        loop: false,
      };
      const upserted = await (window as any).__editorTest__.upsert_animation_clip(
        JSON.stringify(clip),
      );
      const bound = await (window as any).__editorTest__.set_sprite_animation_clip(
        "t59-b",
        "once",
        true,
      );
      return {
        upserted:
          typeof upserted === "string" ? JSON.parse(upserted) : upserted,
        bound: typeof bound === "string" ? JSON.parse(bound) : bound,
      };
    });
    log59("once-bind", { onceResult });
    expect(onceResult.upserted.ok).toBe(true);
    expect(onceResult.bound.ok).toBe(true);
    // Wait until the document binding really is "once" before seeking
    // it past its end. (Playback state alone cannot signal this: no
    // playback exists for B until the seek below creates it.)
    await expect
      .poll(async () => spriteClip(page, "t59-b"), { timeout: 15_000 })
      .toBe("once");

    await page.evaluate(() =>
      (window as any).__editorTest__.seek_animation_clip("t59-b", 5000),
    );
    await expect
      .poll(async () => (await animState(page, "t59-b"))?.finished, {
        timeout: 15_000,
      })
      .toBe(true);
    const onceState = await animState(page, "t59-b");
    log59("once-state", { onceState });
    expect(onceState.finished).toBe(true);
    expect(onceState.frame_index).toBe(2);
    await expectColor(page, "B@once-last", centerB, isBlue);
    // Justified fixed wait: proving a non-looping clip HOLDS its last
    // frame requires letting more than one frame duration (600 ms)
    // elapse — an immediate re-check would pass even if it wrapped a
    // moment later, and no event signals "still holding".
    await page.waitForTimeout(900);
    await expectColor(page, "B@once-held", centerB, isBlue);

    // 6) AC2 in Play mode: auto-play on enter, frame-0 poster on exit (TASK-169).
    await page.evaluate(() => (window as any).__editorTest__.stop_animation_clip("t59-b"));
    await page.evaluate(() => (window as any).__editorTest__.stop_animation_clip("t59-a"));
    await expect
      .poll(async () => (await animState(page, "t59-a"))?.clip, {
        timeout: 15_000,
      })
      .toBeNull();
    await expect
      .poll(async () => (await animState(page, "t59-b"))?.clip, {
        timeout: 15_000,
      })
      .toBeNull();
    await page.evaluate(() => (window as any).__editorTest__.enter_play_mode());
    await waitFrame(page, "t59-a", 2);
    log59("play-autoplay", { state: await animState(page, "t59-a") });
    await page.evaluate(() => (window as any).__editorTest__.exit_play_mode());
    await expect
      .poll(async () => (await animState(page, "t59-a"))?.clip, {
        timeout: 15_000,
      })
      .toBeNull();
    const afterExit = await animState(page, "t59-a");
    expect(afterExit.clip, "exit Play clears playback").toBeNull();
    // TASK-169: both bindings are clip_auto_play=true ("walk" via the
    // Inspector default, "once" bound explicitly), so Play exit shows
    // each clip's frame-0 poster, not the authored strip.
    await expectClipPoster(page, "after-play-exit-A", A_POS);
    await expectClipPoster(page, "after-play-exit-B", B_POS);

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);

    // 7) AC4: save + full reload + load preserves clips and bindings.
    await page.evaluate(async () => {
      await (window as any).__editorTest__.save_scene("t59-scene");
    });
    await page.reload();
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForFunction(
      () =>
        typeof (window as any).__editorTest__.load_scene === "function" &&
        typeof (window as any).__editorTest__.seek_animation_clip === "function",
      { timeout: WASM_LOAD_TIMEOUT },
    );
    await page.evaluate(async () => {
      await (window as any).__editorTest__.load_project();
    });
    await page.evaluate(async () => {
      await (window as any).__editorTest__.load_scene("t59-scene");
    });
    // Poll until the reloaded document really carries both clips and
    // A's binding again (load_scene settles asynchronously).
    await expect
      .poll(
        async () => {
          const snap = await sceneSnapshot(page);
          const a = (snap?.entities ?? []).find((e: any) => e.id === "t59-a");
          const clip = (a?.components ?? []).find(
            (c: any) => c.type_id === "editor.Sprite2D",
          )?.values?.clip;
          const names = (snap?.animation_clips ?? []).map((c: any) => c.name);
          return (
            clip === "walk" && names.includes("walk") && names.includes("once")
          );
        },
        { timeout: 30_000 },
      )
      .toBe(true);

    const snapshot = await page.evaluate(() => {
      const raw = (window as any).__editorTest__.get_scene_snapshot();
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    });
    const walk = (snapshot?.animation_clips ?? []).find(
      (c: any) => c.name === "walk",
    );
    const once = (snapshot?.animation_clips ?? []).find(
      (c: any) => c.name === "once",
    );
    log59("reload-snapshot", { walk, once });
    expect(walk).toBeTruthy();
    expect(walk.atlas).toBe(ATLAS_NAME);
    expect(walk.frame_duration_ms).toBe(FRAME_MS);
    expect(walk.loop).toBe(true);
    expect(walk.frames).toHaveLength(4);
    expect(walk.frames[3]).toEqual({ x: 0, y: 64, w: 64, h: 64 });
    expect(once).toBeTruthy();
    expect(once.loop).toBe(false);
    expect(once.frames).toHaveLength(3);

    const aAfter = (snapshot?.entities ?? []).find(
      (e: any) => e.id === "t59-a",
    );
    const aSprite = (aAfter?.components ?? []).find(
      (c: any) => c.type_id === "editor.Sprite2D",
    );
    expect(aSprite?.values?.clip).toBe("walk");

    // Playback still works after reload.
    await seekAnim(page, "t59-a", FRAME_MS * 2);
    await waitFrame(page, "t59-a", 2);
    await expectColor(page, "A@reload-f2", centerA, isBlue);

    expect(
      pageErrors,
      `page errors after reload: ${pageErrors.join(" | ")}`,
    ).toEqual([]);
  });
});
